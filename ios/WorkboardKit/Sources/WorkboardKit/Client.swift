// The connection to workboard-server and the workspace copy kept on this
// device.
//
// The copy is a raw JSON tree (see JSON.swift). On `welcome` and `update` the
// server's snapshot is merged into it with Sync.merge, the same way the Mac
// app merges a teammate's copy, so a local edit that has not reached the
// server yet is kept until it does.
//
// Edits work offline too: each one changes the tree and stamps it; while
// connected the whole copy is pushed shortly after, and after a reconnect
// the copy goes up right after `welcome`. Every stamp made here is remembered
// as "waiting" until a snapshot from the server carries it (or something
// newer), which is how the app can say "3 changes waiting".
//
// Signing in: hello carries the device token saved for this server address
// (Keychain). When the server refuses with error code "auth" (a new device,
// a token it no longer knows, access removed) it closes the connection and
// the app shows the sign-in screen with the server's message. Each sign-in
// attempt (email + password, invite code + new password, reset code + new
// password) is a fresh connection whose hello carries it; the welcome then
// brings a new token to keep and the account email, if any.

import Foundation
import Observation

public enum ConnectionState: Equatable, Sendable {
    /// No server address yet, or disconnected on purpose.
    case idle
    case connecting
    case connected
    /// The server refused to sign this device in (error code "auth").
    case signIn
    /// Lost the server; the next try is at `retryAt`.
    case waiting(retryAt: Date, attempt: Int)

    public var isConnected: Bool { self == .connected }
}

/// What this device remembers between launches (never shared).
public struct DeviceSettings: Codable, Equatable, Sendable {
    public var server: String = ""
    public var device: String = UUID().uuidString.lowercased()
    public var tag: UInt64?
    public var lastId: UInt64 = 0
    /// Who I am in the workspace: chosen by hand (phase 1) or given by the
    /// server with the sign-in (phase 2).
    public var me: UInt64?
    public var meFromServer = false
    /// Stamps and tombstones made here that the server has not shown back yet.
    public var waitingStamps: [UInt64: Int64] = [:]
    public var waitingTombs: [UInt64: Int64] = [:]
    /// The APNs device token, sent to the server after every welcome.
    public var pushToken: String?
    public var pushEnv = "development"
    /// The account email for `me` on this server (nil: no password set yet).
    public var accountEmail: String?
    /// The role the server gave ("member", "admin", "owner").
    public var role: String?
    /// The server the push token was last sent to (the registration a
    /// sign-out or a server switch takes back).
    public var pushSentTo: String?
    /// Servers that still have to be told to stop notifying this device
    /// (they couldn't be reached at sign-out); their device tokens wait in
    /// the token store under `SyncClient.unregisterKey`.
    public var pushUnregister: [String] = []
    /// Who deleted the items in this iPhone's Trash: someone else signing
    /// in here doesn't get to see or restore them.
    public var trashOwner: UInt64?
    /// Whose copy of the workspace this is: it holds that person's own
    /// things (AI chats only they see, read positions, stars, the Inbox,
    /// notification choices), so someone else signing in here doesn't get it.
    public var copyOwner: UInt64?
    /// Files of items restored from Trash still to go back to the server.
    public var reuploads: [String] = []

    public init() {}

    enum CodingKeys: String, CodingKey { case server, device, tag, lastId, me, meFromServer, waitingStamps, waitingTombs, pushToken, pushEnv, accountEmail, role, pushSentTo, pushUnregister, trashOwner, copyOwner, reuploads }

    // every field optional, so settings from an older build still load
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        server = try c.decodeIfPresent(String.self, forKey: .server) ?? ""
        device = try c.decodeIfPresent(String.self, forKey: .device) ?? UUID().uuidString.lowercased()
        tag = try c.decodeIfPresent(UInt64.self, forKey: .tag)
        lastId = try c.decodeIfPresent(UInt64.self, forKey: .lastId) ?? 0
        me = try c.decodeIfPresent(UInt64.self, forKey: .me)
        meFromServer = try c.decodeIfPresent(Bool.self, forKey: .meFromServer) ?? false
        waitingStamps = try c.decodeIfPresent([UInt64: Int64].self, forKey: .waitingStamps) ?? [:]
        waitingTombs = try c.decodeIfPresent([UInt64: Int64].self, forKey: .waitingTombs) ?? [:]
        pushToken = try c.decodeIfPresent(String.self, forKey: .pushToken)
        pushEnv = try c.decodeIfPresent(String.self, forKey: .pushEnv) ?? "development"
        accountEmail = try c.decodeIfPresent(String.self, forKey: .accountEmail)
        role = try c.decodeIfPresent(String.self, forKey: .role)
        pushSentTo = try c.decodeIfPresent(String.self, forKey: .pushSentTo)
        pushUnregister = try c.decodeIfPresent([String].self, forKey: .pushUnregister) ?? []
        trashOwner = try c.decodeIfPresent(UInt64.self, forKey: .trashOwner)
        copyOwner = try c.decodeIfPresent(UInt64.self, forKey: .copyOwner)
        reuploads = try c.decodeIfPresent([String].self, forKey: .reuploads) ?? []
    }
}

/// Files kept in one folder: settings.json and snapshot.json.
public struct Storage: Sendable {
    public let folder: URL

    public init(folder: URL) { self.folder = folder }

    public static var standard: Storage {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return Storage(folder: base.appendingPathComponent("Workboard", isDirectory: true))
    }

    var settingsURL: URL { folder.appendingPathComponent("settings.json") }
    var snapshotURL: URL { folder.appendingPathComponent("snapshot.json") }

    public func loadSettings() -> DeviceSettings {
        guard let d = try? Data(contentsOf: settingsURL), let s = try? JSONDecoder().decode(DeviceSettings.self, from: d) else { return DeviceSettings() }
        return s
    }

    public func save(_ s: DeviceSettings) {
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        if let d = try? JSONEncoder().encode(s) { try? d.write(to: settingsURL, options: .atomic) }
    }

    public func loadSnapshot() -> JSON? {
        guard let d = try? Data(contentsOf: snapshotURL) else { return nil }
        return try? JSON(parsing: d)
    }

    public func save(snapshot: JSON) {
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? snapshot.data().write(to: snapshotURL, options: .atomic)
    }
}

/// Writes snapshot.json on a queue of its own, so encoding the whole
/// workspace and writing it never holds up the screens. One serial queue
/// keeps the writes in order: an older copy can't land after a newer one,
/// and a removal can't be undone by a write that was already on its way.
final class SnapshotWriter: Sendable {
    let storage: Storage
    private let queue = DispatchQueue(label: "workboard.snapshot", qos: .utility)

    init(storage: Storage) { self.storage = storage }

    func write(_ snapshot: JSON) {
        let s = storage
        queue.async { s.save(snapshot: snapshot) }
    }

    /// A copy whose bookkeeping the app keeps apart (Sync+Kept.swift): it
    /// is put back together here, off the main thread.
    func write(_ tree: JSON, meta: SyncMeta) {
        let s = storage
        queue.async { s.save(snapshot: Sync.joined(tree, meta)) }
    }

    func writeAndWait(_ snapshot: JSON) { queue.sync { storage.save(snapshot: snapshot) } }

    func writeAndWait(_ tree: JSON, meta: SyncMeta) { queue.sync { storage.save(snapshot: Sync.joined(tree, meta)) } }

    func remove() { queue.sync { try? FileManager.default.removeItem(at: storage.snapshotURL) } }

    /// Returns once every write asked for so far is on disk.
    func wait() { queue.sync {} }

    /// `f` runs once every write asked for so far is on disk.
    func then(_ f: @escaping @Sendable () -> Void) { queue.async(execute: f) }
}

/// Writes settings.json on a queue of its own. An edit asks for a write
/// and goes on (encoding the waiting marks of many edits took a while on
/// every edit); asks that come quicker than the writes are folded into one
/// write of the newest settings. The other changes still wait for theirs.
/// One serial queue keeps the writes in order.
final class SettingsWriter: @unchecked Sendable {
    let storage: Storage
    private let queue = DispatchQueue(label: "workboard.settings", qos: .userInitiated)
    private let lock = NSLock()
    /// The newest settings not yet handed to a write.
    private var pending: DeviceSettings?

    init(storage: Storage) { self.storage = storage }

    func write(_ s: DeviceSettings) {
        lock.lock()
        let queued = pending != nil
        pending = s
        lock.unlock()
        if !queued { queue.async { self.writePending() } }
    }

    /// Writes `s` before returning (after any write already asked for).
    func writeAndWait(_ s: DeviceSettings) {
        lock.lock()
        pending = s
        lock.unlock()
        queue.sync { writePending() }
    }

    /// Returns once every write asked for so far is on disk.
    func wait() { queue.sync {} }

    private func writePending() {
        lock.lock()
        let s = pending
        pending = nil
        lock.unlock()
        if let s { storage.save(s) }
    }
}

/// Why the sign-in screen is up.
public enum SignInReason: Equatable, Sendable {
    /// The server wants a sign-in and this device had nothing to show.
    case needed
    /// The saved token was refused or access was removed.
    case signedOut
    /// A sign-in attempt was refused.
    case failed
    /// The workspace was deleted from the server; this iPhone's copy is gone.
    case gone
}

/// A set_password request from settings.
public enum AccountRequest: Equatable, Sendable {
    case idle
    case sending
    case done
    case failed(String)
}

/// A chat message or reply from someone else that arrived from the server.
public struct IncomingMessage: Equatable, Sendable {
    public let channel: UInt64
    public let id: UInt64
    /// The message this is a thread reply to.
    public let parent: UInt64?
    public let author: UInt64
    public let text: String
}

