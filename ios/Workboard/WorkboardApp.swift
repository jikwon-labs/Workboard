// Workboard for iPhone: the same workspace as the Mac app, through the team's
// workboard-server. Screens only; data, merging and the connection live in
// WorkboardKit.
//
// Launch arguments, for UI tests and screenshots (all optional):
//   -wbReset YES         start from nothing (removes this app's saved copy, token and drafts)
//   -wbServer ws://...   server address
//   -wbMe 1              who I am (servers without sign-in)
//   -wbOpen channel:301  a place (inbox, today, upcoming, chats, docs,
//                        tools, search), or task:ID, doc:ID,
//                        thread:CHANNEL:MESSAGE, space:ID, list:SPACE:LIST, app:NAME,
//                        goal:ID, meeting:ID, whiteboard:ID, docfolder:ID,
//                        dashboard:ID, docs:FILTER (mine, wikis, archived...), settings
//   -wbOpenURL URL       open a link at launch, as if tapped (workboard://join?...,
//                        workboard://whiteboard/ID, workboard://doc/ID)
//   -wbNoPasswordAutoFill YES  no saved or strong passwords offered in the
//                        sign-in fields (UI tests type passwords themselves)
//   -wbAskTimeout 2      seconds to wait for the server's answer to an access
//                        or backup request (15 by default)
//   -wbCrash YES         a crash report waits to be sent, as if the app had
//                        crashed before (iOS gives none in the simulator)
//   -wbSlackZip PATH     Settings > Import from Slack reads this .zip instead
//                        of asking for one in Files (out of a UI test's reach)
//
// Links: workboard://join?server=HOST[:PORT]&code=XXXX-XXXX-XXXX&email=...
// (the URL scheme is registered in Config/Info.plist) opens the invite form;
// workboard://whiteboard/ID (the Mac's and this app's Copy link) opens that board.

import SwiftUI
import UIKit
import WorkboardKit

