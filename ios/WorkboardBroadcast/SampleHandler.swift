// The broadcast upload extension that shares the whole iPhone screen in a
// huddle. iOS runs it when someone picks Workboard in the screen broadcast
// sheet (the huddle's Share screen button, or Control Center). It hands every
// frame to the app over a socket in the app group's shared folder; the app,
// which is in the huddle, publishes them as its screen-share track
// (CallManager, LiveKit's BroadcastManager).
//
// LiveKit finds the pieces by name: this extension is the app's bundle id +
// ".broadcast", and the app group is "group." + the app's bundle id
// (Config/Workboard.entitlements, Config/WorkboardBroadcast.entitlements).
// Started with no huddle to send to, the socket isn't there and the
// broadcast ends at once with iOS's own message.

import LiveKit

final class SampleHandler: LKSampleHandler, @unchecked Sendable {}
