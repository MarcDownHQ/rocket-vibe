import ExpoModulesCore
import LiveKitClient
import LiveKitWebRTC

final class VoiceVideoView: ExpoView, VideoViewDelegate {
  private static let views = NSHashTable<VoiceVideoView>.weakObjects()
  private let live = LiveKitClient.VideoView()
  private let rtc = LKRTCMTLVideoView(frame: .zero)
  private var peerTrack: LKRTCVideoTrack?
  private var peerFirst: FirstFrame?
  /// Whether a picture shows, told at each change.
  let onPicture = EventDispatcher()
  private var pictured = false {
    didSet { if pictured != oldValue { onPicture(["shown": pictured]) } }
  }
  var identity = ""
  var screen = false
  var cover = false {
    didSet {
      live.layoutMode = cover ? .fill : .fit
      rtc.videoContentMode = cover ? .scaleAspectFill : .scaleAspectFit
    }
  }

  required init(appContext: AppContext? = nil) {
    super.init(appContext: appContext)
    clipsToBounds = true
    live.layoutMode = .fit
    rtc.videoContentMode = .scaleAspectFit
    addSubview(live)
    addSubview(rtc)
    rtc.isHidden = true
    live.delegates.add(delegate: self)
    Self.views.add(self)
  }
  override func layoutSubviews() {
    super.layoutSubviews()
    rtc.frame = bounds
    live.frame = bounds
  }
  deinit {
    peerTrack?.remove(rtc)
    if let peerFirst { peerTrack?.remove(peerFirst) }
  }

  func videoView(_ videoView: LiveKitClient.VideoView, didUpdate isRendering: Bool) {
    guard isRendering else { return }
    DispatchQueue.main.async { [weak self] in
      if let self, self.live.track != nil { self.pictured = true }
    }
  }

  private func peer(_ next: LKRTCVideoTrack?) {
    guard peerTrack !== next else { return }
    peerTrack?.remove(rtc)
    if let peerFirst { peerTrack?.remove(peerFirst) }
    peerFirst = nil
    pictured = false
    peerTrack = next
    rtc.isHidden = next == nil
    guard let next else { return }
    next.add(rtc)
    let first = FirstFrame()
    first.came = { [weak self, weak first] in
      DispatchQueue.main.async {
        if let self, let first, self.peerFirst === first { self.pictured = true }
      }
    }
    peerFirst = first
    next.add(first)
  }
  private func follow(_ next: VideoTrack?) {
    if live.track != nil { pictured = false }
    live.track = next
  }
  static func clear() {
    for view in views.allObjects {
      view.follow(nil)
      view.peer(nil)
    }
  }
  static func render(_ all: [Participant]) {
    for view in views.allObjects {
      let participant = all.first { $0.identity?.stringValue == view.identity }
      let publication = participant?.trackPublications.values.first {
        $0.source == (view.screen ? .screenShareVideo : .camera) && !$0.isMuted
      }
      let track = publication?.track as? VideoTrack
      if view.live.track !== track { view.follow(track) }
    }
  }
  static func renderPeer(_ lookup: (String, Bool) -> LKRTCVideoTrack?) {
    for view in views.allObjects { view.peer(lookup(view.identity, view.screen)) }
  }
}

/// Tells once that a track's first picture came.
private final class FirstFrame: NSObject, LKRTCVideoRenderer {
  var came: (() -> Void)?
  func setSize(_ size: CGSize) {}
  func renderFrame(_ frame: LKRTCVideoFrame?) {
    guard frame != nil, let came else { return }
    self.came = nil
    came()
  }
}
