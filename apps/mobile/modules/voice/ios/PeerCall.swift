import AVFoundation
import LiveKitWebRTC
import RVCryptoNative

private final class PeerProcessor: NSObject, LKRTCAudioCustomProcessingDelegate {
  let audio = VoiceProcessor()
  func audioProcessingInitialize(sampleRate: Int, channels: Int) {}
  func audioProcessingRelease() {}
  func audioProcessingProcess(audioBuffer: LKRTCAudioBuffer) {
    audio.process(audioBuffer.frames, audioBuffer.channels, audioBuffer.rawBuffer(forChannel:))
  }
}

@MainActor
final class PeerCall: NSObject, LKRTCPeerConnectionDelegate, LKRTCDataChannelDelegate {
  private static let processing = LKRTCDefaultAudioProcessingModule()
  private let captureProcessor = PeerProcessor()
  var processor: VoiceProcessor { captureProcessor.audio }
  static let factory: LKRTCPeerConnectionFactory = {
    RTCInitializeSSL()
    return LKRTCPeerConnectionFactory(bypassVoiceProcessing: false,
                                       encoderFactory: LKRTCDefaultVideoEncoderFactory(),
                                       decoderFactory: LKRTCDefaultVideoDecoderFactory(),
                                       audioProcessingModule: processing)
  }()
  private let emit: VoiceEngine.Emit
  private let ended: (String) -> Void
  private var poll: Task<Void, Never>?
  private var handle: Int64 = 0
  private var closed = false
  private var connection: LKRTCPeerConnection?
  private var share: LKRTCPeerConnection?
  private var shareID = ""
  private var shareICE = [Fields]()
  private var audio: LKRTCAudioTrack?
  /// The connection a new one takes over from, kept until that one connects.
  private var retired: LKRTCPeerConnection?
  private var retiredAudio: LKRTCAudioTrack?
  private var retiredVideos = Set<String>()
  private var channel: LKRTCDataChannel?
  private var queued = [LKRTCDataBuffer]()
  private var config: Fields = [:]
  private var ice = [Fields]()
  private var remote = [String: (String, LKRTCVideoTrack)]()
  private var audioTracks = [String: LKRTCAudioTrack]()
  private var mapping = [String: (String, Bool)]()
  private var tracks = [Bool: LKRTCVideoTrack]()
  private var senders = [Bool: LKRTCRtpSender]()
  private let capture = VideoCapture()
  /// What the media server of the current connection takes of this side's screen, and what its sender was last held to.
  private var ceiling = Ceiling()
  private var held = (Ceiling(), 1.0)
  private var levels = [String: Double]()
  private var micOn = true
  private var micCarries = false
  private var pendingOffer = false
  private var master = 1.0
  private var volume = [String: Double]()
  private var local = "me"
  private let constraints = LKRTCMediaConstraints(mandatoryConstraints: nil, optionalConstraints: nil)
  var roster = [Fields]()
  private(set) var state = "connecting"
  private(set) var canCamera = false
  private(set) var canScreen = false
  var camera: Bool { tracks[false] != nil }
  var screen: Bool { tracks[true] != nil }

  init(emit: @escaping VoiceEngine.Emit, ended: @escaping (String) -> Void) {
    self.emit = emit
    self.ended = ended
    super.init()
    Self.processing.capturePostProcessingDelegate = captureProcessor
  }

  private func command(_ name: String, _ a: String = "", _ b: String = "") {
    if handle > 0 { rv_call_command(handle, name, a, b) }
  }

  func start(_ request: Fields) async -> Bool {
    guard let data = try? JSONSerialization.data(withJSONObject: request) else { return false }
    let input = String(decoding: data, as: UTF8.self)
    let id = await Task.detached { rv_call_open(input) }.value
    guard id > 0 else { return false }
    if closed { rv_call_command(id, "leave", "", ""); return false }
    handle = id
    poll = Task.detached { [weak self] in
      while !Task.isCancelled {
        guard let message = rv_call_poll(id) else { continue }
        let data = Data(bytes: message, count: strlen(message))
        rv_free(message)
        await self?.receive(data)
      }
    }
    return true
  }

