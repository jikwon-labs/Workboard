import SwiftUI
import UniformTypeIdentifiers
import WorkboardKit

// The iPad: a wide window shows Home as a sidebar, the lists in the middle
// and what was opened from them on the right (NavigationSplitView), driven
// by the same Nav.path as the iPhone's one stack (SplitPath in WorkboardKit),
// so a window that goes narrow keeps its place. Every window has its own
// Nav; a doc, task or whiteboard can open in a window of its own; the
// huddle sits in a panel beside the work or in its own window; and the
// Mac's keyboard shortcuts are in the menus (the iPad's Cmd-hold list).

// MARK: windows

/// The app's windows: who has which Nav, and which was used last (where
/// notifications open, and whose screen they don't need to announce).
@MainActor
@Observable
final class Windows {
    /// The WindowGroup for a doc, task, whiteboard... of its own.
    static let item = "item"
    /// The WindowGroup for the huddle.
    static let huddle = "huddle"
    /// Dragging a row to the screen's edge makes a window for it.
    static let activity = "com.seojigwon.workboard.open"

    @ObservationIgnored var wired = false
    /// The launch arguments' Nav, for the first window.
    @ObservationIgnored private var first: Nav?
    /// Started from nothing (-wbReset, the UI tests): one window, whatever
    /// iPadOS kept from the last run.
    @ObservationIgnored private let fresh: Bool
    /// The window used last.
    var key: Nav
    /// The huddle has a window of its own open: no panel beside the work.
    var huddleWindowOpen = false

    init(first: Nav, fresh: Bool = false) {
        self.first = first
        self.fresh = fresh
        key = first
    }

    /// The next window is a fresh start's first: it closes the others.
    var nextIsOnly: Bool { fresh && first != nil }

    /// A new window's Nav: the launch arguments' for the first, one thing
    /// alone for a window opened for it, Home for the rest. In a fresh
    /// start the first window to show gets the launch arguments' even when
    /// it is one iPadOS brought back from a window opened for one thing.
    func makeNav(open: String?) -> Nav {
        if fresh, let f = first {
            first = nil
            return f
        }
        if let open {
            let nav = Nav(open: open)
            if nav.path.last?.windowKey != nil { nav.columns = .detailOnly }
            return nav
        }
        if let f = first {
            first = nil
            return f
        }
        return Nav()
    }

    /// What a dragged row carries so that dropping it at the screen's edge
    /// opens it in a new window.
    static func itemProvider(_ route: Nav.Route) -> NSItemProvider {
        let provider = NSItemProvider()
        if let key = route.windowKey {
            let a = NSUserActivity(activityType: activity)
            a.userInfo = ["open": key]
            a.targetContentIdentifier = key
            provider.registerObject(a, visibility: .all)
            if let link = route.itemLink { provider.registerObject(link.url as NSString, visibility: .all) }
        }
        return provider
    }
}

extension Nav.Route {
    /// The workboard:// link for it, where it has one.
    var itemLink: ItemLink? {
        switch self {
        case .task(let id): return .task(id)
        case .doc(let id): return .doc(id)
        case .whiteboard(let id): return .whiteboard(id)
        default: return nil
        }
    }
}

/// iPadOS brings back the windows of the last run. A fresh start closes
/// them all but the one it shows, or a window a test opened (a doc of its
/// own) would come up in front in the next test.
private struct OnlyWindow: UIViewRepresentable {
    func makeUIView(context: Context) -> UIView { Probe() }
    func updateUIView(_ view: UIView, context: Context) {}

    final class Probe: UIView {
        override func didMoveToWindow() {
            super.didMoveToWindow()
            guard let mine = window?.windowScene?.session else { return }
            for s in UIApplication.shared.openSessions where s != mine {
                UIApplication.shared.requestSceneSessionDestruction(s, options: nil)
            }
        }
    }
}

/// One window: its own Nav over the app.
struct WindowRoot: View {
    @Environment(Windows.self) private var windows
    @Environment(\.scenePhase) private var phase
    /// Nav(open:)'s words for a window opened for one thing.
    var open: String?
    @State private var nav: Nav?
    /// A fresh start's window, which closes the ones iPadOS brought back.
    @State private var only = false

