import XCTest
@testable import WorkboardKit

// The quick ways of working things out give exactly what the plain ways
// give: who a text mentions, the stamps of an edit, the Inbox kept between
// changes.

final class QuickPathTests: XCTestCase {
    /// Mentions.ids as it was before names were made ready once: the whole
    /// text before each "@" decoded, every name turned into bytes per text.
    static func plainIds(in text: String, members: [(id: UInt64, name: String)], picked: [UInt64] = []) -> [UInt64] {
        let t = Array(text.utf8)
        let people = members.map { (id: $0.id, name: Array($0.name.utf8)) }
        func alnum(_ b: UInt8) -> Bool { (b >= 0x30 && b <= 0x39) || (b >= 0x41 && b <= 0x5A) || (b >= 0x61 && b <= 0x7A) }
        var out: [UInt64] = []
        for i in t.indices where t[i] == UInt8(ascii: "@") {
            if i > 0 {
                let before = String(decoding: t[..<i], as: UTF8.self)
                guard before.unicodeScalars.last?.properties.isWhitespace == true else { continue }
            }
            let rest = t[(i + 1)...]
            func fits(_ name: [UInt8]) -> Bool {
                guard !name.isEmpty, rest.starts(with: name) else { return false }
                let next = rest.startIndex + name.count
                let runsOn = next < rest.endIndex && alnum(rest[next])
                return !(alnum(name[name.count - 1]) && runsOn)
            }
            guard let best = people.filter({ fits($0.name) }).map(\.name.count).max() else { continue }
            let named = people.filter { $0.name.count == best && fits($0.name) }.map(\.id)
            let chosen = named.filter { picked.contains($0) }
            for id in chosen.isEmpty ? named : chosen where !out.contains(id) { out.append(id) }
        }
        return out
    }

    func testMentionsAreTheSameAsThePlainWay() {
        let members: [(id: UInt64, name: String)] = [
            (1, "Alex"), (2, "Alex Kim"), (3, "지원"), (4, "Bo"), (5, "Bo"), (6, "🎉 party"), (7, ""), (8, "Ünal"), (9, "a"),
        ]
        let pieces = ["@Alex", "@Alex Kim", "@Alexander", "@지원님", "@Bo", "@🎉 party", "@Ünal!", "@a1", "@a.", "@", "@@Bo",
                      "x@Bo", "\u{3000}@Bo", "\u{00A0}@Alex", "\n@지원", "é@Bo", "한@Bo", "👍🏽@Bo", "👍🏽 @Bo", "\t@Alex Kim,", "plain", " ", "@Alex Kimchi"]
        var r = Rand(s: 7)
        let names = Mentions.names(members)
        for _ in 0..<3000 {
            let text = (0..<(1 + r.below(5))).map { _ in pieces[r.below(pieces.count)] }.joined(separator: r.below(3) == 0 ? "" : " ")
            let picked: [UInt64] = r.below(3) == 0 ? [5] : []
            let want = Self.plainIds(in: text, members: members, picked: picked)
            XCTAssertEqual(Mentions.ids(in: text, names: names, picked: picked), want, text)
            XCTAssertEqual(Mentions.ids(in: text, members: members, picked: picked), want, text)
        }
    }
}
