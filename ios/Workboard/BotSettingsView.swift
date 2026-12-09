// The workspace's own bot, as on the Mac (Settings > General's Bot name and
// Bot icon, src/app/menus/workspace.rs): what the team server posts in a
// conversation for someone (a huddle being recorded, its meeting notes) goes
// under the bot. The owner names it and gives it a picture; until then it's
// "Workboard" with the app's icon. Bot messages show both (BotIcon).

import PhotosUI
import SwiftUI
import WorkboardKit

/// The bot's picture filling a rounded square of `size`: the icon its owner
/// chose (`file`, or `image` when it was just picked), else the app's icon.
struct BotIcon: View {
    @Environment(SyncClient.self) private var client: SyncClient?
    @Environment(\.displayScale) private var scale
    let file: String?
    var name = ""
    var image: UIImage?
    var size: CGFloat = 36
    @State private var loaded: UIImage?

    /// The workspace bot's icon as the copy has it.
    init(_ icon: AttachmentView?, size: CGFloat = 36) {
        file = icon?.file
        name = icon?.name ?? ""
        self.size = size
    }

    init(file: String?, name: String, image: UIImage?, size: CGFloat) {
        self.file = file
        self.name = name
        self.image = image
        self.size = size
    }

    /// The app's own icon, as the home screen shows it.
    static let appIcon = UIImage(named: "AppIcon60x60")

    var pixels: Int { max(1, Int((size * scale).rounded(.up))) }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: size * 0.22, style: .continuous)
        let picture = image ?? file.flatMap { AvatarPhotos.cached(file: $0, pixels: pixels) } ?? loaded
        Group {
            if let picture {
                Image(uiImage: picture).resizable().scaledToFill()
            } else if file != nil {
                // the chosen icon on its way down
                Color(.secondarySystemFill)
            } else if let app = Self.appIcon {
                Image(uiImage: app).resizable()
            } else {
                Color.accentColor
            }
        }
        .frame(width: size, height: size)
        .clipShape(shape)
        .overlay(shape.strokeBorder(Color.primary.opacity(0.08), lineWidth: 0.5))
        .task(id: file) {
            guard let client, let file else { return }
            loaded = await AvatarPhotos.image(file: file, name: name, pixels: pixels, client: client)
        }
        .accessibilityHidden(true)
    }
}

/// Settings > Workspace bot, the owner's: the bot's name and icon, written on
/// Save. A picture chosen here is cut to its middle square, shrunk and put
/// on the team server at once, like a profile photo.
struct BotSettingsView: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    /// The icon Save writes (an Attachment), nil for the app's.
    @State private var icon: JSON?
    /// The picture just chosen, shown before it comes back down.
    @State private var shown: UIImage?
    @State private var picked: PhotosPickerItem?
    @State private var uploading = false
    @State private var problem: String?
    @State private var filled = false

    var body: some View {
        Form {
            Section {
                VStack(spacing: 12) {
                    preview
                    // plain words in one line, as under a profile photo
                    HStack(spacing: 28) {
                        PhotosPicker(selection: $picked, matching: .images) {
                            Text("Upload icon")
                        }
                        .accessibilityIdentifier("uploadBotIconButton")
                        if icon != nil {
                            Button("Use app icon") {
                                icon = nil
                                shown = nil
                                problem = nil
                            }
                            .accessibilityIdentifier("useAppIconButton")
                        }
                    }
                    .lineLimit(1)
                    .buttonStyle(.borderless)
                    .disabled(uploading || !client.canEdit)
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 6)
                if let problem {
                    Text(L(problem)).font(.footnote).foregroundStyle(.red)
                        .accessibilityIdentifier("botIconProblem")
                }
            } header: {
                Text("Bot icon")
            }
            Section {
                TextField(Edits.defaultBotName, text: $name)
                    .autocorrectionDisabled()
                    .accessibilityIdentifier("botNameField")
            } header: {
                Text("Bot name")
            } footer: {
                Text("The bot tells the conversation when a huddle is being recorded and when its meeting notes are ready.")
            }
        }
        .navigationTitle("Workspace bot")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button("Save", action: save)
                    .disabled(!client.canEdit || uploading)
                    .accessibilityIdentifier("saveBotButton")
            }
        }
        .onAppear(perform: fill)
        .onChange(of: name) { _, n in
            if n.count > Edits.maxBotName { name = String(n.prefix(Edits.maxBotName)) }
        }
        .onChange(of: picked) { _, item in
            if let item { Task { await use(item) } }
        }
    }

    /// How the bot shows by its messages: its icon over its name, as typed.
    var preview: some View {
        VStack(spacing: 8) {
            ZStack {
                BotIcon(file: icon?["file"]?.string, name: icon?["name"]?.string ?? "", image: shown, size: 72)
                if uploading {
                    RoundedRectangle(cornerRadius: 72 * 0.22, style: .continuous).fill(.black.opacity(0.35))
                    ProgressView().tint(.white)
                }
            }
            .frame(width: 72, height: 72)
            .accessibilityElement()
            .accessibilityLabel(Text("Bot icon"))
            .accessibilityIdentifier("botIconPreview")
            HStack(spacing: 6) {
                Text(verbatim: Edits.botName(name)).font(.subheadline.weight(.semibold))
                Text("APP").font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
                    .padding(.horizontal, 4).background(RoundedRectangle(cornerRadius: 3).fill(Color(.secondarySystemFill)))
            }
        }
    }

    func fill() {
        guard !filled else { return }
        filled = true
        name = client.data?.at("extra.bot_name")?.string ?? ""
        // kept as the copy has it, so saving without a new one writes nothing
        icon = client.view.botIcon == nil ? nil : client.data?.at("extra.bot_icon")
    }

    func use(_ item: PhotosPickerItem) async {
        picked = nil
        problem = nil
        uploading = true
        defer { uploading = false }
        guard let raw = try? await item.loadTransferable(type: Data.self) else {
            problem = "That picture couldn't be read."
            return
        }
        await use(raw)
    }

    /// A picture as the bot's icon: made square and small here, then put on
    /// the server (Save names it).
    func use(_ raw: Data) async {
        uploading = true
        defer { uploading = false }
        guard let made = await Task.detached(priority: .userInitiated, operation: { PictureConvert.profilePhoto(raw) }).value else {
            problem = "That picture couldn't be read."
            return
        }
        do {
            let sha = try await FileAPI.upload(server: client.settings.server, auth: client.fileAuth, data: made.png, contentType: "image/png")
            FileAPI.keep(made.png, sha: sha, ext: "png")
            shown = UIImage(data: made.png)
            icon = FileAPI.attachment(sha: sha, name: Edits.botIconName, isVideo: false, bytes: made.png.count, w: made.side, h: made.side, secs: 0)
        } catch let e as FileError {
            problem = e.explanation
        } catch {
            problem = error.localizedDescription
        }
    }

    func save() {
        client.edit { d, _ in Edits.setBot(&d, name: name, icon: icon) }
        dismiss()
    }
}

