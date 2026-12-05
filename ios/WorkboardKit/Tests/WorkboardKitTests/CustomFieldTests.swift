import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Settings > Custom fields, made and deleted as the Mac's dialog does
/// (custom_fields_body in src/app/menus/fields.rs).
final class CustomFieldTests: XCTestCase {
    func fields(_ d: JSON) -> [JSON] { d.at("extra.fields")?.array ?? [] }

    func testFieldsAreAddedWithTheMacsShape() {
        var d = SampleWorkspace.make()
        XCTAssertTrue(Edits.addCustomField(&d, name: " Budget ", kind: .number, options: "ignored, here", id: 601))
        XCTAssertTrue(Edits.addCustomField(&d, name: "Client", kind: .dropdown, options: " Acme, , Globex ,Initech,", id: 602))
        XCTAssertFalse(Edits.addCustomField(&d, name: "   ", kind: .text, options: "", id: 603), "a field needs a name")
        // every field the Mac's CustomField has
        XCTAssertEqual(fields(d), [
            ["id": 601, "name": "Budget", "kind": "number", "options": []],
            ["id": 602, "name": "Client", "kind": "dropdown", "options": ["Acme", "Globex", "Initech"]],
        ])
        let v = WorkspaceView(d)
        XCTAssertEqual(v.fields.map(\.name), ["Budget", "Client"])
        XCTAssertEqual(v.fields[1].options, ["Acme", "Globex", "Initech"])
    }

    func testDeletingAFieldTakesItsValueFromEveryTask() {
        var d = SampleWorkspace.make()
        Edits.addCustomField(&d, name: "Budget", kind: .number, options: "", id: 601)
        Edits.addCustomField(&d, name: "Signed off", kind: .checkbox, options: "", id: 602)
        XCTAssertTrue(Edits.setCustom(&d, task: 201, field: 601, to: "300", ts: 1))
        XCTAssertTrue(Edits.setCustom(&d, task: 201, field: 602, to: "true", ts: 1))
        XCTAssertTrue(Edits.setCustom(&d, task: 202, field: 601, to: "50", ts: 1))
        XCTAssertEqual(WorkspaceView(d).tasksWithValue(in: 601), 2)
        XCTAssertTrue(Edits.deleteCustomField(&d, field: 601))
        XCTAssertFalse(Edits.deleteCustomField(&d, field: 601), "gone already")
        XCTAssertEqual(fields(d).map { $0["id"]!.uint! }, [602])
        XCTAssertEqual(task(d, 201)["custom"], ["602": "true"], "the other field's value stays")
        XCTAssertEqual(task(d, 202)["custom"], [:])
        XCTAssertEqual(WorkspaceView(d).tasksWithValue(in: 601), 0)
    }

    func testKindsReadAsOnTheMac() {
        XCTAssertEqual(CustomFieldKind.allCases.map(\.rawValue), ["text", "number", "dropdown", "checkbox", "date"])
        XCTAssertEqual(CustomFieldKind.allCases.map(\.label), ["Text", "Number", "Dropdown", "Checkbox", "Date"])
        XCTAssertEqual(CustomFieldKind.dropdown.detail, "Pick one of your options")
        XCTAssertEqual(CustomFieldKind.label(of: "date"), "Date")
        XCTAssertEqual(CustomFieldKind.label(of: "rating"), "Rating", "one from a newer app")
    }
}

/// Who may change what the workspace has for everyone (may_manage) and
/// what only its owner does (has_owner_rights), as the Mac decides.
@MainActor
final class WorkspaceRightsTests: FakeServerTestCase {
    func testOnAServerWithoutSignInMyRoleInPeopleDecides() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make())
        let url = try await start(server)
        defer { server.stop() }
        let jamie = client(url, me: 1) // the owner in People
        let alex = client(url, me: 2) // a member
        await until("both loaded") { jamie.canEdit && alex.canEdit }
        XCTAssertNil(jamie.myRole, "no sign-in: the server says no role")
        XCTAssertTrue(jamie.mayManage)
        XCTAssertTrue(jamie.hasOwnerRights)
        XCTAssertFalse(alex.mayManage)
        XCTAssertFalse(alex.hasOwnerRights)
        // made an admin in People: manages, still not the owner
        jamie.edit { d, _ in _ = d.updateItem(at: "members", id: 2) { $0["role"] = "Admin" } }
        await until("alex is an admin") { alex.view.member(2)?.role == "Admin" }
        XCTAssertTrue(alex.mayManage)
        XCTAssertFalse(alex.hasOwnerRights)
    }

    func testWhatTheServerSaysComesFirst() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let url = try await start(server)
        defer { server.stop() }
        let sam = device(url)
        await until("sign-in screen") { sam.needsSignIn }
        sam.signIn(.invite(code: server.invite(member: 3), email: nil, newPassword: nil))
        await until("signed in") { sam.canEdit && sam.me == 3 }
        XCTAssertEqual(sam.myRole, .member)
        XCTAssertFalse(sam.mayManage)
        let owner = device(url)
        await until("owner's sign-in screen") { owner.needsSignIn }
        owner.signIn(.invite(code: server.invite(member: 1), email: nil, newPassword: nil))
        await until("owner in") { owner.canEdit && owner.myRole == .owner }
        XCTAssertTrue(owner.mayManage)
        XCTAssertTrue(owner.hasOwnerRights)
        owner.setRole(member: 3, role: .admin)
        await until("sam is an admin") { sam.myRole == .admin }
        XCTAssertTrue(sam.mayManage)
        XCTAssertFalse(sam.hasOwnerRights)
    }
}
