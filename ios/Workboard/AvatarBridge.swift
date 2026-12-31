// Small copies of teammates' profile photos in the folder the app shares with
// its extensions (MessageNotification.avatars), so the notification
// extension can show the sender's photo on a push without going to the
// server (it has no sign-in of its own). Named by the photo's sha256
// (MessageSender.avatarFile): a new photo is a new file, and the same photo in
// two workspaces is one.
//
// Made after each scan of the workspace (Notifier.scan): the photos not
// copied yet are downloaded as the app's own avatars are (AvatarPhotos), cut
// to MessageSender.avatarSide and written as PNGs. One that fails is tried
// again on a later scan. The workspace bot's icon goes with them.
//
// The pictures of bots without a photo (MessageSender.Icon: GitHub's mark,
// the app's icon) are drawn into the folder once in each run.

import ImageIO
import UIKit
import WorkboardKit

@MainActor
enum AvatarBridge {
    /// Photos already in the folder (or written) in this run.
    private static var done = Set<String>()
    private static var running = false
    private static var iconsDone = false

    static func update(client: SyncClient) {
        guard !running, let folder = MessageNotification.avatars else { return }
        if !iconsDone {
            iconsDone = true
            shareIcons(folder)
        }
        let me = client.me
        var seen = Set<String>()
        let photos = (client.view.members.filter { $0.id != me }.map(\.photo) + [client.view.botIcon])
            .compactMap { $0 }
            .filter { !done.contains($0.file) && seen.insert($0.file).inserted }
        guard !photos.isEmpty else { return }
        running = true
        Task {
            defer { running = false }
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            for p in photos {
                let dest = MessageSender.avatarFile(p.file, in: folder)
                if FileManager.default.fileExists(atPath: dest.path) {
                    done.insert(p.file)
                    continue
                }
                guard let local = await AvatarPhotos.local(file: p.file, name: p.name, client: client) else { continue }
                let png = await Task.detached { small(local) }.value
                guard let png, (try? png.write(to: dest, options: .atomic)) != nil else { continue }
                done.insert(p.file)
            }
        }
    }

    private static func shareIcons(_ folder: URL) {
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        for icon in MessageSender.Icon.allCases {
            try? picture(icon)?.pngData()?.write(to: MessageSender.iconFile(icon, in: folder), options: .atomic)
        }
    }

    /// A bot's picture as the chat shows it (GitHubIcon, BotIcon), filling
    /// its square: iOS cuts a sender's picture round itself.
    static func picture(_ icon: MessageSender.Icon) -> UIImage? {
        switch icon {
        case .workboard:
            return BotIcon.appIcon
        case .github:
            guard let mark = UIImage(named: "GitHubMark")?.withTintColor(.black, renderingMode: .alwaysOriginal) else { return nil }
            let side = CGFloat(MessageSender.avatarSide)
            let format = UIGraphicsImageRendererFormat()
            format.scale = 1
            format.opaque = true
            let all = CGRect(x: 0, y: 0, width: side, height: side)
            return UIGraphicsImageRenderer(size: all.size, format: format).image { c in
                UIColor.white.setFill()
                c.fill(all)
                mark.draw(in: all.insetBy(dx: side * 0.15, dy: side * 0.15))
            }
        }
    }

    /// The picture at `url` cut to the notification's size, as a PNG.
    nonisolated static func small(_ url: URL) -> Data? {
        guard let src = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        let opts: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: MessageSender.avatarSide,
        ]
        guard let cg = CGImageSourceCreateThumbnailAtIndex(src, 0, opts as CFDictionary) else { return nil }
        return UIImage(cgImage: cg).pngData()
    }
}
