import Foundation
import MetricKit
import WorkboardKit

/// iOS tells the app about a crash the next time it opens (MetricKit; on a
/// device only, the simulator never does). Each is kept for the team server
/// (WorkboardKit's Crashes.swift), and goes at once when it is connected.
final class CrashWatch: NSObject, MXMetricManagerSubscriber {
    static let shared = CrashWatch()

    /// New reports wait to be sent. Set when the app starts.
    @MainActor var onNew: () -> Void = {}

    func start() { MXMetricManager.shared.add(self) }

    func didReceive(_ payloads: [MXDiagnosticPayload]) {
        let store = CrashStore(storage: .standard)
        var any = false
        for p in payloads {
            for c in p.crashDiagnostics ?? [] {
                guard let r = CrashReport(metricKit: c.jsonRepresentation(), at: p.timeStampEnd) else { continue }
                store.keep(r)
                any = true
            }
        }
        if any { Task { @MainActor in self.onNew() } }
    }

    /// Measurements (battery, launch times) aren't used.
    func didReceive(_ payloads: [MXMetricPayload]) {}
}
