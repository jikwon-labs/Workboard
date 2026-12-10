import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Workspaces kept on the iPhone and switched between (Workspaces.swift).
@MainActor
final class WorkspaceSwitchTests: FakeServerTestCase {
    func other(_ name: String) -> JSON {
        var w = SampleWorkspace.make()
        w["workspace"] = .string(name)
        w["tasks"] = []
        return w
    }

    /// Leaving a workspace forgets what its server said on the connection
    /// and the huddle this phone is in there: none of it shows in the next
    /// workspace, and the next server isn't told this phone is in a
    /// conversation of the last one.
    func testWhatTheLastServerSaidAndItsHuddleStayBehind() async throws {
        let a = FakeServer(snapshot: SampleWorkspace.make())
        let b = FakeServer(snapshot: other("Other Team"))
        let ua = try await start(a), ub = try await start(b)
        defer { a.stop(); b.stop() }
        let c = client(ua, me: 1)
        await until("first workspace") { c.canEdit && c.state.isConnected }
        var left = 0
        c.onLeavingWorkspace = { left += 1 }
        c.callIn(301)
        c.receiveForTests(.presence([1, 2]))
        c.receiveForTests(.calls([LiveCall(channel: 301, members: [1, 2])]))
        c.receiveForTests(.scheduled([["id": 7, "channel": 301, "text": "later", "at": 99]]))
        c.receiveForTests(.integrationList(hooks: [["token": "h", "channel": 301, "kind": "in"]], commands: [["name": "deploy"]]))
        c.receiveForTests(.mcpKeyList(keys: [["id": 3, "name": "laptop"]], token: "secret"))
        c.receiveForTests(.typing(channel: 301, member: 2))
        c.setPushPrefs(["mentions": true])
        c.notice = "From the first server"
        c.serverClockAhead = 600_000
        XCTAssertFalse(c.calls.isEmpty)
        XCTAssertFalse(c.typists.isEmpty)

        c.setServer(ub)
        XCTAssertEqual(left, 1, "the app hears it, to end the huddle")
        XCTAssertNil(c.callWant)
        XCTAssertEqual(c.calls, [])
        XCTAssertEqual(c.online, [])
        XCTAssertNil(c.scheduled)
        XCTAssertEqual(c.hooks, [])
        XCTAssertEqual(c.commands, [])
        XCTAssertNil(c.mcpKeys)
        XCTAssertNil(c.mcpSecret)
        XCTAssertNil(c.serverClockAhead, "the last server's clock")
        XCTAssertEqual(c.typists, [])
        XCTAssertNil(c.pushPrefs)
        XCTAssertNil(c.notice)
        c.setMe(1)
        await until("second workspace") { c.view.name == "Other Team" && c.state.isConnected }
        try? await Task.sleep(nanoseconds: 300_000_000)
        XCTAssertFalse(b.arrivals.contains("call_in"), "no huddle of the first workspace: \(b.arrivals)")
        // the same server typed another way is the same workspace: kept
        c.callIn(302)
        c.setServer(ub + "/ws")
        XCTAssertEqual(left, 1)
        XCTAssertEqual(c.callWant, 302)
    }

