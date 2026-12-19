// Comments on a doc's text and reactions to the doc (DocComments.swift;
// the Mac's are in src/app/docs.rs): the row of reactions under the title
// with its emoji picker, the small card at the top where a comment is
// written or read with its replies, and the list of all the doc's comments.
//
// A comment starts from Comment in the menu of a selection: in the editor,
// or while reading in the read-only text a long press (or Select text to
// comment in the list) switches to. Its stretch shows highlighted and
// underlined; a tap on it opens its card. "@" in a box offers the people to
// mention; my own comment and replies can be changed there.

import SwiftUI
import WorkboardKit

/// The card at the top of a doc: a new comment on a selection, or one of
/// the doc's comments.
enum DocCard: Equatable {
    case new(quote: String, at: Int)
    case comment(UInt64)
}

/// Under a doc's title: the reactions as chips (how many, lit when mine; a
/// tap puts mine on or takes it back) and a button with the emoji to pick
/// from. Only with Edit; with less the chips show but don't change.
struct DocReactionsRow: View {
    @Environment(SyncClient.self) private var client
    let doc: DocView
    let can: Bool
    @State private var picking = false

    var body: some View {
        let me = client.me ?? 0
        if !doc.reactions.isEmpty || can {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(doc.reactions, id: \.emoji) { r in
                        let mine = r.users.contains(me)
                        Button { toggle(r.emoji) } label: {
                            Text(verbatim: "\(r.emoji) \(r.users.count)")
                                .font(.callout)
                                .monospacedDigit()
                                .padding(.horizontal, 9)
                                .padding(.vertical, 4)
                                .background(Capsule().fill(mine ? Color.wbAccent.opacity(0.18) : Color(.secondarySystemFill)))
                                .overlay(Capsule().strokeBorder(mine ? Color.wbAccent : .clear, lineWidth: 1))
                        }
                        .buttonStyle(.borderless)
                        .disabled(!can)
                        .accessibilityLabel(Text(verbatim: "\(r.emoji) \(r.users.count)") + (mine ? Text(", yours") : Text(verbatim: "")))
                        .accessibilityIdentifier("docReaction-\(r.emoji)")
                    }
                    if can {
                        Button { picking = true } label: {
                            Image(systemName: "face.smiling")
                                .font(.callout)
                                .overlay(alignment: .topTrailing) {
                                    Image(systemName: "plus").font(.system(size: 8, weight: .bold)).offset(x: 5, y: -3)
                                }
                                .padding(.horizontal, 10)
                                .padding(.vertical, 5)
                                .background(Capsule().fill(Color(.secondarySystemFill)))
                                .foregroundStyle(.secondary)
                        }
                        .buttonStyle(.borderless)
                        .accessibilityLabel("Add reaction")
                        .accessibilityIdentifier("docAddReaction")
                        .popover(isPresented: $picking) {
                            DocEmojiPicker { e in
                                picking = false
                                // a picked emoji that is mine already stays on
                                if !(doc.reactions.first { $0.emoji == e }?.users.contains(me) ?? false) { toggle(e) }
                            }
                            .presentationCompactAdaptation(.popover)
                        }
                    }
                }
                .padding(.vertical, 1)
            }
        }
    }

    func toggle(_ e: String) {
        client.edit { d, me in Edits.toggleDocReaction(&d, doc: doc.id, emoji: e, me: me) }
    }
}

/// The emoji to react with (the Mac's grid).
struct DocEmojiPicker: View {
    let pick: (String) -> Void

    var body: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.fixed(38), spacing: 2), count: 8), spacing: 2) {
            ForEach(DocComments.emojis, id: \.self) { e in
                Button { pick(e) } label: {
                    Text(verbatim: e).font(.title2).frame(width: 38, height: 38)
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(Text(verbatim: e))
                .accessibilityIdentifier("docEmoji-\(e)")
            }
        }
        .padding(10)
        .accessibilityIdentifier("docEmojiPicker")
    }
}

