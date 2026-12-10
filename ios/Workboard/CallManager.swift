// Huddles (voice, then video) through LiveKit. The app asks workboard-server
// for a join token over the open WebSocket (call_join -> call_token, the same
// as the Mac app) and joins the conversation's room. A server without LiveKit
// turns that down; then the app makes the Mac app's link call instead: a
// "Started a call" message with a Jitsi link, opened in Safari.
//
// A huddle is also reported to CallKit (CallKit.swift), so it shows in the
// system call UI and on the lock screen; mute and leave go through CallKit
// then, and work from either side.
//
// Raised hands and reactions go between the people in the call as small
// data messages, the same as the Mac app's (HuddleSignal in WorkboardKit).
//
// Shared screens: someone's shared screen arrives as its own video (LiveKit
// source screen_share) and shows large on the huddle screen with their name
// (`screens`, laid out by HuddleScreens). LiveKit's adaptive stream asks the
// server for the layer that fits how large each video is drawn, as the Mac
// app does.
//
// Sharing your own screen shares the whole iPhone, other apps included,
// through the WorkboardBroadcast extension (ReplayKit): Share screen opens
// iOS's broadcast sheet, and once the broadcast starts LiveKit publishes its
// frames as this huddle's screen share, with the Mac's screen settings. Stop
// sharing, iOS's red status bar button, or leaving the huddle ends it.
// (On iOS 27 LiveKit would rather capture with ScreenCaptureKit in the app;
// that stops when the app goes to the background unless the app has a
// background mode for it, so the extension is used on every iOS version.)

import LiveKit
import SwiftUI
import WorkboardKit

@MainActor
@Observable
final class CallManager {
    enum Phase: Equatable {
        case idle
        case joining
        case inCall
        /// why, in the phone's language (or the server's own words)
        case failed(String)
    }

    private(set) var phase: Phase = .idle
    private(set) var channel: UInt64?
    private(set) var micOn = true
    private(set) var cameraOn = false
    /// Your hand is up.
    private(set) var handUp = false
    /// Everyone's hands and the reactions showing (yours under HuddleSignals.me).
    private(set) var signals = HuddleSignals()
    /// The others' shared screens, in the order they show (HuddleScreens).
    private(set) var screens: [SharedScreen] = []
    /// Your screen is being shared (published).
    private(set) var sharingScreen = false
    /// Recording the huddle into AI meeting notes: whether the server can,
    /// whether its recorder is in the call (HuddleRecord.swift).
    private(set) var record = RecordState()
    /// The LiveKit room; replaced for every call.
    private(set) var room = Room(roomOptions: CallManager.roomOptions)
    var showCall = false

    var isActive: Bool { phase == .joining || phase == .inCall }

    @ObservationIgnored private let callKit = CallKitController()
    /// The connection the huddle is told to (`SyncClient.callIn`).
    @ObservationIgnored private weak var client: SyncClient?
    /// The huddle on the Lock Screen and in the Dynamic Island.
    @ObservationIgnored private let live = HuddleLiveActivity()
    /// Its title, for the Live Activity.
    @ObservationIgnored private var title = ""
    @ObservationIgnored private var watcher: RoomWatcher?
    /// Counts join attempts. Leave (or a dismissed failure) moves it on, so
    /// a `start` still waiting on the server, CallKit or LiveKit sees it was
    /// left and stops instead of joining the call anyway.
    @ObservationIgnored private var attempt = 0
    /// Tells `refreshScreens` when a shared screen's size becomes known or changes.
    @ObservationIgnored private lazy var sizes = TrackSizes { [weak self] in self?.refreshScreens() }