    var body: some View {
        if let nav {
            RootView()
                .environment(nav)
                .focusedSceneValue(\.nav, nav)
                .onOpenURL { url in nav.openURL(url.absoluteString) }
                .onChange(of: phase, initial: true) { if phase == .active { windows.key = nav } }
                .onAppear { windows.key = nav }
                // a row dragged to the screen's edge
                .onContinueUserActivity(Windows.activity) { a in
                    guard let s = a.userInfo?["open"] as? String else { return }
                    let opened = Nav(open: s)
                    nav.path = opened.path
                    nav.columns = .detailOnly
                }
                .background { if only { OnlyWindow().frame(width: 0, height: 0) } }
        } else {
            Color(.systemBackground).ignoresSafeArea()
                .onAppear {
                    only = windows.nextIsOnly
                    nav = windows.makeNav(open: open)
                }
        }
    }
}

/// Whether a text box (a field, a message box, a doc) has the keyboard,
/// kept for the single-key shortcuts: they are left out of the menu while
/// one does, so the key types its letter as usual.
@MainActor @Observable
final class KeyFocus {
    static let shared = KeyFocus()
    private(set) var typing = false
    @ObservationIgnored private var observers: [NSObjectProtocol] = []

    func start() {
        guard observers.isEmpty else { return }
        let names = [UITextField.textDidBeginEditingNotification, UITextField.textDidEndEditingNotification,
                     UITextView.textDidBeginEditingNotification, UITextView.textDidEndEditingNotification]
        for name in names {
            observers.append(NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { _ in
                // after the change has settled (moving from one box to the next ends one and begins the other)
                Task { @MainActor in KeyFocus.shared.check() }
            })
        }
    }

    func check() {
        let now = UIResponder.wbFirst is UIKeyInput
        if now != typing { typing = now }
    }
}

extension UIResponder {
    @MainActor private static weak var found: UIResponder?

    /// The keyboard's first responder in the app, if any.
    @MainActor static var wbFirst: UIResponder? {
        found = nil
        UIApplication.shared.sendAction(#selector(wbFound), to: nil, from: nil, for: nil)
        return found
    }

    @MainActor @objc private func wbFound() { UIResponder.found = self }
}

struct NavFocusKey: FocusedValueKey {
    typealias Value = Nav
}

extension FocusedValues {
    /// The Nav of the window the keyboard is in.
    var nav: Nav? {
        get { self[NavFocusKey.self] }
        set { self[NavFocusKey.self] = newValue }
    }
}

private struct NavColumnKey: EnvironmentKey {
    static let defaultValue = NavColumn.single
}

extension EnvironmentValues {
    /// Which column of the window a screen is in (NavColumn).
    var navColumn: NavColumn {
        get { self[NavColumnKey.self] }
        set { self[NavColumnKey.self] = newValue }
    }
}

/// "Open in New Window", where the iPad has windows (not on the iPhone).
struct NewWindowButton: View {
    let route: Nav.Route
    @Environment(\.openWindow) private var openWindow
    @Environment(\.supportsMultipleWindows) private var multiple

    var body: some View {
        if multiple, let key = route.windowKey {
            Button { openWindow(id: Windows.item, value: key) } label: {
                Label("Open in New Window", systemImage: "macwindow.badge.plus")
            }
        }
    }
}

extension View {
    /// Can be dragged to the screen's edge for a window of its own (iPad).
    func windowDrag(_ route: Nav.Route) -> some View {
        onDrag { Windows.itemProvider(route) }
    }
}

// MARK: the wide window

/// Sidebar, lists and what's open, as the Mac's window.
struct WideScreen: View {
    @Environment(Nav.self) private var nav
    @Environment(SyncClient.self) private var client

