// Seeing each other on a page people look at together, on a team server, as
// on the Mac (src/app/live.rs): who else has a whiteboard, a doc page, a
// board of tasks or a dashboard open (their faces), their pointers with
// their names, a short line in a bubble by a pointer, and following someone
// (a tap on their face: their page opens, and moves to keep their pointer in
// view, until they leave or this person goes somewhere else).
//
//   app -> server  here {page?, at?, say?}           (page left out: I left it)
//   server -> app  here {member, page?, at?, say?}   (to the others who can see
//                                                     that page; page left out
//                                                     when they left or their
//                                                     app closed)
//
// Nothing is saved: the server only passes it on. The app says where it is
// when that changes (a moving pointer at most every HereAPI.every), again
// every HereAPI.again while the page stays open, and that it left. Someone
// not heard from for HereAPI.gone has gone.
//
// `at` is in the page's own units, the Mac's: board coordinates on a
// whiteboard; on a doc page, a board or a dashboard the points from the top
// left corner of the Mac's scrolled page. This phone lays those pages out
// in its own way, so HereMap carries a spot over (a doc's text column onto
// the Mac's, a board's columns onto the Mac's columns).
//
// HereRoom is the bookkeeping without a clock or a connection (tests drive
// it); HereLive runs it for a SyncClient (`client.here`) and the screens.

import CoreGraphics
import Foundation
import Observation

/// A page people can look at together (wb_net::HerePage): `id` is the
/// whiteboard's, the doc page's, the dashboard's, or the list's whose board
/// it is.
public struct HerePage: Hashable, Sendable {
    public let kind: String
    public let id: UInt64
    public init(kind: String, id: UInt64) {
        self.kind = kind
        self.id = id
    }

    // wb_net::HERE_*
    public static let whiteboardKind = "whiteboard"
    public static let docKind = "doc"
    public static let boardKind = "board"
    public static let dashboardKind = "dashboard"

    public static func whiteboard(_ id: UInt64) -> HerePage { HerePage(kind: whiteboardKind, id: id) }
    public static func doc(_ id: UInt64) -> HerePage { HerePage(kind: docKind, id: id) }
    /// A list's board (the Mac also has a space's, a folder's and Everything's).
    public static func board(_ id: UInt64) -> HerePage { HerePage(kind: boardKind, id: id) }
    public static func dashboard(_ id: UInt64) -> HerePage { HerePage(kind: dashboardKind, id: id) }

    public var json: JSON { ["kind": .string(kind), "id": .id(id)] }

    public init?(json: JSON?) {
        guard let kind = json?["kind"]?.string, let id = json?["id"]?.uint else { return nil }
        self.init(kind: kind, id: id)
    }

    /// The `here` message both ways (`member` only from the server).
    static func message(member: UInt64?, page: HerePage?, at: HerePoint?, say: String?) -> JSON {
        var o: [String: JSON] = ["type": "here"]
        if let member { o["member"] = .id(member) }
        if let page { o["page"] = page.json }
        if let at { o["at"] = at.json }
        if let say { o["say"] = .string(say) }
        return .object(o)
    }
}

/// A spot on a page, in its own units (`[f32; 2]` on the wire).
public struct HerePoint: Equatable, Sendable {
    public var x: Double
    public var y: Double
    public init(_ x: Double, _ y: Double) {
        self.x = x
        self.y = y
    }
    public init(_ p: CGPoint) { self.init(Double(p.x), Double(p.y)) }

    public var cg: CGPoint { CGPoint(x: x, y: y) }

    /// To a tenth of a unit (plenty for a pointer, and short on the wire).
    public var rounded: HerePoint { HerePoint((x * 10).rounded() / 10, (y * 10).rounded() / 10) }

    var json: JSON { .array([.double(x), .double(y)]) }

    init?(json: JSON?) {
        guard let a = json?.array, a.count == 2, let x = a[0].double, let y = a[1].double, x.isFinite, y.isFinite else { return nil }
        self.init(x, y)
    }
}

