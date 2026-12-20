import Foundation
import LiveKitWebRTC
import Network
import RVCryptoNative

// The second WhatsApp connection speaks engine/src/call_video.rs. Losing
// video must leave the PCM stream running.
@MainActor
final class PCMVideo {
  private let connection: NWConnection
  private let token: String
  private let capture = VideoCapture()
  private var tracks = [Bool: LKRTCVideoTrack]()
  private var peers = [String: PictureDecoder]()
  private var encoder: PictureEncoder?
  private var sending: LKRTCVideoTrack?
  private let declined: () -> Void
  private(set) var ready = false
  private var stopped = false
  private var lastRequest = Date.distantPast
  var camera: Bool { tracks[false] != nil }
  var screen: Bool { tracks[true] != nil }

  init(port: NWEndpoint.Port, token: String, declined: @escaping () -> Void) {
    self.token = token
    self.declined = declined
    connection = NWConnection(host: "127.0.0.1", port: port, using: .tcp)
  }

  func start() {
    connection.stateUpdateHandler = { [weak self] state in
      Task { @MainActor in
        guard let self, !self.stopped else { return }
        switch state {
        case .ready: self.authenticate()
        case .failed, .waiting: self.stop()
        default: break
        }
      }
    }
    connection.start(queue: .main)
  }

  private func authenticate() {
    connection.send(content: Data((token + " video\n").utf8), completion: .idempotent)
    ready = true
    receive(5, kind: nil)
  }

  private func receive(_ size: Int, kind: UInt8?) {
    connection.receive(minimumIncompleteLength: size, maximumLength: size) { [weak self] bytes, _, end, error in
      Task { @MainActor in
        guard let self, self.ready else { return }
        guard !end, error == nil, let bytes, bytes.count == size else { return self.stop() }
        if let kind { self.handle(kind, bytes); return }
        let length = Int(bytes.withUnsafeBytes { $0.loadUnaligned(fromByteOffset: 1, as: UInt32.self) })
        guard length <= 4 << 20 else { return self.stop() }
        if length == 0 { self.handle(bytes[0], Data()) }
        else { self.receive(length, kind: bytes[0]) }
      }
    }
  }

  private func handle(_ kind: UInt8, _ body: Data) {
    switch kind {
    case 1: decode("", body)
    case 2: if body.first == 0 { peers.removeValue(forKey: "")?.stop() }
    case 5:
      if let end = body.firstIndex(of: 0), end > 0,
         let id = String(data: body.prefix(end), encoding: .utf8) {
        decode(id, Data(body.dropFirst(end + 1)))
      }
    case 6:
      if let id = String(data: body, encoding: .utf8) { peers.removeValue(forKey: id)?.stop() }
    case 3: encoder?.keyframe()
    case 4: disable(); declined()
    default: break
    }
    receive(5, kind: nil)
  }

  private func decode(_ id: String, _ body: Data) {
    guard body.count > 6 else { return }
    if peers[id] == nil, peers.count < 32 { peers[id] = PictureDecoder() }
    guard let peer = peers[id] else { return }
    if !peer.decode(body), Date().timeIntervalSince(lastRequest) > 1 {
      lastRequest = Date()
      send(3, Data())
    }
  }

  func showing(_ id: String) -> Bool { (peers[id] ?? peers[""])?.showing == true }

  private func send(_ kind: UInt8, _ payload: Data) {
    guard ready, payload.count <= 4 << 20 else { return }
    var length = UInt32(payload.count).littleEndian
    var packet = Data([kind])
    withUnsafeBytes(of: &length) { packet.append(contentsOf: $0) }
    packet.append(payload)
    connection.send(content: packet, completion: .idempotent)
  }

  func video(_ share: Bool, _ on: Bool) async throws {
    guard ready else { throw NativeFailure("voice_video_unavailable") }
    guard (tracks[share] != nil) != on else { return }
    if on {
      let track = try await capture.start(share, 720, 15)
      guard ready else { capture.stop(share); throw NativeFailure("call_closed") }
      tracks[share] = track
    } else {
      tracks.removeValue(forKey: share)
      capture.stop(share)
    }
    update()
  }

