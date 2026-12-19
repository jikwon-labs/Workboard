import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// A new workspace is the Mac's Data::blank, and inviting people into it is
/// the Mac's invite_people: src/app/tests/new_workspace_golden.json is
/// written by the Mac's own code (new_workspace_matches_the_golden).
final class NewWorkspaceTests: XCTestCase {
    var golden: JSON {
        get throws {
            let url = URL(fileURLWithPath: #filePath)
                .deletingLastPathComponent()  // WorkboardKitTests
                .deletingLastPathComponent()  // Tests
                .deletingLastPathComponent()  // WorkboardKit
                .deletingLastPathComponent()  // ios
                .deletingLastPathComponent()  // repo
                .appendingPathComponent("src/app/tests/new_workspace_golden.json")
            return try JSON(parsing: Data(contentsOf: url))
        }
    }

    func blank() -> JSON {
        NewWorkspace.blank(name: "Acme Inc.", owner: NewWorkspace.owner(name: "Sam Lee", email: "sam@example.com"),
                           spaceName: "Main space", listName: "List", now: 0)
    }

    func testANewWorkspaceIsTheMacsBlankOne() throws {
        let want = try XCTUnwrap(golden["blank"])
        XCTAssertEqual(blank().serialized(), want.serialized())
        XCTAssertEqual(blank(), want)
        // what goes up to the server is the same too
        XCTAssertEqual(Sync.outgoing(blank()).serialized(), Sync.outgoing(want).serialized())
    }

    func testInvitingPeopleIsTheMacs() throws {
        let want = try XCTUnwrap(golden["invite"])
        var d = blank()
        let emails = (want["emails"]?.array ?? []).compactMap(\.string)
        let added = NewWorkspace.invite(&d, emails: emails, role: want["role"]?.string ?? "")
        XCTAssertEqual(added.count, Int(want["added"]?.int ?? -1))
        XCTAssertEqual(d["members"]?.serialized(), want["members"]?.serialized())
        let general = d["channels"]?.array?.first { $0["name"]?.string == "general" }
        XCTAssertEqual(general?["members"], want["general_members"])
        XCTAssertEqual(d["next_id"], want["next_id"])
        XCTAssertEqual(added, [1004, 1005, 1006])
    }

    func testTypedEmailsAndTheNamesInvitedPeopleStartWith() {
        XCTAssertEqual(NewWorkspace.emails(in: "a@b.co, c@d.org  e@f\nnot-mail, g.h@i.jp"), ["a@b.co", "c@d.org", "g.h@i.jp"])
        XCTAssertEqual(NewWorkspace.inviteName("dana.cho@example.com"), "Dana Cho")
        XCTAssertEqual(NewWorkspace.inviteName("lee_min-ho@x.co"), "Lee Min-ho")
        XCTAssertEqual(NewWorkspace.inviteName("éva@x.co"), "Éva")
    }

    func testTheOwnerOfAWorkspaceMadeFromAnotherIsTheSamePerson() {
        let me: JSON = ["id": 3, "name": "Sam Lee", "color": [225, 107, 22], "email": "", "role": "Member", "title": "Designer",
                        "photo": "abc", "display_name": "Sam", "invited": false, "status_text": "Away"]
        let o = NewWorkspace.owner(from: me, name: "", email: "sam@example.com")
        XCTAssertEqual(o["id"], .int(1))
        XCTAssertEqual(o["role"], "Owner")
        XCTAssertEqual(o["email"], "sam@example.com")
        XCTAssertEqual(o["title"], "Designer", "the rest comes along, as the Mac clones the member")
        XCTAssertEqual(NewWorkspace.owner(from: nil, name: "Sam", email: "s@x.co"), NewWorkspace.owner(name: "Sam", email: "s@x.co"))
    }

    func testAClaimSaysWhoBecomesTheOwner() {
        let r = SignInRequest.claim(member: 1, email: " sam@example.com ", newPassword: "sam-password-1").cleaned
        XCTAssertNil(r.problem)
        var h = Hello(device: "d")
        r.fill(&h)
        XCTAssertEqual(h.claim, 1)
        XCTAssertEqual(h.email, "sam@example.com")
        XCTAssertEqual(h.newPassword, "sam-password-1")
        XCTAssertNil(h.password, "a new password, never the sign-in one")
        XCTAssertEqual(ClientMessage(text: ClientMessage.hello(h).text), .hello(h))
        XCTAssertEqual(SignInRequest.claim(member: 1, email: "sam", newPassword: "sam-password-1").problem, "Type your email.")
        XCTAssertNotNil(SignInRequest.claim(member: 1, email: "s@x.co", newPassword: "short").problem)
        XCTAssertNil(SignInRequest.claim(member: 1, email: "s@x.co", newPassword: nil).problem, "a workspace made on the server: no password")
    }
}

/// Setting up an empty server from the sign-in screen, and making a
/// workspace on the team server from Settings, against the fake server
/// (which does both as server/src/auth.rs and registry.rs do).
@MainActor
final class NewWorkspaceClientTests: FakeServerTestCase {
    func testAnEmptyServerIsSetUpFromTheSignInScreen() async throws {
        let server = FakeServer(snapshot: nil, requireSignIn: true)
        let url = try await start(server)
        defer { server.stop() }
        let has = await AuthAPI.hasWorkspace(server: url)
        XCTAssertEqual(has, false)
        let c = device(url)
        await until("sign-in screen") { c.needsSignIn }
        XCTAssertEqual(c.setUpServer(workspace: "My Workspace", ownerName: "Sam Lee", email: "Sam@Example.com ", password: "short",
                                     spaceName: "Main space", listName: "List"), passwordProblem("short"))
        XCTAssertNil(c.data, "nothing made before the password will do")
        XCTAssertNil(c.setUpServer(workspace: "My Workspace", ownerName: "Sam Lee", email: "Sam@Example.com ", password: "sam-password-1",
                                   spaceName: "Main space", listName: "List"))
        XCTAssertTrue(c.needsSignIn, "the sign-in screen stays until the server says yes")
        await until("set up") { c.canEdit && c.state.isConnected && server.current != nil }
        XCTAssertEqual(c.me, 1)
        XCTAssertTrue(c.settings.meFromServer)
        XCTAssertEqual(c.myRole, .owner)
        XCTAssertEqual(c.settings.accountEmail, "sam@example.com")
        XCTAssertEqual(server.role(of: 1), .owner)
        XCTAssertEqual(server.accountEmail(member: 1), "sam@example.com")

        // on the server: the Mac's new workspace, every item stamped
        let up = try XCTUnwrap(server.current)
        XCTAssertEqual(up["workspace"], "My Workspace")
        XCTAssertEqual(WorkspaceView(up).members.map(\.name), ["Sam Lee"])
        XCTAssertEqual(WorkspaceView(up).channels.map(\.name), ["general"])
        let stamps = SyncMeta(of: up).stamps
        for id: UInt64 in [1, 1001, 1002, 1003] { XCTAssertNotNil(stamps[id], "item \(id) stamped") }
        XCTAssertNil(up.at("extra.rail_items"), "personal parts stay on the phone")
        let now = await AuthAPI.hasWorkspace(server: url)
        XCTAssertEqual(now, true)

        // another device signs in with the account just made
        let mac = device(url)
        await until("other sign-in screen") { mac.needsSignIn }
        mac.signIn(.password(email: "sam@example.com", password: "sam-password-1"))
        await until("other device in") { mac.canEdit && mac.view.name == "My Workspace" }
        XCTAssertEqual(mac.me, 1)
    }

