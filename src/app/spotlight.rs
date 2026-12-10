// What this Mac's Spotlight finds of the open workspace (src/spotlight.rs
// hands it to CoreSpotlight): the tasks, docs, channels, direct messages and
// whiteboards I can see, each with a line under its name (a task's status,
// due date and place). Worked out again after a change (at most every two
// seconds) and only what changed is handed over. Another workspace or
// signing out takes everything away first; so does turning off "Show in
// Spotlight" (Settings > Notifications), which is this computer's own
// (`Data::show_in_spotlight`).

use super::*;
use crate::i18n::DateText;
use crate::spotlight::{Item, Op};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How soon after a change Spotlight is told again (typing a task's name
/// changes it on every key).
const SETTLE: Duration = Duration::from_secs(2);
/// Looked at again this often anyway: changes merged from the team server
/// don't all count as `data_changed`.
const RECHECK: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct SpotlightRt {
    /// Spotlight is kept up here: the installed app on the Mac (not tests
    /// or screenshots, unless a test turns it on).
    pub active: bool,
    started: bool,
    /// "Show in Spotlight"
    pub on: bool,
    domain: String,
    /// The workspace and whether I'm signed in, when last handed over.
    key: Option<(String, bool)>,
    gens: (u64, u64),
    last: Option<Instant>,
    /// What Spotlight has now, by `Item::id`.
    indexed: HashMap<String, Item>,
}

impl SpotlightRt {
    pub(super) fn new(active: bool, on: bool) -> Self {
        SpotlightRt {
            active,
            on,
            ..Default::default()
        }
    }
}

impl App {
    /// What Spotlight should find of this workspace now.
    pub(super) fn spotlight_items(&self) -> Vec<Item> {
        let mut out = vec![];
        for t in self.data.tasks.iter().filter(|t| self.task_visible(t)) {
            let title = t.name.trim();
            if title.is_empty() {
                continue;
            }
            let space = self.data.space_of_list(t.list_id).map(|s| s.name.clone());
            let list = self.data.list_name(t.list_id);
            let mut desc = vec![];
            if !t.status.trim().is_empty() {
                desc.push(crate::i18n::status_text(t.status.trim()).to_string());
            }
            if let Some(d) = t.due {
                desc.push(trf!("Due {}", d.text("%b %-d")));
            }
            let place = match &space {
                Some(s) if !list.is_empty() => format!("{} / {}", s, list),
                Some(s) => s.clone(),
                None => list.clone(),
            };
            if !place.is_empty() {
                desc.push(place);
            }
            let mut keywords = vec![tr("Task").to_string()];
            keywords.extend(t.tags.iter().cloned());
            keywords.extend(space.into_iter().chain([list]).filter(|s| !s.is_empty()));
            out.push(Item {
                id: format!("task/{}", t.id),
                title: title.to_string(),
                desc: desc.join(" · "),
                keywords,
            });
        }
        for d in self.data.docs.iter().filter(|d| self.doc_shown(d)) {
            let title = match d.title.trim() {
                "" => tr("Untitled").to_string(),
                t => t.to_string(),
            };
            let space = d
                .space
                .and_then(|s| self.data.spaces.iter().find(|x| x.id == s))
                .map(|s| s.name.clone());
            let mut desc = vec![tr("Doc").to_string()];
            desc.extend(space.clone());
            let mut keywords = vec![tr("Doc").to_string()];
            keywords.extend(d.tags.iter().cloned());
            keywords.extend(space);
            out.push(Item {
                id: format!("doc/{}", d.id),
                title,
                desc: desc.join(" · "),
                keywords,
            });
        }
        for c in self.data.channels.iter().filter(|c| self.can_see(c)) {
            let (title, desc, keywords) = match c.kind {
                ChannelKind::Channel => {
                    let desc = match c.topic.trim() {
                        "" => tr("Channel").to_string(),
                        topic => format!("{} · {}", tr("Channel"), topic),
                    };
                    (
                        format!("#{}", c.name),
                        desc,
                        vec![tr("Channel").to_string(), c.name.clone()],
                    )
                }
                ChannelKind::Direct => {
                    let names: Vec<String> = c
                        .members
                        .iter()
                        .filter(|m| **m != self.data.me)
                        .filter_map(|m| self.data.member(*m))
                        .map(|m| m.shown().to_string())
                        .collect();
                    let title = if names.is_empty() {
                        self.channel_label(c)
                    } else {
                        names.join(", ")
                    };
                    let mut keywords = vec![tr("Direct message").to_string()];
                    keywords.extend(names);
                    (title, tr("Direct message").to_string(), keywords)
                }
            };
            out.push(Item {
                id: format!("channel/{}", c.id),
                title,
                desc,
                keywords,
            });
        }
        for w in &self.data.extra.whiteboards {
            let title = match w.name.trim() {
                "" => tr("Untitled").to_string(),
                t => t.to_string(),
            };
            out.push(Item {
                id: format!("whiteboard/{}", w.id),
                title,
                desc: tr("Whiteboard").to_string(),
                keywords: vec![tr("Whiteboard").to_string()],
            });
        }
        out
    }

    /// Once a frame: tell Spotlight what changed.
    pub(super) fn spotlight_tick(&mut self, ctx: Option<&egui::Context>) {
        if !self.spotlight.active {
            return;
        }
        if !self.spotlight.started {
            self.spotlight.started = true;
            self.spotlight.domain = crate::spotlight::domain();
            // what an earlier run handed over may not be there any more:
            // start from nothing
            crate::spotlight::send(Op::RemoveAll(self.spotlight.domain.clone()));
        }
        if !self.spotlight.on {
            return;
        }
        let key = (self.ws_file.clone(), self.login.is_none());
        let gens = (self.data_gen.get(), self.docs_gen.get());
        let since = self.spotlight.last.map(|l| l.elapsed());
        let new_place = self.spotlight.key.as_ref() != Some(&key);
        let changed = gens != self.spotlight.gens;
        if !new_place {
            match since {
                Some(s) if changed && s < SETTLE => {
                    if let Some(ctx) = ctx {
                        ctx.request_repaint_after(SETTLE - s);
                    }
                    return;
                }
                Some(s) if !changed && s < RECHECK => return,
                _ => {}
            }
        }
        let domain = self.spotlight.domain.clone();
        if new_place && self.spotlight.key.is_some() && !self.spotlight.indexed.is_empty() {
            // another workspace's ids would mean other things
            crate::spotlight::send(Op::RemoveAll(domain.clone()));
            self.spotlight.indexed.clear();
        }
        self.spotlight.key = Some(key.clone());
        self.spotlight.gens = gens;
        self.spotlight.last = Some(Instant::now());
        let items = if key.1 {
            self.spotlight_items()
        } else {
            vec![]
        };
        let (add, gone) = crate::spotlight::diff(&self.spotlight.indexed, &items);
        if !gone.is_empty() {
            for g in &gone {
                self.spotlight.indexed.remove(g);
            }
            crate::spotlight::send(Op::Remove(domain.clone(), gone));
        }
        if !add.is_empty() {
            for i in &add {
                self.spotlight.indexed.insert(i.id.clone(), i.clone());
            }
            crate::spotlight::send(Op::Index(domain, add));
        }
    }

    /// "Show in Spotlight" switched: kept on this computer; off takes
    /// everything out of Spotlight, on hands it all over on the next frame.
    pub(super) fn set_show_in_spotlight(&mut self, on: bool) {
        self.spotlight.on = on;
        if self.persist {
            Data::set_show_in_spotlight(on);
        }
        self.spotlight.key = None;
        self.spotlight.indexed.clear();
        if !on && self.spotlight.started {
            crate::spotlight::send(Op::RemoveAll(self.spotlight.domain.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(ops: &[Op]) -> Vec<String> {
        ops.iter()
            .flat_map(|op| match op {
                Op::Index(_, items) => items.iter().map(|i| format!("+{}", i.id)).collect(),
                Op::Remove(_, ids) => ids.iter().map(|i| format!("-{}", i)).collect(),
                Op::RemoveAll(_) => vec!["*".to_string()],
            })
            .collect()
    }

    fn app() -> App {
        let mut a = App::build(None, Some(Data::seed()));
        a.spotlight = SpotlightRt::new(true, true);
        crate::spotlight::sent();
        a
    }

    #[test]
    fn what_spotlight_finds_and_the_links_it_opens() {
        let a = app();
        let items = a.spotlight_items();
        assert!(!items.is_empty());
        for i in &items {
            let link = format!("workboard://{}", i.id);
            assert_eq!(
                crate::spotlight::link_for("wb-x", &crate::spotlight::unique_id("wb-x", &i.id)),
                Some(link.clone())
            );
            assert!(
                super::super::nav::parse_link(&link).is_some_and(|l| a.link_shown(l) == Some(true)),
                "{} opens",
                link
            );
            assert!(!i.title.trim().is_empty());
        }
        // a task says where it is and when it's due
        let t = a.data.tasks.iter().find(|t| a.task_visible(t)).unwrap();
        let ti = items
            .iter()
            .find(|i| i.id == format!("task/{}", t.id))
            .unwrap();
        assert_eq!(ti.title, t.name.trim());
        assert!(
            ti.desc.contains(&a.data.list_name(t.list_id)),
            "{}",
            ti.desc
        );
        // channels show with their #
        let c = a
            .data
            .channels
            .iter()
            .find(|c| c.kind == ChannelKind::Channel && a.can_see(c))
            .unwrap();
        let ci = items
            .iter()
            .find(|i| i.id == format!("channel/{}", c.id))
            .unwrap();
        assert_eq!(ci.title, format!("#{}", c.name));
        // choosing it opens the channel
        let (cid, mut a) = (c.id, a);
        assert!(a.open_link(&format!("workboard://{}", ci.id)));
        assert!(matches!(a.section, Section::Chat));
        assert_eq!(a.chat.open, Some(cid));
    }

    #[test]
    fn archived_private_and_other_peoples_things_stay_out() {
        let mut a = app();
        let me = a.data.me;
        let tid = a.data.tasks[0].id;
        a.data.tasks[0].archived = true;
        let did = a.data.docs[0].id;
        a.data.docs[0].private = true;
        a.data.docs[0].owner = me + 1000;
        let cid = a.data.channels[0].id;
        a.data.channels[0].private = true;
        a.data.channels[0].members.retain(|m| *m != me);
        let items = a.spotlight_items();
        for gone in [
            format!("task/{}", tid),
            format!("doc/{}", did),
            format!("channel/{}", cid),
        ] {
            assert!(items.iter().all(|i| i.id != gone), "{} left out", gone);
        }
    }

    #[test]
    fn only_changes_go_to_spotlight_and_signing_out_takes_all() {
        let mut a = app();
        a.spotlight_tick(None);
        let first = ids(&crate::spotlight::sent());
        assert_eq!(first[0], "*", "starts from nothing");
        let all = a.spotlight_items().len();
        assert_eq!(first.len(), 1 + all);
        // nothing changed: nothing sent
        a.spotlight_tick(None);
        assert!(crate::spotlight::sent().is_empty());
        // a renamed task and a deleted one, after the change settles
        let (t0, t1) = (a.data.tasks[0].id, a.data.tasks[1].id);
        a.data.tasks[0].name = "Renamed for Spotlight".into();
        a.data.tasks.retain(|t| t.id != t1);
        a.data_changed();
        a.spotlight.last = Some(Instant::now() - SETTLE);
        a.spotlight_tick(None);
        let sent = crate::spotlight::sent();
        assert_eq!(
            ids(&sent),
            vec![format!("-task/{}", t1), format!("+task/{}", t0)]
        );
        assert!(matches!(&sent[1], Op::Index(_, i) if i[0].title == "Renamed for Spotlight"));
        // another workspace: everything goes, then its items come
        a.ws_file = "other.json".into();
        a.spotlight_tick(None);
        let after = ids(&crate::spotlight::sent());
        assert_eq!(after[0], "*");
        assert_eq!(after.len(), 1 + a.spotlight_items().len());
        // signed out: nothing stays
        a.login = Some(super::super::login::LoginScreen::new(
            super::super::login::LoginPage::SignIn,
            "",
        ));
        a.spotlight_tick(None);
        assert_eq!(ids(&crate::spotlight::sent()), vec!["*"]);
        assert!(a.spotlight.indexed.is_empty());
    }
}
