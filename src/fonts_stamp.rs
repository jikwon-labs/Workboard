//! Text laid out by egui (a `Galley`) holds where each glyph's picture sits
//! in the font atlas, the texture all text is drawn from. egui makes the
//! atlas anew when the screen's scale changes (the window moved between a
//! Retina and a plain monitor), when it is nearly full (a long session with
//! a lot of Korean text) or when the fonts change, and lets go of its own
//! laid-out text then. Text the app keeps laid out across frames must be
//! laid out again too, or it shows other glyphs' pictures, or nothing,
//! until something makes it again. `FontsStamp` tells when.

use egui::epaint::{mutex::Mutex, TextureAtlas};
use std::sync::{Arc, Weak};

/// The font atlas in use (and the screen scale) when some text was laid
/// out: kept with the layout, and compared with `FontsStamp::now` before
/// the layout is used again.
#[derive(Clone, Default)]
pub struct FontsStamp {
    ppp: u32,
    /// Held weakly, so its address can't be a newer atlas's while kept.
    atlas: Weak<Mutex<TextureAtlas>>,
}

impl FontsStamp {
    /// The atlas text laid out now goes into.
    pub fn now(ctx: &egui::Context) -> FontsStamp {
        let (ppp, atlas) = ctx.fonts(|f| (f.pixels_per_point(), f.texture_atlas()));
        FontsStamp {
            ppp: ppp.to_bits(),
            atlas: Arc::downgrade(&atlas),
        }
    }
}

impl PartialEq for FontsStamp {
    fn eq(&self, other: &FontsStamp) -> bool {
        self.ppp == other.ppp && self.atlas.ptr_eq(&other.atlas)
    }
}

impl std::fmt::Debug for FontsStamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "FontsStamp({}, {:p})",
            f32::from_bits(self.ppp),
            self.atlas.as_ptr()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(ctx: &egui::Context, ppp: f32) -> FontsStamp {
        let mut input = egui::RawInput::default();
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(ppp);
        let mut stamp = None;
        let _ = ctx.run(input, |ctx| stamp = Some(FontsStamp::now(ctx)));
        stamp.unwrap()
    }

    /// Moving the window to a screen of another scale, or egui making the
    /// font atlas anew, changes the stamp; frames with neither don't.
    #[test]
    fn a_new_font_atlas_or_screen_scale_changes_the_stamp() {
        let ctx = egui::Context::default();
        let retina = pass(&ctx, 2.0);
        assert_eq!(pass(&ctx, 2.0), retina, "nothing changed");
        let plain = pass(&ctx, 1.0);
        assert_ne!(plain, retina, "another screen scale");
        assert_eq!(pass(&ctx, 1.0), plain);

        // new fonts: a new atlas at the same scale
        let mut defs = ctx.fonts(|f| f.lock().fonts.definitions().clone());
        defs.families
            .entry(egui::FontFamily::Name("stamp-test".into()))
            .or_default();
        ctx.set_fonts(defs);
        let renewed = pass(&ctx, 1.0);
        assert_ne!(renewed, plain, "a new atlas");
        assert_eq!(pass(&ctx, 1.0), renewed);
    }
}
