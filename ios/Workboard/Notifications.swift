// Notifications for new messages.
//
// Local: when a message or reply from someone else arrives over the
// connection and the person is not looking at that conversation, a
// notification is shown (also briefly in the background, while iOS keeps the
// connection alive).
//
// Remote (APNs): after permission is given the app registers for remote
// notifications and sends the device token to the server (`push_token`).
// The server sends them once its apns.json is set up (server/src/push.rs);
// the app needs a signed build with the aps-environment entitlement (Config/Workboard.entitlements); see docs/ios-design.md.
// The payload the app understands:
//   {"aps": {"alert": {"title": "...", "body": "..."}, "thread-id": "ch-301"},
//    "channel": 301, "parent": 311}
// ("parent" only for thread replies). Tapping it opens the conversation.
// The server also pushes huddles, reactions to my messages, task news
// (assigned, comments, mentions, changes), form answers, people joining and
// goal milestones, in the phone's language (NotifyPrefs.forServer sends
// which ones this phone wants and "lang"). Those carry "kind" and "target"
// ("task:12", "chat:301", "chat:301:311", "people" or "goal:7"; PushTarget):
// a tap opens the task, conversation or goal; "people" has no screen of its
// own, so it only opens the app.
// Every workspace kept on this iPhone stays registered, and the server adds
// "ws" (this iPhone's name for the workspace, SyncClient.pushKey): a push from
// a workspace that isn't open always shows, and tapping it switches to that
// workspace first.
//
// Read elsewhere: a message's notification also carries its "id" and "ts",
// and once that message is read (here or on my Mac) it is taken away
// (`clearRead`). While the app isn't connected the server sends a quiet push
// when I read on another device ({"aps": {"content-available": 1}, "mine":
// what changed, "ws"}; the remote-notification background mode in
// Config/Info.plist): iOS wakes the app for a moment, it takes that in, and
// the icon's number and the notifications follow without opening it.
//
// Like Slack's: a message's notification (the server's push and the app's
// own) shows the sender's profile photo with their name on top and, for a
// channel, "#general" under it (MessageNotification; the push goes through
// the notification extension, ios/WorkboardNotifications). The photos come
// from the small copies the app keeps for its extensions (AvatarBridge).

import SwiftUI
import UIKit
import UserNotifications
import WorkboardKit

final class AppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    /// Set by the app once its state exists.
    @MainActor var onDeviceToken: (String) -> Void = { _ in }
    /// A tapped notification: where it goes, and its "ws".
    @MainActor var onOpen: ((PushTarget, String?) -> Void)?
    @MainActor var currentChannel: () -> UInt64? = { nil }
    /// Whether a notification's "ws" is for a workspace that isn't open.
    @MainActor var otherWorkspace: (String?) -> Bool = { _ in false }
    /// A tap that arrived before the app was ready (taken by `wire`).
    @MainActor var pendingOpen: (PushTarget, String?)?
    /// Takes in a quiet push (what I read on my other devices, its "ws");
    /// true when something changed. Set when the app starts (before any
    /// screen: iOS may start the app in the background for the push).
    @MainActor static var quietPush: (JSON, String?) async -> Bool = { _, _ in false }

    func application(_ application: UIApplication, didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        UNUserNotificationCenter.current().delegate = self
        CrashWatch.shared.start()
        return true
    }

    /// Upright on the iPhone, except while a huddle's shared screen is open
    /// full screen (ScreenOrientation in CallView.swift).
    func application(_ application: UIApplication, supportedInterfaceOrientationsFor window: UIWindow?) -> UIInterfaceOrientationMask {
        MainActor.assumeIsolated { ScreenOrientation.allowed }
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        let hex = deviceToken.map { String(format: "%02x", $0) }.joined()
        MainActor.assumeIsolated { onDeviceToken(hex) }
    }

    func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
        // expected in the simulator and in unsigned builds (no aps-environment entitlement)
        print("remote notifications not available: \(error.localizedDescription)")
    }

    /// A quiet push (no banner): what I read on my other devices while this
    /// iPhone wasn't connected.
    nonisolated func application(_ application: UIApplication, didReceiveRemoteNotification userInfo: [AnyHashable: Any], fetchCompletionHandler completionHandler: @escaping (UIBackgroundFetchResult) -> Void) {
        guard let part = Notifier.json(userInfo["mine"]) else {
            completionHandler(.noData)
            return
        }
        let ws = userInfo["ws"] as? String
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                Task { @MainActor in
                    let changed = await AppDelegate.quietPush(part, ws)
                    completionHandler(changed ? .newData : .noData)
                }
            }
        }
    }

    // The completion-handler forms, with the handler called on the main
    // thread. The `async` forms return on a background thread, and after a
    // tap that brought the app forward UIKit then updates its snapshot off
    // the main thread and stops the app (tapping a notification while the
    // app was in the background or not running crashed it).

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification, withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void) {
        let info = notification.request.content.userInfo
        let ch = Notifier.channel(in: info)
        let ws = info["ws"] as? String
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                let current = self.currentChannel()
                let active = UIApplication.shared.applicationState == .active
                // the same channel number in another workspace is another conversation
                if let ch, ch == current, active, !self.otherWorkspace(ws) {
                    completionHandler([])
                } else {
                    completionHandler([.banner, .list, .sound])
                }
            }
        }
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse, withCompletionHandler completionHandler: @escaping () -> Void) {
        let info = response.notification.request.content.userInfo
        let target = PushTarget(target: info["target"] as? String, task: Notifier.number(info["task"]),
                                channel: Notifier.channel(in: info), parent: Notifier.number(info["parent"]))
        let ws = info["ws"] as? String
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                // still opens the app, and the workspace a push came from
                if let open = self.onOpen {
                    open(target, ws)
                } else {
                    self.pendingOpen = (target, ws)
                }
            }
            completionHandler()
        }
    }
}

