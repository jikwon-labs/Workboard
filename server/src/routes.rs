// The plain HTTP pages and endpoints: /auth/forgot, /join, /open, /privacy,
// /updates, /download and /health.

use super::*;

/// POST /auth/forgot {"email"}: email a password-reset code. Always "ok", so
/// it doesn't tell who has an account; "mail": false when mail isn't set up.
pub(crate) async fn forgot_route(State(hub): State<Arc<Hub>>, body: axum::body::Bytes) -> Response {
    let email = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| {
            v.get("email")
                .and_then(|e| e.as_str())
                .map(|e| e.to_string())
        })
        .unwrap_or_default();
    let h = hub.clone();
    let mail = tokio::task::spawn_blocking(move || h.forgot(&email))
        .await
        .unwrap_or(false);
    Json(json!({"ok": true, "mail": mail})).into_response()
}

pub(crate) fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Whether a request came through a proxy in front of the server
/// (Cloudflare Tunnel says who asked in these headers; a request made
/// straight to the server has neither).
pub(crate) fn through_proxy(h: &axum::http::HeaderMap) -> bool {
    h.contains_key("cf-connecting-ip") || h.contains_key("x-forwarded-for")
}

/// The server's address as the asking app or browser typed it: the Host
/// header, as an https address when a front in between says the request
/// came over https (X-Forwarded-Proto), since an app then needs the
/// secure address to get here.
pub(crate) fn reached_at(h: &axum::http::HeaderMap) -> Option<String> {
    let host = h
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())?
        .trim()
        .to_string();
    let https = h
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("https"));
    Some(if https {
        format!("https://{}", host.strip_suffix(":443").unwrap_or(&host))
    } else {
        host
    })
}

/// GET /join?code=...&email=...: the page an invite mail links to. It opens
/// the app with everything filled in, and shows what to type otherwise.
pub(crate) async fn join_route(
    State(hub): State<Arc<Hub>>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
    headers: axum::http::HeaderMap,
) -> Response {
    let host = reached_at(&headers)
        .map(|h| format!("{}{}", h, hub.prefix()))
        .unwrap_or_default();
    let code = q
        .get("code")
        .map(|c| c.trim().to_string())
        .unwrap_or_default();
    let email = q
        .get("email")
        .map(|e| e.trim().to_string())
        .filter(|e| !e.is_empty());
    let link = wb_net::join_link(&host, &code, email.as_deref());
    let ko = wants_korean(&headers);
    let say = |en: &'static str, kr: &'static str| if ko { kr } else { en };
    let in_app = say("Open in Workboard", "Workboard 앱에서 열기");
    // nothing to install in a browser, and most people with an invite don't
    // have the app yet: it goes first where it works
    let buttons = if web_app_there(&hub) && !on_phone(&headers) && !code.is_empty() {
        let mut web = format!("/app/?code={}", wb_net::pct_encode(&code));
        if let Some(e) = &email {
            web.push_str(&format!("&email={}", wb_net::pct_encode(e)));
        }
        web.push_str(&at_param(&hub));
        format!(
            "{}\n{}",
            button(
                "button",
                &web,
                say("Start in your browser", "브라우저에서 바로 시작")
            ),
            button("button second", &link, in_app)
        )
    } else {
        button("button", &link, in_app)
    };
    let title = say("Join your team on Workboard", "Workboard에서 팀에 참가하기");
    let body = format!(
        r#"<h1>{title}</h1>
<p>{intro}</p>
{buttons}
<p class="more">{more}</p>
<dl><dt>{server_word}</dt><dd>{server}</dd><dt>{code_word}</dt><dd>{code}</dd></dl>"#,
        intro = say(
            "Your invite is filled in for you. You'll choose a password, and then sign in with your email on your other computers and phones.",
            "초대 내용은 자동으로 채워집니다. 비밀번호를 정하면 다른 컴퓨터와 휴대폰에서도 이메일로 로그인할 수 있습니다."
        ),
        more = say(
            r#"Want the app? <a href="/download/mac">Download for Mac</a> · <a href="/download/windows">Download for Windows</a>. Or open it, choose <b>Join my team</b> and type:"#,
            r#"앱이 필요하면 <a href="/download/mac">Mac 앱 받기</a> · <a href="/download/windows">Windows 앱 받기</a>. 앱에서 <b>초대 코드로 참가</b>를 누르고 직접 넣어도 됩니다:"#
        ),
        server_word = say("Server", "서버"),
        server = html_escape(&host),
        code_word = say("Invite code", "초대 코드"),
        code = html_escape(if code.is_empty() {
            say("(ask for your invite code)", "(초대 코드를 물어보세요)")
        } else {
            &code
        }),
    );
    card_page(ko, title, &body)
}

