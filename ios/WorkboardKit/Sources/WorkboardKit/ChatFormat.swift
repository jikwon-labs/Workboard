// Formatting in chat messages, as the Mac app reads it (src/app/chatfmt.rs):
// the Markdown the Docs use inside a line (**bold**, *italic*, ~~strike~~,
// `code`, [text](url), bare web addresses), ``` code blocks, "> " quotes,
// "- " lists (indented too), "- [ ] " checklists, "# " headings, "---"
// dividers and "| a | b |" tables. And link previews (src/linkpreview.rs): the title,
// description and site of the page a message's first web address points
// to, fetched once by the writer's app and kept on the message.

import Foundation

public enum ChatBlock: Equatable, Sendable {
    /// lines of text with inline marks
    case text(String)
    /// the lines of a ``` block, as typed
    case code(String)
    /// a "> " line's text (inline marks)
    case quote(String)
    /// a "- " line's text (inline marks); `depth` steps for an indented one
    case bullet(String, depth: Int = 0)
    /// a "# " line: its level (1 to 3, "#### " and smaller count as 3) and text
    case heading(Int, String)
    /// a "- [ ] " or "- [x] " line's text, whether it is ticked, how far in
    case check(String, done: Bool, depth: Int = 0)
    /// a table's rows, the header first (the "| --- |" row under it left
    /// out), and their cells (inline marks)
    case table([[String]])
    /// a "---" line
    case rule
}

/// One value kept in an NSCache.
private final class Kept<T>: NSObject {
    let value: T
    init(_ value: T) { self.value = value }
}

public enum ChatFormat {
    // Every message row reads its text again on every redraw of the list;
    // reading Markdown is slow, so the results are kept (a few thousand,
    // NSCache lets go of them when memory runs low).
    nonisolated(unsafe) private static let blockCache: NSCache<NSString, Kept<[ChatBlock]>> = {
        let c = NSCache<NSString, Kept<[ChatBlock]>>()
        c.countLimit = 3000
        return c
    }()
    nonisolated(unsafe) private static let inlineCache: NSCache<NSString, Kept<AttributedString>> = {
        let c = NSCache<NSString, Kept<AttributedString>>()
        c.countLimit = 3000
        return c
    }()

    /// The blocks a message is shown as, in order; neighbouring text lines
    /// stay together.
    public static func blocks(_ src: String) -> [ChatBlock] {
        let key = src as NSString
        if let k = blockCache.object(forKey: key) { return k.value }
        let out = readBlocks(src)
        blockCache.setObject(Kept(out), forKey: key)
        return out
    }

    static func readBlocks(_ src: String) -> [ChatBlock] {
        var out: [ChatBlock] = []
        var code: [String]?
        func addText(_ line: String) {
            if case .text(let t)? = out.last {
                out[out.count - 1] = .text(t + "\n" + line)
            } else {
                out.append(.text(line))
            }
        }
        let lines = src.components(separatedBy: "\n")
        var i = 0
        while i < lines.count {
            let line = lines[i]
            i += 1
            let trimmed = line.drop(while: { $0 == " " || $0 == "\t" })
            if trimmed.hasPrefix("```") {
                let after = trimmed.dropFirst(3)
                if code == nil, after.hasSuffix("```"), after.count > 3 {
                    out.append(.code(String(after.dropLast(3))))
                    continue
                }
                if let lines = code {
                    out.append(.code(lines.joined(separator: "\n")))
                    code = nil
                } else {
                    code = []
                }
                continue
            }
            if code != nil {
                code!.append(line)
                continue
            }
            let rows = tableLength(lines, i - 1)
            if rows > 0 {
                let table = lines[(i - 1)..<(i - 1 + rows)].enumerated()
                    .filter { $0.offset != 1 }
                    .map { cells($0.element) ?? [] }
                out.append(.table(table))
                i += rows - 1
            } else if isRule(line) {
                out.append(.rule)
            } else if let (level, t) = heading(line) {
                out.append(.heading(level, t))
            } else if line.hasPrefix("> ") {
                out.append(.quote(String(line.dropFirst(2))))
            } else if line == ">" {
                out.append(.quote(""))
            } else if let c = checkItem(line) {
                out.append(.check(c.text, done: c.done, depth: c.depth))
            } else {
                let (depth, bare) = indent(line)
                if bare.hasPrefix("- ") || bare.hasPrefix("* ") {
                    out.append(.bullet(String(bare.dropFirst(2)), depth: depth))
                } else {
                    addText(line)
                }
            }
        }
        // a block never closed shows what it has
        if let lines = code { out.append(.code(lines.joined(separator: "\n"))) }
        return out
    }

