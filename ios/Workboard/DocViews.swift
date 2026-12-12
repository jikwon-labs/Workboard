import SwiftUI
import WorkboardKit

/// Docs: the newest ones, then each space's docs a tap away. The "+"
/// starts a new doc.
struct DocsView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @State private var folderPrompt: DocFolderPrompt?
    @State private var deletingFolder: UInt64?
    /// Reorder folders, from a folder's menu: the folders get drag handles
    @State private var reordering: EditMode = .inactive

    var body: some View {
        let v = client.view
        let docs = topDocs(client)
        let recent = docs.sorted { $0.updated > $1.updated }.prefix(5)
        let spaces = v.visibleSpaces(me: client.me ?? 0)
        let noSpace = docs.filter { d in !spaces.contains { $0.id == d.space } }
        List {
            CalmTitle(place: .docs)
            if docs.isEmpty {
                EmptyNote(title: "No docs yet", systemImage: "doc.text").listRowBackground(Color.clear)
            }
            if !recent.isEmpty {
                Section {
                    ForEach(Array(recent)) { d in DocRow(doc: d) }
                } header: {
                    CalmHeader("Recent")
                }
            }
            DocFiltersSection()
            DocFoldersSection(prompt: $folderPrompt, deleting: $deletingFolder, reordering: $reordering)
            if !docs.isEmpty {
                Section {
                    ForEach(spaces) { s in
                        let n = docs.filter { $0.space == s.id }.count
                        if n > 0 {
                            NavigationLink(value: Nav.Route.docsIn(space: s.id)) {
                                spaceRow(Text(s.privateOwner != nil ? String(localized: "Personal") : s.name), space: s, count: n)
                            }
                            .accessibilityIdentifier("docsIn-\(s.id)")
                        }
                    }
                    if !noSpace.isEmpty {
                        NavigationLink(value: Nav.Route.docsIn(space: nil)) {
                            spaceRow(Text("No space"), space: nil, count: noSpace.count)
                        }
                        .accessibilityIdentifier("docsIn-none")
                    }
                } header: {
                    CalmHeader("By space")
                }
            }
            PopularWikisSection()
        }
        .calmList()
        .environment(\.editMode, $reordering)
        .calmBar(String(localized: "Docs"))
        .toolbar {
            if reordering.isEditing {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Done") { withAnimation { reordering = .inactive } }
                        .accessibilityIdentifier("reorderDone")
                }
            }
        }
        .floatingAdd("New doc", id: "newDocButton", allowed: !reordering.isEditing, action: newDoc)
        .docFolderPrompt($folderPrompt)
        .confirmDeleteDocFolder($deletingFolder)
    }

    func spaceRow(_ name: Text, space: SpaceView?, count: Int) -> some View {
        HStack(spacing: 14) {
            SpaceBadge(space, size: 24).frame(width: 26)
            name.font(.system(size: 16))
            Spacer()
            Text("\(count)").font(.system(size: 15)).foregroundStyle(.secondary).monospacedDigit()
        }
        .frame(minHeight: 32)
    }

    func newDoc() {
        let id = client.newId()
        let space = client.editableSpaces.first { $0.privateOwner == nil }?.id
        guard client.edit({ d, me in Edits.addDoc(&d, title: "Untitled", space: space, me: me, id: id, ts: nowTs()) }) else { return }
        nav.newDoc = id
        nav.path.append(.doc(id))
    }
}

/// Docs with no page above them (sub pages are listed in their page; one
/// whose page is gone shows here too).
@MainActor
func topDocs(_ client: SyncClient) -> [DocView] {
    let all = client.view.visibleDocs(me: client.me ?? 0)
    let ids = Set(all.map(\.id))
    return all.filter { $0.parent.map { !ids.contains($0) } ?? true }
}

/// One space's docs (or the docs in no space).
struct DocsInSpaceView: View {
    @Environment(SyncClient.self) private var client
    let spaceId: UInt64?

    var body: some View {
        let v = client.view
        let spaces = v.visibleSpaces(me: client.me ?? 0)
        let space = spaces.first { $0.id == spaceId }
        let docs = topDocs(client).filter { d in spaceId == nil ? !spaces.contains { $0.id == d.space } : d.space == spaceId }
            .sorted { $0.updated > $1.updated }
        let name = space.map { $0.privateOwner != nil ? String(localized: "Personal") : $0.name } ?? String(localized: "No space")
        List {
            CalmTitle(verbatim: name, icon: SpaceBadge(space, size: 30))
            Section {
                ForEach(docs) { d in DocRow(doc: d) }
            }
            if docs.isEmpty {
                EmptyNote(title: "No docs yet", systemImage: "doc.text").listRowBackground(Color.clear)
            }
        }
        .calmList()
        .calmBar(name)
    }
}

/// A doc: its icon, title, and who changed it when.
struct DocRow: View {
    @Environment(SyncClient.self) private var client
    let doc: DocView

    var body: some View {
        let all = client.view.visibleDocs(me: client.me ?? 0)
        let pages = all.filter { $0.parent == doc.id }.count
        NavigationLink(value: Nav.Route.doc(doc.id)) {
            HStack(spacing: 14) {
                Image(systemName: "doc.text").font(.system(size: 19)).foregroundStyle(.tertiary).frame(width: 26)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(doc.title.isEmpty ? String(localized: "Untitled") : doc.title).font(.system(size: 16)).lineLimit(1)
                        if doc.isPrivate { Image(systemName: "lock.fill").font(.caption2).foregroundStyle(.secondary) }
                    }
                    HStack(spacing: 4) {
                        if let who = client.view.member(doc.owner) { Text(verbatim: who.name + " ·") }
                        Text("Edited \(Fmt.relative(doc.updated))")
                        if pages > 0 { Text(pages == 1 ? "· 1 page" : "· \(pages) pages") }
                    }
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                }
            }
            .padding(.vertical, 3)
        }
        .accessibilityIdentifier("doc-\(doc.id)")
        .contextMenu { ItemMenuItems(route: .doc(doc.id)) }
        .windowDrag(.doc(doc.id))
        .sidebarPicked(.doc(doc.id))
    }
}

