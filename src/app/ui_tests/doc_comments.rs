// Click-through tests for comments on a doc's text: a stretch selected (in
// Edit with the keyboard, in View by dragging over the words) gets a
// Comment button, the card at the top right takes the comment, the stretch
// shows highlighted and underlined, and a click on it opens the comment
// again. And the doc's emoji reactions under its title.

use super::*;
use crate::app::doc_comments::mark_colors;
use crate::model::DocComment;

fn doc(h: &Ui1, id: u64) -> &Doc {
    h.app.data.docs.iter().find(|d| d.id == id).unwrap()
}

/// The highlights painted behind commented stretches (lit: the open one).
fn highlights(h: &Ui1, lit: bool) -> Vec<Rect> {
    let fill = mark_colors(&h.app.t(), lit).0;
    let mut out = vec![];
    each_shape(&h.shapes, |s, _| {
        if let egui::Shape::Rect(r) = s {
            if r.fill == fill {
                out.push(r.rect);
            }
        }
    });
    out
}

/// A doc of mine with `body`, open in View.
fn read_doc(h: &mut Ui1, body: &str) -> u64 {
    h.app.new_doc(None);
    let id = h.app.doc_open.unwrap();
    let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
    d.title = "Launch plan".into();
    d.body = body.into();
    h.app.doc_mode_for = None;
    h.settle();
    assert!(h.app.doc_preview, "a doc with text opens in View");
    id
}

#[test]
fn selecting_text_in_edit_comments_on_it_and_a_click_opens_it_again() {
    let mut h = Ui1::new();
    let id = h.new_doc_focused();
    h.type_text("Hello team, read this plan before Friday");
    // select "before Friday" from the end
    for _ in 0.."before Friday".len() {
        h.key_with(egui::Key::ArrowLeft, egui::Modifiers::SHIFT);
    }
    h.settle();
    assert!(h.has("Comment"), "Comment beside the selection");
    h.click("Comment");
    assert!(h.has("New doc comment"), "the card takes the comment");
    assert_eq!(highlights(&h, true).len(), 1, "the stretch lights up");
    h.type_text("Can we make it Thursday?");
    h.key(egui::Key::Enter);
    h.settle();
    let d = doc(&h, id);
    assert_eq!(d.comments.len(), 1, "Enter posts it");
    let c = &d.comments[0];
    assert_eq!(c.quote, "before Friday");
    assert_eq!(c.at, "Hello team, read this plan ".chars().count());
    assert_eq!(c.text, "Can we make it Thursday?");
    assert_eq!(c.author, h.app.data.me);
    let cid = c.id;
    // posting opens it, highlighted and underlined
    assert_eq!(h.app.doc_talk.open, Some((id, cid)));
    assert!(h.has("Reply to doc comment"));
    let lit = highlights(&h, true);
    assert_eq!(lit.len(), 1);
    let under = mark_colors(&h.app.t(), true).1;
    let mut underlined = false;
    each_shape(&h.shapes, |s, _| {
        if let egui::Shape::LineSegment { points, stroke } = s {
            underlined |= stroke.color == under && (points[0].y - lit[0].bottom()).abs() < 1.0;
        }
    });
    assert!(underlined, "a line under the stretch");
    // closed, it stays highlighted; a click on it opens the card again
    h.click("Close comment");
    assert_eq!(h.app.doc_talk.open, None);
    let stretch = highlights(&h, false);
    assert_eq!(stretch.len(), 1, "still marked once closed");
    h.click_at(stretch[0].center());
    h.settle();
    assert_eq!(h.app.doc_talk.open, Some((id, cid)));
    // text typed before it moves the stretch along with it
    h.app.doc_talk.open = None;
    let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
    d.body.insert_str(0, "Note: ");
    h.settle();
    let d = doc(&h, id);
    assert_eq!(
        d.comment_marks(),
        vec![(cid, 33, 33 + "before Friday".chars().count())]
    );
}

