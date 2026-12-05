// Figma comments on a team server, the app's side (the server does the
// work: server/src/figma.rs, set up as docs/figma.md says).
//
// Add apps > Figma opens a window with who connected a Figma account and
// the channels' subscriptions. An owner or admin presses Connect Figma: the
// server gives a Figma sign-in page, which opens in the browser and comes
// back to the server; meanwhile the window asks the server again every few
// seconds until the account shows. Channels subscribe with
// "/figma subscribe <file address>" in their message box.

use super::*;

/// What the "/" list says /figma does (the server sends these words; the
/// app says them in its language).
pub(super) const FIGMA_DESCRIPTION: &str =
    "Post a Figma file's new comments in this channel: /figma subscribe <file address>";
const WAIT: std::time::Duration = std::time::Duration::from_secs(5 * 60);
const ASK_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

impl App {
    /// Open the Figma window, asking the server how Figma is.
    pub(super) fn open_figma(&mut self) {
        self.ask_figma();
        self.modal = Some(Modal::Figma);
    }

    fn ask_figma(&mut self) {
        if let Some(net) = &self.sync_rt.net {
            net.send(wb_net::Msg::FigmaGet);
            self.sync_rt.figma_asked = Some(std::time::Instant::now());
        }
    }

    fn my_figma(&self) -> Option<String> {
        let me = self.data.me;
        self.sync_rt
            .figma
            .as_ref()?
            .accounts
            .iter()
            .find(|a| a.member == me)
            .map(|a| a.handle.clone())
    }

    /// The server's answer: when Connect Figma was waiting and my account
    /// came, say so and stop waiting.
    pub(super) fn figma_info_now(&mut self, info: wb_net::FigmaInfo) {
        let before = self.my_figma();
        self.sync_rt.figma = Some(info);
        if self.sync_rt.figma_wait.is_some()
            && self.my_figma().is_some()
            && self.my_figma() != before
        {
            self.sync_rt.figma_wait = None;
            self.toast(tr("Figma connected"));
        }
    }

    /// The server's Figma sign-in page: the window opens it in the browser
    /// and waits.
    pub(super) fn figma_link_now(&mut self, url: String) {
        if url.starts_with("https://www.figma.com/") {
            self.sync_rt.figma_open = Some(url);
        }
    }

    /// The Figma window. True when it should close.
    pub(super) fn figma_body(&mut self, ui: &mut Ui, t: &Theme) -> bool {
        if let Some(url) = self.sync_rt.figma_open.take() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(&url));
            self.sync_rt.figma_wait = Some(std::time::Instant::now());
            self.toast(tr("Sign in on Figma in your browser"));
        }
        if let Some(since) = self.sync_rt.figma_wait {
            if since.elapsed() > WAIT {
                self.sync_rt.figma_wait = None;
            } else {
                if self
                    .sync_rt
                    .figma_asked
                    .is_none_or(|a| a.elapsed() >= ASK_EVERY)
                {
                    self.ask_figma();
                }
                ui.ctx().request_repaint_after(ASK_EVERY);
            }
        }
        ui.label(
            RichText::new(tr(
                "Post a Figma file's new comments in a channel, with who they mention.",
            ))
            .color(t.text2),
        );
        ui.add_space(8.0);
        let Some(info) = self.sync_rt.figma.clone() else {
            ui.label(
                RichText::new(if self.on_server() {
                    tr("Asking the server...")
                } else {
                    tr("Figma works on a team server.")
                })
                .color(t.text3),
            );
            return false;
        };
        if !info.ready {
            ui.label(tr(
                "This server doesn't have a Figma app set up yet. The person who runs the server sets it up.",
            ));
            return false;
        }
        let manage = self.i_manage();
        ui.label(RichText::new(tr("Connected Figma accounts")).strong());
        if info.accounts.is_empty() {
            ui.label(RichText::new(tr("No Figma account is connected yet.")).color(t.text3));
        }
        let me = self.data.me;
        for a in &info.accounts {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&a.handle).strong());
                ui.label(RichText::new(self.who(a.member)).small().color(t.text2));
                if a.member == me {
                    let d = ui.small_button(tr("Disconnect"));
                    name_it(&d, "Disconnect my Figma account");
                    if d.clicked() {
                        if let Some(net) = &self.sync_rt.net {
                            net.send(wb_net::Msg::FigmaDisconnect);
                        }
                    }
                }
            });
        }
        if manage {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let b = ui.button(tr("Connect Figma"));
                name_it(&b, "Connect Figma");
                if b.clicked() {
                    if let Some(net) = &self.sync_rt.net {
                        net.send(wb_net::Msg::FigmaConnect);
                    }
                }
                if self.sync_rt.figma_wait.is_some() {
                    ui.spinner();
                    ui.label(
                        RichText::new(tr("Waiting for Figma..."))
                            .small()
                            .color(t.text2),
                    );
                }
            });
            ui.label(
                RichText::new(tr(
                    "You sign in on Figma in the browser. You can subscribe a channel to files you can edit in Figma.",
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
                ui.label(&s.file_name);
                if s.features.iter().all(|f| f == "mentions") {
                    ui.label(RichText::new(tr("Mentions only")).small().color(t.text2));
                }
                if manage {
                    let u = ui.small_button(tr("Unsubscribe"));
                    name_it(&u, &format!("Unsubscribe {} in {}", s.file_name, ch));
                    if u.clicked() {
                        if let Some(net) = &self.sync_rt.net {
                            net.send(wb_net::Msg::FigmaUnsubscribe {
                                channel: s.channel,
                                file_key: s.file_key.clone(),
                            });
                        }
                    }
                }
            });
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(tr(
                "In a channel, type /figma subscribe and the file's address. Add \"mentions\" to get only comments that mention someone. /figma unsubscribe stops it and /figma subscribe list shows what the channel gets.",
            ))
            .small()
            .color(t.text2),
        );
        if !manage {
            ui.label(
                RichText::new(tr(
                    "Owners and admins connect Figma and subscribe channels.",
                ))
                .small()
                .color(t.text3),
            );
        }
        false
    }
}
