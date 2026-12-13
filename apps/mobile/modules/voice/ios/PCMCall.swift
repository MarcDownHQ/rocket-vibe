import AVFoundation
import Network
import RVCryptoNative

// The WhatsApp engine exposes a token-bound local socket, 16 kHz mono PCM
// in both directions. Conversion runs on the input tap, framing on the I/O queue.
final class PCMCall {
  private let connection: NWConnection
  let port: NWEndpoint.Port
  let token: String
  private let ended: () -> Void
  private let queue = DispatchQueue(label: "rocketvibe.pcm")
  private let engine = AVAudioEngine()
  private let player = AVAudioPlayerNode()
  private let format = AVAudioFormat(standardFormatWithSampleRate: 16000, channels: 1)!
  private var pending = Data()
  private var ready = false
  private var enabled = true
  private var peak: Float = 0
  private var inputGain: Float = 1
  private var inFlight = 0
  private var installed = false
  var connected: Bool { queue.sync { ready } }
  var level: Float { queue.sync { peak } }
  func mic(_ on: Bool) { queue.sync { enabled = on; pending.removeAll() } }
  func input(_ value: Float) { queue.sync { inputGain = value } }
  func gain(_ value: Double) { player.volume = Float(value) }

  init(_ address: String, _ ended: @escaping () -> Void) throws {
    let parts = address.split(separator: "#", maxSplits: 1)
    guard parts.count == 2, parts[0].hasPrefix("127.0.0.1:"),
          let port = NWEndpoint.Port(String(parts[0].dropFirst(10))), port.rawValue > 0,
          !parts[1].contains(where: { $0.isWhitespace }) else { throw NativeFailure("invalid_pcm") }
    self.port = port
    token = String(parts[1])
    self.ended = ended
    connection = NWConnection(host: "127.0.0.1", port: port, using: .tcp)
  }

  func start() throws {
    engine.attach(player)
    engine.connect(player, to: engine.mainMixerNode, format: format)
    let input = engine.inputNode
    try input.setVoiceProcessingEnabled(true)
    let source = input.outputFormat(forBus: 0)
    guard source.sampleRate > 0, source.channelCount > 0, let converter = AVAudioConverter(from: source, to: format)
    else { throw NativeFailure("microphone_unavailable") }
    input.installTap(onBus: 0, bufferSize: 1024, format: source) { [weak self] buffer, _ in
      guard let self, let result = AVAudioPCMBuffer(pcmFormat: self.format,
        frameCapacity: AVAudioFrameCount(ceil(Double(buffer.frameLength) * 16000 / source.sampleRate)) + 32) else { return }
      var supplied = false
      let status = converter.convert(to: result, error: nil) { _, flag in
        if supplied { flag.pointee = .noDataNow; return nil }
        supplied = true
        flag.pointee = .haveData
        return buffer
      }
      guard status != .error else { return }
      self.queue.async { self.capture(result) }
    }
    installed = true
    try engine.start()
    player.play()
    connection.stateUpdateHandler = { [weak self] state in
      guard let self else { return }
      switch state {
      case .ready:
        self.connection.send(content: Data((self.token + "\n").utf8), completion: .contentProcessed { [weak self] error in
          guard let self else { return }
          guard error == nil else { return self.ended() }
          self.ready = true
          self.receive()
        })
      case .failed, .waiting: self.ended()
      default: break
      }
    }
    connection.start(queue: queue)
  }

  private func capture(_ buffer: AVAudioPCMBuffer) {
    guard ready, let samples = buffer.floatChannelData?[0] else { return }
    for i in 0..<Int(buffer.frameLength) {
      var value = enabled ? Int16(clamping: Int(samples[i] * inputGain * 32768)) : 0
      withUnsafeBytes(of: &value) { pending.append(contentsOf: $0) }
    }
    while pending.count >= 1920 {
      let packet = pending.prefix(1920)
      pending.removeFirst(1920)
      guard inFlight < 4 else { continue }
      peak = packet.withUnsafeBytes { bytes in
        (0..<960).reduce(Float.zero) { max($0, abs(Float(bytes.loadUnaligned(fromByteOffset: $1 * 2, as: Int16.self))) / 32768) }
      }
      inFlight += 1
      connection.send(content: packet, completion: .contentProcessed { [weak self] error in
        self?.inFlight -= 1
        if error != nil { self?.ended() }
      })
    }
  }

  private func receive() {
    connection.receive(minimumIncompleteLength: 1920, maximumLength: 1920) { [weak self] data, _, done, error in
      guard let self, self.ready else { return }
      guard let data, data.count == 1920, !done, error == nil,
            let buffer = AVAudioPCMBuffer(pcmFormat: self.format, frameCapacity: 960),
            let samples = buffer.floatChannelData?[0] else { return self.ended() }
      buffer.frameLength = 960
      data.withUnsafeBytes { bytes in
        for i in 0..<960 { samples[i] = Float(bytes.loadUnaligned(fromByteOffset: i * 2, as: Int16.self)) / 32768 }
      }
      self.player.scheduleBuffer(buffer)
      self.receive()
    }
  }

  func stop() {
    queue.sync { ready = false; connection.cancel() }
    if installed { engine.inputNode.removeTap(onBus: 0) }
    player.stop()
    engine.stop()
  }
}
