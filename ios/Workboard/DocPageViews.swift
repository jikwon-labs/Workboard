// The rest of the Mac's doc page and Docs hub on the iPhone: the line under
// a doc's title (who made it, its words, when it changed), its tags, the
// page's headings to jump to, Move to Space, the meeting note and wiki
// marks, moving a sub page, Link task, the Docs filters and Popular Wikis.
// The rules and the format are the Mac's (WorkboardKit/DocPage.swift).

import SwiftUI
import WorkboardKit

/// Under a doc's title, as the Mac's format bar says it: "author · N
/// words", then when it was last changed and my level in a shared space.
struct DocMetaLine: View {
    @Environment(SyncClient.self) private var client
    let doc: DocView
    let level: SpaceLevel

    var body: some View {
        let n = Edits.docWordCount(doc.body)
        HStack(spacing: 8) {
            Group {
                if let who = client.view.member(doc.owner) {
                    Text("\(who.name) · \(n) words")
                } else {
                    Text("\(n) words")
                }
            }
            .accessibilityIdentifier("docWords")
            Text(verbatim: "·")
            Text("Edited \(Fmt.relative(doc.updated))")
            LevelBadge(level: level)
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .lineLimit(1)
    }
}

/// A doc's tags under its title (the Mac's doc_tags_row). With Edit, a
/// tag's menu removes it and "+ Tag" adds one of the workspace's doc tags
/// or a new one.
struct DocTagsRow: View {
    @Environment(SyncClient.self) private var client
    let doc: DocView
    let can: Bool
    @State private var naming = false
    @State private var newTag = ""

    var body: some View {
        if !doc.tags.isEmpty || can {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(doc.tags, id: \.self) { t in
                        if can {
                            Menu {
                                Button(role: .destructive) {
                                    client.edit { data, _ in Edits.removeDocTag(&data, doc: doc.id, tag: t) }
                                } label: { Label("Remove tag", systemImage: "xmark") }
                            } label: { TagPill(tag: t) }
                                .accessibilityIdentifier("docTag-\(t)")
                        } else {
                            TagPill(tag: t)
                        }
                    }
                    if can { addButton }
                }
            }
            .scrollClipDisabled()
            .alert("New tag", isPresented: $naming) {
                TextField("New tag", text: $newTag)
                    .accessibilityIdentifier("docNewTagField")
                Button("Add") { add(newTag) }
                Button("Cancel", role: .cancel) {}
            }
        }
    }

    @ViewBuilder var addButton: some View {
        let known = client.data.map(Edits.docTags)?.filter { !doc.tags.contains($0) } ?? []
        let label = Text("+ Tag")
            .font(.caption.weight(.medium))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(Capsule().strokeBorder(Color.secondary.opacity(0.35)))
        if known.isEmpty {
            Button { ask() } label: { label }
                .accessibilityIdentifier("docAddTag")
        } else {
            Menu {
                ForEach(known, id: \.self) { t in
                    Button { add(t) } label: { Label(t, systemImage: "tag") }
                }
                Divider()
                Button { ask() } label: { Label("New tag", systemImage: "plus") }
                    .accessibilityIdentifier("docNewTag")
            } label: { label }
                .accessibilityIdentifier("docAddTag")
        }
    }

    func ask() {
        newTag = ""
        naming = true
    }

    func add(_ t: String) {
        client.edit { data, _ in Edits.addDocTag(&data, doc: doc.id, tag: t, ts: nowTs()) }
    }
}

/// The ⋯ menu's "On this page": the page's headings (doc_headings); one
/// picked scrolls the page to it.
struct DocContentsMenu: View {
    let body_: String
    let jump: (Int) -> Void

