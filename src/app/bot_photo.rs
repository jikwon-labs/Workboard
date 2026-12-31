// Pictures of the bots that have no photo file of their own, for message
// notifications: GitHub's mark on GitHub's messages and the app's icon on
// the workspace bot's (while its owner chose none), as the chat shows them
// (`paint_github_icon`, `paint_bot_icon`).
//
// The app's own banners take the PNG (`App::bot_photo`, notify.rs). For the
// server's pushes while the app is quit, the notification extension finds
// them as files next to teammates' photos (`share`): the push says which
// ("from": {"icon": "github"}, server/src/push.rs `sender_card`), and
// MessageSender.iconFile in ios/WorkboardKit knows the names.

use super::*;
use crate::notifier::Photo;
use std::sync::OnceLock;

/// Pixels a side, as the photos the iPhone keeps for its notifications
/// (MessageSender.avatarSide).
const SIDE: u32 = 180;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum BotPicture {
    GitHub,
    Workboard,
}

impl BotPicture {
    pub(super) const ALL: [BotPicture; 2] = [BotPicture::GitHub, BotPicture::Workboard];

    /// Its file's name in the shared "Avatars" folder.
    pub(super) fn file(self) -> &'static str {
        match self {
            BotPicture::GitHub => "github.png",
            BotPicture::Workboard => "workboard.png",
        }
    }

    /// The picture as a PNG, made once. It fills its square: the system
    /// cuts a sender's picture round itself.
    pub(super) fn png(self) -> Option<&'static [u8]> {
        static MADE: [OnceLock<Option<Vec<u8>>>; 2] = [OnceLock::new(), OnceLock::new()];
        MADE[self as usize]
            .get_or_init(|| {
                let img = match self {
                    BotPicture::GitHub => github_picture(),
                    BotPicture::Workboard => app_picture(),
                }?;
                let mut out = std::io::Cursor::new(vec![]);
                img.write_to(&mut out, image::ImageFormat::Png).ok()?;
                Some(out.into_inner())
            })
            .as_deref()
    }
}

/// GitHub's mark in black on white, as large in its square as in the chat.
fn github_picture() -> Option<image::RgbaImage> {
    let side = SIDE * 7 / 10;
    let mark = super::github::mark_pixmap(side)?;
    let mut img = image::RgbaImage::from_pixel(SIDE, SIDE, image::Rgba([255; 4]));
    let at = (SIDE - side) / 2;
    for (i, p) in mark.pixels().iter().enumerate() {
        let (x, y) = (i as u32 % side, i as u32 / side);
        let v = 255 - p.alpha();
        img.put_pixel(at + x, at + y, image::Rgba([v, v, v, 255]));
    }
    Some(img)
}

/// The app's icon without the clear margin around its rounded square, whose
/// corners are filled in.
fn app_picture() -> Option<image::RgbaImage> {
    let icon = image::load_from_memory_with_format(
        include_bytes!("../../Resources/AppIcon-256.png"),
        image::ImageFormat::Png,
    )
    .ok()?
    .to_rgba8();
    // the square is 100 to 924 of 1024 (Resources/AppIcon.svg), its light
    // edge about 6 wide
    let from = icon.width() * 108 / 1024;
    let side = icon.width() - 2 * from;
    let mut img = image::imageops::crop_imm(&icon, from, from, side, side).to_image();
    let ground = [0x14u32, 0x14, 0x17];
    for p in img.pixels_mut() {
        let a = u32::from(p[3]);
        for (c, g) in ground.iter().enumerate() {
            p[c] = ((u32::from(p[c]) * a + g * (255 - a)) / 255) as u8;
        }
        p[3] = 255;
    }
    Some(img)
}

/// Writes the pictures into `folder` (the shared "Avatars"), over an earlier
/// version's.
pub(super) fn share(folder: &std::path::Path) {
    if wb_fs::create_dir_all(folder).is_err() {
        return;
    }
    for b in BotPicture::ALL {
        let Some(png) = b.png() else { continue };
        let tmp = folder.join(format!(".{}.part", b.file()));
        let ok =
            wb_fs::write(&tmp, png).is_ok() && wb_fs::rename(&tmp, folder.join(b.file())).is_ok();
        if !ok {
            let _ = wb_fs::remove_file(&tmp);
        }
    }
}

impl App {
    /// The picture of the bot that posted `m`, as the chat shows it; None
    /// for a webhook, command or workflow (its name's initials show).
    pub(super) fn bot_photo(&self, m: &Message) -> Option<Photo> {
        if m.workboard_bot {
            let chosen = self.data.extra.bot_icon.as_ref();
            return chosen
                .and_then(|a| self.files.local(&a.file))
                .map(Photo::File)
                .or_else(|| BotPicture::Workboard.png().map(Photo::Png));
        }
        if super::github::is_github(m) {
            return BotPicture::GitHub.png().map(Photo::Png);
        }
        None
    }
}
