// Edits the team server would put back, found before they are made. The
// server fixes up every copy it gets before merging it (`guard` in
// server/src/spaces.rs): in a space shared with someone at a level that
// doesn't allow a change, the team's version stays and their app takes it
// back with the next update, so the change would quietly disappear. This
// works out the same thing for one edit on this iPhone, comparing the copy
// before and after it, and the edit is turned down with a word instead
// (the Mac's refused_here does that for its actions).
//
//   Edit     the space's own fields (name, colour, statuses, sharing,
//            archived) and deleting it stay the team's
//   Comment  the space and everything in it stays, but for their own
//            comments on tasks (new, changed or deleted; a task's
//            `updated` that a comment moves is put back without a word)
//   View     the space and everything in it stays
//
// Their own doc views (`views` entries with their `member`) are theirs at
// View and Comment too, and at Comment their own comments on a doc's text
// and replies under them. A task or doc they made, with the subtasks or sub
// pages under it, they may delete, and bring back from their Trash.
// Every space this person has Full in, and every edit elsewhere, passes,
// but for one thing (`keep_visible`): a plain member doesn't move the
// team's folders, Lists, tasks, forms, dashboards or docs into their
// Personal space, where owners and admins would no longer see them; their
// own docs and dashboards (with the pages under them) may go.

import Foundation

public struct SpaceGuard: Sendable {
    public var me: UInt64
    /// An owner or admin (the server's role for this person).
    public var manages: Bool
    /// Ids coming back from this iPhone's Trash: the ones this person made
    /// may come back where they only view or comment (the server remembers
    /// what they deleted).
    public var restoring: Set<UInt64>

    public init(me: UInt64, manages: Bool, restoring: Set<UInt64> = []) {
        self.me = me
        self.manages = manages
        self.restoring = restoring
    }

    /// Why `new`, this person's copy after an edit of `old`, changes
    /// something the team server would put back (refused_here's words), or
    /// nil when it doesn't.
    public func refusal(old: JSON, new: JSON) -> String? {
        if !manages && hidesTeams(old: old, new: new) { return SpaceAccess.personalOnly }
        var limited: [(space: JSON, id: UInt64, level: SpaceLevel?)] = []
        for s in old["spaces"]?.array ?? [] {
            guard let id = Self.written(s) else { continue }
            let l = SpaceAccess.level(space: s, member: me, manages: manages)
            if l != .full { limited.append((s, id, l)) }
        }
        guard !limited.isEmpty else { return nil }
        var theirSpaces: [UInt64: JSON] = [:]
        for s in new["spaces"]?.array ?? [] {
            if let id = Self.written(s), theirSpaces[id] == nil { theirSpaces[id] = s }
        }
        for (s, sid, level) in limited {
            let ns = theirSpaces[sid]
            if let level, level >= .edit {
                // everything inside, but not the space's own settings or sharing, and not deleting it
                guard let ns else { return SpaceAccess.fullOnly }
                if ns != s && Sync.ownHash(s.object ?? [:]) != Sync.ownHash(ns.object ?? [:]) { return SpaceAccess.fullOnly }
                continue
            }
            // View, Comment or closed: the space and everything in it stay the team's
            let why = SpaceAccess.reason(level)
            guard let ns else { return why }
            let tree = Self.tree(s)
            if ns != s && tree != Self.tree(ns) { return why }
            let lists = Set(tree.keys).subtracting([sid])
            let comments = level == .comment
            let reads = level != nil
            let me = self.me
            let inLists = { (x: JSON) in x["list_id"]?.uint.map(lists.contains) ?? false }
            let inSpace = { (x: JSON) in x["space"]?.uint == sid }
            let teamDocs = Self.docs(in: sid, old.at("docs")?.array ?? [], seed: [])
            let theirDocs = Self.docs(in: sid, new.at("docs")?.array ?? [], seed: teamDocs)
            let own = { (data: JSON) in reads ? Self.ownItems(data, me: me, inLists: inLists, docs: teamDocs) : [] }
            var mine: Set<UInt64>?
            var mineNow: Set<UInt64>?
            let mayGo = { (id: UInt64) -> Bool in
                if mine == nil { mine = own(old) }
                return mine!.contains(id)
            }
            let mayReturn = { (id: UInt64) -> Bool in
                guard self.restoring.contains(id) else { return false }
                if mineNow == nil { mineNow = reads ? Self.ownItems(new, me: me, inLists: inLists, docs: theirDocs) : [] }
                return mineNow!.contains(id)
            }
            let ownComment = { (a: JSON) in comments && a["comment"]?.bool == true && a["author"]?.uint == me }
            let ownView = { (v: JSON) in reads && v["member"]?.uint == me }
            // a comment on a doc's text, or a reply under one
            // (DocComments.swift): theirs to add and delete at Comment
            let ownDocItem = { (v: JSON) in
                ownView(v) || (comments && v["author"]?.uint == me && v["text"]?.string != nil && v["ts"] != nil && v["comment"] == nil)
            }
            // a task's `updated` moves with a comment: put back without a word
            if itemsRefused("tasks", old, new, inTeam: inLists, inTheirs: inLists, own: ownComment, ignore: ["updated"], mayGo: mayGo, mayReturn: mayReturn)
                || itemsRefused("docs", old, new, inTeam: { Self.written($0).map(teamDocs.contains) ?? false },
                                inTheirs: { Self.written($0).map(theirDocs.contains) ?? false }, own: ownDocItem, ignore: [], mayGo: mayGo, mayReturn: mayReturn)
                || itemsRefused("extra.dashboards", old, new, inTeam: inSpace, inTheirs: inSpace, own: nil, ignore: [], mayGo: { _ in false }, mayReturn: { _ in false })
                || itemsRefused("extra.forms", old, new, inTeam: inLists, inTheirs: inLists, own: nil, ignore: [], mayGo: { _ in false }, mayReturn: { _ in false }) {
                return why
            }
        }
        return nil
    }

