// What goes on around a meeting's agenda and notes: how it repeats (the
// next one is made by itself), what was left open at the earlier ones, whose
// each action item is, the channel its huddle is in and the docs with it.
//
// A series: every meeting in it has the first one's id in `series`; only the
// latest has `recur`. An hour after that one starts, any teammate's app makes
// the next (`roll_meetings`) and `recur` goes on to it, so deleting the
// latest ends the series. Two apps doing it at once make the same meeting:
// its id comes from the series and the day (`occurrence_id`).

use super::*;

/// How long after a repeating meeting starts the next one is made.
const ROLL_AFTER_SECS: i64 = 3600;

/// Something still open from an earlier meeting of the series.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Left {
    /// A task made from its action items.
    Task(u64),
    /// An unticked line: where it is, which line and what it says.
    Line {
        from: LineOf,
        at: usize,
        text: String,
    },
}

/// Where an unticked line is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LineOf {
    Notes(u64),
    Doc(u64),
}

/// The id of the meeting of `series` on `day`: the same on every computer.
pub(crate) fn occurrence_id(series: u64, day: NaiveDate) -> u64 {
    // the size of the server's own ids, which every app can hold
    crate::sync::fnv(format!("meeting:{}:{}", series, day).as_bytes()) >> 12
}

/// The next meeting's name: "2회차 정기 미팅" becomes "3회차 정기 미팅", "Sync
/// #4" "Sync #5". A name that doesn't count stays.
pub(crate) fn next_title(title: &str) -> String {
    let b = title.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        let (before, after) = (&title[..start], &title[i..]);
        // "회차" and "차" end the word: "3차원" isn't the third
        let counts = |unit: &str| {
            after
                .trim_start()
                .strip_prefix(unit)
                .is_some_and(|r| !r.chars().next().is_some_and(char::is_alphabetic))
        };
        let numbered = counts("회차")
            || counts("차")
            || (before.ends_with('제') && counts("회"))
            || before.ends_with('#');
        if let Some(n) = title[start..i].parse::<u32>().ok().filter(|_| numbered) {
            return format!("{}{}{}", before, n.saturating_add(1), after);
        }
    }
    title.to_string()
}

/// The text of an unticked line ("[ ] Book the room", "- [ ] ..."), None for
/// any other line and for one with nothing after the box.
fn unticked(line: &str) -> Option<&str> {
    let l = line.trim();
    let l = l.strip_prefix("- ").map_or(l, str::trim_start);
    Some(l.strip_prefix("[ ]")?.trim()).filter(|s| !s.is_empty())
}

/// The unticked lines of `text`: (which line, what it says).
pub(crate) fn unticked_lines(text: &str) -> Vec<(usize, String)> {
    text.split('\n')
        .enumerate()
        .filter_map(|(i, l)| Some((i, unticked(l)?.to_string())))
        .collect()
}

/// Tick line `at` of `text` if it still says `what`: whether it did.
pub(crate) fn tick_line(text: &mut String, at: usize, what: &str) -> bool {
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    let Some(l) = lines.get_mut(at).filter(|l| unticked(l) == Some(what)) else {
        return false;
    };
    *l = l.replacen("[ ]", "[x]", 1);
    *text = lines.join("\n");
    true
}

/// When a meeting starts; one whose time can't be read, when its day is over.
fn starts(m: &Meeting) -> Option<i64> {
    match parse_time_of_day(&m.time) {
        Some(at) => local_ts(m.date, at),
        None => local_ts(m.date + Duration::days(1), chrono::NaiveTime::MIN),
    }
}

impl App {
    /// Whose the action item `text` is: "Ann: write the recap" (or "@Ann",
    /// "Ann, Bo: ...") is Ann's, without the name in the task. None when it
    /// doesn't start with members' names. Of two people with one name, the
    /// one attending.
    pub(super) fn action_owner(&self, text: &str, attendees: &[u64]) -> Option<(Vec<u64>, String)> {
        let (names, what) = text.split_once([':', '：'])?;
        let what = what.trim();
        if what.is_empty() {
            return None;
        }
        let mut who = vec![];
        for n in names.split([',', '/', '&']) {
            let n = n.trim().trim_start_matches('@').to_lowercase();
            let is = |m: &&Member| {
                [m.shown(), m.name.as_str()].iter().any(|x| {
                    let x = x.trim().to_lowercase();
                    !x.is_empty() && (n == x || n.strip_suffix('님').map(str::trim_end) == Some(&x))
                })
            };
            let all = || self.data.members.iter().filter(is);
            let id = all()
                .find(|m| attendees.contains(&m.id))
                .or_else(|| all().next())?
                .id;
            if !who.contains(&id) {
                who.push(id);
            }
        }
        Some((who, what.to_string()))
    }