#[test]
fn dragging_over_words_in_view_comments_on_them() {
    let mut h = Ui1::new();
    let body = "Ship the new onboarding next week";
    let id = read_doc(&mut h, body);
    let line = h.painted_text(body);
    assert_eq!(line.len(), 1, "the line is one label");
    let r = line[0].0;
    // from about "new" to the end of "onboarding"
    let from = pos2(r.left() + r.width() * 0.28, r.center().y);
    let to = pos2(r.left() + r.width() * 0.72, r.center().y);
    h.drag_by(from, to);
    assert!(h.has("Comment"), "Comment beside the words dragged over");
    let picked = h.app.doc_talk.picked.expect("a stretch picked");
    h.click("Comment");
    assert!(h.has("New doc comment"));
    h.type_text("Who owns this?");
    h.click("Post doc comment");
    let d = doc(&h, id);
    assert_eq!(d.comments.len(), 1);
    let c = &d.comments[0];
    let quote: String = body
        .chars()
        .skip(picked.1)
        .take(picked.2 - picked.1)
        .collect();
    assert_eq!(c.quote, quote);
    assert!(c.quote.contains("onboard"), "{:?}", c.quote);
    assert_eq!(
        body.find(&c.quote).map(|b| body[..b].chars().count()),
        Some(c.at)
    );
    // shown highlighted over those words while reading
    let lit = highlights(&h, true);
    assert_eq!(lit.len(), 1);
    assert!(lit[0].left() < to.x && lit[0].right() > from.x);
    // the list of comments has it
    h.click("Close comment");
    h.click("Doc comments");
    assert!(h.has(&format!(
        "Comment by {}",
        h.app.data.member(h.app.data.me).unwrap().shown()
    )));
}

#[test]
fn replies_and_deleting_on_the_comment_card() {
    let mut h = Ui1::new();
    let id = read_doc(&mut h, "Budget is 10k");
    let me = h.app.data.me;
    let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
    d.comments.push(DocComment {
        id: 7001,
        author: 2,
        quote: "10k".into(),
        at: 10,
        text: "Is that enough?".into(),
        ts: now_ts() - 60,
        reply_to: None,
        ..Default::default()
    });
    h.settle();
    let stretch = highlights(&h, false);
    assert_eq!(stretch.len(), 1);
    h.click_at(stretch[0].center());
    h.settle();
    assert_eq!(h.app.doc_talk.open, Some((id, 7001)));
    h.click("Reply to doc comment");
    h.type_text("Yes, for now");
    h.key(egui::Key::Enter);
    h.settle();
    let replies: Vec<&DocComment> = doc(&h, id).comment_replies(7001);
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].text, "Yes, for now");
    assert_eq!(replies[0].author, me);
    // my reply goes; the doc is mine, so their comment may go too
    h.click("Delete reply 1");
    assert!(doc(&h, id).comment_replies(7001).is_empty());
    h.click("Delete comment");
    assert!(doc(&h, id).comments.is_empty());
    assert_eq!(h.app.doc_talk.open, None);
    assert!(highlights(&h, false).is_empty());
}

#[test]
fn a_comment_whose_text_is_gone_stays_in_the_list() {
    let mut h = Ui1::new();
    let id = read_doc(&mut h, "Nothing left of it");
    let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
    d.comments.push(DocComment {
        id: 7002,
        author: 2,
        quote: "old sentence".into(),
        at: 3,
        text: "Remove this?".into(),
        ts: now_ts(),
        reply_to: None,
        ..Default::default()
    });
    h.settle();
    assert!(highlights(&h, false).is_empty());
    h.click("Doc comments");
    h.click(&format!(
        "Comment by {}",
        h.app.data.member(2).unwrap().shown()
    ));
    assert_eq!(h.app.doc_talk.open, Some((id, 7002)));
    assert!(h
        .texts()
        .iter()
        .any(|t| t == "The commented text was removed"));
}

#[test]
fn emoji_reactions_under_the_title() {
    let mut h = Ui1::new();
    let id = read_doc(&mut h, "Welcome aboard");
    let me = h.app.data.me;
    let title = h.rect("Doc title");
    let add = h.rect("Add reaction to doc");
    assert!(add.top() >= title.bottom() - 1.0, "under the title");
    h.click("Add reaction to doc");
    h.click("\u{1F44D}");
    let d = doc(&h, id);
    assert_eq!(d.reactions.len(), 1);
    assert_eq!(d.reactions[0].emoji, "\u{1F44D}");
    assert_eq!(d.reactions[0].users, vec![me]);
    // a teammate's too, and mine taken back
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == id)
        .unwrap()
        .reactions[0]
        .users
        .push(2);
    h.settle();
    h.click("Doc reaction \u{1F44D}");
    assert_eq!(doc(&h, id).reactions[0].users, vec![2]);
}