    /// How far in a list line is (two spaces or a Tab a step) and the line
    /// without that.
    static func indent(_ line: String) -> (Int, Substring) {
        let bare = line.drop(while: { $0 == " " || $0 == "\t" })
        let steps = line[..<bare.startIndex].reduce(0) { $0 + ($1 == "\t" ? 2 : 1) }
        return (steps / 2, bare)
    }

    /// A "- [ ] " (or "- [x] ") line: its text, whether it is ticked and how far in.
    static func checkItem(_ line: String) -> (text: String, done: Bool, depth: Int)? {
        let (depth, bare) = indent(line)
        for (mark, done) in [("- [ ] ", false), ("- [x] ", true), ("- [X] ", true)] where bare.hasPrefix(mark) {
            return (String(bare.dropFirst(mark.count)), done, depth)
        }
        return nil
    }

    /// A "# " line's level (1 to 3) and text.
    static func heading(_ line: String) -> (Int, String)? {
        let n = line.prefix(while: { $0 == "#" }).count
        let rest = line.dropFirst(n)
        guard (1...6).contains(n), rest.first == " " else { return nil }
        let t = rest.trimmingCharacters(in: .whitespaces)
        return t.isEmpty ? nil : (min(n, 3), t)
    }

    /// A divider: "---", "***" or "___" (three or more, spaces allowed).
    static func isRule(_ line: String) -> Bool {
        let marks = line.filter { $0 != " " && $0 != "\t" }
        guard let c = marks.first, "-*_".contains(c), marks.count >= 3 else { return false }
        return marks.allSatisfy { $0 == c }
    }

    /// The cells of a "| a | b |" line (the last "|" may be left out).
    static func cells(_ line: String) -> [String]? {
        let t = line.trimmingCharacters(in: .whitespaces)
        guard t.hasPrefix("|") else { return nil }
        var inner = t.dropFirst()
        if inner.hasSuffix("|") { inner = inner.dropLast() }
        return inner.split(separator: "|", omittingEmptySubsequences: false)
            .map { $0.trimmingCharacters(in: .whitespaces) }
    }

    /// How many lines from `lines[i]` on make a table: a header row, the
    /// "| --- |" row under it and the "|" rows after them. 0 when none
    /// starts there (lines that only start with "|" are text).
    static func tableLength(_ lines: [String], _ i: Int) -> Int {
        guard i + 1 < lines.count, cells(lines[i]) != nil,
              let under = cells(lines[i + 1]),
              under.allSatisfy({ c in c.contains("-") && c.allSatisfy { $0 == "-" || $0 == ":" } })
        else { return 0 }
        var n = 2
        while i + n < lines.count, cells(lines[i + n]) != nil { n += 1 }
        return n
    }

    /// A message's text without its marks (banners, a workflow's {text},
    /// the Posts list): a table's cells in a row with " · " between them, a
    /// checklist item after a box, as the Mac reads it (chatfmt::plain).
    public static func plain(_ src: String) -> String {
        func words(_ s: String) -> String { String(inline(s).characters) }
        return blocks(src).map { b -> String in
            switch b {
            case .text(let s), .quote(let s), .bullet(let s, _), .heading(_, let s): return words(s)
            case .code(let s): return s
            case .check(let s, let done, _): return (done ? "\u{2611} " : "\u{2610} ") + words(s)
            case .table(let rows): return rows.map { $0.map(words).joined(separator: " \u{00B7} ") }.joined(separator: "\n")
            case .rule: return ""
            }
        }.joined(separator: "\n")
    }