@MainActor
@Observable
public final class SyncClient {
    public private(set) var state: ConnectionState = .idle {
        // who is on the pages starts over with each connection (Here.swift)
        didSet { if state.isConnected != oldValue.isConnected { here.pump() } }
    }
    /// This device's copy of the workspace, nil until the first snapshot.
    public internal(set) var data: JSON? {
        didSet { dataRevision &+= 1 }
    }
    /// Bumped on every change to `data` (what the Inbox cache checks).
    @ObservationIgnored public private(set) var dataRevision = 0
    @ObservationIgnored private var inboxCache: (rev: Int, me: UInt64, inputs: Inbox.Inputs, items: [InboxItem])?
    /// Read-only view of `data` for the screens.
    public internal(set) var view: WorkspaceView = .empty
    public internal(set) var rev: Int64 = 0
    public internal(set) var settings: DeviceSettings
    public private(set) var lastError: String?
    /// The sign-in screen is up: set when the server refuses with "auth",
    /// cleared by a welcome. Stays up while a sign-in attempt connects.
    public private(set) var needsSignIn = false
    /// Why (with the server's message, shown as is).
    public private(set) var signInReason: SignInReason?
    public private(set) var signInMessage: String?
    /// A sign-in attempt is on its way.
    public var signingIn: Bool { pendingSignIn != nil }
    /// A request the server turned down (error code "denied"), shown briefly.
    public internal(set) var notice: String?
    /// A task I just completed, with the Labs option Confetti on (shown
    /// briefly; the Mac shows a toast).
    public var celebration: Celebration?
    public internal(set) var accountRequest: AccountRequest = .idle
    /// Bumped every time a snapshot from the server is merged in.
    public private(set) var updatesReceived = 0
    /// Bumped every time a copy is pushed.
    public private(set) var pushesSent = 0
    /// Who is connected to the server now (its `presence`), for "@here".
    public internal(set) var online: Set<UInt64> = []
    /// The huddles going on and who is in them (the server's `calls`).
    public internal(set) var calls: [LiveCall] = []
    /// Whether the server has sent `calls` (an older one never does): until
    /// then an empty list doesn't mean that nobody is in a huddle.
    public internal(set) var callsHeard = false
    /// The huddle this phone is in, told to the server (`callIn`).
    @ObservationIgnored var callWant: UInt64?
    /// My messages the server keeps to post later (nil until it answered).
    public internal(set) var scheduled: [ScheduledItem]?
    /// The server's webhooks (owners and admins) and slash commands.
    public internal(set) var hooks: [HookItem] = []
    public internal(set) var commands: [CommandItem] = []
    /// My MCP keys (nil until the server answered; older servers don't).
    public internal(set) var mcpKeys: [McpKeyItem]?
    /// The secret of the MCP key just made, shown until dismissed.
    public var mcpSecret: String?
    /// Everyone's crashes (owners and admins; nil until the server answered;
    /// older servers don't), and the latest reports of those opened.
    public internal(set) var crashes: [CrashGroup]?
    public internal(set) var crashReports: [String: [CrashReport]] = [:]
    /// The workspace's AI: whether the server has one, requests and their
    /// answers, questions of the AI page still coming, the owner's key
    /// (see AI.swift).
    public internal(set) var ai = AiRuntime()
    /// This phone's notification choices as the server wants them (Push.swift).
    @ObservationIgnored public internal(set) var pushPrefs: JSON?
    /// The server keeps my reading state for my other devices (it sent
    /// `mine` on this connection): changes to it go up from now on (Mine.swift).
    @ObservationIgnored var mineOK = false
    /// This iPhone's Trash (personal, never shared; see Trash.swift).
    public internal(set) var trash: [TrashItem] = []
    /// Workspaces kept on this iPhone besides the open one, the one left
    /// most recently first (see Workspaces.swift).
    public internal(set) var savedWorkspaces: [SavedWorkspace] = []

    // owners and admins (see Admin.swift)
    /// Everyone's access, from the server's last `access` (nil: not asked yet).
    public internal(set) var people: [Person]?
    /// The server's backups (owner only; nil: not asked yet).
    public internal(set) var backups: [Backup]?
    /// The newest invite code made here, with where it was emailed.
    public internal(set) var lastInvite: InviteResult?
    /// Requests whose answers are on their way, oldest first, with when
    /// they were sent. The server answers each request on a connection
    /// once, in the order they were sent, so a refusal belongs to the
    /// oldest one (see `settle`). One that waits longer than `askTimeout`
    /// is given up on but stays here, marked, until its late answer comes,
    /// so that answer can't be taken for a later request's.
    var asked: [WaitingAsk] = []
    /// The requests in `asked` still waited for (tests set it to start
    /// from a known list), without those kept only for matching.
    public internal(set) var asks: [PendingAsk] {
        get { asked.filter { !$0.givenUp && !$0.ask.onlyMatches }.map(\.ask) }
        set { asked = newValue.map { WaitingAsk(ask: $0, sent: Date()) } }
    }
    /// Requests given up on whose answers are still owed.
    public var lateAnswersOwed: Int { asked.filter(\.givenUp).count }
    /// Seconds to wait for an answer (longer for invites and restores).
    @ObservationIgnored public var askTimeout: TimeInterval = 15
    /// Access or backup requests on their way.
    public var adminPending: Int { asked.filter { !$0.givenUp && $0.ask.isAdmin }.count }
    /// The last access or backup request the server turned down.
    public internal(set) var adminError: String?
    /// Said after a restore ("Restored the team's workspace to ...").
    public internal(set) var adminNotice: String?
    /// Said when an access or backup request got no answer in time.
    public internal(set) var adminUnconfirmed: String?

    // typing (see Typing.swift)
    /// Who the server says is typing where.
    public internal(set) var typists: [Typist] = []
    /// The conversation (and thread) this iPhone last told the server it's
    /// typing in, and when.
    @ObservationIgnored var typedAt: (channel: UInt64, thread: UInt64?, at: Date)?
    /// Who else is on the page this phone shows, and following them (Here.swift).
    @ObservationIgnored public private(set) lazy var here = HereLive(client: self)

    public var me: UInt64? { settings.me }
    /// Changes made here that the server has not shown back yet.
    public var waitingCount: Int { settings.waitingStamps.count + settings.waitingTombs.count }
    public var hasToken: Bool { !(tokens.token(for: settings.server) ?? "").isEmpty }
    /// Editing needs a copy and a "me"; it is off only while signed out.
    public var canEdit: Bool { data != nil && settings.me != nil && !needsSignIn }

    /// Called with messages from others as they arrive (not on the first load).
    @ObservationIgnored public var onIncoming: ([IncomingMessage]) -> Void = { _ in }
    /// Called after the team's changes came in (each welcome and update).
    @ObservationIgnored public var onUpdate: () -> Void = {}
    /// Called as this iPhone leaves the open workspace for another one
    /// (setServer with a fresh copy): a huddle going on there ends.
    @ObservationIgnored public var onLeavingWorkspace: () -> Void = {}
    /// Whether the changes `onUpdate` was just called for are a welcome's
    /// (what happened while this phone wasn't connected) and the server has
    /// this phone's push token: it pushed the messages among them already
    /// (server/src/push.rs), so they shouldn't notify a second time.
    @ObservationIgnored public private(set) var pushedWhileAway = false
    /// Whether the changes `onUpdate` was just called for are a welcome's:
    /// what happened while this phone wasn't connected. They show as unread
    /// and in the Inbox, so they aren't announced (a call still going on is).
    @ObservationIgnored public private(set) var catchingUp = false

    @ObservationIgnored let storage: Storage
    @ObservationIgnored let tokens: TokenStore
    @ObservationIgnored let session: URLSession
    @ObservationIgnored var socket: URLSessionWebSocketTask?
    @ObservationIgnored private var generation = 0
    @ObservationIgnored private var pushTask: Task<Void, Never>?
    @ObservationIgnored private var pingTask: Task<Void, Never>?
    @ObservationIgnored private var retryTask: Task<Void, Never>?
    /// Waits for the answer to the ping `cameBack` sent.
    @ObservationIgnored private var comebackTask: Task<Void, Never>?
    @ObservationIgnored private var lastHeard = Date()
    @ObservationIgnored private var attempt = 0
    @ObservationIgnored private var pendingSignIn: SignInRequest?
    /// Requests made while reconnecting, sent after the next welcome
    /// (`request`); dropped when the connection is ended on purpose or the
    /// server wants a sign-in.
    @ObservationIgnored var queued: [ClientMessage] = []
    /// The claim on its way is for a workspace made in Settings (open here
    /// already): a lost connection tries it again instead of showing the
    /// sign-in screen (the server lets the same device claim again).
    @ObservationIgnored var claimingNew = false
    /// People invited into a workspace made here, whose invite codes are
    /// asked for once the server lists them (send_auto_invites on the Mac).
    @ObservationIgnored var autoInvites: [(member: UInt64, role: Role)] = []
    /// What the hello on the current connection carried.
    @ObservationIgnored private var helloUsedToken = false
    /// What the server has of this copy, when it takes deltas (wb-net's
    /// session does the same): pushes send only what differs.
    @ObservationIgnored private var summary: SyncSummary?
    @ObservationIgnored private var serverDeltas = false
    /// What the server has sent of the team's copy: `summary` without this
    /// phone's pushes, which may not have reached it when the connection
    /// broke. With `serverRun`, a reconnect asks for only what changed since
    /// (Hello.have).
    @ObservationIgnored private var serverSummary: SyncSummary?
    /// The run of the server (Welcome.epoch) and its address, for
    /// `serverSummary` and `rev`.
    @ObservationIgnored private var serverRun: (epoch: Int64, server: String)?
    /// How far the server's clock is ahead of this iPhone's, in
    /// milliseconds (negative: behind), from the Date of its answer to the
    /// connection; nil until a server said.
    @ObservationIgnored var serverClockAhead: Int64?
    /// call_join requests waiting for the server's answer, by channel.
    /// Huddle requests waiting for the server, per channel; the number tells
    /// each request apart, so a request's own timer ends only that one.
    @ObservationIgnored private var pendingCalls: [UInt64: [(ask: UInt64, cont: CheckedContinuation<CallGrant, Error>)]] = [:]
    @ObservationIgnored private var lastCallAsk: UInt64 = 0
    /// Servers whose push unregister is running now (Push.swift).
    @ObservationIgnored var unregistering: Set<String> = []
    /// Where pictures and videos are kept on this device (tests use their own).
    @ObservationIgnored public var fileCache: URL = FileAPI.defaultCache
    /// The latest re-upload after a restore from Trash (how many files went up).
    @ObservationIgnored var lastReupload: Task<Int, Never>?
    @ObservationIgnored var reuploading: Set<String> = []
    /// How long to wait for a call_token.
    @ObservationIgnored public var callTimeout: TimeInterval = 15

