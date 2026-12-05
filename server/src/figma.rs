// Figma comments in channels: "/figma subscribe <file address>" posts the
// file's new comments (replies too), with who they mention, in the channel
// under the name "Figma". Nothing else of Figma is posted (no file changes,
// versions, library publishing or Dev Mode).
//
// Set up by the server's keeper in figma.json in the server folder (see
// docs/figma.md): a private Figma OAuth app's client id and secret, and the
// server's public address. Without it every address here answers 503 and
// /figma isn't offered.
//
//   POST /figma/events      what Figma sends for the webhooks the server made
//                           (FILE_COMMENT and PING). Figma signs nothing; each
//                           webhook has its own random passcode, which comes
//                           back in the body and must match (else 400, which
//                           also makes Figma stop that webhook).
//   GET /figma/callback     where Figma sends the browser back after someone
//                           signed in there, with `code` and the server's
//                           one-time `state`.
//
// Who may: an owner or admin connects their own Figma account (Add apps >
// Figma > Connect Figma; the server keeps that account's tokens in the
// workspace's server.json, never sent to apps). Subscribing asks Figma, with
// that person's account, for the file (so only a file they can open) and
// makes a webhook on it (which Figma allows only to people who can edit
// it). A webhook belongs to one workspace: an event is posted only in that
// workspace's channels subscribed to that file. Anyone who sees a channel
// can list its subscriptions.

use super::*;
use crate::github::{fill, sees_channel, service_page};
use axum::extract::Query;
use std::collections::HashMap;

/// The server's Figma app setup, in the server folder.
pub const FIGMA_FILE: &str = "figma.json";
/// What a subscription posts: every new comment (the default), or only the
/// ones that mention someone.
pub const FEATURES: [&str; 2] = ["comments", "mentions"];
/// The name Figma's messages go under.
pub const BOT: &str = "Figma";
/// What the server asks a Figma account for.
const SCOPES: &str = "current_user:read,file_metadata:read,webhooks:write";
const STATE_SECS: u64 = 10 * 60;
const MAX_STATES: usize = 100;
const MAX_SUBS: usize = 200;

/// figma.json.
#[derive(Deserialize, Default, Clone)]
pub struct FigmaCfg {
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    /// The server's address as Figma reaches it (https://wb.example.com).
    #[serde(default)]
    pub server_url: String,
}

impl std::fmt::Debug for FigmaCfg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FigmaCfg")
            .field("client_id", &self.client_id)
            .field("server_url", &self.server_url)
            .finish_non_exhaustive()
    }
}

impl FigmaCfg {
    fn base(&self) -> &str {
        self.server_url.trim().trim_end_matches('/')
    }
    /// Where Figma sends the browser back (registered on the OAuth app).
    pub fn redirect_uri(&self) -> String {
        format!("{}/figma/callback", self.base())
    }
    /// Where Figma sends the webhooks' events.
    pub fn endpoint(&self) -> String {
        format!("{}/figma/events", self.base())
    }
}

/// figma.json from `root`: Err says why Figma is off.
pub fn load_figma(root: &Path) -> Result<FigmaCfg, String> {
    let s = std::fs::read_to_string(root.join(FIGMA_FILE))
        .map_err(|_| format!("not set up (no {})", FIGMA_FILE))?;
    let cfg: FigmaCfg =
        serde_json::from_str(&s).map_err(|e| format!("{} doesn't read: {}", FIGMA_FILE, e))?;
    if [&cfg.client_id, &cfg.client_secret, &cfg.server_url]
        .iter()
        .any(|v| v.trim().is_empty())
    {
        return Err(format!(
            "{} needs client_id, client_secret and server_url",
            FIGMA_FILE
        ));
    }
    if !cfg.base().starts_with("https://") {
        return Err(format!(
            "{}'s server_url must start with https://",
            FIGMA_FILE
        ));
    }
    Ok(cfg)
}

/// A Figma account's tokens as Figma gave them.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Tokens {
    pub access: String,
    /// empty when a refresh didn't give a new one
    pub refresh: String,
    pub expires_in: i64,
}

/// Why Figma turned a request down.
#[derive(Clone, Debug, PartialEq)]
pub enum FigmaErr {
    /// It answered with this HTTP status.
    Status(u16),
    /// It couldn't be asked, or its answer didn't read.
    Other(String),
}

impl std::fmt::Display for FigmaErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FigmaErr::Status(s) => write!(f, "Figma answered {}", s),
            FigmaErr::Other(w) => f.write_str(w),
        }
    }
}

