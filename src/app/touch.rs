// One finger on an iPad's screen, the way iPad apps take it. egui-winit
// turns the first finger into the mouse: put down is a press, moving is a
// drag. That made a swipe over the sidebar drag a row (rows can be dragged
// to move them) instead of scrolling, and a list couldn't be flung. Here,
// before egui sees the input (App::fix_input):
//
// - a finger that moves right away scrolls what is under it, and a quick
//   swipe keeps scrolling for a moment after the finger leaves;
// - a finger lifted without moving is a click (the press is held back until
//   then);
// - a finger held still for a moment, then moved, drags as before;
// - a finger held still a little longer is a right-click: the row's menu
//   opens, as a long press does in iPad apps;
// - after a tap the pointer stays where the finger was, so the tapped row
//   counts as hovered: the buttons a mouse shows over a row (a message's
//   reactions and More, a list row's menu button) are there for the next
//   tap;
// - two fingers pinch: egui zooms from both (its own multi-touch), the
//   pointer sits between them and moving them together pans; the first
//   finger no longer scrolls or clicks on its own.
//
// Only on iPad (`enabled`); tests turn it on.

use egui::{Event, Modifiers, MouseWheelUnit, Pos2, RawInput, TouchId, TouchPhase, Vec2};

/// How far a finger moves (points) before it scrolls instead of clicking.
const MOVE_TO_SCROLL: f32 = 10.0;
/// How long a finger stays still (seconds) before it drags instead.
const HOLD_TO_DRAG: f64 = 0.35;
/// How long a finger stays still (seconds) before it is a right-click.
const HOLD_FOR_MENU: f64 = 0.5;
/// Below this speed (points a second) a let-go list stops.
const FLING_MIN: f32 = 60.0;

#[derive(Default)]
enum State {
    #[default]
    Idle,
    /// Down, not yet a scroll, a click or a drag; the press waits here.
    Pending {
        id: TouchId,
        start: Pos2,
        last: Pos2,
        at: f64,
        press: Option<Event>,
    },
    Scrolling {
        id: TouchId,
        last: Pos2,
        moves: Vec<(f64, Vec2)>,
    },
    /// Held still long enough to drag; the press still waits. Moving now
    /// drags, lifting clicks, holding on opens the menu.
    Held {
        id: TouchId,
        start: Pos2,
        at: f64,
        press: Option<Event>,
    },
    /// Held, then moved: egui gets the finger as the mouse, as before.
    Dragging { id: TouchId },
    /// Two fingers down: a pinch (`a` the first finger, `b` the second).
    Pinching {
        a: (TouchId, Pos2),
        b: (TouchId, Pos2),
    },
    /// A pinch lost one finger: the other is nothing until it's lifted too.
    PinchEnding { id: TouchId },
    /// Held until a right-click went out: the rest of this finger is
    /// nothing, so the menu stays as it opened.
    Menu { id: TouchId },
    /// Let go while moving: the list goes on, slowing down.
    Flinging { speed: Vec2, at: f64 },
}

#[derive(Default)]
pub(super) struct TouchScroll {
    pub enabled: bool,
    state: State,
    /// The release of a finger that scrolled, which was never pressed.
    drop_release: bool,
    /// After a tap or a menu: the pointer stays (no PointerGone).
    keep_pointer: bool,
}

impl TouchScroll {
    pub fn new() -> Self {
        TouchScroll {
            enabled: cfg!(target_os = "ios"),
            ..Default::default()
        }
    }

