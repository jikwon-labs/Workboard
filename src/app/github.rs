// GitHub on a team server, the app's side (the server does the work:
// server/src/github.rs, set up as docs/github.md says).
//
// Add apps > GitHub opens a window with the GitHub accounts connected to
// the workspace and the channels' subscriptions. An owner or admin presses
// Connect GitHub: the server gives a GitHub sign-in page, which opens in
// the browser and comes back to the server; meanwhile the window asks the
// server again every few seconds until the new account shows. Channels
// subscribe with "/github subscribe owner/repo" in their message box
// (integrations.rs sends it to the server like any server command).

use super::*;

/// What the "/" list says /github does (the server sends these words; the
/// app says them in its language).
pub(super) const GITHUB_DESCRIPTION: &str =
    "Subscribe this channel to a GitHub repository: /github subscribe owner/repo";
/// How long Connect GitHub waits for the browser...
const WAIT: std::time::Duration = std::time::Duration::from_secs(5 * 60);
/// ...asking the server this often.
const ASK_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

impl App {
    /// Open the GitHub window, asking the server how GitHub is.
    pub(super) fn open_github(&mut self) {
        self.ask_github();
        self.modal = Some(Modal::Github);
    }

    fn ask_github(&mut self) {
        if let Some(net) = &self.sync_rt.net {
            net.send(wb_net::Msg::GithubGet);
            self.sync_rt.github_asked = Some(std::time::Instant::now());
        }
    }

    /// The server's answer: when Connect GitHub was waiting and an account
    /// came, say so and stop waiting.
    pub(super) fn github_info_now(&mut self, info: wb_net::GithubInfo) {
        let before: Vec<(u64, usize)> = self.github_accounts();
        self.sync_rt.github = Some(info);
        if self.sync_rt.github_wait.is_some() && self.github_accounts() != before {
            self.sync_rt.github_wait = None;
            self.toast(tr("GitHub connected"));
        }
    }

    fn github_accounts(&self) -> Vec<(u64, usize)> {
        self.sync_rt
            .github
            .iter()
            .flat_map(|g| g.accounts.iter().map(|a| (a.id, a.repos.len())))
            .collect()
    }

    /// The server's GitHub sign-in page: the window opens it in the browser
    /// and waits.
    pub(super) fn github_link_now(&mut self, url: String) {
        if url.starts_with("https://github.com/") {
            self.sync_rt.github_open = Some(url);
        }
    }

    /// The GitHub window. True when it should close.
    pub(super) fn github_body(&mut self, ui: &mut Ui, t: &Theme) -> bool {
        if let Some(url) = self.sync_rt.github_open.take() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(&url));
            self.sync_rt.github_wait = Some(std::time::Instant::now());
            self.toast(tr("Sign in on GitHub in your browser"));
        }
        if let Some(since) = self.sync_rt.github_wait {
            if since.elapsed() > WAIT {
                self.sync_rt.github_wait = None;
            } else {
                if self
                    .sync_rt
                    .github_asked
                    .is_none_or(|a| a.elapsed() >= ASK_EVERY)
                {
                    self.ask_github();
                }
                ui.ctx().request_repaint_after(ASK_EVERY);
            }
        }
        ui.label(
            RichText::new(tr(
                "Post a repository's pull requests and issues in a channel: opened, reopened, ready for review, merged or closed. Reviews too when you turn them on.",
            ))
            .color(t.text2),
        );
        ui.add_space(8.0);
        let Some(info) = self.sync_rt.github.clone() else {
            ui.label(
                RichText::new(if self.on_server() {
                    tr("Asking the server...")
                } else {
                    tr("GitHub works on a team server.")
                })
                .color(t.text3),
            );
            return false;
        };
        if !info.ready {
            ui.label(tr(
                "This server doesn't have a GitHub app set up yet. The person who runs the server sets it up.",
            ));
            return false;
        }
        let manage = self.i_manage();
        ui.label(RichText::new(tr("Connected GitHub accounts")).strong());
        if info.accounts.is_empty() {
            ui.label(RichText::new(tr("No GitHub account is connected yet.")).color(t.text3));
        }
        for a in &info.accounts {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&a.login).strong());
                if manage {
                    ui.label(
                        RichText::new(trf!("{} repositories", a.repos.len()))
                            .small()
                            .color(t.text2),
                    );
                    let d = ui.small_button(tr("Disconnect"));
                    name_it(&d, &format!("Disconnect GitHub {}", a.login));
                    if d.clicked() {
                        if let Some(net) = &self.sync_rt.net {
                            net.send(wb_net::Msg::GithubDisconnect { id: a.id });
                        }
                    }
                }
            });
        }
        if manage {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let b = ui.button(tr("Connect GitHub"));
                name_it(&b, "Connect GitHub");
                if b.clicked() {
                    if let Some(net) = &self.sync_rt.net {
                        net.send(wb_net::Msg::GithubConnect);
                    }
                }
                if self.sync_rt.github_wait.is_some() {
                    ui.spinner();
                    ui.label(
                        RichText::new(tr("Waiting for GitHub..."))
                            .small()
                            .color(t.text2),
                    );
                }
            });
            ui.label(
                RichText::new(tr(
                    "You sign in on GitHub in the browser. If the app isn't installed on your organization yet, GitHub asks you to install it and choose its repositories.",
                ))
                .small()
                .color(t.text3),
            );
        }
        ui.add_space(10.0);
        ui.label(RichText::new(tr("Subscriptions")).strong());
        if info.subs.is_empty() {
            ui.label(RichText::new(tr("No channel is subscribed yet.")).color(t.text3));
        }
        for s in &info.subs {
            let ch = self
                .data
                .channels
                .iter()
                .find(|c| c.id == s.channel)
                .map(|c| format!("#{}", c.name))
                .unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(RichText::new(&ch).strong());
                ui.label(RichText::new(&s.repo).monospace());
                if manage {
                    let u = ui.small_button(tr("Unsubscribe"));
                    name_it(&u, &format!("Unsubscribe {} in {}", s.repo, ch));
                    if u.clicked() {
                        if let Some(net) = &self.sync_rt.net {
                            net.send(wb_net::Msg::GithubUnsubscribe {
                                channel: s.channel,
                                repo: s.repo.clone(),
                            });
                        }
                    }
                }
            });
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(tr(
                "In a channel, type /github subscribe owner/repo. Add reviews at the end for reviews too. /github unsubscribe owner/repo stops it (add issues or reviews to stop only those) and /github subscribe list shows what the channel gets.",
            ))
            .small()
            .color(t.text2),
        );
        if !manage {
            ui.label(
                RichText::new(tr(
                    "Owners and admins connect GitHub and subscribe channels.",
                ))
                .small()
                .color(t.text3),
            );
        }
        false
    }
}

