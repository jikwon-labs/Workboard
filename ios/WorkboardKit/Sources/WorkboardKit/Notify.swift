// What to notify about, as the Mac app decides it (NotifySettings in
// src/model.rs, notify_candidates in src/app/notify.rs): direct messages,
// channels set to everything, huddles, reactions to my messages, and the
// Inbox's mentions, thread replies, assignments, comments and changes on my
// tasks, plus answers to my forms and people joining (for owners and
// admins). The choices are each person's own: kept with the workspace in
// the Mac's shape (`extra.notify`), the same on all their devices (Mine.swift).

import Foundation

public struct NotifyPrefs: Codable, Equatable, Sendable {
    public var direct = true
    public var mentions = true
    /// Replies in threads I started or wrote in.
    public var replies = true
    public var huddles = true
    /// Reactions to my messages.
    public var reactions = false
    public var assigned = true
    /// Comments on tasks I'm on or made.
    public var comments = true
    /// Someone else changes the status, due date or priority of my tasks,
    /// or takes me off one.
    public var taskChanges = true
    /// Once a day at `dueTime`: my tasks due today and overdue.
    public var due = true
    public var dueTime = "09:00"
    public var meetings = true
    public var meetingMinutes = 10
    /// My goals due today.
    public var goals = true
    /// Someone else's progress takes my goal past 25, 50, 75 or 100%. Only
    /// the Mac has a switch for it: the iPhone reads it from the synced
    /// choices (`init(mac:)`) and passes it on to the server's pushes.
    public var goalMilestones = true
    public var forms = true
    /// Someone joins the workspace (owners and admins).
    public var team = true
    public var sound = true
    /// The number on the app icon: Primary Inbox rows, unread direct
    /// messages, and unread messages in channels set to "all".
    public var badge = true
    /// Channel messages: "all", "mentions" or "nothing".
    public var channelDefault = "mentions"
    /// Channels set apart from `channelDefault`.
    public var channelModes: [UInt64: String] = [:]
    /// No notifications until then (seconds since 1970).
    public var mutedUntil: Int64 = 0
    /// "Pause notifications on a schedule": every week on `quietDays`, none
    /// from `quietFrom` to `quietTo` ("HH:MM"; a span that ends before it
    /// starts runs past midnight). The same on all my devices.
    public var quiet = false
    public var quietFrom = "09:00"
    public var quietTo = "18:00"
    /// The days a span starts on: bit 0 Monday ... bit 6 Sunday.
    public var quietDays = 0b001_1111
    /// Words to be told about like a mention, separated by commas
    /// (NotifySettings::keywords on the Mac).
    public var keywords = ""

    public init() {}

    /// Every kind on and every channel loud: what exists at all (so a later
    /// change of mind doesn't bring back old news).
    public static var everything: NotifyPrefs {
        var p = NotifyPrefs()
        p.reactions = true
        p.channelDefault = "all"
        return p
    }

    public func channelMode(_ id: UInt64) -> String { channelModes[id] ?? channelDefault }

    public mutating func setChannelMode(_ id: UInt64, _ mode: String) {
        channelModes[id] = mode == channelDefault ? nil : mode
    }

    /// A direct message muted (/mute in it): nothing about it is told. Its
    /// own "nothing" whatever the default for channels, which direct
    /// messages don't follow (NotifySettings::dm_muted on the Mac).
    public func dmMuted(_ id: UInt64) -> Bool { channelModes[id] == "nothing" }

    public mutating func setDMMuted(_ id: UInt64, _ muted: Bool) {
        channelModes[id] = muted ? "nothing" : nil
    }

    /// No notifications at `now`: paused by hand, or in the quiet hours on
    /// this phone's clock.
    public func muted(now: Int64, calendar: Calendar = .current) -> Bool {
        mutedUntil > now || quietAt(now, calendar: calendar)
    }

    /// "HH:MM" as minutes after midnight, or nil.
    public static func minutes(_ hhmm: String) -> Int? {
        let p = hhmm.split(separator: ":")
        guard p.count == 2, let h = Int(p[0]), let m = Int(p[1]), (0..<24).contains(h), (0..<60).contains(m) else { return nil }
        return h * 60 + m
    }

    /// Whether `minute` (after midnight) on `weekday` (0 Monday ... 6
    /// Sunday) is in the quiet hours (wb_net::QuietHours::covers_local).
    public func quietCovers(weekday: Int, minute: Int) -> Bool {
        guard quiet, let from = Self.minutes(quietFrom), let to = Self.minutes(quietTo), from != to else { return false }
        func on(_ d: Int) -> Bool { quietDays & (1 << (d % 7)) != 0 }
        if from < to { return on(weekday) && minute >= from && minute < to }
        // past midnight: the evening of a day picked, or the morning after one
        return (on(weekday) && minute >= from) || (on(weekday + 6) && minute < to)
    }

