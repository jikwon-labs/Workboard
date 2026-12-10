// The Mac Share extension: "Share > Workboard" in Safari, Finder, Photos and
// other apps. It stays thin: what was shared (a link, text, copies of files)
// goes into ShareInbox/<id>/ in the folder it shares with the app
// (AppGroup), with item.json saying what it is, and the app is opened with
// workboard://share?id=<id>. The app asks where it goes and removes the
// folder after (src/app/share_in.rs). Built into the Mac app by
// scripts/bundle.sh, with WorkboardShared/AppGroup.swift.

import AppKit
import UniformTypeIdentifiers

final class ShareViewController: NSViewController {
    override var nibName: NSNib.Name? { nil }

    /// A small sheet with a spinner while the files are copied; it goes as
    /// soon as the app is opened.
    override func loadView() {
        let v = NSView(frame: NSRect(x: 0, y: 0, width: 240, height: 64))
        let spinner = NSProgressIndicator(frame: NSRect(x: 104, y: 16, width: 32, height: 32))
        spinner.style = .spinning
        spinner.startAnimation(nil)
        v.addSubview(spinner)
        view = v
    }

    override func viewDidAppear() {
        super.viewDidAppear()
        let items = (extensionContext?.inputItems as? [NSExtensionItem]) ?? []
        Task { @MainActor in
            await self.share(items)
        }
    }

    @MainActor
    private func share(_ items: [NSExtensionItem]) async {
        guard let inbox = AppGroup.folder?.appendingPathComponent("ShareInbox", isDirectory: true) else {
            fail("The shared folder isn't set up")
            return
        }
        let id = UUID().uuidString
        let dir = inbox.appendingPathComponent(id, isDirectory: true)
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        } catch {
            fail("\(error)")
            return
        }
        var item = Item()
        for e in items {
            if item.title.isEmpty, let t = e.attributedTitle?.string, !t.isEmpty {
                item.title = t
            }
            if item.text.isEmpty, let t = e.attributedContentText?.string, !t.isEmpty {
                item.text = t
            }
            for p in e.attachments ?? [] {
                await take(p, into: dir, &item)
            }
        }
        // Safari gives the page's title as the text beside its link
        if item.title.isEmpty, !item.url.isEmpty, !item.text.isEmpty, !item.text.contains("\n"), item.text != item.url {
            item.title = item.text
            item.text = ""
        }
        do {
            let json = try JSONSerialization.data(withJSONObject: item.json, options: [])
            try json.write(to: dir.appendingPathComponent("item.json"), options: .atomic)
        } catch {
            try? FileManager.default.removeItem(at: dir)
            fail("\(error)")
            return
        }
        let link = URL(string: "workboard://share?id=\(id)")!
        let opened = await extensionContext?.open(link) ?? false
        if !opened {
            NSWorkspace.shared.open(link)
        }
        extensionContext?.completeRequest(returningItems: nil, completionHandler: nil)
    }

    /// One shared thing: a file (copied), a link, text or a picture.
    private func take(_ p: NSItemProvider, into dir: URL, _ item: inout Item) async {
        if p.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier),
           let url = await loadURL(p, UTType.fileURL.identifier), url.isFileURL {
            if let name = copy(url, into: dir) {
                item.files.append(name)
            }
        } else if p.hasItemConformingToTypeIdentifier(UTType.url.identifier),
                  let url = await loadURL(p, UTType.url.identifier) {
            if item.url.isEmpty {
                item.url = url.absoluteString
            }
        } else if p.hasItemConformingToTypeIdentifier(UTType.plainText.identifier),
                  let text = try? await p.loadItem(forTypeIdentifier: UTType.plainText.identifier) {
            let s = (text as? String) ?? (text as? NSAttributedString)?.string
                ?? (text as? Data).flatMap { String(data: $0, encoding: .utf8) } ?? ""
            if !s.isEmpty {
                item.text = item.text.isEmpty ? s : item.text + "\n" + s
            }
        } else if p.hasItemConformingToTypeIdentifier(UTType.image.identifier),
                  let name = await copyImage(p, into: dir) {
            item.files.append(name)
        }
    }

    private func loadURL(_ p: NSItemProvider, _ type: String) async -> URL? {
        guard let v = try? await p.loadItem(forTypeIdentifier: type) else { return nil }
        if let u = v as? URL { return u }
        if let d = v as? Data { return URL(dataRepresentation: d, relativeTo: nil) }
        if let s = v as? String { return URL(string: s) }
        return nil
    }

    /// A copy of the file in the item's folder, under a name not taken
    /// there yet. Folders aren't sent.
    private func copy(_ url: URL, into dir: URL) -> String? {
        var isDir: ObjCBool = false
        guard FileManager.default.fileExists(atPath: url.path, isDirectory: &isDir), !isDir.boolValue else {
            return nil
        }
        let to = freeName(url.lastPathComponent, in: dir)
        do {
            try FileManager.default.copyItem(at: url, to: dir.appendingPathComponent(to))
            return to
        } catch {
            return nil
        }
    }

    /// A picture shared without a file (a screenshot's preview, say).
    private func copyImage(_ p: NSItemProvider, into dir: URL) async -> String? {
        await withCheckedContinuation { done in
            _ = p.loadFileRepresentation(forTypeIdentifier: UTType.image.identifier) { url, _ in
                // the file is only there inside this call
                done.resume(returning: url.flatMap { self.copy($0, into: dir) })
            }
        }
    }

    private func freeName(_ name: String, in dir: URL) -> String {
        let clean = name.isEmpty || name == "item.json" || name.hasPrefix(".") ? "File" : name
        let fm = FileManager.default
        if !fm.fileExists(atPath: dir.appendingPathComponent(clean).path) {
            return clean
        }
        let base = (clean as NSString).deletingPathExtension
        let ext = (clean as NSString).pathExtension
        var n = 2
        while true {
            let candidate = ext.isEmpty ? "\(base) \(n)" : "\(base) \(n).\(ext)"
            if !fm.fileExists(atPath: dir.appendingPathComponent(candidate).path) {
                return candidate
            }
            n += 1
        }
    }

    private func fail(_ why: String) {
        extensionContext?.cancelRequest(withError: NSError(
            domain: "local.workboard.app.share", code: 1,
            userInfo: [NSLocalizedDescriptionKey: why]))
    }
}

/// What item.json says (src/app/share_in.rs `Shared`).
private struct Item {
    var title = ""
    var url = ""
    var text = ""
    var files: [String] = []

    var json: [String: Any] {
        ["title": title, "url": url, "text": text, "files": files]
    }
}