    /// Column widths for a table whose columns would like `natural` widths
    /// in `avail`: all of them when they fit, else the narrow columns keep
    /// theirs and the rest share what is left evenly, never under `least`
    /// (docs::fit_columns).
    public static func fitColumns(_ natural: [Double], _ avail: Double, least: Double) -> [Double] {
        if natural.reduce(0, +) <= avail { return natural }
        var out = natural
        var left = avail
        let order = natural.indices.sorted { natural[$0] < natural[$1] }
        for (k, i) in order.enumerated() {
            let share = left / Double(natural.count - k)
            out[i] = min(natural[i], max(share, least))
            left -= out[i]
        }
        return out
    }

    /// One line's inline marks as an AttributedString: Apple's Markdown
    /// reading, with bare web addresses made links first.
    public static func inline(_ s: String) -> AttributedString {
        let key = s as NSString
        if let k = inlineCache.object(forKey: key) { return k.value }
        let out = readInline(s)
        inlineCache.setObject(Kept(out), forKey: key)
        return out
    }

    static func readInline(_ s: String) -> AttributedString {
        let linked = autolinked(s)
        let opts = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
        return (try? AttributedString(markdown: linked, options: opts)) ?? AttributedString(s)
    }

    /// Bare http(s) addresses at the start of a word wrapped in <...>
    /// (Markdown's autolinks), outside `code`; \ and _ escaped, since the
    /// Mac shows them as typed (no escapes, italic only with *).
    static func autolinked(_ s: String) -> String {
        var out = ""
        var i = s.startIndex
        var inCode = false
        while i < s.endIndex {
            let c = s[i]
            if c == "`" { inCode.toggle() }
            let wordStart = i == s.startIndex || s[s.index(before: i)].isWhitespace
            let rest = s[i...]
            if !inCode, wordStart, rest.hasPrefix("http://") || rest.hasPrefix("https://") {
                let end = rest.firstIndex(where: \.isWhitespace) ?? s.endIndex
                var url = String(s[i..<end])
                var tail = ""
                while let last = url.last, ".,);:!?".contains(last) {
                    tail = String(last) + tail
                    url.removeLast()
                }
                out += "<\(url)>" + tail
                i = end
                continue
            }
            // the Mac reads no \ escapes and no _italic_: shown as typed
            if !inCode && (c == "\\" || c == "_") {
                out.append("\\")
            }
            out.append(c)
            i = s.index(after: i)
        }
        return out
    }

    /// The first web address of a message, not counting code (for its preview).
    public static func firstURL(_ src: String) -> String? {
        for b in blocks(src) {
            let lines: [String]
            switch b {
            case .text(let t), .quote(let t), .bullet(let t, _), .heading(_, let t), .check(let t, _, _): lines = [t]
            case .table(let rows): lines = rows.flatMap { $0 }
            case .code, .rule: continue
            }
            for line in lines {
                for run in inline(line).runs {
                    if let url = run.link, let s = Optional(url.absoluteString), s.hasPrefix("http://") || s.hasPrefix("https://") {
                        return s
                    }
                }
            }
        }
        return nil
    }

    /// `mark` around the selected characters `a..<b` of `text` (two marks
    /// with the cursor between them when nothing is selected; a ``` block
    /// for "`" over several lines), or the marks taken off when they are
    /// already there. Returns the new text and selection (chatfmt::wrap).
    public static func wrap(_ text: String, _ a: Int, _ b: Int, mark: String) -> (String, Int, Int) {
        var chars = Array(text)
        let (a, b) = (min(a, b, chars.count), min(max(a, b), chars.count))
        let multi = mark == "`" && chars[a..<b].contains("\n")
        let open = Array(multi ? "```\n" : mark), close = Array(multi ? "\n```" : mark)
        func run(_ s: ArraySlice<Character>, back: Bool) -> Int {
            back ? s.reversed().prefix(while: { $0 == "*" }).count : s.prefix(while: { $0 == "*" }).count
        }
        let present: Bool
        if a == b {
            present = false
        } else if mark == "*" {
            present = run(chars[..<a], back: true) % 2 == 1 && run(chars[b...], back: false) % 2 == 1
        } else if mark == "**" {
            present = run(chars[..<a], back: true) >= 2 && run(chars[b...], back: false) >= 2
        } else {
            present = a >= open.count && Array(chars[(a - open.count)..<a]) == open
                && b + close.count <= chars.count && Array(chars[b..<(b + close.count)]) == close
        }
        if present {
            chars.removeSubrange(b..<(b + close.count))
            chars.removeSubrange((a - open.count)..<a)
            return (String(chars), a - open.count, b - open.count)
        }
        chars.insert(contentsOf: close, at: b)
        chars.insert(contentsOf: open, at: a)
        return (String(chars), a + open.count, b + open.count)
    }
}