    /// Whether `ts` (seconds) is in the quiet hours on `calendar`'s clock.
    public func quietAt(_ ts: Int64, calendar: Calendar = .current) -> Bool {
        guard quiet else { return false }
        let c = calendar.dateComponents([.weekday, .hour, .minute], from: Date(timeIntervalSince1970: TimeInterval(ts)))
        // Calendar's weekday is 1 Sunday ... 7 Saturday
        let weekday = ((c.weekday ?? 1) + 5) % 7
        return quietCovers(weekday: weekday, minute: (c.hour ?? 0) * 60 + (c.minute ?? 0))
    }

    /// The choices kept with the workspace in the Mac's shape
    /// (NotifySettings in src/model/extra.rs, `extra.notify`) and
    /// `extra.muted_until`, which my devices keep in step (Mine.swift).
    public init(mac n: JSON, mutedUntil m: Int64?) {
        self.init()
        func b(_ k: String, _ d: Bool) -> Bool { n[k]?.bool ?? d }
        direct = b("direct", direct); mentions = b("mentions", mentions); replies = b("replies", replies)
        huddles = b("huddles", huddles); reactions = b("reactions", reactions); assigned = b("assigned", assigned)
        comments = b("comments", comments); taskChanges = b("task_changes", taskChanges); due = b("due", due)
        dueTime = n["due_time"]?.string ?? dueTime
        meetings = b("meetings", meetings)
        meetingMinutes = n["meeting_minutes"]?.int.map { Int($0) } ?? meetingMinutes
        goals = b("goals", goals); forms = b("forms", forms); team = b("team", team); sound = b("sound", sound)
        goalMilestones = b("goal_milestones", goalMilestones)
        badge = b("dock_badge", badge)
        channelDefault = n["channel_default"]?.string ?? channelDefault
        if let modes = n["channel_modes"]?.array {
            channelModes = [:]
            for pair in modes {
                if let id = pair[0]?.uint, let mode = pair[1]?.string { channelModes[id] = mode }
            }
        }
        keywords = n["keywords"]?.string ?? keywords
        quiet = b("quiet", quiet)
        quietFrom = n["quiet_from"]?.string ?? quietFrom
        quietTo = n["quiet_to"]?.string ?? quietTo
        quietDays = n["quiet_days"]?.int.map { Int($0) } ?? quietDays
        mutedUntil = m ?? mutedUntil
    }

    /// These choices in the Mac's shape, keeping what only the Mac has
    /// (desktop banners, chat, reminders, goal milestones...) from `base`.
    /// `goalMilestones` is not written: the iPhone can't change it, and a
    /// copy read before the Mac changed it would undo that change.
    public func mac(base: JSON?) -> JSON {
        var o = base?.object ?? [:]
        o["direct"] = .bool(direct); o["mentions"] = .bool(mentions); o["replies"] = .bool(replies)
        o["huddles"] = .bool(huddles); o["reactions"] = .bool(reactions); o["assigned"] = .bool(assigned)
        o["comments"] = .bool(comments); o["task_changes"] = .bool(taskChanges); o["due"] = .bool(due)
        o["due_time"] = .string(dueTime); o["meetings"] = .bool(meetings); o["meeting_minutes"] = .int(Int64(meetingMinutes))
        o["goals"] = .bool(goals); o["forms"] = .bool(forms); o["team"] = .bool(team); o["sound"] = .bool(sound)
        o["dock_badge"] = .bool(badge)
        o["channel_default"] = .string(channelDefault)
        o["channel_modes"] = .array(channelModes.keys.sorted().map { id in [.id(id), .string(channelModes[id] ?? "")] })
        o["keywords"] = .string(keywords)
        o["quiet"] = .bool(quiet); o["quiet_from"] = .string(quietFrom); o["quiet_to"] = .string(quietTo)
        o["quiet_days"] = .int(Int64(quietDays))
        return .object(o)
    }

    /// `keywords` one by one, trimmed, blanks left out.
    public var keywordList: [String] {
        keywords.split(whereSeparator: { $0 == "," || $0 == "\n" })
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
    }

    /// The keyword `text` has (ignoring case), if any (wb_sync::mentions::has_keyword).
    public func keywordIn(_ text: String) -> String? {
        let low = text.lowercased()
        return keywordList.first { low.contains($0.lowercased()) }
    }

    /// The language the server writes this phone's push banners in: "ko"
    /// when the phone's first preferred language is Korean, else "en" (the
    /// same rule as the app's History.korean).
    public static func pushLanguage(_ preferred: [String] = Locale.preferredLanguages) -> String {
        preferred.first?.hasPrefix("ko") == true ? "ko" : "en"
    }

    /// What the server needs for this phone's pushes (wb_net::PushPrefs),
    /// sent with the push token, with banners in the phone's language.
    public var forServer: JSON { forServer(lang: Self.pushLanguage()) }

