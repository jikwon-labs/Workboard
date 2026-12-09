// The AI tools, as the Mac app has them (src/app/ai.rs, src/app/ai/library.rs):
// summing up a conversation or a thread, working on writing in a doc page or
// a task description, suggesting subtasks, the AI page where people ask
// about the workspace (its chats kept in `extra.ai_chats`), the Skills page
// (`extra.ai_skills`), the Artifacts page (docs the AI made, `Doc.ai`) and
// the owner's Settings > AI (the Anthropic API key, kept by the server). The
// team server asks the AI (server/src/ai.rs) from what this person may see;
// the app sends a request and shows the answer as its pieces come. The tools
// show in workspaces whose server says it has an AI (`ai_ready`).
//
// A request is a job, kept while a sheet or the AI page shows it. A job
// nothing shows any more is stopped on the server (`ai_stop`) and
// forgotten; one still going when the connection drops fails, as its answer
// can't come any more. A question of the AI page becomes a turn of its chat
// once answered; chats stay mine (`personal`, kept in step with my other
// devices through `mine`) until I share them.
//
// Answers cite what they use as [task:ID], [doc:ID] and [msg:CHANNEL:ID];
// `linked` makes those links (workboard://task/ID, workboard://doc/ID,
// workboard://ai-msg/CHANNEL/ID) named after what they point to.

import Foundation

// MARK: requests

/// An earlier question and its answer, taken along by a question (wb_net::AiTurn).
public struct AiTurn: Hashable, Sendable {
    public var question: String
    public var answer: String
    public init(question: String, answer: String) {
        self.question = question
        self.answer = answer
    }
}

/// What an `ai` request asks (wb_net::AiAsk, tagged by "kind").
public enum AiAsk: Hashable, Sendable {
    case summarizeChannel(channel: UInt64)
    case summarizeThread(channel: UInt64, message: UInt64)
    /// `how`: one of `AI.writeActions`, or "draft"; `title` the page's or task's.
    case write(how: String, text: String, title: String)
    case subtasks(name: String, description: String)
    /// `history`: the chat's earlier turns, at most `AI.maxHistory`.
    case question(question: String, history: [AiTurn])

    public var json: JSON {
        switch self {
        case let .summarizeChannel(c):
            return ["kind": "summarize_channel", "channel": .id(c)]
        case let .summarizeThread(c, m):
            return ["kind": "summarize_thread", "channel": .id(c), "message": .id(m)]
        case let .write(how, text, title):
            var o: [String: JSON] = ["kind": "write", "how": .string(how), "text": .string(text)]
            if !title.isEmpty { o["title"] = .string(title) }
            return .object(o)
        case let .subtasks(name, description):
            return ["kind": "subtasks", "name": .string(name), "description": .string(description)]
        case let .question(q, history):
            var o: [String: JSON] = ["kind": "question", "question": .string(q)]
            if !history.isEmpty {
                o["history"] = .array(history.map { ["question": .string($0.question), "answer": .string($0.answer)] })
            }
            return .object(o)
        }
    }

    public init?(json j: JSON) {
        switch j["kind"]?.string {
        case "summarize_channel":
            guard let c = j["channel"]?.uint else { return nil }
            self = .summarizeChannel(channel: c)
        case "summarize_thread":
            guard let c = j["channel"]?.uint, let m = j["message"]?.uint else { return nil }
            self = .summarizeThread(channel: c, message: m)
        case "write":
            self = .write(how: j["how"]?.string ?? "", text: j["text"]?.string ?? "", title: j["title"]?.string ?? "")
        case "subtasks":
            self = .subtasks(name: j["name"]?.string ?? "", description: j["description"]?.string ?? "")
        case "question":
            let h = (j["history"]?.array ?? []).map { AiTurn(question: $0["question"]?.string ?? "", answer: $0["answer"]?.string ?? "") }
            self = .question(question: j["question"]?.string ?? "", history: h)
        default:
            return nil
        }
    }
}

public enum AiState: Hashable, Sendable {
    case going
    case done
    /// Why, in English (the screens show it in the phone's language).
    case failed(String)
}

/// One request and its answer so far.
public struct AiJob: Hashable, Sendable {
    /// What was asked (asked again by "Try again").
    public let ask: AiAsk
    public internal(set) var text: String = ""
    public internal(set) var state: AiState
}

/// A question on the AI page and the job answering it, until its answer is
/// in: then it becomes a turn of its chat.
public struct AiQuestion: Hashable, Sendable, Identifiable {
    public let question: String
    public let job: UInt64
    /// The chat it goes in (made when its first answer comes).
    public internal(set) var chat: UInt64
    public var id: UInt64 { job }
}

/// Where an answer about writing goes back to.
public enum AiTarget: Hashable, Sendable {
    /// Doc page `doc`: the part asked about (characters, as Unicode scalars;
    /// nil for the whole page) and what it said then.
    case doc(UInt64, range: Range<Int>?, was: String)
    /// A task's description, and what it said then.
    case description(UInt64, was: String)
}

