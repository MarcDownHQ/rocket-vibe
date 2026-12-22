import AppKit
import RocketVibeCore
import RocketVibeKit
import WebKit

/// A call in a window of the app, not a browser tab: the meeting page in
/// WKWebView. It stays on the call's origin (rv-core's rule, through
/// `callAllowed`): only that origin gets the camera and the microphone, and
/// any other address opens in the browser. A Teams call never opens here:
/// one the app cannot carry itself is said so, with Teams in the browser.
@MainActor
final class CallWindow: NSObject, WKUIDelegate, WKNavigationDelegate, NSWindowDelegate {
    private static var windows: [CallWindow] = []
    private let window: NSWindow
    private let web: WKWebView
    private let callURL: String
    private let huddle: Bool

    /// A Slack huddle runs natively first on `chat`'s account; failing that it
    /// opens signed in with `slackCookie`, its store kept in memory, and without
    /// the cookie it goes to the browser, signed in there.
    /// A Jitsi Meet or kMeet meeting runs natively first (`NativeCallWindow`,
    /// `displayName` its name there); its page opens when that cannot be done.
    /// A Teams call started in a chat (`teamsRoom`), or joined there (`teamsJoin`,
    /// a call card's Join), runs natively; failing that, `teamsElsewhere` says so.
    /// `room` and `app` put the room's chat beside a call carried natively.
    static func show(_ url: URL, title: String, slackCookie: String? = nil, displayName: String? = nil, chat: Chat? = nil,
                     teamsRoom: String? = nil, teamsJoin: Bool = false, room: String? = nil, app: AppModel? = nil) {
        let beside = room.flatMap { app?.callChat($0) }
        // A Mattermost Calls plugin call runs natively only: it has no page.
        if url.scheme == "mmcalls" {
            guard let chat else { return NSSound.beep() }
            Task {
                if let native = await chat.startPluginCall(callId: url.absoluteString, title: title) {
                    NativeCallWindow.show(native, title: title, chat: beside, app: app)
                } else {
                    NSSound.beep()
                }
            }
            return
        }
        if let teamsRoom, let chat {
            Task {
                let native: JitsiCallSession?
                if teamsJoin {
                    native = await chat.joinTeamsCall(rid: teamsRoom, title: title)
                } else {
                    native = await chat.startTeamsCall(rid: teamsRoom, title: title)
                }
                if let native {
                    NativeCallWindow.show(native, title: title, chat: beside, app: app,
                                          outgoing: !teamsJoin && !chat.teamsThreadCall(rid: teamsRoom))
                } else {
                    teamsElsewhere(url)
                }
            }
            return
        }
        let slack = url.scheme == "https" && slackHuddleAllowed(url: url.absoluteString)
        if slack, let chat {
            Task {
                if let native = await chat.startHuddleCall(callUrl: url.absoluteString, title: title) {
                    NativeCallWindow.show(native, title: title, chat: beside, app: app)
                } else {
                    show(url, title: title, slackCookie: slackCookie, displayName: displayName)
                }
            }
            return
        }
        if slack && slackCookie == nil {
            NSWorkspace.shared.open(url)
            return
        }
        if !slack && url.scheme == "https" && teamsCallAllowed(url: url.absoluteString) {
            teamsElsewhere(url)
            return
        }
        let finishMeeting: () -> Void = {
            guard let chat, url.host == "kmeet.infomaniak.com" else { return }
            Task { await chat.finishMeeting(link: url.absoluteString) }
        }
        if !slack && url.scheme == "https", let displayName {
            Task {
                if let native = await startJitsiCall(meetingUrl: url.absoluteString, displayName: displayName, title: title) {
                    NativeCallWindow.show(native, title: title, chat: beside, app: app, finishMeeting: finishMeeting)
                } else {
                    open(url, title: title, slackCookie: nil, finishMeeting: finishMeeting)
                }
            }
            return
        }
        open(url, title: title, slackCookie: slack ? slackCookie : nil, finishMeeting: finishMeeting)
    }