/// The kinds of things a copied link can point at by number, and the fixed
/// pages it can name (src/app/nav.rs `parse_link`). Nothing else passes:
/// the app takes other workboard:// links too (adding a task, a huddle),
/// which a web page must not set off.
const OPEN_ITEMS: [&str; 7] = [
    "task",
    "doc",
    "whiteboard",
    "channel",
    "list",
    "folder",
    "space",
];
const OPEN_PAGES: [&str; 7] = [
    "home",
    "inbox",
    "replies",
    "assigned",
    "my-tasks",
    "today",
    "everything",
];

/// Whether `path` (what follows /open/) is a place a link can point at.
pub(crate) fn open_path_ok(path: &str) -> bool {
    let number = |s: &str| (1..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    match path.split('/').collect::<Vec<_>>()[..] {
        [page] => OPEN_PAGES.contains(&page),
        [kind, id] => OPEN_ITEMS.contains(&kind) && number(id),
        ["channel", id, message] => number(id) && number(message),
        _ => false,
    }
}

/// GET /open/task/42 (and /w/<id>/open/...): where Copy link leads. It
/// opens the app, and offers the browser beside it: a page can't tell
/// whether the app is on the computer.
pub(crate) async fn open_route(
    axum::extract::Path(path): axum::extract::Path<String>,
    State(hub): State<Arc<Hub>>,
    headers: axum::http::HeaderMap,
) -> Response {
    let path = path.trim_end_matches('/');
    if !open_path_ok(path) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let ko = wants_korean(&headers);
    let say = |en: &'static str, kr: &'static str| if ko { kr } else { en };
    // which workspace the link is for goes along, for the apps that know
    // such links (a phone's doesn't)
    let plain = format!("workboard://{}", path);
    let link = match reached_at(&headers) {
        Some(at) if !on_phone(&headers) && app_knows_web_links(&hub, &headers).await => {
            let base = if at.contains("://") {
                at
            } else {
                format!("http://{}", at)
            };
            wb_net::web_app_link(&format!("{}{}/open/{}", base, hub.prefix(), path))
        }
        _ => plain.clone(),
    };
    let mut buttons = button(
        "button",
        &link,
        say("Open in the Workboard app", "Workboard 앱에서 열기"),
    );
    if web_app_there(&hub) && !on_phone(&headers) {
        buttons.push('\n');
        buttons.push_str(&button(
            "button second",
            &format!("/app/?open={}{}", path, at_param(&hub)),
            say("Continue in your browser", "브라우저에서 계속"),
        ));
    }
    let title = say("Open in Workboard", "Workboard에서 열기");
    let body = format!(
        r#"<h1>{title}</h1>
<p>{intro}</p>
{buttons}
<p class="more">{more}</p>
<script>
// Chrome, Edge and Firefox on a computer ask before opening the app and do
// nothing without it; Safari shows an error then, so there it waits for a click
var u = navigator.userAgent, a = document.querySelector("a.button");
// (an iPad says it is a Mac; its app takes the plain link)
if (navigator.maxTouchPoints > 1 && /Mac/.test(navigator.platform)) a.href = "{plain}";
if (/Chrome\/|Firefox\//.test(u) && !/Mobile|Android/.test(u)) location.href = a.href;
</script>"#,
        intro = say(
            "The app opens if it is on this computer. No app? The browser works too, with nothing to install.",
            "이 컴퓨터에 앱이 있으면 앱이 열립니다. 앱이 없어도 설치 없이 브라우저에서 볼 수 있습니다."
        ),
        more = say(
            r#"Get the app: <a href="/download/mac">Mac</a> · <a href="/download/windows">Windows</a>"#,
            r#"앱 받기: <a href="/download/mac">Mac</a> · <a href="/download/windows">Windows</a>"#
        ),
    );
    card_page(ko, title, &body)
}

/// Whether the browser asks for Korean before any other language.
fn wants_korean(h: &axum::http::HeaderMap) -> bool {
    h.get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim_start().to_ascii_lowercase().starts_with("ko"))
}

/// Whether a phone asks: the web app is made for a computer's window.
fn on_phone(h: &axum::http::HeaderMap) -> bool {
    h.get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            ["iPhone", "Android", "Mobile"]
                .iter()
                .any(|p| v.contains(p))
        })
}

