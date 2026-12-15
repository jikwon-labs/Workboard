// Settings > Crashes: the errors that stopped the team's apps (and the
// server), for owners and admins. Each app sends its own the next time it
// connects (crashlog.rs keeps them until then); the server lists the same
// crash once, with how often it happened (server/src/crash.rs).

use super::*;
use wb_net::{CrashGroup, CrashReport, Msg};

/// The page asks the server again this often while it is open.
const ASK_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

/// The kind of app a crash is from, as people call it.
fn app_name(platform: &str) -> &str {
    match platform {
        "macos" => "Mac",
        "windows" => "Windows",
        "ios" => "iPhone",
        "ipad" => "iPad",
        "server" => tr("Server"),
        other => other,
    }
}

/// A crash as plain text, to paste to whoever fixes it.
fn report_text(g: &CrashGroup, reports: &[CrashReport]) -> String {
    let mut out = format!(
        "{}\nat {}\n{} {} ({}, {})\n{} times, {} people\n",
        g.reason, g.place, g.platform, g.version, g.os, g.device, g.count, g.people
    );
    for r in reports {
        let when = crate::timefmt::local(r.at / 1000)
            .map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string())
            .unwrap_or_default();
        out.push_str(&format!(
            "\n{} {} {} ({}, {})\n{}",
            when, r.platform, r.version, r.os, r.device, r.stack
        ));
    }
    out
}

impl App {
    /// This computer's crashes go to the server; each stays here until the
    /// server says it has it.
    pub(super) fn send_crashes(&mut self) {
        let (Some(dir), Some(net)) = (&self.crash_dir, &self.sync_rt.net) else {
            return;
        };
        for report in crate::crashlog::waiting(dir, now_ts() * 1000) {
            net.send(Msg::Crash { report });
        }
    }

    pub(super) fn crash_kept(&mut self, id: &str) {
        if let Some(dir) = &self.crash_dir {
            crate::crashlog::sent(dir, id);
        }
    }

    /// Owners and admins: the list, please (and the open one's reports).
    pub(super) fn ask_crashes(&mut self) {
        if !self.on_server() || !self.may_manage() {
            return;
        }
        if let Some(net) = &self.sync_rt.net {
            net.send(Msg::Crashes);
            if let Some((id, _)) = &self.sync_rt.crash_open {
                net.send(Msg::CrashGet { id: id.clone() });
            }
            self.sync_rt.crashes_asked = Some(std::time::Instant::now());
        }
    }

    pub(super) fn crashes_came(&mut self, list: Vec<CrashGroup>) {
        if let Some((id, _)) = &self.sync_rt.crash_open {
            if !list.iter().any(|g| g.id == *id) {
                self.sync_rt.crash_open = None;
            }
        }
        self.sync_rt.crashes = Some(list);
    }

    pub(super) fn crash_detail_came(&mut self, id: &str, reports: Vec<CrashReport>) {
        if let Some((open, had)) = &mut self.sync_rt.crash_open {
            if open == id {
                *had = Some(reports);
            }
        }
    }

    /// The Crashes section of Settings.
    pub(super) fn crash_settings(&mut self, ui: &mut Ui) {
        let t = self.t();
        ui.set_max_width(ui.available_width().min(760.0));
        ui.label(
            RichText::new(tr("When Workboard stops because of an error, the app tells the team server the next time it connects. A report has the error, the app's version and the kind of computer or phone. It has no messages, tasks or names."))
                .color(t.text2),
        );
        ui.add_space(12.0);
        if !self.on_server() {
            ui.label(
                RichText::new(tr(
                    "Crashes are collected on a team server. Set one up in Work together.",
                ))
                .color(t.text3),
            );
            return;
        }
        if !self.connected() {
            ui.label(
                RichText::new(tr(
                    "Not connected to the team server. The list is up to date again once it is.",
                ))
                .color(super::together::WARN),
            );
            ui.add_space(8.0);
        } else {
            if self
                .sync_rt
                .crashes_asked
                .is_none_or(|at| at.elapsed() >= ASK_EVERY)
            {
                self.ask_crashes();
            }
            ui.ctx().request_repaint_after(ASK_EVERY);
        }
        let Some(list) = self.sync_rt.crashes.clone() else {
            ui.label(
                RichText::new(tr(
                    "Asking the server... If nothing shows up, the server may need an update.",
                ))
                .color(t.text3),
            );
            return;
        };
        if list.is_empty() {
            ui.label(RichText::new(tr("No crashes in the last 90 days.")).color(t.text3));
            return;
        }
        for g in &list {
            self.crash_row(ui, &t, g);
        }
    }

