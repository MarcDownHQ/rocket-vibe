import AppKit
import RocketVibeCore
import RocketVibeKit
import SwiftUI

/// A call carried by the voice sidecar (Jitsi Meet, kMeet, a huddle, Teams,
/// Mattermost), as GTK's `native_call.rs`, drawn with the Vibez voice page's
/// parts: a tile per person with the speaking ring, their camera filling it, a
/// shared screen on a stage with the people beside it, and the same control bar. A lost call shows "Reconnecting…" while the sidecar joins again;
/// one that ends stays on screen with the reason. `CallWindow.show` tries it
/// first and keeps the meeting's page for anything else.
@MainActor
final class NativeCallWindow: NSObject, NSWindowDelegate {
    private static var windows: [NativeCallWindow] = []
    private let window: NSWindow
    private let handle: CallHandle
    private var finishMeeting: (() -> Void)?

    /// `chat`, the call's room, goes beside the call behind a button.
    static func show(_ call: JitsiCallSession, title: String, chat: RoomModel? = nil, app: AppModel? = nil, outgoing: Bool = false, waitForPeer: Bool = false, finishMeeting: (() -> Void)? = nil) {
        let native = NativeCallWindow(call: call, title: title, chat: chat, app: app, outgoing: outgoing, waitForPeer: waitForPeer)
        native.finishMeeting = finishMeeting
        windows.append(native)
        native.window.makeKeyAndOrderFront(nil)
    }

    private init(call: JitsiCallSession, title: String, chat: RoomModel?, app: AppModel?, outgoing: Bool, waitForPeer: Bool) {
        handle = CallHandle(call)
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 720, height: 600),
                          styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        super.init()
        window.title = title
        window.isReleasedWhenClosed = false
        window.center()
        window.delegate = self
        handle.window = window
        let account = app?.sessionId
        let view = NativeCallView(handle: handle, title: title, chat: app == nil ? nil : chat,
                                  outgoing: outgoing || call.teamsOutgoing(), waitForPeer: waitForPeer,
                                  resolveChat: { [weak app] rid in
                                      guard let app, app.sessionId == account else { return nil }
                                      return app.callChat(rid)
                                  }, close: { [weak self] in self?.window.close() })
        if let app {
            window.contentView = NSHostingView(rootView: view.environment(app))
        } else {
            window.contentView = NSHostingView(rootView: view)
        }
    }

    func windowWillClose(_ notification: Notification) {
        handle.viewer.close()
        let call = handle.call
        finishMeeting?()
        Task { await call.leave() }
        Self.windows.removeAll { $0 === self }
    }
}

@MainActor
@Observable
private final class CallHandle {
    let viewer = PresentationWindow()
    @ObservationIgnored weak var window: NSWindow?
    @ObservationIgnored private var minimizedForShare = false

    func minimize() {
        guard let window, window.styleMask.contains(.miniaturizable), !window.isMiniaturized else { return }
        minimizedForShare = true
        window.miniaturize(nil)
    }

    func updateShare(_ state: JitsiCallState) {
        guard minimizedForShare else { return }
        if state.sharingLive || state.ended || window?.isMiniaturized == false {
            minimizedForShare = false
        } else if state.shareNotice != nil {
            minimizedForShare = false
            window?.deminiaturize(nil)
        }
    }

    var call: JitsiCallSession
    init(_ call: JitsiCallSession) { self.call = call }
}

@MainActor
private final class PresentationWindow: NSObject, NSWindowDelegate {
    private var window: NSWindow?
    private var presenter: String?