/// Screenshots of the comments for a look by eye:
/// `WB_SHOTS=<folder> cargo test --bin workboard doc_comment_screenshots -- --ignored`
#[test]
#[ignore = "writes screenshots when asked"]
fn doc_comment_screenshots() {
    use super::layout_audit::Canvas;
    let Ok(dir) = std::env::var("WB_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    for lang in ["ko", "en"] {
        let mut h = Ui1::real(1280.0, 800.0, Data::seed());
        let me = h.app.data.me;
        let id = read_doc(
            &mut h,
            "## Goals\nShip the new onboarding before the end of the quarter, \
             and measure how many people finish it.\n\n- Design review on Monday\n- \
             Beta to 50 teams\n\nWe will hold the launch if the error rate is above 1%.",
        );
        let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
        d.reactions = vec![
            crate::model::Reaction {
                emoji: "\u{1F44D}".into(),
                users: vec![me, 2],
            },
            crate::model::Reaction {
                emoji: "\u{1F389}".into(),
                users: vec![3],
            },
        ];
        d.owner = me;
        d.comments.push(DocComment {
            id: 7101,
            author: 2,
            quote: "measure how many people finish it".into(),
            at: 60,
            text: "Which tool do we use for this?".into(),
            ts: now_ts() - 3600,
            reply_to: None,
            ..Default::default()
        });
        d.comments.push(DocComment {
            id: 7102,
            author: me,
            text: "@Alex Kim The product analytics board.".into(),
            ts: now_ts() - 600,
            reply_to: Some(7101),
            mentions: vec![2],
            ..Default::default()
        });
        crate::i18n::set_lang(if lang == "ko" {
            crate::i18n::Lang::Ko
        } else {
            crate::i18n::Lang::En
        });
        h.settle();
        h.settle();
        Canvas::paint(&h).save(&dir.join(format!("{lang}-1-marked.png")), &[], h.ppp);
        h.click_at(highlights(&h, false)[0].center());
        h.settle();
        h.settle();
        Canvas::paint(&h).save(&dir.join(format!("{lang}-2-card.png")), &[], h.ppp);
        h.click("Reply to doc comment");
        h.type_text("Thanks @");
        h.settle();
        Canvas::paint(&h).save(&dir.join(format!("{lang}-2b-mention.png")), &[], h.ppp);
        h.key(egui::Key::Escape);
        h.app.doc_talk.reply.clear();
        h.app.doc_talk.open = None;
        h.settle();
        let line = h
            .painted_text("We will hold the launch if the error rate is above 1%.")
            .first()
            .map(|x| x.0)
            .unwrap();
        h.drag_by(
            pos2(line.left() + 4.0, line.center().y),
            pos2(line.left() + line.width() * 0.45, line.center().y),
        );
        Canvas::paint(&h).save(&dir.join(format!("{lang}-3-selected.png")), &[], h.ppp);
        h.click("Comment");
        h.type_text("Is 1% the right line?");
        h.settle();
        Canvas::paint(&h).save(&dir.join(format!("{lang}-4-new.png")), &[], h.ppp);
        h.click("Cancel doc comment");
        h.click("Add reaction to doc");
        h.settle();
        Canvas::paint(&h).save(&dir.join(format!("{lang}-5-emoji.png")), &[], h.ppp);
        crate::i18n::set_lang(crate::i18n::Lang::En);
    }
}

/// A duplicate starts with no comments or reactions: theirs were about the
/// original, and their ids are the original's.
#[test]
fn a_duplicate_has_no_comments_or_reactions() {
    let mut h = Ui1::new();
    let id = read_doc(&mut h, "Copy me");
    let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
    d.comments.push(DocComment {
        id: 7201,
        author: 2,
        quote: "Copy".into(),
        text: "Hm".into(),
        ts: now_ts(),
        ..Default::default()
    });
    d.reactions = vec![crate::model::Reaction {
        emoji: "x".into(),
        users: vec![2],
    }];
    let copy = h.app.duplicate_doc(id).unwrap();
    let c = doc(&h, copy);
    assert!(c.comments.is_empty() && c.reactions.is_empty());
    assert_eq!(doc(&h, id).comments.len(), 1);
}

