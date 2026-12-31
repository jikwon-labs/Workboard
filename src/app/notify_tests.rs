// Notification tests: a teammate's change lands in the data (as it does when
// the team's changes are merged in), then `notify_scan` / `notify_clock`
// decide what to announce. `notify_rt.sent` records every announcement.

use super::notify::Kind;
use super::tests::channel_id;
use super::*;
use crate::app::nav::InboxTab;

fn app() -> App {
    let mut a = super::tests::app();
    a.notify_scan(); // the first look only remembers what is there
    a.notify_rt.sent.clear();
    a
}

fn msg(id: u64, author: u64, text: &str, ts: i64) -> Message {
    serde_json::from_value(serde_json::json!({"id": id, "author": author, "text": text, "ts": ts}))
        .unwrap()
}

fn dm_with_alex(a: &App) -> u64 {
    a.data
        .channels
        .iter()
        .find(|c| c.kind == ChannelKind::Direct && c.members == vec![1, 2])
        .unwrap()
        .id
}

fn post(a: &mut App, ch: u64, author: u64, text: &str) -> u64 {
    let id = a.data.new_id();
    let m = msg(id, author, text, now_ts());
    a.data
        .channels
        .iter_mut()
        .find(|c| c.id == ch)
        .unwrap()
        .messages
        .push(m);
    id
}

fn kinds(a: &App) -> Vec<Kind> {
    a.notify_rt.sent.iter().map(|n| n.kind).collect()
}

fn my_task(a: &mut App, name: &str) -> u64 {
    let list = a.data.first_list().unwrap();
    a.apply(Action::Add {
        list,
        name: name.into(),
        status: None,
        priority: 0,
        assignees: vec![1],
        due: None,
        parent: None,
        open: false,
    });
    a.data.tasks.iter().find(|t| t.name == name).unwrap().id
}

fn teammate_line(a: &mut App, task: u64, author: u64, text: &str, comment: bool) {
    let t = a.data.tasks.iter_mut().find(|t| t.id == task).unwrap();
    t.activity.push(Activity {
        ts: now_ts(),
        author,
        text: text.into(),
        comment,
        ..Default::default()
    });
}

#[test]
fn what_was_there_at_the_start_is_not_news() {
    let a = app();
    assert!(a.notify_rt.sent.is_empty());
    assert!(a.notify_rt.seeded);
}

#[test]
fn a_direct_message_is_announced_once_and_opens_the_conversation() {
    let mut a = app();
    let dm = dm_with_alex(&a);
    post(&mut a, dm, 2, "Can you look at the draft?");
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Direct]);
    let n = a.notify_rt.sent[0].clone();
    assert_eq!(n.title, "Alex Kim");
    assert_eq!(n.body, "Can you look at the draft?");
    assert_eq!(n.target, format!("chat:{}", dm));
    a.notify_scan();
    assert_eq!(a.notify_rt.sent.len(), 1, "announced once");
    // the toast opens it
    assert!(a
        .toast
        .as_ref()
        .unwrap()
        .0
        .contains("Can you look at the draft?"));
    let target = n.target.clone();
    a.open_target(&target);
    assert_eq!(a.section, Section::Chat);
    assert_eq!(a.chat.open, Some(dm));
}

#[test]
fn my_own_messages_are_never_news() {
    let mut a = app();
    let dm = dm_with_alex(&a);
    post(&mut a, dm, 1, "Note to self");
    a.notify_scan();
    assert!(a.notify_rt.sent.is_empty());
}

/// What a bot posted for me (a webhook I set up, the notes of a huddle I
/// recorded) is somebody else's message: told, unread and in the Inbox by
/// the same choices as a person's.
#[test]
fn what_a_bot_posted_for_me_is_news_like_anyone_elses() {
    let mut a = app();
    a.notify_scan();
    let me = a.data.me;
    let by_bot = |a: &mut App, ch: u64, text: &str, bot: Option<&str>| {
        let id = post(a, ch, me, text);
        let c = a.data.channels.iter_mut().find(|c| c.id == ch).unwrap();
        let m = c.messages.iter_mut().find(|m| m.id == id).unwrap();
        m.bot = bot.map(str::to_string);
        m.workboard_bot = bot.is_none();
        id
    };
    let unread = |a: &App, ch: u64| {
        let c = a.data.channels.iter().find(|c| c.id == ch).unwrap();
        a.unread_here(c)
    };
    let dm = dm_with_alex(&a);
    let g = channel_id(&a, "general");
    let (dm0, g0) = (unread(&a, dm), unread(&a, g));
    by_bot(&mut a, dm, "The notes are ready", None);
    by_bot(&mut a, g, "@Me the build failed", Some("CI"));
    // a channel tells mentions only by default, a bot's too
    by_bot(&mut a, g, "Build passed", Some("CI"));
    post(&mut a, g, me, "@Me my own words");
    a.data_changed();
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Direct, Kind::Mention]);
    assert_eq!(a.notify_rt.sent[0].title, a.data.bot_name());
    assert_eq!(a.notify_rt.sent[1].title, "CI mentioned you in #general");
    assert_eq!((unread(&a, dm) - dm0, unread(&a, g) - g0), (1, 2));
    let rows = a.inbox_items();
    let row = rows.iter().find(|r| r.bot.is_some()).unwrap();
    assert_eq!(row.bot.as_deref(), Some("CI"));
    let line = a.inbox_line(
        row.author,
        row.bot.as_deref(),
        &row.text,
        true,
        row.src,
        true,
    );
    assert!(line.starts_with("CI mentioned you"), "{line}");
    // a muted channel stays quiet
    a.data.extra.notify.set_channel_mode(g, "nothing");
    by_bot(&mut a, g, "@Me again", Some("CI"));
    a.data_changed();
    a.notify_scan();
    assert_eq!(kinds(&a).len(), 2);
}

#[test]
fn channels_notify_mentions_by_default_and_follow_their_bell() {
    let mut a = app();
    let g = channel_id(&a, "general");
    post(&mut a, g, 3, "Lunch at noon");
    a.notify_scan();
    assert!(
        a.notify_rt.sent.is_empty(),
        "plain channel messages are quiet by default"
    );
    post(&mut a, g, 3, "@Me can you check this?");
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Mention]);
    // every message
    a.data.extra.notify.set_channel_mode(g, "all");
    post(&mut a, g, 4, "New build is up");
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Mention, Kind::Channel]);
    assert_eq!(a.notify_rt.sent[1].title, "Jordan Park in # general");
    // nothing at all, not even mentions
    a.data.extra.notify.set_channel_mode(g, "nothing");
    post(&mut a, g, 4, "@Me ping");
    a.notify_scan();
    assert_eq!(a.notify_rt.sent.len(), 2);
    // back to the default: the channel no longer stands apart
    a.data.extra.notify.set_channel_mode(g, "mentions");
    assert!(a.data.extra.notify.channel_modes.is_empty());
}

#[test]
fn a_reply_in_my_thread_is_announced_with_the_thread() {
    let mut a = app();
    let g = channel_id(&a, "general");
    let mine = post(&mut a, g, 1, "Who has the slides?");
    a.notify_scan();
    let rid = a.data.new_id();
    let r = msg(rid, 2, "I do", now_ts());
    a.data
        .channels
        .iter_mut()
        .find(|c| c.id == g)
        .unwrap()
        .messages
        .iter_mut()
        .find(|m| m.id == mine)
        .unwrap()
        .replies
        .push(r);
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Reply]);
    assert_eq!(a.notify_rt.sent[0].target, format!("chat:{}:{}", g, mine));
}

/// A teammate's reply under my whiteboard comment is announced, opens the
/// board with the comment, and lands in the Inbox; a reply under someone
/// else's comment I never wrote in is not for me.
#[test]
fn a_reply_to_my_whiteboard_comment_is_announced_and_opens_it() {
    let mut a = app();
    let me = a.data.me;
    a.new_whiteboard();
    let wid = a.sweep.wb.open.unwrap();
    let (mine, theirs) = (a.data.new_id(), a.data.new_id());
    let wb = a
        .data
        .extra
        .whiteboards
        .iter_mut()
        .find(|w| w.id == wid)
        .unwrap();
    for (id, author) in [(mine, me), (theirs, 3)] {
        wb.comments.push(crate::model::WbComment {
            id,
            author,
            pos: [10.0, 10.0],
            text: "Look".into(),
            ts: now_ts(),
            ..Default::default()
        });
    }
    a.notify_scan();
    a.notify_rt.sent.clear();
    let reply = |a: &mut App, c: u64, author: u64, text: &str| {
        let id = a.data.new_id();
        a.data
            .extra
            .whiteboards
            .iter_mut()
            .find(|w| w.id == wid)
            .unwrap()
            .comments
            .iter_mut()
            .find(|x| x.id == c)
            .unwrap()
            .replies
            .push(crate::model::WbReply {
                id,
                author,
                text: text.into(),
                ts: now_ts(),
            });
        a.data_changed();
        id
    };
    let badge = a.inbox_badge();
    reply(&mut a, theirs, 2, "Not for me");
    let rid = reply(&mut a, mine, 2, "Done");
    a.section = Section::People;
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Reply]);
    let n = &a.notify_rt.sent[0];
    assert_eq!(n.target, format!("wb:{}:{}", wid, mine));
    assert!(n.title.contains("replied to your comment"), "{}", n.title);
    let key = crate::app::nav::board_reply_key(wid, rid);
    let row = a
        .inbox_items()
        .iter()
        .find(|i| i.key == key)
        .cloned()
        .expect("an Inbox row");
    assert_eq!(row.tab, InboxTab::Primary);
    assert_eq!(
        a.inbox_items()
            .iter()
            .filter(|i| i.key.starts_with("wb:"))
            .count(),
        1
    );
    assert_eq!(a.inbox_badge(), badge + 1);
    // the notice opens the board with the comment, and that reads it
    a.open_target(&n.target.clone());
    assert_eq!(a.section, Section::Whiteboards);
    assert_eq!(a.sweep.wb.talk.open, Some((wid, mine)));
    assert!(a.data.extra.replies_read.contains(&key));
    assert_eq!(a.inbox_badge(), badge);
    // once I replied under theirs, the next reply there is for me too
    reply(&mut a, theirs, me, "Me too");
    reply(&mut a, theirs, 2, "Thanks");
    a.section = Section::People;
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Reply, Kind::Reply]);
}

