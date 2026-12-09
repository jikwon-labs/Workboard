import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Chat formatting and link previews, as the Mac app reads them
/// (src/app/chatfmt.rs, src/linkpreview.rs).
final class ChatFormatTests: XCTestCase {
    func testBlocksQuotesListsAndCode() {
        let b = ChatFormat.blocks("look:\nsecond\n```\nfn main() {}\n  x\n```\n> quoted *bit*\n- one\n* two\n```let y = 1```")
        XCTAssertEqual(b, [.text("look:\nsecond"), .code("fn main() {}\n  x"), .quote("quoted *bit*"), .bullet("one"), .bullet("two"), .code("let y = 1")])
    }

    /// Headings, tables, dividers, checklists and indented lists, as the Mac
    /// reads them (chatfmt.rs a_message_is_cut_into_its_parts).
    func testHeadingsTablesDividersAndChecklists() {
        let src = "# Plan\n#### Small\n#hashtag\n| Problem | **Why** |\n|---|:---:|\n| Slow | Excel |\n| Odd | x\n---\n- [ ] todo\n  - [x] done\n- top\n  - inner\n\t- tabbed"
        XCTAssertEqual(ChatFormat.blocks(src), [
            .heading(1, "Plan"), .heading(3, "Small"), .text("#hashtag"),
            .table([["Problem", "**Why**"], ["Slow", "Excel"], ["Odd", "x"]]),
            .rule,
            .check("todo", done: false), .check("done", done: true, depth: 1),
            .bullet("top"), .bullet("inner", depth: 1), .bullet("tabbed", depth: 1),
        ])
        // without the "| --- |" row it is text as typed; in a ``` block nothing counts
        XCTAssertEqual(ChatFormat.blocks("| a | b |\n| c | d |"), [.text("| a | b |\n| c | d |")])
        XCTAssertEqual(ChatFormat.blocks("```\n# no\n| A |\n| - |\n---\n```"), [.code("# no\n| A |\n| - |\n---")])
        XCTAssertEqual(ChatFormat.plain("# Plan\n| A | B |\n| - | - |\n| 1 | **2** |\n---\n- [ ] c\n- [x] d"),
                       "Plan\nA \u{00B7} B\n1 \u{00B7} 2\n\n\u{2610} c\n\u{2611} d")
        XCTAssertEqual(ChatFormat.firstURL("| A |\n| - |\n| see https://t.example/x |"), "https://t.example/x", "in a cell")
    }

    func testColumnsShareTheRoomLikeTheMac() {
        XCTAssertEqual(ChatFormat.fitColumns([50, 80], 200, least: 40), [50, 80], "they fit")
        // the narrow one keeps its width, the wide ones share the rest
        XCTAssertEqual(ChatFormat.fitColumns([50, 300, 400], 350, least: 40), [50, 150, 150])
        XCTAssertEqual(ChatFormat.fitColumns([300, 300], 60, least: 40), [40, 40], "never under the least")
    }

    func testInlineMarksAndLinks() {
        let a = ChatFormat.inline("**Ship** it *now* ~~not~~ `cargo` https://example.com/x.")
        XCTAssertEqual(String(a.characters), "Ship it now not cargo https://example.com/x.")
        XCTAssertTrue(a.runs.contains { $0.inlinePresentationIntent?.contains(.stronglyEmphasized) == true && String(a[$0.range].characters) == "Ship" })
        XCTAssertTrue(a.runs.contains { $0.inlinePresentationIntent?.contains(.code) == true })
        XCTAssertEqual(a.runs.compactMap(\.link).first?.absoluteString, "https://example.com/x")
        XCTAssertEqual(String(ChatFormat.inline("2 * 3 * 4").characters), "2 * 3 * 4", "marks with spaces inside stay")
        XCTAssertEqual(String(ChatFormat.inline("fine ¯\\_(ツ)_/¯ and snake_case_name").characters), "fine ¯\\_(ツ)_/¯ and snake_case_name",
                       "no \\ escapes or _italic_, as on the Mac")
        XCTAssertEqual(String(ChatFormat.inline("`a_b\\c` x").characters), "a_b\\c x")
        XCTAssertEqual(ChatFormat.inline("see https://ex.example/a_b").runs.compactMap(\.link).first?.absoluteString, "https://ex.example/a_b")
        XCTAssertEqual(ChatFormat.firstURL("see `https://no.example` and [doc](https://d.example/a)"), "https://d.example/a")
        XCTAssertEqual(ChatFormat.firstURL("```\nhttps://code.example\n```\nplain"), nil)
    }

    func testWrapAndUnwrapLikeTheMac() {
        var (t, a, b) = ChatFormat.wrap("make this bold", 10, 14, mark: "**")
        XCTAssertEqual(t, "make this **bold**"); XCTAssertEqual([a, b], [12, 16])
        (t, a, b) = ChatFormat.wrap(t, a, b, mark: "*")
        XCTAssertEqual(t, "make this ***bold***", "italic goes inside the bold")
        (t, a, b) = ChatFormat.wrap(t, a, b, mark: "*")
        XCTAssertEqual(t, "make this **bold**")
        (t, a, b) = ChatFormat.wrap(t, a, b, mark: "**")
        XCTAssertEqual(t, "make this bold"); XCTAssertEqual([a, b], [10, 14])
        XCTAssertEqual(ChatFormat.wrap("한글 ", 3, 3, mark: "*").0, "한글 **")
        XCTAssertEqual(ChatFormat.wrap("a\nb", 0, 3, mark: "`").0, "```\na\nb\n```")
    }