    /// `forServer` with banners in `lang`. The kinds after `muted_until`
    /// tell the server this app takes huddles, reactions, task news, form
    /// answers, people joining and goal milestones as pushes too (an app
    /// that sends none of them gets only messages).
    public func forServer(lang: String, utcOffset: Int = TimeZone.current.secondsFromGMT()) -> JSON {
        let modes: [JSON] = channelModes.keys.sorted().map { id in
            let mode: String = channelModes[id] ?? ""
            return JSON.object(["channel": JSON.id(id), "mode": JSON.string(mode)])
        }
        let words: [JSON] = keywordList.map { JSON.string($0) }
        var o: [String: JSON] = [:]
        o["direct"] = .bool(direct)
        o["mentions"] = .bool(mentions)
        o["replies"] = .bool(replies)
        o["channel_default"] = .string(channelDefault)
        o["channel_modes"] = .array(modes)
        o["keywords"] = .array(words)
        o["muted_until"] = .int(mutedUntil)
        if quiet, let from = Self.minutes(quietFrom), let to = Self.minutes(quietTo) {
            // on this phone's clock as it is now; the phone sends its
            // choices again when they change
            o["quiet"] = .object([
                "from": .int(Int64(from)), "to": .int(Int64(to)), "days": .int(Int64(quietDays)),
                "utc_offset": .int(Int64(utcOffset)),
            ])
        }
        o["huddles"] = .bool(huddles)
        o["reactions"] = .bool(reactions)
        o["assigned"] = .bool(assigned)
        o["comments"] = .bool(comments)
        o["task_changes"] = .bool(taskChanges)
        o["forms"] = .bool(forms)
        o["team"] = .bool(team)
        o["goal_milestones"] = .bool(goalMilestones)
        o["lang"] = .string(lang)
        return .object(o)
    }

    // a file saved by an older build may lack newer fields
    public init(from decoder: Decoder) throws {
        self.init()
        let c = try decoder.container(keyedBy: CodingKeys.self)
        func v<T: Decodable>(_ k: CodingKeys, _ d: T) -> T { (try? c.decodeIfPresent(T.self, forKey: k)) ?? d }
        direct = v(.direct, direct); mentions = v(.mentions, mentions); replies = v(.replies, replies)
        huddles = v(.huddles, huddles); reactions = v(.reactions, reactions); assigned = v(.assigned, assigned)
        comments = v(.comments, comments); taskChanges = v(.taskChanges, taskChanges); due = v(.due, due)
        dueTime = v(.dueTime, dueTime); meetings = v(.meetings, meetings); meetingMinutes = v(.meetingMinutes, meetingMinutes)
        goals = v(.goals, goals); forms = v(.forms, forms); team = v(.team, team); sound = v(.sound, sound)
        goalMilestones = v(.goalMilestones, goalMilestones)
        badge = v(.badge, badge); channelDefault = v(.channelDefault, channelDefault)
        channelModes = v(.channelModes, channelModes); mutedUntil = v(.mutedUntil, mutedUntil)
        keywords = v(.keywords, keywords)
        quiet = v(.quiet, quiet); quietFrom = v(.quietFrom, quietFrom); quietTo = v(.quietTo, quietTo)
        quietDays = v(.quietDays, quietDays)
    }
}

/// One thing to tell the person about.
public struct Note: Equatable, Sendable {
    public enum Kind: Sendable { case direct, channel, huddle, reaction, mention, keyword, reply, boardReply, docComment, docReply, assigned, comment, taskChange, form, member }
    public enum Target: Equatable, Sendable {
        case channel(UInt64, thread: UInt64?)
        case task(UInt64)
        /// a whiteboard with one of its comments open
        case board(UInt64, comment: UInt64)
        /// a doc with one of its comments open (the comment on the text)
        case doc(UInt64, comment: UInt64)
        case people
    }

    public let key: String
    public let kind: Kind
    /// In English (as the Mac writes it); `who` and `subject` let a screen
    /// put it in its own language.
    public let title: String
    public let body: String
    public let target: Target
    /// When it happened; nil for things without a time (reactions, joins).
    public let ts: Int64?
    /// The person it is about, and the place or task ("#general", a task
    /// name), or for a reaction its emoji.
    public var who = ""
    public var subject = ""
    /// For a keyword: the word.
    public var word = ""
    /// A message's: the member who wrote it (nil for a bot, which posts
    /// under its own name in `who`), and "#general" when it is in a channel
    /// (nil in a direct message). The iPhone shows them as Slack does: the
    /// author's photo, and the channel under their name (MessageSender).
    public var author: UInt64?
    public var place: String?
    /// The picture of the bot that wrote it, when it has one.
    public var icon: MessageSender.Icon?

    public init(key: String, kind: Kind, title: String, body: String, target: Target, ts: Int64?, who: String = "", subject: String = "") {
        self.key = key; self.kind = kind; self.title = title; self.body = body; self.target = target; self.ts = ts; self.who = who; self.subject = subject
    }
}

public enum Notify {
    /// How long a message stays news (FRESH_SECS), and a huddle (HUDDLE_FRESH_SECS).
    public static let freshSecs: Int64 = 24 * 3600
    public static let huddleFreshSecs: Int64 = 5 * 60
    /// More than this many at once go out as one summary (BURST).
    public static let burst = 3

    static func preview(_ m: JSON) -> String {
        // without its formatting marks (as the Mac's banners)
        let t = ChatFormat.plain(m["text"]?.string ?? "")
        if !t.isEmpty { return String(t.prefix(140)) }
        return sentWhat(m["attachments"]?.array ?? [])
    }

