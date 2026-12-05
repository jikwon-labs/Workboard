// The AI page (Home > AI), as the Mac's (src/app/ai.rs): questions about the
// workspace and their answers, with the cited tasks, docs and messages as
// links; the chats kept (mine, and the ones teammates shared) in a list; a
// chat saved as a private doc, shared with the team or taken back. And the
// sheet the other AI tools show their answer in: a conversation's or a
// thread's summary, writing for a doc page or a task's description, and
// suggested subtasks. The logic is WorkboardKit's (AI.swift).

import SwiftUI
import WorkboardKit

/// The AI's own colours, a violet running into a pink.
enum AIColors {
    static let violet = Color(red: 112 / 255, green: 82 / 255, blue: 236 / 255)
    static let pink = Color(red: 214 / 255, green: 70 / 255, blue: 158 / 255)
    static let gradient = LinearGradient(colors: [violet, pink], startPoint: .topLeading, endPoint: .bottomTrailing)
}

/// The AI's badge: its colours with a white sparkle.
struct AIBadge: View {
    var size: CGFloat = 26

    var body: some View {
        RoundedRectangle(cornerRadius: size * 0.3, style: .continuous)
            .fill(AIColors.gradient)
            .frame(width: size, height: size)
            .overlay(Image(systemName: "sparkles").font(.system(size: size * 0.5, weight: .semibold)).foregroundStyle(.white))
            .accessibilityHidden(true)
    }
}

/// What the AI page shows, kept while it is away: the chat open (nil: a new
/// one) and the question being typed. Skills run into it.
@MainActor
@Observable
final class AIPage {
    static let shared = AIPage()
    var open: UInt64?
    var draft = ""
}

extension SyncClient {
    /// An answer with its citations as links, named in the phone's language.
    func aiShown(_ answer: String) -> String {
        aiLinked(answer, untitled: String(localized: "Untitled"), direct: String(localized: "Direct message"))
    }
}

extension View {
    /// Links in an AI answer open what they point to here, on top of this
    /// screen (`before` runs first: a sheet closes); others open as usual.
    func aiLinks(_ client: SyncClient, _ nav: Nav, before: @escaping () -> Void = {}) -> some View {
        environment(\.openURL, OpenURLAction { url in
            guard let link = AI.link(url.absoluteString) else {
                // a doc, task or whiteboard link written in the text
                guard let item = ItemLink.parse(url.absoluteString) else { return .systemAction }
                before()
                nav.open(item)
                return .handled
            }
            before()
            switch link {
            case .task(let id): nav.path.append(.task(id))
            case .doc(let id): nav.path.append(.doc(id))
            case let .message(c, id):
                nav.path.append(.channel(c))
                if let thread = client.aiThread(of: id, in: c) { nav.path.append(.thread(channel: c, message: thread)) }
            }
            return .handled
        })
    }
}

/// Three dots' worth of waiting: the answer hasn't started.
struct AIThinking: View {
    var body: some View {
        HStack(spacing: 8) {
            ProgressView().controlSize(.small)
            Text("Thinking…").foregroundStyle(.secondary)
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("aiThinking")
    }
}

// MARK: the AI page

struct AIView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @State private var page = AIPage.shared
    @State private var showChats = false
    @State private var setUp = false
    @State private var confirmShare = false
    @State private var confirmDelete = false
    @FocusState private var focused: Bool

