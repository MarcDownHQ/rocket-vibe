import Foundation
import Security

/**
 * The Rocket.Chat session and the language, read from the keychain without a JS
 * runtime. Single source: compiled into the NotificationReply pod, and copied into
 * the NotificationService target by plugins/with-ios-push.js. The extension and
 * the notification reply therefore read the same thing, with the same origin
 * guard.
 */

/// Category the extension sets on messages that can be replied to, and its
/// text input action, registered by NotificationReplyAppDelegate.
let messageCategory = "rv-message"
let replyAction = "rv-reply"
let legacyReplyAction = "rv-repondre"

// MARK: - Keychain (expo-secure-store 57 format)

/// expo-secure-store stores each key as kSecClassGenericPassword, service
/// `app:no-auth`, account = the key in UTF-8. The shared access group is set
/// by plugins/with-ios-push.js on the app AND on the extension.
let secureStoreService = "app:no-auth"

func readKeychain(_ key: String) -> String? {
  let request: [String: Any] = [
    kSecClass as String: kSecClassGenericPassword,
    kSecAttrService as String: secureStoreService,
    kSecAttrAccount as String: Data(key.utf8),
    kSecMatchLimit as String: kSecMatchLimitOne,
    kSecReturnData as String: true,
  ]
  var result: CFTypeRef?
  guard SecItemCopyMatching(request as CFDictionary, &result) == errSecSuccess,
    let data = result as? Data
  else { return nil }
  return String(data: data, encoding: .utf8)
}

func keychainKeys() -> [String] {
  let request: [String: Any] = [
    kSecClass as String: kSecClassGenericPassword,
    kSecAttrService as String: secureStoreService,
    kSecMatchLimit as String: kSecMatchLimitAll,
    kSecReturnAttributes as String: true,
  ]
  var result: CFTypeRef?
  guard SecItemCopyMatching(request as CFDictionary, &result) == errSecSuccess,
    let elements = result as? [[String: Any]]
  else { return [] }
  return elements.compactMap { element in
    let account = element[kSecAttrAccount as String]
    return account as? String ?? (account as? Data).flatMap { String(data: $0, encoding: .utf8) }
  }
}

func preferredLanguage() -> String {
  if let chosen = readKeychain("preferred-language") ?? readKeychain("langue-preferee"), chosen == "fr" || chosen == "en" {
    return chosen
  }
  return Locale.preferredLanguages.first?.hasPrefix("fr") == true ? "fr" : "en"
}

struct Session {
  let baseUrl: String
  let userId: String
  let authToken: String
}

/// Same rule as `originOf` in the Kotlin and in lib/origin.ts: scheme +
/// authority, lowercased, userinfo included.
func originOf(_ url: String) -> String? {
  guard let regex = try? NSRegularExpression(pattern: "^(https?://[^/?#]+)", options: .caseInsensitive),
    let match = regex.firstMatch(in: url, range: NSRange(url.startIndex..., in: url)),
    let range = Range(match.range(at: 1), in: url)
  else { return nil }
  return url[range].lowercased()
}

/// The session whose baseUrl has the SAME ORIGIN as the push host. The host
/// comes from the payload, which anyone who knows the token can forge: never
/// fall back to another session, or the token would go to their domain.
func readSession(host: String) -> Session? {
  guard let expected = originOf(host) else { return nil }
  for key in keychainKeys() where key.hasPrefix("session-") {
    guard let raw = readKeychain(key),
      let object = jsonObject(raw),
      (object["kind"] as? String ?? "rocketchat") == "rocketchat",
      let baseUrl = object["baseUrl"] as? String,
      let userId = object["userId"] as? String, !userId.isEmpty,
      let authToken = object["authToken"] as? String, !authToken.isEmpty,
      originOf(baseUrl) == expected
    else { continue }
    return Session(baseUrl: baseUrl, userId: userId, authToken: authToken)
  }
  return nil
}

func jsonObject(_ text: String) -> [String: Any]? {
  guard let data = text.data(using: .utf8) else { return nil }
  return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
}

extension String {
  func trimmingSuffix(_ suffix: Character) -> String {
    var result = self
    while result.last == suffix { result.removeLast() }
    return result
  }
}

// Both targets resolve a Vibez push exclusively against the registered device
// family. Never use a host supplied in a remote notification.
final class NoRedirect: NSObject, URLSessionTaskDelegate {
  func urlSession(_ session: URLSession, task: URLSessionTask,
                  willPerformHTTPRedirection response: HTTPURLResponse,
                  newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
    completionHandler(nil)
  }
}

struct VibezPush {
  typealias Object = [String: Any]
  private let scope: [String: String]
  private let token: String
  private let successor: String?
  let host: String
  let room: String
  let user: String
  let ring: String?
  var family: [String: String] { scope.filter { ["instanceId", "dataEpoch", "userId", "deviceId"].contains($0.key) } }
  var navigation: String {
    let identity = scope.filter { ["instanceId", "dataEpoch", "userId"].contains($0.key) }
    guard let data = try? JSONSerialization.data(withJSONObject: identity) else { return "" }
    return String(decoding: data, as: UTF8.self)
  }

  init?(_ info: [AnyHashable: Any]) {
    let sessions = keychainKeys().lazy.filter { $0.hasPrefix("session-") }.compactMap { key in
      readKeychain(key).flatMap(jsonObject)
    }
    self.init(info, sessions: sessions)
  }