    /// What a message with only attachments says in a banner: a voice
    /// message, a photo, a video, both, or a file ("" for none), as the
    /// Mac's sent_what. Notifications.swift translates it.
    public static func sentWhat(_ a: [JSON]) -> String {
        let kinds = Set(a.map { $0["kind"]?.string ?? "Image" })
        if a.isEmpty { return "" }
        if kinds.contains("Audio") { return "Sent a voice message" }
        if kinds.contains(where: { $0 != "Image" && $0 != "Video" }) { return "Sent a file" }
        if kinds == ["Image", "Video"] { return "Sent photos and videos" }
        return kinds == ["Video"] ? "Sent a video" : "Sent a photo"
    }

    /// notify_candidates: everything the choices ask to be told about.
    /// `manager`: I'm an owner or admin (people joining). `inbox`: the
    /// Inbox rows when the caller has them already (SyncClient.inboxItems).
    /// `everyTask`: comments and changes on tasks I don't watch too (the
    /// keys that must not become news when I turn a task's updates on).
    /// `since`: leave out what happened before then (seconds): `fresh`
    /// drops it anyway, so a scan needn't build notes for all of history.
    /// `keysOnly`: titles and texts left empty (only the keys are wanted).
    public static func candidates(_ data: JSON, prefs n: NotifyPrefs, me: UInt64, manager: Bool, inbox: [InboxItem]? = nil, everyTask: Bool = false,
                                  since: Int64? = nil, keysOnly: Bool = false) -> [Note] {
        var names: [UInt64: (shown: String, full: String)] = [:]
        for m in data["members"]?.array ?? [] {
            guard let id = m["id"]?.uint, names[id] == nil else { continue }
            names[id] = (Mentions.shownName(m), m["name"]?.string ?? "")
        }
        let who = { (id: UInt64) -> String in
            let n = names[id]?.shown ?? ""
            return n.isEmpty ? "Someone" : n
        }
        // entries written before ids were kept name me by my full name
        let fullName = { (id: UInt64) in names[id]?.full ?? "" }
        let preview = { (m: JSON) -> String in keysOnly ? "" : Self.preview(m) }
        func old(_ ts: Int64?) -> Bool {
            guard let since, let ts else { return false }
            return ts < since
        }
        var out: [Note] = []
        var keys = Set<String>()
        func add(_ note: Note) { if keys.insert(note.key).inserted { out.append(note) } }
        // a keyword in a message that doesn't already mention me (told as a mention)
        let named = Mentions.names(Mentions.members(of: data))
        func keywordHit(_ m: JSON) -> String? {
            guard n.mentions, !n.keywordList.isEmpty else { return nil }
            let saved = (m["mentions"]?.array ?? []).compactMap(\.uint)
            let mentionsMe = saved.isEmpty ? Mentions.ids(in: m["text"]?.string ?? "", names: named).contains(me) : saved.contains(me)
            return mentionsMe ? nil : n.keywordIn(m["text"]?.string ?? "")
        }

        // chat: direct messages, channels set to everything, huddles, reactions
        let botName = Edits.botName(data.at("extra.bot_name")?.string ?? "")
        // who a message comes from, and the member when it isn't a bot
        func sender(_ m: JSON) -> (String, UInt64?) {
            let author = m["author"]?.uint ?? 0
            if m["workboard_bot"]?.bool == true { return (botName, nil) }
            if MessageView.isFromBot(m), let b = m["bot"]?.string { return (b, nil) }
            return (who(author), author)
        }
        // the picture a bot's message shows in the chat (MessageView.isGitHub)
        func icon(_ m: JSON) -> MessageSender.Icon? {
            if m["workboard_bot"]?.bool == true { return .workboard }
            return m["bot"]?.string == MessageView.gitHubBot ? .github : nil
        }
        for c in data["channels"]?.array ?? [] {
            guard let cid = c["id"]?.uint else { continue }
            let dm = c["kind"]?.string == "Direct"
            let people = (c["members"]?.array ?? []).compactMap(\.uint)
            if (dm || c["private"]?.bool == true) && !people.contains(me) { continue }
            // a direct message tells every message unless muted
            let mode = dm ? (n.dmMuted(cid) ? "nothing" : "all") : n.channelMode(cid)
            if mode == "nothing" { continue }
            let place = dm ? who(people.first { $0 != me } ?? me) : "#\(c["name"]?.string ?? "")"
            for m in c["messages"]?.array ?? [] {
                guard let mid = m["id"]?.uint else { continue }
                let author = m["author"]?.uint ?? 0
                let key = "chat:\(cid):\(mid)"
                let ts = m["ts"]?.int ?? 0
                // the channel's copy of a thread reply: the reply itself is told
                if !MessageView.isWritten(m, by: me) && !old(ts) && !MessageView.isImported(m) && m["thread_of"]?.uint == nil {
                    // a bot (the workspace's own, a webhook) posts under its own name
                    let (from, human) = sender(m)
                    func said(_ note: Note) -> Note {
                        var note = note
                        note.author = human
                        note.place = dm ? nil : place
                        note.icon = icon(m)
                        return note
                    }
                    if m["call"]?.string != nil {
                        if n.huddles {
                            add(Note(key: key, kind: .huddle, title: "\(from) started a huddle",
                                     body: dm ? "Join from the conversation" : "Join in \(place)", target: .channel(cid, thread: nil), ts: ts, who: from, subject: dm ? "" : place))
                        }
                    } else if dm {
                        if n.direct { add(said(Note(key: key, kind: .direct, title: from, body: preview(m), target: .channel(cid, thread: nil), ts: ts, who: from))) }
                    } else if mode == "all" {
                        add(said(Note(key: key, kind: .channel, title: "\(from) in \(place)", body: preview(m), target: .channel(cid, thread: nil), ts: ts, who: from, subject: place)))
                    } else if let word = keywordHit(m) {
                        var note = said(Note(key: key, kind: .keyword, title: "\(from) said \"\(word)\" in \(place)", body: preview(m), target: .channel(cid, thread: nil), ts: ts, who: from, subject: place))
                        note.word = word
                        add(note)
                    }
                }
                let replies = m["replies"]?.array ?? []
                // keywords in a channel's threads
                if !dm {
                    for r in replies where !MessageView.isWritten(r, by: me) && !old(r["ts"]?.int) && !MessageView.isImported(r) {
                        guard let rid = r["id"]?.uint, let word = keywordHit(r) else { continue }
                        let (from, human) = sender(r)
                        var note = Note(key: "chat:\(cid):\(rid)", kind: .keyword, title: "\(from) said \"\(word)\" in \(place)", body: preview(r), target: .channel(cid, thread: mid), ts: r["ts"]?.int, who: from, subject: place)
                        note.word = word
                        note.author = human
                        note.place = place
                        note.icon = icon(r)
                        add(note)
                    }
                }
                if dm && n.direct {
                    for r in replies where !MessageView.isWritten(r, by: me) && !old(r["ts"]?.int) && !MessageView.isImported(r) {
                        guard let rid = r["id"]?.uint else { continue }
                        let (from, human) = sender(r)
                        var note = Note(key: "chat:\(cid):\(rid)", kind: .direct, title: from, body: preview(r), target: .channel(cid, thread: mid), ts: r["ts"]?.int, who: from)
                        note.author = human
                        note.icon = icon(r)
                        add(note)
                    }
                }
                if n.reactions {
                    for (msg, thread) in [(m, UInt64?.none)] + replies.map({ ($0, UInt64?.some(mid)) }) where msg["author"]?.uint == me {
                        for re in msg["reactions"]?.array ?? [] {
                            let emoji = re["emoji"]?.string ?? ""
                            for u in (re["users"]?.array ?? []).compactMap(\.uint) where u != me {
                                add(Note(key: "react:\(cid):\(msg["id"]?.uint ?? 0):\(emoji):\(u)", kind: .reaction, title: "\(who(u)) reacted \(emoji) to your message",
                                         body: preview(msg), target: .channel(cid, thread: thread), ts: nil, who: who(u), subject: emoji))
                            }
                        }
                    }
                }
            }
        }

        // the Inbox: mentions, thread replies, assignments, comments and changes on my tasks
        let myName = fullName(me)
        let tasks = Dictionary((data["tasks"]?.array ?? []).compactMap { t in t["id"]?.uint.map { ($0, t) } }, uniquingKeysWith: { a, _ in a })
        let plainChannels = Set((data["channels"]?.array ?? []).filter { $0["kind"]?.string == "Channel" }.compactMap { $0["id"]?.uint })
        let directChannels = Set((data["channels"]?.array ?? []).filter { $0["kind"]?.string == "Direct" }.compactMap { $0["id"]?.uint })
        var looked = ImportedLookup(data)
        for it in inbox ?? Inbox.items(data, me: me) where (it.author != me || it.bot != nil) && !old(it.ts) {
            let from = it.bot ?? who(it.author)
            let key: String, target: Note.Target
            var task: JSON?
            switch it.source {
            case .task(let id):
                // two lines in the same second by the same person share an Inbox key
                key = "task:\(it.key):\(it.text)"
                target = .task(id)
                task = tasks[id]
            case .chat(let ch, _, let thread):
                if plainChannels.contains(ch) && n.channelMode(ch) == "nothing" { continue }
                if directChannels.contains(ch) && n.dmMuted(ch) { continue }
                if looked.isImported(it) { continue }
                key = it.key
                target = .channel(ch, thread: thread)
            case .board(let b, let c):
                key = it.key
                target = .board(b, comment: c)
            case .doc(let d, let c):
                key = it.key
                target = .doc(d, comment: c)
            }
            let mine = everyTask || (task.map { Inbox.watches($0, me: me) } ?? false)
            var note: Note
            if it.mention {
                guard n.mentions else { continue }
                // (a doc without a title, as its comments say it)
                let place = it.isDoc && it.title.isEmpty ? "Untitled" : it.title
                note = Note(key: key, kind: .mention, title: "\(from) mentioned you in \(place)", body: String(it.text.prefix(140)), target: target, ts: it.ts, who: from, subject: it.title)
            } else if case .doc = it.source {
                // by the comments choice, as comments on my tasks
                guard n.comments else { continue }
                let place = it.title.isEmpty ? "Untitled" : it.title
                note = it.reply
                    ? Note(key: key, kind: .docReply, title: "\(from) replied to a comment on \(place)", body: String(it.text.prefix(140)), target: target, ts: it.ts, who: from, subject: it.title)
                    : Note(key: key, kind: .docComment, title: "\(from) commented on \(place)", body: String(it.text.prefix(140)), target: target, ts: it.ts, who: from, subject: it.title)
            } else if it.reply, case .board = it.source {
                guard n.replies else { continue }
                let place = it.title.isEmpty ? "Untitled whiteboard" : it.title
                note = Note(key: key, kind: .boardReply, title: "\(from) replied to your comment on \(place)", body: String(it.text.prefix(140)), target: target, ts: it.ts, who: from, subject: it.title)
            } else if it.reply {
                guard n.replies else { continue }
                note = Note(key: key, kind: .reply, title: "\(from) replied in \(it.title)", body: String(it.text.prefix(140)), target: target, ts: it.ts, who: from, subject: it.title)
            } else if it.assigned {
                guard n.assigned else { continue }
                note = Note(key: key, kind: .assigned, title: "\(from) assigned you a task", body: it.title, target: target, ts: it.ts, who: from, subject: it.title)
            } else if it.comment && task != nil {
                guard n.comments && mine else { continue }
                note = Note(key: key, kind: .comment, title: "\(from) commented on \(it.title)", body: String(it.text.prefix(140)), target: target, ts: it.ts, who: from, subject: it.title)
            } else if task != nil {
                let t = it.text
                let change = t.hasPrefix("changed status") || t.hasPrefix("changed due date") || t.hasPrefix("set priority")
                    || (!myName.isEmpty && t == "removed assignee \(myName)")
                guard n.taskChanges && mine && change else { continue }
                note = Note(key: key, kind: .taskChange, title: it.title, body: "\(from) \(t)", target: target, ts: it.ts, who: from, subject: t)
            } else {
                continue
            }
            // a mention or reply in a conversation: who wrote it, and where
            if case .chat(let ch, _, _) = it.source, note.kind == .mention || note.kind == .reply {
                note.author = it.bot == nil ? it.author : nil
                note.icon = it.workboardBot ? .workboard : it.bot == MessageView.gitHubBot ? .github : nil
                note.place = directChannels.contains(ch) ? nil : it.title
            }
            add(note)
        }

        // people joining (for owners and admins)
        if n.team && manager {
            for m in data["members"]?.array ?? [] {
                guard let id = m["id"]?.uint, id != me, m["invited"]?.bool != true else { continue }
                add(Note(key: "member:\(id)", kind: .member, title: "\(m["name"]?.string ?? "") joined \(data["workspace"]?.string ?? "")",
                         body: "Say hello in a direct message", target: .people, ts: nil, who: m["name"]?.string ?? "", subject: data["workspace"]?.string ?? ""))
            }
        }

        // answers to my forms
        if n.forms {
            let forms = data.at("extra.forms")?.array ?? []
            let mine = forms.filter { $0["owner"]?.uint == me }
            let mineIds = Set(mine.compactMap { $0["id"]?.uint })
            let mineNames = Set(mine.compactMap { $0["name"]?.string })
            if !mine.isEmpty {
                for t in data["tasks"]?.array ?? [] {
                    guard let tid = t["id"]?.uint else { continue }
                    for a in t["activity"]?.array ?? [] where a["author"]?.uint != me && a["comment"]?.bool != true && !old(a["ts"]?.int) {
                        let text = a["text"]?.string ?? ""
                        guard text.hasPrefix("submitted the form ") else { continue }
                        let name = String(text.dropFirst("submitted the form ".count))
                        // the form the task says it answers; by its name (then
                        // its list) for answers from apps that don't record it
                        let form = t["form"]?.uint ?? Edits.oldAnswerForm(forms, name: name, list: t["list_id"]?.uint ?? 0)
                        guard form.map(mineIds.contains) ?? mineNames.contains(name) else { continue }
                        add(Note(key: "form:\(tid)", kind: .form, title: "New answer to \(name)", body: "\(who(a["author"]?.uint ?? 0)) answered: \(t["name"]?.string ?? "")",
                                 target: .task(tid), ts: a["ts"]?.int, who: who(a["author"]?.uint ?? 0), subject: name))
                    }
                }
            }
        }
        return out
    }

