import AVFoundation
import CallKit
import CryptoKit
import PushKit
import UIKit

/**
 * Vibez calls on the system's call screen. The server sends the ring straight to
 * APNs as a VoIP push, which wakes the app even when iOS had ended it.
 *
 * iOS ends an app that takes such a push without reporting a call, so the call is
 * reported first and checked against the server right after.
 *
 * Everything here runs on the main queue: both delegates are given it.
 */
public final class IncomingCalls: NSObject, PKPushRegistryDelegate, CXProviderDelegate {
  public static let shared = IncomingCalls()
  /// Posted with the ring's id once the system shows it.
  public static let shown = Notification.Name("rv-system-ring")
  public var hangUp: (() -> Void)?
  public var mute: ((Bool) -> Void)?

  private struct Call {
    let push: VibezPush?
    var answered = false
    var joined = false
    var muted = false
    var nonce: String?
  }

  private var registry: PKPushRegistry?
  private var calls = [UUID: Call]()
  private var refused: (room: String, at: Date)?
  private var voipToken: String?
  private let controller = CXCallController()
  private lazy var provider: CXProvider = {
    let config = CXProviderConfiguration()
    config.supportsVideo = false
    config.maximumCallGroups = 2
    config.maximumCallsPerCallGroup = 1
    config.supportedHandleTypes = [.generic]
    config.includesCallsInRecents = false
    if Bundle.main.url(forResource: "ringtone", withExtension: "wav") != nil { config.ringtoneSound = "ringtone.wav" }
    let provider = CXProvider(configuration: config)
    provider.setDelegate(self, queue: nil)
    return provider
  }()

  func start() {
    let registry = PKPushRegistry(queue: .main)
    registry.delegate = self
    registry.desiredPushTypes = [.voIP]
    self.registry = registry
  }

  /// PushKit answers a moment after launch, and never on a simulator.
  @MainActor public func registration() async -> [String: Any]? {
    for _ in 0..<20 where voipToken == nil { try? await Task.sleep(nanoseconds: 250_000_000) }
    return voipToken.map { ["token": $0, "sandbox": Self.sandbox] }
  }

  private static let sandbox: Bool = {
    guard let path = Bundle.main.path(forResource: "embedded", ofType: "mobileprovision"),
          let data = FileManager.default.contents(atPath: path) else { return false }
    return String(decoding: data, as: UTF8.self).range(
      of: "<key>aps-environment</key>\\s*<string>development</string>", options: .regularExpression) != nil
  }()

  /// The ring the system shows and nobody answered yet.
  public var ringing: String? { calls.values.first { !$0.answered }?.push?.ring }

  // MARK: The voice engine's side

  /// False when the user already hung up on the system's screen.
  public func join(_ room: String) -> Bool {
    if let refused, refused.room == room {
      self.refused = nil
      if refused.at.timeIntervalSinceNow > -30 { return false }
    }
    if let id = calls.first(where: { $0.value.answered && $0.value.push?.room == room })?.key { calls[id]?.joined = true }
    return true
  }

  public func left(_ room: String) {
    guard let id = calls.first(where: { $0.value.joined && $0.value.push?.room == room })?.key else { return }
    end(id, .remoteEnded)
  }

  public func failed(_ ring: String) {
    let id = Self.identifier(ring)
    if calls[id]?.answered == true { end(id, .failed) }
  }

  public func muted(_ on: Bool) {
    guard let id = calls.first(where: { $0.value.joined })?.key, calls[id]?.muted != on else { return }
    calls[id]?.muted = on
    controller.request(CXTransaction(action: CXSetMutedCallAction(call: id, muted: on))) { _ in }
  }

  // MARK: PushKit

  public func pushRegistry(_ registry: PKPushRegistry, didUpdate credentials: PKPushCredentials, for type: PKPushType) {
    voipToken = credentials.token.map { String(format: "%02x", $0) }.joined()
  }

  public func pushRegistry(_ registry: PKPushRegistry, didInvalidatePushTokenFor type: PKPushType) { voipToken = nil }

  public func pushRegistry(_ registry: PKPushRegistry, didReceiveIncomingPushWith payload: PKPushPayload,
                           for type: PKPushType, completion: @escaping () -> Void) {
    let push = VibezPush(payload.dictionaryPayload)
    let id = push?.ring.map(Self.identifier) ?? UUID()
    let known = calls[id] != nil
    if !known { calls[id] = Call(push: push) }
    provider.reportNewIncomingCall(with: id, update: Self.update("Vibez")) { error in
      DispatchQueue.main.async {
        completion()
        guard !known else { return }
        // Do not disturb, a blocked caller.
        if error != nil { self.calls[id] = nil; return }
        guard let push, let ring = push.ring else { self.end(id, .failed); return }
        NotificationCenter.default.post(name: Self.shown, object: ring)
        self.watch(id, push)
      }
    }
  }

