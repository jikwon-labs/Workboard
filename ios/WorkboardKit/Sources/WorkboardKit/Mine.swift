// My own reading state, notification choices and favorites, kept in step
// with my other devices (my Mac) through the team server: wb_sync::mine in
// crates/wb-sync/src/mine.rs, which explains the rules. Same shapes, same
// results:
//
//   read          {"<channel>": {ts, at}}             newest change (a tie: the later ts)
//   replies_seen  seconds                              the later one wins
//   inbox         {"<row key>": {tab, at}}             newest change per row
//   replies_read  {"<row key>": {on, at}}              newest change per row
//   set           {"notify" | "muted_until" | "channel_groups": {value, at}}
//                                                      newest change
//   ai_chats      {"<chat>": {chat, at} | {gone, at}}   my AI chats I haven't
//                 shared, each whole: newest change per chat; a deleted (or
//                 shared) one stays as gone, so a device that still has it
//                 doesn't bring it back. The part is there only once either
//                 side has any.
//   favorites     {"<Location as compact JSON>": {on, at}}   my sidebar
//                 favorites ({"Space":5}, "Home"): newest change per item
//   starred       {"task:5" | "doc:7"...: {on, at}}   my starred items:
//                 newest change per item. New ones of both go at the end, in
//                 the order they were starred.
//   collected     ["favorites", "starred"]: only in this device's own
//                 `extra.mine_sync`, never sent (`sendable`)
//
// `extra.mine_sync` (never shared) is what this iPhone and the server last
// agreed on, so a change made here is told from one made elsewhere. Before
// anything is agreed, what this iPhone has is stamped 0 (it never undoes a
// change made elsewhere since). The same goes for favorites until this
// device has collected them itself once (`collected`): until then its
// mine_sync may hold only what an older version passed along, so nothing it
// lacks counts as un-starred, and updating never wipes another device's
// favorites. Parts a newer app adds pass along untouched.

import Foundation

public struct MineView: Equatable, Sendable {
    public var read: [UInt64: Int64] = [:]
    public var repliesSeen: Int64 = 0
    public var inboxCleared: Set<String> = []
    public var inboxLater: Set<String> = []
    public var repliesRead: Set<String> = []
    /// "notify" (the Mac's NotifySettings shape) and "muted_until"; one
    /// this device doesn't have is left out.
    public var settings: [String: JSON] = [:]
    /// Chat id -> my AI chat that only I can see (`extra.ai_chats` with
    /// `personal`), as the workspace copy has it. Nil while this device
    /// doesn't know who I am: then it neither sends nor takes any.
    public var aiChats: [UInt64: JSON]? = [:]
    /// My sidebar favorites (top-level `favorites`), each as `Mine.favKey`,
    /// in this device's order.
    public var favorites: [String] = []
    /// My starred items (`extra.starred`: "task:5", "doc:7"...), in this
    /// device's order.
    public var starred: [String] = []

    public init() {}
}

public enum Mine {
    /// The settings kept in step (wb_sync::mine::MINE_SETTINGS): my
    /// notification choices and my categories of channels in the sidebar.
    public static let settingKeys = ["notify", "muted_until", "channel_groups"]
    /// Fields of notify each device keeps for itself.
    public static let notifyLocal = ["fired"]
    /// The favorites kept in step item by item (wb_sync::mine::MINE_LISTS).
    public static let lists = ["favorites", "starred"]
    /// Only in this device's own copy of the state, never sent: the parts
    /// of `lists` it has collected itself (COLLECTED).
    public static let collectedKey = "collected"

    /// A sidebar favorite (a Location as the Mac's serde writes it) as its
    /// key in `favorites`: compact JSON, `{"Space":5}`, `"Home"` (fav_key).
    public static func favKey(_ j: JSON) -> String { j.serialized() }

    /// Whether AI chat `c` is one of `me`'s that only they can see
    /// (wb_sync::mine::is_my_own_chat).
    public static func isMyOwnChat(_ c: JSON, me: UInt64?) -> Bool {
        guard let me else { return false }
        return c["personal"]?.bool == true && c["by"]?.uint == me
    }

