import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Favorites, bookmarks, the order of channels, my categories of channels,
/// Overview cards and Labs, in the Mac's stored format
/// (src/model/channel_order.rs, src/model.rs Lab, src/app/more/overview.rs).
final class SidebarTests: XCTestCase {
    func data(_ names: [String]) -> JSON {
        var chans: [JSON] = names.enumerated().map { i, n in
            ["id": .int(Int64(10 + i)), "name": .string(n), "kind": "Channel", "members": [], "messages": []]
        }
        // a direct message among them has no place in the list
        chans.insert(["id": 99, "name": "", "kind": "Direct", "members": [], "messages": []], at: 1)
        return ["channels": .array(chans), "extra": [:]]
    }

    func names(_ d: JSON) -> [String] {
        let byId = Dictionary(uniqueKeysWithValues: (d["channels"]?.array ?? []).map { ($0["id"]!.uint!, $0["name"]!.string!) })
        return ChannelOrder.ids(d).map { byId[$0]! }
    }

    func pos(_ d: JSON, _ n: String) -> Int64? {
        d["channels"]?.array?.first { $0["name"]?.string == n }?["pos"]?.int
    }

    func testChannelsGoByTheirPlaceAndTheRestKeepTheirOrder() {
        var d = data(["a", "b", "c", "d"])
        XCTAssertEqual(names(d), ["a", "b", "c", "d"])
        d.updateItem(at: "channels", id: 12) { $0["pos"] = 0 }
        d.updateItem(at: "channels", id: 10) { $0["pos"] = 1 }
        XCTAssertEqual(names(d), ["c", "a", "b", "d"])
    }

    func testPlacingAChannelNumbersThemAllAndOnlyChangesWhatMoved() {
        var d = data(["a", "b", "c", "d"])
        XCTAssertTrue(ChannelOrder.place(&d, id: 13, target: 10, after: false), "d before a")
        XCTAssertEqual(names(d), ["d", "a", "b", "c"])
        XCTAssertEqual(["d", "a", "b", "c"].map { pos(d, $0) }, [0, 1, 2, 3])
        XCTAssertNil(pos(d, ""), "the direct message has none")
        XCTAssertTrue(ChannelOrder.place(&d, id: 13, target: 12, after: true), "d after c: the end")
        XCTAssertEqual(names(d), ["a", "b", "c", "d"])
        XCTAssertFalse(ChannelOrder.place(&d, id: 10, target: 11, after: false))
        XCTAssertFalse(ChannelOrder.place(&d, id: 11, target: 11, after: true))
        XCTAssertFalse(ChannelOrder.place(&d, id: 11, target: 99, after: true), "not before a direct message")
        // a channel made since has no place: it stays at the end
        d.append(at: "channels", ["id": 50, "name": "new", "kind": "Channel"])
        XCTAssertEqual(names(d), ["a", "b", "c", "d", "new"])
        XCTAssertTrue(ChannelOrder.place(&d, id: 50, target: 11, after: true))
        XCTAssertEqual(names(d), ["a", "b", "new", "c", "d"])
    }

    func testMoveUpAndDownAndDraggingInAList() {
        var d = data(["a", "b", "c", "d"])
        let shown: [UInt64] = [10, 11, 12, 13]
        XCTAssertTrue(ChannelOrder.move(&d, id: 12, up: true, among: shown))
        XCTAssertEqual(names(d), ["a", "c", "b", "d"])
        XCTAssertFalse(ChannelOrder.move(&d, id: 10, up: true, among: ChannelOrder.ids(d)), "already first")
        XCTAssertTrue(ChannelOrder.move(&d, id: 10, up: false, among: ChannelOrder.ids(d)))
        XCTAssertEqual(names(d), ["c", "a", "b", "d"])
        // SwiftUI's onMove: the first to the end (destination 4), then back
        XCTAssertTrue(ChannelOrder.drag(&d, shown: ChannelOrder.ids(d), from: 0, to: 4))
        XCTAssertEqual(names(d), ["a", "b", "d", "c"])
        XCTAssertTrue(ChannelOrder.drag(&d, shown: ChannelOrder.ids(d), from: 3, to: 0))
        XCTAssertEqual(names(d), ["c", "a", "b", "d"])
        XCTAssertFalse(ChannelOrder.drag(&d, shown: ChannelOrder.ids(d), from: 1, to: 2), "where it was")
    }

