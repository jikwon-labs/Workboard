// The fake server's AI (server/src/ai.rs and ws.rs in the real one): the
// owner sets or removes the workspace's Anthropic API key (ai_key_get,
// set_ai_key: only the owner; without sign-in there's no telling who asks,
// so anyone may), every connection hears ai_ready or ai_off, and `ai`
// requests get made-up answers streamed in pieces (ai_text, then ai_done),
// with citations to what the workspace has ([task:ID], [doc:ID],
// [msg:CHANNEL:ID]), subtasks as JSON, and writing turned around in a way a
// test can check. ai_stop stops one; the answer then ends with "stopped" as
// the real server's does. At most three requests of one person at once
// (AI_BUSY). Nothing goes to Anthropic.

import Foundation
import WorkboardKit

/// What the fake server's AI holds.
struct FakeAI {
    /// The key the owner set (nil: AI off).
    var key: String?
    var model = "claude-opus-5-5"
    /// Seconds between the pieces of an answer.
    var gap: TimeInterval = 0.03
    /// The next request fails with this (the server's English), once.
    var failNext: String?
    /// Requests being answered: connection -> request id -> stopped.
    var going: [ObjectIdentifier: [UInt64: Bool]] = [:]
    /// Every request asked, oldest first (tests).
    var asked: [(member: UInt64, ask: AiAsk, lang: String)] = []
}

extension FakeServer {
    // what the real server says (server/src/ai.rs)
    public static let aiOffText = "AI isn't turned on in this workspace. Its owner can turn it on in Settings > AI."
    public static let aiBusyText = "Wait for your other AI requests to finish, then try again."
    public static let aiNotFoundText = "That conversation isn't there any more."
    public static let aiEmptyText = "There's nothing here for the AI to work with yet."
    public static let keyOwnerOnlyText = "Only the workspace's owner can set its AI key."
    public static let keyBadText = "That doesn't look like an Anthropic API key. Copy the whole key, starting with sk-ant-."

    /// Tests and wb-fake-server --ai: the workspace's key (nil turns the AI
    /// off); every connection is told.
    public func setAiKey(_ key: String?) { queue.sync { putAiKey(key) } }
    /// Seconds between the pieces of an answer.
    public var aiGap: TimeInterval {
        get { queue.sync { aiFake.gap } }
        set { queue.sync { aiFake.gap = newValue } }
    }
    /// Tests: the next request fails with `error` (the server's English).
    public func failNextAi(_ error: String) { queue.sync { aiFake.failNext = error } }
    /// Tests: what was asked, oldest first.
    public var aiAsked: [(member: UInt64, ask: AiAsk, lang: String)] { queue.sync { aiFake.asked } }
    /// Tests: requests being answered now.
    public var aiGoing: Int { queue.sync { aiFake.going.values.reduce(0) { $0 + $1.count } } }

    func putAiKey(_ key: String?) {
        aiFake.key = key
        log("AI tools \(key == nil ? "off" : "on")")
        broadcast(key == nil ? .aiOff : .aiReady(model: aiFake.model))
    }

    /// The key as its owner sees it again: its start and last four characters.
    static func keyHint(_ key: String) -> String { "sk-ant-\u{2026}" + String(key.suffix(4)) }

    /// After welcome (and mine): whether the workspace has an AI.
    func aiWelcome(_ p: Peer) {
        if aiFake.key != nil { send(.aiReady(model: aiFake.model), to: p) }
    }

    func aiMessage(_ m: ClientMessage, from p: Peer) {
        let owner = !requireSignIn || p.member.map { roleOf($0) == .owner } == true
        func deny(_ why: String) { send(.error(code: ServerErrorCode.denied.rawValue, message: why), to: p) }
        switch m {
        case .aiKeyGet:
            guard owner else { return deny(Self.keyOwnerOnlyText) }
            send(.aiKey(hint: aiFake.key.map(Self.keyHint)), to: p)
        case let .setAiKey(raw):
            guard owner else { return deny(Self.keyOwnerOnlyText) }
            let key = raw.trimmed
            if !key.isEmpty {
                let ok = key.hasPrefix("sk-ant-") && key.count > 15 && key.count <= 400
                    && key.unicodeScalars.allSatisfy { $0.isASCII && (CharacterSet.alphanumerics.contains($0) || $0 == "-" || $0 == "_") }
                guard ok else { return deny(Self.keyBadText) }
            }
            send(.aiKey(hint: key.isEmpty ? nil : Self.keyHint(key)), to: p)
            putAiKey(key.isEmpty ? nil : key)
        case let .aiStop(id):
            if aiFake.going[ObjectIdentifier(p.conn)]?[id] != nil { aiFake.going[ObjectIdentifier(p.conn)]?[id] = true }
        case let .ai(id, ask, lang):
            aiFake.asked.append((p.member ?? 0, ask, lang))
            guard aiFake.key != nil else { return send(.aiDone(id: id, error: Self.aiOffText), to: p) }
            let who = ObjectIdentifier(p.conn)
            guard (aiFake.going[who]?.count ?? 0) < 3 else { return send(.aiDone(id: id, error: Self.aiBusyText), to: p) }
            if let e = aiFake.failNext {
                aiFake.failNext = nil
                return send(.aiDone(id: id, error: e), to: p)
            }
            let answer: String
            switch aiAnswer(ask, lang: lang) {
            case let .success(a): answer = a
            case let .failure(e): return send(.aiDone(id: id, error: e.text), to: p)
            }
            aiFake.going[who, default: [:]][id] = false
            stream(pieces(answer), id: id, to: p, at: 0)
        default:
            break
        }
    }

