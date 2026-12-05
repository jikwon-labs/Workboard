// Shared screens in a huddle, by the Mac app's rules (huddle_shown_videos in
// src/app/huddle.rs, huddle_stage and screen_window_body in
// src/app/huddle/panel.rs):
//
// - A shared screen arrives as its own video (LiveKit source screen_share),
//   apart from the sharer's camera; the Mac keys it "<identity>#screen".
// - The others' screens come first, in identity order; yours last.
// - While anyone else shares, their screens fill the stage, each as large as
//   its share of the height lets it, with "<name>'s screen" under it; the
//   tiles (cameras and initials) go to a strip under them.
// - When a shared screen ends it goes from the stage; a large view that was
//   showing it moves to another shared screen, or closes when none is left.
//
// The iPhone shows the others' screens only: what this iPhone shares is its
// whole screen, the huddle screen included, so a copy of it would only
// repeat inside itself. The huddle screen says "Sharing your screen" instead.
//
// How sharp each picture comes is LiveKit's adaptive stream on the iPhone
// (RoomOptions.adaptiveStream): it tells the server how large each video is
// drawn, as the Mac's wb_voice::quality::layer_for does, and pauses a video
// nobody sees.

import Foundation

public enum HuddleScreens {
    /// The Mac's key for someone's shared screen (screen_key in
    /// crates/wb-voice/src/lib.rs; identities never hold '#').
    public static func key(_ identity: String) -> String { identity + suffix }

    /// Whose screen a key is, if it is a shared screen's.
    public static func owner(ofKey key: String) -> String? {
        key.hasSuffix(suffix) ? String(key.dropLast(suffix.count)) : nil
    }

    private static let suffix = "#screen"

    /// The sharers in the order their screens show: the others' by
    /// identity, yours (`me`) last.
    public static func order(_ sharers: [String], me: String = HuddleSignals.me) -> [String] {
        sharers.sorted { a, b in
            if (a == me) != (b == me) { return b == me }
            return a < b
        }
    }

    /// The shape of a picture: its height over its width (16:9 until the
    /// first picture says otherwise, as on the Mac).
    public static func aspect(width: Int32?, height: Int32?) -> Double {
        guard let w = width, let h = height, w > 0, h > 0 else { return 9.0 / 16.0 }
        return Double(h) / Double(w)
    }

    /// How large each shared screen is drawn in a `width` by `height` area,
    /// stacked from the top with `gap` between them and a `label` line under
    /// each: every screen gets the same share of the height and is as large
    /// as its shape lets it in that share and the width.
    public static func sizes(aspects: [Double], width: Double, height: Double, label: Double, gap: Double) -> [CGSize] {
        guard !aspects.isEmpty, width > 0 else { return [] }
        let n = Double(aspects.count)
        let each = max(40, (height - gap * (n - 1)) / n - label)
        return aspects.map { a in
            let aspect = max(a, 0.01)
            let w = min(width, each / aspect)
            return CGSize(width: w, height: w * aspect)
        }
    }

    /// The screen a large view shows after the shared screens changed:
    /// the one it showed while still shared, else the first left, else none
    /// (the large view closes).
    public static func shown(_ current: String?, among screens: [String]) -> String? {
        if let current, screens.contains(current) { return current }
        return screens.first
    }
}