    /// How huddles receive and send video. Receiving: adaptive stream (the
    /// server sends each video at the size it is drawn, and none while it
    /// isn't seen), as the Mac app asks for the layer that fits each picture.
    /// Sending: dynacast (layers nobody watches stop), and your screen the
    /// way the Mac sends one (crates/wb-voice/src/quality.rs): up to 1920
    /// on its long side at 10 frames a second and 2.5 Mbps, with a
    /// 960-wide layer at 5 for small views. LiveKit keeps a shared screen's
    /// resolution and drops frames when the network is short, as the Mac does.
    static let roomOptions = RoomOptions(
        defaultScreenShareCaptureOptions: ScreenShareCaptureOptions(
            dimensions: Dimensions(width: 1920, height: 1080),
            fps: 10,
            useBroadcastExtension: true,
            useScreenCaptureKit: false
        ),
        defaultVideoPublishOptions: VideoPublishOptions(
            screenShareEncoding: VideoEncoding(maxBitrate: 2_500_000, maxFps: 10),
            screenShareSimulcastLayers: [
                VideoParameters(dimensions: Dimensions(width: 960, height: 540), encoding: VideoEncoding(maxBitrate: 400_000, maxFps: 5)),
            ]
        ),
        adaptiveStream: true,
        dynacast: true
    )

    init() {
        callKit.actions = self
        HuddleLiveActivity.endLeftovers()
        HuddleControls.shared.toggleMute = { [weak self] in await self?.toggleMic() }
        HuddleControls.shared.leave = { [weak self] in await self?.leave() }
        VoiceRecorder.shared.callActive = { [weak self] in self?.isActive ?? false }
    }

    /// People in the call, me included (not the meeting-notes recorder).
    private var people: Int {
        1 + room.remoteParticipants.values.filter { !HuddleRecord.isRecorder($0.identity?.stringValue ?? "") }.count
    }

    /// The Live Activity follows who is in the call and my microphone.
    private func refreshLive() {
        guard phase == .inCall else { return }
        live.update(people: people, muted: !micOn)
    }

    /// Start or join the huddle in a channel. `announce` posts the Mac
    /// app's "Started a huddle" card once in (not when joining from one).
    /// Returns a link to open when the server has no huddles and a link call
    /// was posted instead.
    func start(channel ch: UInt64, client: SyncClient, video: Bool = false, announce: Bool = true) async -> URL? {
        if isActive {
            showCall = true
            return nil
        }
        // a voice message being recorded stops now, before the huddle
        // takes the microphone and the audio session
        VoiceRecorder.shared.yieldToCall()
        attempt += 1
        let mine = attempt
        // false once Leave was pressed while joining (or another join began)
        func current() -> Bool { attempt == mine && phase == .joining && channel == ch }
        channel = ch
        self.client = client
        phase = .joining
        showCall = true
        cameraOn = video
        let grant: CallGrant
        do {
            grant = try await client.requestCall(channel: ch)
        } catch where !current() {
            return nil
        } catch CallError.notAvailable {
            showCall = false
            phase = .idle
            channel = nil
            let link = CallAPI.linkCall()
            client.edit { d, me in Edits.postCall(&d, channel: ch, link: link, me: me, id: client.newId(), ts: nowTs()) }
            return URL(string: link)
        } catch CallError.denied(let why) {
            phase = .failed(why)
            return nil
        } catch CallError.offline {
            phase = .failed(String(localized: "Huddles need the connection to the server. Try again when you're back online."))
            return nil
        } catch {
            phase = .failed(String(localized: "The server didn't answer, so the huddle didn't start. Try again in a moment."))
            return nil
        }
        let title = client.view.channels.first { $0.id == ch }.map { client.view.title(of: $0, me: client.me ?? 0) } ?? String(localized: "Huddle")
        self.title = client.view.channels.first { $0.id == ch && $0.kind != .direct } != nil ? "# \(title)" : title
        record = RecordState(canRecord: grant.record)
        guard current() else { return nil }
        // the camera as it is now: it may have been turned off (or on)
        // while the server answered
        let viaCallKit = await callKit.start(title: title, channel: ch, video: cameraOn)
        guard current() else {
            if viaCallKit { callKit.reportEnded(failed: false) }
            return nil
        }
        // and again in case it changed while CallKit took the call
        if viaCallKit { callKit.reportVideo(cameraOn) }
        do {
            let r = Room(roomOptions: Self.roomOptions)
            room = r
            let w = RoomWatcher { [weak self, weak r] error in
                guard let self, let r, r === self.room else { return }
                self.dropped(error)
            } onSignal: { [weak self, weak r] signal, who in
                guard let self, let r, r === self.room else { return }
                self.signals.take(signal, from: who)
            } onJoin: { [weak self, weak r] who in
                guard let self, let r, r === self.room else { return }
                self.refreshRecorder()
                self.refreshLive()
                // someone new hears from you that your hand is up
                if self.handUp { Task { await self.send(.hand(true), to: [who]) } }
            } onLeave: { [weak self, weak r] who in
                guard let self, let r, r === self.room else { return }
                self.signals.left(who)
                self.refreshScreens()
                self.refreshRecorder()
                self.refreshLive()
            } onTracks: { [weak self, weak r] in
                guard let self, let r, r === self.room else { return }
                self.refreshScreens()
            }
            watcher = w
            r.add(delegate: w)
            try await r.connect(url: grant.url, token: grant.token)
            guard current() else {
                // left while connecting: out again, before the mic goes on
                await r.disconnect()
                if viaCallKit { callKit.reportEnded(failed: false) }
                return nil
            }
            phase = .inCall
            callKit.reportConnected()
            // joining a huddle already going on: no second card, which would
            // ring everyone in the conversation again
            let going = !client.huddleMembers(in: ch).isEmpty
            client.callIn(ch)
            live.start(channel: ch, title: self.title, people: people, muted: !micOn)
            if announce && !going {
                client.edit { d, me in Edits.postHuddle(&d, channel: ch, me: me, id: client.newId(), ts: nowTs()) }
            }
            try? await r.localParticipant.setMicrophone(enabled: micOn)
            guard attempt == mine, phase == .inCall else { return nil }
            // the Video button as it is now, not as the huddle was started:
            // turned off while joining, the camera stays off
            if cameraOn { try? await r.localParticipant.setCamera(enabled: true) }
            guard attempt == mine, phase == .inCall else { return nil }
            // someone may already be sharing, or recording
            refreshScreens()
            refreshRecorder()
        } catch {
            guard current() else {
                if viaCallKit { callKit.reportEnded(failed: false) }
                return nil
            }
            if viaCallKit { callKit.reportEnded(failed: true) }
            phase = .failed(String(localized: "Couldn't join the huddle. Is the call server running? (\(error.localizedDescription))"))
        }
        return nil
    }

