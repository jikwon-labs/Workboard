// Settings > Tag manager, as the Mac's (tag_manager_body in
// src/app/menus/fields.rs): every tag on the workspace's tasks with how many
// tasks have it, renamed (onto another tag's name: merged) or deleted on all
// of them at once; and the colour each tag is drawn in (tag_color in
// src/widgets/paint.rs).

import Foundation

extension Edits {
    /// tag_color: the tag's colour from the status palette (not its first,
    /// grey, colour), the same for a tag on every device.
    public static func tagColor(_ tag: String) -> [Int] {
        var h: UInt32 = 0
        for b in tag.utf8 { h = h &* 31 &+ UInt32(b) }
        return statusPalette[1 + Int(h % UInt32(statusPalette.count - 1))]
    }

    /// chip_text_on_dark: a chip's colour halfway to white, to read on its
    /// own tint in a dark theme.
    public static func chipTextOnDark(_ rgb: [Int]) -> [Int] {
        rgb.map { $0 + (255 - $0) / 2 }
    }

    /// Rename: `from` becomes `to` (trimmed, in lower case) on every task,
    /// and a tag a task then has twice is kept once, where it came first, so
    /// renaming onto another tag's name merges the two. False when `to` is
    /// empty or nothing changed.
    @discardableResult
    public static func renameTag(_ data: inout JSON, from: String, to: String) -> Bool {
        let nt = to.trimmed.lowercased()
        guard !nt.isEmpty, var tasks = data["tasks"]?.array else { return false }
        var changed = false
        for i in tasks.indices {
            let tags = (tasks[i]["tags"]?.array ?? []).compactMap(\.string)
            var out: [String] = []
            for t in tags.map({ $0 == from ? nt : $0 }) where !out.contains(t) { out.append(t) }
            guard out != tags else { continue }
            tasks[i]["tags"] = .array(out.map { .string($0) })
            changed = true
        }
        if changed { data["tasks"] = .array(tasks) }
        return changed
    }

    /// Delete: the tag goes from every task.
    @discardableResult
    public static func deleteTag(_ data: inout JSON, _ tag: String) -> Bool {
        guard var tasks = data["tasks"]?.array else { return false }
        var changed = false
        for i in tasks.indices {
            let tags = (tasks[i]["tags"]?.array ?? []).compactMap(\.string)
            guard tags.contains(tag) else { continue }
            tasks[i]["tags"] = .array(tags.filter { $0 != tag }.map { .string($0) })
            changed = true
        }
        if changed { data["tasks"] = .array(tasks) }
        return changed
    }
}

extension WorkspaceView {
    /// Every tag on a task (archived ones too) with how many tasks have it,
    /// by name, as the Tag manager lists them.
    public var tagCounts: [(tag: String, count: Int)] {
        var counts: [String: Int] = [:]
        for t in allTasks {
            for tag in t.tags { counts[tag, default: 0] += 1 }
        }
        return counts.map { (tag: $0.key, count: $0.value) }.sorted { $0.tag < $1.tag }
    }
}