/// The text a comment is on, as a quote: struck through and said so when
/// it is no longer in the doc.
struct DocQuote: View {
    let quote: String
    var gone = false
    var lines = 3

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: quote.trimmingCharacters(in: .whitespacesAndNewlines))
                .font(.footnote)
                .foregroundStyle(.secondary)
                .strikethrough(gone)
                .lineLimit(lines)
            if gone {
                Text("This text is no longer in the doc").font(.caption2).foregroundStyle(.tertiary)
            }
        }
        .padding(.leading, 8)
        .overlay(alignment: .leading) {
            Rectangle().fill(gone ? Color.secondary.opacity(0.4) : Color.orange).frame(width: 3)
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("docCommentQuote")
    }
}

/// The small card at the top of a doc (at the top right in a wide window):
/// a new comment on the text selected, or a comment with who wrote it and
/// when, its replies, a box to reply and Delete.
struct DocCommentCard: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.horizontalSizeClass) private var sizeClass
    let doc: DocView
    /// The text the comments are found in (what is being written, while editing).
    let text: String
    let canComment: Bool
    @Binding var card: DocCard?
    @State private var draft = ""
    @FocusState private var focused: Bool
    /// People picked from the @ list for what is being typed.
    @State private var mentioned: [UInt64] = []
    @State private var completed: String?
    /// The comment or reply of mine being changed, and its new text.
    @State private var editing: UInt64?
    @State private var editText = ""
    @FocusState private var editFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            switch card {
            case .new(let quote, let at)?: newComment(quote: quote, at: at)
            case .comment(let id)?: comment(id)
            case nil: EmptyView()
            }
        }
        .padding(14)
        .frame(maxWidth: sizeClass == .regular ? 360 : .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(Color(.secondarySystemGroupedBackground)))
        .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(Color.primary.opacity(0.08)))
        .shadow(color: .black.opacity(0.15), radius: 12, y: 4)
        .padding(.horizontal, 12)
        .padding(.top, 8)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("docCommentCard")
        // another comment opened: out of changing the last one's
        .onChange(of: card) { editing = nil }
    }

    func close() {
        card = nil
        draft = ""
        mentioned = []
        completed = nil
        editing = nil
    }

    /// The @ list over a box: the people whose name starts with what is
    /// typed after "@".
    func suggestions(_ text: Binding<String>) -> some View {
        SuggestionBar(text: text, mentioned: $mentioned, completed: $completed, peopleOnly: true)
    }

    func startEditing(_ c: DocCommentView) {
        editing = c.id
        editText = c.text
        mentioned = []
        completed = nil
        editFocused = true
    }

    /// The box a comment or reply of mine is changed in, in its text's place.
    func editBox() -> some View {
        VStack(alignment: .leading, spacing: 6) {
            suggestions($editText)
            TextField("Edit comment", text: $editText, axis: .vertical)
                .lineLimit(1...6)
                .focused($editFocused)
                .textFieldStyle(.roundedBorder)
                .accessibilityIdentifier("docCommentEditField")
            HStack {
                Spacer()
                Button("Cancel") { editing = nil; mentioned = [] }
                    .buttonStyle(.borderless)
                    .accessibilityIdentifier("docCommentEditCancel")
                Button("Save", action: saveEdit)
                    .buttonStyle(.borderedProminent)
                    .disabled(editText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .accessibilityIdentifier("docCommentEditSave")
            }
        }
    }

    func saveEdit() {
        guard let id = editing else { return }
        let (t, picked, ts) = (editText, mentioned, nowTs())
        // the same text changes nothing, and the box closes all the same
        client.edit { d, me in Edits.editDocComment(&d, doc: doc.id, comment: id, me: me, text: t, picked: picked, ts: ts) }
        editing = nil
        mentioned = []
        completed = nil
    }

    /// When it was written, and "(edited)" once changed.
    func when(_ c: DocCommentView) -> Text {
        c.edited == nil ? Text(Fmt.relative(c.ts)) : Text(Fmt.relative(c.ts)) + Text(verbatim: " ") + Text("(edited)")
    }

    var closeButton: some View {
        Button(action: close) {
            Image(systemName: "xmark").font(.footnote.weight(.semibold)).foregroundStyle(.secondary).frame(width: 28, height: 28)
        }
        .buttonStyle(.borderless)
        .accessibilityLabel("Close")
        .accessibilityIdentifier("docCommentClose")
    }

    @ViewBuilder
    func newComment(quote: String, at: Int) -> some View {
        HStack {
            Text("Comment").font(.subheadline.weight(.semibold))
            Spacer()
            closeButton
        }
        DocQuote(quote: quote)
        suggestions($draft)
        TextField("Add a comment", text: $draft, axis: .vertical)
            .lineLimit(1...5)
            .focused($focused)
            .accessibilityIdentifier("docCommentField")
            .onAppear { focused = true }
        HStack {
            Spacer()
            Button("Cancel", action: close)
                .buttonStyle(.borderless)
                .accessibilityIdentifier("docCommentCancel")
            Button("Comment") { post(quote: quote, at: at) }
                .buttonStyle(.borderedProminent)
                .disabled(draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                .accessibilityIdentifier("docCommentSend")
        }
    }

    func post(quote: String, at: Int) {
        let (t, picked) = (draft, mentioned)
        let (id, ts) = (client.newId(), nowTs())
        if client.edit({ d, me in Edits.addDocComment(&d, doc: doc.id, id: id, me: me, quote: quote, at: at, text: t, picked: picked, ts: ts) }) {
            draft = ""
            mentioned = []
            completed = nil
            focused = false
            card = .comment(id)
        }
    }

    @ViewBuilder
    func comment(_ id: UInt64) -> some View {
        let me = client.me ?? 0
        if let c = doc.comments.first(where: { $0.id == id }) {
            let replies = DocComments.replies(doc.comments, to: id)
            HStack(spacing: 10) {
                Avatar(member: client.view.member(c.author), size: 28)
                VStack(alignment: .leading, spacing: 1) {
                    Text(client.view.member(c.author)?.name ?? String(localized: "Someone")).font(.subheadline.weight(.semibold))
                    when(c).font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                if canComment && DocComments.mayEdit(c, me: me) && editing != c.id {
                    Button { startEditing(c) } label: {
                        Image(systemName: "pencil").font(.footnote).frame(width: 28, height: 28)
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel("Edit comment")
                    .accessibilityIdentifier("docCommentEdit")
                }
                if client.canEdit && DocComments.mayDelete(c, owner: doc.owner, me: me) {
                    Button(role: .destructive) {
                        if client.edit({ d, me in Edits.deleteDocComment(&d, doc: doc.id, comment: id, me: me) }) { close() }
                    } label: {
                        Image(systemName: "trash").font(.footnote).frame(width: 28, height: 28)
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel("Delete comment")
                    .accessibilityIdentifier("docCommentDelete")
                }
                closeButton
            }
            DocQuote(quote: c.quote, gone: DocComments.anchor(text, quote: c.quote, at: c.at) == nil, lines: 2)
            if editing == c.id {
                editBox()
            } else {
                Text(verbatim: c.text)
                    .font(.body)
                    .textSelection(.enabled)
                    .accessibilityIdentifier("docCommentText")
            }
            if !replies.isEmpty {
                Divider()
                ScrollView {
                    VStack(alignment: .leading, spacing: 10) {
                        ForEach(replies) { r in reply(r, me: me) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .scrollBounceBehavior(.basedOnSize)
                .frame(maxHeight: 200)
                .fixedSize(horizontal: false, vertical: true)
            }
            // (no second box while one is being changed)
            if canComment && editing == nil {
                suggestions($draft)
                HStack(alignment: .bottom) {
                    TextField("Reply", text: $draft, axis: .vertical)
                        .lineLimit(1...4)
                        .focused($focused)
                        .accessibilityIdentifier("docCommentReply")
                    Button { send(to: id) } label: { Image(systemName: "arrow.up.circle.fill").font(.title2) }
                        .buttonStyle(.borderless)
                        .disabled(draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                        .accessibilityLabel("Send")
                        .accessibilityIdentifier("docCommentReplySend")
                }
                .padding(.top, 2)
            }
            Color.clear.frame(height: 0)
                // the comment and its replies I see are read (the Inbox
                // rows, the app icon's number and the notifications go)
                .task(id: replies.count) { client.markDocCommentRead(doc: doc.id, comment: id) }
        } else {
            // deleted meanwhile (here or by its author elsewhere)
            HStack {
                Text("This comment was deleted").font(.subheadline).foregroundStyle(.secondary)
                Spacer()
                closeButton
            }
        }
    }

    func reply(_ r: DocCommentView, me: UInt64) -> some View {
        HStack(alignment: .top, spacing: 8) {
            Avatar(member: client.view.member(r.author), size: 22)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(client.view.member(r.author)?.name ?? String(localized: "Someone")).font(.footnote.weight(.semibold))
                    when(r).font(.caption2).foregroundStyle(.secondary)
                }
                if editing == r.id {
                    editBox()
                } else {
                    Text(verbatim: r.text).font(.subheadline)
                }
            }
            Spacer(minLength: 0)
        }
        .contextMenu {
            if canComment && DocComments.mayEdit(r, me: me) {
                Button { startEditing(r) } label: {
                    Label("Edit reply", systemImage: "pencil")
                }
            }
            if client.canEdit && DocComments.mayDelete(r, owner: doc.owner, me: me) {
                Button(role: .destructive) {
                    client.edit { d, me in Edits.deleteDocComment(&d, doc: doc.id, comment: r.id, me: me) }
                } label: {
                    Label("Delete reply", systemImage: "trash")
                }
            }
        }
        .accessibilityIdentifier("docCommentReply-\(r.id)")
    }

    func send(to id: UInt64) {
        let (t, picked) = (draft, mentioned)
        let (rid, ts) = (client.newId(), nowTs())
        if client.edit({ d, me in Edits.replyToDocComment(&d, doc: doc.id, comment: id, id: rid, me: me, text: t, picked: picked, ts: ts) }) {
            draft = ""
            mentioned = []
            completed = nil
        }
    }
}

/// All of a doc's comments, oldest first, each with the text it is on (said
/// so when that text is gone); one opens its card on the doc.
struct DocCommentsSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let docId: UInt64
    /// The text the comments are found in (what is being written, while editing).
    let text: String
    let canComment: Bool
    /// Select text to comment (nil: not offered here).
    var select: (() -> Void)?
    let open: (UInt64) -> Void

    var body: some View {
        let comments = client.view.docs.first { $0.id == docId }?.comments ?? []
        let threads = DocComments.threads(comments)
        NavigationStack {
            List {
                if canComment, let select {
                    Section {
                        Button {
                            dismiss()
                            select()
                        } label: {
                            Label("Select text to comment", systemImage: "text.cursor")
                        }
                        .accessibilityIdentifier("docSelectToComment")
                    } footer: {
                        Text("Or long-press the text. Choose Comment in the menu of what you select.")
                    }
                }
                if threads.isEmpty {
                    EmptyNote(title: "No comments yet", systemImage: "text.bubble")
                        .listRowBackground(Color.clear)
                }
                ForEach(threads) { c in
                    let replies = DocComments.replies(comments, to: c.id).count
                    Button {
                        dismiss()
                        open(c.id)
                    } label: {
                        VStack(alignment: .leading, spacing: 6) {
                            DocQuote(quote: c.quote, gone: DocComments.anchor(text, quote: c.quote, at: c.at) == nil, lines: 2)
                            HStack(alignment: .top, spacing: 8) {
                                Avatar(member: client.view.member(c.author), size: 22)
                                VStack(alignment: .leading, spacing: 2) {
                                    HStack(spacing: 6) {
                                        Text(client.view.member(c.author)?.name ?? String(localized: "Someone")).font(.footnote.weight(.semibold))
                                        Text(Fmt.relative(c.ts)).font(.caption2).foregroundStyle(.secondary)
                                    }
                                    Text(verbatim: c.text).font(.subheadline).foregroundStyle(.primary)
                                    if replies > 0 {
                                        Text(replies == 1 ? "1 reply" : "\(replies) replies").font(.caption).foregroundStyle(Color.wbAccent)
                                    }
                                }
                            }
                        }
                        .padding(.vertical, 2)
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("docCommentRow-\(c.id)")
                }
            }
            .navigationTitle("Comments")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }
        .presentationDetents([.medium, .large])
    }
}
