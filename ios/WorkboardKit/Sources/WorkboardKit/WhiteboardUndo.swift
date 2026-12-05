// Undo and Redo on a whiteboard, for this device's own changes (WbUndo,
// wb_undo, wb_redo in src/app/more/whiteboard.rs). A step is kept by the
// ids of the strokes, notes, shapes and lines it changed, and only the
// fields it changed: Undo puts those back and leaves alone what a teammate
// changed meanwhile, and a thing a teammate took away stays away.

import Foundation

/// One thing Undo (or Redo) does to a board.
public enum BoardChange: Equatable, Sendable {
    /// Puts `item` back in `list` at `index` (it was taken out).
    case add(list: String, index: Int, item: JSON)
    /// Takes the item with this id out of `list` (it was added).
    case remove(list: String, id: UInt64)
    /// Sets these fields of the item (nil: the field goes).
    case fields(list: String, id: UInt64, values: [String: JSON?])
}

public struct BoardUndo: Sendable {
    /// The board lists a step can touch.
    public static let lists = ["strokes", "notes", "shapes", "lines"]
    /// WB_UNDO_MAX: the steps kept for each board.
    public static let max = 200

    /// What Undo takes back, newest last: (board, the changes that do it).
    public private(set) var undo: [(board: UInt64, step: [BoardChange])] = []
    /// What Redo puts back: the steps Undo took back, newest last.
    public private(set) var redo: [(board: UInt64, step: [BoardChange])] = []

    public init() {}

    public func canUndo(_ board: UInt64) -> Bool { undo.contains { $0.board == board } }
    public func canRedo(_ board: UInt64) -> Bool { redo.contains { $0.board == board } }

    /// The changes that turn board `after` back into `before`, by id; empty
    /// when nothing changed. Things without an id are left out.
    public static func diff(before: JSON?, after: JSON?) -> [BoardChange] {
        var removes: [BoardChange] = []
        var adds: [BoardChange] = []
        var fields: [BoardChange] = []
        for list in lists {
            let old = before?[list]?.array ?? []
            let new = after?[list]?.array ?? []
            let oldIds = Dictionary(old.enumerated().compactMap { i, j in j["id"]?.uint.flatMap { $0 == 0 ? nil : ($0, i) } }, uniquingKeysWith: { a, _ in a })
            let newIds = Dictionary(new.enumerated().compactMap { i, j in j["id"]?.uint.flatMap { $0 == 0 ? nil : ($0, i) } }, uniquingKeysWith: { a, _ in a })
            for (id, _) in newIds.sorted(by: { $0.value < $1.value }) where oldIds[id] == nil {
                removes.append(.remove(list: list, id: id))
            }
            // put back lowest place first, so each lands where it was
            for (id, i) in oldIds.sorted(by: { $0.value < $1.value }) {
                guard let k = newIds[id] else {
                    adds.append(.add(list: list, index: i, item: old[i]))
                    continue
                }
                let (a, b) = (old[i].object ?? [:], new[k].object ?? [:])
                var values: [String: JSON?] = [:]
                for key in Set(a.keys).union(b.keys) where a[key] != b[key] { values[key] = .some(a[key]) }
                if !values.isEmpty { fields.append(.fields(list: list, id: id, values: values)) }
            }
        }
        return removes + adds + fields
    }

    /// Keeps a step I took on `board` (the changes `diff` gave). With
    /// `merge` it joins the last step there (one eraser swipe is one step).
    /// Redo can no longer put back what Undo took there, as in any editor.
    public mutating func record(_ board: UInt64, _ step: [BoardChange], merge: Bool = false) {
        guard !step.isEmpty else { return }
        redo.removeAll { $0.board == board }
        if merge, let k = undo.lastIndex(where: { $0.board == board }), k == undo.count - 1 {
            // the newer changes are undone first
            undo[k].step = step + undo[k].step
            return
        }
        undo.append((board, step))
        if undo.filter({ $0.board == board }).count > Self.max, let i = undo.firstIndex(where: { $0.board == board }) {
            undo.remove(at: i)
        }
    }

    /// Takes my last step on `board` off the Undo list, to apply.
    public mutating func takeUndo(_ board: UInt64) -> [BoardChange]? {
        guard let k = undo.lastIndex(where: { $0.board == board }) else { return nil }
        return undo.remove(at: k).step
    }

    public mutating func takeRedo(_ board: UInt64) -> [BoardChange]? {
        guard let k = redo.lastIndex(where: { $0.board == board }) else { return nil }
        return redo.remove(at: k).step
    }

    /// What applying an Undo step gave back: Redo can put it back.
    public mutating func undone(_ board: UInt64, _ back: [BoardChange]) {
        if !back.isEmpty { redo.append((board, back)) }
    }

    /// What applying a Redo step gave back: Undo can take it again.
    public mutating func redone(_ board: UInt64, _ back: [BoardChange]) {
        if !back.isEmpty { undo.append((board, back)) }
    }

    /// The board was cleared or deleted: its steps go.
    public mutating func forget(_ board: UInt64) {
        undo.removeAll { $0.board == board }
        redo.removeAll { $0.board == board }
    }
}

extension Edits {
    /// Applies an Undo or Redo step to a board and gives the step that
    /// turns it the other way again (empty when nothing changed: what it
    /// would change was already changed or taken away by someone else).
    @discardableResult
    public static func applyBoardStep(_ data: inout JSON, board: UInt64, _ step: [BoardChange]) -> [BoardChange] {
        var back: [BoardChange] = []
        _ = data.tryUpdateItem(at: "extra.whiteboards", id: board) { b in
            for c in step {
                if let r = apply(c, to: &b) { back.append(r) }
            }
            return !back.isEmpty
        }
        // the opposite changes in the opposite order
        return back.reversed()
    }

    private static func apply(_ c: BoardChange, to b: inout JSON) -> BoardChange? {
        // a board leaves out empty shape and line lists, as the Mac app does
        func store(_ list: String, _ arr: [JSON]) {
            b[list] = arr.isEmpty && (list == "shapes" || list == "lines") ? nil : .array(arr)
        }
        switch c {
        case let .add(list, index, item):
            var arr = b[list]?.array ?? []
            guard let id = item["id"]?.uint, !arr.contains(where: { $0["id"]?.uint == id }) else { return nil }
            arr.insert(item, at: min(index, arr.count))
            store(list, arr)
            return .remove(list: list, id: id)
        case let .remove(list, id):
            var arr = b[list]?.array ?? []
            guard let i = arr.firstIndex(where: { $0["id"]?.uint == id }) else { return nil }
            let item = arr.remove(at: i)
            store(list, arr)
            return .add(list: list, index: i, item: item)
        case let .fields(list, id, values):
            var arr = b[list]?.array ?? []
            guard let i = arr.firstIndex(where: { $0["id"]?.uint == id }), var o = arr[i].object else { return nil }
            var was: [String: JSON?] = [:]
            for (k, v) in values where o[k] != v {
                was[k] = .some(o[k])
                o[k] = v
            }
            guard !was.isEmpty else { return nil }
            arr[i] = .object(o)
            store(list, arr)
            return .fields(list: list, id: id, values: was)
        }
    }
}