/// The AI as this connection knows it, and what is being asked.
public struct AiRuntime: Sendable {
    /// The server's model, from its ai_ready until the connection drops.
    public internal(set) var model: String?
    /// The server address that last said it has an AI: its tools stay shown
    /// there while a dropped connection comes back.
    var offeredAt: String?
    /// Request ids keep going up, so a late answer to an old request never
    /// lands on a new one.
    var next: UInt64 = 0
    public internal(set) var jobs: [UInt64: AiJob] = [:]
    /// Questions on the AI page still being answered, or whose answer
    /// failed, oldest first: answered ones are kept in `extra.ai_chats`.
    public internal(set) var questions: [AiQuestion] = []

    // Settings > AI (the owner's)
    /// The workspace's key as the server shows it ("sk-ant-…abcd"):
    /// .some(nil) when it has none, nil until the server said.
    public internal(set) var keyHint: String??
    /// Asked the server for `keyHint` on this connection.
    var keyAsked = false
    /// A key was sent (or removed) and its answer hasn't come.
    public internal(set) var keySending = false
    /// What became of the last key sent ("Key saved. ..."), until shown.
    public var keyNotice: String?
    /// Why the server turned the last key request down.
    public internal(set) var keyError: String?
}

public enum AI {
    /// Earlier questions and answers a question takes along (AI_MAX_HISTORY).
    public static let maxHistory = 10
    /// The longest text a request may carry (AI_MAX_TEXT, in characters).
    public static let maxText = 60_000

    /// Said when a request can't go: no connection, or the server has no AI.
    public static let notReady = "Not connected to a team server with AI. Try again once it's back."
    /// Said when the connection broke while an answer was coming.
    public static let broke = "The connection to the server broke before the answer came. Try again."
    /// Said when a result can't be put back because its text changed meanwhile.
    public static let changed = "The text changed while the AI was working, so the answer wasn't put in. Copy it instead."
    /// Said under an answer stopped with Stop on the AI page.
    public static let stopped = "You stopped this answer."
    public static let pageGone = "That page isn't there any more."
    public static let taskGone = "That task isn't there any more."

    /// The writing actions and what each is called (WRITE_ACTIONS).
    public static let writeActions: [(how: String, label: String)] = [
        ("improve", "Improve writing"),
        ("fix", "Fix spelling and grammar"),
        ("shorter", "Make shorter"),
        ("longer", "Make longer"),
        ("summarize", "Summarize"),
        ("korean", "Translate to Korean"),
        ("english", "Translate to English"),
        ("continue", "Continue writing"),
    ]

    /// The name of a writing action, untranslated (action_label).
    public static func actionLabel(_ how: String) -> String {
        if how == "draft" { return "Write a first draft" }
        return writeActions.first { $0.how == how }?.label ?? "AI"
    }

    /// The writing actions a doc page's AI menu offers for `text` (the
    /// selection, or the whole page): a first draft for an empty page with
    /// a title, nothing for one without. "draft" or the actions.
    public static func docActions(text: String, title: String) -> [String] {
        if text.trimmed.isEmpty { return title.trimmed.isEmpty ? [] : ["draft"] }
        return writeActions.map(\.how)
    }

    /// The writing actions by a task's description (no Continue or Summarize).
    public static func descriptionActions(_ description: String) -> [String] {
        if description.trimmed.isEmpty { return ["draft"] }
        return writeActions.map(\.how).filter { $0 != "continue" && $0 != "summarize" }
    }

    /// Whether an answer to `how` goes below the text first (Insert below
    /// as the main button) rather than in its place.
    public static func adds(_ how: String) -> Bool { how == "continue" || how == "summarize" }

    /// Questions to start from on a new chat (untranslated).
    public static let suggestions: [(icon: String, text: String)] = [
        ("calendar", "What's due this week?"),
        ("bubble.left", "What did I miss in chat lately?"),
        ("checkmark.circle", "Summarize my open tasks"),
        ("alarm", "Which tasks are overdue?"),
    ]

    /// Skills to start from on an empty Skills page: (name, instructions).
    public static let exampleSkills: [(name: String, prompt: String)] = [
        ("Weekly report", "Write a short report of this week: what the team finished, what is in progress and what is overdue, grouped by person."),
        ("Standup notes", "From my tasks and messages, list what I finished yesterday, what I'm doing today and anything blocking me."),
        ("Catch me up", "Sum up the important messages and decisions of the last two days in the channels I'm in."),
    ]

    // MARK: text

    static func scalars(_ s: String) -> [Unicode.Scalar] { Array(s.unicodeScalars) }

    static func string<S: Sequence>(_ a: S) -> String where S.Element == Unicode.Scalar {
        var v = String.UnicodeScalarView()
        v.append(contentsOf: a)
        return String(v)
    }

    static func isWhite(_ c: Unicode.Scalar) -> Bool { c.properties.isWhitespace }

    /// `s` on one line: runs of whitespace as one space, none at the ends.
    static func oneLine(_ s: String) -> String {
        s.split(whereSeparator: { $0.unicodeScalars.allSatisfy(isWhite) }).joined(separator: " ")
    }

    /// The name a new chat gets: its first question on one line, shortened (chat_title).
    public static func chatTitle(_ question: String) -> String {
        let one = scalars(oneLine(question))
        if one.count <= 60 { return string(one) }
        var head = Array(one.prefix(59))
        while let l = head.last, isWhite(l) { head.removeLast() }
        return string(head) + "…"
    }