    var body: some View {
        @Bindable var nav = nav
        let (list, detail) = Nav.split.split(nav.path)
        Group {
            if detail.isEmpty, case .list? = list.last {
                // a task list with nothing open from it takes the room of
                // the right column too, as the Mac's list fills its window:
                // wide enough for its fields as columns (TaskListColumns).
                // Opening a task brings the right column back.
                NavigationSplitView(columnVisibility: listAloneColumns) {
                    sidebar
                } detail: {
                    lists(list)
                }
            } else {
                NavigationSplitView(columnVisibility: $nav.columns) {
                    sidebar
                } content: {
                    lists(list)
                        .navigationSplitViewColumnWidth(min: 320, ideal: 400, max: 520)
                } detail: {
                    // what was opened from the list is the column's first screen
                    // (no "<" to an empty column), what was opened from it goes on top
                    NavigationStack(path: Binding(
                        get: { Array(Nav.split.split(nav.path).detail.dropFirst()) },
                        set: { tail in
                            let first = Nav.split.split(nav.path).detail.prefix(1)
                            nav.path = Nav.split.settingDetail(first + tail, in: nav.path)
                        }
                    )) {
                        if let first = detail.first, exists(first) {
                            RouteView(route: first).wbDestinations()
                        } else {
                            NothingOpen().wbDestinations()
                        }
                    }
                    .id(detail.first)
                    .environment(\.navColumn, .detail)
                }
            }
        }
        .navigationSplitViewStyle(.balanced)
        // a task opened alone (a reminder, a link) shows its list beside it
        .onChange(of: nav.path, initial: true) { _, path in
            if case .task(let id)? = path.first, let t = client.view.tasks.first(where: { $0.id == id }) {
                let space = client.view.space(ofList: t.listId).map { [Nav.Route.space($0.id)] } ?? []
                nav.path = space + [.list(t.listId)] + path
            }
        }
        // all three columns where they fit (landscape); the list and what's
        // open where they don't (portrait), the sidebar a tap away. Only
        // when the width crosses over, so a column hidden by hand stays hidden.
        .background {
            GeometryReader { geo in
                Color.clear.onChange(of: geo.size.width >= WideScreen.allColumns, initial: true) { _, roomy in
                    guard nav.columns != .detailOnly else { return }
                    nav.columns = roomy ? .all : .doubleColumn
                }
            }
        }
    }

    /// Wide enough for the sidebar, the list and something open beside them.
    static let allColumns: CGFloat = 1100

    /// Home's places and spaces.
    var sidebar: some View {
        HomeView()
            .environment(\.navColumn, .sidebar)
            .navigationSplitViewColumnWidth(min: 260, ideal: 300, max: 360)
    }

    /// The middle column's stack: the lists at the start of the path.
    func lists(_ list: [Nav.Route]) -> some View {
        NavigationStack(path: Binding(
            get: { Array(Nav.split.split(nav.path).list.dropFirst()) },
            set: { nav.path = Nav.split.settingContent($0, in: nav.path) }
        )) {
            RouteView(route: list[0]).wbDestinations()
        }
        .id(list[0])
        .environment(\.navColumn, .content)
    }

    /// The columns while a task list is alone beside the sidebar: the
    /// sidebar where all three columns would show, the list alone where
    /// the sidebar would be hidden. Hiding or showing the sidebar here
    /// carries over to the three columns.
    var listAloneColumns: Binding<NavigationSplitViewVisibility> {
        Binding(
            get: { nav.columns == .all ? .all : .detailOnly },
            set: { v in
                let now: NavigationSplitViewVisibility = nav.columns == .all ? .all : .detailOnly
                guard v != now else { return }
                nav.columns = v == .detailOnly ? .doubleColumn : .all
            }
        )
    }

    /// A deleted task, doc or conversation leaves the right column empty
    /// (its screen's own "close after delete" has no stack to leave).
    func exists(_ route: Nav.Route) -> Bool {
        let v = client.view
        switch route {
        case .task(let id): return v.tasks.contains { $0.id == id }
        case .doc(let id): return v.visibleDocs(me: client.me ?? 0).contains { $0.id == id }
        case .channel(let id), .thread(let id, _): return v.channels.contains { $0.id == id }
        default: return true
        }
    }
}

/// The right column with nothing open in it.
struct NothingOpen: View {
    var body: some View {
        VStack(spacing: 12) {
            WMark().frame(width: 56, height: 56).opacity(0.35)
            Text("Nothing open").font(.title3.weight(.semibold)).foregroundStyle(.secondary)
            Text("Pick a conversation, task or doc to open it here.")
                .font(.subheadline)
                .foregroundStyle(.tertiary)
                .multilineTextAlignment(.center)
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Calm.page)
        .toolbar(.hidden, for: .navigationBar)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("nothingOpen")
    }
}

extension View {
    /// A row shown as picked while its screen is open beside it: in the
    /// sidebar, the list in the middle; in the middle, what is on the right.
    func sidebarPicked(_ route: Nav.Route) -> some View {
        modifier(SidebarPicked(route: route))
    }
}

private struct SidebarPicked: ViewModifier {
    @Environment(Nav.self) private var nav
    @Environment(\.navColumn) private var column

