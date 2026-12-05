// Seeing each other on a page (`here`, see WorkboardKit Here.swift), as the
// real server does (server/src/ws.rs Conn::here_came): an app's word goes to
// the other connections, with its member; a connection that goes says its
// page was left. Nothing is kept, but for tests:
//
//   POST /admin/here?member=M&kind=doc&id=401[&x=120&y=80][&say=Hi]
//        someone else on a page, as if their app said so; said again every
//        HereAPI.again seconds (as an app does) until
//   POST /admin/here?member=M&leave=1
//        they leave it. id=last: the newest whiteboard or dashboard.
//   POST /admin/here-seen
//        the last `here` an app sent: {"member", "device", "message"}

import Foundation
import WorkboardKit

/// Someone /admin/here put on a page.
struct HereGhost {
    var page: HerePage
    var at: HerePoint?
    var say: String?
}

extension FakeServer {
    /// An app says where its person is: to the other connections (not to
    /// that person's own), as left when `page` is nil.
    func here(_ page: HerePage?, at: HerePoint?, say: String?, from p: Peer) {
        if let d = p.device { heresSeen[d] = (Date(), p.member, .here(page: page, at: at, say: say)) }
        guard let member = p.member else { return }
        if page == nil && p.herePage == nil { return }
        p.herePage = page
        let say = say.map(HereAPI.cut).flatMap { $0.isEmpty ? nil : $0 }
        for q in peers.values where q.welcomed && q !== p && q.member != member {
            send(.here(member: member, page: page, at: at, say: say), to: q)
        }
    }

    /// A connection goes: the others hear that its person left their page.
    func hereGone(_ p: Peer) {
        guard p.herePage != nil, let member = p.member else { return }
        p.herePage = nil
        for q in peers.values where q.welcomed && q !== p && q.member != member {
            send(.here(member: member, page: nil), to: q)
        }
    }

    /// /admin/here: `member` on a page (or leaving it).
    func adminHere(_ q: (String) -> String?) -> JSON {
        let member = q("member").flatMap { UInt64($0) } ?? 2
        guard q("leave") == nil, let kind = q("kind") else {
            if ghosts.removeValue(forKey: member) != nil { broadcast(.here(member: member, page: nil)) }
            log("admin: \(member) left their page")
            return ["ok": true]
        }
        var id = q("id").flatMap { UInt64($0) } ?? 0
        if q("id") == "last" {
            let key = kind == HerePage.whiteboardKind ? "whiteboards" : "dashboards"
            id = snapshot?["extra"]?[key]?.array?.last?["id"]?.uint ?? 0
        }
        let at: HerePoint? = {
            guard let x = q("x").flatMap(Double.init), let y = q("y").flatMap(Double.init) else { return nil }
            return HerePoint(x, y)
        }()
        let say = q("say").map(HereAPI.cut).flatMap { $0.isEmpty ? nil : $0 }
        let g = HereGhost(page: HerePage(kind: kind, id: id), at: at, say: say)
        ghosts[member] = g
        broadcast(.here(member: member, page: g.page, at: g.at, say: g.say))
        log("admin: \(member) on \(kind) \(id)")
        if !ghostsTicking {
            ghostsTicking = true
            queue.asyncAfter(deadline: .now() + HereAPI.again) { [weak self] in self?.ghostTick() }
        }
        return ["ok": true, "id": .id(id)]
    }

    /// Those /admin/here put on pages say so again, as their apps would.
    func ghostTick() {
        guard !ghosts.isEmpty else {
            ghostsTicking = false
            return
        }
        for (m, g) in ghosts { broadcast(.here(member: m, page: g.page, at: g.at, say: g.say)) }
        queue.asyncAfter(deadline: .now() + HereAPI.again) { [weak self] in self?.ghostTick() }
    }

    /// /admin/here-seen: the last `here` an app sent.
    func adminHereSeen() -> JSON {
        guard let last = heresSeen.values.max(by: { $0.at < $1.at }) else { return ["ok": false] }
        var o: [String: JSON] = ["ok": true, "message": last.message.json]
        if let m = last.member { o["member"] = .id(m) }
        return .object(o)
    }

    /// Tests: the last `here` the app on `device` sent.
    public func lastHere(from device: String) -> ClientMessage? { queue.sync { heresSeen[device]?.message } }
}
