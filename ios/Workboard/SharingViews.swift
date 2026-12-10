import SwiftUI
import WorkboardKit

// Spaces shared with chosen people (src/app/sharing.rs on the Mac): the
// Share & permissions screen, and the note on what I may do where a space
// is shared with me to view or comment only. The rules are WorkboardKit's
// (Sharing.swift, SpaceGuard.swift).

/// "View only" or "Can comment" by a space's things (level_note); a tap
/// says what it means. Nothing at Edit and Full.
struct LevelBadge: View {
    let level: SpaceLevel
    @State private var explaining = false

    var body: some View {
        if let (text, more) = Self.words(level) {
            Button { explaining = true } label: {
                HStack(spacing: 4) {
                    Image(systemName: level == .view ? "eye" : "text.bubble").font(.system(size: 11, weight: .semibold))
                    Text(L(text))
                }
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(.secondary)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(Color(.tertiarySystemFill), in: RoundedRectangle(cornerRadius: 6, style: .continuous))
            }
            .buttonStyle(.plain)
            .accessibilityHint(L(more))
            .accessibilityIdentifier("levelNote")
            .popover(isPresented: $explaining) {
                Text(L(more))
                    .font(.subheadline)
                    .multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: 300, alignment: .leading)
                    .padding()
                    .presentationCompactAdaptation(.popover)
                    .accessibilityIdentifier("levelNoteDetail")
            }
        }
    }

    static func words(_ level: SpaceLevel) -> (String, String)? {
        switch level {
        case .view: return ("View only", "This space is shared with you to read. Ask someone with Full access for more.")
        case .comment: return ("Can comment", "This space is shared with you to read and comment on tasks.")
        default: return nil
        }
    }

    /// Under a space's lists where it is shared with me to edit (the Mac
    /// says it in the space menu, limited_space_menu; a menu cuts it short).
    static let editNote: LocalizedStringKey = "You can edit in this space. Only people with Full access change the space itself."
}

