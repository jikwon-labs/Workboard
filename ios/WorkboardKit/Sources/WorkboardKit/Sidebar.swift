// The Mac sidebar's own things, in the Mac's stored format:
//
//   favorites       top-level `favorites`: Locations as serde writes them
//                   ({"Space": 5}, {"Folder": 6}, {"List": 7}, "Home"...).
//                   Each person's own (not in wb_sync SHARED, left empty in
//                   the team's copy), kept in step with my other devices
//                   through `mine` (Mine.swift, item by item).
//   extra.starred   "task:<id>", "doc:<id>", "dash:<id>", "wb:<id>",
//                   "form:<id>": starred items, each person's own
//                   (PERSONAL_EXTRA), kept in step with my other devices
//                   through `mine` too.
//   extra.bookmarks {id, title, url, personal?, channel?}: shared with the
//                   team (wb_sync SHARED); `channel` set: shown over that
//                   conversation's messages, none: the Overview's.
//   channels[].pos  the team's order of channels (src/model/channel_order.rs),
//                   which only the workspace's owner changes.
//   extra.channel_groups  my categories of channels {id, name, channels,
//                   folded}: personal, kept in step with my other devices
//                   through `mine` (Mine.settingKeys).
//   extra.hidden_cards  Overview cards turned off ("Recent", "Docs",
//                   "Bookmarks", "Folders", "Lists"): personal.
//   extra.labs      Labs options by key ("compact", "week_monday",
//                   "confetti"), keeping keys from newer apps: personal.

import Foundation

/// A Space, Folder or List in Favorites (the Mac's `Location`, as serde
/// writes it: {"Space": id}).
public enum Favorite: Hashable, Sendable {
    case space(UInt64)
    case folder(UInt64)
    case list(UInt64)

    public var json: JSON {
        switch self {
        case .space(let id): return ["Space": .id(id)]
        case .folder(let id): return ["Folder": .id(id)]
        case .list(let id): return ["List": .id(id)]
        }
    }

    /// Nil for a place this app doesn't star (Home, Inbox...), which stays as it is.
    public init?(_ j: JSON) {
        guard let o = j.object, o.count == 1 else { return nil }
        if let id = o["Space"]?.uint {
            self = .space(id)
        } else if let id = o["Folder"]?.uint {
            self = .folder(id)
        } else if let id = o["List"]?.uint {
            self = .list(id)
        } else {
            return nil
        }
    }
}

public enum Favorites {
    /// The places in Favorites, in the order they were added.
    public static func places(_ data: JSON) -> [Favorite] {
        (data["favorites"]?.array ?? []).compactMap(Favorite.init)
    }

    public static func has(_ data: JSON, _ f: Favorite) -> Bool { places(data).contains(f) }

    /// Action::ToggleFavorite: out when it's there, else at the end.
    public static func toggle(_ data: inout JSON, _ f: Favorite) {
        var all = data["favorites"]?.array ?? []
        if let i = all.firstIndex(where: { Favorite($0) == f }) {
            all.remove(at: i)
        } else {
            all.append(f.json)
        }
        data["favorites"] = .array(all)
    }

    /// The places that show in Favorites: not archived (an archived Space,
    /// Folder or List leaves it until restored, `location_archived`) and
    /// still there.
    public static func shown(_ data: JSON) -> [Favorite] {
        let spaces = data["spaces"]?.array ?? []
        func live(_ f: Favorite) -> Bool {
            for s in spaces {
                let sArch = s["archived"]?.bool ?? false
                switch f {
                case .space(let id):
                    if s["id"]?.uint == id { return !sArch }
                case .folder(let id):
                    if let fo = (s["folders"]?.array ?? []).first(where: { $0["id"]?.uint == id }) {
                        return !sArch && !(fo["archived"]?.bool ?? false)
                    }
                case .list(let id):
                    if let l = (s["lists"]?.array ?? []).first(where: { $0["id"]?.uint == id }) {
                        return !sArch && !(l["archived"]?.bool ?? false)
                    }
                    for fo in s["folders"]?.array ?? [] {
                        if let l = (fo["lists"]?.array ?? []).first(where: { $0["id"]?.uint == id }) {
                            return !sArch && !(fo["archived"]?.bool ?? false) && !(l["archived"]?.bool ?? false)
                        }
                    }
                }
            }
            return false
        }
        return places(data).filter(live)
    }

