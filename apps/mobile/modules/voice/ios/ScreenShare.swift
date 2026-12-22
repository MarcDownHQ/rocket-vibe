import AVFoundation
import ExpoModulesCore
import ImageIO
import ReplayKit
import UIKit

/// The screen, shared through the system's broadcast so that it goes on in the other apps.
@MainActor
final class ScreenShare {
  typealias Picture = (CVPixelBuffer) -> Void
  static let shared = ScreenShare()
  let sound = SharedSound()
  var ended: (() -> Void)?
  private let queue = DispatchQueue(label: "rocketvibe.screen.app")
  private var listener: ScreenListener?
  private var peer: ScreenPeer?
  private var waiting: CheckedContinuation<Void, Error>?
  private var seen = false
  private var generation = 0

  /// Returns once the first picture is there, after the person's consent.
  func start(_ height: Int, _ fps: Int, picture: @escaping Picture) async throws {
    stop()
    let epoch = generation
    #if targetEnvironment(simulator)
    try await RPScreenRecorder.shared().startCapture { sample, type, error in
      guard error == nil, type == .video, let image = CMSampleBufferGetImageBuffer(sample) else { return }
      picture(image)
      Task { @MainActor in self.arrived(epoch) }
    }
    #else
    let settings = try JSONEncoder().encode(ScreenWire.Settings(height: height, fps: fps))
    guard let bundle = Bundle.main.bundleIdentifier,
          let container = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group." + bundle) else {
      throw NativeFailure("screen_unavailable")
    }
    sound.clear()
    let sound = sound, queue = queue
    listener = ScreenListener(path: ScreenWire.path(in: container), queue: queue) { [weak self] descriptor in
      var first = true
      let peer = ScreenPeer(descriptor, queue: queue, received: { kind, body in
        switch kind {
        case .sound: sound.push(body)
        case .picture:
          guard let image = autoreleasepool(invoking: { Self.decode(body) }) else { return }
          picture(image)
          if first { first = false; Task { @MainActor in self?.arrived(epoch) } }
        case .settings: break
        }
      }, ended: { Task { @MainActor in self?.lost(epoch) } })
      Task { @MainActor in
        guard let self, self.generation == epoch, self.peer == nil else { return peer.stop() }
        self.peer = peer
        peer.send(.settings, settings)
      }
    }
    guard listener != nil else { throw NativeFailure("screen_unavailable") }
    present()
    #endif
    try await withCheckedThrowingContinuation { waiting in
      guard generation == epoch else { return waiting.resume(throwing: NativeFailure("screen_refused")) }
      if seen { return waiting.resume() }
      self.waiting = waiting
      // The system's sheet does not say when it is dismissed.
      Task { @MainActor in
        try? await Task.sleep(nanoseconds: 60_000_000_000)
        if self.generation == epoch, self.waiting != nil { self.stop() }
      }
    }
  }

  func present() {
    let picker = RPSystemBroadcastPickerView(frame: CGRect(x: 0, y: 0, width: 44, height: 44))
    picker.preferredExtension = Bundle.main.bundleIdentifier.map { $0 + ".ScreenBroadcast" }
    picker.showsMicrophoneButton = false
    picker.subviews.lazy.compactMap { $0 as? UIButton }.first?.sendActions(for: .touchUpInside)
  }

  func stop() {
    generation += 1
    seen = false
    #if targetEnvironment(simulator)
    if RPScreenRecorder.shared().isRecording { RPScreenRecorder.shared().stopCapture(handler: nil) }
    #endif
    listener?.stop()
    listener = nil
    peer?.stop()
    peer = nil
    waiting?.resume(throwing: NativeFailure("screen_refused"))
    waiting = nil
  }

  private func arrived(_ epoch: Int) {
    guard generation == epoch else { return }
    seen = true
    waiting?.resume()
    waiting = nil
  }

  private func lost(_ epoch: Int) {
    guard generation == epoch else { return }
    stop()
    ended?()
  }

  // On the CPU: iOS refuses GPU work while the app is in the background.
  private nonisolated static func decode(_ body: Data) -> CVPixelBuffer? {
    guard let source = CGImageSourceCreateWithData(body as CFData, nil),
          let image = CGImageSourceCreateImageAtIndex(source, 0, nil), image.width <= 8192, image.height <= 8192 else { return nil }
    var created: CVPixelBuffer?
    let attributes = [kCVPixelBufferIOSurfacePropertiesKey: [:] as CFDictionary] as CFDictionary
    guard CVPixelBufferCreate(nil, image.width, image.height, kCVPixelFormatType_32BGRA, attributes, &created) == kCVReturnSuccess,
          let buffer = created else { return nil }
    CVPixelBufferLockBaseAddress(buffer, [])
    defer { CVPixelBufferUnlockBaseAddress(buffer, []) }
    guard let canvas = CGContext(data: CVPixelBufferGetBaseAddress(buffer), width: image.width, height: image.height,
                                 bitsPerComponent: 8, bytesPerRow: CVPixelBufferGetBytesPerRow(buffer),
                                 space: CGColorSpaceCreateDeviceRGB(),
                                 bitmapInfo: CGImageAlphaInfo.noneSkipFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
    else { return nil }
    canvas.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
    return buffer
  }
}
