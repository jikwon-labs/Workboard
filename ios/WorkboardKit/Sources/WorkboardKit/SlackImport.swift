// "Import from Slack", the same as the Mac app's (src/app/slack.rs, whose
// comment at the top says it all): a Slack workspace export (.zip, from
// Slack's Settings > Import/Export Data) becomes channels and messages here.
//
// The export holds users.json (the people), channels.json (public channels;
// groups.json the private ones when there are any) and a folder per channel
// with one JSON file per day. People are matched to members first by the
// member an earlier import remembered for their Slack id (the shared
// `extra.slack_map`, so a renamed member or a teammate's import still finds
// them; `Member.slack` from older Mac versions after it), then by email,
// then by a name only one member has; two Slack people are never matched to
// the same member on their own. Each person can then be pointed at a member,
// added as a new member, or brought in under my name (their name in front of
// their messages, my own choice kept in `extra.slack_under_me`, never
// shared). A new member is made only when a message of theirs actually comes
// in. Messages keep their times, thread replies go under their message,
// files come in as links, and every message carries `imported`
// ("slack:<channel>:<ts>") so it isn't news for anyone and importing the same
// export again adds nothing twice.
//
// Every rule here is the Mac's, step for step and in the same order (new ids
// too), and `SlackGoldenTests` checks that both make the same messages from
// the same export (ios/WorkboardKit/Tests/WorkboardKitTests/Fixtures/slack).
// One difference: the Mac notes which shared matches were only carried over
// from older lists (`extra.slack_carried`) after every merge; the iPhone does
// it when an import starts (`noteCarried`), reading every match without a
// stamp as carried, which is what a teammate's Mac that joined the
// workspace does.

import Foundation

public struct SlackUser: Equatable, Sendable {
    public var id: String
    /// the Slack handle
    public var handle: String
    public var realName: String
    public var display: String
    public var email: String

    public init(id: String, handle: String = "", realName: String = "", display: String = "", email: String = "") {
        self.id = id
        self.handle = handle
        self.realName = realName
        self.display = display
        self.email = email
    }

    /// The name to show: the real name, else the display name, else the handle.
    public var shown: String {
        [realName, display, handle].first { !$0.trimmed.isEmpty }?.trimmed ?? id
    }
}

public struct SlackFile: Equatable, Sendable {
    public var name: String
    public var link: String
}

public struct SlackMsg: Equatable, Sendable {
    /// the author's Slack id (empty for a bot or an app)
    public var user: String
    /// a name to fall back on (a bot's, or the profile kept with the message)
    public var name: String
    public var text: String
    /// Slack's "1700000000.000200"
    public var ts: String
    /// the message a reply belongs to (its ts); nil for a plain message
    public var thread: String?
    public var files: [SlackFile]

    public init(user: String, name: String = "", text: String, ts: String, thread: String? = nil, files: [SlackFile] = []) {
        self.user = user
        self.name = name
        self.text = text
        self.ts = ts
        self.thread = thread
        self.files = files
    }
}

public struct SlackChannel: Equatable, Sendable {
    public var name: String
    public var topic: String
    public var isPrivate: Bool
    public var members: [String]
    public var messages: [SlackMsg]

    public init(name: String, topic: String = "", isPrivate: Bool = false, members: [String] = [], messages: [SlackMsg] = []) {
        self.name = name
        self.topic = topic
        self.isPrivate = isPrivate
        self.members = members
        self.messages = messages
    }
}

/// Where one Slack person's messages go.
public enum SlackAssign: Hashable, Sendable {
    /// a member here
    case member(UInt64)
    /// a new member made for them
    case new
    /// under my name, with theirs in front
    case me
}

/// An export read and matched against this workspace, waiting for Import.
public struct SlackPlan: Sendable {
    public var users: [SlackUser]
    public var channels: [SlackChannel]
    /// Slack id -> where their messages go, for everyone in `people`
    public var assign: [String: SlackAssign]
    /// `assign` as matching proposed it, before anyone changed it: a person
    /// left as proposed was matched, not decided on
    public var proposed: [String: SlackAssign]
    /// the people to list, in order: everyone who wrote something, then
    /// channel members matched to a member here
    public var people: [String]

    public var messageCount: Int { channels.reduce(0) { $0 + $1.messages.count } }

    public func user(_ id: String) -> SlackUser? { users.first { $0.id == id } }

    /// The name to show for a Slack id.
    public func shown(_ id: String) -> String { user(id)?.shown ?? id }

    /// The member a Slack person is matched to, if any.
    public func matched(_ id: String) -> UInt64? {
        if case .member(let m)? = assign[id] { return m }
        return nil
    }

