import PhotosUI
import SwiftUI
import WorkboardKit

/// Chat: unread conversations first, then channels and direct messages,
/// each in a card, then Apps on a team server (AppsViews.swift). The "+"
/// starts a direct message.
struct ChatListView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Notifier.self) private var notifier
    @State private var newChannel = false
    @State private var newDM = false
    @State private var showDrafts = false
    @State private var showScheduled = false
    @State private var addApps = false

    var body: some View {
        let me = client.me ?? 0
        let v = client.view
        let all = v.visibleChannels(me: me)
        let quiet = { (c: ChannelView) in c.kind == .channel && notifier.prefs.channelMode(c.id) == "nothing" }
        let isUnread = { (c: ChannelView) in !quiet(c) && c.unread(me: me) > 0 }
        let byLast = { (a: ChannelView, b: ChannelView) in (a.messages.last?.ts ?? 0) > (b.messages.last?.ts ?? 0) }
        let unread = all.filter(isUnread).sorted(by: byLast)
        let channels = ChannelView.inTeamOrder(all.filter { $0.kind == .channel && !isUnread($0) })
        let dms = all.filter { $0.kind == .direct && !isUnread($0) }.sorted(by: byLast)
        List {
            CalmTitle(place: .chats)
            if notifier.permission == .unknown && !all.isEmpty {
                Section {
                    HStack(spacing: 12) {
                        Image(systemName: "bell.badge").font(.title3).foregroundStyle(Color.wbAccent)
                        Text("Get notified when someone messages you.").font(.subheadline)
                        Spacer(minLength: 0)
                        Button("Turn on") { Task { await notifier.requestPermission() } }
                            .buttonStyle(.bordered)
                            .accessibilityIdentifier("notifyCardButton")
                    }
                }
            }
            if all.isEmpty {
                EmptyNote(title: "No channels yet", systemImage: "bubble.left.and.bubble.right")
                    .listRowBackground(Color.clear)
            }
            section("Unread", unread)
            ChannelCategorySections(channels: channels)
            section("Direct messages", dms)
            if client.settings.meFromServer {
                appsSection
            }
        }
        .calmList()
        .calmBar(String(localized: "Chat"))
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { newChannel = true } label: { Image(systemName: "number") }
                    .disabled(!client.canEdit)
                    .accessibilityLabel("New channel")
                    .accessibilityIdentifier("newChannelButton")
            }
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    Button { showDrafts = true } label: { Label("Drafts", systemImage: "square.and.pencil") }
                    Button { showScheduled = true } label: { Label("Scheduled messages", systemImage: "clock") }
                } label: { Image(systemName: "tray") }
                .accessibilityLabel("Drafts and scheduled")
                .accessibilityIdentifier("draftsMenu")
            }
        }
        .floatingAdd("New message", id: "newDMButton") { newDM = true }
        .sheet(isPresented: $newChannel) { NewChannelSheet() }
        .sheet(isPresented: $newDM) { NewDMSheet() }
        .sheet(isPresented: $showDrafts) { DraftsSheet() }
        .sheet(isPresented: $showScheduled) { ScheduledSheet() }
        .sheet(isPresented: $addApps) { AddAppsSheet() }
    }

    /// Webhooks, slash commands and my MCP keys, with Add apps on its heading.
    var appsSection: some View {
        Section {
            ForEach(client.sideApps) { app in
                NavigationLink { AppDestination(kind: app.kind, channel: app.channel) } label: { AppRow(app: app) }
                    .accessibilityIdentifier("app-\(app.name)")
            }
        } header: {
            HStack {
                CalmHeader("Apps")
                Spacer()
                Button { addApps = true } label: { Image(systemName: "plus") }
                    .accessibilityLabel("Add apps")
                    .accessibilityIdentifier("addAppsButton")
            }
        }
    }

    @ViewBuilder
    func section(_ title: LocalizedStringKey, _ list: [ChannelView]) -> some View {
        if !list.isEmpty {
            Section {
                ForEach(list) { c in
                    NavigationLink(value: Nav.Route.channel(c.id)) { ChannelRow(channel: c) }
                        .accessibilityIdentifier("channel-\(c.id)")
                        .sidebarPicked(.channel(c.id))
                        .contextMenu { ChannelMenuItems(channel: c) }
                }
            } header: {
                CalmHeader(title)
            }
        }
    }
}

/// Picks a person to message, like the Mac app's direct message list
/// (ChatAction::Dm): opens the conversation with them, starting it if needed.
struct NewDMSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let me = client.me ?? 0
        let people = client.view.members.filter { !$0.invited && $0.id != me }.sorted { $0.name < $1.name }
        NavigationStack {
            List {
                if people.isEmpty {
                    EmptyNote(title: "No one else is here yet", systemImage: "person.2").listRowBackground(Color.clear)
                }
                ForEach(people) { m in
                    Button { open(m.id) } label: {
                        HStack(spacing: 12) {
                            Avatar(member: m, size: 32)
                            Text(m.name).foregroundStyle(.primary)
                        }
                    }
                    .accessibilityIdentifier("dmPerson-\(m.id)")
                }
            }
            .navigationTitle("New Message")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                CancelButton { dismiss() }
            }
        }
    }

    func open(_ person: UInt64) {
        let newId = client.newId()
        var opened: UInt64?
        let ok = client.edit { d, me in opened = Edits.openDM(&d, with: person, me: me, id: newId, ts: nowTs()) }
        guard ok, let id = opened else { return }
        dismiss()
        nav.path.append(Nav.Route.channel(id))
    }
}

/// Like the Mac app's Create Channel window (create_channel in src/app/parity.rs).
struct NewChannelSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var isPrivate = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("e.g. marketing", text: $name)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .onSubmit(create)
                        .accessibilityIdentifier("channelNameField")
                } header: {
                    Text("Name")
                }
                Section {
                    Toggle("Make Private", isOn: $isPrivate)
                        .accessibilityIdentifier("channelPrivateToggle")
                } footer: {
                    Text(isPrivate ? "Only invited people can find this channel." : "Everyone in the workspace is in it.")
                }
            }
            .navigationTitle("Create Channel")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                CancelButton { dismiss() }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Create", action: create)
                        .disabled(name.isBlank)
                        .accessibilityIdentifier("createChannelButton")
                }
            }
        }
    }

    func create() {
        let id = client.newId()
        let ok = client.edit { d, me in Edits.createChannel(&d, name: name, isPrivate: isPrivate, me: me, id: id, ts: nowTs()) }
        guard ok else { return }
        dismiss()
        nav.path.append(Nav.Route.channel(id))
    }
}

struct ChannelRow: View {
    @Environment(SyncClient.self) private var client
    @Environment(Notifier.self) private var notifier
    let channel: ChannelView

    var body: some View {
        let me = client.me ?? 0
        let v = client.view
        // a channel set to notify about nothing is quiet: dimmed, no count
        let quiet = channel.kind == .channel && notifier.prefs.channelMode(channel.id) == "nothing"
        let unread = quiet ? 0 : channel.unread(me: me)
        HStack(spacing: 12) {
            if channel.kind == .direct {
                Avatar(member: v.member(channel.members.first { $0 != me } ?? me), size: 34)
            } else {
                Circle()
                    .fill(Color(.tertiarySystemFill))
                    .frame(width: 34, height: 34)
                    .overlay(Image(systemName: "number").font(.system(size: 15, weight: .semibold)).foregroundStyle(.secondary))
            }
            VStack(alignment: .leading, spacing: 2) {
                HStack {
                    Text(v.title(of: channel, me: me))
                        .fontWeight(unread > 0 ? .semibold : .regular)
                        .foregroundStyle(quiet ? .secondary : .primary)
                        .lineLimit(1)
                    if quiet {
                        Image(systemName: "bell.slash").font(.caption).foregroundStyle(.secondary)
                            .accessibilityLabel("Notifications off")
                    }
                    Spacer()
                    if let last = channel.messages.last {
                        Text(Fmt.time(last.ts)).font(.caption).foregroundStyle(.secondary)
                    }
                }
                HStack {
                    Text(preview)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                    Spacer()
                    if unread > 0 {
                        Text("\(unread)")
                            .font(.caption2.weight(.bold))
                            .monospacedDigit()
                            .foregroundStyle(.white)
                            .padding(.horizontal, 6)
                            .frame(minWidth: 20, minHeight: 20)
                            .background(Capsule().fill(Color.wbAccent))
                            .accessibilityLabel("\(unread) unread")
                    }
                }
            }
        }
    }

    var preview: String {
        guard let m = channel.messages.last else { return channel.topic.isEmpty ? "No messages yet" : channel.topic }
        let who = client.view.botOf(m) ?? (m.author == client.me ? "You" : client.view.member(m.author)?.name.split(separator: " ").first.map(String.init) ?? "")
        var text = m.text
        if text.isEmpty, let a = m.attachments.first {
            if m.attachments.contains(where: \.isAudio) {
                text = String(localized: "Voice message")
            } else if m.attachments.contains(where: \.isFile) {
                text = String(localized: "File")
            } else {
                text = a.isVideo ? String(localized: "Video") : (m.attachments.count == 1 ? String(localized: "Photo") : String(localized: "\(m.attachments.count) photos"))
            }
        }
        return who.isEmpty ? text : "\(who): \(text)"
    }
}