    /// Timings, shortened in tests.
    @ObservationIgnored public var pingInterval: TimeInterval = 30
    @ObservationIgnored public var silenceLimit: TimeInterval = 75
    @ObservationIgnored public var pushDelay: TimeInterval = 0.25
    @ObservationIgnored public var maxRetryDelay: TimeInterval = 30
    /// Coming back to the screen (`cameBack`) checks a connection that has
    /// been quiet longer than this, and gives it `comebackAnswer` to answer.
    @ObservationIgnored public var quietBeforeCheck: TimeInterval = 5
    @ObservationIgnored public var comebackAnswer: TimeInterval = 3
    /// snapshot.json is written this long after the last change, and at
    /// most `saveMaxDelay` after the first one not yet written: each write
    /// encodes the whole workspace, so not on every message that comes in.
    @ObservationIgnored public var saveDelay: TimeInterval = 2
    @ObservationIgnored public var saveMaxDelay: TimeInterval = 15
    /// An edit made offline is only in memory and in the waiting marks
    /// until the copy is written: it is written this soon, so a crash or the
    /// system ending the app doesn't lose it.
    @ObservationIgnored public var offlineSaveDelay: TimeInterval = 0.5
    @ObservationIgnored let snapshots: SnapshotWriter
    @ObservationIgnored let settingsWriter: SettingsWriter
    /// The bookkeeping of `data`, kept parsed: `data` holds only its shared
    /// parts, written back entry by entry as they change (Sync+Kept.swift).
    @ObservationIgnored var syncMeta = SyncMeta()
    /// Fingerprints of `data` and of the copy last pushed, kept between
    /// changes (Sync+Cache.swift).
    @ObservationIgnored var prints = FingerprintCache()
    @ObservationIgnored var outPrints = FingerprintCache()
    /// The tasks as the last edit left them, every activity line with its
    /// id: the next edit gives ids only to tasks that differ from these.
    @ObservationIgnored var filledTasks: [JSON]?
    /// The copy `view` was made from (nil: `view` wasn't made from a copy).
    @ObservationIgnored var viewSource: JSON?
    /// The message being handled, merged off the main thread already.
    @ObservationIgnored private var premerged: Premerged?
    /// The view of a copy made off the main thread, for the next refresh().
    @ObservationIgnored private var premadeView: (source: JSON, view: WorkspaceView)?
    @ObservationIgnored private var saveTask: Task<Void, Never>?
    /// When the oldest change not yet on disk was made (nil: all saved).
    @ObservationIgnored private var firstUnsaved: Date? {
        didSet { if firstUnsaved == nil { saveBy = nil } }
    }
    /// The copy must be on disk by then (an offline edit), whatever comes after.
    @ObservationIgnored private var saveBy: Date?

    /// The saved copy is being read (`openSaved`): screens wait, and the
    /// connection starts once it is open.
    public private(set) var opening = false
    @ObservationIgnored private var connectWhenOpen = false

    /// `openLater`: don't read the saved copy here but in `openSaved`, off
    /// the main thread, so the app's first screen doesn't wait for it.
    public init(storage: Storage = .standard, tokens: TokenStore = KeychainTokenStore(), openLater: Bool = false) {
        self.storage = storage
        self.snapshots = SnapshotWriter(storage: storage)
        self.settingsWriter = SettingsWriter(storage: storage)
        self.tokens = tokens
        self.settings = storage.loadSettings()
        let cfg = URLSessionConfiguration.default
        cfg.waitsForConnectivity = false
        cfg.timeoutIntervalForRequest = 15
        self.session = URLSession(configuration: cfg)
        if openLater {
            opening = true
        } else if let snap = storage.loadSnapshot() {
            let (tree, meta) = Self.opened(snap)
            self.syncMeta = meta
            self.data = tree
            self.view = WorkspaceView(tree)
            self.viewSource = tree
        }
        if !openLater { dropLostWaiting() }
        self.trash = storage.loadTrash()
        self.savedWorkspaces = storage.loadSaved()
        // a Trash from an older build belongs to whoever is signed in now
        if !trash.isEmpty, settings.trashOwner == nil { settings.trashOwner = settings.me }
        // a copy from an older build belongs to whoever is signed in now
        if settings.copyOwner == nil { settings.copyOwner = settings.me }
        saveSettings()
    }

    /// Read the saved copy off the main thread (with `openLater`), with
    /// its fingerprints worked out ahead of the first edit; then connect,
    /// if that was asked for meanwhile.
    public func openSaved() async {
        guard opening else { return }
        let s = storage
        let server = settings.server
        let opened = await Task.detached(priority: .userInitiated) { () -> (JSON, SyncMeta, FingerprintCache, WorkspaceView)? in
            guard let snap = s.loadSnapshot() else { return nil }
            let (tree, meta) = SyncClient.opened(snap)
            let prints = FingerprintCache()
            prints.update(tree)
            return (tree, meta, prints, WorkspaceView(tree))
        }.value
        // (an invite link may have switched servers meanwhile: that copy
        // was put aside, not this one's to open)
        if let (tree, meta, warm, v) = opened, data == nil, settings.server == server {
            syncMeta = meta
            prints = warm
            data = tree
            view = v
            viewSource = tree
        }
        if settings.server == server { dropLostWaiting() }
        opening = false
        trimFiles()
        if connectWhenOpen {
            connectWhenOpen = false
            connect()
        }
        onUpdate()
    }

    /// A saved copy made ready to open, taken apart: the copy with the
    /// shared parts of its bookkeeping, and all of the bookkeeping parsed.
    nonisolated static func opened(_ saved: JSON) -> (JSON, SyncMeta) {
        Sync.split(prepared(saved))
    }

    /// Open this copy (nil: none), with its bookkeeping taken apart.
    func setCopy(_ whole: JSON?) {
        prints.reset()
        outPrints.reset()
        guard let whole else {
            syncMeta = SyncMeta()
            data = nil
            return
        }
        let (tree, meta) = Sync.split(whole)
        syncMeta = meta
        data = tree
    }

    nonisolated static func prepared(_ saved: JSON) -> JSON {
        var snap = saved
        // a copy saved by an older build: give activity lines their ids
        // and take today's fingerprints as the baseline (every edit made
        // here was stamped when it was made), so nothing reads as edited
        let filledActivity = Sync.fillActivityIds(&snap)
        let filledGoals = Sync.fillGoalIds(&snap)
        let filled = Sync.fillBoardIds(&snap) || filledActivity || filledGoals
        let old = SyncMeta(of: snap)
        var meta = old
        if old.v == 1 {
            // fingerprints from before fields at their default were left
            // out of the file: the new shape alone isn't an edit
            Sync.carryHashes(&meta, legacy: Sync.legacyShape(snap), current: snap)
        }
        if filled || old.v < 1 || (old.fieldHashes.isEmpty && !old.hashes.isEmpty) {
            meta.hashes = Sync.fingerprints(snap)
            meta.fieldHashes = Sync.partHashes(snap)
            meta.valueHashes = Sync.valueHashes(snap)
            meta.v = max(meta.v, 1)
        }
        // Slack matches (any shared map entry) an older build kept but
        // never fingerprinted: as they are now, not set by the next edit
        Sync.fillValueHashes(&meta, snap)
        // where everything sits now, so the next move is noticed
        if meta.parents.isEmpty { meta.parents = Sync.parentsOf(snap) }
        if meta != old { snap.set("extra.sync", meta.json) }
        return snap
    }

    // MARK: settings

    /// Whether moving to `address` means leaving for a different server
    /// (and so starting from a fresh copy of that server's workspace).
    public func isDifferentServer(_ address: String) -> Bool {
        let a = address.trimmed
        return !settings.server.isEmpty && !a.isEmpty && !ServerAddress.same(a, settings.server)
    }

    /// Use another server address. `freshCopy` leaves this device's copy of
    /// the workspace (and edits still waiting) behind, so one workspace is
    /// never merged into another; by default that happens whenever the
    /// address points at a different server than before (the same server
    /// typed another way keeps the copy). The copy left behind is kept on
    /// this iPhone to come back to (`savedWorkspaces`), and a workspace kept
    /// that way for the new address opens as it was left.
    public func setServer(_ address: String, freshCopy: Bool? = nil) {
        let a = address.trimmed
        guard a != settings.server else { return }
        let different = isDifferentServer(a)
        let freshCopy = freshCopy ?? different
        if freshCopy {
            // what that workspace's server said on its connection, and its
            // huddle, aren't the next one's
            onLeavingWorkspace()
            forgetServerState()
        }
        // a workspace kept on this iPhone keeps sending it notifications;
        // one that isn't kept (or the same one typed another way) stops
        let kept = different && freshCopy && keepForLater()
        if different, !kept { stopPushes(from: settings.server, token: tokens.token(for: settings.server)) }
        settings.server = a
        let restored = different && freshCopy && reopenKept(a)
        if restored {
            // signed in there before: open the copy and let the server say
            // whether that still stands
            needsSignIn = false
            signInReason = nil
        } else {
            if settings.meFromServer {
                settings.me = nil
                settings.meFromServer = false
                // that server wanted a sign-in; stay on the sign-in screen until
                // this one says otherwise
                needsSignIn = true
                signInReason = .needed
            }
            if freshCopy {
                forgetCopy()
                // people are numbered per workspace: pick again on the new one
                settings.me = nil
                settings.meFromServer = false
                // Trash holds the other workspace's items
                setTrash([])
            } else {
                flushSnapshot()
            }
            settings.accountEmail = nil
            settings.role = nil
        }
        clearAdmin()
        // another workspace never sees this one's AI conversation
        aiForget()
        pendingSignIn = nil
        claimingNew = false
        autoInvites = []
        signInMessage = nil
        saveSettings()
        trashFollowsMe()
        disconnect()
        connect()
    }

