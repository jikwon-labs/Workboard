import AVKit
import LiveKit
import SwiftUI
import WorkboardKit

/// The huddle screen: who is in it, who is talking and who has a hand up,
/// reactions over the tiles, and the buttons: hand, reactions, share screen,
/// the other camera, where the sound plays, mute, video, leave. Someone's shared
/// screen fills the stage, with their name under it and everyone's tiles in
/// a strip below, as on the Mac; a tap opens it full screen (ScreenViewer).
struct CallView: View {
    @Environment(SyncClient.self) private var client
    @Environment(CallManager.self) private var calls
    @Environment(\.huddlePlace) private var place
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismissWindow) private var dismissWindow
    @Environment(\.supportsMultipleWindows) private var multipleWindows
    @State private var picking = false

    var body: some View {
        let title = calls.channel.flatMap { id in client.view.channels.first { $0.id == id } }.map { client.view.title(of: $0, me: client.me ?? 0) } ?? String(localized: "Huddle")
        VStack(spacing: 0) {
            VStack(spacing: 4) {
                Text("Huddle").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                Text(title).font(.title3.bold())
                RecordingLine(channel: calls.channel)
            }
            .padding(.top, 24)
            .padding(.bottom, 12)

            // as on the Mac; your own screen isn't drawn here (it would show
            // this screen inside itself)
            if calls.phase == .inCall && calls.sharingScreen {
                Label("Sharing your screen", systemImage: "rectangle.on.rectangle")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(Capsule().fill(Color.wbAccent))
                    .accessibilityIdentifier("sharingScreen")
                    .padding(.bottom, 4)
            }

            switch calls.phase {
            case .idle:
                Spacer()
            case .joining:
                Spacer()
                ProgressView("Joining…").accessibilityIdentifier("callJoining")
                Spacer()
            case .failed(let why):
                Spacer()
                ContentUnavailableView {
                    Label("Couldn't join", systemImage: "phone.down")
                } description: {
                    Text(why)
                } actions: {
                    Button("Close") { calls.dismissFailure() }
                        .buttonStyle(.borderedProminent)
                        .accessibilityIdentifier("callClose")
                }
                // one element holding the rest: iOS 27 would put "callFailed"
                // on the Close button too, in place of its own identifier
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("callFailed")
                Spacer()
            case .inCall:
                HuddleStage(room: calls.room)
            }

            if calls.phase == .inCall && picking {
                HStack(spacing: 4) {
                    ForEach(HuddleSignal.reactions, id: \.self) { e in
                        Button {
                            picking = false
                            Task { await calls.react(e) }
                        } label: {
                            Text(e).font(.system(size: 28)).frame(width: 40, height: 44)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("React \(e)")
                    }
                }
                .padding(.horizontal, 8)
                .background(Capsule().fill(Color(.secondarySystemBackground)))
                .padding(.top, 8)
                .transition(.scale(scale: 0.9).combined(with: .opacity))
            }
            if calls.phase == .inCall {
                HStack(spacing: calls.record.shows ? 14 : 20) {
                    SmallCallButton(icon: "hand.raised.fill", label: calls.handUp ? "Lower hand" : "Raise hand", on: calls.handUp) {
                        Task { await calls.toggleHand() }
                    }
                    .accessibilityIdentifier("callHand")
                    SmallCallButton(icon: "face.smiling", label: "Reactions", on: picking) {
                        withAnimation(.easeOut(duration: 0.15)) { picking.toggle() }
                    }
                    .accessibilityIdentifier("callReactions")
                    // the whole phone, through iOS's broadcast sheet (WorkboardBroadcast)
                    SmallCallButton(icon: "rectangle.on.rectangle", label: calls.sharingScreen ? "Stop sharing screen" : "Share screen", on: calls.sharingScreen) {
                        calls.toggleScreenShare()
                    }
                    .accessibilityIdentifier("callShareScreen")
                    // the server records it and writes AI meeting notes (HuddleRecord)
                    if calls.record.shows {
                        SmallCallButton(icon: "record.circle", label: calls.record.isOn ? String(localized: "Stop recording") : String(localized: "Record for meeting notes"), on: calls.record.isOn, tint: .red) {
                            calls.toggleRecord(client: client)
                        }
                        .accessibilityIdentifier("callRecord")
                    }
                    if calls.cameraOn {
                        SmallCallButton(icon: "arrow.triangle.2.circlepath.camera", label: "Switch camera", on: false) {
                            Task { await calls.flipCamera() }
                        }
                    }
                    // where the sound plays: the phone, a speaker, headphones (the system's own picker)
                    AudioRoutePicker()
                        .frame(width: 48, height: 48)
                        .background(Circle().fill(Color(.secondarySystemFill)))
                        .accessibilityLabel("Audio output")
                }
                .padding(.top, 16)
            }
            if calls.phase == .inCall || calls.phase == .joining {
                HStack(spacing: 28) {
                    CallButton(icon: calls.micOn ? "mic.fill" : "mic.slash.fill", label: calls.micOn ? "Mute" : "Unmute", on: !calls.micOn) {
                        Task { await calls.toggleMic() }
                    }
                    CallButton(icon: calls.cameraOn ? "video.fill" : "video.slash.fill", label: calls.cameraOn ? "Stop video" : "Video", on: calls.cameraOn) {
                        Task { await calls.toggleCamera() }
                    }
                    CallButton(icon: "phone.down.fill", label: "Leave", on: false, tint: .red) {
                        Task { await calls.leave() }
                    }
                    .accessibilityIdentifier("callLeave")
                }
                .padding(.vertical, 24)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color(.systemBackground))
        .overlay(alignment: .topTrailing) {
            HStack(spacing: 0) {
                // an iPad: from the panel beside the work to a window of its own
                if place == .panel && multipleWindows {
                    Button {
                        openWindow(id: Windows.huddle)
                    } label: {
                        Image(systemName: "macwindow.badge.plus").font(.headline).padding(12)
                    }
                    .hoverEffect()
                    .accessibilityLabel("Open in New Window")
                    .accessibilityIdentifier("huddleNewWindow")
                }
                if place == .window {
                    // back beside the work
                    Button {
                        calls.showCall = true
                        dismissWindow(id: Windows.huddle)
                    } label: {
                        Image(systemName: "sidebar.trailing").font(.headline).padding(12)
                    }
                    .hoverEffect()
                    .accessibilityLabel("Show beside the work")
                } else {
                    Button {
                        calls.showCall = false
                    } label: {
                        Image(systemName: place == .panel ? "sidebar.trailing" : "chevron.down").font(.headline).padding(12)
                    }
                    .hoverEffect()
                    .accessibilityLabel(place == .panel ? "Hide" : "Minimize")
                    .accessibilityIdentifier("huddleMinimize")
                }
            }
            .padding(8)
        }
    }
}

private extension Participant {
    /// Who a tile is for. Not the participant itself: LiveKit hashes its
    /// whole state (speaking, tracks...), so a list keyed by it changes keys
    /// under SwiftUI and stops the app as soon as someone talks or joins.
    var tileID: ObjectIdentifier { ObjectIdentifier(self) }
}

/// The middle of the huddle screen: everyone's tiles, or the others'
/// shared screens over a strip of tiles. A shared screen opens full screen.
private struct HuddleStage: View {
    @Environment(CallManager.self) private var calls
    @ObservedObject var room: Room
    /// The shared screen open full screen (its HuddleScreens key).
    @State private var opened: String?

    var body: some View {
        // the server's recorder isn't a person: no tile
        let people: [Participant] = [room.localParticipant] + room.remoteParticipants.values
            .filter { !HuddleRecord.isRecorder($0.identity?.stringValue ?? "") }
            .sorted { ($0.name ?? "") < ($1.name ?? "") }
        Group {
            if calls.screens.isEmpty {
                ParticipantsGrid(room: room, people: people, signals: calls.signals, handUp: calls.handUp)
            } else {
                ScreensStage(room: room, people: people, screens: calls.screens, signals: calls.signals, handUp: calls.handUp) { opened = $0 }
            }
        }
        // reactions that finished showing go, each when its time is up,
        // until none is left (started again whenever the reactions change)
        .task(id: calls.signals.reactions.map(\.id)) {
            while let due = calls.signals.nextExpiry {
                try? await Task.sleep(for: .seconds(max(0.05, due.timeIntervalSinceNow)))
                if Task.isCancelled { return }
                calls.pruneReactions()
            }
        }
        // a screen that ended leaves the full-screen view for another one, or closes it
        .onChange(of: calls.screens.map(\.id)) { _, ids in
            if let o = opened { opened = HuddleScreens.shown(o, among: ids) }
        }
        .fullScreenCover(isPresented: Binding(get: { opened != nil }, set: { if !$0 { opened = nil } })) {
            ScreenViewer(opened: $opened)
        }
    }
}

private struct ParticipantsGrid: View {
    @ObservedObject var room: Room
    let people: [Participant]
    let signals: HuddleSignals
    let handUp: Bool

    var body: some View {
        // two side by side on an iPhone, as many as the width takes in an
        // iPad's panel or window (HuddleTiles)
        GeometryReader { geo in
            let fit = HuddleTiles.layout(count: people.count, width: Double(geo.size.width - 32), height: Double(geo.size.height - 32), gap: 12)
            ScrollView {
                LazyVGrid(columns: Array(repeating: GridItem(.fixed(CGFloat(fit.tile)), spacing: 12), count: fit.columns), spacing: 12) {
                    ForEach(people, id: \.tileID) { p in
                        tile(p)
                    }
                }
                .padding(16)
                .frame(maxWidth: .infinity)
            }
        }
    }

    func tile(_ p: Participant) -> ParticipantTile {
        let isMe = p === room.localParticipant
        let key = isMe ? HuddleSignals.me : (p.identity?.stringValue ?? "")
        return ParticipantTile(participant: p, isMe: isMe, hand: isMe ? handUp : signals.handUp(key), reactions: signals.reactions(of: key))
    }
}

/// The others' shared screens, each as large as its share of the stage lets
/// it with its sharer's name under it, and everyone's tiles in a strip under
/// them (the Mac's stage with a shared screen, src/app/huddle/panel.rs).
private struct ScreensStage: View {
    @Environment(SyncClient.self) private var client
    @ObservedObject var room: Room
    let people: [Participant]
    let screens: [SharedScreen]
    let signals: HuddleSignals
    let handUp: Bool
    let open: (String) -> Void

    static let label: CGFloat = 22
    static let gap: CGFloat = 12
    /// The tiles in the strip are squares, as on the Mac.
    static let tile: CGFloat = 88

    var body: some View {
        GeometryReader { geo in
            let strip: CGFloat = Self.tile + Self.gap
            let sizes = HuddleScreens.sizes(
                aspects: screens.map(\.aspect),
                width: Double(geo.size.width - 32),
                height: Double(geo.size.height - strip - 2 * Self.gap),
                label: Double(Self.label),
                gap: Double(Self.gap)
            )
            VStack(spacing: 0) {
                Spacer(minLength: Self.gap)
                VStack(spacing: Self.gap) {
                    ForEach(Array(zip(screens, sizes)), id: \.0.id) { screen, size in
                        ScreenTile(screen: screen, size: size, label: screenLabel(screen, client: client)) { open(screen.id) }
                    }
                }
                .frame(maxWidth: .infinity)
                Spacer(minLength: Self.gap)
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(people, id: \.tileID) { p in
                            let isMe = p === room.localParticipant
                            let key = isMe ? HuddleSignals.me : (p.identity?.stringValue ?? "")
                            ParticipantTile(participant: p, isMe: isMe, hand: isMe ? handUp : signals.handUp(key), reactions: signals.reactions(of: key), small: true)
                                .frame(width: Self.tile, height: Self.tile)
                        }
                    }
                    .padding(.horizontal, 16)
                    .frame(minWidth: geo.size.width)
                }
                .frame(height: Self.tile)
                .accessibilityIdentifier("huddleTileStrip")
            }
        }
    }
}