struct ConversationView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(Notifier.self) private var notifier
    @Environment(CallManager.self) private var calls
    @Environment(\.openURL) private var openURL
    let channelId: UInt64
    @Environment(\.scenePhase) private var scenePhase
    @State private var settings = false
    @State private var posting = false
    /// The AI's summary of the conversation, while it shows.
    @State private var summary: AIRequest?
    /// The red "New" line sits above this message: the first unread one on
    /// opening, or the first that came in while scrolled up or away.
    @State private var readLine: UInt64?
    /// The message at the bottom edge of the list (nil: not scrolled yet,
    /// so still at the bottom where it opens).
    @State private var position: UInt64?
    /// The newest message the last time the list was at the bottom.
    @State private var bottomSeen: Int64 = 0
    /// Only some of the messages (the filter menu), or the files.
    @State private var filter: MessageFilter = .all
    /// A message to scroll to once the list is back ("Show in conversation").
    @State private var jump: UInt64?
    /// The announcement whose banner was hidden (a newer one shows again).
    @State private var hiddenNotice: UInt64?
    /// How many of the newest messages the list holds; scrolling to its
    /// top brings in older ones. A long history isn't laid out at once.
    @State private var window = ConversationView.page
    /// The find bar's words while it is open (nil: closed).
    @State private var finding: String?
    /// The match the find bar is at.
    @State private var findAt: FindHit?
    @State private var addingBookmark = false

    static let page = 200

    var body: some View {
        let me = client.me ?? 0
        let v = client.view
        if let c = v.channels.first(where: { $0.id == channelId }) {
            let all = filter == .all ? c.messages : c.messages.filter(filter.keeps)
            let shown = all.count > window ? Array(all.suffix(window)) : all
            let atBottom = position == nil || position == shown.last?.id
            let hits = finding.map { ConversationFind.hits($0, in: all, members: v.members, me: me, botName: v.botName) } ?? []
            let at = ConversationFind.current(hits, was: findAt)
            Group {
                if filter == .files {
                    ConversationFilesView(channel: c) { f in
                        if let parent = f.parent {
                            nav.path.append(.thread(channel: c.id, message: parent))
                        } else {
                            filter = .all
                            jump = f.message.id
                        }
                    }
                } else {
                    messageList(c, shown: shown, earlier: all.count - shown.count, atBottom: atBottom, me: me,
                                lit: Set(hits.map(\.message)), current: at.map { hits[$0].message })
                }
            }
            .safeAreaInset(edge: .top, spacing: 0) {
                VStack(spacing: 0) {
                if let f = finding {
                    ConversationFindBar(
                        text: Binding(get: { f }, set: { finding = $0 }),
                        counter: ConversationFind.counter(at, count: hits.count, finding: ConversationFind.finding(f)),
                        found: !hits.isEmpty,
                        step: { s in goToMatch(ConversationFind.step(at, by: s, count: hits.count), hits) },
                        close: {
                            finding = nil
                            findAt = nil
                        }
                    )
                }
                BookmarksBar(channelId: c.id) { addingBookmark = true }
                if filter != .all {
                    MessageFilterBanner(filter: $filter)
                } else if let n = c.latestAnnouncement, n.id != hiddenNotice {
                    AnnouncementBanner(
                        message: n,
                        author: v.botOf(n) ?? v.member(n.author)?.name ?? String(localized: "Someone"),
                        show: { jump = n.id },
                        showAll: { withAnimation { filter = .announcements } },
                        hide: { withAnimation { hiddenNotice = n.id } }
                    )
                }
                }
            }
            // the keyboard's Cmd+F (iPad) opens the find bar
            .onAppear { nav.find = (c.id, { finding = finding ?? "" }) }
            .onDisappear { if nav.find?.channel == c.id { nav.find = nil } }
            .onChange(of: finding) {
                // what's typed changed: to the match it was at, else the
                // newest (found above for the words now, not searched again)
                goToMatch(ConversationFind.current(hits, was: findAt), hits)
            }
            .onAppear {
                readLine = c.firstUnread(me: me)
                // the "New" line is in the list, however far back it is
                if let r = readLine, let i = c.messages.firstIndex(where: { $0.id == r }) {
                    window = max(window, c.messages.count - i + 20)
                }
                bottomSeen = c.messages.last?.ts ?? 0
                markRead(c)
            }
            .task(id: c.id) {
                // iOS 27 opens a conversation that doesn't fit on the
                // screen a little short of the bottom when its last message
                // is taller than its first guess (a poll's card): half of
                // it stayed under the message box. Down to it once the list
                // is laid out, unless the list was moved already.
                try? await Task.sleep(for: .milliseconds(300))
                if position == nil, filter == .all, let last = c.messages.last?.id { position = last }
            }
            .onChange(of: atBottom) { if atBottom { bottomSeen = c.messages.last?.ts ?? 0 } }
            .onChange(of: c.messages.last?.id) { old, new in
                // at the bottom when the one before it was (set at once
                // below, so a quick run of messages keeps following)
                let was = position == nil || position == old
                    // mine: just sent, down to it from anywhere
                    || c.messages.last?.isWritten(by: me) == true
                // came in while I'm scrolled up or away: the line goes
                // above the first of them, and the list stays put
                if readLine == nil && (!was || scenePhase != .active) {
                    readLine = c.firstUnread(me: me)
                }
                markRead(c)
                if was, let new, filter == .all || c.messages.last.map(filter.keeps) == true {
                    bottomSeen = c.messages.last?.ts ?? 0
                    withAnimation { position = new }
                }
            }
            .safeAreaInset(edge: .bottom, spacing: 0) {
                VStack(spacing: 0) {
                    TypingLine(channelId: c.id)
                    Composer(placeholder: "Message \(v.place(of: c, me: me))", attachments: true) { text, files, picked in
                        sendChannelMessage(client, notifier: notifier, channel: c.id, text: text, files: files, picked: picked)
                    }
                    .onTyping { client.typingNow(channel: c.id) }
                    .draft("\(c.id)|0")
                    .onSchedule { text, picked, at in client.schedule(channel: c.id, text: text, picked: picked, at: at) }
                }
            }
            .navigationTitle(v.place(of: c, me: me))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                let status = otherStatus(c, me: me)
                let online = otherOnline(c, me: me)
                if status != nil || online != nil {
                    ToolbarItem(placement: .principal) {
                        VStack(spacing: 0) {
                            HStack(spacing: 5) {
                                Text(verbatim: v.place(of: c, me: me)).font(.headline).lineLimit(1)
                                if let online { PresenceDot(online: online) }
                            }
                            if let status {
                                Text(verbatim: status).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                            }
                        }
                        .accessibilityElement(children: .combine)
                        .accessibilityIdentifier("conversationStatus")
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    MessageFilterMenu(filter: $filter, find: { finding = finding ?? "" }, bookmark: { addingBookmark = true })
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Button { huddle(c.id, video: false) } label: { Label("Start huddle", systemImage: "headphones") }
                        Button { huddle(c.id, video: true) } label: { Label("Start with video", systemImage: "video") }
                    } label: {
                        Image(systemName: calls.channel == c.id && calls.phase == .inCall ? "waveform" : "headphones")
                    } primaryAction: {
                        huddle(c.id, video: false)
                    }
                    .disabled(!client.state.isConnected)
                    .accessibilityLabel("Huddle")
                    .accessibilityIdentifier("huddleButton")
                }
                if c.kind == .channel {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button { posting = true } label: { Image(systemName: "megaphone") }
                            .disabled(!client.canEdit)
                            .accessibilityLabel("Write a post")
                            .accessibilityIdentifier("writePostButton")
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    if client.aiOffered {
                        // with the AI there's no room for one more button: the
                        // AI's summary and the settings share a ⋯ menu
                        Menu {
                            Button {
                                summary = AIRequest(ask: .summarizeChannel(channel: c.id), title: String(localized: "Summary of \(v.place(of: c, me: me))"), use: .read)
                            } label: { Label("Summarize", systemImage: "sparkles") }
                                .disabled(c.messages.isEmpty)
                                .accessibilityHint("Sum up this conversation with AI")
                                .accessibilityIdentifier("summarizeButton")
                            Button { settings = true } label: { Label("Channel settings", systemImage: "person.2") }
                                .accessibilityIdentifier("channelSettingsButton")
                        } label: {
                            Image(systemName: "ellipsis.circle")
                        }
                        .accessibilityLabel("More")
                        .accessibilityIdentifier("conversationMoreMenu")
                    } else {
                        Button { settings = true } label: { Image(systemName: "person.2") }
                            .accessibilityLabel("Channel settings")
                            .accessibilityIdentifier("channelSettingsButton")
                    }
                }
            }
            .sheet(isPresented: $settings) { ChannelSettingsView(channelId: c.id) }
            .sheet(isPresented: $posting) { NewPostSheet(channelId: c.id) }
            .sheet(isPresented: $addingBookmark) { AddBookmarkSheet(channel: c.id) }
            .sheet(item: $summary) { AIResultSheet(request: $0) }
        } else {
            EmptyNote(title: "This conversation is gone", systemImage: "bubble.left")
        }
    }

    /// The messages the filter keeps (all of them when it is off).
    /// `earlier`: how many older messages aren't in the list yet.
    /// `lit`: the messages the find bar found, `current` the one it is at.
    func messageList(_ c: ChannelView, shown: [MessageView], earlier: Int, atBottom: Bool, me: UInt64, lit: Set<UInt64> = [], current: UInt64? = nil) -> some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                if earlier > 0 {
                    // at the top of the list: the next older page comes in
                    // (the list stays where it is, anchored at the bottom)
                    ProgressView()
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 12)
                        .onAppear { window += ConversationView.page }
                        .accessibilityIdentifier("olderMessages")
                }
                if !c.topic.isEmpty && filter == .all && earlier == 0 {
                    Text(c.topic).font(.footnote).foregroundStyle(.secondary).padding(.horizontal, 16).padding(.vertical, 8)
                }
                if shown.isEmpty && filter == .links {
                    EmptyNote(title: "No links in this conversation yet", systemImage: "link")
                        .padding(.top, 40)
                        .accessibilityIdentifier("noLinksNote")
                }
                ForEach(Array(shown.enumerated()), id: \.element.id) { i, m in
                    let prev = i > 0 ? shown[i - 1] : nil
                    let grouped = prev != nil && prev!.runKey == m.runKey && m.ts - prev!.ts < 300 && prev!.replies.isEmpty && m.id != readLine
                    VStack(alignment: .leading, spacing: 0) {
                        if m.id == readLine { ReadLine() }
                        MessageRow(message: m, channelId: c.id, compact: grouped, client: client).equatable()
                        if !m.replies.isEmpty {
                            NavigationLink(value: Nav.Route.thread(channel: c.id, message: m.id)) {
                                RepliesChip(message: m)
                            }
                            .buttonStyle(.plain)
                            .padding(.leading, 64)
                            .padding(.bottom, 6)
                            .accessibilityIdentifier("replies-\(m.id)")
                        }
                    }
                    .background(current == m.id ? Color.yellow.opacity(0.28) : lit.contains(m.id) ? Color.yellow.opacity(0.1) : .clear)
                    .id(m.id)
                }
            }
            .scrollTargetLayout()
            .padding(.vertical, 8)
        }
        .defaultScrollAnchor(.bottom)
        .scrollPosition(id: $position, anchor: .bottom)
        .overlay(alignment: .bottom) {
            let below = atBottom || filter != .all ? 0 : c.newer(than: bottomSeen, me: me)
            if below > 0 {
                NewBelowNote(count: below) {
                    withAnimation { position = c.messages.last?.id }
                }
                .padding(.bottom, 10)
                .transition(.opacity)
            }
        }
        .task(id: jump) {
            // back from the files: once the list is laid out
            guard let id = jump else { return }
            // with the message in the list, however far back it is
            if let i = c.messages.firstIndex(where: { $0.id == id }) {
                window = max(window, c.messages.count - i + 20)
            }
            try? await Task.sleep(for: .milliseconds(200))
            withAnimation { position = id }
            jump = nil
        }
    }

    /// The find bar goes to match `i` and scrolls it into sight.
    func goToMatch(_ i: Int?, _ hits: [FindHit]) {
        guard let i, hits.indices.contains(i) else {
            findAt = nil
            return
        }
        let moved = findAt?.message != hits[i].message
        findAt = hits[i]
        if moved || jump == nil { jump = hits[i].message }
    }

    /// The other person's status in a direct message between two, shown
    /// under their name at the top.
    func otherStatus(_ c: ChannelView, me: UInt64) -> String? {
        guard c.kind == .direct else { return nil }
        let others = c.members.filter { $0 != me }
        guard others.count == 1, let s = client.view.member(others[0])?.statusText, !s.isEmpty else { return nil }
        return s
    }

    /// Whether the other person in a direct message has Workboard open:
    /// nil when that isn't known (not connected, or not a DM). A DM with
    /// myself is online when I am connected.
    func otherOnline(_ c: ChannelView, me: UInt64) -> Bool? {
        guard c.kind == .direct, client.state.isConnected else { return nil }
        let others = c.members.filter { $0 != me }
        guard others.count <= 1 else { return nil }
        return others.first.map { client.online.contains($0) } ?? true
    }

    func huddle(_ ch: UInt64, video: Bool) {
        Task {
            if let link = await calls.start(channel: ch, client: client, video: video) { openURL(link) }
        }
    }

    func markRead(_ c: ChannelView) {
        guard let last = c.messages.last?.ts, last > c.lastRead else { return }
        client.editLocal { d in Edits.markRead(&d, channel: c.id, ts: max(last, nowTs())) }
    }
}