/// Whether the web app has been put on this server.
fn web_app_there(hub: &Hub) -> bool {
    server_folder(hub)
        .join(WEB_DIR)
        .join("index.html")
        .is_file()
}

/// The server's own folder: the first workspace's; the others' are in
/// workspaces/ below it.
fn server_folder(hub: &Hub) -> &Path {
    let up = hub.home.parent().and_then(|p| p.parent());
    match (&hub.id, up) {
        (Some(_), Some(up)) => up,
        _ => &hub.home,
    }
}

/// Which workspace a link into the web app is for ("" for the first).
fn at_param(hub: &Hub) -> String {
    match hub.prefix() {
        p if p.is_empty() => p,
        p => format!("&at={}", wb_net::pct_encode(&p)),
    }
}

fn button(class: &str, to: &str, text: &str) -> String {
    format!(
        r#"<a class="{}" href="{}">{}</a>"#,
        class,
        html_escape(to),
        text
    )
}

/// A page with one card in the middle (`body` is HTML).
fn card_page(ko: bool, title: &str, body: &str) -> Response {
    let page = CARD_PAGE
        .replace("{lang}", if ko { "ko" } else { "en" })
        .replace("{title}", title)
        .replace("{body}", body);
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        page,
    )
        .into_response()
}

/// GET /privacy: the privacy policy App Store Connect links to (TestFlight
/// external testing needs one). Plain text that doesn't change per request.
pub(crate) async fn privacy_route() -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        PRIVACY_PAGE,
    )
        .into_response()
}