    let route: Nav.Route

    func body(content: Content) -> some View {
        let split = Nav.split.split(nav.path)
        let picked = column == .sidebar ? split.list.first == route : column == .content && split.detail.first == route
        if picked {
            content
                .listRowBackground(Color.accentColor.opacity(0.14))
                .accessibilityAddTraits(.isSelected)
        } else {
            content
        }
    }
}

// MARK: the huddle beside the work

/// Where the huddle screen is: over everything (the iPhone), in a panel
/// beside the work, or in a window of its own.
enum HuddlePlace {
    case cover, panel, window
}

private struct HuddlePlaceKey: EnvironmentKey {
    static let defaultValue = HuddlePlace.cover
}

extension EnvironmentValues {
    var huddlePlace: HuddlePlace {
        get { self[HuddlePlaceKey.self] }
        set { self[HuddlePlaceKey.self] = newValue }
    }
}

/// The huddle in a window of its own: closes when the huddle ends.
struct HuddleWindow: View {
    @Environment(CallManager.self) private var calls
    @Environment(Windows.self) private var windows
    @Environment(\.dismissWindow) private var dismissWindow

    var body: some View {
        Group {
            if calls.phase == .idle {
                ContentUnavailableView("No huddle", systemImage: "headphones")
            } else {
                CallView()
            }
        }
        .environment(\.huddlePlace, .window)
        .onAppear { windows.huddleWindowOpen = true }
        .onDisappear { windows.huddleWindowOpen = false }
        .onChange(of: calls.phase) { if calls.phase == .idle { dismissWindow(id: Windows.huddle) } }
    }
}

// MARK: keyboard

extension NewItemSheet.Kind: Identifiable {
    var id: Self { self }
}

extension KeyCommand {
    var swiftUI: KeyboardShortcut {
        var m: EventModifiers = []
        if modifiers.contains(.command) { m.insert(.command) }
        if modifiers.contains(.shift) { m.insert(.shift) }
        if modifiers.contains(.option) { m.insert(.option) }
        if modifiers.contains(.control) { m.insert(.control) }
        return KeyboardShortcut(KeyEquivalent(key), modifiers: m)
    }
}

/// The Mac's shortcuts (KeyCommands), in the menus of the window the
/// keyboard is in: the iPad lists them when Cmd is held down.
struct WorkboardCommands: Commands {
    let client: SyncClient
    @FocusedValue(\.nav) private var nav
    @Environment(\.openWindow) private var openWindow

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            key(.newTask, "New Task") { nav?.creating = .task }
            key(.newMessage, "New Message") { nav?.creating = .message }
            key(.newWindow, "New Window", enabled: true) { openWindow(id: Windows.item, value: "inbox") }
            // the Mac's single keys (T, Option+T, R, N, P): only while no
            // text box has the keyboard, so they never take a typed letter
            if !KeyFocus.shared.typing {
                ForEach(KeyCommands.letters, id: \.self) { k in
                    Button(LocalizedStringKey(k.title)) { letter(k.action) }
                        .keyboardShortcut(k.swiftUI)
                        .disabled(nav == nil)
                }
            }
        }
        CommandGroup(replacing: .appSettings) {
            key(.settings, "Settings…") { nav?.showSettings = true }
        }
        CommandMenu("Go") {
            ForEach(KeyCommands.all.filter { $0.action == .quickFind }, id: \.self) { k in
                Button("Quick find") { nav?.push(.search, from: .sidebar) }
                    .keyboardShortcut(k.swiftUI)
                    .disabled(nav == nil)
            }
            key(.find, "Find in a conversation", enabled: nav?.find != nil) { nav?.find?.open() }
            key(.back, "Back", enabled: !(nav?.path.isEmpty ?? true)) { nav?.back() }
            key(.forward, "Forward", enabled: nav?.canGoForward ?? false) { nav?.forward() }
            key(.toggleSidebar, "Show or hide the sidebar", enabled: nav?.wide ?? false) {
                guard let nav else { return }
                nav.columns = nav.columns == .detailOnly ? .all : .detailOnly
            }
            Divider()
            ForEach(Array(shownPlaces.prefix(9).enumerated()), id: \.offset) { n, p in
                key(.place(n), LocalizedStringKey(p.title)) { nav?.push(.place(p), from: .sidebar) }
            }
        }
        CommandMenu("Task") {
            ForEach([1, 2, 3, 4, 0], id: \.self) { p in
                key(.priority(p), LocalizedStringKey(Edits.priorityLabels[p]), enabled: nav?.currentTask != nil) {
                    guard let id = nav?.currentTask else { return }
                    client.edit { d, me in Edits.setPriority(&d, task: id, to: p, me: me, ts: nowTs()) }
                }
            }
        }
    }

    func letter(_ action: KeyCommand.Action) {
        guard let nav, nav.creating == nil, !nav.creatingReminder, !nav.showSettings else { return }
        switch action {
        case .newTask: nav.creating = .task
        case .newReminder: nav.creatingReminder = true
        case .notepad: nav.path = KeyCommands.togglingNotepad(.app("notepad"), in: nav.path)
        default: break
        }
    }

    /// Home's places in the sidebar's order (Settings > Show on Home).
    var shownPlaces: [Place] {
        Place.allCases.filter { !$0.canHide || UserDefaults.standard.object(forKey: $0.shownKey) as? Bool ?? true }
    }

    func key(_ action: KeyCommand.Action, _ title: LocalizedStringKey, enabled: Bool? = nil, run: @escaping () -> Void) -> some View {
        Button(title, action: run)
            .keyboardShortcut(KeyCommands.command(for: action)!.swiftUI)
            .disabled(!(enabled ?? (nav != nil)))
    }
}