/// A teammate's comment on the text of my doc is announced, lands in the
/// Inbox and opens the doc with the comment; a reply under a comment I
/// wrote on someone else's doc reaches me too, and the comments setting
/// turns both off.
#[test]
fn a_comment_on_my_doc_is_announced_and_opens_it() {
    let mut a = app();
    let me = a.data.me;
    a.new_doc(None);
    let mine = a.doc_open.unwrap();
    a.new_doc(None);
    let theirs = a.doc_open.unwrap();
    for d in a.data.docs.iter_mut() {
        if d.id == mine {
            d.title = "Roadmap".into();
            d.body = "Q3 goals".into();
        }
        if d.id == theirs {
            d.owner = 3;
        }
    }
    a.notify_scan();
    a.notify_rt.sent.clear();
    let add = |a: &mut App, doc: u64, author: u64, reply_to: Option<u64>, text: &str| {
        let id = a.data.new_id();
        let d = a.data.docs.iter_mut().find(|d| d.id == doc).unwrap();
        d.comments.push(crate::model::DocComment {
            id,
            author,
            quote: if reply_to.is_none() {
                "Q3".into()
            } else {
                String::new()
            },
            text: text.into(),
            ts: now_ts(),
            reply_to,
            ..Default::default()
        });
        a.data_changed();
        id
    };
    let badge = a.inbox_badge();
    // on someone else's doc, by someone else: not for me
    let other = add(&mut a, theirs, 2, None, "Not mine");
    let c = add(&mut a, mine, 2, None, "Is Q3 too soon?");
    a.section = Section::People;
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Comment]);
    let n = &a.notify_rt.sent[0];
    assert_eq!(n.target, format!("doc:{}:{}", mine, c));
    assert!(n.title.contains("commented on Roadmap"), "{}", n.title);
    let key = crate::app::nav::doc_comment_key(mine, c);
    let row = a
        .inbox_items()
        .iter()
        .find(|i| i.key == key)
        .cloned()
        .expect("an Inbox row");
    assert_eq!(row.tab, InboxTab::Primary);
    assert_eq!(a.inbox_badge(), badge + 1);
    // the notice opens the doc with the comment, and that reads it
    a.open_target(&n.target.clone());
    assert_eq!(a.section, Section::Docs);
    assert_eq!(a.doc_open, Some(mine));
    assert_eq!(a.doc_talk.open, Some((mine, c)));
    assert!(a.data.extra.replies_read.contains(&key));
    assert_eq!(a.inbox_badge(), badge);
    // a reply under my comment on their doc reaches me
    let my = add(&mut a, theirs, me, Some(other), "Me neither");
    let _ = my;
    add(&mut a, theirs, 3, Some(other), "Fixed it");
    a.section = Section::People;
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Comment, Kind::Comment]);
    assert!(
        a.notify_rt.sent[1]
            .title
            .contains("replied to a comment on"),
        "{}",
        a.notify_rt.sent[1].title
    );
    assert_eq!(
        a.notify_rt.sent[1].target,
        format!("doc:{}:{}", theirs, other)
    );
    // with comments turned off, none
    a.data.extra.notify.comments = false;
    add(&mut a, mine, 2, Some(c), "Any news?");
    a.notify_scan();
    assert_eq!(a.notify_rt.sent.len(), 2);
}

/// A doc comment or reply that @mentions me reaches me as a mention, on a
/// doc that isn't mine and in a thread I'm not in; the mentions setting
/// turns it off.
#[test]
fn a_doc_comment_that_mentions_me_is_announced() {
    let mut a = app();
    let me = a.data.me;
    a.new_doc(None);
    let did = a.doc_open.unwrap();
    {
        let d = a.data.docs.iter_mut().find(|d| d.id == did).unwrap();
        d.title = "Roadmap".into();
        d.body = "Q3 goals".into();
        d.owner = 3;
    }
    a.notify_scan();
    a.notify_rt.sent.clear();
    let add = |a: &mut App, reply_to: Option<u64>, text: &str, mentions: Vec<u64>| {
        let id = a.data.new_id();
        let d = a.data.docs.iter_mut().find(|d| d.id == did).unwrap();
        d.comments.push(crate::model::DocComment {
            id,
            author: 2,
            quote: if reply_to.is_none() {
                "Q3".into()
            } else {
                String::new()
            },
            text: text.into(),
            ts: now_ts(),
            reply_to,
            mentions,
            ..Default::default()
        });
        a.data_changed();
        id
    };
    let c = add(&mut a, None, "@Me can you own this?", vec![me]);
    a.section = Section::People;
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Mention]);
    let n = &a.notify_rt.sent[0];
    assert!(n.title.contains("mentioned you in Roadmap"), "{}", n.title);
    assert_eq!(n.target, format!("doc:{}:{}", did, c));
    let key = crate::app::nav::doc_comment_key(did, c);
    let row = a
        .inbox_items()
        .iter()
        .find(|i| i.key == key)
        .cloned()
        .expect("an Inbox row");
    assert!(row.mention);
    assert_eq!(row.tab, InboxTab::Primary);
    // a reply naming someone else doesn't; one naming me does, by the
    // comment it is under
    add(&mut a, Some(c), "@Sam Lee too", vec![3]);
    let r = add(&mut a, Some(c), "thanks @Me", vec![me]);
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Mention, Kind::Mention]);
    assert_eq!(a.notify_rt.sent[1].target, format!("doc:{}:{}", did, c));
    assert!(a
        .inbox_items()
        .iter()
        .any(|i| i.key == crate::app::nav::doc_comment_key(did, r) && i.mention));
    // with mentions turned off, none
    a.data.extra.notify.mentions = false;
    add(&mut a, Some(c), "@Me again", vec![me]);
    a.notify_scan();
    assert_eq!(a.notify_rt.sent.len(), 2);
}

/// A huddle started where I already am on my phone (the server's list of
/// huddles says so) doesn't ring the Mac; one elsewhere still does.
#[test]
fn a_huddle_i_am_in_on_my_phone_does_not_ring() {
    let mut a = app();
    let dm = dm_with_alex(&a);
    let me = a.data.me;
    a.sync_rt.calls = Some(vec![wb_net::LiveCall {
        channel: Some(dm),
        members: vec![me, 2],
    }]);
    let id = post(&mut a, dm, 2, "Started a huddle");
    let call_of = |a: &mut App, id: u64| {
        a.data
            .channels
            .iter_mut()
            .find(|c| c.id == dm)
            .unwrap()
            .messages
            .iter_mut()
            .find(|m| m.id == id)
            .unwrap()
            .call = Some(format!("workboard-huddle:{}", dm));
    };
    call_of(&mut a, id);
    a.notify_scan();
    assert!(a.notify_rt.sent.is_empty(), "no ring while I'm in it");
    // I left on the phone: the next one rings
    a.sync_rt.calls = Some(vec![]);
    let id = post(&mut a, dm, 2, "Started a huddle");
    call_of(&mut a, id);
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Huddle]);
}

#[test]
fn a_huddle_rings_but_an_old_one_does_not() {
    let mut a = app();
    let dm = dm_with_alex(&a);
    let id = post(&mut a, dm, 2, "Started a huddle");
    a.data
        .channels
        .iter_mut()
        .find(|c| c.id == dm)
        .unwrap()
        .messages
        .iter_mut()
        .find(|m| m.id == id)
        .unwrap()
        .call = Some(format!("workboard-huddle:{}", dm));
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Huddle]);
    assert_eq!(a.notify_rt.sent[0].title, "Alex Kim started a huddle");
    assert_eq!(a.notify_rt.sent[0].body, "Join from the conversation");
    // one from ten minutes ago is probably over
    let old = a.data.new_id();
    let mut m = msg(old, 2, "Started a huddle", now_ts() - 600);
    m.call = Some(format!("workboard-huddle:{}", dm));
    a.data
        .channels
        .iter_mut()
        .find(|c| c.id == dm)
        .unwrap()
        .messages
        .push(m);
    a.notify_scan();
    assert_eq!(a.notify_rt.sent.len(), 1);
}

