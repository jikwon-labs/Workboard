// Shortcuts and Siri on the Mac: "Add a task", "Show today" and "Join a
// huddle", the iPhone app's actions (ios/Workboard/AppIntents.swift).
//
// The Mac app is a Rust program that can't hold App Intents, so these live
// in the widget extension (scripts/bundle.sh compiles them with the widgets
// and makes the Metadata.appintents that Shortcuts reads). They don't touch
// the workspace: each hands its work to the app as a workboard:// link,
// which opens the app if it isn't running (src/app/widget_feed.rs):
// workboard://quick-add?name=...&due=YYYY-MM-DD adds a task assigned to me
// and opens it, workboard://huddle/ID starts or joins that conversation's
// huddle, workboard://open/today opens Today. The conversations to pick
// from are the ones in the summary the app writes for the widgets.
//
// The iPhone builds this folder too; there the whole file is left out.

#if os(macOS)
import AppIntents
import AppKit
import Foundation

/// Why an action couldn't be done, as Shortcuts says it.
enum MacShortcutProblem: Error, CustomLocalizedStringResourceConvertible {
    case signedOut
    case notOpened

    var localizedStringResource: LocalizedStringResource {
        switch self {
        case .signedOut: "Sign in to Workboard first."
        case .notOpened: "Workboard couldn't be opened."
        }
    }
}

/// Opens a workboard:// link in the app.
func openInApp(_ link: String) throws {
    guard let url = URL(string: link), NSWorkspace.shared.open(url) else {
        throw MacShortcutProblem.notOpened
    }
}

/// The summary the app wrote last (WidgetSnapshot), signed in.
func signedInSnapshot() throws -> WidgetSnapshot {
    guard let s = AppGroup.folder.flatMap(WidgetSnapshot.read(from:)), s.signedIn else {
        throw MacShortcutProblem.signedOut
    }
    return s
}

/// A value in a link's query: everything but letters and digits escaped
/// (the app reads + as a space, so it must be escaped too).
func linkValue(_ s: String) -> String {
    s.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? ""
}

struct AddTaskIntent: AppIntent {
    static let title: LocalizedStringResource = "Add a task"
    static let description = IntentDescription("Adds a task assigned to you in Workboard and opens it.")

    @Parameter(title: "Task", requestValueDialog: "What's the task?")
    var name: String

    @Parameter(title: "Due date")
    var due: Date?

    static var parameterSummary: some ParameterSummary {
        Summary("Add \(\.$name) due \(\.$due)")
    }

    init() {}

    func perform() async throws -> some IntentResult {
        let text = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return .result() }
        _ = try signedInSnapshot()
        var link = "workboard://quick-add?name=\(linkValue(text))"
        if let due { link += "&due=\(dayString(due))" }
        try openInApp(link)
        return .result()
    }
}

struct ShowTodayIntent: AppIntent {
    static let title: LocalizedStringResource = "Show today"
    static let description = IntentDescription("Opens your tasks due today in Workboard.")

    init() {}

    func perform() async throws -> some IntentResult {
        try openInApp("workboard://open/today")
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

    var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(name)") }
}

struct ConversationQuery: EntityStringQuery {
    init() {}

    func all() -> [ConversationEntity] {
        let s = AppGroup.folder.flatMap(WidgetSnapshot.read(from:))
        guard let s, s.signedIn else { return [] }
        return s.conversations.map { ConversationEntity(id: String($0.id), name: $0.name) }
    }

    func entities(for identifiers: [String]) async throws -> [ConversationEntity] {
        all().filter { identifiers.contains($0.id) }
    }

    func entities(matching string: String) async throws -> [ConversationEntity] {
        let q = string.lowercased().replacingOccurrences(of: "#", with: "").trimmingCharacters(in: .whitespaces)
        return all().filter { $0.name.lowercased().contains(q) }
    }

    func suggestedEntities() async throws -> [ConversationEntity] { all() }
}

struct JoinHuddleIntent: AppIntent {
    static let title: LocalizedStringResource = "Join a huddle"
    static let description = IntentDescription("Starts or joins the huddle in a conversation in Workboard.")

    @Parameter(title: "Conversation", requestValueDialog: "Which conversation?")
    var conversation: ConversationEntity

    static var parameterSummary: some ParameterSummary {
        Summary("Join the huddle in \(\.$conversation)")
    }

    init() {}

    func perform() async throws -> some IntentResult {
        guard let ch = UInt64(conversation.id) else { return .result() }
        _ = try signedInSnapshot()
        try openInApp("workboard://huddle/\(ch)")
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
#endif
