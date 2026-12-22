// Click-through tests for web links: https://<server>/open/task/42, what
// Copy link gives on a team server, which opens in the app or a browser.

use super::*;
use crate::app::nav::{from_web_link, parse_link, to_web_link, Link};

const SERVER: &str = "https://wb.example.com";

fn on_server(h: &mut Ui1, server: &str) {
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev-links".into(),
        tag: 5,
        server: Some(server.into()),
    });
    h.settle();
}

fn some_doc(h: &Ui1) -> (u64, String) {
    let d = h.app.data.docs.first().expect("a doc");
    (d.id, d.title.clone())
}

#[test]
fn copy_link_gives_a_web_link_on_a_team_server() {
    let mut h = Ui1::new();
    assert_eq!(to_web_link("workboard://task/7"), None, "no server");
    on_server(&mut h, SERVER);
    let link = "https://wb.example.com/open/task/7";
    assert_eq!(to_web_link("workboard://task/7").as_deref(), Some(link));
    assert_eq!(parse_link(link), Some(Link::Task(7)));
    // another server's, another workspace's and a longer name are not ours
    for other in [
        "https://wb.example.org/open/task/7",
        "https://wb.example.com/w/ab12/open/task/7",
        "https://wb.example.com.evil.test/open/task/7",
        "https://wb.example.com/download/mac",
    ] {
        assert_eq!(from_web_link(other), None, "{}", other);
    }
    // one of the server's other workspaces has its own
    on_server(&mut h, "https://wb.example.com/w/ab12");
    let link = "https://wb.example.com/w/ab12/open/task/7";
    assert_eq!(to_web_link("workboard://task/7").as_deref(), Some(link));
    assert_eq!(parse_link(link), Some(Link::Task(7)));
    // an address only the office network has: the app's own link, as before
    on_server(&mut h, "macmini");
    assert_eq!(to_web_link("workboard://task/7"), None);
}

#[test]
fn a_web_link_in_a_message_shows_the_name_and_opens_here() {
    let mut h = Ui1::new();
    on_server(&mut h, SERVER);
    let (doc, title) = some_doc(&h);
    let link = format!("{}/open/doc/{}", SERVER, doc);
    let shown = h.app.shown_text(&format!("read {} first", link));
    assert_eq!(shown.r.text, format!("read {} first", title));
    assert_eq!(shown.links.len(), 1);
    assert_eq!(shown.links[0].2, link);
    // off that server it is a web page like any other
    h.app.data.extra.shared = None;
    h.settle();
    let shown = h.app.shown_text(&format!("read {} first", link));
    assert!(shown.r.text.contains("https://"), "{}", shown.r.text);

    // clicked anywhere in the app, it opens here, not in a browser
    on_server(&mut h, SERVER);
    h.opened = None;
    h.app.section = Section::Home;
    h.ctx.open_url(egui::OpenUrl::new_tab(&link));
    h.settle();
    assert_eq!(h.opened, None);
    assert_eq!((h.app.section, h.app.doc_open), (Section::Docs, Some(doc)));
    // and others still go to the browser
    h.ctx
        .open_url(egui::OpenUrl::new_tab("https://example.com/x"));
    h.settle();
    assert_eq!(h.opened.as_deref(), Some("https://example.com/x"));
}

#[test]
fn a_link_the_page_was_opened_with_waits_for_the_sign_in() {
    let mut h = Ui1::new();
    on_server(&mut h, SERVER);
    let (doc, _) = some_doc(&h);
    h.app.section = Section::Home;
    h.app.login = Some(crate::app::login::LoginScreen::start(SERVER));
    crate::links::arrived(format!("{}/open/doc/{}", SERVER, doc));
    h.settle();
    assert_eq!(h.app.doc_open, None, "nothing opens behind the sign-in");
    h.app.login = None;
    h.settle();
    assert_eq!((h.app.section, h.app.doc_open), (Section::Docs, Some(doc)));
    // something that hasn't arrived from the server yet is waited for,
    // instead of saying at once that it isn't there
    h.app.toast = None;
    crate::links::arrived(format!("{}/open/doc/999999", SERVER));
    h.settle();
    assert!(h.app.toast.is_none());
    h.app.link_since = Some(web_time::Instant::now() - std::time::Duration::from_secs(11));
    h.settle();
    assert_eq!(
        h.app.toast.as_ref().map(|t| t.0.as_str()),
        Some("This link can't be opened in this Workspace")
    );
}
