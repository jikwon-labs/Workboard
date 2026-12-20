// Click-through tests for the AI tools: the AI page, conversation and
// thread summaries, writing in docs and task descriptions, and suggested
// subtasks. A real team server answers, with a stand-in for the AI
// (workboard_server::testing::FakeClaude) that keeps what it was sent.

use super::*;
use crate::app::ai::AiState;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use workboard_server::testing::{FakeClaude, TestServer};

/// The seed workspace set up on a server that has an AI, signed in as its
/// owner, with the AI's tools showing.
fn on_ai_server(answer: &str) -> (Ui1, TestServer, Arc<FakeClaude>) {
    let fake = FakeClaude::new(answer);
    let server = TestServer::with_ai(fake.clone());
    let addr = format!("127.0.0.1:{}", server.port);
    let mut h = Ui1::new();
    h.app
        .connect_with(
            &addr,
            together::How::Claim {
                email: "owner@team.io".into(),
                password: "owner-pass-1".into(),
                key: String::new(),
            },
        )
        .unwrap();
    h.net_until("the server's AI", |h| {
        h.app.connected() && h.app.ai_offered()
    });
    (h, server, fake)
}

/// Whether `n` requests are answered: in a dialog, or questions of the
/// chat the AI page shows (kept in the chat once answered).
fn answered(h: &Ui1, n: usize) -> bool {
    let done = h
        .app
        .ai
        .jobs
        .values()
        .filter(|j| j.state == AiState::Done)
        .count();
    let kept = h
        .app
        .ai
        .open
        .and_then(|id| h.app.data.extra.ai_chats.iter().find(|c| c.id == id))
        .map_or(0, |c| c.turns.len());
    done + kept >= n
}

/// Clicks on `part` inside a painted text that also holds `within`.
fn click_text(h: &mut Ui1, within: &str, part: &str) {
    let mut at = None;
    each_text(&h.shapes, |ts, _| {
        let text = ts.galley.text();
        if at.is_some() || !text.contains(within) {
            return;
        }
        if let Some(b) = text.find(part) {
            let c = text[..b].chars().count() + part.chars().count() / 2;
            let r = ts
                .galley
                .pos_from_cursor(&ts.galley.from_ccursor(egui::text::CCursor::new(c)));
            at = Some(ts.pos + r.center().to_vec2());
        }
    });
    let at = at.unwrap_or_else(|| panic!("no {:?} painted in {:?}", part, within));
    h.click_at(at);
}

fn shown_containing(h: &Ui1, part: &str) -> Option<String> {
    h.texts().into_iter().find(|t| t.contains(part))
}

/// Without a team server the AI page says where AI works and offers to
/// set one up; the box can't be typed in and there are no buttons that
/// would ask.
#[test]
fn without_a_server_the_ai_page_says_where_ai_works() {
    let mut h = Ui1::new();
    h.click("Rail AI");
    assert_eq!(h.app.section, Section::Ai);
    assert!(!h.painted_text("AI for this workspace").is_empty());
    assert!(h.has("Work together"));
    assert!(
        !h.has("What's due this week?"),
        "no questions to start from"
    );
    h.click("Ask AI");
    h.type_text("hello");
    assert_eq!(h.app.ai.draft, "", "the box takes nothing");
    h.click("Ask the AI");
    assert!(h.app.ai.chat.is_empty());
    // and none of the tools elsewhere
    h.click("Close AI");
    h.click("general");
    assert!(!h.has("Summarize conversation"));
}

/// On a server with AI the page greets with the box in the middle and
/// questions to start from. A question shows at once and its answer comes
/// in pieces: formatting shown as style, the task it cites as a link with
/// the task's name, which opens it. A follow-up takes the conversation
/// along; New chat starts over.
#[test]
fn the_ai_page_answers_about_the_workspace_and_links_what_it_cites() {
    let (mut h, _server, fake) = on_ai_server("");
    let (tid, tname) = h
        .app
        .data
        .tasks
        .iter()
        .find(|t| t.parent.is_none() && !t.archived)
        .map(|t| (t.id, t.name.clone()))
        .unwrap();
    *fake.answer.lock().unwrap() = format!("**Short answer:** |it's [task:{}]|.", tid);
    h.click("Rail AI");
    assert!(!h.painted_text("What can I help with?").is_empty());
    assert!(h.has("What's due this week?") && h.has("Which tasks are overdue?"));
    assert!(
        shown_containing(&h, "test-model").is_some(),
        "the model shows"
    );
    h.click("Ask AI");
    h.type_text("Who is on the launch?");
    h.key(egui::Key::Enter);
    assert_eq!(h.app.ai.draft, "", "sent with Enter");
    assert_eq!(h.app.ai.chat.len(), 1);
    assert!(
        !h.painted_text("Who is on the launch?").is_empty(),
        "the question shows"
    );
    h.net_until("the answer", |h| answered(h, 1));
    let sent = fake.last_text();
    assert!(sent.contains("Question: Who is on the launch?"), "{sent}");
    assert!(sent.contains(&tname), "what the asker may see goes along");
    let shown = shown_containing(&h, "Short answer:").expect("the answer");
    assert_eq!(shown, format!("Short answer: it's {}.", tname));
    // the citation opens the task
    click_text(&mut h, "Short answer:", &tname);
    h.settle();
    assert_eq!(h.app.open_task, Some(tid));
    h.key(egui::Key::Escape);
    h.settle();
    assert_eq!(h.app.open_task, None);
    assert_eq!(h.app.section, Section::Ai, "still on the AI page");

    // a follow-up takes the first question and its answer along
    *fake.answer.lock().unwrap() = "Next Friday.".into();
    h.click("Ask AI");
    h.type_text("And when is it due?");
    h.click("Ask the AI");
    h.net_until("the second answer", |h| answered(h, 2));
    let asked = fake.asked();
    let msgs = asked.last().unwrap()["messages"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[0]["content"], "Who is on the launch?");
    assert_eq!(
        msgs[1]["content"],
        format!("**Short answer:** it's [task:{}].", tid)
    );
    assert!(shown_containing(&h, "Next Friday.").is_some());

    // a suggestion asks itself
    h.click("New chat");
    assert!(h.app.ai.chat.is_empty());
    assert!(!h.painted_text("What can I help with?").is_empty());
    h.click("Which tasks are overdue?");
    h.net_until("the suggestion's answer", |h| answered(h, 1));
    assert!(fake
        .last_text()
        .contains("Question: Which tasks are overdue?"));
}

/// Where the middle of `part` is painted, in a text that also holds `within`.
fn text_at(h: &Ui1, within: &str, part: &str, end: bool) -> Pos2 {
    let mut at = None;
    each_text(&h.shapes, |ts, _| {
        let text = ts.galley.text();
        if at.is_some() || !text.contains(within) {
            return;
        }
        if let Some(b) = text.find(part) {
            let c = text[..b].chars().count() + if end { part.chars().count() } else { 0 };
            let r = ts
                .galley
                .pos_from_cursor(&ts.galley.from_ccursor(egui::text::CCursor::new(c)));
            at = Some(ts.pos + r.center().to_vec2());
        }
    });
    at.unwrap_or_else(|| panic!("no {:?} painted in {:?}", part, within))
}

