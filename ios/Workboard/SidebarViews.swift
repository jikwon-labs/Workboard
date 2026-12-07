import SwiftUI
import UniformTypeIdentifiers
import WorkboardKit

// The Mac sidebar's own things on the iPhone (Sidebar.swift in WorkboardKit
// keeps them in the Mac's format): Favorites on Home, bookmarks over a
// conversation and on a space's Overview, the Overview's cards, a
// conversation's find bar, Labs and the Confetti option's celebration.

/// Home's Favorites: starred Spaces, Folders and Lists, then starred tasks
/// and docs (the Mac's sidebar_favorites, and the Docs hub's starred docs).
struct FavoritesSection: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav

    var body: some View {
        let d = client.data ?? [:]
        let v = client.view
        let places = Favorites.shown(d)
        let tasks = Favorites.starredIds(d, kind: "task").compactMap { id in v.tasks.first { $0.id == id && !$0.archived } }
        let docs = Favorites.starredIds(d, kind: "doc").compactMap { id in v.docs.first { $0.id == id && !$0.archived } }
        if !places.isEmpty || !tasks.isEmpty || !docs.isEmpty {
            Section {
                ForEach(places, id: \.self) { f in
                    row(Favorites.name(d, f), icon: icon(f), id: "favorite-\(key(f))") { open(f) } remove: {
                        client.editLocal { Favorites.toggle(&$0, f) }
                    }
                }
                ForEach(tasks) { t in
                    row(t.name, icon: "checkmark.circle", id: "favorite-task-\(t.id)") { nav.path.append(.task(t.id)) } remove: {
                        client.editLocal { Favorites.toggleStar(&$0, Favorites.taskKey(t.id)) }
                    }
                }
                ForEach(docs) { doc in
                    row(doc.title.isEmpty ? String(localized: "Untitled") : doc.title, icon: "doc.text", id: "favorite-doc-\(doc.id)") { nav.path.append(.doc(doc.id)) } remove: {
                        client.editLocal { Favorites.toggleStar(&$0, Favorites.docKey(doc.id)) }
                    }
                }
            } header: {
                CalmHeader("Favorites")
            }
        }
    }

    func row(_ name: String, icon: String, id: String, open: @escaping () -> Void, remove: @escaping () -> Void) -> some View {
        Button(action: open) {
            HStack(spacing: 12) {
                Image(systemName: icon)
                    .font(.system(size: 15))
                    .foregroundStyle(.secondary)
                    .frame(width: 24)
                Text(verbatim: name).font(.system(size: 17)).lineLimit(1)
                Spacer(minLength: 8)
                Image(systemName: "star.fill").font(.system(size: 11)).foregroundStyle(.yellow)
            }
            .frame(minHeight: 30)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(id)
        .contextMenu {
            Button(action: remove) { Label("Remove from Favorites", systemImage: "star.slash") }
        }
        .swipeActions {
            Button(action: remove) { Label("Remove from Favorites", systemImage: "star.slash") }.tint(.orange)
        }
    }

    func icon(_ f: Favorite) -> String {
        switch f {
        case .space: return "square.grid.2x2"
        case .folder: return "folder"
        case .list: return "list.bullet"
        }
    }

    func key(_ f: Favorite) -> String {
        switch f {
        case .space(let id): return "space-\(id)"
        case .folder(let id): return "folder-\(id)"
        case .list(let id): return "list-\(id)"
        }
    }

    func open(_ f: Favorite) {
        let v = client.view
        switch f {
        case .space(let id): nav.path.append(.space(id))
        case .list(let id): nav.path.append(.list(id))
        case .folder(let id):
            // a folder shows in its space
            if let s = v.spaces.first(where: { $0.folders.contains { $0.id == id } }) { nav.path.append(.space(s.id)) }
        }
    }
}

/// "Add to Favorites" / "Remove from Favorites" for a Space, Folder or List.
struct FavoriteButton: View {
    @Environment(SyncClient.self) private var client
    let place: Favorite

    var body: some View {
        let on = client.data.map { Favorites.has($0, place) } ?? false
        Button {
            client.editLocal { Favorites.toggle(&$0, place) }
        } label: {
            Label(on ? "Remove from Favorites" : "Add to Favorites", systemImage: on ? "star.slash" : "star")
        }
        .accessibilityIdentifier("favoriteButton")
    }
}