/// A small dot after someone's name: green when they have Workboard open,
/// a grey ring when not (the Mac draws the same).
struct PresenceDot: View {
    let online: Bool

    var body: some View {
        Group {
            if online {
                Circle().fill(Color(red: 48 / 255, green: 164 / 255, blue: 108 / 255))
            } else {
                Circle().strokeBorder(Color.secondary, lineWidth: 1.2)
            }
        }
        .frame(width: 8, height: 8)
        .accessibilityLabel(online ? Text("Online") : Text("Offline"))
        .accessibilityIdentifier("presenceDot")
    }
}

/// The red "New" line above the first message I hadn't read.
struct ReadLine: View {
    var body: some View {
        // the word in the middle, the line on both sides of it
        HStack(spacing: 8) {
            Rectangle().fill(Color.red).frame(height: 1)
            Text("New").font(.caption2.weight(.medium)).foregroundStyle(.red).fixedSize()
            Rectangle().fill(Color.red).frame(height: 1)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 4)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Read up to here")
        .accessibilityIdentifier("readLine")
    }
}

/// "N new messages" in grey over the foot of the list, for messages that
/// came in below where it's scrolled to; a tap goes down to them.
struct NewBelowNote: View {
    let count: Int
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                Text(count == 1 ? "1 new message" : "\(count) new messages")
                Image(systemName: "arrow.down")
            }
            .font(.footnote)
            .foregroundStyle(.secondary)
            .padding(.horizontal, 14)
            .padding(.vertical, 7)
            .background(.regularMaterial, in: Capsule())
            .overlay(Capsule().strokeBorder(Color.secondary.opacity(0.2)))
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("newMessagesButton")
    }
}

struct ThreadView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Notifier.self) private var notifier
    let channelId: UInt64
    let messageId: UInt64
    /// "Also send to #channel" is on for the next reply.
    @State private var alsoToChannel = false
    /// The AI's summary of the thread, while it shows.
    @State private var summary: AIRequest?

    var body: some View {
        let c = client.view.channels.first { $0.id == channelId }
        if let c, let m = c.messages.first(where: { $0.id == messageId }) {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    MessageRow(message: m, channelId: c.id, compact: false, client: client).equatable()
                    HStack {
                        Text(m.replies.isEmpty ? "No replies yet" : m.replies.count == 1 ? "1 reply" : "\(m.replies.count) replies")
                            .font(.footnote.weight(.medium))
                            .foregroundStyle(.secondary)
                        VStack { Divider() }
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 8)
                    ForEach(m.replies) { r in MessageRow(message: r, channelId: c.id, compact: false, isReply: true, client: client).equatable() }
                }
                .padding(.vertical, 8)
            }
            .defaultScrollAnchor(.bottom)
            // the replies here count as read (on my Mac too), new ones as they come
            .task(id: m.replies.count) { client.markThreadRead(channel: c.id, parent: m.id) }
            .safeAreaInset(edge: .bottom, spacing: 0) {
                VStack(spacing: 0) {
                    Toggle(isOn: $alsoToChannel) {
                        Text("Also send to \(client.view.place(of: c, me: client.me ?? 0))").font(.footnote)
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 4)
                    .background(.bar)
                    .accessibilityIdentifier("alsoToChannel")
                    // who else is answering in this thread (not shown in the channel)
                    TypingLine(channelId: c.id, thread: m.id)
                    Composer(placeholder: "Reply…", attachments: true) { text, files, picked in
                        var text = text
                        switch runSlash(client, notifier: notifier, text: text, channel: c.id, parent: m.id, hasFiles: !files.isEmpty) {
                        case .notCommand: break
                        case .done: return true
                        case .keep: return false
                        case .post(let t): text = t
                        }
                        let id = client.newId()
                        let copy = alsoToChannel ? client.newId() : nil
                        let sent = client.edit { d, me in
                            Edits.sendReply(&d, channel: c.id, to: m.id, text: text, attachments: files, picked: picked, online: client.online, me: me, id: id, ts: nowTs())
                            if let copy { Edits.copyReplyToChannel(&d, channel: c.id, thread: m.id, reply: id, me: me, id: copy) }
                        }
                        if sent {
                            alsoToChannel = false
                            fetchPreview(client, channel: c.id, message: id, text: text)
                        }
                        return sent
                    }
                    .onTyping { client.typingNow(channel: c.id, thread: m.id) }
                    .draft("\(c.id)|\(m.id)")
                }
            }
            .navigationTitle("Thread")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                // the AI sums up the thread (when the server has an AI)
                if client.aiOffered && !m.replies.isEmpty {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button {
                            summary = AIRequest(ask: .summarizeThread(channel: c.id, message: m.id), title: String(localized: "Thread summary"), use: .read)
                        } label: { Image(systemName: "sparkles") }
                            .accessibilityLabel("Summarize thread")
                            .accessibilityHint("Sum up this thread with AI")
                            .accessibilityIdentifier("summarizeThreadButton")
                    }
                }
            }
            .sheet(item: $summary) { AIResultSheet(request: $0) }
        } else {
            EmptyNote(title: "This message is gone", systemImage: "bubble.left")
        }
    }
}

/// One message. What it shows from the rest of the workspace (who wrote it,
/// the bot's name and icon, the linked task's name, me, whether I can edit
/// and am connected) is handed to it, and it is compared by those: a change
/// elsewhere in the workspace doesn't draw every message on screen again.
struct MessageRow: View, Equatable {
    @Environment(SyncClient.self) private var client
    @Environment(CallManager.self) private var calls
    @Environment(\.openURL) private var openURL
    let message: MessageView
    let channelId: UInt64
    let compact: Bool
    var isReply = false
    let author: MemberView?
    let bot: String?
    let botIcon: AttachmentView?
    let taskName: String?
    let me: UInt64?
    let canEdit: Bool
    let connected: Bool
    /// For a huddle card: the newest one here, and nobody in the huddle.
    let huddleNewest: Bool
    let huddleEmpty: Bool

    init(message: MessageView, channelId: UInt64, compact: Bool, isReply: Bool = false, client: SyncClient) {
        let v = client.view
        self.message = message
        self.channelId = channelId
        self.compact = compact
        self.isReply = isReply
        author = v.member(message.author)
        bot = v.botOf(message)
        botIcon = message.workboardBot ? v.botIcon : nil
        taskName = message.task.flatMap { v.task($0)?.name }
        me = client.me
        canEdit = client.canEdit
        connected = client.state.isConnected
        if let ch = message.call.flatMap(CallAPI.huddleChannel) {
            let messages = v.channels.first { $0.id == ch }?.messages ?? []
            huddleNewest = HuddleCard.isNewest(message.id, channel: ch, in: messages)
            huddleEmpty = client.huddleEmpty(in: ch)
        } else {
            huddleNewest = false
            huddleEmpty = false
        }
    }

    static func == (a: MessageRow, b: MessageRow) -> Bool {
        a.message == b.message && a.channelId == b.channelId && a.compact == b.compact && a.isReply == b.isReply && a.author == b.author
            && a.bot == b.bot && a.botIcon == b.botIcon && a.taskName == b.taskName && a.me == b.me && a.canEdit == b.canEdit && a.connected == b.connected
            && a.huddleNewest == b.huddleNewest && a.huddleEmpty == b.huddleEmpty
    }

    @State private var editing = false
    @State private var draft = ""
    @State private var confirmDelete = false
    @State private var forwarding = false

    func remind(at ts: Int64) {
        let id = client.newId(), me = client.me ?? 0, text = String(message.text.prefix(80))
        client.editLocal { d in Edits.remindAboutMessage(&d, channel: channelId, message: message.id, at: ts, me: me, id: id) }
        ReminderAlerts.schedule(id: id, text: text.isEmpty ? "Message" : text, at: ts)
    }

