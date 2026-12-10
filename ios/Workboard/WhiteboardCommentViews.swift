// Comments on a whiteboard (WhiteboardComments.swift; the Mac's are in
// src/app/more/wb_comments.rs): the pin with its author's face, the sheet a
// new one is written in, and the sheet with the whole comment, its
// reactions and its replies.

import SwiftUI
import WorkboardKit

/// A comment's pin: a round bubble with its bottom left corner pointing at
/// the spot, the author's face inside, and how many replies it has.
struct CommentPin: View {
    static let side: CGFloat = 30
    let member: MemberView?
    var lit = false
    var replies = 0

    var body: some View {
        let shape = UnevenRoundedRectangle(topLeadingRadius: Self.side / 2, bottomLeadingRadius: 2,
                                           bottomTrailingRadius: Self.side / 2, topTrailingRadius: Self.side / 2)
        shape
            .fill(lit ? Color.wbAccent : Color(.systemBackground))
            .overlay(shape.strokeBorder(lit ? Color.wbAccent : Color.primary.opacity(0.15), lineWidth: 1))
            .overlay(Avatar(member: member, size: Self.side - 8))
            .overlay(alignment: .topTrailing) {
                if replies > 0 {
                    Text(verbatim: "\(min(replies, 99))")
                        .font(.system(size: 9, weight: .semibold))
                        .foregroundStyle(Color(.systemBackground))
                        .frame(minWidth: 15, minHeight: 15)
                        .background(Circle().fill(Color.primary))
                        .offset(x: 4, y: -4)
                }
            }
            .frame(width: Self.side, height: Self.side)
            .shadow(color: .black.opacity(0.18), radius: 4, y: 2)
    }
}

/// A one-line box held to 30 characters, with how many are used.
struct ShortCommentField: View {
    let prompt: LocalizedStringKey
    @Binding var text: String
    var id: String

    var body: some View {
        HStack {
            TextField(prompt, text: $text)
                .submitLabel(.send)
                .accessibilityIdentifier(id)
                .onChange(of: text) {
                    if text.count > BoardComments.maxLength { text = String(text.prefix(BoardComments.maxLength)) }
                }
            Text(verbatim: "\(text.count)/\(BoardComments.maxLength)")
                .font(.caption.monospacedDigit())
                .foregroundStyle(text.count >= BoardComments.maxLength ? .red : .secondary)
        }
    }
}

/// Writing a new comment for the spot tapped.
struct NewBoardCommentSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @FocusState private var focused: Bool
    let post: (String) -> Void

    var body: some View {
        NavigationStack {
            Form {
                ShortCommentField(prompt: "Add a comment", text: $text, id: "newBoardComment")
                    .focused($focused)
                    .onSubmit(send)
            }
            .navigationTitle("Comment")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Post", action: send)
                        .disabled(BoardComments.clip(text).isEmpty)
                        .accessibilityIdentifier("postBoardComment")
                }
            }
            .onAppear { focused = true }
        }
        .presentationDetents([.height(200)])
    }

    func send() {
        guard !BoardComments.clip(text).isEmpty else { return }
        post(text)
        dismiss()
    }
}