/// The words under a shared screen (and its name for VoiceOver).
@MainActor
func screenLabel(_ s: SharedScreen, client: SyncClient) -> String {
    let name = s.member.flatMap { client.view.member($0)?.name } ?? s.name.flatMap { $0.isEmpty ? nil : $0 } ?? String(localized: "Guest")
    return String(localized: "\(name)'s screen")
}

/// One shared screen on the stage: the picture, a button to open it full
/// screen in its corner (the Mac's "Open in new window"), and whose it is.
private struct ScreenTile: View {
    let screen: SharedScreen
    let size: CGSize
    let label: String
    let open: () -> Void

    var body: some View {
        VStack(spacing: 4) {
            SwiftUIVideoView(screen.track, layoutMode: .fit)
                .frame(width: size.width, height: size.height)
                .background(Color.black)
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .contentShape(Rectangle())
                .onTapGesture(perform: open)
                .accessibilityElement()
                .accessibilityLabel(label)
                .accessibilityAddTraits(.isButton)
                .accessibilityAction(.default, open)
                .accessibilityIdentifier("sharedScreen")
                .overlay(alignment: .topTrailing) {
                    Button(action: open) {
                        Image(systemName: "arrow.up.left.and.arrow.down.right")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(.white)
                            .frame(width: 30, height: 30)
                            .background(Circle().fill(.black.opacity(0.55)))
                    }
                    .buttonStyle(.plain)
                    .padding(6)
                    .accessibilityLabel("Open full screen")
                    .accessibilityIdentifier("openScreen")
                }
            Text(verbatim: label)
                .font(.caption.weight(.medium))
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .frame(height: ScreensStage.label - 4)
                .accessibilityHidden(true)
        }
    }
}