    /// The name of a favorite place ("" when it's gone).
    public static func name(_ data: JSON, _ f: Favorite) -> String {
        for s in data["spaces"]?.array ?? [] {
            switch f {
            case .space(let id):
                if s["id"]?.uint == id { return s["name"]?.string ?? "" }
            case .folder(let id):
                if let fo = (s["folders"]?.array ?? []).first(where: { $0["id"]?.uint == id }) { return fo["name"]?.string ?? "" }
            case .list(let id):
                let lists = (s["lists"]?.array ?? []) + (s["folders"]?.array ?? []).flatMap { $0["lists"]?.array ?? [] }
                if let l = lists.first(where: { $0["id"]?.uint == id }) { return l["name"]?.string ?? "" }
            }
        }
        return ""
    }

    // MARK: starred items (extra.starred)

    public static func taskKey(_ id: UInt64) -> String { "task:\(id)" }
    public static func docKey(_ id: UInt64) -> String { "doc:\(id)" }

    public static func starred(_ data: JSON) -> [String] {
        (data.at("extra.starred")?.array ?? []).compactMap(\.string)
    }

    public static func isStarred(_ data: JSON, _ key: String) -> Bool { starred(data).contains(key) }

    /// Starred: out when it's there, else at the end.
    public static func toggleStar(_ data: inout JSON, _ key: String) {
        var all = data.at("extra.starred")?.array ?? []
        if all.contains(.string(key)) {
            all.removeAll { $0 == .string(key) }
        } else {
            all.append(.string(key))
        }
        data.set("extra.starred", .array(all))
    }

    /// The ids of starred items of a kind ("task", "doc"), in order.
    public static func starredIds(_ data: JSON, kind: String) -> [UInt64] {
        starred(data).compactMap { s in
            guard s.hasPrefix(kind + ":") else { return nil }
            return UInt64(s.dropFirst(kind.count + 1))
        }
    }
}

/// A bookmark: a link with a name, over a conversation or on the Overview.
public struct BookmarkView: Identifiable, Hashable, Sendable {
    public let id: UInt64
    public let title: String
    public let url: String
    public let channel: UInt64?

    init(_ j: JSON) {
        id = j["id"]?.uint ?? 0
        title = j["title"]?.string ?? ""
        url = j["url"]?.string ?? ""
        channel = j["channel"]?.uint
    }
}

public enum Bookmarks {
    /// The bookmarks of a conversation (nil: the workspace's, on the
    /// Overview), in the order they were added (channel_bookmarks).
    public static func of(_ data: JSON, channel: UInt64?) -> [BookmarkView] {
        (data.at("extra.bookmarks")?.array ?? []).map(BookmarkView.init).filter { $0.channel == channel }
    }

    /// web_address in src/widgets/format.rs: a link typed without its
    /// scheme opens over https.
    public static func webAddress(_ s: String) -> String {
        let s = s.trimmed
        if s.contains("://") || s.hasPrefix("mailto:") || s.isEmpty { return s }
        return "https://" + s
    }

    /// bookmark_body's Add: the link is what a bookmark needs; without a
    /// name it shows the link. False for an empty link.
    @discardableResult
    public static func add(_ data: inout JSON, title: String, url: String, channel: UInt64?, id: UInt64) -> Bool {
        let link = url.trimmed
        guard !link.isEmpty else { return false }
        let name = title.trimmed.isEmpty ? link : title.trimmed
        var b: JSON = ["id": .id(id), "title": .string(name), "url": .string(webAddress(link))]
        if let channel { b["channel"] = .id(channel) }
        data.append(at: "extra.bookmarks", b)
        return true
    }

    @discardableResult
    public static func remove(_ data: inout JSON, id: UInt64) -> Bool {
        guard var all = data.at("extra.bookmarks")?.array, all.contains(where: { $0["id"]?.uint == id }) else { return false }
        all.removeAll { $0["id"]?.uint == id }
        data.set("extra.bookmarks", .array(all))
        return true
    }
}

/// One of my categories of channels in the sidebar.
public struct ChannelGroupView: Identifiable, Hashable, Sendable {
    public let id: UInt64
    public let name: String
    public let channels: [UInt64]
    public let folded: Bool