    func testALeftWorkspaceIsKeptWithItsWaitingEditsAndComesBack() async throws {
        let a = FakeServer(snapshot: SampleWorkspace.make())
        let b = FakeServer(snapshot: other("Other Team"))
        let ua = try await start(a), ub = try await start(b)
        defer { a.stop(); b.stop() }
        let s = storage()
        let c = client(ua, me: 1, storage: s)
        await until("first workspace") { c.canEdit && c.state.isConnected }
        let name = c.view.name
        // an edit that hasn't reached a yet when leaving
        c.disconnect()
        XCTAssertTrue(c.edit { d, me in _ = Edits.rename(&d, task: 202, to: "Kept for later", me: me, ts: nowTs()) })
        let waiting = c.waitingCount
        XCTAssertGreaterThan(waiting, 0)

        c.setServer(ub)
        XCTAssertNil(c.data, "the other server starts from its own copy")
        XCTAssertNil(c.me)
        XCTAssertEqual(c.waitingCount, 0)
        XCTAssertEqual(c.savedWorkspaces.count, 1)
        let kept = try XCTUnwrap(c.savedWorkspaces.first)
        XCTAssertEqual(kept.server, ua)
        XCTAssertEqual(kept.name, name)
        XCTAssertEqual(kept.waiting, waiting)
        XCTAssertNotNil(kept.who)
        c.setMe(1)
        await until("second workspace") { c.view.name == "Other Team" && c.state.isConnected }
        try? await Task.sleep(nanoseconds: 300_000_000)
        XCTAssertFalse(b.current!.serialized().contains("Kept for later"), "nothing from the first workspace went to the second")

        // still there after a relaunch
        c.flushSnapshot()
        let relaunched = SyncClient(storage: s, tokens: MemoryTokenStore())
        XCTAssertEqual(relaunched.savedWorkspaces, c.savedWorkspaces)

        // back: opens at once as it was left, then the waiting edit goes up
        c.switchTo(kept)
        XCTAssertEqual(c.settings.server, ua)
        XCTAssertEqual(c.view.name, name)
        XCTAssertEqual(c.me, 1)
        XCTAssertEqual(c.waitingCount, waiting)
        XCTAssertTrue(c.canEdit, "editable before the server answers")
        XCTAssertEqual(c.savedWorkspaces.map(\.name), ["Other Team"], "the one just left is kept in its place")
        await until("waiting edit reached the first server") { c.state.isConnected && c.waitingCount == 0 }
        XCTAssertEqual(task(a.current!, 202)["name"]?.string, "Kept for later")
    }

    func testASignedInWorkspaceOpensWithoutSigningInAgain() async throws {
        let a = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let b = FakeServer(snapshot: other("Other Team"))
        let ua = try await start(a), ub = try await start(b)
        defer { a.stop(); b.stop() }
        let code = a.invite(member: 3)
        let c = device(ua)
        await until("sign-in screen") { c.needsSignIn }
        c.signIn(.invite(code: code, email: nil, newPassword: "sam-password-1"))
        await until("signed in") { c.canEdit && c.state.isConnected }
        let email = c.settings.accountEmail

        c.setServer(ub)
        // a server not opened here before: its welcome says there's no sign-in
        await until("second workspace") { c.view.name == "Other Team" && c.state.isConnected && !c.needsSignIn }
        c.setMe(2)

        c.switchTo(try XCTUnwrap(c.savedWorkspaces.first))
        XCTAssertFalse(c.needsSignIn)
        XCTAssertEqual(c.me, 3)
        XCTAssertTrue(c.settings.meFromServer)
        XCTAssertEqual(c.settings.accountEmail, email)
        await until("signed in with the kept token") { c.state.isConnected }
        XCTAssertFalse(c.needsSignIn)
        XCTAssertEqual(c.me, 3)

        // and the picked one on the open server is kept too
        let kept = try XCTUnwrap(c.savedWorkspaces.first)
        XCTAssertEqual(kept.server, ub)
        c.switchTo(kept)
        XCTAssertEqual(c.me, 2)
        XCTAssertFalse(c.settings.meFromServer)
    }

    func testEachWorkspaceKeepsItsOwnTrash() async throws {
        let a = FakeServer(snapshot: SampleWorkspace.make())
        let b = FakeServer(snapshot: SampleWorkspace.make())
        let ua = try await start(a), ub = try await start(b)
        defer { a.stop(); b.stop() }
        let c = client(ua, me: 1)
        await until("first workspace") { c.canEdit }
        XCTAssertTrue(c.trashTask(203))
        c.setServer(ub)
        XCTAssertTrue(c.trash.isEmpty, "another workspace starts with its own Trash")
        c.switchTo(try XCTUnwrap(c.savedWorkspaces.first))
        XCTAssertEqual(c.trash.count, 1, "the first one's Trash comes back with it")
    }