@MainActor
@Observable
final class Notifier {
    enum Permission { case unknown, allowed, denied }
    private(set) var permission: Permission = .unknown
    /// The conversation whose huddle this phone is in (CallManager), set by
    /// the app: a huddle I'm in makes no notification.
    @ObservationIgnored var huddleHere: () -> UInt64? = { nil }

    func refresh() async {
        let s = await UNUserNotificationCenter.current().notificationSettings()
        switch s.authorizationStatus {
        case .authorized, .provisional, .ephemeral: permission = .allowed
        case .denied: permission = .denied
        default: permission = .unknown
        }
        if permission == .allowed { UIApplication.shared.registerForRemoteNotifications() }
    }

    /// Ask once (the "Turn on" buttons); afterwards Settings is the only way.
    func requestPermission() async {
        let ok = (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge])) ?? false
        permission = ok ? .allowed : .denied
        if ok { UIApplication.shared.registerForRemoteNotifications() }
    }

    // MARK: choices (each person's own, the same on their Mac and iPhone)

    var prefs: NotifyPrefs = Notifier.loadPrefs() {
        didSet {
            if let d = try? JSONEncoder().encode(prefs) { UserDefaults.standard.set(d, forKey: "notifyPrefs") }
            // kept with the workspace, so my other devices take them too
            if !adopting, prefs != oldValue { client?.setNotifyPrefs(prefs) }
            // the server's pushes follow them too
            client?.setPushPrefs(prefs.forServer)
        }
    }
    /// Taking the choices made on another device (not a change made here).
    @ObservationIgnored private var adopting = false

    /// The connection the choices go to (set by `scan`).
    @ObservationIgnored private weak var client: SyncClient?

    static func loadPrefs() -> NotifyPrefs {
        guard let d = UserDefaults.standard.data(forKey: "notifyPrefs"), let p = try? JSONDecoder().decode(NotifyPrefs.self, from: d) else { return NotifyPrefs() }
        return p
    }

    /// Keys already told (or that existed at the first look) in this run,
    /// each workspace's apart.
    @ObservationIgnored private var told = Notify.Told()

    /// A scan asked for and not run yet (see `scanSoon`).
    @ObservationIgnored private var pendingScan: Task<Void, Never>?

    /// After the team's changes came in: scan a moment later, once for a
    /// burst of updates (each scan looks over the whole workspace). A
    /// welcome's changes (catching up) are scanned at once, so they aren't
    /// taken for news when a later update comes in the same moment.
    func scanSoon(client: SyncClient, nav: Nav) {
        pendingScan?.cancel()
        if client.catchingUp {
            pendingScan = nil
            scan(client: client, nav: nav)
            return
        }
        pendingScan = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 300_000_000)
            guard !Task.isCancelled else { return }
            // the Inbox is worked out off the main thread first, so the
            // scan finds it ready
            if let me = client.me { await client.inboxItemsInBackground(me: me) }
            guard let self, !Task.isCancelled else { return }
            self.pendingScan = nil
            self.scan(client: client, nav: nav)
        }
    }

    /// After the team's changes came in (notify_scan): tell what is new, keep
    /// the icon's number and the clock notices up to date.
    func scan(client: SyncClient, nav: Nav) {
        self.client = client
        // signed out (or signed out by the server): nothing of the account
        // that was here stays on the icon, the widgets or the clock
        if client.needsSignIn || client.me == nil { return signedOut() }
        // choices made on my other devices (my Mac) come with the workspace
        if let synced = client.syncedNotifyPrefs {
            if synced != prefs {
                adopting = true
                prefs = synced
                adopting = false
            }
        } else if client.keepsMine, prefs != NotifyPrefs() {
            // choices made here before they were kept in step, and no other
            // device of mine has any yet: they go to my other devices
            client.setNotifyPrefs(prefs)
        }
        client.setPushPrefs(prefs.forServer)
        guard let data = client.data, let me = client.me else { return }
        let manager = ["owner", "admin"].contains(client.settings.role ?? "")
        // worked out once for both lists and the icon's number
        let inbox = client.inboxItems(me: me)
        // only the last day can be news (Notify.fresh); the list of
        // everything needs only its keys
        let now = nowTs()
        let since = now - Notify.freshSecs
        let found = Notify.candidates(data, prefs: prefs, me: me, manager: manager, inbox: inbox, since: since)
        let all = Notify.candidates(data, prefs: .everything, me: me, manager: manager, inbox: inbox, everyTask: true, since: since, keysOnly: true).map(\.key)
        var fresh = told.fresh(found, all: all, workspace: client.pushKey, now: now)
        // a huddle I'm in already (here or on my Mac) doesn't ring
        fresh = Notify.withoutJoinedCalls(fresh, calls: client.calls, me: me, here: huddleHere())
        let active = UIApplication.shared.applicationState == .active
        fresh.removeAll { active && visible($0.target, nav: nav) }
        // back after being away (opened, brought forward, reconnected): what
        // happened meanwhile shows as unread and in the Inbox, and the server
        // pushed it already; only a call still rings, unless the server
        // pushed that too
        if client.catchingUp {
            let calls = fresh.filter { $0.kind == .huddle }
            if !calls.isEmpty {
                let view = client.view
                Task {
                    let shown = await self.shown()
                    self.deliver(Notify.callsNotPushed(calls, shown: shown), view: view, workspace: client.pushKey)
                }
            }
        } else {
            deliver(fresh, view: client.view, workspace: client.pushKey)
        }
        updateBadge(data, view: client.view, me: me, inbox: inbox)
        WidgetBridge.update(client: client, inbox: inbox)
        AvatarBridge.update(client: client)
        Task { await clearRead(data, me: me) }
        scheduleClock(client: client)
    }

    /// Signed out: the widgets show "sign in", the icon has no number and
    /// the clock notices (tasks due, meetings, goals) are taken away.
    func signedOut() {
        WidgetBridge.clear()
        UNUserNotificationCenter.current().setBadgeCount(0)
        guard scheduledClock != [] else { return }
        scheduledClock = []
        UNUserNotificationCenter.current().getPendingNotificationRequests { reqs in
            let old = reqs.map(\.identifier).filter { $0.hasPrefix("clock-") }
            UNUserNotificationCenter.current().removePendingNotificationRequests(withIdentifiers: old)
        }
    }

    /// My reading state changed while the app is in the background (a quiet
    /// push): the icon's number and the notifications follow.
    func settle(client: SyncClient) async {
        guard !client.needsSignIn, let data = client.data, let me = client.me else { return }
        let inbox = client.inboxItems(me: me)
        updateBadge(data, view: client.view, me: me, inbox: inbox)
        WidgetBridge.update(client: client, inbox: inbox)
        await clearRead(data, me: me)
    }

    /// Take away the notifications of what I have read, here or on my other
    /// devices (Notify.readOnes).
    func clearRead(_ data: JSON, me: UInt64) async {
        let gone = Notify.readOnes(await shown(), data: data, me: me)
        if !gone.isEmpty { UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: gone) }
    }

    /// The notifications in Notification Center, as Notify looks at them.
    func shown() async -> [Notify.Shown] {
        await UNUserNotificationCenter.current().deliveredNotifications().map { n in
            let info = n.request.content.userInfo
            return Notify.Shown(
                id: n.request.identifier,
                channel: Notifier.channel(in: info),
                message: Notifier.number(info["id"]),
                thread: Notifier.number(info["parent"]),
                ts: Notifier.number(info["ts"]).map { Int64(clamping: $0) },
                shownAt: Int64(n.date.timeIntervalSince1970),
                kind: info["kind"] as? String,
                target: info["target"] as? String)
        }
    }

    /// The conversation or task already on screen needs no notification.
    func visible(_ t: Note.Target, nav: Nav) -> Bool {
        switch t {
        case .channel(let c, _): return nav.currentChannel == c
        case .task(let id): return nav.currentTask == id
        case .board(let b, _): return nav.path.last == .whiteboard(b)
        case .doc(let d, _): return nav.path.last == .doc(d)
        case .people: return false
        }
    }

    func deliver(_ notes: [Note], view: WorkspaceView, workspace: String) {
        guard permission == .allowed, !notes.isEmpty, !prefs.muted(now: nowTs()) else { return }
        if notes.count > Notify.burst {
            // huddles still ring on their own; the rest as one summary
            let calls = notes.filter { $0.kind == .huddle }
            let rest = notes.filter { $0.kind != .huddle }
            calls.forEach { post($0, view: view, workspace: workspace) }
            if !rest.isEmpty {
                post(key: "burst-\(nowTs())", title: String(localized: "\(rest.count) new notifications"),
                     body: rest.prefix(3).map(summaryLine).joined(separator: "\n"), info: [:])
            }
        } else {
            notes.forEach { post($0, view: view, workspace: workspace) }
        }
    }

    /// One line of a summary: who and what they said, not just who.
    func summaryLine(_ n: Note) -> String {
        let b = body(n)
        return b.isEmpty ? title(n) : "\(title(n)): \(b.count > 60 ? String(b.prefix(60)) + "…" : b)"
    }

    /// The note's title in the phone's language (the Mac's words).
    func title(_ n: Note) -> String {
        switch n.kind {
        case .direct: return n.who
        case .channel: return String(localized: "\(n.who) in \(n.subject)")
        case .huddle: return String(localized: "\(n.who) started a huddle")
        case .reaction: return String(localized: "\(n.who) reacted \(n.subject) to your message")
        case .mention: return String(localized: "\(n.who) mentioned you in \(n.subject)")
        case .keyword: return String(localized: "\(n.who) said \"\(n.word)\" in \(n.subject)")
        case .reply: return String(localized: "\(n.who) replied in \(n.subject)")
        case .boardReply:
            let board = n.subject.isEmpty ? String(localized: "Untitled whiteboard") : n.subject
            return String(localized: "\(n.who) replied to your comment on \(board)")
        case .docComment:
            let doc = n.subject.isEmpty ? String(localized: "Untitled") : n.subject
            return String(localized: "\(n.who) commented on \(doc)")
        case .docReply:
            let doc = n.subject.isEmpty ? String(localized: "Untitled") : n.subject
            return String(localized: "\(n.who) replied to a comment on \(doc)")
        case .assigned: return String(localized: "\(n.who) assigned you a task")
        case .comment: return String(localized: "\(n.who) commented on \(n.subject)")
        case .taskChange: return n.title
        case .form: return String(localized: "New answer to \(n.subject)")
        case .member: return String(localized: "\(n.who) joined \(n.subject)")
        }
    }

    func body(_ n: Note) -> String {
        switch n.kind {
        case .taskChange: return History.line(who: n.who, text: n.subject)
        case .huddle: return n.subject.isEmpty ? String(localized: "Join from the conversation") : String(localized: "Join in \(n.subject)")
        case .member: return String(localized: "Say hello in a direct message")
        default:
            switch n.body {
            case "Sent a photo": return String(localized: "Sent a photo")
            case "Sent a video": return String(localized: "Sent a video")
            case "Sent photos and videos": return String(localized: "Sent photos and videos")
            case "Sent a file": return String(localized: "Sent a file")
            case "Sent a voice message": return String(localized: "Sent a voice message")
            default: return n.body
            }
        }
    }

    func post(_ n: Note, view: WorkspaceView, workspace: String) {
        var info: [String: Any] = [:]
        switch n.target {
        case .channel(let c, let thread):
            info["channel"] = c
            if let thread { info["parent"] = thread }
            // which message, and when: it goes away once that is read
            // (clearRead), as the server's pushes do
            if n.key.hasPrefix("chat:"), let id = n.key.split(separator: ":").last.flatMap({ UInt64($0) }) { info["id"] = id }
            if let ts = n.ts { info["ts"] = ts }
        case .task(let id): info["task"] = id
        case .board(let b, let c): info["target"] = "wb:\(b):\(c)"
        case .doc(let d, let c): info["target"] = DocComments.target(doc: d, root: c)
        case .people: break
        }
        post(key: n.key, title: title(n), body: body(n), info: info, thread: n.target, from: sender(n, view: view, workspace: workspace))
    }

    /// Who a message's note is from, for showing it as Slack does (their
    /// photo, the channel under their name); nil for anything else.
    func sender(_ n: Note, view: WorkspaceView, workspace: String) -> MessageSender? {
        guard [.direct, .channel, .keyword, .mention, .reply].contains(n.kind), case .channel(let c, _) = n.target, !n.who.isEmpty else { return nil }
        let photo = n.icon == .workboard ? view.botIcon?.file : n.author.flatMap { view.member($0)?.photo?.file }
        return MessageSender(member: n.author, name: n.who, photo: photo,
                             place: n.place, channel: c, workspace: workspace, icon: n.icon)
    }

    func post(key: String, title: String, body: String, info: [String: Any], thread: Note.Target? = nil, from sender: MessageSender? = nil) {
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        if prefs.sound { content.sound = .default }
        if case .channel(let c, _)? = thread { content.threadIdentifier = "ch-\(c)" }
        content.userInfo = info
        guard let sender else {
            UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: key, content: content, trigger: nil))
            return
        }
        Task {
            let styled = await MessageNotification.styled(content, from: sender)
            try? await UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: key, content: styled, trigger: nil))
        }
    }

    func updateBadge(_ data: JSON, view: WorkspaceView, me: UInt64, inbox: [InboxItem]) {
        // none while muted, like the Mac's Dock (dock_count)
        // pausing notifications leaves the count
        let n = prefs.badge ? Notify.badge(data, view: view, me: me, inbox: inbox) : 0
        UNUserNotificationCenter.current().setBadgeCount(n)
    }

    // MARK: the clock: tasks due, meetings about to start, goals due

    /// Notify.dueSummary in the phone's language.
    static func dueText(_ view: WorkspaceView, me: UInt64, day: String) -> String? {
        let mine = view.myTasks(me: me)
        let today = mine.filter { $0.due == day }.count
        let late = mine.filter { ($0.due ?? "9999") < day }.count
        switch (today, late) {
        case (0, 0): return nil
        case (1, 0): return String(localized: "1 task is due today")
        case (let d, 0): return String(localized: "\(d) tasks are due today")
        case (0, 1): return String(localized: "1 overdue task")
        case (0, let l): return String(localized: "\(l) overdue tasks")
        case (let d, let l): return String(localized: "\(d) due today, \(l) overdue")
        }
    }

    /// One clock notice to schedule.
    struct ClockNote: Equatable {
        let id: String
        let title: String
        let body: String
        let when: Date
    }

    /// The clock notices last scheduled (nil: none yet in this run).
    @ObservationIgnored private var scheduledClock: [ClockNote]?

    /// Schedule the clock notices again, but only when they changed: after
    /// most updates (a message) they are the same, and taking them all away
    /// and adding them back each time was work for nothing.
    func scheduleClock(client: SyncClient) {
        let notes = clockNotes(client: client)
        guard notes != scheduledClock else { return }
        scheduledClock = notes
        let sound = prefs.sound
        // taken away and added in one go, after the list of what is pending
        // comes back (adding first could see the new ones taken away)
        UNUserNotificationCenter.current().getPendingNotificationRequests { reqs in
            let center = UNUserNotificationCenter.current()
            let old = reqs.map(\.identifier).filter { $0.hasPrefix("clock-") }
            center.removePendingNotificationRequests(withIdentifiers: old)
            let cal = Calendar.current
            for n in notes {
                let c = UNMutableNotificationContent()
                c.title = n.title
                c.body = n.body
                if sound { c.sound = .default }
                let trig = UNCalendarNotificationTrigger(dateMatching: cal.dateComponents([.year, .month, .day, .hour, .minute], from: n.when), repeats: false)
                center.add(UNNotificationRequest(identifier: "clock-" + n.id, content: c, trigger: trig))
            }
        }
    }

    func clockNotes(client: SyncClient) -> [ClockNote] {
        guard permission == .allowed, let data = client.data, let me = client.me else { return [] }
        var out: [ClockNote] = []
        let view = client.view
        let cal = Calendar.current
        let now = Date()
        let parts = prefs.dueTime.split(separator: ":").compactMap { Int($0) }
        func at(_ day: Date, _ h: Int, _ m: Int) -> Date? { cal.date(bySettingHour: h, minute: m, second: 0, of: day) }
        func add(_ id: String, _ title: String, _ body: String, _ when: Date) {
            guard when > now, !prefs.muted(now: Int64(when.timeIntervalSince1970)) else { return }
            out.append(ClockNote(id: id, title: title, body: body, when: when))
        }
        // my tasks due today and overdue, once a day at the chosen time (the next two days)
        if prefs.due, parts.count == 2 {
            for offset in 0..<2 {
                guard let day = cal.date(byAdding: .day, value: offset, to: now), let when = at(day, parts[0], parts[1]),
                      let text = Self.dueText(view, me: me, day: dayString(day)) else { continue }
                add("due-\(dayString(day))", text, String(localized: "Open Home to see them."), when)
            }
        }
        // meetings I attend, a few minutes before
        if prefs.meetings {
            for m in view.meetings(data) where m.attendees.contains(me) {
                guard let start = DayFormat.date(day: m.date, time: m.time), start > now, start < now.addingTimeInterval(7 * 86400) else { continue }
                add("meeting-\(m.id)", m.title, String(localized: "Starts in \(prefs.meetingMinutes) minutes"), start.addingTimeInterval(-Double(prefs.meetingMinutes) * 60))
            }
        }
        // my goals due today, at the chosen time
        if prefs.goals, parts.count == 2 {
            for g in view.goals(data) where g.owner == me {
                guard let due = g.due, let day = DayFormat.date(fromDay: due), let when = at(day, parts[0], parts[1]) else { continue }
                add("goal-\(g.id)", String(localized: "Goal due today"), g.name, when)
            }
        }
        return out
    }

    nonisolated static func channel(in info: [AnyHashable: Any]) -> UInt64? { number(info["channel"]) }

    /// A part of a push's payload (a dictionary) as JSON.
    nonisolated static func json(_ v: Any?) -> JSON? {
        guard let v, v is [String: Any] || v is NSDictionary,
              let d = try? JSONSerialization.data(withJSONObject: v) else { return nil }
        return try? JSON(parsing: d)
    }

    nonisolated static func number(_ v: Any?) -> UInt64? {
        if let n = v as? NSNumber { return n.uint64Value }
        if let s = v as? String { return UInt64(s) }
        return nil
    }
}