    /// Rewrites this frame's events. Returns in how many seconds it needs
    /// another frame (a held finger turning into a drag, a fling going on).
    pub fn fix(&mut self, raw: &mut RawInput) -> Option<f64> {
        if !self.enabled {
            return None;
        }
        let now = raw.time.unwrap_or(0.0);
        let mut out = Vec::with_capacity(raw.events.len() + 4);
        // what time alone does: a still finger becomes a drag, a fling moves
        match &mut self.state {
            State::Pending {
                id,
                start,
                at,
                press,
                ..
            } if now - *at >= HOLD_TO_DRAG => {
                self.state = State::Held {
                    id: *id,
                    start: *start,
                    at: *at,
                    press: press.take(),
                };
            }
            State::Held { id, start, at, .. } if now - *at >= HOLD_FOR_MENU => {
                right_click(&mut out, *start);
                self.state = State::Menu { id: *id };
            }
            State::Flinging { speed, at } => {
                let dt = (now - *at).clamp(0.0, 0.1) as f32;
                *at = now;
                scroll(&mut out, *speed * dt);
                *speed *= (-dt * 4.0).exp();
                if speed.length() < FLING_MIN {
                    out.push(Event::PointerGone);
                    self.state = State::Idle;
                }
            }
            _ => {}
        }
        for e in std::mem::take(&mut raw.events) {
            self.take(e, now, &mut out);
        }
        raw.events = out;
        match &self.state {
            State::Pending { at, .. } => Some((HOLD_TO_DRAG - (now - at)).max(0.0)),
            State::Held { at, .. } => Some((HOLD_FOR_MENU - (now - at)).max(0.0)),
            State::Flinging { .. } => Some(0.0),
            _ => None,
        }
    }

