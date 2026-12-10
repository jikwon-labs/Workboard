// Pictures and PDFs on a whiteboard, as on the Mac (src/app/more/
// wb_images.rs): photos from Photos, pictures and PDFs from Files (or
// dragged in beside the app on iPad) go up to the team server like chat
// pictures (FileAPI) and onto the board as "image" shapes (WorkboardKit
// WhiteboardPictures.swift). A PDF goes on as a picture per page. The
// board draws them under the pen strokes, so what is drawn on them shows.

import PDFKit
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers
import WorkboardKit

/// The board's pictures, decoded for the screen, for BoardLayer. Compared
/// by `version` only (a UIImage can't be), which grows as pictures come.
struct BoardImages: Equatable {
    var byFile: [String: UIImage] = [:]
    var version = 0

    static func == (a: BoardImages, b: BoardImages) -> Bool { a.version == b.version }
}

/// Fetches the pictures on the open board (from the cache or the server)
/// and decodes them at a size that stays sharp when zoomed in a little.
@MainActor
@Observable
final class BoardPictureLoader {
    private(set) var images = BoardImages()
    /// Files that couldn't be fetched or read, and why.
    private(set) var failed: [String: String] = [:]
    private var asked: Set<String> = []

    /// The longest side a board picture is decoded at (pixels).
    static let maxPixels = 1600

    func load(_ shapes: [BoardShape], client: SyncClient) async {
        for s in shapes where s.isPicture && !asked.contains(s.file) {
            asked.insert(s.file)
            do {
                let ext = (s.text as NSString).pathExtension.lowercased()
                let url = try await FileAPI.download(server: client.settings.server, auth: client.fileAuth, sha: s.file, ext: ext)
                if let image = await PictureCache.thumbnail(url, key: s.file, maxPixels: Self.maxPixels) {
                    images.byFile[s.file] = image
                    images.version += 1
                } else {
                    failed[s.file] = String(localized: "Can't show this file")
                }
            } catch let e as FileError {
                failed[s.file] = e.explanation
            } catch {
                failed[s.file] = error.localizedDescription
            }
        }
    }

    /// Try the ones that failed again (the board was opened again, or the
    /// connection came back).
    func retry() {
        for f in failed.keys { asked.remove(f) }
        failed = [:]
    }
}

/// Getting a picture ready for a board and putting it on the server.
enum BoardPictureMaker {
    struct NotAPicture: LocalizedError {
        var errorDescription: String? { String(localized: "Only pictures and PDFs can go on a whiteboard.") }
    }

    /// A photo from Photos (as the message box sends it: without where it
    /// was taken, a HEIC as a JPEG).
    static func photo(_ item: PhotosPickerItem, server: String, auth: String?) async throws -> BoardPicture {
        let a = try await MediaUpload.prepare(item)
        guard !a.isVideo, let data = a.data else { throw NotAPicture() }
        let sha = try await FileAPI.upload(server: server, auth: auth, data: data, contentType: a.contentType)
        FileAPI.keep(data, sha: sha, ext: (a.name as NSString).pathExtension.lowercased())
        return BoardPicture(file: sha, name: a.name, w: a.w, h: a.h)
    }

    /// A picture or a PDF from Files: a PDF gives a picture per page (at
    /// most WhiteboardPictures.maxPages) and whether pages were left out.
    static func file(_ url: URL, server: String, auth: String?) async throws -> (pictures: [BoardPicture], cut: Bool) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let name = url.lastPathComponent
        guard WhiteboardPictures.takes(name) else { throw NotAPicture() }
        if url.pathExtension.lowercased() == "pdf" {
            return try await pdf(url, server: server, auth: auth)
        }
        let raw = try Data(contentsOf: url)
        guard raw.count <= FileAPI.maxBytes else { throw FileError.tooLarge }
        let data: Data, ext: String
        if let common = PictureConvert.commonExt(raw) {
            (data, ext) = (MediaScrub.scrub(raw) ?? raw, common)
        } else if let c = PictureConvert.converted(raw) {
            (data, ext) = c
        } else {
            throw NotAPicture()
        }
        guard let image = UIImage(data: data) else { throw NotAPicture() }
        let sha = try await FileAPI.upload(server: server, auth: auth, data: data, contentType: ext == "jpg" ? "image/jpeg" : "image/\(ext)")
        FileAPI.keep(data, sha: sha, ext: ext)
        let shown = ((name as NSString).deletingPathExtension as NSString).appendingPathExtension(ext) ?? name
        return ([BoardPicture(file: sha, name: shown, w: Int(image.size.width * image.scale), h: Int(image.size.height * image.scale))], false)
    }

    /// PAGE_PX in wb_images.rs: how wide a PDF page is drawn.
    static let pagePixels: CGFloat = 1600

    /// Each page drawn on white as a PNG, put on the server.
    static func pdf(_ url: URL, server: String, auth: String?) async throws -> (pictures: [BoardPicture], cut: Bool) {
        guard let doc = PDFDocument(url: url), doc.pageCount > 0 else {
            throw PDFUnreadable()
        }
        let stem = (url.lastPathComponent as NSString).deletingPathExtension
        var out: [BoardPicture] = []
        for i in 0..<min(doc.pageCount, WhiteboardPictures.maxPages) {
            guard let page = doc.page(at: i) else { continue }
            let box = page.bounds(for: .mediaBox)
            guard box.width > 0, box.height > 0 else { continue }
            let size = CGSize(width: pagePixels, height: (pagePixels * box.height / box.width).rounded())
            let format = UIGraphicsImageRendererFormat()
            format.scale = 1
            let png = UIGraphicsImageRenderer(size: size, format: format).pngData { ctx in
                UIColor.white.setFill()
                ctx.fill(CGRect(origin: .zero, size: size))
                let c = ctx.cgContext
                c.translateBy(x: 0, y: size.height)
                c.scaleBy(x: size.width / box.width, y: -size.height / box.height)
                c.translateBy(x: -box.minX, y: -box.minY)
                page.draw(with: .mediaBox, to: c)
            }
            let sha = try await FileAPI.upload(server: server, auth: auth, data: png, contentType: "image/png")
            FileAPI.keep(png, sha: sha, ext: "png")
            out.append(BoardPicture(file: sha, name: "\(stem) \(i + 1).png", w: Int(size.width), h: Int(size.height), page: true))
        }
        guard !out.isEmpty else { throw PDFUnreadable() }
        return (out, doc.pageCount > WhiteboardPictures.maxPages)
    }

    struct PDFUnreadable: LocalizedError {
        var errorDescription: String? { String(localized: "This PDF has no pages that can be shown.") }
    }
}

extension BoardPainter {
    /// A board picture (under the strokes): decoded, or a grey box with a
    /// picture sign while it comes.
    func picture(_ s: BoardShape, _ image: UIImage?) {
        let r = screen(s.rect)
        if let image {
            ctx.draw(Image(uiImage: image).resizable(), in: r)
            ctx.stroke(Path(r), with: .color(Color(.separator)), lineWidth: 1)
        } else {
            ctx.fill(Path(roundedRect: r, cornerRadius: 2), with: .color(Color(.secondarySystemFill)))
            let side = min(28, r.width / 3, r.height / 3)
            if side > 6 {
                let sign = ctx.resolve(Image(systemName: "photo"))
                ctx.draw(sign, in: CGRect(x: r.midX - side / 2, y: r.midY - side / 2, width: side, height: side))
            }
        }
    }
}
