// Seeing each other on a page people look at together (WorkboardKit
// Here.swift, as on the Mac: src/app/live.rs). On a whiteboard, a doc page
// (reading), a list's board and a dashboard:
//
// - this phone says it's on the page while it shows, and where a finger
//   touches it while it does (the Mac shows my face and a pointer there);
// - the others there show as faces in a small bar at the bottom right, their
//   pointers with their names, and a bubble by a pointer when they say
//   something;
// - the speech bubble button in that bar opens a one-line box above the
//   keyboard: what's typed shows by my spot as it's typed, Send leaves it up
//   for a few seconds (the Mac's "/" and Enter);
// - a tap on a face follows that person: their page opens, it scrolls (or
//   the board pans) to keep their pointer in view, a frame in their colour
//   says whom; a tap on the "Following" label or the face again ends it,
//   as does going to another page.
//
// A page that scrolls hands its UIScrollView to a HereLens (HereProbe, inside
// the scrolled content): the lens turns a finger's spot into page units and
// back (HereMap), moves with the scrolling, and scrolls for following. The
// whiteboard has no scroll view: its own drag gesture says where the finger
// is, and its pan is the lens's.

import SwiftUI
import UIKit
import UIKit.UIGestureRecognizerSubclass
import WorkboardKit

/// How a page lays out its spots (HereMap).
enum HereLayout {
    case doc, board, dashboard
    /// a whiteboard: the lens's `pan`, no scroll view
    case canvas
}

/// Where a page is on the screen, for its pointers: page units to points
/// in the page's overlay and back, following someone, and a finger's spot.
@MainActor
@Observable
final class HereLens {
    let layout: HereLayout
    /// Bumped when the page scrolls or pans or moves on the screen: the
    /// pointers move with it.
    private(set) var tick = 0
    /// The board's (0, 0) in the canvas (whiteboard only).
    @ObservationIgnored var pan: CGPoint = .zero {
        didSet { if pan != oldValue { tick &+= 1 } }
    }
    /// Points to a board unit (whiteboard only: pinch zoom).
    @ObservationIgnored var zoom: CGFloat = 1 {
        didSet { if zoom != oldValue { tick &+= 1 } }
    }
    /// Pans the whiteboard to show a spot (following).
    @ObservationIgnored var panTo: ((CGPoint) -> Void)?
    /// Where the page shows, in window points.
    @ObservationIgnored private(set) var frame: CGRect = .zero
    @ObservationIgnored weak var here: HereLive?
    @ObservationIgnored var page: HerePage?
    @ObservationIgnored private weak var scroll: UIScrollView?
    /// What the content spots are measured from: the probe, which lies
    /// under the page's content (SwiftUI puts its content somewhere inside
    /// its own scroll view, not at the scroll view's (0, 0)); a list's
    /// rows (the dashboard) are the scroll view's own.
    @ObservationIgnored private weak var probe: UIView?
    @ObservationIgnored private var watch: NSKeyValueObservation?
    @ObservationIgnored private var spy: HereTouchSpy?

    init(_ layout: HereLayout) { self.layout = layout }

    private var origin: UIView? {
        let o: UIView? = layout == .dashboard ? scroll : probe
        return o?.window != nil ? o : nil
    }

    /// The page's overlay is at `frame` (window points).
    func placed(_ frame: CGRect) {
        guard frame != self.frame else { return }
        self.frame = frame
        tick &+= 1
    }