    var body: some View {
        let offered = client.aiOffered
        let chat = page.open.flatMap { client.aiChat($0) }
        let live = client.aiLive(in: page.open)
        let me = client.me ?? 0
        let owner = chat.flatMap { $0.by != me ? client.view.member($0.by)?.name ?? "" : nil }
        let title = chat?.title ?? live.first.map { AI.chatTitle($0.question) }
        ScrollViewReader { proxy in
            ScrollView {
                if chat == nil && live.isEmpty {
                    welcome(offered: offered)
                } else {
                    LazyVStack(alignment: .leading, spacing: 22) {
                        let turns = (chat?.turns ?? []).map { (q: $0.question, job: UInt64?.none, answer: Optional($0.answer)) }
                            + live.map { (q: $0.question, job: Optional($0.job), answer: String?.none) }
                        ForEach(Array(turns.enumerated()), id: \.offset) { i, t in
                            turn(t.q, job: t.job, answer: t.answer, n: i, last: i == turns.count - 1, offered: offered)
                        }
                        Color.clear.frame(height: 1).id("aiEnd")
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 18)
                }
            }
            .scrollDismissesKeyboard(.interactively)
            .onChange(of: client.ai.jobs.values.map(\.text.count).reduce(0, +)) { withAnimation { proxy.scrollTo("aiEnd", anchor: .bottom) } }
            .onChange(of: chat?.turns.count) { withAnimation { proxy.scrollTo("aiEnd", anchor: .bottom) } }
            .onChange(of: page.open) { proxy.scrollTo("aiEnd", anchor: .bottom) }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(spacing: 6) {
                if let owner {
                    Text("\(owner) shared this chat. What you ask goes on in a chat of your own.")
                        .font(.caption).foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                composer(offered: offered)
                if let m = client.ai.model, offered, chat != nil || !live.isEmpty {
                    Text("Answers come from \(m) and can be wrong. They use only what you can see.")
                        .font(.caption2).foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                }
            }
            .padding(.horizontal, 12)
            .padding(.top, 8)
            .padding(.bottom, 6)
            .background(.bar)
        }
        .background(Calm.page)
        .aiLinks(client, nav)
        .navigationTitle(title ?? String(localized: "AI"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { showChats = true } label: { Image(systemName: "list.bullet") }
                    .accessibilityLabel("AI Chats")
                    .accessibilityIdentifier("aiChatsButton")
            }
            if chat != nil || !live.isEmpty {
                ToolbarItem(placement: .topBarTrailing) {
                    Button { open(nil) } label: { Image(systemName: "square.and.pencil") }
                        .accessibilityLabel("New chat")
                        .accessibilityIdentifier("aiNewChat")
                }
            }
            ToolbarItem(placement: .topBarTrailing) { moreMenu(chat, me: me) }
        }
        .sheet(isPresented: $showChats) { AIChatsSheet(open: { open($0) }) }
        .sheet(isPresented: $setUp) { NavigationStack { AIKeySettingsView().toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { setUp = false } } } } }
        .confirmationDialog("Share with the team", isPresented: $confirmShare, titleVisibility: .visible) {
            Button("Share") {
                if let id = chat?.id, client.aiShareChat(id) { client.say(String(localized: "Shared with the team")) }
            }
            .accessibilityIdentifier("aiConfirmShare")
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Everyone in this workspace will be able to read this chat.") + Text(verbatim: " ")
                + Text("The answers used what only you can see, like your private channels and direct messages, so they can tell others about those. Read them before you share.")
                + Text(verbatim: " ") + Text("You can stop sharing at any time.")
        }
        .confirmationDialog(chat.map { String(localized: "Delete the AI chat \"\($0.title)\"? This can't be undone. If you shared it, it goes for everyone.") } ?? "",
                            isPresented: $confirmDelete, titleVisibility: .visible) {
            Button("Delete chat", role: .destructive) {
                if let id = chat?.id, client.aiDeleteChat(id) { open(nil) }
            }
            .accessibilityIdentifier("aiConfirmDelete")
            Button("Cancel", role: .cancel) {}
        }
        .onAppear {
            // a chat that went (deleted, or taken back by who shared it)
            // with nothing of it still coming leaves a new chat
            if let id = page.open, client.aiChat(id) == nil, client.aiLive(in: id).isEmpty { page.open = nil }
        }
    }

    func open(_ id: UInt64?) {
        client.aiOpenChat(id)
        page.open = id
    }

    /// Artifacts and Skills, then what can be done with the open chat.
    @ViewBuilder func moreMenu(_ chat: AiChatView?, me: UInt64) -> some View {
        Menu {
            Section {
                Button { nav.path.append(.app("artifacts")) } label: { Label("Artifacts", systemImage: "sparkles.rectangle.stack") }
                    .accessibilityIdentifier("aiArtifactsLink")
                Button { nav.path.append(.app("skills")) } label: { Label("Skills", systemImage: "wand.and.stars") }
                    .accessibilityIdentifier("aiSkillsLink")
            }
            if let c = chat {
                Section {
                    Button {
                        if let doc = client.aiChatToDoc(c.id, untitled: String(localized: "Untitled"), direct: String(localized: "Direct message")) {
                            client.say(String(localized: "Saved as a private doc"))
                            nav.path.append(.doc(doc))
                        }
                    } label: { Label("Save as doc", systemImage: "doc.badge.plus") }
                        .disabled(!client.canEdit)
                        .accessibilityIdentifier("aiSaveAsDoc")
                    // only who asked shares, takes back or deletes a chat
                    if c.by == me {
                        if c.personal {
                            Button { confirmShare = true } label: { Label("Share with the team", systemImage: "person.2") }
                                .accessibilityIdentifier("aiShare")
                        } else {
                            Button {
                                if let id = client.aiUnshareChat(c.id) {
                                    page.open = id
                                    client.say(String(localized: "Only you can see this chat now"))
                                }
                            } label: { Label("Stop sharing", systemImage: "lock") }
                                .accessibilityIdentifier("aiUnshare")
                        }
                        Button(role: .destructive) { confirmDelete = true } label: { Label("Delete chat", systemImage: "trash") }
                            .accessibilityIdentifier("aiDelete")
                    }
                }
            }
        } label: {
            Image(systemName: "ellipsis.circle")
        }
        .accessibilityLabel("More")
        .accessibilityIdentifier("aiMore")
    }

    /// Before the first question: the badge, what AI does here, and questions to start from.
    @ViewBuilder func welcome(offered: Bool) -> some View {
        VStack(spacing: 14) {
            AIBadge(size: 56).padding(.top, 36)
            Text(offered ? "What can I help with?" : "AI for this workspace")
                .font(.system(size: 26, weight: .bold))
                .multilineTextAlignment(.center)
                .accessibilityIdentifier("aiWelcome")
            Text(L(client.aiNote(offered: offered)))
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .padding(.horizontal, 24)
                .accessibilityIdentifier("aiNote")
            if !offered && client.state.isConnected && client.aiOwnerRights {
                Button("Set up AI") { setUp = true }
                    .buttonStyle(.borderedProminent)
                    .tint(AIColors.violet)
                    .accessibilityIdentifier("aiSetUp")
            }
            if offered {
                VStack(spacing: 0) {
                    ForEach(Array(AI.suggestions.enumerated()), id: \.offset) { i, s in
                        if i > 0 { Divider().padding(.leading, 52) }
                        Button { ask(String(localized: String.LocalizationValue(s.text))) } label: {
                            HStack(spacing: 12) {
                                Image(systemName: s.icon)
                                    .font(.system(size: 15, weight: .medium))
                                    .foregroundStyle(AIColors.violet)
                                    .frame(width: 28)
                                Text(L(s.text)).foregroundStyle(.primary)
                                Spacer(minLength: 0)
                            }
                            .padding(.horizontal, 12)
                            .frame(minHeight: 48)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("aiSuggestion-\(i)")
                    }
                }
                .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Calm.card))
                .padding(.horizontal, 16)
                .padding(.top, 10)
            }
        }
        .frame(maxWidth: .infinity)
    }

    /// One question and its answer (the answer's job while it isn't kept).
    @ViewBuilder func turn(_ q: String, job: UInt64?, answer: String?, n: Int, last: Bool, offered: Bool) -> some View {
        let j = job.flatMap { client.ai.jobs[$0] }
        let state: AiState = answer != nil ? .done : j?.state ?? .failed(AI.broke)
        let text = answer ?? j?.text ?? ""
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Spacer(minLength: 48)
                Text(verbatim: q)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 9)
                    .background(UnevenRoundedRectangle(topLeadingRadius: 16, bottomLeadingRadius: 16, bottomTrailingRadius: 4, topTrailingRadius: 16, style: .continuous)
                        .fill(Color.wbAccent.opacity(0.16)))
                    .textSelection(.enabled)
                    .accessibilityIdentifier("aiQuestion-\(n)")
            }
            HStack(alignment: .top, spacing: 10) {
                AIBadge(size: 24)
                VStack(alignment: .leading, spacing: 8) {
                    if state == .going && text.isEmpty {
                        AIThinking()
                    } else if !text.isEmpty {
                        // not selectable: on iOS 27 a tap on a cited doc,
                        // task or message in selectable text here selects
                        // instead of opening it. Copy (below) takes it all.
                        ChatText(text: client.aiShown(text))
                            // one element holding the answer's lines and
                            // links: iOS 27 otherwise gives each line this name
                            .accessibilityElement(children: .contain)
                            .accessibilityIdentifier("aiAnswer-\(n)")
                    }
                    switch state {
                    case .failed(let why):
                        Text(L(why)).font(.subheadline).foregroundStyle(.orange).accessibilityIdentifier("aiError-\(n)")
                        if last && offered, let job {
                            Button("Try again") { ask(q, retry: job) }
                                .font(.subheadline.weight(.medium))
                                .buttonStyle(.borderless)
                                .accessibilityIdentifier("aiTryAgain")
                        }
                    case .done:
                        Button {
                            UIPasteboard.general.string = text
                            client.say(String(localized: "Copied"))
                        } label: { Label("Copy", systemImage: "doc.on.doc") }
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                            .buttonStyle(.borderless)
                            .accessibilityIdentifier("aiCopy-\(n)")
                    case .going:
                        EmptyView()
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    /// The question box: the text and a send button, Stop while an answer comes.
    @ViewBuilder func composer(offered: Bool) -> some View {
        let answering = client.aiAnswering(in: page.open)
        let can = offered && !answering && !page.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        HStack(alignment: .bottom, spacing: 8) {
            TextField("Ask anything about this workspace…", text: $page.draft, axis: .vertical)
                .lineLimit(1...5)
                .focused($focused)
                .disabled(!offered)
                .padding(.vertical, 10)
                .padding(.leading, 14)
                .accessibilityIdentifier("aiQuestionField")
            if answering {
                Button {
                    if let q = client.aiLive(in: page.open).last(where: { client.ai.jobs[$0.job]?.state == .going }) { client.aiStopAnswer(q.job) }
                } label: {
                    Image(systemName: "stop.fill")
                        .font(.system(size: 13, weight: .bold))
                        .foregroundStyle(.white)
                        .frame(width: 32, height: 32)
                        .background(Circle().fill(Color.primary.opacity(0.75)))
                }
                .padding(4)
                .accessibilityLabel("Stop")
                .accessibilityIdentifier("aiStop")
            } else {
                Button { ask(page.draft) } label: {
                    Image(systemName: "arrow.up")
                        .font(.system(size: 15, weight: .bold))
                        .foregroundStyle(can ? .white : Color(.tertiaryLabel))
                        .frame(width: 32, height: 32)
                        .background(Circle().fill(can ? AnyShapeStyle(AIColors.gradient) : AnyShapeStyle(Color(.systemFill))))
                }
                .disabled(!can)
                .padding(4)
                .accessibilityLabel("Ask")
                .accessibilityIdentifier("aiSend")
            }
        }
        .background(RoundedRectangle(cornerRadius: 21, style: .continuous).fill(Calm.card))
        .overlay(RoundedRectangle(cornerRadius: 21, style: .continuous).strokeBorder(focused ? AIColors.violet : Color(.separator), lineWidth: focused ? 1.5 : 0.5))
    }

    func ask(_ question: String, retry: UInt64? = nil) {
        let q = question.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !q.isEmpty, let chat = client.aiAskQuestion(q, in: page.open, retry: retry) else { return }
        page.open = chat
        if retry == nil { page.draft = "" }
    }
}

/// The chats kept, newest first: the ones still waiting for their first
/// answer, then mine and the ones teammates shared (with who shared it).
struct AIChatsSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    @State private var page = AIPage.shared
    let open: (UInt64?) -> Void
    @State private var deleting: AiChatView?

    var body: some View {
        let me = client.me ?? 0
        NavigationStack {
            List {
                Section {
                    Button { pick(nil) } label: { Label("New chat", systemImage: "square.and.pencil") }
                        .accessibilityIdentifier("aiChatsNew")
                }
                let coming = client.aiChatsComing
                let chats = client.aiChats
                if coming.isEmpty && chats.isEmpty {
                    Text("No AI chats yet").foregroundStyle(.secondary)
                } else {
                    Section {
                        ForEach(coming, id: \.id) { c in row(c.id, title: c.title, note: nil) }
                        ForEach(chats) { c in
                            let note: String? = c.by != me
                                ? String(localized: "Shared by \(client.view.member(c.by)?.name ?? "")")
                                : c.personal ? nil : String(localized: "Shared with the team")
                            row(c.id, title: c.title, note: note)
                                .swipeActions {
                                    if c.by == me {
                                        Button("Delete chat", role: .destructive) { deleting = c }
                                    }
                                }
                        }
                    } header: {
                        CalmHeader("AI Chats")
                    }
                }
            }
            .navigationTitle("AI Chats")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .confirmationDialog(deleting.map { String(localized: "Delete the AI chat \"\($0.title)\"? This can't be undone. If you shared it, it goes for everyone.") } ?? "",
                                isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible) {
                Button("Delete chat", role: .destructive) {
                    if let c = deleting, client.aiDeleteChat(c.id), page.open == c.id { open(nil) }
                    deleting = nil
                }
                Button("Cancel", role: .cancel) { deleting = nil }
            }
        }
        .presentationDetents([.medium, .large])
    }

    func row(_ id: UInt64, title: String, note: String?) -> some View {
        Button { pick(id) } label: {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: title).foregroundStyle(.primary).lineLimit(1)
                    if let note { Text(verbatim: note).font(.caption).foregroundStyle(.secondary).lineLimit(1) }
                }
                Spacer()
                if page.open == id { Image(systemName: "checkmark").foregroundStyle(Color.wbAccent) }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("aiChat-\(id)")
    }

    func pick(_ id: UInt64?) {
        open(id)
        dismiss()
    }
}

