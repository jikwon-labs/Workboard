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
}
