import BackgroundTasks
import ExpoModulesCore
import ExpoNotifications
import UIKit
import UserNotifications

private let refreshID = "dev.marcdown.rocketvibe.whatsapp-refresh"
private let category = "rv-whatsapp"

public final class WhatsAppDelegate: ExpoAppDelegateSubscriber {
  private let actions = WhatsAppActions()
  static var enabled: Set<String> { Set(UserDefaults.standard.stringArray(forKey: refreshID) ?? []) }

  static func background(_ state: String, _ on: Bool) {
    var states = enabled
    if on { states.insert(state) } else { states.remove(state) }
    UserDefaults.standard.set(Array(states), forKey: refreshID)
    if states.isEmpty { BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: refreshID) }
    else { schedule() }
  }

  private static func schedule() {
    guard !enabled.isEmpty else { return }
    let request = BGAppRefreshTaskRequest(identifier: refreshID)
    request.earliestBeginDate = Date(timeIntervalSinceNow: 15 * 60)
    try? BGTaskScheduler.shared.submit(request)
  }

  public func application(_ application: UIApplication,
                          didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
    NotificationCenterManager.shared.addDelegate(actions)
    BGTaskScheduler.shared.register(forTaskWithIdentifier: refreshID, using: .main) { task in
      Self.schedule()
      var completed = false
      func finish(_ success: Bool) {
        guard !completed else { return }
        completed = true
        task.setTaskCompleted(success: success)
      }
      task.expirationHandler = { DispatchQueue.main.async { finish(false) } }
      Engines.shared.queue.async {
        for state in Self.enabled { try? Engines.shared.start(state, existing: true) }
      }
      DispatchQueue.main.asyncAfter(deadline: .now() + 20) { finish(true) }
    }
    Self.schedule()
    return true
  }
}

private final class WhatsAppActions: NotificationDelegate {
  func didReceive(_ response: UNNotificationResponse, completionHandler: @escaping () -> Void) -> Bool {
    let request = response.notification.request
    guard request.content.categoryIdentifier == category, request.trigger == nil,
          let state = request.content.userInfo["host"] as? String, let chat = request.content.userInfo["rid"] as? String,
          request.identifier == "whatsapp:\(state):\(chat)",
          ["wa-read", "wa-reply"].contains(response.actionIdentifier) else { return false }
    let text = (response as? UNTextInputNotificationResponse)?.userText.trimmingCharacters(in: .whitespacesAndNewlines)
    let app = UIApplication.shared
    var task = UIBackgroundTaskIdentifier.invalid
    let finish = {
      if task != .invalid { app.endBackgroundTask(task); task = .invalid }
    }
    task = app.beginBackgroundTask(withName: category, expirationHandler: finish)
    let deadline = Date(timeIntervalSinceNow: 10)
    Engines.shared.queue.async {
      let engines = Engines.shared
      defer { DispatchQueue.main.async { finish() } }
      guard (try? engines.start(state, existing: true)) != nil else { return }
      while !WhatsAppNotifications.connected(state) && Date() < deadline { Thread.sleep(forTimeInterval: 0.1) }
      guard WhatsAppNotifications.connected(state) else { return }
      func send(_ fields: [String: String]) -> Bool {
        guard let data = try? JSONSerialization.data(withJSONObject: fields) else { return false }
        return engines.handle(state, String(decoding: data, as: UTF8.self))
      }
      if let text, !text.isEmpty {
        let id = UUID().uuidString.replacingOccurrences(of: "-", with: "")
        guard send(["type": "send", "id": id, "chat": chat, "text": text]) else { return }
      }
      _ = send(["type": "read", "chat": chat])
    }
    return true
  }
}

final class WhatsAppNotifications {
  private let state: String
  private var archived = Set<String>()
  private var names = [String: String]()
  private var seen = Set<String>()
  private var recent = [String]()
  private var lastSound = [String: Date]()
  private var replaying = true
  private static let lock = NSLock()
  private static var online = Set<String>()

  init(_ state: String) { self.state = state }