// MARK: dropping files

/// Files dropped from another app (Files, Photos, Safari... beside it on an
/// iPad): each copied to a folder of this app's own, since the dropped
/// copy is gone once the drop is over.
enum DroppedFiles {
    @MainActor
    static func load(_ providers: [NSItemProvider], each: @escaping @MainActor (URL) -> Void) {
        for p in providers {
            // a picture from Photos has no file name: an image type comes first
            let type = p.registeredTypeIdentifiers.first { UTType($0)?.conforms(to: .data) == true } ?? UTType.item.identifier
            _ = p.loadFileRepresentation(forTypeIdentifier: type) { url, _ in
                guard let url else { return }
                let dir = FileManager.default.temporaryDirectory.appendingPathComponent("drop-\(UUID().uuidString)", isDirectory: true)
                let name = p.suggestedName.map { n in url.pathExtension.isEmpty || n.hasSuffix(".\(url.pathExtension)") ? n : "\(n).\(url.pathExtension)" } ?? url.lastPathComponent
                let dest = dir.appendingPathComponent(name)
                do {
                    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                    try FileManager.default.copyItem(at: url, to: dest)
                } catch { return }
                Task { @MainActor in each(dest) }
            }
        }
    }
}

extension View {
    /// Takes files dropped from another app, with an outline while they
    /// are over it.
    func fileDrop(enabled: Bool, each: @escaping @MainActor (URL) -> Void) -> some View {
        modifier(FileDrop(enabled: enabled, each: each))
    }
}

private struct FileDrop: ViewModifier {
    let enabled: Bool
    let each: @MainActor (URL) -> Void
    @State private var over = false

    func body(content: Content) -> some View {
        content
            .overlay {
                if over {
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(Color.wbAccent, lineWidth: 2)
                        .background(Color.wbAccent.opacity(0.06))
                        .allowsHitTesting(false)
                }
            }
            .onDrop(of: enabled ? [.item] : [], isTargeted: $over) { providers in
                // a file has a name, or is data that isn't text (a task
                // dragged from a list carries only its link)
                let files = providers.filter { p in
                    p.suggestedName != nil || p.registeredTypeIdentifiers.contains { id in
                        UTType(id).map { $0.conforms(to: .data) && !$0.conforms(to: .text) } ?? false
                    }
                }
                guard enabled, !files.isEmpty else { return false }
                DroppedFiles.load(files, each: each)
                return true
            }
    }
}

