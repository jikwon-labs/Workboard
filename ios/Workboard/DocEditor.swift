// The doc body editor: a text view that shows the formatting while typing
// (big headings, bold, italics, struck-through done items, code, links,
// tables in a code font, faint Markdown marks) with a formatting bar above
// the keyboard. "/" at the start of a line opens the Mac's "/" menu under
// the cursor. The text stays Markdown, like the Mac
// (WorkboardKit/DocFormat.swift, DocTable.swift).
//
// The stretches the doc's comments are on show highlighted and underlined;
// a tap on one opens its comment, and Comment in the menu of a selection
// starts a new one. Read-only, it is where a doc's text is selected to
// comment on while reading (DocCommentViews.swift).

import SwiftUI
import UIKit
import WorkboardKit

struct DocEditor: UIViewRepresentable {
    @Binding var text: String
    /// Set to true to put the cursor in the editor; it turns back off.
    @Binding var focus: Bool
    /// The page's title: the AI writes a first draft of an empty page from it.
    var title = ""
    /// The AI's writing tools at the start of the bar (nil: none, the
    /// workspace has no AI): what to do, on which characters (Unicode
    /// scalars; nil: the whole text) and the text they hold.
    var onAI: ((String, Range<Int>?, String) -> Void)?
    /// A table to edit (one the cursor is in, or one just put in by the
    /// bar's table button or "/" Table), by its lines in `text`.
    var onTable: ((DocTable.Block) -> Void)?
    /// "/" Sub page: a page added under this one.
    var onSubPage: (() -> Void)?
    /// The bar's Link task: asked for a task, then given what puts its
    /// "[task:ID]" mark where the cursor was (nil: no button).
    var onLinkTask: ((@escaping (UInt64) -> Void) -> Void)?
    /// Only to read and select (no keyboard, no formatting bar).
    var readOnly = false
    /// The doc's comments: the stretches they are on are highlighted.
    var comments: [DocCommentView] = []
    /// Comment, in the menu of a selection (nil: not offered): the text
    /// selected and where it starts, in Unicode scalars.
    var onComment: ((String, Int) -> Void)?
    /// A highlighted stretch tapped: its comment.
    var onOpenComment: ((UInt64) -> Void)?
    /// A comment's stretch to scroll into view (a new value scrolls again).
    var reveal: DocCommentReveal?

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UITextView {
        let tv = UITextView()
        tv.delegate = context.coordinator
        tv.backgroundColor = .clear
        tv.font = Coordinator.baseFont
        tv.adjustsFontForContentSizeCategory = true
        tv.textContainerInset = UIEdgeInsets(top: 8, left: 15, bottom: 24, right: 15)
        tv.keyboardDismissMode = .interactive
        tv.accessibilityIdentifier = readOnly ? "docReader" : "docEditor"
        if readOnly {
            tv.isEditable = false
            tv.isSelectable = true
        }
        // a tap on a comment's stretch opens it (the text view's own taps go on)
        let tap = UITapGestureRecognizer(target: context.coordinator, action: #selector(Coordinator.tapped(_:)))
        tap.cancelsTouchesInView = false
        tap.delegate = context.coordinator
        tv.addGestureRecognizer(tap)
        // Markdown's "---" (a divider, a table's line under its header)
        // stays three hyphens: iOS 27 made a table put in by "/" Table into
        // "| — | — |", and the table then no longer opened to save
        tv.smartDashesType = .no
        if !readOnly { tv.inputAccessoryView = context.coordinator.makeBar() }
        // the Mac's hint on an empty page
        let hint = UILabel()
        hint.text = String(localized: "Start writing, or type '/' for commands")
        hint.font = Coordinator.baseFont
        hint.adjustsFontForContentSizeCategory = true
        hint.textColor = .placeholderText
        hint.numberOfLines = 0
        hint.isUserInteractionEnabled = false
        hint.translatesAutoresizingMaskIntoConstraints = false
        tv.addSubview(hint)
        let pad = tv.textContainer.lineFragmentPadding
        NSLayoutConstraint.activate([
            hint.leadingAnchor.constraint(equalTo: tv.frameLayoutGuide.leadingAnchor, constant: tv.textContainerInset.left + pad),
            hint.trailingAnchor.constraint(equalTo: tv.frameLayoutGuide.trailingAnchor, constant: -(tv.textContainerInset.right + pad)),
            hint.topAnchor.constraint(equalTo: tv.contentLayoutGuide.topAnchor, constant: tv.textContainerInset.top),
        ])
        context.coordinator.hint = hint
        // and under it, as under the Mac's empty page: a table or a sub page to add
        let offer = context.coordinator.makeOffer()
        tv.addSubview(offer)
        NSLayoutConstraint.activate([
            offer.leadingAnchor.constraint(equalTo: hint.leadingAnchor),
            offer.topAnchor.constraint(equalTo: hint.bottomAnchor, constant: 18),
            offer.trailingAnchor.constraint(lessThanOrEqualTo: hint.trailingAnchor),
        ])
        tv.text = text
        context.coordinator.painted = comments
        context.coordinator.restyle(tv)
        return tv
    }

    func updateUIView(_ tv: UITextView, context: Context) {
        context.coordinator.parent = self
        context.coordinator.aiButton?.isHidden = onAI == nil
        context.coordinator.taskButton?.isHidden = onLinkTask == nil
        context.coordinator.subPageButton?.isHidden = onSubPage == nil
        if tv.text != text && tv.markedTextRange == nil {
            tv.text = text
            context.coordinator.painted = comments
            context.coordinator.restyle(tv)
        } else if context.coordinator.painted != comments && tv.markedTextRange == nil {
            context.coordinator.painted = comments
            context.coordinator.paintMarks(tv)
        }
        if let reveal, reveal != context.coordinator.revealed {
            context.coordinator.revealed = reveal
            DispatchQueue.main.async { context.coordinator.show(reveal.id, in: tv) }
        }
        if focus {
            DispatchQueue.main.async {
                tv.becomeFirstResponder()
                focus = false
                // a page opened with a "/" being typed shows its menu
                context.coordinator.updateSlash(tv)
            }
        }
    }

    final class Coordinator: NSObject, UITextViewDelegate, UIGestureRecognizerDelegate {
        var parent: DocEditor
        /// The comments last drawn, and the last stretch scrolled to.
        var painted: [DocCommentView] = []
        var revealed: DocCommentReveal?
        weak var textView: UITextView?
        weak var aiButton: UIButton?
        weak var taskButton: UIButton?
        weak var hint: UILabel?
        weak var offer: UIView?
        weak var subPageButton: UIButton?
        /// a bar action is replacing the text: not a typed Return
        var applying = false
        /// the text changed while Korean was being composed and isn't restyled yet
        var stale = false
        /// Where the text changed since the last restyle (in today's text),
        /// and how long it should be now: only those lines are restyled.
        /// Nil, or a change to a "```" line (it changes every line after
        /// it), restyles all of it.
        var dirty: NSRange?
        var dirtyLength = 0
        var fenceChanged = false

        init(_ parent: DocEditor) { self.parent = parent }

        static var baseFont: UIFont { UIFont.preferredFont(forTextStyle: .body) }

        /// The bar's buttons: (action, symbol or short text, spoken name).
        static let buttons: [(DocFormat.Action, String, String)] = [
            (.heading1, "H1", String(localized: "Heading 1")),
            (.heading2, "H2", String(localized: "Heading 2")),
            (.heading3, "H3", String(localized: "Heading 3")),
            (.bold, "bold", String(localized: "Bold")),
            (.italic, "italic", String(localized: "Italic")),
            (.strike, "strikethrough", String(localized: "Strikethrough")),
            (.checklist, "checklist", String(localized: "Checklist")),
            (.bullet, "list.bullet", String(localized: "Bulleted list")),
            (.numbered, "list.number", String(localized: "Numbered list")),
            (.quote, "text.quote", String(localized: "Quote")),
            (.link, "link", String(localized: "Link")),
            (.code, "chevron.left.forwardslash.chevron.right", String(localized: "Inline code")),
            (.codeBlock, "curlybraces", String(localized: "Code block")),
            (.divider, "minus", String(localized: "Divider")),
        ]

        func makeBar() -> UIView {
            let bar = UIInputView(frame: CGRect(x: 0, y: 0, width: 320, height: 46), inputViewStyle: .keyboard)
            bar.allowsSelfSizing = true
            let scroll = UIScrollView()
            scroll.showsHorizontalScrollIndicator = false
            scroll.translatesAutoresizingMaskIntoConstraints = false
            let stack = UIStackView()
            stack.axis = .horizontal
            stack.spacing = 2
            stack.translatesAutoresizingMaskIntoConstraints = false
            // the AI's writing tools, on the selected text or the whole page
            var sparkle = UIButton.Configuration.plain()
            sparkle.image = UIImage(systemName: "sparkles")
            sparkle.baseForegroundColor = UIColor(AIColors.violet)
            let ai = UIButton(configuration: sparkle)
            ai.showsMenuAsPrimaryAction = true
            ai.menu = UIMenu(children: [UIDeferredMenuElement.uncached { [weak self] done in done(self?.aiMenu() ?? []) }])
            ai.accessibilityLabel = String(localized: "Write with AI")
            ai.accessibilityIdentifier = "fmt-ai"
            ai.widthAnchor.constraint(greaterThanOrEqualToConstant: 42).isActive = true
            ai.isHidden = parent.onAI == nil
            stack.addArrangedSubview(ai)
            aiButton = ai
            for (action, icon, name) in Self.buttons {
                var cfg = UIButton.Configuration.plain()
                if icon.count <= 2 {
                    cfg.attributedTitle = AttributedString(icon, attributes: AttributeContainer([.font: UIFont.systemFont(ofSize: 16, weight: .semibold)]))
                } else {
                    cfg.image = UIImage(systemName: icon)
                }
                cfg.baseForegroundColor = .label
                let b = UIButton(configuration: cfg, primaryAction: UIAction { [weak self] _ in self?.apply(action) })
                b.accessibilityLabel = name
                b.accessibilityIdentifier = "fmt-\(action.rawValue)"
                b.widthAnchor.constraint(greaterThanOrEqualToConstant: 42).isActive = true
                stack.addArrangedSubview(b)
            }
            // a table: the one the cursor is in opens to edit, else a new one goes in
            var tcfg = UIButton.Configuration.plain()
            tcfg.image = UIImage(systemName: "tablecells")
            tcfg.baseForegroundColor = .label
            let tb = UIButton(configuration: tcfg, primaryAction: UIAction { [weak self] _ in self?.table() })
            tb.accessibilityLabel = String(localized: "Table")
            tb.accessibilityIdentifier = "fmt-table"
            tb.widthAnchor.constraint(greaterThanOrEqualToConstant: 42).isActive = true
            stack.addArrangedSubview(tb)
            // Link task: a task's mark at the cursor, as the Mac's bar has it
            var kcfg = UIButton.Configuration.plain()
            kcfg.image = UIImage(systemName: "checkmark.square")
            kcfg.baseForegroundColor = .label
            let kb = UIButton(configuration: kcfg, primaryAction: UIAction { [weak self] _ in self?.linkTask() })
            kb.accessibilityLabel = String(localized: "Link task")
            kb.accessibilityIdentifier = "fmt-linkTask"
            kb.widthAnchor.constraint(greaterThanOrEqualToConstant: 42).isActive = true
            kb.isHidden = parent.onLinkTask == nil
            stack.addArrangedSubview(kb)
            taskButton = kb
            scroll.addSubview(stack)
            bar.addSubview(scroll)
            var done = UIButton.Configuration.plain()
            done.image = UIImage(systemName: "keyboard.chevron.compact.down")
            done.baseForegroundColor = .secondaryLabel
            let hide = UIButton(configuration: done, primaryAction: UIAction { [weak self] _ in self?.textView?.resignFirstResponder() })
            hide.accessibilityLabel = String(localized: "Hide keyboard")
            hide.accessibilityIdentifier = "fmt-hideKeyboard"
            hide.translatesAutoresizingMaskIntoConstraints = false
            bar.addSubview(hide)
            NSLayoutConstraint.activate([
                scroll.leadingAnchor.constraint(equalTo: bar.leadingAnchor, constant: 4),
                scroll.trailingAnchor.constraint(equalTo: hide.leadingAnchor),
                scroll.topAnchor.constraint(equalTo: bar.topAnchor),
                scroll.bottomAnchor.constraint(equalTo: bar.bottomAnchor),
                stack.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor),
                stack.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor),
                stack.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor),
                stack.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor),
                stack.heightAnchor.constraint(equalTo: scroll.frameLayoutGuide.heightAnchor),
                hide.trailingAnchor.constraint(equalTo: bar.trailingAnchor, constant: -4),
                hide.centerYAnchor.constraint(equalTo: bar.centerYAnchor),
                hide.widthAnchor.constraint(equalToConstant: 44),
            ])
            return bar
        }

        /// The AI menu: the writing actions for the selected text (the whole
        /// page when nothing is selected), as on the Mac's doc_ai_menu.
        func aiMenu() -> [UIMenuElement] {
            guard let tv = textView, let onAI = parent.onAI else { return [] }
            if tv.markedTextRange != nil { tv.unmarkText() }
            let text: String = tv.text
            var range: Range<Int>?
            var was = text
            if tv.selectedRange.length > 0, let r = Range(tv.selectedRange, in: text), text[r].contains(where: { !$0.isWhitespace }) {
                let start = text[..<r.lowerBound].unicodeScalars.count
                was = String(text[r])
                range = start..<(start + was.unicodeScalars.count)
            }
            let actions = AI.docActions(text: was, title: parent.title)
            let items: [UIMenuElement] = actions.isEmpty
                ? [UIAction(title: String(localized: "Write something or give the page a title first."), attributes: .disabled) { _ in }]
                : actions.map { how in
                    UIAction(title: NSLocalizedString(AI.actionLabel(how), comment: ""), image: UIImage(systemName: "sparkles")) { _ in onAI(how, range, was) }
                }
            return [UIMenu(title: range != nil ? String(localized: "On the selected text") : String(localized: "On the whole page"), options: .displayInline, children: items)]
        }

        // MARK: the "/" menu

        /// The "/" menu under the cursor, while it shows.
        var slashMenu: SlashMenu?
        /// What it offers now (empty: it is hidden) and where its "/" is.
        var slashChoices: [DocFormat.SlashCommand] = []
        var slashAt = 0

        /// Shows, filters, moves or hides the "/" menu for where the cursor
        /// is: a "/" typed at the start of a line opens it, the word typed
        /// after it filters it (in English or the phone's language), and it
        /// says so when nothing matches; it goes when the cursor leaves.
        func updateSlash(_ tv: UITextView) {
            let sel = tv.selectedRange
            guard !parent.readOnly, tv.isFirstResponder, sel.length == 0, let s = DocFormat.slash(in: tv.text, cursor: sel.location) else { return hideSlash() }
            let choices = DocFormat.slashChoices(s.query) { NSLocalizedString($0.label, comment: "") }
            // (nothing matching says so, as on the Mac)
            slashAt = s.at
            let menu = slashMenu ?? SlashMenu { [weak self] in self?.pick($0) }
            if slashMenu == nil {
                tv.addSubview(menu)
                slashMenu = menu
            }
            if choices != slashChoices || menu.isEmptyShown != choices.isEmpty { menu.show(choices) }
            slashChoices = choices
            place(menu, in: tv)
        }

        func hideSlash() {
            slashMenu?.removeFromSuperview()
            slashMenu = nil
            slashChoices = []
        }

        /// Under the cursor, or over it when the keyboard would cover it.
        func place(_ menu: SlashMenu, in tv: UITextView) {
            guard let end = tv.selectedTextRange?.end else { return }
            let caret = tv.caretRect(for: end)
            let size = menu.fittingSize
            let x = min(max(caret.minX - 12, 8), max(8, tv.bounds.width - size.width - 8))
            let visibleBottom = tv.contentOffset.y + tv.bounds.height - tv.adjustedContentInset.bottom
            var y = caret.maxY + 4
            if y + size.height > visibleBottom, caret.minY - size.height - 4 > tv.contentOffset.y {
                y = caret.minY - size.height - 4
            }
            menu.frame = CGRect(x: x, y: y, width: size.width, height: size.height)
        }

        /// A command picked from the "/" menu: the "/" and the word after it
        /// go and the block goes in; a table opens to edit, a sub page is
        /// added under this one.
        func pick(_ command: DocFormat.SlashCommand) {
            guard let tv = textView else { return }
            if tv.markedTextRange != nil { tv.unmarkText() }
            let cursor = tv.selectedRange.location
            let at = slashAt
            hideSlash()
            let (new, sel, lines) = DocFormat.applySlash(command, to: tv.text, at: at, cursor: cursor)
            replaceAll(tv, with: new, selection: sel)
            if let lines, let b = DocTable.blocks(in: new).first(where: { $0.lines == lines }) {
                parent.onTable?(b)
            } else if command == .subPage {
                parent.onSubPage?()
            }
        }

        /// The bar's table button: edits the table the cursor is in, or puts
        /// a new one (the Mac's three empty columns) on lines of their own
        /// at the cursor and edits that.
        func table() {
            guard let tv = textView else { return }
            if tv.markedTextRange != nil { tv.unmarkText() }
            let text: String = tv.text
            if let b = DocTable.block(in: text, atUTF16: tv.selectedRange.location) {
                parent.onTable?(b)
                return
            }
            let (new, lines) = DocTable.inserting(in: text, atUTF16: tv.selectedRange.location)
            replaceAll(tv, with: new, selection: NSRange(location: tv.selectedRange.location, length: 0))
            if let b = DocTable.blocks(in: new).first(where: { $0.lines == lines }) { parent.onTable?(b) }
        }

        /// Under an empty page, as on the Mac (doc_start_offer): "Add new"
        /// over a Table and a Subpage button.
        func makeOffer() -> UIView {
            let head = UILabel()
            head.text = String(localized: "Add new")
            head.font = .preferredFont(forTextStyle: .footnote)
            head.adjustsFontForContentSizeCategory = true
            head.textColor = .tertiaryLabel
            func button(_ title: String, _ icon: String, _ id: String, _ act: @escaping () -> Void) -> UIButton {
                var cfg = UIButton.Configuration.gray()
                cfg.image = UIImage(systemName: icon, withConfiguration: UIImage.SymbolConfiguration(textStyle: .subheadline))
                cfg.imagePadding = 6
                cfg.title = title
                cfg.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
                    var a = a
                    a.font = UIFont.preferredFont(forTextStyle: .subheadline)
                    return a
                }
                cfg.baseForegroundColor = .label
                cfg.cornerStyle = .medium
                cfg.contentInsets = NSDirectionalEdgeInsets(top: 7, leading: 12, bottom: 7, trailing: 12)
                let b = UIButton(configuration: cfg, primaryAction: UIAction { _ in act() })
                b.accessibilityIdentifier = id
                b.setContentHuggingPriority(.defaultHigh, for: .horizontal)
                b.setContentCompressionResistancePriority(.required, for: .horizontal)
                return b
            }
            let table = button(String(localized: "Table"), "tablecells", "docAddNew-table") { [weak self] in self?.table() }
            let sub = button(String(localized: "Subpage"), "doc.text", "docAddNew-subpage") { [weak self] in self?.parent.onSubPage?() }
            sub.isHidden = parent.onSubPage == nil
            subPageButton = sub
            let row = UIStackView(arrangedSubviews: [table, sub])
            row.spacing = 8
            row.alignment = .center
            let col = UIStackView(arrangedSubviews: [head, row])
            col.axis = .vertical
            col.alignment = .leading
            col.spacing = 8
            col.translatesAutoresizingMaskIntoConstraints = false
            offer = col
            return col
        }

        /// Link task: asks for a task; its mark goes where the cursor is now.
        func linkTask() {
            guard let tv = textView, let ask = parent.onLinkTask else { return }
            if tv.markedTextRange != nil { tv.unmarkText() }
            let at = tv.selectedRange.location
            ask { [weak self, weak tv] task in
                guard let self, let tv else { return }
                let (new, cursor) = DocFormat.insertTaskMark(tv.text, at: at, task: task)
                self.replaceAll(tv, with: new, selection: NSRange(location: cursor, length: 0))
            }
        }

        /// A bar button: rewrites the text as Markdown and moves the cursor.
        func apply(_ action: DocFormat.Action) {
            guard let tv = textView else { return }
            if tv.markedTextRange != nil { tv.unmarkText() }
            let (new, sel) = DocFormat.apply(action, to: tv.text, selection: tv.selectedRange)
            replaceAll(tv, with: new, selection: sel)
        }

        /// Swaps the whole text through the text input system, so Undo
        /// (shake or three-finger swipe) can take the change back.
        func replaceAll(_ tv: UITextView, with new: String, selection: NSRange) {
            applying = true
            if let all = tv.textRange(from: tv.beginningOfDocument, to: tv.endOfDocument) {
                tv.replace(all, withText: new)
            }
            // the text input system may still change what it was given
            // (smart punctuation): the Markdown goes in as it is
            if tv.text != new { tv.text = new }
            applying = false
            tv.selectedRange = selection
            parent.text = tv.text
            restyle(tv)
            tv.scrollRangeToVisible(selection)
            updateSlash(tv)
        }

        func textViewDidBeginEditing(_ textView: UITextView) { self.textView = textView }

        func textViewDidChange(_ tv: UITextView) {
            textView = tv
            parent.text = tv.text
            let empty = tv.textStorage.length == 0
            hint?.isHidden = !empty || parent.readOnly
            offer?.isHidden = !empty || parent.readOnly
            // restyling while Korean is being composed would cut the syllable
            if tv.markedTextRange == nil { restyle(tv, changed: true) } else { stale = true }
            updateSlash(tv)
        }

        func textViewDidChangeSelection(_ tv: UITextView) {
            guard !applying, tv.markedTextRange == nil else { return }
            // a syllable finished by moving the cursor changes no text, so
            // restyle here; otherwise only what the next letter looks like
            if stale { restyle(tv, changed: true) } else { tv.typingAttributes = typingLook(tv) }
            updateSlash(tv)
        }

        /// The text is about to change at `range` to `rep`: noted, so the
        /// restyle after it looks only at the lines it touches.
        func noteChange(_ tv: UITextView, _ range: NSRange, _ rep: String) {
            let ns = tv.textStorage.string as NSString
            guard NSMaxRange(range) <= ns.length else {
                fenceChanged = true
                return
            }
            // a "```" line changed: every line after it may be in or out of code now
            if ns.substring(with: DocFormat.lineRange(ns, range)).contains("```") { fenceChanged = true }
            let added = (rep as NSString).length
            let now = NSRange(location: range.location, length: added)
            if let d = dirty {
                // what changed before, moved by this change, and this change
                let start = min(d.location, now.location)
                let end = max(NSMaxRange(d) + added - range.length, NSMaxRange(now))
                dirty = NSRange(location: start, length: max(end, start) - start)
            } else {
                dirty = now
            }
            dirtyLength = ns.length + added - range.length
        }

        func textViewDidEndEditing(_ tv: UITextView) { hideSlash() }

        func textView(_ tv: UITextView, shouldChangeTextIn range: NSRange, replacementText rep: String) -> Bool {
            textView = tv
            // Return with the "/" menu open picks its first command (the Mac's Enter)
            if rep == "\n", !applying, tv.markedTextRange == nil, let first = slashChoices.first {
                pick(first)
                return false
            }
            // Return on a list item starts the next one (or ends an empty one)
            guard rep == "\n", !applying, tv.markedTextRange == nil else {
                noteChange(tv, range, rep)
                return true
            }
            let ns = tv.text as NSString
            let without = ns.replacingCharacters(in: range, with: "")
            let (new, caret) = DocFormat.newline(in: without, at: range.location)
            if new == ns.replacingCharacters(in: range, with: "\n") {
                noteChange(tv, range, rep)
                return true
            }
            replaceAll(tv, with: new, selection: NSRange(location: caret, length: 0))
            return false
        }

        /// Draws the formatting over the plain text without changing it.
        /// `changed`: after typing, when only the lines the noted changes
        /// touched need it (a long doc took a while to restyle whole on
        /// every letter); otherwise, or when that isn't known, all of it.
        func restyle(_ tv: UITextView, changed: Bool = false) {
            textView = tv
            stale = false
            let storage = tv.textStorage
            let ns = storage.string as NSString
            var region: NSRange?
            if changed, !fenceChanged, let d = dirty, dirtyLength == ns.length, NSMaxRange(d) <= ns.length {
                let r = DocFormat.lineRange(ns, d)
                if !ns.substring(with: r).contains("```") { region = r }
            }
            dirty = nil
            fenceChanged = false
            storage.beginEditing()
            if let region {
                Self.style(storage, in: region, inCode: DocFormat.inCodeBlock(ns, at: region.location))
            } else {
                Self.style(storage)
            }
            storage.endEditing()
            tv.typingAttributes = typingLook(tv)
            let empty = storage.length == 0
            hint?.isHidden = !empty || parent.readOnly
            offer?.isHidden = !empty || parent.readOnly
            paintMarks(tv)
        }

        // MARK: comments

        /// Marks a comment's stretch in the text (its id).
        static let markKey = NSAttributedString.Key("wbDocCommentMark")
        /// The light yellow under a comment's stretch.
        static let markColor = UIColor.systemYellow.withAlphaComponent(0.3)

        /// Draws the comments' stretches, found again in the text as it is
        /// now (DocComments.anchor): the lines of the ones drawn before are
        /// drawn plain again first.
        func paintMarks(_ tv: UITextView) {
            let storage = tv.textStorage
            let ns = storage.string as NSString
            var old: [NSRange] = []
            storage.enumerateAttribute(Self.markKey, in: NSRange(location: 0, length: storage.length)) { v, r, _ in
                if v != nil { old.append(r) }
            }
            let new = DocComments.marksUTF16(storage.string, parent.comments)
            guard !old.isEmpty || !new.isEmpty else { return }
            storage.beginEditing()
            for r in old {
                let lines = DocFormat.lineRange(ns, r)
                Self.style(storage, in: lines, inCode: DocFormat.inCodeBlock(ns, at: lines.location))
            }
            for m in new where NSMaxRange(m.range) <= storage.length {
                storage.addAttributes([
                    .backgroundColor: Self.markColor,
                    .underlineStyle: NSUnderlineStyle.single.rawValue,
                    .underlineColor: UIColor.systemOrange,
                    Self.markKey: NSNumber(value: m.id),
                ], range: m.range)
            }
            storage.endEditing()
        }

        /// Scrolls comment `id`'s stretch into view.
        func show(_ id: UInt64, in tv: UITextView) {
            guard let m = DocComments.marksUTF16(tv.text, parent.comments).first(where: { $0.id == id }) else { return }
            tv.scrollRangeToVisible(m.range)
        }

        /// A tap on a comment's stretch opens it.
        @objc func tapped(_ g: UITapGestureRecognizer) {
            guard let tv = g.view as? UITextView, let open = parent.onOpenComment else { return }
            let p = g.location(in: tv)
            guard let pos = tv.closestPosition(to: p) else { return }
            let i = tv.offset(from: tv.beginningOfDocument, to: pos)
            let storage = tv.textStorage
            for idx in [i, i - 1] where idx >= 0 && idx < storage.length {
                guard let id = storage.attribute(Self.markKey, at: idx, effectiveRange: nil) as? NSNumber,
                      let a = tv.position(from: tv.beginningOfDocument, offset: idx), let b = tv.position(from: a, offset: 1),
                      let r = tv.textRange(from: a, to: b) else { continue }
                // on the letters, not past the end of their line
                if tv.firstRect(for: r).insetBy(dx: -6, dy: -4).contains(p) {
                    open(id.uint64Value)
                    return
                }
            }
        }

        func gestureRecognizer(_ g: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool { true }

        /// Comment first in the menu of a selection.
        func textView(_ tv: UITextView, editMenuForTextIn range: NSRange, suggestedActions: [UIMenuElement]) -> UIMenu? {
            guard let onComment = parent.onComment, let q = DocComments.quote(tv.text, utf16: range) else { return nil }
            let comment = UIAction(title: String(localized: "Comment"), image: UIImage(systemName: "text.bubble")) { _ in onComment(q.quote, q.at) }
            comment.accessibilityIdentifier = "docCommentAction"
            return UIMenu(children: [comment] + suggestedActions)
        }

        /// What a letter typed at the cursor looks like: bold between the
        /// marks the Bold button puts in, a heading on a "# " line. Korean
        /// being composed is drawn in it, since restyling waits until the
        /// syllable is done (it showed plain inside **…** until then).
        /// Only the cursor's line is looked at: nothing else changes it.
        func typingLook(_ tv: UITextView) -> [NSAttributedString.Key: Any] {
            let ns = tv.textStorage.string as NSString
            let sel = tv.selectedRange
            guard sel.location != NSNotFound, NSMaxRange(sel) <= ns.length else {
                return [.font: Self.baseFont, .foregroundColor: UIColor.label]
            }
            let line = DocFormat.lineRange(ns, sel)
            let inLine = NSRange(location: sel.location - line.location, length: sel.length)
            let probe = NSMutableAttributedString(string: (ns.substring(with: line) as NSString).replacingCharacters(in: inLine, with: "a"))
            Self.style(probe, in: NSRange(location: 0, length: probe.length), inCode: DocFormat.inCodeBlock(ns, at: line.location))
            return probe.attributes(at: inLine.location, effectiveRange: nil)
        }

        /// The formatting of `storage`'s Markdown, drawn over it.
        static func style(_ storage: NSMutableAttributedString) {
            style(storage, in: NSRange(location: 0, length: storage.length), inCode: false)
        }

        /// The same for the whole lines in `whole`, which start in a code
        /// block or not (`inCode`); the rest stays as it is.
        static func style(_ storage: NSMutableAttributedString, in whole: NSRange, inCode: Bool) {
            let base = Self.baseFont
            let mono = UIFont.monospacedSystemFont(ofSize: base.pointSize * 0.9, weight: .regular)
            storage.setAttributes([.font: base, .foregroundColor: UIColor.label], range: whole)
            var italic: [NSRange] = []
            let text = (storage.string as NSString).substring(with: whole)
            for found in DocFormat.runs(text, inCode: inCode) {
                let run = DocFormat.Run(found.style, NSRange(location: found.range.location + whole.location, length: found.range.length))
                guard NSMaxRange(run.range) <= NSMaxRange(whole), run.range.length > 0 else { continue }
                let r = run.range
                switch run.style {
                case .heading(let n):
                    let style: UIFont.TextStyle = n == 1 ? .title1 : n == 2 ? .title2 : .title3
                    storage.addAttribute(.font, value: Self.font(UIFont.preferredFont(forTextStyle: style), adding: .traitBold), range: r)
                case .bold:
                    storage.enumerateAttribute(.font, in: r) { f, sub, _ in
                        storage.addAttribute(.font, value: Self.font(f as? UIFont ?? base, adding: .traitBold), range: sub)
                    }
                case .italic:
                    italic.append(r)
                case .strike:
                    storage.addAttribute(.strikethroughStyle, value: NSUnderlineStyle.single.rawValue, range: r)
                case .done:
                    storage.addAttributes([.strikethroughStyle: NSUnderlineStyle.single.rawValue, .foregroundColor: UIColor.secondaryLabel], range: r)
                case .code, .codeBlock:
                    storage.addAttributes([.font: mono, .backgroundColor: UIColor.secondarySystemFill], range: r)
                case .table:
                    storage.addAttribute(.font, value: mono, range: r)
                case .link:
                    storage.addAttributes([.foregroundColor: UIColor.link, .underlineStyle: NSUnderlineStyle.single.rawValue], range: r)
                case .quote:
                    storage.addAttribute(.foregroundColor, value: UIColor.secondaryLabel, range: r)
                case .marker:
                    storage.addAttribute(.foregroundColor, value: UIColor.tertiaryLabel, range: r)
                }
            }
            // last, so the slant goes on whatever size and weight the text
            // got; a slanted font, since traitItalic leaves Korean upright
            for r in italic {
                storage.enumerateAttribute(.font, in: r) { f, sub, _ in
                    storage.addAttribute(.font, value: Slant.font(f as? UIFont ?? base), range: sub)
                }
            }
        }

        static func font(_ f: UIFont, adding trait: UIFontDescriptor.SymbolicTraits) -> UIFont {
            guard let d = f.fontDescriptor.withSymbolicTraits(f.fontDescriptor.symbolicTraits.union(trait)) else { return f }
            return UIFont(descriptor: d, size: f.pointSize)
        }
    }
}