    /// The mute button: through CallKit when the huddle is reported there,
    /// so the system call UI shows the same.
    func toggleMic() async {
        let on = !micOn
        if callKit.isActive, await callKit.requestMic(on: on) { return }
        await applyMic(on)
    }

    private func applyMic(_ on: Bool) async {
        micOn = on
        refreshLive()
        if phase == .inCall { try? await room.localParticipant.setMicrophone(enabled: on) }
    }

    func toggleCamera() async {
        cameraOn.toggle()
        callKit.reportVideo(cameraOn)
        if phase == .inCall { try? await room.localParticipant.setCamera(enabled: cameraOn) }
    }

    func toggleHand() async {
        handUp.toggle()
        signals.take(.hand(handUp), from: HuddleSignals.me)
        await send(.hand(handUp))
    }

    /// Send a reaction; it shows over your own tile at once.
    func react(_ emoji: String) async {
        signals.take(.react(emoji), from: HuddleSignals.me)
        await send(.react(emoji))
    }

    /// The front or back camera.
    func flipCamera() async {
        guard let track = room.localParticipant.firstCameraVideoTrack as? LocalVideoTrack,
              let camera = track.capturer as? CameraCapturer else { return }
        _ = try? await camera.switchCameraPosition()
    }

    /// Share screen opens iOS's broadcast sheet with Workboard chosen; Stop
    /// sharing ends the broadcast, and LiveKit takes the screen off the
    /// huddle when it ends.
    func toggleScreenShare() {
        guard phase == .inCall else { return }
        if sharingScreen || BroadcastManager.shared.isBroadcasting {
            BroadcastManager.shared.requestStop()
        } else {
            BroadcastManager.shared.requestActivation()
        }
    }

