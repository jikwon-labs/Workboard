// Click-through tests for the sidebar's list of channels: the order the
// workspace's owner gives it (the same for everyone) and each person's own
// categories of channels (shell/side_channels.rs).

use super::*;

/// The seed with a third channel, #design, after the other two.
fn with_design() -> Ui1 {
    let mut d = Data::seed();
    d.channels.push(Channel {
        id: 9001,
        name: "design".into(),
        kind: ChannelKind::Channel,
        members: vec![1, 2, 3, 4],
        last_read: now_ts(),
        ..Default::default()
    });
    let mut h = Ui1::with_data(d);
    // the pointer is on the window, as it is for a person
    h.hover(pos2(900.0, 450.0));
    // the channels sit below the Spaces: scrolled into view
    h.scroll_into_view("design");
    h
}

/// The team's order of channels.
fn order(h: &Ui1) -> Vec<String> {
    h.app
        .data
        .channels_in_order()
        .iter()
        .map(|c| c.name.clone())
        .collect()
}

/// The sidebar's control with this name (the left-most one).
fn side(h: &Ui1, name: &str) -> Rect {
    side_opt(h, name).unwrap_or_else(|| panic!("no {name:?} in the sidebar"))
}

fn side_opt(h: &Ui1, name: &str) -> Option<Rect> {
    h.tree
        .iter()
        .filter(|(n, r)| n == name && r.left() < 400.0)
        .map(|(_, r)| *r)
        .min_by(|a, b| a.left().total_cmp(&b.left()))
}

/// On a team server as a plain member (or `role`).
fn on_server(h: &mut Ui1, role: wb_net::Role) {
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    h.app.sync_rt.net_status = Some(wb_net::Status::Connected);
    h.app.sync_rt.role = Some(role);
    h.settle();
}

/// Dragged onto the upper (or lower) part of another row.
fn drag_onto(h: &mut Ui1, from: &str, to: &str, below: bool) {
    h.scroll_into_view(to);
    h.scroll_into_view(from);
    let a = side(h, from).center();
    let r = side(h, to);
    let y = if below {
        r.bottom() - 6.0
    } else {
        r.top() + 6.0
    };
    h.drag_by(a, pos2(r.center().x, y));
}

/// The owner drags a channel onto another's row: above it, or below it
/// over the row's lower half. Every channel then has its place (`pos`),
/// which goes to everyone; a click on a row still opens it.
#[test]
fn the_owner_drags_a_channel_into_a_new_place_for_everyone() {
    let mut h = with_design();
    assert_eq!(order(&h), ["general", "website-redesign", "design"]);
    drag_onto(&mut h, "design", "general", false);
    assert_eq!(order(&h), ["design", "general", "website-redesign"]);
    assert!(
        side(&h, "design").top() < side(&h, "general").top(),
        "drawn there too"
    );
    assert!(h
        .app
        .data
        .channels_in_order()
        .iter()
        .all(|c| c.pos.is_some()));
    drag_onto(&mut h, "design", "website-redesign", true);
    assert_eq!(order(&h), ["general", "website-redesign", "design"]);
    assert!(side(&h, "website-redesign").top() < side(&h, "design").top());
    h.click_at(side(&h, "design").center());
    assert_eq!(h.app.chat.open, Some(9001));
}

/// Move up and Move down in a channel's right-click menu do the same; on a
/// team server they're the owner's alone: an admin or a plain member finds
/// them greyed out, and dragging a row moves nothing either.
#[test]
fn moving_channels_up_and_down_is_the_owners() {
    let mut h = with_design();
    h.right_click("design", 30.0);
    h.click("Move up");
    assert_eq!(order(&h), ["general", "design", "website-redesign"]);
    h.right_click("design", 30.0);
    h.click("Move down");
    assert_eq!(order(&h), ["general", "website-redesign", "design"]);
    for role in [wb_net::Role::Admin, wb_net::Role::Member] {
        on_server(&mut h, role);
        h.right_click("design", 30.0);
        h.click("Move up");
        assert_eq!(
            order(&h),
            ["general", "website-redesign", "design"],
            "{role:?} moved it"
        );
        h.key(egui::Key::Escape);
        h.settle();
        drag_onto(&mut h, "design", "general", false);
        assert_eq!(order(&h), ["general", "website-redesign", "design"]);
    }
    on_server(&mut h, wb_net::Role::Owner);
    h.right_click("design", 30.0);
    h.click("Move up");
    assert_eq!(order(&h), ["general", "design", "website-redesign"]);
}