    func testTheSameServerTypedAnotherWayIsOneWorkspace() async throws {
        let a = FakeServer(snapshot: SampleWorkspace.make())
        let b = FakeServer(snapshot: other("Other Team"))
        let pa = try await a.start(port: 0)
        let ub = try await start(b)
        defer { a.stop(); b.stop() }
        let c = client("ws://127.0.0.1:\(pa)", me: 1)
        await until("first workspace") { c.canEdit }
        c.setServer(ub)
        c.setMe(1)
        await until("second workspace") { c.view.name == "Other Team" }
        // typed without the scheme: still the kept one
        c.setServer("127.0.0.1:\(pa)")
        XCTAssertEqual(c.me, 1)
        XCTAssertNotNil(c.data)
        XCTAssertEqual(c.settings.server, "127.0.0.1:\(pa)", "the address as typed now")
        XCTAssertEqual(c.savedWorkspaces.map(\.server), [ub])
    }

    /// A device token is kept under the server's address however it was
    /// typed: typing it another way keeps the sign-in. One an older build
    /// kept under the address as typed is found and moved on first use.
    func testATokenIsFoundHoweverTheAddressIsTyped() {
        let t = MemoryTokenStore()
        t.setToken("abc", for: "macmini")
        XCTAssertEqual(t.token(for: "ws://macmini:8787/ws"), "abc")
        XCTAssertEqual(t.token(for: "MacMini:8787"), "abc")
        XCTAssertEqual(t.names, ["ws://macmini:8787/ws"])
        XCTAssertNil(t.token(for: "ws://macmini:9000"), "another port is another server")
        XCTAssertNil(t.token(for: "macmini/w/abc"), "another workspace on it too")
        t.setToken(nil, for: "ws://macmini:8787")
        XCTAssertNil(t.token(for: "macmini"))

        let old = MemoryTokenStore(saved: ["macmini": "old", "push-unregister|macmini": "u"])
        XCTAssertEqual(old.token(for: "macmini"), "old")
        XCTAssertEqual(old.names, ["ws://macmini:8787/ws", "push-unregister|macmini"], "moved; other names stay")
        XCTAssertEqual(old.token(for: "ws://macmini:8787"), "old")
        XCTAssertEqual(old.token(for: "push-unregister|macmini"), "u")
        // forgetting it takes an entry left under the typed address too
        let both = MemoryTokenStore(saved: ["macmini": "old"])
        both.setToken(nil, for: "macmini")
        XCTAssertEqual(both.names, [])
    }

    func testTypingTheServerAnotherWayStaysSignedIn() async throws {
        let a = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let port = try await a.start(port: 0)
        defer { a.stop() }
        let c = device("ws://127.0.0.1:\(port)")
        await until("sign-in screen") { c.needsSignIn }
        c.signIn(.invite(code: a.invite(member: 3), email: nil, newPassword: nil))
        await until("signed in") { c.canEdit && c.state.isConnected }
        c.setServer("127.0.0.1:\(port)")
        XCTAssertTrue(c.hasToken)
        await until("back in") { c.state.isConnected }
        XCTAssertFalse(c.needsSignIn)
        XCTAssertEqual(c.me, 3)
    }

    func testForgettingAKeptWorkspaceRemovesItsCopyAndSignIn() async throws {
        let a = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let b = FakeServer(snapshot: other("Other Team"))
        let ua = try await start(a), ub = try await start(b)
        defer { a.stop(); b.stop() }
        let tokens = MemoryTokenStore()
        let s = storage()
        let c = device(ua, storage: s, tokens: tokens)
        await until("sign-in screen") { c.needsSignIn }
        c.signIn(.invite(code: a.invite(member: 3), email: nil, newPassword: "sam-password-1"))
        await until("signed in") { c.canEdit }
        c.setServer(ub)
        let kept = try XCTUnwrap(c.savedWorkspaces.first)
        XCTAssertNotNil(tokens.token(for: ua))

        c.forget(kept)
        XCTAssertTrue(c.savedWorkspaces.isEmpty)
        XCTAssertNil(tokens.token(for: ua), "signed out there")
        XCTAssertFalse(FileManager.default.fileExists(atPath: s.kept(kept.folder).folder.path))
        XCTAssertTrue(SyncClient(storage: s, tokens: tokens).savedWorkspaces.isEmpty)

        // going there again starts over
        c.setServer(ua)
        XCTAssertNil(c.data)
        XCTAssertTrue(c.needsSignIn)
    }

