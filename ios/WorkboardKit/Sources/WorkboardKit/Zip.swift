// Reading a .zip file without unpacking it: the central directory first,
// then one entry's bytes at a time, straight from the file. A Slack export
// can be gigabytes (it holds every day of every channel); only the list of
// entries and the entry being read are ever in memory.
//
// What the Mac app's zip reader (the `zip` crate with deflate, used by
// src/app/slack.rs) reads, this reads too: stored and deflated entries, ZIP64
// archives (more than 65,535 entries, or entries and offsets past 4 GB), UTF-8
// names and data descriptors (sizes come from the central directory). CRC-32s
// are checked. Like the Mac's unpacking, an archive with a name that would
// land outside the folder it is unpacked into ("../x", "/x") is refused as a
// whole, and encrypted entries can't be read. Deflate is Apple's Compression
// framework (COMPRESSION_ZLIB is raw deflate), so the kit stays free of other
// packages.

import Compression
import Foundation

public enum ZipError: Error, Equatable, CustomStringConvertible {
    /// Not a zip file (no end of central directory), or a damaged one.
    case notZip
    case damaged(String)
    case unsupported(String)

    public var description: String {
        switch self {
        case .notZip: return "not a zip file"
        case .damaged(let why): return "damaged zip: \(why)"
        case .unsupported(let what): return "unsupported zip: \(what)"
        }
    }
}

/// One file or folder in a zip, as its central directory lists it.
public struct ZipEntry: Sendable, Equatable {
    /// The path inside the archive, with "/" between folders.
    public let name: String
    /// 0 stored, 8 deflated.
    public let method: UInt16
    public let flags: UInt16
    public let crc: UInt32
    public let compressedSize: UInt64
    public let size: UInt64
    /// Where its local header starts.
    public let offset: UInt64

    public var isDirectory: Bool { name.hasSuffix("/") }
}

public final class ZipReader {
    public let entries: [ZipEntry]
    private let handle: FileHandle
    private let fileSize: UInt64

    /// Open `url` and read its list of entries.
    public init(url: URL) throws {
        guard let h = try? FileHandle(forReadingFrom: url) else { throw ZipError.notZip }
        handle = h
        do {
            fileSize = try h.seekToEnd()
            entries = try Self.centralDirectory(h, size: fileSize)
        } catch {
            try? h.close()
            throw error
        }
        // a name that would land outside the folder it is unpacked into
        // fails the whole archive, as unpacking it on the Mac does
        if let bad = entries.first(where: { !Self.safeName($0.name) }) {
            try? h.close()
            throw ZipError.damaged("unsafe name \(bad.name)")
        }
    }

    deinit { try? handle.close() }

    /// The entry with this exact name.
    public func entry(_ name: String) -> ZipEntry? { entries.first { $0.name == name } }

    /// One entry's contents, at most `limit` bytes uncompressed.
    public func data(_ e: ZipEntry, limit: UInt64 = 1 << 30) throws -> Data {
        guard e.flags & 1 == 0 else { throw ZipError.unsupported("encrypted entry \(e.name)") }
        guard e.size <= limit else { throw ZipError.unsupported("\(e.name) is too big") }
        let local = try read(at: e.offset, count: 30)
        guard local.u32(0) == 0x0403_4b50 else { throw ZipError.damaged("no local header for \(e.name)") }
        let start = try Self.add(e.offset, 30 + UInt64(local.u16(26)) + UInt64(local.u16(28)), "\(e.name) starts past the end")
        guard try Self.add(start, e.compressedSize, "\(e.name) runs past the end") <= fileSize else { throw ZipError.damaged("\(e.name) runs past the end") }
        let out: Data
        switch e.method {
        case 0:
            guard e.compressedSize == e.size else { throw ZipError.damaged("stored \(e.name) has two sizes") }
            out = try read(at: start, count: Int(e.size))
        case 8:
            out = try inflate(from: start, count: e.compressedSize, expect: e.size, name: e.name)
        default:
            throw ZipError.unsupported("compression method \(e.method) (\(e.name))")
        }
        guard out.count == e.size else { throw ZipError.damaged("\(e.name) has the wrong size") }
        guard Self.crc32(out) == e.crc else { throw ZipError.damaged("\(e.name) fails its checksum") }
        return out
    }

    // MARK: reading the file

    private func read(at offset: UInt64, count: Int) throws -> Data {
        guard count >= 0, try Self.add(offset, UInt64(count), "read past the end") <= fileSize else { throw ZipError.damaged("read past the end") }
        try handle.seek(toOffset: offset)
        let d = try handle.read(upToCount: count) ?? Data()
        guard d.count == count else { throw ZipError.damaged("short read") }
        return d
    }

