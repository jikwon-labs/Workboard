// Unread: the number on the app's icon (Inbox, direct messages, reminders
// due), for the Lock Screen and a small Home Screen widget.

import SwiftUI
import WidgetKit
// (on the Mac the summary's file is compiled into the extension itself,
// scripts/bundle.sh)
#if canImport(WorkboardKit)
import WorkboardKit
#endif

struct UnreadWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "unread", provider: SnapshotProvider()) { entry in
            UnreadView(entry: entry)
                .containerBackground(.fill.tertiary, for: .widget)
        }
        .configurationDisplayName("Unread")
        .description("What's waiting for you: the number on the app's icon.")
        #if os(iOS)
        .supportedFamilies([.systemSmall, .accessoryCircular, .accessoryInline, .accessoryRectangular])
        #else
        .supportedFamilies([.systemSmall])
        #endif
    }
}

struct UnreadView: View {
    let entry: SnapshotEntry
    @Environment(\.widgetFamily) private var family

    var n: Int { entry.snapshot.unread }

    var body: some View {
        Group {
            if !entry.snapshot.signedIn {
                SignInNote()
            } else {
                switch family {
                case .accessoryInline:
                    Label(n == 0 ? String(localized: "All caught up") : String(localized: "\(n) unread"), systemImage: "tray")
                case .accessoryCircular:
                    VStack(spacing: 0) {
                        Image(systemName: "tray").font(.caption2)
                        Text("\(n)").font(.title2.weight(.semibold)).monospacedDigit()
                    }
                    .accessibilityLabel(Text("\(n) unread"))
                case .accessoryRectangular:
                    VStack(alignment: .leading, spacing: 1) {
                        Text(n == 0 ? String(localized: "All caught up") : String(localized: "\(n) unread"))
                            .font(.headline)
                            .widgetAccentable()
                        Text(entry.snapshot.workspace).font(.caption).lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                default:
                    VStack(alignment: .leading, spacing: 4) {
                        Label("Unread", systemImage: "tray").font(.headline)
                        Spacer()
                        Text("\(n)").font(.system(size: 44, weight: .semibold)).monospacedDigit()
                        Text(n == 0 ? String(localized: "All caught up") : entry.snapshot.workspace)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                }
            }
        }
        .widgetURL(WidgetLink.inbox)
    }
}