#[test]
fn assignments_comments_and_changes_on_my_tasks() {
    let mut a = app();
    let id = my_task(&mut a, "Ship the site");
    a.notify_scan();
    a.notify_rt.sent.clear();
    // Alex assigns, comments, changes the status
    let list = a.data.first_list().unwrap();
    a.apply(Action::Add {
        list,
        name: "For me".into(),
        status: None,
        priority: 0,
        assignees: vec![],
        due: None,
        parent: None,
        open: false,
    });
    let other = a.data.tasks.iter().find(|t| t.name == "For me").unwrap().id;
    teammate_line(&mut a, other, 2, "assigned to Me", false);
    teammate_line(&mut a, id, 2, "Looks good to me", true);
    teammate_line(
        &mut a,
        id,
        2,
        "changed status from TO DO to IN PROGRESS",
        false,
    );
    teammate_line(&mut a, id, 2, "added tag web", false);
    a.notify_scan();
    let k = kinds(&a);
    assert!(k.contains(&Kind::Assigned), "{:?}", k);
    assert!(k.contains(&Kind::Comment), "{:?}", k);
    assert!(k.contains(&Kind::TaskChange), "{:?}", k);
    assert_eq!(k.len(), 3, "a new tag is not worth a notice: {:?}", k);
    let change = a
        .notify_rt
        .sent
        .iter()
        .find(|n| n.kind == Kind::TaskChange)
        .unwrap();
    assert_eq!(change.title, "Ship the site");
    assert_eq!(
        change.body,
        "Alex Kim changed status from TO DO to IN PROGRESS"
    );
    assert_eq!(change.target, format!("task:{}", id));
    // and the kinds can be turned off
    a.notify_rt.sent.clear();
    a.data.extra.notify.task_changes = false;
    teammate_line(&mut a, id, 3, "changed due date to Dec 1", false);
    a.notify_scan();
    assert!(a.notify_rt.sent.is_empty());
}

#[test]
fn a_task_whose_updates_i_turned_off_stays_quiet() {
    let mut a = app();
    let id = my_task(&mut a, "Ship the site");
    a.data
        .tasks
        .iter_mut()
        .find(|t| t.id == id)
        .unwrap()
        .set_watching(1, false);
    a.notify_scan();
    a.notify_rt.sent.clear();
    teammate_line(&mut a, id, 2, "Looks good to me", true);
    teammate_line(&mut a, id, 2, "changed due date to Dec 1", false);
    a.notify_scan();
    assert!(a.notify_rt.sent.is_empty(), "{:?}", kinds(&a));
    // a mention still reaches me
    teammate_line(&mut a, id, 2, "@Me can you check?", true);
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Mention]);
    // a teammate's task I chose to watch tells me
    a.notify_rt.sent.clear();
    let theirs = a.data.tasks.iter().find(|t| !t.watched_by(1)).unwrap().id;
    a.data
        .tasks
        .iter_mut()
        .find(|t| t.id == theirs)
        .unwrap()
        .set_watching(1, true);
    teammate_line(&mut a, theirs, 2, "Started on it", true);
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Comment]);
}

#[test]
fn paused_notifications_announce_nothing() {
    let mut a = app();
    a.data.extra.muted_until = now_ts() + 3600;
    let dm = dm_with_alex(&a);
    post(&mut a, dm, 2, "hello?");
    a.notify_scan();
    assert!(a.notify_rt.sent.is_empty());
}

#[test]
fn the_quiet_hours_announce_nothing_but_keep_the_counts() {
    let mut a = app();
    // all day, every day: it is always the quiet hours
    let n = &mut a.data.extra.notify;
    (n.quiet, n.quiet_from, n.quiet_to, n.quiet_days) =
        (true, "00:00".into(), "23:59".into(), 0x7f);
    let dm = dm_with_alex(&a);
    post(&mut a, dm, 2, "hello?");
    a.notify_scan();
    assert!(a.notify_rt.sent.is_empty());
    assert!(a.notify_paused());
    assert!(a.dock_count() > 0, "the Dock count stays");
    a.data.extra.muted_until = now_ts() + 3600;
    assert!(a.dock_count() > 0, "also when muted by hand");
    a.data.extra.muted_until = 0;
    let (inbox, chat) = a.rail_unread(true);
    assert!(inbox + chat > 0, "the rail's counts stay");
    // no day picked: never
    a.data.extra.notify.quiet_days = 0;
    assert!(!a.notify_paused());
    post(&mut a, dm, 2, "still there?");
    a.notify_scan();
    assert_eq!(a.notify_rt.sent.len(), 1);
}

#[test]
fn what_i_am_looking_at_is_not_announced() {
    let mut a = app();
    let dm = dm_with_alex(&a);
    a.open_chat_at(dm, None);
    post(&mut a, dm, 2, "you're here");
    a.notify_scan();
    assert!(a.notify_rt.sent.is_empty());
    // with the window in the background it is
    a.notify_rt.away = true;
    post(&mut a, dm, 2, "still there?");
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Direct]);
}

#[test]
fn a_big_batch_becomes_one_summary() {
    let mut a = app();
    let dm = dm_with_alex(&a);
    for i in 0..6 {
        post(&mut a, dm, 2, &format!("message {}", i));
    }
    a.notify_scan();
    assert_eq!(a.notify_rt.sent.len(), 1);
    assert_eq!(a.notify_rt.sent[0].title, "6 new notifications");
    assert_eq!(a.notify_rt.sent[0].target, "inbox");
}

#[test]
fn stale_news_from_long_ago_is_skipped() {
    let mut a = app();
    let dm = dm_with_alex(&a);
    let id = a.data.new_id();
    a.data
        .channels
        .iter_mut()
        .find(|c| c.id == dm)
        .unwrap()
        .messages
        .push(msg(id, 2, "from last week", now_ts() - 7 * 86400));
    a.notify_scan();
    assert!(a.notify_rt.sent.is_empty());
}

fn at(d: NaiveDate, hh: u32, mm: u32) -> i64 {
    d.and_hms_opt(hh, mm, 0)
        .unwrap()
        .and_local_timezone(chrono::Local)
        .earliest()
        .unwrap()
        .timestamp()
}

#[test]
fn tasks_due_today_are_announced_once_a_day_at_the_chosen_time() {
    let mut a = app();
    let day = today();
    // only the tasks made here are mine
    a.data
        .tasks
        .iter_mut()
        .for_each(|t| t.assignees.retain(|m| *m != 1));
    let id = my_task(&mut a, "File taxes");
    a.data.tasks.iter_mut().find(|t| t.id == id).unwrap().due = Some(day);
    let late = my_task(&mut a, "Send invoice");
    a.data.tasks.iter_mut().find(|t| t.id == late).unwrap().due = Some(day - Duration::days(2));
    a.notify_clock(at(day, 8, 30));
    assert!(a.notify_rt.sent.is_empty(), "not before 9:00");
    a.notify_clock(at(day, 9, 1));
    assert_eq!(kinds(&a), vec![Kind::Due]);
    assert_eq!(a.notify_rt.sent[0].title, "1 due today, 1 overdue");
    assert_eq!(a.notify_rt.sent[0].target, "today");
    a.notify_clock(at(day, 15, 0));
    assert_eq!(a.notify_rt.sent.len(), 1, "once a day");
    // another time of day
    let mut b = app();
    b.data
        .tasks
        .iter_mut()
        .for_each(|t| t.assignees.retain(|m| *m != 1));
    b.data.extra.notify.due_time = "07:30".into();
    let id = my_task(&mut b, "Early");
    b.data.tasks.iter_mut().find(|t| t.id == id).unwrap().due = Some(day);
    b.notify_clock(at(day, 7, 45));
    assert_eq!(kinds(&b), vec![Kind::Due]);
}

#[test]
fn a_meeting_is_announced_shortly_before_it_starts() {
    let mut a = app();
    let day = today();
    a.data.extra.meetings.clear();
    a.data.extra.notify.due = false;
    let id = a.data.new_id();
    a.data.extra.meetings.push(Meeting {
        id,
        title: "Standup".into(),
        date: day,
        time: "14:00".into(),
        attendees: vec![1, 2],
        agenda: String::new(),
        notes: String::new(),
        ..Default::default()
    });
    a.notify_clock(at(day, 13, 40));
    assert!(a.notify_rt.sent.is_empty());
    a.notify_clock(at(day, 13, 52));
    assert_eq!(kinds(&a), vec![Kind::Meeting]);
    assert_eq!(a.notify_rt.sent[0].title, "Standup starts in 8 minutes");
    assert_eq!(a.notify_rt.sent[0].target, format!("meeting:{}", id));
    a.notify_clock(at(day, 13, 55));
    assert_eq!(a.notify_rt.sent.len(), 1);
    // a meeting I'm not in is not mine
    let other = a.data.new_id();
    a.data.extra.meetings.push(Meeting {
        id: other,
        title: "Sales".into(),
        date: day,
        time: "14:05".into(),
        attendees: vec![3],
        agenda: String::new(),
        notes: String::new(),
        ..Default::default()
    });
    a.notify_clock(at(day, 14, 0));
    assert_eq!(a.notify_rt.sent.len(), 1);
}

#[test]
fn a_goal_due_tomorrow_is_announced() {
    let mut a = app();
    let day = today();
    a.data.extra.goals.clear();
    a.data.extra.notify.due = false;
    let id = a.data.new_id();
    a.data.extra.goals.push(Goal {
        id,
        name: "Launch".into(),
        color: [0, 0, 0],
        due: Some(day + Duration::days(1)),
        owner: 1,
        targets: vec![GoalTarget {
            id: 0,
            name: "Done".into(),
            kind: TargetKind::TrueFalse { done: false },
        }],
        ..Default::default()
    });
    a.notify_clock(at(day, 10, 0));
    assert_eq!(kinds(&a), vec![Kind::Goal]);
    assert_eq!(a.notify_rt.sent[0].title, "Goal due tomorrow: Launch");
    a.notify_clock(at(day, 11, 0));
    assert_eq!(a.notify_rt.sent.len(), 1);
}