    /// People not matched to a member, in the listed order.
    public var unmatched: [String] { people.filter { matched($0) == nil } }

    /// Members more than one Slack person is pointed at, with those people
    /// (by member id).
    public var sharedMembers: [(member: UInt64, people: [String])] {
        var by: [UInt64: [String]] = [:]
        for id in people {
            if let m = matched(id) { by[m, default: []].append(id) }
        }
        return by.filter { $0.value.count > 1 }.sorted { $0.key < $1.key }.map { (member: $0.key, people: $0.value) }
    }

    /// The person's name with what tells two of one name apart: their email,
    /// else their Slack handle (the Mac dialog's rows).
    public func label(_ id: String) -> String {
        let u = user(id)
        var who = shown(id)
        if let e = u?.email.trimmed, !e.isEmpty {
            who += " (\(e))"
        } else if let h = u?.handle.trimmed, !h.isEmpty {
            who += " (@\(h))"
        }
        return who
    }
}

/// What an import did.
public struct SlackImportResult: Equatable, Sendable {
    /// Channels made or given messages.
    public var channels: Int
    public var messages: Int
    /// Private channels made with only me in them (none of their Slack
    /// members is a member here).
    public var alone: [String]
    /// Shared matches that are nobody's decision (Sync.carryMapEntry): Slack
    /// id -> member.
    public var carried: [String: UInt64]
}

/// Why an export couldn't be read, in the words the Mac uses (shown through
/// the app's Korean table).
public struct SlackExportError: Error, Equatable, CustomStringConvertible {
    public let message: String
    public var description: String { message }

    public static let notZip = SlackExportError(message: "That file couldn't be opened as a .zip.")
    public static let noChannelsFile = SlackExportError(message: "This isn't a Slack export: channels.json is missing.")
    public static let noChannels = SlackExportError(message: "This Slack export has no channels.")
}

public enum SlackImport {
    /// Where `extra.slack_map` sits (SLACK_MAP in src/model.rs).
    public static let mapPath = "extra.slack_map"

    // MARK: reading an export

    /// Read a Slack export .zip (read_zip + read_export in slack.rs), entry
    /// by entry from the file.
    public static func read(zip url: URL) throws -> (users: [SlackUser], channels: [SlackChannel]) {
        let z: ZipReader
        do {
            z = try ZipReader(url: url)
        } catch {
            throw SlackExportError.notZip
        }
        return try read(z)
    }

    static func read(_ z: ZipReader) throws -> (users: [SlackUser], channels: [SlackChannel]) {
        var files: [String: ZipEntry] = [:]
        for e in z.entries where !e.isDirectory { files[e.name] = e }
        // the folder with channels.json: the top, or one folder down (the
        // zip may have everything inside one folder)
        let has = { (root: String) in files[root + "channels.json"] != nil || files[root + "groups.json"] != nil }
        var root: String?
        if has("") {
            root = ""
        } else {
            var tops = Set<String>()
            for name in files.keys {
                if let slash = name.firstIndex(of: "/") { tops.insert(String(name[..<slash])) }
            }
            root = tops.filter { $0 != "__MACOSX" }.sorted { $0.utf8.lexicographicallyPrecedes($1.utf8) }.map { $0 + "/" }.first(where: has)
        }
        guard let root else { throw SlackExportError.noChannelsFile }
        func json(_ name: String) -> JSON? {
            guard let e = files[name] else { return nil }
            do {
                return try JSON(parsing: z.data(e))
            } catch is ZipError {
                return nil
            } catch {
                return nil
            }
        }
        let users: [SlackUser] = (json(root + "users.json")?.array ?? []).map { u in
            let real = s(u, "real_name")
            return SlackUser(id: s(u, "id"), handle: s(u, "name"), realName: real.isEmpty ? s(u, "profile", "real_name") : real,
                             display: s(u, "profile", "display_name"), email: s(u, "profile", "email"))
        }.filter { !$0.id.isEmpty }
        var channels: [SlackChannel] = []
        for (file, isPrivate) in [("channels.json", false), ("groups.json", true)] {
            guard let list = json(root + file) else { continue }
            for c in list.array ?? [] {
                let name = s(c, "name")
                // only a plain folder name inside the export
                if name.isEmpty || name.contains("/") || name.contains("..") { continue }
                let folder = root + name + "/"
                let days = files.keys.filter { k in
                    guard k.hasPrefix(folder) else { return false }
                    let rest = k.dropFirst(folder.count)
                    return !rest.contains("/") && rest.hasSuffix(".json") && rest != ".json"
                }.sorted { $0.utf8.lexicographicallyPrecedes($1.utf8) }
                var messages: [SlackMsg] = []
                for day in days {
                    guard let v = json(day) else { continue }
                    for m in v.array ?? [] {
                        if let m = message(m) { messages.append(m) }
                    }
                }
                // in time order, keeping the order of messages of one time
                messages = messages.enumerated().sorted { a, b in
                    let x = tsSecsF(a.element.ts), y = tsSecsF(b.element.ts)
                    return x != y ? x < y : a.offset < b.offset
                }.map(\.element)
                let topic = s(c, "topic", "value")
                channels.append(SlackChannel(name: name, topic: topic.isEmpty ? s(c, "purpose", "value") : topic, isPrivate: isPrivate,
                                             members: (c["members"]?.array ?? []).compactMap(\.string), messages: messages))
            }
        }
        if channels.isEmpty { throw SlackExportError.noChannels }
        return (users, channels)
    }