/// A file dropped on a task: up to the team server, then onto the task
/// (as Attach file in its details does).
@MainActor
func attachFile(_ url: URL, toTask tid: UInt64, client: SyncClient) {
    let f = PendingFile()
    let (server, auth) = (client.settings.server, client.fileAuth)
    Task {
        await uploadFile(url, server: server, auth: auth, into: f)
        if let a = f.attachment {
            client.edit { d, me in Edits.addTaskAttachment(&d, task: tid, attachment: a, me: me, ts: nowTs()) }
        }
    }
}

extension View {
    /// A task dragged from a list and dropped here is due on `day` (nil:
    /// no date), as dragging a task onto a day on the Mac.
    func taskDrop(day: String?, client: SyncClient) -> some View {
        modifier(TaskDrop(day: day, client: client))
    }
}

private struct TaskDrop: ViewModifier {
    let day: String?
    let client: SyncClient
    @State private var over = false

    func body(content: Content) -> some View {
        content
            .background {
                if over { RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Color.wbAccent.opacity(0.15)).padding(-6) }
            }
            .onDrop(of: [.plainText], isTargeted: $over) { providers in
                guard client.canEdit, let p = providers.first(where: { $0.canLoadObject(ofClass: NSString.self) }) else { return false }
                _ = p.loadObject(ofClass: NSString.self) { s, _ in
                    guard let s = s as? String, case .task(let id)? = ItemLink.parse(s) else { return }
                    Task { @MainActor in
                        guard let t = client.view.tasks.first(where: { $0.id == id }), client.canEdit(task: t) else { return }
                        client.edit { d, me in Edits.setDue(&d, task: id, to: day, me: me, ts: nowTs()) }
                    }
                }
                return true
            }
    }
}

// MARK: popovers

extension View {
    /// A small form opened from this button: a popover by it in a wide
    /// window (iPad), the usual sheet on the iPhone. `height`: for a list
    /// or a form that scrolls (they have no height of their own); without
    /// it the popover is as tall as what it shows.
    func quickSheet<Sheet: View>(isPresented: Binding<Bool>, width: CGFloat = 460, height: CGFloat? = nil, @ViewBuilder content: @escaping () -> Sheet) -> some View {
        modifier(QuickSheet(isPresented: isPresented, width: width, height: height, sheet: content))
    }

    /// The same for a sheet shown for an item.
    func quickSheet<Item: Identifiable, Sheet: View>(item: Binding<Item?>, width: CGFloat = 460, height: CGFloat? = nil, @ViewBuilder content: @escaping (Item) -> Sheet) -> some View {
        modifier(QuickItemSheet(item: item, width: width, height: height, sheet: content))
    }
}

/// A popover's size: the width given, and the height given or what it shows.
private struct PopoverSize: ViewModifier {
    let width: CGFloat
    let height: CGFloat?

    func body(content: Content) -> some View {
        if let height {
            content.frame(width: width, height: height)
        } else {
            content.frame(width: width).fixedSize(horizontal: false, vertical: true)
        }
    }
}

private struct QuickSheet<Sheet: View>: ViewModifier {
    /// (a split view's columns are all "compact": the column says whether
    /// the window is wide)
    @Environment(\.navColumn) private var column
    @Binding var isPresented: Bool
    let width: CGFloat
    let height: CGFloat?
    let sheet: () -> Sheet

    func body(content: Content) -> some View {
        if column != .single {
            content.popover(isPresented: $isPresented) {
                sheet().modifier(PopoverSize(width: width, height: height))
            }
        } else {
            content.sheet(isPresented: $isPresented, content: sheet)
        }
    }
}

private struct QuickItemSheet<Item: Identifiable, Sheet: View>: ViewModifier {
    @Environment(\.navColumn) private var column
    @Binding var item: Item?
    let width: CGFloat
    let height: CGFloat?
    let sheet: (Item) -> Sheet

    func body(content: Content) -> some View {
        if column != .single {
            content.popover(item: $item) { i in
                sheet(i).modifier(PopoverSize(width: width, height: height))
            }
        } else {
            content.sheet(item: $item, content: sheet)
        }
    }
}