    /// The scroll view the page's content is in (HereProbe found it), and
    /// its window, where a finger is watched without taking any touches.
    func attach(_ scroll: UIScrollView?, probe: UIView, window: UIWindow?) {
        self.probe = probe
        if scroll !== self.scroll {
            self.scroll = scroll
            watch = scroll?.observe(\.contentOffset, options: [.new]) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.tick &+= 1 }
            }
            tick &+= 1
        }
        if spy?.view !== window {
            spy?.view?.removeGestureRecognizer(spy!)
            spy = nil
            if let window {
                let s = HereTouchSpy { [weak self] t in self?.touched(t) }
                window.addGestureRecognizer(s)
                spy = s
            }
        }
    }

    /// The probe left the screen: so did the page, unless only the probe
    /// scrolled away (a list's header) or `always`.
    func detach(always: Bool = false) {
        if !always, scroll?.window != nil { return }
        spy?.view?.removeGestureRecognizer(spy!)
        spy = nil
    }

    private var column: HereMap.Column {
        let w = scroll?.bounds.width ?? frame.width
        return layout == .dashboard ? .dashboard(width: w) : .doc(width: w)
    }

    /// A spot in the scrolled content (points) in page units, and back.
    private func toPage(content c: CGPoint) -> HerePoint {
        switch layout {
        case .board: return HereMap.Columns().toPage(c)
        case .canvas: return HereMap.Canvas(pan: pan, zoom: zoom).toPage(c)
        case .doc, .dashboard: return column.toPage(c)
        }
    }

    private func toContent(_ p: HerePoint) -> CGPoint {
        switch layout {
        case .board: return HereMap.Columns().toPhone(p)
        case .canvas: return HereMap.Canvas(pan: pan, zoom: zoom).toPhone(p)
        case .doc, .dashboard: return column.toPhone(p)
        }
    }

    /// Where page spot `p` is in the overlay (nil: the page isn't on screen).
    func local(_ p: HerePoint) -> CGPoint? {
        if layout == .canvas { return toContent(p) }
        guard let o = origin else { return nil }
        let w = o.convert(toContent(p), to: nil)
        return CGPoint(x: w.x - frame.minX, y: w.y - frame.minY)
    }

    /// The middle of what shows, in page units (a bubble opens there when
    /// no finger has touched the page yet).
    func middle() -> HerePoint {
        if layout == .canvas { return toPage(content: CGPoint(x: frame.width / 2, y: frame.height / 2)) }
        guard let o = origin else { return toPage(content: .zero) }
        return toPage(content: o.convert(CGPoint(x: frame.midX, y: frame.midY), from: nil))
    }

    /// Whether page spot `p` shows now.
    func shows(_ p: HerePoint) -> Bool {
        guard let l = local(p) else { return false }
        return CGRect(origin: .zero, size: frame.size).contains(l)
    }

    /// Following someone: bring their pointer back to the middle once it
    /// leaves the middle half of what shows.
    func reveal(_ p: HerePoint) {
        if layout == .canvas {
            let visible = CGRect(origin: .zero, size: frame.size)
            if let d = HereMap.reveal(toContent(p), visible: visible) { panTo?(CGPoint(x: pan.x - d.dx, y: pan.y - d.dy)) }
            return
        }
        // (the content moves with the scrolling one for one)
        guard let s = scroll, let o = origin else { return }
        let visible = o.convert(frame, from: nil)
        guard let d = HereMap.reveal(toContent(p), visible: visible) else { return }
        let inset = s.adjustedContentInset
        let maxX = max(-inset.left, s.contentSize.width + inset.right - s.bounds.width)
        let maxY = max(-inset.top, s.contentSize.height + inset.bottom - s.bounds.height)
        let to = CGPoint(x: min(max(s.contentOffset.x + d.dx, -inset.left), maxX),
                         y: min(max(s.contentOffset.y + d.dy, -inset.top), maxY))
        if abs(to.x - s.contentOffset.x) > 1 || abs(to.y - s.contentOffset.y) > 1 { s.setContentOffset(to, animated: true) }
    }

    /// A finger on the screen (nil: lifted): on the page, where it is.
    private func touched(_ t: UITouch?) {
        guard let here, let page, here.page == page else { return }
        guard let t, let s = scroll, let o = origin, let v = t.view, v.isDescendant(of: s) else {
            here.point(nil)
            return
        }
        let w = t.location(in: nil)
        guard frame.contains(w) else {
            here.point(nil)
            return
        }
        here.point(toPage(content: o.convert(w, from: nil)))
    }
}

/// Watches the first finger on the window without taking part: it never
/// recognizes, never keeps another gesture from recognizing, and delays
/// nothing, so scrolling, taps and drags go on as before.
final class HereTouchSpy: UIGestureRecognizer, UIGestureRecognizerDelegate {
    let report: (UITouch?) -> Void
    private var finger: UITouch?