    /// Quick reactions offered on a long press.
    static let quick = ["👍", "❤️", "😂", "🎉", "👀", "✅"]

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            if compact {
                Color.clear.frame(width: 36, height: 1)
            } else if message.workboardBot {
                BotIcon(botIcon, size: 36)
            } else if message.isGitHub {
                GitHubIcon(size: 36)
            } else {
                Avatar(member: author, size: 36)
            }
            content
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 16)
        .padding(.top, compact ? 2 : 10)
        .contentShape(Rectangle())
        .contextMenu { menu }
        .sheet(isPresented: $forwarding) { ForwardSheet(channelId: channelId, message: message) }
        .confirmationDialog("Delete this message?", isPresented: $confirmDelete, titleVisibility: .visible) {
            Button("Delete", role: .destructive) {
                client.edit { d, me in Edits.deleteMessage(&d, channel: channelId, message: message.id, me: me) }
            }
            .accessibilityIdentifier("confirmDeleteMessage")
        } message: {
            Text(isReply || message.replies.isEmpty ? "It's removed for everyone." : "It's removed for everyone, with its replies.")
        }
        .sheet(isPresented: $editing) {
            EditMessageSheet(message: message, channelId: channelId, draft: $draft, editing: $editing)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("message-\(message.id)")
    }

    /// The name line, the text, pictures, a linked task, a call card and reactions.
    @ViewBuilder private var content: some View {
        VStack(alignment: .leading, spacing: 2) {
            if !compact {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(bot ?? author?.name ?? String(localized: "Someone")).font(.subheadline.weight(.semibold))
                    if bot != nil {
                        Text("APP").font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
                            .padding(.horizontal, 4).background(RoundedRectangle(cornerRadius: 3).fill(Color(.secondarySystemFill)))
                    }
                    Text(Fmt.time(message.ts)).font(.caption).foregroundStyle(.secondary)
                    if message.pinned { Image(systemName: "pin.fill").font(.caption2).foregroundStyle(.secondary).accessibilityLabel("Pinned") }
                    if message.saved { Image(systemName: "bookmark.fill").font(.caption2).foregroundStyle(.secondary).accessibilityLabel("Saved") }
                }
            }
            if compact && (message.pinned || message.saved) {
                // a message under the one before it has no name line for these
                HStack(spacing: 4) {
                    if message.pinned { Image(systemName: "pin.fill").accessibilityLabel("Pinned") }
                    if message.saved { Image(systemName: "bookmark.fill").accessibilityLabel("Saved") }
                }
                .font(.caption2).foregroundStyle(.secondary)
            }
            if let title = shownPostTitle(message) {
                Text(verbatim: title).font(.headline)
            }
            if let tid = message.threadOf {
                // a thread reply also sent here: the message it answers,
                // quoted above it, opens the thread
                NavigationLink(value: Nav.Route.thread(channel: channelId, message: tid)) {
                    ThreadQuote(channelId: channelId, threadId: tid)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("viewThread-\(message.id)")
            }
            if let poll = message.poll {
                // drawn instead of the text (the question and choices written out)
                PollCard(message: message, poll: poll, channelId: channelId)
            } else if let card = message.github {
                // drawn instead of the text, as Slack's GitHub app
                GitHubCard(card: card, ts: message.ts)
                    .accessibilityIdentifier("githubCard-\(message.id)")
            } else if !message.text.isEmpty || message.edited != nil {
                ChatText(text: message.text, edited: message.edited != nil, folds: true)
                    .textSelection(.enabled)
                    // a container, so Show more keeps its own name: iOS 27
                    // otherwise gives every element inside this one
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("messageText-\(message.id)")
            }
            if let f = message.forwarded {
                ForwardedCard(forwarded: f)
            }
            if let p = message.preview {
                LinkPreviewCard(preview: p, mine: message.author == me) {
                    _ = client.edit { d, me in Edits.removePreview(&d, channel: channelId, message: message.id, me: me) }
                }
            }
            if !message.attachments.isEmpty {
                AttachmentsView(attachments: message.attachments)
                    .padding(.top, 4)
            }
            if let tid = message.task, let taskName {
                NavigationLink(value: Nav.Route.task(tid)) {
                    Label(taskName, systemImage: "checklist").font(.caption).lineLimit(1)
                        .padding(.horizontal, 8).padding(.vertical, 4)
                        .background(Capsule().fill(Color.accentColor.opacity(0.12)))
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("messageTask-\(message.id)")
            }
            if let call = message.call {
                if let ch = CallAPI.huddleChannel(call) {
                    // looked at again once a new card nobody is in counts as over
                    let settled = Date(timeIntervalSince1970: TimeInterval(message.ts + HuddleCard.grace) + 0.1)
                    TimelineView(.explicit([settled])) { _ in
                        if HuddleCard.isOver(newest: huddleNewest, empty: huddleEmpty, here: calls.channel == ch, ts: message.ts, now: nowTs()) {
                            Label("Huddle ended", systemImage: "phone.down")
                                .foregroundStyle(.secondary)
                                .accessibilityIdentifier("huddleEnded-\(message.id)")
                        } else {
                            Button {
                                Task { _ = await calls.start(channel: ch, client: client, announce: false) }
                            } label: { Label("Join huddle", systemImage: "headphones") }
                                .disabled(!connected)
                                .accessibilityIdentifier("joinHuddle-\(message.id)")
                        }
                    }
                    .font(.subheadline.weight(.medium))
                    .padding(.top, 2)
                } else if let url = URL(string: call) {
                    Link(destination: url) { Label("Join call", systemImage: "phone.fill") }
                        .font(.subheadline.weight(.medium))
                        .padding(.top, 2)
                }
            }
            if !message.reactions.isEmpty {
                HStack(spacing: 6) {
                    ForEach(message.reactions, id: \.emoji) { r in
                        let mine = r.users.contains(me ?? 0)
                        Button { react(r.emoji) } label: {
                            Text("\(r.emoji) \(r.users.count)")
                                .font(.caption.weight(.medium))
                                .monospacedDigit()
                                .padding(.horizontal, 8)
                                .padding(.vertical, 3)
                                .background(Capsule().fill(mine ? Color.wbAccent.opacity(0.18) : Color(.secondarySystemFill)))
                                .overlay(Capsule().strokeBorder(mine ? Color.wbAccent : .clear, lineWidth: 1))
                        }
                        .buttonStyle(.plain)
                        .disabled(!canEdit)
                        .accessibilityLabel("\(r.emoji) \(r.users.count)\(mine ? ", yours" : "")")
                    }
                }
                .padding(.top, 2)
            }
        }
    }

    /// What a long press offers.
    @ViewBuilder private var menu: some View {
        let mine = message.author == me
        if canEdit {
            Section("React") {
                ForEach(Self.quick, id: \.self) { e in
                    Button("React \(e)") { react(e) }
                }
            }
            Section {
                // huddle and call cards and polls aren't edited, as on the Mac
                if message.isEditable(by: me) {
                    Button { draft = message.text; editing = true } label: { Label("Edit message", systemImage: "pencil") }
                }
                if !isReply {
                    Button { client.edit { d, _ in Edits.togglePin(&d, channel: channelId, message: message.id) } } label: {
                        Label(message.pinned ? "Unpin" : "Pin to channel", systemImage: message.pinned ? "pin.slash" : "pin")
                    }
                }
            }
        }
        if !message.text.isEmpty {
            Button { UIPasteboard.general.string = message.text } label: { Label("Copy text", systemImage: "doc.on.doc") }
        }
        if canEdit && message.call == nil {
            Button { forwarding = true } label: { Label("Forward message", systemImage: "arrowshape.turn.up.right") }
        }
        Button {
            client.editLocal { d in Edits.toggleSaved(&d, channel: channelId, message: message.id) }
        } label: { Label(message.saved ? "Remove from saved" : "Save for later", systemImage: message.saved ? "bookmark.slash" : "bookmark") }
        if canEdit && !isReply && message.task == nil && !message.text.isEmpty {
            Button {
                let id = client.newId()
                let list = client.editableSpaces.flatMap(\.allListIds).first ?? 0
                client.edit { d, me in Edits.messageToTask(&d, channel: channelId, message: message.id, list: list, me: me, id: id, ts: nowTs()) }
            } label: { Label("Create task", systemImage: "checklist") }
        }
        if !isReply {
            Menu {
                Button("In 1 hour") { remind(at: nowTs() + 3600) }
                Button("In 3 hours") { remind(at: nowTs() + 3 * 3600) }
                Button("Tomorrow at 9 AM") {
                    let cal = Calendar.current
                    let t = cal.date(bySettingHour: 9, minute: 0, second: 0, of: cal.date(byAdding: .day, value: 1, to: Date())!)!
                    remind(at: Int64(t.timeIntervalSince1970))
                }
            } label: { Label("Remind me", systemImage: "alarm") }
        }
        if canEdit && mine {
            Button(role: .destructive) { confirmDelete = true } label: { Label("Delete message", systemImage: "trash") }
        }
    }

    func react(_ emoji: String) {
        client.edit { d, me in Edits.toggleReaction(&d, channel: channelId, message: message.id, emoji: emoji, me: me) }
    }
}

/// Changing the text of one of my messages.
struct EditMessageSheet: View {
    @Environment(SyncClient.self) private var client
    let message: MessageView
    let channelId: UInt64
    @Binding var draft: String
    @Binding var editing: Bool
    @State private var confirmDelete = false

    var body: some View {
        NavigationStack {
            Form {
                TextField("Message", text: $draft, axis: .vertical)
                    .lineLimit(1...10)
                    .accessibilityIdentifier("editMessageField")
                if draft.isBlank && !message.standsWithoutText {
                    Text("Empty: saving deletes the message").font(.footnote).foregroundStyle(.secondary)
                }
            }
            .navigationTitle("Edit message")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                CancelButton { editing = false }
                ToolbarItem(placement: .confirmationAction) {
                    // emptied: saving deletes it (a message with pictures just loses its text)
                    if draft.isBlank && !message.standsWithoutText {
                        Button("Delete", role: .destructive) { confirmDelete = true }
                            .accessibilityIdentifier("saveEditButton")
                    } else {
                        Button("Save") {
                            let had = message.preview?.url
                            client.edit { d, me in Edits.editMessage(&d, channel: channelId, message: message.id, text: draft, me: me, ts: nowTs()) }
                            // another address: its preview comes
                            if ChatFormat.firstURL(draft) != had { fetchPreview(client, channel: channelId, message: message.id, text: draft) }
                            editing = false
                        }
                        .accessibilityIdentifier("saveEditButton")
                    }
                }
            }
        }
        .confirmationDialog("Delete this message?", isPresented: $confirmDelete, titleVisibility: .visible) {
            Button("Delete", role: .destructive) {
                client.edit { d, me in Edits.deleteMessage(&d, channel: channelId, message: message.id, me: me) }
                editing = false
            }
            .accessibilityIdentifier("confirmDeleteMessage")
        } message: {
            Text(message.replies.isEmpty ? "It's removed for everyone." : "It's removed for everyone, with its replies.")
        }
        .presentationDetents([.medium])
    }
}

struct RepliesChip: View {
    @Environment(SyncClient.self) private var client
    let message: MessageView

    var body: some View {
        HStack(spacing: 6) {
            HStack(spacing: -4) {
                ForEach(Array(Set(message.replies.map(\.author))).sorted().prefix(3), id: \.self) { id in
                    Avatar(member: client.view.member(id), size: 18)
                }
            }
            Text(message.replies.count == 1 ? "1 reply" : "\(message.replies.count) replies")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(Color.wbAccent)
            if let last = message.replies.last {
                Text(Fmt.relative(last.ts)).font(.footnote).foregroundStyle(.secondary)
            }
        }
    }
}