/// The others' shared screens full screen, one at a time (a swipe goes to
/// the next one): a pinch or a double tap zooms in, a zoomed screen moves
/// under a finger, a tap hides the bars. It turns with the phone, and the
/// Rotate button turns it on its side while the phone's rotation is locked.
private struct ScreenViewer: View {
    @Environment(SyncClient.self) private var client
    @Environment(CallManager.self) private var calls
    @Environment(\.dismiss) private var dismiss
    @Binding var opened: String?
    @State private var bars = true

    var body: some View {
        let screens = calls.screens
        let shown = screens.first { $0.id == opened } ?? screens.first
        let index = shown.flatMap { s in screens.firstIndex { $0.id == s.id } } ?? 0
        NavigationStack {
            GeometryReader { geo in
                TabView(selection: Binding(get: { opened ?? shown?.id ?? "" }, set: { opened = $0 })) {
                    ForEach(screens) { s in
                        ZoomableVideo(track: s.track, aspect: s.aspect) {
                            withAnimation(.easeOut(duration: 0.2)) { bars.toggle() }
                        }
                        .ignoresSafeArea()
                        .tag(s.id)
                        .accessibilityLabel(screenLabel(s, client: client))
                        .accessibilityIdentifier("largeScreen")
                    }
                }
                .tabViewStyle(.page(indexDisplayMode: .never))
                // built again when the phone turns: the pages kept their old
                // place and the screen sat half under the bar
                .id(geo.size.width > geo.size.height)
            }
            .ignoresSafeArea()
            .background(Color.black.ignoresSafeArea())
            .navigationBarTitleDisplayMode(.inline)
            .toolbarBackground(.visible, for: .navigationBar)
            .toolbar(bars ? .visible : .hidden, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { close() }
                        .accessibilityIdentifier("screenDone")
                }
                ToolbarItem(placement: .principal) {
                    VStack(spacing: 0) {
                        if let shown {
                            Text(verbatim: screenLabel(shown, client: client)).font(.subheadline.weight(.semibold)).lineLimit(1)
                        }
                        if screens.count > 1 {
                            Text("\(index + 1) of \(screens.count)").font(.caption2).foregroundStyle(.secondary)
                        }
                    }
                }
                ToolbarItem(placement: .topBarLeading) {
                    Button {
                        ScreenOrientation.turn()
                    } label: {
                        Label("Rotate", systemImage: "rotate.right")
                    }
                    .accessibilityIdentifier("rotateScreen")
                }
            }
        }
        .preferredColorScheme(.dark)
        .statusBarHidden(!bars)
        .onAppear { ScreenOrientation.allowTurning(true) }
        .onDisappear { ScreenOrientation.allowTurning(false) }
    }

    func close() {
        // upright again before going back to the huddle screen
        ScreenOrientation.allowTurning(false)
        opened = nil
        dismiss()
    }
}

