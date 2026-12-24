import UIKit
import UserNotifications

public enum RingActions {
  private static let lock = NSLock()
  private static var pending: (String, Date)?

  public static func consume(_ value: String) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    guard let (nonce, until) = pending, nonce == value else { return false }
    pending = nil
    return until > Date()
  }

  private static func mint(until: Date) -> String {
    let nonce = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
    lock.lock()
    pending = (nonce, until)
    lock.unlock()
    return nonce
  }

  static func waits(_ nonce: String) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return pending?.0 == nonce
  }

  static func withdraw(_ nonce: String) {
    lock.lock()
    defer { lock.unlock() }
    if pending?.0 == nonce { pending = nil }
  }

  static func link(_ push: VibezPush, until: Date) -> (url: URL, nonce: String)? {
    guard let ring = push.ring, var link = URLComponents(string: "rocketvibe://voice-ring/" + ring) else { return nil }
    let nonce = mint(until: until)
    link.queryItems = [URLQueryItem(name: "rid", value: push.room), URLQueryItem(name: "host", value: push.host),
                       URLQueryItem(name: "nativeScope", value: push.navigation), URLQueryItem(name: "nonce", value: nonce)]
    return link.url.map { ($0, nonce) }
  }

  static func handle(_ response: UNNotificationResponse) -> Bool {
    let action = response.actionIdentifier
    guard action == "rv-answer" || action == "rv-decline" else { return false }
    let content = response.notification.request.content
    if content.userInfo["product"] as? String == "vibez" {
      guard content.categoryIdentifier == "rv-call", let push = VibezPush(content.userInfo), push.ring != nil else { return true }
      Task { @MainActor in
        let app = UIApplication.shared
        let task = app.beginBackgroundTask(withName: "rv-voice-action")
        defer { if task != .invalid { app.endBackgroundTask(task) } }
        guard let verified = try? await push.ringing() else { return }
        if action == "rv-decline" { try? await push.decline(); return }
        if let answer = link(push, until: verified.until) { await app.open(answer.url) }
      }
      return true
    }
    guard content.categoryIdentifier == "rv-call",
          let body = content.userInfo["body"] as? [String: Any],
          let raw = body["ejson"] as? String, let data = jsonObject(raw),
          let host = data["host"] as? String, let session = readSession(host: host),
          let rid = data["rid"] as? String, let message = data["messageId"] as? String else { return true }
    Task { @MainActor in
      let app = UIApplication.shared
      let task = app.beginBackgroundTask(withName: "rv-call-action")
      defer { if task != .invalid { app.endBackgroundTask(task) } }
      try? await respond(session, message, rid, answer: action == "rv-answer")
    }
    return true
  }

  @MainActor private static func respond(_ session: Session, _ message: String, _ rid: String, answer: Bool) async throws {
    typealias Object = [String: Any]
    let http = URLSession(configuration: .ephemeral, delegate: NoRedirect(), delegateQueue: nil)
    defer { http.finishTasksAndInvalidate() }
    let base = session.baseUrl.trimmingSuffix("/") + "/api/v1/"
    func get(_ method: String, _ key: String, _ id: String) async throws -> Object {
      var url = URLComponents(string: base + method)
      url?.queryItems = [URLQueryItem(name: key, value: id)]
      guard let endpoint = url?.url else { throw URLError(.badURL) }
      var request = URLRequest(url: endpoint, timeoutInterval: 5)
      authorize(&request, session)
      let (data, response) = try await http.data(for: request)
      guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw URLError(.badServerResponse) }
      return try JSONSerialization.jsonObject(with: data) as? Object ?? [:]
    }
    let date = ISO8601DateFormatter()
    date.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    guard let msg = try await get("chat.getMessage", "msgId", message)["message"] as? Object,
          msg["rid"] as? String == rid, msg["_id"] as? String == message,
          let blocks = msg["blocks"] as? [Object],
          let id = blocks.first(where: { $0["type"] as? String == "video_conf" })?["callId"] as? String,
          !id.isEmpty, id.allSatisfy({ $0.isLetter || $0.isNumber || "-_".contains($0) }),
          let room = try await get("rooms.info", "roomId", rid)["room"] as? Object,
          room["t"] as? String == "d", let users = room["uids"] as? [String], users.count == 2, users.contains(session.userId)
    else { return }
    let call = try await get("video-conference.info", "callId", id)
    guard call["rid"] as? String == rid, let creator = call["createdBy"] as? Object,
          let caller = creator["_id"] as? String, caller != session.userId, users.contains(caller),
          call["endedAt"] == nil || call["endedAt"] is NSNull, (call["status"] as? Int ?? 0) < 2,
          !(call["users"] as? [Object] ?? []).contains(where: { $0["_id"] as? String == session.userId }),
          let created = date.date(from: call["createdAt"] as? String ?? ""), abs(created.timeIntervalSinceNow) < 40 else { return }
    if answer {
      var url = URLComponents(string: "rocketvibe://call-ring/" + id)
      url?.queryItems = [URLQueryItem(name: "rid", value: rid), URLQueryItem(name: "host", value: session.baseUrl),
                         URLQueryItem(name: "nonce", value: mint(until: min(created, Date()).addingTimeInterval(40)))]
      if let link = url?.url { await UIApplication.shared.open(link) }
    } else if let url = URL(string: base + "video-conference.cancel") {
      var request = URLRequest(url: url, timeoutInterval: 6)
      authorize(&request, session)
      request.httpMethod = "POST"
      request.setValue("application/json", forHTTPHeaderField: "Content-Type")
      request.httpBody = try JSONSerialization.data(withJSONObject: ["callId": id])
      _ = try await http.data(for: request)
    }
  }
}