/// The message box. Works offline too: messages wait and go up on reconnect.
/// With `attachments`, a photo button adds pictures and videos and a clip
/// button files from Files: they go up to the server first (PUT /files) and
/// the message names them.
/// Typing "@" at the start of a word offers the people to mention; the ones
/// picked go along with the text, so a name several people share mentions
/// the person picked (the message's `mentions`).
struct Composer: View {
    @Environment(SyncClient.self) private var client
    @Environment(CallManager.self) private var calls
    let placeholder: String
    let allowsAttachments: Bool
    let send: (String, [JSON], [UInt64]) -> Bool
    /// Called as the person types (the others see "... is typing").
    var typed: (() -> Void)?
    /// Where the unsent text is kept ("channel|thread", see ChatDrafts).
    var draftKey: String?
    /// Keep the message to post at a time (the clock); nil: no clock.
    var schedule: ((String, [UInt64], Int64) -> Bool)?
    @State private var customTime = false
    @State private var customAt = Date().addingTimeInterval(3600)
    @State private var text = ""
    @State private var picked: [PhotosPickerItem] = []
    @State private var pending: [PendingFile] = []
    @State private var importing = false
    /// People chosen from the @ list for this message.
    @State private var mentioned: [UInt64] = []
    /// The text right after a pick from the list: no list again for that
    /// "@" while the text still starts with it.
    @State private var completed: String?
    @FocusState private var focused: Bool
    /// The B, I, S and code buttons are showing.
    @State private var formatting = false
    /// A mark a button asked to put around the selection.
    @State private var wrapMark: String?
    /// This box, to the voice recorder (one recording in the app at a time).
    @State private var recId = UUID()
    private var recorder: VoiceRecorder { VoiceRecorder.shared }

    init(placeholder: String, send: @escaping (String, [UInt64]) -> Bool) {
        self.placeholder = placeholder
        self.allowsAttachments = false
        self.send = { text, _, picked in send(text, picked) }
    }

    init(placeholder: String, attachments: Bool, send: @escaping (String, [JSON], [UInt64]) -> Bool) {
        self.placeholder = placeholder
        self.allowsAttachments = attachments
        self.send = send
    }

    var ready: [JSON] { pending.compactMap(\.attachment) }
    var uploading: Bool { pending.contains { $0.attachment == nil && $0.error == nil } }

    var body: some View {
        let can = client.canEdit
        VStack(spacing: 6) {
            SuggestionBar(text: $text, mentioned: $mentioned, completed: $completed)
            if !pending.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(pending) { f in
                            if f.voice != nil {
                                PendingVoiceChip(file: f) { pending.removeAll { $0.id == f.id } }
                            } else {
                                PendingChip(file: f) { pending.removeAll { $0.id == f.id } }
                            }
                        }
                    }
                    .padding(.horizontal, 4)
                }
            }
            if recorder.isRecording(recId) {
                RecordingBar(id: recId)
            }
            if formatting {
                HStack(spacing: 18) {
                    ForEach([("**", "bold", "Bold"), ("*", "italic", "Italic"), ("~~", "strikethrough", "Strikethrough"), ("`", "chevron.left.forwardslash.chevron.right", "Code")], id: \.0) { mark, icon, name in
                        Button { wrapMark = mark } label: { Image(systemName: icon) }
                            .accessibilityLabel(L(name))
                            .accessibilityIdentifier("format-\(name)")
                    }
                    // link a doc: the same as typing "[[" (the Mac's Link a doc)
                    Button {
                        if DocLinks.word(text) == nil {
                            text += text.isEmpty || text.last?.isWhitespace == true ? "[[" : " [["
                        }
                    } label: { Image(systemName: "doc.text") }
                        .accessibilityLabel("Link a doc")
                        .accessibilityIdentifier("format-LinkDoc")
                    Spacer()
                }
                .padding(.horizontal, 8)
                .font(.system(size: 17))
            }
            HStack(alignment: .bottom, spacing: 8) {
                if allowsAttachments {
                    PhotosPicker(selection: $picked, maxSelectionCount: 10, matching: .any(of: [.images, .videos])) {
                        Image(systemName: "photo.on.rectangle").font(.system(size: 22)).padding(.bottom, 5)
                    }
                    .disabled(!can || !client.state.isConnected)
                    .accessibilityLabel("Add photos or videos")
                    .accessibilityIdentifier("attachButton")
                    Button { importing = true } label: {
                        Image(systemName: "paperclip").font(.system(size: 22)).padding(.bottom, 5)
                    }
                    .disabled(!can || !client.state.isConnected || pending.count >= maxFiles)
                    .accessibilityLabel("Add files")
                    .accessibilityIdentifier("attachFileButton")
                    let recording = recorder.isRecording(recId)
                    Button { Task { await record() } } label: {
                        Image(systemName: recording ? "mic.fill" : "mic")
                            .font(.system(size: 22))
                            .foregroundStyle(recording ? Color.red : Color.accentColor)
                            .padding(.bottom, 5)
                    }
                    .disabled(!can || !client.state.isConnected || (!recording && pending.count >= maxFiles))
                    .accessibilityLabel(recording ? "Stop recording" : "Record a voice message")
                    .accessibilityIdentifier("recordButton")
                }
                Button { formatting.toggle() } label: {
                    Image(systemName: "textformat").font(.system(size: 20)).padding(.bottom, 6)
                }
                .disabled(!can)
                .accessibilityLabel("Formatting")
                .accessibilityIdentifier("formatButton")
                ComposerField(placeholder: can ? placeholder : "Sign in to send messages", text: $text, wrapMark: $wrapMark)
                    .lineLimit(1...5)
                    .focused($focused)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 9)
                    .background(RoundedRectangle(cornerRadius: 20, style: .continuous).fill(Color(.secondarySystemBackground)))
                    .disabled(!can)
                    .accessibilityIdentifier("composer")
                    // a hardware keyboard (iPad): Return sends, Shift+Return
                    // starts a new line, as on the Mac
                    .onKeyPress(.return, phases: .down) { key in
                        guard !key.modifiers.contains(.shift), !key.modifiers.contains(.option) else { return .ignored }
                        sendNow()
                        return .handled
                    }
                if let schedule, !text.isBlank, pending.isEmpty {
                    Menu {
                        ForEach(ScheduleTimes.choices(), id: \.0) { label, at in
                            Button(L(label)) {
                                if schedule(text, mentioned, at) { text = ""; mentioned = []; completed = nil }
                            }
                        }
                        Button("Custom time…") { customAt = Date().addingTimeInterval(3600); customTime = true }
                    } label: {
                        Image(systemName: "clock").font(.system(size: 20)).padding(.bottom, 6)
                    }
                    .accessibilityLabel("Schedule message")
                    .accessibilityIdentifier("scheduleButton")
                }
                Button(action: sendNow) {
                    Image(systemName: "arrow.up.circle.fill")
                        .font(.system(size: 32))
                        .symbolRenderingMode(.hierarchical)
                }
                .disabled(!can || uploading || (text.isBlank && ready.isEmpty))
                .accessibilityLabel("Send")
                .accessibilityIdentifier("sendButton")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(.bar)
        .overlay(alignment: .top) { Divider() }
        .onChange(of: text) {
            if !text.isBlank { typed?() }
            if let draftKey { ChatDrafts.save(text, key: draftKey, server: client.settings.server) }
        }
        .onAppear {
            if let draftKey, text.isEmpty { text = ChatDrafts.load(key: draftKey, server: client.settings.server) }
        }
        // a recording isn't left going in a box no one sees
        .onDisappear { recorder.cancel(for: recId) }
        // above the message box on an iPad
        .quickSheet(isPresented: $customTime, width: 400, height: 200) {
            NavigationStack {
                Form {
                    DatePicker("Send at", selection: $customAt, in: Date()..., displayedComponents: [.date, .hourAndMinute])
                        .accessibilityIdentifier("scheduleDate")
                }
                .navigationTitle("Schedule message")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    CancelButton { customTime = false }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Schedule") {
                            if let schedule, schedule(text, mentioned, Int64(customAt.timeIntervalSince1970)) {
                                text = ""; mentioned = []; completed = nil
                            }
                            customTime = false
                        }
                        .accessibilityIdentifier("scheduleConfirm")
                    }
                }
            }
            .presentationDetents([.medium])
        }
        .onChange(of: picked) {
            let items = picked
            picked = []
            for item in items { upload(item) }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            guard case .success(let urls) = result else { return }
            for url in urls.prefix(max(0, maxFiles - pending.count)) { upload(file: url) }
        }
        // files dragged in from another app beside it (iPad)
        .fileDrop(enabled: allowsAttachments && client.canEdit && client.state.isConnected) { url in
            if pending.count < maxFiles { upload(file: url) }
        }
    }

    /// Attachments in one message, as on the Mac (MAX_PER_MESSAGE).
    let maxFiles = 10

    /// The send button (or Return on a hardware keyboard).
    func sendNow() {
        guard client.canEdit, !uploading, !(text.isBlank && ready.isEmpty) else { return }
        if send(text, ready, mentioned) {
            text = ""
            for f in pending { if let v = f.voice { SoundPlayer.shared.stop(v.path) } }
            pending = []
            mentioned = []
            completed = nil
        }
    }

    /// This composer, telling `f` as the person types.
    func onTyping(_ f: @escaping () -> Void) -> Composer {
        var c = self
        c.typed = f
        return c
    }

    /// Keep the unsent text under `key` (ChatDrafts).
    func draft(_ key: String) -> Composer {
        var c = self
        c.draftKey = key
        return c
    }

    /// Offer the clock: keep the message to post at a time.
    func onSchedule(_ f: @escaping (String, [UInt64], Int64) -> Bool) -> Composer {
        var c = self
        c.schedule = f
        return c
    }

    func upload(_ item: PhotosPickerItem) {
        let f = PendingFile()
        pending.append(f)
        let (server, auth) = (client.settings.server, client.fileAuth)
        Task { await uploadMedia(item, server: server, auth: auth, into: f) }
    }

    /// The microphone button: start recording here, or stop and put the
    /// recording in the box.
    func record() async {
        if recorder.isRecording(recId) {
            recorder.stop(keep: true)
            return
        }
        if let note = await recorder.start(for: recId, done: { recorded($0) }) {
            client.showNotice(note)
        }
    }

    /// What came of a recording in this box.
    func recorded(_ outcome: VoiceRecorder.Outcome) {
        switch outcome {
        case .recorded(let url, let secs), .limit(let url, let secs):
            if case .limit = outcome { client.showNotice(String(localized: "Voice messages can be up to 5 minutes long.")) }
            guard pending.count < maxFiles else { return }
            let f = PendingFile()
            f.voice = url
            f.secs = secs
            f.name = url.lastPathComponent
            pending.append(f)
            let (server, auth) = (client.settings.server, client.fileAuth)
            Task { await uploadVoice(url, secs: secs, server: server, auth: auth, into: f) }
        case .tooShort:
            client.showNotice(String(localized: "Too short to send"))
        case .failed(let why):
            client.showNotice(why)
        }
    }

    func upload(file url: URL) {
        let f = PendingFile()
        f.isFile = true
        f.name = url.lastPathComponent
        pending.append(f)
        let (server, auth) = (client.settings.server, client.fileAuth)
        Task { await uploadFile(url, server: server, auth: auth, into: f) }
    }
}