    fn take(&mut self, e: Event, now: f64, out: &mut Vec<Event>) {
        let touch = match &e {
            Event::Touch { id, phase, pos, .. } => Some((*id, *phase, *pos)),
            _ => None,
        };
        match (&mut self.state, touch) {
            // a second finger while the first hasn't clicked or dragged: a
            // pinch (the first finger's held-back press never goes out)
            (
                State::Pending { id, last: at, .. }
                | State::Held { id, start: at, .. }
                | State::Scrolling { id, last: at, .. },
                Some((tid, TouchPhase::Start, pos)),
            ) if tid != *id => {
                let a = (*id, *at);
                self.state = State::Pinching { a, b: (tid, pos) };
                self.drop_release = true;
                out.push(Event::PointerMoved(a.1.lerp(pos, 0.5)));
                out.push(e);
            }
            (State::Pinching { a, b }, Some((tid, phase, pos))) if tid == a.0 || tid == b.0 => {
                match phase {
                    TouchPhase::Move => {
                        let mid = a.1.lerp(b.1, 0.5);
                        if tid == a.0 {
                            a.1 = pos;
                        } else {
                            b.1 = pos;
                        }
                        let now_mid = a.1.lerp(b.1, 0.5);
                        // both fingers moving together pan (half of one
                        // finger's move, as the middle moves that much)
                        scroll(out, now_mid - mid);
                        out.push(Event::PointerMoved(now_mid));
                    }
                    _ => {
                        let other = if tid == a.0 { b.0 } else { a.0 };
                        self.state = State::PinchEnding { id: other };
                    }
                }
                out.push(e);
            }
            (State::PinchEnding { id }, Some((tid, phase, _))) if tid == *id => {
                if matches!(phase, TouchPhase::End | TouchPhase::Cancel) {
                    self.state = State::Idle;
                    self.drop_release = true;
                    self.keep_pointer = true;
                }
                out.push(e);
            }
            // during a pinch the pointer stays between the fingers
            (State::Pinching { .. } | State::PinchEnding { .. }, None)
                if matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. }) => {}
            // a new finger (or one that stops a fling)
            (State::Idle | State::Flinging { .. }, Some((id, TouchPhase::Start, pos))) => {
                self.state = State::Pending {
                    id,
                    start: pos,
                    last: pos,
                    at: now,
                    press: None,
                };
                self.drop_release = false;
                self.keep_pointer = false;
                out.push(e);
            }
            (
                State::Pending {
                    id,
                    start,
                    last,
                    press,
                    ..
                },
                Some((tid, phase, pos)),
            ) if tid == *id => {
                match phase {
                    TouchPhase::Move if (pos - *start).length() > MOVE_TO_SCROLL => {
                        // moved away at once: a scroll, and no press at all
                        let d = pos - *last;
                        scroll(out, d);
                        self.state = State::Scrolling {
                            id: tid,
                            last: pos,
                            moves: vec![(now, d)],
                        };
                    }
                    TouchPhase::Move => *last = pos,
                    // lifted where it went down: the press, then (next) its release
                    TouchPhase::End => {
                        out.extend(press.take());
                        self.state = State::Idle;
                        self.keep_pointer = true;
                    }
                    _ => self.state = State::Idle,
                }
                out.push(e);
            }
            (
                State::Held {
                    id, start, press, ..
                },
                Some((tid, phase, pos)),
            ) if tid == *id => {
                match phase {
                    // the press goes out where the finger went down, then
                    // the move: a drag from there
                    TouchPhase::Move if (pos - *start).length() > MOVE_TO_SCROLL => {
                        out.extend(press.take());
                        self.state = State::Dragging { id: tid };
                    }
                    TouchPhase::Move => {}
                    TouchPhase::End => {
                        out.extend(press.take());
                        self.state = State::Idle;
                        self.keep_pointer = true;
                    }
                    _ => self.state = State::Idle,
                }
                out.push(e);
            }
            (State::Menu { id }, Some((tid, phase, _))) if tid == *id => {
                if matches!(phase, TouchPhase::End | TouchPhase::Cancel) {
                    self.state = State::Idle;
                    self.drop_release = true;
                    self.keep_pointer = true;
                }
                out.push(e);
            }
            // a held finger's pointer stays put, and its menu takes no click
            (State::Held { .. } | State::Menu { .. }, None)
                if matches!(e, Event::PointerMoved(_)) => {}
            (State::Menu { .. }, None) if matches!(e, Event::PointerButton { .. }) => {}
            (State::Scrolling { id, last, moves }, Some((tid, phase, pos))) if tid == *id => {
                match phase {
                    TouchPhase::Move => {
                        let d = pos - *last;
                        scroll(out, d);
                        moves.push((now, d));
                        *last = pos;
                    }
                    TouchPhase::End => {
                        // the last tenth of a second sets the speed it goes on at
                        let recent: Vec<_> = moves.iter().filter(|(t, _)| now - t <= 0.1).collect();
                        let span =
                            recent.first().map_or(0.0, |(t, _)| now - t).max(1.0 / 60.0) as f32;
                        let speed = recent.iter().fold(Vec2::ZERO, |a, (_, d)| a + *d) / span;
                        self.drop_release = true;
                        self.state = if speed.length() >= FLING_MIN * 2.0 {
                            State::Flinging { speed, at: now }
                        } else {
                            State::Idle
                        };
                    }
                    _ => {
                        self.drop_release = true;
                        self.state = State::Idle;
                    }
                }
                out.push(e);
            }
            (State::Dragging { id }, Some((tid, TouchPhase::End | TouchPhase::Cancel, _)))
                if tid == *id =>
            {
                self.state = State::Idle;
                out.push(e);
            }
            // the press waits until it's known to be a click or a drag
            (State::Pending { press, .. } | State::Held { press, .. }, None)
                if press.is_none()
                    && matches!(
                        e,
                        Event::PointerButton {
                            pressed: true,
                            button: egui::PointerButton::Primary,
                            ..
                        }
                    ) =>
            {
                *press = Some(e);
            }
            // while scrolling the pointer stays where the finger went down,
            // so the same list takes all of it
            (State::Scrolling { .. }, None) if matches!(e, Event::PointerMoved(_)) => {}
            (_, None)
                if self.drop_release
                    && matches!(e, Event::PointerButton { pressed: false, .. }) =>
            {
                self.drop_release = false;
            }
            // a fling needs the pointer over its list until it stops
            (State::Flinging { .. }, None) if matches!(e, Event::PointerGone) => {}
            (State::Idle, None) if self.keep_pointer && matches!(e, Event::PointerGone) => {
                self.keep_pointer = false;
            }
            _ => out.push(e),
        }
    }
}

/// A right-click (press and release) at `pos`.
fn right_click(out: &mut Vec<Event>, pos: Pos2) {
    for pressed in [true, false] {
        out.push(Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::default(),
        });
    }
}