    /// `isImported` for many rows: each conversation's messages are looked
    /// up by id once.
    struct ImportedLookup {
        let channels: [UInt64: JSON]
        var byId: [UInt64: [UInt64: JSON]] = [:]

        init(_ data: JSON) {
            channels = Dictionary((data["channels"]?.array ?? []).compactMap { c in c["id"]?.uint.map { ($0, c) } }, uniquingKeysWith: { a, _ in a })
        }

        mutating func isImported(_ it: InboxItem) -> Bool {
            guard case .chat(let ch, let msg, let thread) = it.source, let c = channels[ch] else { return false }
            if byId[ch] == nil {
                var m: [UInt64: JSON] = [:]
                for x in c["messages"]?.array ?? [] { if let id = x["id"]?.uint, m[id] == nil { m[id] = x } }
                byId[ch] = m
            }
            let ms = byId[ch] ?? [:]
            let m = thread == nil ? ms[msg] : ms[thread!]?["replies"]?.array?.first { $0["id"]?.uint == msg }
            return m.map(MessageView.isImported) ?? false
        }
    }

    /// An Inbox row from imported (Slack) history: old news, never announced.
    static func isImported(_ data: JSON, _ it: InboxItem) -> Bool {
        guard case .chat(let ch, let msg, let thread) = it.source,
              let c = (data["channels"]?.array ?? []).first(where: { $0["id"]?.uint == ch }) else { return false }
        let ms = c["messages"]?.array ?? []
        let m = thread == nil ? ms.first { $0["id"]?.uint == msg } : ms.first { $0["id"]?.uint == thread }?["replies"]?.array?.first { $0["id"]?.uint == msg }
        return m.map(MessageView.isImported) ?? false
    }