  private func receive(_ data: Data) async {
    guard !closed, let event = try? JSONSerialization.jsonObject(with: data) as? Fields else { return }
    let sdp = event["sdp"] as? String ?? ""
    do {
      switch event["type"] as? String {
      case "local":
        config = event
        local = event["id"] as? String ?? "me"
        canCamera = event["canCamera"] as? Bool ?? false
        canScreen = event["canScreen"] as? Bool ?? false
      case "share":
        if let message = event["event"] as? Fields {
          do { try await shareEvent(message) } catch { failShare() }
        }
      case "ice": ice = event["servers"] as? [Fields] ?? []
      case "offer": command("answer", try await offer(sdp))
      case "offerWanted":
        config.merge(event) { _, value in value }
        try await localOffer()
      case "answer": try await answer(sdp)
      case "candidate":
        guard let line = event["line"] as? String, let pc = connection else { return }
        try await pc.add(LKRTCIceCandidate(sdp: line, sdpMLineIndex: 0, sdpMid: event["mid"] as? String))
      case "roster": roster = event["members"] as? [Fields] ?? []
      case "levels":
        for item in event["levels"] as? [Fields] ?? [] {
          if let id = item["id"] as? String { levels[id] = item["level"] as? Double }
        }
      case "videos": videos(event["videos"] as? [Fields] ?? [])
      case "named": mapVideo(event)
      case "data": send(Data((event["text"] as? String ?? "").utf8), binary: false)
      case "media_ended": dropConnection()
      case "over", "ended", "gone", "error": ended(event["reason"] as? String ?? "ended")
      default: break
      }
    } catch { ended("signalling_failed") }
  }

  func external(_ identity: String, _ answering: Bool, _ video: Bool, _ media: Fields) async throws {
    local = identity
    canCamera = video
    canScreen = video
    config = media
    if let raw = media["iceServers"] as? String {
      ice = (try? JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [Fields]) ?? []
    }
    if !answering { try await localOffer() }
  }

  private func peer() throws -> LKRTCPeerConnection {
    if let connection { return connection }
    guard !closed else { throw NativeFailure("call_closed") }
    let options = configuration(ice, relay: config["relayOnly"] as? Bool == true)
    guard let pc = Self.factory.peerConnection(with: options, constraints: constraints, delegate: self) else {
      throw NativeFailure("webrtc_unavailable")
    }
    connection = pc
    let mic = Self.factory.audioTrack(with: Self.factory.audioSource(with: nil), trackId: UUID().uuidString)
    mic.isEnabled = micOn || micCarries
    audio = mic
    _ = pc.add(mic, streamIds: [local])
    if let label = config["dataChannel"] as? String, !label.isEmpty {
      let settings = LKRTCDataChannelConfiguration()
      settings.protocol = config["dataProtocol"] as? String ?? ""
      channel = pc.dataChannel(forLabel: label, configuration: settings)
      channel?.delegate = self
    }
    let upfront = config["videoUpFront"] as? Bool == true || config["offersLocalSections"] as? Bool == true
    let baseline = config["receiveVideo"] as? Bool == true ? 1 : 0
    let count = max(upfront ? 2 : baseline, min(config["receiveVideos"] as? Int ?? 0, 64))
    for index in 0..<count {
      let spec = LKRTCRtpTransceiverInit()
      let publish = upfront && index < 2
      spec.direction = publish ? .sendRecv : .recvOnly
      if publish { spec.streamIds = [stream(index == 1)] }
      let section = pc.addTransceiver(of: .video, init: spec)
      if publish { senders[index == 1] = section?.sender }
    }
    for (screen, track) in tracks {
      if let sender = senders[screen] { sender.track = track }
      else { senders[screen] = pc.add(track, streamIds: [stream(screen)]) }
    }
    return pc
  }

  private func retire() {
    guard let old = connection else { return }
    retired?.close()
    retired = old
    retiredAudio = audio
    retiredVideos.formUnion(remote.keys)
    connection = nil
    channel?.close()
    channel = nil
    queued.removeAll()
    senders.removeAll()
    (ceiling, held) = (Ceiling(), (Ceiling(), 1))
    pendingOffer = false
  }

  private func settle() {
    retired?.close()
    retired = nil
    retiredAudio = nil
    retiredVideos.forEach { remote.removeValue(forKey: $0) }
    retiredVideos.removeAll()
  }

