// The AI page's other pages (src/app/ai/library.rs): Artifacts, what the AI
// made (AI chats saved as docs, meeting notes of recorded huddles), and
// Skills, the team's saved instructions run as a new AI chat. And Settings >
// AI, where the workspace's owner adds, replaces or removes the Anthropic
// API key its AI uses (the team server keeps it; only its last four
// characters come back).

import SwiftUI
import WorkboardKit

extension SyncClient {
    /// What the AI pages say about the AI not being there (ai_note).
    func aiNote(offered: Bool) -> String {
        if offered { return "Ask about the tasks, docs and conversations you can see in this workspace." }
        if state.isConnected && aiOwnerRights {
            return "Turn on AI for everyone in this workspace with an Anthropic API key in Settings > AI."
        }
        if state.isConnected { return "AI isn't turned on in this workspace. Its owner can turn it on in Settings > AI." }
        return "Connecting to the team server…"
    }

    /// Opens the AI page on a new chat; `ask` goes as its first question
    /// (into the question box while there's no AI to ask).
    func aiStartChat(_ nav: Nav, ask prompt: String? = nil) {
        let page = AIPage.shared
        aiOpenChat(nil)
        page.open = nil
        if let prompt {
            if aiOffered, let chat = aiAskQuestion(prompt, in: nil) { page.open = chat } else { page.draft = prompt }
        }
        nav.path.append(.place(.ai))
    }
}

/// A grey line of text at the top of a list page, saying what it is for.
private struct PageIntro: View {
    let text: LocalizedStringKey

    var body: some View {
        Section {
            Text(text)
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets(top: 0, leading: 8, bottom: 0, trailing: 8))
        }
    }
}

// MARK: Artifacts

struct AIArtifactsView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav

    var body: some View {
        let rows = client.aiArtifacts
        List {
            CalmTitle("Artifacts", icon: "sparkles.rectangle.stack", color: AIColors.violet)
            PageIntro(text: "What the AI made in this workspace: AI chats saved as docs, and meeting notes from recorded huddles. Only the ones you can open are here.")
            if rows.isEmpty {
                Section {
                    EmptyNote(title: "Nothing made by AI yet", systemImage: "sparkles",
                              detail: "Save an AI chat as a doc, or record a huddle, and what the AI made shows here.")
                        .accessibilityIdentifier("artifactsEmpty")
                }
            } else {
                Section {
                    ForEach(rows) { a in
                        NavigationLink(value: Nav.Route.doc(a.id)) { row(a) }
                            .accessibilityIdentifier("artifact-\(a.id)")
                    }
                }
            }
        }
        .calmList()
        .calmBar(String(localized: "Artifacts"))
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { client.aiStartChat(nav) } label: { Image(systemName: "square.and.pencil") }
                    .accessibilityLabel("New AI chat")
                    .accessibilityIdentifier("artifactsNewChat")
            }
        }
    }

    func row(_ a: AiArtifact) -> some View {
        var parts = [String(localized: a.kind == "notes" ? "Meeting notes from a huddle" : "From an AI chat")]
        if let owner = client.view.member(a.owner)?.name, !owner.isEmpty { parts.append(owner) }
        parts.append(Fmt.relative(a.created))
        if a.isPrivate { parts.append(String(localized: "Private")) }
        return HStack(spacing: 12) {
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(AIColors.gradient)
                .frame(width: 32, height: 32)
                .overlay(Image(systemName: a.kind == "notes" ? "waveform" : "doc.text").font(.system(size: 14, weight: .semibold)).foregroundStyle(.white))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: a.title.trimmed.isEmpty ? String(localized: "Untitled") : a.title).lineLimit(1)
                Text(verbatim: parts.joined(separator: " \u{2022} ")).font(.caption).foregroundStyle(.secondary).lineLimit(2)
            }
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .combine)
    }
}

// MARK: Skills

/// A skill being written: a new one (`id` nil) or one being changed.
struct SkillDraft: Identifiable {
    let id = UUID()
    var skill: UInt64?
    var name = ""
    var prompt = ""
}

