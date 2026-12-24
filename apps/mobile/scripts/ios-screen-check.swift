// The screen broadcast's stream between the extension and the app, on the build machine.
import Foundation

@main
struct ScreenCheck {
  static func main() throws {
    var reader = ScreenWire.Reader()
    let stream = Array(ScreenWire.packet(.picture, Data([1, 2, 3])) + ScreenWire.packet(.sound, Data()))
    var packets = [(ScreenWire.Kind, Data)]()
    for byte in stream { packets += try reader.take([byte]) }
    precondition(packets.count == 2 && packets[0].0 == .picture && packets[0].1 == Data([1, 2, 3]))
    precondition(packets[1].0 == .sound && packets[1].1.isEmpty)
    for bad in [[9, 0, 0, 0, 0], [2, 255, 255, 255, 255]] as [[UInt8]] {
      var strict = ScreenWire.Reader()
      precondition((try? strict.take(bad)) == nil, "Accepted \(bad)")
    }

    let sound = SharedSound()
    var voice = [Float](repeating: 100, count: 480)
    let tone = [Int16](repeating: 1000, count: 1000).withUnsafeBytes { Data($0) }
    sound.push(tone)
    sound.mix(into: &voice, 480)
    precondition(voice[0] == 100, "Played before its cushion")
    sound.push(tone)
    sound.mix(into: &voice, 480)
    precondition(voice[0] == 1100 && voice[479] == 1100)
    var loud = [Float](repeating: 32_700, count: 480)
    sound.mix(into: &loud, 480)
    precondition(loud[0] == 32767)
    for _ in 0..<60 { sound.push(tone) }
    for _ in 0..<50 { sound.mix(into: &voice, 480) }
    voice = [Float](repeating: 0, count: 480)
    sound.mix(into: &voice, 480)
    precondition(voice[0] == 0, "Kept more than half a second")

    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("rv\(getpid())")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    let path = ScreenWire.path(in: folder)
    precondition(ScreenWire.open(path, listening: false) == nil, "Connected with nobody listening")
    precondition(ScreenWire.open("/" + String(repeating: "x", count: 200), listening: true) == nil)
    let queue = DispatchQueue(label: "app"), other = DispatchQueue(label: "extension")
    let settled = DispatchSemaphore(value: 0), pictured = DispatchSemaphore(value: 0), ended = DispatchSemaphore(value: 0)
    let picture = Data((0..<900_000).map { UInt8(truncatingIfNeeded: $0) })
    var app: ScreenPeer?
    let listener = ScreenListener(path: path, queue: queue) { descriptor in
      app = ScreenPeer(descriptor, queue: queue, received: { kind, body in
        precondition(kind == .picture && body == picture)
        pictured.signal()
      }, ended: {})
      app?.send(.settings, try! JSONEncoder().encode(ScreenWire.Settings(height: 720, fps: 15)))
    }
    precondition(listener != nil)
    let sharing = ScreenPeer(ScreenWire.open(path, listening: false)!, queue: other, received: { kind, body in
      let settings = try! JSONDecoder().decode(ScreenWire.Settings.self, from: body)
      precondition(kind == .settings && settings == ScreenWire.Settings(height: 720, fps: 15))
      settled.signal()
    }, ended: { ended.signal() })
    precondition(settled.wait(timeout: .now() + 5) == .success)
    for _ in 0..<3 {
      precondition(sharing.send(.picture, picture))
      precondition(pictured.wait(timeout: .now() + 5) == .success)
    }
    queue.sync { app?.stop() }
    precondition(ended.wait(timeout: .now() + 5) == .success, "The app's end did not reach the extension")
    precondition(!sharing.send(.picture, picture))
    listener?.stop()
    precondition(!FileManager.default.fileExists(atPath: path))
    print("screen broadcast stream: ok")
  }
}
