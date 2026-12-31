import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// My reading state and notification choices kept in step between my
/// devices (Mine.swift, wb_sync::mine on the Mac and the server).
@MainActor
final class MineTests: FakeServerTestCase {
    override var devicePushDelay: TimeInterval? { 0.05 }

    /// The same case as the_shape_both_apps_give in crates/wb-sync/src/mine.rs:
    /// both apps must give exactly this.
    func testTheSameStateAsTheMac() {
        var v = MineView()
        v.read[10] = 500
        v.repliesSeen = 7
        v.inboxCleared = ["a"]
        v.inboxLater = ["b"]
        v.repliesRead = ["r"]
        v.settings["muted_until"] = 9
        v.favorites = [Mine.favKey(["Space": 5]), Mine.favKey("Home")]
        v.starred = ["task:3"]
        var got = Mine.collect(v, known: ["replies_seen": 0], now: 1000)
        XCTAssertEqual(got, [
            "read": ["10": ["ts": 500, "at": 1000]],
            "replies_seen": 7,
            "inbox": ["a": ["tab": "cleared", "at": 1000], "b": ["tab": "later", "at": 1000]],
            "replies_read": ["r": ["on": true, "at": 1000]],
            "set": ["muted_until": ["value": 9, "at": 1000]],
            // never collected here before: stamped 0
            "favorites": ["{\"Space\":5}": ["on": true, "at": 0], "\"Home\"": ["on": true, "at": 0]],
            "starred": ["task:3": ["on": true, "at": 0]],
            "collected": ["favorites", "starred"],
        ])
        // collected once: a change is stamped with its time
        v.starred = []
        XCTAssertEqual(Mine.collect(v, known: got, now: 1500).at("starred.task:3"), ["on": false, "at": 1500])
        Mine.merge(&got, ["inbox": ["a": ["tab": "", "at": 2000]], "read": ["10": ["ts": 400, "at": 900], "11": ["ts": 3, "at": 900]]])
        let r = Mine.resolve(got)
        XCTAssertEqual(r.inboxCleared, [])
        XCTAssertEqual(r.inboxLater, ["b"])
        XCTAssertEqual(r.read, [10: 500, 11: 3])
        // nothing new: the same state goes nowhere
        XCTAssertEqual(Mine.collect(r, known: got, now: 5000), got)
        // nothing agreed yet: stamped 0
        XCTAssertEqual(Mine.collect(v, known: [:], now: 1000).at("set.muted_until.at"), 0)
    }

    /// only_what_changed_merges_like_the_whole_state in crates/wb-sync/src/mine.rs.
    func testOnlyWhatChangedMergesLikeTheWholeState() {
        var mac = MineView()
        mac.inboxCleared = ["a"]
        mac.inboxLater = ["b"]
        mac.repliesRead = ["r1"]
        mac.read[10] = 500
        mac.read[11] = 600
        mac.settings["muted_until"] = 0
        let known = Mine.collect(mac, known: ["replies_seen": 0], now: 1000)
        var server: JSON = [:]
        Mine.merge(&server, known)
        var phone = MineView()
        phone.read[11] = 650
        phone.inboxCleared = ["b"]
        Mine.merge(&server, Mine.collect(phone, known: known, now: 1500))
        mac.inboxCleared = []
        mac.repliesRead = ["r1", "r2"]
        mac.read[10] = 550
        mac.settings["muted_until"] = 99
        mac.repliesSeen = 7
        let state = Mine.collect(mac, known: known, now: 2000)
        let part = Mine.changes(state, known)
        XCTAssertNil(part.at("read.11"))
        XCTAssertNil(part.at("inbox.b"))
        XCTAssertEqual(part.at("read.10.ts"), 550)
        XCTAssertEqual(part["replies_seen"], 7)
        XCTAssertNil(part[Mine.collectedKey])
        var whole = server, partly = server
        XCTAssertTrue(Mine.merge(&whole, state))
        XCTAssertTrue(Mine.merge(&partly, part))
        XCTAssertEqual(whole, partly)
        XCTAssertEqual(Mine.changes(state, state), [:])
        XCTAssertEqual(Mine.changes(state, [:]), Mine.sendable(state))
    }