    /// What a workspace copy has (`me`: who I am there, for my AI chats).
    public static func view(of data: JSON, me: UInt64? = nil) -> MineView {
        var v = MineView()
        if let me {
            var chats: [UInt64: JSON] = [:]
            for c in data.at("extra.ai_chats")?.array ?? [] where isMyOwnChat(c, me: me) {
                if let id = c["id"]?.uint { chats[id] = c }
            }
            v.aiChats = chats
        } else {
            v.aiChats = nil
        }
        for c in data["channels"]?.array ?? [] {
            if let id = c["id"]?.uint, let r = c["last_read"]?.int, r > 0 { v.read[id] = r }
        }
        func list(_ k: String) -> Set<String> { Set((data.at("extra.\(k)")?.array ?? []).compactMap(\.string)) }
        v.favorites = (data["favorites"]?.array ?? []).map(favKey)
        v.starred = (data.at("extra.starred")?.array ?? []).compactMap(\.string)
        v.inboxCleared = list("inbox_cleared")
        v.inboxLater = list("inbox_later")
        v.repliesRead = list("replies_read")
        v.repliesSeen = data.at("extra.replies_seen")?.int ?? 0
        for k in settingKeys {
            if let s = data.at("extra.\(k)"), !s.isNull { v.settings[k] = settingValue(k, s) }
        }
        return v
    }

    /// notify without what stays on each device.
    public static func settingValue(_ key: String, _ v: JSON) -> JSON {
        guard key == "notify", case .object(var o) = v else { return v }
        for k in notifyLocal { o[k] = nil }
        return .object(o)
    }

    static func at(_ e: JSON?) -> Int64 { e?["at"]?.int ?? 0 }
    static func ts(_ e: JSON?) -> Int64 { e?["ts"]?.int ?? 0 }
    /// The parts this version knows; others (from a newer app) pass along.
    static let parts: Set<String> = ["read", "replies_seen", "inbox", "replies_read", "set", "ai_chats", "favorites", "starred", collectedKey]
    /// The most one `mine` message should carry (bytes of JSON; MAX_SEND):
    /// `split` cuts a bigger one, such as one with many long AI chats.
    public static let maxSend = 1024 * 1024

    static func tab(_ v: MineView, _ key: String) -> String {
        v.inboxCleared.contains(key) ? "cleared" : v.inboxLater.contains(key) ? "later" : ""
    }

    /// The stamp of a change to an entry stamped as `before` (nil: new):
    /// `now`, or right after `before` when this device's clock is behind it
    /// (set back, or another device's ran ahead), so the change still wins
    /// over the value it replaces. 0 stays 0 (mine.rs stamp_after).
    static func stamp(_ now: Int64, after before: JSON?) -> Int64 {
        guard now != 0, let before else { return now }
        return max(now, at(before) &+ 1)
    }

    /// The state to send: `known` with what differs in `view` stamped `now`
    /// (milliseconds; always after the change it replaces, `stamp(_:after:)`).
    /// Nothing this device lacks counts as a change.
    public static func collect(_ view: MineView, known: JSON, now nowIn: Int64) -> JSON {
        let now = (known.object ?? [:]).isEmpty ? 0 : nowIn
        var read = known["read"]?.object ?? [:]
        for (id, t) in view.read where read[String(id)].map(ts) != t {
            read[String(id)] = ["ts": .int(t), "at": .int(stamp(now, after: read[String(id)]))]
        }
        let seen = max(known["replies_seen"]?.int ?? 0, view.repliesSeen)

        let knownInbox = known["inbox"]?.object ?? [:]
        var inbox = knownInbox
        for k in Set(knownInbox.keys).union(view.inboxCleared).union(view.inboxLater) {
            let here = tab(view, k)
            if here != (knownInbox[k]?["tab"]?.string ?? "") {
                inbox[k] = ["tab": .string(here), "at": .int(stamp(now, after: knownInbox[k]))]
            }
        }
        let knownRR = known["replies_read"]?.object ?? [:]
        var rr = knownRR
        for k in Set(knownRR.keys).union(view.repliesRead) {
            let here = view.repliesRead.contains(k)
            if here != (knownRR[k]?["on"]?.bool ?? false) {
                rr[k] = ["on": .bool(here), "at": .int(stamp(now, after: knownRR[k]))]
            }
        }
        var set = known["set"]?.object ?? [:]
        for (k, v) in view.settings where set[k]?["value"] != v {
            set[k] = ["value": v, "at": .int(stamp(now, after: set[k]))]
        }
        // AI chats: every chat either side knows; one this device no longer
        // has as its own went (deleted or shared)
        let knownAi = known["ai_chats"]?.object ?? [:]
        var aiChats = knownAi
        if let mine = view.aiChats {
            let keys = Set(knownAi.keys.filter { UInt64($0) != nil }).union(mine.keys.map { String($0) })
            for k in keys {
                let here = UInt64(k).flatMap { mine[$0] }
                let there = knownAi[k]?["chat"]
                guard here != there else { continue }
                let t = stamp(now, after: knownAi[k])
                aiChats[k] = here.map { ["chat": $0, "at": .int(t)] } ?? ["gone": true, "at": .int(t)]
            }
        }
        // favorites, item by item; until this device has collected a part
        // itself, what it has counts as old and nothing it lacks as taken away
        var collected = Set((known[collectedKey]?.array ?? []).compactMap(\.string))
        var out = known.object ?? [:]
        for (part, have) in [("favorites", view.favorites), ("starred", view.starred)] {
            let ours = collected.contains(part)
            let partNow = ours ? now : 0
            let knownL = known[part]?.object ?? [:]
            let here = Set(have)
            var l = knownL
            for k in (ours ? Set(knownL.keys) : []).union(here) {
                let isOn = here.contains(k)
                if isOn != (knownL[k]?["on"]?.bool ?? false) {
                    l[k] = ["on": .bool(isOn), "at": .int(stamp(partNow, after: knownL[k]))]
                }
            }
            out[part] = .object(l)
            collected.insert(part)
        }
        out[collectedKey] = .array(collected.sorted().map(JSON.string))
        out["read"] = .object(read)
        out["replies_seen"] = .int(seen)
        out["inbox"] = .object(inbox)
        out["replies_read"] = .object(rr)
        out["set"] = .object(set)
        // only once there are any (the shape stays as it was)
        if !aiChats.isEmpty { out["ai_chats"] = .object(aiChats) }
        return .object(out)
    }

