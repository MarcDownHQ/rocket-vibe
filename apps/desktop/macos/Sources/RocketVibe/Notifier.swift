import AppKit
import RocketVibeCore
import RocketVibeKit
import UserNotifications

/// The system's notifications: a click opens the message, Reply answers in place.
@MainActor
final class Notifier: NSObject, UNUserNotificationCenterDelegate {
    static let shared = Notifier()
    static let category = "message"
    static let replyAction = "reply"
    static let callCategory = "call"
    static let replaceCategory = "end-and-answer"
    static let declineCategory = "decline-only"
    static let acceptAction = "accept"
    static let declineAction = "decline"
    static let callIdentifier = "ringing-call"

    var onOpen: ((String, String, String?) -> Void)?
    /// A reminder's notification: its link opens the account, the room and the message.
    var onOpenLink: ((String) -> Void)?
    var onReply: ((String, String, String?, String) -> Void)?
    /// The call notification's Accept (true) or Decline (false).
    var onCall: ((String, Bool) -> Void)?

    /// Each thread's latest message notification: one closer than `burst` to it is silent.
    private var lastShown: [String: Date] = [:]
    static let burst: TimeInterval = 2

    /// Unbundled (a bare `swift run`), there is no notification center to ask.
    var center: UNUserNotificationCenter? {
        Bundle.main.bundleIdentifier == nil ? nil : UNUserNotificationCenter.current()
    }

    func start() {
        guard let center else { return }
        center.delegate = self
        let reply = UNTextInputNotificationAction(
            identifier: Self.replyAction, title: L("notify.reply"), options: [],
            textInputButtonTitle: L("notify.reply"), textInputPlaceholder: L("notify.reply_placeholder"))
        let accept = UNNotificationAction(identifier: Self.acceptAction, title: L("voice_session.accept"), options: [.foreground])
        let replace = UNNotificationAction(identifier: Self.acceptAction, title: L("call.end_and_answer"), options: [.foreground])
        let decline = UNNotificationAction(identifier: Self.declineAction, title: L("voice_session.decline"), options: [.destructive])
        center.setNotificationCategories([
            UNNotificationCategory(identifier: Self.category, actions: [reply], intentIdentifiers: []),
            UNNotificationCategory(identifier: Self.callCategory, actions: [accept, decline], intentIdentifiers: []),
            UNNotificationCategory(identifier: Self.replaceCategory, actions: [replace, decline], intentIdentifiers: []),
            UNNotificationCategory(identifier: Self.declineCategory, actions: [decline], intentIdentifiers: []),
        ])
        center.requestAuthorization(options: [.alert, .sound, .badge]) { _, _ in }
    }

    func show(_ incoming: Incoming, scope: String? = nil) {
        guard let center else { return }
        let content = UNMutableNotificationContent()
        content.title = incoming.direct ? incoming.author : incoming.roomName
        let body = incoming.body.map { replaceShortcodes(text: $0) } ?? L("rooms.encrypted")
        content.body = incoming.direct ? body : "\(incoming.author): \(body)"
        let thread = scope ?? incoming.rid
        let now = Date()
        let loud = lastShown[thread].map { now.timeIntervalSince($0) >= Self.burst } ?? true
        lastShown = lastShown.filter { now.timeIntervalSince($0.value) < Self.burst }
        lastShown[thread] = now
        content.sound = loud ? .default : nil
        content.categoryIdentifier = Self.category
        content.threadIdentifier = thread
        content.userInfo = ["rid": incoming.rid, "id": incoming.id]
        if let scope { content.userInfo["scope"] = scope }
        center.add(UNNotificationRequest(identifier: (scope.map { $0 + ":" } ?? "") + incoming.id, content: content, trigger: nil))
    }

    /// A reminder whose time came: "Reminder", the room, then the author and the excerpt.
    func showReminder(_ reminder: DueReminder) {
        guard let center else { return }
        let content = UNMutableNotificationContent()
        content.title = reminder.title
        content.subtitle = reminder.roomName
        content.body = replaceShortcodes(text: reminder.line)
        content.sound = .default
        content.threadIdentifier = "reminders"
        if let link = reminder.link { content.userInfo = ["reminderLink": link] }
        center.add(UNNotificationRequest(identifier: reminder.key, content: content, trigger: nil))
    }

    /// A call ringing in a direct room while the app is behind: Accept or Decline.
    func showCall(rid: String, callId: String, caller: String, declineOnly: Bool, endAndAnswer: Bool) {
        guard let center else { return }
        let content = UNMutableNotificationContent()
        content.title = caller
        content.body = L(declineOnly ? "call.decline_only" : "voice_session.incoming")
        content.sound = .default
        content.categoryIdentifier = declineOnly ? Self.declineCategory : (endAndAnswer ? Self.replaceCategory : Self.callCategory)
        content.userInfo = ["call": callId, "rid": rid]
        center.add(UNNotificationRequest(identifier: Self.callIdentifier, content: content, trigger: nil))
    }

    func withdrawCall() {
        center?.removeDeliveredNotifications(withIdentifiers: [Self.callIdentifier])
    }

    func test() {
        guard let center else { return }
        let content = UNMutableNotificationContent()
        content.title = "RocketVibe"
        content.body = L("notify.test_body")
        center.add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil))
    }

    /// Clears what was shown for a room once it is read.
    func withdraw(rid: String) {
        guard let center else { return }
        center.getDeliveredNotifications { delivered in
            let ids = delivered.filter { $0.request.content.userInfo["rid"] as? String == rid }.map(\.request.identifier)
            center.removeDeliveredNotifications(withIdentifiers: ids)
        }
    }

    func withdraw(scope: String) {
        guard let center else { return }
        center.getDeliveredNotifications { delivered in
            let ids = delivered.filter { $0.request.content.threadIdentifier == scope }.map(\.request.identifier)
            center.removeDeliveredNotifications(withIdentifiers: ids)
        }
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
    ) async {
        let info = response.notification.request.content.userInfo
        if let link = info["reminderLink"] as? String {
            await MainActor.run { onOpenLink?(link) }
            return
        }
        if let id = info["call"] as? String {
            let action = response.actionIdentifier
            await MainActor.run {
                if action == Self.acceptAction { onCall?(id, true) }
                else if action == Self.declineAction { onCall?(id, false) }
                else { NSApp.activate() }
            }
            return
        }
        guard let rid = info["rid"] as? String, let id = info["id"] as? String else { return }
        let reply = (response as? UNTextInputNotificationResponse)?.userText
        let scope = info["scope"] as? String
        await MainActor.run {
            if let reply, !reply.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                onReply?(rid, id, scope, reply)
            } else {
                onOpen?(rid, id, scope)
            }
        }
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        [.banner, .sound]
    }
}