/// Reads a doc; Edit opens the formatting editor.
struct DocDetailView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(\.dismiss) private var dismiss
    let docId: UInt64
    @State private var confirmDelete = false
    @State private var editing = false
    @State private var title = ""
    @State private var draft = ""
    @State private var bodyFocused = false
    @State private var showVersions = false
    @State private var folderPrompt: DocFolderPrompt?
    /// Who else reads the page, their pointers (HereViews.swift).
    @State private var hereLens = HereLens(.doc)
    /// The AI writing for this page, while it shows.
    @State private var aiRequest: AIRequest?
    /// A table open to edit (DocTableViews.swift).
    @State private var tableEdit: TableEdit?
    /// The editor's Link task, while its task list shows.
    @State private var linkTask: LinkTaskRequest?
    /// A heading picked in "On this page", to scroll to (its line).
    @State private var jumpTo: Int?
    /// The words in the text being written, as last counted.
    @State private var words: Int?
    /// The comment card open at the top (DocCommentViews.swift).
    @State private var card: DocCard?
    /// Reading in the read-only text, to select some of it to comment on.
    @State private var selecting = false
    /// The list of the doc's comments, while it shows.
    @State private var showComments = false
    /// A comment's stretch for the editor or the selectable text to scroll to.
    @State private var reveal: DocCommentReveal?
    @Environment(\.openURL) private var openURL
    @Environment(\.horizontalSizeClass) private var sizeClass

    var body: some View {
        if let d = client.view.docs.first(where: { $0.id == docId }) {
            // shared with me to view or comment: read it, and delete it when I made it
            let level = client.level(ofDoc: d.id)
            let can = client.canEdit && level >= .edit
            // shared with me to comment: comments on the text, but no reactions
            let canComment = client.canEdit && level >= .comment
            Group {
                if editing {
                    VStack(spacing: 0) {
                        TextField("Title", text: $title)
                            .font(.title2.bold())
                            .padding(.horizontal, 20)
                            .padding(.top, 12)
                            .accessibilityIdentifier("docTitleField")
                        // the Mac's format bar counts the words being written
                        // (again once typing pauses, off the main thread: a
                        // long doc took a while to count on every letter)
                        let count = words ?? Edits.docWordCount(draft)
                        Group {
                            if let who = client.view.member(d.owner) {
                                Text("\(who.name) · \(count) words")
                            } else {
                                Text("\(count) words")
                            }
                        }
                        .task(id: draft) {
                            if words != nil { try? await Task.sleep(nanoseconds: 300_000_000) }
                            guard !Task.isCancelled else { return }
                            let text = draft
                            let n = await Task.detached(priority: .utility) { Edits.docWordCount(text) }.value
                            guard !Task.isCancelled else { return }
                            words = n
                        }
                        .onDisappear { words = nil }
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 20)
                        .padding(.top, 2)
                        .accessibilityIdentifier("docWords")
                        // formatting shows while typing; a bar above the keyboard adds it
                        DocEditor(text: $draft, focus: $bodyFocused, title: title, onAI: client.aiOffered && client.canEdit ? { how, range, was in
                            aiRequest = AIRequest(ask: .write(how: how, text: was, title: title), title: NSLocalizedString(AI.actionLabel(how), comment: ""),
                                                  use: .editor(range: range, was: was, how: how, put: putInDraft))
                        } : nil, onTable: { tableEdit = TableEdit(block: $0, inEditor: true) }, onSubPage: can ? {
                            // what was written is kept, then the new page opens to write in
                            DispatchQueue.main.async {
                                save(d)
                                addPage(d)
                            }
                        } : nil, onLinkTask: can ? { put in linkTask = LinkTaskRequest(put: put) } : nil,
                        comments: d.comments, onComment: canComment ? { q, at in card = .new(quote: q, at: at) } : nil,
                        onOpenComment: { card = .comment($0) }, reveal: reveal)
                    }
                } else if selecting {
                    // the text as the editor shows it, to select some of it
                    // and choose Comment
                    VStack(spacing: 0) {
                        Text("Select the text to comment on, then choose Comment.")
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 20)
                            .padding(.vertical, 8)
                            .background(Color(.secondarySystemBackground))
                            .accessibilityIdentifier("docSelectHint")
                        DocEditor(text: .constant(d.body), focus: .constant(false), readOnly: true, comments: d.comments,
                                  onComment: canComment ? { q, at in card = .new(quote: q, at: at) } : nil,
                                  onOpenComment: { card = .comment($0) }, reveal: reveal)
                    }
                } else {
                    ScrollViewReader { proxy in
                    ScrollView {
                        VStack(alignment: .leading, spacing: 12) {
                            Text(d.title.isEmpty ? String(localized: "Untitled") : d.title).font(.title2.bold())
                            // emoji reactions to the doc (DocCommentViews.swift)
                            DocReactionsRow(doc: d, can: can)
                            DocMetaLine(doc: d, level: level)
                            DocTagsRow(doc: d, can: can)
                            if d.body.isEmpty {
                                Text("This doc is empty.").foregroundStyle(.secondary).accessibilityIdentifier("docBody")
                            } else {
                                // with Edit, a checkbox ticks and a table opens to edit, as on the Mac
                                MarkdownBody(text: d.body,
                                             // (the doc as it is when ticked: the body is
                                             // compared by its text alone)
                                             onToggle: can ? { line in toggle(docId, line: line) } : nil,
                                             onTable: can ? { tableEdit = TableEdit(block: $0, inEditor: false) } : nil,
                                             // the comments' stretches, highlighted; a tap opens one
                                             marks: DocComments.marks(d.body, d.comments))
                                    .equatable()
                                    .environment(\.openURL, OpenURLAction { url in
                                        if url.scheme == "wbdoccomment", let id = url.host.flatMap({ UInt64($0) }) {
                                            card = .comment(id)
                                        } else {
                                            openURL(url)
                                        }
                                        return .handled
                                    })
                                    // a long press switches to text that selects, to comment
                                    // on some of it (without Comment, the text copies)
                                    .modifier(DocBodyPress(comment: canComment) { selecting = true })
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    // read as one text, like the plain body was
                                    .accessibilityElement(children: .ignore)
                                    .accessibilityLabel(d.body)
                                    .accessibilityAddTraits(.isStaticText)
                                    .accessibilityIdentifier("docBody")
                            }
                            // in the order the Mac keeps them (its Move up and Move down)
                            let pages = client.view.docs.filter { $0.parent == d.id && (!$0.isPrivate || $0.owner == client.me) }
                            if !pages.isEmpty {
                                Divider()
                                Text("Pages").font(.headline)
                                ForEach(pages) { p in
                                    NavigationLink(value: Nav.Route.doc(p.id)) {
                                        Label(p.title.isEmpty ? String(localized: "Untitled") : p.title, systemImage: "doc.text")
                                    }
                                    .accessibilityIdentifier("page-\(p.id)")
                                    .contextMenu { if can { PageMoveItems(page: p) } }
                                }
                            }
                        }
                        .padding(20)
                        .background(HereProbe(lens: hereLens))
                    }
                    .hereSurface(.doc(d.id), lens: hereLens)
                    // links an AI chat saved here has open on top of it
                    .aiLinks(client, nav)
                    .onChange(of: jumpTo) { _, line in
                        guard let line else { return }
                        withAnimation { proxy.scrollTo("docLine-\(line)", anchor: .top) }
                        jumpTo = nil
                    }
                    }
                }
            }
            // the comment card, over the top of the doc
            .overlay(alignment: sizeClass == .regular ? .topTrailing : .top) {
                if card != nil {
                    DocCommentCard(doc: d, text: editing ? draft : d.body, canComment: canComment, card: $card)
                        .transition(.move(edge: .top).combined(with: .opacity))
                }
            }
            .animation(.easeOut(duration: 0.2), value: card)
            // a notification or Inbox row of a comment opens its card at its stretch
            .onChange(of: nav.docComment, initial: true) { showAskedComment(d) }
            .sheet(isPresented: $showComments) {
                DocCommentsSheet(docId: d.id, text: editing ? draft : d.body, canComment: canComment,
                                 select: editing || selecting ? nil : { selecting = true }) { id in
                    card = .comment(id)
                    scrollToComment(id, in: d)
                }
            }
            // writing or reading, the others see I'm on the page
            .hereEnter(.doc(d.id))
            .onAppear {
                // an open counts for Popular Wikis, as on the Mac (with
                // Edit only: the server would put it back otherwise)
                if can { client.edit { data, me in Edits.countDocView(&data, doc: d.id, me: me, now: nowTs(), newId: client.newId) } }
                // a doc just made with the New button opens for writing
                // and an empty page too, as on the Mac (one with pages of
                // its own still reads, to list them)
                let empty = d.body.isEmpty && can && !client.view.docs.contains { $0.parent == d.id }
                if nav.newDoc == d.id || (empty && !editing) {
                    if nav.newDoc == d.id { nav.newDoc = nil }
                    title = d.title
                    draft = d.body
                    editing = true
                    bodyFocused = true
                }
            }
            .onDisappear {
                // taken off screen while writing (a notification opened a
                // chat or a task in its place): what was written is kept,
                // as the task and meeting screens keep theirs
                if editing && can { save(d) }
            }
            // the app put away while writing: what is written is saved
            // (still writing when coming back)
            .saveOnLeavingApp(client) { editing && can && keep(d) }
            .navigationTitle(editing ? "Editing" : "")
            .notesRecent(client, "doc:\(docId)")
            .navigationBarTitleDisplayMode(.inline)
            .navigationBarBackButtonHidden(editing)
            .toolbar {
                if selecting && !editing {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Done") { selecting = false }
                            .accessibilityIdentifier("docSelectDone")
                    }
                } else if editing {
                    CancelButton { editing = false }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Done") { save(d) }
                            .disabled(!can)
                            .accessibilityIdentifier("docDone")
                    }
                } else {
                    if client.aiOffered && can {
                        ToolbarItem(placement: .topBarTrailing) {
                            Menu {
                                let actions = AI.docActions(text: d.body, title: d.title)
                                Section("On the whole page") {
                                    if actions.isEmpty { Text("Write something or give the page a title first.") }
                                    AIWriteRows(actions: actions) { how in
                                        aiRequest = AIRequest(ask: .write(how: how, text: d.body, title: d.title), title: NSLocalizedString(AI.actionLabel(how), comment: ""),
                                                              use: .doc(d.id, range: nil, was: d.body, how: how))
                                    }
                                }
                            } label: {
                                Image(systemName: "sparkles")
                            }
                            .accessibilityLabel("Write with AI")
                            .accessibilityIdentifier("docAIMenu")
                        }
                    }
                    // the doc's comments, with how many
                    ToolbarItem(placement: .topBarTrailing) {
                        let n = DocComments.threads(d.comments).count
                        Button { showComments = true } label: {
                            Image(systemName: n > 0 ? "text.bubble.fill" : "text.bubble")
                                .overlay(alignment: .topTrailing) {
                                    if n > 0 {
                                        Text(verbatim: "\(min(n, 99))")
                                            .font(.system(size: 9, weight: .bold))
                                            .foregroundStyle(.white)
                                            .padding(.horizontal, 3)
                                            .frame(minWidth: 14, minHeight: 14)
                                            .background(Capsule().fill(Color.orange))
                                            .offset(x: 8, y: -6)
                                    }
                                }
                        }
                        .accessibilityLabel(n == 1 ? "1 comment" : "\(n) comments")
                        .accessibilityIdentifier("docCommentsButton")
                    }
                    if level >= .edit {
                        ToolbarItem(placement: .topBarTrailing) {
                            Button("Edit") {
                                title = d.title
                                draft = d.body
                                editing = true
                                bodyFocused = true
                                selecting = false
                            }
                            .disabled(!can)
                            .accessibilityIdentifier("docEdit")
                        }
                    }
                    ToolbarItem(placement: .topBarTrailing) {
                        Menu {
                            Section {
                                DocContentsMenu(body_: d.body) { jumpTo = $0 }
                                StarButton(key: Favorites.docKey(d.id))
                                Button { copyLink(d) } label: { Label("Copy link", systemImage: "link") }
                                    .accessibilityIdentifier("copyDocLinkButton")
                                Button { export(d) } label: { Label("Export as Markdown", systemImage: "square.and.arrow.up") }
                                    .accessibilityIdentifier("exportDocButton")
                                Button { showVersions = true } label: { Label("Version history", systemImage: "clock.arrow.circlepath") }
                                    .accessibilityIdentifier("docVersionsButton")
                            }
                            Section {
                                // (shared with me to view or comment: none of these)
                                if can {
                                    Button { addPage(d) } label: { Label("Add sub page", systemImage: "doc.badge.plus") }
                                        .accessibilityIdentifier("addPageButton")
                                    Button { duplicate(d) } label: { Label("Duplicate", systemImage: "plus.square.on.square") }
                                        .accessibilityIdentifier("duplicateDocButton")
                                    if d.parent == nil {
                                        MoveToFolderMenu(doc: d, prompt: $folderPrompt)
                                        DocFilingItems(doc: d)
                                    } else {
                                        PageMoveItems(page: d)
                                    }
                                }
                                Button {
                                    let id = client.newId()
                                    client.edit { data, _ in Edits.saveDocAsTemplate(&data, doc: d.id, id: id) }
                                } label: { Label("Save as template", systemImage: "square.on.square") }
                                if can && d.owner == client.me {
                                    Button {
                                        client.edit { data, _ in Edits.setDocPrivate(&data, doc: d.id, !d.isPrivate, ts: nowTs()) }
                                    } label: { Label(d.isPrivate ? "Share with everyone" : "Make private", systemImage: d.isPrivate ? "lock.open" : "lock") }
                                        .accessibilityIdentifier("docPrivateButton")
                                }
                            }
                            Section {
                                if can {
                                    Button {
                                        if client.edit({ data, _ in Edits.setDocArchived(&data, doc: d.id, true, ts: nowTs()) }) { dismiss() }
                                    } label: { Label("Archive", systemImage: "archivebox") }
                                        .accessibilityIdentifier("archiveDocButton")
                                }
                                // (one I made I may delete wherever I see it)
                                if client.canDelete(doc: d.id) {
                                    Button(role: .destructive) { confirmDelete = true } label: { Label("Delete doc", systemImage: "trash") }
                                        .accessibilityIdentifier("deleteDocButton")
                                }
                            }
                        } label: {
                            Image(systemName: "ellipsis.circle")
                        }
                        .disabled(!client.canEdit)
                        .accessibilityLabel("More")
                        .accessibilityIdentifier("docMoreMenu")
                    }
                }
            }
            .sheet(isPresented: $showVersions) {
                DocVersionsView(docId: d.id)
            }
            .docFolderPrompt($folderPrompt)
            .sheet(item: $aiRequest) { AIResultSheet(request: $0) }
            .sheet(item: $linkTask) { LinkTaskSheet(request: $0) }
            .sheet(item: $tableEdit) { e in
                DocTableEditor(table: e.block.table) { putTable(e, $0) } remove: { putTable(e, nil) }
            }
            .confirmationDialog("Delete this doc?", isPresented: $confirmDelete, titleVisibility: .visible) {
                Button("Delete", role: .destructive) {
                    if client.trashDoc(d.id) { dismiss() }
                }
                .accessibilityIdentifier("confirmDeleteDoc")
            } message: {
                Text("It's removed for everyone, with its sub pages. You can restore it from Trash in Settings.")
            }
        } else {
            EmptyNote(title: "This doc is gone", systemImage: "doc.text")
        }
    }

    /// The comment a notification or Inbox row asked for (Nav.docComment):
    /// its card opens and its stretch scrolls into view.
    func showAskedComment(_ d: DocView) {
        guard let ask = nav.docComment, ask.doc == docId else { return }
        nav.docComment = nil
        card = .comment(ask.comment)
        // once the doc is laid out
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { scrollToComment(ask.comment, in: d) }
    }

    /// Scrolls comment `id`'s stretch into view: in the editor or the
    /// selectable text, or to its line while reading.
    func scrollToComment(_ id: UInt64, in d: DocView) {
        if editing || selecting {
            reveal = DocCommentReveal(id: id, seq: (reveal?.seq ?? 0) + 1)
            return
        }
        guard let m = DocComments.marks(d.body, d.comments).first(where: { $0.id == id }) else { return }
        jumpTo = MarkdownBody.row(d.body, scalar: m.range.lowerBound)
    }

    /// Puts the AI's writing in the text being edited, in place of what it
    /// was asked on or below it; why not when that text changed meanwhile.
    func putInDraft(_ answer: String, _ range: Range<Int>?, _ was: String, _ replace: Bool) -> String? {
        guard let at = AI.findAgain(draft, range: range, was: was) else { return AI.changed }
        draft = AI.splice(draft, at: at, new: answer, replace: replace).text
        return nil
    }

    /// Opens a page on top of this doc.
    func path(append id: UInt64) {
        nav.path.append(.doc(id))
    }

    /// A new page under this doc, opened to write in.
    func addPage(_ d: DocView) {
        let id = client.newId()
        if client.edit({ data, me in Edits.addPage(&data, parent: d.id, me: me, id: id, ts: nowTs()) }) {
            nav.newDoc = id
            path(append: id)
        }
    }

    /// A checkbox ticked while reading: the doc saved with that line changed.
    func toggle(_ id: UInt64, line: Int) {
        guard let d = client.view.docs.first(where: { $0.id == id }) else { return }
        let body = DocFormat.toggleCheck(d.body, line: line)
        if body != d.body { _ = client.saveDoc(d.id, title: d.title, body: body) }
    }

    /// An edited table (nil: deleted) put back where it came from: in the
    /// text being written, or saved in the doc (found again if the doc
    /// changed meanwhile; not when that table itself changed).
    func putTable(_ e: TableEdit, _ table: DocTable?) {
        func put(_ text: String, _ lines: Range<Int>) -> String {
            table.map { DocTable.replacing(lines, in: text, with: $0) } ?? DocTable.removing(lines, in: text)
        }
        if e.inEditor {
            guard let lines = DocTable.find(e.block, in: draft) else { return }
            draft = put(draft, lines)
            return
        }
        guard let d = client.view.docs.first(where: { $0.id == docId }) else { return }
        guard let lines = DocTable.find(e.block, in: d.body) else {
            client.showNotice(String(localized: "The table changed meanwhile. Try again."))
            return
        }
        _ = client.saveDoc(d.id, title: d.title, body: put(d.body, lines))
    }

    /// The doc's workboard:// link, which opens it here and on the Mac.
    func copyLink(_ d: DocView) {
        UIPasteboard.general.string = ItemLink.doc(d.id).url
        client.showNotice(String(localized: "Link copied"))
    }

    /// The doc and its pages as one Markdown file, the Mac's export, handed
    /// to the share sheet (Save to Files, AirDrop, Mail...).
    func export(_ d: DocView) {
        guard let data = client.data, let text = Edits.docMarkdown(data, doc: d.id), let name = Edits.docExportName(data, doc: d.id) else { return }
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("Docs export", isDirectory: true)
        let file = dir.appendingPathComponent(name)
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            try Data(text.utf8).write(to: file, options: .atomic)
        } catch {
            client.showNotice(String(localized: "Couldn't save the file"))
            return
        }
        shareFile(file)
    }

    /// A copy of the doc with its pages, right after it, opened in its place.
    func duplicate(_ d: DocView) {
        var copy: UInt64?
        client.edit { data, me in copy = Edits.duplicateDoc(&data, doc: d.id, me: me, ts: nowTs(), newId: client.newId) }
        guard let copy else { return }
        client.showNotice(String(localized: "Doc duplicated"))
        if nav.path.last == .doc(d.id) {
            nav.path[nav.path.count - 1] = .doc(copy)
        } else {
            nav.path.append(.doc(copy))
        }
    }

    /// Save what is written without leaving the editor; true when it changed.
    func keep(_ d: DocView) -> Bool {
        guard client.canEdit, title != d.title || draft != d.body else { return false }
        return client.saveDoc(d.id, title: title, body: draft)
    }

    func save(_ d: DocView) {
        // the text before and after are kept in the doc's Version history
        let ok = client.canEdit && (client.saveDoc(d.id, title: title, body: draft) || (title == d.title && draft == d.body))
        if ok { editing = false }
    }
}