struct AISkillsView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @State private var editing: SkillDraft?
    @State private var deleting: AiSkillView?

    var body: some View {
        let offered = client.aiOffered
        let skills = client.aiSkills
        List {
            CalmTitle("Skills", icon: "wand.and.stars", color: AIColors.violet)
            PageIntro(text: "Save instructions you give the AI often, and run them with a click. Everyone in this workspace can use them, and each answer uses only what the person running it can see.")
            if !offered {
                Section {
                    Label(L(client.aiNote(offered: false)), systemImage: "info.circle")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("skillsNote")
                }
            }
            if skills.isEmpty {
                Section {
                    ForEach(AI.exampleSkills, id: \.name) { ex in
                        Button {
                            editing = SkillDraft(name: String(localized: String.LocalizationValue(ex.name)),
                                                 prompt: String(localized: String.LocalizationValue(ex.prompt)))
                        } label: {
                            Label {
                                Text(L(ex.name)).foregroundStyle(.primary)
                            } icon: {
                                Image(systemName: "plus.circle.fill").foregroundStyle(AIColors.violet)
                            }
                        }
                        .disabled(!client.canEdit)
                        .accessibilityIdentifier("exampleSkill-\(ex.name)")
                    }
                } header: {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("No skills yet").font(.headline).foregroundStyle(.primary)
                        Text("Start with one your team asks for again and again:")
                    }
                    .textCase(nil)
                    .accessibilityIdentifier("skillsEmpty")
                }
            } else {
                Section {
                    ForEach(skills) { s in row(s, offered: offered) }
                }
            }
        }
        .calmList()
        .calmBar(String(localized: "Skills"))
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { editing = SkillDraft() } label: { Image(systemName: "plus") }
                    .disabled(!client.canEdit)
                    .accessibilityLabel("New skill")
                    .accessibilityIdentifier("newSkill")
            }
        }
        .sheet(item: $editing) { SkillEditor(draft: $0) }
        .confirmationDialog(deleting.map { String(localized: "Delete the skill \"\($0.name)\"? It goes for everyone in this workspace.") } ?? "",
                            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible) {
            Button("Delete skill", role: .destructive) {
                if let s = deleting { client.aiDeleteSkill(s.id) }
                deleting = nil
            }
            .accessibilityIdentifier("confirmDeleteSkill")
            Button("Cancel", role: .cancel) { deleting = nil }
        }
    }

    func row(_ s: AiSkillView, offered: Bool) -> some View {
        let can = client.aiCanChange(s) && client.canEdit
        let by = client.view.member(s.by)?.name ?? ""
        return HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text(verbatim: s.name).font(.body.weight(.medium)).lineLimit(1)
                Text(verbatim: s.prompt.split(whereSeparator: \.isWhitespace).joined(separator: " "))
                    .font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
                if !by.isEmpty {
                    Text("Added by \(by)").font(.caption).foregroundStyle(.tertiary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
            .onTapGesture { if can { editing = SkillDraft(skill: s.id, name: s.name, prompt: s.prompt) } }
            Button { client.aiStartChat(nav, ask: s.prompt) } label: {
                HStack(spacing: 4) {
                    Image(systemName: "play.fill").font(.caption2)
                    Text("Run")
                }
                .font(.subheadline.weight(.semibold))
            }
            .buttonStyle(.bordered)
            .tint(AIColors.violet)
            .controlSize(.small)
            .disabled(!offered)
            .accessibilityLabel(Text("Run \(s.name)"))
            .accessibilityIdentifier("runSkill-\(s.id)")
        }
        .padding(.vertical, 2)
        .swipeActions {
            if can {
                Button("Delete skill", role: .destructive) { deleting = s }
                Button("Edit skill") { editing = SkillDraft(skill: s.id, name: s.name, prompt: s.prompt) }
            }
        }
        .contextMenu {
            Button { client.aiStartChat(nav, ask: s.prompt) } label: { Label("Run", systemImage: "play") }
                .disabled(!offered)
            if can {
                Button { editing = SkillDraft(skill: s.id, name: s.name, prompt: s.prompt) } label: { Label("Edit skill", systemImage: "pencil") }
                Button(role: .destructive) { deleting = s } label: { Label("Delete skill", systemImage: "trash") }
            }
        }
        .accessibilityIdentifier("skill-\(s.id)")
    }
}

/// New skill / Edit skill: its name and instructions.
struct SkillEditor: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    @State var draft: SkillDraft

    var body: some View {
        let ok = !draft.name.trimmed.isEmpty && !draft.prompt.trimmed.isEmpty && client.canEdit
        NavigationStack {
            Form {
                Section {
                    TextField("Name", text: $draft.name)
                        .accessibilityIdentifier("skillName")
                } header: {
                    Text("Name")
                }
                Section {
                    TextField("What should the AI do? For example: list what the team finished this week, by person.", text: $draft.prompt, axis: .vertical)
                        .lineLimit(5...)
                        .accessibilityIdentifier("skillPrompt")
                } header: {
                    Text("Instructions")
                } footer: {
                    Text("Running a skill asks the AI these instructions on the AI page, as a new chat.")
                }
            }
            .navigationTitle(draft.skill == nil ? "New skill" : "Edit skill")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                CancelButton { dismiss() }
                ToolbarItem(placement: .confirmationAction) {
                    Button(draft.skill == nil ? "Create skill" : "Save") {
                        if client.aiSaveSkill(draft.skill, name: draft.name, prompt: draft.prompt) { dismiss() }
                    }
                    .disabled(!ok)
                    .accessibilityIdentifier("saveSkill")
                }
            }
        }
    }
}