    /// Where in `body` (characters) the text a request was made on sits now
    /// (find_again): at `range` when it is still there, else where it moved
    /// to when it is on the page once; the whole of `body` when the request
    /// was on all of it and it hasn't changed. Nil when it's gone.
    public static func findAgain(_ body: String, range: Range<Int>?, was: String) -> Range<Int>? {
        let chars = scalars(body)
        guard let r = range else { return body == was ? 0..<chars.count : nil }
        if r.upperBound <= chars.count, r.lowerBound <= r.upperBound, string(chars[r]) == was { return r }
        if was.isEmpty { return nil }
        // moved: wherever it is now, when that is only one place
        guard let first = body.range(of: was, options: .literal) else { return nil }
        if body.range(of: was, options: .literal, range: first.upperBound..<body.endIndex) != nil { return nil }
        let c = body[..<first.lowerBound].unicodeScalars.count
        return c..<(c + scalars(was).count)
    }

    /// `body` with `new` in place of characters `at` (`replace`) or after
    /// them on a paragraph of its own, and where the new text ends (splice_at).
    public static func splice(_ body: String, at: Range<Int>, new: String, replace: Bool) -> (text: String, end: Int) {
        let chars = scalars(body)
        let start = min(at.lowerBound, chars.count), end = min(at.upperBound, chars.count)
        var n = scalars(new)
        while n.first == "\n" { n.removeFirst() }
        while n.last == "\n" { n.removeLast() }
        if replace {
            return (string(chars[..<start]) + string(n) + string(chars[end...]), at.lowerBound + n.count)
        }
        let before = chars[..<end], after = chars[end...]
        func ends(_ s: ArraySlice<Unicode.Scalar>, _ t: String) -> Bool { s.count >= t.unicodeScalars.count && string(s.suffix(t.unicodeScalars.count)) == t }
        func starts(_ s: ArraySlice<Unicode.Scalar>, _ t: String) -> Bool { s.count >= t.unicodeScalars.count && string(s.prefix(t.unicodeScalars.count)) == t }
        let gap = before.isEmpty || ends(before, "\n\n") ? "" : ends(before, "\n") ? "\n" : "\n\n"
        let tail = after.isEmpty || starts(after, "\n\n") ? "" : starts(after, "\n") ? "\n" : "\n\n"
        return (string(before) + gap + string(n) + tail + string(after), at.upperBound + gap.unicodeScalars.count + n.count)
    }

    /// The subtasks in an answer, {"subtasks": ["...", ...]}: each once, not
    /// empty, at most 20. Nil when it can't be read (subtasks_in).
    public static func subtasks(in answer: String) -> [String]? {
        var s = answer.trimmed
        if s.hasPrefix("```json") { s.removeFirst(7) } else if s.hasPrefix("```") { s.removeFirst(3) }
        if s.hasSuffix("```") { s.removeLast(3) }
        guard let v = try? JSON(parsing: s.trimmed), let list = v["subtasks"]?.array else { return nil }
        var out: [String] = []
        for x in list {
            guard let raw = x.string else { return nil }
            let name = oneLine(raw)
            if !name.isEmpty, !out.contains(name), out.count < 20 { out.append(name) }
        }
        return out
    }

    /// An answer as chat formatting shows it (linked): headings become bold
    /// lines, checklists boxes, and the markers the AI cites things with
    /// become links to them, named by `name` (kind "task", "doc" or "msg";
    /// for "msg" `a` is the conversation and `b` the message). A marker for
    /// something not here is left out; the name written just before its
    /// marker becomes the link rather than showing twice.
    public static func linked(_ answer: String, name: (String, UInt64, UInt64) -> String?) -> String {
        var out = ""
        for (i, line0) in answer.components(separatedBy: "\n").enumerated() {
            if i > 0 { out += "\n" }
            let all = scalars(line0)
            let lead = all.prefix { isWhite($0) }.count
            let t = string(all[lead...])
            let indent = string(all[..<lead])
            let line: String
            let hashless = String(t.drop { $0 == "#" })
            if t.hasPrefix("#") && hashless.hasPrefix(" ") {
                line = "**" + hashless.trimmed + "**"
            } else if t.hasPrefix("- [ ] ") {
                line = indent + "\u{2610} " + t.dropFirst(6)
            } else if t.hasPrefix("- [x] ") || t.hasPrefix("- [X] ") {
                line = indent + "\u{2611} " + t.dropFirst(6)
            } else {
                line = line0
            }
            var rest = Substring(line)
            while let at = rest.firstIndex(of: "[") {
                out += rest[..<at]
                let tail = rest[at...]
                guard let end = tail.firstIndex(of: "]") else {
                    out += tail
                    rest = ""
                    break
                }
                let inner = tail[tail.index(after: at)..<end]
                let parts = inner.split(separator: ":", omittingEmptySubsequences: false).map(String.init)
                let kind = parts.first ?? ""
                let a = parts.count > 1 ? UInt64(parts[1].trimmed) : nil
                let b = parts.count > 2 ? UInt64(parts[2].trimmed) : nil
                let more = parts.count > 3
                var marker: (String, UInt64, UInt64)?
                if (kind == "task" || kind == "doc"), let a, b == nil, !more { marker = (kind, a, 0) }
                if kind == "msg", let a, let b, !more { marker = (kind, a, b) }
                // a link written as [text](url) is the answer's own
                let after = tail[tail.index(after: end)...]
                if let marker, !after.hasPrefix("(") {
                    let (k, a, b) = marker
                    if let label = name(k, a, b) {
                        let url = k == "msg" ? "workboard://ai-msg/\(a)/\(b)" : "workboard://\(k)/\(a)"
                        // the name written just before its marker becomes the link
                        // (on this line only: a name ending the line above stays)
                        var kept = Substring(out)
                        while kept.last == " " || kept.last == "\t" { kept.removeLast() }
                        let wraps = [("**", "**"), ("\u{201C}", "\u{201D}"), ("\"", "\""), ("'", "'"), ("`", "`"), ("", "")]
                        let named = wraps.first { pair in
                            let (l, r) = pair
                            let w = l + label + r
                            guard !label.trimmed.isEmpty, kept.hasSuffix(w) else { return false }
                            if !l.isEmpty { return true }
                            // a bare name starts a word ("GraphAPI" isn't "API")
                            let prev = kept.dropLast(w.count).last
                            return !(prev.map { $0.isLetter || $0.isNumber || $0 == "_" } ?? false)
                        }
                        var gap = ""
                        if let named {
                            out = String(kept.dropLast((named.0 + label + named.1).count))
                        } else if let last = out.last, !last.isWhitespace {
                            gap = " "
                        }
                        let shown = String(label.map { $0 == "[" || $0 == "]" ? " " : $0 }).trimmed
                        out += gap + "[" + shown + "](" + url + ")"
                    } else {
                        // drop the space before a marker that is left out
                        while out.last == " " { out.removeLast() }
                    }
                } else {
                    out += tail[...end]
                }
                rest = after
            }
            out += rest
        }
        return out
    }