    var body: some View {
        let headings = Edits.docHeadings(body_)
        if !headings.isEmpty {
            Menu {
                ForEach(headings, id: \.line) { h in
                    Button { jump(h.line) } label: {
                        Label { Text(verbatim: h.text) } icon: { Image(systemName: h.level == 1 ? "textformat.size.larger" : h.level == 2 ? "textformat.size" : "textformat.size.smaller") }
                    }
                }
            } label: { Label("On this page", systemImage: "list.bullet.indent") }
                .accessibilityIdentifier("docContentsMenu")
        }
    }
}

/// The ⋯ menu rows that file a whole doc, for its top page: Move to Space
/// ("Workspace (no Space)" or a space I may edit in, my Personal space
/// only for my own doc on a team server), and the meeting
/// note and wiki marks the Docs filters go by.
struct DocFilingItems: View {
    @Environment(SyncClient.self) private var client
    let doc: DocView

    var body: some View {
        Menu {
            Button { move(nil) } label: { row(String(localized: "Workspace (no Space)"), on: doc.space == nil) }
            ForEach(client.moveSpaces(forDoc: doc.id)) { s in
                Button { move(s.id) } label: { row(s.privateOwner != nil ? String(localized: "Personal") : s.name, on: doc.space == s.id) }
                    .accessibilityIdentifier("moveDocToSpace-\(s.id)")
            }
        } label: { Label("Move to Space", systemImage: "square.stack.3d.up") }
            .accessibilityIdentifier("moveDocToSpaceMenu")
        Button {
            client.edit { data, _ in Edits.setDocMeetingNote(&data, doc: doc.id, !doc.meetingNote) }
        } label: { Label(doc.meetingNote ? "Unmark as Meeting Note" : "Mark as Meeting Note", systemImage: "note.text") }
            .accessibilityIdentifier("docMeetingNoteButton")
        Button {
            client.edit { data, _ in Edits.setDocWiki(&data, doc: doc.id, !doc.wiki) }
        } label: { Label(doc.wiki ? "Unmark as Wiki" : "Mark as Wiki", systemImage: "book.closed") }
            .accessibilityIdentifier("docWikiButton")
    }

    func row(_ name: String, on: Bool) -> some View {
        Label { Text(verbatim: name) } icon: { if on { Image(systemName: "checkmark") } }
    }

    func move(_ space: UInt64?) {
        guard space != doc.space else { return }
        client.edit { data, _ in Edits.moveDocToSpace(&data, doc: doc.id, space: space, ts: nowTs()) }
    }
}

/// A sub page's rows (the Mac's page_edit_items): Move up and Move down
/// among the pages beside it, and Move to another page of the same doc.
struct PageMoveItems: View {
    @Environment(SyncClient.self) private var client
    let page: DocView

    var body: some View {
        let me = client.me ?? 0
        let sibs = client.view.docs.filter { $0.parent == page.parent && (!$0.isPrivate || $0.owner == me) }
        let at = sibs.firstIndex { $0.id == page.id }
        let targets = client.data.map { Edits.pageTargets($0, page: page.id) } ?? []
        Button {
            client.edit { data, _ in Edits.shiftPage(&data, doc: page.id, up: true) }
        } label: { Label("Move up", systemImage: "arrow.up") }
            .disabled(at == nil || at == 0)
            .accessibilityIdentifier("pageUp-\(page.id)")
        Button {
            client.edit { data, _ in Edits.shiftPage(&data, doc: page.id, up: false) }
        } label: { Label("Move down", systemImage: "arrow.down") }
            .disabled(at == nil || at == sibs.count - 1)
            .accessibilityIdentifier("pageDown-\(page.id)")
        let shown = targets.filter { $0 != page.parent }.compactMap { id in client.view.docs.first { $0.id == id } }
        if !shown.isEmpty {
            Menu {
                ForEach(shown) { p in
                    Button {
                        client.edit { data, _ in Edits.movePage(&data, page: page.id, under: p.id, ts: nowTs()) }
                    } label: { Label { Text(verbatim: p.title.isEmpty ? String(localized: "Untitled") : p.title) } icon: { Image(systemName: "doc.text") } }
                        .accessibilityIdentifier("pageMoveTo-\(p.id)")
                }
            } label: { Label("Move to", systemImage: "arrow.turn.down.right") }
                .accessibilityIdentifier("pageMoveMenu-\(page.id)")
        }
    }
}