@main
struct WorkboardApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @State private var client: SyncClient
    @State private var windows: Windows
    @State private var calls = CallManager()
    @State private var notifier: Notifier

    init() {
        let args = UserDefaults.standard
        let storage = Storage.standard
        let tokens = KeychainTokenStore()
        if args.bool(forKey: "wbReset") {
            let old = storage.loadSettings().server
            if !old.isEmpty { tokens.setToken(nil, for: old) }
            if let s = args.string(forKey: "wbServer") { tokens.setToken(nil, for: s) }
            for w in storage.loadSaved() { tokens.setToken(nil, for: w.server) }
            try? FileManager.default.removeItem(at: storage.folder)
            // unsent messages are kept apart from the saved copy
            ChatDrafts.removeAll()
            ListPrefsStore.removeAll()
        }
        // the saved copy is read after the first frame (openSaved), except
        // when launch arguments change things that need it at once
        let now = args.bool(forKey: "wbReset") || args.string(forKey: "wbServer") != nil
        let c = SyncClient(storage: storage, tokens: tokens, openLater: !now)
        if let me = args.string(forKey: "wbMe"), let id = UInt64(me) { c.setMe(id) }
        if let server = args.string(forKey: "wbServer") { c.setServer(server) }
        if args.double(forKey: "wbAskTimeout") > 0 { c.askTimeout = args.double(forKey: "wbAskTimeout") }
        if args.bool(forKey: "wbCrash") {
            c.crashStore.keep(CrashReport(id: "sample", version: "0.0.1", os: "iOS 27.1", device: "iPhone18,1",
                                          reason: "EXC_BREAKPOINT (SIGTRAP)", place: "Workboard +0x5678",
                                          stack: "libswiftCore.dylib +0x1234\nWorkboard +0x5678\n", at: Int64(Date().timeIntervalSince1970 * 1000)))
        }
        _client = State(initialValue: c)
        let n = Notifier()
        _notifier = State(initialValue: n)
        // what I read on my other devices while away (a quiet push; iOS may
        // start the app in the background for it, with no screen)
        AppDelegate.quietPush = { part, ws in
            if c.data == nil { await c.openSaved() }
            guard c.takeReadElsewhere(part, workspace: ws) else { return false }
            await n.settle(client: c)
            await withCheckedContinuation { (k: CheckedContinuation<Void, Never>) in c.flushSoon { k.resume() } }
            return true
        }
        let nav = Nav(open: args.string(forKey: "wbOpen"))
        if let u = args.string(forKey: "wbOpenURL") { nav.openURL(u) }
        _windows = State(initialValue: Windows(first: nav, fresh: args.bool(forKey: "wbReset")))
    }

    @Environment(\.scenePhase) private var scenePhase
    @AppStorage("appearance") private var appearance = "system"
    @AppStorage("accent") private var accent = "workboard"

    var body: some Scene {
        // every window has its own Nav (WindowRoot); the first one gets the
        // launch arguments'
        WindowGroup {
            app(WindowRoot())
        }
        .commands { WorkboardCommands(client: client) }
        // a doc, task, whiteboard... in a window of its own ("Open in New
        // Window", Nav(open:)'s words)
        WindowGroup(id: Windows.item, for: String.self) { $open in
            app(WindowRoot(open: open))
        }
        // the huddle beside the work, in a window of its own
        WindowGroup(id: Windows.huddle) {
            app(HuddleWindow())
        }
    }

    func app(_ root: some View) -> some View {
        root
            .environment(client)
            .environment(calls)
            .environment(notifier)
            .environment(windows)
            .tint(Appearance.color(accent))
            .preferredColorScheme(Appearance.scheme(appearance))
            .onAppear(perform: wire)
            .task { await client.openSaved() }
            .task { await notifier.refresh() }
            // the copy is saved a moment after changes; leaving the app
            // writes what isn't saved yet now, since iOS may stop the app
            // before that: off the main thread, and going to the
            // background with time asked of iOS to finish. Back on the
            // screen, the connection iOS may have cut meanwhile is checked
            // at once, so what is written now goes without waiting
            .onChange(of: scenePhase) { _, p in
                if p == .background { saveInBackground() } else if p == .inactive { client.flushSoon {} } else if p == .active { client.cameBack() }
            }
            .onReceive(NotificationCenter.default.publisher(for: UIApplication.willTerminateNotification)) { _ in client.flushSnapshot() }
            // signed out here or by the server: the account's widgets, icon
            // number, clock notices and huddle go with it
            .onChange(of: client.needsSignIn) { _, out in
                guard out else { return }
                notifier.signedOut()
                if calls.isActive { Task { await calls.leave() } }
            }
    }

    func saveInBackground() {
        let task = BackgroundTask()
        task.id = UIApplication.shared.beginBackgroundTask(withName: "Save the workspace") { task.end() }
        client.flushSoon { DispatchQueue.main.async { task.end() } }
    }

    /// Once, whichever window comes first. Notifications and what is on
    /// screen go by the window used last (Windows.key).
    func wire() {
        if client.state == .idle, !client.settings.server.isEmpty { client.connect() }
        guard !windows.wired else { return }
        windows.wired = true
        KeyFocus.shared.start()
        let (c, n, w) = (client, notifier, windows)
        let huddle = calls
        n.huddleHere = { huddle.isActive ? huddle.channel : nil }
        AppBridge.shared.ready(client: c, nav: { w.key }, calls: huddle)
        c.onUpdate = { n.scanSoon(client: c, nav: w.key) }
        CrashWatch.shared.onNew = { c.sendCrashes() }
        // another workspace opens: the huddle in this one ends
        c.onLeavingWorkspace = { huddle.workspaceLeft() }
        n.scan(client: c, nav: w.key) // the first look only remembers what is there
        appDelegate.currentChannel = { w.key.currentChannel }
        appDelegate.otherWorkspace = { ws in c.savedWorkspace(pushKey: ws) != nil }
        // a push from a workspace kept on this iPhone opens that workspace first
        let open: (PushTarget, String?) -> Void = { target, ws in
            if let saved = c.savedWorkspace(pushKey: ws) { c.switchTo(saved) }
            let nv = w.key
            switch target {
            case .chat(let ch, let thread): nv.open(channel: ch, parent: thread)
            case .task(let id): nv.open(task: id)
            case .goal(let id): nv.open(goal: id)
            case .board(let b, let c): nv.open(board: b, comment: c)
            case .doc(let d, let c): nv.open(doc: d, comment: c)
            // people joining: no screen of its own here, so the app opens where it was
            case .people, .none: break
            }
        }
        appDelegate.onOpen = open
        if let (target, ws) = appDelegate.pendingOpen {
            appDelegate.pendingOpen = nil
            open(target, ws)
        }
        appDelegate.onDeviceToken = { hex in
            #if DEBUG
            c.setPushToken(hex, env: "development")
            #else
            c.setPushToken(hex, env: "production")
            #endif
        }
    }
}

/// What is open: one stack of screens on top of Home, so links,
/// notifications and launch arguments can jump straight to a screen and
/// "<" always goes one step up.
@MainActor
@Observable
final class Nav {
    enum Route: Hashable {
        case place(Place)
        case search
        case channel(UInt64)
        case thread(channel: UInt64, message: UInt64)
        case space(UInt64)
        case list(UInt64)
        case task(UInt64)
        case doc(UInt64)
        /// a space's docs (nil: docs in no space)
        case docsIn(space: UInt64?)
        /// a Docs folder's page
        case docFolder(UInt64)
        /// a Docs filter's page (DocFilter's raw value)
        case docsFilter(String)
        case statuses(UInt64)
        case app(String)
        case goal(UInt64)
        case meeting(UInt64)
        case whiteboard(UInt64)
        case dashboard(UInt64)

