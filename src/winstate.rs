// The window's size and place, kept in window.json beside the data so the
// app opens as it was left. The first start has no file: the usual
// 1440 x 900 in the middle of the screen.

use crate::model::Data;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The size the window opens at when nothing was kept.
pub const DEFAULT_SIZE: [f32; 2] = [1440.0, 900.0];

/// The smallest window the app allows (narrower ones get the drawer and
/// then one column, src/app/shell/narrow.rs).
pub const MIN_SIZE: [f32; 2] = [360.0, 520.0];

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct WinState {
    /// inside size, in points
    pub w: f32,
    pub h: f32,
    /// top left of the window on the screen, in points
    pub x: f32,
    pub y: f32,
    /// Maximized (Windows): the size and place above are what it goes back
    /// to when restored.
    #[serde(default)]
    pub max: bool,
}

fn path() -> PathBuf {
    Data::dir().join("window.json")
}

/// How much of the strip along the window's top (where it is dragged) a
/// screen must show for the kept place to be used, in points.
const GRAB: [f32; 2] = [120.0, 24.0];

/// Whether the kept place shows enough of the window on one of `screens`
/// (left, top, right, bottom, in points): a monitor unplugged since would
/// leave it where nothing shows it, with no way to drag it back.
pub fn on_a_screen(st: &WinState, screens: &[[f32; 4]]) -> bool {
    let strip = [st.x, st.y, st.x + st.w, st.y + GRAB[1].min(st.h)];
    screens.iter().any(|s| {
        let w = strip[2].min(s[2]) - strip[0].max(s[0]);
        let h = strip[3].min(s[3]) - strip[1].max(s[1]);
        w >= GRAB[0].min(st.w) && h >= strip[3] - strip[1]
    })
}

/// The kept place, when a connected screen shows it (`on_a_screen`); where
/// the screens can't be asked (`crate::os::screens`), it is trusted.
pub fn place(st: &WinState) -> Option<[f32; 2]> {
    let shown = crate::os::screens().is_none_or(|s| on_a_screen(st, &s));
    shown.then_some([st.x, st.y])
}

/// Room kept above the window's inside for its title bar, in points.
const TITLE_BAR: f32 = 32.0;

/// The first start's size and place on `screen` (the part of the main
/// screen windows may use: left, top, right, bottom, in points): the usual
/// size, or as much of it as there is room for, in the middle. Windows
/// opened the usual size wherever it liked, and on a laptop's screen part
/// of the window, its close button too, was out of sight.
pub fn first(size: [f32; 2], screen: [f32; 4]) -> ([f32; 2], [f32; 2]) {
    let room = [screen[2] - screen[0], screen[3] - screen[1] - TITLE_BAR];
    let w = size[0].min(room[0]).max(MIN_SIZE[0]);
    let h = size[1].min(room[1]).max(MIN_SIZE[1]);
    let x = screen[0] + ((room[0] - w) / 2.0).max(0.0);
    let y = screen[1] + ((room[1] - h) / 2.0).max(0.0);
    ([w, h], [x, y])
}

/// What to keep of the window as it is `now`. A maximized one keeps the
/// size and place it had `before` (it fills the screen, and its own would
/// open the next window that big without being maximized) and is marked,
/// so the next start maximizes it again.
pub fn to_keep(now: WinState, maximized: bool, before: Option<WinState>) -> WinState {
    if maximized {
        WinState {
            max: true,
            ..before.unwrap_or(now)
        }
    } else {
        WinState { max: false, ..now }
    }
}

/// What was kept, if it makes a usable window.
pub fn load() -> Option<WinState> {
    let s = std::fs::read_to_string(path()).ok()?;
    let st: WinState = serde_json::from_str(&s).ok()?;
    let ok = [st.w, st.h, st.x, st.y].iter().all(|v| v.is_finite())
        && st.w >= MIN_SIZE[0]
        && st.h >= MIN_SIZE[1];
    ok.then_some(st)
}

pub fn save(st: WinState) {
    if let Ok(s) = serde_json::to_string(&st) {
        let _ = crate::model::write_file_atomic(&path(), s.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_no_screen_shows_is_left_out() {
        let at = |x, y| WinState {
            w: 1440.0,
            h: 900.0,
            x,
            y,
            max: false,
        };
        let one = [[0.0, 0.0, 1920.0, 1080.0]];
        // a second monitor to the right, unplugged since
        assert!(!on_a_screen(&at(2100.0, 100.0), &one));
        assert!(on_a_screen(
            &at(2100.0, 100.0),
            &[one[0], [1920.0, 0.0, 4480.0, 1440.0]]
        ));
        assert!(on_a_screen(&at(100.0, 50.0), &one));
        // only a sliver left on screen, or the top above it: not enough to drag
        assert!(!on_a_screen(&at(1900.0, 100.0), &one));
        assert!(!on_a_screen(&at(100.0, -500.0), &one));
        // partly off the left edge, with the top still there to drag
        assert!(on_a_screen(&at(-1000.0, 100.0), &one));
        // a monitor left of the main one has negative places
        assert!(on_a_screen(
            &at(-1800.0, 0.0),
            &[[-1920.0, 0.0, 0.0, 1080.0]]
        ));
    }

    /// The usual 1440 x 900 doesn't fit a laptop's screen (1920 x 1080 at
    /// 150% is 1280 x 720 points, less the taskbar): the first window is
    /// made to fit, all of it on the screen.
    #[test]
    fn the_first_window_fits_the_screen() {
        // room to spare: the usual size, in the middle
        let (size, at) = first(DEFAULT_SIZE, [0.0, 0.0, 2560.0, 1392.0]);
        assert_eq!(size, DEFAULT_SIZE);
        assert_eq!(at, [560.0, 230.0]);
        // a small screen: as wide as it, and no taller than fits under the
        // title bar
        let (size, at) = first(DEFAULT_SIZE, [0.0, 0.0, 1280.0, 672.0]);
        assert_eq!(size, [1280.0, 640.0]);
        assert_eq!(at, [0.0, 0.0]);
        // a taskbar on the left moves the screen's usable part
        let (size, at) = first(DEFAULT_SIZE, [48.0, 0.0, 1080.0, 909.0]);
        assert_eq!(size, [1032.0, 877.0]);
        assert_eq!(at, [48.0, 0.0]);
        // never smaller than the app allows
        let (size, _) = first(DEFAULT_SIZE, [0.0, 0.0, 300.0, 300.0]);
        assert_eq!(size, MIN_SIZE);
    }

    /// A maximized window keeps the size it had before, marked maximized;
    /// restored, it keeps its own again.
    #[test]
    fn a_maximized_window_keeps_the_size_it_goes_back_to() {
        let win = |w, h, x, y, max| WinState { w, h, x, y, max };
        let small = win(900.0, 600.0, 100.0, 80.0, false);
        let filled = win(1920.0, 1009.0, -8.0, -8.0, false);
        assert_eq!(
            to_keep(filled, true, Some(small)),
            win(900.0, 600.0, 100.0, 80.0, true)
        );
        // nothing kept before: its own, still marked
        assert_eq!(to_keep(filled, true, None).max, true);
        // restored: as it is now
        let kept = to_keep(filled, true, Some(small));
        assert_eq!(to_keep(small, false, Some(kept)), small);
        // files from before the mark read as not maximized
        let old: WinState =
            serde_json::from_str(r#"{"w":900.0,"h":600.0,"x":1.0,"y":2.0}"#).unwrap();
        assert!(!old.max);
    }
}
