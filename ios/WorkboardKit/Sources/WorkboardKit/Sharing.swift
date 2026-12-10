// Spaces shared with chosen people (Share & permissions in a space's menu)
// and what this iPhone does where someone may only view or comment, as the
// Mac app does (src/app/sharing.rs). Who may do what is the team server's
// (server/src/spaces.rs, wb_sync::space_level):
//
//   View     read only
//   Comment  also comment on tasks, and edit or delete their own comments
//   Edit     anything inside: lists, folders, tasks, docs
//   Full     also the space itself (name, colour, statuses, archive) and
//            who it's shared with
//
// A space for everyone gives everyone Full, as before sharing existed;
// owners and admins have Full in every shared space; a Personal space is
// only its owner's. What someone made (a task, a doc, and what is under it)
// they may still delete into their Trash. The server puts back what isn't
// allowed; this keeps people from making those edits (SpaceGuard.swift) and
// the screens from offering them. On a server without sign-in nothing is
// enforced and every space stays editable, which the sharing screen says.

import Foundation

/// How much someone may do in a space (wb_sync::Level).
public enum SpaceLevel: Int, Comparable, CaseIterable, Identifiable, Sendable {
    case view, comment, edit, full

    public var id: Self { self }

    /// As the sharing screen lists them (Level::ALL).
    public static let shown: [SpaceLevel] = [.full, .edit, .comment, .view]

    /// A level as the file keeps it. A word this version doesn't know (from
    /// a newer app) reads as View, so it never gives more than meant.
    public init(word: String) {
        switch word {
        case "full": self = .full
        case "edit": self = .edit
        case "comment": self = .comment
        default: self = .view
        }
    }

    public var word: String {
        switch self {
        case .full: return "full"
        case .edit: return "edit"
        case .comment: return "comment"
        case .view: return "view"
        }
    }

    /// As the sharing screen shows it (level_label in src/app/sharing.rs).
    public var label: String {
        switch self {
        case .full: return "Full"
        case .edit: return "Edit"
        case .comment: return "Comment"
        case .view: return "View"
        }
    }

    /// What it allows (level_help).
    public var help: String {
        switch self {
        case .full: return "Edit, and change the space and who it's shared with"
        case .edit: return "Change lists, tasks and docs"
        case .comment: return "Read, and comment on tasks"
        case .view: return "Read only"
        }
    }

    public static func < (a: SpaceLevel, b: SpaceLevel) -> Bool { a.rawValue < b.rawValue }
}

/// One person a space is shared with (SpaceGrant in src/model/types.rs).
public struct SpaceGrant: Hashable, Sendable {
    public var member: UInt64
    /// As written, so a level from a newer app survives a save here.
    public var word: String

    public init(member: UInt64, level: SpaceLevel) {
        self.member = member
        self.word = level.word
    }

    init(member: UInt64, word: String) {
        self.member = member
        self.word = word
    }

    public var level: SpaceLevel { SpaceLevel(word: word) }
}

/// Who a space is shared with (Space::sharing): everyone, or the people
/// listed (who are kept for next time while it is everyone's).
public struct SpaceSharing: Hashable, Sendable {
    public var everyone: Bool
    public var people: [SpaceGrant]

    public init(everyone: Bool = true, people: [SpaceGrant] = []) {
        self.everyone = everyone
        self.people = people
    }

    /// Nil when the space has none (never shared: everyone's).
    init?(_ j: JSON?) {
        guard let j, j.object != nil else { return nil }
        everyone = j["everyone"]?.bool ?? false
        people = (j["people"]?.array ?? []).compactMap { p in
            p["member"]?.uint.map { SpaceGrant(member: $0, word: p["level"]?.string ?? "") }
        }
    }

    /// As the Mac writes it (serde of SpaceSharing): both fields always.
    public var json: JSON {
        ["everyone": .bool(everyone), "people": .array(people.map { ["member": .id($0.member), "level": .string($0.word)] })]
    }

    public func level(of member: UInt64) -> SpaceLevel? { people.first { $0.member == member }?.level }