        /// A page people look at together (HereViews.swift): following
        /// someone opens their next page in its place.
        var isHerePage: Bool {
            switch self {
            case .doc, .whiteboard, .dashboard, .list: return true
            default: return false
            }
        }

        /// A screen that lists things: the middle column of a wide window
        /// (WideViews.swift). What opens from it goes to the right column.
        var isList: Bool {
            switch self {
            case .place, .search, .space, .list, .docsIn, .docFolder, .docsFilter, .app: return true
            default: return false
            }
        }

        /// How a new window is told to open it (Nav(open:)'s words), for
        /// the things that can have a window of their own.
        var windowKey: String? {
            switch self {
            case .task(let id): return "task:\(id)"
            case .doc(let id): return "doc:\(id)"
            case .whiteboard(let id): return "whiteboard:\(id)"
            case .channel(let id): return "channel:\(id)"
            case .dashboard(let id): return "dashboard:\(id)"
            case .goal(let id): return "goal:\(id)"
            case .meeting(let id): return "meeting:\(id)"
            default: return nil
            }
        }
    }

    /// The screens open, the first over Home. A wide window shows the same
    /// path as columns (Nav.split).
    var path: [Route] = [] { didSet { history.changed(from: oldValue, to: path) } }
    /// What Back took away, for Forward (Cmd+]).
    private(set) var history = RouteHistory<Route>()
    /// This window is wide (an iPad): sidebar, lists and what's open side by side.
    var wide = false
    /// The wide window's columns: all three, or only the right one (a
    /// window opened for one doc or task, or Cmd+\).
    var columns: NavigationSplitViewVisibility = .all
    /// What the keyboard's Cmd+N (a task) or Cmd+G (a message) asked to make.
    var creating: NewItemSheet.Kind?
    /// The keyboard's R asked for a new reminder.
    var creatingReminder = false
    /// Opens the find bar of the conversation open in this window (Cmd+F):
    /// set by the conversation (`channel`) while it shows, nil when none is.
    var find: (channel: UInt64, open: () -> Void)?
    var showSettings = false
    /// An invite link just opened, waiting for RootView to act on it.
    var openedLink: InviteLink?
    /// An invite link for the sign-in screen to fill in.
    var invite: InviteLink?
    /// Asking before leaving a signed-in server for an invite link.
    var confirmSwitch: InviteLink?
    var confirmSignOut: InviteLink?
    /// A sign-in was sent (a code from the computer, its QR code, or a
    /// form): show a spinner instead of the setup form until the workspace
    /// arrives or the server turns the sign-in down.
    var openingWorkspace = false
    /// A doc made with the New button, to open in edit mode.
    var newDoc: UInt64?

    /// `open`: inbox, today, upcoming, chats, ai, docs, tools, search,
    /// channel:ID, thread:CHANNEL:MESSAGE, task:ID, list:SPACE:LIST, doc:ID,
    /// app:NAME, goal:ID, meeting:ID, whiteboard:ID, docfolder:ID or settings.
    init(open: String? = nil) {
        guard let open else { return }
        if let p = Place(rawValue: open) { path = [.place(p)]; return }
        if open == "search" { path = [.search]; return }
        let parts = open.split(separator: ":").map(String.init)
        let ids = parts.dropFirst().compactMap { UInt64($0) }
        switch (parts.first, ids.count) {
        case ("channel", 1): path = [.place(.chats), .channel(ids[0])]
        case ("thread", 2): path = [.place(.chats), .channel(ids[0]), .thread(channel: ids[0], message: ids[1])]
        case ("task", 1): path = [.task(ids[0])]
        case ("space", 1): path = [.space(ids[0])]
        case ("list", 2): path = [.space(ids[0]), .list(ids[1])]
        case ("doc", 1): path = [.place(.docs), .doc(ids[0])]
        case ("docfolder", 1): path = [.place(.docs), .docFolder(ids[0])]
        case ("docs", _) where parts.count == 2: path = [.place(.docs), .docsFilter(parts[1])]
        case ("settings", _): showSettings = true
        case ("app", _) where parts.count == 2: path = [.place(.tools), .app(parts[1])]
        case ("goal", 1): path = [.place(.tools), .app("goals"), .goal(ids[0])]
        case ("meeting", 1): path = [.place(.tools), .app("meetings"), .meeting(ids[0])]
        case ("whiteboard", 1): path = Nav.path(to: .whiteboard(ids[0]))
        case ("dashboard", 1): path = [.place(.tools), .app("dashboards"), .dashboard(ids[0])]
        default: break
        }
    }