/// What asks Figma (curl, or the tests' stand-in).
pub trait FigmaApi: Send + Sync + std::fmt::Debug {
    /// Tokens for the `code` Figma sent back.
    fn token(&self, cfg: &FigmaCfg, code: &str) -> Result<Tokens, FigmaErr>;
    /// A new access token for a refresh token.
    fn refresh(&self, cfg: &FigmaCfg, refresh: &str) -> Result<Tokens, FigmaErr>;
    /// The account's (id, handle).
    fn me(&self, access: &str) -> Result<(String, String), FigmaErr>;
    /// The file's name, when the account can open it.
    fn file_name(&self, access: &str, key: &str) -> Result<String, FigmaErr>;
    /// A FILE_COMMENT webhook on file `key`: its id.
    fn add_webhook(
        &self,
        access: &str,
        key: &str,
        endpoint: &str,
        passcode: &str,
    ) -> Result<String, FigmaErr>;
    fn remove_webhook(&self, access: &str, id: &str) -> Result<(), FigmaErr>;
}

/// Figma's API through the system's curl. Tokens and secrets go on curl's
/// stdin (a curl config), never in its arguments.
#[derive(Debug)]
pub struct FigmaCurl;

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Runs curl with `config`; the answer's JSON, or the HTTP status it had.
fn curl_json(config: &str) -> Result<Value, FigmaErr> {
    let args = [
        "--silent",
        "--show-error",
        "--max-time",
        "15",
        "--max-filesize",
        "2000000",
        "--proto",
        "=https",
        "--write-out",
        "\n%{http_code}",
        "--config",
        "-",
    ];
    let out = crate::curl::run("curl", &args, config.as_bytes()).map_err(FigmaErr::Other)?;
    if !out.status.success() {
        return Err(FigmaErr::Other(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", text.as_str()));
    let code: u16 = code.trim().parse().unwrap_or(0);
    if !(200..300).contains(&code) {
        return Err(FigmaErr::Status(code));
    }
    if body.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(body)
        .map_err(|e| FigmaErr::Other(format!("Figma's answer doesn't read: {}", e)))
}

fn api(access: &str, method: &str, path: &str, body: Option<&Value>) -> Result<Value, FigmaErr> {
    let mut c = format!(
        "url = {}\nrequest = {}\nheader = {}\nheader = \"User-Agent: workboard-server\"\n",
        quoted(&format!("https://api.figma.com{}", path)),
        quoted(method),
        quoted(&format!("Authorization: Bearer {}", access)),
    );
    if let Some(b) = body {
        c.push_str("header = \"Content-Type: application/json\"\n");
        c.push_str(&format!("data = {}\n", quoted(&b.to_string())));
    }
    curl_json(&c)
}

fn oauth(cfg: &FigmaCfg, path: &str, form: &str) -> Result<Tokens, FigmaErr> {
    use base64::Engine;
    let basic = base64::engine::general_purpose::STANDARD
        .encode(format!("{}:{}", cfg.client_id, cfg.client_secret));
    let v = curl_json(&format!(
        "url = {}\nheader = {}\nheader = \"Content-Type: application/x-www-form-urlencoded\"\nheader = \"User-Agent: workboard-server\"\ndata = {}\n",
        quoted(&format!("https://api.figma.com{}", path)),
        quoted(&format!("Authorization: Basic {}", basic)),
        quoted(form)
    ))?;
    let access = v
        .get("access_token")
        .and_then(|t| t.as_str())
        .ok_or_else(|| FigmaErr::Other("Figma gave no token".into()))?;
    Ok(Tokens {
        access: access.to_string(),
        refresh: v
            .get("refresh_token")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string(),
        expires_in: v.get("expires_in").and_then(|e| e.as_i64()).unwrap_or(0),
    })
}

impl FigmaApi for FigmaCurl {
    fn token(&self, cfg: &FigmaCfg, code: &str) -> Result<Tokens, FigmaErr> {
        oauth(
            cfg,
            "/v1/oauth/token",
            &format!(
                "redirect_uri={}&code={}&grant_type=authorization_code",
                wb_net::pct_encode(&cfg.redirect_uri()),
                wb_net::pct_encode(code)
            ),
        )
    }

    fn refresh(&self, cfg: &FigmaCfg, refresh: &str) -> Result<Tokens, FigmaErr> {
        oauth(
            cfg,
            "/v1/oauth/refresh",
            &format!("refresh_token={}", wb_net::pct_encode(refresh)),
        )
    }

    fn me(&self, access: &str) -> Result<(String, String), FigmaErr> {
        let v = api(access, "GET", "/v1/me", None)?;
        let id = match v.get("id") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => return Err(FigmaErr::Other("Figma didn't say who signed in".into())),
        };
        let handle = v.get("handle").and_then(|h| h.as_str()).unwrap_or("");
        Ok((id, handle.to_string()))
    }

    fn file_name(&self, access: &str, key: &str) -> Result<String, FigmaErr> {
        let v = api(access, "GET", &format!("/v1/files/{}/meta", key), None)?;
        Ok(v.get("file")
            .and_then(|f| f.get("name"))
            .or(v.get("name"))
            .and_then(|n| n.as_str())
            .unwrap_or(key)
            .to_string())
    }

    fn add_webhook(
        &self,
        access: &str,
        key: &str,
        endpoint: &str,
        passcode: &str,
    ) -> Result<String, FigmaErr> {
        let v = api(
            access,
            "POST",
            "/v2/webhooks",
            Some(&json!({
                "event_type": "FILE_COMMENT",
                "context": "file",
                "context_id": key,
                "endpoint": endpoint,
                "passcode": passcode,
                "description": "Workboard: comments in a channel",
            })),
        )?;
        match v.get("id") {
            Some(Value::String(s)) => Ok(s.clone()),
            Some(Value::Number(n)) => Ok(n.to_string()),
            _ => Err(FigmaErr::Other("Figma gave no webhook id".into())),
        }
    }

    fn remove_webhook(&self, access: &str, id: &str) -> Result<(), FigmaErr> {
        api(access, "DELETE", &format!("/v2/webhooks/{}", id), None).map(|_| ())
    }
}

/// The server's Figma app and what asks Figma for it.
#[derive(Debug)]
pub struct FigmaSetup {
    pub cfg: FigmaCfg,
    pub api: Arc<dyn FigmaApi>,
}

/// From figma.json in `root`; None (said once) when it isn't set up.
pub(crate) fn setup_from(root: &Path) -> Option<Arc<FigmaSetup>> {
    match load_figma(root) {
        Ok(cfg) => {
            println!("Figma on (events at {})", cfg.endpoint());
            Some(Arc::new(FigmaSetup {
                cfg,
                api: Arc::new(FigmaCurl),
            }))
        }
        Err(why) => {
            println!("Figma off: {}", why);
            None
        }
    }
}

/// A member's connected Figma account, with its tokens.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
pub struct Account {
    pub member: u64,
    pub user_id: String,
    pub handle: String,
    pub access: String,
    pub refresh: String,
    /// when `access` stops working (unix ms)
    pub expires: i64,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("member", &self.member)
            .field("handle", &self.handle)
            .finish_non_exhaustive()
    }
}

/// A channel's subscription to a file's comments.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
pub struct Sub {
    pub channel: u64,
    pub file_key: String,
    pub file_name: String,
    /// the webhook on Figma (shared by the workspace's channels on one file)
    pub webhook: String,
    pub passcode: String,
    /// whose Figma account made the webhook (and removes it)
    pub owner: u64,
    pub features: Vec<String>,
    /// who subscribed: the messages are theirs
    pub creator: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lang: String,
}

impl std::fmt::Debug for Sub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sub")
            .field("channel", &self.channel)
            .field("file_key", &self.file_key)
            .field("webhook", &self.webhook)
            .finish_non_exhaustive()
    }
}

