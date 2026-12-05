import Foundation
import XCTest

/// The iPhone app shares its screen through a broadcast extension that
/// LiveKit finds by name only: the extension is the app's bundle id +
/// ".broadcast" and the app group they share is "group." + the app's bundle
/// id. Nothing fails to build when one of those drifts; sharing just never
/// starts. App Store Connect also turns away an extension whose version isn't
/// the app's. So the project files are checked here.
final class BroadcastSetupTests: XCTestCase {
    let ios = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()

    func text(_ path: String) throws -> String {
        try String(contentsOf: ios.appendingPathComponent(path), encoding: .utf8)
    }

    func plist(_ path: String) throws -> [String: Any] {
        let data = try Data(contentsOf: ios.appendingPathComponent(path))
        return try XCTUnwrap(PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any])
    }

    func testExtensionIsNamedAfterTheApp() throws {
        let project = try text("Workboard.xcodeproj/project.pbxproj")
        XCTAssertEqual(project.components(separatedBy: "WB_BUNDLE_ID = com.seojigwon.workboard;").count - 1, 2, "set for Debug and Release")
        XCTAssertEqual(project.components(separatedBy: "PRODUCT_BUNDLE_IDENTIFIER = \"$(WB_BUNDLE_ID)\";").count - 1, 2, "the app")
        XCTAssertEqual(project.components(separatedBy: "PRODUCT_BUNDLE_IDENTIFIER = \"$(WB_BUNDLE_ID).broadcast\";").count - 1, 2, "the extension")
        XCTAssertTrue(project.contains("WorkboardBroadcast.appex in Embed Foundation Extensions */,"), "the app carries the extension")
    }

    func testEveryTargetHasTheAppsVersion() throws {
        let project = try text("Workboard.xcodeproj/project.pbxproj")
        let versions = Set(project.components(separatedBy: "\n").compactMap { line -> String? in
            guard let r = line.range(of: "MARKETING_VERSION = ") else { return nil }
            return String(line[r.upperBound...]).trimmingCharacters(in: CharacterSet(charactersIn: "; \t"))
        })
        XCTAssertEqual(versions.count, 1, "one version for the app, its tests and its extension: \(versions)")
    }

    func testAppAndExtensionShareTheGroup() throws {
        for file in ["Config/Workboard.entitlements", "Config/WorkboardBroadcast.entitlements"] {
            let groups = try plist(file)["com.apple.security.application-groups"] as? [String]
            XCTAssertEqual(groups, ["group.$(WB_BUNDLE_ID)"], file)
        }
    }

    func testExtensionIsABroadcastUpload() throws {
        let ext = try XCTUnwrap(plist("Config/WorkboardBroadcast-Info.plist")["NSExtension"] as? [String: Any])
        XCTAssertEqual(ext["NSExtensionPointIdentifier"] as? String, "com.apple.broadcast-services-upload")
        XCTAssertEqual(ext["NSExtensionPrincipalClass"] as? String, "$(PRODUCT_MODULE_NAME).SampleHandler")
        XCTAssertEqual(ext["RPBroadcastProcessMode"] as? String, "RPBroadcastProcessModeSampleBuffer")
        XCTAssertTrue(try text("WorkboardBroadcast/SampleHandler.swift").contains("class SampleHandler: LKSampleHandler"))
    }
}