/// The same for a starred task or doc ("task:ID", "doc:ID").
struct StarButton: View {
    @Environment(SyncClient.self) private var client
    let key: String

    var body: some View {
        let on = client.data.map { Favorites.isStarred($0, key) } ?? false
        Button {
            client.editLocal { Favorites.toggleStar(&$0, key) }
        } label: {
            Label(on ? "Remove from Favorites" : "Add to Favorites", systemImage: on ? "star.slash" : "star")
        }
        .accessibilityIdentifier("favoriteButton")
    }
}

extension View {
    /// Notes what was opened for the Overview's Recent card (`extra.recent`).
    func notesRecent(_ client: SyncClient, _ key: String) -> some View {
        onAppear { client.editLocal { Recent.note(&$0, key) } }
    }
}

/// A Space's Overview cards over its lists (overview_view): Recent (what I
/// opened in it lately), Docs and the workspace's Bookmarks. Customize in
/// the space's menu turns cards off (`extra.hidden_cards`, mine).
struct SpaceOverviewCards: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(\.openURL) private var openURL
    let space: SpaceView
    @State private var addingBookmark = false

    var body: some View {
        let d = client.data ?? [:]
        let v = client.view
        let me = client.me ?? 0
        if OverviewCards.shows(d, "Recent") {
            let items = Recent.items(d, view: v, lists: Set(space.allListIds)).prefix(8)
            Section {
                if items.isEmpty {
                    Text("Your recently opened items will appear here.").font(.subheadline).foregroundStyle(.secondary)
                }
                ForEach(Array(items), id: \.self) { item in
                    Button { open(item) } label: {
                        HStack(spacing: 12) {
                            Image(systemName: item.kind == "task" ? "checkmark.circle" : item.kind == "doc" ? "doc.text" : "list.bullet")
                                .foregroundStyle(.secondary)
                                .frame(width: 24)
                            Text(verbatim: item.name).lineLimit(1)
                            Spacer(minLength: 8)
                            Text(verbatim: item.place).font(.footnote).foregroundStyle(.secondary).lineLimit(1)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            } header: {
                CalmHeader("Recent")
            }
            .accessibilityIdentifier("overviewRecent")
        }
        if OverviewCards.shows(d, "Docs") {
            let docs = v.docs.filter { $0.space == space.id && $0.parent == nil && !$0.archived && (!$0.isPrivate || $0.owner == me) }
            Section {
                if docs.isEmpty {
                    Text("There are no Docs in this location yet.").font(.subheadline).foregroundStyle(.secondary)
                }
                ForEach(docs) { doc in
                    NavigationLink(value: Nav.Route.doc(doc.id)) {
                        Label { Text(verbatim: doc.title.isEmpty ? String(localized: "Untitled") : doc.title).lineLimit(1) } icon: { Image(systemName: "doc.text") }
                    }
                }
            } header: {
                CalmHeader("Docs")
            }
        }
        if OverviewCards.shows(d, "Bookmarks") {
            let marks = Bookmarks.of(d, channel: nil)
            Section {
                if marks.isEmpty {
                    Text("Bookmarks make it easy to save items or any URL from around the web.").font(.subheadline).foregroundStyle(.secondary)
                }
                ForEach(marks) { b in
                    Button { openBookmark(b.url, nav: nav, openURL: openURL) } label: {
                        Label { Text(verbatim: b.title).lineLimit(1).foregroundStyle(.primary) } icon: { Image(systemName: "bookmark") }
                    }
                    .contextMenu {
                        Text(verbatim: b.url)
                        Button(role: .destructive) { client.edit { d, _ in Bookmarks.remove(&d, id: b.id) } } label: { Label("Remove bookmark", systemImage: "xmark") }
                    }
                }
                .onDelete { idx in
                    let ids = idx.map { marks[$0].id }
                    client.edit { d, _ in for id in ids { Bookmarks.remove(&d, id: id) } }
                }
                Button { addingBookmark = true } label: { Label("Add bookmark", systemImage: "plus") }
                    .disabled(!client.canEdit)
                    .accessibilityIdentifier("overviewAddBookmark")
            } header: {
                CalmHeader("Bookmarks")
            }
            .sheet(isPresented: $addingBookmark) { AddBookmarkSheet(channel: nil) }
        }
    }

    func open(_ item: Recent.Item) {
        switch item.kind {
        case "task": nav.path.append(.task(item.id))
        case "doc": nav.path.append(.doc(item.id))
        default: nav.path.append(.list(item.id))
        }
    }
}

/// Customize: the Overview's cards, each on or off.
struct OverviewCardsMenu: View {
    @Environment(SyncClient.self) private var client

    var body: some View {
        Menu {
            ForEach(OverviewCards.all, id: \.self) { card in
                Toggle(LocalizedStringKey(card), isOn: Binding(
                    get: { client.data.map { OverviewCards.shows($0, card) } ?? true },
                    set: { on in client.editLocal { OverviewCards.set(&$0, card, on: on) } }
                ))
            }
        } label: {
            Label("Customize", systemImage: "slider.horizontal.3")
        }
        .accessibilityIdentifier("overviewCustomize")
    }
}

/// Chat's channels: the ones in no category of mine under Channels, then
/// each of my categories (side_channels.rs), all in the team's order. A
/// channel's menu moves it up or down in the team's order (the workspace
/// owner's) and into or out of a category; a category's heading folds it
/// and its menu renames, moves or deletes it.
struct ChannelCategorySections: View {
    @Environment(SyncClient.self) private var client
    let channels: [ChannelView]
    @State private var prompt: CategoryPrompt?
    @State private var promptName = ""

    enum CategoryPrompt: Identifiable, Equatable {
        case new(channel: UInt64?)
        case rename(UInt64)
        var id: String {
            switch self {
            case .new(let c): return "new-\(c ?? 0)"
            case .rename(let g): return "rename-\(g)"
            }
        }
    }

    var body: some View {
        let d = client.data ?? [:]
        let byId = Dictionary(channels.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        let s = ChannelOrder.sections(d, channels: channels.map(\.id))
        Group {
            if !s.loose.isEmpty || !s.groups.isEmpty {
                Section {
                    rows(s.loose, byId, group: nil)
                } header: {
                    HStack {
                        CalmHeader("Channels")
                        Spacer()
                        Menu {
                            Button { ask(.new(channel: nil)) } label: { Label("New category", systemImage: "folder.badge.plus") }
                                .accessibilityIdentifier("newCategoryButton")
                        } label: {
                            Image(systemName: "ellipsis").frame(width: 28, height: 22)
                        }
                        .accessibilityLabel("Channels settings")
                        .accessibilityIdentifier("channelsMenu")
                    }
                }
            }
            ForEach(s.groups, id: \.0.id) { g, ids in
                Section {
                    if !g.folded { rows(ids, byId, group: g.id) }
                } header: {
                    header(g, count: ids.count, groups: s.groups.map(\.0))
                }
            }
        }
        .alert(prompt.map(title) ?? "", isPresented: Binding(isPresent: $prompt)) {
            TextField("Category name", text: $promptName)
                .accessibilityIdentifier("categoryNameField")
            Button("Cancel", role: .cancel) {}
            Button("Save") { save() }
                .accessibilityIdentifier("categorySave")
        }
    }

    func title(_ p: CategoryPrompt) -> String {
        switch p {
        case .new: return String(localized: "New category")
        case .rename: return String(localized: "Rename category")
        }
    }

    func ask(_ p: CategoryPrompt) {
        if case .rename(let g) = p {
            promptName = ChannelOrder.groups(client.data ?? [:]).first { $0.id == g }?.name ?? ""
        } else {
            promptName = ""
        }
        prompt = p
    }

    func save() {
        let name = promptName.trimmed
        guard let p = prompt, !name.isEmpty else { return }
        switch p {
        case .new(let channel):
            let id = client.newId()
            client.editLocal { ChannelOrder.addGroup(&$0, name: name, channel: channel, id: id) }
        case .rename(let g):
            client.editLocal { ChannelOrder.renameGroup(&$0, group: g, to: name) }
        }
    }

    @ViewBuilder
    func rows(_ ids: [UInt64], _ byId: [UInt64: ChannelView], group: UInt64?) -> some View {
        let owner = client.hasOwnerRights && client.canEdit
        ForEach(ids, id: \.self) { id in
            if let c = byId[id] {
                NavigationLink(value: Nav.Route.channel(c.id)) { ChannelRow(channel: c) }
                    .accessibilityIdentifier("channel-\(c.id)")
                    .sidebarPicked(.channel(c.id))
                    .contextMenu {
                        // Open in New Window (iPad) and Mark as read, as the other conversation rows
                        Section { ChannelMenuItems(channel: c) }
                        menu(c.id, ids: ids, group: group, owner: owner)
                    }
            }
        }
        .onMove(perform: owner ? { from, to in
            guard let f = from.first else { return }
            client.edit { d, _ in ChannelOrder.drag(&d, shown: ids, from: f, to: to) }
        } : nil)
    }

    @ViewBuilder
    func menu(_ id: UInt64, ids: [UInt64], group: UInt64?, owner: Bool) -> some View {
        let i = ids.firstIndex(of: id) ?? 0
        Section {
            Button { client.edit { d, _ in ChannelOrder.move(&d, id: id, up: true, among: ids) } } label: { Label("Move up", systemImage: "arrow.up") }
                .disabled(!owner || i == 0)
            Button { client.edit { d, _ in ChannelOrder.move(&d, id: id, up: false, among: ids) } } label: { Label("Move down", systemImage: "arrow.down") }
                .disabled(!owner || i == ids.count - 1)
        }
        let others = ChannelOrder.groups(client.data ?? [:]).filter { $0.id != group }
        Menu {
            ForEach(others) { g in
                Button(g.name) { client.editLocal { ChannelOrder.setGroup(&$0, channel: id, group: g.id) } }
            }
            Divider()
            Button { ask(.new(channel: id)) } label: { Label("New category", systemImage: "folder.badge.plus") }
        } label: {
            Label("Move to category", systemImage: "folder")
        }
        .accessibilityIdentifier("moveToCategory")
        if group != nil {
            Button { client.editLocal { ChannelOrder.setGroup(&$0, channel: id, group: nil) } } label: {
                Label("Remove from category", systemImage: "folder.badge.minus")
            }
        }
    }

    func header(_ g: ChannelGroupView, count: Int, groups: [ChannelGroupView]) -> some View {
        let i = groups.firstIndex(of: g) ?? 0
        return HStack(spacing: 6) {
            Button {
                withAnimation { client.editLocal { ChannelOrder.setFolded(&$0, group: g.id, !g.folded) } }
            } label: {
                HStack(spacing: 6) {
                    CalmHeader(verbatim: g.name)
                    Image(systemName: "chevron.down")
                        .font(.system(size: 10, weight: .bold))
                        .foregroundStyle(.tertiary)
                        .rotationEffect(.degrees(g.folded ? -90 : 0))
                    if g.folded && count > 0 {
                        Text("\(count)").font(.system(size: 13)).foregroundStyle(.tertiary)
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("category-\(g.id)")
            Spacer()
            Menu {
                Button { ask(.rename(g.id)) } label: { Label("Rename category", systemImage: "pencil") }
                Button { client.editLocal { ChannelOrder.moveGroup(&$0, group: g.id, up: true) } } label: { Label("Move up", systemImage: "arrow.up") }
                    .disabled(i == 0)
                Button { client.editLocal { ChannelOrder.moveGroup(&$0, group: g.id, up: false) } } label: { Label("Move down", systemImage: "arrow.down") }
                    .disabled(i == groups.count - 1)
                Button(role: .destructive) { client.editLocal { ChannelOrder.removeGroup(&$0, group: g.id) } } label: {
                    Label("Delete category", systemImage: "trash")
                }
            } label: {
                Image(systemName: "ellipsis").frame(width: 28, height: 22)
            }
            .accessibilityLabel("Category \(g.name)")
            .accessibilityIdentifier("categoryMenu-\(g.id)")
        }
    }
}

/// Tasks as a CSV file for the Files sheet (Export to CSV).
struct CsvFile: FileDocument, Identifiable {
    static var readableContentTypes: [UTType] { [.commaSeparatedText] }
    let text: String
    let id = UUID()

    init(text: String) { self.text = text }

    init(configuration: ReadConfiguration) throws {
        text = configuration.file.regularFileContents.flatMap { String(data: $0, encoding: .utf8) } ?? ""
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: Data(text.utf8))
    }
}

/// Opens a bookmark: a workboard:// link here, any other in the browser.
@MainActor
func openBookmark(_ link: String, nav: Nav, openURL: OpenURLAction) {
    if let item = ItemLink.parse(link), let last = Nav.path(to: item).last {
        nav.path.append(last)
    } else if let url = URL(string: link) {
        openURL(url)
    }
}

/// A conversation's bookmarks over its messages (bookmark_chip): each
/// opens its link; holding one removes it; + adds another.
struct BookmarksBar: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(\.openURL) private var openURL
    let channelId: UInt64
    let add: () -> Void

    var body: some View {
        let marks = client.data.map { Bookmarks.of($0, channel: channelId) } ?? []
        if !marks.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(marks) { b in
                        Button { openBookmark(b.url, nav: nav, openURL: openURL) } label: {
                            Label {
                                Text(verbatim: b.title).lineLimit(1).frame(maxWidth: 180)
                            } icon: {
                                Image(systemName: "link")
                            }
                            .font(.subheadline)
                            .padding(.horizontal, 12)
                            .frame(height: 32)
                            .background(Capsule().fill(Color(.secondarySystemFill)))
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("bookmark-\(b.id)")
                        .contextMenu {
                            Text(verbatim: b.url)
                            Button { UIPasteboard.general.string = b.url } label: { Label("Copy link", systemImage: "doc.on.doc") }
                            Button(role: .destructive) {
                                client.edit { d, _ in Bookmarks.remove(&d, id: b.id) }
                            } label: { Label("Remove bookmark", systemImage: "xmark") }
                        }
                    }
                    Button(action: add) {
                        Image(systemName: "plus")
                            .font(.subheadline.weight(.semibold))
                            .frame(width: 32, height: 32)
                            .background(Circle().fill(Color(.secondarySystemFill)))
                    }
                    .buttonStyle(.plain)
                    .disabled(!client.canEdit)
                    .accessibilityLabel("Add bookmark")
                    .accessibilityIdentifier("addBookmarkChip")
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 6)
            }
            .background(.bar)
        }
    }
}

/// Adding a bookmark (bookmark_body): the link, then an optional name. In
/// a conversation the ones it has are listed above and the sheet stays
/// open after Add for the next link; the Overview's closes once added.
struct AddBookmarkSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    let channel: UInt64?
    @State private var link = ""
    @State private var name = ""
    @FocusState private var linkFocused: Bool

    var body: some View {
        let marks = channel.flatMap { c in client.data.map { Bookmarks.of($0, channel: c) } } ?? []
        NavigationStack {
            Form {
                if channel != nil && !marks.isEmpty {
                    Section {
                        ForEach(marks) { b in
                            Button {
                                dismiss()
                                openBookmark(b.url, nav: nav, openURL: openURL)
                            } label: {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(verbatim: b.title).foregroundStyle(.primary).lineLimit(1)
                                    Text(verbatim: b.url).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                                }
                            }
                        }
                        .onDelete { idx in
                            let ids = idx.map { marks[$0].id }
                            client.edit { d, _ in for id in ids { Bookmarks.remove(&d, id: id) } }
                        }
                    }
                } else {
                    Section {
                    } footer: {
                        Text("Bookmarks make it easy to save items or any URL from around the web.")
                    }
                }
                Section("Link") {
                    TextField("https://...", text: $link)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .focused($linkFocused)
                        .submitLabel(.done)
                        .onSubmit(add)
                        .accessibilityIdentifier("bookmarkLink")
                }
                Section("Name (optional)") {
                    TextField("Shows the link when left empty", text: $name)
                        .submitLabel(.done)
                        .onSubmit(add)
                        .accessibilityIdentifier("bookmarkName")
                }
            }
            .navigationTitle("Add bookmark")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(channel == nil ? "Cancel" : "Close") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Add", action: add)
                        .disabled(link.isBlank)
                        .accessibilityIdentifier("addBookmarkDone")
                }
            }
            .onAppear { linkFocused = true }
        }
        .presentationDetents([.medium, .large])
    }

    func add() {
        guard !link.isBlank else { return }
        let id = client.newId()
        let ok = client.edit { d, _ in Bookmarks.add(&d, title: name, url: link, channel: channel, id: id) }
        guard ok else { return }
        if channel == nil {
            dismiss()
        } else {
            link = ""
            name = ""
            linkFocused = true
        }
    }
}