/// Figma as a workspace keeps it (server.json).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct FigmaSaved {
    pub accounts: Vec<Account>,
    pub subs: Vec<Sub>,
}

impl FigmaSaved {
    pub fn is_empty(&self) -> bool {
        self.accounts.is_empty() && self.subs.is_empty()
    }
}

/// The file key in a Figma address (figma.com/design/<key>/..., /file/,
/// /board/, /proto/, ...) or a bare key. None when it isn't one.
pub fn file_key(typed: &str) -> Option<String> {
    let t = typed.trim().trim_start_matches('<').trim_end_matches('>');
    let t = t
        .strip_prefix("https://")
        .or_else(|| t.strip_prefix("http://"))
        .unwrap_or(t);
    let key = match t
        .strip_prefix("www.figma.com/")
        .or_else(|| t.strip_prefix("figma.com/"))
    {
        Some(path) => {
            let mut parts = path.split(['/', '?', '#']);
            let _kind = parts.next()?;
            parts.next()?
        }
        None if !t.contains('/') => t,
        None => return None,
    };
    (key.len() >= 10 && key.len() <= 64 && key.chars().all(|c| c.is_ascii_alphanumeric()))
        .then(|| key.to_string())
}

/// What the server writes for Figma, in `lang`.
pub fn say(lang: &str, en: &str) -> String {
    if lang != "ko" {
        return en.to_string();
    }
    match en {
        "New comment" => "새 댓글",
        "New reply" => "새 답글",
        "Mentions: {}" => "멘션: {}",
        "Open in Figma" => "Figma에서 열기",
        "new comments" => "새 댓글",
        "comments that mention someone" => "멘션이 있는 댓글",
        "Subscribed to {}. This channel will get {}." => {
            "{}을(를) 구독했습니다. 이 채널에 {} 알림이 옵니다."
        }
        "Unsubscribed from {}." => "{} 구독을 해지했습니다.",
        "This channel is subscribed to:" => "이 채널이 구독 중인 Figma 파일:",
        "This channel isn't subscribed to any Figma file. Try /figma subscribe <file address>." => {
            "이 채널은 구독 중인 Figma 파일이 없습니다. /figma subscribe <파일 주소> 로 구독하세요."
        }
        _ => en,
    }
    .to_string()
}

