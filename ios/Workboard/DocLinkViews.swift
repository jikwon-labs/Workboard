// Links to docs, tasks and whiteboards written into messages, comments,
// task descriptions and docs (WorkboardKit DocLinks.swift, as on the Mac):
// they read as the name of what they point to and open it on top of the
// screen they are tapped on. Typing "[[" offers the docs to link.

import SwiftUI
import WorkboardKit

extension SyncClient {
    /// What a link shows as: a doc's title, a task's name, a whiteboard's
    /// name. Nil when this workspace doesn't have it or I can't see it:
    /// the link shows as typed then (the Mac's link_title).
    func linkTitle(_ link: ItemLink) -> String? {
        let v = view
        let name: String
        switch link {
        case .doc(let id):
            guard let d = linkableDoc(id) else { return nil }
            name = d.title.isBlank ? String(localized: "Untitled") : d.title
        case .task(let id):
            guard let t = v.task(id) else { return nil }
            name = t.name
        case .whiteboard(let id):
            guard let d = data, let w = v.whiteboards(d).first(where: { $0.id == id }) else { return nil }
            name = w.name.isBlank ? String(localized: "Untitled") : w.name
        }
        let t = name.trimmingCharacters(in: .whitespacesAndNewlines)
        return t.isEmpty ? nil : t
    }

    /// The docs I can see (not someone else's private one, nor one in
    /// someone else's Personal space): what "[[" offers and links name.
    var linkableDocs: [DocView] {
        let me = me ?? 0
        let v = view
        let hidden = Set(v.spaces.filter { $0.privateOwner != nil && $0.privateOwner != me }.map(\.id))
        return v.visibleDocs(me: me).filter { d in d.space.map { !hidden.contains($0) } ?? true }
    }

    /// `linkableDocs.first { $0.id == id }` without filtering and sorting
    /// every doc for each link: of the docs with this id I can see, the
    /// newest (the first of them in that list).
    func linkableDoc(_ id: UInt64) -> DocView? {
        let me = me ?? 0
        let v = view
        var best: DocView?
        for d in v.docs where d.id == id && (!d.isPrivate || d.owner == me) {
            if let s = d.space, v.spaces.contains(where: { $0.id == s && $0.privateOwner != nil && $0.privateOwner != me }) { continue }
            if best.map({ d.updated > $0.updated }) ?? true { best = d }
        }
        return best
    }

    /// A doc's "[task:ID]" mark as it reads (the Mac's render_markdown).
    func taskMarkTitle(_ id: UInt64) -> String {
        "\u{2611} " + (view.task(id)?.name ?? String(localized: "missing task"))
    }
}

extension EnvironmentValues {
    /// Names a link in text as it is shown (none: as typed).
    @Entry var linkTitle: (ItemLink) -> String? = { _ in nil }
}

extension View {
    /// Links to things in the workspace, in any text under this view, read
    /// as their names and open what they point to on top of the screen.
    func itemLinks(_ client: SyncClient, _ nav: Nav) -> some View {
        environment(\.linkTitle, { client.linkTitle($0) })
            .environment(\.openURL, OpenURLAction { url in
                guard let link = ItemLink.parse(url.absoluteString) else { return .systemAction }
                nav.open(link)
                return .handled
            })
    }
}

extension Nav {
    /// A link tapped in the app: what it points to opens on top of the
    /// screen it was tapped on, so "<" comes back to it.
    func open(_ link: ItemLink) {
        switch link {
        case .doc(let id): path.append(.doc(id))
        case .task(let id): path.append(.task(id))
        case .whiteboard(let id): path.append(.whiteboard(id))
        }
    }
}

/// Under a box where "[[" is being typed: the docs whose title has what was
/// typed after it, newest first; a tap swaps the "[[" and those words for
/// the doc's link (as the Mac's doc list under its message box).
struct DocLinkSuggestions: View {
    @Environment(SyncClient.self) private var client
    @Binding var text: String

    var body: some View {
        if let q = DocLinks.word(text) {
            let docs = DocLinks.choices(client.linkableDocs, query: q, untitled: String(localized: "Untitled"))
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    if docs.isEmpty {
                        Text("No docs by that name").font(.subheadline).foregroundStyle(.secondary).pill()
                    }
                    ForEach(docs, id: \.id) { d in
                        Button {
                            text = DocLinks.put(text, doc: d.id)
                        } label: {
                            Label(d.title, systemImage: "doc.text")
                                .font(.subheadline.weight(.medium))
                                .lineLimit(1)
                                .pill()
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Link \(d.title)")
                        .accessibilityIdentifier("docLink-\(d.id)")
                    }
                }
                .padding(.horizontal, 4)
            }
            // a container of its own: iOS 27 gives a plain view's identifier
            // to everything in it, the "docLink-" buttons too
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("docLinkList")
        }
    }
}

/// Plain text (a comment, a task's description) with its links named and
/// tappable, as the Mac's comment_body.
struct LinkedText: View {
    let text: String
    @Environment(\.linkTitle) private var linkTitle

    var body: some View {
        Text(DocLinks.named(text, title: linkTitle))
    }
}
