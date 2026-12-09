// GitHub, the way Slack's GitHub app works: one GitHub App for the whole
// server, installed on an organization; a channel subscribes to a
// repository with "/github subscribe owner/repo" and its pull requests are
// posted there under the name "GitHub". No workflow file or secret in each
// repository: GitHub sends every event of the installation to this server.
//
// Set up by the server's keeper in github.json in the server folder (see
// docs/github.md): the App's name in its address (`app_slug`), its OAuth
// client id and secret, and the webhook secret. Without it every address
// here answers 503 and /github isn't offered.
//
//   POST /github/events     what GitHub sends (the App's webhook URL). Taken
//                           only with a right X-Hub-Signature-256 (HMAC-SHA256
//                           of the body with the webhook secret); 401 else.
//   GET /github/callback    where GitHub sends the browser back after someone
//                           signed in there (the App's callback URL), with
//                           `code` and the `state` the server made.
//
// Which workspace gets what: an owner or admin presses Connect GitHub (Add
// apps > GitHub). The server makes a one-time `state` for that workspace and
// person, and the browser signs in to GitHub with it. Back here, the code
// becomes that person's GitHub token for a moment, and GitHub tells which
// installations of the App they may see and, in each, which repositories
// (`/user/installations`, `/user/installations/<id>/repositories`). Those
// are kept in the workspace (`GithubSaved`); the token is thrown away. So a
// workspace is only ever tied to an installation someone with access to it
// connected, and a channel can only subscribe to a repository on that list:
// an installation id typed into an address, or a repository nobody of the
// workspace can see on GitHub, gets nothing. An event is posted only in the
// workspaces its installation is connected to, only in channels subscribed
// to its repository (by id, so a rename keeps working).
//
// Who may: owners and admins connect, disconnect, subscribe and unsubscribe
// (in channels they can see); anyone who sees a channel can list its
// subscriptions. Each workspace keeps its own in its server.json.
//
// What is posted, by feature: `pulls`, pull requests opened, merged and
// closed without merging (a draft counts as opened when it is marked ready
// for review; reopening isn't posted); `issues`, issues opened and closed;
// `reviews`, reviews submitted (approved, changes requested, or a comment
// with words). Each message carries a `github` card (kind, repository,
// number, title, link, who, and an opened one's description) that newer
// apps draw as Slack does; its text is what older apps show. A subscription gets `DEFAULTS` unless it names features;
// `reviews` is turned on by naming it. Another kind (deployment statuses)
// would be another feature name in `FEATURES` and another arm in `note_of`.

use super::*;
use axum::extract::Query;
use std::collections::HashMap;

/// The server's GitHub App setup, in the server folder.
pub const GITHUB_FILE: &str = "github.json";
/// What subscriptions can post.
pub const FEATURES: [&str; 3] = ["pulls", "issues", "reviews"];
/// What a subscription that names no feature gets.
pub const DEFAULTS: [&str; 2] = ["pulls", "issues"];
/// Which `DEFAULTS` a workspace's subscriptions were made with: 1 when
/// they were `pulls` alone (before issues), 2 since.
const DEFAULTS_VERSION: u32 = 2;
/// What a feature that isn't one is told.
const NOT_A_FEATURE: &str =
    "GitHub can post pulls, issues and reviews: /github subscribe owner/repo reviews.";
/// The name GitHub's messages go under.
pub const BOT: &str = "GitHub";
/// A Connect GitHub sign-in must come back within this long.
const STATE_SECS: u64 = 10 * 60;
/// At most this many sign-ins wait at once in a workspace.
const MAX_STATES: usize = 100;
/// At most this many subscriptions in a workspace.
const MAX_SUBS: usize = 200;
/// At most this many repositories are read of one installation.
const MAX_REPOS: usize = 1_000;

/// github.json.
#[derive(Deserialize, Default, Clone)]
pub struct GithubCfg {
    /// The App's name in its address: github.com/apps/<slug>.
    #[serde(default)]
    pub app_slug: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default)]
    pub webhook_secret: String,
}

impl std::fmt::Debug for GithubCfg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // the secrets stay out of logs
        f.debug_struct("GithubCfg")
            .field("app_slug", &self.app_slug)
            .field("client_id", &self.client_id)
            .finish_non_exhaustive()
    }
}

impl GithubCfg {
    fn complete(&self) -> bool {
        [
            &self.app_slug,
            &self.client_id,
            &self.client_secret,
            &self.webhook_secret,
        ]
        .iter()
        .all(|v| !v.trim().is_empty())
    }

    /// Where the App is installed on an organization.
    pub fn install_url(&self) -> String {
        format!(
            "https://github.com/apps/{}/installations/new",
            self.app_slug
        )
    }
}

/// github.json from `root`: Err says why GitHub is off.
pub fn load_github(root: &Path) -> Result<GithubCfg, String> {
    let s = std::fs::read_to_string(root.join(GITHUB_FILE))
        .map_err(|_| format!("not set up (no {})", GITHUB_FILE))?;
    let cfg: GithubCfg =
        serde_json::from_str(&s).map_err(|e| format!("{} doesn't read: {}", GITHUB_FILE, e))?;
    if !cfg.complete() {
        return Err(format!(
            "{} needs app_slug, client_id, client_secret and webhook_secret",
            GITHUB_FILE
        ));
    }
    Ok(cfg)
}

/// An installation of the App as GitHub tells it.
#[derive(Clone, Debug, PartialEq)]
pub struct Installation {
    pub id: u64,
    /// the organization or person it is installed on
    pub account: String,
}

/// What asks GitHub for a person who signed in (curl, or the tests' stand-in).
pub trait GithubApi: Send + Sync + std::fmt::Debug {
    /// The person's token for the `code` GitHub sent back.
    fn user_token(&self, cfg: &GithubCfg, code: &str) -> Result<String, String>;
    /// The installations of the App the token's person may see.
    fn installations(&self, token: &str) -> Result<Vec<Installation>, String>;
    /// The repositories they may see in installation `id`.
    fn repos(&self, token: &str, id: u64) -> Result<Vec<Repo>, String>;
}