/// A comment's stretch to scroll to in a DocEditor; `seq` tells two asks
/// for the same comment apart.
struct DocCommentReveal: Equatable {
    let id: UInt64
    let seq: Int
}

/// The "/" menu: a small card under the cursor listing the blocks to put
/// in, each with a tile showing its kind (its level for a heading) and its
/// name, as the Mac's slash_row. The first is lit: Return picks it.
final class SlashMenu: UIView {
    let picked: (DocFormat.SlashCommand) -> Void
    private let scroll = UIScrollView()
    private let stack = UIStackView()
    private static let rowHeight: CGFloat = 40
    private static let width: CGFloat = 230

    init(picked: @escaping (DocFormat.SlashCommand) -> Void) {
        self.picked = picked
        super.init(frame: .zero)
        backgroundColor = .secondarySystemGroupedBackground
        layer.cornerRadius = 12
        layer.cornerCurve = .continuous
        layer.borderWidth = 0.5
        layer.borderColor = UIColor.separator.cgColor
        layer.shadowColor = UIColor.black.cgColor
        layer.shadowOpacity = 0.15
        layer.shadowRadius = 12
        layer.shadowOffset = CGSize(width: 0, height: 4)
        accessibilityIdentifier = "slashMenu"
        stack.axis = .vertical
        stack.translatesAutoresizingMaskIntoConstraints = false
        scroll.translatesAutoresizingMaskIntoConstraints = false
        scroll.layer.cornerRadius = 12
        scroll.layer.cornerCurve = .continuous
        scroll.addSubview(stack)
        addSubview(scroll)
        NSLayoutConstraint.activate([
            scroll.leadingAnchor.constraint(equalTo: leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: trailingAnchor),
            scroll.topAnchor.constraint(equalTo: topAnchor),
            scroll.bottomAnchor.constraint(equalTo: bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor),
            stack.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor),
            stack.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor),
            stack.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError("not from a storyboard") }

