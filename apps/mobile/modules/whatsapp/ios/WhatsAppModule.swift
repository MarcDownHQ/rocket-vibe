import AVFoundation
import ExpoModulesCore
import Foundation
import RVCryptoNative
import Security

private func receiveFrame(_ handle: Int64, _ text: UnsafePointer<CChar>?) {
  guard let text else { return }
  let frame = String(cString: text)
  if frame.hasPrefix(#"{"type":"status""#), let data = try? JSONSerialization.jsonObject(with: Data(frame.utf8)) as? [String: Any] {
    Engines.shared.status(handle, data["state"] as? String == "connected")
  }
  Engines.shared.queue.async { Engines.shared.receive(handle, frame) }
}

// One engine per state across account changes and JS reloads. Commands run off
// the main thread. A frame never blocks a Rust callback waiting for a command.
final class Engines {
  static let shared = Engines()
  let queue = DispatchQueue(label: "rocketvibe.whatsapp")
  private var handles: [String: Int64] = [:]
  private let keys = DeviceStore("whatsapp.v1")
  private let active = NSLock()
  private var runningStates = [String: Int64]()
  private var notifications = [String: WhatsAppNotifications]()
  weak var listener: WhatsAppModule?

  func running() -> [String] {
    active.lock()
    defer { active.unlock() }
    return Array(runningStates.keys)
  }

  func status(_ handle: Int64, _ connected: Bool) {
    active.lock()
    defer { active.unlock() }
    if let state = runningStates.first(where: { $0.value == handle })?.key {
      WhatsAppNotifications.status(state, connected)
    }
  }

  private func publish() {
    active.lock()
    runningStates = handles
    active.unlock()
  }

  func receive(_ handle: Int64, _ frame: String) {
    guard let state = handles.first(where: { $0.value == handle })?.key else { return }
    listener?.sendEvent("frame", ["state": state, "frame": frame])
    notifications[state]?.receive(frame)
  }

  func directory(_ state: String) throws -> URL {
    guard state.utf8.count == 24, state.allSatisfy({ "0123456789abcdef".contains($0) })
    else { throw NativeFailure("whatsapp_invalid_state") }
    return try PrivateFiles.directory("whatsapp").appendingPathComponent(state, isDirectory: true)
  }

  func start(_ state: String, existing: Bool = false) throws {
    guard handles[state] == nil else { return }
    let file = try directory(state).appendingPathComponent("state.bin")
    var key = try keys.read(name: state) ?? Data()
    defer { key.resetBytes(in: 0..<key.count) }
    if key.isEmpty && !existing && !FileManager.default.fileExists(atPath: file.path) {
      key = Data(count: 32)
      let status = key.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, 32, $0.baseAddress!) }
      guard status == errSecSuccess else { throw NativeFailure("whatsapp_key_missing") }
      try keys.write(name: state, value: key)
    }
    guard key.count == 32 else { throw NativeFailure("whatsapp_key_missing") }
    let handle = key.withUnsafeBytes { rvwa_open(file.path, $0.bindMemory(to: UInt8.self).baseAddress, 32, receiveFrame) }
    guard handle > 0 else { throw NativeFailure(handle == -1 ? "whatsapp_busy" : "whatsapp_start_failed") }
    handles[state] = handle
    notifications[state] = WhatsAppNotifications(state)
    publish()
    rvwa_connect(handle)
  }

  @discardableResult
  func handle(_ state: String, _ command: String) -> Bool {
    guard let handle = handles[state], !command.utf8.contains(0) else { return false }
    if rvwa_handle(handle, command) == 1 { return true }
    close(state)
    return false
  }

  private func close(_ state: String) {
    guard let handle = handles.removeValue(forKey: state) else { return }
    notifications.removeValue(forKey: state)
    publish()
    WhatsAppNotifications.status(state, false)
    rvwa_close(handle)
  }

  func stop(_ state: String) {
    handle(state, #"{"type":"stop"}"#)
    close(state)
  }

  func forget(_ state: String) throws {
    let dir = try directory(state)
    stop(state)
    WhatsAppDelegate.background(state, false)
    if FileManager.default.fileExists(atPath: dir.path) { try FileManager.default.removeItem(at: dir) }
    try keys.delete(state)
    WhatsAppNotifications.clear(state)
  }
}

public final class WhatsAppModule: Module {
  public func definition() -> ModuleDefinition {
    Name("WhatsApp")
    Events("frame")
    OnCreate { Engines.shared.queue.async { Engines.shared.listener = self } }
    Function("newState") { UUID().uuidString.replacingOccurrences(of: "-", with: "").prefix(24).lowercased() }
    Function("running") { Engines.shared.running() }
    AsyncFunction("start") { (state: String) in try Engines.shared.start(state) }.runOnQueue(Engines.shared.queue)
    AsyncFunction("handle") { (state: String, command: String) in
      Engines.shared.handle(state, command)
    }.runOnQueue(Engines.shared.queue)
    AsyncFunction("stop") { (state: String) in Engines.shared.stop(state) }.runOnQueue(Engines.shared.queue)
    AsyncFunction("forget") { (state: String) in try Engines.shared.forget(state) }.runOnQueue(Engines.shared.queue)
    Function("background") { (state: String) in WhatsAppDelegate.enabled.contains(state) }
    AsyncFunction("setBackground") { (state: String, enabled: Bool) in
      _ = try Engines.shared.directory(state)
      WhatsAppDelegate.background(state, enabled)
    }.runOnQueue(Engines.shared.queue)
    AsyncFunction("licenses") { () -> String? in
      guard let url = Bundle.main.url(forResource: "rv-whatsapp-licenses", withExtension: "txt") else { return nil }
      return try? String(contentsOf: url, encoding: .utf8)
    }
    AsyncFunction("toVoiceNote") { (input: String, output: String) -> Bool in
      (try? voiceNote(input, output)) ?? false
    }
  }
}

private func voiceNote(_ input: String, _ output: String) throws -> Bool {
  let source = try AVAudioFile(forReading: PrivateFiles.local(input))
  let target = try PrivateFiles.local(output)
  let format = source.processingFormat
  let frames = Double(source.length) * 48000 / format.sampleRate
  guard frames > 0, frames <= 48000 * 3600,
        let mono = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 48000, channels: 1, interleaved: false),
        let converter = AVAudioConverter(from: format, to: mono),
        let chunk = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 8192),
        let buffer = AVAudioPCMBuffer(pcmFormat: mono, frameCapacity: AVAudioFrameCount(frames.rounded(.up)) + 4096)
  else { return false }
  var error: NSError?
  var failed = false
  let status = converter.convert(to: buffer, error: &error) { requested, flag in
    // AVAudioFile can throw nilError on a read past EOF, including when
    // AVAudioConverter asks for more input to flush its final resampled frames.
    let remaining = source.length - source.framePosition
    guard remaining > 0 else { flag.pointee = .endOfStream; return nil }
    let count = min(requested, chunk.frameCapacity, AVAudioFrameCount(clamping: remaining))
    do { try source.read(into: chunk, frameCount: count) }
    catch { failed = true; flag.pointee = .endOfStream; return nil }
    flag.pointee = chunk.frameLength > 0 ? .haveData : .endOfStream
    return chunk.frameLength > 0 ? chunk : nil
  }
  guard status != .error, !failed, let samples = buffer.int16ChannelData?[0] else { return false }
  let temp = target.deletingLastPathComponent().appendingPathComponent(UUID().uuidString)
  defer { try? FileManager.default.removeItem(at: temp) }
  return rv_voice_note(samples, Int(buffer.frameLength), temp.path) && rename(temp.path, target.path) == 0
}