/// The name the server posts GitHub's messages under (server/src/github.rs
/// `BOT`): those show GitHub's mark in place of the subscriber's photo.
pub(super) const GITHUB_BOT: &str = "GitHub";

/// Whether `m` is one of GitHub's: a subscription's pull request, issue or
/// review, or the answer to a "/github" command.
pub(super) fn is_github(m: &Message) -> bool {
    !m.workboard_bot && m.bot.as_deref() == Some(GITHUB_BOT)
}

/// GitHub's mark (Octicons' mark-github, MIT, github.com/primer/octicons),
/// white so it can be drawn on GitHub's dark square.
const MARK_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#ffffff" d="M6.766 11.328c-2.063-.25-3.516-1.734-3.516-3.656 0-.781.281-1.625.75-2.188-.203-.515-.172-1.609.063-2.062.625-.078 1.468.25 1.968.703.594-.187 1.219-.281 1.985-.281.765 0 1.39.094 1.953.265.484-.437 1.344-.765 1.969-.687.218.422.25 1.515.046 2.047.5.593.766 1.39.766 2.203 0 1.922-1.453 3.375-3.547 3.64.531.344.89 1.094.89 1.954v1.625c0 .468.391.734.86.547C13.781 14.359 16 11.530 16 8.030 16 3.610 12.406 0 7.984 0 3.563 0 0 3.610 0 8.031a7.880 7.880 0 0 0 5.172 7.422c.422.156.828-.125.828-.547v-1.250c-.219.094-.5.156-.75.156-1.031 0-1.640-.562-2.078-1.609-.172-.422-.360-.672-.719-.719-.187-.015-.25-.093-.25-.187 0-.188.313-.328.625-.328.453 0 .844.281 1.250.860.313.452.640.655 1.031.655s.641-.140 1-.5c.266-.265.470-.5.657-.656"/></svg>"##;

/// How many pixels a side the mark is drawn with once (it is shown at about
/// 20 points, twice that on a Retina screen, so this stays sharp).
const MARK_PX: u32 = 96;

/// The mark as a texture, drawn from `MARK_SVG` the first time it is shown.
fn mark_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::new("github-mark");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_str(MARK_SVG, &usvg::Options::default()).ok()?;
    let mut pm = tiny_skia::Pixmap::new(MARK_PX, MARK_PX)?;
    let scale = MARK_PX as f32 / tree.size().width();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pm.as_mut(),
    );
    // tiny-skia keeps premultiplied colour, as egui wants
    let img =
        egui::ColorImage::from_rgba_premultiplied([MARK_PX as usize, MARK_PX as usize], pm.data());
    let tex = ctx.load_texture("github-mark", img, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    Some(tex)
}

/// GitHub's app icon `side` points a side at `c`: its white mark on a dark
/// rounded square, as Slack shows GitHub's messages.
pub(super) fn paint_github_icon(ui: &Ui, c: egui::Pos2, side: f32) {
    let r = Rect::from_center_size(c, vec2(side, side));
    let p = ui.painter();
    p.rect_filled(r, side * 0.22, Color32::from_rgb(0x24, 0x29, 0x2f));
    if let Some(tex) = mark_texture(ui.ctx()) {
        let m = Rect::from_center_size(c, vec2(side * 0.66, side * 0.66));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        p.image(tex.id(), m, uv, Color32::WHITE);
    }
}