    func testAChannelIsInOneCategoryAtMost() {
        var d = data(["a", "b", "c"])
        ChannelOrder.addGroup(&d, name: "Work", channel: 10, id: 500)
        ChannelOrder.addGroup(&d, name: "Fun", channel: nil, id: 501)
        XCTAssertEqual(ChannelOrder.group(of: 10, in: d), 500)
        XCTAssertTrue(ChannelOrder.setGroup(&d, channel: 10, group: 501))
        XCTAssertEqual(ChannelOrder.group(of: 10, in: d), 501)
        XCTAssertEqual(ChannelOrder.groups(d)[0].channels, [])
        XCTAssertFalse(ChannelOrder.setGroup(&d, channel: 10, group: 501), "already there")
        XCTAssertTrue(ChannelOrder.setGroup(&d, channel: 10, group: nil))
        XCTAssertNil(ChannelOrder.group(of: 10, in: d))
        ChannelOrder.setGroup(&d, channel: 11, group: 501)
        XCTAssertTrue(ChannelOrder.moveGroup(&d, group: 501, up: true))
        XCTAssertFalse(ChannelOrder.moveGroup(&d, group: 501, up: true), "already first")
        XCTAssertEqual(ChannelOrder.groups(d)[0].id, 501)
        ChannelOrder.renameGroup(&d, group: 501, to: " Projects 2026 ")
        ChannelOrder.setFolded(&d, group: 501, true)
        XCTAssertEqual(ChannelOrder.groups(d)[0].name, "Projects 2026")
        XCTAssertTrue(ChannelOrder.groups(d)[0].folded)
        ChannelOrder.removeGroup(&d, group: 501)
        XCTAssertNil(ChannelOrder.group(of: 11, in: d))
        XCTAssertEqual(ChannelOrder.groups(d).count, 1)
        // the Mac's ChannelGroup shape
        XCTAssertEqual(d.at("extra.channel_groups")?[0], ["id": 500, "name": "Work", "channels": [], "folded": false])
    }

    func testSectionsAreLooseChannelsThenEachCategoryInTheTeamsOrder() {
        var d = data(["a", "b", "c", "d"])
        ChannelOrder.place(&d, id: 13, target: 10, after: false)
        ChannelOrder.addGroup(&d, name: "Work", channel: 12, id: 500)
        ChannelOrder.setGroup(&d, channel: 13, group: 500)
        let s = ChannelOrder.sections(d, channels: [12, 11, 10, 13])
        XCTAssertEqual(s.loose, [10, 11])
        XCTAssertEqual(s.groups.map(\.0.id), [500])
        XCTAssertEqual(s.groups[0].1, [13, 12], "d was put first")
    }

    func testMyCategoriesGoToMyOtherDevicesThroughMine() {
        var d = data(["a"])
        ChannelOrder.addGroup(&d, name: "Work", channel: 10, id: 500)
        let v = Mine.view(of: d)
        XCTAssertEqual(v.settings["channel_groups"], d.at("extra.channel_groups"))
        // the Mac renames it: the iPhone takes the newest
        var theirs = v
        theirs.settings["channel_groups"] = [["id": 500, "name": "Projects", "channels": [10], "folded": true]]
        XCTAssertTrue(Mine.apply(theirs, to: &d))
        XCTAssertEqual(ChannelOrder.groups(d)[0].name, "Projects")
        XCTAssertTrue(Sync.personalExtra.contains("channel_groups"), "never sent to the team")
    }