public enum HereAPI {
    /// The longest bubble, in characters (wb_net::SAY_MAX; Rust counts
    /// Unicode scalars, as `cut` does).
    public static let sayMax = 30
    /// A moving pointer goes at most this often (wb_net::HERE_EVERY_MS).
    public static let every: TimeInterval = 0.05
    /// The app says again that it's still on the page this often
    /// (wb_net::HERE_AGAIN_SECS), so someone who just came sees who's there.
    public static let again: TimeInterval = 3
    /// Someone not heard from for this long has gone (the Mac's HERE_GONE).
    public static let gone: TimeInterval = 10
    /// A bubble stays up this long after it's sent (the Mac's SAY_SHOWS).
    public static let sayShows: TimeInterval = 5
    /// After opening the page of someone I follow, how long my screen may
    /// still show the page before (the Mac waits a few frames).
    public static let opening: TimeInterval = 1.5

    /// `text` as a bubble says it: trimmed, then at most `sayMax`
    /// characters (wb_net::say_cut after trim, as the Mac and server do).
    public static func cut(_ text: String) -> String {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return String(String.UnicodeScalarView(t.unicodeScalars.prefix(sayMax)))
    }

    /// `text` kept to what a bubble's box takes while typing (`sayMax`
    /// characters, as the Mac's text box takes).
    public static func limit(_ text: String) -> String {
        text.unicodeScalars.count <= sayMax ? text : String(String.UnicodeScalarView(text.unicodeScalars.prefix(sayMax)))
    }
}

/// Someone else on a page.
public struct HerePeer: Equatable, Sendable {
    public let member: UInt64
    public var page: HerePage
    /// Their pointer, in page units, as they last said (nil: not over the page).
    public var at: HerePoint?
    public var say: String?
    public var heard: Date
}

/// What this app last told the server.
public struct HereTold: Equatable, Sendable {
    public var page: HerePage
    public var at: HerePoint?
    public var say: String?
    public init(page: HerePage, at: HerePoint? = nil, say: String? = nil) {
        self.page = page
        self.at = at
        self.say = say
    }
}

/// Following someone (a tap on their face).
public struct HereFollow: Equatable, Sendable {
    public let member: UInt64
    /// Their page this app last opened (or was on when following began).
    public var took: HerePage?
    /// When that page was opened: until HereAPI.opening after, the screen
    /// may still show the page before.
    public var openedAt: Date?
}

/// Why following someone ended by itself.
public enum HereFollowEnd: Equatable, Sendable {
    /// They left the page (or the connection went).
    case left
    /// They went to a page this phone doesn't open.
    case cantOpen
    /// This person went to another page (nothing to say about it).
    case wentElsewhere
}

/// My bubble.
public struct HereBubble: Equatable, Sendable {
    public var text: String
    /// Where it sits, in page units (with my finger while it touches the page).
    public var at: HerePoint
    /// When it was sent (it's no longer typed in then); it goes HereAPI.sayShows later.
    public var sent: Date?
}

/// Who is where, what was told and whom this app follows, without a clock
/// or a connection (the Mac's `Live`).
public struct HereRoom: Equatable, Sendable {
    public var peers: [HerePeer] = []
    public var told: HereTold?
    public var toldAt: Date?
    /// Say where I am at once (someone came to my page).
    public var again = false
    public var follow: HereFollow?

    public init() {}

    /// The server says `member` is on `page` (nil: left it), pointing at
    /// `at`, with `say` in a bubble.
    public mutating func heard(member: UInt64, page: HerePage?, at: HerePoint?, say: String?, me: UInt64?, now: Date) {
        guard member != me else { return }
        guard let page else {
            peers.removeAll { $0.member == member }
            return
        }
        let say = say.map(HereAPI.cut).flatMap { $0.isEmpty ? nil : $0 }
        let mine = told?.page == page
        if let i = peers.firstIndex(where: { $0.member == member }) {
            if peers[i].page != page {
                // came to my page from another: tell them I'm here
                again = again || mine
                peers[i].page = page
            }
            peers[i].at = at
            peers[i].say = say
            peers[i].heard = now
        } else {
            again = again || mine
            peers.append(HerePeer(member: member, page: page, at: at, say: say, heard: now))
        }
    }

