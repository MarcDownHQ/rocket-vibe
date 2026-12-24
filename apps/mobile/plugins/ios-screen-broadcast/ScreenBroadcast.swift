import AVFoundation
import CoreImage
import ReplayKit

/// The system's screen broadcast, sent to the call the app is in. iOS gives this process 50 MB:
/// one picture at a time, compressed before ReplayKit's buffer is given back.
final class ScreenBroadcast: RPBroadcastSampleHandler {
  private let receiving = DispatchQueue(label: "rocketvibe.screen.receive")
  private let sending = DispatchQueue(label: "rocketvibe.screen.send")
  private let context = CIContext(options: [.cacheIntermediates: false])
  private let lock = NSLock()
  private var peer: ScreenPeer?
  private var settings: ScreenWire.Settings?
  private var pictureWaiting = false
  private var soundsWaiting = 0
  private var last = 0.0
  private var converter: AVAudioConverter?

  override func broadcastStarted(withSetupInfo _: [String: NSObject]?) {
    let app = (Bundle.main.bundleIdentifier ?? "").split(separator: ".").dropLast().joined(separator: ".")
    let container = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group." + app)
    guard let path = container.map(ScreenWire.path(in:)), let descriptor = ScreenWire.open(path, listening: false) else {
      return finish("Start sharing from a call in RocketVibe.", "Lancez le partage depuis un appel dans RocketVibe.")
    }
    let peer = ScreenPeer(descriptor, queue: receiving, received: { [weak self] kind, body in
      guard let self, kind == .settings, let settings = try? JSONDecoder().decode(ScreenWire.Settings.self, from: body) else { return }
      self.locked { self.settings = settings }
    }, ended: { [weak self] in
      self?.finish("Screen sharing has ended.", "Le partage d’écran est terminé.")
    })
    locked { self.peer = peer }
  }

  override func broadcastFinished() { locked { peer }?.stop() }

  override func processSampleBuffer(_ sample: CMSampleBuffer, with type: RPSampleBufferType) {
    switch type {
    case .video: picture(sample)
    case .audioApp: sound(sample)
    default: break
    }
  }

  private func picture(_ sample: CMSampleBuffer) {
    let now = CMSampleBufferGetPresentationTimeStamp(sample).seconds
    let ready: (ScreenPeer, Int)? = locked {
      guard let peer, let settings, !pictureWaiting, now - last >= 0.9 / Double(max(settings.fps, 1)) else { return nil }
      pictureWaiting = true
      last = now
      return (peer, settings.height)
    }
    guard let (peer, height) = ready else { return }
    let compressed: Data? = autoreleasepool {
      guard let buffer = CMSampleBufferGetImageBuffer(sample) else { return nil }
      var image = CIImage(cvPixelBuffer: buffer)
      if let raw = CMGetAttachment(sample, key: RPVideoSampleOrientationKey as CFString, attachmentModeOut: nil) as? NSNumber,
         let orientation = CGImagePropertyOrientation(rawValue: raw.uint32Value) {
        image = image.oriented(orientation)
      }
      let scale = min(1, CGFloat(height) / min(image.extent.width, image.extent.height))
      image = image.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
      // Video encoders take even dimensions.
      let size = CGSize(width: floor(image.extent.width / 2) * 2, height: floor(image.extent.height / 2) * 2)
      image = image.cropped(to: CGRect(origin: image.extent.origin, size: size))
      return context.jpegRepresentation(of: image, colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!,
                                        options: [CIImageRepresentationOption(rawValue: kCGImageDestinationLossyCompressionQuality as String): 0.75])
    }
    sending.async {
      if let compressed { peer.send(.picture, compressed) }
      self.locked { self.pictureWaiting = false }
    }
  }

  private func sound(_ sample: CMSampleBuffer) {
    let ready: ScreenPeer? = locked {
      guard let peer, settings != nil, soundsWaiting < 50 else { return nil }
      soundsWaiting += 1
      return peer
    }
    guard let peer = ready else { return }
    let converted = convert(sample)
    sending.async {
      if let converted { peer.send(.sound, converted) }
      self.locked { self.soundsWaiting -= 1 }
    }
  }

  private func convert(_ sample: CMSampleBuffer) -> Data? {
    guard let description = CMSampleBufferGetFormatDescription(sample),
          let output = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 48_000, channels: 1, interleaved: true) else { return nil }
    let input = AVAudioFormat(cmAudioFormatDescription: description)
    let frames = AVAudioFrameCount(CMSampleBufferGetNumSamples(sample))
    guard frames > 0, let source = AVAudioPCMBuffer(pcmFormat: input, frameCapacity: frames) else { return nil }
    source.frameLength = frames
    guard CMSampleBufferCopyPCMDataIntoAudioBufferList(sample, at: 0, frameCount: Int32(frames),
                                                       into: source.mutableAudioBufferList) == noErr else { return nil }
    if converter?.inputFormat != input {
      converter = AVAudioConverter(from: input, to: output)
      converter?.downmix = true
    }
    let room = AVAudioFrameCount(Double(frames) * 48_000 / input.sampleRate) + 64
    guard let converter, let target = AVAudioPCMBuffer(pcmFormat: output, frameCapacity: room) else { return nil }
    var given = false
    let status = converter.convert(to: target, error: nil) { _, state in
      state.pointee = given ? .noDataNow : .haveData
      defer { given = true }
      return given ? nil : source
    }
    guard status != .error, target.frameLength > 0, let samples = target.int16ChannelData?[0] else { return nil }
    return Data(bytes: samples, count: Int(target.frameLength) * 2)
  }

  private func finish(_ english: String, _ french: String) {
    let reason = Locale.preferredLanguages.first?.hasPrefix("fr") == true ? french : english
    finishBroadcastWithError(NSError(domain: "RocketVibe", code: 0, userInfo: [NSLocalizedFailureReasonErrorKey: reason]))
  }

  @discardableResult
  private func locked<T>(_ body: () -> T) -> T {
    lock.lock()
    defer { lock.unlock() }
    return body()
  }
}