    /// Makes the next meeting of each series whose latest one started an
    /// hour ago: the next day that is still to come, with the same people,
    /// time, agenda and channel.
    pub(crate) fn roll_meetings(&mut self, now: i64) {
        // without the team's copy the series may have gone on already
        if self.on_server() && self.sync_rt.net_status != Some(wb_net::Status::Connected) {
            return;
        }
        let due: Vec<usize> = (0..self.data.extra.meetings.len())
            .filter(|i| {
                let m = &self.data.extra.meetings[*i];
                m.repeats().is_some() && starts(m).is_some_and(|s| s + ROLL_AFTER_SECS <= now)
            })
            .collect();
        for i in due {
            let old = &self.data.extra.meetings[i];
            let Some(next) = next_meeting(old, now) else {
                continue;
            };
            let series = next.series;
            if !self.data.extra.meetings.iter().any(|m| m.id == next.id) {
                self.data.extra.meetings.push(next);
            }
            let old = &mut self.data.extra.meetings[i];
            old.recur = Some(String::new());
            old.series = series;
            self.dirty = true;
        }
    }

    /// The meetings of `m`'s series before it, latest first.
    fn earlier_meetings(&self, m: &Meeting) -> Vec<&Meeting> {
        let Some(series) = m.series else {
            return vec![];
        };
        let at = meeting_order(m);
        let mut v: Vec<&Meeting> = self
            .data
            .extra
            .meetings
            .iter()
            .filter(|x| x.id != m.id && x.series == Some(series) && meeting_order(x) < at)
            .collect();
        v.sort_by_key(|x| std::cmp::Reverse(meeting_order(x)));
        v
    }

    /// The meeting after `m` in its series.
    fn later_meeting(&self, m: &Meeting) -> Option<&Meeting> {
        let series = m.series?;
        let at = meeting_order(m);
        self.data
            .extra
            .meetings
            .iter()
            .filter(|x| x.id != m.id && x.series == Some(series) && meeting_order(x) > at)
            .min_by_key(|x| meeting_order(x))
    }

    /// What the series' earlier meetings left open, the latest one's first:
    /// tasks made there that aren't done, and unticked lines of their notes
    /// and docs. Read as it stands now, so what gets done goes away.
    pub(crate) fn meeting_left(&self, m: &Meeting) -> Vec<Left> {
        let mut out: Vec<Left> = vec![];
        let mut said = std::collections::HashSet::new();
        for x in self.earlier_meetings(m) {
            for id in x.tasks.iter().flatten() {
                let open = self
                    .task(*id)
                    .is_some_and(|t| self.task_visible(t) && !self.data.is_closed(t));
                if open && !out.contains(&Left::Task(*id)) {
                    out.push(Left::Task(*id));
                }
            }
            let mut lines = |from: LineOf, text: &str| {
                for (at, text) in unticked_lines(text) {
                    // the same thing written down at each meeting shows once
                    if said.insert(text.to_lowercase()) {
                        out.push(Left::Line { from, at, text });
                    }
                }
            };
            lines(LineOf::Notes(x.id), &x.notes);
            for d in self.meeting_docs(x) {
                lines(LineOf::Doc(d.id), &d.body);
            }
        }
        out
    }

    /// The docs with meeting `m` that I can open.
    fn meeting_docs(&self, m: &Meeting) -> Vec<&Doc> {
        m.docs
            .iter()
            .flatten()
            .filter_map(|id| self.data.docs.iter().find(|d| d.id == *id))
            .filter(|d| self.doc_shown(d))
            .collect()
    }