    init(_ j: JSON) {
        id = j["id"]?.uint ?? 0
        name = j["name"]?.string ?? ""
        channels = (j["channels"]?.array ?? []).compactMap(\.uint)
        folded = j["folded"]?.bool ?? false
    }
}

/// The team's order of channels and my categories of them
/// (src/model/channel_order.rs).
public enum ChannelOrder {
    /// The team's channels (not direct messages) in their shared order.
    public static func ids(_ data: JSON) -> [UInt64] {
        let chans = (data["channels"]?.array ?? []).filter { ($0["kind"]?.string ?? "Channel") == "Channel" }
        // a stable sort: equal places keep the order they came in
        return chans.enumerated().sorted { a, b in
            let pa = a.element["pos"]?.int ?? Int64.max, pb = b.element["pos"]?.int ?? Int64.max
            return pa != pb ? pa < pb : a.offset < b.offset
        }.compactMap { $0.element["id"]?.uint }
    }

    /// place_channel: channel `id` just before `target` (after it with
    /// `after`), the channels numbered from 0 in the new order; only those
    /// whose number changes are touched. Whether the order changed.
    @discardableResult
    public static func place(_ data: inout JSON, id: UInt64, target: UInt64, after: Bool) -> Bool {
        let before = ids(data)
        guard id != target, before.contains(target), let from = before.firstIndex(of: id) else { return false }
        var order = before
        order.remove(at: from)
        let at = (order.firstIndex(of: target) ?? 0) + (after ? 1 : 0)
        order.insert(id, at: at)
        guard order != before else { return false }
        var place: [UInt64: Int64] = [:]
        for (i, c) in order.enumerated() { place[c] = Int64(i) }
        guard case .array(var chans) = data["channels"] ?? .null else { return false }
        for i in chans.indices {
            guard let c = chans[i]["id"]?.uint, let p = place[c], chans[i]["pos"]?.int != p else { continue }
            chans[i]["pos"] = .int(p)
        }
        data["channels"] = .array(chans)
        return true
    }

    /// The channel's Move up / Move down (the owner's): before the one
    /// above it, after the one below it, among `shown` (the channels listed
    /// with it, in order).
    @discardableResult
    public static func move(_ data: inout JSON, id: UInt64, up: Bool, among shown: [UInt64]) -> Bool {
        guard let i = shown.firstIndex(of: id) else { return false }
        let j = up ? i - 1 : i + 1
        guard shown.indices.contains(j) else { return false }
        return place(&data, id: id, target: shown[j], after: !up)
    }

    /// A List's drag (onMove) among `shown`: the channel at `from` ends at
    /// `to` (SwiftUI's destination, counted before the move).
    @discardableResult
    public static func drag(_ data: inout JSON, shown: [UInt64], from: Int, to: Int) -> Bool {
        guard shown.indices.contains(from) else { return false }
        let id = shown[from]
        if to > from + 1, to - 1 < shown.count {
            return place(&data, id: id, target: shown[to - 1], after: true)
        } else if to < from, shown.indices.contains(to) {
            return place(&data, id: id, target: shown[to], after: false)
        }
        return false
    }

    // MARK: my categories (extra.channel_groups)

    public static func groups(_ data: JSON) -> [ChannelGroupView] {
        (data.at("extra.channel_groups")?.array ?? []).map(ChannelGroupView.init)
    }

    /// The category of mine a channel is in.
    public static func group(of channel: UInt64, in data: JSON) -> UInt64? {
        groups(data).first { $0.channels.contains(channel) }?.id
    }

    /// add_channel_group: a new category at the end, with `channel` in it
    /// (taken out of any other).
    public static func addGroup(_ data: inout JSON, name: String, channel: UInt64?, id: UInt64) {
        data.append(at: "extra.channel_groups", ["id": .id(id), "name": .string(name.trimmed), "channels": [], "folded": false])
        if let channel { setGroup(&data, channel: channel, group: id) }
    }