    /// The others' shared screens there are now (subscribed, and not paused
    /// by their sharer), and whether yours is shared.
    func refreshScreens() {
        guard phase == .inCall else { return }
        let mine = room.localParticipant.isScreenShareEnabled()
        if mine != sharingScreen { sharingScreen = mine }
        var found: [String: SharedScreen] = [:]
        for p in room.remoteParticipants.values {
            guard let id = p.identity?.stringValue else { continue }
            for pub in p.videoTracks where pub.source == .screenShareVideo && !pub.isMuted {
                guard let track = pub.track as? VideoTrack else { continue }
                track.add(delegate: sizes)
                let d = track.dimensions ?? pub.dimensions
                found[id] = SharedScreen(owner: id, name: p.name, track: track, aspect: HuddleScreens.aspect(width: d?.width, height: d?.height))
            }
        }
        let next = HuddleScreens.order(Array(found.keys)).compactMap { found[$0] }
        if next != screens { screens = next }
    }

    /// Record / Stop recording (huddle_record): the server's recorder joins
    /// or leaves; until it does the button shows as pressed, for a while.
    func toggleRecord(client: SyncClient) {
        guard phase == .inCall, let ch = channel else { return }
        let on = !record.isOn
        guard client.recordHuddle(channel: ch, on: on, lang: HuddleRecord.lang(Locale.preferredLanguages)) else { return }
        record.press(on)
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(HuddleRecord.waitSeconds))
            self?.record.tick()
        }
    }

    /// The server's recorder in the call or not (it isn't a person: the
    /// huddle shows Recording while it is there).
    func refreshRecorder() {
        guard phase == .inCall else { return }
        record.heard(identities: room.remoteParticipants.values.compactMap { $0.identity?.stringValue })
    }

    /// Reactions that have finished showing go.
    func pruneReactions() {
        signals.prune()
    }

    private func send(_ signal: HuddleSignal, to: [Participant.Identity] = []) async {
        guard phase == .inCall else { return }
        let options = DataPublishOptions(destinationIdentities: to, topic: HuddleSignal.topic, reliable: true)
        try? await room.localParticipant.publish(data: signal.data, options: options)
    }

    /// Leave: through CallKit when the huddle is reported there.
    func leave() async {
        if callKit.isActive, await callKit.requestEnd() { return }
        await hangUp()
    }

    /// The app is leaving this huddle's workspace for another one: out of
    /// the huddle, and a join still on its way stops at once (it would tell
    /// the next workspace's server this phone is in a conversation of this one).
    func workspaceLeft() {
        guard phase != .idle else { return }
        attempt += 1
        if case .failed = phase {
            dismissFailure()
            return
        }
        Task { await leave() }
    }

    /// The room went away without Leave (server gone, network lost).
    private func dropped(_ error: LiveKitError?) {
        guard phase == .inCall else { return }
        callKit.reportEnded(failed: error != nil)
        client?.callIn(nil)
        live.end()
        channel = nil
        cameraOn = false
        micOn = true
        handUp = false
        signals = HuddleSignals()
        screens = []
        record = RecordState()
        stopSharing()
        if error?.type == .duplicateIdentity {
            // a person is in a huddle from one device at a time
            // (wb_net::call_identity): the one that joined last stays
            phase = .failed(String(localized: "You joined this huddle on another device."))
        } else if error != nil {
            phase = .failed(String(localized: "The huddle was cut off. Check the connection and join again."))
        } else {
            phase = .idle
            showCall = false
        }
    }

    private func hangUp() async {
        let r = room
        attempt += 1
        if phase == .inCall { client?.callIn(nil) }
        live.end()
        phase = .idle
        channel = nil
        showCall = false
        cameraOn = false
        micOn = true
        handUp = false
        signals = HuddleSignals()
        screens = []
        record = RecordState()
        stopSharing()
        await r.disconnect()
    }

    /// The huddle is over: a running screen broadcast has nowhere to go.
    private func stopSharing() {
        if sharingScreen || BroadcastManager.shared.isBroadcasting {
            BroadcastManager.shared.requestStop()
        }
        sharingScreen = false
    }

    func dismissFailure() {
        if case .failed = phase {
            attempt += 1
            phase = .idle
            channel = nil
            showCall = false
        }
    }
}