/// A doc's Version history: earlier texts, newest first, with who wrote
/// them; one opens read-only with Restore this version (as on the Mac).
struct DocVersionsView: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let docId: UInt64

    var body: some View {
        NavigationStack {
            Group {
                if let d = client.view.docs.first(where: { $0.id == docId }), !d.versions.isEmpty {
                    List {
                        Section {
                            ForEach(d.versions) { v in
                                NavigationLink {
                                    DocVersionDetail(docId: docId, versionId: v.id)
                                } label: {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(Fmt.time(v.at))
                                        Text(versionAuthor(v, client)).font(.caption).foregroundStyle(.secondary)
                                    }
                                }
                                .accessibilityIdentifier("docVersion-\(v.id)")
                            }
                        } footer: {
                            Text("Earlier texts of this doc, kept when someone stops editing it.")
                        }
                    }
                } else {
                    EmptyNote(title: "No versions yet", systemImage: "clock.arrow.circlepath",
                              detail: "One is kept each time the doc is changed.")
                }
            }
            .navigationTitle("Version history")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }
    }
}

/// Who wrote a version, as the list shows it (the Mac's `version_author`).
@MainActor
func versionAuthor(_ v: DocVersionView, _ client: SyncClient) -> String {
    if v.by == 0 { return String(localized: "Earlier edits") }
    let name = client.view.member(v.by)?.name ?? String(localized: "Someone")
    if let r = v.restored { return String(localized: "\(name) restored \(Fmt.time(r))") }
    return name
}