/// GitHub's API through the system's curl. Tokens and secrets go on curl's
/// stdin (a curl config), never in its arguments.
#[derive(Debug)]
pub struct GithubCurl;

/// A value in a curl config line, quoted.
fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn curl_config(config: &str) -> Result<Value, String> {
    let args = [
        "--silent",
        "--show-error",
        "--fail",
        "--max-time",
        "15",
        "--max-filesize",
        "5000000",
        "--proto",
        "=https",
        "--config",
        "-",
    ];
    let out = crate::curl::run("curl", &args, config.as_bytes())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("GitHub's answer doesn't read: {}", e))
}

fn api_get(token: &str, path: &str) -> Result<Value, String> {
    curl_config(&format!(
        "url = {}\nheader = {}\nheader = \"Accept: application/vnd.github+json\"\nheader = \"X-GitHub-Api-Version: 2022-11-28\"\nheader = \"User-Agent: workboard-server\"\n",
        quoted(&format!("https://api.github.com{}", path)),
        quoted(&format!("Authorization: Bearer {}", token)),
    ))
}

impl GithubApi for GithubCurl {
    fn user_token(&self, cfg: &GithubCfg, code: &str) -> Result<String, String> {
        let form = format!(
            "client_id={}&client_secret={}&code={}",
            wb_net::pct_encode(&cfg.client_id),
            wb_net::pct_encode(&cfg.client_secret),
            wb_net::pct_encode(code)
        );
        let v = curl_config(&format!(
            "url = \"https://github.com/login/oauth/access_token\"\nheader = \"Accept: application/json\"\nheader = \"User-Agent: workboard-server\"\ndata = {}\n",
            quoted(&form)
        ))?;
        v.get("access_token")
            .and_then(|t| t.as_str())
            .map(|t| t.to_string())
            .ok_or_else(|| {
                v.get("error_description")
                    .or(v.get("error"))
                    .and_then(|e| e.as_str())
                    .unwrap_or("GitHub gave no token")
                    .to_string()
            })
    }

    fn installations(&self, token: &str) -> Result<Vec<Installation>, String> {
        let v = api_get(token, "/user/installations?per_page=100")?;
        Ok(wb_sync::json::array_at(&v, "installations")
            .iter()
            .filter_map(|i| {
                Some(Installation {
                    id: i.get("id")?.as_u64()?,
                    account: i.get("account")?.get("login")?.as_str()?.to_string(),
                })
            })
            .collect())
    }

    fn repos(&self, token: &str, id: u64) -> Result<Vec<Repo>, String> {
        let mut out = vec![];
        for page in 1..=MAX_REPOS / 100 {
            let v = api_get(
                token,
                &format!(
                    "/user/installations/{}/repositories?per_page=100&page={}",
                    id, page
                ),
            )?;
            let got = wb_sync::json::array_at(&v, "repositories");
            out.extend(got.iter().filter_map(|r| {
                Some(Repo {
                    id: r.get("id")?.as_u64()?,
                    name: r.get("full_name")?.as_str()?.to_string(),
                })
            }));
            if got.len() < 100 {
                break;
            }
        }
        Ok(out)
    }
}

/// The server's GitHub App and what asks GitHub for it.
#[derive(Debug)]
pub struct GithubSetup {
    pub cfg: GithubCfg,
    pub api: Arc<dyn GithubApi>,
}

/// From github.json in `root`; None (said once) when it isn't set up.
pub(crate) fn setup_from(root: &Path) -> Option<Arc<GithubSetup>> {
    match load_github(root) {
        Ok(cfg) => {
            println!("GitHub on (app {})", cfg.app_slug);
            Some(Arc::new(GithubSetup {
                cfg,
                api: Arc::new(GithubCurl),
            }))
        }
        Err(why) => {
            println!("GitHub off: {}", why);
            None
        }
    }
}

/// A repository: GitHub's id and "owner/repo".
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Repo {
    pub id: u64,
    pub name: String,
}

/// An installation connected to the workspace.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Install {
    pub id: u64,
    pub account: String,
    /// what the person who connected it could see in it
    #[serde(default)]
    pub repos: Vec<Repo>,
    /// who connected it
    #[serde(default)]
    pub by: u64,
}

/// A channel's subscription to a repository.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Sub {
    pub channel: u64,
    pub installation: u64,
    pub repo_id: u64,
    /// "owner/repo" as it was when subscribed (events say the current name)
    pub repo: String,
    pub features: Vec<String>,
    /// who subscribed: the messages are theirs
    pub creator: u64,
    /// the language they are written in ("ko", "en")
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lang: String,
}

/// GitHub as a workspace keeps it (server.json).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct GithubSaved {
    pub installs: Vec<Install>,
    pub subs: Vec<Sub>,
    /// the `DEFAULTS_VERSION` its subscriptions are up to (0 in a file
    /// written before there was one)
    #[serde(skip_serializing_if = "is_zero")]
    pub defaults: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl GithubSaved {
    pub fn is_empty(&self) -> bool {
        self.installs.is_empty() && self.subs.is_empty()
    }

    /// Bring subscriptions made with older `DEFAULTS` up to the current
    /// ones, once, as read from server.json: a subscription of `pulls`
    /// alone from before issues were posted gets `issues` too (`pulls` was
    /// all there was then, named or not). True when one changed.
    pub fn upgrade(&mut self) -> bool {
        let mut changed = false;
        if self.defaults < DEFAULTS_VERSION {
            for s in &mut self.subs {
                if s.features == ["pulls"] {
                    s.features.push("issues".into());
                    changed = true;
                }
            }
        }
        self.defaults = DEFAULTS_VERSION;
        changed
    }
}