    /// `part` as messages of at most about `max` bytes each (wb_sync::mine::split):
    /// everything but the AI chats in the first, then the AI chats a few at
    /// a time. Merging them one after another is the same as merging `part`.
    /// What stays on this device (`collected`) never goes; nothing left:
    /// nothing to send.
    public static func split(_ whole: JSON, max: Int = maxSend) -> [JSON] {
        func size(_ v: JSON) -> Int { v.serialized().utf8.count }
        let part = sendable(whole)
        if part.object?.isEmpty == true { return [] }
        guard let chats = part["ai_chats"]?.object, size(part) > max else { return [part] }
        var rest = part.object ?? [:]
        rest["ai_chats"] = nil
        var out: [JSON] = []
        if !rest.isEmpty { out.append(.object(rest)) }
        var batch: [String: JSON] = [:]
        var batchSize = 0
        for k in chats.keys.sorted() {
            let e = chats[k]!
            let n = k.utf8.count + size(e) + 4
            if !batch.isEmpty, batchSize + n > max {
                out.append(["ai_chats": .object(batch)])
                batch = [:]
                batchSize = 0
            }
            batchSize += n
            batch[k] = e
        }
        if !batch.isEmpty { out.append(["ai_chats": .object(batch)]) }
        return out
    }

    /// `state` as it may leave the device: without `collected` (sendable).
    public static func sendable(_ state: JSON) -> JSON {
        guard case .object(var o) = state else { return state }
        o[collectedKey] = nil
        return .object(o)
    }

    /// The part of `state` that `base` doesn't have (wb_sync::mine::changes):
    /// the read positions, rows and settings whose entry differs,
    /// `replies_seen` when it differs, and parts from a newer app that
    /// differ. Merging it into anything is the same as merging all of
    /// `state`, as far as `base` goes there already, so a device sends only
    /// this instead of its whole state each time. `collected` is never in it.
    public static func changes(_ state: JSON, _ base: JSON) -> JSON {
        var out: [String: JSON] = [:]
        for (k, v) in state.object ?? [:] where k != collectedKey {
            let had = base[k]
            if k != "replies_seen", let entries = v.object, let old = had?.object {
                let diff = entries.filter { old[$0.key] != $0.value }
                if !diff.isEmpty { out[k] = .object(diff) }
            } else if had != v {
                out[k] = v
            }
        }
        return .object(out)
    }