/// GitHub's app icon: its white mark on a dark rounded square, in place of
/// the subscriber's photo on GitHub's messages (paint_github_icon on the
/// Mac). The mark is Octicons' mark-github (MIT, github.com/primer/octicons).
struct GitHubIcon: View {
    var size: CGFloat = 36

    var body: some View {
        RoundedRectangle(cornerRadius: size * 0.22, style: .continuous)
            .fill(Color(red: 0x24 / 255, green: 0x29 / 255, blue: 0x2f / 255))
            .frame(width: size, height: size)
            .overlay {
                Image("GitHubMark")
                    .resizable()
                    .renderingMode(.template)
                    .foregroundStyle(.white)
                    .frame(width: size * 0.66, height: size * 0.66)
            }
            .accessibilityHidden(true)
    }
}

/// A GitHub message as Slack's GitHub app shows it (github_card on the
/// Mac): a coloured bar, what happened and who, the number and title (which
/// opens it on GitHub), an opened one's description and the repository.
struct GitHubCard: View {
    let card: GitHubCardView
    @Environment(\.openURL) private var openURL

    var barColor: Color {
        switch card.tone {
        case .green: Color(red: 0x1f / 255, green: 0x88 / 255, blue: 0x3d / 255)
        case .purple: Color(red: 0x82 / 255, green: 0x50 / 255, blue: 0xdf / 255)
        case .red: Color(red: 0xcf / 255, green: 0x22 / 255, blue: 0x2e / 255)
        case .gray: Color(red: 0x8c / 255, green: 0x95 / 255, blue: 0x9f / 255)
        }
    }

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            RoundedRectangle(cornerRadius: 2).fill(barColor).frame(width: 4)
            VStack(alignment: .leading, spacing: 3) {
                Text(String(format: String(localized: String.LocalizationValue(card.headKey)), card.by))
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                Button {
                    if let u = URL(string: card.url) { openURL(u) }
                } label: {
                    Text(card.heading)
                        .font(.body.weight(.semibold))
                        .foregroundStyle(Color.accentColor)
                        .multilineTextAlignment(.leading)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("githubCardTitle")
                if !card.body.isEmpty {
                    Text(card.body).font(.subheadline).lineLimit(4)
                }
                Text(card.repo).font(.caption).foregroundStyle(.tertiary)
            }
            Spacer(minLength: 0)
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.vertical, 2)
    }
}