    func testOnlyTheFirstSetsAServerUp() async throws {
        let server = FakeServer(snapshot: nil, requireSignIn: true)
        let url = try await start(server)
        defer { server.stop() }
        let first = device(url)
        await until("sign-in screen") { first.needsSignIn }
        first.setUpServer(workspace: "Ours", ownerName: "Sam", email: "sam@example.com", password: "sam-password-1", spaceName: "Main space", listName: "List")
        await until("set up") { first.canEdit && server.current != nil }

        let late = device(url)
        await until("late sign-in screen") { late.needsSignIn }
        XCTAssertNil(late.setUpServer(workspace: "Theirs", ownerName: "Alex", email: "alex@example.com", password: "alex-password-1",
                                      spaceName: "Main space", listName: "List"))
        await until("turned away") { late.signInReason == .failed }
        XCTAssertEqual(late.signInMessage, "This server already has a workspace. Sign in with your email and password, or ask its owner or an admin for an invite code.")
        XCTAssertNil(late.data, "the workspace made for it doesn't stay")
        XCTAssertNil(late.me)
        XCTAssertEqual(server.current?["workspace"], "Ours")
    }

    /// The owner of the server's first workspace, signed in with an account.
    func owner(_ server: FakeServer, _ url: String) async throws -> SyncClient {
        let c = device(url)
        await until("sign-in screen") { c.needsSignIn }
        c.signIn(.invite(code: server.invite(member: 1), email: "jamie@example.com", newPassword: "jamie-password-1"))
        await until("signed in") { c.canEdit && c.state.isConnected && c.myRole == .owner }
        return c
    }

    func testAWorkspaceIsMadeOnTheServerAndOpensAtOnce() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let url = try await start(server)
        defer { server.stop() }
        let c = try await owner(server, url)
        XCTAssertTrue(c.mayCreateWorkspace)
        let first = c.view.name

        let problem = await c.createWorkspace(name: " Design ", invite: ["dana.cho@example.com", "not mail", "jamie@example.com"],
                                              role: .admin, spaceName: "Main space", listName: "List")
        XCTAssertNil(problem)
        let id = try XCTUnwrap(server.madeWorkspaces.first)
        XCTAssertEqual(c.settings.server, url + "/w/" + id)
        XCTAssertEqual(c.view.name, "Design", "open at once")
        XCTAssertTrue(c.canEdit)
        XCTAssertFalse(c.needsSignIn)
        XCTAssertEqual(c.savedWorkspaces.map(\.name), [first], "the one left stays on this iPhone")
        XCTAssertEqual(c.view.members.map(\.name), ["Jamie Park", "Dana Cho"], "me as its owner, and the person invited")