    /// The string at a path, or "" (slack.rs `s`).
    static func s(_ v: JSON, _ path: String...) -> String {
        var v = v
        for k in path {
            guard let x = v[k] else { return "" }
            v = x
        }
        return v.string ?? ""
    }

    /// Slack's notices (someone joined, the topic changed) aren't messages.
    static let skipped: Set<String> = [
        "channel_join", "channel_leave", "channel_topic", "channel_purpose", "channel_name",
        "channel_archive", "channel_unarchive", "group_join", "group_leave",
    ]

    static func message(_ m: JSON) -> SlackMsg? {
        if (m["type"]?.string ?? "message") != "message" { return nil }
        if skipped.contains(s(m, "subtype")) { return nil }
        let ts = s(m, "ts")
        if ts.isEmpty { return nil }
        let t = s(m, "thread_ts")
        let thread = !t.isEmpty && t != ts ? t : nil
        let files: [SlackFile] = (m["files"]?.array ?? []).map { f in
            let name = [s(f, "name"), s(f, "title")].first { !$0.isEmpty } ?? "file"
            let link = [s(f, "permalink"), s(f, "url_private")].first { !$0.isEmpty } ?? ""
            return SlackFile(name: name, link: link)
        }
        let name = [s(m, "user_profile", "real_name"), s(m, "user_profile", "display_name"), s(m, "username"), s(m, "bot_profile", "name")]
            .first { !$0.isEmpty } ?? ""
        let text = s(m, "text")
        if text.trimmed.isEmpty && files.isEmpty { return nil }
        return SlackMsg(user: s(m, "user"), name: name, text: text, ts: ts, thread: thread, files: files)
    }

    static func tsSecsF(_ ts: String) -> Double { Double(ts) ?? 0 }

    /// Slack's "1700000000.000200" as whole seconds.
    public static func tsSecs(_ ts: String) -> Int64 {
        Int64(ts.split(separator: ".", omittingEmptySubsequences: false).first ?? "") ?? 0
    }

    /// Slack's markup as plain text: <@U1> becomes @Name, <#C1|general>
    /// #general, <https://x|label> "label (https://x)", and &amp; &lt; &gt;
    /// the characters.
    public static func plainText(_ text: String, names: [String: String]) -> String {
        var out = String.UnicodeScalarView()
        var rest = Substring(text).unicodeScalars
        while let i = rest.firstIndex(of: "<") {
            out.append(contentsOf: rest[..<i])
            let after = rest[rest.index(after: i)...]
            guard let j = after.firstIndex(of: ">") else {
                out.append(contentsOf: rest[i...])
                rest = Substring.UnicodeScalarView()
                break
            }
            let inner = String(after[..<j])
            let target: String, label: String?
            if let bar = inner.unicodeScalars.firstIndex(of: "|") {
                target = String(inner.unicodeScalars[..<bar])
                label = String(inner.unicodeScalars[inner.unicodeScalars.index(after: bar)...])
            } else {
                target = inner
                label = nil
            }
            var piece: String
            if target.hasPrefix("@") {
                let id = String(target.unicodeScalars.dropFirst())
                piece = "@" + (label ?? names[id] ?? id)
            } else if target.hasPrefix("#") {
                piece = "#" + (label ?? String(target.unicodeScalars.dropFirst()))
            } else if target.hasPrefix("!") {
                let special = String(target.unicodeScalars.dropFirst())
                let first = special.unicodeScalars.split(separator: "^", maxSplits: 1, omittingEmptySubsequences: false).first.map { String(String.UnicodeScalarView($0)) } ?? special
                piece = "@" + (label ?? first)
            } else {
                let link = target.hasPrefix("mailto:") ? String(target.unicodeScalars.dropFirst(7)) : target
                if let l = label, !l.utf8.elementsEqual(link.utf8) {
                    piece = "\(l) (\(link))"
                } else {
                    piece = link
                }
            }
            out.append(contentsOf: piece.unicodeScalars)
            rest = after[after.index(after: j)...]
        }
        out.append(contentsOf: rest)
        return String(out).replacingOccurrences(of: "&lt;", with: "<").replacingOccurrences(of: "&gt;", with: ">").replacingOccurrences(of: "&amp;", with: "&")
    }