  init?<S: Sequence>(_ info: [AnyHashable: Any], sessions: S) where S.Element == Object {
    guard info["product"] as? String == "vibez" else { return nil }
    let voice = ["voice_ring", "voice_ring_end"].contains(info["type"] as? String ?? "")
    var values = [String: String]()
    for key in ["instanceId", "dataEpoch", "userId", "deviceId", "rid"] + (voice ? ["ringId"] : ["notificationId", "messageId"]) {
      guard let id = info[key] as? String, (1...128).contains(id.utf8.count),
            id.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || "-_".contains($0)) }) else { return nil }
      values[key] = id
    }
    guard let rid = values["rid"], let uid = values["userId"] else { return nil }
    for s in sessions {
      guard s["kind"] as? String == "vibez", s["userId"] as? String == uid,
            s["nativeInstanceId"] as? String == values["instanceId"],
            s["nativeDataEpoch"] as? String == values["dataEpoch"],
            s["nativePushDeviceId"] as? String == values["deviceId"],
            let auth = s["authToken"] as? String, !auth.isEmpty,
            let base = s["baseUrl"] as? String, let url = URL(string: base),
            url.scheme == "https", url.host != nil, url.user == nil, url.password == nil, url.query == nil, url.fragment == nil
      else { continue }
      host = base.trimmingSuffix("/")
      token = auth
      successor = (s["nativeRenewal"] as? Object)?["next_token"] as? String
      scope = values
      user = uid
      room = rid
      ring = values["ringId"]
      return
    }
    return nil
  }

  private func request(_ path: String, anonymous: Bool = false, body: Object? = nil) async throws -> Object {
    guard let url = URL(string: host + path) else { throw URLError(.badURL) }
    let http = URLSession(configuration: .ephemeral, delegate: NoRedirect(), delegateQueue: nil)
    defer { http.finishTasksAndInvalidate() }
    var request = URLRequest(url: url, timeoutInterval: 5)
    request.setValue("application/json", forHTTPHeaderField: "Accept")
    if let body {
      request.httpMethod = "POST"
      request.setValue("application/json", forHTTPHeaderField: "Content-Type")
      request.httpBody = try JSONSerialization.data(withJSONObject: body)
    }
    for credential in [token, successor].compactMap({ $0 }) {
      if !anonymous { request.setValue("Bearer " + credential, forHTTPHeaderField: "Authorization") }
      let (bytes, response) = try await http.data(for: request)
      let status = (response as? HTTPURLResponse)?.statusCode
      if status == 401 && !anonymous { continue }
      guard status == 200, bytes.count <= 1_048_576,
            let result = try JSONSerialization.jsonObject(with: bytes) as? Object else { throw URLError(.badServerResponse) }
      return result
    }
    throw URLError(.userAuthenticationRequired)
  }

  private func verify() async throws {
    let result = try await request("/.well-known/vibez", anonymous: true)
    guard result["product"] as? String == "vibez", result["api_path"] as? String == "/api/v1",
          (result["protocol_versions"] as? [Int])?.contains(1) == true,
          result["instance_id"] as? String == scope["instanceId"],
          result["data_epoch"] as? String == scope["dataEpoch"] else { throw URLError(.badServerResponse) }
  }

  func message() async throws -> (room: Object, message: Object) {
    try await verify()
    guard let id = scope["notificationId"] else { throw URLError(.badURL) }
    let value = try await request("/api/v1/push/notifications/" + id)
    guard value["instance_id"] as? String == scope["instanceId"], value["data_epoch"] as? String == scope["dataEpoch"],
          value["notification_id"] as? String == id, value["device_id"] as? String == scope["deviceId"],
          let chat = value["room"] as? Object, chat["id"] as? String == room,
          let msg = value["message"] as? Object, msg["room_id"] as? String == room,
          msg["id"] as? String == scope["messageId"], msg["deleted"] as? Bool != true,
          msg["system"] == nil || msg["system"] is NSNull else { throw URLError(.badServerResponse) }
    return (chat, msg)
  }

  func reply(_ text: String, operation: String) async throws {
    let (chat, msg) = try await message()
    guard chat["encrypted"] as? Bool != true, (1...4096).contains(text.utf8.count) else { throw URLError(.badServerResponse) }
    var body = ["operation_id": operation, "text": text]
    if let root = msg["reply_to"] as? String { body["reply_to"] = root }
    let sent = try await request("/api/v1/rooms/" + room + "/messages", body: body)
    guard sent["id"] as? String == operation, sent["room_id"] as? String == room else { throw URLError(.badServerResponse) }
  }

  func ringing() async throws -> (caller: String, until: Date) {
    let ring = try await ringState()
    guard ring.state == "ringing", ring.until > Date() else { throw URLError(.badServerResponse) }
    return (ring.caller, ring.until)
  }

  func ringState() async throws -> (state: String, caller: String, until: Date) {
    try await verify()
    guard let ring else { throw URLError(.badURL) }
    let data = try await request("/api/v1/voice/rings/" + ring)
    guard data["id"] as? String == ring, let state = data["state"] as? String, data["room_id"] as? String == room,
          (data["callee"] as? Object)?["id"] as? String == user, let caller = data["caller"] as? Object,
          let ms = data["expires_in_ms"] as? Int else { throw URLError(.badServerResponse) }
    return (state, caller["display_name"] as? String ?? caller["username"] as? String ?? "Vibez",
            Date(timeIntervalSinceNow: Double(max(0, min(ms, 30000))) / 1000))
  }

  func decline() async throws {
    guard let ring else { return }
    _ = try await request("/api/v1/voice/rings/" + ring + "/decline", body: [:])
  }
}