/// An answer's sentence in **bold** shows the link inside it by its name,
/// as a link (no Markdown left over), and a click on it opens the task. A
/// link to no address shows as its words. The answer's text, links and
/// all, is selected by dragging over it and copied.
#[test]
fn a_link_in_a_bold_answer_opens_and_the_answer_can_be_selected() {
    let (mut h, _server, fake) = on_ai_server("");
    let tid = h
        .app
        .data
        .tasks
        .iter()
        .find(|t| t.parent.is_none() && !t.archived)
        .map(|t| t.id)
        .unwrap();
    *fake.answer.lock().unwrap() = format!(
        "**Bora said in [the launch task](workboard://task/{}) that [the ERD](the ERD) is the base.** Then ship it.",
        tid
    );
    h.click("Rail AI");
    h.click("Ask AI");
    h.type_text("Which one do we use?");
    h.key(egui::Key::Enter);
    h.net_until("the answer", |h| answered(h, 1));
    h.settle();
    let shown = shown_containing(&h, "is the base").expect("the answer");
    assert_eq!(
        shown,
        "Bora said in the launch task that the ERD is the base. Then ship it."
    );
    // the link is coloured and underlined as one, in bold
    let primary = h.app.t().primary;
    let mut styled = None;
    each_text(&h.shapes, |ts, _| {
        let g = &ts.galley;
        if styled.is_some() || !g.text().contains("is the base") {
            return;
        }
        let at = g.text().find("the launch task").unwrap();
        styled = g
            .job
            .sections
            .iter()
            .find(|s| s.byte_range.contains(&at))
            .map(|s| (s.format.color, s.format.underline.width > 0.0));
    });
    assert_eq!(styled, Some((primary, true)), "styled as a link");
    // a click on it opens the task
    click_text(&mut h, "is the base", "the launch task");
    h.settle();
    assert_eq!(h.app.open_task, Some(tid));
    h.key(egui::Key::Escape);
    h.settle();
    assert_eq!(h.app.open_task, None);

    // dragging from "Bora" to the end of "base" selects that much
    let from = text_at(&h, "is the base", "Bora", false);
    let to = text_at(&h, "is the base", "base.", true);
    h.drag_by(from, to);
    assert_eq!(h.app.open_task, None, "a drag over a link doesn't open it");
    h.frame(vec![egui::Event::Copy]);
    assert_eq!(
        h.copied.as_deref(),
        Some("Bora said in the launch task that the ERD is the base.")
    );
}

/// A failed answer says why and can be asked again in its place.
#[test]
fn a_failed_answer_can_be_asked_again() {
    let (mut h, _server, fake) = on_ai_server("Fine now.");
    *fake.fail.lock().unwrap() = Some(workboard_server::ai::AI_FAILED.into());
    h.click("Rail AI");
    h.click("Ask AI");
    h.type_text("Anything new?");
    h.key(egui::Key::Enter);
    h.net_until("the failure", |h| {
        h.app
            .ai
            .jobs
            .values()
            .any(|j| matches!(j.state, AiState::Failed(_)))
    });
    assert!(!h.painted_text(workboard_server::ai::AI_FAILED).is_empty());
    *fake.fail.lock().unwrap() = None;
    // while the server's AI isn't there (just reconnected, before it says
    // so) there is no Try again, and the question stays
    h.app.ai_welcomed();
    h.settle();
    assert!(!h.has("Try again"));
    assert_eq!(h.app.ai.chat.len(), 1);
    h.app.ai_ready_now("test-model".into());
    h.settle();
    h.click("Try again");
    h.net_until("the answer", |h| answered(h, 1));
    assert!(h.app.ai.chat.is_empty(), "asked again in its place");
    assert_eq!(h.app.data.extra.ai_chats.len(), 1);
    assert_eq!(h.app.data.extra.ai_chats[0].turns.len(), 1);
    assert!(shown_containing(&h, "Fine now.").is_some());
}

/// The first question lists its chat beside the conversation and names
/// it in the header at once, so nothing moves when the answer comes: the
/// list doesn't appear then and push the conversation aside. A chat left
/// for a new one while it is answered stays listed too.
#[test]
fn the_first_answer_leaves_the_page_where_it_was() {
    let (mut h, _server, _fake) = on_ai_server("Nothing new.");
    assert!(h.app.data.extra.ai_chats.is_empty());
    h.click("Rail AI");
    assert!(!h.has("AI chat Anything I missed?"));
    h.click("Ask AI");
    h.type_text("Anything I missed?");
    h.key(egui::Key::Enter);
    h.settle();
    assert!(h.app.data.extra.ai_chats.is_empty(), "not answered yet");
    assert!(h.has("AI chat Anything I missed?"), "listed while answered");
    assert!(h.has("AI chat title"), "named while answered");
    let bubble = |h: &Ui1| {
        h.painted_text("Anything I missed?")
            .into_iter()
            .map(|(r, _)| r)
            .max_by(|a, b| a.right().total_cmp(&b.right()))
            .expect("the question")
    };
    let (q, at) = (bubble(&h), h.rect("Ask AI"));
    h.net_until("the answer", |h| answered(h, 1));
    assert_eq!(h.app.data.extra.ai_chats.len(), 1);
    assert!(shown_containing(&h, "Nothing new.").is_some());
    assert_eq!(bubble(&h), q, "the question stays where it was");
    assert_eq!(h.rect("Ask AI"), at, "the box stays where it was");
    assert!(h.has("AI chat Anything I missed?"));

    // with no chats kept, a new chat while the first answer comes
    h.app.data.extra.ai_chats.clear();
    h.click("New chat");
    h.click("Ask AI");
    h.type_text("And today?");
    h.key(egui::Key::Enter);
    h.settle();
    h.click("New chat");
    assert!(!h.painted_text("What can I help with?").is_empty());
    assert!(h.has("AI chat And today?"), "still listed");
    let at = h.rect("Ask AI");
    h.net_until("the answer of the chat left", |h| {
        !h.app.data.extra.ai_chats.is_empty()
    });
    assert_eq!(h.rect("Ask AI"), at, "the box stays where it was");
    assert!(h.has("AI chat And today?"));
}

/// "Summarize" in a conversation's header sums it up in a dialog; Copy
/// and Close. A summary closed before it is done is stopped on the server.
#[test]
fn a_conversation_is_summed_up_and_a_closed_summary_stops() {
    let (mut h, _server, fake) = on_ai_server("- Alex asked |about the launch");
    h.click("general");
    h.click("Summarize conversation");
    assert!(matches!(h.app.modal, Some(Modal::Ai(_))));
    h.net_until("the summary", |h| answered(h, 1));
    assert!(fake.last_text().contains("Conversation: #general"));
    assert!(
        shown_containing(&h, "Alex asked about the launch").is_some(),
        "{:?}",
        h.texts()
    );
    h.click("Copy");
    assert_eq!(h.app.toast.as_ref().map(|t| t.0.as_str()), Some("Copied"));
    h.click("Close");
    assert!(h.app.modal.is_none());
    assert!(h.app.ai.jobs.is_empty(), "forgotten once nothing shows it");

    // closed in the middle: stopped
    fake.hold.store(true, Ordering::SeqCst);
    h.click("Summarize conversation");
    h.net_until("the first piece", |h| {
        h.app.ai.jobs.values().any(|j| !j.text.is_empty())
    });
    h.click("Stop");
    assert!(h.app.modal.is_none());
    h.net_until("the server to stop it", |_| {
        fake.stopped.load(Ordering::SeqCst) == 1
    });
    assert!(h.app.ai.jobs.is_empty());
}