fn features_text(lang: &str, features: &[String]) -> String {
    if features.iter().any(|f| f == "comments") {
        say(lang, "new comments")
    } else {
        say(lang, "comments that mention someone")
    }
}

/// A new comment as a FILE_COMMENT event tells it.
#[derive(Clone, Debug, PartialEq)]
pub struct Comment {
    pub file_key: String,
    pub file_name: String,
    pub reply: bool,
    pub by: String,
    pub text: String,
    /// the handles it mentions
    pub mentions: Vec<String>,
}

impl Comment {
    pub fn of(v: &Value) -> Option<Comment> {
        let handle = |u: &Value| {
            u.get("handle")
                .and_then(|h| h.as_str())
                .unwrap_or("")
                .to_string()
        };
        let users: Vec<(String, String)> = wb_sync::json::array_at(v, "mentions")
            .iter()
            .map(|u| (id_text(u.get("id")), handle(u)))
            .collect();
        let mut text = String::new();
        for f in wb_sync::json::array_at(v, "comment") {
            if let Some(t) = f.get("text").and_then(|t| t.as_str()) {
                text.push_str(t);
            } else if let Some(m) = f.get("mention") {
                let id = id_text(Some(m));
                let name = users
                    .iter()
                    .find(|(i, _)| *i == id)
                    .map(|(_, h)| h.clone())
                    .unwrap_or_default();
                text.push('@');
                text.push_str(&name);
            }
        }
        Some(Comment {
            file_key: v.get("file_key")?.as_str()?.to_string(),
            file_name: v
                .get("file_name")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string(),
            reply: v
                .get("parent_id")
                .is_some_and(|p| !p.is_null() && id_text(Some(p)) != "" && id_text(Some(p)) != "0"),
            by: v.get("triggered_by").map(handle).unwrap_or_default(),
            text: text.trim().chars().take(4_000).collect(),
            mentions: users
                .into_iter()
                .map(|(_, h)| h)
                .filter(|h| !h.is_empty())
                .collect(),
        })
    }

    pub fn text(&self, lang: &str) -> String {
        let mut out = format!(
            "**{}** · {}\n{}: {}",
            say(
                lang,
                if self.reply {
                    "New reply"
                } else {
                    "New comment"
                }
            ),
            self.file_name,
            self.by,
            self.text
        );
        if !self.mentions.is_empty() {
            let names: Vec<String> = self.mentions.iter().map(|m| format!("@{}", m)).collect();
            out.push('\n');
            out.push_str(&fill(&say(lang, "Mentions: {}"), &[&names.join(", ")]));
        }
        out.push_str(&format!(
            "\n[{}](https://www.figma.com/file/{})",
            say(lang, "Open in Figma"),
            self.file_key
        ));
        out
    }
}

/// An id as text (Figma sends some as numbers, some as strings).
fn id_text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// What a workspace's connected account turned out to be.
type Linked = Result<Account, String>;

impl Hub {
    fn figma_manager(&self, member: u64) -> Result<(), String> {
        if self.state().saved.role_of(member).manages() {
            Ok(())
        } else {
            Err("Only an owner or admin can set up Figma.".into())
        }
    }

    fn figma_setup(&self) -> Result<Arc<FigmaSetup>, String> {
        self.figma
            .clone()
            .ok_or_else(|| "Figma isn't set up on this server.".to_string())
    }