/// One version, read-only, with Restore this version.
struct DocVersionDetail: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let docId: UInt64
    let versionId: UInt64

    var body: some View {
        if let d = client.view.docs.first(where: { $0.id == docId }),
           let v = d.versions.first(where: { $0.id == versionId }) {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text(v.title.isEmpty ? String(localized: "Untitled") : v.title).font(.title2.bold())
                    Text(versionAuthor(v, client)).font(.caption).foregroundStyle(.secondary)
                    if v.title == d.title && v.body == d.body {
                        Text("This is the doc's text now.").font(.callout).foregroundStyle(.secondary)
                            .accessibilityIdentifier("versionIsCurrent")
                    }
                    MarkdownBody(text: v.body)
                        .equatable()
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(v.body)
                        .accessibilityAddTraits(.isStaticText)
                        .accessibilityIdentifier("versionBody")
                }
                .padding(20)
            }
            .navigationTitle(Fmt.time(v.at))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if v.title != d.title || v.body != d.body {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Restore this version") {
                            if client.restoreDocVersion(docId, version: v.id) { dismiss() }
                        }
                        .disabled(!client.canEdit(doc: docId))
                        .accessibilityIdentifier("restoreVersion")
                    }
                }
            }
        } else {
            EmptyNote(title: "This version is gone", systemImage: "clock.arrow.circlepath")
        }
    }
}

