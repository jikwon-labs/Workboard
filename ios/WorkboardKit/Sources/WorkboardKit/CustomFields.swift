// Settings > Custom fields, as the Mac's (custom_fields_body in
// src/app/menus/fields.rs): columns every task gets, made and deleted by the
// workspace's owner and admins (the team server keeps extra.fields to them).

import Foundation

/// A custom field's type, with the words the Mac shows for it.
public enum CustomFieldKind: String, CaseIterable, Identifiable, Sendable {
    case text, number, dropdown, checkbox, date

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .text: return "Text"
        case .number: return "Number"
        case .dropdown: return "Dropdown"
        case .checkbox: return "Checkbox"
        case .date: return "Date"
        }
    }

    /// What it holds (the Mac shows it under the type).
    public var detail: String {
        switch self {
        case .text: return "Any words"
        case .number: return "Amounts, counts, points"
        case .dropdown: return "Pick one of your options"
        case .checkbox: return "Done or not"
        case .date: return "A day on the calendar"
        }
    }

    /// The label for a field's kind as written (an unknown one shows with
    /// its first letter made capital, as the Mac shows it).
    public static func label(of kind: String) -> String {
        CustomFieldKind(rawValue: kind)?.label ?? kind.prefix(1).uppercased() + kind.dropFirst()
    }
}

extension Edits {
    /// Add field: a field named `name` (trimmed) of `kind`; a dropdown's
    /// options come from `options`, comma separated, each trimmed and the
    /// empty ones dropped (other kinds have none). False with no name.
    @discardableResult
    public static func addCustomField(_ data: inout JSON, name: String, kind: CustomFieldKind, options: String, id: UInt64) -> Bool {
        let n = name.trimmed
        guard !n.isEmpty else { return false }
        let opts: [JSON] = kind == .dropdown
            ? options.split(separator: ",", omittingEmptySubsequences: false).map { $0.trimmed }.filter { !$0.isEmpty }.map { .string($0) }
            : []
        data.append(at: "extra.fields", ["id": .id(id), "name": .string(n), "kind": .string(kind.rawValue), "options": .array(opts)])
        return true
    }

    /// Delete: the field goes, and its value from every task.
    @discardableResult
    public static func deleteCustomField(_ data: inout JSON, field: UInt64) -> Bool {
        var fields = data.at("extra.fields")?.array ?? []
        let before = fields.count
        fields.removeAll { $0["id"]?.uint == field }
        guard fields.count != before else { return false }
        data.set("extra.fields", .array(fields))
        let key = String(field)
        guard var tasks = data["tasks"]?.array else { return true }
        var changed = false
        for i in tasks.indices {
            guard var custom = tasks[i]["custom"]?.object, custom[key] != nil else { continue }
            custom[key] = nil
            tasks[i]["custom"] = .object(custom)
            changed = true
        }
        if changed { data["tasks"] = .array(tasks) }
        return true
    }
}

extension WorkspaceView {
    /// How many tasks (archived ones too) have a value in `field`.
    public func tasksWithValue(in field: UInt64) -> Int {
        tasks.filter { $0.custom[field] != nil }.count
    }
}