// MARK: Settings > AI

struct AIKeySettingsView: View {
    @Environment(SyncClient.self) private var client
    @State private var key = ""
    @State private var confirmRemove = false

    var body: some View {
        let ai = client.ai
        Form {
            Section {
                VStack(alignment: .leading, spacing: 8) {
                    Text("AI answers questions about this workspace, sums up conversations and helps with writing, for everyone in it. It asks Anthropic's Claude with an API key you add here, and what it uses is billed to that key's account.")
                    Text("Make a key at console.anthropic.com. The team server keeps it: it never goes to anyone's app, and here you see only its last four characters.")
                }
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets(top: 0, leading: 4, bottom: 0, trailing: 4))
            }
            if client.settings.server.isEmpty {
                Section {
                    Text("AI works in workspaces on a team server. Put this workspace on one in Work together, then add a key here.")
                }
            } else if !client.state.isConnected {
                Section {
                    Label("Connecting to the team server…", systemImage: "wifi.exclamationmark")
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("aiKeyConnecting")
                }
            } else if !client.aiOwnerRights {
                Section { Text("Only the workspace's owner can set its AI key.").foregroundStyle(.secondary) }
            } else {
                switch ai.keyHint {
                case .none:
                    Section {
                        HStack(spacing: 8) {
                            ProgressView().controlSize(.small)
                            Text("Checking…").foregroundStyle(.secondary)
                        }
                        .accessibilityIdentifier("aiKeyChecking")
                        if let e = ai.keyError { Text(L(e)).font(.footnote).foregroundStyle(.orange) }
                    }
                case .some(.none):
                    Section {
                        Label("AI is off: this workspace has no key yet.", systemImage: "sparkles")
                            .font(.body.weight(.semibold))
                            .accessibilityIdentifier("aiKeyState")
                    }
                    keySection(hasKey: false)
                case .some(.some(let hint)):
                    Section {
                        Label("AI is on for everyone in this workspace.", systemImage: "checkmark.circle.fill")
                            .font(.body.weight(.semibold))
                            .accessibilityIdentifier("aiKeyState")
                        Text("Key: \(Text(verbatim: hint).font(.system(.subheadline, design: .monospaced)))")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .accessibilityIdentifier("aiKeyHint")
                        Button("Remove key", role: .destructive) { confirmRemove = true }
                            .disabled(ai.keySending)
                            .accessibilityIdentifier("aiRemoveKey")
                    }
                    keySection(hasKey: true)
                }
            }
        }
        .scrollContentBackground(.hidden)
        .background(Calm.page)
        .navigationTitle("AI")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { client.aiAskKey() }
        .onChange(of: client.state.isConnected) { client.aiAskKey() }
        .onChange(of: ai.keyNotice) { if ai.keyNotice != nil { key = "" } }
        .onDisappear { client.aiClearKeyNotice() }
        .confirmationDialog("Remove the key? AI turns off for everyone until a key is added again.", isPresented: $confirmRemove, titleVisibility: .visible) {
            Button("Remove key", role: .destructive) { client.aiSetKey("") }
                .accessibilityIdentifier("aiConfirmRemoveKey")
            Button("Cancel", role: .cancel) {}
        }
    }

    @ViewBuilder func keySection(hasKey: Bool) -> some View {
        let ai = client.ai
        Section {
            SecureField("sk-ant-\u{2026}", text: $key)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .font(.system(.body, design: .monospaced))
                .onSubmit(save)
                .accessibilityIdentifier("aiKeyField")
            Button {
                save()
            } label: {
                HStack {
                    Text("Save key")
                    if ai.keySending {
                        Spacer()
                        ProgressView().controlSize(.small)
                    }
                }
            }
            .disabled(key.trimmed.isEmpty || ai.keySending)
            .accessibilityIdentifier("aiSaveKey")
        } header: {
            CalmHeader(hasKey ? "Use another key" : "Anthropic API key")
        } footer: {
            if let e = ai.keyError {
                Text(L(e)).foregroundStyle(.orange).accessibilityIdentifier("aiKeyError")
            } else if let n = ai.keyNotice {
                Text(L(n)).accessibilityIdentifier("aiKeyNotice")
            }
        }
    }

    func save() {
        guard !key.trimmed.isEmpty else { return }
        client.aiClearKeyNotice()
        client.aiSetKey(key)
    }
}
