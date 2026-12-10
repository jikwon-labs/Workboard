// Pictures and PDF pages on a whiteboard, as the Mac app puts them there
// (src/app/more/wb_images.rs): an "image" shape whose `file` is the
// picture's sha256 and whose `text` is its name. A lot added together is
// laid out from a point, left to right, a few to a row.

import CoreGraphics
import Foundation

/// A picture ready to go on a board: on the server, with its size.
public struct BoardPicture: Equatable, Sendable {
    public var file: String
    public var name: String
    /// Its size in pixels (0 when not known).
    public var w: Int
    public var h: Int
    /// A PDF's page (it goes on a little larger, so its words can be read).
    public var page: Bool

    public init(file: String, name: String, w: Int, h: Int, page: Bool = false) {
        self.file = file
        self.name = name
        self.w = w
        self.h = h
        self.page = page
    }
}

public enum WhiteboardPictures {
    /// PICTURE_FIT and PAGE_FIT in wb_images.rs.
    public static let pictureFit: Double = 480
    public static let pageFit: Double = 560
    /// MAX_PAGES, PER_ROW and SPACING in wb_images.rs.
    public static let maxPages = 30
    static let perRow = 5
    static let spacing: Double = 24

    /// How big a picture `w` x `h` pixels goes on the board: no larger than
    /// `fit` either way, and no larger than it is (picture_size).
    public static func size(w: Int, h: Int, fit: Double) -> [Double] {
        guard w > 0, h > 0 else { return [fit * 0.6, fit * 0.45] }
        let (fw, fh) = (Double(w), Double(h))
        let k = min(fit / max(fw, fh), 1)
        return [max(fw * k, 24), max(fh * k, 24)]
    }

    /// Where pictures of these sizes go, laid out from `anchor` (the first
    /// one's middle): left to right, a new row after every `perRow`.
    public static func layout(_ sizes: [[Double]], anchor: [Double]) -> [[Double]] {
        var out: [[Double]] = []
        var next: [Double]?
        var left = 0.0, rowH = 0.0, inRow = 0
        for s in sizes {
            let pos: [Double]
            if let n = next {
                if inRow >= perRow {
                    inRow = 0
                    pos = [left, n[1] + rowH + spacing]
                    rowH = 0
                } else {
                    pos = n
                }
            } else {
                pos = [anchor[0] - s[0] / 2, anchor[1] - s[1] / 2]
                left = pos[0]
            }
            next = [pos[0] + s[0] + spacing, pos[1]]
            rowH = max(rowH, s[1])
            inRow += 1
            out.append(pos)
        }
        return out
    }

    /// Whether a file can go on a board, from its name: a picture or a PDF.
    public static func takes(_ name: String) -> Bool {
        let ext = (name as NSString).pathExtension.lowercased()
        return ext == "pdf" || pictureExts.contains(ext)
    }

    /// IMAGE_EXTS in src/media.rs.
    public static let pictureExts: Set<String> = ["jpg", "jpeg", "png", "gif", "heic", "heif", "webp", "tif", "tiff", "bmp"]
}

extension Edits {
    /// Pictures put on a board together, laid out from `at` (the board
    /// point the first one's middle goes on), each with its id from `ids`.
    @discardableResult
    public static func addPictures(_ data: inout JSON, board: UInt64, pictures: [BoardPicture], ids: [UInt64], at: [Double]) -> Bool {
        guard !pictures.isEmpty, ids.count >= pictures.count else { return false }
        let sizes = pictures.map {
            WhiteboardPictures.size(w: $0.w, h: $0.h, fit: $0.page ? WhiteboardPictures.pageFit : WhiteboardPictures.pictureFit)
        }
        let places = WhiteboardPictures.layout(sizes, anchor: at)
        return data.tryUpdateItem(at: "extra.whiteboards", id: board) { b in
            for (i, p) in pictures.enumerated() {
                b.append(at: "shapes", [
                    "id": .id(ids[i]), "kind": "image",
                    "pos": .array(places[i].map(JSON.double)), "size": .array(sizes[i].map(JSON.double)),
                    "text": .string(p.name), "color": [.int(32), .int(32), .int(32)],
                    "file": .string(p.file),
                ])
            }
            return true
        }
    }
}