/// A doc's Markdown as the Mac shows it: headings, bullets, numbered lines,
/// checkboxes, quotes, code blocks, tables and inline bold, italics, code
/// and links (links to docs, tasks and whiteboards, and "[task:ID]" marks,
/// read as their names). With `onToggle`, a checkbox ticks (its line, from
/// 0); with `onTable`, a table opens to edit. The stretches of `marks`
/// (comments on the text) show highlighted and underlined, as links
/// "wbdoccomment://<id>" that open the comment (DocCommentViews.swift).
///
/// Compared by its text (and whether it ticks and edits): a change elsewhere
/// in the workspace doesn't draw a long doc again. Its lines are worked out
/// once per text, and laid out as they scroll into sight.
struct MarkdownBody: View, Equatable {
    let text: String
    var onToggle: ((Int) -> Void)?
    var onTable: ((DocTable.Block) -> Void)?
    var marks: [DocCommentMark] = []
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.linkTitle) private var linkTitle
    @Environment(SyncClient.self) private var client

    static func == (a: MarkdownBody, b: MarkdownBody) -> Bool {
        a.text == b.text && (a.onToggle == nil) == (b.onToggle == nil) && (a.onTable == nil) == (b.onTable == nil) && a.marks == b.marks
    }

    enum Line: Hashable {
        case heading(Int, String), bullet(String), number(String, String), check(Bool, String), quote(String), code(String), rule, text(String), blank
        case table(DocTable.Block)
    }

    /// Each shown line with the text's line it starts at.
    var lines: [Row] { MarkdownCache.shared.lines(text) { Self.parse($0).map { Row(at: $0.at, line: $0.line) } } }

    struct Row {
        let at: Int
        let line: Line
        /// What "On this page" scrolls to.
        var anchor: String { "docLine-\(at)" }
    }

    static func parse(_ text: String) -> [(at: Int, line: Line)] {
        var out: [(Int, Line)] = []
        var code: [String]? = nil
        var codeAt = 0
        let raw = text.components(separatedBy: "\n")
        var tables: [Int: DocTable.Block] = [:]
        for b in DocTable.blocks(in: text) { tables[b.lines.lowerBound] = b }
        var i = 0
        while i < raw.count {
            let at = i
            let line = raw[i]
            i += 1
            let t = line.trimmingCharacters(in: .whitespaces)
            if t.hasPrefix("```") {
                if let c = code { out.append((codeAt, .code(c.joined(separator: "\n")))); code = nil } else { code = []; codeAt = at }
                continue
            }
            if code != nil { code!.append(line); continue }
            if let b = tables[at] {
                out.append((at, .table(b)))
                i = b.lines.upperBound
                continue
            }
            let l: Line
            if t.isEmpty { l = .blank }
            else if t.hasPrefix("### ") { l = .heading(3, String(t.dropFirst(4))) }
            else if t.hasPrefix("## ") { l = .heading(2, String(t.dropFirst(3))) }
            else if t.hasPrefix("# ") { l = .heading(1, String(t.dropFirst(2))) }
            // (and the "[ ] " lines of older Meeting Notes)
            else if t.hasPrefix("- [ ] ") || line.hasPrefix("[ ] ") { l = .check(false, String(t.dropFirst(t.hasPrefix("- ") ? 6 : 4))) }
            else if t.lowercased().hasPrefix("- [x] ") || line.lowercased().hasPrefix("[x] ") { l = .check(true, String(t.dropFirst(t.hasPrefix("- ") ? 6 : 4))) }
            else if t.hasPrefix("- ") || t.hasPrefix("* ") { l = .bullet(String(t.dropFirst(2))) }
            else if t.hasPrefix("> ") { l = .quote(String(t.dropFirst(2))) }
            else if t == "---" { l = .rule }
            else if let dot = t.firstIndex(of: "."), t[..<dot].allSatisfy(\.isNumber), !t[..<dot].isEmpty, t[t.index(after: dot)...].hasPrefix(" ") {
                l = .number(String(t[..<dot]), String(t[t.index(dot, offsetBy: 2)...]))
            } else { l = .text(line) }
            out.append((at, l))
        }
        if let c = code { out.append((codeAt, .code(c.joined(separator: "\n")))) }
        return out
    }

    /// One line's marks in the font of `style`, italics leaning in Korean
    /// too, and the comments' stretches in it (`lit`: in Unicode scalars of
    /// `s`) highlighted.
    /// `tone`: the color the line's words are drawn in, which the
    /// stretches keep (they are links, which would take the tint).
    func inline(_ s: String, _ style: UIFont.TextStyle = .body, bold: Bool = false, lit: [DocCommentMark] = [], tone: Color = .primary) -> Text {
        let a = lit.isEmpty ? MarkdownCache.shared.inline(s) : Self.highlight(MarkdownCache.shared.inline(Self.marked(s, lit)), lit, tone: tone)
        let named = DocLinks.named(a, title: linkTitle, mark: { client.taskMarkTitle($0) })
        return Text(Slant.italics(named, style: style, bold: bold, size: typeSize))
    }

    var body: some View {
        let starts = marks.isEmpty ? [] : MarkdownCache.shared.lineStarts(text)
        LazyVStack(alignment: .leading, spacing: 6) {
            // each row known by its line, so "On this page" can scroll to
            // a heading not laid out yet
            ForEach(lines, id: \.anchor) { row in
                // the comments' stretches in this line's words
                let words = { (s: String, style: UIFont.TextStyle, bold: Bool, tone: Color) in
                    self.inline(s, style, bold: bold, lit: lit(s, line: row.at, starts: starts), tone: tone)
                }
                switch row.line {
                case .heading(let n, let s):
                    words(s, n == 1 ? .title2 : n == 2 ? .title3 : .headline, n < 3, .primary)
                        .font(n == 1 ? .title2.bold() : n == 2 ? .title3.bold() : .headline).padding(.top, 4)
                case .bullet(let s): HStack(alignment: .firstTextBaseline, spacing: 8) { Text("\u{2022}"); words(s, .body, false, .primary) }
                case .number(let n, let s): HStack(alignment: .firstTextBaseline, spacing: 6) { Text("\(n).").monospacedDigit(); words(s, .body, false, .primary) }
                case .check(let on, let s):
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        let box = Image(systemName: on ? "checkmark.square.fill" : "square").foregroundStyle(on ? Color.green : Color.secondary)
                        if let onToggle {
                            Button { onToggle(row.at) } label: { box }
                                .buttonStyle(.borderless)
                                .accessibilityLabel(on ? Text("Done") : Text("Not done"))
                                .accessibilityIdentifier("docCheck-\(row.at)")
                        } else {
                            box
                        }
                        words(s, .body, false, on ? .secondary : .primary).strikethrough(on).foregroundStyle(on ? .secondary : .primary)
                    }
                case .quote(let s):
                    words(s, .body, false, .secondary).foregroundStyle(.secondary).padding(.leading, 10)
                        .overlay(alignment: .leading) { Rectangle().fill(Color.secondary.opacity(0.4)).frame(width: 3) }
                case .code(let s):
                    Text(s).font(.system(.footnote, design: .monospaced)).padding(8).frame(maxWidth: .infinity, alignment: .leading)
                        .background(RoundedRectangle(cornerRadius: 8).fill(Color(.secondarySystemBackground)))
                case .table(let b):
                    if let onTable {
                        // a tap edits it (cells, rows and columns)
                        DocTableView(block: b, inline: { inline($0, .subheadline) })
                            .contentShape(Rectangle())
                            .onTapGesture { onTable(b) }
                            .contextMenu {
                                Button { onTable(b) } label: { Label("Edit table", systemImage: "tablecells") }
                            }
                            .accessibilityAddTraits(.isButton)
                            .accessibilityHint(Text("Edit table"))
                    } else {
                        DocTableView(block: b, inline: { inline($0, .subheadline) })
                    }
                case .rule: Divider()
                case .text(let s): words(s, .body, false, .primary)
                case .blank: Color.clear.frame(height: 4)
                }
            }
        }
    }
}