    struct AiRefusal: Error { let text: String }

    /// Words with the spaces after them: an answer's pieces.
    func pieces(_ s: String) -> [String] {
        var out: [String] = []
        var cur = ""
        for ch in s {
            cur.append(ch)
            if ch == " " || ch == "\n" {
                out.append(cur)
                cur = ""
            }
        }
        if !cur.isEmpty { out.append(cur) }
        return out
    }

    func stream(_ parts: [String], id: UInt64, to p: Peer, at i: Int) {
        let who = ObjectIdentifier(p.conn)
        guard peers[who] != nil else { aiFake.going[who] = nil; return }
        guard let stopped = aiFake.going[who]?[id] else { return }
        if stopped || i >= parts.count {
            aiFake.going[who]?[id] = nil
            send(.aiDone(id: id, error: stopped ? "stopped" : nil), to: p)
            return
        }
        // a few words at a time, as the real server sends at most every 80 ms
        let next = min(parts.count, i + 3)
        send(.aiText(id: id, text: parts[i..<next].joined()), to: p)
        queue.asyncAfter(deadline: .now() + aiFake.gap) { [weak self] in self?.stream(parts, id: id, to: p, at: next) }
    }

    /// A made-up answer to `ask` from the snapshot.
    func aiAnswer(_ ask: AiAsk, lang: String) -> Result<String, AiRefusal> {
        let ko = lang == "ko"
        let v = WorkspaceView(snapshot ?? [:])
        let name = { (m: UInt64) in v.member(m)?.name ?? "Someone" }
        func short(_ s: String) -> String {
            let one = s.split(whereSeparator: \.isWhitespace).joined(separator: " ")
            return one.count > 60 ? String(one.prefix(57)) + "..." : one
        }
        switch ask {
        case let .summarizeChannel(ch):
            guard let c = v.channels.first(where: { $0.id == ch }) else { return .failure(AiRefusal(text: Self.aiNotFoundText)) }
            let ms = c.messages.suffix(3)
            guard !ms.isEmpty else { return .failure(AiRefusal(text: Self.aiEmptyText)) }
            let lines = ms.map { "- \(name($0.author)): \(short($0.text)) [msg:\(c.id):\($0.id)]" }
            return .success((ko ? "## 요약\n" : "## Summary\n") + lines.joined(separator: "\n"))
        case let .summarizeThread(ch, msg):
            guard let c = v.channels.first(where: { $0.id == ch }), let m = c.messages.first(where: { $0.id == msg }) else {
                return .failure(AiRefusal(text: Self.aiNotFoundText))
            }
            let lines = m.replies.map { "- \(name($0.author)): \(short($0.text)) [msg:\(c.id):\($0.id)]" }
            let head = ko ? "\(name(m.author))님이 물었습니다: \(short(m.text))" : "\(name(m.author)) asked: \(short(m.text))"
            return .success(([head] + lines).joined(separator: "\n"))
        case let .write(how, text, title):
            let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
            switch how {
            case "draft": return .success("# \(title)\n\n" + (ko ? "\(title)의 첫 초안입니다." : "A first draft for \(title)."))
            case "continue": return .success(ko ? "다음으로 팀이 계획을 검토합니다." : "Next, the team reviews the plan.")
            case "summarize": return .success((ko ? "요약: " : "In short: ") + short(t))
            case "shorter": return .success(String(t.split(separator: " ").prefix(4).joined(separator: " ")))
            case "longer": return .success(t + (ko ? " 자세한 내용이 이어집니다." : " More detail follows."))
            case "korean": return .success("한국어: " + t)
            case "english": return .success("English: " + t)
            case "fix": return .success(t.prefix(1).uppercased() + t.dropFirst())
            default: return .success((ko ? "더 나은 글: " : "Better: ") + t)
            }
        case let .subtasks(taskName, _):
            let names = ko ? ["\(taskName) 계획 세우기", "\(taskName) 초안 쓰기", "\(taskName) 검토하기"]
                : ["Plan \(taskName)", "Draft \(taskName)", "Review \(taskName)"]
            return .success("```json\n" + JSON.object(["subtasks": .array(names.map(JSON.string))]).serialized() + "\n```")
        case let .question(q, history):
            var lines = [ko ? "\"\(short(q))\"에 대해 찾은 내용입니다:" : "Here is what I found about \"\(short(q))\":", ""]
            if let d = v.docs.first {
                lines.append(ko ? "- **\(d.title)** [doc:\(d.id)]에 계획이 있습니다." : "- **\(d.title)** [doc:\(d.id)] has the plan.")
            }
            if let t = v.tasks.first(where: { !v.status(of: $0).isClosed }) {
                lines.append(ko ? "- [task:\(t.id)] 작업이 곧 마감입니다." : "- [task:\(t.id)] is due soon.")
            }
            if let c = v.channels.first(where: { $0.kind == .channel && !$0.messages.isEmpty }), let m = c.messages.first {
                lines.append(ko ? "- \(name(m.author))님이 [msg:\(c.id):\(m.id)]에서 말했습니다." : "- \(name(m.author)) said so in [msg:\(c.id):\(m.id)].")
            }
            if !history.isEmpty {
                lines.append("")
                lines.append(ko ? "(앞의 질문 \(history.count)개에 이어서)" : "(Following up on \(history.count) earlier question\(history.count == 1 ? "" : "s").)")
            }
            return .success(lines.joined(separator: "\n"))
        }
    }
}