    /// An answer as a doc keeps it (doc_linked): its Markdown as written
    /// (headings and checklists stay), cited tasks and docs as links that
    /// open them, cited messages as the name of their conversation.
    public static func docLinked(_ answer: String, name: (String, UInt64, UInt64) -> String?) -> String {
        answer.components(separatedBy: "\n").map { line in
            let all = scalars(line)
            let lead = all.prefix { isWhite($0) }.count
            let t = string(all[lead...])
            let indent = string(all[..<lead])
            let hashes = t.prefix { $0 == "#" }.count
            var pre = 0
            if hashes > 0, t.dropFirst(hashes).hasPrefix(" ") {
                pre = hashes + 1
            } else if let p = ["- [ ] ", "- [x] ", "- [X] "].first(where: { t.hasPrefix($0) }) {
                pre = p.count
            }
            return indent + t.prefix(pre) + unlinkMessages(linked(String(t.dropFirst(pre)), name: name))
        }.joined(separator: "\n")
    }

    /// `[#general](workboard://ai-msg/..)` links (made by `linked`) as their label alone.
    static func unlinkMessages(_ s: String) -> String {
        let mark = "](workboard://ai-msg/"
        var out = ""
        var rest = Substring(s)
        while let at = rest.range(of: mark) {
            let close = rest[at.lowerBound...].firstIndex(of: ")")
            let open = rest[..<at.lowerBound].lastIndex(of: "[")
            if let open, let close {
                out += rest[..<open]
                out += rest[rest.index(after: open)..<at.lowerBound]
                rest = rest[rest.index(after: close)...]
            } else {
                out += rest[..<at.upperBound]
                rest = rest[at.upperBound...]
            }
        }
        return out + rest
    }

    /// What a link of an answer points to.
    public enum Link: Hashable, Sendable {
        case task(UInt64)
        case doc(UInt64)
        /// A message (or a reply) in a conversation.
        case message(channel: UInt64, id: UInt64)
    }

    /// Reads a link `linked` made (nil for any other).
    public static func link(_ url: String) -> Link? {
        guard url.hasPrefix("workboard://") else { return nil }
        let p = url.dropFirst("workboard://".count).split(separator: "/").map(String.init)
        switch (p.first, p.count) {
        case ("task", 2): return UInt64(p[1]).map(Link.task)
        case ("doc", 2): return UInt64(p[1]).map(Link.doc)
        case ("ai-msg", 3):
            guard let c = UInt64(p[1]), let m = UInt64(p[2]) else { return nil }
            return .message(channel: c, id: m)
        default: return nil
        }
    }
}

// MARK: the workspace's AI chats, skills and artifacts

/// One answered question of an AI chat (AiChatTurn).
public struct AiChatTurnView: Identifiable, Hashable, Sendable {
    public let id: UInt64
    public let question: String
    public let answer: String
    public let ts: Int64
}

/// A conversation on the AI page (AiChat): mine until I share it.
public struct AiChatView: Identifiable, Hashable, Sendable {
    public let id: UInt64
    public let title: String
    /// Who asked the questions.
    public let by: UInt64
    public let created: Int64
    public let turns: [AiChatTurnView]
    /// Only who asked sees it (not shared).
    public let personal: Bool

    init(_ j: JSON) {
        id = j["id"]?.uint ?? 0
        title = j["title"]?.string ?? ""
        by = j["by"]?.uint ?? 0
        created = j["created"]?.int ?? 0
        turns = (j["turns"]?.array ?? []).map {
            AiChatTurnView(id: $0["id"]?.uint ?? 0, question: $0["question"]?.string ?? "", answer: $0["answer"]?.string ?? "", ts: $0["ts"]?.int ?? 0)
        }
        personal = j["personal"]?.bool ?? false
    }

    public var lastTs: Int64 { turns.last?.ts ?? created }
}