    /// set_channel_group: a channel into category `group` (none with nil),
    /// out of any other. Whether anything changed.
    @discardableResult
    public static func setGroup(_ data: inout JSON, channel: UInt64, group: UInt64?) -> Bool {
        var all = data.at("extra.channel_groups")?.array ?? []
        let exists = group.map { g in all.contains { $0["id"]?.uint == g } } ?? true
        if self.group(of: channel, in: data) == group && exists { return false }
        for i in all.indices {
            let chans = (all[i]["channels"]?.array ?? []).filter { $0.uint != channel }
            if chans.count != all[i]["channels"]?.array?.count { all[i]["channels"] = .array(chans) }
        }
        if let g = group, let i = all.firstIndex(where: { $0["id"]?.uint == g }) {
            all[i]["channels"] = .array((all[i]["channels"]?.array ?? []) + [.id(channel)])
        }
        data.set("extra.channel_groups", .array(all))
        return true
    }

    /// move_channel_group: one place up or down among mine. Whether it moved.
    @discardableResult
    public static func moveGroup(_ data: inout JSON, group: UInt64, up: Bool) -> Bool {
        guard var all = data.at("extra.channel_groups")?.array, let i = all.firstIndex(where: { $0["id"]?.uint == group }) else { return false }
        let j = up ? i - 1 : i + 1
        guard all.indices.contains(j) else { return false }
        all.swapAt(i, j)
        data.set("extra.channel_groups", .array(all))
        return true
    }

    /// remove_channel_group: its channels go back under Channels.
    public static func removeGroup(_ data: inout JSON, group: UInt64) {
        guard var all = data.at("extra.channel_groups")?.array else { return }
        all.removeAll { $0["id"]?.uint == group }
        data.set("extra.channel_groups", .array(all))
    }

    public static func renameGroup(_ data: inout JSON, group: UInt64, to name: String) {
        let name = name.trimmed
        guard !name.isEmpty else { return }
        data.updateItem(at: "extra.channel_groups", id: group) { $0["name"] = .string(name) }
    }

    /// Folded shut (its name tapped).
    public static func setFolded(_ data: inout JSON, group: UInt64, _ folded: Bool) {
        data.updateItem(at: "extra.channel_groups", id: group) { $0["folded"] = .bool(folded) }
    }

    /// The channels shown loose under Channels (in no category of mine),
    /// and each category with its channels, all in the team's order.
    /// `channels`: the ones listed (visible to me), any order.
    public static func sections(_ data: JSON, channels: [UInt64]) -> (loose: [UInt64], groups: [(ChannelGroupView, [UInt64])]) {
        let order = ids(data)
        let rank = Dictionary(order.enumerated().map { ($1, $0) }, uniquingKeysWith: { a, _ in a })
        let listed = channels.sorted { (rank[$0] ?? Int.max, $0) < (rank[$1] ?? Int.max, $1) }
        let gs = groups(data)
        var groupOf: [UInt64: UInt64] = [:]
        for g in gs { for c in g.channels where groupOf[c] == nil { groupOf[c] = g.id } }
        let loose = listed.filter { groupOf[$0] == nil }
        let grouped = gs.map { g in (g, listed.filter { groupOf[$0] == g.id }) }
        return (loose, grouped)
    }
}

/// The cards of a Space's Overview (OV_CARDS in src/app/more/overview.rs).
public enum OverviewCards {
    public static let all = ["Recent", "Docs", "Bookmarks", "Folders", "Lists"]

    public static func hidden(_ data: JSON) -> [String] {
        (data.at("extra.hidden_cards")?.array ?? []).compactMap(\.string)
    }

    public static func shows(_ data: JSON, _ card: String) -> Bool { !hidden(data).contains(card) }

    /// Customize's checkboxes: on takes it out of `hidden_cards`, off puts it at the end.
    public static func set(_ data: inout JSON, _ card: String, on: Bool) {
        var h = data.at("extra.hidden_cards")?.array ?? []
        h.removeAll { $0 == .string(card) }
        if !on { h.append(.string(card)) }
        data.set("extra.hidden_cards", .array(h))
    }
}

/// A Labs option (`Lab` in src/model.rs), saved as its key in `extra.labs`.
public enum Lab: String, CaseIterable, Sendable {
    /// Compact list rows.
    case compact
    /// Weeks start on Monday ("this week" in the Planner and filters).
    case weekMonday = "week_monday"
    /// Celebrate when a task is completed.
    case confetti

    /// The Mac's label in the Labs dialog.
    public var label: String {
        switch self {
        case .compact: return "Compact list rows"
        case .weekMonday: return "Start the week on Monday in the Planner"
        case .confetti: return "Celebrate when a task is completed"
        }
    }

