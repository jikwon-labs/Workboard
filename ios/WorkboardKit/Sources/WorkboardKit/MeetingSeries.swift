// Repeating meetings, what earlier ones left open, whose each action item
// is, and a meeting's huddle channel and docs: the same rules as the Mac's
// (src/app/more/meeting_series.rs). The next meeting's id comes from the
// series and the day, so a phone and a Mac making it at once make one.

import Foundation

public enum MeetingSeries {
    /// How long after a repeating meeting starts the next one is made.
    static let rollAfter: Int64 = 3600

    /// occurrence_id: the id of the meeting of `series` on `day`.
    public static func occurrenceId(series: UInt64, day: String) -> UInt64 {
        Sync.fnv("meeting:\(series):\(day)".utf8) >> 12
    }

    /// next_title: "2회차 정기 미팅" becomes "3회차 정기 미팅", "Sync #4" "Sync
    /// #5". A name that doesn't count stays.
    public static func nextTitle(_ title: String) -> String {
        let c = Array(title)
        func digit(_ x: Character) -> Bool { ("0"..."9").contains(x) }
        var i = 0
        while i < c.count {
            guard digit(c[i]) else { i += 1; continue }
            let start = i
            while i < c.count, digit(c[i]) { i += 1 }
            let after = c[i...].drop { $0.isWhitespace }
            func counts(_ unit: String) -> Bool {
                after.starts(with: unit) && !(after.dropFirst(unit.count).first?.isLetter ?? false)
            }
            let before = start > 0 ? c[start - 1] : " "
            guard counts("회차") || counts("차") || (before == "제" && counts("회")) || before == "#",
                  let n = UInt32(String(c[start..<i])) else { continue }
            return String(c[..<start]) + String(n == .max ? n : n + 1) + String(c[i...])
        }
        return title
    }

    /// What an unticked line says ("[ ] Book the room", "- [ ] ..."), nil
    /// for any other line and for one with nothing after the box.
    static func unticked(_ line: String) -> String? {
        var l = line.trimmingCharacters(in: .whitespaces)
        if l.hasPrefix("- ") { l = l.dropFirst(2).trimmingCharacters(in: .whitespaces) }
        guard l.hasPrefix("[ ]") else { return nil }
        let s = l.dropFirst(3).trimmingCharacters(in: .whitespaces)
        return s.isEmpty ? nil : s
    }

    public static func untickedLines(_ text: String) -> [(line: Int, text: String)] {
        text.components(separatedBy: "\n").enumerated().compactMap { i, l in unticked(l).map { (i, $0) } }
    }

    /// Ticks a line if it still says `what`: whether it did.
    static func tick(_ text: inout String, line: Int, saying what: String) -> Bool {
        var lines = text.components(separatedBy: "\n")
        guard lines.indices.contains(line), unticked(lines[line]) == what, let r = lines[line].range(of: "[ ]") else { return false }
        lines[line].replaceSubrange(r, with: "[x]")
        text = lines.joined(separator: "\n")
        return true
    }

    /// action_owner: "Ann: write the recap" (or "@Ann", "Ann, Bo: ...") is
    /// Ann's. nil when it doesn't start with members' names. Of two people
    /// with one name, the one attending.
    static func owner(of text: String, members: [MemberView], attendees: [UInt64]) -> ([UInt64], String)? {
        guard let colon = text.firstIndex(where: { $0 == ":" || $0 == "：" }) else { return nil }
        let what = text[text.index(after: colon)...].trimmingCharacters(in: .whitespaces)
        guard !what.isEmpty else { return nil }
        var who: [UInt64] = []
        for part in text[..<colon].split(whereSeparator: { ",/&".contains($0) }) {
            let n = String(part).trimmingCharacters(in: .whitespaces).drop { $0 == "@" }.lowercased()
            let bare = n.hasSuffix("님") ? n.dropLast().trimmingCharacters(in: .whitespaces) : n
            let named = members.filter { m in
                [m.name, m.fullName].contains { x in
                    let x = x.trimmingCharacters(in: .whitespaces).lowercased()
                    return !x.isEmpty && (x == n || x == bare)
                }
            }
            guard let id = (named.first { attendees.contains($0.id) } ?? named.first)?.id else { return nil }
            if !who.contains(id) { who.append(id) }
        }
        return who.isEmpty ? nil : (who, what)
    }