    /// What one device read reaches my other one, which sends nothing back
    /// (it used to answer every mine_part with its whole reading state), and
    /// a change goes as just that change.
    func testAMinePartIsNotAnsweredWithTheWholeState() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let url = try await start(server)
        defer { server.stop() }
        let phone = device(url)
        await until("sign-in screen") { phone.needsSignIn }
        phone.signIn(.invite(code: server.invite(member: 1), email: nil, newPassword: nil))
        let ipad = device(url)
        await until("sign-in screen") { ipad.needsSignIn }
        ipad.signIn(.invite(code: server.invite(member: 1), email: nil, newPassword: nil))
        await until("both signed in as me") { phone.canEdit && ipad.canEdit && phone.mineOK && ipad.mineOK }
        // read a few conversations on the phone first, so there's a state to resend
        phone.editLocal { d in
            for ch: UInt64 in [301, 302] { Edits.markRead(&d, channel: ch, ts: 3_000_000_000) }
        }
        await until("the iPad has it") { ipad.view.channels.first { $0.id == 302 }?.lastRead == 3_000_000_000 }
        try await Task.sleep(nanoseconds: 300_000_000)
        server.forgetMinesTaken()

        ipad.editLocal { Edits.markRead(&$0, channel: 301, ts: 4_000_000_000) }
        await until("the phone takes it") { phone.view.channels.first { $0.id == 301 }?.lastRead == 4_000_000_000 }
        try await Task.sleep(nanoseconds: 300_000_000)
        let taken = server.minesTaken
        XCTAssertEqual(taken.filter { $0.device == phone.settings.device }.count, 0, "the phone answered with \(taken)")
        let fromIpad = taken.filter { $0.device == ipad.settings.device }.map(\.data)
        XCTAssertEqual(fromIpad.count, 1)
        XCTAssertEqual(fromIpad.first?.object?.keys.sorted(), ["read"])
        XCTAssertEqual(fromIpad.first?.at("read")?.object?.keys.sorted(), ["301"])
    }

    /// Signed out, and someone else signs in on this iPhone: they get none
    /// of the last person's own things (AI chats only that person saw,
    /// stars, reading state), and those never go up as theirs. The same
    /// person signing in again keeps their copy.
    func testSomeoneElseSigningInHereGetsNoneOfTheLastPersonsOwnThings() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let url = try await start(server)
        defer { server.stop() }
        let phone = device(url)
        await until("sign-in screen") { phone.needsSignIn }
        phone.signIn(.invite(code: server.invite(member: 1), email: nil, newPassword: nil))
        await until("signed in as 1") { phone.canEdit && phone.mineOK && phone.me == 1 }
        phone.editLocal { d in
            var chats = d.at("extra.ai_chats")?.array ?? []
            chats.append(["id": 9001, "title": "only mine", "by": 1, "created": 1, "personal": true, "turns": []])
            d.set("extra.ai_chats", .array(chats))
            d.set("extra.starred", ["task:201"])
        }
        await until("kept on the server for 1") { server.minesTaken.contains { $0.data.serialized().contains("task:201") } }
        XCTAssertTrue(phone.aiChats.contains { $0.id == 9001 })

        // the same person again: their copy stays
        phone.signOut()
        await until("signed out") { phone.needsSignIn }
        phone.signIn(.invite(code: server.invite(member: 1), email: nil, newPassword: nil))
        await until("1 again") { phone.canEdit && phone.me == 1 && phone.mineOK }
        XCTAssertTrue(phone.aiChats.contains { $0.id == 9001 })
        XCTAssertEqual(phone.data?.at("extra.starred"), ["task:201"])

        // someone else
        phone.signOut()
        await until("signed out") { phone.needsSignIn }
        server.forgetMinesTaken()
        phone.signIn(.invite(code: server.invite(member: 3), email: nil, newPassword: nil))
        await until("3 in, with the team's copy") { phone.canEdit && phone.me == 3 && phone.mineOK && !phone.view.channels.isEmpty }
        try await Task.sleep(nanoseconds: 300_000_000)
        XCTAssertFalse(phone.aiChats.contains { $0.id == 9001 }, "1's own chat isn't shown to 3 as shared")
        XCTAssertNil(phone.data?.at("extra.ai_chats")?.array?.first { $0["id"]?.uint == 9001 })
        XCTAssertNotEqual(phone.data?.at("extra.starred"), ["task:201"])
        let sent = server.minesTaken.map { $0.data.serialized() }
        XCTAssertFalse(sent.contains { $0.contains("task:201") || $0.contains("9001") }, "1's state went up as 3's: \(sent)")
        XCTAssertEqual(phone.settings.copyOwner, 3)
    }

    /// On a server without sign-in, picking someone else by hand keeps the
    /// team's copy (the people to pick from are in it) but not the last
    /// person's own things.
    func testPickingSomeoneElseByHandDropsOnlyThePersonalPart() {
        let c = SyncClient(storage: storage(), tokens: MemoryTokenStore())
        c.setMe(1)
        c.setCopy(SampleWorkspace.make())
        c.editLocal { d in
            d.set("extra.ai_chats", [["id": 9001, "title": "only mine", "by": 1, "created": 1, "personal": true, "turns": []],
                                     ["id": 9002, "title": "shared", "by": 1, "created": 1, "turns": []]])
            d.set("extra.starred", ["task:201"])
            d.set("extra.mine_sync", ["starred": ["task:201": ["on": true, "at": 5]]])
            Edits.markRead(&d, channel: 301, ts: 4_000_000_000)
        }
        let members = c.view.members.count
        c.setMe(1)
        XCTAssertTrue(c.aiChats.contains { $0.id == 9001 }, "the same person: nothing goes")
        c.setMe(2)
        XCTAssertEqual(c.view.members.count, members, "the team's copy stays")
        XCTAssertEqual(c.data?.at("extra.ai_chats")?.array?.compactMap { $0["id"]?.uint }, [9002])
        XCTAssertNil(c.data?.at("extra.starred"))
        XCTAssertNil(c.data?.at("extra.mine_sync"))
        XCTAssertNotEqual(c.view.channels.first { $0.id == 301 }?.lastRead, 4_000_000_000)
        XCTAssertNil(c.syncMeta.stamps[9001], "left without a tombstone or stamps")
        XCTAssertNil(c.syncMeta.tombs[9001])
    }

    func testAnotherPersonsPersonalChatIsNeverListed() {
        let c = SyncClient(storage: storage(), tokens: MemoryTokenStore())
        c.setMe(2)
        var d = SampleWorkspace.make()
        d.set("extra.ai_chats", [["id": 1, "title": "1's own", "by": 1, "created": 1, "personal": true, "turns": []],
                                 ["id": 2, "title": "mine", "by": 2, "created": 1, "personal": true, "turns": []],
                                 ["id": 3, "title": "shared by 1", "by": 1, "created": 1, "turns": []]])
        c.setCopy(d)
        XCTAssertEqual(Set(c.aiChats.map(\.id)), [2, 3])
        XCTAssertNil(c.aiChat(1))
    }

    func testMarkUnreadHoldsAndNewerPartsPassAlong() {
        var mac = MineView(); mac.read[10] = 900
        let known = Mine.collect(mac, known: ["replies_seen": 0], now: 1000)
        var server: JSON = [:]
        Mine.merge(&server, known)
        mac.read[10] = 700
        Mine.merge(&server, Mine.collect(mac, known: known, now: 2000))
        var phone = MineView(); phone.read[10] = 900
        Mine.merge(&server, Mine.collect(phone, known: known, now: 3000))
        XCTAssertEqual(Mine.resolve(server).read[10], 700, "marked unread later: it holds")
        var d = SampleWorkspace.make()
        Edits.markRead(&d, channel: 301, ts: 5000)
        Mine.apply(Mine.resolve(server).withRead(301, 10), to: &d)
        XCTAssertEqual(WorkspaceView(d).channels.first { $0.id == 301 }?.lastRead, 10, "lower positions are taken too")
        // a part from a newer app goes round once and stops
        var s2: JSON = [:]
        Mine.merge(&s2, ["read": [:], "pins": ["a": 1]])
        XCTAssertEqual(s2["pins"], ["a": 1])
        let back = Mine.collect(Mine.resolve(s2), known: s2, now: 9000)
        XCTAssertEqual(Mine.sendable(back), s2)
        for p in Mine.split(back) { XCTAssertFalse(Mine.merge(&s2, p)) }
    }

    /// a_change_on_a_clock_that_is_behind_still_wins in crates/wb-sync/src/mine.rs.
    func testAChangeOnAClockThatIsBehindStillWins() {
        let fav = Mine.favKey(["List": 7])
        var phone = MineView()
        phone.read[10] = 900
        phone.inboxCleared = ["k"]
        phone.repliesRead = ["r"]
        phone.settings["muted_until"] = 5
        phone.aiChats = [3: ["id": 3, "title": "a"]]
        phone.favorites = [fav]
        phone.starred = ["task:5"]
        var server = Mine.collect(MineView(), known: ["replies_seen": 0], now: 1)
        let first = Mine.collect(phone, known: server, now: 5000)
        Mine.merge(&server, first)
        // this iPhone, its clock an hour behind, changes all of it
        let known = server
        var mac = Mine.resolve(known)
        mac.read[10] = 700
        mac.inboxCleared = []
        mac.inboxLater = ["k"]
        mac.repliesRead = []
        mac.settings["muted_until"] = 0
        mac.aiChats = [:]
        mac.favorites = []
        mac.starred = []
        let sent = Mine.collect(mac, known: known, now: 1000)
        XCTAssertEqual(sent.at("read.10.at"), 5001)
        Mine.merge(&server, Mine.changes(sent, known))
        let got = Mine.resolve(server)
        XCTAssertEqual(got.read[10], 700, "mark unread holds")
        XCTAssertEqual(got.inboxLater, ["k"])
        XCTAssertEqual(got.inboxCleared, [])
        XCTAssertEqual(got.repliesRead, [])
        XCTAssertEqual(got.settings["muted_until"], 0)
        XCTAssertEqual(got.aiChats ?? [:], [:])
        XCTAssertEqual(got.favorites, [])
        XCTAssertEqual(got.starred, [])
        // a clock that is ahead keeps its own time
        mac.read[10] = 800
        XCTAssertEqual(Mine.collect(mac, known: server, now: 9000).at("read.10.at"), 9000)
        // nothing agreed yet still stamps 0
        XCTAssertEqual(Mine.collect(mac, known: [:], now: 9000).at("read.10.at"), 0)
    }

    // MARK: favorites (the same cases as crates/wb-sync/src/mine.rs)

    func testFavoritesStarredOnTwoDevicesBothStayAndUnStarringHolds() {
        func fav(_ id: UInt64) -> String { Mine.favKey(["List": .id(id)]) }
        let agreed = Mine.collect(MineView(), known: ["replies_seen": 0], now: 1)
        var mac = MineView(); mac.favorites = [fav(7)]; mac.starred = ["task:5"]
        let macKnown = Mine.collect(mac, known: agreed, now: 1000)
        var phone = MineView(); phone.favorites = [fav(9)]; phone.starred = ["doc:3"]
        var phoneKnown = Mine.collect(phone, known: agreed, now: 1001)
        var server: JSON = [:]
        Mine.merge(&server, Mine.sendable(macKnown))
        Mine.merge(&server, Mine.sendable(phoneKnown))
        XCTAssertEqual(Mine.resolve(server).favorites, [fav(7), fav(9)], "in the order starred")
        XCTAssertEqual(Mine.resolve(server).starred, ["task:5", "doc:3"])
        // the phone takes it in
        Mine.merge(&phoneKnown, server)
        phone = Mine.resolve(phoneKnown)
        XCTAssertEqual(phone.favorites, [fav(7), fav(9)])
        // un-starred on the Mac later: gone, also for the phone that still has it
        mac.favorites = []
        let sent = Mine.collect(mac, known: macKnown, now: 2000)
        XCTAssertEqual(sent["favorites"]?[fav(7)], ["on": false, "at": 2000])
        Mine.merge(&server, Mine.sendable(sent))
        Mine.merge(&server, Mine.sendable(Mine.collect(phone, known: phoneKnown, now: 2500)))
        XCTAssertEqual(Mine.resolve(server).favorites, [fav(9)], "un-starring holds")
        // starred again later: back, at the end
        mac.favorites = [fav(7)]
        Mine.merge(&server, Mine.collect(mac, known: sent, now: 3000))
        XCTAssertEqual(Mine.resolve(server).favorites, [fav(9), fav(7)])
    }

    func testUpdatingADeviceNeverWipesAnotherDevicesFavorites() {
        var mac = MineView()
        mac.favorites = ["\"Home\"", "{\"Space\":1}"]
        mac.starred = ["task:1", "doc:2"]
        let first = Mine.collect(mac, known: ["replies_seen": 0], now: 1000)
        XCTAssertEqual(first.at("favorites.\"Home\".at"), 0, "had before")
        var server: JSON = [:]
        Mine.merge(&server, Mine.sendable(first))
        mac.starred = ["task:1"]
        Mine.merge(&server, Mine.sendable(Mine.collect(mac, known: first, now: 2000)))
        // the phone, still on the older version, kept what the server passed along
        var oldKnown: JSON = ["replies_seen": 0]
        oldKnown["favorites"] = server["favorites"]
        oldKnown["starred"] = server["starred"]
        var phone = MineView()
        phone.starred = ["doc:2", "wb:4"]
        // updated: what it has is stamped 0, what it lacks isn't taken away
        let sent = Mine.collect(phone, known: oldKnown, now: 3000)
        XCTAssertEqual(sent["starred"]?["wb:4"], ["on": true, "at": 0])
        XCTAssertEqual(sent["starred"]?["task:1"], server["starred"]?["task:1"])
        XCTAssertEqual(sent["favorites"]?["\"Home\""]?["on"], true)
        Mine.merge(&server, Mine.sendable(sent))
        XCTAssertEqual(Mine.resolve(server).favorites, ["\"Home\"", "{\"Space\":1}"], "the Mac's stay")
        XCTAssertEqual(Mine.resolve(server).starred, ["task:1", "wb:4"], "un-starred on the Mac holds")
        // from then on its own changes count
        var taken = sent
        Mine.merge(&taken, server)
        var later = Mine.resolve(taken)
        later.starred.removeAll { $0 == "task:1" }
        XCTAssertEqual(Mine.collect(later, known: taken, now: 4000)["starred"]?["task:1"], ["on": false, "at": 4000])
    }

    func testFavoritesOfAWorkspaceCopyAndTakenBackInOrder() {
        let data: JSON = ["favorites": ["Home", ["List": 7]], "extra": ["starred": ["form:2", "task:1"]]]
        let v = Mine.view(of: data)
        XCTAssertEqual(v.favorites, ["\"Home\"", "{\"List\":7}"])
        XCTAssertEqual(v.starred, ["form:2", "task:1"])
        XCTAssertEqual(Mine.inOrder(["c", "a", "b"], ["d", "b", "c", "e"]), ["c", "b", "d", "e"])
        // taken in: the ones here keep their order, new ones at the end,
        // one un-starred elsewhere goes
        var d = data
        var want = v
        want.favorites = ["{\"Space\":3}", "{\"List\":7}", "\"Home\""]
        want.starred = ["task:1", "doc:9"]
        Mine.apply(want, to: &d)
        XCTAssertEqual(d["favorites"], ["Home", ["List": 7], ["Space": 3]])
        XCTAssertEqual(Favorites.places(d), [.list(7), .space(3)])
        XCTAssertEqual(d.at("extra.starred"), ["task:1", "doc:9"])
    }

    /// My favorites never go to the team: the copy sent up leaves them out,
    /// and a fresh copy doesn't take whoever's the server has.
    func testFavoritesStayOutOfTheTeamsCopy() {
        var d = SampleWorkspace.make()
        Favorites.toggle(&d, .list(7))
        Favorites.toggleStar(&d, "task:1")
        let out = Sync.outgoing(d)
        XCTAssertEqual(out["favorites"], [])
        XCTAssertNil(out.at("extra.starred"))
    }

    /// Starred on the phone: on my iPad too; un-starred on the iPad: off on
    /// the phone, and nobody else's favorites change.
    func testMyFavoritesGoBetweenMyDevices() async throws {
        var snap = SampleWorkspace.make()
        snap["favorites"] = [["Space": 999]]
        let server = FakeServer(snapshot: snap, requireSignIn: true)
        let url = try await start(server)
        defer { server.stop() }
        let phone = device(url)
        await until("sign-in screen") { phone.needsSignIn }
        phone.signIn(.invite(code: server.invite(member: 1), email: nil, newPassword: nil))
        let ipad = device(url)
        await until("sign-in screen") { ipad.needsSignIn }
        ipad.signIn(.invite(code: server.invite(member: 1), email: nil, newPassword: nil))
        await until("both signed in as me") { phone.canEdit && ipad.canEdit && phone.mineOK && ipad.mineOK }
        XCTAssertEqual(phone.data?["favorites"], [], "not whoever's copy the server has")

        let list: UInt64 = 111 // Website
        phone.editLocal { d in
            Favorites.toggle(&d, .list(list))
            Favorites.toggleStar(&d, Favorites.taskKey(5))
        }
        await until("the iPad takes them") {
            ipad.data.map { Favorites.places($0) == [.list(list)] && Favorites.starred($0) == ["task:5"] } == true
        }
        ipad.editLocal { d in
            Favorites.toggle(&d, .list(list))
            Favorites.toggleStar(&d, Favorites.docKey(3))
        }
        await until("the phone takes them back") {
            phone.data.map { Favorites.places($0).isEmpty && Favorites.starred($0) == ["task:5", "doc:3"] } == true
        }
        // never part of the team's copy
        XCTAssertEqual(Sync.outgoing(phone.data!)["favorites"], [])
        XCTAssertNil(Sync.outgoing(phone.data!).at("extra.starred"))
    }

    func testChangesOnBothDevicesBothStayAndTiesKeepTheFirst() {
        var a = MineView(); a.inboxCleared = ["x"]; a.settings["muted_until"] = 0
        var b = MineView(); b.inboxLater = ["y"]; b.settings["muted_until"] = 99
        var server: JSON = [:]
        Mine.merge(&server, Mine.collect(a, known: ["replies_seen": 0], now: 1000))
        Mine.merge(&server, Mine.collect(b, known: ["replies_seen": 0], now: 1000))
        let r = Mine.resolve(server)
        XCTAssertEqual(r.inboxCleared, ["x"])
        XCTAssertEqual(r.inboxLater, ["y"])
        XCTAssertEqual(r.settings["muted_until"], 0, "a tie keeps the one already there")
    }

    func testTheMacsNotifyShapeRoundTrips() {
        var p = NotifyPrefs()
        p.direct = false
        p.taskChanges = false
        p.dueTime = "08:30"
        p.meetingMinutes = 5
        p.badge = false
        p.channelDefault = "all"
        p.channelModes = [301: "nothing"]
        p.keywords = "deploy, 배포"
        p.mutedUntil = 42
        // what only the Mac has stays
        let mac: JSON = ["desktop": false, "chat": true, "fired": ["x"]]
        let n = p.mac(base: mac)
        XCTAssertEqual(n["desktop"], false)
        XCTAssertEqual(n["dock_badge"], false)
        XCTAssertEqual(n["task_changes"], false)
        XCTAssertEqual(n["channel_modes"], [[301, "nothing"]])
        XCTAssertEqual(NotifyPrefs(mac: n, mutedUntil: 42), p)
    }

    func testTheIconCountsLikeTheMacsDock() {
        var d = SampleWorkspace.make()
        Edits.sendReply(&d, channel: 302, to: 321, text: "agreed", me: 2, id: 901, ts: 103) // my message's thread
        let view = WorkspaceView(d)
        let before = Notify.badge(d, view: view, me: 1)
        Edits.markThreadRead(&d, channel: 302, parent: 321, me: 1)
        XCTAssertEqual(d.at("extra.replies_read"), ["chat:302:901"])
        XCTAssertEqual(Notify.badge(d, view: WorkspaceView(d), me: 1), before - 1, "a reply read in its thread no longer counts")
        // my due reminders count, as on the Mac, unless its choice is off
        d.set("extra.reminders", [["id": 1, "text": "call", "due_ts": 10, "owner": 1]])
        XCTAssertEqual(Notify.badge(d, view: WorkspaceView(d), me: 1, now: 20), before)
        d.set("extra.notify.reminders", false)
        XCTAssertEqual(Notify.badge(d, view: WorkspaceView(d), me: 1, now: 20), before - 1)
    }

    /// The same rule as the Mac's the_dock_count_adds_channels_set_to_every_message
    /// and a_mention_in_a_channel_set_to_every_message_counts_once_on_the_dock.
    func testTheIconCountsChannelsSetToEveryMessage() {
        // after everything in the sample
        let t: Int64 = 4_000_000_000
        var d = settingLastRead(SampleWorkspace.make(), channel: 301, t)
        let count = { (d: JSON) in Notify.badge(d, view: WorkspaceView(d), me: 1, now: 20) }
        d.set("extra.notify", NotifyPrefs().mac(base: nil))
        let before = count(d)
        // what GitHub posted for me, and a teammate's message
        Edits.sendMessage(&d, channel: 301, text: "Pull request opened", me: 1, id: 900, ts: t + 1)
        d = settingMessage(d, channel: 301, id: 900) { $0["bot"] = "GitHub" }
        Edits.sendMessage(&d, channel: 301, text: "Looks good", me: 2, id: 901, ts: t + 2)
        d = settingLastRead(d, channel: 301, t)
        XCTAssertEqual(count(d), before, "mentions only: not told, not counted")
        var p = NotifyPrefs()
        p.setChannelMode(301, "all")
        d.set("extra.notify", p.mac(base: nil))
        XCTAssertEqual(count(d), before + 2)
        // an @mention is an Inbox row and an unread message: once
        Edits.sendMessage(&d, channel: 301, text: "@Jamie Park please look", me: 2, id: 902, ts: t + 3)
        d = settingLastRead(d, channel: 301, t)
        XCTAssertEqual(count(d), before + 3)
        // the channel's copy of a thread reply isn't announced
        Edits.sendMessage(&d, channel: 301, text: "also here", me: 2, id: 903, ts: t + 4)
        d = settingMessage(settingLastRead(d, channel: 301, t), channel: 301, id: 903) { $0["thread_of"] = .id(900) }
        XCTAssertEqual(count(d), before + 3)
        // the Mac's "Unread chat count" off: only the mention, in the Inbox
        d.set("extra.notify.chat", false)
        XCTAssertEqual(count(d), before + 1)
        d.set("extra.notify.chat", true)
        d = settingLastRead(d, channel: 301, t + 10)
        XCTAssertEqual(count(d), before + 1, "read: the Inbox row is left")
    }

    private func settingChannel(_ d: JSON, _ id: UInt64, _ change: (inout JSON) -> Void) -> JSON {
        var d = d
        var cs = d["channels"]?.array ?? []
        for i in cs.indices where cs[i]["id"]?.uint == id { change(&cs[i]) }
        d["channels"] = .array(cs)
        return d
    }

    private func settingLastRead(_ d: JSON, channel: UInt64, _ ts: Int64) -> JSON {
        settingChannel(d, channel) { $0["last_read"] = .int(ts) }
    }

    private func settingMessage(_ d: JSON, channel: UInt64, id: UInt64, _ change: (inout JSON) -> Void) -> JSON {
        settingChannel(d, channel) { c in
            var ms = c["messages"]?.array ?? []
            for i in ms.indices where ms[i]["id"]?.uint == id { change(&ms[i]) }
            c["messages"] = .array(ms)
        }
    }

    func testMyOtherDeviceGetsWhatIReadClearAndChoose() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let url = "ws://127.0.0.1:\(try await server.start(port: 0))"
        defer { server.stop() }
        let phone = device(url)
        await until("sign-in screen") { phone.needsSignIn }
        phone.signIn(.invite(code: server.invite(member: 1), email: nil, newPassword: nil))
        let ipad = device(url)
        await until("sign-in screen") { ipad.needsSignIn }
        ipad.signIn(.invite(code: server.invite(member: 1), email: nil, newPassword: nil))
        await until("both signed in as me") { phone.canEdit && ipad.canEdit && phone.mineOK && ipad.mineOK }

        // on the phone: clear a row, read #general, choose fewer notifications
        phone.editLocal { d in
            Inbox.move(&d, keys: ["201:100:2"], to: .cleared)
            Edits.markRead(&d, channel: 301, ts: 4_000_000_000)
        }
        var p = NotifyPrefs()
        p.direct = false
        p.mutedUntil = 4_000_000_000
        phone.setNotifyPrefs(p)
        await until("the other device takes it") {
            ipad.data?.at("extra.inbox_cleared") == ["201:100:2"]
                && ipad.view.channels.first { $0.id == 301 }?.lastRead == 4_000_000_000
                && ipad.syncedNotifyPrefs == p
        }

        // on the other one: open a thread, put the row back
        ipad.markThreadRead(channel: 302, parent: 321)
        ipad.editLocal { Inbox.move(&$0, keys: ["201:100:2"], to: nil) }
        await until("the phone takes it back") {
            phone.data?.at("extra.inbox_cleared") == []
        }
        // never part of the team's copy
        XCTAssertFalse(Sync.shared.contains("extra.mine_sync"))
        XCTAssertNil(Sync.outgoing(phone.data!).at("extra.mine_sync"))
    }

    /// Read on the Mac while the phone wasn't connected: the server's quiet
    /// push (read_payload in server/src/push.rs) is taken in as a
    /// `mine_part` is, only for its own workspace, and the next connection
    /// agrees with it.
    func testAQuietPushBringsWhatIReadOnTheMac() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let url = try await start(server)
        defer { server.stop() }
        let phone = device(url)
        await until("sign-in screen") { phone.needsSignIn }
        phone.signIn(.invite(code: server.invite(member: 1), email: nil, newPassword: nil))
        await until("signed in, state kept") { phone.canEdit && phone.mineOK }
        phone.disconnect()
        await until("away") { !phone.state.isConnected }
        let before = phone.view.channels.first { $0.id == 301 }!.lastRead

        let part: JSON = ["read": ["301": ["ts": 4_000_000_000, "at": 1_800_000_000_000]]]
        XCTAssertFalse(phone.takeReadElsewhere(part, workspace: "another"), "another workspace's")
        XCTAssertEqual(phone.view.channels.first { $0.id == 301 }?.lastRead, before)
        var updated = false
        phone.onUpdate = { updated = true }
        XCTAssertTrue(phone.takeReadElsewhere(part, workspace: phone.pushKey))
        XCTAssertEqual(phone.view.channels.first { $0.id == 301 }?.lastRead, 4_000_000_000)
        XCTAssertTrue(updated, "the icon's number is worked out again")
        XCTAssertFalse(phone.mineOK, "a push isn't the server saying it keeps my state")
        XCTAssertEqual(phone.data?.at("extra.mine_sync.read.301.ts"), 4_000_000_000)
    }
}

extension MineView {
    func withRead(_ channel: UInt64, _ ts: Int64) -> MineView { var v = self; v.read[channel] = ts; return v }
}