    /// Forget who wasn't heard from for HereAPI.gone, or isn't connected
    /// any more (`online` from the server's presence; empty: not known).
    public mutating func forget(now: Date, online: Set<UInt64>) {
        peers.removeAll { now.timeIntervalSince($0.heard) >= HereAPI.gone || (!online.isEmpty && !online.contains($0.member)) }
    }

    /// The connection went: nobody hears me, and what I knew may be old.
    /// Once back, my page goes again at once.
    public mutating func lost() {
        peers = []
        told = nil
        toldAt = nil
    }

    /// The others on `page`, each once, in the order they came.
    public func here(on page: HerePage) -> [UInt64] {
        var out: [UInt64] = []
        for p in peers where p.page == page && !out.contains(p.member) { out.append(p.member) }
        return out
    }

    public func peer(_ member: UInt64) -> HerePeer? { peers.first { $0.member == member } }

    /// What to send for being at `want` (nil: on none of the pages) at
    /// `now`, and when to look again: a new page or bubble at once, a
    /// moving pointer at most every HereAPI.every, the same again every
    /// HereAPI.again, and that I left.
    public mutating func send(_ want: HereTold?, now: Date) -> (message: ClientMessage?, next: TimeInterval?) {
        guard let want else {
            guard told != nil else { return (nil, nil) }
            told = nil
            return (.here(page: nil), nil)
        }
        let since = toldAt.map { now.timeIntervalSince($0) } ?? .infinity
        let changed = told != want
        let newPage = told?.page != want.page
        let newSay = told == nil || told?.say != want.say
        let due = newPage || again || (changed && (since >= HereAPI.every || newSay)) || since >= HereAPI.again
        if due {
            told = want
            toldAt = now
            again = false
            return (.here(page: want.page, at: want.at, say: want.say), HereAPI.again)
        }
        return (nil, changed ? HereAPI.every - since : HereAPI.again - since)
    }

    /// Start following `member`, or stop when I already do. Their page is
    /// the one I'm on (I tapped their face there).
    public mutating func toggleFollow(_ member: UInt64) {
        if follow?.member == member {
            follow = nil
            return
        }
        follow = HereFollow(member: member, took: peer(member)?.page, openedAt: nil)
    }

    /// Whose pointer I follow on `page`, where it is: the page moves to
    /// keep it in view.
    public func followAt(_ page: HerePage) -> HerePoint? {
        guard let f = follow, let p = peers.first(where: { $0.member == f.member && $0.page == page }) else { return nil }
        return p.at
    }

    /// Following someone while this phone shows `myPage`: open the page
    /// they go to (`open` says false when this phone can't), and stop when
    /// they leave, or when I went to another page myself. Says who and why
    /// when it stopped.
    public mutating func followStep(myPage: HerePage?, now: Date, open: (HerePage) -> Bool) -> (member: UInt64, why: HereFollowEnd)? {
        guard var f = follow else { return nil }
        guard let page = peer(f.member)?.page else {
            follow = nil
            return (f.member, .left)
        }
        if f.took != page {
            if open(page) {
                f.took = page
                f.openedAt = now
                follow = f
                return nil
            }
            follow = nil
            return (f.member, .cantOpen)
        }
        if myPage == page {
            if f.openedAt != nil {
                f.openedAt = nil
                follow = f
            }
            return nil
        }
        if let t = f.openedAt, now.timeIntervalSince(t) < HereAPI.opening { return nil }
        follow = nil
        return (f.member, .wentElsewhere)
    }
}

/// Carries a spot on a page between this phone's layout and the page's own
/// units (the Mac's, see src/app/live.rs `live_mark` and the pages that call
/// it).
public enum HereMap {
    /// A whiteboard: board coordinates, the board's (0, 0) drawn at `pan`
    /// and `zoom` points to a unit (as the Mac's pan and zoom).
    public struct Canvas: Equatable, Sendable {
        public var pan: CGPoint
        public var zoom: CGFloat
        public init(pan: CGPoint, zoom: CGFloat = 1) {
            self.pan = pan
            self.zoom = zoom
        }
        public func toPage(_ p: CGPoint) -> HerePoint {
            HerePoint(Double((p.x - pan.x) / zoom), Double((p.y - pan.y) / zoom))
        }
        public func toPhone(_ p: HerePoint) -> CGPoint {
            CGPoint(x: pan.x + CGFloat(p.x) * zoom, y: pan.y + CGFloat(p.y) * zoom)
        }
    }