    /// Forget what the open workspace's server told this iPhone on its
    /// connection, before another workspace opens: who is online, the
    /// huddles going on and the one this phone is in, my scheduled
    /// messages, webhooks, slash commands and MCP keys, who is typing,
    /// whom I follow on a page, the notification choices sent with the
    /// push token, and notes about requests to it. The next
    /// server sends its own after its welcome; until then nothing of the
    /// last one shows, or goes to the new one (a huddle's call_in for a
    /// conversation of the last workspace).
    func forgetServerState() {
        callWant = nil
        calls = []
        callsHeard = false
        online = []
        scheduled = nil
        hooks = []
        commands = []
        mcpKeys = nil
        mcpSecret = nil
        crashes = nil
        crashReports = [:]
        typists = []
        typedAt = nil
        notice = nil
        celebration = nil
        lastError = nil
        accountRequest = .idle
        // per-conversation choices name that workspace's conversations; the
        // app sends the next workspace's after its copy comes
        pushPrefs = nil
        // the last server's clock, not the next one's
        serverClockAhead = nil
        here.stopFollowing()
    }

    /// A workspace made on this iPhone (NewWorkspace) as the copy here, with
    /// every item stamped as new (the Mac's sync_note_change on a fresh
    /// workspace) and me as its owner, before its claim goes to the server.
    /// `openNow`: show it at once (made in Settings); else the sign-in
    /// screen stays until the server welcomes it.
    func openNew(_ made: JSON, openNow: Bool) {
        var (tree, meta) = Sync.split(made)
        Sync.stamp(tree, &meta, now: nowMs())
        tree.set("extra.sync", .object(meta.sharedJSON))
        prints.reset()
        outPrints.reset()
        syncMeta = meta
        data = tree
        view = WorkspaceView(tree)
        viewSource = tree
        rev = 0
        forgetServerCopy()
        settings.me = tree["me"]?.uint ?? 1
        settings.meFromServer = false
        settings.waitingStamps = [:]
        settings.waitingTombs = [:]
        settings.reuploads = []
        storage.save(settings)
        setTrash([])
        if openNow {
            needsSignIn = false
            signInReason = nil
            signInMessage = nil
        }
        refresh()
    }

    /// Choose who I am by hand (only while the server does not say it).
    public func setMe(_ id: UInt64?) {
        guard !settings.meFromServer else { return }
        settings.me = id
        copyFollowsMe(byHand: true)
        saveSettings()
        trashFollowsMe()
    }

    /// The device token for the current server (for calls).
    public var deviceToken: String? { tokens.token(for: settings.server) }

    // MARK: sign-in

    /// Try to sign in (a fresh connection whose hello carries `request`).
    /// Returns what is wrong with it without asking the server, or nil.
    @discardableResult
    public func signIn(_ request: SignInRequest) -> String? {
        let r = request.cleaned
        if let why = r.problem { return why }
        guard Self.url(from: settings.server) != nil else { return "Type the server's address first." }
        pendingSignIn = r
        signInMessage = nil
        lastError = nil
        connect()
        return nil
    }

    /// Forget the token and who I am (the "Sign out" button).
    public func signOut() {
        stopPushes(from: settings.server, token: tokens.token(for: settings.server))
        tokens.setToken(nil, for: settings.server)
        if settings.meFromServer {
            settings.me = nil
            settings.meFromServer = false
        }
        settings.accountEmail = nil
        settings.role = nil
        clearAdmin()
        aiForget()
        saveSettings()
        flushSnapshot()
        // the next person to sign in here doesn't see what this one deleted
        setTrash([])
        pendingSignIn = nil
        needsSignIn = true
        signInReason = .needed
        signInMessage = nil
        disconnect()
        connect()
    }

    /// Set up an account for this signed-in device (first time) or change
    /// its password (`oldPassword` needed when there is an account already).
    /// The answer shows in `accountRequest`. Returns a problem found before
    /// asking the server, or nil.
    @discardableResult
    public func setPassword(email: String, password: String, oldPassword: String?) -> String? {
        let e = email.trimmed
        if e.isEmpty { return "Type your email." }
        if let why = passwordProblem(password) { return why }
        if settings.accountEmail != nil, (oldPassword ?? "").isEmpty { return "Type your current password." }
        guard state.isConnected, let ws = socket else { return "Connect to the server first." }
        accountRequest = .sending
        wait(for: .password)
        send(.setPassword(email: e, password: password, oldPassword: oldPassword), on: ws)
        return nil
    }

    public func resetAccountRequest() { accountRequest = .idle }

    public func clearNotice() { notice = nil }

    // MARK: connection

    public func connect() {
        if opening {
            connectWhenOpen = true
            return
        }
        retryTask?.cancel()
        retryTask = nil
        guard let url = Self.url(from: settings.server) else {
            state = .idle
            lastError = settings.server.isEmpty ? nil : "That address doesn't look right."
            return
        }
        closeSocket()
        generation += 1
        let gen = generation
        state = .connecting
        flushUnregisters()
        let ws = session.webSocketTask(with: url)
        ws.maximumMessageSize = 64 * 1024 * 1024
        socket = ws
        ws.resume()
        lastHeard = Date()
        sendHello(on: ws)
        Task { await self.receiveLoop(ws, gen) }
        pingTask = Task { [weak self] in
            while !Task.isCancelled {
                let interval = self?.pingInterval ?? 30
                try? await Task.sleep(nanoseconds: UInt64(interval * 1_000_000_000))
                guard let self, !Task.isCancelled, self.generation == gen else { return }
                if Date().timeIntervalSince(self.lastHeard) > self.silenceLimit {
                    self.lost(gen, "No answer from the server")
                    return
                }
                self.send(.ping, on: ws)
            }
        }
    }

    private func sendHello(on ws: URLSessionWebSocketTask) {
        var h = Hello(device: settings.device, tag: settings.tag)
        // the server takes changes only from apps that know every field
        h.app = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "ios"
        h.sync = UInt64(Sync.metaV)
        h.deltas = true
        h.mineParts = true
        // a reconnect to the same run of the server: only what changed
        // since the copy this phone has
        if let run = serverRun, serverSummary != nil, data != nil, ServerAddress.same(run.server, settings.server) {
            h.have = Have(epoch: run.epoch, rev: rev)
        }
        if let attempt = pendingSignIn {
            attempt.fill(&h)
            helloUsedToken = false
        } else {
            h.token = tokens.token(for: settings.server).flatMap { $0.isEmpty ? nil : $0 }
            helloUsedToken = h.token != nil
        }
        send(.hello(h), on: ws)
    }

    /// Stop on purpose (no retry).
    public func disconnect() {
        retryTask?.cancel()
        retryTask = nil
        queued = []
        closeSocket()
        generation += 1
        state = .idle
    }

    nonisolated static func url(from address: String) -> URL? {
        ServerAddress.websocket(address)
    }

    private func closeSocket() {
        failCalls()
        pingTask?.cancel()
        pingTask = nil
        pushTask?.cancel()
        pushTask = nil
        socket?.cancel(with: .goingAway, reason: nil)
        socket = nil
        // answers to what was asked on that connection won't come
        asked = []
        aiLost()
        // the next connection says again whether its server keeps my state
        mineOK = false
    }

    func send(_ m: ClientMessage, on ws: URLSessionWebSocketTask) {
        ws.send(.string(m.text)) { _ in }
        track(m, on: ws)
    }

    /// Put a request whose answer or refusal comes back on this connection
    /// on the list of those waited for (`ClientMessage.answeredAs`), so a
    /// refusal is taken as its own and not another request's (`refused`).
    /// One answered only when it is turned down is followed by a ping: its
    /// pong, coming in turn, says the request went through.
    private func track(_ m: ClientMessage, on ws: URLSessionWebSocketTask) {
        guard ws === socket, let kind = m.answeredAs else { return }
        asked.append(WaitingAsk(ask: kind, sent: Date()))
        if kind == .quiet { send(.ping, on: ws) }
    }

    /// Said when a request that isn't safe to send twice broke on its way
    /// (wb_net::UNSURE_SEND).
    nonisolated public static let unsureSend = "The connection broke while sending that, so it may not have reached the server. Check whether it happened, then try again."
    /// The most requests kept while reconnecting (wb-net's MAX_QUEUED).
    nonisolated static let maxQueued = 32

    /// Send a request someone made (wb-net's client does the same): now
    /// when connected; while reconnecting or away, kept for the next
    /// welcome when it `waitsForConnection`. False when it can't go (the
    /// server wants a sign-in first, or it is only about this moment).
    @discardableResult
    func request(_ m: ClientMessage) -> Bool {
        if state.isConnected, let ws = socket {
            sendRequest(m, on: ws)
            return true
        }
        guard m.waitsForConnection, state != .signIn else { return false }
        queued.append(m)
        if queued.count > Self.maxQueued { queued.removeFirst() }
        return true
    }

    /// Send `m`, and if the connection breaks on the way, repeat it after
    /// the next welcome when twice does no harm, or say it may not have
    /// reached the server.
    func sendRequest(_ m: ClientMessage, on ws: URLSessionWebSocketTask) {
        ws.send(.string(m.text)) { [weak self] error in
            guard error != nil else { return }
            Task { @MainActor in self?.sendFailed(m, on: ws) }
        }
        track(m, on: ws)
    }

    /// Request `m` didn't get out on connection `ws`.
    func sendFailed(_ m: ClientMessage, on ws: URLSessionWebSocketTask? = nil) {
        if m.safeToResend {
            // a newer connection already welcomed us: on that one
            if state.isConnected, let now = socket, now !== ws {
                sendRequest(m, on: now)
                return
            }
            queued.insert(m, at: 0)
            if queued.count > Self.maxQueued { queued.removeLast() }
        } else if m.waitsForConnection {
            notice = Self.unsureSend
        }
    }

