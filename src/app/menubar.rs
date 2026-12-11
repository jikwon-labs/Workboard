// What the Mac's menu bar icon shows (src/menubar.rs draws it): the unread
// count, my tasks due today and overdue, and the huddle I'm in. Worked out
// again only when something it comes from changed, and handed over only
// when the result did. Picks in its menu come back here: the Inbox and a
// task open through the same path as a workboard:// link, mute and leave
// do what the huddle's buttons do, Settings opens My settings as Cmd+,
// does, and Quit asks first as Cmd+Q does.
// Hidden with "Show Workboard in the menu bar" (Settings > Notifications),
// kept on this computer.

use super::nav::{location_link, task_link};
use super::*;
use crate::menubar::{DueTask, HuddleRow, Menu, Pick};

/// The most tasks the menu lists; the rest are "N more...".
const MAX_TASKS: usize = 10;

#[derive(Default)]
pub struct MenubarRt {
    /// "Show Workboard in the menu bar" (on unless turned off).
    pub(super) on: bool,
    /// Whether the icon is really shown (the app's own run, not a test or
    /// a screenshot).
    live: bool,
    /// What the menu was last worked out from.
    key: Option<MenuKey>,
    /// What was last handed over: None while the icon is hidden.
    pub(super) shown: Option<Menu>,
    /// How many times a menu was handed over (tests check it isn't on
    /// every frame).
    pub(super) handed: u32,
    /// Quit was picked: `ask_before_quit` asks on this frame.
    pub(super) quit: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct MenuKey {
    on: bool,
    gen: u64,
    /// the clock to the minute: a task due at a time turns overdue
    minute: i64,
    unread: usize,
    huddle: Option<(u64, bool)>,
    ko: bool,
}

impl MenubarRt {
    pub(super) fn new(persist: bool) -> Self {
        MenubarRt {
            on: !persist || Data::menu_bar_icon(),
            live: persist,
            ..Default::default()
        }
    }
}

impl App {
    /// What the menu bar icon shows at `now`.
    pub(super) fn menubar_menu(&self, unread: usize, now: chrono::NaiveDateTime) -> Menu {
        let me = self.data.me;
        let day = now.date();
        let mut mine: Vec<&Task> = self
            .data
            .tasks
            .iter()
            .filter(|t| {
                t.assignees.contains(&me)
                    && !t.archived
                    && !self.data.is_closed(t)
                    && t.due.is_some_and(|d| d <= day)
            })
            .collect();
        // overdue first, each group by when it was due
        mine.sort_by_key(|t| (!t.is_overdue_at(now), t.due_moment(), t.id));
        let more_due = mine.len().saturating_sub(MAX_TASKS);
        let due = mine
            .into_iter()
            .take(MAX_TASKS)
            .map(|t| DueTask {
                id: t.id,
                name: t.name.clone(),
                overdue: t.is_overdue_at(now),
            })
            .collect();
        let huddle = self.huddle.channel.map(|ch| HuddleRow {
            place: self.huddle_place(ch),
            muted: self.huddle.muted,
        });
        Menu {
            unread,
            due,
            more_due,
            huddle,
        }
    }

    /// Once a frame: what was picked in the menu, then the menu itself if
    /// what it comes from changed.
    pub(super) fn menubar_tick(&mut self, ctx: &egui::Context, signing_in: bool) {
        for pick in crate::menubar::take_picked() {
            self.menubar_pick(pick, Some(ctx));
        }
        let unread = if signing_in { 0 } else { self.dock_count() };
        let now = now_local();
        let key = MenuKey {
            on: self.menubar.on && !signing_in,
            gen: self.data_gen.get(),
            minute: now.and_utc().timestamp() / 60,
            unread,
            huddle: self.huddle.channel.map(|c| (c, self.huddle.muted)),
            ko: crate::i18n::is_ko(),
        };
        if self.menubar.key.as_ref() == Some(&key) {
            return;
        }
        let menu = key.on.then(|| self.menubar_menu(unread, now));
        self.menubar.key = Some(key);
        if menu == self.menubar.shown {
            return;
        }
        if self.menubar.live {
            crate::menubar::show(menu.as_ref());
        }
        self.menubar.handed += 1;
        self.menubar.shown = menu;
    }

    /// Does what was picked in the menu bar icon's menu.
    pub(super) fn menubar_pick(&mut self, pick: Pick, ctx: Option<&egui::Context>) {
        match pick {
            Pick::OpenInbox => self.link_pending = Some(location_link(Location::Inbox)),
            Pick::OpenToday => self.link_pending = Some(location_link(Location::TodayOverdue)),
            Pick::OpenTask(id) => self.link_pending = Some(task_link(id)),
            Pick::SetMuted(m) => self.set_huddle_muted(m),
            Pick::LeaveHuddle => self.leave_huddle(),
            Pick::OpenSettings => self.open_settings("My settings"),
            Pick::OpenApp => {}
            Pick::Quit => self.menubar.quit = true,
        }
        if let Some(ctx) = ctx {
            if pick.brings_forward() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            ctx.request_repaint();
        }
    }

    /// "Show Workboard in the menu bar" switched: kept on this computer,
    /// and the icon comes or goes on this frame.
    pub(super) fn set_menu_bar_icon(&mut self, on: bool) {
        self.menubar.on = on;
        if self.persist {
            Data::set_menu_bar_icon(on);
        }
    }
}