    /// When a meeting starts; one whose time can't be read, when its day is over.
    static func starts(day: String, time: String) -> Int64? {
        if let d = DayFormat.date(day: day, time: time) { return Int64(d.timeIntervalSince1970) }
        guard let d = DayFormat.date(fromDay: day) else { return nil }
        return Int64(Edits.nextRecur(d, "daily", day: nil).next.timeIntervalSince1970)
    }

    /// next_meeting: the one after `old` (a raw meeting), on its next day
    /// still to come at `now`. nil when it doesn't repeat.
    static func next(after old: JSON, now: Int64) -> JSON? {
        let v = MeetingView(old)
        guard let rule = v.recur, var date = DayFormat.date(fromDay: v.date) else { return nil }
        var keep = old["recur_day"]?.int.map(Int.init)
        var day: String
        repeat {
            let (d, k) = Edits.nextRecur(date, rule, day: keep)
            guard d > date else { return nil } // a repeat this version doesn't know
            (date, keep, day) = (d, k, DayFormat.day(d))
            guard let s = starts(day: day, time: v.time) else { return nil }
            if s > now { break }
        } while true
        let series = v.series ?? v.id
        var j: JSON = [
            "id": .id(occurrenceId(series: series, day: day)), "title": .string(nextTitle(v.title)), "date": .string(day), "time": .string(v.time),
            "attendees": .array(v.attendees.map(JSON.id)), "agenda": .string(v.agenda), "notes": "",
            "recur": .string(rule), "series": .id(series),
        ]
        if let keep { j["recur_day"] = .int(Int64(keep)) }
        if let c = old["channel"] { j["channel"] = c }
        return j
    }
}

/// Something still open from an earlier meeting of the series.
public enum MeetingLeft: Hashable, Sendable {
    case task(UInt64)
    case notesLine(meeting: UInt64, line: Int, text: String)
    case docLine(doc: UInt64, line: Int, text: String)
}

extension WorkspaceView {
    static func order(_ m: MeetingView) -> (String, String) { (m.date, m.time) }

    /// later_meeting: the meeting after `m` in its series.
    public func laterMeeting(_ data: JSON, than m: MeetingView) -> MeetingView? {
        guard let s = m.series else { return nil }
        return meetings(data).first { $0.id != m.id && $0.series == s && Self.order($0) > Self.order(m) }
    }

    /// The docs with a meeting that I can open.
    public func docs(of m: MeetingView, me: UInt64) -> [DocView] {
        let mine = visibleDocs(me: me).filter { !$0.archived }
        return m.docs.compactMap { id in mine.first { $0.id == id } }
    }

    /// meeting_left: what the series' earlier meetings left open, the latest
    /// one's first, as it stands now.
    public func left(_ data: JSON, before m: MeetingView, me: UInt64) -> [MeetingLeft] {
        guard let s = m.series else { return [] }
        let earlier = meetings(data).filter { $0.id != m.id && $0.series == s && Self.order($0) < Self.order(m) }.reversed()
        let spaces = Set(visibleSpaces(me: me).flatMap { $0.lists + $0.folders.flatMap(\.lists) }.map(\.id))
        var out: [MeetingLeft] = []
        var said = Set<String>()
        for x in earlier {
            for id in x.tasks {
                guard let t = task(id), !t.archived, spaces.contains(t.listId), !(statuses(forList: t.listId).first { $0.name == t.status }?.isClosed ?? false), !out.contains(.task(id)) else { continue }
                out.append(.task(id))
            }
            // the same thing written down at each meeting shows once
            for l in MeetingSeries.untickedLines(x.notes) where said.insert(l.text.lowercased()).inserted {
                out.append(.notesLine(meeting: x.id, line: l.line, text: l.text))
            }
            for d in docs(of: x, me: me) {
                for l in MeetingSeries.untickedLines(d.body) where said.insert(l.text.lowercased()).inserted {
                    out.append(.docLine(doc: d.id, line: l.line, text: l.text))
                }
            }
        }
        return out
    }
}