  private func configuration(_ ice: [Fields], relay: Bool) -> LKRTCConfiguration {
    let options = LKRTCConfiguration()
    options.sdpSemantics = .unifiedPlan
    options.continualGatheringPolicy = .gatherContinually
    options.iceServers = ice.compactMap { server in
      guard let urls = server["urls"] as? [String], !urls.isEmpty else { return nil }
      return LKRTCIceServer(urlStrings: urls, username: server["username"] as? String, credential: server["credential"] as? String)
    }
    if relay { options.iceTransportPolicy = .relay }
    return options
  }

  // Chime negotiates its screen on a second connection. Its failure only
  // tears down that connection, leaving the meeting audio intact.
  private func shareEvent(_ message: Fields) async throws {
    guard let track = tracks[true], config["screenApart"] as? Bool == true else { return }
    switch message["type"] as? String {
    case "local": shareID = message["id"] as? String ?? local + "#content"
    case "ice": shareICE = message["servers"] as? [Fields] ?? []
    case "offerWanted":
      let options = configuration(shareICE, relay: message["relayOnly"] as? Bool == true)
      if share == nil {
        guard let pc = Self.factory.peerConnection(with: options, constraints: constraints, delegate: self)
        else { throw NativeFailure("webrtc_unavailable") }
        share = pc
        let silent = Self.factory.audioTrack(with: Self.factory.audioSource(with: nil), trackId: shareID + "-a0")
        silent.isEnabled = false
        _ = pc.add(silent, streamIds: [shareID])
        let spec = LKRTCRtpTransceiverInit()
        spec.direction = .sendRecv
        spec.streamIds = [shareID]
        guard pc.addTransceiver(with: track, init: spec) != nil else { throw NativeFailure("screen_unavailable") }
      }
      guard let pc = share else { return }
      let sdp = try await localSDP(pc, pc.offer(for: constraints))
      if pc === share { command("shareOffer", sdp) }
    case "answer":
      guard let sdp = message["sdp"] as? String else { return failShare() }
      try await share?.setRemoteDescription(LKRTCSessionDescription(type: .answer, sdp: sdp))
    case "ended", "over": failShare()
    default: break
    }
  }

  private func closeShare() {
    share?.close()
    share = nil
    shareICE = []
    command("share", "0")
  }

  private func failShare() {
    guard screen else { return }
    closeShare()
    stopVideo(true)
    emit("screenUnavailable", [:])
  }

  private func stream(_ screen: Bool) -> String {
    config[screen ? "screenStream" : "cameraStream"] as? String ?? local + (screen ? "-screen" : "-camera")
  }

  private func localSDP(_ pc: LKRTCPeerConnection, _ description: LKRTCSessionDescription) async throws -> String {
    try await pc.setLocalDescription(description)
    // External offers and Mattermost carry gathered candidates in the SDP.
    for _ in 0..<80 where pc.iceGatheringState != .complete {
      try await Task.sleep(nanoseconds: 50_000_000)
      guard !closed, pc === connection || pc === share else { throw NativeFailure("call_closed") }
    }
    return pc.localDescription?.sdp ?? description.sdp
  }

  private func localOffer(fresh: Bool = false) async throws {
    let pc = try peer()
    guard pc.signalingState == .stable else { pendingOffer = true; return }
    let sdp = try await localSDP(pc, pc.offer(for: constraints))
    if handle == 0 { emit("localOffer", ["sdp": sdp, "fresh": fresh]) } else { command("offer", sdp) }
  }

  func offerAgain() async throws {
    pendingOffer = false
    try await rollback()
    try await localOffer()
  }

  func newOffer() async throws {
    config["dataChannel"] = ""
    retire()
    try await localOffer(fresh: true)
  }

  func offer(_ sdp: String, fresh: Bool = false, channel label: String? = nil) async throws -> String {
    if fresh {
      config["dataChannel"] = label ?? ""
      retire()
    }
    let pc = try peer()
    if pc.signalingState == .haveLocalOffer {
      try await rollback()
      pendingOffer = pendingOffer || handle == 0
    }
    try await pc.setRemoteDescription(LKRTCSessionDescription(type: .offer, sdp: sdp))
    let answer = try await localSDP(pc, pc.answer(for: constraints))
    if handle == 0, pendingOffer {
      pendingOffer = false
      Task { try? await self.localOffer() }
    }
    return answer
  }