extension MarkdownBody {
    /// The comments' stretches within a row's words `s` (from line `line`
    /// of the text, which starts at `starts[line]`), in scalars of `s`.
    func lit(_ s: String, line: Int, starts: [Int]) -> [DocCommentMark] {
        guard !marks.isEmpty, starts.indices.contains(line) else { return [] }
        let raw = MarkdownCache.shared.rawLine(text, line)
        let from = starts[line] + Self.wordsStart(raw, s)
        let to = from + s.unicodeScalars.count
        return marks.compactMap { m in
            let lo = max(m.range.lowerBound, from), hi = min(m.range.upperBound, to)
            return lo < hi ? DocCommentMark(id: m.id, range: (lo - from)..<(hi - from)) : nil
        }
    }

    /// Where a row's words `s` start in its line `raw` (parse keeps the
    /// trimmed line's end, past its leading blanks and its mark).
    static func wordsStart(_ raw: String, _ s: String) -> Int {
        if s == raw { return 0 }
        let lead = raw.unicodeScalars.prefix { CharacterSet.whitespaces.contains($0) }.count
        let t = raw.trimmingCharacters(in: .whitespaces)
        return max(0, lead + t.unicodeScalars.count - s.unicodeScalars.count)
    }

    /// Markdown marks: a stretch never starts or ends between two of them
    /// (inside "**"), or the bold would no longer read as bold.
    static let markChars: Set<Unicode.Scalar> = ["*", "_", "~", "`"]