/// Whether `header` (X-Hub-Signature-256: "sha256=<hex>") is the
/// HMAC-SHA256 of `body` with `secret`. Compared in constant time.
pub fn signed(secret: &str, body: &[u8], header: Option<&str>) -> bool {
    use hmac::{KeyInit, Mac};
    if secret.is_empty() {
        return false;
    }
    let Some(given) = header
        .and_then(|h| h.trim().strip_prefix("sha256="))
        .and_then(unhex)
    else {
        return false;
    };
    let mut mac =
        hmac::Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(body);
    mac.verify_slice(&given).is_ok()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// "owner/repo" from what was typed: also a github.com address, with or
/// without ".git". None when it isn't one.
pub fn repo_name(typed: &str) -> Option<String> {
    let t = typed.trim().trim_start_matches('<').trim_end_matches('>');
    let t = t
        .strip_prefix("https://")
        .or_else(|| t.strip_prefix("http://"))
        .unwrap_or(t);
    let t = t
        .strip_prefix("www.github.com/")
        .or_else(|| t.strip_prefix("github.com/"))
        .unwrap_or(t);
    let t = t.trim_end_matches('/');
    let t = t.strip_suffix(".git").unwrap_or(t);
    let (owner, repo) = t.split_once('/')?;
    let ok = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    };
    (ok(owner) && ok(repo)).then(|| format!("{}/{}", owner, repo))
}

/// What the server writes for GitHub, in `lang`.
pub fn say(lang: &str, en: &str) -> String {
    if lang != "ko" {
        return en.to_string();
    }
    match en {
        "Pull request opened" => "풀 리퀘스트 열림",
        "Pull request merged" => "풀 리퀘스트 머지됨",
        "Pull request closed without merging" => "풀 리퀘스트 머지 없이 닫힘",
        "Issue opened" => "이슈 열림",
        "Issue closed" => "이슈 닫힘",
        "Pull request approved" => "풀 리퀘스트 승인됨",
        "Changes requested" => "풀 리퀘스트 변경 요청됨",
        "Pull request reviewed" => "풀 리퀘스트 리뷰 댓글",
        "by {}" => "{}님",
        "pull requests" => "PR",
        "issues" => "이슈",
        "reviews" => "리뷰",
        "Unsubscribed from {} for {}." => "{}의 {} 알림을 껐습니다.",
        "Subscribed to {}: {}." => "{} 구독했습니다: {}",
        "Unsubscribed from {}." => "{} 구독을 해지했습니다.",
        "This channel is subscribed to:" => "이 채널이 구독 중인 저장소:",
        "This channel isn't subscribed to any repository. Try /github subscribe owner/repo." => {
            "이 채널은 구독 중인 저장소가 없습니다. /github subscribe owner/repo 로 구독하세요."
        }
        _ => en,
    }
    .to_string()
}

fn fill(pattern: &str, values: &[&str]) -> String {
    let mut out = pattern.to_string();
    for v in values {
        out = out.replacen("{}", v, 1);
    }
    out
}