/// "Bo is typing..." above the message box while the server says others
/// are writing in this conversation (see Typing.swift); nothing otherwise.
struct TypingLine: View {
    @Environment(SyncClient.self) private var client
    let channelId: UInt64
    /// The message whose thread this line is under; nil for the conversation.
    var thread: UInt64? = nil

    /// The end of the last stretch of typing that has run out.
    @State private var over: Date?

    var body: some View {
        // looked at again every second while someone may be typing, so it
        // goes away when they stop; with nobody typing, nothing ticks
        let until = client.typists.filter { $0.channel == channelId && $0.thread == thread }.map { $0.heard.addingTimeInterval(TypingAPI.shows) }.max()
        VStack(spacing: 0) {
            if let until, until != over, until > Date() {
                TimelineView(.periodic(from: .now, by: 1)) { tl in
                    line(at: tl.date)
                }
            }
        }
        .task(id: until) {
            // once it has run out: the clock above stops
            guard let until else { return }
            let wait = until.timeIntervalSinceNow + 0.25
            if wait > 0 { try? await Task.sleep(nanoseconds: UInt64(wait * 1_000_000_000)) }
            guard !Task.isCancelled else { return }
            over = until
        }
    }

    @ViewBuilder func line(at date: Date) -> some View {
        let who = client.typing(in: channelId, thread: thread, at: date)
        if !who.isEmpty {
            let name = { (m: UInt64) in client.view.member(m)?.name ?? String(localized: "Someone") }
            Group {
                switch who.count {
                case 1: Text("\(name(who[0])) is typing...")
                case 2: Text("\(name(who[0])) and \(name(who[1])) are typing...")
                default: Text("Several people are typing...")
                }
            }
            .font(.caption)
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 20)
            .padding(.vertical, 4)
            .background(.bar)
            .accessibilityIdentifier("typingLine")
        }
    }
}

/// Channel Settings, as on the Mac: name and topic, and who is in it. A
/// private channel with chosen people is how a group conversation is made.
/// Only the workspace's owner renames a channel (the server keeps it too),
/// found as the Mac's has_owner_rights finds it: by what the server said, or
/// on a server without sign-in by my role in People.
/// Whoever made the channel, an owner or an admin may change who else is in
/// it; anyone may join or leave.
struct ChannelSettingsView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Notifier.self) private var notifier
    @Environment(\.dismiss) private var dismiss
    let channelId: UInt64
    @State private var name = ""
    @State private var topic = ""

    private var renames: Bool { client.canEdit && client.hasOwnerRights }

    var body: some View {
        let v = client.view
        let me = client.me ?? 0
        NavigationStack {
            if let c = v.channels.first(where: { $0.id == channelId }) {
                let manager = client.data.map { Edits.mayManageChannel($0, channel: c.id, me: me, role: client.settings.role) } ?? false
                Form {
                    if c.kind == .channel {
                        Section {
                            TextField("Channel name", text: $name)
                                .textInputAutocapitalization(.never)
                                .disabled(!renames)
                                .accessibilityIdentifier("channelSettingsName")
                        } header: {
                            Text("Name")
                        } footer: {
                            if !renames { Text("Only the owner of this workspace can rename a channel.") }
                        }
                        Section("Topic") {
                            TextField("What it's about", text: $topic, axis: .vertical)
                                .accessibilityIdentifier("channelTopicField")
                        }
                    }
                    if c.kind == .channel {
                        Section("Automate") {
                            NavigationLink { WorkflowsView(channelId: c.id) } label: { Label("Workflows", systemImage: "arrow.triangle.branch") }
                                .accessibilityIdentifier("workflowsLink")
                            if ["owner", "admin"].contains(client.settings.role ?? "") {
                                NavigationLink { IntegrationsView(channelId: c.id) } label: { Label("Integrations", systemImage: "link") }
                                    .accessibilityIdentifier("integrationsLink")
                            }
                        }
                        Section("Notify me about") {
                            Picker("Messages", selection: Binding(get: { notifier.prefs.channelMode(c.id) }, set: { notifier.prefs.setChannelMode(c.id, $0) })) {
                                ForEach(NotificationSettingsView.modes, id: \.0) { Text(L($0.1)).tag($0.0) }
                            }
                            .accessibilityIdentifier("channelNotifyMode")
                        }
                    }
                    Section {
                        ForEach(v.members.filter { !$0.invited || c.members.contains($0.id) }) { m in
                            let on = c.members.contains(m.id)
                            Toggle(isOn: Binding(get: { on }, set: { new in
                                client.edit { d, _ in Edits.setChannelMember(&d, channel: c.id, member: m.id, new) }
                            })) {
                                HStack(spacing: 10) {
                                    Avatar(member: m, size: 24)
                                    Text(m.id == me ? "\(m.name) (you)" : m.name)
                                }
                            }
                            .disabled(!client.canEdit || !(manager || m.id == me))
                            .accessibilityIdentifier("channelMember-\(m.id)")
                        }
                    } header: {
                        Text("People")
                    } footer: {
                        Text(c.isPrivate || c.kind == .direct ? "Only the people here see this conversation." : "Everyone can see a public channel; people here get its messages in their list.")
                    }
                }
                .navigationTitle("Settings")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Done") {
                            save(c)
                            dismiss()
                        }
                        .accessibilityIdentifier("channelSettingsDone")
                    }
                }
                .onAppear { name = c.name; topic = c.topic }
            }
        }
    }

    func save(_ c: ChannelView) {
        guard client.canEdit, c.kind == .channel else { return }
        client.edit { d, _ in
            if renames && name.trimmingCharacters(in: .whitespaces) != c.name { Edits.renameChannel(&d, channel: c.id, to: name) }
            if topic.trimmed != c.topic { Edits.setChannelTopic(&d, channel: c.id, to: topic) }
        }
    }
}

/// A post: an announcement with a title (the Mac composer's Post tab).
struct NewPostSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let channelId: UInt64
    @State private var title = ""
    @State private var text = ""

    var body: some View {
        NavigationStack {
            Form {
                TextField("Title", text: $title).accessibilityIdentifier("postTitle")
                TextField("Share an announcement...", text: $text, axis: .vertical).lineLimit(5...).accessibilityIdentifier("postText")
            }
            .navigationTitle("New post")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                CancelButton { dismiss() }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Post") {
                        let id = client.newId()
                        client.edit { d, me in
                            Edits.sendPost(&d, channel: channelId, title: title, text: text, me: me, id: id, ts: nowTs())
                            // a post starts the channel's workflows too (ChatCommands.swift)
                            Edits.runWorkflows(&d, channel: channelId, message: id, me: me, ts: nowTs()) { client.newId() }
                        }
                        dismiss()
                    }
                    .disabled(title.trimmingCharacters(in: .whitespaces).isEmpty && text.trimmingCharacters(in: .whitespaces).isEmpty)
                    .accessibilityIdentifier("postSend")
                }
            }
        }
    }
}

/// A message's text with its formatting (ChatFormat, as on the Mac): inline
/// marks hidden, ``` blocks in a code font, "> " quotes, lists (indented
/// ones further in), "- [ ] " checklists, "# " headings, "---" dividers and
/// tables. `folds`: one taller than 15 lines shows its first 10, fading
/// out, with Show more under them (as the Mac's chat.rs FOLD_AT, FOLD_TO).
struct ChatText: View {
    let text: String
    var edited = false
    var folds = false
    @State private var open = false
    @State private var fullHeight: CGFloat = 0
    /// a line of body text, as tall as the reader's text size makes it
    @ScaledMetric(relativeTo: .body) private var line: CGFloat = 22
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.linkTitle) private var linkTitle

    /// One line's marks, italics leaning in Korean too, and links to docs,
    /// tasks and whiteboards named (DocLinks).
    func inline(_ s: String) -> Text {
        Text(Slant.italics(DocLinks.named(ChatFormat.inline(s), title: linkTitle), style: .body, size: typeSize))
    }

    var body: some View {
        if folds {
            let tall = fullHeight > line * 15
            let shut = tall && !open
            VStack(alignment: .leading, spacing: 6) {
                content
                    .fixedSize(horizontal: false, vertical: true)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { fullHeight = $0 }
                    .frame(maxHeight: shut ? line * 10 : nil, alignment: .top)
                    .clipped()
                    // the last lines shown fade out
                    .mask {
                        LinearGradient(stops: [.init(color: .black, location: shut ? 0.7 : 1), .init(color: shut ? .clear : .black, location: 1)],
                                       startPoint: .top, endPoint: .bottom)
                    }
                if tall {
                    Button { open.toggle() } label: {
                        open ? Text("Show less") : Text("Show more")
                    }
                    .font(.subheadline.weight(.medium))
                    .buttonStyle(.borderless)
                    .accessibilityIdentifier("showMore")
                }
            }
        } else {
            content
        }
    }

    @ViewBuilder private var content: some View {
        let blocks = ChatFormat.blocks(text)
        let tail = edited ? Text(text.isEmpty ? "(edited)" : " (edited)").font(.caption).foregroundColor(.secondary) : Text("")
        if blocks.count <= 1, case .text(let t)? = blocks.first ?? .text("") {
            inline(t) + tail
        } else {
            VStack(alignment: .leading, spacing: 4) {
                ForEach(Array(blocks.enumerated()), id: \.offset) { i, b in
                    let end = i == blocks.count - 1 ? tail : Text("")
                    switch b {
                    case .text(let t):
                        inline(t) + end
                    case .code(let c):
                        (Text(c).font(.system(.callout, design: .monospaced)) + end)
                            .padding(.horizontal, 8).padding(.vertical, 6)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(RoundedRectangle(cornerRadius: 6).fill(Color(.secondarySystemFill)))
                    case .quote(let q):
                        HStack(alignment: .top, spacing: 8) {
                            RoundedRectangle(cornerRadius: 1.5).fill(Color(.separator)).frame(width: 3)
                            inline(q).foregroundStyle(.secondary) + end
                        }
                        .fixedSize(horizontal: false, vertical: true)
                    case .bullet(let t, let depth):
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Text(depth > 0 ? "\u{25E6}" : "\u{2022}")
                            inline(t) + end
                        }
                        .padding(.leading, CGFloat(depth) * 16)
                    case .heading(let level, let t):
                        (inline(t) + end)
                            .font(level == 1 ? .title2.bold() : level == 2 ? .title3.bold() : .headline)
                            .padding(.top, 2)
                    case .check(let t, let done, let depth):
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Image(systemName: done ? "checkmark.square.fill" : "square")
                                .foregroundStyle(done ? Color.accentColor : Color.secondary)
                                .accessibilityLabel(done ? Text("Done") : Text("Not done"))
                            inline(t) + end
                        }
                        .padding(.leading, CGFloat(depth) * 16)
                    case .table(let rows):
                        ChatTable(rows: rows, inline: inline)
                            .padding(.vertical, 2)
                    case .rule:
                        Divider().padding(.vertical, 4)
                    }
                }
            }
        }
    }
}