    func show(_ call: JitsiCallSession, member: VoiceMember) {
        if presenter == member.id, let window {
            window.makeKeyAndOrderFront(nil)
            return
        }
        close()
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 920, height: 600),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        window.title = L("call.shared_screen")
        window.isReleasedWhenClosed = false
        window.contentMinSize = NSSize(width: 320, height: 240)
        window.delegate = self
        window.center()
        let video = VoiceVideo(call: call, member: member, screen: true, waiting: member.screenWaiting, zoomable: true)
            .background(.black)
            .onExitCommand { [weak window] in window?.close() }
        window.contentView = NSHostingView(rootView: video)
        self.window = window
        presenter = member.id
        window.makeKeyAndOrderFront(nil)
    }

    func update(_ state: JitsiCallState) {
        guard let presenter else { return }
        if state.ended || state.members.first(where: { $0.screen && !$0.local })?.id != presenter { close() }
    }

    func close() { window?.close() }

    func windowWillClose(_ notification: Notification) {
        window?.contentView = nil
        window = nil
        presenter = nil
    }
}

private struct TransferPicker: View {
    let call: JitsiCallSession
    let peer: String
    @State private var query = ""
    @State private var found: [CallTransferTarget] = []
    @State private var message: String?
    @State private var selected: CallTransferTarget?
    @State private var sent = false

    var body: some View {
        VStack(spacing: 12) {
            if let selected {
                Text(selected.confirmation).multilineTextAlignment(.center)
                HStack {
                    Button(L("call.transfer_change")) { self.selected = nil }
                    Button(L("call.transfer")) {
                        sent = true
                        call.confirmTransfer(peer: peer, target: selected)
                    }
                    .buttonStyle(.borderedProminent)
                }
                .disabled(sent)
            } else {
                TextField(L("call.transfer_search"), text: $query)
                    .textFieldStyle(.roundedBorder)
                    .onChange(of: query) { _, _ in found = []; message = nil }
                if let message { Text(message).foregroundStyle(Vibe.muted) }
                ScrollView {
                    VStack(spacing: 8) {
                        ForEach(found, id: \.id) { target in
                            Button { selected = target } label: {
                                Text(target.label).frame(maxWidth: .infinity, alignment: .leading)
                            }
                            .buttonStyle(.bordered)
                        }
                    }
                }
            }
        }
        .frame(maxWidth: 480, maxHeight: .infinity)
        .task(id: query) {
            let term = query.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !term.isEmpty else { return }
            message = L("social.searching")
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            let results = await call.transferTargets(peer: peer, query: term)
            guard !Task.isCancelled else { return }
            found = results ?? []
            message = found.isEmpty ? L(results == nil ? "spotlight.failed" : "spotlight.none") : nil
        }
    }
}

private struct NativeCallView: View {
    let handle: CallHandle
    private var call: JitsiCallSession { handle.call }
    let title: String
    /// The call's room, its chat shown beside the call on demand.
    @State var chat: RoomModel?
    @State var outgoing: Bool
    let waitForPeer: Bool
    let resolveChat: (String) -> RoomModel?
    let close: () -> Void
    @State private var openingTeams = false
    @State private var linkFailed = false
    @State private var tone: AVAudioPlayerBox?
    @State private var held: AVAudioPlayerBox?
    @State private var ringingSince = Date()
    @State private var microphoneSettings = false
    @State private var state: JitsiCallState?
    @State private var connectedAt: Date?
    @State private var chatShown = false
    @State private var expanded: (id: String, screen: Bool)?
    @State private var staged: [URL] = []
    @State private var picker = false
    @State private var modals = ModalCenter()
    private let tick = Timer.publish(every: 0.3, on: .main, in: .common).autoconnect()

    var body: some View {
        HStack(spacing: 0) {
            callBody
            if chatShown, let chat {
                Divider()
                VStack(spacing: 0) {
                    MessageList(model: chat)
                    if !chat.writingLocked { Composer(model: chat, staged: $staged) }
                }
                .frame(width: 340)
                .background(Vibe.night)
            }
        }
        .overlay { ModalHost() }
        .environment(modals)
    }