    /// Figma as `member` is told it: who connected an account (never its
    /// tokens) and the subscriptions of the channels they can see.
    pub(crate) fn figma_info(&self, member: u64) -> wb_net::FigmaInfo {
        let g = self.state();
        let f = &g.saved.figma;
        wb_net::FigmaInfo {
            ready: self.figma.is_some(),
            accounts: f
                .accounts
                .iter()
                .map(|a| wb_net::FigmaAccount {
                    member: a.member,
                    handle: a.handle.clone(),
                })
                .collect(),
            subs: f
                .subs
                .iter()
                .filter(|s| sees_channel(g.canon.as_deref(), s.channel, member))
                .map(|s| wb_net::FigmaSub {
                    channel: s.channel,
                    file_key: s.file_key.clone(),
                    file_name: s.file_name.clone(),
                    features: s.features.clone(),
                })
                .collect(),
        }
    }

    /// Owner or admin: the Figma page that connects their Figma account
    /// (it comes back to /figma/callback).
    pub(crate) fn figma_connect(&self, member: u64) -> Result<String, String> {
        self.figma_manager(member)?;
        let setup = self.figma_setup()?;
        let state = hex(&random_bytes::<16>());
        {
            let mut all = self.figma_states.locked();
            all.retain(|_, (_, at)| at.elapsed().as_secs() < STATE_SECS);
            if all.len() >= MAX_STATES {
                if let Some(k) = all
                    .iter()
                    .min_by_key(|(_, (_, at))| *at)
                    .map(|(k, _)| k.clone())
                {
                    all.remove(&k);
                }
            }
            all.insert(state.clone(), (member, std::time::Instant::now()));
        }
        Ok(format!(
            "https://www.figma.com/oauth?client_id={}&redirect_uri={}&scope={}&state={}&response_type=code",
            wb_net::pct_encode(&setup.cfg.client_id),
            wb_net::pct_encode(&setup.cfg.redirect_uri()),
            wb_net::pct_encode(SCOPES),
            state
        ))
    }

    fn take_figma_state(&self, state: &str) -> Option<u64> {
        let mut all = self.figma_states.locked();
        let key = all.keys().find(|k| same(k, state))?.clone();
        let (member, at) = all.remove(&key)?;
        (at.elapsed().as_secs() < STATE_SECS).then_some(member)
    }

    /// Keep `account` as its member's Figma account (in place of an earlier one).
    pub(crate) fn figma_link(&self, account: Account) -> Result<(), String> {
        self.figma_manager(account.member)?;
        let mut g = self.state();
        let accounts = &mut g.saved.figma.accounts;
        accounts.retain(|a| a.member != account.member);
        accounts.push(account);
        g.dirty = true;
        Ok(())
    }

    /// Forget `member`'s Figma account. The webhooks it made keep posting
    /// until their channels unsubscribe.
    pub(crate) fn figma_disconnect(&self, member: u64) -> Result<(), String> {
        let mut g = self.state();
        g.saved.figma.accounts.retain(|a| a.member != member);
        g.dirty = true;
        Ok(())
    }

    /// `member`'s account with an access token that works now (refreshed
    /// when it is about to run out, and kept).
    fn figma_account(&self, setup: &FigmaSetup, member: u64) -> Linked {
        let acct = self
            .state()
            .saved
            .figma
            .accounts
            .iter()
            .find(|a| a.member == member)
            .cloned()
            .ok_or("Connect your Figma account first: Add apps > Figma.")?;
        if acct.expires > now_ms() + 60_000 {
            return Ok(acct);
        }
        let t = setup.api.refresh(&setup.cfg, &acct.refresh).map_err(|e| {
            eprintln!("Figma refresh for member {}: {}", member, e);
            "Your Figma sign-in ran out. Press Connect Figma again in Add apps > Figma.".to_string()
        })?;
        let mut g = self.state();
        let a = g
            .saved
            .figma
            .accounts
            .iter_mut()
            .find(|a| a.member == member)
            .ok_or("Connect your Figma account first: Add apps > Figma.")?;
        a.access = t.access;
        if !t.refresh.is_empty() {
            a.refresh = t.refresh;
        }
        a.expires = now_ms() + t.expires_in * 1000;
        let a = a.clone();
        g.dirty = true;
        Ok(a)
    }