extension CallManager: CallKitActions {
    func callKitEnded() async { await hangUp() }
    func callKitSetMic(on: Bool) async { await applyMic(on) }
}

/// Someone else's shared screen in the huddle.
struct SharedScreen: Identifiable, Equatable {
    /// Their LiveKit identity ("<member>", "<member>-<device>" from servers before).
    let owner: String
    /// The name LiveKit has for them, when they aren't a member here.
    let name: String?
    let track: VideoTrack
    /// Height over width (HuddleScreens.aspect).
    let aspect: Double

    var id: String { HuddleScreens.key(owner) }
    var member: UInt64? { CallAPI.member(inIdentity: owner) }

    static func == (a: SharedScreen, b: SharedScreen) -> Bool {
        a.owner == b.owner && a.track === b.track && a.aspect == b.aspect && a.name == b.name
    }
}

/// Calls back (on the main actor) when a video's size becomes known or changes.
final class TrackSizes: TrackDelegate, @unchecked Sendable {
    let changed: @MainActor () -> Void

    init(changed: @escaping @MainActor () -> Void) {
        self.changed = changed
    }

    func track(_ track: VideoTrack, didUpdateDimensions dimensions: Dimensions?) {
        Task { @MainActor in self.changed() }
    }
}

/// Tells the manager when a room disconnects, when a hand or reaction
/// message comes, when someone joins or leaves, and when videos come and go
/// (`onTracks`: a shared screen may have started or ended).
final class RoomWatcher: RoomDelegate, @unchecked Sendable {
    let onDisconnect: @MainActor (LiveKitError?) -> Void
    let onSignal: @MainActor (HuddleSignal, String) -> Void
    let onJoin: @MainActor (Participant.Identity) -> Void
    let onLeave: @MainActor (String) -> Void
    let onTracks: @MainActor () -> Void

    init(
        onDisconnect: @escaping @MainActor (LiveKitError?) -> Void,
        onSignal: @escaping @MainActor (HuddleSignal, String) -> Void,
        onJoin: @escaping @MainActor (Participant.Identity) -> Void,
        onLeave: @escaping @MainActor (String) -> Void,
        onTracks: @escaping @MainActor () -> Void
    ) {
        self.onDisconnect = onDisconnect
        self.onSignal = onSignal
        self.onJoin = onJoin
        self.onLeave = onLeave
        self.onTracks = onTracks
    }

    private func tracksChanged() {
        Task { @MainActor in self.onTracks() }
    }

    func room(_ room: Room, participant: RemoteParticipant, didSubscribeTrack publication: RemoteTrackPublication) { tracksChanged() }
    func room(_ room: Room, participant: RemoteParticipant, didUnsubscribeTrack publication: RemoteTrackPublication) { tracksChanged() }
    func room(_ room: Room, participant: RemoteParticipant, didUnpublishTrack publication: RemoteTrackPublication) { tracksChanged() }
    func room(_ room: Room, participant: LocalParticipant, didPublishTrack publication: LocalTrackPublication) { tracksChanged() }
    func room(_ room: Room, participant: LocalParticipant, didUnpublishTrack publication: LocalTrackPublication) { tracksChanged() }
    func room(_ room: Room, participant: Participant, trackPublication: TrackPublication, didUpdateIsMuted isMuted: Bool) { tracksChanged() }

    func room(_ room: Room, didDisconnectWithError error: LiveKitError?) {
        Task { @MainActor in self.onDisconnect(error) }
    }

    func room(_ room: Room, participant: RemoteParticipant?, didReceiveData data: Data, forTopic topic: String, encryptionType: EncryptionType) {
        guard topic == HuddleSignal.topic, let who = participant?.identity?.stringValue, let signal = HuddleSignal(data: data) else { return }
        Task { @MainActor in self.onSignal(signal, who) }
    }

    func room(_ room: Room, participantDidConnect participant: RemoteParticipant) {
        guard let who = participant.identity else { return }
        Task { @MainActor in self.onJoin(who) }
    }

    func room(_ room: Room, participantDidDisconnect participant: RemoteParticipant) {
        guard let who = participant.identity?.stringValue else { return }
        Task { @MainActor in self.onLeave(who) }
    }
}