    // the sharing screen's changes (sharing_body in src/app/sharing.rs)

    /// Only the chosen people: whoever closes the space keeps it (owners
    /// and admins always do), so a plain member goes in with Full.
    public mutating func chooseChosen(me: UInt64, manages: Bool) {
        guard everyone else { return }
        everyone = false
        if !manages && !people.contains(where: { $0.member == me }) {
            people.append(SpaceGrant(member: me, level: .full))
        }
    }

    /// Someone added from the screen starts with Edit.
    public mutating func add(_ member: UInt64) {
        guard !people.contains(where: { $0.member == member }) else { return }
        people.append(SpaceGrant(member: member, level: .edit))
    }

    public mutating func remove(_ member: UInt64) { people.removeAll { $0.member == member } }

    public mutating func set(_ member: UInt64, to level: SpaceLevel) {
        if let i = people.firstIndex(where: { $0.member == member }) { people[i].word = level.word }
    }
}

/// Who is asking: what the levels are worked out for.
public struct SpaceRights: Equatable, Sendable {
    /// A team server that signs people in enforces sharing; without sign-in
    /// (or on its own) every space is everyone's to change.
    public var enforced: Bool
    public var me: UInt64
    /// An owner or admin (the server's role for this person).
    public var manages: Bool

    public init(enforced: Bool, me: UInt64, manages: Bool) {
        self.enforced = enforced
        self.me = me
        self.manages = manages
    }
}

public enum SpaceAccess {
    /// What is said when an edit is turned down here (refused_here).
    public static let viewOnly = "You can only view this space."
    public static let commentOnly = "You can only view and comment in this space."
    public static let fullOnly = "Only people with Full access can change the space itself."
    /// What is said when a plain member's move of the team's things into
    /// their Personal space is turned down (the Mac's refused_move; the
    /// server's keep_visible would put it back).
    public static let personalOnly = "Only owners and admins can move the team's work into a Personal space."
    /// What the team server says when it put changes back (PUT_BACK in
    /// server/src/lib.rs).
    public static let putBack = "Some changes were put back because that space is shared with you at a level that doesn't allow them."

    /// A space shared with chosen people only: it has `sharing` and that
    /// doesn't say `"everyone": true` (wb_sync::chosen_only).
    public static func chosenOnly(_ space: JSON) -> Bool {
        guard let s = space["sharing"], s.object != nil else { return false }
        return s["everyone"]?.bool != true
    }

    /// What `member` may do in a space; nil when it is closed to them
    /// (wb_sync::space_level). Someone's Personal space is only theirs; a
    /// space for everyone gives everyone Full; a space shared with chosen
    /// people gives each their level, and owners and admins Full.
    public static func level(space: JSON, member: UInt64, manages: Bool) -> SpaceLevel? {
        if let owner = space["private_owner"]?.uint {
            return owner == member ? .full : nil
        }
        if manages || !chosenOnly(space) { return .full }
        let grant = (space.at("sharing.people")?.array ?? []).first { $0["member"]?.uint == member }
        return grant.map { SpaceLevel(word: $0["level"]?.string ?? "") }
    }

    /// Why someone may not do something at `level` (refused_here's words):
    /// Edit misses only the space itself.
    public static func reason(_ level: SpaceLevel?) -> String {
        switch level {
        case .comment: return commentOnly
        case .edit, .full: return fullOnly
        default: return viewOnly
        }
    }

    /// Task::made_by: a line of its history says `member` made it (or
    /// duplicated it from another).
    public static func made(_ task: JSON, by member: UInt64) -> Bool {
        (task["activity"]?.array ?? []).contains { a in
            a["author"]?.uint == member && a["comment"]?.bool != true
                && (a["text"]?.string).map { $0 == "created this task" || $0.hasPrefix("duplicated this task from ") } == true
        }
    }
}

/// Each space's sharing, kept with the workspace's view: archived spaces
/// and lists too, as the Mac's space_of_list finds them.
public struct SpaceRules: Sendable {
    struct Rule: Sendable {
        let space: JSON
    }

