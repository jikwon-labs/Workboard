// Click-through tests for comments on a whiteboard: the Comment tool pins a
// short comment, its face opens the whole comment, and anyone reacts and
// replies there.

use super::whiteboard::board_of;
use super::*;
use crate::model::{WbComment, WB_COMMENT_MAX};

fn open_board(h: &mut Ui1) -> u64 {
    h.app.new_whiteboard();
    h.app.section = Section::Whiteboards;
    let wid = h.app.sweep.wb.open.unwrap();
    // the "how to start" card would sit over the middle of the board
    if let Some(n) = h.app.sweep.wb.new.as_mut() {
        n.start = false;
    }
    h.settle();
    wid
}

#[test]
fn comment_tool_pins_a_short_comment_people_react_and_reply_to() {
    let mut h = Ui1::new();
    let wid = open_board(&mut h);
    h.click("Comment");
    let at = h.rect("Whiteboard canvas").center();
    h.click_at(at);
    h.settle();
    assert!(h.has("New comment"), "a box to write the comment in");
    h.type_text("Move the login box up a little, please");
    h.key(egui::Key::Enter);
    h.settle();
    let b = board_of(&h, wid);
    assert_eq!(b.comments.len(), 1, "Enter posts it");
    let c = &b.comments[0];
    assert_eq!(
        c.text.chars().count(),
        WB_COMMENT_MAX,
        "held to 30 characters"
    );
    assert_eq!(c.author, h.app.data.me);
    // it points where the board was clicked
    let tip = h.rect("Comment 1").left_bottom();
    assert!(
        (tip - at).length() < 2.0,
        "pin at {:?}, clicked {:?}",
        tip,
        at
    );
    // posting opens its card: a reaction and a reply
    h.click("Add reaction");
    h.click("\u{1F44D}");
    let b = board_of(&h, wid);
    assert_eq!(b.comments[0].reactions.len(), 1);
    assert_eq!(b.comments[0].reactions[0].users, vec![h.app.data.me]);
    h.click("Reply to comment");
    h.type_text("Thanks");
    h.key(egui::Key::Enter);
    h.settle();
    let b = board_of(&h, wid);
    assert_eq!(b.comments[0].replies.len(), 1);
    assert_eq!(b.comments[0].replies[0].text, "Thanks");
    // the same reaction again takes mine back
    h.click("Reaction \u{1F44D}");
    assert!(board_of(&h, wid).comments[0].reactions.is_empty());
    // Escape puts the card away; the face brings the whole comment back
    h.key(egui::Key::Escape);
    h.settle();
    assert!(!h.has("Reply to comment"));
    h.click("Comment 1");
    assert!(h.has("Reply to comment"), "the card is open again");
    assert!(
        h.texts().iter().any(|s| s == &c.text),
        "the whole comment shows: {:?}",
        h.texts()
    );
    h.click("Delete comment");
    assert!(
        board_of(&h, wid).comments.is_empty(),
        "its author deletes it"
    );
}

#[test]
fn a_teammates_comment_can_be_replied_to_but_not_deleted() {
    let mut h = Ui1::new();
    let wid = open_board(&mut h);
    let other = h
        .app
        .data
        .members
        .iter()
        .map(|m| m.id)
        .find(|id| *id != h.app.data.me)
        .expect("demo data has teammates");
    let id = h.app.data.new_id();
    let wb = h
        .app
        .data
        .extra
        .whiteboards
        .iter_mut()
        .find(|w| w.id == wid)
        .unwrap();
    wb.comments.push(WbComment {
        id,
        author: other,
        pos: [200.0, 200.0],
        text: "Move this up?".into(),
        ts: crate::model::now_ts(),
        ..Default::default()
    });
    h.settle();
    // a face opens with any tool
    h.click("Comment 1");
    assert!(!h.has("Delete comment"), "only its author can delete it");
    h.click("Reply to comment");
    h.type_text("Done");
    h.click("Reply to comment");
    h.key(egui::Key::Enter);
    h.settle();
    let b = board_of(&h, wid);
    assert_eq!(b.comments[0].replies.len(), 1);
    // a click on the board with another tool closes the card
    let empty = h.rect("Whiteboard canvas").center() + egui::vec2(-150.0, 120.0);
    h.click_at(empty);
    h.settle();
    assert!(!h.has("Reply to comment"));
}

/// A teammate's reply under my comment shows in the Inbox; clicking the row
/// opens the board with that comment's card, and the row is read.
#[test]
fn a_reply_to_my_comment_opens_it_from_the_inbox() {
    let mut h = Ui1::new();
    let wid = open_board(&mut h);
    let me = h.app.data.me;
    let (cid, rid) = (h.app.data.new_id(), h.app.data.new_id());
    let wb = h
        .app
        .data
        .extra
        .whiteboards
        .iter_mut()
        .find(|w| w.id == wid)
        .unwrap();
    wb.name = "Launch plan".into();
    wb.comments.push(WbComment {
        id: cid,
        author: me,
        pos: [40.0, 40.0],
        text: "Move it up?".into(),
        ts: now_ts(),
        replies: vec![crate::model::WbReply {
            id: rid,
            author: 2,
            text: "Done".into(),
            ts: now_ts(),
        }],
        ..Default::default()
    });
    h.app.data_changed();
    h.click("Rail Home");
    h.click("Inbox");
    h.click("Launch plan");
    h.settle();
    assert_eq!(h.app.section, Section::Whiteboards);
    assert_eq!(h.app.sweep.wb.talk.open, Some((wid, cid)));
    assert!(h.has("Close comment"), "the comment's card is open");
    assert!(h
        .app
        .data
        .extra
        .replies_read
        .contains(&crate::app::nav::board_reply_key(wid, rid)));
}