    // MARK: the workspace's side

    static func strings(_ j: JSON?) -> [String] { (j?.array ?? []).compactMap(\.string) }

    static func member(_ data: JSON, _ id: UInt64) -> JSON? {
        (data["members"]?.array ?? []).first { $0["id"]?.uint == id }
    }

    /// The Slack people I bring in under my name: my own choices, and any
    /// still on my member from an older Mac version that I haven't pointed
    /// elsewhere since (Data::slack_under_me).
    public static func underMe(_ data: JSON, me: UInt64) -> [String] {
        var out = strings(data.at("extra.slack_under_me"))
        let notMine = strings(data.at("extra.slack_not_under_me"))
        for sid in strings(member(data, me)?["slack_mine"]) where !out.contains(sid) && !notMine.contains(sid) {
            out.append(sid)
        }
        return out
    }

    static func stamped(_ data: JSON, _ sid: String) -> Bool {
        data.at("extra.sync.values")?[Sync.mapPart(mapPath, sid)] != nil
    }

    /// The member a Slack person goes to by an earlier decision
    /// (Data::slack_member): their entry in the shared map, else the first
    /// member an older version listed them on. Once they have an entry, or
    /// had one taken away, the older lists no longer count, unless the entry
    /// was only carried over from them and its member is gone.
    public static func member(for sid: String, in data: JSON) -> UInt64? {
        let map = data.at(mapPath)?.object ?? [:]
        let isStamped = stamped(data, sid)
        let decided = map[sid] != nil || isStamped
        func legacy() -> UInt64? {
            (data["members"]?.array ?? []).first { strings($0["slack"]).contains(sid) }?["id"]?.uint
        }
        if decided {
            if let m = map[sid]?.uint, member(data, m) != nil { return m }
            if !isStamped && strings(data.at("extra.slack_carried")).contains(sid) { return legacy() }
            return nil
        }
        return legacy()
    }

    /// Note the shared matches nobody decided (no stamp: every decision is
    /// stamped as it is shared) as carried over, and the decided ones as not
    /// (Data::note_carried_slack, as on a teammate's Mac after joining).
    public static func noteCarried(_ data: inout JSON) {
        let map = data.at(mapPath)?.object ?? [:]
        var carried = strings(data.at("extra.slack_carried"))
        let before = carried
        for sid in map.keys.sorted() {
            if stamped(data, sid) {
                carried.removeAll { $0 == sid }
            } else if !carried.contains(sid) {
                carried.append(sid)
            }
        }
        if carried != before { setList(&data, "extra.slack_carried", carried) }
    }

    /// An older Mac version's "under my name", kept on my shared member, is
    /// copied to my own list (Data::keep_slack_under_me_personal).
    static func keepUnderMePersonal(_ data: inout JSON, me: UInt64) {
        guard let m = member(data, me) else { return }
        var mine = strings(data.at("extra.slack_under_me"))
        let notMine = strings(data.at("extra.slack_not_under_me"))
        var copied = false
        for sid in strings(m["slack_mine"]) where !mine.contains(sid) && !notMine.contains(sid) {
            mine.append(sid)
            copied = true
        }
        if copied { setList(&data, "extra.slack_under_me", mine) }
    }

    /// An older Mac version's matches on the members go into the shared map
    /// as nobody's decision, except a Slack id it left on two members
    /// (Data::fold_legacy_slack). Returns what was carried in.
    static func foldLegacy(_ data: inout JSON) -> [String: UInt64] {
        let members = data["members"]?.array ?? []
        var holders: [String: Int] = [:]
        for m in members {
            for sid in strings(m["slack"]) { holders[sid, default: 0] += 1 }
        }
        var map = data.at(mapPath)?.object ?? [:]
        var carried = strings(data.at("extra.slack_carried"))
        var out: [String: UInt64] = [:]
        for m in members {
            guard let id = m["id"]?.uint else { continue }
            for sid in strings(m["slack"]) {
                if (holders[sid] ?? 0) > 1 || map[sid] != nil || stamped(data, sid) { continue }
                map[sid] = .id(id)
                if !carried.contains(sid) { carried.append(sid) }
                out[sid] = id
            }
        }
        if !out.isEmpty {
            data.set(mapPath, .object(map))
            setList(&data, "extra.slack_carried", carried)
        }
        return out
    }