/// A conversation's find bar, as in Safari: the field, where it is among
/// the matches ("3/10"), the arrows to the match above and the next one,
/// and Done. Return goes to the next match.
struct ConversationFindBar: View {
    @Binding var text: String
    let counter: String
    let found: Bool
    let step: (Int) -> Void
    let close: () -> Void
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: 4) {
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("Find in conversation", text: $text)
                    .focused($focused)
                    .submitLabel(.search)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                    .onSubmit {
                        step(1)
                        focused = true
                    }
                    .accessibilityIdentifier("findField")
                if !counter.isEmpty {
                    Text(verbatim: counter)
                        .font(.footnote)
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("findCounter")
                }
            }
            .padding(.horizontal, 10)
            .frame(height: 36)
            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Color(.tertiarySystemFill)))
            Button { step(-1) } label: { Image(systemName: "chevron.up").frame(width: 34, height: 36) }
                .disabled(!found)
                .accessibilityLabel("Previous match")
                .accessibilityIdentifier("findPrevious")
            Button { step(1) } label: { Image(systemName: "chevron.down").frame(width: 34, height: 36) }
                .disabled(!found)
                .accessibilityLabel("Next match")
                .accessibilityIdentifier("findNext")
            Button("Done", action: close)
                .fontWeight(.semibold)
                .padding(.leading, 4)
                .accessibilityIdentifier("findDone")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(.bar)
        .onAppear { focused = true }
    }
}