    /// Ticks an open line where it was written.
    fn tick_left(&mut self, from: LineOf, at: usize, text: &str) {
        let ticked = match from {
            LineOf::Notes(id) => self
                .data
                .extra
                .meetings
                .iter_mut()
                .find(|m| m.id == id)
                .is_some_and(|m| tick_line(&mut m.notes, at, text)),
            LineOf::Doc(id) => {
                let d = self.data.docs.iter_mut().find(|d| d.id == id);
                d.is_some_and(|d| {
                    let ticked = tick_line(&mut d.body, at, text);
                    if ticked {
                        d.updated = now_ts();
                    }
                    ticked
                })
            }
        };
        self.dirty |= ticked;
    }

    /// Makes a task of every action item in the notes of meeting `idx`: for
    /// the people a line names, else for everyone attending. Each line that
    /// became one is ticked.
    pub(super) fn make_meeting_tasks(&mut self, idx: usize) {
        // the List in view, else the first one that isn't archived
        let list = self
            .default_list()
            .filter(|l| !self.data.list_archived(*l))
            .or_else(|| {
                let me = self.data.me;
                self.data
                    .spaces
                    .iter()
                    .filter(|s| !s.archived && s.private_owner.is_none_or(|o| o == me))
                    .flat_map(|s| {
                        s.folders
                            .iter()
                            .flat_map(|f| f.lists.iter())
                            .chain(s.lists.iter())
                    })
                    .find(|l| !l.archived)
                    .map(|l| l.id)
            });
        let Some(list) = list else {
            self.toast(tr("Make a List first: action items become tasks in a List"));
            return;
        };
        let m = &self.data.extra.meetings[idx];
        let everyone: Vec<u64> = m
            .attendees
            .iter()
            .copied()
            .filter(|a| self.data.member(*a).is_some())
            .collect();
        let mut made = vec![];
        for (at, text) in unticked_lines(&m.notes.clone()) {
            let (assignees, name) = self
                .action_owner(&text, &everyone)
                .unwrap_or_else(|| (everyone.clone(), text.clone()));
            let task = self.add_now(Action::Add {
                list,
                name,
                status: None,
                priority: DEFAULT_PRIORITY,
                assignees,
                due: None,
                parent: None,
                open: false,
            });
            if let Some(id) = task {
                made.push(id);
                tick_line(&mut self.data.extra.meetings[idx].notes, at, &text);
            }
        }
        if made.is_empty() {
            return;
        }
        let m = &mut self.data.extra.meetings[idx];
        m.tasks.get_or_insert_with(Vec::new).extend(made);
        self.dirty = true;
        self.toast(trf!(
            "Tasks created from the meeting notes in {}",
            self.data.list_name(list)
        ));
    }

    /// Under the date: how it repeats, and the next one once it is made.
    pub(super) fn meeting_repeat_row(&mut self, ui: &mut Ui, t: &Theme, idx: usize) {
        let m = self.data.extra.meetings[idx].clone();
        let next = self.later_meeting(&m).map(|n| (n.id, n.date));
        ui.horizontal_wrapped(|ui| {
            if let Some((id, date)) = next.filter(|_| m.repeats().is_none()) {
                // the series went on: how it repeats is set on its latest one
                let r = icon_button(
                    ui,
                    t,
                    Icon::Repeat,
                    &trf!("Next: {}", fmt_date(date)),
                    "Next meeting",
                    true,
                );
                if r.clicked() {
                    self.meeting_open = Some(id);
                }
                return;
            }
            let label = match m.repeats() {
                Some(_) => tr(recur_label(&m.recur)),
                None => tr("Repeat"),
            };
            let r = icon_button(ui, t, Icon::Repeat, label, "Meeting repeat", true)
                .on_hover_text(tr("The next meeting is made an hour after this one starts, with the same people and agenda."));
            let mut pick = None;
            popup(ui, &r, ui.id().with("meet_recur"), 180.0, |ui| {
                for (v, label) in RECUR {
                    let sel = m.repeats().unwrap_or("") == v;
                    if menu_row_plain(ui, t, tr(label), sel).clicked() {
                        pick = Some(v);
                        close_popup(ui);
                    }
                }
            });
            if let Some(v) = pick {
                let m = &mut self.data.extra.meetings[idx];
                if !v.is_empty() || m.recur.is_some() {
                    m.recur = Some(v.to_string());
                    m.series.get_or_insert(m.id);
                    self.dirty = true;
                }
            }
            if let Some(r) = m.repeats() {
                let skip = ui.add(ghost(egui::Button::new(
                    RichText::new(tr("Skip this one")).color(t.text2),
                )));
                name_it(&skip, "Skip this meeting");
                if skip.clicked() {
                    let (date, day) = next_recur(m.date, r, m.recur_day);
                    let m = &mut self.data.extra.meetings[idx];
                    m.date = date;
                    m.recur_day = day.or(m.recur_day);
                    self.dirty = true;
                    self.toast(trf!("Moved to {}", fmt_date(date)));
                }
            }
        });
    }