        let made = try XCTUnwrap(server.made(id))
        await until("made workspace up") { c.state.isConnected && c.settings.meFromServer && made.current != nil }
        XCTAssertEqual(c.me, 1)
        XCTAssertEqual(c.myRole, .owner)
        XCTAssertEqual(c.settings.accountEmail, "jamie@example.com")
        XCTAssertEqual(made.accountEmail(member: 1), "jamie@example.com", "signed in there with the same account")
        let up = try XCTUnwrap(made.current)
        XCTAssertEqual(up["workspace"], "Design")
        XCTAssertEqual(WorkspaceView(up).members.map(\.email), ["jamie@example.com", "dana.cho@example.com"])
        XCTAssertEqual(server.current?["workspace"], SampleWorkspace.make()["workspace"], "the first workspace is untouched")

        // Dana's invite code is asked for once the server has her, as an admin
        let dana: UInt64 = 1004
        await until("Dana's invite") { made.openInvite(member: dana) != nil }
        let phone = device(url + "/w/" + id)
        await until("Dana's sign-in screen") { phone.needsSignIn }
        phone.signIn(.invite(code: try XCTUnwrap(made.openInvite(member: dana)), email: nil, newPassword: "dana-password-1"))
        await until("Dana in") { phone.canEdit && phone.view.name == "Design" }
        XCTAssertEqual(phone.me, dana)
        XCTAssertEqual(phone.myRole, .admin)

        // the account lists both workspaces now
        let found = try await WorkspaceAPI.list(server: url, email: "jamie@example.com", password: "jamie-password-1")
        XCTAssertEqual(found.map(\.name), [first, "Design"])

        // from a workspace below the server, none is made
        XCTAssertFalse(c.mayCreateWorkspace)
        let again = await c.createWorkspace(name: "More", invite: [], role: .member, spaceName: "Main space", listName: "List")
        XCTAssertEqual(again, .signInAgain)
    }

    func testOnlyOwnersAndAdminsWithAnAccountMakeWorkspaces() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let url = try await start(server)
        defer { server.stop() }
        // a member with an account
        let alex = device(url)
        await until("sign-in screen") { alex.needsSignIn }
        alex.signIn(.invite(code: server.invite(member: 2), email: "alex@example.com", newPassword: "alex-password-1"))
        await until("Alex in") { alex.canEdit && alex.myRole == .member }
        XCTAssertFalse(alex.mayCreateWorkspace)
        do {
            _ = try await WorkspaceAPI.create(server: url, device: alex.settings.device, token: try XCTUnwrap(alex.deviceToken))
            XCTFail("a member makes no workspace")
        } catch AuthError.failed(let why) {
            XCTAssertEqual(why, "Only the owner or an admin of this server's first workspace can make a new workspace on it.")
        }
        // the owner without a password yet
        let jamie = device(url)
        await until("sign-in screen") { jamie.needsSignIn }
        jamie.signIn(.invite(code: server.invite(member: 1), email: nil, newPassword: nil))
        await until("Jamie in") { jamie.canEdit && jamie.myRole == .owner }
        XCTAssertFalse(jamie.mayCreateWorkspace, "no account to sign in to the new one with")
        do {
            _ = try await WorkspaceAPI.create(server: url, device: jamie.settings.device, token: try XCTUnwrap(jamie.deviceToken))
            XCTFail("no account, no workspace")
        } catch AuthError.failed(let why) {
            XCTAssertEqual(why, "Choose a password for your account first (Work together).")
        }
        do {
            _ = try await WorkspaceAPI.create(server: url, device: "nobody", token: "nothing")
            XCTFail("signed in nowhere")
        } catch AuthError.failed(let why) {
            XCTAssertEqual(why, "Sign in to a workspace on this server first.")
        }
        XCTAssertTrue(server.madeWorkspaces.isEmpty)
    }

    func testAWorkspaceMadeOnTheServerIsForWhoeverMadeIt() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let url = try await start(server)
        defer { server.stop() }
        let c = try await owner(server, url)
        let address = try await WorkspaceAPI.create(server: url, device: c.settings.device, token: try XCTUnwrap(c.deviceToken))
        let other = device(address)
        await until("sign-in screen") { other.needsSignIn }
        let has = await AuthAPI.hasWorkspace(server: address)
        XCTAssertEqual(has, false, "it waits to be set up")
        other.setUpServer(workspace: "Mine now", ownerName: "Alex", email: "alex@example.com", password: "alex-password-1",
                          spaceName: "Main space", listName: "List")
        await until("turned away") { other.signInReason == .failed }
        XCTAssertEqual(other.signInMessage, "This workspace is being set up by someone else.")
        XCTAssertNil(other.data)
    }
}
