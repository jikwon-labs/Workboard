// The links the widgets and the huddle's Live Activity open
// (ios/WorkboardWidgets): a tap on one launches the app at that place.
// Needs the open fake server:
//   swift run wb-fake-server --port 18787

import XCTest

final class WidgetLinksUITests: WorkboardUITestCase {
    /// The Today widget: its title opens Today.
    func testTodayWidgetOpensToday() {
        let a = launchFresh(["-wbOpenURL", "workboard://open/today"])
        let title = a.descendants(matching: .any)["screenTitle"].firstMatch
        XCTAssertTrue(title.waitForExistence(timeout: 10))
        XCTAssertTrue(title.label.contains("Today"))
        XCTAssertTrue(a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'task-'")).firstMatch.waitForExistence(timeout: 5))
    }

    /// The Unread widget opens the Inbox.
    func testUnreadWidgetOpensTheInbox() {
        let a = launchFresh(["-wbOpenURL", "workboard://open/inbox"])
        let title = a.descendants(matching: .any)["screenTitle"].firstMatch
        XCTAssertTrue(title.waitForExistence(timeout: 10))
        XCTAssertTrue(title.label.contains("Inbox"))
    }

    /// A task row in the Today widget opens that task.
    func testATaskInTheWidgetOpensIt() {
        let a = launchFresh(["-wbOpenURL", "workboard://task/201"])
        let name = a.descendants(matching: .any)["taskName"].firstMatch
        XCTAssertTrue(name.waitForExistence(timeout: 10))
    }

    /// The huddle's Live Activity opens its conversation.
    func testTheHuddleActivityOpensItsConversation() {
        let a = launchFresh(["-wbOpenURL", "workboard://chat/301"])
        XCTAssertTrue(a.textFields["composer"].waitForExistence(timeout: 10))
    }
}
