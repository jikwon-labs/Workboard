// Shortcuts and Siri: "Add a task", "Show today" and "Join a huddle".
//
// Each opens the app (openAppWhenRun) and does its work there through
// `AppBridge`, which the app fills in once its first window is up (wire in
// WorkboardApp.swift). An action that comes before that waits for it, and
// for the workspace to be open (the saved copy is read after the window is
// up), and a huddle for the connection; when that doesn't come in time, or
// the action can't be done, it fails with a reason Siri and Shortcuts show.
// The phrases Siri knows are in `WorkboardShortcuts`, in English and Korean
// (AppShortcuts.xcstrings).

import AppIntents
import Foundation
import WorkboardKit

/// What the Shortcuts actions reach in the running app.
@MainActor
final class AppBridge {
    static let shared = AppBridge()

    var client: SyncClient?
    var nav: (() -> Nav)?
    var calls: CallManager?

    /// What an action needs before it runs.
    enum Need {
        /// the window only (opening a screen)
        case window
        /// the workspace open
        case workspace
        /// the workspace open and the server connected (a huddle)
        case connection
    }

    /// How long an action waits for what it needs: Siri gives up on an
    /// action before long.
    static let patience: Duration = .seconds(15)

    /// The app is ready.
    func ready(client: SyncClient, nav: @escaping () -> Nav, calls: CallManager) {
        self.client = client
        self.nav = nav
        self.calls = calls
    }

    /// Run `f` once the app has what it needs, or fail with why not.
    func run(_ need: Need = .workspace, _ f: @escaping @MainActor (SyncClient, Nav, CallManager) async throws -> Void) async throws {
        let clock = ContinuousClock()
        let deadline = clock.now + Self.patience
        while true {
            if let client, let nav, let calls {
                if need != .window, client.needsSignIn || client.settings.server.isEmpty { throw ShortcutProblem.signedOut }
                let open = client.data != nil && client.me != nil
                if need == .window || open && (need == .workspace || client.state.isConnected) {
                    return try await f(client, nav(), calls)
                }
                if clock.now >= deadline { throw open ? ShortcutProblem.offline : ShortcutProblem.notOpen }
            } else if clock.now >= deadline {
                throw ShortcutProblem.notOpen
            }
            try await Task.sleep(for: .milliseconds(150))
        }
    }

    /// The conversations to pick from: the open workspace's, or the widget
    /// summary's when the app hasn't opened it yet.
    func conversations() -> [WidgetSnapshot.Conversation] {
        if client?.needsSignIn == true { return [] }
        if let c = client, let me = c.me, c.data != nil {
            return WidgetSnapshot.make(view: c.view, data: c.data!, me: me, workspace: "", day: dayString()).conversations
        }
        return AppGroup.folder.flatMap(WidgetSnapshot.read(from:))?.conversations ?? []
    }
}

/// Why a Shortcuts action couldn't be done, as Siri and Shortcuts say it.
enum ShortcutProblem: Error, CustomLocalizedStringResourceConvertible {
    case notOpen
    case signedOut
    case offline
    case noList
    case notAdded
    case huddleFailed

    var localizedStringResource: LocalizedStringResource {
        switch self {
        case .notOpen: "Workboard couldn't open your workspace in time. Try again."
        case .signedOut: "Sign in to Workboard first."
        case .offline: "Workboard can't reach the server. Try again when you're back online."
        case .noList: "There's no list you can add tasks to."
        case .notAdded: "Workboard couldn't add the task."
        case .huddleFailed: "Workboard couldn't join the huddle."
        }
    }
}

struct AddTaskIntent: AppIntent {
    static let title: LocalizedStringResource = "Add a task"
    static let description = IntentDescription("Adds a task assigned to you in Workboard and opens it.")
    static let openAppWhenRun = true

    @Parameter(title: "Task", requestValueDialog: "What's the task?")
    var name: String

    @Parameter(title: "Due date")
    var due: Date?

    static var parameterSummary: some ParameterSummary {
        Summary("Add \(\.$name) due \(\.$due)")
    }

    init() {}

