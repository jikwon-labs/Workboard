// Editing a table in a doc (WorkboardKit DocTable.swift): a grid of cells
// to type in, each row's and column's menu to put one in next to it or take
// it out, and Add row / Add column under it. Done writes the table back as
// the Mac's Markdown table lines, in the place it came from.

import SwiftUI
import WorkboardKit

/// A table opened to edit: where it is in the text and what it said.
struct TableEdit: Identifiable {
    let id = UUID()
    let block: DocTable.Block
    /// It is in the text being edited (else in the saved doc).
    let inEditor: Bool
}

struct DocTableEditor: View {
    @Environment(\.dismiss) private var dismiss
    @State private var table: DocTable
    let save: (DocTable) -> Void
    let remove: () -> Void
    @FocusState private var focus: Cell?
    @State private var confirmRemove = false

    struct Cell: Hashable { let row: Int, col: Int }

    init(table: DocTable, save: @escaping (DocTable) -> Void, remove: @escaping () -> Void) {
        _table = State(initialValue: table)
        self.save = save
        self.remove = remove
    }

    /// A column's width: room for a few words, the grid scrolls sideways.
    @ScaledMetric(relativeTo: .subheadline) private var columnWidth: CGFloat = 132
    /// The row menus' column, at the left.
    private let handle: CGFloat = 34

    var body: some View {
        NavigationStack {
            // (one scroll view each way: a two-way one put a small table in the middle)
            ScrollView(.vertical) {
            ScrollView(.horizontal) {
                Grid(alignment: .topLeading, horizontalSpacing: 0, verticalSpacing: 0) {
                    GridRow {
                        Color.clear.frame(width: handle, height: 1)
                        ForEach(0..<table.columns, id: \.self) { c in
                            columnMenu(c)
                        }
                    }
                    ForEach(0..<table.rows.count, id: \.self) { r in
                        GridRow {
                            rowMenu(r)
                            ForEach(0..<table.columns, id: \.self) { c in
                                cell(r, c)
                            }
                        }
                    }
                }
                // as tall as its cells' text (in the sideways scroller it was cut)
                .fixedSize(horizontal: false, vertical: true)
                .padding(16)
            }
            }
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle("Edit table")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") {
                        save(table)
                        dismiss()
                    }
                    .accessibilityIdentifier("tableDone")
                }
                ToolbarItemGroup(placement: .bottomBar) {
                    Button {
                        table.addRow(at: table.rows.count)
                        focus = Cell(row: table.rows.count - 1, col: 0)
                    } label: { addLabel("Add row") }
                        .accessibilityIdentifier("tableAddRow")
                    Button {
                        table.addColumn(at: table.columns)
                    } label: { addLabel("Add column") }
                        .accessibilityIdentifier("tableAddColumn")
                    Spacer()
                    Button(role: .destructive) { confirmRemove = true } label: { Image(systemName: "trash") }
                        .accessibilityLabel("Delete table")
                        .accessibilityIdentifier("tableDelete")
                }
            }
            .confirmationDialog("Delete this table?", isPresented: $confirmRemove, titleVisibility: .visible) {
                Button("Delete table", role: .destructive) {
                    remove()
                    dismiss()
                }
                .accessibilityIdentifier("confirmDeleteTable")
            }
        }
    }

    /// "+" and the words: a bar button that says which it adds (a toolbar
    /// shows a Label's icon alone, and the two looked the same).
    func addLabel(_ title: LocalizedStringKey) -> some View {
        HStack(spacing: 4) {
            Image(systemName: "plus")
            Text(title)
        }
    }

    func cell(_ r: Int, _ c: Int) -> some View {
        let head = table.header && r == 0
        let text = Binding(
            get: { r < table.rows.count && c < table.rows[r].count ? table.rows[r][c] : "" },
            set: { table.set(r, c, $0) }
        )
        return TextField("", text: text, axis: .vertical)
            .font(head ? .subheadline.bold() : .subheadline)
            .focused($focus, equals: Cell(row: r, col: c))
            .padding(.horizontal, 8)
            .padding(.vertical, 8)
            .frame(width: columnWidth, alignment: .topLeading)
            .frame(maxHeight: .infinity, alignment: .topLeading)
            .background(head ? Color(.secondarySystemFill) : Color(.systemBackground))
            .overlay(Rectangle().strokeBorder(Color(.separator), lineWidth: 0.5))
            .accessibilityLabel(Text("Row \(r + 1), column \(c + 1)"))
            .accessibilityIdentifier("tableCell-\(r)-\(c)")
    }

    func rowMenu(_ r: Int) -> some View {
        Menu {
            Button { table.addRow(at: r) } label: { Label("Insert row above", systemImage: "arrow.up") }
            Button { table.addRow(at: r + 1) } label: { Label("Insert row below", systemImage: "arrow.down") }
            if table.rows.count > 1 {
                Button(role: .destructive) {
                    focus = nil
                    table.removeRow(r)
                } label: { Label("Delete row", systemImage: "trash") }
            }
        } label: {
            Image(systemName: "ellipsis")
                .font(.footnote)
                .foregroundStyle(.secondary)
                .frame(width: handle, height: 36)
                .contentShape(Rectangle())
        }
        .accessibilityLabel(Text("Row \(r + 1)"))
        .accessibilityIdentifier("tableRowMenu-\(r)")
    }

    func columnMenu(_ c: Int) -> some View {
        Menu {
            Button { table.addColumn(at: c) } label: { Label("Insert column left", systemImage: "arrow.left") }
            Button { table.addColumn(at: c + 1) } label: { Label("Insert column right", systemImage: "arrow.right") }
            if table.columns > 1 {
                Button(role: .destructive) {
                    focus = nil
                    table.removeColumn(c)
                } label: { Label("Delete column", systemImage: "trash") }
            }
        } label: {
            Image(systemName: "ellipsis")
                .font(.footnote)
                .foregroundStyle(.secondary)
                .frame(width: columnWidth, height: 28)
                .contentShape(Rectangle())
        }
        .accessibilityLabel(Text("Column \(c + 1)"))
        .accessibilityIdentifier("tableColumnMenu-\(c)")
    }
}