    public static func isOn(_ data: JSON?, _ lab: Lab) -> Bool {
        (data?.at("extra.labs")?.array ?? []).contains(.string(lab.rawValue))
    }

    /// set_lab: on or off, keeping options this app doesn't know.
    public static func set(_ data: inout JSON, _ lab: Lab, on: Bool) {
        var all = data.at("extra.labs")?.array ?? []
        all.removeAll { $0 == .string(lab.rawValue) }
        if on { all.append(.string(lab.rawValue)) }
        data.set("extra.labs", .array(all))
    }

    /// Data::week_start: the first day of the week of `d` as the workspace
    /// counts weeks, Sunday, or Monday with the Labs option.
    public static func weekStart(of d: Date, mondayFirst: Bool, calendar: Calendar = .current) -> Date {
        let day = calendar.startOfDay(for: d)
        let weekday = calendar.component(.weekday, from: day) // 1 Sunday ... 7 Saturday
        let back = mondayFirst ? (weekday + 5) % 7 : weekday - 1
        return calendar.date(byAdding: .day, value: -back, to: day) ?? day
    }

    /// The tasks a change closed (a status of kind Done or Closed it wasn't
    /// in before): what the Confetti option celebrates (src/app.rs, on a
    /// task's status changing). Their names, in order.
    public static func completed(before: JSON, after: JSON) -> [String] {
        let was = WorkspaceView.withoutConversations(before), now = WorkspaceView.withoutConversations(after)
        var old: [UInt64: String] = [:]
        for t in was.tasks { old[t.id] = t.status }
        return now.tasks.compactMap { t in
            guard let s = old[t.id], s != t.status, now.status(of: t).isClosed else { return nil }
            return t.name
        }
    }
}

/// A task that was just completed with the Confetti option on (`id` tells
/// two of them apart, so the same task celebrated again shows again).
public struct Celebration: Equatable, Sendable {
    public let task: String
    public let id = UUID()
}

/// Recently opened items for the Overview's Recent card (note_recent and
/// recent_items in src/app/parity.rs): `extra.recent`, newest first,
/// "task:ID", "list:ID", "doc:ID", at most 20. Each device's own.
public enum Recent {
    public struct Item: Hashable, Sendable {
        /// "task", "list" or "doc"
        public let kind: String
        public let id: UInt64
        public let name: String
        /// The list a task is in, the space of a list; empty for a doc.
        public let place: String
    }

    /// Something was opened: first in the list, once.
    public static func note(_ data: inout JSON, _ key: String) {
        var all = (data.at("extra.recent")?.array ?? []).compactMap(\.string)
        guard all.first != key else { return }
        all.removeAll { $0 == key }
        all.insert(key, at: 0)
        data.set("extra.recent", .array(all.prefix(20).map(JSON.string)))
    }

    /// The recent items that still exist, and sit in `lists` when given (a
    /// doc: in the space of one of them).
    public static func items(_ data: JSON, lists: Set<UInt64>?) -> [Item] {
        items(data, view: WorkspaceView(data), lists: lists)
    }

    /// The same with the view of `data` already made (the screens').
    public static func items(_ data: JSON, view v: WorkspaceView, lists: Set<UInt64>?) -> [Item] {
        var out: [Item] = []
        for k in (data.at("extra.recent")?.array ?? []).compactMap(\.string) {
            let p = k.split(separator: ":")
            guard p.count == 2, let id = UInt64(p[1]) else { continue }
            switch p[0] {
            case "task":
                if let t = v.tasks.first(where: { $0.id == id }), !t.archived, lists.map({ $0.contains(t.listId) }) ?? true {
                    out.append(Item(kind: "task", id: id, name: t.name, place: v.list(t.listId)?.name ?? ""))
                }
            case "list":
                if let l = v.list(id), lists.map({ $0.contains(id) }) ?? true {
                    out.append(Item(kind: "list", id: id, name: l.name, place: v.space(ofList: id)?.name ?? ""))
                }
            case "doc":
                if let d = v.docs.first(where: { $0.id == id }), !d.archived {
                    let ok = lists.map { l in d.space.map { sp in v.spaces.first { $0.id == sp }?.allListIds.contains { l.contains($0) } ?? false } ?? false } ?? true
                    if ok { out.append(Item(kind: "doc", id: id, name: d.title, place: "")) }
                }
            default:
                break
            }
        }
        return out
    }
}