pub(crate) const PRIVACY_PAGE: &str = r#"<!doctype html>
<html lang="ko"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Workboard Privacy Policy</title>
<style>
:root { color-scheme: light dark; --bg: #f7f7f9; --card: #fff; --text: #1d1d22; --muted: #6b6b76; --line: #e3e3e8; }
@media (prefers-color-scheme: dark) { :root { --bg: #18181b; --card: #222226; --text: #ececf0; --muted: #a0a0aa; --line: #34343a; } }
body { margin: 0; background: var(--bg); color: var(--text); font: 15px/1.6 -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }
main { max-width: 680px; margin: 40px auto; padding: 0 16px; }
.card { background: var(--card); border: 1px solid var(--line); border-radius: 12px; padding: 24px; margin-bottom: 16px; }
h1 { font-size: 22px; margin: 0 0 4px; }
h2 { font-size: 16px; margin: 20px 0 4px; }
p, li { margin: 4px 0; }
.muted { color: var(--muted); font-size: 13px; }
</style></head><body><main>
<div class="card" lang="ko">
<h1>Workboard 개인정보 처리방침</h1>
<p class="muted">시행일: 2026년 12월 15일</p>
<p>Workboard 는 팀이 직접 운영하는 서버에서 작업, 채팅, 문서, 통화를 함께 쓰는 앱입니다. 이 방침은 Mac 앱과 iPhone 앱에 똑같이 적용됩니다.</p>
<h2>모으는 정보</h2>
<ul>
<li>계정: 이메일 주소와 비밀번호. 비밀번호는 원문을 저장하지 않고 PBKDF2 로 바꾼 값만 저장합니다.</li>
<li>팀에서 입력한 내용: 이름, 작업, 채팅 메시지, 문서, 올린 사진·영상·파일.</li>
<li>기기 정보: 로그인을 유지하는 기기 토큰, 알림을 보내기 위한 Apple 푸시 토큰.</li>
<li>오류 기록: 앱이 오류로 꺼졌을 때의 오류 내용과 위치, 앱 버전, 운영체제 버전, 기기 모델, 시각. 메시지·작업·문서 내용은 넣지 않습니다.</li>
</ul>
<h2>쓰는 곳</h2>
<p>모은 정보는 팀원끼리 내용을 동기화하고, 로그인과 비밀번호 재설정을 처리하고, 알림을 보내고, 오류를 찾아 고치는 데만 씁니다. 광고, 분석, 추적에는 쓰지 않고 판매하지 않습니다.</p>
<h2>저장 위치와 다른 회사</h2>
<ul>
<li>데이터는 팀이 운영하는 서버에 저장되고 Cloudflare 를 거쳐 암호화된 연결로 오갑니다.</li>
<li>음성·영상 통화는 LiveKit Cloud 를 거쳐 전달되며 Workboard 는 통화를 녹음하지 않습니다.</li>
<li>알림은 Apple 푸시 서비스(APNs)로, 초대·비밀번호 재설정 메일은 팀이 정한 메일 서비스로 보냅니다.</li>
</ul>
<h2>보관과 삭제</h2>
<p>정보는 팀이 서비스를 쓰는 동안 보관하고, 복구용 백업은 최대 30일, 오류 기록은 마지막으로 발생한 뒤 90일까지 보관합니다. 계정이나 내용을 지우고 싶으면 팀 관리자(초대한 사람)에게 요청하면 접근을 끊고 지웁니다.</p>
<h2>문의</h2>
<p>개인정보에 관한 문의는 소속 팀의 Workboard 관리자에게 하거나, App Store 에 적힌 개발자 연락처로 보내 주세요.</p>
</div>
<div class="card" lang="en">
<h1>Workboard Privacy Policy</h1>
<p class="muted">Effective December 15, 2026</p>
<p>Workboard is a work app (tasks, chat, documents, calls) that a team runs on its own server. This policy covers the Mac and iPhone apps.</p>
<h2>What we collect</h2>
<ul>
<li>Account: email address and password. Passwords are never stored as typed, only as a PBKDF2 hash.</li>
<li>What your team enters: names, tasks, chat messages, documents, and uploaded pictures, videos and files.</li>
<li>Device data: a device token that keeps you signed in, and an Apple push token for notifications.</li>
<li>Crash reports: when the app stops because of an error, what the error was and where, the app's version, the system's version, the device model and the time. Messages, tasks and documents are not part of them.</li>
</ul>
<h2>How it is used</h2>
<p>Only to sync your team's work, sign you in, reset passwords, send notifications, and find and fix errors. Nothing is used for ads, analytics or tracking, and nothing is sold.</p>
<h2>Where it goes</h2>
<ul>
<li>Data is stored on the server your team runs and travels over encrypted connections through Cloudflare.</li>
<li>Voice and video calls are relayed through LiveKit Cloud. Workboard does not record calls.</li>
<li>Notifications go through Apple Push Notification service; invite and password-reset mails go through the team's mail provider.</li>
</ul>
<h2>Keeping and deleting</h2>
<p>Data is kept while your team uses the service; recovery backups are kept for up to 30 days, and crash reports for 90 days after the crash last happened. To have your account or content removed, ask your team's administrator (the person who invited you).</p>
<h2>Contact</h2>
<p>Ask your team's Workboard administrator, or write to the developer contact shown on the App Store.</p>
</div>
</main></body></html>
"#;

const CARD_PAGE: &str = r#"<!doctype html>
<html lang="{lang}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>
:root { color-scheme: light dark; --bg: #f7f7f9; --card: #fff; --text: #1d1d22; --muted: #6b6b76; --line: #e3e3e8; --primary: #5f55ee; }
@media (prefers-color-scheme: dark) { :root { --bg: #18181b; --card: #222226; --text: #ececf0; --muted: #a0a0aa; --line: #34343a; } }
body { margin: 0; background: var(--bg); color: var(--text); font: 15px/1.5 -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }
main { max-width: 440px; margin: 48px auto; padding: 0 16px; }
.card { background: var(--card); border: 1px solid var(--line); border-radius: 12px; padding: 24px; }
h1 { font-size: 20px; margin: 0 0 8px; }
p { margin: 0 0 16px; color: var(--muted); }
a.button { display: block; text-align: center; background: var(--primary); color: #fff; text-decoration: none; padding: 11px; border-radius: 8px; font-weight: 600; }
a.second { margin-top: 10px; background: none; color: var(--text); box-shadow: inset 0 0 0 1px var(--line); }
.more { margin: 20px 0 0; }
dl { margin: 20px 0 0; display: grid; grid-template-columns: auto 1fr; gap: 6px 14px; }
dt { color: var(--muted); }
dd { margin: 0; font-family: ui-monospace, Menlo, monospace; word-break: break-all; }
</style></head>
<body><main><div class="card">
{body}
</div></main></body></html>
"#;

/// The content type for a file the updates route may serve: a plain name
/// (no folders, not hidden) of a kind Sparkle asks for. None for anything else.
pub fn update_content_type(name: &str) -> Option<&'static str> {
    if name.is_empty()
        || name.starts_with('.')
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    {
        return None;
    }
    Some(match name.rsplit_once('.')?.1 {
        "xml" => "application/xml",
        "zip" => "application/zip",
        "dmg" => "application/x-apple-diskimage",
        "delta" => "application/octet-stream",
        "html" => "text/html; charset=utf-8",
        _ => return None,
    })
}

/// App updates for Sparkle: GET /updates/appcast.xml and the files it lists.
pub(crate) async fn update_route(
    axum::extract::Path(name): axum::extract::Path<String>,
    State(hub): State<Arc<Hub>>,
) -> Response {
    let Some(kind) = update_content_type(&name) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // streamed, not read whole: anyone may ask for the app (tens of MB)
    // many times at once
    let path = hub.home.join(UPDATES_DIR).join(&name);
    let (Ok(f), Ok(meta)) = (
        tokio::fs::File::open(&path).await,
        tokio::fs::metadata(&path).await,
    ) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !meta.is_file() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let stream = tokio_util::io::ReaderStream::with_capacity(f, 256 << 10);
    (
        [
            (header::CONTENT_TYPE, kind.to_string()),
            (header::CACHE_CONTROL, "no-cache".to_string()),
            (header::CONTENT_LENGTH, meta.len().to_string()),
        ],
        axum::body::Body::from_stream(stream),
    )
        .into_response()
}

/// What a file of the web app is, by its name's ending; None for anything
/// the web app isn't made of.
fn web_content_type(name: &str) -> Option<&'static str> {
    Some(match name.rsplit_once('.')?.1 {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "otf" => "font/otf",
        "png" => "image/png",
        "txt" => "text/plain; charset=utf-8",
        _ => return None,
    })
}

/// A name inside the web app's folder: plain letters, digits, `.`, `_`
/// and `-`, in folders of the same; nothing that climbs out of it.
fn web_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        })
}

/// GET / : on to the web app.
pub(crate) async fn root_route() -> Response {
    (StatusCode::FOUND, [(header::LOCATION, "/app/")]).into_response()
}

/// GET /app/ : the web app's page (web/index.html in the server's folder).
pub(crate) async fn web_index_route(
    State(hub): State<Arc<Hub>>,
    headers: axum::http::HeaderMap,
) -> Response {
    web_file(&hub, "index.html", &headers).await
}

/// GET /app : on to /app/, so the page's files (asked for beside it) are
/// asked for inside /app/.
pub(crate) async fn web_bare_route() -> Response {
    (StatusCode::MOVED_PERMANENTLY, [(header::LOCATION, "/app/")]).into_response()
}

/// GET /app/<file>: the web app's files (the app as WebAssembly, its
/// fonts), from the web folder in the server's folder, where
/// scripts/web-publish puts a build.
pub(crate) async fn web_route(
    axum::extract::Path(name): axum::extract::Path<String>,
    State(hub): State<Arc<Hub>>,
    headers: axum::http::HeaderMap,
) -> Response {
    web_file(&hub, &name, &headers).await
}

async fn web_file(hub: &Hub, name: &str, headers: &axum::http::HeaderMap) -> Response {
    let (true, Some(kind)) = (web_name_ok(name), web_content_type(name)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let path = hub.home.join(WEB_DIR).join(name);
    let (Ok(f), Ok(meta)) = (
        tokio::fs::File::open(&path).await,
        tokio::fs::metadata(&path).await,
    ) else {
        // (the page itself: say what is missing, as a browser shows it)
        if name == "index.html" {
            return (
                StatusCode::NOT_FOUND,
                "The web app isn't on this server yet.",
            )
                .into_response();
        }
        return StatusCode::NOT_FOUND.into_response();
    };
    if !meta.is_file() {
        return StatusCode::NOT_FOUND.into_response();
    }
    // The browser keeps each file and asks whether it changed (the tag is
    // its size and when it was written): a new build is picked up at once,
    // and the same one (tens of MB) isn't sent again.
    let changed = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let tag = format!("\"{:x}-{:x}\"", meta.len(), changed);
    let same = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|t| t.trim() == tag));
    let cache = [
        (header::CACHE_CONTROL, "no-cache".to_string()),
        (header::ETAG, tag),
    ];
    if same {
        return (StatusCode::NOT_MODIFIED, cache).into_response();
    }
    let stream = tokio_util::io::ReaderStream::with_capacity(f, 256 << 10);
    (
        cache,
        [
            (header::CONTENT_TYPE, kind.to_string()),
            (header::CONTENT_LENGTH, meta.len().to_string()),
        ],
        axum::body::Body::from_stream(stream),
    )
        .into_response()
}

/// The file names `/download/<os>` picks from: "Workboard-<version><suffix>",
/// the later suffix first when both have the same version. On the Mac that is
/// the DMG: a zip unpacked by another archiver (Bandizip and the like) turns
/// the links inside Sparkle.framework into copies, which breaks the signature
/// and Gatekeeper refuses the app. The zip is the one Sparkle's appcast lists
/// and stays for servers without a DMG. The Windows zip holds workboard.exe.
pub fn download_suffix(os: &str) -> Option<(&'static [&'static str], &'static str)> {
    match os {
        "mac" => Some((&["-arm64.zip", "-arm64.dmg"], "Mac")),
        "windows" => Some((&["-windows-x64.zip"], "Windows")),
        _ => None,
    }
}