/// The whole comment: who wrote it and when, its words, its reactions and
/// its replies, with a box to reply.
struct BoardCommentSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let boardId: UInt64
    let commentId: UInt64
    @State private var reply = ""

    /// The quick reactions of a chat message (ChatViews.swift).
    static let quick = ["👍", "❤️", "😂", "🎉", "👀", "✅"]

    var body: some View {
        let me = client.me ?? 0
        let comment = client.data.flatMap { client.view.whiteboard($0, id: boardId) }?.comments.first { $0.id == commentId }
        NavigationStack {
            List {
                if let c = comment {
                    Section {
                        HStack(spacing: 10) {
                            Avatar(member: client.view.member(c.author), size: 32)
                            VStack(alignment: .leading, spacing: 1) {
                                Text(client.view.member(c.author)?.name ?? String(localized: "Someone")).fontWeight(.semibold)
                                Text(Fmt.relative(c.ts)).font(.caption).foregroundStyle(.secondary)
                            }
                        }
                        Text(c.text)
                            .font(.body)
                            .accessibilityIdentifier("boardCommentText")
                        reactions(c, me)
                    }
                    Section {
                        ForEach(c.replies) { r in
                            HStack(alignment: .top, spacing: 10) {
                                Avatar(member: client.view.member(r.author), size: 24)
                                VStack(alignment: .leading, spacing: 2) {
                                    HStack(spacing: 6) {
                                        Text(client.view.member(r.author)?.name ?? String(localized: "Someone"))
                                            .font(.subheadline.weight(.semibold))
                                        Text(Fmt.relative(r.ts)).font(.caption).foregroundStyle(.secondary)
                                    }
                                    Text(r.text).font(.subheadline)
                                }
                            }
                            .deleteSwipe(client.canEdit && r.author == me) {
                                client.edit { d, me in Edits.deleteBoardReply(&d, board: boardId, comment: c.id, reply: r.id, me: me) }
                            }
                        }
                        if client.canEdit {
                            HStack {
                                ShortCommentField(prompt: "Reply", text: $reply, id: "boardCommentReply")
                                    .onSubmit(send)
                                Button(action: send) { Image(systemName: "arrow.up.circle.fill").font(.title2) }
                                    .disabled(BoardComments.clip(reply).isEmpty)
                                    .accessibilityLabel("Send")
                                    .accessibilityIdentifier("sendBoardCommentReply")
                            }
                        }
                    }
                } else {
                    // deleted meanwhile (here or by its author elsewhere)
                    EmptyNote(title: "This comment was deleted", systemImage: "bubble.left")
                        .listRowBackground(Color.clear)
                }
            }
            .navigationTitle("Comment")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
                if let c = comment, c.author == me, client.canEdit {
                    ToolbarItem(placement: .destructiveAction) {
                        Button(role: .destructive) {
                            client.edit { d, me in Edits.deleteBoardComment(&d, board: boardId, comment: c.id, me: me) }
                            dismiss()
                        } label: {
                            Label("Delete comment", systemImage: "trash")
                        }
                        .accessibilityIdentifier("deleteBoardComment")
                    }
                }
            }
        }
        .presentationDetents([.medium, .large])
        // the replies I see are read (the Inbox row and the app icon's number go)
        .task(id: comment?.replies.count) { client.markBoardRepliesRead(board: boardId, comment: commentId) }
    }

    /// A row of emoji: the quick ones, then any other one someone used
    /// (on the Mac's fuller list). Each shows how many picked it, lit when
    /// I did; a tap puts mine on or takes it back.
    func reactions(_ c: BoardComment, _ me: UInt64) -> some View {
        let used = c.reactions.map(\.emoji).filter { !Self.quick.contains($0) }
        return ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(Self.quick + used, id: \.self) { e in
                    let users = c.reactions.first { $0.emoji == e }?.users ?? []
                    let mine = users.contains(me)
                    Button { react(c, e) } label: {
                        Text(users.isEmpty ? e : "\(e) \(users.count)")
                            .font(.callout)
                            .monospacedDigit()
                            .padding(.horizontal, 9)
                            .padding(.vertical, 4)
                            .background(Capsule().fill(mine ? Color.wbAccent.opacity(0.18) : Color(.secondarySystemFill)))
                            .overlay(Capsule().strokeBorder(mine ? Color.wbAccent : .clear, lineWidth: 1))
                            .opacity(users.isEmpty ? 0.7 : 1)
                    }
                    .buttonStyle(.borderless)
                    .disabled(!client.canEdit)
                    .accessibilityLabel(users.isEmpty ? "React \(e)" : "\(e) \(users.count)\(mine ? ", yours" : "")")
                }
            }
        }
    }

    func react(_ c: BoardComment, _ e: String) {
        client.edit { d, me in Edits.toggleBoardCommentReaction(&d, board: boardId, comment: c.id, emoji: e, me: me) }
    }

    func send() {
        let t = reply
        guard !BoardComments.clip(t).isEmpty else { return }
        let (id, ts) = (client.newId(), Int64(Date().timeIntervalSince1970))
        if client.edit({ d, me in Edits.replyToBoardComment(&d, board: boardId, comment: commentId, id: id, me: me, text: t, ts: ts) }) {
            reply = ""
        }
    }
}