    let spaces: [UInt64: Rule]
    /// list id -> its space
    let listSpace: [UInt64: UInt64]

    init(_ spaces: [JSON]) {
        var rules: [UInt64: Rule] = [:]
        var lists: [UInt64: UInt64] = [:]
        for s in spaces {
            guard let id = s["id"]?.uint else { continue }
            // only what the level reads: a small copy, not the whole space
            if rules[id] == nil { rules[id] = Rule(space: ["private_owner": s["private_owner"] ?? .null, "sharing": s["sharing"] ?? .null]) }
            let all = (s["lists"]?.array ?? []) + (s["folders"]?.array ?? []).flatMap { $0["lists"]?.array ?? [] }
            for l in all { if let lid = l["id"]?.uint, lists[lid] == nil { lists[lid] = id } }
        }
        self.spaces = rules
        listSpace = lists
    }
}

extension WorkspaceView {
    /// What I may do in a space (Full unless a team server enforces sharing,
    /// or for a space it doesn't know).
    public func level(ofSpace id: UInt64, _ r: SpaceRights) -> SpaceLevel {
        guard r.enforced, let rule = rules.spaces[id] else { return .full }
        return SpaceAccess.level(space: rule.space, member: r.me, manages: r.manages) ?? .view
    }

    public func level(ofList id: UInt64, _ r: SpaceRights) -> SpaceLevel {
        guard r.enforced, let s = rules.listSpace[id] else { return .full }
        return level(ofSpace: s, r)
    }

    /// For a doc: the space of the page it sits under (doc_level).
    public func level(ofDoc id: UInt64, _ r: SpaceRights) -> SpaceLevel {
        guard r.enforced else { return .full }
        return docRoot(id).flatMap(\.space).map { level(ofSpace: $0, r) } ?? .full
    }

    /// The spaces something on list `list` (0: none) may move to: where I
    /// may make things, and my Personal space only for what is in it
    /// already, or for owners and admins (SpaceGuard's keep_visible check,
    /// the Mac's refused_move).
    public func moveSpaces(fromList list: UInt64, _ r: SpaceRights) -> [SpaceView] {
        moveSpaces(keepOut: keepsOutTeams(from: rules.listSpace[list], r), r)
    }

    /// The spaces doc `id` (its whole doc) may move to: as `moveSpaces`,
    /// and into my Personal space a doc I made goes too.
    public func moveSpaces(forDoc id: UInt64, _ r: SpaceRights) -> [SpaceView] {
        let root = docRoot(id)
        return moveSpaces(keepOut: root?.owner != r.me && keepsOutTeams(from: root?.space, r), r)
    }

    func moveSpaces(keepOut: Bool, _ r: SpaceRights) -> [SpaceView] {
        visibleSpaces(me: r.me).filter { level(ofSpace: $0.id, r) >= .edit && !(keepOut && $0.privateOwner != nil) }
    }

    /// Whether the team's things in space `from` stay out of my Personal
    /// space: I'm a plain member where a team server enforces sharing, and
    /// `from` isn't a Personal space.
    func keepsOutTeams(from space: UInt64?, _ r: SpaceRights) -> Bool {
        r.enforced && !r.manages && space.flatMap { rules.spaces[$0]?.space["private_owner"]?.uint } == nil
    }

    /// The page a doc sits under, or the doc itself (doc_root).
    func docRoot(_ id: UInt64) -> DocView? {
        var cur = docs.first { $0.id == id }
        for _ in 0..<32 {
            guard let d = cur, let p = d.parent, let up = docs.first(where: { $0.id == p }) else { break }
            cur = up
        }
        return cur
    }

    /// Whether `me` made task `id` or a task it sits under: then they may
    /// delete it wherever they can see it (made_by_me).
    public func madeByMe(task id: UInt64, me: UInt64) -> Bool {
        var cur = allTasks.first { $0.id == id }
        for _ in 0..<32 {
            guard let t = cur else { return false }
            if t.activity.contains(where: { $0.author == me && !$0.comment && ($0.text == "created this task" || $0.text.hasPrefix("duplicated this task from ")) }) {
                return true
            }
            cur = t.parent.flatMap { p in allTasks.first { $0.id == p } }
        }
        return false
    }

