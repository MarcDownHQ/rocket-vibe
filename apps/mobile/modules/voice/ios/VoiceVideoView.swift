import ExpoModulesCore
import LiveKitClient
import LiveKitWebRTC

final class VoiceVideoView: ExpoView {
  private static let views = NSHashTable<VoiceVideoView>.weakObjects()
  private let live = LiveKitClient.VideoView()
  private let rtc = LKRTCMTLVideoView(frame: .zero)
  private var peerTrack: LKRTCVideoTrack?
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
    Self.views.add(self)
  }
  override func layoutSubviews() {
    super.layoutSubviews()
    rtc.frame = bounds
    live.frame = bounds
  }
  deinit { peerTrack?.remove(rtc) }

  private func peer(_ next: LKRTCVideoTrack?) {
    guard peerTrack !== next else { return }
    peerTrack?.remove(rtc)
    peerTrack = next
    rtc.isHidden = next == nil
    next?.add(rtc)
  }
  static func clear() {
    for view in views.allObjects {
      view.live.track = nil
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
      if view.live.track !== track { view.live.track = track }
    }
  }
  static func renderPeer(_ lookup: (String, Bool) -> LKRTCVideoTrack?) {
    for view in views.allObjects { view.peer(lookup(view.identity, view.screen)) }
  }
}