  private static let labels: [String: (fr: String, en: String)] = [
    "image": ("📷 Photo", "📷 Photo"),
    "gif": ("🎞️ GIF", "🎞️ GIF"),
    "video": ("🎥 Vidéo", "🎥 Video"),
    "audio": ("🎵 Audio", "🎵 Audio"),
    "voice": ("🎤 Message vocal", "🎤 Voice message"),
    "document": ("📄 Document", "📄 Document"),
    "sticker": ("Sticker", "Sticker"),
    "location": ("📍 Position", "📍 Location"),
    "live_location": ("📍 Position en direct", "📍 Live location"),
    "contact": ("👤 Contact", "👤 Contact"),
    "poll": ("📊 Sondage", "📊 Poll"),
    "event": ("📅 Événement", "📅 Event"),
    "invite": ("✉️ Invitation", "✉️ Invitation"),
    "call": ("📞 Appel", "📞 Call"),
    "order": ("🛒 Article ou commande", "🛒 Product or order"),
    "payment": ("💳 Paiement", "💳 Payment"),
    "sticker_pack": ("Pack de stickers", "Sticker pack"),
    "animated_sticker": ("Sticker animé", "Animated sticker"),
    "status": ("📣 Statut", "📣 Status update"),
    "buttons": ("🔘 Message à boutons", "🔘 Message with buttons"),
    "unsupported": ("Message à ouvrir sur ton téléphone", "Message to open on your phone"),
  ]

  /// What a message that is not plain text is called, as the timeline names it.
  static func label(_ kind: String) -> String {
    guard !kind.isEmpty, let label = labels[kind] ?? labels["unsupported"] else { return "" }
    return Locale.preferredLanguages.first?.hasPrefix("fr") == true ? label.fr : label.en
  }

  static func connected(_ state: String) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return online.contains(state)
  }
  static func status(_ state: String, _ connected: Bool) {
    lock.lock()
    defer { lock.unlock() }
    if connected { online.insert(state) } else { online.remove(state) }
  }
  static func clear(_ state: String) {
    let center = UNUserNotificationCenter.current()
    center.getDeliveredNotifications { list in
      center.removeDeliveredNotifications(withIdentifiers: list.map { $0.request.identifier }.filter { $0.hasPrefix("whatsapp:\(state):") })
    }
  }

  func receive(_ frame: String) {
    guard let object = try? JSONSerialization.jsonObject(with: Data(frame.utf8)) as? [String: Any] else { return }
    switch object["type"] as? String {
    case "reload":
      replaying = true
      archived.removeAll()
    case "archive":
      guard let chat = object["jid"] as? String, let hidden = object["archived"] as? Bool else { return }
      if hidden {
        archived.insert(chat)
        UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: ["whatsapp:\(state):\(chat)"])
      } else {
        archived.remove(chat)
      }
    case "replayed": replaying = false
    case "names": names.merge(object["names"] as? [String: String] ?? [:]) { _, new in new }
    case "chat":
      if let chat = object["jid"] as? String, (object["unread"] as? Int ?? 0) == 0 {
        UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: ["whatsapp:\(state):\(chat)"])
      }
    case "message":
      guard let m = object["message"] as? [String: Any], let id = m["id"] as? String,
            let chat = m["chat"] as? String, let ts = m["ts"] as? Double,
            ts > Date().addingTimeInterval(-86400).timeIntervalSince1970 * 1000 else { return }
      let album = m["album"] as? String ?? ""
      let key = chat + ":" + (album.isEmpty ? id : album)
      guard seen.insert(key).inserted else { return }
      recent.append(key)
      if recent.count > 5000 { seen.remove(recent.removeFirst()) }
      guard !replaying, !archived.contains(chat), m["mine"] as? Bool != true, m["deleted"] as? Bool != true,
            WhatsAppDelegate.enabled.contains(state) else { return }
      let sender = m["sender"] as? String ?? ""
      let content = UNMutableNotificationContent()
      let author = names[sender] ?? m["author"] as? String ?? String(sender.prefix(while: { $0 != "@" }))
      let group = chat.hasSuffix("@g.us")
      content.title = group ? names[chat] ?? "WhatsApp" : names[chat] ?? author
      if group { content.subtitle = author }
      let text = m["text"] as? String ?? ""
      let said = [Self.label(m["kind"] as? String ?? ""), text].filter { !$0.isEmpty }
      content.body = said.isEmpty ? "WhatsApp" : said.joined(separator: " · ")
      content.threadIdentifier = "whatsapp:\(state):\(chat)"
      content.categoryIdentifier = category
      let info = ["rid": chat, "host": "whatsapp://" + state]
      guard let data = try? JSONSerialization.data(withJSONObject: info) else { return }
      content.userInfo = ["host": state, "rid": chat, "ejson": String(decoding: data, as: UTF8.self)]
      if Date().timeIntervalSince(lastSound[chat] ?? .distantPast) > 2 { content.sound = .default }
      lastSound[chat] = Date()
      DispatchQueue.main.async {
        guard UIApplication.shared.applicationState != .active else { return }
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: content.threadIdentifier, content: content, trigger: nil))
      }
    default: break
    }
  }
}