#[test]
fn owners_hear_when_someone_joins() {
    let mut a = app();
    let id = a.data.new_id();
    a.data.members.push(Member {
        id,
        name: "Riley".into(),
        invited: true,
        ..Default::default()
    });
    a.notify_scan();
    assert!(a.notify_rt.sent.is_empty(), "invited, not joined yet");
    a.data
        .members
        .iter_mut()
        .find(|m| m.id == id)
        .unwrap()
        .invited = false;
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Member]);
    // a plain member doesn't
    let mut b = app();
    b.data.members.iter_mut().find(|m| m.id == 1).unwrap().role = MemberRole::Member;
    let id = b.data.new_id();
    b.data.members.push(Member {
        id,
        name: "Kai".into(),
        ..Default::default()
    });
    b.notify_scan();
    assert!(b.notify_rt.sent.is_empty());
}

#[test]
fn a_form_answer_is_logged_and_tells_the_forms_owner() {
    let mut a = app();
    let list = a.data.first_list().unwrap();
    let fid = a.data.new_id();
    a.data.extra.forms.push(Form {
        id: fid,
        name: "Bug report".into(),
        list_id: list,
        description: String::new(),
        fields: vec![],
        owner: 1,
        ..Default::default()
    });
    // the submit button leaves this line on the new task
    a.pending.log = Some("submitted the form Bug report".into());
    a.apply(Action::Add {
        list,
        name: "Crash on start".into(),
        status: None,
        priority: 0,
        assignees: vec![],
        due: None,
        parent: None,
        open: false,
    });
    let t = a
        .data
        .tasks
        .iter()
        .find(|t| t.name == "Crash on start")
        .unwrap();
    assert!(t
        .activity
        .iter()
        .any(|x| x.text == "submitted the form Bug report"));
    a.notify_scan();
    assert!(a.notify_rt.sent.is_empty(), "my own answer");
    // a teammate's answer
    a.apply(Action::Add {
        list,
        name: "Login fails".into(),
        status: None,
        priority: 0,
        assignees: vec![],
        due: None,
        parent: None,
        open: false,
    });
    let tid = a
        .data
        .tasks
        .iter()
        .find(|t| t.name == "Login fails")
        .unwrap()
        .id;
    teammate_line(&mut a, tid, 3, "submitted the form Bug report", false);
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Form]);
    assert_eq!(a.notify_rt.sent[0].title, "New answer to Bug report");
    assert_eq!(a.notify_rt.sent[0].body, "Sam Lee answered: Login fails");
}

#[test]
fn a_dropped_server_connection_is_announced_after_a_while_and_when_back() {
    let mut a = app();
    a.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "d".into(),
        tag: 1,
        server: Some("macmini".into()),
    });
    let t0 = now_ts();
    a.sync_rt.net_status = Some(wb_net::Status::Connected);
    a.notify_connection(t0);
    a.sync_rt.net_status = Some(wb_net::Status::Reconnecting("timed out".into()));
    a.notify_connection(t0 + 1);
    a.notify_connection(t0 + 10);
    assert!(
        a.notify_rt.sent.is_empty(),
        "a short drop is not worth a notice"
    );
    a.notify_connection(t0 + 40);
    assert_eq!(kinds(&a), vec![Kind::Connection]);
    a.sync_rt.net_status = Some(wb_net::Status::Connected);
    a.notify_connection(t0 + 50);
    assert_eq!(a.notify_rt.sent.len(), 2);
    assert_eq!(
        a.notify_rt.sent[1].title,
        "Connected to the team server again"
    );
    // a short drop and back says nothing
    a.sync_rt.net_status = Some(wb_net::Status::Reconnecting("x".into()));
    a.notify_connection(t0 + 60);
    a.sync_rt.net_status = Some(wb_net::Status::Connected);
    a.notify_connection(t0 + 65);
    assert_eq!(a.notify_rt.sent.len(), 2);
}

/// The connection lost (or told lost) is the open workspace's: after
/// another one opens, its first connect isn't "connected again", and a drop
/// just before the switch doesn't count towards the next one's.
#[test]
fn another_workspace_starts_the_connection_notices_over() {
    let mut a = app();
    a.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "d".into(),
        tag: 1,
        server: Some("macmini".into()),
    });
    let t0 = now_ts();
    a.sync_rt.net_status = Some(wb_net::Status::Reconnecting("timed out".into()));
    a.notify_connection(t0);
    a.notify_connection(t0 + 40);
    assert_eq!(kinds(&a), vec![Kind::Connection], "told lost");
    a.notify_rt.another_workspace();
    a.sync_rt.net_status = Some(wb_net::Status::Connected);
    a.notify_connection(t0 + 50);
    assert_eq!(a.notify_rt.sent.len(), 1, "no \"connected again\" there");
    a.sync_rt.net_status = Some(wb_net::Status::Reconnecting("x".into()));
    a.notify_connection(t0 + 60);
    a.notify_rt.another_workspace();
    a.notify_connection(t0 + 95);
    assert_eq!(a.notify_rt.sent.len(), 1, "down only since the switch");
}

#[test]
fn reactions_are_off_until_turned_on() {
    let mut a = app();
    let g = channel_id(&a, "general");
    let mine = post(&mut a, g, 1, "Shipped!");
    a.notify_scan();
    let react = |a: &mut App, user: u64, emoji: &str| {
        let m = a
            .data
            .channels
            .iter_mut()
            .find(|c| c.id == g)
            .unwrap()
            .messages
            .iter_mut()
            .find(|m| m.id == mine)
            .unwrap();
        m.reactions.push(Reaction {
            emoji: emoji.into(),
            users: vec![user],
        });
    };
    react(&mut a, 2, "\u{1F389}");
    a.notify_scan();
    assert!(a.notify_rt.sent.is_empty());
    a.data.extra.notify.reactions = true;
    a.notify_scan(); // the earlier reaction was already seen
    assert!(a.notify_rt.sent.is_empty());
    react(&mut a, 3, "\u{1F44D}");
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Reaction]);
    assert_eq!(
        a.notify_rt.sent[0].title,
        "Sam Lee reacted \u{1F44D} to your message"
    );
}

#[test]
fn reminders_go_through_notifications_and_open_their_task() {
    let mut a = app();
    let id = my_task(&mut a, "Call the bank");
    let rid = a.data.new_id();
    a.data.extra.reminders.push(Reminder {
        id: rid,
        text: "Call the bank".into(),
        due_ts: now_ts() - 5,
        owner: 1,
        task: Some(id),
        ..Default::default()
    });
    a.reminder_tick(None);
    assert_eq!(kinds(&a), vec![Kind::Reminder]);
    assert_eq!(a.toast.as_ref().unwrap().0, "Reminder: Call the bank");
    let target = a.notify_rt.sent[0].target.clone();
    a.open_target(&target);
    a.apply_actions();
    assert_eq!(a.open_task, Some(id));
}

#[test]
fn reminders_missed_while_closed_say_overdue_with_names_apart() {
    let mut a = app();
    for (text, ago) in [("File taxes", 2 * 86400), ("Dentist", 86400)] {
        let id = a.data.new_id();
        a.data.extra.reminders.push(Reminder {
            id,
            text: text.into(),
            due_ts: now_ts() - ago,
            owner: 1,
            ..Default::default()
        });
    }
    a.reminder_tick(None);
    assert_eq!(
        a.toast.as_ref().unwrap().0,
        "2 reminders are overdue: File taxes, Dentist"
    );
    // one that just came due is still "due"
    let id = a.data.new_id();
    a.data.extra.reminders.push(Reminder {
        id,
        text: "Stretch".into(),
        due_ts: now_ts() - 5,
        owner: 1,
        ..Default::default()
    });
    let id = a.data.new_id();
    a.data.extra.reminders.push(Reminder {
        id,
        text: "Water".into(),
        due_ts: now_ts() - 5,
        owner: 1,
        ..Default::default()
    });
    a.reminder_tick(None);
    assert_eq!(
        a.toast.as_ref().unwrap().0,
        "2 reminders are due: Stretch, Water"
    );
}

#[test]
fn the_dock_count_adds_unread_direct_messages_to_the_inbox() {
    let mut a = app();
    let base = a.dock_count();
    let dm = dm_with_alex(&a);
    post(&mut a, dm, 2, "one");
    post(&mut a, dm, 2, "two");
    assert_eq!(a.dock_count(), base + 2);
    a.data.extra.notify.dock_badge = false;
    assert_eq!(a.dock_count(), 0);
}

/// A channel set to notify about every message counts on the Dock like a
/// direct message, what a bot posted for me too; other channels don't.
#[test]
fn the_dock_count_adds_channels_set_to_every_message() {
    let mut a = app();
    let me = a.data.me;
    let g = channel_id(&a, "general");
    a.mark_read(g);
    let base = a.dock_count();
    let by_github = |a: &mut App, text: &str| {
        let id = post(a, g, me, text);
        let c = a.data.channels.iter_mut().find(|c| c.id == g).unwrap();
        c.messages.iter_mut().find(|m| m.id == id).unwrap().bot = Some("GitHub".into());
    };
    by_github(&mut a, "Pull request opened");
    post(&mut a, g, 2, "Looks good");
    assert_eq!(a.dock_count(), base, "mentions only: not told, not counted");
    a.data.extra.notify.set_channel_mode(g, "all");
    assert_eq!(a.dock_count(), base + 2);
    post(&mut a, g, me, "my own words");
    assert_eq!(a.dock_count(), base + 2);
    // the channel's copy of a thread reply isn't announced either
    let id = post(&mut a, g, 2, "also sent to the channel");
    let c = a.data.channels.iter_mut().find(|c| c.id == g).unwrap();
    c.messages
        .iter_mut()
        .find(|m| m.id == id)
        .unwrap()
        .thread_of = Some(1);
    a.data_changed();
    assert_eq!(a.dock_count(), base + 2);
    // no chat counts at all, as in the sidebar
    a.data.extra.notify.chat = false;
    assert_eq!(a.dock_count(), base);
    a.data.extra.notify.chat = true;
    a.data.extra.notify.set_channel_mode(g, "nothing");
    assert_eq!(a.dock_count(), base);
    a.data.extra.notify.set_channel_mode(g, "all");
    a.mark_read(g);
    assert_eq!(a.dock_count(), base);
}