    /// Put `other` into `base`; on a tie `base` keeps its own. True when it changed.
    @discardableResult
    public static func merge(_ base: inout JSON, _ other: JSON) -> Bool {
        let before = base
        var b = base.object ?? [:]
        var read = b["read"]?.object ?? [:]
        for (k, v) in other["read"]?.object ?? [:] where v.object != nil {
            if read[k] == nil || (at(v), ts(v)) > (at(read[k]), ts(read[k])) { read[k] = v }
        }
        b["read"] = .object(read)
        for (k, v) in other.object ?? [:] where !parts.contains(k) && b[k] == nil { b[k] = v }
        b["replies_seen"] = .int(max(b["replies_seen"]?.int ?? 0, other["replies_seen"]?.int ?? 0))
        // the parts this device collected itself: all either copy says
        if let theirs = other[collectedKey]?.array {
            let all = Set(theirs.compactMap(\.string)).union((b[collectedKey]?.array ?? []).compactMap(\.string))
            b[collectedKey] = .array(all.sorted().map(JSON.string))
        }
        for part in ["inbox", "replies_read", "set", "ai_chats", "favorites", "starred"] {
            // no AI chats on either side: none in the shape either
            if part == "ai_chats", b[part] == nil, (other[part]?.object ?? [:]).isEmpty { continue }
            var mine = b[part]?.object ?? [:]
            for (k, v) in other[part]?.object ?? [:] where v.object != nil {
                if mine[k] == nil || at(v) > at(mine[k]) { mine[k] = v }
            }
            b[part] = .object(mine)
        }
        base = .object(b)
        return base != before
    }

    /// The view a merged state stands for.
    public static func resolve(_ mine: JSON) -> MineView {
        var v = MineView()
        for (k, r) in mine["read"]?.object ?? [:] {
            if let id = UInt64(k) { v.read[id] = ts(r) }
        }
        v.repliesSeen = mine["replies_seen"]?.int ?? 0
        for (k, e) in mine["inbox"]?.object ?? [:] {
            switch e["tab"]?.string {
            case "cleared": v.inboxCleared.insert(k)
            case "later": v.inboxLater.insert(k)
            default: break
            }
        }
        for (k, e) in mine["replies_read"]?.object ?? [:] where e["on"]?.bool == true { v.repliesRead.insert(k) }
        for (k, e) in mine["set"]?.object ?? [:] {
            if let val = e["value"] { v.settings[k] = val }
        }
        var chats: [UInt64: JSON] = [:]
        for (k, e) in mine["ai_chats"]?.object ?? [:] {
            if let id = UInt64(k), let c = e["chat"] { chats[id] = c }
        }
        v.aiChats = chats
        v.favorites = onInOrder(mine, "favorites")
        v.starred = onInOrder(mine, "starred")
        return v
    }

    /// The favorites in `part` that are on, in the order they were starred
    /// (at the same moment, by key).
    static func onInOrder(_ mine: JSON, _ part: String) -> [String] {
        (mine[part]?.object ?? [:])
            .filter { $0.value["on"]?.bool == true }
            .map { (at: at($0.value), key: $0.key) }
            // keys by their bytes, as Rust orders strings
            .sorted { $0.at != $1.at ? $0.at < $1.at : $0.key.utf8.lexicographicallyPrecedes($1.key.utf8) }
            .map(\.key)
    }

    /// `want` in the order of the app's list `order`: the ones still in it
    /// in their order, then the new ones in `want`'s order (in_order).
    static func inOrder(_ order: [String], _ want: [String]) -> [String] {
        let keep = Set(want)
        var had = Set<String>()
        var out: [String] = []
        for k in order.filter({ keep.contains($0) }) + want where had.insert(k).inserted { out.append(k) }
        return out
    }

    /// `want` in the order of `order` (wb_sync::mine::keep_order).
    static func keepOrder(_ order: [String], _ want: Set<String>) -> [String] {
        var out = order.filter { want.contains($0) }
        let had = Set(out)
        out += want.subtracting(had).sorted()
        return out
    }