/// What the features post, in words.
fn features_text(lang: &str, features: &[String]) -> String {
    features
        .iter()
        .map(|f| match f.as_str() {
            // short: what each brings is in docs/github.md and the GitHub
            // window, and a subscription's answer is one line
            "pulls" => say(lang, "pull requests"),
            "issues" => say(lang, "issues"),
            "reviews" => say(lang, "reviews"),
            other => other.to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A link's text that can't end the link early.
fn link_text(s: &str) -> String {
    s.replace('[', "(")
        .replace(']', ")")
        .replace('\n', " ")
        .chars()
        .take(200)
        .collect()
}

/// An event worth posting: which installation and repository it is of,
/// which feature posts it, and its text in each language.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub installation: u64,
    pub repo_id: u64,
    pub feature: &'static str,
    head: &'static str,
    /// What happened, for the card: "opened", "merged", "closed",
    /// "approved", "changes_requested" or "commented"
    kind: &'static str,
    /// "pull" or "issue"
    item: &'static str,
    repo: String,
    number: u64,
    title: String,
    url: String,
    by: String,
    /// An opened one's description, cut short; empty otherwise
    body: String,
}

/// How much of an opened pull request's or issue's description its card
/// carries, in characters.
const MAX_BODY: usize = 300;

impl Note {
    pub fn text(&self, lang: &str) -> String {
        format!(
            "**{}** · {}\n[#{} {}]({})\n{}",
            say(lang, self.head),
            self.repo,
            self.number,
            link_text(&self.title),
            self.url,
            fill(&say(lang, "by {}"), &[&self.by])
        )
    }

    /// The `github` card newer apps draw (src/model/types.rs `GithubCard`).
    pub fn card(&self) -> Value {
        let mut c = json!({
            "kind": self.kind,
            "item": self.item,
            "repo": self.repo,
            "number": self.number,
            "title": self.title,
            "url": self.url,
            "by": self.by,
        });
        if !self.body.is_empty() {
            c["body"] = json!(self.body);
        }
        json!({ "github": c })
    }
}

/// The note for GitHub event `event` (X-GitHub-Event) with `body`, when it
/// is one that is posted.
pub fn note_of(event: &str, body: &Value) -> Option<Note> {
    let installation = body.get("installation")?.get("id")?.as_u64()?;
    let repo = body.get("repository")?;
    let repo_id = repo.get("id")?.as_u64()?;
    let repo_name = repo.get("full_name")?.as_str()?.to_string();
    let by = body
        .get("sender")
        .and_then(|s| s.get("login"))
        .and_then(|l| l.as_str())
        .unwrap_or("")
        .to_string();
    let action = body.get("action")?.as_str()?;
    // what is posted of: the pull request or issue
    let (feature, head, kind, kind_of, item, url) = match event {
        "pull_request" => {
            let pr = body.get("pull_request")?;
            let draft = pr.get("draft").and_then(|d| d.as_bool()) == Some(true);
            let merged = pr.get("merged").and_then(|m| m.as_bool()) == Some(true);
            let (head, kind) = match action {
                "opened" if !draft => ("Pull request opened", "opened"),
                // a draft is opened for the channel when it is ready
                "ready_for_review" => ("Pull request opened", "opened"),
                "closed" if merged => ("Pull request merged", "merged"),
                // a draft's opening wasn't posted, so neither is its closing
                "closed" if !draft => ("Pull request closed without merging", "closed"),
                _ => return None,
            };
            ("pulls", head, kind, "pull", pr, pr.get("html_url")?)
        }
        "issues" => {
            let issue = body.get("issue")?;
            let (head, kind) = match action {
                "opened" => ("Issue opened", "opened"),
                "closed" => ("Issue closed", "closed"),
                _ => return None,
            };
            ("issues", head, kind, "issue", issue, issue.get("html_url")?)
        }
        "pull_request_review" if action == "submitted" => {
            let review = body.get("review")?;
            let words = review
                .get("body")
                .and_then(|b| b.as_str())
                .is_some_and(|b| !b.trim().is_empty());
            let state = review.get("state")?.as_str()?.to_ascii_lowercase();
            let (head, kind) = match state.as_str() {
                "approved" => ("Pull request approved", "approved"),
                "changes_requested" => ("Changes requested", "changes_requested"),
                // a reply to a line comment is a review without words too
                "commented" if words => ("Pull request reviewed", "commented"),
                _ => return None,
            };
            (
                "reviews",
                head,
                kind,
                "pull",
                body.get("pull_request")?,
                review.get("html_url")?,
            )
        }
        _ => return None,
    };
    let url = url.as_str()?;
    if !url.starts_with("https://") {
        return None;
    }
    let body = if kind == "opened" {
        let b = item
            .get("body")
            .and_then(|b| b.as_str())
            .unwrap_or("")
            .trim();
        let mut cut: String = b.chars().take(MAX_BODY).collect();
        if cut.len() < b.len() {
            cut.push('…');
        }
        cut
    } else {
        String::new()
    };
    Some(Note {
        installation,
        repo_id,
        feature,
        head,
        kind,
        item: kind_of,
        body,
        repo: repo_name,
        number: item.get("number")?.as_u64()?,
        title: item
            .get("title")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string(),
        url: url.to_string(),
        by,
    })
}

impl Hub {
    fn github_manager(&self, member: u64) -> Result<(), String> {
        if self.state().saved.role_of(member).manages() {
            Ok(())
        } else {
            Err("Only an owner or admin can set up GitHub.".into())
        }
    }

    fn github_setup(&self) -> Result<&Arc<GithubSetup>, String> {
        self.github
            .as_ref()
            .ok_or_else(|| "GitHub isn't set up on this server.".to_string())
    }

    /// GitHub as `member` is told it: the repositories only when they
    /// manage, the subscriptions of the channels they can see.
    pub(crate) fn github_info(&self, member: u64) -> wb_net::GithubInfo {
        let g = self.state();
        let manages = g.saved.role_of(member).manages();
        let gh = &g.saved.github;
        wb_net::GithubInfo {
            ready: self.github.is_some(),
            install_url: self
                .github
                .as_ref()
                .map(|s| s.cfg.install_url())
                .unwrap_or_default(),
            accounts: gh
                .installs
                .iter()
                .map(|i| wb_net::GithubAccount {
                    id: i.id,
                    login: i.account.clone(),
                    repos: if manages {
                        i.repos.iter().map(|r| r.name.clone()).collect()
                    } else {
                        vec![]
                    },
                })
                .collect(),
            subs: gh
                .subs
                .iter()
                .filter(|s| sees_channel(g.canon.as_deref(), s.channel, member))
                .map(|s| wb_net::GithubSub {
                    channel: s.channel,
                    repo: s.repo.clone(),
                    features: s.features.clone(),
                })
                .collect(),
        }
    }

    /// Owner or admin: the GitHub page that connects their GitHub accounts
    /// to the workspace (it comes back to /github/callback).
    pub(crate) fn github_connect(&self, member: u64) -> Result<String, String> {
        self.github_manager(member)?;
        let setup = self.github_setup()?;
        let state = self.github_state(member);
        Ok(format!(
            "https://github.com/login/oauth/authorize?client_id={}&state={}",
            wb_net::pct_encode(&setup.cfg.client_id),
            state
        ))
    }

    /// A new one-time state for `member`'s sign-in on GitHub.
    fn github_state(&self, member: u64) -> String {
        let state = hex(&random_bytes::<16>());
        let mut all = self.github_states.locked();
        all.retain(|_, (_, at)| at.elapsed().as_secs() < STATE_SECS);
        if all.len() >= MAX_STATES {
            if let Some(oldest) = all
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(k, _)| k.clone())
            {
                all.remove(&oldest);
            }
        }
        all.insert(state.clone(), (member, std::time::Instant::now()));
        state
    }

    /// The member a sign-in's `state` was made for, once (and only while it
    /// is fresh).
    fn take_github_state(&self, state: &str) -> Option<u64> {
        let mut all = self.github_states.locked();
        let key = all.keys().find(|k| same(k, state))?.clone();
        let (member, at) = all.remove(&key)?;
        (at.elapsed().as_secs() < STATE_SECS).then_some(member)
    }

    /// Keep the installations `member` was just shown on GitHub, with the
    /// repositories they may see in each (replacing what an earlier
    /// connect kept of the same installation).
    pub(crate) fn github_link(
        &self,
        member: u64,
        found: Vec<(Installation, Vec<Repo>)>,
    ) -> Result<(), String> {
        self.github_manager(member)?;
        let mut g = self.state();
        for (inst, mut repos) in found {
            repos.truncate(MAX_REPOS);
            let new = Install {
                id: inst.id,
                account: inst.account,
                repos,
                by: member,
            };
            match g.saved.github.installs.iter_mut().find(|i| i.id == new.id) {
                Some(i) => *i = new,
                None => g.saved.github.installs.push(new),
            }
        }
        g.dirty = true;
        Ok(())
    }

    /// Owner or admin: disconnect installation `id` and its subscriptions.
    pub(crate) fn github_disconnect(&self, member: u64, id: u64) -> Result<(), String> {
        self.github_manager(member)?;
        self.github_forget(id, None);
        Ok(())
    }

    /// Owner or admin: stop posting `features` of `repo` in `channel`, or
    /// all of it when `features` is empty. True when the subscription is
    /// still there with other features.
    pub(crate) fn github_unsubscribe(
        &self,
        member: u64,
        channel: u64,
        repo: &str,
        features: &[String],
    ) -> Result<bool, String> {
        self.github_manager(member)?;
        let mut g = self.state();
        if !sees_channel(g.canon.as_deref(), channel, member) {
            return Err("That conversation isn't there for you.".into());
        }
        let subs = &mut g.saved.github.subs;
        let Some(i) = subs
            .iter()
            .position(|s| s.channel == channel && s.repo.eq_ignore_ascii_case(repo))
        else {
            return Err("This channel isn't subscribed to that repository.".into());
        };
        subs[i]
            .features
            .retain(|f| !features.is_empty() && !features.contains(f));
        let left = !subs[i].features.is_empty();
        if !left {
            subs.remove(i);
        }
        g.dirty = true;
        Ok(left)
    }

    /// GitHub took installation `id` away (uninstalled), or only the
    /// repositories `repos` of it: forget them and their subscriptions.
    pub(crate) fn github_forget(&self, id: u64, repos: Option<&[u64]>) {
        let mut g = self.state();
        let gh = &mut g.saved.github;
        let before = (gh.installs.clone(), gh.subs.len());
        match repos {
            None => {
                gh.installs.retain(|i| i.id != id);
                gh.subs.retain(|s| s.installation != id);
            }
            Some(gone) => {
                for i in gh.installs.iter_mut().filter(|i| i.id == id) {
                    i.repos.retain(|r| !gone.contains(&r.id));
                }
                gh.subs
                    .retain(|s| !(s.installation == id && gone.contains(&s.repo_id)));
            }
        }
        let changed = (gh.installs.clone(), gh.subs.len()) != before;
        if changed {
            g.dirty = true;
        }
    }

    /// Post `note` in the channels of this workspace subscribed to its
    /// repository, when its installation is connected here. How many.
    pub(crate) fn github_post(self: &Arc<Self>, note: &Note) -> usize {
        let subs: Vec<Sub> = {
            let g = self.state();
            let gh = &g.saved.github;
            if !gh.installs.iter().any(|i| i.id == note.installation) {
                return 0;
            }
            gh.subs
                .iter()
                .filter(|s| {
                    s.installation == note.installation
                        && s.repo_id == note.repo_id
                        && s.features.iter().any(|f| f == note.feature)
                })
                .cloned()
                .collect()
        };
        subs.iter()
            .filter(|s| {
                self.post_as_bot_with(s.creator, s.channel, &note.text(&s.lang), BOT, note.card())
            })
            .count()
    }

    /// "/github <text>" from `member` in `channel` (thread `parent`), who
    /// reads `lang`: subscribe, unsubscribe or list. What it did is posted
    /// in the conversation; Err when it was turned down.
    pub(crate) fn github_command(
        self: &Arc<Self>,
        member: u64,
        channel: u64,
        parent: Option<u64>,
        text: &str,
        lang: &str,
    ) -> Result<(), String> {
        self.github_setup()?;
        let usage =
            "Try /github subscribe owner/repo, /github unsubscribe owner/repo or /github subscribe list.";
        let words: Vec<String> = text.split_whitespace().map(|w| w.to_string()).collect();
        let verb = words.first().map(|w| w.to_lowercase()).unwrap_or_default();
        let arg = words.get(1).map(|w| w.to_lowercase());
        let say_here = |t: &str| {
            self.post_as_bot(member, channel, parent, t, BOT);
        };
        match (verb.as_str(), arg.as_deref()) {
            ("subscribe", Some("list")) | ("list", _) => {
                let mine: Vec<Sub> = {
                    let g = self.state();
                    g.saved
                        .github
                        .subs
                        .iter()
                        .filter(|s| s.channel == channel)
                        .cloned()
                        .collect()
                };
                let t = if mine.is_empty() {
                    say(
                        lang,
                        "This channel isn't subscribed to any repository. Try /github subscribe owner/repo.",
                    )
                } else {
                    let mut t = say(lang, "This channel is subscribed to:");
                    for s in &mine {
                        t.push_str(&format!(
                            "\n- {} ({})",
                            s.repo,
                            features_text(lang, &s.features)
                        ));
                    }
                    t
                };
                say_here(&t);
                Ok(())
            }
            ("subscribe", Some(_)) => {
                let repo = repo_name(&words[1]).ok_or(usage)?;
                let mut features: Vec<String> = vec![];
                for w in &words[2..] {
                    let f = w.to_lowercase();
                    if !FEATURES.contains(&f.as_str()) {
                        return Err(NOT_A_FEATURE.into());
                    }
                    if !features.contains(&f) {
                        features.push(f);
                    }
                }
                if features.is_empty() {
                    features = DEFAULTS.iter().map(|f| f.to_string()).collect();
                }
                let sub = self.github_subscribe(member, channel, &repo, features, lang)?;
                say_here(&fill(
                    &say(lang, "Subscribed to {}: {}."),
                    &[&sub.repo, &features_text(lang, &sub.features)],
                ));
                Ok(())
            }
            ("unsubscribe", Some(_)) => {
                let repo = repo_name(&words[1]).ok_or(usage)?;
                let mut features: Vec<String> = vec![];
                for w in &words[2..] {
                    let f = w.to_lowercase();
                    if !FEATURES.contains(&f.as_str()) {
                        return Err(NOT_A_FEATURE.into());
                    }
                    if !features.contains(&f) {
                        features.push(f);
                    }
                }
                let left = self.github_unsubscribe(member, channel, &repo, &features)?;
                let t = if left {
                    fill(
                        &say(lang, "Unsubscribed from {} for {}."),
                        &[&repo, &features_text(lang, &features)],
                    )
                } else {
                    fill(&say(lang, "Unsubscribed from {}."), &[&repo])
                };
                say_here(&t);
                Ok(())
            }
            _ => Err(usage.into()),
        }
    }

    /// Owner or admin: subscribe `channel` to `repo` ("owner/repo"), which
    /// must be one an installation connected here lists. The subscription
    /// as kept (features added to an earlier one).
    pub(crate) fn github_subscribe(
        &self,
        member: u64,
        channel: u64,
        repo: &str,
        features: Vec<String>,
        lang: &str,
    ) -> Result<Sub, String> {
        if !self.state().saved.role_of(member).manages() {
            return Err("Only an owner or admin can subscribe a channel to GitHub.".into());
        }
        let mut g = self.state();
        if !sees_channel(g.canon.as_deref(), channel, member) {
            return Err("That conversation isn't there for you.".into());
        }
        let gh = &g.saved.github;
        if gh.installs.is_empty() {
            return Err("Connect GitHub to this workspace first: Add apps > GitHub.".into());
        }
        let Some((installation, found)) = gh.installs.iter().find_map(|i| {
            i.repos
                .iter()
                .find(|r| r.name.eq_ignore_ascii_case(repo))
                .map(|r| (i.id, r.clone()))
        }) else {
            return Err("That repository isn't one GitHub lets this workspace see. Install the GitHub app on it, then press Connect GitHub again in Add apps > GitHub.".into());
        };
        let i = match gh
            .subs
            .iter()
            .position(|s| s.channel == channel && s.repo_id == found.id)
        {
            Some(i) => i,
            None => {
                if gh.subs.len() >= MAX_SUBS {
                    return Err("There are too many GitHub subscriptions.".into());
                }
                g.saved.github.subs.push(Sub {
                    channel,
                    installation,
                    repo_id: found.id,
                    repo: found.name.clone(),
                    features: vec![],
                    creator: member,
                    lang: String::new(),
                });
                g.saved.github.subs.len() - 1
            }
        };
        let s = &mut g.saved.github.subs[i];
        s.installation = installation;
        s.repo = found.name;
        s.creator = member;
        s.lang = lang.to_string();
        for f in features {
            if !s.features.contains(&f) {
                s.features.push(f);
            }
        }
        let s = s.clone();
        g.dirty = true;
        Ok(s)
    }
}

/// Whether `member` can see channel `ch` (a channel, not a DM they're out of).
fn sees_channel(canon: Option<&Value>, ch: u64, member: u64) -> bool {
    canon.is_some_and(|c| {
        wb_sync::json::array_at(c, "channels")
            .iter()
            .find(|x| wb_sync::json::u64_field(x, "id") == Some(ch))
            .is_some_and(|x| !wb_sync::closed_to(x, member))
    })
}

pub(crate) fn routes(r: Arc<registry::Registry>) -> Router {
    Router::new()
        .route("/github/events", axum::routing::post(events_route))
        .route("/github/callback", get(callback_route))
        .with_state(r)
}

/// POST /github/events: what GitHub sends for the App's installations.
async fn events_route(
    State(r): State<Arc<registry::Registry>>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let Some(setup) = r.first().github.clone() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "GitHub isn't set up on this server",
        )
            .into_response();
    };
    let sig = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok());
    if !signed(&setup.cfg.webhook_secret, &body, sig) {
        return (StatusCode::UNAUTHORIZED, "bad signature").into_response();
    }
    let event = headers
        .get("x-github-event")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let Ok(v) = serde_json::from_slice::<Value>(&body) else {
        return (StatusCode::BAD_REQUEST, "not JSON").into_response();
    };
    let hubs = r.all();
    let _ = tokio::task::spawn_blocking(move || take_event(&hubs, &event, &v)).await;
    (StatusCode::OK, "ok").into_response()
}