/// Which way the app may turn. The iPhone app stays upright (as in
/// Info.plist), except while a shared screen is open full screen; the iPad
/// app turns everywhere. AppDelegate answers iOS with `allowed`.
@MainActor
enum ScreenOrientation {
    static var allowed: UIInterfaceOrientationMask = upright

    private static var upright: UIInterfaceOrientationMask {
        UIDevice.current.userInterfaceIdiom == .pad ? .all : .portrait
    }

    private static var scene: UIWindowScene? {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        return scenes.first { $0.activationState == .foregroundActive } ?? scenes.first
    }

    /// Let the full-screen view turn with the phone, or back to upright.
    static func allowTurning(_ on: Bool) {
        let mask: UIInterfaceOrientationMask = on ? (UIDevice.current.userInterfaceIdiom == .pad ? .all : .allButUpsideDown) : upright
        guard mask != allowed else { return }
        allowed = mask
        guard let scene else { return }
        for w in scene.windows {
            var vc = w.rootViewController
            while let c = vc {
                c.setNeedsUpdateOfSupportedInterfaceOrientations()
                vc = c.presentedViewController
            }
        }
        if !on, !mask.contains(scene.interfaceOrientation.mask) {
            scene.requestGeometryUpdate(.iOS(interfaceOrientations: mask)) { _ in }
        }
    }