    /// Take a merged view into a workspace copy: later read positions,
    /// Inbox rows, replies read, the settings (notify keeps this device's
    /// own fields), my AI chats and my favorites. True when anything changed.
    @discardableResult
    public static func apply(_ v: MineView, to data: inout JSON, me: UInt64? = nil) -> Bool {
        let before = data
        if case .array(var chans) = data["channels"] ?? .null {
            for i in chans.indices {
                // the newest change: lower too ("Mark unread" elsewhere)
                guard let id = chans[i]["id"]?.uint, let r = v.read[id], r != (chans[i]["last_read"]?.int ?? 0) else { continue }
                chans[i]["last_read"] = .int(r)
            }
            data["channels"] = .array(chans)
        }
        if v.repliesSeen > (data.at("extra.replies_seen")?.int ?? 0) { data.set("extra.replies_seen", .int(v.repliesSeen)) }
        for (k, want) in [("inbox_cleared", v.inboxCleared), ("inbox_later", v.inboxLater), ("replies_read", v.repliesRead)] {
            let have = (data.at("extra.\(k)")?.array ?? []).compactMap(\.string)
            if Set(have) != want { data.set("extra.\(k)", .array(keepOrder(have, want).map(JSON.string))) }
        }
        if case .object(var n)? = v.settings["notify"] {
            for k in notifyLocal { n[k] = data.at("extra.notify.\(k)") }
            if data.at("extra.notify") != .object(n) { data.set("extra.notify", .object(n)) }
        }
        if let m = v.settings["muted_until"], data.at("extra.muted_until") != m { data.set("extra.muted_until", m) }
        if let g = v.settings["channel_groups"], g.array != nil, data.at("extra.channel_groups") != g { data.set("extra.channel_groups", g) }
        if let me, let want = v.aiChats { applyAiChats(want, me: me, to: &data) }
        applyFavorites(v, to: &data)
        return data != before
    }

    /// My favorites as my devices agreed on them: the ones here keep their
    /// order (and their JSON as it is), new ones go at the end.
    static func applyFavorites(_ v: MineView, to data: inout JSON) {
        let have = data["favorites"]?.array ?? []
        let haveKeys = have.map(favKey)
        if haveKeys != v.favorites {
            let favorites: [JSON] = inOrder(haveKeys, v.favorites).compactMap { k in
                if let i = haveKeys.firstIndex(of: k) { return have[i] }
                return try? JSON(parsing: k)
            }
            if favorites != have { data["favorites"] = .array(favorites) }
        }
        let starred = (data.at("extra.starred")?.array ?? []).compactMap(\.string)
        if starred != v.starred {
            let want = inOrder(starred, v.starred)
            if want != starred { data.set("extra.starred", .array(want.map(JSON.string))) }
        }
    }

    /// My AI chats as my devices agreed on them (apply_my_ai_chats on the
    /// Mac): the view has every one this device has, so one missing from it
    /// was deleted or shared on another device since. A chat shared
    /// meanwhile keeps the team's copy.
    static func applyAiChats(_ want: [UInt64: JSON], me: UInt64, to data: inout JSON) {
        let before = data.at("extra.ai_chats")?.array ?? []
        var chats = before.filter { c in
            !isMyOwnChat(c, me: me) || c["id"]?.uint.map { want[$0] != nil } == true
        }
        for id in want.keys.sorted() {
            let c = want[id]!
            guard isMyOwnChat(c, me: me), c["id"]?.uint == id else { continue }
            if let i = chats.firstIndex(where: { $0["id"]?.uint == id }) {
                guard chats[i]["personal"]?.bool == true else { continue }
                if chats[i] != c { chats[i] = c }
            } else {
                chats.append(c)
            }
        }
        if chats != before { data.set("extra.ai_chats", .array(chats)) }
    }
}

extension Edits {
    /// Replies by others in thread `parent` marked read (`extra.replies_read`,
    /// keyed like the Inbox's rows: "chat:CHANNEL:REPLY").
    public static func markThreadRead(_ data: inout JSON, channel: UInt64, parent: UInt64, me: UInt64) {
        guard let c = (data["channels"]?.array ?? []).first(where: { $0["id"]?.uint == channel }),
              let m = (c["messages"]?.array ?? []).first(where: { $0["id"]?.uint == parent }) else { return }
        var read = (data.at("extra.replies_read")?.array ?? []).compactMap(\.string)
        var have = Set(read)
        for r in m["replies"]?.array ?? [] where !MessageView.isWritten(r, by: me) {
            guard let id = r["id"]?.uint else { continue }
            let k = "chat:\(channel):\(id)"
            if have.insert(k).inserted { read.append(k) }
        }
        if read.count != (data.at("extra.replies_read")?.array ?? []).count { data.set("extra.replies_read", .array(read.map(JSON.string))) }
    }
}