/// The editor's Link task (the Mac's doc_format_bar): the tasks not in
/// another task or archived, searched by name; one picked goes in at the
/// cursor as a "[task:ID]" mark.
struct LinkTaskRequest: Identifiable {
    let id = UUID()
    let put: (UInt64) -> Void
}

struct LinkTaskSheet: View {
    @Environment(SyncClient.self) private var client
    let request: LinkTaskRequest

    var body: some View {
        let tasks = client.view.tasks.filter { $0.parent == nil && !$0.archived }
        TaskPickerSheet(title: String(localized: "Link task"), tasks: tasks, pick: request.put)
    }
}

// MARK: the Docs hub

/// The Docs filters below Recent, as the Mac's sidebar has them (All Docs
/// is the Docs page itself).
struct DocFiltersSection: View {
    @Environment(SyncClient.self) private var client
    static let shown: [DocFilter] = [.mine, .favorites, .shared, .privateDocs, .meetings, .wikis, .archived]

    var body: some View {
        let docs = filterDocs(client)
        let me = client.me ?? 0
        let starred = Set(client.data.map(Favorites.starred) ?? [])
        Section {
            ForEach(Self.shown, id: \.self) { f in
                NavigationLink(value: Nav.Route.docsFilter(f.rawValue)) {
                    HStack(spacing: 14) {
                        Image(systemName: f.icon).font(.system(size: 17)).foregroundStyle(.secondary).frame(width: 26)
                        Text(LocalizedStringKey(f.label)).font(.system(size: 16))
                        Spacer()
                        Text("\(docs.filter { f.lists($0, me: me, starred: starred) }.count)").font(.system(size: 15)).foregroundStyle(.secondary).monospacedDigit()
                    }
                    .frame(minHeight: 32)
                }
                .accessibilityIdentifier("docsFilter-\(f.rawValue)")
            }
        } header: {
            CalmHeader("Filters")
        }
    }
}

/// Popular Wikis: the five most opened in the last 30 days (popular_wikis).
struct PopularWikisSection: View {
    @Environment(SyncClient.self) private var client

    var body: some View {
        let wikis = Edits.popularWikis(client.linkableDocs, now: nowTs()).prefix(5)
        if !wikis.isEmpty {
            Section {
                ForEach(Array(wikis), id: \.doc.id) { w in
                    NavigationLink(value: Nav.Route.doc(w.doc.id)) {
                        HStack(spacing: 14) {
                            Image(systemName: "book.closed").font(.system(size: 17)).foregroundStyle(.secondary).frame(width: 26)
                            Text(verbatim: w.doc.title.isEmpty ? String(localized: "Untitled") : w.doc.title).font(.system(size: 16)).lineLimit(1)
                            Spacer()
                            Text("\(w.opens)").font(.system(size: 15)).foregroundStyle(.secondary).monospacedDigit()
                                .accessibilityLabel(Text("\(w.opens) views in the last 30 days"))
                        }
                        .frame(minHeight: 32)
                    }
                    .accessibilityIdentifier("popularWiki-\(w.doc.id)")
                }
            } header: {
                CalmHeader("Popular Wikis")
            }
        }
    }
}

/// The docs the filters go through: the ones I may see, archived ones too.
@MainActor
func filterDocs(_ client: SyncClient) -> [DocView] {
    let me = client.me ?? 0
    let hidden = Set(client.view.spaces.filter { $0.privateOwner != nil && $0.privateOwner != me }.map(\.id))
    let archived = client.data.map(Edits.archivedDocs) ?? []
    return (client.linkableDocs + archived.filter { d in (!d.isPrivate || d.owner == me) && (d.space.map { !hidden.contains($0) } ?? true) })
}