/// A table in a message: each column as wide as its widest cell, the widest
/// giving way when the screen is too narrow (their text wraps), the header
/// row bold and shaded (as the Mac's table_piece).
struct ChatTable: View {
    let rows: [[String]]
    let inline: (String) -> Text
    /// The first row is a header (a doc's table may have none).
    var header = true

    var body: some View {
        let cols = max(rows.map(\.count).max() ?? 0, 1)
        TableLayout(columns: cols) {
            ForEach(0..<(rows.count * cols), id: \.self) { k in
                let (r, c) = (k / cols, k % cols)
                let s = c < rows[r].count ? rows[r][c] : ""
                let head = header && r == 0
                (head ? inline(s).bold() : inline(s))
                    .font(.subheadline)
                    .padding(.horizontal, 8).padding(.vertical, 5)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    .background(head ? Color(.secondarySystemFill) : Color.clear)
                    .overlay(Rectangle().strokeBorder(Color(.separator), lineWidth: 0.5))
            }
        }
    }
}

/// Lays out a table's cells (row by row, `columns` to a row): columns as
/// wide as `ChatFormat.fitColumns` gives them, each row as tall as its
/// tallest cell.
struct TableLayout: Layout {
    let columns: Int

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let (widths, heights) = measure(proposal.width, subviews)
        return CGSize(width: widths.reduce(0, +), height: heights.reduce(0, +))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let (widths, heights) = measure(bounds.width, subviews)
        var y = bounds.minY
        for (r, h) in heights.enumerated() {
            var x = bounds.minX
            for (c, w) in widths.enumerated() {
                subviews[r * columns + c].place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(width: w, height: h))
                x += w
            }
            y += h
        }
    }

    private func measure(_ width: CGFloat?, _ subviews: Subviews) -> ([CGFloat], [CGFloat]) {
        let rows = subviews.count / columns
        let natural = (0..<columns).map { c in
            (0..<rows).map { Double(subviews[$0 * columns + c].sizeThatFits(.unspecified).width) }.max() ?? 0
        }
        let avail = Double(width ?? .infinity)
        let widths = ChatFormat.fitColumns(natural, avail, least: min(72, avail / Double(columns))).map { CGFloat($0) }
        let heights = (0..<rows).map { r in
            (0..<columns).map { subviews[r * columns + $0].sizeThatFits(ProposedViewSize(width: widths[$0], height: nil)).height }.max() ?? 0
        }
        return (widths, heights)
    }
}

/// The page a message's first web address points to: site, title (opens
/// it) and description; its writer can take it away.
struct LinkPreviewCard: View {
    let preview: LinkPreviewView
    let mine: Bool
    let remove: () -> Void

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            RoundedRectangle(cornerRadius: 1.5).fill(Color(.separator)).frame(width: 3)
            VStack(alignment: .leading, spacing: 2) {
                if !preview.site.isEmpty {
                    Text(preview.site).font(.caption).foregroundStyle(.secondary)
                }
                if !preview.title.isEmpty, let url = URL(string: preview.url) {
                    Link(preview.title, destination: url)
                        .font(.subheadline.weight(.semibold))
                        .multilineTextAlignment(.leading)
                        .accessibilityIdentifier("previewTitle")
                }
                if !preview.description.isEmpty {
                    Text(preview.description).font(.footnote).foregroundStyle(.secondary).lineLimit(3)
                }
            }
            Spacer(minLength: 0)
            if mine {
                Button(action: remove) {
                    Image(systemName: "xmark").font(.caption).foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Remove preview")
                .accessibilityIdentifier("removePreview")
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.top, 4)
    }
}

/// The message box's text field. A mark set in `wrapMark` (a formatting
/// button) goes around the selection (ChatFormat.wrap); before iOS 18,
/// which has no selection to read, two marks go at the end.
struct ComposerField: View {
    let placeholder: String
    @Binding var text: String
    @Binding var wrapMark: String?

    var body: some View {
        if #available(iOS 18.0, *) {
            SelectingField(placeholder: placeholder, text: $text, wrapMark: $wrapMark)
        } else {
            TextField(placeholder, text: $text, axis: .vertical)
                .onChange(of: wrapMark) {
                    guard let mark = wrapMark else { return }
                    let n = text.count
                    text = ChatFormat.wrap(text, n, n, mark: mark).0
                    wrapMark = nil
                }
        }
    }
}

@available(iOS 18.0, *)
private struct SelectingField: View {
    let placeholder: String
    @Binding var text: String
    @Binding var wrapMark: String?
    @State private var selection: TextSelection?
    /// The text was just changed by a formatting button (keep its selection).
    @State private var wrapped = false

    /// The selection, but only while it still points inside `text`. Sending
    /// empties the box before `onChange` can clear the selection, and iOS 18
    /// crashes when the field is handed a range from the old, longer text.
    private var fittingSelection: Binding<TextSelection?> {
        Binding(
            get: { Self.fits(selection, in: text) ? selection : nil },
            set: { selection = $0 }
        )
    }

    static func fits(_ selection: TextSelection?, in text: String) -> Bool {
        guard let selection else { return true }
        func ok(_ i: String.Index) -> Bool {
            i >= text.startIndex && i <= text.endIndex && i.samePosition(in: text) != nil
        }
        switch selection.indices {
        case .selection(let r): return ok(r.lowerBound) && ok(r.upperBound)
        default: return false
        }
    }

    var body: some View {
        TextField(placeholder, text: $text, selection: fittingSelection, axis: .vertical)
            .onChange(of: text) { old, new in
                if wrapped {
                    wrapped = false
                } else if new.isEmpty {
                    selection = nil
                } else if new.count - old.count > 1 && new.last != old.last {
                    // filled in from outside (a name from the @ list, which
                    // replaces the end and ends in a space): go on after it.
                    // Several letters typed at once in the middle (between
                    // the marks of the Bold button) keep the end as it was
                    // and the cursor where it is.
                    selection = TextSelection(insertionPoint: new.endIndex)
                }
            }
            .onChange(of: wrapMark) {
                guard let mark = wrapMark else { return }
                wrapMark = nil
                wrapped = true
                let n = text.count
                var (a, b) = (n, n)
                if case .selection(let r)? = selection?.indices,
                   r.lowerBound >= text.startIndex, r.upperBound <= text.endIndex {
                    a = text.distance(from: text.startIndex, to: r.lowerBound)
                    b = text.distance(from: text.startIndex, to: r.upperBound)
                }
                let (t, a2, b2) = ChatFormat.wrap(text, a, b, mark: mark)
                text = t
                let lo = t.index(t.startIndex, offsetBy: a2), hi = t.index(t.startIndex, offsetBy: b2)
                selection = TextSelection(range: lo..<hi)
            }
    }
}

/// Drafts: every message started here and not sent; a tap opens it.
struct DraftsSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let v = client.view, me = client.me ?? 0
        let drafts = ChatDrafts.all(server: client.settings.server).filter { d in v.visibleChannels(me: me).contains { $0.id == d.0 } }
        NavigationStack {
            List {
                if drafts.isEmpty {
                    Text("Messages you start and don't send show up here.").foregroundStyle(.secondary)
                }
                ForEach(drafts, id: \.2) { ch, thread, text in
                    Button {
                        dismiss()
                        nav.path = [.place(.chats), .channel(ch)] + (thread.map { [.thread(channel: ch, message: $0)] } ?? [])
                    } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            let c = v.channels.first { $0.id == ch }
                            let place = c.map { v.place(of: $0, me: me) } ?? ""
                            Text(thread == nil ? place : String(localized: "Thread in \(place)")).font(.caption).foregroundStyle(.secondary)
                            Text(text).lineLimit(2).foregroundStyle(.primary)
                        }
                    }
                    .accessibilityIdentifier("draft-\(ch)-\(thread ?? 0)")
                }
            }
            .navigationTitle("Drafts")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
    }
}

/// Scheduled messages: what the server keeps to post later, with Send now,
/// Edit (back into its conversation's box) and Cancel.
struct ScheduledSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let v = client.view, me = client.me ?? 0
        let items = client.waitingToSend
        NavigationStack {
            List {
                if items.isEmpty {
                    Text("Messages you schedule show up here until they are sent.").foregroundStyle(.secondary)
                }
                ForEach(items) { item in
                    VStack(alignment: .leading, spacing: 6) {
                        let c = v.channels.first { $0.id == item.channel }
                        let place = c.map { v.place(of: $0, me: me) } ?? ""
                        Text("\(Fmt.time(item.at)) · \(place)").font(.caption).foregroundStyle(.secondary)
                        Text(item.text).lineLimit(3)
                        HStack(spacing: 16) {
                            Button("Send now") {
                                client.unschedule(item.id)
                                _ = client.edit { d, me in Edits.postScheduled(&d, item, me: me, ts: nowTs()) }
                            }
                            .accessibilityIdentifier("sendNow-\(item.id)")
                            Button("Edit") {
                                client.unschedule(item.id)
                                ChatDrafts.save(item.text, key: "\(item.channel)|\(item.parent ?? 0)", server: client.settings.server)
                                dismiss()
                                nav.path = [.place(.chats), .channel(item.channel)]
                            }
                            .accessibilityIdentifier("editScheduled-\(item.id)")
                            Button("Cancel", role: .destructive) { client.unschedule(item.id) }
                                .accessibilityIdentifier("cancelScheduled-\(item.id)")
                        }
                        .buttonStyle(.borderless)
                        .font(.subheadline)
                    }
                }
            }
            .navigationTitle("Scheduled messages")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .onAppear { client.askScheduled() }
        }
    }
}

/// Forward a message: pick a conversation, add a note.
struct ForwardSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let channelId: UInt64
    let message: MessageView
    @State private var to: UInt64?
    @State private var note = ""

    var body: some View {
        let v = client.view, me = client.me ?? 0
        NavigationStack {
            Form {
                Section {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(v.member(message.author)?.name ?? "").font(.subheadline.weight(.semibold))
                        ChatText(text: message.text).lineLimit(4)
                    }
                }
                Section("Forward to") {
                    ForEach(v.visibleChannels(me: me)) { c in
                        Button {
                            to = c.id
                        } label: {
                            HStack {
                                Text(v.place(of: c, me: me)).foregroundStyle(.primary)
                                Spacer()
                                if to == c.id { Image(systemName: "checkmark").foregroundStyle(Color.accentColor) }
                            }
                        }
                        .accessibilityIdentifier("forwardTo-\(c.id)")
                    }
                }
                Section {
                    TextField("Add a message (optional)", text: $note, axis: .vertical).accessibilityIdentifier("forwardNote")
                }
            }
            .navigationTitle("Forward message")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                CancelButton { dismiss() }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Forward") {
                        guard let to else { return }
                        let id = client.newId()
                        _ = client.edit { d, me in
                            Edits.forward(&d, from: channelId, message: message.id, to: to, note: note, online: client.online, me: me, id: id, ts: nowTs())
                        }
                        dismiss()
                    }
                    .disabled(to == nil)
                    .accessibilityIdentifier("forwardButton")
                }
            }
        }
    }
}