    /// Whether `new` puts something the team has (in `old`, not yet in a
    /// Personal space there) into a Personal space, out of admins' sight
    /// (keep_visible), other than this person's own docs and dashboards and
    /// the pages under them. What the edit makes is new, not the team's.
    func hidesTeams(old: JSON, new: JSON) -> Bool {
        let after = Self.inPersonal(new)
        if after.isEmpty { return false }
        var newly = after.subtracting(Self.inPersonal(old))
        if newly.isEmpty { return false }
        var had = Set<UInt64>()
        for s in old["spaces"]?.array ?? [] { had.formUnion(Self.spaceIds(s)) }
        for path in ["tasks", "docs", "extra.forms", "extra.dashboards"] {
            had.formUnion((old.at(path)?.array ?? []).compactMap(Self.written))
        }
        newly.formIntersection(had)
        if newly.isEmpty { return false }
        let docs = old.at("docs")?.array ?? []
        var mine = Set((docs + (old.at("extra.dashboards")?.array ?? [])).filter { $0["owner"]?.uint == me }.compactMap(Self.written))
        while true {
            let more = docs.compactMap { d -> UInt64? in
                guard let p = d["parent"]?.uint, mine.contains(p), let id = Self.written(d), !mine.contains(id) else { return nil }
                return id
            }
            if more.isEmpty { break }
            mine.formUnion(more)
        }
        return !newly.isSubset(of: mine)
    }

    /// What sits in a Personal space in `data`: the spaces, their folders
    /// and Lists, the tasks and forms on those Lists, and the dashboards
    /// and docs (with their sub pages) in them (wb_sync::hidden_from for an
    /// admin).
    static func inPersonal(_ data: JSON) -> Set<UInt64> {
        let personal = (data["spaces"]?.array ?? []).filter { $0["private_owner"]?.uint != nil }
        if personal.isEmpty { return [] }
        let spaces = Set(personal.compactMap(written))
        let lists = personal.reduce(into: Set<UInt64>()) { $0.formUnion(spaceIds($1)) }
        var out = lists
        for path in ["tasks", "extra.forms"] {
            for x in data.at(path)?.array ?? [] where x["list_id"]?.uint.map(lists.contains) == true {
                if let id = written(x) { out.insert(id) }
            }
        }
        for x in data.at("extra.dashboards")?.array ?? [] where x["space"]?.uint.map(spaces.contains) == true {
            if let id = written(x) { out.insert(id) }
        }
        let docs = data.at("docs")?.array ?? []
        for s in spaces { out.formUnion(Self.docs(in: s, docs, seed: [])) }
        return out
    }

    /// A space's id with its folders' and Lists' (ids_within).
    static func spaceIds(_ s: JSON) -> [UInt64] {
        let folders = s["folders"]?.array ?? []
        let lists = (s["lists"]?.array ?? []) + folders.flatMap { $0["lists"]?.array ?? [] }
        return ([s] + folders + lists).compactMap(written)
    }

    /// One kind of top-level item (tasks, docs...) in a space they may not
    /// change (guard_items): `inTeam` says which of the copy before sit in
    /// it, `inTheirs` which of the copy after claim to.
    func itemsRefused(_ path: String, _ old: JSON, _ new: JSON, inTeam: (JSON) -> Bool, inTheirs: (JSON) -> Bool,
                      own: ((JSON) -> Bool)?, ignore: Set<String>, mayGo: (UInt64) -> Bool, mayReturn: (UInt64) -> Bool) -> Bool {
        let all = old.at(path)?.array ?? []
        let theirs = new.at(path)?.array ?? []
        // (most edits leave the whole list as it was: no need to look)
        if all == theirs { return false }
        var team: [UInt64: JSON] = [:]
        var anywhere = Set<UInt64>()
        for x in all {
            guard let id = Self.written(x) else { continue }
            anywhere.insert(id)
            if team[id] == nil && inTeam(x) { team[id] = x }
        }
        var seen = Set<UInt64>()
        for item in theirs {
            guard let id = Self.written(item) else { continue }
            seen.insert(id)
            if let t = team[id] {
                if t != item && keepRefused(t, item, own: own, ignore: ignore) { return true }
            } else if inTheirs(item) {
                // moved in from where the team has it, or new here (back
                // from Trash: something of theirs they deleted)
                if anywhere.contains(id) || !mayReturn(id) { return true }
            }
        }
        // the team's items missing from their copy: only what is theirs to delete may go
        for id in team.keys where !seen.contains(id) && !mayGo(id) { return true }
        return false
    }