    /// Raw deflate, read from the file a chunk at a time.
    private func inflate(from start: UInt64, count: UInt64, expect: UInt64, name: String) throws -> Data {
        var out = Data()
        out.reserveCapacity(Int(min(expect, 64 << 20)))
        let dstSize = 64 << 10
        let dst = UnsafeMutablePointer<UInt8>.allocate(capacity: dstSize)
        defer { dst.deallocate() }
        let streamPtr = UnsafeMutablePointer<compression_stream>.allocate(capacity: 1)
        defer { streamPtr.deallocate() }
        guard compression_stream_init(streamPtr, COMPRESSION_STREAM_DECODE, COMPRESSION_ZLIB) == COMPRESSION_STATUS_OK else {
            throw ZipError.damaged("can't inflate")
        }
        defer { compression_stream_destroy(streamPtr) }
        var left = count
        var at = start
        var finished = false
        let empty: [UInt8] = [0]
        while !finished {
            let take = Int(min(left, 1 << 20))
            let chunk = take > 0 ? try read(at: at, count: take) : Data()
            at += UInt64(take)
            left -= UInt64(take)
            let flags: Int32 = left == 0 ? Int32(COMPRESSION_STREAM_FINALIZE.rawValue) : 0
            try empty.withUnsafeBufferPointer { none in
                try chunk.withUnsafeBytes { (src: UnsafeRawBufferPointer) in
                    streamPtr.pointee.src_ptr = src.bindMemory(to: UInt8.self).baseAddress ?? none.baseAddress!
                    streamPtr.pointee.src_size = chunk.count
                    while true {
                        streamPtr.pointee.dst_ptr = dst
                        streamPtr.pointee.dst_size = dstSize
                        let status = compression_stream_process(streamPtr, flags)
                        let made = dstSize - streamPtr.pointee.dst_size
                        if made > 0 {
                            out.append(dst, count: made)
                            if UInt64(out.count) > expect { throw ZipError.damaged("\(name) is bigger than it says") }
                        }
                        if status == COMPRESSION_STATUS_END {
                            finished = true
                            return
                        }
                        guard status == COMPRESSION_STATUS_OK else { throw ZipError.damaged("\(name) doesn't inflate") }
                        // this chunk is used up and nothing more is waiting to come out
                        if streamPtr.pointee.src_size == 0 && streamPtr.pointee.dst_size > 0 { return }
                    }
                }
            }
            if left == 0 && !finished { throw ZipError.damaged("\(name) ends too soon") }
        }
        return out
    }

    /// `a + b`, or the damaged error when a broken number makes it overflow.
    static func add(_ a: UInt64, _ b: UInt64, _ why: String) throws -> UInt64 {
        let (sum, over) = a.addingReportingOverflow(b)
        if over { throw ZipError.damaged(why) }
        return sum
    }

    // MARK: the central directory

