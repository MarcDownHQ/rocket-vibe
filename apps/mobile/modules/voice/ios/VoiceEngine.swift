import AVFoundation
import LiveKitClient
import NotificationReply
import RVCryptoNative
import UserNotifications

func limitedInput(_ value: Float) -> Float {
  let excess = abs(value) - 28000
  guard excess > 0 else { return value }
  let peak = 28000 + 4767 * excess / (4767 + excess)
  return value < 0 ? -peak : peak
}

final class VoiceProcessor: NSObject, AudioCustomProcessingDelegate {
  private let denoiser = rv_noise_open()
  private var frame = [Int16](repeating: 0, count: 480)
  private let lock = NSLock()
  private var gain: Float = 1
  private var suppress = true
  private var voice = true
  private var sound: SharedSound?
  private var peak: Float = 0

  deinit { rv_noise_close(denoiser) }
  func configure(gain: Float? = nil, suppress: Bool? = nil) {
    lock.lock()
    defer { lock.unlock() }
    if let gain { self.gain = gain }
    if let suppress { self.suppress = suppress }
  }
  func carry(_ sound: SharedSound?, voice: Bool) {
    lock.lock()
    defer { lock.unlock() }
    self.sound = sound
    self.voice = voice
  }
  func level() -> Float {
    lock.lock()
    defer { peak = 0; lock.unlock() }
    return peak
  }
  func audioProcessingInitialize(sampleRate: Int, channels: Int) {}
  func audioProcessingRelease() {}
  func audioProcessingProcess(audioBuffer: LKAudioBuffer) {
    process(audioBuffer.frames, audioBuffer.channels, audioBuffer.rawBuffer(forChannel:))
  }
  func process(_ frames: Int, _ channels: Int, _ samplesFor: (Int) -> UnsafeMutablePointer<Float>) {
    lock.lock()
    let scale = gain
    let filter = suppress && frames == 480 && channels == 1
    let voice = voice, sound = frames == 480 ? sound : nil
    lock.unlock()
    var maximum: Float = 0
    for channel in 0..<channels {
      let samples = samplesFor(channel)
      if filter {
        for i in frame.indices { frame[i] = Int16(max(-32768, min(32767, samples[i]))) }
        _ = rv_noise_apply(denoiser, &frame)
      }
      for i in 0..<frames {
        samples[i] = voice ? limitedInput((filter ? Float(frame[i]) : samples[i]) * scale) : 0
        maximum = max(maximum, abs(samples[i]))
      }
      if channel == 0 { sound?.mix(into: samples, frames) }
    }
    lock.lock()
    peak = max(peak, maximum / 32768)
    lock.unlock()
  }
}

// Opening an audio route can block in Core Audio. Keep player operations in
// order without making call controls or the UI wait for the output device.
private final class CallSounds {
  private let queue = DispatchQueue(label: "rocketvibe.voice.sounds")
  private var sounds: [String: AVAudioPlayer] = [:]

  func play(_ name: String, _ on: Bool, _ loop: Bool) {
    queue.async {
      self.sounds.removeValue(forKey: name)?.stop()
      guard on, let url = Bundle.main.url(forResource: name, withExtension: "wav"),
            let player = try? AVAudioPlayer(contentsOf: url) else { return }
      player.numberOfLoops = loop ? -1 : 0
      player.volume = loop ? 1 : 0.6
      self.sounds[name] = player
      player.play()
    }
  }

  func stopAll() {
    queue.async {
      self.sounds.values.forEach { $0.stop() }
      self.sounds.removeAll()
    }
  }
}

@MainActor
final class VoiceEngine {
  typealias Emit = (String, Fields) -> Void
  private let emit: Emit
  private let snapshots: Snapshots
  private var room: Room?
  private var key: BaseKeyProvider?
  private var roomID: String?
  private var muted = false
  private var deaf = false
  private var volumes: [String: Double] = [:]
  private var master = 1.0
  private var inputGain = 1.0
  private var suppress = true
  private var height = 720
  private var fps = 15
  private var ticker: Timer?
  private let sounds = CallSounds()
  private var held: String?
  private var hangUp: NSObjectProtocol?
  private var previousMembers: Int?
  private var monitor: AVAudioEngine?
  private var monitorAttempted = false
  private let processor = VoiceProcessor()
  private let session = AVAudioSession.sharedInstance()
  private var generation = UUID()
  private var wasConnected = false
  private(set) var peer: PeerCall?
  private var socket: PCMCall?
  private var pictures: PCMVideo?
  private var consent: Task<Void, Error>?
  private var shared: LocalTrackPublication?
  private var screenSound = false
  private var members = [Fields]()
  private var interruption: NSObjectProtocol?