/// One Docs filter's docs, newest first, narrowed by a tag as the Mac's
/// Tags button does. Archived docs come back with Unarchive.
struct DocsFilterView: View {
    @Environment(SyncClient.self) private var client
    let filter: DocFilter
    @State private var tag: String?

    var body: some View {
        let me = client.me ?? 0
        let starred = Set(client.data.map(Favorites.starred) ?? [])
        let docs = filterDocs(client).filter { filter.lists($0, me: me, starred: starred) && (tag.map($0.tags.contains) ?? true) }
            .sorted { $0.updated > $1.updated }
        let tags = client.data.map(Edits.docTags) ?? []
        let name = String(localized: String.LocalizationValue(filter.label))
        List {
            CalmTitle(verbatim: name, icon: Image(systemName: filter.icon).font(.system(size: 24)).foregroundStyle(.secondary))
            Section {
                ForEach(docs) { d in
                    if filter == .archived { ArchivedDocRow(doc: d) } else { DocRow(doc: d) }
                }
            }
            if docs.isEmpty {
                EmptyNote(title: "No Docs here yet", systemImage: filter.icon).listRowBackground(Color.clear)
            }
        }
        .calmList()
        .calmBar(name)
        .toolbar {
            if !tags.isEmpty {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Button { tag = nil } label: { Label { Text("Any tag") } icon: { if tag == nil { Image(systemName: "checkmark") } } }
                        ForEach(tags, id: \.self) { t in
                            Button { tag = t } label: { Label { Text(verbatim: t) } icon: { if tag == t { Image(systemName: "checkmark") } } }
                        }
                    } label: {
                        Image(systemName: tag == nil ? "tag" : "tag.fill")
                    }
                    .accessibilityLabel(tag.map { String(localized: "Tag: \($0)") } ?? String(localized: "Tags"))
                    .accessibilityIdentifier("docsTagFilter")
                }
            }
        }
    }
}

/// An archived doc: it no longer opens, its ⋯ brings it back to Docs.
struct ArchivedDocRow: View {
    @Environment(SyncClient.self) private var client
    let doc: DocView

    var body: some View {
        HStack(spacing: 14) {
            Image(systemName: "doc.text").font(.system(size: 19)).foregroundStyle(.tertiary).frame(width: 26)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: doc.title.isEmpty ? String(localized: "Untitled") : doc.title).font(.system(size: 16)).lineLimit(1)
                Text("Edited \(Fmt.relative(doc.updated))").font(.system(size: 13)).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer()
            if client.canEdit && client.level(ofDoc: doc.id) >= .edit {
                Menu {
                    Button { unarchive() } label: { Label("Unarchive", systemImage: "tray.and.arrow.up") }
                        .accessibilityIdentifier("unarchiveDoc-\(doc.id)")
                } label: {
                    Image(systemName: "ellipsis").font(.system(size: 17)).foregroundStyle(.secondary).frame(width: 36, height: 36).contentShape(Rectangle())
                }
                .accessibilityLabel("More")
                .accessibilityIdentifier("archivedDocMenu-\(doc.id)")
            }
        }
        .padding(.vertical, 3)
        // a container of its own: iOS 27 gives a plain stack's identifier
        // to everything in it, the ⋯ menu's "archivedDocMenu-" too
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("archivedDoc-\(doc.id)")
    }

    func unarchive() {
        if client.edit({ data, _ in Edits.setDocArchived(&data, doc: doc.id, false, ts: nowTs()) }) {
            client.showNotice(String(localized: "Moved back to Docs"))
        }
    }
}

extension DocFilter {
    var icon: String {
        switch self {
        case .all: return "doc.text"
        case .mine: return "person"
        case .favorites: return "star"
        case .shared: return "person.2"
        case .privateDocs: return "lock"
        case .meetings: return "note.text"
        case .wikis: return "book.closed"
        case .archived: return "archivebox"
        }
    }
}