    /// Owner or admin: stop posting file `key`'s comments in `channel`; the
    /// webhook goes too when no other channel here uses it.
    pub(crate) fn figma_unsubscribe(
        &self,
        member: u64,
        channel: u64,
        key: &str,
    ) -> Result<String, String> {
        self.figma_manager(member)?;
        let setup = self.figma_setup()?;
        let gone = {
            let mut g = self.state();
            if !sees_channel(g.canon.as_deref(), channel, member) {
                return Err("That conversation isn't there for you.".into());
            }
            let subs = &mut g.saved.figma.subs;
            let Some(i) = subs
                .iter()
                .position(|s| s.channel == channel && s.file_key == key)
            else {
                return Err("This channel isn't subscribed to that file.".into());
            };
            let gone = subs.remove(i);
            let shared = subs.iter().any(|s| s.webhook == gone.webhook);
            g.dirty = true;
            (gone, shared)
        };
        let (sub, shared) = gone;
        if !shared {
            match self.figma_account(&setup, sub.owner) {
                Ok(a) => {
                    if let Err(e) = setup.api.remove_webhook(&a.access, &sub.webhook) {
                        eprintln!("Figma webhook {} not removed: {}", sub.webhook, e);
                    }
                }
                // its next event is answered 400, which stops it
                Err(_) => eprintln!(
                    "Figma webhook {} left to stop itself: its account is gone",
                    sub.webhook
                ),
            }
        }
        Ok(sub.file_name)
    }

    /// Owner or admin with a connected Figma account: subscribe `channel` to
    /// file `key`'s comments. The subscription as kept.
    pub(crate) fn figma_subscribe(
        &self,
        member: u64,
        channel: u64,
        key: &str,
        features: Vec<String>,
        lang: &str,
    ) -> Result<Sub, String> {
        let setup = self.figma_setup()?;
        if !self.state().saved.role_of(member).manages() {
            return Err("Only an owner or admin can subscribe a channel to Figma.".into());
        }
        if !sees_channel(self.state().canon.as_deref(), channel, member) {
            return Err("That conversation isn't there for you.".into());
        }
        let acct = self.figma_account(&setup, member)?;
        // the file as this person's account sees it
        let name = setup.api.file_name(&acct.access, key).map_err(|e| {
            eprintln!("Figma file {} for member {}: {}", key, member, e);
            "Your Figma account can't open that file.".to_string()
        })?;
        let existing = {
            let g = self.state();
            let subs = &g.saved.figma.subs;
            if let Some(s) = subs
                .iter()
                .find(|s| s.channel == channel && s.file_key == key)
            {
                Some((
                    Some(s.clone()),
                    s.webhook.clone(),
                    s.passcode.clone(),
                    s.owner,
                ))
            } else {
                if subs.len() >= MAX_SUBS {
                    return Err("There are too many Figma subscriptions.".into());
                }
                subs.iter()
                    .find(|s| s.file_key == key)
                    .map(|s| (None, s.webhook.clone(), s.passcode.clone(), s.owner))
            }
        };
        let (same_sub, webhook, passcode, owner) = match existing {
            Some(e) => e,
            None => {
                let passcode = hex(&random_bytes::<24>());
                let id = setup
                    .api
                    .add_webhook(&acct.access, key, &setup.cfg.endpoint(), &passcode)
                    .map_err(|e| {
                        eprintln!("Figma webhook on {} for member {}: {}", key, member, e);
                        "Figma didn't let you add comment notifications to that file. You need edit access to it.".to_string()
                    })?;
                (None, id, passcode, member)
            }
        };
        let mut g = self.state();
        let subs = &mut g.saved.figma.subs;
        let i = match same_sub.and_then(|_| {
            subs.iter()
                .position(|s| s.channel == channel && s.file_key == key)
        }) {
            Some(i) => i,
            None => {
                subs.push(Sub {
                    channel,
                    file_key: key.to_string(),
                    webhook,
                    passcode,
                    owner,
                    ..Default::default()
                });
                subs.len() - 1
            }
        };
        let s = &mut subs[i];
        s.file_name = name;
        s.creator = member;
        s.lang = lang.to_string();
        s.features = features;
        let s = s.clone();
        g.dirty = true;
        Ok(s)
    }

    /// The subscriptions here an event for `webhook` with `passcode` is
    /// for: None when no webhook here has that id; Some(empty) when the
    /// passcode is wrong.
    fn figma_subs_for(&self, webhook: &str, passcode: &str) -> Option<Vec<Sub>> {
        let g = self.state();
        let mine: Vec<&Sub> = g
            .saved
            .figma
            .subs
            .iter()
            .filter(|s| s.webhook == webhook)
            .collect();
        if mine.is_empty() {
            return None;
        }
        Some(
            mine.into_iter()
                .filter(|s| same(&s.passcode, passcode))
                .cloned()
                .collect(),
        )
    }

    /// Post `c` in each of `subs` that wants it. How many.
    fn figma_post(self: &Arc<Self>, subs: &[Sub], c: &Comment) -> usize {
        subs.iter()
            .filter(|s| {
                s.features.iter().any(|f| f == "comments")
                    || (s.features.iter().any(|f| f == "mentions") && !c.mentions.is_empty())
            })
            .filter(|s| s.file_key == c.file_key)
            .filter(|s| self.post_as_bot(s.creator, s.channel, None, &c.text(&s.lang), BOT))
            .count()
    }