/// Do what GitHub event `event` calls for in every workspace.
pub(crate) fn take_event(hubs: &[Arc<Hub>], event: &str, v: &Value) {
    let action = v.get("action").and_then(|a| a.as_str()).unwrap_or("");
    let installation = v
        .get("installation")
        .and_then(|i| i.get("id"))
        .and_then(|i| i.as_u64());
    match (event, installation) {
        ("installation", Some(id)) if action == "deleted" => {
            for h in hubs {
                h.github_forget(id, None);
            }
        }
        ("installation_repositories", Some(id)) if action == "removed" => {
            let gone: Vec<u64> = wb_sync::json::array_at(v, "repositories_removed")
                .iter()
                .filter_map(|r| r.get("id").and_then(|i| i.as_u64()))
                .collect();
            for h in hubs {
                h.github_forget(id, Some(&gone));
            }
        }
        _ => {
            if let Some(note) = note_of(event, v) {
                for h in hubs {
                    h.github_post(&note);
                }
            }
        }
    }
}

/// GET /github/callback: back from signing in on GitHub (Connect GitHub,
/// or installing the App with "Request user authorization" on).
async fn callback_route(
    State(r): State<Arc<registry::Registry>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let page = tokio::task::spawn_blocking(move || callback(&r, &q))
        .await
        .unwrap_or_else(|_| page("Something went wrong. Try again.", None));
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        page,
    )
        .into_response()
}