/// A scroll by `d`, in steps egui applies at once (it spreads steps of 8
/// points and more over several frames, which lags behind a finger).
fn scroll(out: &mut Vec<Event>, d: Vec2) {
    let n = (d.length() / 7.5).ceil().max(1.0);
    if d == Vec2::ZERO {
        return;
    }
    for _ in 0..n as usize {
        out.push(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: d / n,
            modifiers: Modifiers::default(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, PointerButton};

    fn finger_n(n: u64, phase: TouchPhase, x: f32, y: f32) -> Event {
        Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: TouchId(n),
            phase,
            pos: pos2(x, y),
            force: None,
        }
    }

    #[test]
    fn two_fingers_pinch_without_scrolling_or_clicking() {
        let mut t = TouchScroll::new();
        t.enabled = true;
        let press = Event::PointerButton {
            pos: pos2(100.0, 100.0),
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::default(),
        };
        frame(
            &mut t,
            0.0,
            vec![finger_n(1, TouchPhase::Start, 100.0, 100.0), press],
        );
        let out = frame(
            &mut t,
            0.05,
            vec![finger_n(2, TouchPhase::Start, 200.0, 100.0)],
        );
        assert!(
            out.iter()
                .any(|e| matches!(e, Event::PointerMoved(p) if *p == pos2(150.0, 100.0))),
            "the pointer goes between the fingers: {out:?}"
        );
        // spreading apart: no scroll (the middle stays), touches go on to
        // egui for its zoom, the first finger's pointer doesn't
        let out = frame(
            &mut t,
            0.1,
            vec![
                finger_n(1, TouchPhase::Move, 60.0, 100.0),
                Event::PointerMoved(pos2(60.0, 100.0)),
                finger_n(2, TouchPhase::Move, 240.0, 100.0),
            ],
        );
        let wheel: Vec2 = out
            .iter()
            .filter_map(|e| match e {
                Event::MouseWheel { delta, .. } => Some(*delta),
                _ => None,
            })
            .fold(Vec2::ZERO, |a, d| a + d);
        assert!(wheel.length() < 0.01, "scrolled {wheel:?}");
        assert_eq!(
            out.iter()
                .filter(|e| matches!(e, Event::Touch { .. }))
                .count(),
            2
        );
        assert!(!out
            .iter()
            .any(|e| matches!(e, Event::PointerMoved(p) if p.x == 60.0)));
        // both moving down together pans
        let out = frame(
            &mut t,
            0.15,
            vec![
                finger_n(1, TouchPhase::Move, 60.0, 140.0),
                finger_n(2, TouchPhase::Move, 240.0, 140.0),
            ],
        );
        let wheel: Vec2 = out
            .iter()
            .filter_map(|e| match e {
                Event::MouseWheel { delta, .. } => Some(*delta),
                _ => None,
            })
            .fold(Vec2::ZERO, |a, d| a + d);
        assert!((wheel.y - 40.0).abs() < 0.01, "panned {wheel:?}");
        // lifting both: no click anywhere, and the leftover finger
        // doesn't scroll
        let out = frame(
            &mut t,
            0.2,
            vec![finger_n(2, TouchPhase::End, 240.0, 140.0)],
        );
        assert!(!out
            .iter()
            .any(|e| matches!(e, Event::PointerButton { pressed: true, .. })));
        let out = frame(
            &mut t,
            0.25,
            vec![finger_n(1, TouchPhase::Move, 60.0, 300.0)],
        );
        assert!(!out.iter().any(|e| matches!(e, Event::MouseWheel { .. })));
        let out = frame(
            &mut t,
            0.3,
            vec![
                finger_n(1, TouchPhase::End, 60.0, 300.0),
                Event::PointerButton {
                    pos: pos2(60.0, 300.0),
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::default(),
                },
            ],
        );
        assert!(!out.iter().any(|e| matches!(e, Event::PointerButton { .. })));
        assert!(matches!(t.state, State::Idle));
    }

    fn touch(phase: TouchPhase, x: f32, y: f32) -> Event {
        Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: TouchId(7),
            phase,
            pos: pos2(x, y),
            force: None,
        }
    }

    fn button(pressed: bool, x: f32, y: f32) -> Event {
        Event::PointerButton {
            pos: pos2(x, y),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        }
    }

    /// What egui-winit sends for a finger going down, moving, coming up.
    fn down(x: f32, y: f32) -> Vec<Event> {
        vec![
            touch(TouchPhase::Start, x, y),
            Event::PointerMoved(pos2(x, y)),
            button(true, x, y),
        ]
    }
    fn moved(x: f32, y: f32) -> Vec<Event> {
        vec![
            touch(TouchPhase::Move, x, y),
            Event::PointerMoved(pos2(x, y)),
        ]
    }
    fn up(x: f32, y: f32) -> Vec<Event> {
        vec![
            touch(TouchPhase::End, x, y),
            button(false, x, y),
            Event::PointerGone,
        ]
    }

    fn frame(t: &mut TouchScroll, time: f64, events: Vec<Event>) -> Vec<Event> {
        let mut raw = RawInput {
            time: Some(time),
            events,
            ..Default::default()
        };
        t.fix(&mut raw);
        raw.events
    }

    fn on() -> TouchScroll {
        TouchScroll {
            enabled: true,
            ..Default::default()
        }
    }

    fn presses(events: &[Event]) -> usize {
        events
            .iter()
            .filter(|e| matches!(e, Event::PointerButton { pressed: true, .. }))
            .count()
    }

    fn scrolled(events: &[Event]) -> Vec2 {
        events
            .iter()
            .filter_map(|e| match e {
                Event::MouseWheel { delta, .. } => Some(*delta),
                _ => None,
            })
            .fold(Vec2::ZERO, |a, d| a + d)
    }

    #[test]
    fn a_tap_is_a_click() {
        let mut t = on();
        let a = frame(&mut t, 0.0, down(100.0, 100.0));
        assert_eq!(presses(&a), 0, "the press waits");
        let b = frame(&mut t, 0.1, up(101.0, 100.0));
        let kinds: Vec<_> = b
            .iter()
            .filter(|e| matches!(e, Event::PointerButton { .. }))
            .map(|e| matches!(e, Event::PointerButton { pressed: true, .. }))
            .collect();
        assert_eq!(kinds, vec![true, false], "a press, then its release");
    }

    #[test]
    fn a_swipe_scrolls_and_never_presses() {
        let mut t = on();
        let mut all = frame(&mut t, 0.0, down(100.0, 400.0));
        all.extend(frame(&mut t, 0.02, moved(100.0, 380.0)));
        all.extend(frame(&mut t, 0.04, moved(100.0, 300.0)));
        all.extend(frame(&mut t, 0.06, up(100.0, 300.0)));
        assert_eq!(presses(&all), 0);
        assert!(!all
            .iter()
            .any(|e| matches!(e, Event::PointerButton { pressed: false, .. })));
        let d = scrolled(&all);
        assert!(
            d.x.abs() < 0.01 && (d.y + 100.0).abs() < 0.01,
            "with the finger: {d:?}"
        );
        assert!(
            all.iter().all(|e| match e {
                Event::MouseWheel { delta, .. } => delta.length() < 8.0,
                _ => true,
            }),
            "in steps egui applies at once"
        );
        assert!(
            !all.iter()
                .any(|e| matches!(e, Event::PointerMoved(p) if p.y < 400.0)),
            "the pointer stays over the list"
        );
    }

    #[test]
    fn a_quick_swipe_goes_on_after_the_finger_and_stops() {
        let mut t = on();
        frame(&mut t, 0.0, down(100.0, 400.0));
        frame(&mut t, 0.02, moved(100.0, 360.0));
        frame(&mut t, 0.04, moved(100.0, 320.0));
        let at_up = frame(&mut t, 0.05, up(100.0, 320.0));
        assert!(!at_up.iter().any(|e| matches!(e, Event::PointerGone)));
        let mut later = Vec2::ZERO;
        let mut time = 0.05;
        let mut gone = false;
        for _ in 0..600 {
            time += 1.0 / 60.0;
            let ev = frame(&mut t, time, vec![]);
            later += scrolled(&ev);
            if ev.iter().any(|e| matches!(e, Event::PointerGone)) {
                gone = true;
                break;
            }
        }
        assert!(later.y < -100.0, "it went on: {later:?}");
        assert!(gone, "and stopped");
    }

    #[test]
    fn holding_still_then_moving_drags_as_before() {
        let mut t = on();
        frame(&mut t, 0.0, down(100.0, 100.0));
        let held = frame(&mut t, 0.4, vec![]);
        assert_eq!(presses(&held), 0, "still waiting: a drag or a menu");
        let m = frame(&mut t, 0.45, moved(100.0, 200.0));
        let press = m.iter().position(
            |e| matches!(e, Event::PointerButton { pressed: true, pos, .. } if pos.y == 100.0),
        );
        let moved_to = m
            .iter()
            .position(|e| matches!(e, Event::PointerMoved(p) if p.y == 200.0));
        assert!(
            press.is_some() && press < moved_to,
            "pressed where it went down, then moved: {m:?}"
        );
        assert_eq!(scrolled(&m), Vec2::ZERO);
        let u = frame(&mut t, 0.6, up(100.0, 200.0));
        assert!(u
            .iter()
            .any(|e| matches!(e, Event::PointerButton { pressed: false, .. })));
    }

    fn buttons(events: &[Event]) -> Vec<(PointerButton, bool)> {
        events
            .iter()
            .filter_map(|e| match e {
                Event::PointerButton {
                    button, pressed, ..
                } => Some((*button, *pressed)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn holding_on_is_a_right_click_and_nothing_more() {
        let mut t = on();
        let mut all = frame(&mut t, 0.0, down(100.0, 100.0));
        all.extend(frame(&mut t, 0.4, vec![]));
        all.extend(frame(&mut t, 0.55, vec![]));
        assert_eq!(
            buttons(&all),
            vec![
                (PointerButton::Secondary, true),
                (PointerButton::Secondary, false)
            ]
        );
        // the finger wobbles and comes up: the menu stays as it opened
        let rest = [
            frame(&mut t, 0.6, moved(104.0, 103.0)),
            frame(&mut t, 0.7, up(104.0, 103.0)),
        ]
        .concat();
        assert!(buttons(&rest).is_empty(), "{rest:?}");
        assert!(!rest
            .iter()
            .any(|e| matches!(e, Event::PointerMoved(_) | Event::PointerGone)));
    }

    #[test]
    fn a_short_hold_lifted_is_still_a_click() {
        let mut t = on();
        frame(&mut t, 0.0, down(100.0, 100.0));
        frame(&mut t, 0.4, vec![]);
        let u = frame(&mut t, 0.45, up(100.0, 100.0));
        assert_eq!(
            buttons(&u),
            vec![
                (PointerButton::Primary, true),
                (PointerButton::Primary, false)
            ]
        );
    }

    #[test]
    fn after_a_tap_the_pointer_stays_until_the_next_finger() {
        let mut t = on();
        frame(&mut t, 0.0, down(100.0, 100.0));
        let u = frame(&mut t, 0.1, up(100.0, 100.0));
        assert!(!u.iter().any(|e| matches!(e, Event::PointerGone)), "{u:?}");
        // a swipe later lets it go as before
        frame(&mut t, 1.0, down(100.0, 400.0));
        frame(&mut t, 1.02, moved(100.0, 395.0));
        frame(&mut t, 1.04, moved(100.0, 380.0));
        let s = frame(&mut t, 1.5, up(100.0, 380.0));
        assert!(s.iter().any(|e| matches!(e, Event::PointerGone)), "{s:?}");
    }

    #[test]
    fn off_it_changes_nothing() {
        let mut t = TouchScroll::default();
        let ev = down(1.0, 2.0);
        assert_eq!(frame(&mut t, 0.0, ev.clone()).len(), ev.len());
    }
}
