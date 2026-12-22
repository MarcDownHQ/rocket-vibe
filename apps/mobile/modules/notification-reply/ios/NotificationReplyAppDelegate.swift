import CryptoKit
import ExpoModulesCore
import ExpoNotifications
import Security
import SQLite3
import UIKit
import UserNotifications

/**
 * "Reply" from an iOS notification, counterpart of NotificationReplyReceiver
 * (plugins/with-fcm-deeplink.js): the text goes out through `chat.sendMessage`
 * from native code, without waiting for JS.
 *
 * Subscribed at app STARTUP, not at module creation: iOS may relaunch the app
 * in the background just to deliver the reply, and a delegate registered later
 * would miss it if expo's had already consumed it.
 */
public class NotificationReplyAppDelegate: ExpoAppDelegateSubscriber {
  private let replyHandler = ReplyHandler()

  public func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
  ) -> Bool {
    NotificationCenterManager.shared.addDelegate(replyHandler)
    registerCategory()
    IncomingCalls.shared.start()
    return true
  }

  public func application(_ application: UIApplication, didReceiveRemoteNotification info: [AnyHashable: Any],
                          fetchCompletionHandler complete: @escaping (UIBackgroundFetchResult) -> Void) {
    guard info["type"] as? String == "voice_ring_end", let push = VibezPush(info), let ring = push.ring else {
      complete(.noData)
      return
    }
    UNUserNotificationCenter.current().getDeliveredNotifications { list in
      let ids = list.filter {
        let data = $0.request.content.userInfo
        return data["rvRing"] as? String == ring && VibezPush(data)?.family == push.family
      }.map { $0.request.identifier }
      UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: ids)
      complete(.newData)
    }
  }
}

private func registerCategory() {
  let fr = preferredLanguage() == "fr"
  let action = UNTextInputNotificationAction(
    identifier: replyAction,
    title: fr ? "Répondre" : "Reply",
    options: [],
    textInputButtonTitle: fr ? "Envoyer" : "Send",
    textInputPlaceholder: "Message"
  )
  let category = UNNotificationCategory(identifier: messageCategory, actions: [action], intentIdentifiers: [], options: [])
  let waReply = UNTextInputNotificationAction(identifier: "wa-reply", title: fr ? "Répondre" : "Reply", options: [.authenticationRequired])
  let waRead = UNNotificationAction(identifier: "wa-read", title: fr ? "Marquer comme lu" : "Mark as read", options: [.authenticationRequired])
  let whatsapp = UNNotificationCategory(identifier: "rv-whatsapp", actions: [waReply, waRead], intentIdentifiers: [])
  let answer = UNNotificationAction(identifier: "rv-answer", title: fr ? "Accepter" : "Accept", options: [.foreground, .authenticationRequired])
  let decline = UNNotificationAction(identifier: "rv-decline", title: fr ? "Refuser" : "Decline", options: [.destructive, .authenticationRequired])
  let call = UNNotificationCategory(identifier: "rv-call", actions: [answer, decline], intentIdentifiers: [])
  let hangUp = UNNotificationAction(identifier: "rv-hang-up", title: fr ? "Raccrocher" : "Hang up", options: [.destructive])
  let held = UNNotificationCategory(identifier: "rv-held", actions: [hangUp], intentIdentifiers: [])
  let center = UNUserNotificationCenter.current()
  center.getNotificationCategories { existing in
    center.setNotificationCategories(existing.filter { ![messageCategory, whatsapp.identifier, call.identifier, held.identifier].contains($0.identifier) }.union([category, whatsapp, call, held]))
  }
}