/// A forwarded message under a message's text: who wrote it, when, what it
/// said, and where it came from (opens it, when I can see it).
struct ForwardedCard: View {
    @Environment(SyncClient.self) private var client
    let forwarded: ForwardedView

    var body: some View {
        let v = client.view, me = client.me ?? 0
        let from = v.visibleChannels(me: me).first { $0.id == forwarded.channel }
        HStack(alignment: .top, spacing: 8) {
            RoundedRectangle(cornerRadius: 1.5).fill(Color(.separator)).frame(width: 3)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(v.member(forwarded.author)?.name ?? String(localized: "Someone")).font(.subheadline.weight(.semibold))
                    Text(Fmt.time(forwarded.ts)).font(.caption).foregroundStyle(.secondary)
                }
                ChatText(text: forwarded.text)
                if let c = from {
                    NavigationLink(value: Nav.Route.channel(c.id)) {
                        Text("Forwarded from \(v.place(of: c, me: me))").font(.caption).foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("forwardedFrom")
                }
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.top, 4)
    }
}

/// Above a thread reply that was also sent to the channel: who started the
/// thread and the start of what they wrote, with a bar on the left like a
/// forwarded message (the Mac's `thread_quote`).
struct ThreadQuote: View {
    @Environment(SyncClient.self) private var client
    let channelId: UInt64
    let threadId: UInt64

    var body: some View {
        let v = client.view
        let parent = v.channels.first { $0.id == channelId }?.messages.first { $0.id == threadId }
        HStack(alignment: .top, spacing: 8) {
            RoundedRectangle(cornerRadius: 1.5).fill(Color(.separator)).frame(width: 3)
            VStack(alignment: .leading, spacing: 2) {
                if let p = parent {
                    Text("Replied to \(v.member(p.author)?.name ?? String(localized: "Someone"))'s thread")
                        .font(.caption).foregroundStyle(.secondary)
                    let text = Self.snippet(p)
                    if !text.isEmpty {
                        Text(verbatim: text).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                    }
                } else {
                    // the thread's first message was deleted
                    Text("Replied in a thread").font(.caption).foregroundStyle(.secondary)
                }
                Text("View thread").font(.caption).foregroundStyle(Color.accentColor)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.vertical, 2)
        .contentShape(Rectangle())
    }

    /// The thread's message on one line; a poll or attachments without text
    /// are named instead.
    static func snippet(_ m: MessageView) -> String {
        let text = m.text.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        if !text.isEmpty { return text }
        if m.poll != nil { return String(localized: "Poll") }
        if !m.attachments.isEmpty { return String(localized: "Attachment") }
        return ""
    }
}

/// Workflows that start from this channel's messages, and a new one.
struct WorkflowsView: View {
    @Environment(SyncClient.self) private var client
    let channelId: UInt64
    @State private var keyword = ""
    @State private var action = "post"
    @State private var text = ""
    @State private var target: UInt64?
    @State private var list: UInt64?

    var body: some View {
        let v = client.view, me = client.me ?? 0
        let rules = v.workflows(in: channelId)
        let channels = v.visibleChannels(me: me).filter { $0.kind == .channel }
        Form {
            Section {
                if rules.isEmpty { Text("No workflows yet.").foregroundStyle(.secondary) }
                ForEach(rules.indices, id: \.self) { i in
                    let r = rules[i]
                    let id = r.id
                    VStack(alignment: .leading, spacing: 2) {
                        let k = r.keyword
                        Text(k.isEmpty ? String(localized: "Any message") : String(localized: "Messages with \"\(k)\"")).font(.caption).foregroundStyle(.secondary)
                        switch r.action {
                        case "reply": Text("Reply in its thread: \(r.value)")
                        case "task": Text("Make a task in \(v.list(UInt64(r.value) ?? 0)?.name ?? "")")
                        default:
                            let to = channels.first { $0.id == r.target }?.name ?? ""
                            Text("Post in #\(to): \(r.value)")
                        }
                    }
                    .swipeActions {
                        Button("Delete", role: .destructive) {
                            client.edit { d, _ in Edits.deleteAutomation(&d, automation: id) }
                        }
                    }
                }
            } header: { Text("Workflows") }
            Section {
                TextField("With this word in it (optional)", text: $keyword).accessibilityIdentifier("workflowKeyword")
                Picker("Then", selection: $action) {
                    Text("Post a message in").tag("post")
                    Text("Reply in its thread").tag("reply")
                    Text("Make a task in").tag("task")
                }
                .accessibilityIdentifier("workflowAction")
                if action == "post" {
                    Picker("Channel", selection: $target) {
                        Text("Choose").tag(UInt64?.none)
                        ForEach(channels) { c in Text("#" + c.name).tag(UInt64?.some(c.id)) }
                    }
                    .accessibilityIdentifier("workflowTarget")
                }
                if action == "task" {
                    Picker("List", selection: $list) {
                        Text("Choose").tag(UInt64?.none)
                        ForEach(v.visibleSpaces(me: me).flatMap(\.allListIds), id: \.self) { l in Text(v.list(l)?.name ?? "").tag(UInt64?.some(l)) }
                    }
                }
                if action != "task" {
                    TextField("Message, like: {user} said {text}", text: $text, axis: .vertical).accessibilityIdentifier("workflowText")
                }
                Button("Add workflow") {
                    let id = client.newId()
                    client.edit { d, _ in
                        Edits.addWorkflow(&d, channel: channelId, keyword: keyword, action: action, text: text, target: target, list: list, id: id)
                    }
                    keyword = ""; text = ""
                }
                .disabled(action == "post" ? (target == nil || text.isBlank) : action == "reply" ? text.isBlank : list == nil)
                .accessibilityIdentifier("addWorkflow")
            } header: { Text("When a message is posted here") }
        }
        .navigationTitle("Workflows")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// A channel's webhooks and the workspace's slash commands (owners and
/// admins; others read what the commands do). From Apps it has a channel
/// picker, as no channel was chosen first.
struct IntegrationsView: View {
    @Environment(SyncClient.self) private var client
    @State private var channelId: UInt64
    var pickChannel = false
    @State private var inName = ""
    @State private var outName = ""
    @State private var outURL = ""
    @State private var outTrigger = ""
    @State private var cmdName = ""
    @State private var cmdURL = ""
    @State private var cmdAbout = ""

    init(channelId: UInt64, pickChannel: Bool = false) {
        _channelId = State(initialValue: channelId)
        self.pickChannel = pickChannel
    }

    var body: some View {
        Group {
            if client.myRole?.manages ?? false {
                manage
            } else {
                readOnly
            }
        }
        .navigationTitle("Integrations")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { client.askIntegrations() }
    }

    /// For members: who sets these up, and what the commands do.
    var readOnly: some View {
        Form {
            Section {
                ForEach(client.commands) { c in
                    VStack(alignment: .leading, spacing: 2) {
                        Text("/" + c.name).font(.subheadline.weight(.semibold).monospaced())
                        if !c.description.isEmpty { Text(c.description).font(.caption).foregroundStyle(.secondary) }
                    }
                }
            } header: { Text("Slash commands (whole workspace)") } footer: {
                Text("Webhooks and slash commands are set up by an owner or admin of a team server.")
            }
        }
    }

    var manage: some View {
        Form {
            if pickChannel {
                Picker("Channel", selection: $channelId) {
                    ForEach(client.view.visibleChannels(me: client.me ?? 0).filter { $0.kind == .channel }) { c in
                        Text(verbatim: "#" + c.name).tag(c.id)
                    }
                }
                .accessibilityIdentifier("integrationsChannel")
            }
            Section {
                ForEach(client.hooks.filter { $0.channel == channelId && $0.kind == "in" }) { h in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(h.name).font(.subheadline.weight(.semibold))
                        Text(client.hookAddress(h.token)).font(.caption.monospaced()).foregroundStyle(.secondary).textSelection(.enabled)
                    }
                    .swipeActions { Button("Remove", role: .destructive) { client.removeHook(h.token) } }
                    .contextMenu { Button("Copy") { UIPasteboard.general.string = client.hookAddress(h.token) } }
                }
                HStack {
                    TextField("Name, like CI", text: $inName).accessibilityIdentifier("incomingName")
                    Button("Add") { client.addHook(kind: "in", channel: channelId, name: inName); inName = "" }
                        .accessibilityIdentifier("addIncoming")
                }
            } header: { Text("Incoming webhooks") } footer: { Text("Other services post to this channel by sending {\"text\": \"...\"} to the address.") }
            Section {
                ForEach(client.hooks.filter { $0.channel == channelId && $0.kind == "out" }) { h in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(h.name).font(.subheadline.weight(.semibold))
                        Text(h.url + (h.trigger.isEmpty ? "" : " · " + h.trigger)).font(.caption).foregroundStyle(.secondary)
                    }
                    .swipeActions { Button("Remove", role: .destructive) { client.removeHook(h.token) } }
                }
                TextField("Name", text: $outName)
                TextField("https://...", text: $outURL).textInputAutocapitalization(.never).keyboardType(.URL)
                TextField("Trigger word", text: $outTrigger).textInputAutocapitalization(.never)
                Button("Add") { client.addHook(kind: "out", channel: channelId, name: outName, url: outURL, trigger: outTrigger); outName = ""; outURL = ""; outTrigger = "" }
                    .disabled(outURL.isBlank)
            } header: { Text("Outgoing webhooks") } footer: { Text("Each new message here (starting with the trigger word, if there is one) is sent to the address; an answer {\"text\": \"...\"} is posted back.") }
            Section {
                ForEach(client.commands) { c in
                    VStack(alignment: .leading, spacing: 2) {
                        Text("/" + c.name).font(.subheadline.weight(.semibold).monospaced())
                        if !c.description.isEmpty { Text(c.description).font(.caption).foregroundStyle(.secondary) }
                    }
                    .swipeActions { Button("Remove", role: .destructive) { client.removeCommand(c.name) } }
                }
                TextField("/deploy", text: $cmdName).textInputAutocapitalization(.never)
                TextField("https://...", text: $cmdURL).textInputAutocapitalization(.never).keyboardType(.URL)
                TextField("What it does", text: $cmdAbout)
                Button("Add") { client.addCommand(name: cmdName, url: cmdURL, description: cmdAbout); cmdName = ""; cmdURL = ""; cmdAbout = "" }
                    .disabled(cmdName.isBlank || cmdURL.isBlank)
            } header: { Text("Slash commands (whole workspace)") }
        }
    }
}
