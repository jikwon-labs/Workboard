// The notification service extension: iOS hands it each push marked
// "mutable-content" before showing it. A message from someone becomes a
// Slack-style notification with their photo (MessageNotification); anything
// else, or one that takes too long, shows as the server wrote it.
// See docs/ios-design.md, "알림".

import UserNotifications
#if canImport(WorkboardKit)
import WorkboardKit
#endif

final class NotificationService: UNNotificationServiceExtension {
    private let lock = NSLock()
    private var handler: ((UNNotificationContent) -> Void)?
    private var original: UNNotificationContent?

    override func didReceive(_ request: UNNotificationRequest, withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void) {
        guard let sender = MessageSender(userInfo: request.content.userInfo) else {
            contentHandler(request.content)
            return
        }
        lock.withLock {
            handler = contentHandler
            original = request.content
        }
        let content = request.content
        Task {
            let styled = await MessageNotification.styled(content, from: sender)
            self.finish(styled)
        }
    }

    /// iOS is about to give up on the extension: the push as it came.
    override func serviceExtensionTimeWillExpire() {
        if let original = lock.withLock({ self.original }) { finish(original) }
    }

    /// Hands iOS the notification once (styling and the time limit race).
    private func finish(_ content: UNNotificationContent) {
        let h = lock.withLock { () -> ((UNNotificationContent) -> Void)? in
            defer { handler = nil }
            return handler
        }
        h?(content)
    }
}