private final class ReplyHandler: NotificationDelegate {
  func didReceive(_ response: UNNotificationResponse, completionHandler: @escaping () -> Void) -> Bool {
    let request = response.notification.request
    if response.actionIdentifier == "rv-hang-up", request.trigger == nil, request.content.categoryIdentifier == "rv-held" {
      NotificationCenter.default.post(name: Notification.Name("rv-hang-up"), object: request.identifier)
      return true
    }
    if RingActions.handle(response) { return true }
    guard [replyAction, legacyReplyAction].contains(response.actionIdentifier),
      let textResponse = response as? UNTextInputNotificationResponse
    else { return false }

    let content = response.notification.request.content
    let text = textResponse.userText.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !text.isEmpty,
      let body = content.userInfo["body"] as? [String: Any],
      let raw = body["ejson"] as? String,
      let ejson = jsonObject(raw),
      let rid = ejson["rid"] as? String,
      let host = ejson["host"] as? String
    else { return true }
    let tmid = (ejson["tmid"] as? String).flatMap { $0.isEmpty ? nil : $0 }
    let clientId = (content.userInfo[clientIdKey] as? String).flatMap { isClientId($0) ? $0 : nil } ?? newClientId()

    // expo hands control back to the system as soon as we return: without a
    // background task, iOS could suspend the app before the request finishes.
    let application = UIApplication.shared
    var backgroundTask = UIBackgroundTaskIdentifier.invalid
    let finish = {
      guard backgroundTask != .invalid else { return }
      application.endBackgroundTask(backgroundTask)
      backgroundTask = .invalid
    }
    backgroundTask = application.beginBackgroundTask(withName: "rv-reply", expirationHandler: finish)

    if content.userInfo["product"] as? String == "vibez" {
      guard let push = VibezPush(content.userInfo), push.ring == nil, push.room == rid, push.host == host else {
        finish()
        return true
      }
      Task { @MainActor in
        defer { finish() }
        do { try await push.reply(text, operation: clientId) }
        catch { reportFailure(content, clientId: clientId, retry: true) }
      }
      return true
    }
    guard let session = readSession(host: host) else {
      reportFailure(content, clientId: clientId, retry: true)
      finish()
      return true
    }
    guard roomKnownPlain(session: session, rid: rid) else {
      reportFailure(content, clientId: nil, retry: false)
      finish()
      return true
    }
    sendReply(session: session, rid: rid, tmid: tmid, text: text, clientId: clientId) { sent in
      DispatchQueue.main.async {
        if !sent { reportFailure(content, clientId: clientId, retry: true) }
        finish()
      }
    }
    return true
  }
}

private let clientIdKey = "rvReplyId"

/// A Rocket.Chat client `_id` (24 hex, like the app's outbox): a retry from the
/// "Reply not sent" notification reuses it, so the server never stores two.
private func newClientId() -> String {
  var bytes = [UInt8](repeating: 0, count: 12)
  if SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes) != errSecSuccess {
    return String(UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased().prefix(24))
  }
  return bytes.map { String(format: "%02x", $0) }.joined()
}

private func isClientId(_ value: String) -> Bool {
  value.count == 24 && value.allSatisfy { ("0"..."9").contains($0) || ("a"..."f").contains($0) }
}

/// True only when the account's database (db/fileName.ts, `databaseFileName`,
/// in expo-sqlite's `Documents/SQLite`) has the room and it is not encrypted.
/// Anything unknown is false: plaintext never goes to an encrypted room.
private func roomKnownPlain(session: Session, rid: String) -> Bool {
  var host = session.baseUrl
  if let scheme = host.range(of: "^https?://", options: [.regularExpression, .caseInsensitive]) { host.removeSubrange(scheme) }
  while host.hasSuffix("/") { host.removeLast() }
  guard let identity = try? JSONSerialization.data(withJSONObject: [host, session.userId], options: [.withoutEscapingSlashes]),
    let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
  else { return false }
  let digest = SHA256.hash(data: identity).map { String(format: "%02x", $0) }.joined()
  let path = documents.appendingPathComponent("SQLite").appendingPathComponent("rocket-vibe-v2-" + digest + ".db").path
  guard FileManager.default.fileExists(atPath: path) else { return false }
  var db: OpaquePointer?
  defer { sqlite3_close(db) }
  guard sqlite3_open_v2(path, &db, SQLITE_OPEN_READWRITE, nil) == SQLITE_OK else { return false }
  var statement: OpaquePointer?
  defer { sqlite3_finalize(statement) }
  guard sqlite3_prepare_v2(db, "SELECT encrypted FROM rooms WHERE rid = ?", -1, &statement, nil) == SQLITE_OK else { return false }
  let transient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)
  sqlite3_bind_text(statement, 1, rid, -1, transient)
  guard sqlite3_step(statement) == SQLITE_ROW, sqlite3_column_type(statement, 0) != SQLITE_NULL else { return false }
  return sqlite3_column_int(statement, 0) == 0
}