/// The newest "Workboard-<version><suffix>" among `names`, comparing the
/// version number by number (0.1.9 before 0.1.10), and for the same version
/// taking the suffix that comes later in `suffixes`.
pub fn latest_download<I, S>(names: I, suffixes: &[&str]) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    names
        .into_iter()
        .filter_map(|n| {
            let n = n.as_ref();
            let rest = n.strip_prefix("Workboard-")?;
            let (rank, v) = suffixes
                .iter()
                .enumerate()
                .find_map(|(i, s)| Some((i, rest.strip_suffix(s)?)))?;
            let nums = v
                .split('.')
                .map(|p| {
                    if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                        return None;
                    }
                    p.parse::<u64>().ok()
                })
                .collect::<Option<Vec<u64>>>()?;
            Some(((nums, rank), n.to_string()))
        })
        .max()
        .map(|(_, n)| n)
}

/// The files in the updates folder of the server's folder `home`.
async fn published(home: &Path) -> Vec<String> {
    let mut names = vec![];
    if let Ok(mut dir) = tokio::fs::read_dir(home.join(UPDATES_DIR)).await {
        while let Ok(Some(e)) = dir.next_entry().await {
            if e.file_type().await.is_ok_and(|t| t.is_file()) {
                names.extend(e.file_name().to_str().map(|n| n.to_string()));
            }
        }
    }
    names
}

