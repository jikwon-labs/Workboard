// Crash reports (crates/wb-net/src/crash.rs, server/src/crash.rs): iOS tells
// this app about its crashes the next time it opens (MetricKit, see
// CrashWatch.swift in the app); each waits here until the team server has
// it. Owners and admins see everyone's in Settings > Crashes, as on the Mac
// (src/app/crashes.rs).
//
// A report says where the program was, not what people wrote: an error's
// words go through `CrashScrub`.

import Foundation

/// One crash (wb_net::CrashReport).
public struct CrashReport: Equatable, Sendable {
    /// This crash's own id: sent twice, it counts once.
    public var id: String
    /// "ios" (iPhone), "ipad", "macos", "windows" or "server".
    public var platform: String
    public var version: String
    public var os: String
    public var device: String
    public var survived: Bool
    public var reason: String
    public var place: String
    /// The calls that led there, one a line, the innermost first.
    public var stack: String
    /// When (milliseconds).
    public var at: Int64

    public init(id: String, platform: String = "ios", version: String = "", os: String = "", device: String = "",
                survived: Bool = false, reason: String = "", place: String = "", stack: String = "", at: Int64 = 0) {
        self.id = id; self.platform = platform; self.version = version; self.os = os; self.device = device
        self.survived = survived; self.reason = reason; self.place = place; self.stack = stack; self.at = at
    }

    public init(_ j: JSON) {
        self.init(id: j["id"]?.string ?? "", platform: j["platform"]?.string ?? "", version: j["version"]?.string ?? "",
                  os: j["os"]?.string ?? "", device: j["device"]?.string ?? "", survived: j["survived"]?.bool ?? false,
                  reason: j["reason"]?.string ?? "", place: j["place"]?.string ?? "", stack: j["stack"]?.string ?? "",
                  at: j["at"]?.int ?? 0)
    }

    public var json: JSON {
        ["id": .string(id), "platform": .string(platform), "version": .string(version), "os": .string(os),
         "device": .string(device), "survived": .bool(survived), "reason": .string(reason), "place": .string(place),
         "stack": .string(stack), "at": .int(at)]
    }
}

/// The same crash however often it happened (wb_net::CrashGroup).
public struct CrashGroup: Identifiable, Equatable, Sendable {
    public let id: String
    public let platform: String
    public let version: String
    public let os: String
    public let device: String
    public let survived: Bool
    public let reason: String
    public let place: String
    public let count: Int64
    public let people: Int64
    /// When it first and last happened (milliseconds).
    public let first: Int64
    public let last: Int64

    init?(_ j: JSON) {
        guard let id = j["id"]?.string, !id.isEmpty else { return nil }
        self.id = id
        platform = j["platform"]?.string ?? ""
        version = j["version"]?.string ?? ""
        os = j["os"]?.string ?? ""
        device = j["device"]?.string ?? ""
        survived = j["survived"]?.bool ?? false
        reason = j["reason"]?.string ?? ""
        place = j["place"]?.string ?? ""
        count = j["count"]?.int ?? 0
        people = j["people"]?.int ?? 0
        first = j["first"]?.int ?? 0
        last = j["last"]?.int ?? 0
    }

    /// A crash as plain text, to paste to whoever fixes it (the Mac's report_text).
    public func text(_ reports: [CrashReport]) -> String {
        var out = "\(reason)\nat \(place)\n\(platform) \(version) (\(os), \(device))\n\(count) times, \(people) people\n"
        for r in reports {
            let when = Date(timeIntervalSince1970: TimeInterval(r.at) / 1000).ISO8601Format()
            out += "\n\(when) \(r.platform) \(r.version) (\(r.os), \(r.device))\n\(r.stack)"
        }
        return out
    }
}

public enum CrashScrub {
    /// An error's words without what people wrote (wb_net::crash::scrub):
    /// everything between the first and the last quote of a kind, addresses,
    /// and paths in someone's folder.
    public static func scrub(_ text: String) -> String {
        var s = text
        for (open, close) in [("`", "`"), ("\"", "\""), ("'", "'"), ("\u{201C}", "\u{201D}"), ("\u{2018}", "\u{2019}")] as [(Character, Character)] {
            // an apostrophe inside a word ("can't") opens nothing
            let first = s.indices.first { i in
                guard s[i] == open else { return false }
                guard open == "'", i > s.startIndex else { return true }
                let before = s[s.index(before: i)]
                return !(before.isLetter || before.isNumber)
            }
            guard let first else { continue }
            let from = s.index(after: first)
            // one that never closes was cut short: nothing after it stays
            let to = s[from...].lastIndex(of: close) ?? s.endIndex
            s = s[..<from] + "\u{2026}" + s[to...]
        }
        let lines = s.split(separator: "\n", omittingEmptySubsequences: false).map { line -> String in
            var l = String(line)
            // file names may have spaces: the rest of the line goes
            for home in ["/Users/", "/var/mobile/", "/private/var/"] {
                if let r = l.range(of: home) { l = l[..<r.lowerBound] + "~/\u{2026}" }
            }
            return l.split(separator: " ", omittingEmptySubsequences: false)
                .map { $0.contains("@") || $0.contains("://") ? "\u{2026}" : String($0) }
                .joined(separator: " ")
        }
        return String(lines.joined(separator: "\n").trimmed.prefix(400))
    }
}