/// An instruction for the AI saved with a name (AiSkill).
public struct AiSkillView: Identifiable, Hashable, Sendable {
    public let id: UInt64
    public let name: String
    public let prompt: String
    public let by: UInt64
    public let created: Int64
}

/// A doc the AI made (Doc.ai): an AI chat saved as a doc ("chat") or a
/// huddle's meeting notes ("notes").
public struct AiArtifact: Identifiable, Hashable, Sendable {
    public let id: UInt64
    public let title: String
    public let kind: String
    public let owner: UInt64
    public let created: Int64
    public let isPrivate: Bool
}

extension SyncClient {
    // MARK: whether it's there

    /// Whether this workspace's team server has the AI tools (shown while a
    /// dropped connection comes back).
    public var aiOffered: Bool {
        !settings.server.isEmpty && ai.offeredAt == settings.server
    }

    /// Whether a request can go now.
    public var aiReachable: Bool { ai.model != nil && state.isConnected && socket != nil }

    /// May set the workspace's AI key (has_owner_rights): the server's
    /// owner; without a role from the server, the workspace's Owner.
    public var aiOwnerRights: Bool {
        if let r = myRole { return r == .owner }
        return me.flatMap { view.member($0)?.role } == "Owner"
    }

    /// The language answers come in: the app's.
    nonisolated static var aiLang: String {
        (Bundle.main.preferredLocalizations.first ?? "en").hasPrefix("ko") ? "ko" : "en"
    }

    // MARK: the connection

    /// A new connection is in: whether it has an AI, its ai_ready says.
    func aiWelcomed() {
        ai.model = nil
        ai.offeredAt = nil
        ai.keyHint = nil
        ai.keyAsked = false
        ai.keySending = false
        failGoing()
    }

    /// The connection dropped: answers on their way won't come.
    func aiLost() {
        ai.model = nil
        ai.keyAsked = false
        ai.keySending = false
        failGoing()
    }

    /// Another workspace opened (or another person signed in): every request
    /// and the AI page's questions are forgotten. Ids keep going up.
    func aiForget() {
        if let ws = socket {
            for (id, j) in ai.jobs where j.state == .going { send(.aiStop(id: id), on: ws) }
        }
        var fresh = AiRuntime()
        fresh.next = ai.next
        ai = fresh
    }

    private func failGoing() {
        for (id, j) in ai.jobs where j.state == .going { ai.jobs[id]?.state = .failed(AI.broke) }
    }

    func handleAI(_ m: ServerMessage) {
        switch m {
        case let .aiReady(model):
            ai.model = model
            ai.offeredAt = settings.server
        case .aiOff:
            ai.model = nil
            ai.offeredAt = nil
        case let .aiKey(hint):
            settle(m)
            if ai.keySending {
                ai.keyNotice = hint != nil ? "Key saved. AI is on for everyone in this workspace." : "Key removed. AI is off in this workspace."
            }
            ai.keySending = false
            ai.keyError = nil
            ai.keyHint = .some(hint)
        case let .aiText(id, text):
            if ai.jobs[id]?.state == .going { ai.jobs[id]?.text += text }
        case let .aiDone(id, error):
            guard ai.jobs[id]?.state == .going else { return }
            ai.jobs[id]?.state = error.map { .failed($0) } ?? .done
            keepAnswers()
        default:
            break
        }
    }

    // MARK: jobs

    /// Sends request `ask`; the job's id. It fails at once when it can't go.
    @discardableResult
    public func aiAsk(_ ask: AiAsk) -> UInt64 {
        ai.next += 1
        let id = ai.next
        var job = AiJob(ask: ask, state: .failed(AI.notReady))
        if aiReachable, let ws = socket {
            send(.ai(id: id, ask: ask, lang: Self.aiLang), on: ws)
            job.state = .going
        }
        ai.jobs[id] = job
        return id
    }

    /// Asks job `id`'s request again, as a new job (its id).
    public func aiAskAgain(_ id: UInt64) -> UInt64? {
        guard let ask = ai.jobs[id]?.ask else { return nil }
        aiDrop(id)
        return aiAsk(ask)
    }

    /// Job `id` isn't shown any more: stopped on the server when still going, and forgotten.
    public func aiDrop(_ id: UInt64) {
        guard let j = ai.jobs.removeValue(forKey: id) else { return }
        if j.state == .going, let ws = socket { send(.aiStop(id: id), on: ws) }
    }

    // MARK: putting answers in

    /// Puts a writing answer in the page or description it was asked on: in
    /// place of what it was asked on (`replace`) or after it. Nil when it
    /// went in; else why not (English): the page or task is gone, or its
    /// text changed meanwhile.
    public func aiPutIn(_ target: AiTarget, answer: String, replace: Bool) -> String? {
        switch target {
        case let .doc(doc, range, was):
            guard let d = (data?["docs"]?.array ?? []).first(where: { $0["id"]?.uint == doc }), d["archived"]?.bool != true else { return AI.pageGone }
            let body = d["body"]?.string ?? ""
            guard let at = AI.findAgain(body, range: range, was: was) else { return AI.changed }
            let new = AI.splice(body, at: at, new: answer, replace: replace).text
            // kept as a version, as the Mac keeps the text an edit started from
            return saveDoc(doc, title: d["title"]?.string ?? "", body: new) || new == body ? nil : AI.pageGone
        case let .description(task, was):
            guard let t = view.tasks.first(where: { $0.id == task }) else { return AI.taskGone }
            guard let at = AI.findAgain(t.description, range: nil, was: was) else { return AI.changed }
            let new = AI.splice(t.description, at: at, new: answer, replace: replace).text
            return edit { d, me in Edits.setDescription(&d, task: task, to: new, me: me, ts: nowTs()) } ? nil : AI.taskGone
        }
    }