    /// What waited for the connection goes, first thing after a welcome.
    private func flushQueued(on ws: URLSessionWebSocketTask) {
        let waiting = queued
        queued = []
        for m in waiting { sendRequest(m, on: ws) }
    }

    private func receiveLoop(_ ws: URLSessionWebSocketTask, _ gen: Int) async {
        while generation == gen {
            do {
                let msg = try await ws.receive()
                guard generation == gen else { return }
                lastHeard = Date()
                let text: String
                switch msg {
                case .string(let s): text = s
                case .data(let d): text = String(decoding: d, as: UTF8.self)
                @unknown default: continue
                }
                // read off the main thread: a welcome carries the whole
                // workspace, megabytes of JSON
                let m = await Self.read(text)
                guard generation == gen else { return }
                // a whole copy (each welcome, an old server's update) is
                // merged off the main thread too, into the copy as it is
                // now; take() uses it unless the copy changed meanwhile
                if let pre = await prepare(m) {
                    guard generation == gen else { return }
                    premerged = pre
                }
                handle(m, ws)
                premerged = nil
            } catch {
                guard generation == gen else { return }
                if (ws.response as? HTTPURLResponse)?.statusCode == 410 {
                    // the workspace was deleted while this iPhone was away
                    workspaceDeleted(WorkspaceAPI.goneMessage)
                } else {
                    lost(gen, error.localizedDescription)
                }
                return
            }
        }
    }

    nonisolated private static func read(_ text: String) async -> ServerMessage { ServerMessage(text: text) }

    /// What can be worked out off the main thread for `m`: a whole copy (each
    /// welcome, an old server's update) or a part (a delta) merged into the
    /// copy as it is now, and the screens' view of the result; take() uses
    /// it unless the copy changed meanwhile.
    private func prepare(_ m: ServerMessage) async -> Premerged? {
        let shown = viewSource.map { ($0, view) }
        if let whole = m.wholeCopy {
            return await Self.premerge(data, syncMeta, whole, isWhole: true, revision: dataRevision, cache: data == nil ? nil : prints.copy(), shown: shown)
        }
        if let part = m.partCopy, data != nil {
            return await Self.premerge(data, syncMeta, part, isWhole: false, revision: dataRevision, cache: prints.copy(), shown: shown)
        }
        return nil
    }

    /// A whole copy from the server merged into this device's, worked out
    /// off the main thread for the copy at `revision` (dataRevision).
    /// A whole copy or a part from the server merged into this device's,
    /// worked out off the main thread for the copy at `revision`
    /// (dataRevision).
    struct Premerged: Sendable {
        let revision: Int
        /// What came (the whole copy or the part).
        let whole: JSON
        /// The merged copy (nil: there was no copy to merge into).
        let tree: JSON?
        let meta: SyncMeta
        /// What the server has now (SyncSummary of a whole copy; nil for a part).
        let summary: SyncSummary?
        /// The bookkeeping of what came.
        let theirs: SyncMeta
        /// The fingerprint cache brought up to date with `tree` (nil: none).
        let cache: FingerprintCache?
        /// The screens' view of `tree` (nil: none made).
        let view: WorkspaceView?
    }

    /// `cache`: a copy of this device's fingerprint cache, this task's alone.
    /// `shown`: the view on screen and the copy it was made from, for the
    /// new view to keep what didn't change.
    nonisolated private static func premerge(_ base: JSON?, _ meta: SyncMeta, _ whole: JSON, isWhole: Bool, revision: Int,
                                             cache: FingerprintCache?, shown: (JSON, WorkspaceView)?) async -> Premerged {
        let summary = isWhole ? SyncSummary(of: whole) : nil
        let theirs = SyncMeta(of: whole)
        guard var tree = base else {
            return Premerged(revision: revision, whole: whole, tree: nil, meta: meta, summary: summary, theirs: theirs, cache: nil, view: nil)
        }
        var m = meta
        Sync.merge(&tree, meta: &m, [whole], cache: cache)
        Sync.patchShared(&tree, old: meta, new: m)
        let view = WorkspaceView(tree, reusing: shown)
        return Premerged(revision: revision, whole: whole, tree: tree, meta: m, summary: summary, theirs: theirs, cache: cache, view: view)
    }

    /// What the server has of `whole`, worked out off the main thread when it could be.
    private func summary(of whole: JSON) -> SyncSummary {
        if let p = premerged, p.whole == whole, let s = p.summary { return s }
        return SyncSummary(of: whole)
    }

    private func handle(_ m: ServerMessage, _ ws: URLSessionWebSocketTask) {
        switch m {
        case let .welcome(w):
            aiWelcomed()
            // (a dummy connection in tests has no answer)
            // none said: no guess left from an earlier connection
            serverClockAhead = (ws.response as? HTTPURLResponse)?.value(forHTTPHeaderField: "Date")
                .flatMap(Self.httpDate)
                .map { Int64(($0.timeIntervalSinceNow * 1000).rounded()) }
            attempt = 0
            lastError = nil
            needsSignIn = false
            signInReason = nil
            signInMessage = nil
            pendingSignIn = nil
            claimingNew = false
            settings.tag = w.tag
            if let t = w.token, !t.isEmpty { tokens.setToken(t, for: settings.server) }
            if let member = w.member {
                settings.me = member
                // someone else than the person this copy was made for
                copyFollowsMe(byHand: false)
                settings.meFromServer = true
                settings.accountEmail = w.email
                settings.role = w.role
            } else if settings.meFromServer {
                // the server stopped saying who we are (no sign-in any more)
                settings.meFromServer = false
                settings.accountEmail = nil
                settings.role = nil
            }
            saveSettings()
            trashFollowsMe()
            // the server forgets a connection's huddle when it ends
            if let ch = callWant { send(.callIn(channel: ch), on: ws) }
            // only what changed since the copy this phone has (Hello.have):
            // what the server had then, with that
            let caughtUp: (part: JSON, summary: SyncSummary)? = {
                guard w.deltas, let since = w.since, since == rev, let part = w.part, data != nil,
                      let run = serverRun, run.epoch == w.epoch, ServerAddress.same(run.server, settings.server),
                      var s = serverSummary else { return nil }
                s.absorb(part)
                return (part, s)
            }()
            self.rev = w.rev
            serverDeltas = w.deltas
            serverRun = w.epoch.map { ($0, settings.server) }
            if let c = caughtUp {
                summary = c.summary
                serverSummary = c.summary
                take(c.part, announce: false, hidden: w.hidden)
            } else {
                summary = w.deltas ? w.snapshot.map { summary(of: $0) } : nil
                serverSummary = summary
                if let snapshot = w.snapshot { take(snapshot, announce: false, hidden: w.hidden) }
                // a part for a copy this phone didn't ask about: the whole copy instead
                if w.since != nil { send(.resync, on: ws) }
            }
            state = .connected
            // signed in here again: this welcome's registration replaces the old one
            if settings.pushUnregister.contains(where: { ServerAddress.same($0, settings.server) }) && !unregistering.contains(settings.server) {
                for old in settings.pushUnregister where ServerAddress.same(old, settings.server) { finishUnregister(old) }
            }
            sendPushToken(on: ws)
            // after (re)connecting our copy goes up (only what the server
            // doesn't have, when it takes deltas), before the requests that
            // waited: a conversation made offline is on the server before a
            // scheduled message or a slash command for it (wb-net does the same)
            if data != nil { pushNow() }
            // before the lists, so their answers include what waited
            flushQueued(on: ws)
            send(.scheduledList, on: ws)
            send(.integrations, on: ws)
            send(.mcpKeys, on: ws)
            sendCrashes()
            askCrashes()
            flushReuploads()
            // people invited into a workspace made here: once the server
            // has them (it answers after taking the push), ask for their codes
            if !autoInvites.isEmpty, myRole?.manages == true { requestAccessList() }
        case let .update(snapshot, rev, hidden):
            self.rev = rev
            if serverDeltas {
                summary = summary(of: snapshot)
                serverSummary = summary
            }
            take(snapshot, announce: true, hidden: hidden)
        case let .delta(part, rev, base, hidden):
            // a revision went missing (or there's no copy to merge into yet):
            // ask for the whole copy; this part still merges meanwhile
            if base > self.rev || data == nil {
                send(.resync, on: ws)
                // what went missing isn't in what the server sent: until the
                // whole copy comes, a reconnect mustn't say it has this
                // revision (the missing one would never come), so it asks
                // for the whole copy too (wb-net's session does the same)
                serverSummary = nil
            }
            summary?.absorb(part)
            serverSummary?.absorb(part)
            self.rev = max(self.rev, rev)
            if data != nil { take(part, announce: true, hidden: hidden) }
        case let .account(email):
            settle(m)
            settings.accountEmail = email
            saveSettings()
            accountRequest = .done
        case let .typing(channel, member, thread):
            heardTyping(channel: channel, member: member, thread: thread)
        case let .here(member, page, at, say):
            here.heard(member: member, page: page, at: at, say: say)
        case let .callToken(channel, url, token, record):
            finishCall(channel, .success(CallGrant(url: url, token: token, room: CallAPI.room(channel: channel, workspace: ServerAddress.workspaceID(settings.server)), record: record)))
        case .invite, .access, .backups, .restored:
            handleAdmin(m)
        case let .presence(list):
            online = Set(list)
        case let .calls(list):
            calls = list
            callsHeard = true
        case let .integrationList(h, c):
            settle(m)
            hooks = h.compactMap(HookItem.init)
            commands = c.compactMap(CommandItem.init)
        case let .mcpKeyList(keys, token):
            settle(m)
            mcpKeys = keys.compactMap(McpKeyItem.init)
            if let token { mcpSecret = token }
        case let .crashKept(id):
            crashStore.sent(id)
        case let .crashList(list):
            settle(m)
            crashes = list.compactMap(CrashGroup.init)
        case let .crashDetail(id, reports):
            settle(m)
            crashReports[id] = reports.map(CrashReport.init)
        case let .scheduled(items):
            settle(m)
            scheduled = items.compactMap(ScheduledItem.init).sorted { ($0.at, $0.id) < ($1.at, $1.id) }
        case let .mine(m):
            takeMine(m)
        case let .minePart(m):
            takeMinePart(m)
        case .aiReady, .aiOff, .aiKey, .aiText, .aiDone:
            handleAI(m)
        case .ping:
            send(.pong, on: ws)
        case .pong:
            // what was sent before its ping went through
            settle(m)
        case let .error(code, message, channel, putBack, gone):
            if let channel {
                // a call_join turned down (one that timed out meanwhile is
                // over already); the connection stays
                finishCall(channel, .failure(CallAPI.meansNotSetUp(message) ? CallError.notAvailable : CallError.denied(message)))
            } else if putBack || message == Self.updateNeeded {
                // about pushed changes, not an answer to a request
                notice = message
            } else if gone || (code == ServerErrorCode.auth.rawValue && message == WorkspaceAPI.goneMessage) {
                workspaceDeleted(message)
            } else {
                handleError(code.flatMap(ServerErrorCode.init(rawValue:)), message: message)
            }
        case .unknown:
            break
        }
    }