    /// What earlier meetings left open, under the agenda.
    pub(super) fn meeting_left_block(&mut self, ui: &mut Ui, t: &Theme, idx: usize) {
        let left = self.meeting_left(&self.data.extra.meetings[idx]);
        if left.is_empty() {
            return;
        }
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Still open from earlier meetings")).color(t.text2));
        for x in left {
            match x {
                Left::Task(id) => {
                    let Some(name) = self.task(id).map(|t| t.name.clone()) else {
                        continue;
                    };
                    ui.horizontal(|ui| {
                        let mut done = false;
                        let c = check(ui, &mut done, "");
                        name_it(&c, &format!("Done {}", name));
                        if c.changed() {
                            self.toggle_done(id);
                        }
                        let b = ui.add(ghost(egui::Button::new(&name).truncate()));
                        name_it(&b, &format!("Open task {}", name));
                        if b.clicked() {
                            self.actions.push(Action::Open(id));
                        }
                    });
                }
                Left::Line { from, at, text } => {
                    let may = match from {
                        LineOf::Notes(_) => true,
                        LineOf::Doc(id) => self.doc_level(id) >= crate::sync::Level::Edit,
                    };
                    let mut done = false;
                    let r = ui.add_enabled_ui(may, |ui| check(ui, &mut done, &text).changed());
                    if r.inner {
                        self.tick_left(from, at, &text);
                    }
                }
            }
        }
    }