/// The last app that didn't know `wb_net::web_app_link` links, which say
/// which workspace they are for.
const LAST_WITHOUT_WEB_LINKS: &str = "0.1.54";

/// Whether the newest app published here for the asking computer opens
/// those links. Until then a copied link's page gives the app the older
/// kind, which opens in whichever workspace is open.
async fn app_knows_web_links(hub: &Hub, h: &axum::http::HeaderMap) -> bool {
    let windows = h
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("Windows"));
    let suffixes = if windows {
        "-windows-x64.zip"
    } else {
        "-arm64.zip"
    };
    let mut names = published(server_folder(hub)).await;
    let last = format!("Workboard-{}{}", LAST_WITHOUT_WEB_LINKS, suffixes);
    names.push(last.clone());
    latest_download(&names, &[suffixes]).is_some_and(|n| n != last)
}

/// GET /download/mac and /download/windows: always the newest app, for
/// people who don't have Workboard yet (invite mails and /join link here).
/// It sends the browser on to /updates/<file>, so the download keeps the
/// name with the version in it; when there is none yet, a short page says so.
pub(crate) async fn download_route(
    axum::extract::Path(os): axum::extract::Path<String>,
    State(hub): State<Arc<Hub>>,
) -> Response {
    let Some((suffixes, label)) = download_suffix(&os) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let names = published(&hub.home).await;
    // never cached: the newest file changes with each release
    match latest_download(&names, suffixes) {
        Some(name) => (
            StatusCode::FOUND,
            [
                (header::LOCATION, format!("/updates/{}", name)),
                (header::CACHE_CONTROL, "no-store".to_string()),
            ],
        )
            .into_response(),
        None => (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            NO_DOWNLOAD_PAGE.replace("{os}", label),
        )
            .into_response(),
    }
}