    static func showAnswered(_ url: URL, rid: String, title: String, app: AppModel) async {
        let legacy = app.provider?.legacy
        if let legacy, legacy.isTeams(), legacy.teamsCallAnswerable(rid: rid),
           let native = await legacy.answerTeamsCall(rid: rid, title: title) {
            NativeCallWindow.show(native, title: title)
            return
        }
        show(url, title: title, displayName: app.account?.username, chat: legacy,
             teamsRoom: legacy?.isTeams() == true ? rid : nil, teamsJoin: true)
    }

    /// A Teams call the app cannot carry: said so, with Teams in the browser.
    static func teamsElsewhere(_ url: URL) {
        let alert = NSAlert()
        alert.messageText = L("call.teams_elsewhere_title")
        alert.informativeText = L("call.teams_elsewhere")
        alert.addButton(withTitle: L("call.open_teams"))
        alert.addButton(withTitle: L("call.close"))
        if alert.runModal() == .alertFirstButtonReturn {
            NSWorkspace.shared.open(url)
        }
    }

    private var finishMeeting: (() -> Void)?

    private static func open(_ url: URL, title: String, slackCookie: String?, finishMeeting: (() -> Void)? = nil) {
        let call = CallWindow(url: url, title: title, slackCookie: slackCookie)
        call.finishMeeting = finishMeeting
        windows.append(call)
        call.window.makeKeyAndOrderFront(nil)
    }

    private init(url: URL, title: String, slackCookie: String?) {
        callURL = url.absoluteString
        huddle = slackCookie != nil
        let configuration = WKWebViewConfiguration()
        if slackCookie != nil { configuration.websiteDataStore = .nonPersistent() }
        web = WKWebView(frame: .zero, configuration: configuration)
        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1100, height: 720),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        super.init()
        window.title = title
        window.isReleasedWhenClosed = false
        window.contentView = web
        window.delegate = self
        window.center()
        web.uiDelegate = self
        web.navigationDelegate = self
        let cookie = slackCookie.flatMap { value in
            HTTPCookie(properties: [
                .name: "d", .value: value, .domain: ".slack.com", .path: "/", .secure: "TRUE",
                HTTPCookiePropertyKey("HttpOnly"): "TRUE",
            ])
        }
        if let cookie {
            web.configuration.websiteDataStore.httpCookieStore.setCookie(cookie) { [web] in
                web.load(URLRequest(url: url))
            }
        } else {
            web.load(URLRequest(url: url))
        }
    }

    private func allowed(_ address: String) -> Bool {
        if huddle { return slackHuddleAllowed(url: address) }
        return callAllowed(url: address, callUrl: callURL)
    }

    func windowWillClose(_ notification: Notification) {
        finishMeeting?()
        web.stopLoading()
        web.loadHTMLString("", baseURL: nil)
        CallWindow.windows.removeAll { $0 === self }
    }

    func webView(
        _ webView: WKWebView,
        decideMediaCapturePermissionsFor origin: WKSecurityOrigin,
        initiatedBy frame: WKFrameInfo,
        type: WKMediaCaptureType
    ) async -> WKPermissionDecision {
        let address = origin.port > 0
            ? "\(origin.protocol)://\(origin.host):\(origin.port)"
            : "\(origin.protocol)://\(origin.host)"
        return allowed(address) ? .grant : .deny
    }

    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction
    ) async -> WKNavigationActionPolicy {
        let target = navigationAction.request.url?.absoluteString ?? ""
        if allowed(target) || (huddle && navigationAction.targetFrame?.isMainFrame == false) {
            return .allow
        }
        if let url = navigationAction.request.url, url.scheme == "https" || url.scheme == "http" {
            NSWorkspace.shared.open(url)
        }
        return .cancel
    }

    func webView(
        _ webView: WKWebView,
        createWebViewWith configuration: WKWebViewConfiguration,
        for navigationAction: WKNavigationAction,
        windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        if let url = navigationAction.request.url, url.scheme == "https" || url.scheme == "http" {
            NSWorkspace.shared.open(url)
        }
        return nil
    }

    func webViewDidClose(_ webView: WKWebView) {
        window.close()
    }
}