    /// "/figma <text>" from `member` in `channel` (thread `parent`), who
    /// reads `lang`: subscribe, unsubscribe or list.
    pub(crate) fn figma_command(
        self: &Arc<Self>,
        member: u64,
        channel: u64,
        parent: Option<u64>,
        text: &str,
        lang: &str,
    ) -> Result<(), String> {
        self.figma_setup()?;
        let usage = "Try /figma subscribe <file address>, /figma unsubscribe <file address> or /figma subscribe list.";
        let words: Vec<String> = text.split_whitespace().map(|w| w.to_string()).collect();
        let verb = words.first().map(|w| w.to_lowercase()).unwrap_or_default();
        let arg = words.get(1).map(|w| w.to_lowercase());
        let say_here = |t: &str| {
            self.post_as_bot(member, channel, parent, t, BOT);
        };
        match (verb.as_str(), arg.as_deref()) {
            ("subscribe", Some("list")) | ("list", _) => {
                let mine: Vec<Sub> = self
                    .state()
                    .saved
                    .figma
                    .subs
                    .iter()
                    .filter(|s| s.channel == channel)
                    .cloned()
                    .collect();
                let t = if mine.is_empty() {
                    say(
                        lang,
                        "This channel isn't subscribed to any Figma file. Try /figma subscribe <file address>.",
                    )
                } else {
                    let mut t = say(lang, "This channel is subscribed to:");
                    for s in &mine {
                        t.push_str(&format!(
                            "\n- [{}](https://www.figma.com/file/{}) ({})",
                            s.file_name.replace(['[', ']'], ""),
                            s.file_key,
                            features_text(lang, &s.features)
                        ));
                    }
                    t
                };
                say_here(&t);
                Ok(())
            }
            ("subscribe", Some(_)) => {
                let key = file_key(&words[1]).ok_or(usage)?;
                let mut features: Vec<String> = vec![];
                for w in &words[2..] {
                    let f = w.to_lowercase();
                    if !FEATURES.contains(&f.as_str()) {
                        return Err("Figma posts comments or only mentions: /figma subscribe <file address> mentions.".into());
                    }
                    if !features.contains(&f) {
                        features.push(f);
                    }
                }
                if features.is_empty() {
                    features.push(FEATURES[0].to_string());
                }
                let sub = self.figma_subscribe(member, channel, &key, features, lang)?;
                say_here(&fill(
                    &say(lang, "Subscribed to {}. This channel will get {}."),
                    &[&sub.file_name, &features_text(lang, &sub.features)],
                ));
                Ok(())
            }
            ("unsubscribe", Some(_)) => {
                let key = file_key(&words[1]).ok_or(usage)?;
                let name = self.figma_unsubscribe(member, channel, &key)?;
                say_here(&fill(&say(lang, "Unsubscribed from {}."), &[&name]));
                Ok(())
            }
            _ => Err(usage.into()),
        }
    }
}

pub(crate) fn routes(r: Arc<registry::Registry>) -> Router {
    Router::new()
        .route("/figma/events", axum::routing::post(events_route))
        .route("/figma/callback", get(callback_route))
        .with_state(r)
}

/// POST /figma/events: an event of a webhook the server made.
async fn events_route(
    State(r): State<Arc<registry::Registry>>,
    body: axum::body::Bytes,
) -> Response {
    if r.first().figma.is_none() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Figma isn't set up on this server",
        )
            .into_response();
    }
    let Ok(v) = serde_json::from_slice::<Value>(&body) else {
        return (StatusCode::BAD_REQUEST, "not JSON").into_response();
    };
    let hubs = r.all();
    let code = tokio::task::spawn_blocking(move || take_event(&hubs, &v))
        .await
        .unwrap_or(500);
    (
        StatusCode::from_u16(code).unwrap_or(StatusCode::OK),
        if code == 200 { "ok" } else { "no" },
    )
        .into_response()
}

/// Do what a Figma event calls for; the HTTP status to answer (400 for a
/// webhook that isn't ours or a wrong passcode: Figma then stops it).
pub(crate) fn take_event(hubs: &[Arc<Hub>], v: &Value) -> u16 {
    let webhook = id_text(v.get("webhook_id"));
    let passcode = v.get("passcode").and_then(|p| p.as_str()).unwrap_or("");
    if webhook.is_empty() || passcode.is_empty() {
        return 400;
    }
    let mut posted_to = vec![];
    for h in hubs {
        match h.figma_subs_for(&webhook, passcode) {
            Some(subs) if !subs.is_empty() => posted_to.push((h.clone(), subs)),
            _ => {}
        }
    }
    if posted_to.is_empty() {
        // a webhook nobody here has (unsubscribed), or a wrong passcode
        return 400;
    }
    if v.get("event_type").and_then(|e| e.as_str()) == Some("FILE_COMMENT") {
        if let Some(c) = Comment::of(v) {
            for (h, subs) in &posted_to {
                h.figma_post(subs, &c);
            }
        }
    }
    200
}