    /// A list kept in `extra`, left out when empty as the Mac writes it.
    static func setList(_ data: inout JSON, _ path: String, _ list: [String]) {
        if list.isEmpty {
            let key = String(path.dropFirst("extra.".count))
            if case .object(var extra)? = data["extra"] {
                extra[key] = nil
                data["extra"] = .object(extra)
            }
        } else {
            data.set(path, .array(list.map(JSON.string)))
        }
    }

    // MARK: matching

    /// Match the people in an export to members (slack.rs `plan`).
    public static func plan(_ data: JSON, me: UInt64, users: [SlackUser], channels: [SlackChannel]) -> SlackPlan {
        func low(_ x: String) -> String { x.trimmed.lowercased() }
        let members = data["members"]?.array ?? []
        let mine = underMe(data, me: me)
        var people: [String] = []
        var listed = Set<String>()
        for c in channels {
            for m in c.messages where !m.user.isEmpty && listed.insert(m.user).inserted {
                people.append(m.user)
            }
        }
        // decided at an earlier import (also for authors missing from users.json)
        var known: [String: UInt64] = [:]
        for id in users.map(\.id) + people where !mine.contains(id) {
            if let m = member(for: id, in: data) { known[id] = m }
        }
        let takenSet = Set(known.values)
        var byMail: [String: UInt64] = [:]
        var byName: [String: UInt64] = [:]
        for u in users where known[u.id] == nil && !mine.contains(u.id) {
            if !u.email.trimmed.isEmpty, let m = members.first(where: { low($0["email"]?.string ?? "") == low(u.email) }), let id = m["id"]?.uint {
                byMail[u.id] = id
                continue
            }
            let names = [u.realName, u.display, u.handle].filter { !$0.trimmed.isEmpty }.map(low)
            let found = members.filter { names.contains(low($0["name"]?.string ?? "")) }.compactMap { $0["id"]?.uint }
            // two members with that name: can't tell which
            if found.count == 1 { byName[u.id] = found[0] }
        }
        func count(_ map: [String: UInt64], _ m: UInt64) -> Int { map.values.filter { $0 == m }.count }
        var matched = known
        for (id, m) in byMail where count(byMail, m) == 1 && !takenSet.contains(m) {
            matched[id] = m
        }
        for (id, m) in byName where count(byMail, m) == 0 && count(byName, m) == 1 && !takenSet.contains(m) {
            matched[id] = m
        }
        var quiet = channels.flatMap(\.members).filter { matched[$0] != nil && !listed.contains($0) }
        quiet.sort { $0.utf8.lexicographicallyPrecedes($1.utf8) }
        var deduped: [String] = []
        for q in quiet where deduped.last != q { deduped.append(q) }
        people += deduped
        var assign: [String: SlackAssign] = [:]
        for id in people {
            if mine.contains(id) {
                assign[id] = .me
            } else if let m = matched[id] {
                assign[id] = .member(m)
            } else {
                assign[id] = .new
            }
        }
        return SlackPlan(users: users, channels: channels, assign: assign, proposed: assign, people: people)
    }

    /// Each member as the matching list shows them (member_choices): the
    /// name, with the email so two of one name differ; one of a shared name
    /// without an email gets their role (`role` turns it into words), and if
    /// that is still the same, the end of their id.
    public static func memberChoices(_ members: [JSON], role: (String) -> String = { $0 }) -> [(id: UInt64, label: String)] {
        func low(_ x: String) -> String { x.trimmed.lowercased() }
        let names = members.map { low($0["name"]?.string ?? "") }
        let first: [(id: UInt64, label: String)] = members.compactMap { m in
            guard let id = m["id"]?.uint else { return nil }
            let name = (m["name"]?.string ?? "").trimmed
            let email = (m["email"]?.string ?? "").trimmed
            let r = (m["role"]?.string ?? "").trimmed
            let shared = names.filter { $0 == low(m["name"]?.string ?? "") }.count > 1
            if !email.isEmpty { return (id, "\(name) (\(email))") }
            if shared && !r.isEmpty { return (id, "\(name) (\(role(r)))") }
            return (id, name)
        }
        return first.map { x in
            first.filter { low($0.label) == low(x.label) }.count > 1 ? (x.id, x.label + " #" + String(format: "%04d", Int(x.id % 10_000))) : x
        }
    }

    // MARK: bringing it in

    /// The name a channel from Slack gets here, and the one it gets when a
    /// channel of the other kind already has that name.
    static func channelNames(_ sc: SlackChannel) -> (name: String, alt: String) {
        let name = sc.name.trimmed.lowercased().replacingOccurrences(of: " ", with: "-")
        return (name, name + (sc.isPrivate ? "-private" : "-public"))
    }