    init(report: @escaping (UITouch?) -> Void) {
        self.report = report
        super.init(target: nil, action: nil)
        cancelsTouchesInView = false
        delaysTouchesBegan = false
        delaysTouchesEnded = false
        delegate = self
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        if finger == nil, let t = touches.first {
            finger = t
            report(t)
        }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
        if let f = finger, touches.contains(f) { report(f) }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) { lifted(touches) }
    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) { lifted(touches) }

    private func lifted(_ touches: Set<UITouch>) {
        guard let f = finger, touches.contains(f) else { return }
        finger = nil
        report(nil)
        state = .failed
    }

    override func reset() {
        if finger != nil { report(nil) }
        finger = nil
    }

    override func canPrevent(_ preventedGestureRecognizer: UIGestureRecognizer) -> Bool { false }
    override func canBePrevented(by preventingGestureRecognizer: UIGestureRecognizer) -> Bool { false }
    func gestureRecognizer(_ g: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool { true }
}

/// Put inside a page's scrolled content: hands its scroll view to the lens.
struct HereProbe: UIViewRepresentable {
    let lens: HereLens

    func makeUIView(context: Context) -> ProbeView {
        let v = ProbeView()
        v.lens = lens
        v.isUserInteractionEnabled = false
        return v
    }

    func updateUIView(_ v: ProbeView, context: Context) { v.lens = lens }

    final class ProbeView: UIView {
        weak var lens: HereLens?

        override func didMoveToWindow() {
            super.didMoveToWindow()
            guard let lens else { return }
            if window == nil {
                lens.detach()
                return
            }
            var s = superview
            while let v = s, !(v is UIScrollView) { s = v.superview }
            lens.attach(s as? UIScrollView, probe: self, window: window)
        }
    }
}

extension View {
    /// This screen is `page`: say so while it shows (and not while the app
    /// is in the background).
    func hereEnter(_ page: HerePage?) -> some View { modifier(HereEnter(page: page)) }

    /// The others on `page` drawn over this view (pointers, bubbles, the
    /// frame of whom I follow), their faces at the bottom right with my
    /// bubble, and following them. `lens` places the spots.
    func hereSurface(_ page: HerePage?, lens: HereLens) -> some View { modifier(HereSurface(page: page, lens: lens)) }
}

struct HereEnter: ViewModifier {
    @Environment(SyncClient.self) private var client
    @Environment(\.scenePhase) private var phase
    let page: HerePage?

    func body(content: Content) -> some View {
        content
            .onAppear { if let page { client.here.enter(page) } }
            .onDisappear { if let page { client.here.leave(page) } }
            .onChange(of: phase) { client.here.setAway(phase == .background) }
    }
}

struct HereSurface: ViewModifier {
    @Environment(SyncClient.self) private var client
    let page: HerePage?
    let lens: HereLens

    func body(content: Content) -> some View {
        if let page {
            content
                .overlay { HereMarks(page: page, lens: lens) }
                // above the page, not over it: the page moves down while it shows
                .safeAreaInset(edge: .top, spacing: 0) { HereFollowLabel(page: page) }
                .safeAreaInset(edge: .bottom, spacing: 0) { HereControls(page: page, lens: lens) }
                .overlay { HereFollowFrame(page: page) }
                .overlay(alignment: .top) { HereFollowEnded(page: page) }
                .onAppear {
                    lens.page = page
                    lens.here = client.here
                }
                .onDisappear { lens.detach(always: true) }
                .modifier(HereFollowScroll(page: page, lens: lens))
        } else {
            content
        }
    }
}

/// Following someone: keep their pointer in view (not while my own finger
/// is on the page: that would pull the page from under it).
struct HereFollowScroll: ViewModifier {
    @Environment(SyncClient.self) private var client
    let page: HerePage
    let lens: HereLens

    func body(content: Content) -> some View {
        let at = client.here.followAt(page)
        content.onChange(of: at, initial: true) {
            if let at, client.here.pointer == nil { lens.reveal(at) }
        }
    }
}

/// Black or white, whichever reads better on `rgb` (the Mac's `ink_on`).
func hereInk(_ rgb: [Int]) -> Color {
    let c = rgb + [0, 0, 0]
    let l = 0.299 * Double(c[0]) + 0.587 * Double(c[1]) + 0.114 * Double(c[2])
    return l > 170 ? Color(red: 0x1a / 255, green: 0x1a / 255, blue: 0x1a / 255) : .white
}

