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