    /// Where a message sits in its channel, in the order a scan from the
    /// top meets it: (message, 0), or (message, reply + 1) for a reply.
    struct Pos: Comparable {
        var message: Int
        var reply: Int
        static func < (a: Pos, b: Pos) -> Bool { (a.message, a.reply) < (b.message, b.reply) }
    }

    struct LegacyKey: Hashable {
        var ts: Int64
        var text: String
    }

    /// What a channel already holds, so each message of an export finds its
    /// copy from an earlier import at once (slack.rs `Imported`).
    struct Imported {
        var byKey: [String: (pos: Pos, id: UInt64)] = [:]
        var legacy: [LegacyKey: [(pos: Pos, author: UInt64, id: UInt64)]] = [:]
        var at: [UInt64: Int] = [:]

        init(_ messages: [JSON]) {
            for (i, m) in messages.enumerated() {
                if let id = m["id"]?.uint { at[id] = i }
                note(m, Pos(message: i, reply: 0))
                for (r, x) in (m["replies"]?.array ?? []).enumerated() {
                    note(x, Pos(message: i, reply: r + 1))
                }
            }
        }

        mutating func note(_ m: JSON, _ pos: Pos) {
            let id = m["id"]?.uint ?? 0
            if let k = m["imported"]?.string {
                if byKey[k] == nil { byKey[k] = (pos, id) }
            } else {
                legacy[LegacyKey(ts: m["ts"]?.int ?? 0, text: m["text"]?.string ?? ""), default: []].append((pos, m["author"]?.uint ?? 0, id))
            }
        }

        func find(_ key: String, ts: Int64, text: String, author: UInt64, unmade: Bool) -> UInt64? {
            let keyed = byKey[key]
            let old = legacy[LegacyKey(ts: ts, text: text)]?.first { unmade || $0.author == author }.map { (pos: $0.pos, id: $0.id) }
            switch (keyed, old) {
            case let (k?, o?): return k.pos <= o.pos ? k.id : o.id
            case let (k?, nil): return k.id
            case let (nil, o?): return o.id
            default: return nil
            }
        }
    }

    /// A new member for a Slack person (as the Mac writes Member).
    static func newMember(id: UInt64, name: String, email: String) -> JSON {
        let c = Edits.statusPalette[1 + Int(id % 13)]
        return [
            "id": .id(id), "name": .string(name), "color": .array(c.map { .int(Int64($0)) }),
            "display_name": "", "title": "", "photo": nil, "email": .string(email),
            "role": "Member", "invited": false, "status_text": "",
        ]
    }