    /// What is new since `seen`: fresh enough (a day, five minutes for a
    /// huddle), not already told. `seen` gains every key of `all` (what
    /// exists with every kind on), so turning a kind on later doesn't bring
    /// back old news.
    public static func fresh(_ found: [Note], all: [String], seen: inout Set<String>, now: Int64) -> [Note] {
        var out: [Note] = []
        for n in found where seen.insert(n.key).inserted {
            let limit = n.kind == .huddle ? huddleFreshSecs : freshSecs
            if let ts = n.ts, now - ts > limit { continue }
            out.append(n)
        }
        seen.formUnion(all)
        return out
    }

    /// What was already told, per workspace (its `SyncClient.pushKey`).
    /// The first look at a workspace in this run only remembers what is
    /// there; switching to another one and back keeps each one's own list,
    /// so a workspace just opened doesn't announce its whole last day.
    public struct Told: Sendable {
        var byWorkspace: [String: Set<String>] = [:]
        public init() {}

        /// `Notify.fresh` for `workspace`, or nothing on its first look.
        public mutating func fresh(_ found: [Note], all: [String], workspace: String, now: Int64) -> [Note] {
            guard var seen = byWorkspace[workspace] else {
                byWorkspace[workspace] = Set(all).union(found.map(\.key))
                return []
            }
            let out = Notify.fresh(found, all: all, seen: &seen, now: now)
            byWorkspace[workspace] = seen
            return out
        }
    }