    /// The channel its huddle is in, with the way into it.
    pub(super) fn meeting_huddle_row(&mut self, ui: &mut Ui, t: &Theme, idx: usize) {
        let mine = self.data.extra.meetings[idx].channel.filter(|c| *c != 0);
        let mut channels: Vec<(u64, String)> = self
            .data
            .channels
            .iter()
            .filter(|c| c.kind == ChannelKind::Channel && self.can_see(c))
            .map(|c| (c.id, self.channel_label(c)))
            .collect();
        channels.sort_by_key(|c| c.1.to_lowercase());
        let picked = mine.and_then(|id| channels.iter().find(|c| c.0 == id).cloned());
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Huddle")).color(t.text2));
        let mut set = None;
        ui.horizontal_wrapped(|ui| {
            let label = match (&picked, mine) {
                (Some((_, name)), _) => name.clone(),
                // someone else's private channel: only that there is one
                (None, Some(_)) => tr("A private channel").into(),
                (None, None) => tr("Pick a channel").into(),
            };
            let r = icon_button(ui, t, Icon::Phone, &label, "Meeting channel", true);
            popup(ui, &r, ui.id().with("meet_channel"), 240.0, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        if mine.is_some() && menu_row_plain(ui, t, tr("None"), false).clicked() {
                            set = Some(0);
                            close_popup(ui);
                        }
                        for (id, name) in &channels {
                            if menu_row_plain(ui, t, name, mine == Some(*id)).clicked() {
                                set = Some(*id);
                                close_popup(ui);
                            }
                        }
                    });
            });
            if let Some((id, _)) = picked {
                let live = !self.huddle_members_in(id).is_empty();
                let go = if live {
                    tr("Join")
                } else {
                    tr("Start a huddle")
                };
                let b = ui.button(go);
                name_it(&b, "Meeting huddle");
                if b.clicked() {
                    if live {
                        self.join_huddle(id);
                    } else if self.huddles_on_server() {
                        self.start_huddle(id);
                    } else {
                        // the call dialog says what can be had without the server
                        self.section = Section::Chat;
                        self.chat.open = Some(id);
                        self.open_call_dialog();
                    }
                }
            }
        });
        if let Some(id) = set {
            self.data.extra.meetings[idx].channel = Some(id);
            self.dirty = true;
        }
        if mine.is_some() {
            ui.add(
                egui::Label::new(
                    RichText::new(tr(
                        "Record the huddle on the day of the meeting and its notes are added below.",
                    ))
                    .small()
                    .color(t.text3),
                )
                .wrap(),
            );
        }
    }

    /// The docs with the meeting, and picking one to add.
    pub(super) fn meeting_docs_block(&mut self, ui: &mut Ui, t: &Theme, idx: usize) {
        let m = &self.data.extra.meetings[idx];
        let has: Vec<u64> = m.docs.clone().unwrap_or_default();
        let title = |d: &Doc| {
            if d.title.trim().is_empty() {
                tr("Untitled").to_string()
            } else {
                d.title.clone()
            }
        };
        let docs: Vec<(u64, String, bool)> = self
            .meeting_docs(m)
            .into_iter()
            .map(|d| (d.id, title(d), d.private))
            .collect();
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Meeting notes and docs")).color(t.text2));
        let mut remove = None;
        for (id, name, private) in &docs {
            ui.horizontal(|ui| {
                let x = icon_button(ui, t, Icon::Close, "", &format!("Unlink {}", name), false)
                    .on_hover_text(tr("Take it off this meeting. The doc stays."));
                if x.clicked() {
                    remove = Some(*id);
                }
                if *private {
                    let (r, resp) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    line_icon(ui.painter(), Icon::Lock, r.center(), t.text3);
                    resp.on_hover_text(tr("Private: only its owner sees it here."));
                }
                let b = ui.add(ghost(egui::Button::new(name).truncate()));
                name_it(&b, &format!("Open doc {}", name));
                if b.clicked() {
                    self.open_target(&format!("doc:{}", id));
                }
            });
        }
        let r = icon_button(ui, t, Icon::Docs, tr("Link a doc"), "Link a doc", true);
        let id = ui.id().with("meet_doc");
        let mut q = self.sweep.side_find.remove("meet_doc").unwrap_or_default();
        if r.clicked() {
            q.clear();
        }
        let mut add = None;
        popup(ui, &r, id, 300.0, |ui| {
            super::hubs::side::side_search(ui, t, &mut q, tr("Find a doc"), "Find a doc to link");
            let ql = q.trim().to_lowercase();
            // meeting notes first, then the latest
            let mut found: Vec<&Doc> = self
                .data
                .docs
                .iter()
                .filter(|d| self.doc_shown(d) && !has.contains(&d.id))
                .filter(|d| ql.is_empty() || d.title.to_lowercase().contains(&ql))
                .collect();
            found.sort_by_key(|d| (!d.meeting_note, std::cmp::Reverse(d.updated)));
            if found.is_empty() {
                ui.label(RichText::new(tr("No doc has that name")).color(t.text3));
            }
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    for d in found.into_iter().take(50) {
                        let name = title(d);
                        let row = menu_row_named(
                            ui,
                            t,
                            &format!("Link {}", name),
                            &name,
                            false,
                            |p, c| line_icon(p, Icon::Docs, c, t.text2),
                        );
                        if row.clicked() {
                            add = Some(d.id);
                            close_popup(ui);
                        }
                    }
                });
        });
        self.sweep.side_find.insert("meet_doc", q);
        if add.is_some() || remove.is_some() {
            let docs = self.data.extra.meetings[idx]
                .docs
                .get_or_insert_with(Vec::new);
            docs.retain(|d| Some(*d) != remove);
            docs.extend(add);
            self.dirty = true;
        }
    }
}

/// The meeting after `old` in its series, on its next day still to come at
/// `now`. None when it doesn't repeat.
pub(crate) fn next_meeting(old: &Meeting, now: i64) -> Option<Meeting> {
    let recur = old.repeats()?;
    let mut next = Meeting {
        title: next_title(&old.title),
        time: old.time.clone(),
        attendees: old.attendees.clone(),
        agenda: old.agenda.clone(),
        channel: old.channel,
        recur: old.recur.clone(),
        series: Some(old.series.unwrap_or(old.id)),
        date: old.date,
        recur_day: old.recur_day,
        ..Default::default()
    };
    loop {
        let (date, day) = next_recur(next.date, recur, next.recur_day);
        if date <= next.date {
            return None; // a repeat this version doesn't know
        }
        next.date = date;
        next.recur_day = day;
        if starts(&next)? > now {
            break;
        }
    }
    next.id = occurrence_id(next.series?, next.date);
    Some(next)
}