    private var count = 0
    /// Showing "No matching blocks" (nothing fits the word typed).
    private(set) var isEmptyShown = false

    /// At most five and a half rows show; the rest scroll.
    var fittingSize: CGSize {
        let rows = min(CGFloat(max(count, 1)), 5.5)
        return CGSize(width: Self.width, height: 30 + rows * Self.rowHeight + 6)
    }

    func show(_ commands: [DocFormat.SlashCommand]) {
        stack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        count = commands.count
        let head = UILabel()
        head.text = String(localized: "Basic blocks")
        head.font = .preferredFont(forTextStyle: .caption1)
        head.textColor = .secondaryLabel
        let headBox = UIView()
        head.translatesAutoresizingMaskIntoConstraints = false
        headBox.addSubview(head)
        NSLayoutConstraint.activate([
            head.leadingAnchor.constraint(equalTo: headBox.leadingAnchor, constant: 14),
            head.bottomAnchor.constraint(equalTo: headBox.bottomAnchor, constant: -4),
            headBox.heightAnchor.constraint(equalToConstant: 30),
        ])
        stack.addArrangedSubview(headBox)
        for (i, c) in commands.enumerated() {
            stack.addArrangedSubview(row(c, lit: i == 0))
        }
        isEmptyShown = commands.isEmpty
        if commands.isEmpty {
            let none = UILabel()
            none.text = String(localized: "No matching blocks")
            none.font = .preferredFont(forTextStyle: .body)
            none.textColor = .secondaryLabel
            none.accessibilityIdentifier = "slashNone"
            let box = UIView()
            none.translatesAutoresizingMaskIntoConstraints = false
            box.addSubview(none)
            NSLayoutConstraint.activate([
                none.leadingAnchor.constraint(equalTo: box.leadingAnchor, constant: 14),
                none.centerYAnchor.constraint(equalTo: box.centerYAnchor),
                box.heightAnchor.constraint(equalToConstant: Self.rowHeight),
            ])
            stack.addArrangedSubview(box)
        }
        let pad = UIView()
        pad.heightAnchor.constraint(equalToConstant: 6).isActive = true
        stack.addArrangedSubview(pad)
        scroll.contentOffset = .zero
    }