    func testNothingIsKeptForAServerThatNeverGaveACopy() async throws {
        let b = FakeServer(snapshot: other("Other Team"))
        let ub = try await start(b)
        defer { b.stop() }
        let c = SyncClient(storage: storage(), tokens: MemoryTokenStore())
        c.setServer("ws://127.0.0.1:1") // nothing listens
        c.setServer(ub)
        XCTAssertTrue(c.savedWorkspaces.isEmpty)
    }

    // MARK: other workspaces on the same server (POST /auth/workspaces)

    func testTheServersWorkspacesAreListedForTheAccount() async throws {
        let a = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let ua = try await start(a)
        defer { a.stop() }
        let c = device(ua)
        await until("sign-in screen") { c.needsSignIn }
        c.signIn(.invite(code: a.invite(member: 3), email: nil, newPassword: "sam-password-1"))
        await until("signed in") { c.canEdit }
        let email = try XCTUnwrap(c.settings.accountEmail)

        // an older server keeps one workspace: just this one
        var found = try await WorkspaceAPI.list(server: ua, email: email, password: "sam-password-1")
        XCTAssertEqual(found, [FoundWorkspace(address: ua, name: "")])

        a.workspaceList = [("", "Acme"), ("k3x9", "Design")]
        found = try await WorkspaceAPI.list(server: ua, email: " \(email.uppercased()) ", password: "sam-password-1")
        XCTAssertEqual(found.map(\.name), ["Acme", "Design"])
        XCTAssertTrue(ServerAddress.same(found[0].address, ua), "the first is the server's own address")
        XCTAssertEqual(found[1].address, ua + "/w/k3x9")
        XCTAssertEqual(ServerAddress.workspaceID(found[1].address), "k3x9")
        // asked from a workspace below the server: the same list
        let below = try await WorkspaceAPI.list(server: ua + "/w/k3x9", email: email, password: "sam-password-1")
        XCTAssertEqual(below, found)

        do {
            _ = try await WorkspaceAPI.list(server: ua, email: email, password: "wrong-password")
            XCTFail("a wrong password lists nothing")
        } catch AuthError.failed(let why) {
            XCTAssertEqual(why, "That email and password don't match.")
        }
    }

    func testOpeningAnotherWorkspaceSignsInWithTheSamePassword() async throws {
        let a = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let b = FakeServer(snapshot: other("Other Team"), requireSignIn: true)
        let ua = try await start(a), ub = try await start(b)
        defer { a.stop(); b.stop() }
        let c = device(ua)
        await until("sign-in screen") { c.needsSignIn }
        c.signIn(.invite(code: a.invite(member: 3), email: nil, newPassword: "sam-password-1"))
        await until("signed in") { c.canEdit }
        let email = try XCTUnwrap(c.settings.accountEmail)
        // the same person has an account in the other workspace
        let mac = device(ub)
        await until("other sign-in screen") { mac.needsSignIn }
        mac.signIn(.invite(code: b.invite(member: 3), email: email, newPassword: "sam-password-1"))
        await until("account in the other workspace") { b.accountEmail(member: 3) == email }
        mac.disconnect()

        let there = FoundWorkspace(address: ub, name: "Other Team")
        c.open(there, email: email, password: "sam-password-1")
        await until("other workspace open") { c.view.name == "Other Team" && c.canEdit && c.state.isConnected }
        XCTAssertEqual(c.me, 3)
        XCTAssertFalse(c.needsSignIn)
        XCTAssertEqual(c.savedWorkspaces.map(\.server), [ua], "the one left is kept to switch back to")

        // back and forth: each opens with its own sign-in, no password
        c.switchTo(try XCTUnwrap(c.savedWorkspaces.first))
        await until("first workspace again") { c.state.isConnected && c.canEdit }
        XCTAssertFalse(c.needsSignIn)
        c.open(there, email: email, password: "not-asked")
        await until("other workspace again") { c.view.name == "Other Team" && c.state.isConnected }
        XCTAssertFalse(c.needsSignIn)
        XCTAssertEqual(c.me, 3)

        // opening the one already open does nothing
        let before = c.savedWorkspaces
        c.open(there, email: email, password: "sam-password-1")
        XCTAssertEqual(c.savedWorkspaces, before)
    }
}