  private static func identifier(_ ring: String) -> UUID {
    let b = Array(SHA256.hash(data: Data(ring.utf8)))
    return UUID(uuid: (b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]))
  }

  private static func update(_ name: String) -> CXCallUpdate {
    let update = CXCallUpdate()
    update.remoteHandle = CXHandle(type: .generic, value: name)
    update.localizedCallerName = name
    update.hasVideo = false
    update.supportsHolding = false
    update.supportsGrouping = false
    update.supportsUngrouping = false
    update.supportsDTMF = false
    return update
  }

  private func end(_ id: UUID, _ reason: CXCallEndedReason) {
    guard let call = calls.removeValue(forKey: id) else { return }
    if let nonce = call.nonce { RingActions.withdraw(nonce) }
    provider.reportCall(with: id, endedAt: nil, reason: reason)
  }

  /// Names the caller, then follows the ring: its end has no push of its own that iOS promises to deliver.
  private func watch(_ id: UUID, _ push: VibezPush) {
    Task { @MainActor in
      let limit = Date(timeIntervalSinceNow: 45)
      var named = false, failures = 0
      while calls[id]?.answered == false {
        do {
          let ring = try await push.ringState()
          guard calls[id]?.answered == false else { return }
          failures = 0
          switch ring.state {
          case "ringing": break
          case "answered": return end(id, .answeredElsewhere)
          case "declined": return end(id, .declinedElsewhere)
          default: return end(id, .unanswered)
          }
          if !named { named = true; provider.reportCall(with: id, updated: Self.update(ring.caller)) }
        } catch {
          failures += 1
          guard calls[id]?.answered == false else { return }
          if failures == 4 { return end(id, .failed) }
        }
        if Date() > limit { return end(id, .unanswered) }
        try? await Task.sleep(nanoseconds: 2_000_000_000)
      }
    }
  }

  // MARK: CallKit

  public func providerDidReset(_ provider: CXProvider) {
    let joined = calls.values.contains { $0.joined }
    calls.removeAll()
    if joined { hangUp?() }
  }

  public func provider(_ provider: CXProvider, perform action: CXAnswerCallAction) {
    let id = action.callUUID
    guard let push = calls[id]?.push, let link = RingActions.link(push, until: Date(timeIntervalSinceNow: 40)) else {
      action.fail()
      return
    }
    calls[id]?.answered = true
    calls[id]?.nonce = link.nonce
    action.fulfill()
    Task { @MainActor in
      // JavaScript may still be starting: the link is given again until it takes it.
      for _ in 0..<20 where RingActions.waits(link.nonce) {
        open(link.url)
        try? await Task.sleep(nanoseconds: 2_000_000_000)
      }
      try? await Task.sleep(nanoseconds: 30_000_000_000)
      if calls[id]?.joined == false { end(id, .failed) }
    }
  }

  @MainActor private func open(_ url: URL) {
    let app = UIApplication.shared
    // Answered on a locked phone, the app has no scene to start JavaScript in.
    let start = Selector(("startWithoutScene"))
    if let delegate = app.delegate as? NSObject, delegate.responds(to: start) { delegate.perform(start) }
    // `UIApplication.open` refuses an app in the background.
    _ = app.delegate?.application?(app, open: url, options: [:])
  }

  public func provider(_ provider: CXProvider, perform action: CXEndCallAction) {
    let call = calls.removeValue(forKey: action.callUUID)
    action.fulfill()
    guard let call, let push = call.push else { return }
    if call.joined { hangUp?(); return }
    if let nonce = call.nonce { RingActions.withdraw(nonce) }
    if call.answered { refused = (push.room, Date()) }
    Task { @MainActor in
      let app = UIApplication.shared
      let task = app.beginBackgroundTask(withName: "rv-voice-decline")
      defer { if task != .invalid { app.endBackgroundTask(task) } }
      try? await push.decline()
    }
  }

  public func provider(_ provider: CXProvider, perform action: CXSetMutedCallAction) {
    if let call = calls[action.callUUID], call.muted != action.isMuted {
      calls[action.callUUID]?.muted = action.isMuted
      if call.joined { mute?(action.isMuted) }
    }
    action.fulfill()
  }
}