extension SyncClient {
    /// The server sent my state: take it in and send back what this iPhone
    /// has that is newer (on a tie the server's stays).
    /// The server sent only what changed in my reading state (mine_part):
    /// the rest is as my devices last agreed, so the whole of it is that
    /// with this in it (on a tie the server's stays).
    func takeMinePart(_ part: JSON, onConnection: Bool = true) {
        guard let d = data else { return }
        var theirs = part
        Mine.merge(&theirs, d.at("extra.mine_sync") ?? [:])
        takeMine(theirs, onConnection: onConnection)
    }

    /// A quiet push from the server while this iPhone wasn't connected
    /// (read_payload in server/src/push.rs, "mine"): what changed in my
    /// reading state on my other devices, taken in as a `mine_part` is.
    /// `workspace` is the push's "ws": false when it is for another
    /// workspace kept here, or there's no copy to take it into yet.
    @discardableResult
    public func takeReadElsewhere(_ part: JSON, workspace: String?) -> Bool {
        if let workspace, !workspace.isEmpty, workspace != pushKey { return false }
        guard data != nil, part.object != nil else { return false }
        takeMinePart(part, onConnection: false)
        return true
    }

    func takeMine(_ theirs: JSON, onConnection: Bool = true) {
        // (said by the server on this connection; a quiet push isn't one)
        if onConnection { mineOK = true }
        guard var d = data else { return }
        let ours = Mine.collect(Mine.view(of: d, me: me), known: d.at("extra.mine_sync") ?? [:], now: nowMs())
        var merged = theirs
        Mine.merge(&merged, ours)
        Mine.apply(Mine.resolve(merged), to: &d, me: me)
        d.set("extra.mine_sync", merged)
        let changed = d != data
        if changed { data = d; refresh() }
        // only what the server lacks (what stays here, `collected`, aside):
        // also what a send that never arrived (the connection broke) had
        if let ws = socket { for p in Mine.split(Mine.changes(merged, theirs)) { send(.mine(data: p), on: ws) } }
        // read or cleared elsewhere: the icon's number and the choices follow
        if changed { onUpdate() }
    }

    /// The server keeps my state for my other devices (said on this connection).
    public var keepsMine: Bool { mineOK }

    /// My notification choices as kept with the workspace, which my other
    /// devices share; nil until one of them set them.
    public var syncedNotifyPrefs: NotifyPrefs? {
        guard let d = data, let n = d.at("extra.notify"), n.object != nil else { return nil }
        return NotifyPrefs(mac: n, mutedUntil: d.at("extra.muted_until")?.int)
    }

    /// Keep my notification choices with the workspace (for my other devices).
    public func setNotifyPrefs(_ p: NotifyPrefs) {
        editLocal { d in
            d.set("extra.notify", p.mac(base: d.at("extra.notify")))
            d.set("extra.muted_until", .int(p.mutedUntil))
        }
    }

    /// The thread of `parent` is open: its replies by others count as read
    /// (mark_thread_read on the Mac), here and on my other devices.
    public func markThreadRead(channel: UInt64, parent: UInt64) {
        guard let me else { return }
        editLocal { Edits.markThreadRead(&$0, channel: channel, parent: parent, me: me) }
    }

    /// Marks the replies under a whiteboard comment read (its sheet is open).
    public func markBoardRepliesRead(board: UInt64, comment: UInt64) {
        guard let me else { return }
        editLocal { Edits.markBoardRepliesRead(&$0, board: board, comment: comment, me: me) }
    }

    /// Marks a doc comment and the replies under it read (its card is open).
    public func markDocCommentRead(doc: UInt64, comment: UInt64) {
        guard let me else { return }
        editLocal { Edits.markDocCommentRead(&$0, doc: doc, comment: comment, me: me) }
    }

    /// After a change here: send my state when it changed since my devices
    /// last agreed (only to a server that said it keeps it).
    func sendMineIfChanged() {
        guard mineOK, let ws = socket, state.isConnected, var d = data else { return }
        let known = d.at("extra.mine_sync") ?? [:]
        let out = Mine.collect(Mine.view(of: d, me: me), known: known, now: nowMs())
        guard out != known else { return }
        // only what changed: the server merges entry by entry (and has the
        // rest, or gets it back after the next welcome; see takeMine)
        for p in Mine.split(Mine.changes(out, known)) { send(.mine(data: p), on: ws) }
        d.set("extra.mine_sync", out)
        data = d
    }

    func nowMs() -> Int64 { Int64(Date().timeIntervalSince1970 * 1000) }
}
