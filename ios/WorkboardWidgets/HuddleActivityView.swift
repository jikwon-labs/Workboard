// The huddle's Live Activity: on the Lock Screen, where the conversation,
// how many are in it and how long it has gone on show with Mute and Leave;
// and in the Dynamic Island.

import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

struct HuddleLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: HuddleAttributes.self) { context in
            HuddleLockView(context: context)
                .padding(16)
                .activityBackgroundTint(Color(.systemBackground).opacity(0.6))
                .widgetURL(link(context))
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    Label {
                        Text(context.attributes.title).lineLimit(1)
                    } icon: {
                        Image(systemName: "headphones")
                    }
                    .font(.headline)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    Text(context.attributes.started, style: .timer)
                        .monospacedDigit()
                        .multilineTextAlignment(.trailing)
                        .frame(width: 60)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    HStack {
                        People(count: context.state.people)
                        Spacer()
                        HuddleButtons(muted: context.state.muted)
                    }
                }
            } compactLeading: {
                Image(systemName: context.state.muted ? "mic.slash.fill" : "headphones")
                    .foregroundStyle(.green)
            } compactTrailing: {
                Text(context.attributes.started, style: .timer)
                    .monospacedDigit()
                    .frame(width: 44)
            } minimal: {
                Image(systemName: "headphones").foregroundStyle(.green)
            }
            .widgetURL(link(context))
        }
    }

    func link(_ context: ActivityViewContext<HuddleAttributes>) -> URL {
        URL(string: "workboard://chat/\(context.attributes.channel)")!
    }
}

struct HuddleLockView: View {
    let context: ActivityViewContext<HuddleAttributes>

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Label {
                    Text(context.attributes.title).lineLimit(1)
                } icon: {
                    Image(systemName: "headphones").foregroundStyle(.green)
                }
                .font(.headline)
                Spacer()
                Text(context.attributes.started, style: .timer)
                    .font(.headline)
                    .monospacedDigit()
                    .multilineTextAlignment(.trailing)
                    .frame(width: 70)
            }
            HStack {
                People(count: context.state.people)
                Spacer()
                HuddleButtons(muted: context.state.muted)
            }
        }
    }
}

struct People: View {
    let count: Int

    var body: some View {
        Label(String(localized: "\(count) in the huddle"), systemImage: "person.2.fill")
            .font(.subheadline)
            .foregroundStyle(.secondary)
    }
}

struct HuddleButtons: View {
    let muted: Bool

    var body: some View {
        HStack(spacing: 8) {
            Button(intent: HuddleMuteIntent()) {
                Image(systemName: muted ? "mic.slash.fill" : "mic.fill")
                    .frame(width: 22, height: 22)
            }
            .tint(muted ? .orange : .gray)
            .accessibilityLabel(Text(muted ? "Unmute" : "Mute"))
            Button(intent: HuddleLeaveIntent()) {
                Image(systemName: "phone.down.fill")
                    .frame(width: 22, height: 22)
            }
            .tint(.red)
            .accessibilityLabel(Text("Leave"))
        }
        .buttonStyle(.borderedProminent)
        .buttonBorderShape(.circle)
    }
}