extension Edits {
    /// roll_meetings: makes the next meeting of each series whose latest one
    /// started an hour ago. False when there is none to make.
    @discardableResult
    public static func rollMeetings(_ data: inout JSON, now: Int64) -> Bool {
        var ms = data.at("extra.meetings")?.array ?? []
        var rolled = false
        for i in ms.indices {
            let v = MeetingView(ms[i])
            guard v.recur != nil, let s = MeetingSeries.starts(day: v.date, time: v.time), s + MeetingSeries.rollAfter <= now,
                  let next = MeetingSeries.next(after: ms[i], now: now) else { continue }
            ms[i]["recur"] = ""
            ms[i]["series"] = next["series"]
            if !ms.contains(where: { $0["id"]?.uint == next["id"]?.uint }) { ms.append(next) }
            rolled = true
        }
        if rolled { data.set("extra.meetings", .array(ms)) }
        return rolled
    }

    /// How a meeting repeats (nil: it doesn't).
    @discardableResult
    public static func setMeetingRepeat(_ data: inout JSON, meeting: UInt64, to rule: String?) -> Bool {
        data.updateItem(at: "extra.meetings", id: meeting) { m in
            guard (rule ?? "") != (m["recur"]?.string ?? "") else { return }
            m["recur"] = .string(rule ?? "")
            if m["series"]?.uint == nil { m["series"] = .id(meeting) }
        }
    }

    /// "Skip this one": the meeting goes on to its next day.
    @discardableResult
    public static func skipMeeting(_ data: inout JSON, meeting: UInt64) -> Bool {
        data.updateItem(at: "extra.meetings", id: meeting) { m in
            let v = MeetingView(m)
            guard let rule = v.recur, let d = DayFormat.date(fromDay: v.date) else { return }
            let (next, keep) = nextRecur(d, rule, day: m["recur_day"]?.int.map(Int.init))
            m["date"] = .string(DayFormat.day(next))
            if let keep { m["recur_day"] = .int(Int64(keep)) }
        }
    }

    /// The channel its huddle is in (nil: none).
    @discardableResult
    public static func setMeetingChannel(_ data: inout JSON, meeting: UInt64, to channel: UInt64?) -> Bool {
        data.updateItem(at: "extra.meetings", id: meeting) { $0["channel"] = .id(channel ?? 0) }
    }

    /// Puts a doc with a meeting, or takes it off (the doc stays).
    @discardableResult
    public static func setMeetingDoc(_ data: inout JSON, meeting: UInt64, doc: UInt64, on: Bool) -> Bool {
        data.updateItem(at: "extra.meetings", id: meeting) { m in
            var ids = (m["docs"]?.array ?? []).compactMap(\.uint).filter { $0 != doc }
            if on { ids.append(doc) }
            m["docs"] = .array(ids.map(JSON.id))
        }
    }

    /// Ticks an open line (or closes the task) an earlier meeting left.
    @discardableResult
    public static func finishLeft(_ data: inout JSON, _ x: MeetingLeft, me: UInt64, ts: Int64) -> Bool {
        switch x {
        case .task(let id):
            return setDone(&data, task: id, done: true, me: me, ts: ts)
        case let .notesLine(id, line, text):
            return data.updateItem(at: "extra.meetings", id: id) { m in
                var s = m["notes"]?.string ?? ""
                if MeetingSeries.tick(&s, line: line, saying: text) { m["notes"] = .string(s) }
            }
        case let .docLine(id, line, text):
            var s = (data["docs"]?.array ?? []).first { $0["id"]?.uint == id }?["body"]?.string ?? ""
            return MeetingSeries.tick(&s, line: line, saying: text) && setDocBody(&data, doc: id, to: s, ts: ts)
        }
    }
}