    private static func centralDirectory(_ h: FileHandle, size: UInt64) throws -> [ZipEntry] {
        guard size >= 22 else { throw ZipError.notZip }
        // the end record is in the last 22 bytes plus at most a 64 KB comment
        let tailLen = Int(min(size, 22 + 0xFFFF))
        try h.seek(toOffset: size - UInt64(tailLen))
        guard let tail = try h.read(upToCount: tailLen), tail.count == tailLen else { throw ZipError.notZip }
        var eocd: Int?
        var i = tailLen - 22
        while i >= 0 {
            if tail.u32(i) == 0x0605_4b50 {
                eocd = i
                break
            }
            i -= 1
        }
        guard let e = eocd else { throw ZipError.notZip }
        var count = UInt64(tail.u16(e + 10))
        var cdSize = UInt64(tail.u32(e + 12))
        var cdOffset = UInt64(tail.u32(e + 16))
        let eocdAt = size - UInt64(tailLen) + UInt64(e)
        if count == 0xFFFF || cdSize == 0xFFFF_FFFF || cdOffset == 0xFFFF_FFFF {
            // ZIP64: a locator just before the end record points at the
            // ZIP64 end record with the real numbers
            guard eocdAt >= 20 else { throw ZipError.damaged("no ZIP64 locator") }
            try h.seek(toOffset: eocdAt - 20)
            guard let loc = try h.read(upToCount: 20), loc.count == 20, loc.u32(0) == 0x0706_4b50 else {
                throw ZipError.damaged("no ZIP64 locator")
            }
            let at = loc.u64(8)
            guard try add(at, 56, "ZIP64 end record past the end") <= size else { throw ZipError.damaged("ZIP64 end record past the end") }
            try h.seek(toOffset: at)
            guard let rec = try h.read(upToCount: 56), rec.count == 56, rec.u32(0) == 0x0606_4b50 else {
                throw ZipError.damaged("no ZIP64 end record")
            }
            count = rec.u64(32)
            cdSize = rec.u64(40)
            cdOffset = rec.u64(48)
        }
        guard try add(cdOffset, cdSize, "central directory past the end") <= size, cdSize <= 1 << 31 else { throw ZipError.damaged("central directory past the end") }
        try h.seek(toOffset: cdOffset)
        guard let cd = try h.read(upToCount: Int(cdSize)), cd.count == Int(cdSize) else { throw ZipError.damaged("short central directory") }
        var out: [ZipEntry] = []
        out.reserveCapacity(Int(min(count, 1 << 20)))
        var p = 0
        while out.count < count {
            guard p + 46 <= cd.count, cd.u32(p) == 0x0201_4b50 else { throw ZipError.damaged("bad central directory entry") }
            let flags = cd.u16(p + 8)
            let method = cd.u16(p + 10)
            let crc = cd.u32(p + 16)
            var csize = UInt64(cd.u32(p + 20))
            var usize = UInt64(cd.u32(p + 24))
            let nameLen = Int(cd.u16(p + 28))
            let extraLen = Int(cd.u16(p + 30))
            let commentLen = Int(cd.u16(p + 32))
            var offset = UInt64(cd.u32(p + 42))
            let nameStart = p + 46
            guard nameStart + nameLen + extraLen + commentLen <= cd.count else { throw ZipError.damaged("entry runs past the directory") }
            let nameBytes = cd.subdata(in: (cd.startIndex + nameStart)..<(cd.startIndex + nameStart + nameLen))
            let name = String(data: nameBytes, encoding: .utf8) ?? String(decoding: nameBytes, as: UTF8.self)
            // ZIP64 sizes and offset, in that order, for each one too big above
            var x = nameStart + nameLen
            let xEnd = x + extraLen
            while x + 4 <= xEnd {
                let id = cd.u16(x)
                let len = Int(cd.u16(x + 2))
                var f = x + 4
                if id == 0x0001 {
                    if usize == 0xFFFF_FFFF, f + 8 <= x + 4 + len { usize = cd.u64(f); f += 8 }
                    if csize == 0xFFFF_FFFF, f + 8 <= x + 4 + len { csize = cd.u64(f); f += 8 }
                    if offset == 0xFFFF_FFFF, f + 8 <= x + 4 + len { offset = cd.u64(f); f += 8 }
                }
                x += 4 + len
            }
            out.append(ZipEntry(name: name, method: method, flags: flags, crc: crc, compressedSize: csize, size: usize, offset: offset))
            p = xEnd + commentLen
        }
        return out
    }

    /// Whether unpacking this name stays inside the folder (the zip crate's
    /// enclosed_name): no absolute path, drive or "..".
    static func safeName(_ name: String) -> Bool {
        if name.hasPrefix("/") || name.hasPrefix("\\") || name.contains("\0") { return false }
        if name.count >= 2, name.dropFirst().first == ":" { return false }
        var depth = 0
        for part in name.split(whereSeparator: { $0 == "/" || $0 == "\\" }) {
            switch part {
            case ".": continue
            case "..":
                depth -= 1
                if depth < 0 { return false }
            default: depth += 1
            }
        }
        return true
    }

    // MARK: CRC-32

    private static let crcTable: [UInt32] = (0..<256).map { n -> UInt32 in
        var c = UInt32(n)
        for _ in 0..<8 { c = c & 1 != 0 ? 0xEDB8_8320 ^ (c >> 1) : c >> 1 }
        return c
    }

    public static func crc32(_ d: Data) -> UInt32 {
        var c: UInt32 = 0xFFFF_FFFF
        d.withUnsafeBytes { (b: UnsafeRawBufferPointer) in
            for byte in b { c = crcTable[Int((c ^ UInt32(byte)) & 0xFF)] ^ (c >> 8) }
        }
        return c ^ 0xFFFF_FFFF
    }
}

extension Data {
    func u16(_ i: Int) -> UInt16 {
        let s = startIndex + i
        return UInt16(self[s]) | UInt16(self[s + 1]) << 8
    }

    func u32(_ i: Int) -> UInt32 {
        UInt32(u16(i)) | UInt32(u16(i + 2)) << 16
    }

    func u64(_ i: Int) -> UInt64 {
        UInt64(u32(i)) | UInt64(u32(i + 4)) << 32
    }
}