/// An @mention in such a channel is an Inbox row and an unread message: it
/// counts once, whether the counts are kept or worked out afresh.
#[test]
fn a_mention_in_a_channel_set_to_every_message_counts_once_on_the_dock() {
    let mut a = app();
    let g = channel_id(&a, "general");
    a.data.extra.notify.set_channel_mode(g, "all");
    a.mark_read(g);
    a.kept.start_pass(1);
    let (base, inbox) = (a.dock_count(), a.inbox_badge());
    let id = post(&mut a, g, 2, "@Me please look");
    post(&mut a, g, 2, "and this one");
    a.data_changed();
    assert_eq!(a.inbox_badge(), inbox + 1);
    assert_eq!(a.dock_count(), base + 2);
    a.dirty = true; // a change waiting to be saved: nothing kept is used
    assert_eq!(a.dock_count(), base + 2);
    a.dirty = false;
    // cleared from the Inbox but not read in the channel: still unread there
    a.data
        .extra
        .inbox_cleared
        .push(format!("chat:{}:{}", g, id));
    a.data_changed();
    assert_eq!(a.inbox_badge(), inbox);
    assert_eq!(a.dock_count(), base + 2);
    // read in the same pass
    a.mark_read(g);
    assert_eq!(a.dock_count(), base);
    a.kept.end_pass();
}

#[test]
fn notify_settings_from_older_files_get_the_new_defaults() {
    let n: NotifySettings = serde_json::from_str(r#"{"comments": false, "mentions": true, "reminders": true, "chat": true, "assigned": true}"#).unwrap();
    assert!(!n.comments);
    assert!(n.desktop && n.direct && n.due && !n.reactions);
    assert_eq!(n.channel_default, "mentions");
    assert_eq!(n.due_time, "09:00");
}

#[test]
fn notify_settings_stay_on_this_computer() {
    // only wb_sync::SHARED paths go to teammates
    assert!(!crate::sync::SHARED.iter().any(|p| p.contains("notify")));
}

#[test]
fn a_mention_picked_from_the_list_is_announced_by_member_not_name() {
    let mut a = app();
    let g = channel_id(&a, "general");
    // picked from the mention list: kept by id, whatever the text says
    let id = a.data.new_id();
    let m: Message = serde_json::from_value(serde_json::json!({"id": id, "author": 2, "text": "@Boss please review", "ts": now_ts(), "mentions": [1]})).unwrap();
    a.data
        .channels
        .iter_mut()
        .find(|c| c.id == g)
        .unwrap()
        .messages
        .push(m);
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Mention]);
    // someone else picked: not me, even with my name in the text
    let id = a.data.new_id();
    let m: Message = serde_json::from_value(serde_json::json!({"id": id, "author": 2, "text": "@Me (the other one)", "ts": now_ts(), "mentions": [3]})).unwrap();
    a.data
        .channels
        .iter_mut()
        .find(|c| c.id == g)
        .unwrap()
        .messages
        .push(m);
    a.notify_scan();
    assert_eq!(a.notify_rt.sent.len(), 1);
}

#[test]
fn comments_on_a_task_i_duplicated_notify_like_the_inbox_shows_them() {
    let mut a = app();
    // a teammate's task, not assigned to me: I make a copy
    let theirs = a
        .data
        .tasks
        .iter()
        .find(|t| t.parent.is_none() && !t.assignees.contains(&1))
        .unwrap()
        .id;
    let copy = a.duplicate_task(theirs).unwrap();
    if let Some(t) = a.data.tasks.iter_mut().find(|t| t.id == copy) {
        t.assignees.clear();
    }
    a.notify_scan();
    a.notify_rt.sent.clear();
    teammate_line(&mut a, copy, 2, "Thanks for copying it", true);
    assert!(a
        .inbox_items()
        .iter()
        .any(|i| i.tab == InboxTab::Primary && i.text == "Thanks for copying it"));
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Comment]);
}

#[test]
fn the_dock_count_follows_the_sidebar_seen_rule() {
    let mut a = app();
    let dm = dm_with_alex(&a);
    a.mark_read(dm);
    let base = a.dock_count();
    post(&mut a, dm, 2, "read already");
    a.mark_read(dm);
    assert_eq!(a.dock_count(), base);
    // a message whose author's clock is behind arrives after I read: it is
    // older than last_read but not seen, so it counts (as in the sidebar)
    let id = a.data.new_id();
    let late = msg(id, 2, "late", now_ts() - 3600);
    a.data
        .channels
        .iter_mut()
        .find(|c| c.id == dm)
        .unwrap()
        .messages
        .push(late);
    let c = a.data.channels.iter().find(|c| c.id == dm).unwrap().clone();
    assert_eq!(a.unread(&c), 1);
    assert_eq!(a.dock_count(), base + 1);
    a.mark_read(dm);
    assert_eq!(a.dock_count(), base);
}

#[test]
fn kept_unread_counts_follow_new_messages_and_reading_within_frames() {
    let mut a = app();
    let dm = dm_with_alex(&a);
    a.mark_read(dm);
    a.kept.start_pass(1);
    let base = a.dock_count();
    let total = a.chat_unread_total();
    // a teammate's message taken in (a merge says the workspace changed)
    post(&mut a, dm, 2, "new one");
    a.data_changed();
    assert_eq!(a.dock_count(), base + 1);
    assert_eq!(a.chat_unread_total(), total + 1);
    // read in the same pass, without a change being noted
    a.mark_read(dm);
    assert_eq!(a.dock_count(), base);
    assert_eq!(a.chat_unread_total(), total);
    a.kept.end_pass();
    // the next pass, a message pushed without a word: the counts check
    a.kept.start_pass(2);
    post(&mut a, dm, 2, "another");
    assert_eq!(a.dock_count(), base + 1);
    a.kept.end_pass();
}

#[test]
fn keywords_notify_like_a_mention_but_not_in_quiet_channels() {
    let mut a = app();
    let g = channel_id(&a, "general");
    a.data.extra.notify.keywords = "deploy, 배포 ,".into();
    post(&mut a, g, 3, "Lunch at noon");
    a.notify_scan();
    assert!(a.notify_rt.sent.is_empty());
    post(&mut a, g, 3, "The Deploy is done");
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Mention]);
    assert_eq!(
        a.notify_rt.sent[0].title,
        "Sam Lee said \"deploy\" in # general"
    );
    // in a thread too
    let top = a.data.channels.iter().find(|c| c.id == g).unwrap().messages[0].id;
    let rid = a.data.new_id();
    let r = msg(rid, 2, "배포 언제 해요?", now_ts());
    a.data
        .channels
        .iter_mut()
        .find(|c| c.id == g)
        .unwrap()
        .messages
        .iter_mut()
        .find(|m| m.id == top)
        .unwrap()
        .replies
        .push(r);
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Mention, Kind::Mention]);
    // a message that also mentions me is told once, as the mention
    post(&mut a, g, 3, "@Me deploy please");
    a.notify_scan();
    assert_eq!(a.notify_rt.sent.len(), 3);
    assert!(a.notify_rt.sent[2].title.contains("mentioned you"));
    // a channel set to nothing stays quiet
    a.data.extra.notify.set_channel_mode(g, "nothing");
    post(&mut a, g, 3, "deploy again");
    a.notify_scan();
    assert_eq!(a.notify_rt.sent.len(), 3);
}

#[test]
fn my_goals_passing_a_milestone_are_announced_once() {
    let mut a = app();
    let day = today();
    a.data.extra.goals.clear();
    a.data.extra.notify.due = false;
    let id = a.data.new_id();
    let me = a.data.me;
    a.data.extra.goals.push(Goal {
        id,
        name: "Launch".into(),
        owner: me,
        targets: vec![GoalTarget {
            id: 0,
            name: "Users".into(),
            kind: TargetKind::Number {
                start: 0.0,
                target: 10.0,
                current: 2.0,
                unit: String::new(),
            },
        }],
        ..Default::default()
    });
    // first seen: its history starts quietly
    a.notify_clock(at(day, 10, 0));
    assert!(a.notify_rt.sent.is_empty(), "{:?}", a.notify_rt.sent);
    // a teammate's change (or a task closed elsewhere) moves it past 50%
    if let TargetKind::Number { current, .. } = &mut a.data.extra.goals[0].targets[0].kind {
        *current = 6.0;
    }
    a.notify_clock(at(day, 10, 5));
    assert_eq!(kinds(&a), vec![Kind::Goal]);
    assert_eq!(a.notify_rt.sent[0].title, "Launch reached 50%");
    assert_eq!(a.notify_rt.sent[0].target, format!("goal:{}", id));
    a.notify_clock(at(day, 10, 10));
    assert_eq!(a.notify_rt.sent.len(), 1, "once");
    // turned off in Notifications: nothing
    a.data.extra.notify.goal_milestones = false;
    if let TargetKind::Number { current, .. } = &mut a.data.extra.goals[0].targets[0].kind {
        *current = 10.0;
    }
    a.notify_clock(at(day, 10, 15));
    assert_eq!(a.notify_rt.sent.len(), 1);
}