    /// Adds `names` as subtasks of `task`, in its list (ai_add_subtasks).
    /// False when the task is gone.
    @discardableResult
    public func aiAddSubtasks(_ names: [String], to task: UInt64) -> Bool {
        guard let t = view.tasks.first(where: { $0.id == task }) else { return false }
        return edit { d, me in
            for n in names {
                Edits.addTask(&d, list: t.listId, name: n, assignees: [], parent: task, me: me, id: self.newId(), ts: nowTs())
            }
        }
    }

    // MARK: citations

    /// The name a citation shows for what it points to (cited_name), or nil
    /// when it isn't here (deleted, archived, never was). `untitled` and
    /// `direct` are the words for a doc without a title and a direct message.
    public func aiCitedName(_ kind: String, _ a: UInt64, _ b: UInt64, untitled: String = "Untitled", direct: String = "Direct message") -> String? {
        let d = data ?? [:]
        switch kind {
        case "task":
            return (d["tasks"]?.array ?? []).first { $0["id"]?.uint == a && $0["archived"]?.bool != true }?["name"]?.string
        case "doc":
            guard let doc = (d["docs"]?.array ?? []).first(where: { $0["id"]?.uint == a && $0["archived"]?.bool != true }) else { return nil }
            let title = doc["title"]?.string ?? ""
            return title.trimmed.isEmpty ? untitled : title
        case "msg":
            guard let c = view.channels.first(where: { $0.id == a }) else { return nil }
            guard c.messages.contains(where: { $0.id == b || $0.replies.contains { $0.id == b } }) else { return nil }
            return c.kind == .channel ? "#" + c.name : direct
        default:
            return nil
        }
    }

    /// An answer with its citations as links (`AI.linked`).
    public func aiLinked(_ answer: String, untitled: String = "Untitled", direct: String = "Direct message") -> String {
        AI.linked(answer) { aiCitedName($0, $1, $2, untitled: untitled, direct: direct) }
    }

    /// The thread a message of conversation `channel` is a reply in, if it is one.
    public func aiThread(of id: UInt64, in channel: UInt64) -> UInt64? {
        view.channels.first { $0.id == channel }?.messages.first { $0.replies.contains { $0.id == id } }?.id
    }

    // MARK: the AI page

    /// Every AI chat I can see, newest first: mine, and the ones teammates shared.
    public var aiChats: [AiChatView] {
        visibleAiChats.map(AiChatView.init).sorted { $0.lastTs > $1.lastTs }
    }

    public func aiChat(_ id: UInt64) -> AiChatView? {
        visibleAiChats.first { $0["id"]?.uint == id }.map(AiChatView.init)
    }

    /// The chats in this copy but someone else's that only they see (one
    /// left in a copy by whoever used it before never shows as "shared").
    private var visibleAiChats: [JSON] {
        (data?.at("extra.ai_chats")?.array ?? []).filter { c in
            guard c["personal"]?.bool == true, let by = c["by"]?.uint else { return true }
            return by == me
        }
    }

    /// The chats asked in whose first answer hasn't come yet (or failed),
    /// newest first: (id, title). Listed with the kept ones, so a chat is
    /// there from its question on.
    public var aiChatsComing: [(id: UInt64, title: String)] {
        let kept = Set((data?.at("extra.ai_chats")?.array ?? []).compactMap { $0["id"]?.uint })
        var v: [(id: UInt64, title: String)] = []
        for q in ai.questions where !kept.contains(q.chat) && !v.contains(where: { $0.id == q.chat }) {
            v.append((q.chat, AI.chatTitle(q.question)))
        }
        return v.reversed()
    }

    /// The questions of chat `chat` that aren't in it yet (being answered, or failed).
    public func aiLive(in chat: UInt64?) -> [AiQuestion] {
        guard let chat else { return [] }
        return ai.questions.filter { $0.chat == chat }
    }

    /// Whether a question of chat `chat` is being answered.
    public func aiAnswering(in chat: UInt64?) -> Bool {
        aiLive(in: chat).contains { ai.jobs[$0.job]?.state == .going }
    }

    /// Chat `id` is opened on the AI page (nil: a new chat): a failed
    /// question of another chat goes.
    public func aiOpenChat(_ id: UInt64?) {
        let gone = ai.questions.filter { $0.chat != id && ai.jobs[$0.job]?.state != .going }
        ai.questions.removeAll { q in gone.contains(q) }
        for q in gone { ai.jobs[q.job] = nil }
    }