/// A comment of mine on "10k", with someone's reply and one of mine, open.
fn open_thread(h: &mut Ui1) -> u64 {
    let id = read_doc(h, "Budget is 10k\n\nAnd a line to click on");
    let me = h.app.data.me;
    let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
    for (cid, author, text, reply_to) in [
        (7001, me, "Is that enough?", None),
        (7002, 2, "I think so", Some(7001)),
        (7003, me, "Fine then", Some(7001)),
    ] {
        d.comments.push(DocComment {
            id: cid,
            author,
            quote: if reply_to.is_none() { "10k" } else { "" }.into(),
            at: 10,
            text: text.into(),
            ts: now_ts() - 60,
            reply_to,
            ..Default::default()
        });
    }
    h.settle();
    let stretch = highlights(h, false);
    h.click_at(stretch[0].center());
    h.settle();
    assert_eq!(h.app.doc_talk.open, Some((id, 7001)));
    id
}

fn said(h: &Ui1, id: u64, cid: u64) -> (String, bool) {
    let c = doc(h, id).comments.iter().find(|c| c.id == cid).unwrap();
    (c.text.clone(), c.edited.is_some())
}

/// My comment and my reply can be changed on the card; someone else's
/// can't. Escape leaves one as it was, with the card still open.
#[test]
fn my_comment_and_reply_can_be_changed() {
    let mut h = Ui1::new();
    let id = open_thread(&mut h);
    h.click("Edit comment");
    assert!(h.has("Edit doc comment"));
    h.type_text(" Or 12k?");
    h.click("Save doc comment");
    assert_eq!(
        said(&h, id, 7001),
        ("Is that enough? Or 12k?".into(), true),
        "typed after what it said"
    );
    assert!(!h.has("Edit doc comment"));
    assert!(h.texts().iter().any(|t| t.ends_with("(edited)")));
    assert_eq!(
        doc(&h, id).comments[0].ts,
        doc(&h, id).comments[1].ts,
        "when it was written stays"
    );

    // the replies: mine only (the second), and Enter saves
    assert!(!h.has("Edit reply 1"), "not someone else's");
    h.click("Edit reply 2");
    h.type_text("!");
    h.key(egui::Key::Enter);
    h.settle();
    assert_eq!(said(&h, id, 7003), ("Fine then!".into(), true));
    assert_eq!(said(&h, id, 7002), ("I think so".into(), false));

    h.click("Edit comment");
    h.type_text(" no");
    h.key(egui::Key::Escape);
    h.settle();
    assert_eq!(said(&h, id, 7001).0, "Is that enough? Or 12k?");
    assert_eq!(h.app.doc_talk.open, Some((id, 7001)), "the card stays");
    assert!(!h.has("Edit doc comment"));
    // saved as it was: not "edited"
    h.click("Edit comment");
    h.click("Cancel editing");
    assert!(!h.has("Edit doc comment"));
    h.key(egui::Key::Escape);
    assert_eq!(h.app.doc_talk.open, None);
}

/// A click outside the card closes it; one inside it, or on another
/// comment's stretch, doesn't. A reply not sent is there again after.
#[test]
fn a_click_outside_the_comment_card_closes_it() {
    let mut h = Ui1::new();
    let id = open_thread(&mut h);
    h.click("Reply to doc comment");
    h.type_text("Half a rep");
    assert_eq!(h.app.doc_talk.open, Some((id, 7001)), "a click inside");
    let line = h.painted_text("And a line to click on")[0].0;
    h.click_at(line.center());
    h.settle();
    assert_eq!(h.app.doc_talk.open, None, "closed");
    assert!(!h.has("Reply to doc comment"));
    assert_eq!(doc(&h, id).comments.len(), 3, "nothing was sent");

    // on its stretch: open again, and open still after another click there
    let stretch = highlights(&h, false)[0].center();
    h.click_at(stretch);
    h.settle();
    assert_eq!(h.app.doc_talk.open, Some((id, 7001)));
    assert_eq!(h.app.doc_talk.reply, "Half a rep");
    h.click_at(stretch);
    h.settle();
    assert_eq!(h.app.doc_talk.open, Some((id, 7001)));

    // the list of comments too: its button opens and closes it, and a
    // click on the page closes it
    h.click("Doc comments");
    h.settle();
    assert_eq!(h.app.doc_talk.list, Some(id));
    h.click_at(line.center());
    h.settle();
    assert_eq!(h.app.doc_talk.list, None);

    // in Edit, with the click on the text
    h.click("Edit");
    h.click("Doc comments");
    assert_eq!(h.app.doc_talk.list, Some(id));
    let title = h.rect("Doc title");
    h.click_at(title.left_center() + vec2(20.0, 0.0));
    h.settle();
    assert_eq!(h.app.doc_talk.list, None);
}