    /// Whether I may delete doc page `id`: I may edit there, or I own it or
    /// a page it sits under (may_delete_doc).
    public func mayDelete(doc id: UInt64, _ r: SpaceRights) -> Bool {
        if level(ofDoc: id, r) >= .edit { return true }
        var cur = docs.first { $0.id == id }
        for _ in 0..<32 {
            guard let d = cur else { return false }
            if d.owner == r.me { return true }
            cur = d.parent.flatMap { p in docs.first { $0.id == p } }
        }
        return false
    }
}

extension Edits {
    /// Share & permissions saved (sharing_body's Save): a space that was
    /// never shared stays without `sharing` while it is everyone's.
    @discardableResult
    public static func setSharing(_ data: inout JSON, space: UInt64, to sharing: SpaceSharing) -> Bool {
        data.updateItem(at: "spaces", id: space) { s in
            if s["sharing"]?.object == nil && sharing.everyone { return }
            s["sharing"] = sharing.json
        }
    }
}

extension SyncClient {
    /// A team server that signs people in (it says who this is) enforces
    /// sharing; on a server without sign-in every space is everyone's.
    public var sharingEnforced: Bool { settings.meFromServer }

    public var rights: SpaceRights {
        SpaceRights(enforced: sharingEnforced, me: me ?? 0, manages: myRole?.manages ?? false)
    }

    public func level(ofSpace id: UInt64) -> SpaceLevel { view.level(ofSpace: id, rights) }
    public func level(ofList id: UInt64) -> SpaceLevel { view.level(ofList: id, rights) }
    public func level(ofDoc id: UInt64) -> SpaceLevel { view.level(ofDoc: id, rights) }

    /// Make and change what is in the list (its tasks).
    public func canEdit(list id: UInt64) -> Bool { canEdit && level(ofList: id) >= .edit }
    public func canEdit(task t: TaskView) -> Bool { canEdit(list: t.listId) }
    /// Comment on the task (Comment and up).
    public func canComment(task t: TaskView) -> Bool { canEdit && level(ofList: t.listId) >= .comment }
    public func canEdit(doc id: UInt64) -> Bool { canEdit && level(ofDoc: id) >= .edit }
    /// Make lists, folders and docs in the space.
    public func canEdit(space id: UInt64) -> Bool { canEdit && level(ofSpace: id) >= .edit }
    /// Change the space itself and who it's shared with.
    public func canChange(space id: UInt64) -> Bool { canEdit && level(ofSpace: id) >= .full }

    /// Delete it into Trash: where I may edit, or one I made (with what is under it).
    public func canDelete(task t: TaskView) -> Bool {
        canEdit && (level(ofList: t.listId) >= .edit || view.madeByMe(task: t.id, me: me ?? 0))
    }

    public func canDelete(doc id: UInt64) -> Bool { canEdit && view.mayDelete(doc: id, rights) }

    /// The spaces I see where I may make things (lists, tasks, docs).
    public var editableSpaces: [SpaceView] {
        view.visibleSpaces(me: me ?? 0).filter { level(ofSpace: $0.id) >= .edit }
    }

    /// Where something on list `list` may move to (Move to...).
    public func moveSpaces(fromList list: UInt64) -> [SpaceView] { view.moveSpaces(fromList: list, rights) }
    /// Where doc `id` may move to (Move to Space).
    public func moveSpaces(forDoc id: UInt64) -> [SpaceView] { view.moveSpaces(forDoc: id, rights) }

    /// Save Share & permissions for a space.
    @discardableResult
    public func setSharing(space: UInt64, to sharing: SpaceSharing) -> Bool {
        edit { d, _ in Edits.setSharing(&d, space: space, to: sharing) }
    }
}