#[test]
fn a_milestone_i_recorded_myself_is_not_announced() {
    let mut a = app();
    let day = today();
    a.data.extra.goals.clear();
    a.data.extra.notify.due = false;
    let id = a.data.new_id();
    let me = a.data.me;
    a.data.extra.goals.push(Goal {
        id,
        name: "Launch".into(),
        owner: me,
        targets: vec![GoalTarget {
            id: 0,
            name: "Ship".into(),
            kind: TargetKind::TrueFalse { done: false },
        }],
        ..Default::default()
    });
    a.notify_clock(at(day, 10, 0));
    a.goal_edit(id, None, |g| {
        g.targets[0].kind = TargetKind::TrueFalse { done: true };
    });
    a.notify_clock(at(day, 10, 5));
    assert!(a.notify_rt.sent.is_empty(), "the page already showed it");
}

#[test]
fn a_goal_far_behind_is_announced_once_after_the_morning_time() {
    let mut a = app();
    let day = today();
    a.data.extra.goals.clear();
    a.data.extra.notify.due = false;
    let id = a.data.new_id();
    let me = a.data.me;
    a.data.extra.goals.push(Goal {
        id,
        name: "Docs".into(),
        owner: me,
        start: Some(day - Duration::days(30)),
        due: Some(day + Duration::days(7)),
        targets: vec![GoalTarget {
            id: 0,
            name: "Write".into(),
            kind: TargetKind::TrueFalse { done: false },
        }],
        ..Default::default()
    });
    a.notify_clock(at(day, 8, 0));
    assert!(a.notify_rt.sent.is_empty(), "not before 9:00");
    a.notify_clock(at(day, 9, 30));
    assert_eq!(kinds(&a), vec![Kind::Goal]);
    assert_eq!(a.notify_rt.sent[0].title, "Goal at risk: Docs");
    assert_eq!(a.notify_rt.sent[0].body, "0% done, 7 days left");
    a.notify_clock(at(day, 15, 0));
    assert_eq!(a.notify_rt.sent.len(), 1, "once per due date");
}

#[test]
fn a_goal_due_today_is_announced_once_unless_turned_off_and_opens_the_goal() {
    let mut a = app();
    let day = today();
    a.data.extra.goals.clear();
    a.data.extra.notify.due = false;
    let id = a.data.new_id();
    let me = a.data.me;
    let goal = |id: u64, name: &str| Goal {
        id,
        name: name.into(),
        due: Some(day),
        owner: me,
        start: Some(day - Duration::days(10)),
        targets: vec![GoalTarget {
            id: 0,
            name: "Ship".into(),
            kind: TargetKind::TrueFalse { done: false },
        }],
        ..Default::default()
    };
    a.data.extra.goals.push(goal(id, "Launch"));
    a.data.extra.notify.goal_risk = false;
    a.notify_clock(at(day, 10, 0));
    assert_eq!(kinds(&a), vec![Kind::Goal]);
    assert_eq!(a.notify_rt.sent[0].title, "Goal due today: Launch");
    assert_eq!(a.notify_rt.sent[0].body, "0% done");
    a.notify_clock(at(day, 16, 0));
    assert_eq!(a.notify_rt.sent.len(), 1, "once");
    // clicking it opens the goal
    a.open_target(&a.notify_rt.sent[0].target.clone());
    assert_eq!(a.section, Section::Goals);
    assert_eq!(a.goal.open, Some(id));
    // another due today with "Goal deadlines" turned off: nothing
    a.data.extra.notify.goals = false;
    let other = a.data.new_id();
    a.data.extra.goals.push(goal(other, "Second"));
    a.notify_clock(at(day, 17, 0));
    assert_eq!(a.notify_rt.sent.len(), 1);
    // a goal already achieved isn't announced as due
    a.data.extra.notify.goals = true;
    for g in a.data.extra.goals.iter_mut().filter(|g| g.id == other) {
        g.targets[0].kind = TargetKind::TrueFalse { done: true };
    }
    // (it reaching 100% elsewhere is news of its own)
    a.notify_clock(at(day, 18, 0));
    assert!(
        a.notify_rt
            .sent
            .iter()
            .all(|n| n.title != "Goal due today: Second"),
        "{:?}",
        a.notify_rt.sent
    );
}

/// Two forms can have the same name (two made from one template): an
/// answer tells the owner of the form it was given to, which the task
/// keeps, not everyone with a form of that name. An answer from an app
/// that didn't keep the form is still found by the name.
#[test]
fn a_form_answer_tells_only_that_forms_owner() {
    let mut a = app();
    let list = a.data.first_list().unwrap();
    let mine = a.data.new_id();
    let theirs = a.data.new_id();
    for (id, owner) in [(mine, 1), (theirs, 3)] {
        a.data.extra.forms.push(Form {
            id,
            name: "Bug report".into(),
            list_id: list,
            owner,
            ..Default::default()
        });
    }
    let answer = |a: &mut App, name: &str, form: Option<u64>| {
        a.pending.form = form;
        a.apply(Action::Add {
            list,
            name: name.into(),
            status: None,
            priority: 0,
            assignees: vec![],
            due: None,
            parent: None,
            open: false,
        });
        let tid = a.data.tasks.iter().find(|t| t.name == name).unwrap().id;
        teammate_line(a, tid, 2, "submitted the form Bug report", false);
        a.notify_scan();
    };
    answer(&mut a, "Login fails", Some(theirs));
    assert!(
        a.notify_rt.sent.is_empty(),
        "an answer to someone else's form"
    );
    answer(&mut a, "Crash on save", Some(mine));
    assert_eq!(kinds(&a), vec![Kind::Form]);
    assert_eq!(a.notify_rt.sent[0].body, "Alex Kim answered: Crash on save");
    answer(&mut a, "Old app answer", None);
    assert_eq!(a.notify_rt.sent.len(), 2);
    assert_eq!(
        a.notify_rt.sent[1].body,
        "Alex Kim answered: Old app answer"
    );
    // with the two forms in different Lists, an older app's answer is told
    // to the owner of the form whose List it went to
    let other = a
        .data
        .spaces
        .iter()
        .flat_map(|s| {
            s.lists
                .iter()
                .chain(s.folders.iter().flat_map(|f| f.lists.iter()))
        })
        .map(|l| l.id)
        .find(|l| *l != list)
        .unwrap();
    a.data
        .extra
        .forms
        .iter_mut()
        .find(|f| f.id == theirs)
        .unwrap()
        .list_id = other;
    a.pending.log = None;
    a.apply(Action::Add {
        list: other,
        name: "To their List".into(),
        status: None,
        priority: 0,
        assignees: vec![],
        due: None,
        parent: None,
        open: false,
    });
    let tid = a
        .data
        .tasks
        .iter()
        .find(|t| t.name == "To their List")
        .unwrap()
        .id;
    teammate_line(&mut a, tid, 2, "submitted the form Bug report", false);
    a.notify_scan();
    assert_eq!(a.notify_rt.sent.len(), 2, "not told about theirs");
}

/// An answer to a form whose name was cleared says "Untitled form", as the
/// form shows in the app, not "New answer to ".
#[test]
fn an_answer_to_an_unnamed_form_says_untitled() {
    let mut a = app();
    let list = a.data.first_list().unwrap();
    let fid = a.data.new_id();
    a.data.extra.forms.push(Form {
        id: fid,
        list_id: list,
        owner: 1,
        ..Default::default()
    });
    a.pending.form = Some(fid);
    a.apply(Action::Add {
        list,
        name: "Printer".into(),
        status: None,
        priority: 0,
        assignees: vec![],
        due: None,
        parent: None,
        open: false,
    });
    let tid = a
        .data
        .tasks
        .iter()
        .find(|t| t.name == "Printer")
        .unwrap()
        .id;
    teammate_line(&mut a, tid, 2, "submitted the form ", false);
    a.notify_scan();
    assert_eq!(a.notify_rt.sent[0].title, "New answer to Untitled form");
}

#[test]
fn a_goal_far_behind_isnt_announced_again_after_many_other_notices() {
    let mut a = app();
    let day = today();
    a.data.extra.goals.clear();
    a.data.extra.notify.due = false;
    let id = a.data.new_id();
    let me = a.data.me;
    let behind = |id: u64, name: &str, due: i64| Goal {
        id,
        name: name.into(),
        owner: me,
        start: Some(day - Duration::days(30)),
        due: Some(day + Duration::days(due)),
        targets: vec![GoalTarget {
            id: 0,
            name: "Write".into(),
            kind: TargetKind::TrueFalse { done: false },
        }],
        ..Default::default()
    };
    a.data.extra.goals.push(behind(id, "Docs", 7));
    a.notify_clock(at(day, 9, 30));
    assert_eq!(a.notify_rt.sent.len(), 1);
    // months of other notices after it
    for n in 0..400 {
        a.data.extra.notify.fired.push(format!("due:old-{}", n));
    }
    // the next notice trims the list
    let other = a.data.new_id();
    a.data.extra.goals.push(behind(other, "Other", 1));
    a.notify_clock(at(day, 10, 0));
    a.notify_clock(at(day, 10, 30));
    let docs = a
        .notify_rt
        .sent
        .iter()
        .filter(|n| n.title == "Goal at risk: Docs")
        .count();
    assert_eq!(docs, 1, "once per due date: {:?}", a.notify_rt.sent);
    assert!(a.data.extra.notify.fired.len() <= 310, "still trimmed");
}