    func testPreviewFromAPage() {
        let html = """
        <html><head><title>Plain title</title>
        <meta property="og:title" content="Launch &amp; ship">
        <meta name='description' content='The plan
           for Friday'>
        <META PROPERTY="og:site_name" CONTENT="Example Co"/>
        </head><body><meta property="og:title" content="not this"></body>
        """
        XCTAssertEqual(LinkPreviews.fromHTML(url: "https://www.example.com/a", html: html),
                       ["url": "https://www.example.com/a", "title": "Launch & ship", "description": "The plan for Friday", "site": "Example Co"])
        let p = LinkPreviews.fromHTML(url: "https://www.rust-lang.org/learn", html: "<title> Learn &#8212; Rust </title>")
        XCTAssertEqual(p?["title"], "Learn \u{2014} Rust")
        XCTAssertEqual(p?["site"], "rust-lang.org")
        XCTAssertNil(LinkPreviews.fromHTML(url: "https://x.example", html: "<body>nothing</body>"))
    }

    func testPreviewReadsOnlyTheStartOfAPageAndSkipsFiles() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [DripProtocol.self]
        let session = URLSession(configuration: config)
        let head = "<html><head><title>Big page</title></head><body>"

        // a page far bigger than 512 KB: the start is read, the rest is not downloaded
        DripProtocol.serve("/big", type: "text/html; charset=utf-8", first: head, chunks: 400) // 400 x 64 KB
        let big = await LinkPreviews.fetch("http://drip.test/big", session: session)
        XCTAssertEqual(big?["title"], "Big page")
        XCTAssertLessThan(DripProtocol.sent("/big"), 40, "stopped near 512 KB instead of taking 25 MB")

        // a video isn't read at all
        DripProtocol.serve("/movie", type: "video/mp4", first: head, chunks: 400)
        let movie = await LinkPreviews.fetch("http://drip.test/movie", session: session)
        XCTAssertNil(movie)
        XCTAssertLessThan(DripProtocol.sent("/movie"), 5)

        // a page that never finishes: the deadline ends it, keeping its <head>
        DripProtocol.serve("/slow", type: "text/html", first: head, chunks: 1000, gap: 0.2)
        let start = Date()
        let slow = await LinkPreviews.fetch("http://drip.test/slow", session: session, deadline: 0.6)
        XCTAssertEqual(slow?["title"], "Big page")
        XCTAssertLessThan(Date().timeIntervalSince(start), 3)
        XCTAssertTrue(LinkPreviews.isPage("application/xhtml+xml"))
        XCTAssertFalse(LinkPreviews.isPage("application/zip"))
    }

    func testPreviewIsKeptRemovedAndDroppedWhenTheAddressChanges() {
        var d = SampleWorkspace.make()
        Edits.sendMessage(&d, channel: 301, text: "plan at https://example.com/plan", me: 1, id: 900, ts: 10)
        let p: JSON = ["url": "https://example.com/plan", "title": "Plan", "description": "", "site": "example.com"]
        XCTAssertTrue(Edits.setPreview(&d, channel: 301, message: 900, preview: p, me: 1))
        func msg() -> MessageView { WorkspaceView(d).channels.first { $0.id == 301 }!.messages.first { $0.id == 900 }! }
        XCTAssertEqual(msg().preview?.title, "Plan")
        // another address: the old preview goes
        Edits.editMessage(&d, channel: 301, message: 900, text: "plan at https://example.com/other", me: 1, ts: 11)
        XCTAssertNil(msg().preview)
        // a stale fetch for the old address doesn't come back
        Edits.setPreview(&d, channel: 301, message: 900, preview: p, me: 1)
        XCTAssertNil(msg().preview)
        var q = p; q["url"] = "https://example.com/other"
        Edits.setPreview(&d, channel: 301, message: 900, preview: q, me: 1)
        XCTAssertNotNil(msg().preview)
        Edits.removePreview(&d, channel: 301, message: 900, me: 2)
        XCTAssertNotNil(msg().preview, "only its writer")
        Edits.removePreview(&d, channel: 301, message: 900, me: 1)
        XCTAssertNil(msg().preview)
    }
}

/// A pretend web server for link previews: a response with a Content-Type,
/// then 64 KB chunks one after another, counting how many went out before
/// the reader hung up.
final class DripProtocol: URLProtocol, @unchecked Sendable {
    struct Page { var type: String; var first: String; var chunks: Int; var gap: TimeInterval }
    nonisolated(unsafe) static var pages: [String: Page] = [:]
    nonisolated(unsafe) static var counts: [String: Int] = [:]
    static let lock = NSLock()
    private let stopped = NSLock()
    private var isStopped = false

    static func serve(_ path: String, type: String, first: String, chunks: Int, gap: TimeInterval = 0.002) {
        lock.withLock { pages[path] = Page(type: type, first: first, chunks: chunks, gap: gap); counts[path] = 0 }
    }
    static func sent(_ path: String) -> Int { lock.withLock { counts[path] ?? 0 } }

    override class func canInit(with request: URLRequest) -> Bool { request.url?.host == "drip.test" }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let path = request.url?.path ?? ""
        guard let page = Self.lock.withLock({ Self.pages[path] }), let url = request.url else { return }
        let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: ["Content-Type": page.type])!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(page.first.utf8))
        let chunk = Data(repeating: UInt8(ascii: "x"), count: 64 * 1024)
        DispatchQueue.global().async { [self] in
            for _ in 0..<page.chunks {
                Thread.sleep(forTimeInterval: page.gap)
                if stopped.withLock({ isStopped }) { return }
                Self.lock.withLock { Self.counts[path, default: 0] += 1 }
                client?.urlProtocol(self, didLoad: chunk)
            }
            client?.urlProtocolDidFinishLoading(self)
        }
    }

    override func stopLoading() { stopped.withLock { isStopped = true } }
}
