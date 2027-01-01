import NotificationReply
import AVFoundation
import ExpoModulesCore
import LiveKitClient
import RVCryptoNative
import UIKit

typealias Fields = [String: Any]

private func canvas(_ result: UnsafeMutablePointer<CChar>?) -> String? {
  guard let result else { return nil }
  defer { rv_free(result) }
  return String(cString: result)
}

public final class VoiceModule: Module {
  private let snapshots = Snapshots()
  private var systemRings: NSObjectProtocol?
  @MainActor private lazy var engine = VoiceEngine(snapshots: snapshots) { [weak self] in self?.sendEvent($0, $1) }

  public func definition() -> ModuleDefinition {
    Name("Voice")
    Events("change", "level", "hangUp", "localOffer", "data", "mutedSpeech", "videoDeclined", "screenUnavailable", "systemRing")
    OnCreate {
      self.systemRings = NotificationCenter.default.addObserver(forName: IncomingCalls.shown, object: nil, queue: .main) { [weak self] note in
        self?.sendEvent("systemRing", ["id": note.object as? String ?? ""])
      }
    }
    OnDestroy {
      if let systemRings = self.systemRings { NotificationCenter.default.removeObserver(systemRings) }
      Task { @MainActor in await self.engine.disconnect() }
    }
    AsyncFunction("systemRing") { () -> String? in IncomingCalls.shared.ringing }.runOnQueue(.main)
    AsyncFunction("voipRegistration") { () async -> Fields? in await IncomingCalls.shared.registration() }
    AsyncFunction("ringFailed") { (id: String) in IncomingCalls.shared.failed(id) }.runOnQueue(.main)
    Function("snapshot") { self.snapshots.read() }
    Function("canvasRead") { (load: String) in canvas(rv_canvas(load, nil, nil, nil, 0)) }
    Function("canvasPlan") { (load: String, markdown: String, session: String, suffix: String, now: Int64) in
      canvas(rv_canvas(load, markdown, session, suffix, now))
    }
    AsyncFunction("connect") { (options: Fields) async throws in try await self.engine.connect(options) }
    AsyncFunction("disconnect") { () async in await self.engine.disconnect() }
    AsyncFunction("setE2eeKey") { (key: String) async throws in try await self.engine.rotate(key) }
    AsyncFunction("setMicrophone") { (on: Bool) async throws in try await self.engine.microphone(on) }
    AsyncFunction("setDeafened") { (on: Bool) async throws in try await self.engine.deafen(on) }
    AsyncFunction("setRoute") { (route: String) async throws in try await self.engine.route(route) }
    AsyncFunction("setPersonVolume") { (id: String, gain: Double, muted: Bool) async in
      await self.engine.person(id, muted ? 0 : gain)
    }
    AsyncFunction("setInputVolume") { (gain: Double) async in await self.engine.input(gain) }
    AsyncFunction("setOutputVolume") { (gain: Double) async in await self.engine.output(gain) }
    AsyncFunction("setNoiseSuppression") { (on: Bool) async in await self.engine.noise(on) }
    AsyncFunction("setShareQuality") { (height: Int, fps: Int) async in await self.engine.quality(height, fps) }
    AsyncFunction("setCamera") { (on: Bool) async throws in try await self.engine.video(screen: false, on) }
    AsyncFunction("startScreenShare") { () async -> Bool in
      do { try await self.engine.video(screen: true, true); return true } catch { return false }
    }
    AsyncFunction("stopScreenShare") { () async throws in try await self.engine.video(screen: true, false) }
    AsyncFunction("connectJitsi") { (id: String, meeting: String, name: String, token: String?, _: String) async -> Bool in
      guard var url = URLComponents(string: meeting), url.scheme == "https", url.host != nil else { return false }
      url.path = "/config.js"
      url.query = nil
      url.fragment = nil
      guard let endpoint = url.url, let (data, _) = try? await URLSession.shared.data(from: endpoint),
            data.count < 2_000_000, let js = String(data: data, encoding: .utf8) else { return false }
      return await self.engine.call(id, ["kind": "jitsi", "meeting": meeting, "config": js, "name": name, "token": token as Any? ?? NSNull()])
    }
    AsyncFunction("connectChime") { (id: String, url: String, audio: String, attendee: String, token: String, origin: String, _: String) async -> Bool in
      await self.engine.call(id, ["kind": "chime", "url": url, "audio": audio, "attendee": attendee, "token": token, "origin": origin])
    }
    AsyncFunction("connectMattermost") { (id: String, server: String, token: String, channel: String, user: String, ice: String, _: String, sends: [String: Bool]) async -> Bool in
      await self.engine.call(id, ["kind": "mattermost", "server": server, "token": token, "channel": channel, "user": user,
                                  "ice": ice, "screen": sends["screen"] ?? false, "camera": sends["camera"] ?? false])
    }
    AsyncFunction("connectExternal") { (id: String, identity: String, _: String, answering: Bool, video: Bool, media: Fields) async -> Bool in
      await self.engine.external(id, identity, answering, video, media)
    }
    AsyncFunction("connectPcm") { (id: String, address: String, _: String) async -> Bool in await self.engine.pcm(id, address) }
    AsyncFunction("remoteAnswer") { (sdp: String) async throws in try await self.engine.peer?.answer(sdp) }
    AsyncFunction("remoteOffer") { (sdp: String, fresh: Bool, channel: String?) async -> String? in
      try? await self.engine.peer?.offer(sdp, fresh: fresh, channel: channel)
    }
    AsyncFunction("offerRejected") { () async throws in try await self.engine.peer?.offerRejected() }
    AsyncFunction("offerAgain") { () async throws in try await self.engine.peer?.offerAgain() }
    AsyncFunction("newOffer") { () async throws in try await self.engine.peer?.newOffer() }
    AsyncFunction("screenWanted") { (blocks: Int?, rate: Int?, kilobits: Int?, fresh: Bool) async in
      await self.engine.peer?.screenWanted(Ceiling(blocks: blocks, rate: rate, kilobits: kilobits), fresh)
    }
    AsyncFunction("sendData") { (bytes: [Int]) async in await self.engine.peer?.send(Data(bytes.map { UInt8(clamping: $0) })) }
    AsyncFunction("remoteRoster") { (members: [Fields]) async in await self.engine.roster(members) }
    AsyncFunction("remoteVideos") { (videos: [Fields]) async in await self.engine.peer?.videos(videos) }
    AsyncFunction("remoteEnded") { (reason: String) async in await self.engine.disconnect(reason) }
    AsyncFunction("ringback") { (on: Bool) async in await self.engine.sound("ringback", on) }
    AsyncFunction("holdMusic") { (on: Bool) async in await self.engine.sound("hold-music", on) }
    AsyncFunction("ringtone") { (on: Bool) async in await self.engine.sound("ringtone", on) }
    AsyncFunction("missed") { () async in await self.engine.cue("missed") }
    AsyncFunction("dismissRing") { (id: String) async in await self.engine.dismiss(id) }
    AsyncFunction("consumeRingNonce") { (nonce: String) in RingActions.consume(nonce) }
    AsyncFunction("holdCall") { (title: String) async throws in try await self.engine.hold(title) }
    AsyncFunction("releaseCall") { () async in await self.engine.release() }
    View(VoiceVideoView.self) {
      Events("onPicture")
      Prop("identity") { (view: VoiceVideoView, identity: String) in view.identity = identity }
      Prop("source") { (view: VoiceVideoView, source: String) in view.screen = source == "screen" }
      Prop("fit") { (view: VoiceVideoView, fit: String) in view.cover = fit == "cover" }
    }
  }
}

final class Snapshots {
  private let lock = NSLock()
  private var last: Fields = ["state": "idle", "participants": []]
  func read() -> Fields { lock.lock(); defer { lock.unlock() }; return last }
  func write(_ value: Fields) { lock.lock(); last = value; lock.unlock() }
}