    /// A page that reads down one column (a doc page, a dashboard), in
    /// the points of its scrolled content. The Mac's column is wider, so a
    /// spot keeps where it is across the column (a tap at the right edge of
    /// the text shows at the right edge of the Mac's) and its height down
    /// the page (the text wraps differently, so lower down it's near, not
    /// on, the same words).
    public struct Column: Equatable, Sendable {
        /// where the column starts on this phone, and how wide it is
        public var left: CGFloat
        public var top: CGFloat
        public var width: CGFloat
        /// the same on the Mac (its margins, and a column as wide as on a
        /// Mac window of the usual size)
        public var macLeft: CGFloat
        public var macTop: CGFloat
        public var macWidth: CGFloat

        /// A doc page: the Mac's page has 60 points each side and 24 on top
        /// (src/app/docs.rs); its text is about 800 wide in a window of
        /// the usual size. This phone's reading view has 20 all round.
        public static func doc(width: CGFloat) -> Column {
            Column(left: 20, top: 20, width: max(width - 40, 1), macLeft: 60, macTop: 24, macWidth: 800)
        }

        /// A dashboard: the Mac's has 20 points each side and 14 on top
        /// (src/app/pages.rs), its cards about 1100 across; this phone's
        /// cards are a grouped list with 20 each side.
        public static func dashboard(width: CGFloat) -> Column {
            Column(left: 20, top: 0, width: max(width - 40, 1), macLeft: 20, macTop: 14, macWidth: 1100)
        }

        public func toPage(_ p: CGPoint) -> HerePoint {
            HerePoint(Double(macLeft + (p.x - left) * macWidth / width), Double(macTop + p.y - top))
        }
        public func toPhone(_ p: HerePoint) -> CGPoint {
            CGPoint(x: left + (CGFloat(p.x) - macLeft) * width / macWidth, y: top + CGFloat(p.y) - macTop)
        }
    }

    /// A board of tasks: a column per status side by side, in the points of
    /// the scrolled board. A spot in the third column here is in the third
    /// column on the Mac, as far across it and as far down.
    public struct Columns: Equatable, Sendable {
        /// this phone's board (ListViews.swift BoardView): 16 points in
        /// from the left, 8 from the top, columns 280 wide 12 apart
        public var left: CGFloat = 16
        public var top: CGFloat = 8
        public var column: CGFloat = 280
        public var gap: CGFloat = 12
        /// the Mac's (src/app/board.rs): from the left edge, 8 from the
        /// top, columns 252 wide 12 apart
        public var macLeft: CGFloat = 0
        public var macTop: CGFloat = 8
        public var macColumn: CGFloat = 252
        public var macGap: CGFloat = 12
        public init() {}

        public func toPage(_ p: CGPoint) -> HerePoint {
            let (i, f) = Self.split(p.x - left, column, gap)
            return HerePoint(Double(macLeft + CGFloat(i) * (macColumn + macGap) + f * macColumn), Double(macTop + p.y - top))
        }
        public func toPhone(_ p: HerePoint) -> CGPoint {
            let (i, f) = Self.split(CGFloat(p.x) - macLeft, macColumn, macGap)
            return CGPoint(x: left + CGFloat(i) * (column + gap) + f * column, y: top + CGFloat(p.y) - macTop)
        }

        /// Which column `x` is in, and how far across it (0...1; the gap
        /// after a column counts as its edge).
        static func split(_ x: CGFloat, _ column: CGFloat, _ gap: CGFloat) -> (Int, CGFloat) {
            let i = max(0, Int((x / (column + gap)).rounded(.down)))
            let f = (x - CGFloat(i) * (column + gap)) / column
            return (i, min(max(f, 0), 1))
        }
    }