    @MainActor
    func perform() async throws -> some IntentResult {
        let (text, day) = (name.trimmingCharacters(in: .whitespacesAndNewlines), due.map { dayString($0) })
        guard !text.isEmpty else { return .result() }
        try await AppBridge.shared.run { client, nav, _ in
            guard let list = Self.list(client) else { throw ShortcutProblem.noList }
            let id = client.newId()
            let ok = client.edit { data, me in
                Edits.addTask(&data, list: list, name: text, assignees: [me], me: me, id: id, ts: nowTs())
                if let day { Edits.setDue(&data, task: id, to: day, me: me, ts: nowTs()) }
            }
            guard ok else { throw ShortcutProblem.notAdded }
            nav.open(task: id)
        }
        return .result()
    }

    /// The list a new task goes to: the one picked last in New task, or
    /// the first one there is.
    @MainActor
    static func list(_ client: SyncClient) -> UInt64? {
        let lists = client.editableSpaces.flatMap { s in s.lists + s.folders.flatMap(\.lists) }.map(\.id)
        let last = UInt64(UserDefaults.standard.integer(forKey: "newTask.list"))
        return lists.contains(last) ? last : lists.first
    }
}

struct ShowTodayIntent: AppIntent {
    static let title: LocalizedStringResource = "Show today"
    static let description = IntentDescription("Opens your tasks due today in Workboard.")
    static let openAppWhenRun = true

    init() {}

    @MainActor
    func perform() async throws -> some IntentResult {
        try await AppBridge.shared.run(.window) { _, nav, _ in nav.openURL("workboard://open/today") }
        return .result()
    }
}

/// A conversation of the open workspace, for "Join a huddle".
struct ConversationEntity: AppEntity {
    static let typeDisplayRepresentation: TypeDisplayRepresentation = "Conversation"
    static let defaultQuery = ConversationQuery()

    /// the conversation's id as text (AppEntity ids can't be UInt64)
    var id: String
    var name: String

    var channel: UInt64? { UInt64(id) }

    var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(name)") }
}

struct ConversationQuery: EntityStringQuery {
    init() {}

    @MainActor
    func all() -> [ConversationEntity] {
        AppBridge.shared.conversations().map { ConversationEntity(id: String($0.id), name: $0.name) }
    }

    @MainActor
    func entities(for identifiers: [String]) async throws -> [ConversationEntity] {
        all().filter { identifiers.contains($0.id) }
    }

    @MainActor
    func entities(matching string: String) async throws -> [ConversationEntity] {
        let q = string.lowercased().replacingOccurrences(of: "#", with: "").trimmingCharacters(in: .whitespaces)
        return all().filter { $0.name.lowercased().contains(q) }
    }

    @MainActor
    func suggestedEntities() async throws -> [ConversationEntity] { all() }
}

struct JoinHuddleIntent: AppIntent {
    static let title: LocalizedStringResource = "Join a huddle"
    static let description = IntentDescription("Starts or joins the huddle in a conversation in Workboard.")
    static let openAppWhenRun = true

    @Parameter(title: "Conversation", requestValueDialog: "Which conversation?")
    var conversation: ConversationEntity

    static var parameterSummary: some ParameterSummary {
        Summary("Join the huddle in \(\.$conversation)")
    }

    init() {}

    @MainActor
    func perform() async throws -> some IntentResult {
        guard let ch = conversation.channel else { return .result() }
        try await AppBridge.shared.run(.connection) { client, nav, calls in
            nav.open(channel: ch, parent: nil)
            _ = await calls.start(channel: ch, client: client)
            // (the huddle screen shows why)
            if case .failed = calls.phase { throw ShortcutProblem.huddleFailed }
        }
        return .result()
    }
}

struct WorkboardShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: AddTaskIntent(),
            phrases: [
                "Add a task in \(.applicationName)",
                "New \(.applicationName) task",
            ],
            shortTitle: "Add a task",
            systemImageName: "plus.circle"
        )
        AppShortcut(
            intent: ShowTodayIntent(),
            phrases: [
                "Show today in \(.applicationName)",
                "What's due today in \(.applicationName)",
            ],
            shortTitle: "Today",
            systemImageName: "checklist"
        )
        AppShortcut(
            intent: JoinHuddleIntent(),
            phrases: [
                "Join a huddle in \(.applicationName)",
                "Start a \(.applicationName) huddle",
            ],
            shortTitle: "Join a huddle",
            systemImageName: "headphones"
        )
    }
}