    /// `s` with a private-use scalar where each stretch starts
    /// (U+F0000 + its index) and ends (U+100000 + its index), so the
    /// stretches are still found once its Markdown is read.
    static func marked(_ s: String, _ lit: [DocCommentMark]) -> String {
        let sc = Array(s.unicodeScalars)
        var starts: [Int: [Int]] = [:], ends: [Int: [Int]] = [:]
        for (k, m) in lit.enumerated() {
            var lo = min(m.range.lowerBound, sc.count), hi = min(m.range.upperBound, sc.count)
            while lo > 0 && lo < sc.count && markChars.contains(sc[lo - 1]) && markChars.contains(sc[lo]) { lo -= 1 }
            while hi > 0 && hi < sc.count && markChars.contains(sc[hi - 1]) && markChars.contains(sc[hi]) { hi += 1 }
            starts[lo, default: []].append(k)
            ends[hi, default: []].append(k)
        }
        var out = String.UnicodeScalarView()
        for i in 0...sc.count {
            for k in ends[i] ?? [] { out.append(Unicode.Scalar(0x100000 + UInt32(k))!) }
            for k in starts[i] ?? [] { out.append(Unicode.Scalar(0xF0000 + UInt32(k))!) }
            if i < sc.count { out.append(sc[i]) }
        }
        return String(out)
    }

