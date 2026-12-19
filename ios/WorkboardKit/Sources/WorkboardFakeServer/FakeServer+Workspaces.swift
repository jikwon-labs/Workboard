// Setting up workspaces on the fake server, as the real one does
// (server/src/auth.rs `claim`, server/src/registry.rs):
//
//   - an empty server (no snapshot, sign-in required) is set up by the
//     first hello with `claim`: that member of the workspace the app brings
//     becomes the owner, with an account when an email and new password
//     come with it; the app then pushes its copy;
//   - POST /workspaces (Authorization: Bearer <device>:<token> of an owner
//     or admin of the first workspace who has an account) makes another
//     empty workspace, reached below ws://HOST:PORT/w/<id>; the person who
//     made it claims it with their email and no password (its seed);
//   - each made workspace is a FakeServer of its own on this one's queue,
//     and connections to /w/<id>... are handed to it.

import Foundation
import WorkboardKit

extension FakeServer {
    /// What a hello without a way in hears from a server that has a
    /// workspace (auth.rs HAS_WORKSPACE).
    static let hasWorkspace = "This server already has a workspace. Sign in with your email and password, or ask its owner or an admin for an invite code."

    /// The ids of the workspaces made with POST /workspaces (tests).
    public var madeWorkspaces: [String] { queue.sync { children.keys.sorted() } }

    /// A workspace made with POST /workspaces, to look into (tests). Its
    /// own methods may be called from outside, as this one's.
    public func made(_ id: String) -> FakeServer? { queue.sync { children[id] } }

    /// Auth::claim: whether the hello's claim on `member` sets this
    /// workspace up (the caller signs the device in), else it was refused.
    func claim(_ h: Hello, member: UInt64, from p: Peer) -> Bool {
        guard snapshot == nil else {
            refuse(p, Self.hasWorkspace)
            return false
        }
        // a claim that never brought its workspace: the same device may
        // make it again, nobody else (the real server waits a while)
        if !tokens.isEmpty {
            guard Set(tokens.values.map(\.device)) == [h.device] else {
                refuse(p, "Someone else is setting up this server right now. Ask them for an invite code.")
                return false
            }
            tokens = [:]
            accounts = [:]
            invites = [:]
        }
        let email = (h.email ?? "").trimmed.lowercased()
        if let s = seed {
            // made with POST /workspaces: for the person who made it
            guard email == s.email else {
                refuse(p, "This workspace is being set up by someone else.")
                return false
            }
            seed = nil
            if h.newPassword == nil { accounts[member] = s }
        }
        if let pw = h.newPassword {
            // State::account_problem, password_problem
            guard email.contains("@"), email.split(separator: "@").last?.contains(".") == true else {
                refuse(p, "Type a valid email address.")
                return false
            }
            guard pw.count >= minPasswordLength else {
                refuse(p, "Choose a password of at least 8 characters.")
                return false
            }
            accounts[member] = Account(email: email, password: pw)
        }
        roles = [member: .owner]
        log("claimed by \(h.device.prefix(8)) as member \(member)" + (accounts[member].map { " (\($0.email))" } ?? ""))
        return true
    }

    /// POST /workspaces (registry.rs create_route): a new, empty workspace
    /// for an owner or admin of this, the server's first workspace, who has
    /// an account; it answers {"id"}.
    func makeWorkspace(_ p: Peer, headers: [String: String]) {
        let auth = headers["authorization"] ?? ""
        let rest = auth.hasPrefix("Bearer ") ? String(auth.dropFirst(7)) : ""
        let parts = rest.split(separator: ":", maxSplits: 1).map(String.init)
        guard parts.count == 2, let t = tokens[parts[1]], t.device == parts[0] else {
            let elsewhere = parts.count == 2 && children.values.contains { $0.tokens[parts[1]]?.device == parts[0] }
            return elsewhere
                ? respond(p, 403, ["error": "Only the owner or an admin of this server's first workspace can make a new workspace on it."])
                : respond(p, 401, ["error": "Sign in to a workspace on this server first."])
        }
        guard roleOf(t.member).manages else {
            return respond(p, 403, ["error": "Only the owner or an admin of this server's first workspace can make a new workspace on it."])
        }
        guard let account = accounts[t.member] else {
            return respond(p, 403, ["error": "Choose a password for your account first (Work together)."])
        }
        var id: String
        repeat {
            id = (0..<8).map { _ in String(format: "%02x", UInt8.random(in: 0...255)) }.joined()
        } while children[id] != nil
        children[id] = FakeServer(madeOn: self, id: id, seed: account)
        log("made workspace \(id) for member \(t.member)")
        respond(p, 200, ["id": .string(id)])
    }

    /// Hand a connection to a workspace made here: from now on it reads,
    /// answers and keeps track of it.
    func adopt(_ p: Peer, into child: FakeServer) {
        let key = ObjectIdentifier(p.conn)
        peers[key] = nil
        child.peers[key] = p
        p.conn.stateUpdateHandler = { [weak child] st in
            switch st {
            case .failed, .cancelled:
                if let p = child?.peers[key] { child?.hereGone(p) }
                child?.peers[key] = nil
            default: break
            }
        }
        // this server's read stops with the peer gone from it
        child.read(p)
    }
}