    /// A link opened from outside the app or tapped in it: an invite (for
    /// RootView to act on), or a link to one thing in the workspace.
    func openURL(_ s: String) {
        // the widgets' links: a place, or a conversation (the huddle's Live Activity)
        if let rest = s.lowercased().split(separator: "?").first.map(String.init), rest.hasPrefix("workboard://open/") || rest.hasPrefix("workboard://chat/") {
            let tail = String(rest.dropFirst("workboard://".count))
            let parts = tail.split(separator: "/").map(String.init)
            if parts.count == 2 {
                if parts[0] == "open", let p = Place(rawValue: parts[1]) {
                    showSettings = false
                    path = [.place(p)]
                } else if parts[0] == "chat", let ch = UInt64(parts[1]) {
                    open(channel: ch, parent: nil)
                }
            }
            return
        }
        if let link = InviteLink.parse(s) {
            openedLink = link
        } else if let item = ItemLink.parse(s) {
            showSettings = false
            path = Nav.path(to: item)
        }
    }

    /// The screens a link to one thing opens, with the ones above it so "<"
    /// goes where the thing lives.
    static func path(to link: ItemLink) -> [Route] {
        switch link {
        case .whiteboard(let id): return [.place(.tools), .app("whiteboards"), .whiteboard(id)]
        case .task(let id): return [.task(id)]
        case .doc(let id): return [.place(.docs), .doc(id)]
        }
    }

    /// Open a conversation (and a thread in it) from a notification.
    func open(channel: UInt64, parent: UInt64?) {
        showSettings = false
        path = [.place(.chats), .channel(channel)] + (parent.map { [.thread(channel: channel, message: $0)] } ?? [])
    }

    /// A whiteboard comment to open once its board shows (a reply's
    /// notification or Inbox row): WhiteboardCanvas opens it and clears this.
    var boardComment: BoardCommentLink?

    /// Open a whiteboard with one of its comments (a reply's notification).
    func open(board: UInt64, comment: UInt64) {
        showSettings = false
        boardComment = BoardCommentLink(board: board, comment: comment)
        path = Nav.path(to: .whiteboard(board))
    }

    /// A comment on a doc's text to open once its doc shows (a
    /// notification or Inbox row): DocDetailView opens its card, scrolls to
    /// its stretch and clears this.
    var docComment: DocCommentLink?

    /// Open a doc with one of its comments (a comment's notification).
    func open(doc: UInt64, comment: UInt64) {
        showSettings = false
        docComment = DocCommentLink(doc: doc, comment: comment)
        path = Nav.path(to: .doc(doc))
    }

    /// Open a task from a reminder.
    func open(task: UInt64) {
        showSettings = false
        path = [.task(task)]
    }

    /// Open a goal from a notification (its milestones).
    func open(goal: UInt64) {
        showSettings = false
        path = [.place(.tools), .app("goals"), .goal(goal)]
    }

    /// The wide window's columns for a path (lists in the middle, the rest
    /// on the right; Inbox in the middle when nothing is open).
    static let split = SplitPath<Route>(fallback: .place(.inbox)) { $0.isList }

    /// Open a screen from one in `column`: on the iPhone it goes on top;
    /// in a wide window the sidebar starts over and a list's row replaces
    /// what the right column shows.
    func push(_ route: Route, from column: NavColumn) {
        path = Nav.split.push(route, from: wide ? column : .single, onto: path)
    }

    /// Cmd+[ : one screen back.
    func back() {
        if !path.isEmpty { path.removeLast() }
    }

    /// Cmd+] : the screen Back took away.
    func forward() {
        if let p = history.forwardPath(from: path) { path = p }
    }

    var canGoForward: Bool { !history.forward.isEmpty }

    /// The task on screen, if any (no notification for it).
    var currentTask: UInt64? {
        if case .task(let id)? = path.last { return id }
        return nil
    }

    /// The conversation on screen, if any (no notification for it).
    var currentChannel: UInt64? {
        switch path.last {
        case .channel(let c)?: return c
        case .thread(let c, _)?: return c
        default: return nil
        }
    }
}

/// Time asked of iOS to finish something after the app left the screen.
final class BackgroundTask: @unchecked Sendable {
    var id = UIBackgroundTaskIdentifier.invalid

    /// Done (or out of time): give the time back, once.
    func end() {
        guard id != .invalid else { return }
        UIApplication.shared.endBackgroundTask(id)
        id = .invalid
    }
}

/// A comment on a doc's text, to open from a notification or the Inbox.
struct DocCommentLink: Hashable {
    let doc: UInt64
    let comment: UInt64
}

/// A comment on a whiteboard, to open from a notification or the Inbox.
struct BoardCommentLink: Hashable {
    let board: UInt64
    let comment: UInt64
}