extension CrashReport {
    static let exceptions: [Int64: String] = [
        1: "EXC_BAD_ACCESS", 2: "EXC_BAD_INSTRUCTION", 3: "EXC_ARITHMETIC", 5: "EXC_SOFTWARE",
        6: "EXC_BREAKPOINT", 10: "EXC_CRASH", 11: "EXC_RESOURCE", 12: "EXC_GUARD",
    ]
    static let signals: [Int64: String] = [
        4: "SIGILL", 5: "SIGTRAP", 6: "SIGABRT", 8: "SIGFPE", 9: "SIGKILL", 10: "SIGBUS", 11: "SIGSEGV",
    ]

    /// A crash as MetricKit tells it (MXCrashDiagnostic.jsonRepresentation()),
    /// which ended at `at`. Its stack has addresses within each program
    /// only; the build's symbols turn them into names (scripts/crash-names).
    public init?(metricKit data: Data, at: Date) {
        guard let j = try? JSON(parsing: data) else { return nil }
        let meta = j["diagnosticMetaData"] ?? [:]
        let stacks = j["callStackTree"]?["callStacks"]?.array ?? []
        let stack = stacks.first { $0["threadAttributed"]?.bool == true } ?? stacks.first
        // each frame holds the one that called it
        var lines: [String] = []
        var place: String?
        var frame = stack?["callStackRootFrames"]?.array?.first
        while let f = frame, lines.count < 64 {
            let binary = f["binaryName"]?.string ?? "?"
            let line = "\(binary) +0x" + String(f["offsetIntoBinaryTextSegment"]?.uint ?? 0, radix: 16)
            if place == nil, binary.hasPrefix("Workboard") { place = line }
            lines.append(line)
            frame = f["subFrames"]?.array?.first
        }
        let exception = meta["exceptionType"]?.int, signal = meta["signal"]?.int
        var reason = exception.map { Self.exceptions[$0] ?? "Exception \($0)" } ?? "Crash"
        if let signal { reason += " (\(Self.signals[signal] ?? "signal \(signal)"))" }
        let said = meta["objectiveCexceptionReason"] ?? meta["exceptionReason"]
        if let name = said?["exceptionName"]?.string {
            reason += ": \(CrashScrub.scrub(name))"
            if let m = said?["composedMessage"]?.string { reason += ": \(CrashScrub.scrub(m))" }
        } else if signal == 9, let why = meta["terminationReason"]?.string {
            // iOS ended it (it hung, or took too much memory)
            reason += ": \(CrashScrub.scrub(why))"
        }
        let device = meta["deviceType"]?.string ?? ""
        self.init(id: Self.id(of: data), platform: device.hasPrefix("iPad") ? "ipad" : "ios",
                  version: meta["appVersion"]?.string ?? "",
                  // "iPhone OS 27.1 (24B91)"
                  os: (meta["osVersion"]?.string ?? "").components(separatedBy: " (")[0].replacingOccurrences(of: "iPhone OS", with: "iOS"),
                  device: device, reason: reason, place: place ?? lines.first ?? "",
                  stack: lines.map { $0 + "\n" }.joined(), at: Int64(at.timeIntervalSince1970 * 1000))
    }

    /// The same for the same report, should iOS give it twice (FNV-1a).
    static func id(of data: Data) -> String {
        var h: UInt64 = 0xcbf2_9ce4_8422_2325
        for b in data { h = (h ^ UInt64(b)) &* 0x100_0000_01b3 }
        let hex = String(h, radix: 16)
        return String(repeating: "0", count: 16 - hex.count) + hex
    }
}

/// The reports that wait for the server, a file each.
public struct CrashStore: Sendable {
    let folder: URL
    static let most = 20

    public init(storage: Storage) { folder = storage.folder.appendingPathComponent("crashes", isDirectory: true) }

    public func keep(_ r: CrashReport) {
        guard let file = file(r.id) else { return }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? r.json.data().write(to: file, options: .atomic)
    }

    /// The reports to send, the oldest first; with too many, the newest.
    public func waiting() -> [CrashReport] {
        let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        let all = files.compactMap { f in (try? Data(contentsOf: f)).flatMap { try? JSON(parsing: $0) }.map(CrashReport.init) }
            .sorted { $0.at < $1.at }
        for r in all.dropLast(Self.most) { sent(r.id) }
        return Array(all.suffix(Self.most))
    }

    /// The server has report `id`.
    public func sent(_ id: String) {
        if let file = file(id) { try? FileManager.default.removeItem(at: file) }
    }

    /// (an id names a file: only one made here could)
    private func file(_ id: String) -> URL? {
        guard !id.isEmpty, id.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber) }) else { return nil }
        return folder.appendingPathComponent("\(id).json")
    }
}

extension SyncClient {
    public var crashStore: CrashStore { CrashStore(storage: storage) }

    /// This phone's crashes go to the server (after every welcome, and when
    /// iOS just told of one); each stays here until the server has it.
    public func sendCrashes() {
        guard state.isConnected, let ws = socket else { return }
        for r in crashStore.waiting() { send(.crash(report: r.json), on: ws) }
    }

    /// Owners and admins: everyone's crashes, please.
    public func askCrashes() {
        guard mayManage, state.isConnected, let ws = socket else { return }
        send(.crashes, on: ws)
    }

    /// The latest reports of crash `id`, with their stacks.
    public func askCrash(_ id: String) {
        if state.isConnected, let ws = socket { send(.crashGet(id: id), on: ws) }
    }

    /// Crash `id` is fixed: off the list until it happens again (while
    /// reconnecting, once back).
    public func removeCrash(_ id: String) {
        if request(.crashRemove(id: id)) { crashes?.removeAll { $0.id == id } }
    }
}