  private func update() {
    let next = tracks[true] ?? tracks[false]
    guard next !== sending else { return }
    if let encoder {
      sending?.remove(encoder)
      encoder.stop()
      self.encoder = nil
    }
    sending = next
    send(2, Data([next == nil ? 0 : 1]))
    guard let next else { return }
    let writer = PictureEncoder { [weak self, weak next] bytes in
      Task { @MainActor in
        guard let self, let next, self.sending === next else { return }
        self.send(1, bytes)
      }
    }
    encoder = writer
    next.add(writer)
  }
  func render(_ other: String?) {
    VoiceVideoView.renderPeer { id, screen in
      if id == "me" { return self.tracks[screen] }
      guard !screen, let peer = self.peers[id] ?? (id == other ? self.peers[""] : nil) else { return nil }
      return peer.showing ? peer.remote : nil
    }
  }
  private func disable() {
    for kind in tracks.keys { capture.stop(kind) }
    tracks.removeAll()
    update()
  }
  func stop() {
    guard !stopped else { return }
    stopped = true
    for peer in peers.values { peer.stop() }
    peers.removeAll()
    ready = false
    disable()
    connection.cancel()
  }
}

@MainActor
private final class PictureDecoder {
  private let decoder = LKRTCVideoDecoderH264()
  private let incoming = PeerCall.factory.videoSource()
  private lazy var sink = LKRTCVideoCapturer(delegate: incoming)
  lazy var remote = PeerCall.factory.videoTrack(with: incoming, trackId: UUID().uuidString)
  private(set) var showing = false
  private var stopped = false

  init?() {
    decoder.setCallback { [weak self] frame in
      Task { @MainActor in
        guard let self, !self.stopped else { return }
        self.incoming.capturer(self.sink, didCapture: frame)
        self.showing = true
      }
    }
    guard decoder.startDecode(withNumberOfCores: 2) == 0 else { return nil }
  }

  func decode(_ body: Data) -> Bool {
    let image = LKRTCEncodedImage()
    image.buffer = Data(body.dropFirst(6))
    image.frameType = body[0] == 0 ? .videoFrameDelta : .videoFrameKey
    image.rotation = RTCVideoRotation(rawValue: Int(body[1] % 4) * 90) ?? ._0
    image.timeStamp = body.withUnsafeBytes { $0.loadUnaligned(fromByteOffset: 2, as: UInt32.self) }
    return decoder.decode(image, missingFrames: false, codecSpecificInfo: nil, renderTimeMs: 0) == 0
  }

  func stop() {
    stopped = true
    _ = decoder.release()
  }
}

private final class PictureEncoder: NSObject, LKRTCVideoRenderer {
  private let queue = DispatchQueue(label: "rocketvibe.h264")
  private let write: (Data) -> Void
  private var encoder: LKRTCVideoEncoderH264?
  private var size = CGSize.zero
  private var key = true
  private var closed = false
  init(write: @escaping (Data) -> Void) { self.write = write }
  func setSize(_ size: CGSize) {}
  func renderFrame(_ frame: LKRTCVideoFrame?) {
    guard let frame else { return }
    queue.async { self.encode(frame) }
  }
  func keyframe() { queue.async { self.key = true } }
  func stop() { queue.async { self.closed = true; _ = self.encoder?.release(); self.encoder = nil } }

  private func encode(_ frame: LKRTCVideoFrame) {
    guard !closed else { return }
    let dimensions = CGSize(width: Int(frame.width), height: Int(frame.height))
    if encoder == nil || size != dimensions {
      _ = encoder?.release()
      encoder = nil
      let info = LKRTCVideoCodecInfo(name: "H264", parameters: ["profile-level-id":"42e01f", "packetization-mode":"1"])
      guard let codec = LKRTCVideoEncoderH264(codecInfo: info) else { return }
      codec.setCallback { [weak self] encoded, _ in
        var stamp = encoded.timeStamp.littleEndian
        var picture = withUnsafeBytes(of: &stamp) { Data($0) }
        picture.append(encoded.buffer)
        self?.write(picture)
        return true
      }
      let settings = LKRTCVideoEncoderSettings()
      settings.name = "H264"
      settings.width = UInt16(frame.width)
      settings.height = UInt16(frame.height)
      settings.startBitrate = 800
      settings.maxBitrate = 1200
      settings.minBitrate = 100
      settings.maxFramerate = 15
      guard codec.startEncode(with: settings, numberOfCores: 2) == 0 else { return }
      encoder = codec
      size = dimensions
      key = true
    }
    frame.timeStamp = Int32(truncatingIfNeeded: frame.timeStampNs / 1000 * 9 / 100)
    let type: RTCFrameType = key ? .videoFrameKey : .videoFrameDelta
    key = encoder?.encode(frame, codecSpecificInfo: nil, frameTypes: [NSNumber(value: type.rawValue)]) != 0
  }
}
