import ObjectiveC
import SwiftUI
import UIKit

// Dropping a dragged List row onto another row or onto a group's header
// (src/app/listview.rs's row drag). A List lifts its rows with its own
// collection view, and SwiftUI's drop handler for that collection view
// takes every drop over the list: it only allows a move within one ForEach
// (one group) and turns down the rest, and .dropDestination on a row or a
// header is never asked. So ListDropTaker sits in front of that handler
// for the list's own row drags: it finds the row or header under the
// finger from marker views placed behind them (DropMarker), asks whether
// Edits.dropTask would take it, and drops it. Any other drag (text from
// another app) still goes to SwiftUI's handler.

/// What the drops of one list need: where rows and headers are, the row
/// being dragged, and the list's rules (set on every update of the list).
@MainActor final class ListDrops {
    enum Spot: Equatable {
        case row(group: String, task: UInt64)
        case header(String)
    }

    /// The markers on screen.
    let markers = NSHashTable<DropMarkerView>.weakObjects()
    /// The task of the row being dragged, from when it lifts.
    var dragging: UInt64?
    /// Whether the dragged task may drop there (after: the lower half of a row).
    var allows: (UInt64, Spot, Bool) -> Bool = { _, _, _ in false }
    var perform: (UInt64, Spot, Bool) -> Void = { _, _, _ in }
    /// The place outlined while a row is over it.
    var over: (Spot?) -> Void = { _ in }
    private var shown: Spot?

    /// The row or header at `p` (in the collection view): the one whose
    /// line `p` is on, a few points of the gap between rows included, and
    /// whether `p` is in the lower half of a row.
    func spot(at p: CGPoint, in cv: UICollectionView) -> (Spot, Bool)? {
        var best: (Spot, CGRect)?
        for m in markers.allObjects {
            guard let s = m.spot, onScreen(m, in: cv) else { continue }
            let r = m.convert(m.bounds, to: cv)
            guard p.y >= r.minY - 8 && p.y <= r.maxY + 8 else { continue }
            if let (_, b) = best, abs(b.midY - p.y) <= abs(r.midY - p.y) { continue }
            best = (s, r)
        }
        guard let (s, r) = best else { return nil }
        if case .row = s { return (s, p.y > r.midY) }
        return (s, false)
    }

    /// In the list and not hidden (a cell kept for reuse is).
    private func onScreen(_ m: UIView, in cv: UICollectionView) -> Bool {
        var v: UIView? = m
        while let x = v, x !== cv {
            if x.isHidden || x.alpha == 0 { return false }
            v = x.superview
        }
        return v === cv
    }

    /// The task of the row in this cell, by its marker.
    func task(in cell: UICollectionViewCell) -> UInt64? {
        for m in markers.allObjects where m.isDescendant(of: cell) {
            if case .row(_, let t)? = m.spot { return t }
        }
        return nil
    }

    /// allows, asked again only when the place changes (the finger moves
    /// many times over one row).
    func check(_ task: UInt64, _ s: Spot, _ after: Bool) -> Bool {
        if let (t, ls, a, ok) = checked, t == task, ls == s, a == after { return ok }
        let ok = allows(task, s, after)
        checked = (task, s, after, ok)
        return ok
    }

    private var checked: (UInt64, Spot, Bool, Bool)?

    func begin(_ task: UInt64?) {
        dragging = task
        checked = nil
        show(nil)
    }

    func show(_ s: Spot?) {
        guard s != shown else { return }
        shown = s
        over(s)
    }
}

/// Behind a row or a group's header: tells ListDrops where it is, and puts
/// ListDropTaker in front of the list's drop handler.
struct DropMarker: UIViewRepresentable {
    let spot: ListDrops.Spot
    let drops: ListDrops

    func makeUIView(context: Context) -> DropMarkerView {
        let v = DropMarkerView()
        v.isUserInteractionEnabled = false
        v.isAccessibilityElement = false
        return v
    }

    func updateUIView(_ v: DropMarkerView, context: Context) {
        v.spot = spot
        v.drops = drops
        v.install()
    }
}

final class DropMarkerView: UIView {
    var spot: ListDrops.Spot?
    weak var drops: ListDrops?

    override func didMoveToWindow() {
        super.didMoveToWindow()
        install()
    }

    func install() {
        guard window != nil, let drops else { return }
        drops.markers.add(self)
        var v = superview
        while let s = v, !(s is UICollectionView) { v = s.superview }
        if let cv = v as? UICollectionView { ListDropTaker.install(on: cv, drops) }
    }
}