/// POST <baseUrl>/api/v1/chat.sendMessage with the client `_id`. Replaying an
/// accepted `_id` answers 400 and a timeout says nothing, so both are settled
/// by reading the message back (`chat.getMessage`) before saying "not sent".
private func sendReply(session: Session, rid: String, tmid: String?, text: String, clientId: String, completion: @escaping (Bool) -> Void) {
  guard let url = URL(string: session.baseUrl.trimmingSuffix("/") + "/api/v1/chat.sendMessage") else {
    completion(false)
    return
  }
  var message: [String: Any] = ["_id": clientId, "rid": rid, "msg": text]
  if let tmid { message["tmid"] = tmid }
  var request = URLRequest(url: url, timeoutInterval: 15)
  request.httpMethod = "POST"
  request.httpBody = try? JSONSerialization.data(withJSONObject: ["message": message])
  authorize(&request, session)
  request.setValue("application/json; charset=utf-8", forHTTPHeaderField: "Content-Type")
  URLSession.shared.dataTask(with: request) { data, response, _ in
    let status = (response as? HTTPURLResponse)?.statusCode ?? 0
    if status == 200, let data,
      let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
      json["success"] as? Bool == true {
      completion(true)
      return
    }
    if [401, 403, 429].contains(status) {
      completion(false)
      return
    }
    confirmReply(session: session, rid: rid, clientId: clientId, completion: completion)
  }.resume()
}

private func confirmReply(session: Session, rid: String, clientId: String, completion: @escaping (Bool) -> Void) {
  var components = URLComponents(string: session.baseUrl.trimmingSuffix("/") + "/api/v1/chat.getMessage")
  components?.queryItems = [URLQueryItem(name: "msgId", value: clientId)]
  guard let url = components?.url else {
    completion(false)
    return
  }
  var request = URLRequest(url: url, timeoutInterval: 8)
  authorize(&request, session)
  URLSession.shared.dataTask(with: request) { data, response, _ in
    guard (response as? HTTPURLResponse)?.statusCode == 200, let data,
      let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
      let message = json["message"] as? [String: Any]
    else {
      completion(false)
      return
    }
    completion(message["_id"] as? String == clientId && message["rid"] as? String == rid)
  }.resume()
}

func authorize(_ request: inout URLRequest, _ session: Session) {
  request.setValue(session.userId, forHTTPHeaderField: "X-User-Id")
  request.setValue(session.authToken, forHTTPHeaderField: "X-Auth-Token")
  request.setValue("application/json", forHTTPHeaderField: "Accept")
}

/// The reply did not go out: a notification says so, in the same thread. With
/// `retry`, the same action and `clientId` come back to retry in one gesture;
/// without (a room not known plain), no action.
private func reportFailure(_ original: UNNotificationContent, clientId: String?, retry: Bool) {
  guard let content = original.mutableCopy() as? UNMutableNotificationContent else { return }
  content.body = preferredLanguage() == "fr" ? "Réponse non envoyée" : "Reply not sent"
  content.sound = nil
  var info = content.userInfo
  info[clientIdKey] = clientId
  content.userInfo = info
  if !retry { content.categoryIdentifier = "" }
  let request = UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)
  UNUserNotificationCenter.current().add(request)
}