    /// Their copy of an item they may not change against the team's
    /// (keep_item): a change to its own fields (but `ignore`), or to an
    /// item inside it that `own` doesn't say is theirs.
    func keepRefused(_ teamItem: JSON, _ theirs: JSON, own: ((JSON) -> Bool)?, ignore: Set<String>) -> Bool {
        var team = teamItem
        // activity lines get their ids before a copy goes out: the team's
        // as this copy has them, so the ids alone aren't a change
        Sync.fillActivityIds(task: &team)
        guard let to = team.object, let ho = theirs.object else { return team != theirs }
        let bare = { (o: [String: JSON]) in ignore.isEmpty ? o : o.filter { !ignore.contains($0.key) } }
        if Sync.ownHash(bare(to)) != Sync.ownHash(bare(ho)) { return true }
        let parent = Self.written(team)
        let mine = { (x: JSON) in own?(x) ?? false }
        for (k, v) in ho {
            guard Self.isItems(v) else { continue }
            let teamArr = to[k]?.array ?? []
            for child in v.array ?? [] {
                let cid = Self.written(child)
                let tc = teamArr.first { Self.written($0) == cid }
                // theirs to change: their version goes in
                if mine(child) && (tc.map(mine) ?? true) { continue }
                guard let tc else { return true }
                if Self.tree(tc, in: parent) != Self.tree(child, in: parent) { return true }
            }
        }
        // inner items they deleted: only their own may go
        for (k, v) in to {
            for child in v.array ?? [] {
                guard let cid = Self.written(child) else { continue }
                let kept = (ho[k]?.array ?? []).contains { Self.written($0) == cid }
                if !kept && !mine(child) { return true }
            }
        }
        return false
    }

    /// The number in an item's "id" field, 0 included (written_id: the
    /// server's guards go by this one).
    static func written(_ v: JSON) -> UInt64? { v["id"]?.uint }

    /// A non-empty list whose entries all have ids (is_items).
    static func isItems(_ v: JSON) -> Bool {
        guard let a = v.array, !a.isEmpty else { return false }
        return a.allSatisfy { written($0) != nil }
    }

    /// Fingerprints of an item and of every item inside it, where it sits.
    static func tree(_ item: JSON, in parent: UInt64? = nil) -> [UInt64: UInt64] {
        var out: [UInt64: UInt64] = [:]
        Sync.walk(.array([item]), parent: parent, placed: true, &out)
        return out
    }

    /// Docs in space `sid`, with their sub pages, among `docs`; `seed` are
    /// pages already known to be in it (docs_in).
    static func docs(in sid: UInt64, _ docs: [JSON], seed: Set<UInt64>) -> Set<UInt64> {
        var out = seed
        for d in docs where d["space"]?.uint == sid { if let id = written(d) { out.insert(id) } }
        while true {
            let more = docs.compactMap { d -> UInt64? in
                guard let p = d["parent"]?.uint, out.contains(p), let id = written(d), !out.contains(id) else { return nil }
                return id
            }
            if more.isEmpty { return out }
            out.formUnion(more)
        }
    }

    /// The tasks (in the space's lists) and docs (among `docs`) that `me`
    /// may delete where they only view or comment: what they made, with the
    /// subtasks and sub pages under it (own_items).
    static func ownItems(_ data: JSON, me: UInt64, inLists: (JSON) -> Bool, docs: Set<UInt64>) -> Set<UInt64> {
        let tasks = (data["tasks"]?.array ?? []).filter(inLists)
        let pages = (data["docs"]?.array ?? []).filter { written($0).map(docs.contains) ?? false }
        var out = Set(tasks.filter { SpaceAccess.made($0, by: me) }.compactMap(written))
        out.formUnion(pages.filter { $0["owner"]?.uint == me }.compactMap(written))
        let both = tasks + pages
        while true {
            let more = both.compactMap { x -> UInt64? in
                guard let p = x["parent"]?.uint, out.contains(p), let id = written(x), !out.contains(id) else { return nil }
                return id
            }
            if more.isEmpty { return out }
            out.formUnion(more)
        }
    }
}

extension SyncClient {
    /// The edit going from `old` to `new` would be put back by the team
    /// server: why (only where it enforces sharing).
    func refusal(_ old: JSON, _ new: JSON, me: UInt64, restoring: Set<UInt64>) -> String? {
        guard sharingEnforced else { return nil }
        return SpaceGuard(me: me, manages: myRole?.manages ?? false, restoring: restoring).refusal(old: old, new: new)
    }
}