    /// The once-a-day summary of my tasks due on `day` and overdue by then,
    /// or nil when there are none ("3 tasks are due today", "2 overdue tasks").
    public static func dueSummary(_ view: WorkspaceView, me: UInt64, day: String) -> String? {
        let mine = view.myTasks(me: me)
        let today = mine.filter { $0.due == day }.count
        let late = mine.filter { ($0.due ?? "9999") < day }.count
        switch (today, late) {
        case (0, 0): return nil
        case (1, 0): return "1 task is due today"
        case (let d, 0): return "\(d) tasks are due today"
        case (0, 1): return "1 overdue task"
        case (0, let l): return "\(l) overdue tasks"
        case (let d, let l): return "\(d) due today, \(l) overdue"
        }
    }

    /// A notification shown on this iPhone, as `readOnes` and
    /// `callsNotPushed` look at it: its "channel", "id" (the message or
    /// reply), "parent" (a thread reply's), "ts" (the message's time) and
    /// "kind" (the server's: "huddle", "reaction"...), "target" (where a tap
    /// goes: "wb:90:91" for a whiteboard comment, "doc:40:41" for a doc's), and when it was shown.
    public struct Shown: Sendable {
        public let id: String
        public let channel: UInt64?
        public let message: UInt64?
        public let thread: UInt64?
        public let ts: Int64?
        public let shownAt: Int64
        public let kind: String?
        public let target: String?
        public init(id: String, channel: UInt64?, message: UInt64?, thread: UInt64?, ts: Int64?, shownAt: Int64, kind: String? = nil, target: String? = nil) {
            self.id = id; self.channel = channel; self.message = message; self.thread = thread; self.ts = ts; self.shownAt = shownAt; self.kind = kind
            self.target = target
        }
    }

    /// The calls in `calls` that no shown notification tells already. The
    /// server pushes a call that starts while the app isn't connected, so
    /// the catch-up after reconnecting rings only the ones it didn't (an
    /// older server, or pushes not set up). A huddle push names its
    /// conversation, and counts when it was shown no earlier than a minute
    /// before the call started (an old call's push left in the list doesn't
    /// hide a new one); a call told as a message (an older server, or this
    /// app's own notification) names the message.
    public static func callsNotPushed(_ calls: [Note], shown: [Shown]) -> [Note] {
        calls.filter { n in
            guard n.kind == .huddle, case .channel(let ch, _) = n.target else { return true }
            let message = n.key.split(separator: ":").last.flatMap { UInt64($0) }
            return !shown.contains { s in
                guard s.channel == ch else { return false }
                if let message, s.message == message { return true }
                return s.kind == "huddle" && s.shownAt + 60 >= (n.ts ?? 0)
            }
        }
    }