// MARK: the result sheet

/// What a result sheet does with its answer.
enum AIUse {
    /// A summary to read and copy.
    case read
    /// Writing for doc page `doc` as saved (read mode).
    case doc(UInt64, range: Range<Int>?, was: String, how: String)
    /// Writing for the text being edited (the doc editor): what it was asked
    /// on, and where it goes back.
    case editor(range: Range<Int>?, was: String, how: String, put: (String, Range<Int>?, String, Bool) -> String?)
    /// A task's description, and what it said then.
    case description(UInt64, was: String, how: String, done: () -> Void)
    /// Subtasks for a task.
    case subtasks(UInt64)
}

/// An AI request shown in a sheet: what to ask, its title, what to do with the answer.
struct AIRequest: Identifiable {
    let id = UUID()
    let ask: AiAsk
    let title: String
    let use: AIUse
}

/// The AI result sheet: the answer as it comes, then what can be done with it.
struct AIResultSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(\.dismiss) private var dismiss
    let request: AIRequest
    @State private var job: UInt64?
    /// subtasks: the suggestions read from the answer, and which are ticked
    @State private var names: [String] = []
    @State private var picked: [Bool] = []
    /// the answer couldn't be put in (the text changed, the page went)
    @State private var problem: String?

    var body: some View {
        let j = job.flatMap { client.ai.jobs[$0] }
        let state = j?.state ?? (job == nil ? .going : .failed(AI.broke))
        let text = j?.text ?? ""
        let unreadable = isSubtasks && state == .done && names.isEmpty
        NavigationStack {
            List {
                Section {
                    if state == .going && (text.isEmpty || isSubtasks) {
                        AIThinking()
                    } else if isSubtasks {
                        ForEach(names.indices, id: \.self) { i in
                            Button { picked[i].toggle() } label: {
                                HStack(spacing: 12) {
                                    Image(systemName: picked[i] ? "checkmark.circle.fill" : "circle")
                                        .font(.system(size: 20))
                                        .foregroundStyle(picked[i] ? Color.wbAccent : Color(.tertiaryLabel))
                                    Text(verbatim: names[i]).foregroundStyle(.primary)
                                }
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityValue(picked[i] ? Text("Selected") : Text(""))
                            .accessibilityIdentifier("aiSubtask-\(i)")
                        }
                    } else if !text.isEmpty {
                        ChatText(text: client.aiShown(text))
                            .textSelection(.enabled)
                            .accessibilityIdentifier("aiResult")
                    }
                    if unreadable {
                        Text("The AI's answer couldn't be read. Try again.").foregroundStyle(.orange)
                    }
                    if case .failed(let why) = state {
                        Text(L(why)).foregroundStyle(.orange).accessibilityIdentifier("aiResultError")
                    }
                    if let problem {
                        Text(L(problem)).foregroundStyle(.orange).accessibilityIdentifier("aiPutProblem")
                    }
                } header: {
                    if let scope { CalmHeader(scope) }
                } footer: {
                    Text("AI answers can be wrong. Check them before you use them.")
                }
            }
            .aiLinks(client, nav) { dismiss() }
            .navigationTitle(request.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { toolbar(state: state, text: text) }
            .safeAreaInset(edge: .bottom, spacing: 0) { mainButton(state: state, text: text) }
        }
        .presentationDetents([.medium, .large])
        .onAppear { if job == nil { job = client.aiAsk(request.ask) } }
        .onDisappear { if let job { client.aiDrop(job) } }
        .onChange(of: state) { readSubtasks(state: state, text: text) }
    }

    var scope: LocalizedStringKey? {
        switch request.use {
        case let .doc(_, range, _, _), let .editor(range, _, _, _): return range != nil ? "On the selected text" : "On the whole page"
        case .description: return "On the description"
        default: return nil
        }
    }

    func readSubtasks(state: AiState, text: String) {
        guard case .subtasks = request.use, state == .done, names.isEmpty else { return }
        if let found = AI.subtasks(in: text) {
            names = found
            picked = found.map { _ in true }
        }
    }

    @ToolbarContentBuilder func toolbar(state: AiState, text: String) -> some ToolbarContent {
        ToolbarItem(placement: .cancellationAction) {
            if state == .going {
                Button("Stop") { dismiss() }.accessibilityIdentifier("aiResultStop")
            } else {
                Button("Close") { dismiss() }.accessibilityIdentifier("aiResultClose")
            }
        }
        if state == .done && !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    if let p = putIn, !p.empty {
                        if p.adds {
                            Button { put(text, replace: true) } label: { Label("Replace", systemImage: "arrow.left.arrow.right") }
                                .accessibilityIdentifier("aiPutReplace")
                        } else {
                            Button { put(text, replace: false) } label: { Label("Insert below", systemImage: "text.insert") }
                                .accessibilityIdentifier("aiPutBelow")
                        }
                    }
                    if putIn != nil || isSubtasks {
                        Button { copy(text) } label: { Label("Copy", systemImage: "doc.on.doc") }
                    }
                    Button { again() } label: { Label("Try again", systemImage: "arrow.clockwise") }
                        .accessibilityIdentifier("aiResultAgain")
                } label: { Image(systemName: "ellipsis.circle") }
                    .accessibilityLabel("More")
                    .accessibilityIdentifier("aiResultMore")
            }
        }
    }

    /// For writing: whether the text it was asked on was empty, and whether
    /// the answer goes below it first (nil: not writing).
    var putIn: (empty: Bool, adds: Bool)? {
        switch request.use {
        case .doc(_, _, let was, let how), .editor(_, let was, let how, _), .description(_, let was, let how, _):
            return (was.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, AI.adds(how))
        default:
            return nil
        }
    }

    var isSubtasks: Bool { if case .subtasks = request.use { return true } else { return false } }

    /// The main thing to do, as the wide button under the answer: Copy a
    /// summary, put writing in, add the ticked subtasks; Try again when it failed.
    func main(state: AiState, text: String) -> (label: String, action: () -> Void)? {
        switch state {
        case .going:
            return nil
        case .failed:
            return (String(localized: "Try again"), { again() })
        case .done:
            if text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return (String(localized: "Try again"), { again() }) }
            if case .subtasks(let task) = request.use {
                if names.isEmpty { return (String(localized: "Try again"), { again() }) }
                let n = picked.filter { $0 }.count
                return (n == 1 ? String(localized: "Add 1 subtask") : String(localized: "Add \(n) subtasks"), {
                    let chosen = zip(names, picked).filter(\.1).map(\.0)
                    if client.aiAddSubtasks(chosen, to: task) {
                        client.say(n == 1 ? String(localized: "Added 1 subtask") : String(localized: "Added \(n) subtasks"))
                        dismiss()
                    } else {
                        problem = AI.taskGone
                    }
                })
            }
            if let p = putIn {
                return (p.empty ? String(localized: "Use this") : p.adds ? String(localized: "Insert below") : String(localized: "Replace"),
                        { put(text, replace: p.empty || !p.adds) })
            }
            return (String(localized: "Copy"), { copy(text) })
        }
    }

    @ViewBuilder func mainButton(state: AiState, text: String) -> some View {
        if let m = main(state: state, text: text) {
            Button(action: m.action) {
                Text(verbatim: m.label).font(.body.weight(.semibold)).frame(maxWidth: .infinity).frame(minHeight: 30)
            }
            .buttonStyle(.borderedProminent)
            .tint(AIColors.violet)
            .disabled(isSubtasks && state == .done && !names.isEmpty && !picked.contains(true))
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .background(.bar)
            .accessibilityIdentifier("aiResultMain")
        }
    }

    func copy(_ text: String) {
        UIPasteboard.general.string = text
        client.say(String(localized: "Copied"))
    }

    func again() {
        problem = nil
        names = []
        picked = []
        if let j = job { job = client.aiAskAgain(j) ?? client.aiAsk(request.ask) } else { job = client.aiAsk(request.ask) }
    }

    /// Puts the answer back: in place of what it was asked on, or below it.
    func put(_ text: String, replace: Bool) {
        let why: String?
        switch request.use {
        case let .doc(doc, range, was, _):
            why = client.aiPutIn(.doc(doc, range: range, was: was), answer: text, replace: replace)
        case let .editor(range, was, _, put):
            why = put(text, range, was, replace)
        case let .description(task, was, _, done):
            why = client.aiPutIn(.description(task, was: was), answer: text, replace: replace)
            if why == nil { done() }
        default:
            why = nil
        }
        if let why { problem = why } else { dismiss() }
    }
}

/// The writing actions as menu rows, each with the sparkle.
struct AIWriteRows: View {
    let actions: [String]
    let pick: (String) -> Void

    var body: some View {
        ForEach(actions, id: \.self) { how in
            Button { pick(how) } label: { Label(L(AI.actionLabel(how)), systemImage: "sparkles") }
                .accessibilityIdentifier("aiWrite-\(how)")
        }
    }
}