/// Settings > Labs (labs_body): features to try early, each person's own.
struct LabsView: View {
    @Environment(SyncClient.self) private var client

    var body: some View {
        Form {
            Section {
                ForEach(Lab.allCases, id: \.self) { lab in
                    Toggle(LocalizedStringKey(lab.label), isOn: Binding(
                        get: { Lab.isOn(client.data, lab) },
                        set: { on in client.editLocal { Lab.set(&$0, lab, on: on) } }
                    ))
                    .accessibilityIdentifier("lab-\(lab.rawValue)")
                }
            } footer: {
                Text("Try features early. Turn them on or off at any time.")
            }
        }
        .navigationTitle("Labs")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// The Confetti option: a task I just completed gets a burst of confetti
/// and the Mac's toast.
struct CelebrationOverlay: View {
    @Environment(SyncClient.self) private var client

    var body: some View {
        if let c = client.celebration {
            ZStack(alignment: .top) {
                ConfettiBurst().id(c.id).allowsHitTesting(false)
                Text("🎉 Nice! \"\(c.task)\" is complete")
                    .font(.footnote.weight(.medium))
                    .lineLimit(2)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(.regularMaterial, in: Capsule())
                    .padding(.top, 8)
                    .padding(.horizontal, 24)
                    .accessibilityIdentifier("celebrationToast")
                    .onTapGesture { client.celebration = nil }
            }
            .task(id: c.id) {
                try? await Task.sleep(nanoseconds: 3_000_000_000)
                if client.celebration?.id == c.id { client.celebration = nil }
            }
        }
    }
}

/// Bits of paper falling from the top for a few seconds.
private struct ConfettiBurst: View {
    @State private var start = Date()
    private let pieces: [(x: Double, speed: Double, spin: Double, hue: Double, delay: Double)] = (0..<60).map { _ in
        (Double.random(in: 0...1), Double.random(in: 0.35...0.7), Double.random(in: -6...6), Double.random(in: 0...1), Double.random(in: 0...0.5))
    }

    var body: some View {
        TimelineView(.animation) { tl in
            Canvas { ctx, size in
                let t = tl.date.timeIntervalSince(start)
                for p in pieces {
                    let life = t - p.delay
                    guard life > 0 else { continue }
                    let y = -20 + life * p.speed * size.height
                    guard y < size.height + 20 else { continue }
                    let x = p.x * size.width + sin(life * 3 + p.spin) * 18
                    var c = ctx
                    c.translateBy(x: x, y: y)
                    c.rotate(by: .radians(life * p.spin))
                    c.opacity = max(0, 1 - life / 2.6)
                    c.fill(Path(CGRect(x: -4, y: -2.5, width: 8, height: 5)), with: .color(Color(hue: p.hue, saturation: 0.8, brightness: 0.95)))
                }
            }
        }
        .ignoresSafeArea()
    }
}