/// The Mac's pointer arrow, its tip at (0, 0).
struct HereArrow: Shape {
    func path(in rect: CGRect) -> Path {
        let pts: [(CGFloat, CGFloat)] = [(0, 0), (0, 16), (4.2, 12.4), (7, 18.6), (9.6, 17.4), (6.9, 11.4), (12.2, 11.2)]
        var p = Path()
        p.move(to: CGPoint(x: pts[0].0, y: pts[0].1))
        for q in pts.dropFirst() { p.addLine(to: CGPoint(x: q.0, y: q.1)) }
        p.closeSubpath()
        return p
    }
}

/// Someone's pointer: the arrow in their colour, and by it a tag with
/// their name, or their bubble with the name small above it.
struct HerePointer: View {
    let member: MemberView
    let say: String?
    /// Near the right edge: the tag goes to the left of the arrow.
    var flip = false

    var body: some View {
        let color = Color(rgb: member.color)
        let ink = hereInk(member.color)
        let near: CGFloat = 2
        ZStack(alignment: .topLeading) {
            HereArrow().fill(color)
                .overlay(HereArrow().stroke(.white, lineWidth: 1.3))
                .frame(width: 13, height: 19, alignment: .topLeading)
            Group {
                if let say {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(verbatim: member.name).font(.system(size: 10, weight: .medium)).opacity(0.8)
                        Text(verbatim: say).font(.system(size: 13.5))
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(UnevenRoundedRectangle(topLeadingRadius: flip ? 14 : near, bottomLeadingRadius: 14, bottomTrailingRadius: 14, topTrailingRadius: flip ? near : 14).fill(color))
                } else {
                    Text(verbatim: member.name).font(.system(size: 11.5, weight: .medium))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                        .background(UnevenRoundedRectangle(topLeadingRadius: flip ? 10 : near, bottomLeadingRadius: 10, bottomTrailingRadius: 10, topTrailingRadius: flip ? near : 10).fill(color))
                }
            }
            .foregroundStyle(ink)
            .lineLimit(1)
            .fixedSize()
            // hangs from a point by the arrow: right and below it, or left
            .frame(width: 0, height: 0, alignment: flip ? .topTrailing : .topLeading)
            .offset(x: flip ? 1 : 12, y: 17)
        }
        .frame(width: 13, height: 19, alignment: .topLeading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: say.map { "\(member.name): \($0)" } ?? member.name))
        .accessibilityIdentifier("herePointer-\(member.id)")
    }
}

/// The pointers and bubbles of the others on the page, my own bubble by
/// my spot, and the frame of whom I follow. Takes no touches.
struct HereMarks: View {
    @Environment(SyncClient.self) private var client
    let page: HerePage
    let lens: HereLens

    var body: some View {
        let _ = lens.tick
        let here = client.here
        let v = client.view
        GeometryReader { g in
            let bounds = CGRect(origin: .zero, size: g.size).insetBy(dx: -4, dy: -4)
            ZStack(alignment: .topLeading) {
                Color.clear
                ForEach(here.peers.filter { $0.page == page }, id: \.member) { p in
                    if let m = v.member(p.member), let at = p.at, let pt = lens.local(at), bounds.contains(pt) {
                        HerePointer(member: m, say: p.say, flip: pt.x > g.size.width * 0.6)
                            .offset(x: pt.x, y: pt.y)
                            .animation(.easeOut(duration: 0.12), value: p.at)
                    }
                }
                if here.page == page, let b = here.bubble, let pt = lens.local(b.at), let me = client.me.flatMap(v.member) {
                    let flip = pt.x > g.size.width * 0.6
                    HereMyBubble(me: me, text: b.text, typing: b.sent == nil, flip: flip)
                        .frame(width: 0, height: 0, alignment: flip ? .topTrailing : .topLeading)
                        .offset(x: flip ? pt.x - 2 : pt.x + 14, y: pt.y + 18)
                }
            }
            .frame(width: g.size.width, height: g.size.height, alignment: .topLeading)
        }
        .clipped()
        // the spots are placed from where this overlay is on the screen
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { lens.placed($0) }
        .allowsHitTesting(false)
    }
}

/// Whom I follow on this page, if they're here.
@MainActor
private func hereFollowed(_ client: SyncClient, on page: HerePage) -> MemberView? {
    let here = client.here
    guard let f = here.follow, here.peers.contains(where: { $0.member == f.member && $0.page == page }) else { return nil }
    return client.view.member(f.member)
}