    fn crash_row(&mut self, ui: &mut Ui, t: &Theme, g: &CrashGroup) {
        let open = self
            .sync_rt
            .crash_open
            .as_ref()
            .is_some_and(|(id, _)| *id == g.id);
        let w = ui.available_width();
        let (r, resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
        name_it(&resp, &format!("Crash {}", g.reason));
        if open {
            ui.painter().rect_filled(r, 6.0, t.selected_bg);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 6.0, t.hover);
        }
        let times = if g.count == 1 {
            tr("Once").to_string()
        } else {
            trf!("{} times", g.count)
        };
        let times_w = ui
            .painter()
            .text(
                r.right_top() + vec2(-10.0, 15.0),
                Align2::RIGHT_CENTER,
                &times,
                FontId::proportional(12.5),
                t.text2,
            )
            .width();
        // the first line of what went wrong
        paint_fit(
            ui,
            r.left_top() + vec2(10.0, 15.0),
            Align2::LEFT_CENTER,
            g.reason.lines().next().unwrap_or_default(),
            FontId::proportional(13.5),
            t.text,
            w - 34.0 - times_w,
        );
        let mut about = vec![
            format!("{} {}", app_name(&g.platform), g.version),
            crate::widgets::fmt_ago(g.last / 1000),
        ];
        if g.survived {
            about.push(tr("The app kept running").into());
        }
        paint_fit(
            ui,
            r.left_top() + vec2(10.0, 34.0),
            Align2::LEFT_CENTER,
            &about.join(" \u{00B7} "),
            FontId::proportional(12.0),
            t.text3,
            w - 20.0,
        );
        if resp.clicked() {
            self.sync_rt.crash_open = (!open).then(|| (g.id.clone(), None));
            if !open {
                if let Some(net) = &self.sync_rt.net {
                    net.send(Msg::CrashGet { id: g.id.clone() });
                }
            }
        }
        if open {
            self.crash_detail(ui, t, g);
        }
        ui.add_space(2.0);
    }

    fn crash_detail(&mut self, ui: &mut Ui, t: &Theme, g: &CrashGroup) {
        let reports = self
            .sync_rt
            .crash_open
            .as_ref()
            .and_then(|(_, r)| r.clone());
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                // the row above may have cut it short
                if g.reason.chars().count() > 60 || g.reason.contains('\n') {
                    ui.label(&g.reason);
                    ui.add_space(6.0);
                }
                let people = match g.people {
                    0 => None,
                    1 => Some(tr("1 person").to_string()),
                    n => Some(trf!("{} people", n)),
                };
                let mut facts = vec![(tr("Where"), g.place.clone())];
                let device = [g.os.as_str(), g.device.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
                facts.push((tr("Last on"), device));
                facts.push((tr("First time"), crate::widgets::fmt_ago(g.first / 1000)));
                if let Some(p) = people {
                    facts.push((tr("Happened to"), p));
                }
                for (what, v) in facts.iter().filter(|(_, v)| !v.is_empty()) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(*what).color(t.text3));
                        ui.label(v);
                    });
                }
                ui.add_space(6.0);
                match &reports {
                    None => {
                        ui.label(RichText::new(tr("Loading...")).color(t.text3));
                    }
                    Some(list) => {
                        if let Some(r) = list.iter().find(|r| !r.stack.is_empty()) {
                            egui::Frame::new()
                                .fill(t.hover)
                                .corner_radius(6.0)
                                .inner_margin(8.0)
                                .show(ui, |ui| {
                                    egui::ScrollArea::both()
                                        .id_salt(("crash_stack", &g.id))
                                        .max_height(220.0)
                                        .auto_shrink([false, true])
                                        .show(ui, |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(r.stack.trim_end())
                                                        .monospace()
                                                        .size(11.5),
                                                )
                                                .extend(),
                                            );
                                        });
                                });
                        }
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let c = ui.button(tr("Copy report"));
                    name_it(&c, "Copy crash report");
                    if c.clicked() {
                        ui.ctx()
                            .copy_text(report_text(g, reports.as_deref().unwrap_or_default()));
                        self.toast(tr("Copied"));
                    }
                    let can_send = self.connected();
                    let f = ui
                        .add_enabled(can_send, egui::Button::new(tr("Mark as fixed")))
                        .on_hover_text(tr(
                            "Takes it off the list. It comes back if it happens again.",
                        ));
                    name_it(&f, "Mark crash as fixed");
                    if f.clicked() {
                        if let Some(net) = &self.sync_rt.net {
                            net.send(Msg::CrashRemove { id: g.id.clone() });
                        }
                    }
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copied_report_has_the_error_and_every_stack() {
        let g = CrashGroup {
            reason: "boom".into(),
            place: "src/app.rs:1:2".into(),
            platform: "macos".into(),
            version: "0.1.51".into(),
            count: 4,
            people: 2,
            ..Default::default()
        };
        let r = CrashReport {
            version: "0.1.50".into(),
            stack: "Workboard +0x12\n".into(),
            ..Default::default()
        };
        let t = report_text(&g, &[r.clone(), r]);
        assert!(t.starts_with("boom\nat src/app.rs:1:2\nmacos 0.1.51"));
        assert!(t.contains("4 times, 2 people"));
        assert_eq!(t.matches("Workboard +0x12\n").count(), 2);
    }
}