/// Share & permissions for a space: everyone in the workspace, or only the
/// people chosen, each with a level. Changed by people with Full access,
/// owners and admins; everyone else sees it as it is.
struct SpaceSharingView: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let spaceId: UInt64
    @State private var draft = SpaceSharing()
    @State private var loaded = false

    var body: some View {
        let v = client.view
        let may = client.canChange(space: spaceId)
        NavigationStack {
            Form {
                Section {
                    choice("Everyone in the workspace", chosen: draft.everyone, may: may, id: "shareEveryone") { draft.everyone = true }
                    choice("Only the people chosen below", chosen: !draft.everyone, may: may, id: "shareChosen") {
                        draft.chooseChosen(me: client.me ?? 0, manages: client.myRole?.manages ?? false)
                    }
                } header: {
                    CalmHeader(verbatim: v.spaces.first { $0.id == spaceId }?.name ?? "")
                } footer: {
                    if !client.sharingEnforced {
                        Text("Sharing is enforced on a team server with sign-in only. On this server, everyone with the workspace can see and change every space.")
                            .accessibilityIdentifier("sharingNotEnforced")
                    }
                }
                .disabled(!may)
                if !draft.everyone {
                    Section {
                        ForEach(draft.people, id: \.member) { p in person(p, may: may) }
                        let others = v.members.filter { m in !draft.people.contains { $0.member == m.id } }
                        if may && !others.isEmpty {
                            Menu {
                                ForEach(others) { m in
                                    Button { draft.add(m.id) } label: { Label(m.name, systemImage: "person") }
                                        .accessibilityIdentifier("addPerson-\(m.id)")
                                }
                            } label: {
                                Label("Add person", systemImage: "person.badge.plus")
                                    // the whole row opens it (iOS 27 answers only on the label)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .contentShape(Rectangle())
                            }
                            .accessibilityIdentifier("addPersonMenu")
                        }
                    } header: {
                        CalmHeader("People")
                    } footer: {
                        Text("Owners and admins always have full access.")
                    }
                }
                if !may {
                    Section {
                    } footer: {
                        Text("Only people with Full access, owners and admins can change who this space is shared with.")
                            .accessibilityIdentifier("sharingReadOnly")
                    }
                }
            }
            .navigationTitle("Share & permissions")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if may {
                    CancelButton { dismiss() }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Save") {
                            if client.setSharing(space: spaceId, to: draft) { dismiss() }
                        }
                        .accessibilityIdentifier("saveSharing")
                    }
                } else {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Close") { dismiss() }.accessibilityIdentifier("closeSharing")
                    }
                }
            }
            .onAppear {
                guard !loaded else { return }
                draft = v.spaces.first { $0.id == spaceId }?.sharing ?? SpaceSharing()
                loaded = true
            }
        }
    }

    func choice(_ title: LocalizedStringKey, chosen: Bool, may: Bool, id: String, pick: @escaping () -> Void) -> some View {
        Button(action: pick) {
            HStack {
                Text(title).foregroundStyle(may ? Color.primary : Color.secondary)
                Spacer()
                if chosen { Image(systemName: "checkmark").foregroundStyle(may ? AnyShapeStyle(.tint) : AnyShapeStyle(Color.secondary)).fontWeight(.semibold) }
            }
            .contentShape(Rectangle())
        }
        .accessibilityAddTraits(chosen ? .isSelected : [])
        .accessibilityIdentifier(id)
    }

    /// A person and their level: a menu of the four levels, each with what
    /// it allows; swipe to take them off.
    func person(_ p: SpaceGrant, may: Bool) -> some View {
        let m = client.view.member(p.member)
        let name = m?.name ?? String(p.member)
        return HStack(spacing: 10) {
            Avatar(member: m, size: 28)
            Text(verbatim: name).lineLimit(1)
            Spacer(minLength: 8)
            if may {
                Menu {
                    ForEach(SpaceLevel.shown) { l in
                        Button { draft.set(p.member, to: l) } label: {
                            if l == p.level { Label(L(l.label), systemImage: "checkmark") } else { Text(L(l.label)) }
                            Text(L(l.help))
                        }
                        .accessibilityIdentifier("level-\(p.member)-\(l.word)")
                    }
                    Divider()
                    Button(role: .destructive) { draft.remove(p.member) } label: { Label("Remove", systemImage: "person.badge.minus") }
                        .accessibilityIdentifier("removePerson-\(p.member)")
                } label: {
                    HStack(spacing: 4) {
                        Text(L(p.level.label))
                        Image(systemName: "chevron.up.chevron.down").font(.system(size: 11, weight: .semibold))
                    }
                    .foregroundStyle(Color.secondary)
                }
                .accessibilityLabel(Text(verbatim: name))
                .accessibilityValue(L(p.level.label))
                .accessibilityIdentifier("levelMenu-\(p.member)")
            } else {
                Text(L(p.level.label)).foregroundStyle(.secondary)
            }
        }
        .swipeActions {
            if may {
                Button(role: .destructive) { draft.remove(p.member) } label: { Label("Remove", systemImage: "person.badge.minus") }
            }
        }
    }
}

extension NoticeToast {
    /// A notice in the phone's language when it is one of ours: an edit
    /// turned down where a space is shared with me to view or comment, the
    /// team server putting changes back, or a request that broke on its way.
    static func shown(_ n: String) -> String {
        switch n {
        case SpaceAccess.viewOnly: return String(localized: "You can only view this space.")
        case SpaceAccess.commentOnly: return String(localized: "You can only view and comment in this space.")
        case SpaceAccess.fullOnly: return String(localized: "Only people with Full access can change the space itself.")
        case SpaceAccess.personalOnly: return String(localized: "Only owners and admins can move the team's work into a Personal space.")
        case SpaceAccess.putBack: return String(localized: "Some changes were put back because that space is shared with you at a level that doesn't allow them.")
        case SyncClient.unsureSend: return String(localized: "The connection broke while sending that, so it may not have reached the server. Check whether it happened, then try again.")
        default: return n
        }
    }
}