  func answer(_ sdp: String) async throws {
    let pc = try peer()
    try await pc.setRemoteDescription(LKRTCSessionDescription(type: .answer, sdp: sdp))
    if pendingOffer { pendingOffer = false; try await localOffer() }
  }
  func offerRejected() async throws {
    pendingOffer = false
    try await rollback()
  }

  func rollback() async throws {
    if let connection, connection.signalingState == .haveLocalOffer {
      try await connection.setLocalDescription(LKRTCSessionDescription(type: .rollback, sdp: ""))
    }
  }

  func send(_ bytes: Data, binary: Bool = true) {
    queued.append(LKRTCDataBuffer(data: bytes, isBinary: binary))
    flush()
  }
  private func flush() {
    guard let channel, channel.readyState == .open else { return }
    while let next = queued.first, channel.sendData(next) { queued.removeFirst() }
  }
  /// `carrying` the shared apps' sound, the track stays on and a mute silences the voice only.
  func mic(_ on: Bool, carrying: Bool = false) {
    micOn = on
    micCarries = carrying
    audio?.isEnabled = on || carrying
    retiredAudio?.isEnabled = on || carrying
    command("muted", on ? "0" : "1")
  }
  func gains(_ gain: Double, _ people: [String: Double]) {
    master = gain
    volume = people
    for (id, track) in audioTracks { track.source.volume = gain * (people[id] ?? 1) }
  }
  func videos(_ items: [Fields]) {
    mapping.removeAll()
    items.forEach(mapVideo)
  }
  private func mapVideo(_ item: Fields) {
    guard let key = (item["track"] ?? item["stream"]) as? String, let id = item["member"] as? String else { return }
    mapping[key] = (id, item["screen"] as? Bool == true || item["kind"] as? String == "screen")
  }

  private func track(_ identity: String, _ screen: Bool) -> LKRTCVideoTrack? {
    if identity == local { return tracks[screen] }
    for (id, (stream, track)) in remote {
      let owner = mapping[id] ?? mapping[stream] ?? (stream, false)
      if owner.0 == identity && owner.1 == screen { return track }
    }
    return nil
  }
  func render() { VoiceVideoView.renderPeer(track) }
  func members(_ speaking: Bool, _ deaf: Bool, _ level: Float) -> [Fields] {
    var items: [Fields] = [["identity":local,"local":true,"muted":!speaking,"deafened":deaf,
                           "camera":camera,"screen":screen,"level":level,"speaking":speaking && level > 0.05]]
    for member in roster {
      guard let id = member["id"] as? String, id != local else { continue }
      let level = levels[id] ?? 0
      items.append(["identity":id,"name":member["name"] ?? "","muted":member["muted"] ?? false,
                    "deafened":false,"local":false,"speaking":level > 0.02,"level":level,
                    "camera":track(id,false) != nil,"screen":track(id,true) != nil])
    }
    return items
  }

  func video(_ screen: Bool, _ on: Bool, _ height: Int, _ fps: Int) async throws {
    guard screen ? canScreen : canCamera else { throw NativeFailure("unsupported_video") }
    if on == (tracks[screen] != nil) { return }
    let pc = try peer()
    if on {
      if screen {
        ceiling = Ceiling()
        capture.onSecond = { [weak self] in self?.holdDown(false) }
      }
      let track = try await capture.start(screen, height, fps)
      guard !closed, pc === connection else { capture.stop(screen); throw NativeFailure("call_closed") }
      tracks[screen] = track
    } else {
      stopVideo(screen)
    }
    if screen && config["screenApart"] as? Bool == true {
      if on { command("share", "1") } else { closeShare() }
      return
    }
    if let sender = senders[screen] { sender.track = tracks[screen] }
    else if let track = tracks[screen] { senders[screen] = pc.add(track, streamIds: [stream(screen)]) }
    command("video", camera ? "1" : "0", self.screen ? "1" : "0")
    if handle == 0 && config["videoUpFront"] as? Bool != true { try await localOffer() }
  }

  /// Keeps this side's shared screen to what the media server takes, with `fresh` a complete picture going at once.
  func screenWanted(_ wanted: Ceiling, _ fresh: Bool) {
    ceiling = wanted
    holdDown(fresh)
  }