    /// On its side, or upright again (for a phone with rotation locked).
    static func turn() {
        guard let scene else { return }
        let to: UIInterfaceOrientationMask = scene.interfaceOrientation.isLandscape ? .portrait : .landscapeRight
        scene.requestGeometryUpdate(.iOS(interfaceOrientations: to)) { _ in }
    }
}

private extension UIInterfaceOrientation {
    var mask: UIInterfaceOrientationMask {
        switch self {
        case .portrait: return .portrait
        case .portraitUpsideDown: return .portraitUpsideDown
        case .landscapeLeft: return .landscapeLeft
        case .landscapeRight: return .landscapeRight
        default: return .portrait
        }
    }
}

/// A shared screen fitted to the view that pinches and double-taps to zoom
/// (and stays zoomed), and moves under a finger when zoomed; not zoomed, a
/// sideways swipe goes to the next screen. A single tap calls `tapped`.
private struct ZoomableVideo: UIViewRepresentable {
    let track: VideoTrack
    let aspect: Double
    let tapped: () -> Void

    func makeUIView(context: Context) -> ZoomVideoView {
        let v = ZoomVideoView()
        v.tapped = tapped
        v.set(track, aspect: aspect)
        return v
    }

    func updateUIView(_ v: ZoomVideoView, context: Context) {
        v.tapped = tapped
        v.set(track, aspect: aspect)
    }

    static func dismantleUIView(_ v: ZoomVideoView, coordinator: ()) {
        v.video.track = nil
    }
}

final class ZoomVideoView: UIScrollView, UIScrollViewDelegate {
    let video = VideoView()
    var tapped: () -> Void = {}
    private var aspect: Double = 9.0 / 16.0
    private var laidOut = CGSize.zero

