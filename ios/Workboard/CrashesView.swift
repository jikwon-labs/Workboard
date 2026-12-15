import SwiftUI
import UIKit
import WorkboardKit

/// Settings > Crashes, as on the Mac (src/app/crashes.rs): the errors that
/// stopped the team's apps and the server, for owners and admins. The same
/// crash is listed once, with how often it happened.
struct CrashesView: View {
    @Environment(SyncClient.self) private var client

    var body: some View {
        List {
            Section {
                if let crashes = client.crashes {
                    if crashes.isEmpty {
                        Text("No crashes in the last 90 days.").foregroundStyle(.secondary)
                            .accessibilityIdentifier("noCrashes")
                    }
                    ForEach(crashes) { c in
                        NavigationLink {
                            CrashDetailView(crash: c)
                        } label: {
                            row(c)
                        }
                        .accessibilityIdentifier("crash-\(c.reason)")
                        .swipeActions {
                            Button("Mark as fixed") { client.removeCrash(c.id) }.tint(.green)
                                .accessibilityIdentifier("crashFixed-\(c.reason)")
                        }
                    }
                } else {
                    Text("Asking the server... If nothing shows up, the server may need an update.")
                        .foregroundStyle(.secondary)
                }
            } footer: {
                Text("When Workboard stops because of an error, the app tells the team server the next time it connects. A report has the error, the app's version and the kind of computer or phone. It has no messages, tasks or names.")
            }
        }
        .scrollContentBackground(.hidden)
        .background(Calm.page)
        .navigationTitle("Crashes")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { client.askCrashes() }
        .refreshable { client.askCrashes() }
    }

    func row(_ c: CrashGroup) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(alignment: .firstTextBaseline) {
                Text(verbatim: c.reason).lineLimit(2)
                Spacer()
                Text(timesText(c.count)).font(.caption).foregroundStyle(.secondary)
            }
            Text(verbatim: "\(appName(c.platform)) \(c.version) \u{00B7} \(ago(c.last))")
                .font(.caption).foregroundStyle(.secondary)
            if c.survived {
                Text("The app kept running").font(.caption).foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// One crash: where and how often, the calls that led there, and Copy.
struct CrashDetailView: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let crash: CrashGroup
    @State private var copied = false

    var body: some View {
        List {
            Section {
                Text(verbatim: crash.reason)
                LabeledContent("Where it happened") { Text(verbatim: crash.place).font(.footnote.monospaced()) }
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("crashPlace")
                LabeledContent("App", value: "\(appName(crash.platform)) \(crash.version)")
                LabeledContent("Last on", value: [crash.os, crash.device].filter { !$0.isEmpty }.joined(separator: ", "))
                LabeledContent("How often", value: timesText(crash.count))
                if crash.people > 0 {
                    LabeledContent("Happened to", value: crash.people == 1 ? String(localized: "1 person") : String(localized: "\(crash.people) people"))
                }
                LabeledContent("First time", value: ago(crash.first))
                LabeledContent("Last time", value: ago(crash.last))
            }
            if let reports = client.crashReports[crash.id] {
                if let stack = reports.first(where: { !$0.stack.isEmpty })?.stack {
                    Section("Calls") {
                        ScrollView(.horizontal) {
                            Text(verbatim: stack).font(.caption2.monospaced()).textSelection(.enabled)
                        }
                        .accessibilityIdentifier("crashStack")
                    }
                }
            }
            Section {
                Button(copied ? "Copied" : "Copy report") {
                    UIPasteboard.general.string = crash.text(client.crashReports[crash.id] ?? [])
                    copied = true
                }
                .accessibilityIdentifier("copyCrash")
                Button("Mark as fixed") {
                    client.removeCrash(crash.id)
                    dismiss()
                }
                .disabled(!client.state.isConnected)
                .accessibilityIdentifier("fixCrash")
            } footer: {
                Text("Takes it off the list. It comes back if it happens again.")
            }
        }
        .scrollContentBackground(.hidden)
        .background(Calm.page)
        .navigationTitle("Crash")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { client.askCrash(crash.id) }
    }
}

/// The kind of app a crash is from, as people call it.
private func appName(_ platform: String) -> String {
    switch platform {
    case "macos": "Mac"
    case "windows": "Windows"
    case "ios": "iPhone"
    case "ipad": "iPad"
    case "server": String(localized: "Server")
    default: platform
    }
}

private func timesText(_ n: Int64) -> String {
    n == 1 ? String(localized: "Once") : String(localized: "\(n) times")
}

private func ago(_ ms: Int64) -> String {
    Date(timeIntervalSince1970: TimeInterval(ms) / 1000).formatted(.relative(presentation: .named))
}