/// Opening the app (or waking it, or getting back online) brings in what
/// happened meanwhile with the server's welcome. That shows as unread and in
/// the Inbox, so it isn't announced all at once; what comes after it is, and
/// with what was said.
#[test]
fn what_came_while_away_is_not_announced_on_reconnecting() {
    use super::tests::{net_until, ServerTeam};
    let mut t = ServerTeam::start();
    let g = channel_id(&t.b, "general");
    t.b.data.extra.notify.set_channel_mode(g, "all");
    t.b.notify_scan();
    t.b.notify_rt.sent.clear();
    // Sam's app is closed: the owner writes in #general meanwhile
    t.b.sync_rt.net = None;
    let say = |a: &mut App, text: &str| {
        a.apply_chat(vec![super::chat::ChatAction::Send {
            ch: g,
            text: text.into(),
            parent: None,
            files: vec![],
        }]);
        a.sync_note_change();
        a.write_shared();
    };
    for i in 0..5 {
        say(&mut t.a, &format!("while away {}", i));
    }
    let file = t.server.home.join(workboard_server::WORKSPACE_FILE);
    net_until(&mut t.a, "the server keeping them", |_| {
        std::fs::read_to_string(&file).is_ok_and(|s| s.contains("while away 4"))
    });
    let has = |b: &App, text: &str| {
        b.data
            .channels
            .iter()
            .any(|c| c.id == g && c.messages.iter().any(|m| m.text == text))
    };
    net_until(&mut t.b, "the catch-up at Sam's", |b| {
        has(b, "while away 4")
    });
    t.b.notify_scan();
    assert!(
        t.b.notify_rt.sent.is_empty(),
        "nothing announced: {:?}",
        t.b.notify_rt.sent
    );
    assert!(!t.b.notify_rt.catch_up);
    // once connected, a new message is announced with its text
    say(&mut t.a, "back now?");
    net_until(&mut t.b, "the new message at Sam's", |b| {
        has(b, "back now?")
    });
    t.b.notify_scan();
    assert_eq!(kinds(&t.b), vec![Kind::Channel]);
    assert_eq!(t.b.notify_rt.sent[0].body, "back now?");
}

#[test]
fn a_call_still_rings_after_reconnecting() {
    let mut a = app();
    let dm = dm_with_alex(&a);
    post(&mut a, dm, 2, "while away");
    let id = post(&mut a, dm, 2, "Started a huddle");
    a.data
        .channels
        .iter_mut()
        .find(|c| c.id == dm)
        .unwrap()
        .messages
        .iter_mut()
        .find(|m| m.id == id)
        .unwrap()
        .call = Some(format!("workboard-huddle:{}", dm));
    a.notify_rt.catch_up = true;
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Huddle]);
}

#[test]
fn a_summary_says_who_and_what() {
    let mut a = app();
    let dm = dm_with_alex(&a);
    for i in 0..4 {
        post(&mut a, dm, 2, &format!("message {}", i));
    }
    a.notify_scan();
    let n = &a.notify_rt.sent[0];
    assert_eq!(n.title, "4 new notifications");
    assert!(n.body.starts_with("Alex Kim: message 0\n"), "{:?}", n.body);
    assert!(a.toast.as_ref().unwrap().0.contains("Alex Kim: message"));
}

/// A message's banner names its sender for the photo and "#channel" (as
/// Slack's), in the same people and conversations as the server's pushes.
#[test]
fn a_message_banner_knows_its_sender_and_channel() {
    let mut a = app();
    let ws = super::push::ws_key(&a.ws_file).unwrap();
    let dm = dm_with_alex(&a);
    post(&mut a, dm, 2, "hi");
    let g = channel_id(&a, "general");
    post(&mut a, g, 3, "@Me can you check this?");
    a.notify_scan();
    assert_eq!(kinds(&a), vec![Kind::Direct, Kind::Mention]);
    let from = a.note_sender(&a.notify_rt.sent[0]).unwrap();
    assert_eq!(from.name, "Alex Kim");
    assert_eq!(from.person, format!("{}/member-2", ws));
    assert_eq!(from.conversation, format!("{}/ch-{}", ws, dm));
    assert_eq!(from.place, None);
    // no photo on this computer: the name's initials
    assert_eq!(from.photo, None);
    let from = a.note_sender(&a.notify_rt.sent[1]).unwrap();
    assert_eq!(from.person, format!("{}/member-3", ws));
    assert_eq!(from.place.as_deref(), Some("#general"));
    // a bot posts under its own name
    a.data.extra.notify.set_channel_mode(g, "all");
    let id = post(&mut a, g, 3, "Build passed");
    let ch = a.data.channels.iter_mut().find(|c| c.id == g).unwrap();
    ch.messages.iter_mut().find(|m| m.id == id).unwrap().bot = Some("CI".into());
    a.notify_scan();
    let from = a.note_sender(a.notify_rt.sent.last().unwrap()).unwrap();
    assert_eq!(
        (from.name.as_str(), from.person),
        ("CI", format!("{}/bot-CI", ws))
    );
    assert_eq!(from.photo, None, "a webhook has no picture");
    // other notices have no sender
    let task = my_task(&mut a, "Ship it");
    teammate_line(&mut a, task, 3, "done", true);
    a.notify_scan();
    assert_eq!(a.note_sender(a.notify_rt.sent.last().unwrap()), None);
}

/// A bot's banner shows the picture its messages have in the chat: GitHub's
/// mark, and for the workspace's own bot the icon its owner chose (the
/// app's while there is none, or it isn't here yet).
#[test]
fn a_bots_banner_shows_its_picture() {
    use crate::app::bot_photo::BotPicture;
    use crate::notifier::Photo;
    let mut a = app();
    let g = channel_id(&a, "general");
    a.data.extra.notify.set_channel_mode(g, "all");
    let mut told = |a: &mut App, bot: &str, own: bool| {
        let id = post(a, g, 3, "Pull request opened");
        let ch = a.data.channels.iter_mut().find(|c| c.id == g).unwrap();
        let m = ch.messages.iter_mut().find(|m| m.id == id).unwrap();
        m.bot = Some(bot.into());
        m.workboard_bot = own;
        a.notify_scan();
        let from = a.note_sender(a.notify_rt.sent.last().unwrap()).unwrap();
        (from.name, from.photo)
    };
    let github = Some(Photo::Png(BotPicture::GitHub.png().unwrap()));
    let app_icon = Some(Photo::Png(BotPicture::Workboard.png().unwrap()));
    assert_ne!(github, app_icon);
    assert_eq!(told(&mut a, "GitHub", false), ("GitHub".into(), github));
    let own = a.data.bot_name();
    assert_eq!(
        told(&mut a, "GitHub", true),
        (own.clone(), app_icon.clone()),
        "the workspace's own bot is never GitHub"
    );
    // an icon its owner chose that isn't on this computer yet
    a.data.extra.bot_icon = Some(crate::model::Attachment {
        file: "a".repeat(64),
        ..Default::default()
    });
    assert_eq!(told(&mut a, "", true), (own, app_icon));
}