    /// Following someone: how far to move the part of the page that shows
    /// (`visible`, in the same units as `tip`) to bring their pointer back
    /// to the middle once it's out of the middle half; nil while it's in.
    public static func reveal(_ tip: CGPoint, visible: CGRect) -> CGVector? {
        guard visible.width > 0, visible.height > 0 else { return nil }
        let inner = visible.insetBy(dx: visible.width * 0.25, dy: visible.height * 0.25)
        if inner.contains(tip) { return nil }
        return CGVector(dx: tip.x - visible.midX, dy: tip.y - visible.midY)
    }
}

/// Following someone ended by itself (for the screen to say so).
public struct HereEnded: Equatable, Sendable {
    public let member: UInt64
    public let why: HereFollowEnd
    public let at: Date
}

/// HereRoom run for a SyncClient (`client.here`): the screens say which
/// page shows and where the finger is, open and type a bubble, and follow
/// someone; this sends what's due, forgets who went, and opens the page of
/// someone followed (`opener`).
@MainActor
@Observable
public final class HereLive {
    @ObservationIgnored weak var client: SyncClient?
    @ObservationIgnored var room = HereRoom()
    /// The others on the pages, as the server said (the screens draw them).
    public private(set) var peers: [HerePeer] = []
    /// Whom this phone follows.
    public private(set) var follow: HereFollow?
    /// The page this phone shows now (nil: none of the shared ones).
    public private(set) var page: HerePage?
    /// My finger on it, in page units (nil: not touching it). Not watched:
    /// it changes with every move.
    @ObservationIgnored public private(set) var pointer: HerePoint?
    /// Where my finger last was on the page (a bubble opens there).
    @ObservationIgnored public private(set) var lastPoint: HerePoint?
    /// My bubble.
    public private(set) var bubble: HereBubble?
    /// Following ended by itself, lately.
    public private(set) var ended: HereEnded?
    /// The app is in the background: on no page for the others.
    public private(set) var away = false
    /// Opens a page that someone this phone follows went to; false when it
    /// can't (set by the app).
    @ObservationIgnored public var opener: ((HerePage) -> Bool)?
    /// The clock (tests move it).
    @ObservationIgnored var now: () -> Date = Date.init
    @ObservationIgnored private var alarm: Task<Void, Never>?
    @ObservationIgnored private var alarmAt: Date?
    /// What went out, newest last (tests).
    @ObservationIgnored var sent: [ClientMessage] = []

    init(client: SyncClient?) {
        self.client = client
    }

    /// The others on `page`, each once, in the order they came (from what
    /// the screens watch, so they're drawn again when it changes).
    public func here(on page: HerePage) -> [UInt64] {
        var r = HereRoom()
        r.peers = peers
        return r.here(on: page)
    }

    /// Where the pointer of whom I follow is on `page` (the page keeps it in view).
    public func followAt(_ page: HerePage) -> HerePoint? {
        var r = HereRoom()
        r.peers = peers
        r.follow = follow
        return r.followAt(page)
    }

    /// `page` shows now.
    public func enter(_ page: HerePage) {
        if self.page != page {
            self.page = page
            pointer = nil
            lastPoint = nil
            bubble = nil
        }
        pump()
    }

    /// `page` doesn't show any more (another may have come already). The
    /// word that I left waits a moment: going from one page to the next,
    /// the next one is said instead.
    public func leave(_ page: HerePage) {
        guard self.page == page else { return }
        self.page = nil
        pointer = nil
        bubble = nil
        schedule(0.3)
    }

    /// The app went to the background (true) or came back.
    public func setAway(_ away: Bool) {
        guard self.away != away else { return }
        self.away = away
        if away { bubble = nil }
        pump()
    }

    /// My finger on the page, in page units (nil: lifted, or off the page).
    public func point(_ at: HerePoint?) {
        let at = at?.rounded
        guard at != pointer else { return }
        pointer = at
        if let at {
            lastPoint = at
            if bubble != nil { bubble?.at = at }
        }
        pump()
    }

    /// Open my bubble at `at` (where my finger last was, or the middle of
    /// what shows), to type in.
    public func openBubble(at: HerePoint) {
        guard page != nil else { return }
        bubble = HereBubble(text: "", at: at.rounded, sent: nil)
        pump()
    }

