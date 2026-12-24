import Foundation
#if canImport(Darwin)
import Darwin
#else
import Glibc
#endif

// The screen broadcast extension's stream to the app, over a Unix socket in
// their app group. Compiled into both targets.
enum ScreenWire {
  enum Kind: UInt8 { case settings = 1, picture = 2, sound = 3 }
  struct Settings: Codable, Equatable { var height: Int; var fps: Int }
  struct Malformed: Error {}
  static let largest = 4 << 20

  // A socket path holds 104 bytes and the container's takes most of them.
  static func path(in container: URL) -> String { container.appendingPathComponent("screen").path }

  static func packet(_ kind: Kind, _ body: Data) -> Data {
    var length = UInt32(body.count).littleEndian
    var packet = Data([kind.rawValue])
    withUnsafeBytes(of: &length) { packet.append(contentsOf: $0) }
    packet.append(body)
    return packet
  }

  struct Reader {
    private var buffer = [UInt8]()

    mutating func take(_ bytes: [UInt8]) throws -> [(Kind, Data)] {
      buffer += bytes
      var packets = [(Kind, Data)]()
      var start = 0
      while buffer.count - start >= 5 {
        let length = (1...4).reduce(0) { $0 | Int(buffer[start + $1]) << (8 * ($1 - 1)) }
        guard let kind = Kind(rawValue: buffer[start]), length <= largest else { throw Malformed() }
        guard buffer.count - start >= 5 + length else { break }
        packets.append((kind, Data(buffer[(start + 5)..<(start + 5 + length)])))
        start += 5 + length
      }
      buffer.removeFirst(start)
      return packets
    }
  }

  static func open(_ path: String, listening: Bool) -> Int32? {
    var address = sockaddr_un()
    address.sun_family = sa_family_t(AF_UNIX)
    let bytes = Array(path.utf8) + [0]
    guard bytes.count <= MemoryLayout.size(ofValue: address.sun_path) else { return nil }
    withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: bytes) }
    #if canImport(Darwin)
    let descriptor = socket(AF_UNIX, SOCK_STREAM, 0)
    #else
    let descriptor = socket(AF_UNIX, Int32(SOCK_STREAM.rawValue), 0)
    #endif
    guard descriptor >= 0 else { return nil }
    if listening { unlink(path) }
    let size = socklen_t(MemoryLayout<sockaddr_un>.size)
    let opened = withUnsafePointer(to: &address) {
      $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
        listening ? bind(descriptor, $0, size) : connect(descriptor, $0, size)
      }
    }
    guard opened == 0, !listening || listen(descriptor, 1) == 0 else { close(descriptor); return nil }
    return descriptor
  }
}

final class ScreenListener {
  private let source: DispatchSourceRead
  private let path: String

  init?(path: String, queue: DispatchQueue, accepted: @escaping (Int32) -> Void) {
    guard let descriptor = ScreenWire.open(path, listening: true) else { return nil }
    self.path = path
    source = DispatchSource.makeReadSource(fileDescriptor: descriptor, queue: queue)
    source.setEventHandler {
      let peer = accept(descriptor, nil, nil)
      if peer >= 0 { accepted(peer) }
    }
    source.setCancelHandler { close(descriptor) }
    source.resume()
  }

  func stop() {
    unlink(path)
    source.cancel()
  }
}

final class ScreenPeer {
  private let descriptor: Int32
  private let source: DispatchSourceRead
  private let lock = NSLock()
  private var closed = false

  init(_ descriptor: Int32, queue: DispatchQueue, received: @escaping (ScreenWire.Kind, Data) -> Void,
       ended: @escaping () -> Void) {
    self.descriptor = descriptor
    #if canImport(Darwin)
    var quiet: Int32 = 1
    setsockopt(descriptor, SOL_SOCKET, SO_NOSIGPIPE, &quiet, socklen_t(MemoryLayout<Int32>.size))
    #endif
    // A suspended app must not hold the extension's queue.
    var patience = timeval(tv_sec: 2, tv_usec: 0)
    setsockopt(descriptor, SOL_SOCKET, SO_SNDTIMEO, &patience, socklen_t(MemoryLayout<timeval>.size))
    let source = DispatchSource.makeReadSource(fileDescriptor: descriptor, queue: queue)
    self.source = source
    var reader = ScreenWire.Reader()
    var chunk = [UInt8](repeating: 0, count: 64 << 10)
    source.setEventHandler {
      let count = read(descriptor, &chunk, chunk.count)
      guard count > 0, let packets = try? reader.take(Array(chunk[0..<count])) else { source.cancel(); return }
      for (kind, body) in packets { received(kind, body) }
    }
    source.setCancelHandler { [self] in
      lock.lock()
      closed = true
      close(descriptor)
      lock.unlock()
      ended()
    }
    source.resume()
  }

  @discardableResult
  func send(_ kind: ScreenWire.Kind, _ body: Data) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    guard !closed else { return false }
    let packet = ScreenWire.packet(kind, body)
    #if canImport(Darwin)
    let flags: Int32 = 0
    #else
    let flags = Int32(MSG_NOSIGNAL)
    #endif
    let sent = packet.withUnsafeBytes { bytes -> Bool in
      var offset = 0
      while offset < bytes.count {
        let count = Foundation.send(descriptor, bytes.baseAddress! + offset, bytes.count - offset, flags)
        if count <= 0 { return false }
        offset += count
      }
      return true
    }
    // Half a packet cannot be followed by another.
    if !sent { source.cancel() }
    return sent
  }

  func stop() { source.cancel() }
}

/// The shared apps' sound at 48 kHz mono, between the socket and the microphone's audio thread.
final class SharedSound {
  private let lock = NSLock()
  private var samples = [Int16](repeating: 0, count: 24_000)
  private var start = 0
  private var count = 0
  private var playing = false
  private static let cushion = 1920

  func push(_ body: Data) {
    lock.lock()
    defer { lock.unlock() }
    body.withUnsafeBytes { bytes in
      for i in 0..<(bytes.count / 2) {
        let sample = Int16(littleEndian: bytes.loadUnaligned(fromByteOffset: i * 2, as: Int16.self))
        samples[(start + count) % samples.count] = sample
        if count < samples.count { count += 1 } else { start = (start + 1) % samples.count }
      }
    }
  }

  func mix(into output: UnsafeMutablePointer<Float>, _ frames: Int) {
    lock.lock()
    defer { lock.unlock() }
    if !playing { playing = count >= Self.cushion }
    guard playing else { return }
    guard count >= frames else { playing = false; return }
    for i in 0..<frames {
      output[i] = max(-32768, min(32767, output[i] + Float(samples[(start + i) % samples.count])))
    }
    start = (start + frames) % samples.count
    count -= frames
  }

  func clear() {
    lock.lock()
    defer { lock.unlock() }
    count = 0
    playing = false
  }
}