/// While following: a frame in their colour round the page.
struct HereFollowFrame: View {
    @Environment(SyncClient.self) private var client
    let page: HerePage

    var body: some View {
        if let m = hereFollowed(client, on: page) {
            Rectangle().strokeBorder(Color(rgb: m.color), lineWidth: 3)
                .allowsHitTesting(false)
        }
    }
}

/// My bubble by my spot, as the others see it (dim while nothing is typed).
struct HereMyBubble: View {
    let me: MemberView
    let text: String
    let typing: Bool
    var flip = false

    var body: some View {
        let ink = hereInk(me.color)
        Group {
            if text.isEmpty {
                Text("Say something").foregroundStyle(ink.opacity(0.7))
            } else {
                Text(verbatim: text).foregroundStyle(ink)
            }
        }
        .font(.system(size: 13.5))
        .lineLimit(1)
        .fixedSize()
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(UnevenRoundedRectangle(topLeadingRadius: flip ? 14 : 2, bottomLeadingRadius: 14, bottomTrailingRadius: 14, topTrailingRadius: flip ? 2 : 14).fill(Color(rgb: me.color)))
        .accessibilityIdentifier("hereMyBubble")
    }
}

/// While following: "Following Bo" at the top in their colour, hanging
/// from the frame (a tap stops).
struct HereFollowLabel: View {
    @Environment(SyncClient.self) private var client
    let page: HerePage

    var body: some View {
        if let m = hereFollowed(client, on: page) {
            Button { client.here.stopFollowing() } label: {
                HStack(spacing: 6) {
                    Text("Following \(m.name)").font(.footnote.weight(.semibold)).lineLimit(1)
                    Image(systemName: "xmark").font(.caption2.weight(.bold))
                }
                .foregroundStyle(hereInk(m.color))
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(UnevenRoundedRectangle(topLeadingRadius: 0, bottomLeadingRadius: 10, bottomTrailingRadius: 10, topTrailingRadius: 0).fill(Color(rgb: m.color)))
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text("Stop following \(m.name)"))
            .accessibilityIdentifier("hereFollowing")
            .frame(maxWidth: .infinity)
        }
    }
}

/// For a moment after following ended by itself, why (over the page's top,
/// like a toast).
struct HereFollowEnded: View {
    @Environment(SyncClient.self) private var client
    let page: HerePage
    /// The ending already said and taken away.
    @State private var done: Date?

    var body: some View {
        let here = client.here
        if hereFollowed(client, on: page) == nil, let e = here.ended, e.why != .wentElsewhere, done != e.at {
            let name = client.view.member(e.member)?.name ?? String(localized: "Someone")
            Group {
                if e.why == .left {
                    Text("Stopped following \(name): they left the page")
                } else {
                    Text("Stopped following \(name): you can't open their page")
                }
            }
            .font(.footnote)
            .multilineTextAlignment(.center)
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(.regularMaterial, in: Capsule())
            .padding(.top, 8)
            .padding(.horizontal, 16)
            .accessibilityIdentifier("hereFollowEnded")
            .onTapGesture { done = e.at }
            .task(id: e.at) {
                try? await Task.sleep(nanoseconds: 4_000_000_000)
                withAnimation { done = e.at }
            }
        }
    }
}

/// At the bottom right while others are on the page: the speech bubble
/// button and their faces (a tap follows). While my bubble is typed in, a
/// one-line box above the keyboard instead.
struct HereControls: View {
    @Environment(SyncClient.self) private var client
    let page: HerePage
    let lens: HereLens
    @State private var text = ""
    @FocusState private var typing: Bool
    /// Faces shown before "+N".
    static let most = 4

    var body: some View {
        let here = client.here
        let v = client.view
        let others = here.here(on: page).compactMap(v.member)
        if here.page == page, let b = here.bubble, b.sent == nil {
            sayBar
        } else if !others.isEmpty {
            HStack {
                Spacer(minLength: 0)
                faces(others)
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 12)
        }
    }