    private func handleError(_ code: ServerErrorCode?, message: String) {
        switch code {
        case .auth:
            // the server closes the connection now; don't retry on our own
            let wasAttempt = pendingSignIn != nil
            let wasIn = state.isConnected
            if case .claim? = pendingSignIn {
                // the workspace made here never went up: nothing of it stays
                setCopy(nil)
                view = .empty
                viewSource = nil
                settings.me = nil
                dropSnapshot()
                claimingNew = false
                autoInvites = []
            }
            generation += 1
            closeSocket()
            retryTask?.cancel()
            retryTask = nil
            pendingSignIn = nil
            // whoever signs in next didn't ask for these
            queued = []
            if wasIn || helloUsedToken {
                tokens.setToken(nil, for: settings.server)
                // a server that signed this device out dropped its notifications too
                if let sent = settings.pushSentTo, ServerAddress.same(sent, settings.server) { settings.pushSentTo = nil }
            }
            clearAdmin()
            if settings.meFromServer {
                settings.me = nil
                settings.meFromServer = false
            }
            settings.accountEmail = nil
            settings.role = nil
            saveSettings()
            // signed out: whoever signs in next doesn't see this Trash
            setTrash([])
            signInReason = wasAttempt ? .failed : (wasIn || helloUsedToken ? .signedOut : .needed)
            signInMessage = message.isEmpty ? "The server didn't let this device in." : message
            needsSignIn = true
            state = .signIn
            attempt = 0
        case .denied:
            let m = message.isEmpty ? "The server turned that down." : message
            refused(m)
        case nil:
            // no code: like losing the connection
            lost(generation, message.isEmpty ? "The server reported an error." : message)
        }
    }

    /// Merge a snapshot from the server into this device's copy.
    private func take(_ snapshot: JSON, announce: Bool, hidden: [UInt64] = []) {
        let before = data
        let theirs = premerged.flatMap { $0.whole == snapshot ? $0.theirs : nil } ?? SyncMeta(of: snapshot)
        if let p = premerged, let tree = p.tree, p.revision == dataRevision, data != nil, p.whole == snapshot {
            syncMeta = p.meta
            if let c = p.cache { prints = c }
            data = tree
            if let v = p.view { premadeView = (tree, v) }
        } else if var local = data {
            var meta = syncMeta
            let old = meta
            Sync.merge(&local, meta: &meta, [snapshot], cache: prints)
            Sync.patchShared(&local, old: old, new: meta)
            syncMeta = meta
            data = local
        } else {
            var fresh = snapshot
            // favorites are each person's own (they come through `mine`):
            // not those of whoever's copy the server has
            if fresh["favorites"] != nil { fresh["favorites"] = .array([]) }
            Sync.fillActivityIds(&fresh)
            Sync.fillGoalIds(&fresh)
            prints.reset()
            var meta = theirs
            let pr = Sync.prints(fresh, prints)
            meta.hashes = pr.hashes
            meta.fieldHashes = pr.parts
            meta.parents = pr.parents
            meta.valueHashes = Sync.valueHashes(fresh)
            meta.v = Sync.metaV
            fresh.set("extra.sync", .object(meta.sharedJSON))
            syncMeta = meta
            data = fresh
        }
        leaveOut(hidden)
        clearWaiting(seenIn: theirs)
        updatesReceived += 1
        catchingUp = !announce
        pushedWhileAway = !announce && settings.pushToken != nil && settings.pushSentTo.map { ServerAddress.same($0, settings.server) } == true
        refresh()
        if announce, let before, let after = data {
            let fresh = Self.newMessages(before: before, after: after, part: snapshot, revived: syncMeta.revived, me: settings.me, now: nowTs())
            if !fresh.isEmpty { onIncoming(fresh) }
        }
        onUpdate()
    }

    /// Tests: handle a message as if it came over the connection.
    func receiveForTests(_ m: ServerMessage) {
        let ws = socket ?? session.webSocketTask(with: URL(string: "ws://127.0.0.1:9/ws")!)
        handle(m, ws)
    }

    /// Tests: handle a message as the connection does, with what is worked
    /// out off the main thread done first; returns the seconds spent on the
    /// main thread handling it.
    func receiveTimedForTests(_ m: ServerMessage) async -> Double {
        premerged = await prepare(m)
        let t = Date()
        receiveForTests(m)
        premerged = nil
        return Date().timeIntervalSince(t)
    }

    /// On opening the saved copy: drop the waiting marks of edits the copy
    /// doesn't have (the app ended before it was written after them). They
    /// can never go up, so they would say "1 change waiting" for good.
    /// (Saves the settings itself only when something went: `init` saves
    /// them after.)
    func dropLostWaiting() {
        let before = (settings.waitingStamps, settings.waitingTombs)
        let m = data == nil ? SyncMeta() : syncMeta
        settings.waitingStamps = settings.waitingStamps.filter { id, t in (m.stamps[id] ?? .min) >= t }
        settings.waitingTombs = settings.waitingTombs.filter { id, t in (m.tombs[id] ?? .min) >= t }
        if before != (settings.waitingStamps, settings.waitingTombs) { saveSettings() }
    }

    /// Drop the waiting marks the server has now shown back (or overtaken).
    private func clearWaiting(seenIn s: SyncMeta) {
        let before = (settings.waitingStamps, settings.waitingTombs)
        let ahead = serverClockAhead
        settings.waitingStamps = settings.waitingStamps.filter { id, t in
            if let st = s.stamps[id], st >= Self.shownBack(t, serverAhead: ahead) { return false }
            if let tomb = s.tombs[id], (s.revived[id] ?? 0) < tomb { return false } // deleted by someone: nothing to wait for
            return true
        }
        settings.waitingTombs = settings.waitingTombs.filter { id, t in
            if let tomb = s.tombs[id], tomb >= Self.shownBack(t, serverAhead: ahead) { return false }
            return true
        }
        if before != (settings.waitingStamps, settings.waitingTombs) { saveSettingsSoon() }
    }

    /// How far past its own clock the server lets a change time be
    /// (FUTURE_SKEW_MS in server/src/util.rs).
    nonisolated static let futureSkewMs: Int64 = 5 * 60_000

    /// The time a change made here at `t` (this iPhone's clock) shows back
    /// from the server at the least. The server brings change times more
    /// than futureSkewMs past its own clock down to that (clamp_future in
    /// server/src/spaces.rs), so from an iPhone whose clock is fast it
    /// comes back earlier than made, and would wait for good. `serverAhead`:
    /// the server's clock against this one's (nil: not known, as made).
    /// A second less, for the Date header's whole seconds.
    nonisolated static func shownBack(_ t: Int64, serverAhead: Int64?) -> Int64 {
        guard let ahead = serverAhead else { return t }
        return min(t, t + ahead + futureSkewMs - 1000)
    }

    /// An HTTP Date header ("Wed, 10 Dec 2026 09:30:00 GMT").
    nonisolated static func httpDate(_ s: String) -> Date? {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = TimeZone(identifier: "GMT")
        f.dateFormat = "EEE, dd MMM yyyy HH:mm:ss zzz"
        return f.date(from: s)
    }

    /// How old a message may be and still notify: it was just written.
    /// Older ones showing up (a conversation shared with me now, a computer
    /// that was offline) aren't news.
    nonisolated static let notifyWindowSecs: Int64 = 10 * 60
    /// A message in a conversation restored from Trash notifies only when
    /// it was written at most this long before the conversation came back
    /// (RESTORED_SLACK_SECS in server/src/push.rs).
    nonisolated static let restoredSlackSecs: Int64 = 5 * 60

    /// wb_net::UPDATE_NEEDED: the server takes no changes from this build.
    nonisolated static let updateNeeded = "This version of Workboard is too old to send changes to your team's server. Update Workboard to keep working together; until then you only see what others change."

    /// Messages and replies by others that are in `after` but not in
    /// `before`, written within `notifyWindowSecs` of `now` (seconds), and
    /// not brought back from Trash: the server's push rule (push::notes),
    /// with a shorter age limit. Messages a Mac brought in from a Slack
    /// export (`imported`) are old history, not news (src/app/notify.rs).
    nonisolated static func newMessages(before: JSON, after: JSON, me: UInt64?, now: Int64) -> [IncomingMessage] {
        newMessages(before: before, after: after, part: nil, revived: SyncMeta(of: after).revived, me: me, now: now)
    }