/// The bots' pictures fill their square (the system cuts them round), and
/// go into the folder the notification extension reads under the names it
/// knows (MessageSender.iconFile), over an older version's.
#[test]
fn the_bots_pictures_are_shared_with_the_notification_extension() {
    let d = std::env::temp_dir().join(format!("wb-bot-pictures-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let folder = d.join("group").join("Avatars");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("github.png"), b"older").unwrap();
    super::bot_photo::share(&folder);
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["github.png", "workboard.png"]);
    let open = |n: &str| image::open(folder.join(n)).unwrap().to_rgba8();
    for n in &names {
        let img = open(n);
        assert_eq!(img.width(), img.height());
        assert!(img.pixels().all(|p| p[3] == 255), "{} has clear parts", n);
    }
    // the mark is black on white
    let img = open("github.png");
    let dark = img.pixels().filter(|p| p[0] < 64).count() as f32;
    let share = dark / (img.width() * img.height()) as f32;
    assert_eq!(img.get_pixel(2, 2).0, [255; 4]);
    assert!((0.15..0.5).contains(&share), "{}", share);
    // WB_SHOT=<folder>: the pictures, to look at
    if let Some(to) = std::env::var_os("WB_SHOT").map(std::path::PathBuf::from) {
        for n in &names {
            std::fs::copy(folder.join(n), to.join(n)).unwrap();
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// A banner the server pushed while the app was quit (push.rs): a click
/// opens the conversation, in this workspace or in the one it names.
#[test]
fn a_pushed_banner_opens_its_conversation() {
    let mut a = app();
    let dm = dm_with_alex(&a);
    let here = super::push::ws_key(&a.ws_file).unwrap();
    a.open_target(&format!("push:{}:{}", here, dm));
    assert_eq!(a.section, Section::Chat);
    assert_eq!(a.chat.open, Some(dm));
    // a thread reply, sent without a workspace (a server from before it)
    assert_eq!(
        a.open_pushed(&format!(":{}:7", dm)),
        format!("chat:{}:7", dm)
    );
    // another workspace: that one opens first
    let other = super::push::ws_key("workspace-42.json").unwrap();
    assert_eq!(
        a.open_pushed(&format!("{}:{}", other, dm)),
        format!("ws:workspace-42.json:chat:{}", dm)
    );
    // no conversation: the Inbox
    assert_eq!(a.open_pushed(&format!("{}:", here)), "inbox");
}

/// Only the tasks made in the test are mine, and no meetings, goals or
/// reminders: what `clock_plan` hands to macOS is easy to read.
fn clock_app() -> App {
    let mut a = app();
    a.data
        .tasks
        .iter_mut()
        .for_each(|t| t.assignees.retain(|m| *m != 1));
    a.data.extra.meetings.clear();
    a.data.extra.goals.clear();
    a.data.extra.reminders.clear();
    a
}

#[test]
fn clock_notices_to_come_are_handed_to_macos_in_the_words_they_will_have() {
    let mut a = clock_app();
    let day = today() + Duration::days(1);
    let id = my_task(&mut a, "File taxes");
    {
        let t = a.data.tasks.iter_mut().find(|t| t.id == id).unwrap();
        t.due = Some(day);
        t.set_due_time(chrono::NaiveTime::from_hms_opt(14, 30, 0));
    }
    let mid = a.data.new_id();
    a.data.extra.meetings.push(Meeting {
        id: mid,
        title: "Standup".into(),
        date: day,
        time: "11:00".into(),
        attendees: vec![1, 2],
        agenda: String::new(),
        notes: String::new(),
        ..Default::default()
    });
    let rid = a.data.new_id();
    a.data.extra.reminders.push(Reminder {
        id: rid,
        text: "Call the bank".into(),
        due_ts: at(day, 16, 0),
        owner: 1,
        ..Default::default()
    });
    let now = at(day, 8, 0);
    let plan: Vec<(String, i64, String, String, String)> = a
        .clock_plan(now)
        .into_iter()
        .map(|p| (p.key, p.at, p.title, p.body, p.target))
        .collect();
    assert_eq!(
        plan[..4],
        [
            (
                format!("due:{}", day),
                at(day, 9, 0),
                "1 task is due today".to_string(),
                "File taxes".to_string(),
                "ws:data.json:today".to_string()
            ),
            (
                format!("meeting:{}:{}T11:00", mid, day),
                at(day, 10, 50),
                "Standup starts in 10 minutes".to_string(),
                "11:00".to_string(),
                format!("ws:data.json:meeting:{}", mid)
            ),
            (
                format!("due-at:{}:{}T14:30", id, day),
                at(day, 14, 30),
                "File taxes is due now".to_string(),
                "Due Today 2:30 PM".to_string(),
                format!("ws:data.json:task:{}", id)
            ),
            (
                format!("reminder:{}", rid),
                at(day, 16, 0),
                "Reminder".to_string(),
                "Call the bank".to_string(),
                // a click opens it in this workspace, whichever is open
                format!("ws:data.json:reminder:{}", rid)
            ),
        ]
    );
    // the next mornings it is overdue
    assert_eq!(plan[4].0, format!("due:{}", day + Duration::days(1)));
    assert_eq!(plan[4].2, "1 overdue task");
    // the clock tells them with the same words when their time comes
    a.notify_clock(at(day, 9, 1));
    a.notify_clock(at(day, 10, 50));
    a.notify_clock(at(day, 14, 30));
    let told: Vec<(String, String)> = a
        .notify_rt
        .sent
        .iter()
        .map(|n| (n.title.clone(), n.body.clone()))
        .collect();
    let planned: Vec<(String, String)> = plan[..3]
        .iter()
        .map(|p| (p.2.clone(), p.3.clone()))
        .collect();
    // (the due time's day reads from the real today in the live notice:
    // "Today" once that day comes, as the planned one says)
    assert_eq!(told[..2], planned[..2]);
    assert_eq!(told[2].0, planned[2].0);
    // told already: no longer planned
    assert!(a
        .clock_plan(now)
        .iter()
        .all(|p| !p.key.starts_with("due-at:") && !p.key.starts_with("meeting:")));
    // banners off: nothing for macOS
    a.data.extra.notify.desktop = false;
    assert!(a.clock_plan(now).is_empty());
    // paused until 5 pm: only what comes after
    a.data.extra.notify.desktop = true;
    a.data.extra.muted_until = at(day, 17, 0);
    assert!(a.clock_plan(now).iter().all(|p| p.at >= at(day, 17, 0)));
    // in the quiet hours every day from 0:00 to 17:00: the same
    a.data.extra.muted_until = 0;
    let n = &mut a.data.extra.notify;
    (n.quiet, n.quiet_from, n.quiet_to, n.quiet_days) =
        (true, "00:00".into(), "17:00".into(), 0x7f);
    use chrono::{TimeZone, Timelike};
    let plan = a.clock_plan(now);
    assert!(plan.iter().all(|p| {
        let h = chrono::Local.timestamp_opt(p.at, 0).unwrap().hour();
        h >= 17
    }));
}

#[test]
fn goals_are_planned_for_the_day_before_and_the_day_they_are_due() {
    let mut a = clock_app();
    let day = today() + Duration::days(1);
    let gid = a.data.new_id();
    a.data.extra.goals.push(Goal {
        id: gid,
        name: "Q4".into(),
        color: [0, 0, 0],
        due: Some(day + Duration::days(2)),
        owner: 1,
        targets: vec![],
        start: None,
        done_on: None,
        reached: 0,
        log: vec![],
        days: vec![],
    });
    let plan = a.clock_plan(at(day, 8, 0));
    let goals: Vec<(String, i64, String)> = plan
        .iter()
        .filter(|p| p.key.starts_with("goal:"))
        .map(|p| (p.key.clone(), p.at, p.title.clone()))
        .collect();
    let due = day + Duration::days(2);
    assert_eq!(
        goals,
        vec![
            (
                format!("goal:{}:{}:1", gid, due),
                at(day + Duration::days(1), 9, 0),
                "Goal due tomorrow: Q4".to_string()
            ),
            (
                format!("goal:{}:{}:0", gid, due),
                at(due, 9, 0),
                "Goal due today: Q4".to_string()
            ),
        ]
    );
}

#[test]
#[cfg_attr(
    not(any(target_os = "macos", target_os = "ios")),
    ignore = "only macOS keeps notices handed over ahead of time"
)]
fn what_macos_showed_while_the_app_was_quit_is_not_told_again() {
    let n = now_ts();
    let setup = || {
        let mut a = clock_app();
        a.data.extra.notify.due_time = "00:00".into();
        let id = my_task(&mut a, "File taxes");
        a.data.tasks.iter_mut().find(|t| t.id == id).unwrap().due = Some(today());
        let rid = a.data.new_id();
        a.data.extra.reminders.push(Reminder {
            id: rid,
            text: "Call the bank".into(),
            due_ts: n - 30,
            owner: 1,
            ..Default::default()
        });
        a.data.extra.notify.scheduled = vec![
            (format!("due:{}", today()), n - 60),
            (format!("reminder:{}", rid), n - 30),
        ];
        a
    };
    // macOS showed both while the app was quit: starting, it tells neither
    let mut a = setup();
    a.settle_planned(n);
    a.reminder_tick(None);
    a.notify_clock(n);
    assert!(a.notify_rt.sent.is_empty(), "{:?}", kinds(&a));
    // an app that never handed them over tells both
    let mut b = setup();
    b.data.extra.notify.scheduled.clear();
    b.settle_planned(n);
    b.reminder_tick(None);
    b.notify_clock(n);
    assert_eq!(kinds(&b), vec![Kind::Reminder, Kind::Due]);
    // running behind other windows: macOS showed it at its time, the app doesn't again
    let mut c = setup();
    c.notify_rt.settled = true;
    c.notify_rt.away = true;
    c.reminder_tick(None);
    c.notify_clock(n);
    assert!(c.notify_rt.sent.is_empty(), "{:?}", kinds(&c));
    assert!(c
        .data
        .extra
        .notify
        .fired
        .contains(&format!("due:{}", today())));
    // in front: macOS keeps it to itself, so the app's toast tells it
    let mut d = setup();
    d.notify_rt.settled = true;
    d.notify_rt.away = false;
    d.reminder_tick(None);
    d.notify_clock(n);
    assert_eq!(kinds(&d), vec![Kind::Reminder, Kind::Due]);
}

#[test]
#[cfg_attr(
    not(any(target_os = "macos", target_os = "ios")),
    ignore = "only macOS keeps notices handed over ahead of time"
)]
fn handing_over_keeps_what_just_showed_and_skips_when_nothing_changed() {
    let mut a = clock_app();
    a.persist = true;
    let day = today() + Duration::days(1);
    let rid = a.data.new_id();
    a.data.extra.reminders.push(Reminder {
        id: rid,
        text: "Call the bank".into(),
        due_ts: at(day, 16, 0),
        owner: 1,
        ..Default::default()
    });
    a.data.extra.notify.scheduled = vec![("due:earlier".into(), at(day, 7, 59))];
    a.plan_clock(at(day, 8, 0), false);
    let keys: Vec<&str> = a
        .data
        .extra
        .notify
        .scheduled
        .iter()
        .map(|(k, _)| k.as_str())
        .collect();
    assert_eq!(keys[0], "due:earlier", "just shown: still known");
    assert!(keys.contains(&format!("reminder:{}", rid).as_str()));
    a.dirty = false;
    a.plan_clock(at(day, 8, 0), false);
    assert!(!a.dirty, "the same plan isn't handed over again");
    a.persist = false;
}

/// Clock notices go to macOS under their workspace's name (keys repeat
/// between workspaces), and the keys handed over before also go as they
/// were before they named it.
#[test]
fn clock_notices_are_handed_to_macos_under_their_workspace() {
    let p = crate::notifier::Planned {
        key: "reminder:3".into(),
        title: "Reminder".into(),
        body: "Call".into(),
        target: "ws:data.json:reminders".into(),
        at: 100,
        sound: true,
    };
    let (plan, old) =
        super::notify::os_clock_keys("data.json", &[p.clone()], &["task-due:5".into()]);
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].key, "data.json/reminder:3");
    assert_eq!(plan[0].target, p.target);
    assert_eq!(
        old,
        vec!["data.json/task-due:5".to_string(), "task-due:5".into()]
    );
    let (other, _) = super::notify::os_clock_keys("workspace-b.json", &[p], &[]);
    assert_ne!(other[0].key, plan[0].key, "another workspace's stays apart");
}
