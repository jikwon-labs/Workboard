// A space's Color & Icon, as on the Mac (the space menu's Color & Icon in
// src/app/parity/context_menus.rs, SPACE_ICONS in src/app/parity.rs,
// space_glyph in src/model/query.rs): its colour from the status palette
// (not its first, grey, colour) and the symbol on its square, or its first
// letter while it has none.

import Foundation

extension Edits {
    /// SPACE_ICONS: "" (the space's first letter), then the symbols a space
    /// can wear, in the Mac's order.
    public static let spaceIcons = ["", "\u{2605}", "\u{25C6}", "\u{25CF}", "\u{25B2}", "\u{2665}", "\u{2691}", "\u{2714}",
                                    "\u{2600}", "\u{2699}", "\u{263A}", "\u{25A0}"]

    /// The colours Color & Icon offers: the status palette without grey.
    public static var spaceColors: [[Int]] { Array(statusPalette.dropFirst()) }

    /// space_glyph: what a space's square shows, its symbol or the first
    /// letter of its name in capitals ("S" for a space without a name).
    public static func spaceGlyph(name: String, icon: String) -> String {
        guard icon.isEmpty else { return icon }
        return name.first.map { String($0).uppercased() } ?? "S"
    }

    /// Color & Icon's icon: one of `spaceIcons` ("" for the letter).
    @discardableResult
    public static func setSpaceIcon(_ data: inout JSON, space: UInt64, to icon: String) -> Bool {
        data.updateItem(at: "spaces", id: space) { s in
            if (s["icon"]?.string ?? "") != icon { s["icon"] = .string(icon) }
        }
    }
}

extension SpaceView {
    /// What the space's square shows (Edits.spaceGlyph).
    public var glyph: String { Edits.spaceGlyph(name: name, icon: icon) }
}
