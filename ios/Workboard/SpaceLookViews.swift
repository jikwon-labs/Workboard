// A space's Color & Icon, as on the Mac (the space menu's Color & Icon): its
// square in its colour with its symbol or first letter, wherever a space is
// listed, and the sheet that picks both.

import SwiftUI
import WorkboardKit

/// A space's square: its colour with its symbol (the Mac's, drawn as the
/// closest SF Symbol) or its first letter in white. No space: a grey tray.
struct SpaceBadge: View {
    let color: [Int]?
    let glyph: String?
    var size: CGFloat = 22

    init(_ space: SpaceView?, size: CGFloat = 22) {
        color = space?.color
        glyph = space?.glyph
        self.size = size
    }

    init(color: [Int], glyph: String, size: CGFloat) {
        self.color = color
        self.glyph = glyph
        self.size = size
    }

    /// The Mac's symbols (SPACE_ICONS) as SF Symbols; one this app doesn't
    /// know is drawn as it is.
    static let symbols: [String: String] = [
        "\u{2605}": "star.fill", "\u{25C6}": "diamond.fill", "\u{25CF}": "circle.fill", "\u{25B2}": "triangle.fill",
        "\u{2665}": "heart.fill", "\u{2691}": "flag.fill", "\u{2714}": "checkmark", "\u{2600}": "sun.max.fill",
        "\u{2699}": "gearshape.fill", "\u{263A}": "face.smiling", "\u{25A0}": "square.fill",
    ]

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: size * 0.26, style: .continuous)
        shape
            .fill(color.map { Color(rgb: $0) } ?? Color(.systemGray3))
            .frame(width: size, height: size)
            .overlay {
                if let glyph, let symbol = Self.symbols[glyph] {
                    Image(systemName: symbol).font(.system(size: size * 0.48, weight: .bold))
                } else if let glyph {
                    Text(verbatim: glyph).font(.system(size: size * 0.58, weight: .semibold))
                        .minimumScaleFactor(0.5)
                } else {
                    Image(systemName: "tray.fill").font(.system(size: size * 0.46, weight: .semibold))
                }
            }
            .foregroundStyle(.white)
            .accessibilityHidden(true)
    }
}

/// Color & Icon for a space: the palette's colours (not grey) and the
/// Mac's symbols, the letter first. A tap takes effect at once, as on the
/// Mac.
struct SpaceLookSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let spaceId: UInt64

    var body: some View {
        let s = client.view.spaces.first { $0.id == spaceId }
        NavigationStack {
            List {
                if let s {
                    Section("Space color") {
                        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 7), spacing: 14) {
                            ForEach(Array(Edits.spaceColors.enumerated()), id: \.offset) { i, c in colorCell(i, c, s) }
                        }
                        .padding(.vertical, 8)
                    }
                    Section("Icon") {
                        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 6), spacing: 14) {
                            ForEach(Array(Edits.spaceIcons.enumerated()), id: \.offset) { i, ic in iconCell(i, ic, s) }
                        }
                        .padding(.vertical, 8)
                    }
                }
            }
            .navigationTitle("Color & Icon")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }.accessibilityIdentifier("spaceLookDone")
                }
            }
        }
        .presentationDetents([.medium, .large])
    }

    func colorCell(_ i: Int, _ c: [Int], _ s: SpaceView) -> some View {
        let chosen = s.color == c
        return Button {
            client.edit { d, _ in Edits.setSpaceColor(&d, space: s.id, to: c) }
        } label: {
            Circle()
                .fill(Color(rgb: c))
                .frame(width: 32, height: 32)
                .overlay { if chosen { Image(systemName: "checkmark").font(.system(size: 13, weight: .bold)).foregroundStyle(.white) } }
                .padding(3)
                .overlay { if chosen { Circle().strokeBorder(Color(rgb: c), lineWidth: 2) } }
        }
        .buttonStyle(.plain)
        .disabled(!client.canEdit)
        .accessibilityLabel(Text(verbatim: "Space color \(ColorMenu.names[i + 1])"))
        .accessibilityAddTraits(chosen ? .isSelected : [])
        .accessibilityIdentifier("spaceColor-\(i)")
    }

    func iconCell(_ i: Int, _ ic: String, _ s: SpaceView) -> some View {
        let chosen = s.icon == ic
        return Button {
            client.edit { d, _ in Edits.setSpaceIcon(&d, space: s.id, to: ic) }
        } label: {
            SpaceBadge(color: s.color, glyph: Edits.spaceGlyph(name: s.name, icon: ic), size: 36)
                .padding(3)
                .overlay {
                    if chosen { RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Color.primary, lineWidth: 2) }
                }
        }
        .buttonStyle(.plain)
        .disabled(!client.canEdit)
        // accessibility names aren't translated (as on the Mac)
        .accessibilityLabel(Text(verbatim: ic.isEmpty ? "Space icon letter" : "Space icon \(ic)"))
        .accessibilityAddTraits(chosen ? .isSelected : [])
        .accessibilityIdentifier("spaceIcon-\(i)")
    }
}

extension View {
    /// Shows Color & Icon for the space in `id` while it isn't nil.
    func spaceLookSheet(_ id: Binding<UInt64?>) -> some View {
        sheet(isPresented: Binding(get: { id.wrappedValue != nil }, set: { if !$0 { id.wrappedValue = nil } })) {
            if let s = id.wrappedValue { SpaceLookSheet(spaceId: s) }
        }
    }
}