// MARK: link previews

public enum LinkPreviews {
    static let maxBytes = 512 * 1024

    /// The preview of `url` (Message::preview: {url, title, description,
    /// site}), or nil when the page can't be read or says nothing.
    ///
    /// Only the first 512 KB is ever read, a file that isn't a web page
    /// (a video, a zip) isn't read at all, and the whole fetch gives up after
    /// `deadline` seconds (curl's --max-time on the Mac), keeping what came
    /// by then: a link to something huge or slow can't fill the memory.
    public static func fetch(_ url: String, session: URLSession = .shared, deadline: TimeInterval = 6) async -> JSON? {
        guard url.hasPrefix("http://") || url.hasPrefix("https://"), let u = URL(string: url) else { return nil }
        var req = URLRequest(url: u, timeoutInterval: deadline)
        req.setValue("Mozilla/5.0 (compatible; Workboard link preview)", forHTTPHeaderField: "User-Agent")
        req.setValue("text/html,application/xhtml+xml", forHTTPHeaderField: "Accept")
        let reading = Task { await head(req, session: session) }
        let timer = Task {
            try? await Task.sleep(nanoseconds: UInt64(deadline * 1_000_000_000))
            reading.cancel()
        }
        let data = await reading.value
        timer.cancel()
        guard let data, !data.isEmpty else { return nil }
        return fromHTML(url: url, html: String(decoding: data, as: UTF8.self))
    }

    /// At most the first `maxBytes` of a web page, read as it arrives; nil for
    /// anything else. Cancelling stops the download and keeps what came.
    static func head(_ req: URLRequest, session: URLSession) async -> Data? {
        guard let (bytes, response) = try? await session.bytes(for: req) else { return nil }
        defer { bytes.task.cancel() }
        if let type = (response as? HTTPURLResponse)?.value(forHTTPHeaderField: "Content-Type") ?? response.mimeType,
           !isPage(type) { return nil }
        var data = Data()
        data.reserveCapacity(min(maxBytes, Int(clamping: max(response.expectedContentLength, 0))))
        do {
            for try await b in bytes {
                data.append(b)
                if data.count >= maxBytes || Task.isCancelled { break }
            }
        } catch {
            // cut off (the deadline, a dropped connection): what came is enough for a <head>
        }
        return data
    }

    /// Whether a Content-Type is a web page worth reading for its <head>.
    static func isPage(_ contentType: String) -> Bool {
        let t = contentType.lowercased()
        return t.contains("html") || t.hasPrefix("application/xml") || t.hasPrefix("text/xml")
    }