    /// Asks `question` on the AI page in chat `chat` (nil: a new chat), after
    /// its answered questions; `retry`: a failed question asked again, which
    /// it takes the place of. A failed question of the chat goes; a
    /// teammate's shared chat goes on in a copy of my own. The chat the
    /// question is in (nil when it can't be asked: no AI, or one is being
    /// answered there).
    @discardableResult
    public func aiAskQuestion(_ question: String, in chat: UInt64?, retry: UInt64? = nil) -> UInt64? {
        let q = question.trimmed
        guard !q.isEmpty, aiOffered, !aiAnswering(in: chat), let me else { return nil }
        if let retry { aiDropQuestion(retry) }
        for x in aiLive(in: chat) where ai.jobs[x.job].map({ if case .failed = $0.state { return true } else { return false } }) ?? true {
            aiDropQuestion(x.job)
        }
        var chat = chat
        if let id = chat, let c = aiChat(id), c.by != me {
            guard let copy = copyChat(c) else { return nil }
            chat = copy
        }
        let id = chat ?? newId()
        var history = (aiChat(id)?.turns ?? []).map { AiTurn(question: $0.question, answer: $0.answer) }
        // the server reads only the newest few
        if history.count > AI.maxHistory { history.removeFirst(history.count - AI.maxHistory) }
        let job = aiAsk(.question(question: q, history: history))
        ai.questions.append(AiQuestion(question: q, job: job, chat: id))
        return id
    }

    private func aiDropQuestion(_ job: UInt64) {
        ai.questions.removeAll { $0.job == job }
        aiDrop(job)
    }

    /// Stop on the AI page: the answer to question `job` stops coming; what
    /// came stays, with Try again.
    public func aiStopAnswer(_ job: UInt64) {
        guard ai.jobs[job]?.state == .going else { return }
        if let ws = socket { send(.aiStop(id: job), on: ws) }
        ai.jobs[job]?.state = .failed(AI.stopped)
    }

    /// Puts each answered question of the AI page into its chat, kept in
    /// the workspace and on my other devices (ai_keep_answers).
    func keepAnswers() {
        let done = ai.questions.filter { q in
            guard let j = ai.jobs[q.job] else { return false }
            return j.state == .done && !j.text.trimmed.isEmpty
        }
        guard !done.isEmpty, canEdit else { return }
        for q in done {
            let answer = ai.jobs[q.job]?.text ?? ""
            let turnId = newId()
            let ok = edit { d, me in
                let turn: JSON = ["id": .id(turnId), "question": .string(q.question), "answer": .string(answer), "ts": .int(nowTs())]
                var chats = d.at("extra.ai_chats")?.array ?? []
                if let i = chats.firstIndex(where: { $0["id"]?.uint == q.chat }) {
                    var turns = chats[i]["turns"]?.array ?? []
                    turns.append(turn)
                    chats[i]["turns"] = .array(turns)
                } else {
                    chats.append(["id": .id(q.chat), "title": .string(AI.chatTitle(q.question)), "by": .id(me),
                                  "created": turn["ts"]!, "turns": [turn], "personal": true])
                }
                d.set("extra.ai_chats", .array(chats))
            }
            guard ok else { continue }
            ai.questions.removeAll { $0.job == q.job }
            ai.jobs[q.job] = nil
        }
    }

    /// A copy of chat `c` that is mine and only on my devices, with new ids;
    /// its id.
    private func copyChat(_ c: AiChatView) -> UInt64? {
        let id = newId()
        let turns: [JSON] = c.turns.map { ["id": .id(newId()), "question": .string($0.question), "answer": .string($0.answer), "ts": .int($0.ts)] }
        let ok = edit { d, me in
            var chats = d.at("extra.ai_chats")?.array ?? []
            chats.append(["id": .id(id), "title": .string(c.title), "by": .id(me), "created": .int(nowTs()), "turns": .array(turns), "personal": true])
            d.set("extra.ai_chats", .array(chats))
        }
        return ok ? id : nil
    }

    /// Shares my chat `id` with everyone in the workspace.
    @discardableResult
    public func aiShareChat(_ id: UInt64) -> Bool {
        guard let me, aiChat(id)?.by == me else { return false }
        return edit { d, _ in
            d.updateItem(at: "extra.ai_chats", id: id) { $0["personal"] = nil }
        }
    }

    /// Takes my chat `id` back from the team: it leaves their lists and
    /// stays mine, as a chat of its own (new ids, since the shared one is
    /// deleted for everyone). Its new id.
    @discardableResult
    public func aiUnshareChat(_ id: UInt64) -> UInt64? {
        guard let me, let c = aiChat(id), c.by == me, !c.personal else { return nil }
        let newChat = newId()
        let turns: [JSON] = c.turns.map { ["id": .id(newId()), "question": .string($0.question), "answer": .string($0.answer), "ts": .int($0.ts)] }
        let ok = edit { d, me in
            var chats = d.at("extra.ai_chats")?.array ?? []
            guard let i = chats.firstIndex(where: { $0["id"]?.uint == id }) else { return }
            chats[i] = ["id": .id(newChat), "title": .string(c.title), "by": .id(me), "created": .int(nowTs()), "turns": .array(turns), "personal": true]
            d.set("extra.ai_chats", .array(chats))
        }
        guard ok else { return nil }
        for i in ai.questions.indices where ai.questions[i].chat == id { ai.questions[i].chat = newChat }
        return newChat
    }

    /// Deletes my chat `id` (for the team too when it was shared).
    @discardableResult
    public func aiDeleteChat(_ id: UInt64) -> Bool {
        guard let me, aiChat(id)?.by == me else { return false }
        let ok = edit { d, _ in
            var chats = d.at("extra.ai_chats")?.array ?? []
            chats.removeAll { $0["id"]?.uint == id }
            d.set("extra.ai_chats", .array(chats))
        }
        if ok {
            for q in ai.questions where q.chat == id { aiDropQuestion(q.job) }
        }
        return ok
    }