  /// The screen sent within the ceiling, as its size and its sender change; an
  /// encoding that starts again begins with a complete picture.
  private func holdDown(_ fresh: Bool) {
    guard tracks[true] != nil, let sender = senders[true], let size = capture.size else { return }
    let next = (ceiling, ceiling.scale(size.0, size.1))
    if !fresh && next == held { return }
    held = next
    let set = { (on: Bool) in
      let parameters = sender.parameters
      for encoding in parameters.encodings {
        encoding.isActive = on
        encoding.scaleResolutionDownBy = NSNumber(value: next.1)
        encoding.maxFramerate = next.0.rate.flatMap { $0 > 0 ? NSNumber(value: $0) : nil }
        encoding.maxBitrateBps = next.0.kilobits.flatMap { $0 > 0 ? NSNumber(value: $0 * 1000) : nil }
      }
      sender.parameters = parameters
    }
    if fresh && !ceiling.paused { set(false) }
    set(!ceiling.paused)
    if !ceiling.paused { capture.again() }
  }

  private func stopVideo(_ share: Bool) {
    guard tracks.removeValue(forKey: share) != nil else { return }
    capture.stop(share)
  }
  private func dropConnection() {
    if share != nil { closeShare() }
    stopVideo(false)
    stopVideo(true)
    senders.removeAll()
    (ceiling, held) = (Ceiling(), (Ceiling(), 1))
    channel?.close()
    channel = nil
    settle()
    connection?.close()
    connection = nil
    remote.removeAll()
    audioTracks.removeAll()
    state = "connecting"
  }
  func close() {
    Self.processing.capturePostProcessingDelegate = nil
    closed = true
    poll?.cancel()
    command("leave")
    handle = 0
    dropConnection()
  }

  nonisolated func peerConnection(_ pc: LKRTCPeerConnection, didChange state: RTCPeerConnectionState) {
    Task { @MainActor in
      if pc === self.share {
        if state == .failed { self.failShare() }
        return
      }
      guard pc === self.connection else { return }
      switch state {
      case .connected:
        self.state = "connected"
        self.settle()
      case .disconnected: self.state = "reconnecting"
      case .failed: self.ended("connect_failed")
      default: break
      }
    }
  }
  nonisolated func peerConnection(_ pc: LKRTCPeerConnection, didGenerate candidate: LKRTCIceCandidate) {
    Task { @MainActor in if self.connection === pc { self.command("candidate", candidate.sdpMid ?? "", candidate.sdp) } }
  }
  nonisolated func peerConnection(_ pc: LKRTCPeerConnection, didAdd receiver: LKRTCRtpReceiver, streams: [LKRTCMediaStream]) {
    Task { @MainActor in
      guard self.connection === pc, let track = receiver.track else { return }
      let stream = streams.first?.streamId ?? ""
      if let video = track as? LKRTCVideoTrack {
        self.remote[track.trackId] = (stream, video)
        self.retiredVideos.remove(track.trackId)
        self.command("remoteVideo", track.trackId, stream)
      } else if let audio = track as? LKRTCAudioTrack {
        self.audioTracks[stream] = audio
        self.gains(self.master, self.volume)
      }
    }
  }
  nonisolated func peerConnection(_ pc: LKRTCPeerConnection, didRemove receiver: LKRTCRtpReceiver) {
    Task { @MainActor in if let id = receiver.track?.trackId { self.remote.removeValue(forKey: id) } }
  }
  nonisolated func peerConnection(_ pc: LKRTCPeerConnection, didOpen channel: LKRTCDataChannel) {
    Task { @MainActor in if self.connection === pc { self.channel = channel; channel.delegate = self; self.flush() } }
  }
  nonisolated func dataChannelDidChangeState(_ channel: LKRTCDataChannel) { Task { @MainActor in self.flush() } }
  nonisolated func dataChannel(_ channel: LKRTCDataChannel, didReceiveMessageWith buffer: LKRTCDataBuffer) {
    Task { @MainActor in if self.channel === channel { self.emit("data", ["data": Array(buffer.data).map(Int.init)]) } }
  }
  nonisolated func peerConnectionShouldNegotiate(_: LKRTCPeerConnection) {}
  nonisolated func peerConnection(_: LKRTCPeerConnection, didChange _: RTCIceConnectionState) {}
  nonisolated func peerConnection(_: LKRTCPeerConnection, didRemove _: LKRTCMediaStream) {}
  nonisolated func peerConnection(_: LKRTCPeerConnection, didChange _: RTCSignalingState) {}
  nonisolated func peerConnection(_: LKRTCPeerConnection, didAdd _: LKRTCMediaStream) {}
  nonisolated func peerConnection(_: LKRTCPeerConnection, didChange _: RTCIceGatheringState) {}
  nonisolated func peerConnection(_: LKRTCPeerConnection, didRemove _: [LKRTCIceCandidate]) {}
}