fn callback(r: &registry::Registry, q: &HashMap<String, String>) -> String {
    let Some(setup) = r.first().github.clone() else {
        return page("GitHub isn't set up on this server.", None);
    };
    let state = q.get("state").map(|s| s.as_str()).unwrap_or("");
    let found = (!state.is_empty())
        .then(|| {
            r.all()
                .into_iter()
                .find_map(|h| h.take_github_state(state).map(|m| (h, m)))
        })
        .flatten();
    let Some((hub, member)) = found else {
        return page(
            "This sign-in link was used already or is too old. Press Connect GitHub in Workboard again.",
            None,
        );
    };
    let Some(code) = q.get("code").filter(|c| !c.is_empty()) else {
        return page(
            "GitHub didn't sign you in. Press Connect GitHub in Workboard again.",
            None,
        );
    };
    let linked = (|| -> Result<Vec<(Installation, Vec<Repo>)>, String> {
        let token = setup.api.user_token(&setup.cfg, code)?;
        let mut out = vec![];
        for inst in setup.api.installations(&token)? {
            let repos = setup.api.repos(&token, inst.id)?;
            out.push((inst, repos));
        }
        Ok(out)
    })();
    let found = match linked {
        Ok(f) => f,
        Err(why) => {
            eprintln!("GitHub sign-in: {}", why);
            return page(
                "GitHub didn't answer as it should. Try Connect GitHub again in a moment.",
                None,
            );
        }
    };
    if found.is_empty() {
        // not installed anywhere they can see: install it, then come back here
        let again = format!(
            "{}?state={}",
            setup.cfg.install_url(),
            hub.github_state(member)
        );
        return page(
            "The GitHub app isn't installed on an organization you can see. Install it, choose the repositories, and you'll come back here.",
            Some((&again, "Install the GitHub app")),
        );
    }
    let names: Vec<String> = found
        .iter()
        .map(|(i, r)| format!("{} ({})", i.account, r.len()))
        .collect();
    match hub.github_link(member, found) {
        Ok(()) => page(
            &format!(
                "Connected to {}: {}. Go back to Workboard and type /github subscribe owner/repo in a channel.",
                if hub.name().is_empty() { "the workspace".to_string() } else { hub.name() },
                names.join(", ")
            ),
            None,
        ),
        Err(why) => page(&why, None),
    }
}