fn popup_open(h: &Ui1) -> bool {
    h.ctx.memory(|m| m.any_popup_open())
}

/// Typing "@" in a reply lists the people; the one picked goes in as
/// "@name " and the reply keeps who it mentions, tinted on the card.
/// Escape closes the list, not the card. Changing my comment takes a
/// mention from the "@" button too.
#[test]
fn replies_and_changed_comments_mention_people_picked_from_the_list() {
    let mut h = Ui1::new();
    let id = open_thread(&mut h);
    h.click("Reply to doc comment");
    h.type_text("ask @");
    assert!(popup_open(&h), "the people list opens");
    h.type_text("Sa");
    h.click("Sam Lee");
    assert_eq!(h.app.doc_talk.reply, "ask @Sam Lee ");
    assert_eq!(h.app.doc_talk.open, Some((id, 7001)), "the card stays");
    h.type_text("too");
    h.key(egui::Key::Enter);
    h.settle();
    let d = doc(&h, id);
    let r = d.comments.last().unwrap();
    assert_eq!(r.text, "ask @Sam Lee too");
    assert_eq!(r.mentions, vec![3]);
    assert_eq!(r.reply_to, Some(7001));
    // shown tinted, as a mention of its own
    let (fg, _) = h.app.t().mention();
    let mut tinted = false;
    each_shape(&h.shapes, |s, _| {
        if let egui::Shape::Text(t) = s {
            tinted |= t.galley.job.sections.iter().any(|sec| {
                sec.format.color == fg && &t.galley.job.text[sec.byte_range.clone()] == "@Sam Lee"
            });
        }
    });
    assert!(tinted, "the mention stands out");

    // Escape with the list open closes the list only
    h.type_text("@");
    assert!(popup_open(&h));
    h.key(egui::Key::Escape);
    h.settle();
    assert!(!popup_open(&h));
    assert_eq!(h.app.doc_talk.open, Some((id, 7001)));
    h.app.doc_talk.reply.clear();

    // my comment, changed to mention Jordan from the "@" button
    h.click("Edit comment");
    h.click("Mention someone");
    assert!(popup_open(&h));
    h.click("Jordan Park");
    assert!(h.app.doc_talk.open.is_some(), "picking keeps the card");
    h.click("Save doc comment");
    let c = doc(&h, id).comments.iter().find(|c| c.id == 7001).unwrap();
    assert_eq!(c.text, "Is that enough? @Jordan Park");
    assert_eq!(c.mentions, vec![4]);
    assert!(c.edited.is_some());
}

/// A new comment takes mentions too.
#[test]
fn a_new_comment_mentions_the_person_picked() {
    let mut h = Ui1::new();
    let id = h.new_doc_focused();
    h.type_text("Ship it Friday");
    for _ in 0.."Friday".len() {
        h.key_with(egui::Key::ArrowLeft, egui::Modifiers::SHIFT);
    }
    h.settle();
    h.click("Comment");
    h.type_text("@Al");
    h.click("Alex Kim");
    h.type_text("is this ok?");
    h.click("Post doc comment");
    let c = &doc(&h, id).comments[0];
    assert_eq!(c.text, "@Alex Kim is this ok?");
    assert_eq!(c.mentions, vec![2]);
}

/// Up, Down and Enter pick from a comment box's @ list; Enter does not post
/// the comment while the list is open.
#[test]
fn arrow_keys_and_enter_pick_from_a_comments_at_list() {
    let mut h = Ui1::new();
    let id = h.new_doc_focused();
    h.type_text("Ship it Friday");
    for _ in 0.."Friday".len() {
        h.key_with(egui::Key::ArrowLeft, egui::Modifiers::SHIFT);
    }
    h.settle();
    h.click("Comment");
    h.type_text("@");
    h.key(egui::Key::ArrowDown);
    h.key(egui::Key::ArrowUp);
    h.key(egui::Key::ArrowDown);
    h.key(egui::Key::Enter);
    assert!(
        doc(&h, id).comments.is_empty(),
        "Enter picked, it did not post"
    );
    h.type_text("ok?");
    h.click("Post doc comment");
    let c = &doc(&h, id).comments[0];
    assert_eq!(c.mentions.len(), 1);
    let name = h
        .app
        .data
        .member(c.mentions[0])
        .unwrap()
        .shown()
        .to_string();
    assert_eq!(c.text, format!("@{} ok?", name));
}