/// GET /figma/callback: back from signing in on Figma.
async fn callback_route(
    State(r): State<Arc<registry::Registry>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let page = tokio::task::spawn_blocking(move || callback(&r, &q))
        .await
        .unwrap_or_else(|_| page("Something went wrong. Try again."));
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        page,
    )
        .into_response()
}

fn page(text: &str) -> String {
    service_page("Figma", text, None)
}

fn callback(r: &registry::Registry, q: &HashMap<String, String>) -> String {
    let Some(setup) = r.first().figma.clone() else {
        return page("Figma isn't set up on this server.");
    };
    let state = q.get("state").map(|s| s.as_str()).unwrap_or("");
    let found = (!state.is_empty())
        .then(|| {
            r.all()
                .into_iter()
                .find_map(|h| h.take_figma_state(state).map(|m| (h, m)))
        })
        .flatten();
    let Some((hub, member)) = found else {
        return page(
            "This sign-in link was used already or is too old. Press Connect Figma in Workboard again.",
        );
    };
    let Some(code) = q.get("code").filter(|c| !c.is_empty()) else {
        return page("Figma didn't sign you in. Press Connect Figma in Workboard again.");
    };
    let account = (|| -> Result<Account, FigmaErr> {
        let t = setup.api.token(&setup.cfg, code)?;
        let (user_id, handle) = setup.api.me(&t.access)?;
        Ok(Account {
            member,
            user_id,
            handle,
            access: t.access,
            refresh: t.refresh,
            expires: now_ms() + t.expires_in * 1000,
        })
    })();
    let account = match account {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Figma sign-in: {}", e);
            return page("Figma didn't answer as it should. Try Connect Figma again in a moment.");
        }
    };
    let handle = account.handle.clone();
    match hub.figma_link(account) {
        Ok(()) => page(&format!(
            "Connected your Figma account {} to {}. Go back to Workboard and type /figma subscribe <file address> in a channel.",
            handle,
            if hub.name().is_empty() {
                "the workspace".to_string()
            } else {
                hub.name()
            },
        )),
        Err(why) => page(&why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_keys_are_read_from_figma_addresses() {
        for typed in [
            "https://www.figma.com/design/AbCdEf1234567890/Home?node-id=1-2",
            "https://www.figma.com/file/AbCdEf1234567890/Home",
            "figma.com/board/AbCdEf1234567890",
            "<https://www.figma.com/design/AbCdEf1234567890>",
            "AbCdEf1234567890",
        ] {
            assert_eq!(
                file_key(typed).as_deref(),
                Some("AbCdEf1234567890"),
                "{typed}"
            );
        }
        assert_eq!(
            file_key("https://example.com/design/AbCdEf1234567890"),
            None
        );
        assert_eq!(file_key("https://www.figma.com/design"), None);
        assert_eq!(file_key("short"), None);
    }

    #[test]
    fn comments_read_their_text_mentions_and_replies() {
        let v = json!({
            "event_type": "FILE_COMMENT", "file_key": "AbCdEf1234567890", "file_name": "Home",
            "comment": [{"text": "Can "}, {"mention": "42"}, {"text": " check the header?"}],
            "mentions": [{"id": "42", "handle": "Bo"}],
            "triggered_by": {"id": "7", "handle": "Ann"},
            "comment_id": "100", "webhook_id": "9", "passcode": "x"
        });
        let c = Comment::of(&v).unwrap();
        assert!(!c.reply);
        assert_eq!(c.text, "Can @Bo check the header?");
        assert_eq!(
            c.text("en"),
            "**New comment** · Home\nAnn: Can @Bo check the header?\nMentions: @Bo\n[Open in Figma](https://www.figma.com/file/AbCdEf1234567890)"
        );
        assert!(c.text("ko").starts_with("**새 댓글** · Home\n"));
        let mut r = v.clone();
        r["parent_id"] = json!("100");
        r["mentions"] = json!([]);
        let c = Comment::of(&r).unwrap();
        assert!(c.reply && c.mentions.is_empty());
        assert!(c.text("en").starts_with("**New reply**"));
    }
}