    func testFavoritesAreLocationsAsTheMacWritesThem() {
        var d = SampleWorkspace.make()
        Favorites.toggle(&d, .list(111))
        Favorites.toggle(&d, .space(100))
        Favorites.toggle(&d, .folder(110))
        XCTAssertEqual(d["favorites"], [["List": 111], ["Space": 100], ["Folder": 110]])
        XCTAssertEqual(Favorites.shown(d), [.list(111), .space(100), .folder(110)])
        XCTAssertEqual(Favorites.name(d, .list(111)), "Website")
        XCTAssertEqual(Favorites.name(d, .folder(110)), "Launch")
        Favorites.toggle(&d, .space(100))
        XCTAssertEqual(Favorites.places(d), [.list(111), .folder(110)])
        // places this app doesn't star stay as they were
        d["favorites"] = .array((d["favorites"]?.array ?? []) + ["Inbox"])
        Favorites.toggle(&d, .list(111))
        XCTAssertEqual(d["favorites"], [["Folder": 110], "Inbox"])
        // an archived folder leaves Favorites until it is restored
        Edits.setFolderArchived(&d, folder: 110, true)
        XCTAssertEqual(Favorites.shown(d), [])
        XCTAssertTrue(Favorites.has(d, .folder(110)))
    }

    func testStarredTasksAndDocs() {
        var d = SampleWorkspace.make()
        Favorites.toggleStar(&d, Favorites.taskKey(201))
        Favorites.toggleStar(&d, Favorites.docKey(401))
        Favorites.toggleStar(&d, Favorites.taskKey(203))
        XCTAssertEqual(d.at("extra.starred"), ["task:201", "doc:401", "task:203"])
        XCTAssertEqual(Favorites.starredIds(d, kind: "task"), [201, 203])
        XCTAssertEqual(Favorites.starredIds(d, kind: "doc"), [401])
        Favorites.toggleStar(&d, "task:201")
        XCTAssertFalse(Favorites.isStarred(d, "task:201"))
        XCTAssertTrue(Sync.personalExtra.contains("starred"))
    }

    func testBookmarksOfAConversationAndOfTheWorkspace() {
        var d = SampleWorkspace.make()
        XCTAssertTrue(Bookmarks.add(&d, title: "", url: " example.com/spec ", channel: 301, id: 900))
        XCTAssertTrue(Bookmarks.add(&d, title: "Roadmap", url: "https://r.example", channel: nil, id: 901))
        XCTAssertTrue(Bookmarks.add(&d, title: "Mail", url: "mailto:a@b.c", channel: 301, id: 902))
        XCTAssertFalse(Bookmarks.add(&d, title: "x", url: "  ", channel: 301, id: 903), "a link is needed")
        let here = Bookmarks.of(d, channel: 301)
        XCTAssertEqual(here.map(\.title), ["example.com/spec", "Mail"], "no name: the link")
        XCTAssertEqual(here.map(\.url), ["https://example.com/spec", "mailto:a@b.c"])
        XCTAssertEqual(Bookmarks.of(d, channel: nil).map(\.id), [901])
        // the Mac's Bookmark shape (no channel key for the Overview's)
        XCTAssertEqual(d.at("extra.bookmarks")?[1], ["id": 901, "title": "Roadmap", "url": "https://r.example"])
        XCTAssertTrue(Bookmarks.remove(&d, id: 900))
        XCTAssertFalse(Bookmarks.remove(&d, id: 900))
        XCTAssertEqual(Bookmarks.of(d, channel: 301).map(\.id), [902])
        XCTAssertTrue(Sync.shared.contains("extra.bookmarks"), "shared with the team")
    }