    /// What's typed in my bubble so far: the others see it as it's typed.
    public func typeBubble(_ text: String) {
        guard var b = bubble else { return }
        b.text = HereAPI.limit(text)
        b.sent = nil
        bubble = b
        pump()
    }

    /// Done typing: up for HereAPI.sayShows when something was typed, else gone.
    public func sendBubble() {
        guard var b = bubble else { return }
        if HereAPI.cut(b.text).isEmpty {
            bubble = nil
        } else if b.sent == nil {
            b.sent = now()
            bubble = b
        }
        pump()
    }

    /// Take my bubble away now.
    public func closeBubble() {
        guard bubble != nil else { return }
        bubble = nil
        pump()
    }

    /// Start following `member` (a tap on their face), or stop when I already do.
    public func toggleFollow(_ member: UInt64) {
        room.toggleFollow(member)
        ended = nil
        pump()
    }

    public func stopFollowing() {
        guard room.follow != nil else { return }
        room.follow = nil
        pump()
    }

    /// The server says `member` is on `page` (nil: left it).
    func heard(member: UInt64, page: HerePage?, at: HerePoint?, say: String?) {
        room.heard(member: member, page: page, at: at, say: say, me: client?.me, now: now())
        pump()
    }

    /// Send what's due, forget who went, take an old bubble away, follow,
    /// and set the alarm for the next of these. Opening a followed person's
    /// page may show it at once and come back here: that goes after.
    func pump() {
        if pumping {
            pumpAgain = true
            return
        }
        pumping = true
        defer { pumping = false }
        for _ in 0..<3 {
            pumpAgain = false
            pumpOnce()
            if !pumpAgain { break }
        }
    }

    @ObservationIgnored private var pumping = false
    @ObservationIgnored private var pumpAgain = false

    private func pumpOnce() {
        let now = now()
        let connected = client?.state.isConnected ?? false
        if !connected { room.lost() }
        room.forget(now: now, online: client?.online ?? [])
        if let end = room.followStep(myPage: away ? nil : page, now: now, open: { [opener] in opener?($0) ?? false }) {
            ended = HereEnded(member: end.member, why: end.why, at: now)
        }
        if let s = bubble?.sent, now.timeIntervalSince(s) >= HereAPI.sayShows { bubble = nil }
        if page == nil { bubble = nil }
        let want: HereTold? = away ? nil : page.map { page in
            let say = bubble.map { HereAPI.cut($0.text) }.flatMap { $0.isEmpty ? nil : $0 }
            return HereTold(page: page, at: pointer ?? bubble?.at, say: say)
        }
        var next: [TimeInterval] = []
        if connected {
            let (m, n) = room.send(want, now: now)
            if let m {
                sent.append(m)
                if sent.count > 50 { sent.removeFirst(sent.count - 50) }
                client?.sendHere(m)
            }
            if let n { next.append(n) }
        }
        for p in room.peers { next.append(HereAPI.gone - now.timeIntervalSince(p.heard)) }
        if let s = bubble?.sent { next.append(HereAPI.sayShows - now.timeIntervalSince(s)) }
        if let t = room.follow?.openedAt { next.append(HereAPI.opening - now.timeIntervalSince(t)) }
        if room.peers != peers { peers = room.peers }
        if room.follow != follow { follow = room.follow }
        if let n = next.min() { schedule(n) }
    }

    /// Pump again in `secs` (unless an earlier one is set already).
    private func schedule(_ secs: TimeInterval) {
        let at = now().addingTimeInterval(max(secs, 0.01))
        if let a = alarmAt, a <= at, alarm != nil { return }
        alarm?.cancel()
        alarmAt = at
        alarm = Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(max(secs, 0.01) * 1_000_000_000))
            guard !Task.isCancelled, let self else { return }
            self.alarm = nil
            self.alarmAt = nil
            self.pump()
        }
    }
}

extension SyncClient {
    /// A `here` to the server, while connected (it isn't kept for later).
    func sendHere(_ m: ClientMessage) {
        guard state.isConnected, let ws = socket else { return }
        send(m, on: ws)
    }
}