    /// The light yellow under a comment's stretch.
    static let markColor = Color.yellow.opacity(0.3)

    /// Takes the scalars `marked` put in out of the Markdown read from it,
    /// with the stretches between them highlighted, underlined and made
    /// links to their comments.
    static func highlight(_ read: AttributedString, _ lit: [DocCommentMark], tone: Color = .primary) -> AttributedString {
        var a = read
        func find(_ value: UInt32) -> AttributedString.Index? {
            let v = a.unicodeScalars
            return v.indices.first { v[$0].value == value }
        }
        for (k, m) in lit.enumerated() {
            guard let s = find(0xF0000 + UInt32(k)), let e = find(0x100000 + UInt32(k)), s < e else { continue }
            let r = a.unicodeScalars.index(after: s)..<e
            guard !r.isEmpty else { continue }
            a[r].swiftUI.backgroundColor = markColor
            a[r].swiftUI.underlineStyle = Text.LineStyle(pattern: .solid, color: .orange)
            a[r].link = URL(string: "wbdoccomment://\(m.id)")
            // the words keep their line's color, not the links' tint
            a[r].swiftUI.foregroundColor = tone
        }
        // the scalars put in go
        while let i = a.unicodeScalars.indices.first(where: { a.unicodeScalars[$0].value >= 0xF0000 }) {
            a.removeSubrange(i..<a.unicodeScalars.index(after: i))
        }
        return a
    }
}

extension MarkdownBody {
    /// The line of the row that shows scalar `at` of `text` (what "On this
    /// page" scrolls to: a code block or a table is one row).
    static func row(_ text: String, scalar at: Int) -> Int {
        let line = text.unicodeScalars.prefix(at).reduce(0) { $1 == "\n" ? $0 + 1 : $0 }
        let rows = MarkdownCache.shared.lines(text) { Self.parse($0).map { Row(at: $0.at, line: $0.line) } }
        return rows.last { $0.at <= line }?.at ?? 0
    }
}

/// A long press on a doc's text: with `comment`, it switches to text that
/// selects (to comment on); without, the text selects to copy as before.
struct DocBodyPress: ViewModifier {
    let comment: Bool
    let press: () -> Void

    func body(content: Content) -> some View {
        if comment {
            content.onLongPressGesture(minimumDuration: 0.4, perform: press)
        } else {
            content.textSelection(.enabled)
        }
    }
}

/// What MarkdownBody worked out, kept: the lines of the last few texts and
/// each line's marks (a doc is drawn again often, and mostly the same).
@MainActor
final class MarkdownCache {
    static let shared = MarkdownCache()
    private var parsed: [(text: String, rows: [MarkdownBody.Row])] = []
    private var marks: [String: AttributedString] = [:]

    func lines(_ text: String, _ parse: (String) -> [MarkdownBody.Row]) -> [MarkdownBody.Row] {
        if let hit = parsed.first(where: { $0.text == text }) { return hit.rows }
        let l = parse(text)
        parsed.insert((text, l), at: 0)
        if parsed.count > 4 { parsed.removeLast() }
        return l
    }

    /// Where each of the text's lines starts, in Unicode scalars, and its
    /// lines (for the comments' stretches), for the last text asked.
    private var starts: (text: String, starts: [Int], lines: [String])?

    func lineStarts(_ text: String) -> [Int] {
        if let s = starts, s.text == text { return s.starts }
        let lines = text.components(separatedBy: "\n")
        var at = 0
        var out: [Int] = []
        for l in lines {
            out.append(at)
            at += l.unicodeScalars.count + 1
        }
        starts = (text, out, lines)
        return out
    }

    /// Line `i` of `text` as it is written.
    func rawLine(_ text: String, _ i: Int) -> String {
        _ = lineStarts(text)
        guard let s = starts, s.lines.indices.contains(i) else { return "" }
        return s.lines[i]
    }

    /// A line's inline Markdown (bold, italics, code, links).
    func inline(_ s: String) -> AttributedString {
        if let a = marks[s] { return a }
        let a = (try? AttributedString(markdown: s, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace))) ?? AttributedString(s)
        if marks.count > 5000 { marks.removeAll() }
        marks[s] = a
        return a
    }
}

/// A table in a doc, drawn as tables in messages are (`ChatTable`): its
/// header row bold and shaded when it has one.
struct DocTableView: View {
    let block: DocTable.Block
    let inline: (String) -> Text

    var body: some View {
        ChatTable(rows: block.table.rows, inline: inline, header: block.table.header)
            .padding(.vertical, 4)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("docTable-\(block.lines.lowerBound)")
    }
}

/// The share sheet for a file (Save to Files, AirDrop, Mail...), over
/// whatever shows now.
@MainActor
func shareFile(_ url: URL) {
    let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
    let scene = scenes.first { $0.activationState == .foregroundActive } ?? scenes.first
    guard var top = scene?.keyWindow?.rootViewController else { return }
    while let p = top.presentedViewController, !p.isBeingDismissed { top = p }
    let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
    // on an iPad it is a popover from the middle of the screen
    sheet.popoverPresentationController?.sourceView = top.view
    sheet.popoverPresentationController?.sourceRect = CGRect(x: top.view.bounds.midX, y: top.view.bounds.midY, width: 0, height: 0)
    sheet.popoverPresentationController?.permittedArrowDirections = []
    top.present(sheet, animated: true)
}