    /// The same, looking only at the conversations in `part` (what came
    /// from the server): nothing else can have new messages.
    nonisolated static func newMessages(before: JSON, after: JSON, part: JSON?, revived: [UInt64: Int64], me: UInt64?, now: Int64) -> [IncomingMessage] {
        let only: Set<UInt64>? = part.map { p in Set((p["channels"]?.array ?? []).compactMap { $0["id"]?.uint }) }
        if only?.isEmpty == true { return [] }
        func ids(_ d: JSON) -> Set<UInt64> {
            var s = Set<UInt64>()
            for c in d["channels"]?.array ?? [] {
                if let only, !only.contains(c["id"]?.uint ?? 0) { continue }
                for m in c["messages"]?.array ?? [] {
                    if let id = m["id"]?.uint { s.insert(id) }
                    for r in m["replies"]?.array ?? [] { if let id = r["id"]?.uint { s.insert(id) } }
                }
            }
            return s
        }
        // seconds, also for a stamp in milliseconds (push.rs secs)
        func secs(_ t: Int64) -> Int64 { t > 100_000_000_000 ? t / 1000 : t }
        let old = ids(before)
        var out: [IncomingMessage] = []
        for c in after["channels"]?.array ?? [] {
            let ch = c["id"]?.uint ?? 0
            if let only, !only.contains(ch) { continue }
            let backAt = revived[ch].map(secs)
            func news(_ m: JSON) -> Bool {
                if MessageView.isImported(m) { return false }
                let ts = secs(m["ts"]?.int ?? 0)
                if let id = m["id"]?.uint, revived[id] != nil { return false }
                if let at = backAt, ts < at - restoredSlackSecs { return false }
                return now - ts <= notifyWindowSecs
            }
            for m in c["messages"]?.array ?? [] {
                let mid = m["id"]?.uint ?? 0
                let author = m["author"]?.uint ?? 0
                if !old.contains(mid), !MessageView.isWritten(m, by: me), news(m) { out.append(IncomingMessage(channel: ch, id: mid, parent: nil, author: author, text: m["text"]?.string ?? "")) }
                for r in m["replies"]?.array ?? [] {
                    let rid = r["id"]?.uint ?? 0
                    let ra = r["author"]?.uint ?? 0
                    if !old.contains(rid), !MessageView.isWritten(r, by: me), news(r) { out.append(IncomingMessage(channel: ch, id: rid, parent: mid, author: ra, text: r["text"]?.string ?? "")) }
                }
            }
        }
        return out
    }

    /// The owner of this workspace may delete it (not the server's first).
    public var canDeleteWorkspace: Bool {
        settings.meFromServer && myRole == .owner && ServerAddress.workspaceID(settings.server) != nil
    }

    /// Delete this workspace from the server, as its owner. Returns why it
    /// couldn't, or nil once it is deleted (and gone from this iPhone).
    public func deleteWorkspace() async -> String? {
        guard canDeleteWorkspace else { return "Only an owner of this workspace can delete it." }
        guard let token = tokens.token(for: settings.server), !token.isEmpty else {
            return "Sign in again, then delete the workspace."
        }
        let name = view.name
        let server = settings.server
        do {
            try await WorkspaceAPI.delete(server: server, device: settings.device, token: token, session: session)
        } catch AuthError.failed(let why) {
            return why
        } catch {
            return error.localizedDescription
        }
        if ServerAddress.same(settings.server, server) {
            workspaceDeleted(name.isEmpty ? "The workspace was deleted from the server." : "\(name) was deleted from the server.")
        } else {
            // another workspace was opened while the server answered: that
            // one stays; the deleted one, kept on this iPhone meanwhile, goes
            forgetDeleted(server)
        }
        return nil
    }

    /// The workspace was deleted from the server (here or by its owner
    /// elsewhere): sign out and forget this iPhone's copy, saying why on the
    /// sign-in screen.
    func workspaceDeleted(_ message: String) {
        generation += 1
        closeSocket()
        retryTask?.cancel()
        retryTask = nil
        pendingSignIn = nil
        tokens.setToken(nil, for: settings.server)
        if let sent = settings.pushSentTo, ServerAddress.same(sent, settings.server) { settings.pushSentTo = nil }
        clearAdmin()
        settings.me = nil
        settings.meFromServer = false
        settings.accountEmail = nil
        settings.role = nil
        forgetCopy()
        saveSettings()
        setTrash([])
        signInReason = .gone
        signInMessage = message
        needsSignIn = true
        state = .signIn
        attempt = 0
    }