/// In front of SwiftUI's drag and drop handlers of a List's collection
/// view: the list's own row drags are dropped by the list's rules, the rest
/// goes on to SwiftUI.
final class ListDropTaker: NSObject, UICollectionViewDropDelegate, UICollectionViewDragDelegate {
    private static var key = 0
    var drops: ListDrops
    private var drop: UICollectionViewDropDelegate?
    private var drag: UICollectionViewDragDelegate?

    private init(_ drops: ListDrops) { self.drops = drops }

    /// Once per collection view, and again should SwiftUI put its own
    /// handlers back.
    @MainActor static func install(on cv: UICollectionView, _ drops: ListDrops) {
        let t = objc_getAssociatedObject(cv, &key) as? ListDropTaker ?? {
            let t = ListDropTaker(drops)
            objc_setAssociatedObject(cv, &key, t, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
            return t
        }()
        t.drops = drops
        if let d = cv.dropDelegate, d !== t {
            t.drop = d
            cv.dropDelegate = t
        }
        if let d = cv.dragDelegate, d !== t {
            t.drag = d
            cv.dragDelegate = t
        }
    }

    /// The list's own row being dragged, if this session is one.
    private func ours(_ s: UIDropSession) -> UInt64? {
        s.localDragSession != nil ? drops.dragging : nil
    }

    // MARK: drag

    func collectionView(_ cv: UICollectionView, itemsForBeginning s: UIDragSession, at ip: IndexPath) -> [UIDragItem] {
        let items = drag?.collectionView(cv, itemsForBeginning: s, at: ip) ?? []
        drops.begin(items.isEmpty ? nil : cv.cellForItem(at: ip).flatMap(drops.task(in:)))
        return items
    }

    func collectionView(_ cv: UICollectionView, dragSessionDidEnd s: UIDragSession) {
        drops.begin(nil)
        drag?.collectionView?(cv, dragSessionDidEnd: s)
    }

    // MARK: drop

    func collectionView(_ cv: UICollectionView, canHandle s: UIDropSession) -> Bool {
        if ours(s) != nil { return true }
        return drop?.collectionView?(cv, canHandle: s) ?? false
    }

    func collectionView(_ cv: UICollectionView, dropSessionDidUpdate s: UIDropSession, withDestinationIndexPath ip: IndexPath?) -> UICollectionViewDropProposal {
        guard let task = ours(s) else {
            return drop?.collectionView?(cv, dropSessionDidUpdate: s, withDestinationIndexPath: ip) ?? UICollectionViewDropProposal(operation: .cancel)
        }
        guard let (spot, after) = drops.spot(at: s.location(in: cv), in: cv) else {
            drops.show(nil)
            return UICollectionViewDropProposal(operation: .cancel)
        }
        guard drops.check(task, spot, after) else {
            drops.show(nil)
            return UICollectionViewDropProposal(operation: .forbidden)
        }
        drops.show(spot)
        return UICollectionViewDropProposal(operation: .move, intent: .unspecified)
    }

    func collectionView(_ cv: UICollectionView, performDropWith c: UICollectionViewDropCoordinator) {
        guard let task = ours(c.session) else {
            drop?.collectionView(cv, performDropWith: c)
            return
        }
        drops.show(nil)
        if let (spot, after) = drops.spot(at: c.session.location(in: cv), in: cv), drops.check(task, spot, after) {
            drops.perform(task, spot, after)
        }
    }

    func collectionView(_ cv: UICollectionView, dropSessionDidExit s: UIDropSession) {
        drops.show(nil)
        drop?.collectionView?(cv, dropSessionDidExit: s)
    }

    func collectionView(_ cv: UICollectionView, dropSessionDidEnd s: UIDropSession) {
        drops.show(nil)
        drop?.collectionView?(cv, dropSessionDidEnd: s)
    }

    // the rest of SwiftUI's handlers (previews, entering) as they were

    override func responds(to s: Selector!) -> Bool {
        super.responds(to: s) || (drop as AnyObject?)?.responds(to: s) == true || (drag as AnyObject?)?.responds(to: s) == true
    }

    override func forwardingTarget(for s: Selector!) -> Any? {
        if (drop as AnyObject?)?.responds(to: s) == true { return drop }
        if (drag as AnyObject?)?.responds(to: s) == true { return drag }
        return nil
    }
}