    /// Bring the export in (import_slack_report in slack.rs). `newId` makes
    /// each new id, in the Mac's order; `now` is when channels were last read.
    public static func run(_ data: inout JSON, plan: SlackPlan, me: UInt64, now: Int64 = nowTs(), newId: () -> UInt64) -> SlackImportResult {
        keepUnderMePersonal(&data, me: me)
        var carriedOut = foldLegacy(&data)
        noteCarried(&data)
        var members = data["members"]?.array ?? []
        func memberExists(_ id: UInt64) -> Bool { members.contains { $0["id"]?.uint == id } }
        func memberShown(_ id: UInt64) -> String? { members.first { $0["id"]?.uint == id }.map(Mentions.shownName) }
        // Slack id -> member; nobody for people under my name, and people
        // who get a new member only once a message of theirs comes in
        var people: [String: UInt64] = [:]
        var toMake = Set<String>()
        var users: [String: SlackUser] = [:]
        for u in plan.users where users[u.id] == nil { users[u.id] = u }
        for id in plan.people {
            switch plan.assign[id] ?? .new {
            case .member(let m) where memberExists(m): people[id] = m
            case .member, .me: break
            case .new: if users[id] != nil { toMake.insert(id) }
            }
        }
        // names for @mentions: the member's name here, else Slack's
        var names: [String: String] = [:]
        for u in plan.users {
            names[u.id] = people[u.id].flatMap(memberShown) ?? u.shown
        }
        var channels = data["channels"]?.array ?? []
        var chans = 0, count = 0
        var touched: [UInt64] = []
        var alone: [(name: String, id: UInt64)] = []
        for sc in plan.channels {
            let (name, alt) = channelNames(sc)
            // the same kind of channel only: a private Slack channel never
            // pours into a public one of the same name, or the other way
            let existing = channels.firstIndex { c in
                c["kind"]?.string == "Channel" && (c["private"]?.bool ?? false) == sc.isPrivate
                    && (c["name"]?.string == name || c["name"]?.string == alt)
            }
            let ci: Int
            if let e = existing {
                ci = e
            } else {
                let id = newId()
                var ids = Array(Set(sc.members.compactMap { people[$0] })).sorted()
                if ids.isEmpty {
                    if sc.isPrivate {
                        // nobody to share it with: only me, not everyone
                        alone.append((name, id))
                    } else {
                        ids = members.compactMap { $0["id"]?.uint }
                    }
                }
                if !ids.contains(me) { ids.append(me) }
                let taken = channels.contains { $0["kind"]?.string == "Channel" && $0["name"]?.string == name }
                channels.append([
                    "id": .id(id), "name": .string(taken ? alt : name), "kind": "Channel", "topic": .string(sc.topic),
                    "members": .array(ids.map(JSON.id)), "messages": [], "last_read": .int(now),
                    "private": .bool(sc.isPrivate), "list": nil, "creator": .id(me),
                ])
                ci = channels.count - 1
            }
            var ch = channels[ci]
            var msgs = ch["messages"]?.array ?? []
            var chMembers = (ch["members"]?.array ?? []).compactMap(\.uint)
            var membersChanged = false
            // Slack ts -> where that message landed (for its replies)
            var parents: [String: UInt64] = [:]
            var here = Imported(msgs)
            var added = 0
            for m in sc.messages {
                // a new member still to make: the message counts as theirs
                let unmade = people[m.user] == nil && toMake.contains(m.user)
                var author: UInt64
                var prefix = ""
                if let id = people[m.user] {
                    author = id
                } else if unmade {
                    author = 0
                } else {
                    let shown = users[m.user].map(\.shown).flatMap { $0.isEmpty ? nil : $0 }
                    let who = shown ?? (m.name.isEmpty ? "Slack" : m.name)
                    author = me
                    prefix = who + ": "
                }
                var text = prefix + plainText(m.text, names: names)
                for f in m.files {
                    if !text.isEmpty { text += "\n" }
                    text += f.link.isEmpty ? "[\(f.name)]" : "[\(f.name)] \(f.link)"
                }
                let ts = tsSecs(m.ts)
                // Slack's ts is unique within a channel
                let key = "slack:\(sc.name):\(m.ts)"
                // already here (imported before)
                if let id = here.find(key, ts: ts, text: text, author: author, unmade: unmade) {
                    parents[m.ts] = id
                    continue
                }
                if unmade {
                    guard let u = users[m.user] else { continue }
                    let mid = newId()
                    members.append(newMember(id: mid, name: u.shown, email: u.email.trimmed))
                    people[m.user] = mid
                    if existing == nil, !chMembers.contains(mid) {
                        // a channel made by this import: they're in it
                        chMembers.append(mid)
                        membersChanged = true
                    }
                    author = mid
                }
                let id = newId()
                var msg = Edits.message(id: id, author: author, text: text, ts: ts)
                msg["imported"] = .string(key)
                if let p = m.thread.flatMap({ parents[$0] }), let pi = here.at[p] {
                    var reps = msgs[pi]["replies"]?.array ?? []
                    here.note(msg, Pos(message: pi, reply: reps.count + 1))
                    reps.append(msg)
                    msgs[pi]["replies"] = .array(reps)
                } else {
                    here.at[id] = msgs.count
                    here.note(msg, Pos(message: msgs.count, reply: 0))
                    msgs.append(msg)
                    parents[m.ts] = id
                }
                added += 1
            }
            // in time order (a stable sort, as the Mac's)
            msgs = msgs.enumerated().sorted { a, b in
                let x = a.element["ts"]?.int ?? 0, y = b.element["ts"]?.int ?? 0
                return x != y ? x < y : a.offset < b.offset
            }.map(\.element)
            ch["messages"] = .array(msgs)
            if membersChanged { ch["members"] = .array(chMembers.map(JSON.id)) }
            channels[ci] = ch
            if added > 0 || existing == nil {
                chans += 1
                if let id = ch["id"]?.uint { touched.append(id) }
            }
            count += added
        }
        data["channels"] = .array(channels)
        data["members"] = .array(members)
        // remember where each person went, for the next import (see slack.rs)
        let legacyMine = strings(member(data, me)?["slack_mine"])
        var map = data.at(mapPath)?.object ?? [:]
        var mapChanged = false
        var underList = strings(data.at("extra.slack_under_me"))
        var notList = strings(data.at("extra.slack_not_under_me"))
        var carried = strings(data.at("extra.slack_carried"))
        let (underBefore, notBefore, carriedBefore) = (underList, notList, carried)
        for sid in plan.people {
            let target = people[sid]
            let a = plan.assign[sid] ?? .new
            // a member no longer here: nothing was decided
            if case .member(let m) = a, target == nil, !memberExists(m) { continue }
            let underMe = a == .me
            if underMe != underList.contains(sid) {
                if underMe { underList.append(sid) } else { underList.removeAll { $0 == sid } }
            }
            // an older version's "under my name" stays on my member:
            // pointing them elsewhere is noted in my own data instead
            let notMine = !underMe && legacyMine.contains(sid)
            if notMine != notList.contains(sid) {
                if notMine { notList.append(sid) } else { notList.removeAll { $0 == sid } }
            }
            guard let target else { continue }
            if map[sid]?.uint != target {
                let decided = plan.proposed[sid] != a
                // nothing decided for them stands: no entry, or one for a
                // member who is gone (matching found someone else)
                let gone = map[sid].map { e in !members.contains { $0["id"]?.uint == e.uint } } ?? false
                let fresh = gone || (map[sid] == nil && !stamped(data, sid))
                // a Slack person an older version left on two members stays
                // with those lists until someone decides
                let onTwo = members.filter { strings($0["slack"]).contains(sid) }.count > 1
                if !decided && fresh && onTwo { continue }
                map[sid] = .id(target)
                mapChanged = true
                if decided {
                    carried.removeAll { $0 == sid }
                } else if fresh && !carried.contains(sid) {
                    carried.append(sid)
                }
                if !decided && fresh { carriedOut[sid] = target }
            }
        }
        if mapChanged { data.set(mapPath, .object(map)) }
        if underList != underBefore { setList(&data, "extra.slack_under_me", underList) }
        if notList != notBefore { setList(&data, "extra.slack_not_under_me", notList) }
        if carried != carriedBefore { setList(&data, "extra.slack_carried", carried) }
        // people who came in with their messages joined some of them
        let lonely = alone.filter { a in
            guard let c = channels.first(where: { $0["id"]?.uint == a.id }) else { return false }
            return (c["members"]?.array ?? []).allSatisfy { $0.uint == me }
        }.map(\.name)
        // a carried entry later decided on is a decision after all
        carriedOut = carriedOut.filter { map[$0.key]?.uint == $0.value && carried.contains($0.key) }
        if count == 0 && chans == 0 {
            return SlackImportResult(channels: 0, messages: 0, alone: lonely, carried: carriedOut)
        }
        // old messages coming in aren't news: read up to the newest
        for id in touched {
            data.updateItem(at: "channels", id: id) { c in
                let newest = (c["messages"]?.array ?? []).compactMap { $0["ts"]?.int }.max() ?? 0
                c["last_read"] = .int(max(now, newest))
            }
        }
        return SlackImportResult(channels: chans, messages: count, alone: lonely, carried: carriedOut)
    }
}