/// The last picture of a shared screen, which goes again while nothing new
/// comes: whoever joins then would see nothing of a still one.
private final class LastPicture: @unchecked Sendable {
  private let lock = NSLock()
  private let give: (CVPixelBuffer, UInt64) -> Void
  private var image: CVPixelBuffer?
  private var taken: UInt64 = 0

  init(give: @escaping (CVPixelBuffer, UInt64) -> Void) { self.give = give }

  var size: (Int, Int)? {
    lock.lock()
    defer { lock.unlock() }
    return image.map { (CVPixelBufferGetWidth($0), CVPixelBufferGetHeight($0)) }
  }

  func take(_ image: CVPixelBuffer) {
    lock.lock()
    defer { lock.unlock() }
    self.image = image
    taken = DispatchTime.now().uptimeNanoseconds
    give(image, taken)
  }

  func again(after still: UInt64) {
    lock.lock()
    defer { lock.unlock() }
    let now = DispatchTime.now().uptimeNanoseconds
    guard let image, now - taken >= still else { return }
    taken = now
    give(image, now)
  }
}

@MainActor
final class VideoCapture {
  private static let still: UInt64 = 1_000_000_000
  private var capture: LKRTCCameraVideoCapturer?
  private var last: LastPicture?
  private var repeating: Task<Void, Never>?
  /// Called every second while the screen is captured.
  var onSecond: (() -> Void)?
  /// The size of the screen captured, once a picture came.
  var size: (Int, Int)? { last?.size }

  /// The screen's last picture once more, now.
  func again() { last?.again(after: 0) }

  func start(_ screen: Bool, _ height: Int, _ fps: Int) async throws -> LKRTCVideoTrack {
    let source = PeerCall.factory.videoSource(forScreenCast: screen)
    if screen {
      let capturer = LKRTCVideoCapturer(delegate: source)
      let last = LastPicture { image, at in
        source.capturer(capturer, didCapture: LKRTCVideoFrame(buffer: LKRTCCVPixelBuffer(pixelBuffer: image),
                           rotation: ._0, timeStampNs: Int64(at)))
      }
      try await ScreenShare.shared.start(height, fps) { image in last.take(image) }
      self.last = last
      repeating?.cancel()
      repeating = Task { @MainActor [weak self] in
        while !Task.isCancelled {
          try? await Task.sleep(nanoseconds: Self.still)
          guard let self, !Task.isCancelled else { return }
          last.again(after: Self.still)
          self.onSecond?()
        }
      }
    } else {
      source.adaptOutputFormat(toWidth: Int32(height * 16 / 9), height: Int32(height), fps: Int32(fps))
      let camera = LKRTCCameraVideoCapturer(delegate: source)
      guard let device = LKRTCCameraVideoCapturer.captureDevices().first(where: { $0.position == .front }),
            let format = LKRTCCameraVideoCapturer.supportedFormats(for: device).min(by: {
              abs(Int($0.formatDescription.dimensions.width) - 1280) < abs(Int($1.formatDescription.dimensions.width) - 1280)
            }) else { throw NativeFailure("camera_unavailable") }
      try await camera.startCapture(with: device, format: format, fps: 30)
      capture = camera
    }
    return PeerCall.factory.videoTrack(with: source, trackId: UUID().uuidString)
  }
  func stop(_ share: Bool) {
    if share {
      repeating?.cancel()
      (repeating, last) = (nil, nil)
      ScreenShare.shared.stop()
    }
    else { capture?.stopCapture(); capture = nil }
  }
}