    /// Makes a private doc of chat `id` (mine or a teammate's shared one):
    /// its title, and each question as a heading over its answer. Its id.
    /// `untitled` and `direct` as for `aiCitedName`.
    @discardableResult
    public func aiChatToDoc(_ id: UInt64, untitled: String = "Untitled", direct: String = "Direct message") -> UInt64? {
        guard let c = aiChat(id) else { return nil }
        let name: (String, UInt64, UInt64) -> String? = { self.aiCitedName($0, $1, $2, untitled: untitled, direct: direct) }
        let body = c.turns.map { "## " + AI.oneLine($0.question) + "\n\n" + AI.docLinked($0.answer.trimmed, name: name) }.joined(separator: "\n\n")
        let doc = newId()
        let ok = edit { d, me in
            let now = nowTs()
            let item: JSON = [
                "id": .id(doc), "space": .null, "owner": .id(me), "private": true, "archived": false, "meeting_note": false,
                "ai": "chat", "parent": .null, "title": .string(c.title.trimmed.isEmpty ? untitled : c.title), "body": .string(body),
                "created": .int(now), "updated": .int(now),
            ]
            var docs = d["docs"]?.array ?? []
            docs.insert(item, at: 0)
            d["docs"] = .array(docs)
        }
        return ok ? doc : nil
    }

    // MARK: Artifacts and Skills

    /// The docs the AI made that I can open, newest first.
    public var aiArtifacts: [AiArtifact] {
        let shown = Set(view.visibleDocs(me: me ?? 0).map(\.id))
        return (data?["docs"]?.array ?? []).compactMap { d -> AiArtifact? in
            guard let id = d["id"]?.uint, shown.contains(id), let kind = d["ai"]?.string, !kind.isEmpty else { return nil }
            return AiArtifact(id: id, title: d["title"]?.string ?? "", kind: kind, owner: d["owner"]?.uint ?? 0,
                              created: d["created"]?.int ?? 0, isPrivate: d["private"]?.bool ?? false)
        }.sorted { $0.created > $1.created }
    }

    /// The team's skills, by name.
    public var aiSkills: [AiSkillView] {
        (data?.at("extra.ai_skills")?.array ?? []).map {
            AiSkillView(id: $0["id"]?.uint ?? 0, name: $0["name"]?.string ?? "", prompt: $0["prompt"]?.string ?? "",
                        by: $0["by"]?.uint ?? 0, created: $0["created"]?.int ?? 0)
        }.sorted { $0.name.lowercased() < $1.name.lowercased() }
    }

    /// Whether I may change or delete skill `s`: who made it, and the
    /// workspace's owners and admins.
    public func aiCanChange(_ s: AiSkillView) -> Bool {
        s.by == me || (myRole?.manages ?? false)
    }

    /// Saves a new skill (`id` nil) or changes one. False when the name or
    /// the instructions are empty, or editing isn't possible.
    @discardableResult
    public func aiSaveSkill(_ id: UInt64?, name: String, prompt: String) -> Bool {
        let (n, p) = (name.trimmed, prompt.trimmed)
        guard !n.isEmpty, !p.isEmpty else { return false }
        if let id {
            return edit { d, _ in
                d.updateItem(at: "extra.ai_skills", id: id) {
                    $0["name"] = .string(n)
                    $0["prompt"] = .string(p)
                }
            }
        }
        let new = newId()
        return edit { d, me in
            d.append(at: "extra.ai_skills", ["id": .id(new), "name": .string(n), "prompt": .string(p), "by": .id(me), "created": .int(nowTs())])
        }
    }

    /// Deletes skill `id` for everyone.
    @discardableResult
    public func aiDeleteSkill(_ id: UInt64) -> Bool {
        edit { d, _ in
            var list = d.at("extra.ai_skills")?.array ?? []
            list.removeAll { $0["id"]?.uint == id }
            d.set("extra.ai_skills", .array(list))
        }
    }

    // MARK: Settings > AI

    /// Asks the server for the key's hint once on this connection (owner only).
    public func aiAskKey() {
        guard !ai.keyAsked, ai.keyHint == nil, state.isConnected, let ws = socket else { return }
        ai.keyAsked = true
        wait(for: .aiKey)
        send(.aiKeyGet, on: ws)
    }

    /// Sets the workspace's key ("" removes it). The answer says whether it
    /// went (`keyNotice`) or why not (`keyError`). False when not connected.
    @discardableResult
    public func aiSetKey(_ key: String) -> Bool {
        guard state.isConnected, let ws = socket else { return false }
        ai.keySending = true
        ai.keyError = nil
        wait(for: .aiKey)
        send(.setAiKey(key: key.trimmed), on: ws)
        return true
    }

    public func aiClearKeyNotice() { ai.keyNotice = nil }

    func aiKeyRefused(_ m: String) {
        ai.keySending = false
        ai.keyError = m
    }

    func aiKeyUnanswered() {
        ai.keySending = false
        ai.keyAsked = false
        ai.keyError = Self.passwordUnconfirmed
    }

    /// A toast, as a refused request's (`notice`).
    public func say(_ text: String) { notice = text }
}