/// A plain page saying `text`, with a button to `link` when given.
fn page(text: &str, link: Option<(&str, &str)>) -> String {
    let button = link
        .map(|(href, label)| {
            format!(
                "<p><a class=\"b\" href=\"{}\">{}</a></p>",
                routes::html_escape(href),
                routes::html_escape(label)
            )
        })
        .unwrap_or_default();
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>Workboard and GitHub</title><style>body{{font:16px -apple-system,system-ui,sans-serif;max-width:560px;margin:60px auto;padding:0 16px;color:#222;background:#fff}}.b{{display:inline-block;padding:10px 16px;border-radius:8px;background:#222;color:#fff;text-decoration:none}}@media (prefers-color-scheme: dark){{body{{color:#eee;background:#1b1b1b}}.b{{background:#eee;color:#111}}}}</style></head><body><h1>Workboard and GitHub</h1><p>{}</p>{}</body></html>",
        routes::html_escape(text),
        button
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(secret: &str, body: &[u8]) -> String {
        use hmac::{KeyInit, Mac};
        let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(body);
        format!("sha256={}", hex(&mac.finalize().into_bytes()))
    }

    #[test]
    fn only_the_right_signature_is_taken() {
        let body = br#"{"zen": "Keep it logically awesome."}"#;
        let good = sign("s3cret", body);
        assert!(signed("s3cret", body, Some(&good)));
        assert!(!signed("other", body, Some(&good)), "another secret");
        assert!(!signed("s3cret", b"{}", Some(&good)), "another body");
        assert!(!signed("s3cret", body, None), "no header");
        assert!(!signed(
            "s3cret",
            body,
            Some(&good.replace("sha256=", "sha1="))
        ));
        assert!(!signed("s3cret", body, Some("sha256=zz")));
        assert!(!signed("", body, Some(&sign("", body))), "no secret set");
    }

    #[test]
    fn repositories_are_read_as_typed_or_as_addresses() {
        for typed in [
            "chagok-teams/web",
            "https://github.com/chagok-teams/web",
            "github.com/chagok-teams/web.git",
            "<https://github.com/chagok-teams/web/>",
        ] {
            assert_eq!(
                repo_name(typed).as_deref(),
                Some("chagok-teams/web"),
                "{typed}"
            );
        }
        assert_eq!(repo_name("web"), None);
        assert_eq!(repo_name("a/b/c"), None);
        assert_eq!(repo_name("a/b c"), None);
    }

    fn pr(action: &str, draft: bool) -> Value {
        json!({
            "action": action,
            "installation": {"id": 77},
            "repository": {"id": 501, "full_name": "chagok-teams/web"},
            "sender": {"login": "octocat"},
            "pull_request": {"number": 12, "title": "Fix [login]", "draft": draft,
                "merged": false,
                "html_url": "https://github.com/chagok-teams/web/pull/12"}
        })
    }

    fn head(event: &str, v: &Value, lang: &str) -> Option<String> {
        let n = note_of(event, v)?;
        let t = n.text(lang);
        Some(t.strip_prefix("**")?.split("**").next()?.to_string())
    }

    #[test]
    fn pull_requests_opened_merged_and_closed_are_posted() {
        let n = note_of("pull_request", &pr("opened", false)).unwrap();
        assert_eq!((n.installation, n.repo_id, n.feature), (77, 501, "pulls"));
        assert_eq!(
            n.text("en"),
            "**Pull request opened** · chagok-teams/web\n[#12 Fix (login)](https://github.com/chagok-teams/web/pull/12)\nby octocat"
        );
        assert!(n
            .text("ko")
            .starts_with("**풀 리퀘스트 열림** · chagok-teams/web\n"));
        assert!(n.text("ko").ends_with("\noctocat님"));
        // the card newer apps draw, the same in every language
        assert_eq!(
            n.card(),
            json!({"github": {"kind": "opened", "item": "pull", "repo": "chagok-teams/web",
                "number": 12, "title": "Fix [login]",
                "url": "https://github.com/chagok-teams/web/pull/12", "by": "octocat"}})
        );
        // a draft marked ready is opened for the channel; reopening isn't posted
        let ready = note_of("pull_request", &pr("ready_for_review", false)).unwrap();
        assert_eq!(ready.card()["github"]["kind"], "opened");
        assert!(note_of("pull_request", &pr("reopened", false)).is_none());
        // an opened one's description comes along, cut short
        let mut long = pr("opened", false);
        long["pull_request"]["body"] = json!("가".repeat(400));
        let b = note_of("pull_request", &long).unwrap().card()["github"]["body"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(b.chars().count(), MAX_BODY + 1);
        assert!(b.ends_with('…'));
        // merged and closed without merging read apart
        let mut merged = pr("closed", false);
        merged["pull_request"]["merged"] = json!(true);
        assert_eq!(
            head("pull_request", &merged, "en").as_deref(),
            Some("Pull request merged")
        );
        assert_eq!(
            head("pull_request", &merged, "ko").as_deref(),
            Some("풀 리퀘스트 머지됨")
        );
        let m = note_of("pull_request", &merged).unwrap().card();
        assert_eq!(m["github"]["kind"], "merged");
        assert!(m["github"].get("body").is_none(), "only an opened one's");
        assert_eq!(
            note_of("pull_request", &pr("closed", false))
                .unwrap()
                .card()["github"]["kind"],
            "closed"
        );
        assert_eq!(
            head("pull_request", &pr("closed", false), "en").as_deref(),
            Some("Pull request closed without merging")
        );
        assert_eq!(
            head("pull_request", &pr("closed", false), "ko").as_deref(),
            Some("풀 리퀘스트 머지 없이 닫힘")
        );
        // drafts wait until they're ready, and a closed one never was
        assert!(note_of("pull_request", &pr("opened", true)).is_none());
        assert!(note_of("pull_request", &pr("closed", true)).is_none());
        for action in ["edited", "synchronize", "labeled", "assigned"] {
            assert!(
                note_of("pull_request", &pr(action, false)).is_none(),
                "{action}"
            );
        }
        assert!(note_of("issues", &pr("opened", false)).is_none());
    }

    fn issue(action: &str) -> Value {
        json!({
            "action": action,
            "installation": {"id": 77},
            "repository": {"id": 501, "full_name": "chagok-teams/web"},
            "sender": {"login": "hubot"},
            "issue": {"number": 30, "title": "Login fails", "state_reason": "completed",
                "html_url": "https://github.com/chagok-teams/web/issues/30"}
        })
    }

    #[test]
    fn issues_opened_and_closed_are_posted() {
        let n = note_of("issues", &issue("opened")).unwrap();
        assert_eq!(n.feature, "issues");
        assert_eq!(
            n.text("en"),
            "**Issue opened** · chagok-teams/web\n[#30 Login fails](https://github.com/chagok-teams/web/issues/30)\nby hubot"
        );
        assert_eq!(n.card()["github"]["item"], "issue");
        assert_eq!(
            head("issues", &issue("closed"), "en").as_deref(),
            Some("Issue closed")
        );
        assert_eq!(
            head("issues", &issue("closed"), "ko").as_deref(),
            Some("이슈 닫힘")
        );
        assert_eq!(
            note_of("issues", &issue("closed")).unwrap().card()["github"]["kind"],
            "closed"
        );
        for action in ["reopened", "edited", "labeled", "assigned", "deleted"] {
            assert!(note_of("issues", &issue(action)).is_none(), "{action}");
        }
    }

    fn review(state: &str, words: &str) -> Value {
        let mut v = pr("submitted", false);
        v["review"] = json!({"state": state, "body": words,
            "html_url": "https://github.com/chagok-teams/web/pull/12#pullrequestreview-9"});
        v
    }

    #[test]
    fn reviews_are_posted_under_their_own_feature() {
        let n = note_of("pull_request_review", &review("approved", "")).unwrap();
        assert_eq!(n.feature, "reviews");
        assert_eq!(
            n.text("en"),
            "**Pull request approved** · chagok-teams/web\n[#12 Fix (login)](https://github.com/chagok-teams/web/pull/12#pullrequestreview-9)\nby octocat"
        );
        assert_eq!(
            head(
                "pull_request_review",
                &review("changes_requested", "No"),
                "en"
            )
            .as_deref(),
            Some("Changes requested")
        );
        assert_eq!(
            head(
                "pull_request_review",
                &review("commented", "Looks fine"),
                "en"
            )
            .as_deref(),
            Some("Pull request reviewed")
        );
        // a reply to a line comment, a dismissed review, an edit
        assert!(note_of("pull_request_review", &review("commented", " ")).is_none());
        assert!(note_of("pull_request_review", &review("dismissed", "")).is_none());
        let mut edited = review("approved", "");
        edited["action"] = json!("edited");
        assert!(note_of("pull_request_review", &edited).is_none());
    }

    #[test]
    fn subscriptions_from_before_issues_get_them_once() {
        let sub = |features: &[&str]| Sub {
            features: features.iter().map(|f| f.to_string()).collect(),
            ..Default::default()
        };
        // a file written before: no `defaults`
        let mut old: GithubSaved = serde_json::from_value(json!({"subs": [
            {"channel": 1, "installation": 7, "repo_id": 5, "repo": "a/b",
                "features": ["pulls"], "creator": 1}]}))
        .unwrap();
        assert_eq!(old.defaults, 0);
        assert!(old.upgrade());
        assert_eq!(old.subs[0].features, ["pulls", "issues"]);
        assert_eq!(old.defaults, DEFAULTS_VERSION);
        // written back and read again, it isn't changed twice; nor is a
        // subscription made since to pull requests alone
        old.subs.push(sub(&["pulls"]));
        let mut again: GithubSaved =
            serde_json::from_str(&serde_json::to_string(&old).unwrap()).unwrap();
        assert!(!again.upgrade());
        assert_eq!(again.subs[1].features, ["pulls"]);
    }
}
