// The sidebar's list of channels: the team's order, the same for everyone
// (`Channel::pos`, which only the workspace's owner changes), and each
// person's own categories of channels (`Extra::channel_groups`, which only
// they see).

use super::*;
use std::collections::HashMap;

impl Data {
    /// The team's channels (not direct messages) in their shared order: by
    /// `pos`, then the ones without one in the order they came.
    pub fn channels_in_order(&self) -> Vec<&Channel> {
        let mut v: Vec<&Channel> = self
            .channels
            .iter()
            .filter(|c| c.kind == ChannelKind::Channel)
            .collect();
        // (a stable sort: equal places keep the order they came in)
        v.sort_by_key(|c| c.pos.unwrap_or(i64::MAX));
        v
    }

    /// Puts channel `id` just before `target` (after it with `after`) in the
    /// shared order, and numbers the channels from 0 in the new order; only
    /// the ones whose number changes are touched. Whether the order changed.
    pub fn place_channel(&mut self, id: u64, target: u64, after: bool) -> bool {
        let before: Vec<u64> = self.channels_in_order().iter().map(|c| c.id).collect();
        if id == target || !before.contains(&target) {
            return false;
        }
        let mut order = before.clone();
        let Some(from) = order.iter().position(|c| *c == id) else {
            return false;
        };
        order.remove(from);
        let at = order.iter().position(|c| *c == target).unwrap_or(0) + after as usize;
        order.insert(at, id);
        if order == before {
            return false;
        }
        let place: HashMap<u64, i64> = order
            .iter()
            .enumerate()
            .map(|(i, c)| (*c, i as i64))
            .collect();
        for c in &mut self.channels {
            if let Some(&p) = place.get(&c.id) {
                if c.pos != Some(p) {
                    c.pos = Some(p);
                }
            }
        }
        true
    }

    /// A new category of mine named `name`, at the end, with `channel` in it
    /// (taken out of any other). Its id.
    pub fn add_channel_group(&mut self, name: &str, channel: Option<u64>) -> u64 {
        let id = self.new_id();
        self.extra.channel_groups.push(ChannelGroup {
            id,
            name: name.to_string(),
            ..Default::default()
        });
        if let Some(c) = channel {
            self.extra.set_channel_group(c, Some(id));
        }
        id
    }
}

impl Extra {
    /// The category of mine a channel is in.
    pub fn channel_group_of(&self, channel: u64) -> Option<u64> {
        self.channel_groups
            .iter()
            .find(|g| g.channels.contains(&channel))
            .map(|g| g.id)
    }

    /// Puts a channel in category `group` (in none with None), out of any
    /// other. Whether anything changed.
    pub fn set_channel_group(&mut self, channel: u64, group: Option<u64>) -> bool {
        if self.channel_group_of(channel) == group
            && group.is_none_or(|g| self.channel_groups.iter().any(|x| x.id == g))
        {
            return false;
        }
        for g in &mut self.channel_groups {
            g.channels.retain(|c| *c != channel);
        }
        if let Some(g) = group.and_then(|g| self.channel_groups.iter_mut().find(|x| x.id == g)) {
            g.channels.push(channel);
        }
        true
    }

    /// Moves a category one place up (or down) among mine. Whether it moved.
    pub fn move_channel_group(&mut self, group: u64, up: bool) -> bool {
        let Some(i) = self.channel_groups.iter().position(|g| g.id == group) else {
            return false;
        };
        let j = if up {
            i.checked_sub(1)
        } else {
            Some(i + 1).filter(|j| *j < self.channel_groups.len())
        };
        match j {
            Some(j) => {
                self.channel_groups.swap(i, j);
                true
            }
            None => false,
        }
    }

    /// Takes a category away; its channels go back under Channels.
    pub fn remove_channel_group(&mut self, group: u64) {
        self.channel_groups.retain(|g| g.id != group);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(names: &[&str]) -> Data {
        let mut d = Data::seed();
        d.channels.clear();
        for (i, n) in names.iter().enumerate() {
            d.channels.push(Channel {
                id: 10 + i as u64,
                name: n.to_string(),
                kind: ChannelKind::Channel,
                ..Default::default()
            });
        }
        // a direct message among them has no place in the list
        d.channels.insert(
            1,
            Channel {
                id: 99,
                kind: ChannelKind::Direct,
                ..Default::default()
            },
        );
        d
    }

    fn names(d: &Data) -> Vec<String> {
        d.channels_in_order()
            .iter()
            .map(|c| c.name.clone())
            .collect()
    }

    #[test]
    fn channels_go_by_their_place_and_the_rest_keep_their_order() {
        let mut d = data(&["a", "b", "c", "d"]);
        assert_eq!(names(&d), ["a", "b", "c", "d"]);
        d.channels.iter_mut().find(|c| c.name == "c").unwrap().pos = Some(0);
        d.channels.iter_mut().find(|c| c.name == "a").unwrap().pos = Some(1);
        assert_eq!(names(&d), ["c", "a", "b", "d"]);
    }

    #[test]
    fn placing_a_channel_numbers_them_all_and_only_changes_what_moved() {
        let mut d = data(&["a", "b", "c", "d"]);
        assert!(d.place_channel(13, 10, false), "d before a");
        assert_eq!(names(&d), ["d", "a", "b", "c"]);
        let pos = |d: &Data, n: &str| d.channels.iter().find(|c| c.name == n).unwrap().pos;
        assert_eq!(
            ["d", "a", "b", "c"].map(|n| pos(&d, n)),
            [Some(0), Some(1), Some(2), Some(3)]
        );
        assert_eq!(pos(&d, ""), None, "the direct message has none");
        assert!(d.place_channel(13, 12, true), "d after c: the end");
        assert_eq!(names(&d), ["a", "b", "c", "d"]);
        // already there, or onto itself: nothing changes
        assert!(!d.place_channel(10, 11, false));
        assert!(!d.place_channel(11, 11, true));
        assert!(
            !d.place_channel(11, 99, true),
            "not before a direct message"
        );
        // a channel made since has no place: it stays at the end
        d.channels.push(Channel {
            id: 50,
            name: "new".into(),
            kind: ChannelKind::Channel,
            ..Default::default()
        });
        assert_eq!(names(&d), ["a", "b", "c", "d", "new"]);
        assert!(d.place_channel(50, 11, true));
        assert_eq!(names(&d), ["a", "b", "new", "c", "d"]);
    }

    #[test]
    fn a_channel_is_in_one_category_at_most() {
        let mut d = data(&["a", "b", "c"]);
        let g1 = d.add_channel_group("Work", Some(10));
        let g2 = d.add_channel_group("Fun", None);
        assert_eq!(d.extra.channel_group_of(10), Some(g1));
        assert!(d.extra.set_channel_group(10, Some(g2)));
        assert_eq!(d.extra.channel_group_of(10), Some(g2));
        assert!(d.extra.channel_groups[0].channels.is_empty());
        assert!(!d.extra.set_channel_group(10, Some(g2)), "already there");
        assert!(d.extra.set_channel_group(10, None));
        assert_eq!(d.extra.channel_group_of(10), None);
        // categories in my order; taking one away leaves its channels in none
        d.extra.set_channel_group(11, Some(g2));
        assert!(d.extra.move_channel_group(g2, true));
        assert!(!d.extra.move_channel_group(g2, true), "already first");
        assert_eq!(d.extra.channel_groups[0].id, g2);
        d.extra.remove_channel_group(g2);
        assert_eq!(d.extra.channel_group_of(11), None);
        assert_eq!(d.extra.channel_groups.len(), 1);
    }
}