    private func row(_ c: DocFormat.SlashCommand, lit: Bool) -> UIView {
        let b = UIButton(type: .system, primaryAction: UIAction { [weak self] _ in self?.picked(c) })
        b.heightAnchor.constraint(equalToConstant: Self.rowHeight).isActive = true
        b.accessibilityLabel = NSLocalizedString(c.label, comment: "")
        b.accessibilityIdentifier = "slash-\(c.rawValue)"
        let tile = UIView()
        tile.isUserInteractionEnabled = false
        tile.backgroundColor = .systemBackground
        tile.layer.cornerRadius = 6
        tile.layer.borderWidth = 0.5
        tile.layer.borderColor = UIColor.separator.cgColor
        tile.translatesAutoresizingMaskIntoConstraints = false
        let glyph: UIView
        switch c {
        case .heading1, .heading2, .heading3:
            let l = UILabel()
            l.text = c == .heading1 ? "H1" : c == .heading2 ? "H2" : "H3"
            l.font = .systemFont(ofSize: 12, weight: .semibold)
            l.textColor = .secondaryLabel
            glyph = l
        default:
            let icon: String
            switch c {
            case .bullet: icon = "list.bullet"
            case .numbered: icon = "list.number"
            case .checklist: icon = "checklist"
            case .quote: icon = "text.quote"
            case .codeBlock: icon = "chevron.left.forwardslash.chevron.right"
            case .divider: icon = "minus"
            case .table: icon = "tablecells"
            default: icon = "doc.text"
            }
            let v = UIImageView(image: UIImage(systemName: icon, withConfiguration: UIImage.SymbolConfiguration(pointSize: 12, weight: .medium)))
            v.tintColor = .secondaryLabel
            glyph = v
        }
        glyph.translatesAutoresizingMaskIntoConstraints = false
        tile.addSubview(glyph)
        let name = UILabel()
        name.text = NSLocalizedString(c.label, comment: "")
        name.font = .preferredFont(forTextStyle: .body)
        name.textColor = .label
        name.isUserInteractionEnabled = false
        name.translatesAutoresizingMaskIntoConstraints = false
        b.addSubview(tile)
        b.addSubview(name)
        if lit { b.backgroundColor = .tertiarySystemFill }
        NSLayoutConstraint.activate([
            tile.leadingAnchor.constraint(equalTo: b.leadingAnchor, constant: 12),
            tile.centerYAnchor.constraint(equalTo: b.centerYAnchor),
            tile.widthAnchor.constraint(equalToConstant: 26),
            tile.heightAnchor.constraint(equalToConstant: 26),
            glyph.centerXAnchor.constraint(equalTo: tile.centerXAnchor),
            glyph.centerYAnchor.constraint(equalTo: tile.centerYAnchor),
            name.leadingAnchor.constraint(equalTo: tile.trailingAnchor, constant: 10),
            name.trailingAnchor.constraint(lessThanOrEqualTo: b.trailingAnchor, constant: -10),
            name.centerYAnchor.constraint(equalTo: b.centerYAnchor),
        ])
        return b
    }
}