    override init(frame: CGRect) {
        super.init(frame: frame)
        delegate = self
        minimumZoomScale = 1
        maximumZoomScale = 6
        showsVerticalScrollIndicator = false
        showsHorizontalScrollIndicator = false
        contentInsetAdjustmentBehavior = .never
        decelerationRate = .fast
        backgroundColor = .black
        video.layoutMode = .fit
        addSubview(video)
        let double = UITapGestureRecognizer(target: self, action: #selector(doubleTapped(_:)))
        double.numberOfTapsRequired = 2
        addGestureRecognizer(double)
        let single = UITapGestureRecognizer(target: self, action: #selector(singleTapped))
        single.require(toFail: double)
        addGestureRecognizer(single)
        panGestureRecognizer.isEnabled = false
    }

    required init?(coder: NSCoder) { fatalError() }

    func set(_ track: VideoTrack, aspect: Double) {
        if video.track !== track {
            video.track = track
            zoomScale = 1
            panGestureRecognizer.isEnabled = false
        }
        if self.aspect != aspect {
            self.aspect = aspect
            laidOut = .zero
            setNeedsLayout()
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        // fit the screen to the view again when the view turns or the screen's shape changes
        if bounds.size != laidOut {
            laidOut = bounds.size
            zoomScale = 1
            panGestureRecognizer.isEnabled = false
            video.frame = CGRect(origin: .zero, size: fitted())
            contentSize = video.frame.size
            center()
            // the offset left from the old shape would push the screen off the middle
            contentOffset = CGPoint(x: -contentInset.left, y: -contentInset.top)
            return
        }
        center()
    }

    private func fitted() -> CGSize {
        guard bounds.width > 0, bounds.height > 0 else { return bounds.size }
        let a = max(aspect, 0.01)
        let w = min(bounds.width, bounds.height / a)
        return CGSize(width: w, height: w * a)
    }

    /// A screen smaller than the view sits in its middle.
    private func center() {
        let f = video.frame
        contentInset = UIEdgeInsets(
            top: max(0, (bounds.height - f.height) / 2),
            left: max(0, (bounds.width - f.width) / 2),
            bottom: 0,
            right: 0
        )
    }

    func viewForZooming(in scrollView: UIScrollView) -> UIView? { video }

    func scrollViewDidZoom(_ scrollView: UIScrollView) {
        center()
        // a finger moves the screen only when it's zoomed; fitted, the
        // swipe goes to the screens around it
        panGestureRecognizer.isEnabled = zoomScale > 1.01
    }

    @objc private func singleTapped() { tapped() }

    @objc private func doubleTapped(_ g: UITapGestureRecognizer) {
        if zoomScale > 1 {
            setZoomScale(1, animated: true)
        } else {
            let p = g.location(in: video)
            let s: CGFloat = 2.5
            let size = CGSize(width: bounds.width / s, height: bounds.height / s)
            zoom(to: CGRect(x: p.x - size.width / 2, y: p.y - size.height / 2, width: size.width, height: size.height), animated: true)
        }
    }
}

private struct ParticipantTile: View {
    @Environment(SyncClient.self) private var client
    @ObservedObject var participant: Participant
    let isMe: Bool
    let hand: Bool
    let reactions: [HuddleSignals.Reaction]
    /// In the strip under a shared screen.
    var small = false

    var body: some View {
        // yours is this app's member (a server's call identity may not say it)
        let member = (isMe ? client.me ?? memberId : memberId).flatMap { client.view.member($0) }
        let corner: CGFloat = small ? 12 : 16
        ZStack(alignment: .bottomLeading) {
            RoundedRectangle(cornerRadius: corner, style: .continuous).fill(Color(.secondarySystemBackground))
            if let track = participant.firstCameraVideoTrack, participant.isCameraEnabled() {
                // cut to the tile as a whole: a clip on the video alone left its corners square
                SwiftUIVideoView(track, layoutMode: .fill)
            } else {
                Avatar(member: member, size: small ? 36 : 64).frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            HStack(spacing: 4) {
                if !participant.isMicrophoneEnabled() { Image(systemName: "mic.slash.fill").font(.caption2) }
                Text(verbatim: isMe ? String(localized: "You") : (member?.name ?? participant.name.flatMap { $0.isEmpty ? nil : $0 } ?? String(localized: "Guest"))).font(small ? .caption2.weight(.medium) : .caption.weight(.medium)).lineLimit(1)
            }
            .padding(.horizontal, small ? 6 : 8)
            .padding(.vertical, small ? 2 : 4)
            .background(.ultraThinMaterial, in: Capsule())
            .padding(small ? 4 : 8)
        }
        .clipShape(RoundedRectangle(cornerRadius: corner, style: .continuous))
        .overlay(alignment: .topLeading) {
            if hand {
                Text("\u{270B}")
                    .font(.system(size: small ? 14 : 20))
                    .frame(width: small ? 24 : 34, height: small ? 24 : 34)
                    .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(.white))
                    .padding(small ? 4 : 8)
                    .accessibilityLabel("Hand raised")
            }
        }
        .overlay {
            // each reaction rises from the bottom and fades
            GeometryReader { geo in
                TimelineView(.animation(paused: reactions.isEmpty)) { tl in
                    ForEach(Array(reactions.enumerated()), id: \.element.id) { n, r in
                        let t = min(1, tl.date.timeIntervalSince(r.at) / HuddleSignals.reactionSeconds)
                        Text(r.emoji)
                            .font(.system(size: small ? 24 : 36))
                            .position(
                                x: geo.size.width / 2 + [0, -28, 28][n % 3] * (small ? 0.5 : 1),
                                y: geo.size.height * (0.8 - 0.6 * t)
                            )
                            .opacity(t > 0.7 ? (1 - t) / 0.3 : 1)
                    }
                }
            }
            .allowsHitTesting(false)
        }
        .aspectRatio(small ? 1 : 3 / 4, contentMode: .fit)
        .overlay(
            RoundedRectangle(cornerRadius: corner, style: .continuous)
                .strokeBorder(Color.wbAccent, lineWidth: participant.isSpeaking ? (small ? 2 : 3) : 0)
        )
        .animation(.easeOut(duration: 0.15), value: participant.isSpeaking)
    }

    /// The server names people "<member>-<device>" (call_token in server/src/lib.rs).
    var memberId: UInt64? {
        participant.identity.flatMap { CallAPI.member(inIdentity: $0.stringValue) }
    }
}

private struct CallButton: View {
    let icon: String
    let label: String
    let on: Bool
    var tint: Color = .primary
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: 6) {
                Image(systemName: icon)
                    .font(.system(size: 22, weight: .semibold))
                    .frame(width: 60, height: 60)
                    .foregroundStyle(tint == .red ? .white : (on ? Color(.systemBackground) : .primary))
                    .background(Circle().fill(tint == .red ? Color.red : (on ? Color.primary : Color(.secondarySystemFill))))
                Text(label).font(.caption).foregroundStyle(.secondary)
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

/// A smaller round button (hand, reactions, the other camera).
private struct SmallCallButton: View {
    let icon: String
    let label: String
    let on: Bool
    /// The colour it fills with when on (the record button's red).
    var tint: Color = .primary
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 18, weight: .semibold))
                .frame(width: 48, height: 48)
                .foregroundStyle(on ? (tint == .primary ? Color(.systemBackground) : .white) : .primary)
                .background(Circle().fill(on ? tint : Color(.secondarySystemFill)))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

/// Under the huddle's name: "Recording" with a red dot while the server
/// records it, then "Writing meeting notes…" until the notes are posted
/// in the conversation (huddle_status).
private struct RecordingLine: View {
    @Environment(SyncClient.self) private var client
    @Environment(CallManager.self) private var calls
    let channel: UInt64?

    var body: some View {
        if calls.phase == .inCall && calls.record.recording {
            HStack(spacing: 5) {
                Circle().fill(.red).frame(width: 7, height: 7)
                Text("Recording")
            }
            .font(.caption.weight(.semibold))
            .foregroundStyle(.red)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("huddleRecording")
        } else if let ch = channel, HuddleRecord.writingNotes(client.data, channel: ch) {
            Text("Writing meeting notes…")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("huddleWritingNotes")
        }
    }
}

/// The system's picker of where the call's sound plays.
private struct AudioRoutePicker: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView {
        let v = AVRoutePickerView()
        v.prioritizesVideoDevices = false
        v.tintColor = .label
        v.activeTintColor = .systemBlue
        return v
    }

    func updateUIView(_ v: AVRoutePickerView, context: Context) {}
}

/// A slim bar over the tabs while a huddle is going and its screen is
/// hidden; it says when someone shares a screen.
struct OngoingCallBar: View {
    @Environment(SyncClient.self) private var client
    @Environment(CallManager.self) private var calls
    @Environment(Windows.self) private var windows
    @Environment(Nav.self) private var nav
    /// Whether the huddle screen is in sight in this window (by default:
    /// whether it is open; an iPad's window may have it in another window).
    var onView: Bool?

    var body: some View {
        if calls.phase == .inCall && !(onView ?? calls.showCall) {
            Button {
                windows.key = nav
                calls.showCall = true
            } label: {
                HStack(spacing: 8) {
                    if let s = calls.screens.first {
                        Image(systemName: "rectangle.inset.filled.and.person.filled")
                        Text("\(screenLabel(s, client: client)) · tap to view").lineLimit(1)
                    } else {
                        Image(systemName: "waveform")
                        Text("Huddle in progress · tap to return").lineLimit(1)
                    }
                    Spacer()
                }
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.white)
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
                .background(Color.wbAccent)
            }
            .buttonStyle(.plain)
        }
    }
}
