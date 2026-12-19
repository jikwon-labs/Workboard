// Runs the test-only fake server:
//   swift run wb-fake-server [--port 8787] [--host 127.0.0.1] [--seed FILE] [--save FILE]
//                            [--sign-in] [--invite MEMBER_ID ...] [--no-mail] [--admin-http] [--empty]
//                            [--livekit-dev | --livekit-url URL --livekit-key K --livekit-secret S]
//                            [--ai] [--ai-gap SECS] [--record]
//   swift run wb-fake-server --write-sample FILE   (writes the sample and exits)
//
// Without --seed it starts from SampleWorkspace. With --save the snapshot is
// written there after every push, so a restart can continue from it.
// --sign-in makes it ask for a sign-in like the real server (invite code,
// email + password, reset code, device token); each --invite prints a
// one-time code. Reset codes from POST /auth/forgot are printed here instead
// of mailed; --no-mail makes /auth/forgot answer mail: false.
// --empty starts with no workspace (and sign-in): the first app to connect
// sets it up with a claim and becomes the owner, as with a new real server.
// POST /workspaces makes more workspaces below /w/<id>, as the real server
// does (FakeServer+Workspaces.swift).
// While running, type "invite 2" or "revoke 2" and press return.
// --admin-http (tests only) also takes POST /admin/invite?member=N,
// /admin/revoke?member=N, /admin/say?channel=C&author=A&text=T[&imported=KEY]
// (KEY marks it as brought in from Slack),
// /admin/reset-code?email=E, /admin/drop-account?member=N,
// /admin/offline?secs=N (drop the app connections and turn new ones away),
// /admin/online, /admin/workspaces?list=ID:NAME,... (what POST
// /auth/workspaces lists; ID "" is the first), /admin/find?text=T, /admin/late-answer?secs=N (the next
// access or backup request is answered N seconds late) and
// /admin/typing?channel=C&member=M[&thread=T] (M is typing there, or in the
// thread of message T), /admin/ai?key=K[&gap=SECS] (the workspace's AI
// key, empty for none), /admin/empty (no workspace again, nobody signed in),
// /admin/sample (the sample workspace again, nobody signed in)
// and /admin/workspace (its name, people and owners, and the workspaces made
// below it) over HTTP, for UI tests running in the simulator.
// --ai starts with the AI on (a made-up key; answers are made up too, see
// FakeServer+AI.swift); --ai-gap sets the seconds between an answer's pieces.
// --record makes call tokens offer recording a huddle into meeting notes
// (FakeServer+Record.swift: Stop recording writes made-up notes at once).

import Foundation
import WorkboardFakeServer
import WorkboardKit

setvbuf(stdout, nil, _IOLBF, 0)
var port: UInt16 = 8787
var host = "127.0.0.1"
var seed: String?
var save: String?
var signIn = false
var inviteFor: [UInt64] = []
var lk: LiveKitConfig?
var adminHTTP = false
var noMail = false
var aiOn = false
var record = false
var aiGap: Double?
var empty = false
var args = CommandLine.arguments.dropFirst()
func usage() -> Never {
    print("usage: wb-fake-server [--port N] [--host ADDR] [--seed FILE] [--save FILE] [--sign-in] [--invite MEMBER] [--no-mail] [--admin-http] [--empty] [--livekit-dev | --livekit-url U --livekit-key K --livekit-secret S] [--ai] [--ai-gap SECS] [--record] | --write-sample FILE")
    exit(2)
}
while let a = args.popFirst() {
    switch a {
    case "--port": port = UInt16(args.popFirst() ?? "") ?? port
    case "--host": host = args.popFirst() ?? host
    case "--seed": seed = args.popFirst()
    case "--save": save = args.popFirst()
    case "--sign-in": signIn = true
    case "--admin-http": adminHTTP = true
    case "--no-mail": noMail = true
    case "--ai": aiOn = true
    case "--record": record = true
    case "--ai-gap": aiGap = Double(args.popFirst() ?? "")
    case "--empty": empty = true; signIn = true
    case "--invite": inviteFor.append(UInt64(args.popFirst() ?? "") ?? 1)
    case "--livekit-dev": lk = .dev
    case "--livekit-url": lk = LiveKitConfig(url: args.popFirst() ?? "", key: lk?.key ?? "devkey", secret: lk?.secret ?? "secret")
    case "--livekit-key": lk = LiveKitConfig(url: lk?.url ?? LiveKitConfig.dev.url, key: args.popFirst() ?? "", secret: lk?.secret ?? "secret")
    case "--livekit-secret": lk = LiveKitConfig(url: lk?.url ?? LiveKitConfig.dev.url, key: lk?.key ?? "devkey", secret: args.popFirst() ?? "")
    case "--write-sample":
        let path = args.popFirst() ?? "sample.json"
        try! SampleWorkspace.make().data().write(to: URL(fileURLWithPath: path))
        print("wrote \(path)")
        exit(0)
    default: usage()
    }
}

// (JSON takes nil as null: say Optional, or the server starts with null)
var start: JSON? = empty ? Optional.none : SampleWorkspace.make()
for path in [save, seed].compactMap({ $0 }) where !empty {
    if let d = FileManager.default.contents(atPath: path), let j = try? JSON(parsing: d) {
        start = j
        print("loaded \(path)")
        break
    }
}

let server = FakeServer(snapshot: start, requireSignIn: signIn, livekit: lk)
server.log = { print($0) }
server.adminHTTP = adminHTTP
server.recordsHuddles = record
server.canMail = !noMail
if aiOn { server.setAiKey("sk-ant-api03-fake-workboard-0000demo") }
if let aiGap { server.aiGap = aiGap }
server.onPush = { s in
    if let save { try? s.data().write(to: URL(fileURLWithPath: save), options: .atomic) }
}
Task {
    do {
        let p = try await server.start(host: host, port: port)
        print("fake workboard-server listening on ws://\(host):\(p)" + (empty ? " (empty: the first app sets it up)" : signIn ? " (sign-in required)" : "") + (lk.map { ", calls via \($0.url)" } ?? ""))
        for m in inviteFor { print("invite code for member \(m): \(server.invite(member: m))") }
    } catch {
        print("could not listen: \(error)")
        exit(1)
    }
}
// admin commands on stdin
Thread {
    while let line = readLine() {
        let w = line.split(separator: " ")
        guard w.count == 2, let m = UInt64(w[1]) else { print("commands: invite MEMBER_ID | revoke MEMBER_ID"); continue }
        switch w[0] {
        case "invite": print("invite code for member \(m): \(server.invite(member: m))")
        case "revoke": server.revoke(member: m); print("revoked member \(m)")
        default: print("commands: invite MEMBER_ID | revoke MEMBER_ID")
        }
    }
}.start()
dispatchMain()