    /// A page's preview from its <meta> tags (Open Graph, Twitter, description)
    /// or its <title> (linkpreview::from_html).
    public static func fromHTML(url: String, html: String) -> JSON? {
        let head: Substring = html.range(of: "</head", options: .caseInsensitive).map { html[..<$0.lowerBound] } ?? html[...]
        let metas = metaTags(head)
        func meta(_ keys: [String]) -> String? {
            for k in keys {
                if let c = metas.first(where: { $0.0.caseInsensitiveCompare(k) == .orderedSame })?.1,
                   !c.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return c }
            }
            return nil
        }
        let title = clean(meta(["og:title", "twitter:title"]) ?? titleTag(head) ?? "", 200)
        let desc = clean(meta(["og:description", "twitter:description", "description"]) ?? "", 300)
        if title.isEmpty && desc.isEmpty { return nil }
        let site = clean(meta(["og:site_name"]) ?? host(url), 80)
        return .object(["url": .string(url), "title": .string(title), "description": .string(desc), "site": .string(site)])
    }

    public static func host(_ url: String) -> String {
        let rest = url.range(of: "://").map { url[$0.upperBound...] } ?? url[...]
        var h = rest.split(whereSeparator: { "/?#".contains($0) }).first.map(String.init) ?? ""
        if let at = h.lastIndex(of: "@") { h = String(h[h.index(after: at)...]) }
        return h.hasPrefix("www.") ? String(h.dropFirst(4)) : h
    }

    static func metaTags(_ head: Substring) -> [(String, String)] {
        var out: [(String, String)] = []
        var from = head.startIndex
        while let r = head.range(of: "<meta", options: .caseInsensitive, range: from..<head.endIndex) {
            let end = head[r.upperBound...].firstIndex(of: ">") ?? head.endIndex
            let tag = head[r.lowerBound..<end]
            if let n = attr(tag, "property") ?? attr(tag, "name"), let c = attr(tag, "content") { out.append((n, c)) }
            from = end
        }
        return out
    }

    static func attr(_ tag: Substring, _ name: String) -> String? {
        var from = tag.startIndex
        while let r = tag.range(of: name, options: .caseInsensitive, range: from..<tag.endIndex) {
            from = r.upperBound
            guard r.lowerBound == tag.startIndex || tag[tag.index(before: r.lowerBound)].isWhitespace else { continue }
            var i = r.upperBound
            while i < tag.endIndex, tag[i].isWhitespace { i = tag.index(after: i) }
            guard i < tag.endIndex, tag[i] == "=" else { continue }
            i = tag.index(after: i)
            while i < tag.endIndex, tag[i].isWhitespace { i = tag.index(after: i) }
            guard i < tag.endIndex else { return "" }
            let q = tag[i]
            if q == "\"" || q == "'" {
                let s = tag.index(after: i)
                let e = tag[s...].firstIndex(of: q) ?? tag.endIndex
                return decode(String(tag[s..<e]))
            }
            let e = tag[i...].firstIndex(where: { $0.isWhitespace || $0 == "/" }) ?? tag.endIndex
            return decode(String(tag[i..<e]))
        }
        return nil
    }

    static func titleTag(_ head: Substring) -> String? {
        guard let r = head.range(of: "<title", options: .caseInsensitive),
              let open = head[r.upperBound...].firstIndex(of: ">"),
              let close = head.range(of: "</title", options: .caseInsensitive, range: open..<head.endIndex) else { return nil }
        return decode(String(head[head.index(after: open)..<close.lowerBound]))
    }

    static func decode(_ s: String) -> String {
        var out = ""
        var rest = Substring(s)
        while let amp = rest.firstIndex(of: "&") {
            out += rest[..<amp]
            let after = rest[amp...]
            if let semi = after.prefix(12).firstIndex(of: ";") {
                let name = String(after[after.index(after: amp)..<semi])
                var ch: Character?
                switch name {
                case "amp": ch = "&"
                case "lt": ch = "<"
                case "gt": ch = ">"
                case "quot": ch = "\""
                case "apos", "#39": ch = "'"
                case "nbsp": ch = " "
                default:
                    if name.hasPrefix("#x") || name.hasPrefix("#X") {
                        ch = UInt32(name.dropFirst(2), radix: 16).flatMap(Unicode.Scalar.init).map(Character.init)
                    } else if name.hasPrefix("#") {
                        ch = UInt32(name.dropFirst()).flatMap(Unicode.Scalar.init).map(Character.init)
                    }
                }
                if let ch {
                    out.append(ch)
                    rest = after[after.index(after: semi)...]
                    continue
                }
            }
            out.append("&")
            rest = after.dropFirst()
        }
        out += rest
        return out
    }

    static func clean(_ s: String, _ max: Int) -> String {
        let one = s.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        return one.count > max ? String(one.prefix(max)).trimmingCharacters(in: .whitespaces) + "..." : one
    }
}

extension Edits {
    /// A fetched preview onto my message, unless its first address changed meanwhile.
    @discardableResult
    public static func setPreview(_ data: inout JSON, channel: UInt64, message: UInt64, preview: JSON, me: UInt64) -> Bool {
        changeMessage(&data, channel: channel, message: message) { m in
            guard m["author"]?.uint == me, ChatFormat.firstURL(m["text"]?.string ?? "") == preview["url"]?.string else { return }
            m["preview"] = preview
        }
    }

    /// The writer takes the preview off their message.
    @discardableResult
    public static func removePreview(_ data: inout JSON, channel: UInt64, message: UInt64, me: UInt64) -> Bool {
        changeMessage(&data, channel: channel, message: message) { m in
            guard m["author"]?.uint == me else { return }
            m["preview"] = nil
        }
    }
}