    private var callBody: some View {
        VStack(spacing: 14) {
            HStack(spacing: 8) {
                Image(systemName: "phone.fill")
                Text(title).font(.vibe(17, .heavy)).lineLimit(1)
                if chat != nil {
                    Spacer()
                    Button { chatShown.toggle() } label: { Image(systemName: "bubble.left.and.bubble.right") }
                        .buttonStyle(.borderless)
                        .help(L("voice_session.open_chat"))
                }
            }
            Text(status)
                .multilineTextAlignment(.center)
                .font(.vibe(13, .bold))
                .foregroundStyle(state?.connected == true && state?.ended != true ? Vibe.mint : Vibe.muted)
            if state?.ended != true, let state {
                if let shared = state.shareLabel {
                    ShareStrip(text: shared, live: true) { Task { await call.stopScreenShare() } }
                } else if let notice = state.shareNotice {
                    ShareStrip(text: notice, live: false) { call.dismissShareNotice() }
                }
            }
            if state?.ended == true {
                Spacer()
                if call.isTeams(), state?.transferLabel == nil {
                    teamsActions
                } else {
                    Button(L("call.close"), action: close).buttonStyle(.borderedProminent)
                }
                Spacer()
            } else {
                let members = state?.members ?? []
                // Someone else's screen before this side's own, which it sees anyway.
                if let peer = state?.transferPeer {
                    TransferPicker(call: call, peer: peer).id(peer)
                } else if let expanded, let member = members.first(where: { $0.id == expanded.id }) {
                    VoiceVideo(call: call, member: member, screen: expanded.screen,
                               zoomable: expanded.screen && call.isTeams())
                        .background(.black)
                        .overlay(alignment: .topTrailing) {
                            Button { self.expanded = nil } label: { Image(systemName: "arrow.down.right.and.arrow.up.left") }
                                .buttonStyle(.borderless)
                                .padding(10)
                                .background(.black.opacity(0.6), in: Circle())
                                .padding(10)
                                .help(L("voice_session.exit_fullscreen"))
                                .keyboardShortcut(modals.isEmpty ? KeyboardShortcut.cancelAction : nil)
                        }
                        .overlay {
                            if expanded.screen && member.local && state?.sharingLive == true {
                                Rectangle().strokeBorder(Vibe.alert, lineWidth: 3).allowsHitTesting(false)
                            }
                        }
                        .onTapGesture(count: 2) { self.expanded = nil }
                } else if let sharer = members.first(where: { $0.screen && !$0.local }) ?? members.first(where: \.screen) {
                    let live = sharer.local && state?.sharingLive == true
                    HStack(spacing: 12) {
                        ZStack {
                            RoundedRectangle(cornerRadius: 20).fill(Vibe.night)
                            VoiceVideo(call: call, member: sharer, screen: true, waiting: sharer.screenWaiting)
                                .clipShape(RoundedRectangle(cornerRadius: 18))
                        }
                        .expandVideo { expanded = (sharer.id, true) }
                        .overlay(alignment: .topTrailing) {
                            if call.isTeams() && !sharer.local {
                                Button { handle.viewer.show(call, member: sharer) } label: {
                                    Image(systemName: "rectangle.on.rectangle")
                                }
                                .buttonStyle(.borderless)
                                .padding(8)
                                .background(Vibe.ink.opacity(0.7), in: Circle())
                                .padding(.top, 10)
                                .padding(.trailing, 54)
                                .help(L("call.share_window"))
                                .accessibilityLabel(L("call.share_window"))
                            }
                        }
                        .overlay {
                            RoundedRectangle(cornerRadius: 20)
                                .strokeBorder(live ? Vibe.alert : Vibe.line, lineWidth: live ? 3 : 2)
                                .allowsHitTesting(false)
                        }
                        ScrollView {
                            VStack(spacing: 10) {
                                ForEach(members, id: \.id) { member in
                                    tile(member).frame(width: 176, height: 99)
                                }
                            }
                        }
                        .frame(width: 176)
                    }
                } else {
                    GeometryReader { geometry in
                        let arranged = arrangeTiles(members.count, in: geometry.size)
                        let columns = max(1, arranged.columns), tile = arranged.tile
                        let rows = stride(from: 0, to: members.count, by: columns)
                            .map { Array(members[$0..<min($0 + columns, members.count)]) }
                        VStack(spacing: 12) {
                            ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
                                HStack(spacing: 12) {
                                    ForEach(row, id: \.id) { member in
                                        self.tile(member).frame(width: tile.width, height: tile.height)
                                    }
                                }
                            }
                        }
                        .frame(width: geometry.size.width, height: geometry.size.height)
                    }
                }
                holdControls
                HStack(spacing: 14) {
                    let muted = !(state?.microphone ?? true)
                    let deafened = state?.deafened ?? false
                    VoiceControlButton(icon: muted ? "mic.slash.fill" : "mic.fill", off: muted,
                                       help: muted ? "voice_session.unmute" : "voice_session.mute") {
                        Task { await call.setMicrophone(enabled: muted) }
                    }
                    Button { microphoneSettings.toggle() } label: { Image(systemName: "slider.horizontal.3") }
                        .help(L("voice_menu.input_volume"))
                        .popover(isPresented: $microphoneSettings) {
                            VStack(alignment: .leading) {
                                Toggle(L("voice_settings.noise"), isOn: Binding(
                                    get: { state?.noiseSuppression ?? true },
                                    set: { value in Task { await call.setNoiseSuppression(enabled: value) } }))
                                Text(L("voice_menu.input_volume"))
                                Slider(value: Binding(get: { state?.inputVolume ?? 1 },
                                                      set: { value in Task { await call.setInputVolume(volume: value) } }),
                                       in: 0...2)
                            }.padding().frame(width: 280)
                        }
                    VoiceControlButton(icon: deafened ? "speaker.slash.fill" : "headphones", off: deafened,
                                       help: deafened ? "voice_session.undeafen" : "voice_session.deafen") {
                        Task { await call.setDeafened(deafened: !deafened) }
                    }
                    if state?.canCamera == true {
                        let camera = state?.camera ?? false
                        VoiceControlButton(icon: camera ? "video.fill" : "video.slash.fill", on: camera,
                                           help: camera ? "voice_session.camera_off" : "voice_session.camera_on") {
                            Task { await call.setCamera(enabled: !camera) }
                        }
                    }
                    if state?.canScreen == true {
                        let sharing = state?.sharing ?? false
                        VoiceControlButton(icon: "rectangle.inset.filled.on.rectangle", on: sharing,
                                           help: sharing ? "voice_session.stop_screen" : "voice_session.share_screen") {
                            if sharing { Task { await call.stopScreenShare() } } else { picker = true }
                        }
                        .modalOverlay(isPresented: $picker, style: .sheet(width: 680, height: 520)) {
                            SharePicker(target: ShareTarget(call), minimize: call.isTeams() ? handle.minimize : nil)
                        }
                    }
                    if call.isTeams() && connectedAt == nil {
                        Button(L("voice.cancel"), role: .cancel, action: close)
                    } else {
                        VoiceHangUpButton(help: "call.hang_up", action: close)
                    }
                }
            }
        }
        .padding(18)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Vibe.ink)
        .onAppear {
            if outgoing {
                ringingSince = Date()
                if waitForPeer {
                    tone = AVAudioPlayerBox("ringback")
                    tone?.play(loop: true)
                }
            }
        }
        .onDisappear { tone?.stop(); tone = nil; held?.stop(); held = nil }
        .onReceive(tick) { _ in
            let next = call.state()
            handle.viewer.update(next)
            handle.updateShare(next)
            if chat == nil, let rid = call.teamsRoom(), let resolved = resolveChat(rid) { chat = resolved }
            let answered = waitForPeer && next.members.contains { !$0.local }
            if next.ended || answered || next.reconnecting || Date().timeIntervalSince(ringingSince) >= 90
                || (!waitForPeer && !next.ringing) {
                tone?.stop()
                tone = nil
            } else if outgoing && !waitForPeer && next.ringing && tone == nil {
                tone = AVAudioPlayerBox("ringback")
                tone?.play(loop: true)
            }
            if next.connected && connectedAt == nil { connectedAt = Date() }
            // A two-person call rings back, then ends with the other person: no hold music.
            let hold = next.holdLabel == nil && CallSounds.holdMusic(alone: next.alone, ringing: outgoing || waitForPeer || tone != nil)
            if hold != (held != nil) {
                held?.stop()
                held = hold ? AVAudioPlayerBox("hold-music") : nil
                held?.play(loop: true)
            }
            if let expanded, !next.members.contains(where: {
                $0.id == expanded.id && (expanded.screen ? $0.screen : $0.camera)
            }) { self.expanded = nil }
            state = next
            // Hung up here: nothing to show. Lost for good: the reason stays until closed.
            if next.ended && next.endedReason == nil { close() }
        }
    }

    @ViewBuilder
    private var holdControls: some View {
        if let state, state.holdButton != nil || state.resumeButton != nil || state.backButton != nil
            || state.transferButton != nil || state.canCancelTransfer {
            HStack(spacing: 8) {
                if let label = state.holdButton { Button(label) { call.holdCall() } }
                if let label = state.resumeButton { Button(label) { call.resumeCall() } }
                if let label = state.backButton { Button(label) { call.backToCall() } }
                if let label = state.transferButton { Button(label) { call.chooseTransfer() } }
                if state.canCancelTransfer { Button(L("voice.cancel")) { call.cancelTransfer() } }
            }
            .buttonStyle(.bordered)
        }
    }

    @ViewBuilder
    private var teamsActions: some View {
        if let label = call.teamsRetryLabel() {
            Button(L(label), action: retry).buttonStyle(.borderedProminent)
        }
        if call.teamsRoom() != nil {
            Button(L("call.open_teams")) { openingTeams = true }
                .disabled(openingTeams)
                .task(id: openingTeams) {
                    guard openingTeams else { return }
                    let link = await call.teamsLink()
                    guard !Task.isCancelled else { return }
                    openingTeams = false
                    guard let link, let url = URL(string: link), url.scheme == "https",
                          teamsCallAllowed(url: link) else { linkFailed = true; return }
                    linkFailed = !NSWorkspace.shared.open(url)
                }
            if linkFailed { Text(L("links.unavailable")) }
        }
        Button(L("call.close"), action: close)
    }

    private func retry() {
        let previous = call
        guard let next = previous.retryTeams(title: title) else { return }
        handle.viewer.close()
        handle.call = next
        Task { await previous.leave() }
        state = nil
        connectedAt = nil
        openingTeams = false
        linkFailed = false
        expanded = nil
        ringingSince = Date()
        outgoing = next.teamsOutgoing()
    }

    /// Someone: their camera filling the tile, else their initial.
    private func tile(_ member: VoiceMember) -> some View {
        VoiceTileFace(member: member, named: true) {
            if member.camera {
                VoiceVideo(call: call, member: member, fill: true)
                    .clipShape(RoundedRectangle(cornerRadius: 16))
                    .expandVideo { expanded = (member.id, false) }
            } else {
                SpeakingAvatar(member: member, size: 96)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    private var status: String {
        if let transfer = state?.transferLabel { return transfer }
        if let reason = state?.endedReason { return L("call.ended", ["reason": reason]) }
        if let hold = state?.holdLabel { return hold }
        if state?.reconnecting == true { return L("voice_session.reconnecting") }
        if let progress = state?.progressLabel { return progress }
        guard state?.connected == true, let at = connectedAt else { return L("call.connecting") }
        if (state?.members ?? []).allSatisfy(\.local) { return L("call.waiting") }
        let seconds = Int(Date().timeIntervalSince(at))
        return String(format: "%d:%02d", seconds / 60, seconds % 60)
    }
}