    private func lost(_ gen: Int, _ why: String) {
        guard generation == gen else { return }
        generation += 1
        closeSocket()
        if accountRequest == .sending { accountRequest = .failed(why) }
        if pendingSignIn != nil && !claimingNew {
            // a sign-in attempt that couldn't reach the server: say so and
            // let the person try again, rather than retrying it on our own
            pendingSignIn = nil
            signInReason = .failed
            signInMessage = why
            needsSignIn = true
            state = .signIn
            attempt = 0
            return
        }
        lastError = why
        attempt += 1
        let delay = min(maxRetryDelay, pow(2, Double(min(attempt - 1, 10))))
        let at = Date().addingTimeInterval(delay)
        state = .waiting(retryAt: at, attempt: attempt)
        retryTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(delay * 1_000_000_000))
            guard let self, !Task.isCancelled else { return }
            self.connect()
        }
    }

    /// Try again right away (the "Retry now" button).
    public func retryNow() {
        if case .waiting = state { connect() }
    }

    /// The app is on the screen again. iOS cuts the connection of an app
    /// that is away, often without either end noticing, and the pings
    /// would only find out after `silenceLimit`, then wait out the retry
    /// delays: messages written meanwhile stayed on the phone. So: waiting
    /// to retry, try now; quiet for a while, ask the server, and make a new
    /// connection if it doesn't answer within `comebackAnswer`. A connection
    /// heard from just now is kept.
    public func cameBack() {
        let quiet = Date().timeIntervalSince(lastHeard) > quietBeforeCheck
        switch state {
        case .waiting:
            attempt = 0
            connect()
        case .connecting:
            // no welcome yet on a connection made before the app went away
            guard quiet else { return }
            attempt = 0
            connect()
        case .connected:
            guard quiet, let ws = socket else { return }
            let gen = generation
            let asked = Date()
            send(.ping, on: ws)
            let wait = comebackAnswer
            comebackTask?.cancel()
            comebackTask = Task { [weak self] in
                try? await Task.sleep(nanoseconds: UInt64(wait * 1_000_000_000))
                guard let self, !Task.isCancelled, self.generation == gen, self.lastHeard < asked else { return }
                self.attempt = 0
                self.connect()
            }
        case .idle, .signIn:
            break
        }
    }

    // MARK: huddles

    /// Ask the server for a way into a conversation's huddle (call_join).
    /// Throws CallError.notAvailable when the server has no LiveKit,
    /// .denied with the server's words, .offline or .noAnswer.
    public func requestCall(channel: UInt64) async throws -> CallGrant {
        guard state.isConnected, let ws = socket else { throw CallError.offline }
        // a conversation made a moment ago goes to the server first, so the
        // server knows it (the Mac app does the same)
        if pushTask != nil {
            pushTask?.cancel()
            pushTask = nil
            pushNow()
        }
        send(.callJoin(channel: channel), on: ws)
        lastCallAsk += 1
        let ask = lastCallAsk
        let timeout = callTimeout
        Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(timeout * 1_000_000_000))
            // only this request gives up: a newer one for the same channel
            // keeps its own time (each is taken out of the list as it is
            // answered, so none is resumed twice)
            self?.giveUpCall(channel, ask: ask)
        }
        return try await withCheckedThrowingContinuation { cont in
            pendingCalls[channel, default: []].append((ask, cont))
        }
    }

    /// The server's answer for a channel ends every request waiting on it.
    private func finishCall(_ channel: UInt64, _ result: Result<CallGrant, Error>) {
        guard let waiting = pendingCalls.removeValue(forKey: channel) else { return }
        for w in waiting { w.cont.resume(with: result) }
    }

    private func giveUpCall(_ channel: UInt64, ask: UInt64) {
        guard var waiting = pendingCalls[channel], let i = waiting.firstIndex(where: { $0.ask == ask }) else { return }
        let w = waiting.remove(at: i)
        pendingCalls[channel] = waiting.isEmpty ? nil : waiting
        w.cont.resume(throwing: CallError.noAnswer)
    }

    private func failCalls() {
        let all = pendingCalls
        pendingCalls = [:]
        for (_, waiting) in all {
            for w in waiting { w.cont.resume(throwing: CallError.offline) }
        }
    }

    // MARK: edits

    /// Write settings.json before going on.
    func saveSettings() { settingsWriter.writeAndWait(settings) }

    /// Write settings.json off the main thread, soon (in milliseconds,
    /// well before the change is pushed).
    func saveSettingsSoon() { settingsWriter.write(settings) }

    /// A new id for something made on this device.
    public func newId() -> UInt64 {
        var maker = IdMaker(tag: settings.tag ?? 0, last: settings.lastId)
        let id = maker.next()
        settings.lastId = id
        saveSettingsSoon()
        return id
    }

    /// Change the copy, stamp what changed and push it (now, or after the
    /// next reconnect). Returns false when editing is not allowed: offline
    /// with nothing to edit, or a change the team server would put back in a
    /// space shared with me to view or comment only (then `notice` says why).
    /// `restoring`: ids coming back from this iPhone's Trash.
    @discardableResult
    public func edit(restoring: Set<UInt64> = [], _ change: (inout JSON, _ me: UInt64) -> Void) -> Bool {
        editCarrying(restoring: restoring) { d, me in
            change(&d, me)
            return []
        }
    }

    /// `edit`, for a change that also puts entries into a shared map that
    /// are nobody's decision (`Sync.carryMapEntry`): returned by `change` as
    /// (map path, key, value), they are noted without a stamp.
    @discardableResult
    func editCarrying(restoring: Set<UInt64> = [], _ change: (inout JSON, _ me: UInt64) -> [(path: String, key: String, value: JSON)]) -> Bool {
        guard canEdit, let before = data, let me = settings.me else { return false }
        var d = before
        let carried = change(&d, me)
        // activity lines are written without ids; give them theirs before
        // stamping, as the Mac app does before it saves
        Sync.fillActivityIds(&d, filled: filledTasks)
        filledTasks = d["tasks"]?.array
        Sync.fillBoardIds(&d)
        Sync.fillGoalIds(&d)
        if let why = refusal(before, d, me: me, restoring: restoring) {
            notice = why
            return false
        }
        let old = syncMeta
        var meta = old
        for c in carried { Sync.carryMapEntry(&meta, c.path, c.key, c.value) }
        let touched = Sync.stamp(d, &meta, now: nowMs(), cache: prints)
        // items only I see never come back from the server: nothing to wait for
        let personal = Sync.personalIds(d)
        if let touched {
            // only these can have new stamps or tombstones
            for id in touched {
                if let t = meta.stamps[id], old.stamps[id] != t, !personal.contains(id) { settings.waitingStamps[id] = t }
            }
            for id in touched {
                if let t = meta.tombs[id], old.tombs[id] != t {
                    settings.waitingTombs[id] = t
                    settings.waitingStamps[id] = nil
                }
            }
        } else {
            for (id, t) in meta.stamps where old.stamps[id] != t && !personal.contains(id) { settings.waitingStamps[id] = t }
            for (id, t) in meta.tombs where old.tombs[id] != t {
                settings.waitingTombs[id] = t
                settings.waitingStamps[id] = nil
            }
        }
        saveSettingsSoon()
        // offline, the copy on disk is all there is of this edit: write it soon
        if !state.isConnected {
            let by = Date().addingTimeInterval(offlineSaveDelay)
            saveBy = min(saveBy ?? by, by)
        }
        Sync.patchShared(&d, old: old, new: meta, touched: touched)
        syncMeta = meta
        if Lab.isOn(d, .confetti), let done = Lab.completed(before: before, after: d).first {
            celebration = Celebration(task: done)
        }
        data = d
        refresh()
        schedulePush()
        return true
    }

    /// Personal-only changes (read position): saved, never stamped as shared.
    public func editLocal(_ change: (inout JSON) -> Void) {
        guard var d = data else { return }
        let before = d
        change(&d)
        guard d != before else { return }
        data = d
        refresh()
    }

    private func schedulePush() {
        guard state.isConnected else { return }
        pushTask?.cancel()
        let delay = pushDelay
        pushTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(delay * 1_000_000_000))
            guard let self, !Task.isCancelled else { return }
            self.pushNow()
        }
    }

    /// No copy of the workspace on this iPhone any more, nor the edits
    /// that were waiting to go up from it (the next connection brings the
    /// server's copy whole).
    func forgetCopy() {
        setCopy(nil)
        view = .empty
        viewSource = nil
        rev = 0
        forgetServerCopy()
        settings.waitingStamps = [:]
        settings.waitingTombs = [:]
        settings.reuploads = []
        settings.copyOwner = nil
        dropSnapshot()
    }

    /// `settings.me` just changed: when the copy was someone else's, what
    /// was theirs alone goes. Signed in on the server (the Mac deletes its
    /// copy when it logs out), the whole copy goes, with that person's edits
    /// still waiting, and the server's copy comes whole for the new person.
    /// Picked by hand on a server without sign-in, the team's part stays
    /// (the list of people to pick from is in it) and only the personal
    /// part goes; the new person's own comes from their other devices.
    func copyFollowsMe(byHand: Bool) {
        guard let me = settings.me else { return }
        defer { settings.copyOwner = me }
        guard let owner = settings.copyOwner, owner != me, data != nil else { return }
        if !byHand {
            forgetCopy()
            setTrash([])
            return
        }
        // their items only they see (AI chats) leave without a tombstone
        leaveOut(Sync.personalItems(data ?? [:]))
        guard var d = data else { return }
        Sync.forgetPersonal(&d)
        data = d
        refresh()
    }

    /// Take these items out of this copy without a tombstone, so nothing is
    /// deleted for the others, and forget their bookkeeping.
    private func leaveOut(_ ids: [UInt64]) {
        guard !ids.isEmpty, var d = data else { return }
        let gone = Sync.hide(&d, ids: ids)
        guard !gone.isEmpty else { return }
        // (hide took them out of the shared parts in `d` already)
        var meta = syncMeta
        for id in gone {
            meta.stamps[id] = nil
            meta.moved[id] = nil
            meta.parents[id] = nil
            meta.fields[id] = nil
        }
        let pr = Sync.prints(d, prints)
        meta.hashes = pr.hashes
        meta.fieldHashes = pr.parts
        syncMeta = meta
        data = d
        settings.waitingStamps = settings.waitingStamps.filter { !gone.contains($0.key) }
        saveSettings()
    }

    /// This phone's copy no longer comes from what the server sent (another
    /// workspace, the workspace gone): the next connection gets the whole copy.
    func forgetServerCopy() {
        serverSummary = nil
        serverRun = nil
    }

    private func pushNow() {
        guard let ws = socket, state.isConnected, let d = data else { return }
        let out = Sync.outgoing(d)
        var push: JSON? = out
        if var s = summary {
            // only what the server doesn't have yet (nothing: no push)
            push = Sync.delta(since: s, out, cache: outPrints, meta: syncMeta)
            if let p = push { s.absorb(p) }
            summary = s
        } else if serverDeltas {
            summary = SyncSummary(of: out)
        }
        guard let p = push else { return }
        send(.push(data: p), on: ws)
        pushesSent += 1
    }

    func refresh() {
        guard let d = data else { return }
        let premade = premadeView
        premadeView = nil
        if let p = premade, p.source == d {
            // made off the main thread already (take)
            view = p.view
        } else {
            // what didn't change keeps its views
            view = WorkspaceView(d, reusing: premade ?? viewSource.map { ($0, view) })
        }
        viewSource = d
        // my reading state changed here: my other devices hear it
        sendMineIfChanged()
        scheduleSave()
    }

    // MARK: saving the copy

    private func scheduleSave() {
        let now = Date()
        let first = firstUnsaved ?? now
        firstUnsaved = first
        let at = min(now.addingTimeInterval(saveDelay), first.addingTimeInterval(saveMaxDelay), saveBy ?? .distantFuture)
        saveTask?.cancel()
        saveTask = Task { [weak self] in
            let wait = at.timeIntervalSinceNow
            if wait > 0 { try? await Task.sleep(nanoseconds: UInt64(wait * 1_000_000_000)) }
            guard let self, !Task.isCancelled else { return }
            self.saveNow()
        }
    }

    /// Hand the copy to the writer (a value copy: encoding and writing
    /// happen off the main thread).
    private func saveNow() {
        saveTask?.cancel()
        saveTask = nil
        firstUnsaved = nil
        if let d = data { snapshots.write(d, meta: syncMeta) }
    }

    /// Put the newest copy on disk before returning (the app going to the
    /// background, signing out, a relaunch in tests).
    public func flushSnapshot() {
        settingsWriter.wait()
        saveTask?.cancel()
        saveTask = nil
        if firstUnsaved != nil, let d = data {
            firstUnsaved = nil
            snapshots.writeAndWait(d, meta: syncMeta)
        } else {
            firstUnsaved = nil
            snapshots.wait()
        }
    }

    /// Keep the downloaded files under FileAPI.cacheLimit, in the
    /// background: the files in Trash and those waiting to go back up stay.
    func trimFiles() {
        var keep = Set(settings.reuploads)
        for t in trash { keep.formUnion(FileAPI.files(inPayload: t.payload)) }
        let folder = fileCache
        Task.detached(priority: .background) { FileAPI.trimCache(folder: folder, keep: keep) }
    }

    /// Put the newest copy on disk without waiting for it (the app going
    /// to the background): `done` is called once it is written, on the
    /// writer's queue.
    public func flushSoon(done: @escaping @Sendable () -> Void) {
        settingsWriter.wait()
        saveTask?.cancel()
        saveTask = nil
        if firstUnsaved != nil, let d = data {
            firstUnsaved = nil
            snapshots.write(d, meta: syncMeta)
        }
        firstUnsaved = nil
        snapshots.then(done)
    }

    /// Forget the saved copy. Goes through the writer so a write already on
    /// its way can't bring the copy back afterwards.
    private func dropSnapshot() {
        saveTask?.cancel()
        saveTask = nil
        firstUnsaved = nil
        snapshots.remove()
    }

    // MARK: Inbox

    /// Every Inbox row (Inbox.items), worked out once per change to `data`
    /// and shared by the Inbox screen, notifications and the icon's number.
    /// Reading `data` here keeps a screen that calls it observing changes.
    /// A change the Inbox doesn't show (my read position) keeps the rows.
    public func inboxItems(me: UInt64) -> [InboxItem] {
        guard let d = data else { return [] }
        if let items = cachedInboxItems(me: me) { return items }
        let items = Inbox.items(d, me: me)
        inboxCache = (dataRevision, me, Inbox.Inputs(d), items)
        return items
    }

    /// The Inbox rows when they are worked out for this copy already.
    public func cachedInboxItems(me: UInt64) -> [InboxItem]? {
        guard let d = data, var c = inboxCache, c.me == me else { return nil }
        if c.rev == dataRevision { return c.items }
        let inputs = Inbox.Inputs(d)
        guard inputs == c.inputs else { return nil }
        c.rev = dataRevision
        c.inputs = inputs
        inboxCache = c
        return c.items
    }

    /// Works the Inbox rows out off the main thread when they aren't
    /// already, and keeps them for `inboxItems`, so a screen or a scan that
    /// asks for them next finds them ready. When the copy changed meanwhile
    /// in a way the Inbox shows, these are the rows of the copy it started
    /// from (asking again gives the newer ones).
    @discardableResult
    public func inboxItemsInBackground(me: UInt64) async -> [InboxItem] {
        if let items = cachedInboxItems(me: me) { return items }
        guard let d = data else { return [] }
        let rev = dataRevision
        let (inputs, items) = await Task.detached(priority: .userInitiated) { (Inbox.Inputs(d), Inbox.items(d, me: me)) }.value
        // the copy may have changed meanwhile: the rows are kept for the
        // copy they were made from, and found again only if they still fit
        if inboxCache?.rev != dataRevision || inboxCache?.me != me {
            inboxCache = (rev, me, inputs, items)
        }
        return cachedInboxItems(me: me) ?? items
    }
}