/// A thread with replies has "Summarize thread" in its header; it sums up
/// that thread.
#[test]
fn a_thread_is_summed_up_from_its_header() {
    let (mut h, _server, fake) = on_ai_server("They will review after lunch.");
    let (cid, mid) = h
        .app
        .data
        .channels
        .iter()
        .find_map(|c| {
            c.messages
                .iter()
                .find(|m| !m.replies.is_empty())
                .map(|m| (c.id, m.id))
        })
        .expect("a thread in the seed");
    h.app.open_chat_at(cid, Some(mid));
    h.settle();
    h.click("Summarize thread");
    h.net_until("the summary", |h| answered(h, 1));
    let sent = fake.last_text();
    assert!(
        sent.contains("Looks great, I'll review them after lunch."),
        "{sent}"
    );
    assert!(shown_containing(&h, "They will review after lunch.").is_some());
}

/// The AI menu of a doc page works on the selected text, or on the whole
/// page when nothing is selected: the answer replaces the text or goes
/// below it, and the cursor goes to the end of it. When the text changed
/// while the AI worked, the answer isn't put in.
#[test]
fn doc_writing_with_ai_replaces_the_selection_or_goes_below() {
    let (mut h, _server, fake) = on_ai_server("Hello, team.");
    let id = h.new_doc_focused();
    h.type_text("helo team");
    cmd_key(&mut h, egui::Key::A);
    h.click("Doc AI");
    assert!(!h.painted_text("On the selected text").is_empty());
    h.click("AI Fix spelling and grammar");
    h.net_until("the fixed text", |h| answered(h, 1));
    let sent = fake.last_text();
    assert!(sent.contains("Fix the spelling") && sent.contains("<text>\nhelo team\n</text>"));
    h.click("Replace");
    assert!(h.app.modal.is_none());
    assert_eq!(h.doc_body(id), "Hello, team.");

    // nothing selected now: the whole page, the answer below it
    *fake.answer.lock().unwrap() = "Two short points".into();
    h.click("Doc AI");
    assert!(!h.painted_text("On the whole page").is_empty());
    h.click("AI Summarize");
    h.net_until("the summary", |h| answered(h, 1));
    h.click("Insert below");
    assert_eq!(h.doc_body(id), "Hello, team.\n\nTwo short points");

    // the page changes while the AI works: nothing is put in
    *fake.answer.lock().unwrap() = "Better words".into();
    h.click("Doc AI");
    h.click("AI Improve writing");
    h.net_until("the new words", |h| answered(h, 1));
    let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
    d.body = "Someone else wrote this".into();
    h.click("Replace");
    assert_eq!(h.doc_body(id), "Someone else wrote this");
    assert!(
        matches!(h.app.modal, Some(Modal::Ai(_))),
        "the answer stays to copy"
    );
    assert_eq!(
        h.app.toast.as_ref().map(|t| t.0.as_str()),
        Some(crate::app::ai::CHANGED)
    );
}

/// A new page with only a title offers a first draft from it.
#[test]
fn an_empty_page_offers_a_first_draft_from_its_title() {
    let (mut h, _server, fake) = on_ai_server("# Offsite\n- Pick a date");
    let id = h.new_doc_focused();
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == id)
        .unwrap()
        .title = "Team offsite".into();
    h.settle();
    h.click("Doc AI");
    assert!(!h.has("AI Improve writing"), "nothing to improve yet");
    h.click("AI Write a first draft");
    h.net_until("the draft", |h| answered(h, 1));
    assert!(fake.last_text().contains("Title: Team offsite"));
    h.click("Use this");
    assert_eq!(h.doc_body(id), "# Offsite\n- Pick a date");
}