extension SyncClient {
    /// Whether I may import from Slack: on the Mac only the owner and the
    /// admins of a team server may (may_manage), by what the server last
    /// said, or before that by my role in People.
    public var mayImportFromSlack: Bool {
        if let r = myRole { return r.manages }
        guard let me, let m = data.flatMap({ SlackImport.member($0, me) }) else { return false }
        return ["Owner", "Admin"].contains(m["role"]?.string ?? "")
    }

    /// Match an export read from its .zip against this workspace.
    public func slackPlan(users: [SlackUser], channels: [SlackChannel]) -> SlackPlan? {
        guard let data, let me else { return nil }
        return SlackImport.plan(data, me: me, users: users, channels: channels)
    }

    /// The members the matching list offers, with the labels that tell two
    /// of one name apart (`role` puts a role into words).
    public func slackMemberChoices(role: (String) -> String = { $0 }) -> [(id: UInt64, label: String)] {
        SlackImport.memberChoices(data?["members"]?.array ?? [], role: role)
    }

    /// Bring the export in as one edit. Nil when editing isn't allowed.
    @discardableResult
    public func importSlack(_ plan: SlackPlan) -> SlackImportResult? {
        guard mayImportFromSlack else { return nil }
        var result: SlackImportResult?
        // one id maker for the whole import (newId saves each id it makes)
        var maker = IdMaker(tag: settings.tag ?? 0, last: settings.lastId)
        let ok = editCarrying { d, me in
            let r = SlackImport.run(&d, plan: plan, me: me) { maker.next() }
            result = r
            return r.carried.sorted { $0.key < $1.key }.map { (path: SlackImport.mapPath, key: $0.key, value: JSON.id($0.value)) }
        }
        if maker.last != settings.lastId {
            settings.lastId = maker.last
            storage.save(settings)
        }
        return ok ? result : nil
    }
}