    /// The shown notifications about what I have read, here or on my other
    /// devices: a message up to its conversation's read position, a thread
    /// reply marked read (`extra.replies_read`). One without a time (from an
    /// older server, or a summary) goes by when it was shown.
    public static func readOnes(_ shown: [Shown], data: JSON, me: UInt64? = nil) -> [String] {
        var read: [UInt64: Int64] = [:]
        for c in data["channels"]?.array ?? [] {
            if let id = c["id"]?.uint { read[id] = c["last_read"]?.int ?? 0 }
        }
        let repliesRead = Set((data.at("extra.replies_read")?.array ?? []).compactMap(\.string))
        return shown.filter { n in
            // a reply under a whiteboard comment: gone once that comment's
            // replies are all read (its sheet was open), or it was deleted
            if let me, case .board(let b, let c) = PushTarget(target: n.target, task: nil, channel: nil, parent: nil) {
                return boardCommentRead(data, board: b, comment: c, me: me, read: repliesRead)
            }
            // a comment on a doc's text or a reply under it: gone once the
            // comment and its replies are read (its card was open), or it
            // was deleted
            if let me, case .doc(let d, let c) = PushTarget(target: n.target, task: nil, channel: nil, parent: nil) {
                return docCommentRead(data, doc: d, comment: c, me: me, read: repliesRead)
            }
            guard let ch = n.channel else { return false }
            if n.thread != nil {
                // reading the conversation isn't reading its threads
                guard let id = n.message else { return false }
                return repliesRead.contains("chat:\(ch):\(id)")
            }
            guard let r = read[ch], r > 0 else { return false }
            return (n.ts ?? n.shownAt) <= r
        }.map(\.id)
    }

    /// Whether every reply someone else left under a whiteboard comment is
    /// marked read (true too when the comment or its board is gone).
    static func boardCommentRead(_ data: JSON, board: UInt64, comment: UInt64, me: UInt64, read: Set<String>) -> Bool {
        guard let b = (data.at("extra.whiteboards")?.array ?? []).first(where: { $0["id"]?.uint == board }),
              let c = (b["comments"]?.array ?? []).first(where: { $0["id"]?.uint == comment }) else { return true }
        return (c["replies"]?.array ?? []).allSatisfy { r in
            r["author"]?.uint == me || r["id"]?.uint.map { read.contains(Inbox.boardReplyKey(board: board, reply: $0)) } ?? true
        }
    }

    /// Whether a doc comment and every reply under it that someone else
    /// wrote are marked read (true too when the comment or its doc is gone).
    static func docCommentRead(_ data: JSON, doc: UInt64, comment: UInt64, me: UInt64, read: Set<String>) -> Bool {
        guard let d = (data["docs"]?.array ?? []).first(where: { $0["id"]?.uint == doc }) else { return true }
        let cs = d["comments"]?.array ?? []
        guard cs.contains(where: { $0["id"]?.uint == comment }) else { return true }
        return cs.allSatisfy { c in
            guard let id = c["id"]?.uint, id == comment || c["reply_to"]?.uint == comment, c["author"]?.uint != me else { return true }
            return read.contains(DocComments.inboxKey(doc: doc, comment: id))
        }
    }

    /// The app icon's number, as the Mac's Dock counts it (dock_count and
    /// inbox_badge in src/app): Primary Inbox rows not marked read
    /// (`extra.replies_read`), my reminders that are due (unless the Mac's
    /// "reminders" choice is off), unread direct messages, and unread
    /// messages in the channels set to notify about every message (unless
    /// the Mac's "chat" count is off). An @mention there that waits in the
    /// Inbox counts once, and the channel's copy of a thread reply doesn't,
    /// as it isn't announced (loud_unread).
    public static func badge(_ data: JSON, view: WorkspaceView, me: UInt64, inbox items: [InboxItem]? = nil, now: Int64 = nowTs()) -> Int {
        let read = Set((data.at("extra.replies_read")?.array ?? []).compactMap(\.string))
        let waiting = (items ?? Inbox.items(data, me: me)).filter { $0.tab == .primary && !read.contains($0.key) }
        let reminders = data.at("extra.notify.reminders")?.bool == false ? 0
            : (data.at("extra.reminders")?.array ?? []).filter {
                ($0["owner"]?.uint ?? me) == me && $0["done"]?.bool != true && ($0["due_ts"]?.int ?? Int64.max) <= now
            }.count
        let visible = view.visibleChannels(me: me)
        let dms = visible.filter { $0.kind == .direct }.reduce(0) { $0 + $1.unread(me: me) }
        var loud = 0
        if data.at("extra.notify.chat")?.bool != false {
            // the choices kept with the workspace, which the Mac shares
            let prefs = NotifyPrefs(mac: data.at("extra.notify") ?? [:], mutedUntil: nil)
            let channels = visible.filter { $0.kind == .channel && prefs.channelMode($0.id) == "all" && $0.unread(me: me) > 0 }
            if !channels.isEmpty {
                let keys = Set(waiting.map(\.key))
                loud = channels.reduce(0) { $0 + $1.unread(me: me, beyond: keys) }
            }
        }
        return waiting.count + reminders + dms + loud
    }
}