    func testOverviewCards() {
        var d = SampleWorkspace.make()
        XCTAssertTrue(OverviewCards.all.allSatisfy { OverviewCards.shows(d, $0) })
        OverviewCards.set(&d, "Docs", on: false)
        OverviewCards.set(&d, "Recent", on: false)
        XCTAssertEqual(d.at("extra.hidden_cards"), ["Docs", "Recent"])
        OverviewCards.set(&d, "Docs", on: true)
        XCTAssertEqual(OverviewCards.hidden(d), ["Recent"])
    }

    func testLabsKeepOptionsFromNewerApps() {
        var d: JSON = ["extra": ["labs": ["future"]]]
        XCTAssertFalse(Lab.isOn(d, .compact))
        Lab.set(&d, .compact, on: true)
        Lab.set(&d, .confetti, on: true)
        Lab.set(&d, .compact, on: false)
        XCTAssertEqual(d.at("extra.labs"), ["future", "confetti"])
        XCTAssertTrue(Lab.isOn(d, .confetti))
        XCTAssertEqual(Lab.allCases.map(\.rawValue), ["compact", "week_monday", "confetti"])
    }

    func testTheWeekStartsOnSundayOrMonday() {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = TimeZone(identifier: "UTC")!
        func date(_ s: String) -> Date {
            let p = s.split(separator: "-").map { Int($0)! }
            return cal.date(from: DateComponents(year: p[0], month: p[1], day: p[2], hour: 15))!
        }
        func day(_ d: Date) -> String {
            let c = cal.dateComponents([.year, .month, .day], from: d)
            return String(format: "%04d-%02d-%02d", c.year!, c.month!, c.day!)
        }
        // 2026-12-05 is a Saturday
        XCTAssertEqual(day(Lab.weekStart(of: date("2026-12-05"), mondayFirst: false, calendar: cal)), "2026-11-29")
        XCTAssertEqual(day(Lab.weekStart(of: date("2026-12-05"), mondayFirst: true, calendar: cal)), "2026-11-30")
        // a Sunday: its own week, or the end of the week from Monday
        XCTAssertEqual(day(Lab.weekStart(of: date("2026-12-06"), mondayFirst: false, calendar: cal)), "2026-12-06")
        XCTAssertEqual(day(Lab.weekStart(of: date("2026-12-06"), mondayFirst: true, calendar: cal)), "2026-11-30")
        XCTAssertEqual(day(Lab.weekStart(of: date("2026-11-30"), mondayFirst: true, calendar: cal)), "2026-11-30")
    }

    func testRecentItemsNewestFirstThatStillExist() {
        var d = SampleWorkspace.make()
        Recent.note(&d, "task:201")
        Recent.note(&d, "list:120")
        Recent.note(&d, "doc:401")
        Recent.note(&d, "task:201")
        Recent.note(&d, "task:999")
        XCTAssertEqual(d.at("extra.recent"), ["task:999", "task:201", "doc:401", "list:120"])
        let all = Recent.items(d, lists: nil)
        XCTAssertEqual(all.map(\.kind), ["task", "doc", "list"], "a task that's gone is left out")
        XCTAssertEqual(all[0].place, "Website")
        XCTAssertEqual(all[2].place, "Product")
        XCTAssertEqual(Recent.items(d, lists: [120]).map(\.id), [401, 120], "the doc is in the list's space")
        for i in 0..<30 { Recent.note(&d, "task:\(i)") }
        XCTAssertEqual(d.at("extra.recent")?.array?.count, 20)
    }

    func testConfettiIsForATaskThatJustClosed() {
        let before = SampleWorkspace.make()
        var after = before
        Edits.setStatus(&after, task: 201, to: "complete", me: 1, ts: 1)
        Edits.setStatus(&after, task: 202, to: "review", me: 1, ts: 1)
        XCTAssertEqual(Lab.completed(before: before, after: after), ["Write the launch post"])
        XCTAssertEqual(Lab.completed(before: after, after: after), [], "already complete")
    }
}