pub(crate) const NO_DOWNLOAD_PAGE: &str = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Workboard for {os}</title>
<style>
:root { color-scheme: light dark; --bg: #f7f7f9; --card: #fff; --text: #1d1d22; --muted: #6b6b76; --line: #e3e3e8; }
@media (prefers-color-scheme: dark) { :root { --bg: #18181b; --card: #222226; --text: #ececf0; --muted: #a0a0aa; --line: #34343a; } }
body { margin: 0; background: var(--bg); color: var(--text); font: 15px/1.5 -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }
main { max-width: 440px; margin: 48px auto; padding: 0 16px; }
.card { background: var(--card); border: 1px solid var(--line); border-radius: 12px; padding: 24px; }
h1 { font-size: 20px; margin: 0 0 8px; }
p { margin: 0; color: var(--muted); }
</style></head>
<body><main><div class="card">
<h1>No Workboard for {os} yet</h1>
<p>This server doesn't have the {os} app yet. Ask the person who runs your team's server, or try again later.</p>
</div></main></body></html>
"#;

pub(crate) async fn health(
    State(hub): State<Arc<Hub>>,
    headers: axum::http::HeaderMap,
) -> Response {
    // from the internet (through the tunnel): only that it is up
    if through_proxy(&headers) {
        return Json(json!({ "ok": true })).into_response();
    }
    let g = hub.state();
    let backups = backup_files(&hub.home.join(BACKUP_DIR), "hourly")
        .last()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()));
    Json(json!({
        "ok": true,
        "rev": g.saved.rev,
        "workspace": g.canon.is_some(),
        "devices": g.saved.devices.len(),
        "connections": hub.connections.load(Ordering::Relaxed),
        "latest_backup": backups,
    }))
    .into_response()
}

/// POST /hooks/<token>: an incoming webhook (hooks.rs).
pub(crate) async fn hook_route(
    State(hub): State<Arc<Hub>>,
    axum::extract::Path(token): axum::extract::Path<String>,
    body: axum::body::Bytes,
) -> Response {
    let res = tokio::task::spawn_blocking(move || hub.hook_in(&token, &body)).await;
    match res {
        Ok(Ok(())) => (axum::http::StatusCode::OK, "ok").into_response(),
        Ok(Err((code, why))) => (
            axum::http::StatusCode::from_u16(code).unwrap_or(axum::http::StatusCode::BAD_REQUEST),
            why,
        )
            .into_response(),
        Err(_) => axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