/// In a task: "Suggest subtasks" lists the AI's suggestions, ticked; the
/// ticked ones become subtasks. "Write with AI" drafts a description from
/// the task's name when it has none.
#[test]
fn a_task_gets_suggested_subtasks_and_a_drafted_description() {
    let (mut h, _server, fake) =
        on_ai_server(r#"{"subtasks": ["Book a room", |"Send invites", "Order food"]}"#);
    let tid = h.open_clean_task();
    let name = h
        .app
        .data
        .tasks
        .iter()
        .find(|t| t.id == tid)
        .unwrap()
        .name
        .clone();
    let before = h.app.subtasks(tid).len();
    h.click("Suggest subtasks");
    // the half-written answer isn't shown, only that it's thinking
    assert!(!h.painted_text("Thinking…").is_empty());
    h.net_until("the suggestions", |h| answered(h, 1));
    assert!(fake.last_text().contains(&format!("Task: {}", name)));
    assert_eq!(
        fake.asked().last().unwrap()["output_config"]["format"]["type"],
        "json_schema"
    );
    h.click("Subtask suggestion Send invites");
    h.click("Add subtasks");
    h.settle();
    let subs: Vec<String> = h.app.subtasks(tid).iter().map(|t| t.name.clone()).collect();
    assert_eq!(subs.len(), before + 2, "{subs:?}");
    assert!(subs.contains(&"Book a room".to_string()) && subs.contains(&"Order food".to_string()));
    assert!(!subs.contains(&"Send invites".to_string()), "unticked");
    assert_eq!(h.app.open_task, Some(tid), "the task stays open");

    // a description from the task's name
    h.app
        .data
        .tasks
        .iter_mut()
        .find(|t| t.id == tid)
        .unwrap()
        .description
        .clear();
    *fake.answer.lock().unwrap() = "Goal: a room for everyone.".into();
    h.settle();
    h.click("Description AI");
    h.click("AI Write a first draft");
    h.net_until("the draft", |h| answered(h, 1));
    h.click("Use this");
    h.settle();
    assert_eq!(
        h.app
            .data
            .tasks
            .iter()
            .find(|t| t.id == tid)
            .unwrap()
            .description,
        "Goal: a room for everyone."
    );
}

/// When the connection drops while an answer comes, the answer says so
/// rather than waiting forever, and the tools stay while it comes back.
#[test]
fn an_answer_cut_off_by_the_connection_says_so() {
    let (mut h, server, fake) = on_ai_server("first |second");
    fake.hold.store(true, Ordering::SeqCst);
    h.click("Rail AI");
    h.click("Ask AI");
    h.type_text("Are you there?");
    h.key(egui::Key::Enter);
    h.net_until("the first piece", |h| {
        h.app.ai.jobs.values().any(|j| !j.text.is_empty())
    });
    drop(server);
    h.net_until("the answer to fail", |h| {
        h.app
            .ai
            .jobs
            .values()
            .any(|j| matches!(j.state, AiState::Failed(_)))
    });
    assert!(!h.painted_text(crate::app::ai::BROKE).is_empty());
    assert!(
        h.app.ai_offered(),
        "the page keeps its tools while reconnecting"
    );
    // nothing asked while away
    h.click("Ask AI");
    h.type_text("Hello?");
    h.key(egui::Key::Enter);
    assert!(
        h.app.ai.jobs.values().all(|j| j.state != AiState::Going),
        "not sent while away"
    );
}

/// Korean: the page and the dialogs read in Korean, and the request asks
/// for a Korean answer.
#[test]
fn the_ai_reads_and_answers_in_korean() {
    let (mut h, _server, fake) = on_ai_server("요약입니다");
    crate::i18n::set_lang(crate::i18n::Lang::Ko);
    h.click("Rail AI");
    assert!(!h.painted_text("무엇을 도와드릴까요?").is_empty());
    assert!(!h
        .painted_text("이 워크스페이스에 대해 무엇이든 물어보세요…")
        .is_empty());
    h.click("Close AI");
    h.click("general");
    h.click("Summarize conversation");
    h.net_until("the summary", |h| answered(h, 1));
    assert!(fake.last_text().contains("Write your answer in Korean."));
    assert!(!h
        .painted_text("AI의 답은 틀릴 수 있습니다. 쓰기 전에 확인하세요.")
        .is_empty());
    crate::i18n::set_lang(crate::i18n::Lang::En);
}

/// A message the answer cites links to its conversation, by name; a reply
/// opens in its thread. A citation of something this person doesn't have
/// is left out of the answer.
#[test]
fn a_cited_message_opens_in_its_conversation_and_thread() {
    let (mut h, _server, fake) = on_ai_server("");
    let (cid, parent, reply) = h
        .app
        .data
        .channels
        .iter()
        .find_map(|c| {
            c.messages
                .iter()
                .find(|m| !m.replies.is_empty())
                .map(|m| (c.id, m.id, m.replies[0].id))
        })
        .expect("a thread in the seed");
    *fake.answer.lock().unwrap() = format!(
        "Bora answered in a thread [msg:{}:{}]. Gone [task:1].",
        cid, reply
    );
    h.click("Rail AI");
    h.click("Ask AI");
    h.type_text("Who answered?");
    h.key(egui::Key::Enter);
    h.net_until("the answer", |h| answered(h, 1));
    let shown = shown_containing(&h, "Bora answered").expect("the answer");
    assert_eq!(shown, "Bora answered in a thread #general. Gone.");
    click_text(&mut h, "Bora answered", "#general");
    h.settle();
    assert_eq!(h.app.section, Section::Chat);
    assert_eq!(h.app.chat.open, Some(cid));
    assert_eq!(h.app.chat.thread_open, Some(parent), "the reply's thread");
}

/// The AI page's conversation belongs to its workspace: opening another
/// one leaves it behind, so it is neither shown there nor sent along with
/// that workspace's questions.
#[test]
fn another_workspace_never_sees_the_conversation() {
    let (mut h, _server, fake) = on_ai_server("A private answer.");
    h.click("Rail AI");
    h.click("Ask AI");
    h.type_text("What did the leads decide?");
    h.key(egui::Key::Enter);
    h.net_until("the answer", |h| answered(h, 1));
    assert!(!h.painted_text("What did the leads decide?").is_empty());
    // the same app opens another workspace (another file, another server)
    h.app.ws_file = "other-team.json".into();
    if let Some(c) = h.app.data.extra.shared.as_mut() {
        c.server = Some("127.0.0.1:1".into());
    }
    // (the chat is kept in the first workspace's file, which the other
    // workspace doesn't read)
    h.app.data.extra.ai_chats.clear();
    h.settle();
    assert!(h.app.ai.chat.is_empty() && h.app.ai.jobs.is_empty());
    assert!(h.app.ai.draft.is_empty());
    assert!(h.painted_text("What did the leads decide?").is_empty());
    assert_eq!(fake.asked().len(), 1);
}

/// On a computer the AI page opens with the cursor in its question box, so
/// a question can be typed straight away; Escape still leaves the page.
#[test]
fn the_ai_page_opens_with_the_cursor_in_its_box() {
    let (mut h, _server, _fake) = on_ai_server("");
    h.click("Rail AI");
    assert_eq!(h.app.section, Section::Ai);
    assert_eq!(
        h.ctx.memory(|m| m.focused()),
        Some(egui::Id::new(crate::app::ai::AI_BOX))
    );
    h.type_text("typed right away");
    assert_eq!(h.app.ai.draft, "typed right away");
    h.app.ai.draft.clear();
    h.key(egui::Key::Escape);
    h.settle();
    assert_ne!(h.app.section, Section::Ai, "Escape leaves the page");
}

/// Hands this app's changes to the team server.
fn send(h: &mut Ui1) {
    h.app.sync_note_change();
    h.app.write_shared();
}

/// Takes in what the team server sends until `cond` holds, then draws.
fn receive(h: &mut Ui1, what: &str, cond: impl Fn(&App) -> bool) {
    crate::app::tests::net_until(&mut h.app, what, cond);
    h.settle();
}

/// The AI chats in the copy the team server keeps.
fn chats_on_server(server: &TestServer) -> Vec<u64> {
    let file = server.home.join(workboard_server::WORKSPACE_FILE);
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    v["extra"]["ai_chats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["id"].as_u64())
        .collect()
}

/// An answered question is kept as a chat in the sidebar and in the
/// workspace file (so it is there after a restart), but stays on this
/// computer: the server and the teammate never get it. Shared (after a
/// warning), the teammate finds it in their sidebar and reads it; what
/// they ask goes on in a chat of their own. Taken back, it leaves the
/// teammate's sidebar and stays with its owner. Only who asked shares or
/// deletes a chat.
#[test]
fn ai_chats_are_kept_on_this_computer_and_shared_only_when_asked() {
    let fake = FakeClaude::new("The launch is on Friday.");
    let server = TestServer::with_ai(fake.clone());
    let addr = server.addr();
    let mut a = Ui1::new();
    crate::app::tests::share_on(&mut a.app, &server);
    let code = crate::app::tests::invite_code_for_sam(&mut a.app, &server);
    a.net_until("the server's AI at A", |h| h.app.ai_offered());
    let mut b = Ui1::with_data(crate::app::tests::blank_as("Theirs", 1, "B"));
    b.app.connect_server(&addr, &code.to_lowercase()).unwrap();
    receive(&mut b, "B joined", |x| x.data.extra.shared.is_some());
    b.net_until("the server's AI at B", |h| h.app.ai_offered());

    // A asks; the answer is kept as a chat named after the question
    a.click("Rail AI");
    a.click("Ask AI");
    a.type_text("When is the launch?");
    a.key(egui::Key::Enter);
    a.net_until("the answer", |h| answered(h, 1));
    let chat = a.app.ai.open.expect("the chat shown");
    let c = a.app.ai_chat(chat).unwrap().clone();
    assert_eq!(c.title, "When is the launch?");
    assert_eq!(c.by, a.app.data.me);
    assert!(c.personal, "only on this computer");
    assert_eq!(c.turns[0].answer, "The launch is on Friday.");
    // in the workspace file, read back as it was
    let file = serde_json::to_string(&a.app.data).unwrap();
    let back: crate::model::Data = serde_json::from_str(&file).unwrap();
    assert_eq!(back.extra.ai_chats, a.app.data.extra.ai_chats);
    // a new chat, then the kept one from the sidebar
    a.click("New chat");
    assert_eq!(a.app.ai.open, None);
    assert!(shown_containing(&a, "The launch is on Friday.").is_none());
    a.click("AI chat When is the launch?");
    assert_eq!(a.app.ai.open, Some(chat));
    assert!(shown_containing(&a, "The launch is on Friday.").is_some());
    // never sent: not on the server, not at the teammate
    send(&mut a);
    crate::app::tests::net_until_saved(&mut a.app, &server.home);
    a.settle();
    assert!(!chats_on_server(&server).contains(&chat));
    b.settle();
    assert!(b.app.ai_chat(chat).is_none());
    assert!(!b.has("When is the launch?"), "not in B's sidebar");

    // sharing warns first; Cancel keeps it to A
    a.click("Share chat");
    assert!(matches!(a.app.modal, Some(Modal::ShareAiChat { .. })));
    assert!(shown_containing(&a, "only you can see").is_some());
    a.click("Cancel");
    assert!(a.app.ai_chat(chat).unwrap().personal);
    a.click("Share chat");
    a.click("Share");
    assert!(!a.app.ai_chat(chat).unwrap().personal);
    assert!(a.has("Stop sharing chat") && !a.has("Share chat"));
    send(&mut a);
    receive(&mut b, "the shared chat at B", |x| {
        x.ai_chat(chat).is_some()
    });
    assert!(
        workboard_server::testing::wait_until(
            std::time::Duration::from_secs(10),
            std::time::Duration::from_millis(50),
            || chats_on_server(&server).contains(&chat)
        ),
        "the server keeps the shared chat"
    );

    // B reads it from the sidebar, with who shared it; B can't share,
    // take back or delete it
    b.click("Rail AI");
    b.click("AI chat When is the launch?");
    assert_eq!(b.app.ai.open, Some(chat));
    assert!(shown_containing(&b, "The launch is on Friday.").is_some());
    assert!(shown_containing(&b, "shared this chat").is_some());
    // the note under the box is still inside the window, below that line
    let note = text_at(&b, "can be wrong", "wrong", true);
    let window = b.ctx.screen_rect();
    assert!(
        note.y + 8.0 <= window.bottom(),
        "the note under the box is cut off: {:?} in {:?}",
        note,
        window
    );
    assert!(!b.has("Share chat") && !b.has("Stop sharing chat") && !b.has("Delete chat"));
    // what B asks goes on in B's own chat, with A's turns along
    *fake.answer.lock().unwrap() = "Bora leads it.".into();
    b.click("Ask AI");
    b.type_text("Who leads it?");
    b.key(egui::Key::Enter);
    b.net_until("B's answer", |h| answered(h, 2));
    let mine = b.app.ai.open.unwrap();
    assert_ne!(mine, chat);
    let bc = b.app.ai_chat(mine).unwrap().clone();
    assert_eq!(bc.by, b.app.data.me);
    assert!(bc.personal);
    assert_eq!(bc.turns.len(), 2);
    let msgs = fake.asked().last().unwrap()["messages"].clone();
    assert_eq!(msgs[0]["content"], "When is the launch?");
    assert_eq!(
        b.app.ai_chat(chat).unwrap().turns.len(),
        1,
        "A's chat as it was"
    );
    // B's own chat doesn't reach A
    send(&mut b);
    crate::app::tests::net_until_saved(&mut b.app, &server.home);
    assert!(!chats_on_server(&server).contains(&mine));

    // A takes it back: it leaves B, and A keeps it as a private chat
    a.click("Stop sharing chat");
    let kept = a.app.ai.open.unwrap();
    assert_ne!(kept, chat);
    assert!(a.app.ai_chat(kept).unwrap().personal);
    assert_eq!(a.app.ai_chat(kept).unwrap().turns.len(), 1);
    send(&mut a);
    receive(&mut b, "the chat gone at B", |x| x.ai_chat(chat).is_none());
    assert!(b.app.ai_chat(mine).is_some(), "B's own chat stays");
    assert!(!chats_on_server(&server).contains(&kept));

    // A deletes it, after saying so
    a.click("Delete chat");
    assert!(
        matches!(a.app.modal, Some(Modal::ConfirmRemove { kind: "ai_chat", id, .. }) if id == kept),
        "{:?}",
        a.app.modal.is_some()
    );
    a.click("Delete");
    assert!(a.app.ai_chat(kept).is_none());
    assert_eq!(a.app.ai.open, None);
    assert!(!a.has("AI chat When is the launch?"));
}

/// The sidebar lists the newest few chats and "Show all" the rest.
#[test]
fn the_sidebar_lists_the_newest_ai_chats() {
    let mut h = Ui1::new();
    for i in 0..7u64 {
        let me = h.app.data.me;
        h.app.data.extra.ai_chats.push(crate::model::AiChat {
            id: 9000 + i,
            title: format!("Question {}", i),
            by: me,
            created: 100 + i as i64,
            turns: vec![],
            personal: true,
        });
    }
    h.settle();
    assert!(h.has("Question 6") && h.has("Question 2"));
    assert!(!h.has("Question 1"), "only the newest five");
    h.click("Show all");
    assert!(h.has("Question 1") && h.has("Question 0"));
    h.click("Show fewer");
    assert!(!h.has("Question 0"));
    h.click_side("Question 4", false);
    assert_eq!(h.app.section, Section::Ai);
    assert_eq!(h.app.ai.open, Some(9004));
}

/// "Save as doc" makes a private doc of the chat shown and opens it: the
/// chat's title, each question as a heading over its answer, cited tasks
/// as links and cited messages as their channel's name. It is listed under
/// Docs, and only its maker sees it until they share it. A teammate's
/// shared chat makes a doc of mine too.
#[test]
fn a_chat_is_saved_as_a_private_doc() {
    let (mut h, _server, fake) = on_ai_server("");
    let (tid, tname) = h
        .app
        .data
        .tasks
        .iter()
        .find(|t| t.parent.is_none() && !t.archived)
        .map(|t| (t.id, t.name.clone()))
        .unwrap();
    let (cid, mid) = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.name == "general")
        .map(|c| (c.id, c.messages[0].id))
        .unwrap();
    *fake.answer.lock().unwrap() = format!(
        "## Owner\n- [ ] Bora has [task:{}]\nAgreed in [msg:{}:{}].",
        tid, cid, mid
    );
    h.click("Rail AI");
    assert!(!h.has("Save chat as doc"), "nothing to save yet");
    h.click("Ask AI");
    h.type_text("Who owns the launch?");
    h.key(egui::Key::Enter);
    h.net_until("the answer", |h| answered(h, 1));
    let docs_before = h.app.data.docs.len();
    h.click("Save chat as doc");
    assert_eq!(h.app.data.docs.len(), docs_before + 1);
    let d = h.app.data.docs[0].clone();
    assert_eq!(h.app.section, Section::Docs);
    assert_eq!(h.app.doc_open, Some(d.id));
    assert_eq!(d.title, "Who owns the launch?");
    assert!(d.private && d.owner == h.app.data.me && d.space.is_none());
    assert_eq!(
        d.body,
        format!(
            "## Who owns the launch?\n\n## Owner\n- [ ] Bora has [{}](workboard://task/{})\nAgreed in #general.",
            tname, tid
        )
    );
    // shown as read: the answer's words, the task as a link
    assert!(h.texts().iter().any(|t| t.contains("Agreed in #general.")));
    // in the Docs list, and on the Artifacts page as made by the AI
    h.open_docs_list();
    assert!(h.has("Doc Who owns the launch?"));
    assert_eq!(d.ai, "chat");
    h.click("Rail Home");
    h.click_side("Artifacts", false);
    assert_eq!(h.app.section, Section::Artifacts);
    assert!(h.has("Artifact Who owns the launch?"));
    // hidden from teammates until shared
    let v = serde_json::to_value(&h.app.data).unwrap();
    let hidden = crate::sync::hidden_from(&v, 999, false);
    assert!(hidden.contains(&d.id));

    // a teammate's shared chat
    let other = h
        .app
        .data
        .members
        .iter()
        .find(|m| m.id != h.app.data.me)
        .unwrap()
        .id;
    h.app.data.extra.ai_chats.push(crate::model::AiChat {
        id: 77_001,
        title: "Plan for March".into(),
        by: other,
        created: 1,
        turns: vec![crate::model::AiChatTurn {
            id: 77_002,
            question: "What is planned\nfor March?".into(),
            answer: "The beta.".into(),
            ts: 2,
        }],
        personal: false,
    });
    h.click("Rail AI");
    h.click("AI chat Plan for March");
    h.click("Save chat as doc");
    let d2 = h.app.data.docs[0].clone();
    assert_ne!(d2.id, d.id);
    assert_eq!(d2.owner, h.app.data.me);
    assert!(d2.private);
    assert_eq!(d2.body, "## What is planned for March?\n\nThe beta.");
}

/// The workspace's owner turns AI on from the AI page: Set up AI opens
/// Settings > AI, where a pasted key that isn't one is turned down and a
/// real one turns the tools on without reconnecting. The page then shows
/// only the key's last four characters, and removing it asks first and
/// turns the tools off. Someone who isn't the owner has no such section.
#[test]
fn the_owner_turns_ai_on_and_off_with_a_key_in_settings() {
    let fake = FakeClaude::new("ok");
    let home = workboard_server::testing::TempHome::new("ui-ai-key");
    let server = TestServer::start_with(
        &home,
        0,
        workboard_server::Options {
            ai: Some(workboard_server::testing::ai_setup(fake, 100)),
            ..Default::default()
        },
    );
    let addr = format!("127.0.0.1:{}", server.port);
    let mut h = Ui1::new();
    h.app
        .connect_with(
            &addr,
            together::How::Claim {
                email: "owner@team.io".into(),
                password: "owner-pass-1".into(),
                key: String::new(),
            },
        )
        .unwrap();
    h.net_until("connected as the owner", |h| {
        h.app.connected() && h.app.sync_rt.role == Some(wb_net::Role::Owner)
    });
    assert!(!h.app.ai_offered(), "no key, no AI");

    h.click("Rail AI");
    assert!(!h
        .painted_text(
            "Turn on AI for everyone in this workspace with an Anthropic API key in Settings > AI."
        )
        .is_empty());
    h.click("Set up AI");
    assert_eq!(h.app.section, Section::Settings);
    h.net_until("the server says there's no key", |h| {
        h.app.ai.key_hint == Some(None)
    });
    assert!(!h
        .painted_text("AI is off: this workspace has no key yet.")
        .is_empty());
    assert!(!h.has("Remove AI key"));

    // not a key: turned down, and what was pasted stays to fix
    h.click("AI key");
    h.type_text("my-password");
    h.click("Save AI key");
    h.net_until("turned down", |h| {
        h.app.toast.as_ref().map(|t| t.0.as_str()) == Some(workboard_server::ai::KEY_BAD)
    });
    assert_eq!(h.app.ai.key_draft, "my-password");
    assert_eq!(h.app.ai.key_hint, Some(None));

    // a key, sent with Enter: on at once
    h.app.ai.key_draft.clear();
    h.click("AI key");
    h.type_text("sk-ant-api03-Zx9_abc-DEF123wxyz");
    h.key(egui::Key::Enter);
    h.net_until("the AI is on", |h| {
        h.app.ai_offered() && matches!(h.app.ai.key_hint, Some(Some(_)))
    });
    assert_eq!(h.app.ai.key_draft, "", "the key leaves the box");
    assert_eq!(
        h.app.toast.as_ref().map(|t| t.0.as_str()),
        Some("Key saved. AI is on for everyone in this workspace.")
    );
    h.settle();
    assert!(!h.painted_text("Key: sk-ant-\u{2026}wxyz").is_empty());
    assert!(
        h.texts().iter().all(|t| !t.contains("Zx9_abc")),
        "the key itself shows nowhere"
    );
    assert!(home.join(workboard_server::ai::KEY_FILE).exists());

    // removing asks first
    h.click("Remove AI key");
    assert!(h.app.ai_offered(), "not yet");
    h.click("Remove AI key now");
    h.net_until("the AI is off", |h| {
        !h.app.ai_offered() && h.app.ai.key_hint == Some(None)
    });
    assert!(!home.join(workboard_server::ai::KEY_FILE).exists());

    // only the owner has the section
    h.click("Settings AI");
    assert!(h.has("Settings AI"));
    h.app.sync_rt.role = Some(wb_net::Role::Admin);
    h.settle();
    assert!(!h.has("Settings AI"));
    assert_ne!(h.app.settings_tab, crate::app::settings::SettingsTab::Ai);
    h.click("Rail AI");
    assert!(!h.has("Set up AI"));
    assert!(!h
        .painted_text(
            "AI isn't turned on in this workspace. Its owner can turn it on in Settings > AI."
        )
        .is_empty());
}

/// Without a team server Settings > AI says where AI works and asks for
/// no key.
#[test]
fn without_a_server_settings_ai_says_where_ai_works() {
    let mut h = Ui1::new();
    h.app.open_settings("AI");
    h.settle();
    assert_eq!(h.app.settings_tab, crate::app::settings::SettingsTab::Ai);
    assert!(!h
        .painted_text("AI works in workspaces on a team server. Put this workspace on one in Work together, then add a key here.")
        .is_empty());
    assert!(!h.has("AI key") && !h.has("Save AI key"));
}

/// A doc for the Artifacts tests: `ai` says what the AI made it from
/// ("" for one a person wrote).
fn push_doc(h: &mut Ui1, id: u64, title: &str, ai: &str, owner: u64, private: bool, created: i64) {
    h.app.data.docs.push(Doc {
        id,
        space: None,
        owner,
        private,
        archived: false,
        meeting_note: ai == "notes",
        wiki: None,
        views: vec![],
        versions: vec![],
        ai: ai.into(),
        comments: vec![],
        reactions: vec![],
        folder: None,
        rank: None,
        parent: None,
        title: title.into(),
        body: "Notes".into(),
        created,
        updated: created,
        tags: vec![],
    });
}

/// Artifacts, from the sidebar, lists the docs the AI made that I can
/// open, newest first: my chat saved as a doc and the team's huddle notes,
/// not a teammate's private one or a doc someone wrote. A click opens the
/// doc. Nothing made yet, it says how something gets there.
#[test]
fn artifacts_lists_what_the_ai_made_and_opens_it() {
    let mut h = Ui1::new();
    h.settle();
    h.click_side("Artifacts", false);
    assert_eq!(h.app.section, Section::Artifacts);
    assert!(!h.painted_text("Nothing made by AI yet").is_empty());

    let me = h.app.data.me;
    let other = h.app.data.members.iter().find(|m| m.id != me).unwrap().id;
    let now = crate::model::now_ts();
    push_doc(
        &mut h,
        81_001,
        "Launch questions",
        "chat",
        me,
        true,
        now - 7200,
    );
    push_doc(
        &mut h,
        81_002,
        "Meeting notes: #general",
        "notes",
        other,
        false,
        now - 60,
    );
    push_doc(&mut h, 81_003, "Their own chat", "chat", other, true, now);
    push_doc(&mut h, 81_004, "Written by hand", "", me, false, now);
    h.settle();
    assert!(h.has("Artifact Launch questions"));
    assert!(h.has("Artifact Meeting notes: #general"));
    assert!(
        !h.has("Artifact Their own chat"),
        "a teammate's private doc"
    );
    assert!(!h.has("Artifact Written by hand"), "not made by the AI");
    assert!(
        h.rect("Artifact Meeting notes: #general").top()
            < h.rect("Artifact Launch questions").top(),
        "newest first"
    );
    assert!(
        shown_containing(&h, "Meeting notes from a huddle").is_some(),
        "what made each"
    );
    h.click("Artifact Launch questions");
    assert_eq!(h.app.section, Section::Docs);
    assert_eq!(h.app.doc_open, Some(81_001));
}

/// The confirm dialog's Delete button (the dialog is named for its title).
fn click_delete_button(h: &mut Ui1) {
    let r = h
        .tree
        .iter()
        .filter(|(n, r)| n == "Delete" && r.height() < 40.0)
        .map(|(_, r)| *r)
        .next_back()
        .expect("a Delete button");
    h.click_at(r.center());
}

/// The skills in the copy the team server keeps: (id, name).
fn skills_on_server(server: &TestServer) -> Vec<(u64, String)> {
    let file = server.home.join(workboard_server::WORKSPACE_FILE);
    let v: serde_json::Value = std::fs::read_to_string(file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    v["extra"]["ai_skills"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| Some((s["id"].as_u64()?, s["name"].as_str()?.to_string())))
        .collect()
}

/// Skills, from the sidebar: New skill saves a name and instructions for
/// the whole team (the server gets it). Run asks them on the AI page as a
/// new chat. Who made a skill changes and deletes it; a teammate's is
/// only theirs (and the owners' and admins') to change.
#[test]
fn skills_are_saved_for_the_team_and_run_on_the_ai_page() {
    let (mut h, server, fake) = on_ai_server("Two tasks are still open.");
    h.click("Rail Home");
    h.click_side("Skills", false);
    assert_eq!(h.app.section, Section::Skills);
    assert!(!h.painted_text("No skills yet").is_empty());
    assert!(h.has("Example skill Weekly report"));

    h.click("New skill");
    assert!(matches!(h.app.modal, Some(Modal::AiSkill(_))));
    h.click("Skill name");
    h.type_text("Release check");
    h.click("Create skill");
    assert!(
        h.app.data.extra.ai_skills.is_empty() && h.app.modal.is_some(),
        "instructions are needed as well"
    );
    h.click("Skill instructions");
    h.type_text("List the open tasks for the release.");
    h.click("Create skill");
    assert!(h.app.modal.is_none());
    let s = h.app.data.extra.ai_skills[0].clone();
    assert_eq!(s.name, "Release check");
    assert_eq!(s.prompt, "List the open tasks for the release.");
    assert_eq!(s.by, h.app.data.me);
    assert!(h.has("Skill Release check"));
    // shared with the team
    send(&mut h);
    crate::app::tests::net_until(&mut h.app, "the skill on the server", |_| {
        skills_on_server(&server).contains(&(s.id, "Release check".into()))
    });
    h.settle();

    // Run: a new chat on the AI page, asking the instructions
    h.click("Run Release check");
    assert_eq!(h.app.section, Section::Ai);
    h.net_until("the answer", |h| answered(h, 1));
    let msgs = fake.asked().last().unwrap()["messages"].clone();
    assert_eq!(msgs.as_array().unwrap().len(), 1, "a chat of its own");
    // the server puts what the person can see before the question
    assert!(msgs[0]["content"]
        .as_str()
        .unwrap()
        .ends_with("Question: List the open tasks for the release."));
    assert!(shown_containing(&h, "Two tasks are still open.").is_some());

    // Edit: the dialog has what was saved
    h.click("Rail Home");
    h.click_side("Skills", false);
    h.click("Edit skill");
    match &h.app.modal {
        Some(Modal::AiSkill(d)) => {
            assert_eq!(d.id, Some(s.id));
            assert_eq!(d.name, "Release check");
        }
        _ => panic!("no skill dialog"),
    }
    h.click("Skill instructions");
    h.key(egui::Key::End);
    h.type_text(" Say who has each.");
    h.click("Save");
    assert_eq!(
        h.app.data.extra.ai_skills[0].prompt,
        "List the open tasks for the release. Say who has each."
    );
    assert_eq!(h.app.data.extra.ai_skills.len(), 1);

    // a teammate's skill: run by everyone, changed only by who may
    let other = h
        .app
        .data
        .members
        .iter()
        .find(|m| m.id != h.app.data.me)
        .unwrap()
        .id;
    h.app.data.extra.ai_skills.push(crate::model::AiSkill {
        id: 82_001,
        name: "Catch up".into(),
        prompt: "What happened today?".into(),
        by: other,
        created: 1,
    });
    h.app.sync_rt.role = Some(wb_net::Role::Member);
    h.settle();
    assert!(h.has("Run Catch up"));
    let edits = |h: &Ui1| h.tree.iter().filter(|(n, _)| n == "Edit skill").count();
    assert_eq!(edits(&h), 1, "only mine");
    h.app.sync_rt.role = Some(wb_net::Role::Admin);
    h.settle();
    assert_eq!(edits(&h), 2, "an admin changes anyone's");

    // Delete asks first, then it goes
    h.app.sync_rt.role = Some(wb_net::Role::Member);
    h.settle();
    h.click("Delete skill");
    assert!(matches!(
        h.app.modal,
        Some(Modal::ConfirmRemove {
            kind: "ai_skill",
            ..
        })
    ));
    click_delete_button(&mut h);
    assert!(h.app.modal.is_none());
    let left: Vec<u64> = h.app.data.extra.ai_skills.iter().map(|s| s.id).collect();
    assert_eq!(left, [82_001]);
    assert!(!h.has("Skill Release check"));
}

/// An example on an empty Skills page fills in the New skill dialog.
/// Without the AI, skills are written and kept but Run does nothing, and
/// the page says where AI works.
#[test]
fn without_ai_skills_are_written_but_not_run() {
    let mut h = Ui1::new();
    h.settle();
    h.click_side("Skills", false);
    h.click("Example skill Weekly report");
    match &h.app.modal {
        Some(Modal::AiSkill(d)) => {
            assert_eq!(d.id, None);
            assert_eq!(d.name, "Weekly report");
            assert!(d.prompt.starts_with("Write a short report of this week"));
        }
        _ => panic!("no skill dialog"),
    }
    h.click("Create skill");
    assert_eq!(h.app.data.extra.ai_skills.len(), 1);
    assert!(h.has("Skill Weekly report"));
    h.click("Run Weekly report");
    assert_eq!(h.app.section, Section::Skills, "Run is off");
    assert!(!h
        .painted_text("AI answers questions about this workspace, sums up conversations and helps with writing. It works in workspaces on a team server whose owner has turned it on.")
        .is_empty());
}

/// A conversation's header in a narrow window: its buttons (Ask and
/// Summarize with their words, SyncUp, the small window, the menu) stay
/// off the name. They were laid out by a guess at their width and ran over
/// a DM's name in a compact window. With too little room Ask and Summarize
/// keep only their icons, then SyncUp and the small window are in the menu.
#[test]
fn a_narrow_conversation_header_keeps_its_buttons_off_the_name() {
    use crate::i18n::{set_lang, Lang};
    let (mut h, _server, _fake) = on_ai_server("ok");
    // a DM, with a message (Summarize shows only then)
    let dm = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.kind == ChannelKind::Direct)
        .map(|c| c.id)
        .unwrap();
    let mut hi = h.app.data.channels[0].messages[0].clone();
    hi.id = h.app.data.new_id();
    if let Some(c) = h.app.data.channels.iter_mut().find(|c| c.id == dm) {
        hi.author = c.members[1];
        c.messages.push(hi);
    }
    h.app.dirty = true;
    h.settle();
    let general = h.app.data.channels[0].id;
    let buttons = [
        "Ask",
        "Summarize conversation",
        "Start a SyncUp",
        "Open in a small window",
        "Channel notifications",
        "Channel tools",
        "Channel settings",
        "Find in channel",
        "Followers",
    ];
    for lang in [Lang::Ko, Lang::En] {
        for w in [320.0, 360.0, 420.0, 500.0, 599.0, 700.0, 960.0] {
            for cid in [dm, general] {
                set_lang(lang);
                h.size = vec2(w, 640.0);
                h.app.section = Section::Chat;
                h.app.chat.open = Some(cid);
                h.settle();
                let what = format!("{:?} {} {}", lang, w, cid == dm);
                assert_eq!(h.app.chat.open, Some(cid), "{}", what);
                assert!(h.has("Summarize conversation"), "{}", what);
                let menu = h.rect("Channel tools");
                let row = Rect::from_min_max(pos2(0.0, menu.top()), pos2(w, menu.bottom()));
                let rects: Vec<(&str, Rect)> = buttons
                    .iter()
                    .filter(|b| h.has(b))
                    .map(|b| (*b, h.rect(b)))
                    .filter(|(_, r)| row.intersects(*r))
                    .collect();
                // every button inside the window, none on another
                for (i, (a, ra)) in rects.iter().enumerate() {
                    assert!(ra.right() <= w + 0.5, "{}: {} {:?}", what, a, ra);
                    for (b, rb) in &rects[i + 1..] {
                        assert!(
                            !ra.shrink(0.5).intersects(*rb),
                            "{}: {} {:?} on {} {:?}",
                            what,
                            a,
                            ra,
                            b,
                            rb
                        );
                    }
                }
                // the name (and every other word) off them, but for what a
                // button draws itself (its word, the followers' count)
                for (text, r) in h.texts_in(row, Seen::Visible) {
                    for (b, rb) in &rects {
                        if rb.contains_rect(r) {
                            continue;
                        }
                        assert!(
                            !r.intersects(rb.shrink(0.5)),
                            "{}: {:?} {:?} under {} {:?}",
                            what,
                            text,
                            r,
                            b,
                            rb
                        );
                    }
                }
                // what left the header is in the menu
                if !h.has("Start a SyncUp") {
                    h.click("Channel tools");
                    assert!(h.has("Start a SyncUp"), "{}", what);
                    h.click("Open in a small window");
                    assert_eq!(h.app.mini.channel, Some(cid), "{}", what);
                    h.app.close_mini();
                    h.settle();
                }
            }
        }
    }
    set_lang(Lang::En);
}

/// The AI page's header in a narrow window: New chat, Save as doc and
/// Share (or Stop sharing) stay off the "AI" and the chat's title, losing
/// their words when there is no room. They were placed by a guess at
/// their width and ran over the title and the "AI" in a compact window.
#[test]
fn a_narrow_ai_header_keeps_its_buttons_off_the_title() {
    use crate::i18n::{set_lang, Lang};
    let (mut h, _server, _fake) = on_ai_server("ok");
    h.click("Rail AI");
    h.click("Ask AI");
    h.type_text("Who owns the launch plan for the week after next?");
    h.key(egui::Key::Enter);
    h.net_until("the answer", |h| answered(h, 1));
    let buttons = [
        "Close AI",
        "AI chats",
        "New chat",
        "Save chat as doc",
        "Delete chat",
        "Share chat",
        "Stop sharing chat",
    ];
    for shared in [false, true] {
        for c in h.app.data.extra.ai_chats.iter_mut() {
            c.personal = !shared;
        }
        for lang in [Lang::Ko, Lang::En] {
            for w in [320.0, 360.0, 420.0, 500.0, 599.0, 700.0, 960.0] {
                set_lang(lang);
                h.size = vec2(w, 640.0);
                h.app.section = Section::Ai;
                h.settle();
                let what = format!("{:?} {} shared {}", lang, w, shared);
                assert!(h.has("Save chat as doc"), "{}", what);
                let close = h.rect("Close AI");
                let row = Rect::from_min_max(pos2(0.0, close.top()), pos2(w, close.bottom()));
                let rects: Vec<(&str, Rect)> = buttons
                    .iter()
                    .filter(|b| h.has(b))
                    .map(|b| (*b, h.rect(b)))
                    .filter(|(_, r)| row.intersects(*r))
                    .collect();
                for (i, (a, ra)) in rects.iter().enumerate() {
                    assert!(
                        ra.left() >= 0.0 && ra.right() <= w + 0.5,
                        "{}: {} {:?}",
                        what,
                        a,
                        ra
                    );
                    for (b, rb) in &rects[i + 1..] {
                        assert!(
                            !ra.shrink(0.5).intersects(*rb),
                            "{}: {} {:?} on {} {:?}",
                            what,
                            a,
                            ra,
                            b,
                            rb
                        );
                    }
                }
                for (text, r) in h.texts_in(row, Seen::Visible) {
                    for (b, rb) in &rects {
                        if rb.contains_rect(r) {
                            continue;
                        }
                        assert!(
                            !r.intersects(rb.shrink(0.5)),
                            "{}: {:?} {:?} under {} {:?}",
                            what,
                            text,
                            r,
                            b,
                            rb
                        );
                    }
                }
            }
        }
    }
    set_lang(Lang::En);
}

/// Whether a spinner turns where the bubble of the sidebar row named
/// `name` goes: egui's spinner is an open line of 20 points.
fn spins_in_sidebar(h: &Ui1, name: &str) -> bool {
    let row = h
        .tree
        .iter()
        .filter(|(n, _)| n == name)
        .map(|(_, r)| *r)
        .min_by(|a, b| a.left().total_cmp(&b.left()))
        .unwrap_or_else(|| panic!("no sidebar row {:?}", name));
    let lead = Rect::from_min_size(row.min, vec2(32.0, row.height()));
    !h.shapes_where(|s| match s {
        egui::Shape::Path(p)
            if !p.closed && p.points.len() == 20 && p.points.iter().all(|q| lead.contains(*q)) =>
        {
            Some(())
        }
        _ => None,
    })
    .is_empty()
}

/// A chat whose answer is still coming spins in the sidebar, in place of
/// its bubble, after the AI page is left: a new chat is listed there from
/// its question on, and one asked again spins too. The app keeps drawing
/// while it spins; once the answer is in the bubble is back.
#[test]
fn a_chat_being_answered_spins_in_the_sidebar() {
    let (mut h, _server, fake) = on_ai_server("Nothing new.");
    fake.hold.store(true, Ordering::SeqCst);
    h.click_side("Ask, Build, Create", false);
    h.click("Ask AI");
    h.type_text("Anything I missed?");
    h.key(egui::Key::Enter);
    h.net_until("the first piece", |h| {
        h.app.ai.jobs.values().any(|j| !j.text.is_empty())
    });
    h.click("Rail Home");
    assert_ne!(h.app.section, Section::Ai, "left the AI page");
    assert!(h.app.data.extra.ai_chats.is_empty(), "not answered yet");
    assert!(
        spins_in_sidebar(&h, "Anything I missed?"),
        "a new chat spins while answered"
    );
    assert_eq!(h.repaint_delay, std::time::Duration::ZERO, "keeps drawing");

    fake.hold.store(false, Ordering::SeqCst);
    h.net_until("the answer", |h| !h.app.data.extra.ai_chats.is_empty());
    h.settle();
    assert!(h.has("Anything I missed?"), "kept in the sidebar");
    assert!(
        !spins_in_sidebar(&h, "Anything I missed?"),
        "done: the bubble"
    );

    // asked again in the kept chat, then left: spins again
    fake.hold.store(true, Ordering::SeqCst);
    h.click_side("Anything I missed?", false);
    assert_eq!(h.app.section, Section::Ai);
    h.click("Ask AI");
    h.type_text("And today?");
    h.key(egui::Key::Enter);
    h.net_until("the first piece", |h| {
        h.app.ai.jobs.values().any(|j| !j.text.is_empty())
    });
    h.click("Rail Home");
    assert!(spins_in_sidebar(&h, "Anything I missed?"), "asked again");
    fake.hold.store(false, Ordering::SeqCst);
    h.net_until("the second answer", |h| {
        h.app.data.extra.ai_chats[0].turns.len() == 2
    });
    h.settle();
    assert!(!spins_in_sidebar(&h, "Anything I missed?"));
}