/// Anyone, a plain member too, sorts channels into categories of their
/// own: Move to category > New category names one with the channel in
/// it. It shows after the channels in none, its channels in the team's
/// order; its name folds it. A channel dragged onto its name goes in, onto
/// the Channels heading comes out. Its menu renames and deletes it (its
/// channels go back under Channels). Nobody else gets it.
#[test]
fn i_sort_channels_into_categories_of_my_own() {
    let mut h = with_design();
    on_server(&mut h, wb_net::Role::Member);
    let wr = h.channel_id("website-redesign");
    h.right_click("website-redesign", 30.0);
    h.click("Move to category");
    h.click("New category");
    h.type_text("Projects");
    h.key(egui::Key::Enter);
    let groups = h.app.data.extra.channel_groups.clone();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].name, "Projects");
    assert_eq!(groups[0].channels, [wr]);
    let g = groups[0].id;
    assert!(side(&h, "design").top() < side(&h, "Projects").top());
    assert!(side(&h, "Projects").top() < side(&h, "website-redesign").top());

    // folded by its name, and opened again
    h.click_at(side(&h, "Projects").center());
    assert!(side_opt(&h, "website-redesign").is_none());
    assert!(h.app.data.extra.channel_groups[0].folded);
    h.click_at(side(&h, "Projects").center());
    assert!(side_opt(&h, "website-redesign").is_some());

    // #design dragged onto its name goes in, below #website-redesign as
    // the team has them
    let a = side(&h, "design").center();
    h.drag_by(a, side(&h, "Projects").center());
    assert_eq!(h.app.data.extra.channel_group_of(9001), Some(g));
    assert!(side(&h, "website-redesign").top() < side(&h, "design").top());
    assert_eq!(order(&h), ["general", "website-redesign", "design"]);
    // onto the Channels heading: out again
    let a = side(&h, "design").center();
    h.drag_by(a, side(&h, "Channels").center());
    assert_eq!(h.app.data.extra.channel_group_of(9001), None);

    // renamed from its menu
    h.click("Category options Projects");
    h.click("Rename category");
    h.type_text(" 2026");
    h.key(egui::Key::Enter);
    assert_eq!(h.app.data.extra.channel_groups[0].name, "Projects 2026");
    assert!(side_opt(&h, "Projects 2026").is_some());

    // only mine: not in the copy others get
    let copy = crate::sync::shareable(&serde_json::to_value(&h.app.data).unwrap());
    assert!(copy["extra"].get("channel_groups").is_none());

    // deleted: its channel is back under Channels
    h.click("Category options Projects 2026");
    h.click("Delete category");
    assert!(h.app.data.extra.channel_groups.is_empty());
    assert!(side(&h, "general").top() < side(&h, "website-redesign").top());
    assert!(side(&h, "website-redesign").top() < side(&h, "design").top());
}

/// "Remove from category" in a channel's menu takes it out, and a category
/// can be moved among mine.
#[test]
fn a_channel_leaves_its_category_from_its_menu() {
    let mut h = with_design();
    let wr = h.channel_id("website-redesign");
    let first = h.app.data.add_channel_group("First", Some(wr));
    let second = h.app.data.add_channel_group("Second", Some(9001));
    h.settle();
    assert!(side(&h, "First").top() < side(&h, "Second").top());
    h.click("Category options Second");
    h.click("Move up");
    let ids: Vec<u64> = h
        .app
        .data
        .extra
        .channel_groups
        .iter()
        .map(|g| g.id)
        .collect();
    assert_eq!(ids, [second, first]);
    assert!(side(&h, "Second").top() < side(&h, "First").top());
    h.right_click("website-redesign", 30.0);
    h.click("Remove from category");
    assert_eq!(h.app.data.extra.channel_group_of(wr), None);
    assert!(side(&h, "website-redesign").top() < side(&h, "Second").top());
}