    func faces(_ others: [MemberView]) -> some View {
        let here = client.here
        let following = here.follow?.member
        return HStack(spacing: 10) {
            Button {
                text = ""
                let at = here.lastPoint.flatMap { lens.shows($0) ? $0 : nil } ?? lens.middle()
                here.openBubble(at: at)
                typing = true
            } label: {
                Image(systemName: "bubble.left").font(.body.weight(.medium)).frame(width: 32, height: 32)
            }
            .accessibilityLabel("Say something")
            .accessibilityIdentifier("hereSay")
            Divider().frame(height: 22)
            HStack(spacing: -8) {
                ForEach(others.prefix(Self.most)) { m in
                    Button { here.toggleFollow(m.id) } label: {
                        // a rim parts faces that overlap; whom I follow gets a ring in their colour
                        Avatar(member: m, size: 28)
                            .padding(2)
                            .background(Circle().fill(Color(.systemBackground)))
                            .padding(2)
                            .background(Circle().fill(following == m.id ? Color(rgb: m.color) : .clear))
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(following == m.id ? Text("Stop following \(m.name)") : Text("Follow \(m.name)"))
                    .accessibilityIdentifier("hereFace-\(m.id)")
                }
                if others.count > Self.most {
                    Text(verbatim: "+\(others.count - Self.most)").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                        .padding(.leading, 12)
                }
            }
        }
        .padding(.leading, 8)
        .padding(.trailing, 6)
        .padding(.vertical, 4)
        .background(.regularMaterial, in: Capsule())
        .overlay(Capsule().stroke(Color(.separator).opacity(0.5), lineWidth: 0.5))
        .shadow(color: .black.opacity(0.12), radius: 6, y: 2)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text("Viewing now: \(others.map(\.name).joined(separator: ", "))"))
        .accessibilityIdentifier("hereFaces")
    }

    var sayBar: some View {
        let here = client.here
        return HStack(spacing: 10) {
            TextField("Say something", text: $text)
                .focused($typing)
                .submitLabel(.send)
                .onSubmit { here.sendBubble() }
                .onChange(of: text) {
                    let kept = HereAPI.limit(text)
                    if kept != text { text = kept }
                    here.typeBubble(kept)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .background(Color(.secondarySystemBackground), in: Capsule())
                .accessibilityIdentifier("hereSayField")
            Button { here.sendBubble() } label: {
                Image(systemName: "arrow.up.circle.fill").font(.title2)
            }
            .disabled(HereAPI.cut(text).isEmpty)
            .accessibilityLabel("Send")
            .accessibilityIdentifier("hereSaySend")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(.bar)
        .onAppear {
            text = here.bubble?.text ?? ""
            typing = true
        }
        // tapped away: up for a while when something was typed, else gone
        .onChange(of: typing) { if !typing { here.sendBubble() } }
    }
}

extension Notification.Name {
    /// Show list `object` (UInt64) as a board.
    static let hereShowBoard = Notification.Name("hereShowBoard")
}

extension Nav {
    /// Open `page`, which someone this phone follows went to: in place of
    /// the shared page showing now (else on top of what shows). False when
    /// it isn't on this phone (a space's or folder's board, a page this
    /// person can't see).
    func openHere(_ page: HerePage, client: SyncClient) -> Bool {
        let v = client.view
        let me = client.me ?? 0
        let route: Route
        switch page.kind {
        case HerePage.docKind:
            guard v.visibleDocs(me: me).contains(where: { $0.id == page.id }) else { return false }
            route = .doc(page.id)
        case HerePage.whiteboardKind:
            guard let d = client.data, v.whiteboards(d).contains(where: { $0.id == page.id }) else { return false }
            route = .whiteboard(page.id)
        case HerePage.dashboardKind:
            guard let d = client.data, v.dashboards(d, me: me).contains(where: { $0.id == page.id }) else { return false }
            route = .dashboard(page.id)
        case HerePage.boardKind:
            guard v.list(page.id) != nil else { return false }
            UserDefaults.standard.set(ListMode.board.rawValue, forKey: "listMode-\(page.id)")
            // the list may show already, as a list
            NotificationCenter.default.post(name: .hereShowBoard, object: page.id)
            route = .list(page.id)
        default:
            return false
        }
        showSettings = false
        if let last = path.last, last.isHerePage {
            path[path.count - 1] = route
        } else {
            path.append(route)
        }
        return true
    }
}