  init(snapshots: Snapshots, emit: @escaping Emit) {
    self.snapshots = snapshots
    self.emit = emit
    hangUp = NotificationCenter.default.addObserver(forName: Notification.Name("rv-hang-up"), object: nil, queue: .main) { [weak self] note in
      guard let id = note.object as? String else { return }
      Task { @MainActor in
        guard let self, self.held == id else { return }
        self.emit("hangUp", [:])
        self.release()
      }
    }
    IncomingCalls.shared.hangUp = { [weak self] in Task { @MainActor in await self?.disconnect("client_initiated") } }
    IncomingCalls.shared.mute = { [weak self] on in Task { @MainActor in try? await self?.microphone(!on) } }
    interruption = NotificationCenter.default.addObserver(forName: AVAudioSession.interruptionNotification, object: session, queue: .main) { [weak self] note in
      guard note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt == AVAudioSession.InterruptionType.began.rawValue else { return }
      Task { @MainActor in
        guard let self, self.roomID != nil else { return }
        try? await self.microphone(false)
      }
    }
  }

  deinit {
    if let hangUp { NotificationCenter.default.removeObserver(hangUp) }
    if let interruption { NotificationCenter.default.removeObserver(interruption) }
  }

  func activate() throws {
    var options: AVAudioSession.CategoryOptions = [.allowBluetooth, .defaultToSpeaker]
    // Without it, a video started in the shared app interrupts the call.
    if screenSound { options.insert(.mixWithOthers) }
    AudioManager.shared.sessionConfiguration = screenSound
      ? AudioSessionConfiguration(category: .playAndRecord, categoryOptions: options, mode: .voiceChat) : nil
    try session.setCategory(.playAndRecord, mode: .voiceChat, options: options)
    try session.setActive(true)
  }
  func hold(_ title: String) throws {
    release()
    try activate()
    let content = UNMutableNotificationContent()
    content.title = title
    content.body = Locale.preferredLanguages.first?.hasPrefix("fr") == true ? "Appel en cours" : "Call in progress"
    content.categoryIdentifier = "rv-held"
    let id = UUID().uuidString
    held = id
    UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: id, content: content, trigger: nil))
  }

  func release() {
    if let held {
      let center = UNUserNotificationCenter.current()
      center.removePendingNotificationRequests(withIdentifiers: [held])
      center.removeDeliveredNotifications(withIdentifiers: [held])
      self.held = nil
    }
    if roomID == nil { try? session.setActive(false, options: .notifyOthersOnDeactivation) }
  }

  private func begin(_ id: String, mic: Bool) async throws {
    await disconnect()
    guard IncomingCalls.shared.join(id) else { throw NativeFailure("call_closed") }
    try activate()
    roomID = id
    muted = !mic
    deaf = false
    wasConnected = false
    publish(["state": "connecting", "room": id, "participants": [], "microphone": mic])
    ticker = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { [weak self] _ in
      Task { @MainActor in self?.tick() }
    }
  }

  func connect(_ options: Fields) async throws {
    guard let id = options["room"] as? String, let url = options["url"] as? String, let token = options["token"] as? String else {
      throw NativeFailure("voice_invalid_grant")
    }
    let mic = options["microphone"] as? Bool ?? false
    try await begin(id, mic: mic)
    let epoch = generation
    do {
      if let secret = options["e2eeKey"] as? String {
        guard !secret.isEmpty else { throw NativeFailure("voice_key_unavailable") }
        key = BaseKeyProvider(isSharedKey: true, sharedKey: secret)
      }
      let options = RoomOptions(e2eeOptions: key.map { E2EEOptions(keyProvider: $0) })
      let live = Room(roomOptions: options)
      room = live
      AudioManager.shared.capturePostProcessingDelegate = processor
      try await live.connect(url: url, token: token)
      guard room === live else { await live.disconnect(); return }
      if mic { try await updateMic(true) }
      tick()
    } catch {
      if generation == epoch { await disconnect("connect_failed") }
      throw error
    }
  }

  func rotate(_ secret: String) throws {
    guard let key, !secret.isEmpty else { throw NativeFailure("voice_key_unavailable") }
    key.setKey(key: secret)
  }

  private func makePeer() -> PeerCall {
    let epoch = generation
    let call = PeerCall(emit: emit) { [weak self] reason in
      guard let self, self.generation == epoch else { return }
      Task { @MainActor in if self.generation == epoch { await self.disconnect(reason) } }
    }
    peer = call
    call.processor.configure(gain: Float(inputGain), suppress: suppress)
    call.gains(master, volumes)
    return call
  }

  func call(_ id: String, _ config: Fields) async -> Bool {
    do {
      try await begin(id, mic: true)
      let call = makePeer()
      if await call.start(config) { return peer === call }
      if peer === call { await disconnect("connect_failed") }
    } catch { await disconnect("connect_failed") }
    return false
  }

  func external(_ id: String, _ identity: String, _ answering: Bool, _ video: Bool, _ media: Fields) async -> Bool {
    if let replacing = media["replacing"] as? String, !answering || roomID != replacing { return false }
    do {
      try await begin(id, mic: true)
      let call = makePeer()
      try await call.external(identity, answering, video, media)
      return peer === call
    } catch { await disconnect("connect_failed"); return false }
  }

  func pcm(_ id: String, _ address: String) async -> Bool {
    do {
      try await begin(id, mic: true)
      let epoch = generation
      let call = try PCMCall(address) { [weak self] in
        Task { @MainActor in
          guard let self, self.generation == epoch else { return }
          await self.disconnect("ended")
        }
      }
      socket = call
      call.input(Float(inputGain))
      call.gain(master)
      try call.start()
      pictures = PCMVideo(port: call.port, token: call.token) { [weak self] in self?.emit("videoDeclined", [:]) }
      pictures?.start()
      return true
    } catch { await disconnect("connect_failed"); return false }
  }

  func roster(_ items: [Fields]) { members = items; peer?.roster = items }

  func disconnect(_ reason: String? = nil) async {
    generation = UUID()
    ticker?.invalidate()
    ticker = nil
    sounds.stopAll()
    watchMute(false)
    previousMembers = nil
    consent = nil
    shared = nil
    screenSound = false
    ScreenShare.shared.ended = nil
    ScreenShare.shared.stop()
    processor.carry(nil, voice: true)
    AudioManager.shared.sessionConfiguration = nil
    guard roomID != nil else { release(); return }
    if wasConnected { cue("leave") }
    if let roomID { IncomingCalls.shared.left(roomID) }
    let live = room
    room = nil
    roomID = nil
    key = nil
    peer?.close()
    peer = nil
    pictures?.stop()
    pictures = nil
    socket?.stop()
    socket = nil
    members = []
    VoiceVideoView.clear()
    if live != nil { AudioManager.shared.capturePostProcessingDelegate = nil }
    publish(["state": "disconnected", "reason": reason as Any? ?? NSNull(), "participants": []])
    await live?.disconnect()
    release()
  }

  func microphone(_ on: Bool) async throws {
    try await updateMic(on && !deaf)
    if muted == on { cue(on ? "unmute" : "mute") }
    muted = !on
    IncomingCalls.shared.muted(!on)
  }
  private func updateMic(_ on: Bool) async throws {
    watchMute(false)
    let sound = screenSound ? ScreenShare.shared.sound : nil
    processor.carry(sound, voice: on)
    peer?.processor.carry(sound, voice: on)
    if let room { _ = try await room.localParticipant.setMicrophone(enabled: on || screenSound) }
    peer?.mic(on, carrying: screenSound)
    socket?.mic(on)
  }
  func deafen(_ on: Bool) async throws {
    try await updateMic(!muted && !on)
    if deaf != on { cue(on ? "mute" : "unmute") }
    deaf = on
    try? await room?.localParticipant.set(attributes: ["rv.deafened": on ? "1" : "0"])
    adjust()
  }

  func video(screen: Bool, _ on: Bool) async throws {
    guard screen else {
      if let pictures { return try await pictures.video(false, on) }
      if let peer { return try await peer.video(false, on, height, fps) }
      guard let room else { throw NativeFailure("voice_video_unavailable") }
      _ = try await room.localParticipant.setCamera(enabled: on)
      return
    }
    guard on else {
      if consent != nil { ScreenShare.shared.stop() }
      consent = nil
      try await carryScreen(false)
      return try await share(false)
    }
    if let consent {
      ScreenShare.shared.present()
      return try await consent.value
    }
    let epoch = generation
    ScreenShare.shared.ended = { [weak self] in
      Task { @MainActor in
        guard let self, self.generation == epoch else { return }
        try? await self.video(screen: true, false)
      }
    }
    let asking = Task { @MainActor in try await self.share(true) }
    consent = asking
    defer { if generation == epoch { consent = nil } }
    try await asking.value
    guard generation == epoch else { throw NativeFailure("call_closed") }
    try? await carryScreen(true)
  }

  private func share(_ on: Bool) async throws {
    if let pictures { return try await pictures.video(true, on) }
    if let peer { return try await peer.video(true, on, height, fps) }
    guard let room else { throw NativeFailure("voice_video_unavailable") }
    guard on else {
      ScreenShare.shared.stop()
      if let shared { self.shared = nil; try await room.localParticipant.unpublish(publication: shared) }
      return
    }
    guard shared == nil else { return }
    let options = BufferCaptureOptions(dimensions: Dimensions(width: Int32(height * 16 / 9), height: Int32(height)), fps: fps)
    let track = LocalVideoTrack.createBufferTrack(source: .screenShareVideo, options: options)
    guard let capturer = track.capturer as? BufferCapturer else { throw NativeFailure("screen_unavailable") }
    try await ScreenShare.shared.start(height, fps) { capturer.capture($0) }
    do {
      let publication = try await room.localParticipant.publish(videoTrack: track)
      guard self.room === room else { throw NativeFailure("call_closed") }
      shared = publication
    } catch {
      ScreenShare.shared.stop()
      throw error
    }
  }

  // WhatsApp's audio engine takes the microphone alone.
  private func carryScreen(_ on: Bool) async throws {
    guard screenSound != on, !on || socket == nil && session.recordPermission == .granted else { return }
    screenSound = on
    try activate()
    try await updateMic(!muted && !deaf)
  }
  func quality(_ h: Int, _ rate: Int) { height = max(180, min(h, 2160)); fps = max(1, min(rate, 60)) }
  func person(_ id: String, _ value: Double) { volumes[id] = max(0, min(value, 2)); adjust() }
  func output(_ value: Double) { master = max(0, min(value, 2)); adjust() }
  func input(_ value: Double) {
    inputGain = max(0, min(value, 2))
    processor.configure(gain: Float(inputGain))
    peer?.processor.configure(gain: Float(inputGain))
    socket?.input(Float(inputGain))
  }
  func noise(_ on: Bool) {
    suppress = on
    processor.configure(suppress: on)
    peer?.processor.configure(suppress: on)
  }
  private func adjust() {
    let gain = deaf ? 0 : master
    peer?.gains(gain, volumes)
    socket?.gain(gain * (volumes[members.first?["id"] as? String ?? ""] ?? 1))
    guard let room else { return }
    for member in room.remoteParticipants.values {
      let volume = gain * (volumes[member.identity?.stringValue ?? ""] ?? 1)
      for publication in member.audioTracks {
        if let track = publication.track as? RemoteAudioTrack, abs(track.volume - volume) > 0.001 { track.volume = volume }
      }
    }
  }

  private func routeName(_ port: AVAudioSession.Port) -> String {
    switch port {
    case .bluetoothA2DP, .bluetoothHFP, .bluetoothLE: return "bluetooth"
    case .builtInSpeaker: return "speaker"
    case .builtInMic, .builtInReceiver: return "earpiece"
    default: return "wired"
    }
  }
  func route(_ name: String) throws {
    let input = session.availableInputs?.first { routeName($0.portType) == name }
    AudioManager.shared.isSpeakerOutputPreferred = name == "speaker"
    try session.setPreferredInput(input)
    try session.overrideOutputAudioPort(name == "speaker" ? .speaker : .none)
  }

  func sound(_ name: String, _ on: Bool, loop: Bool = true) {
    sounds.play(name, on, loop)
  }

  func cue(_ name: String) { sound("cue-" + name, true, loop: false) }

  // Local-only speech reminder. This tap has no connection to the uplink.
  private func watchMute(_ active: Bool) {
    if !active {
      monitor?.inputNode.removeTap(onBus: 0)
      monitor?.stop()
      monitor = nil
      monitorAttempted = false
      return
    }
    guard !monitorAttempted, session.recordPermission == .granted else { return }
    monitorAttempted = true
    let engine = AVAudioEngine()
    let input = engine.inputNode
    let format = input.outputFormat(forBus: 0)
    guard format.sampleRate > 0, format.channelCount > 0 else { return }
    let detector = SpeechReminder()
    input.installTap(onBus: 0, bufferSize: 1024, format: format) { [weak self] buffer, _ in
      guard detector.warn(buffer) else { return }
      Task { @MainActor in
        guard let self, self.muted, !self.deaf, self.monitor != nil else { return }
        self.emit("mutedSpeech", [:])
      }
    }
    do { try engine.start(); monitor = engine }
    catch { input.removeTap(onBus: 0) }
  }
  func dismiss(_ id: String) {
    sound("ringtone", false)
    let center = UNUserNotificationCenter.current()
    center.getDeliveredNotifications { list in
      UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: list.filter { item in
        item.request.identifier == id || item.request.content.userInfo["rvRing"] as? String == id
      }.map { $0.request.identifier })
    }
  }

  private func publish(_ value: Fields) {
    guard !(snapshots.read() as NSDictionary).isEqual(to: value) else { return }
    snapshots.write(value)
    emit("change", value)
  }

  private func tick() {
    guard let id = roomID else { return }
    var state = "connecting"
    var participants = [Fields]()
    var camera = false
    var screen = false
    var level: Float = 0
    if let room {
      switch room.connectionState {
      case .connected: wasConnected = true; state = "connected"
      case .reconnecting: state = "reconnecting"
      case .disconnected where wasConnected:
        Task { @MainActor in if self.room === room { await self.disconnect("disconnected") } }
        return
      default: break
      }
      adjust()
      let all: [Participant] = [room.localParticipant] + Array(room.remoteParticipants.values)
      for p in all {
        let local = p === room.localParticipant
        let identity = p.identity?.stringValue ?? ""
        if local { camera = p.isCameraEnabled(); screen = p.isScreenShareEnabled() }
        participants.append(["identity": identity, "name": p.name ?? "", "local": local, "speaking": p.isSpeaking,
          "level": p.audioLevel, "muted": local ? muted || deaf : !p.isMicrophoneEnabled(), "deafened": local ? deaf : p.attributes["rv.deafened"] == "1",
          "camera": p.isCameraEnabled(), "screen": p.isScreenShareEnabled()])
      }
      watchMute(state == "connected" && muted && !deaf && !screenSound)
      if state == "connected" && previousMembers != all.count {
        cue((previousMembers ?? 0) > all.count ? "leave" : "join")
        previousMembers = all.count
      }
      VoiceVideoView.render(all)
      level = processor.level()
    } else if let peer {
      state = peer.state
      camera = peer.camera
      screen = peer.screen
      level = peer.processor.level()
      participants = peer.members(!muted && !deaf, deaf, level)
      peer.render()
    } else if let socket {
      state = socket.connected ? "connected" : "connecting"
      level = socket.level
      screen = pictures?.screen == true
      camera = pictures?.camera == true
      pictures?.render(members.first?["id"] as? String)
      participants = [["identity":"me","local":true,"camera":camera,"screen":screen,"muted":muted || deaf,"deafened":deaf,"speaking":level > 0.05,"level":level]]
      participants += members.map { ["identity": $0["id"] ?? "", "name": $0["name"] ?? "", "muted": $0["muted"] ?? false,
                                     "local":false,"deafened":false,"speaking":false,"level":0,"camera":pictures?.showing($0["id"] as? String ?? "") == true] }
    }
    emit("level", ["level": level])
    let output = session.currentRoute.outputs.first.map { routeName($0.portType) } ?? "speaker"
    let inputs = session.availableInputs?.map { routeName($0.portType) } ?? []
    publish(["state":state, "room":id, "microphone":!muted && !deaf, "deafened":deaf, "encrypted":key != nil,
             "camera":camera, "sharing":screen, "canCamera":peer?.canCamera ?? (room != nil || pictures?.ready == true),
             "canScreen":peer?.canScreen ?? (room != nil || pictures?.ready == true), "route":output, "routes":Set(inputs + ["speaker", output]).sorted(),
             "participants":participants])
  }
}

private final class SpeechReminder {
  private var began: TimeInterval?
  private var last = -Double.infinity
  private var warned = false

  func warn(_ buffer: AVAudioPCMBuffer) -> Bool {
    guard let samples = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return false }
    var energy: Float = 0
    for i in 0..<Int(buffer.frameLength) { energy += samples[i] * samples[i] }
    guard energy / Float(buffer.frameLength) > 0.00001 else {
      began = nil
      warned = false
      return false
    }
    let now = ProcessInfo.processInfo.systemUptime
    if began == nil { began = now }
    guard !warned, let began, now - began >= 0.6, now - last >= 10 else { return false }
    last = now
    warned = true
    return true
  }
}
