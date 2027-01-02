# Calls

This page is the **Rocket.Chat** path. A Vibez server has no video conference since
2026-10-06: its rooms call through voice sessions, see [voice](voice.md).

Video calls use the conference provider configured on the Rocket.Chat server (Jitsi on the target server). Both apps only start and join calls over REST and render the provider's web page in an embedded browser locked to the call's origin: a full-screen WebView on mobile (the app's single WebView exception) and a dedicated call window on desktop.

## Server contract

- `POST video-conference.start {roomId}` creates the conference **and** posts the call message (`t: 'videoconf'`) in the room, returning `data.callId`. That message is how the other members learn of the call: mobile ringing (`VideoConf_Mobile_Ringing`) is off on the target server.
- `POST video-conference.join {callId[, state: {cam, mic}]}` returns the provider URL to open, with the Jitsi JWT in it when the server requires one.
- `GET video-conference.capabilities` is the availability probe: `400 no-videoconf-provider-app` when no provider is installed (the local Docker server), and the call buttons stay hidden.
- `GET video-conference.info {callId}` (GTK and mobile) gives the call's own URL, used for the shareable link, cut before its query and fragment so the joiner's `jwt` never leaves (GTK `call::meeting_link`, mobile `withoutToken` in `lib/call.ts`). Its record (`rid`, `status` 0 calling, 1 started, 2 expired, 3 ended, 4 declined, `endedAt`, `createdBy`, `users` who joined) is what ringing reads (below). An unknown call answers 400 `invalid-params` (probed on 8.5.1, 2026-10-10).
- `POST video-conference.cancel {callId}` declines a direct call still calling. On the bench without a provider it marks the call declined, then answers 400 `video-conf-provider-unavailable` (probed 2026-10-10): the answer does not say whether it worked.
- **Any member can post a `videoconf` message**: `chat.sendMessage` accepts `t: 'videoconf'` with any `video_conf` block and `callId` (probed on 8.5.1, 2026-10-10). The message proves nothing; the call's record does.
- No DDP method is involved: REST to act, as everywhere ([../architecture/rocket-chat.md](../architecture/rocket-chat.md)).

**Availability probe caching.** Both apps remember the answer per server for the session: a definite "no" (a 4xx other than 401) sticks, a network failure (`status 0`) or a refused token (401) is not remembered, so a later room opening retries. When unsure the button is hidden: a missing button beats one that fails on tap. Mobile: `probeCallAvailable` / `memoizedCallAvailable` in `lib/call.ts`, cleared by `forgetCallAvailability` at session end (the store is module-level, so it was per process before). Desktop: `Session::call_available`.

## Why a WebView

ROADMAP §4.2 forbids WebViews in the mobile app, with one bounded exception: the call screen. Jitsi is a web app; its native SDK (`@jitsi/react-native-sdk`) targets React Native ~0.79 and bundles `react-native-webrtc`, a fragile bet under the New Architecture on RN 0.86. The bounds are non-negotiable: **one route**, and **navigation locked to the origin the server named**. The reason for the lock: while in a call the app holds camera and microphone, and on Android `react-native-webview` grants a page's `getUserMedia` without a prompt whatever its origin, so navigation is the only lever. Video links elsewhere stay native cards. See [DEC-20261218-190b18](../decisions/DEC-20261218-190b18-mobile-webview-bounded.md).

The desktop applies the same exception with the same bounds (2026-09-30), and there camera and microphone are also granted per origin.

## Mobile

- **Entry points.** The room header's video call button (`ui/roomHeader.tsx`, the camera icon, as on the desktop) and the profile sheet's Call button (`app/profile.tsx`, which opens or creates the DM first) call `startConference`, then push `/call/[callId]` with the room name as title. A call message renders as `CallCard` (`ui/messageRow.tsx`) with a Join button when its `callId` was extracted from the message block (`callId`, `lib/normalize.ts`); older messages without it show only the label.
- **Call screen** `app/call/[callId].tsx`:
  - asks `CAMERA` and `RECORD_AUDIO` up front (Android) so the system prompt appears before the call, not in the middle; a refusal does not block the call;
  - calls `joinConference`; a URL whose origin cannot be read is refused rather than loaded unguarded;
  - appends `#config.disableDeepLinking=true` so `meet.jit.si` skips its "open in the app" interstitial, which tried an `intent://` link and failed with `ERR_UNKNOWN_URL_SCHEME`;
  - sends an ordinary mobile Chrome user agent (without `; wv`), because Jitsi restricts WebViews it identifies;
  - `originWhitelist={[origin]}` plus `onShouldStartLoadWithRequest` allowing only `about:blank` and `sameOrigin(url, origin)` (`packages/provider-api/src/origin.ts`, a regex origin parser, because React Native's `URL` polyfill never throws and returns `''` for `origin`);
  - `setSupportMultipleWindows={false}` keeps `target=_blank` links in the view, `mediaPlaybackRequiresUserAction={false}`, iOS `mediaCapturePermissionGrantType="grant"`;
  - hanging up leads Jitsi to a `close` page, detected in `onNavigationStateChange` to return to the room; the End button is the guaranteed exit; load errors offer Retry.
  - once the conference URL is loaded, holds the call in the voice module's `CallService` (`VoiceNative.holdCall`, released on leaving the screen): a microphone foreground service, camera type added when granted, behind an ongoing `CallStyle` notification whose Hang up emits `hangUp` and closes the screen, a tap bringing the app back. Without it Android silences a background app's capture (while-in-use permissions) and freezes the process, which dropped the conference as soon as the app went behind or the phone locked. `react-native-webview` never pauses the WebView itself (`onHostPause` is empty). iOS enables background audio, holds a voice chat audio session and offers Hang up in a local notification. Call continuity while locked still needs an iPhone check.
- An expired session redirects to `/login`.

## Desktop

- **Native Jitsi recovery (2026-11-05)**: a native call lost on the way (socket, media or the call server) is joined again while the window shows "Reconnecting…"; one that ends otherwise than by hanging up keeps the window with the reason. See [native-calls](../architecture/native-calls.md#long-calls-what-ended-them-and-recovery-2026-11-05).
- **Native Jitsi (GTK, 2026-11-02)**: a Rocket.Chat call whose meeting host serves a Jitsi Meet `config.js` opens `native_call.rs` instead of the call window: the voice sidecar joins the conference itself (rv-call's signalling, libwebrtc media), with the others' cameras and screens and this side's (2026-11-12, below); no sidecar or a failed join falls back to the call window below. A kChat kMeet call takes the same path since 2026-11-02, its `?jwt=` read off the answer's URL as the conference token (`voice::meeting_token`); not yet run against kMeet live. See [native calls](../architecture/native-calls.md#implementation-status).

- **Entry points** (`rv-gtk/src/chat.rs`): the header call button (shown only for writable rooms whose server passes `call_available`), the profile dialog's Call button (opens the DM, then starts), and the call card's Join (`RowEvent::JoinCall`). `Session::start_call` chains start and join. The card also has an info action (`RowEvent::CallInfo`): `call_window::info` shows the meeting link without the joiner's token (`call::meeting_link` drops the query), to copy or open in the browser.
- **Origin rule** in `rv-core/src/call.rs`, a port of `origin.ts`: `allowed` admits the call's origin, `about:blank`, `about:srcdoc` and `blob:` URLs of that origin. The authority is compared as written, userinfo included, so `https://server@evil` never passes for `https://server`.
- **Windows** (`rv-native/src/windows_call.rs`): WebView2 in its own Win32 window. `PermissionRequested` allows camera and microphone only for an allowed, non-`about:` URI and denies everything else; `NavigationStarting` cancels a disallowed navigation and, if the user initiated it, opens it in the browser; `NewWindowRequested` is always handled by sending http(s) to the browser. `ProcessFailed` reloads the page when its render process died and starts a new engine in the same window when the browser process did, each failure logged with its kind, reason and exit code; the window's events (`native: call ...`) go to standard output for the smoke run and to `rocket-vibe.log`. `rv_native::close_call_windows` closes every engine before the app ends.
- **macOS** (`rv-native/src/macos_call.rs` for GTK, `macos/Sources/RocketVibe/CallWindow.swift` for SwiftUI through `callAllowed` from `rv-ffi`): WKWebView in an `NSWindow`, media capture granted per origin with the same rule, other navigations cancelled and opened with `NSWorkspace`. Info.plist carries the camera and microphone usage strings.
- **Linux** (`rv-gtk/src/call_window.rs`): no embedded engine, because distributions build WebKitGTK without WebRTC (`RTCPeerConnection` absent on Fedora 44 and Arch). The call opens as an app window (`--app=<url>`) of the first Chromium-family browser found in `PATH` (Chromium, Chrome, Brave, Edge, Vivaldi), with a dedicated profile under the user data dir and `--class=rocket-vibe-call`. Because the browser ignores `--class` on Wayland and derives an app id from the URL, `name_window` writes hidden `.desktop` entries (`call::app_window_id`, read from Chromium's `set_app_id`) so the window gets the app's icon, and removes stale ones. No such browser: the default browser takes the call and a toast says so.
- Any failure to open the window falls back to the browser with the `call.in_browser` toast.

## Slack huddles

A huddle runs natively first, in the same call window as a native Jitsi call: `rooms.join` hands out Amazon Chime credentials and the voice engine joins (GTK, SwiftUI through the `rv-voice` sidecar, Android over JNI). No sidecar, or a join that fails, opens the huddle's page as before ([Slack session](../architecture/slack-session.md#people-emoji-and-huddles)). Chime mixes the audio, so a person's own volume cannot be set. The others' cameras and shared screens show (GTK, SwiftUI through the same sidecar, and Android) and GTK and Android send this side's camera; GTK and SwiftUI share this side's screen, as Slack's web client does, under a second attendee on a socket and peer connection of its own, and Android does not yet. Video and the screen share were built from a capture and is not yet run against a live huddle. Mechanism and what was run live: [native calls](../architecture/native-calls.md#slack-huddles-over-chime-audio-2026-11-06), its video [here](../architecture/native-calls.md#slack-huddles-over-chime-video-2026-11-24).

## Teams

On Android, GPUI, GTK and SwiftUI, choose **Hold** in a connected one-to-one call when Teams offers it. The call stops capture, playback and screen sharing. You can mute or unmute, leave, or choose **Resume** even while Teams is confirming Hold. The timer starts when Teams accepts. After Resume your microphone choice and camera return. Start a new share if needed.

On Android, GPUI, GTK and SwiftUI, choose **Transfer** to put the call on hold and search for a colleague by name or email. Check both names before confirming. An unanswered call may reach voicemail. **Cancel** leaves the call on hold. If the transfer fails, retry or resume. Ending your call after acceptance may still let the transfer go through. A completed transfer or an unknown outcome stays on screen until you close it.

The sharing notice confirms that capture stopped as soon as you chose Hold. It stays visible even if Teams refuses the request.

If Hold fails, the other person cannot hear you. Choose **Retry** on Android or **Try again** on desktop if available or **Back to the call** to return without placing them on hold. If Resume fails, the call stays on hold until you retry successfully. If Teams replaces the call while held, **Back to the call** returns to the new call. Older Android builds without native hold support and the iOS app omit these controls.

When the other person puts a one-to-one Teams call on hold, the call shows their name if available and stops your screen share, including shared sound. Start a new share after the call resumes. In a meeting, the person on hold has a label beside their name and everyone else can keep sharing.

If Teams moves a one-to-one call to a media server, the call can stay connected after the other person leaves. Android, GPUI, GTK and SwiftUI show “You're the only one left in the call” until someone rejoins. You can wait or hang up.

When sharing a whole display, **Minimize the call window when sharing starts** is checked by default. Uncheck it to keep the controls in view. Choosing a specific window leaves the call window alone. Where the system chooses the source (Wayland), the option starts unchecked and applies before the system picker opens. Each new share starts with the default. The call stays connected. This is a request to the desktop window manager. The call can still appear during the transition, if minimization is ignored or if you restore it. Share a specific window to limit capture (DEC-20270102-faf139).

A red outline in the call marks your own live Teams screen preview, including full screen. It appears once Teams accepts and capture produces a picture. It disappears while reconnecting and when sharing ends. On mobile it follows the preview into the small card beside another presentation. Indicators on the actual desktop or other apps remain under system control (DEC-20270102-46ff94).

On desktop, choose **Open shared screen in a new window** beside the full-screen button on someone else's presentation. Move or resize the window, zoom in or drag the picture while keeping the call controls in the original window. The same button brings the viewer back to the front. Escape or closing the viewer leaves the call running. The viewer closes when the presentation stops, someone takes over or the call ends (DEC-20270101-d7b863).

To read small text, expand the shared screen. On desktop use the minus, plus and fit buttons, then drag the picture. GPUI and GTK also accept the mouse wheel. SwiftUI accepts a pinch. On mobile, pinch or double-tap the incoming picture, or use the buttons. Drag to move around and double-tap again or choose Fit to see the whole screen. One tap still closes full screen. Zoom affects only your view (DEC-20270101-c1ed79).

If someone is already presenting, choose **Share instead** to replace their screen. On desktop the question follows the app's share picker. On mobile it comes before the system capture prompt. Cancel or dismiss the question to leave the presentation alone. If the presenter changes before you confirm, choose Share again. Stop sharing still works in one step (DEC-20270101-36111a).

For moving content, select 30 fps in the screen quality options. The default remains 15 fps. GPUI, GTK and SwiftUI can receive up to 30 fps from another Teams presenter. In a meeting both mobile and desktop ask for up to 30 fps. A slower source or a lower limit from Teams still wins (DEC-20270101-47c473).

In GPUI and GTK on Linux and Windows, start sharing and wait for Teams to accept. Then choose whether to include sound. A Windows window share captures the selected app. A whole display or a Linux share captures all other apps, including ones you cannot see. The call and the client's own sounds are excluded. Mute or deafen pauses shared sound too. Unmute with deafen off to resume, or stop sharing sound to keep the picture alone. Each new share starts silent (DEC-20270101-804667).

On desktop, Teams rings and call updates use the same proxy settings as chat requests. This applies to signalling only. Audio, video and shared screens use their own media connections (DEC-20270101-514265).

A phone number, personal account or group without a named chat can still ring. Desktop and mobile keep the invitation under its own call ID when no chat can be derived. They show the caller, label groups and let the recipient decline even if the invitation has no usable answer. Answering uses the invitation directly. The call window has no chat button in this case. See [DEC-20270101-a7c2d5](../decisions/DEC-20270101-a7c2d5-teams-roomless-calls.md).

Shared screens retain their proportions. Desktop fits the source inside 1920 × 1080. Android fits either orientation within a 1920-pixel long edge and a 1080-pixel short edge, following the captured region on Android 14 and later and display configuration changes on earlier versions. A lower selected quality or a limit from Teams still applies. Both senders ask WebRTC to preserve resolution when bandwidth falls. See [DEC-20270101-6e1975](../decisions/DEC-20270101-6e1975-teams-share-quality.md).

Desktop and mobile remember the last 200 correlation IDs for calls that have ended or were answered elsewhere, even when the cancellation arrives before the invitation. A delayed or duplicate invitation cannot restore the prompt or its answer link.

Every Teams call runs natively (its video below), on the account's own sign-in, in the same call window as a native Jitsi call: a call started in a chat; any call of a channel or a meeting chat (the one running there joined, else the meeting, a channel with neither starting one); and a group chat's call, the one running in the thread joined (a call card's Join, the call button, or its ring answered), else, from the call button, one placed ringing the chat's people, carried like a channel's through Teams' media server. See [native calls](../architecture/native-calls.md#teams-calls-placed-from-a-chat-audio-2026-11-06). A call the app cannot carry (no voice engine, no running call behind a Join, Teams refusing it) is never opened in a page any more (DEC-20261219-d39ffa, 2026-12-19): SwiftUI, GPUI, GTK and mobile keep the reason on the call screen with a retry action when there is a room to call. Open in Teams opens the available link in the browser. This replaces the earlier rule that Teams calls open in the app's call window on Teams' web app, never in the browser (user decision 2026-10-31): that window could never be signed in by the app and only showed Teams' logo. The links are unchanged: starting one in a chat is Teams' call link ringing the chat's people (`https://teams.microsoft.com/l/call/0/0?users=<upn,...>`, their sign-in names from the middle tier's short profiles); a call card's Join is a channel call's own link (`l/meetup-join/...`) or a chat's conversation page. An incoming Teams call rings with the same prompt as a Rocket.Chat or kChat call: Teams pushes it to a calling registration the apps make beside the chat one; Decline declines it in Teams; Accept answers it natively when its ring carries the offer, joins it when it is a group chat's, and otherwise goes the way a Join does. Mechanism: [teams](../architecture/teams.md) (Calls row).

## Video and the room's chat in a native call (2026-11-12)

To hide the other participants, expand a camera or shared screen with its corner button or a double click. GTK opens a fullscreen viewer. The macOS native call window gives its video area to the selected track and keeps the controls available. Escape, the restore button or a double click brings the participants back. On mobile tap a camera or shared screen, then tap again or go back. The choice only affects your view. See [Vibez voice](voice.md#expanding-a-video) for room calls.

The native call window (GTK `native_call.rs`, SwiftUI `NativeCallWindow.swift`) shows the others'
cameras in their tiles and a shared screen on a stage, and sends this side's camera (on macOS
through AVFoundation, the permission the SwiftUI app's own) and screen where the provider takes them: Jitsi and kMeet both,
Mattermost's Calls plugin a screen, and a camera where the plugin enables video. A WhatsApp call
(GTK) shows the peer's camera and sends this side's camera or screen as its one picture, the camera off
until turned on; a video call is answered in the app. A Teams call carried natively shows the other
person's camera and shared screen, and sends this side's camera and screen (GTK, SwiftUI and Android, not
yet run against Teams); in a channel's or meeting's call, up to four people's cameras and a shared
screen, asked of Teams' media server (GTK, SwiftUI and Android), and this side's camera and screen there go as Teams' web client sends them (GTK, SwiftUI and Android). A Slack huddle shows the others' cameras and screens and sends this side's camera (GTK and Android) and screen (GTK, SwiftUI and Android, as a session of its own). A header button opens the chat of the call's room beside the
call. Android's call screen (`app/call/[callId].tsx`) does the same with its stage and strip, and its chat
button opens the call's room over the call while it goes on. Mechanism:
[native calls](../architecture/native-calls.md#video-in-native-calls-2026-11-12), for WhatsApp
[its video](../architecture/native-calls.md#whatsapp-11-calls-video-2026-11-21), for Teams
[its video](../architecture/native-calls.md#teams-call-video-2026-11-23).

## Mattermost (Calls plugin)

A Mattermost server running the Calls plugin gets the room's call button where the channel's
calls are on (a free server: direct messages only), and its call posts become call cards (the
length once over). A call is the channel's, joined natively in the call window (GTK and SwiftUI
through the `rv-voice` sidecar, Android over JNI); screens are shared, and cameras where the plugin
enables video; there is no page to fall
back to, so a call that cannot be joined says so. A DM's running call rings like kChat's.
Mechanism: [native calls](../architecture/native-calls.md#mattermost-calls-plugin-audio-2026-11-11).

## kChat (kMeet)

kChat calls are kMeet meetings its server opens (`docs/MATTERMOST.md` §6.5): `POST /conferences {channel_id}` starts one and posts its `custom_call`, `POST /conferences/<id>/answer` joins one, both answering the meeting's `url` and a `jwt`. Both apps work as on Rocket.Chat: the room header's call button starts, the call card's Join answers the post's `conference_id`, and the call view opens `url?jwt=`. Since any member can post a `custom_call` with any URL, only an answer's URL on `https://kmeet.infomaniak.com` is opened, so the view's origin lock holds kMeet's origin. Mobile: `Provider.calls` (`providers/mattermost/kmeet.ts`), bound by `lib/providerCalls.ts`; desktop: `Session::start_call`, `join_call`, `call_link` (`mattermost::actions::start_conference`, `answer_conference`). An ended call is "📞 Call · duration".

## Ringing

If a second Teams invitation arrives while a prompt is open, it keeps its original deadline and action links. The next live invitation appears when the prompt closes. If a waiting caller hangs up or the invitation expires, the system receives a missed-call notice. Answering on another device clears that invitation silently. Desktop queues invitations per account. Mobile shares a queue across the open account and Android background connections. On desktop, an invitation during a live Teams call offers End and answer or Decline in the chat window and on notifications with actions. The call window stays in front. An unanswered second call leaves a missed-call notice. The first call continues until Teams attaches the second invitation and the new voice process is ready. A refused attachment leaves the first call and mute setting unchanged. On mobile, a compact banner leaves the in-call controls available. End and answer uses the invitation’s provider and keeps the existing call screen. The engine replaces its session only after attachment and offer validation. Android also offers the switch in the notification without opening a full-screen prompt.

On mobile, GPUI, GTK and SwiftUI, starting a Teams call from a room opens the call screen before asking for the call link. While connecting, Cancel closes the attempt. If Teams refuses the request or the media fails, the reason stays on screen until the user closes it or chooses Call again or Join again. A retry after answering calls the current room afresh. An invitation with only a temporary ring key has no callback destination. See DEC-20270101-def6dc, DEC-20270101-6bb0bb and DEC-20270101-715ca8.

During a Teams call, the desktop apps ask the computer to stay awake even when there is no keyboard or mouse input. The screen can still lock or turn off. Keeping the call window open after the call ends does not prolong the request.

On mobile and desktop, a hang-up from either side ends a running Teams call even during a stalled request. When Teams refuses a decline, the app tries again once with a fresh token on HTTP 401. A call that is already gone (404 or 410) needs no notice. Other failures tell the user that their other devices may still ring.

On Android, Teams calls ring for the open account and for accounts with [background reception](notifications.md) enabled. `lib/teamsRings.ts` keeps one prompt open and queues later invitations by account and call ID. `ui/backgroundTask.ts` and `ui/callRing.tsx` feed it from their respective connections. Switching to the account moves the ring from the notification to the prompt without extending the 60-second deadline (DEC-20270101-2dd914). Events 115 and 116 stop it. Decline uses the original provider. Outside an active call, Accept uses the native ring nonce and an opaque ID, switches accounts if necessary and passes the offer to the foreground provider. The provider transfers the pending call record with that exact event, retaining the original deadline and dropping the old offer. A stale answer cannot place a new call. See [DEC-20270101-bb34c0](../decisions/DEC-20270101-bb34c0-teams-background-ring.md).

A live call post can ring in a two-person room on Rocket.Chat and kChat
([DEC-20261218-d0d688](../decisions/DEC-20261218-d0d688-direct-call-ringing-client-side.md)).
kChat also delivers `conference_added` on the account channel for direct
and group conversations. The call id ties both signals to one ring. The app
ignores self calls, stale events, public and private channels and Do Not
Disturb. A matching deletion or my own connection, disconnection or denial
closes the ring, including when answered on another device. Closing a native
meeting sends `cancel` for an unjoined start, `leave` after joining or
`decline` for an unanswered invitation. Server closure needs no second request.

GTK also tracks a kMeet fallback window. It watches WebView2 or WKWebView on Windows or macOS and waits for a dedicated Chromium process on Linux, removing its temporary profile on exit. If only a normal browser tab is available, a small GTK window stays open with a Hang up button. Closing that window also finishes the meeting. The app cannot detect a tab closing in another application.

- **Trigger.** A `videoconf` message (kChat: a `custom_call` post still `calling`) seen live, not from a catch-up, younger than 40 s (`RING_MS`, Rocket.Chat's direct-call timeout), in a room whose other member is the caller. Each message rings once; a second call while one rings is not shown.
- **The record decides.** On Rocket.Chat, `video-conference.info` names the caller (`createdBy`: an unlicensed server posts the message as its provider's app user, not the caller), must be in the same room, not over, not joined by me; it is read again every 5 s (`RING_CHECK_MS`) and the ring stops when the call is over or I joined it from another device. My own call, from any of my devices, never rings. An edit of the kChat post to ended or missed also stops the ring.
- **Answers.** Accept stops the ring and opens the call as the call card's Join does. Decline sends `video-conference.cancel` (Rocket.Chat; its refusal is ignored) or `POST /conferences/<id>/decline` (kChat). Incoming prompts require an explicit answer: Escape, Back and backdrop clicks leave the prompt and ringtone active. Remote endings and account teardown close them without accepting or declining ([voice](voice.md), [parity](../parity.md)).
- **Mobile.** `lib/callRing.ts` (`CallRinger`, Node-pure, `lib/callRing.test.ts`), fed by `Provider.callSignal`: Rocket.Chat reads the room's new `lastMessage` in `rooms-changed` (the rooms not open are not streamed) and the open room's stream, Mattermost/kChat the translated `posted` and `post_edited`. `ui/callRing.tsx` (`CallRingHost` in `_layout`) shows `IncomingCallPrompt` (`ui/voice.tsx`) with the voice module's ringtone; on Rocket.Chat only while the app is in front, since the push rings it otherwise. `conferenceCheck` and `declineConference` are in `lib/call.ts`.
- **Mobile push.** Android: the FCM service rings a `videoconf` push of a direct room over the lock screen with the voice ring's `VoiceRinging` (ring id `call:<callId>`), after `chat.getMessage` (the block's `callId`), `rooms.info` (two members) and `video-conference.info`; Accept opens `rocketvibe://call-ring/<callId>?rid=&host=&nonce=` (`app/call-ring/[callId].tsx`): `VoiceRinging.show` mints the 128-bit `nonce` into the app's own preferences (`rv-ring-nonces`, until the ring's timeout plus two minutes) and the route consumes it once through the voice module (`consumeRingNonce`, `lib/ringNonce.ts`; its answer is reused for 5 s only, for a route rendered twice, so the same link fired again later is refused) before anything else, so a web page firing the same link lands on the room list, Decline goes through `NativeCallReceiver` and a WorkManager job. The shared `modules/voice/android/.../IncomingCallActivity.kt` blocks legacy and predictive Back; remote cancellation still finishes it. Current-source API 36 emulator instrumentation passes hardware Back, outside taps, explicit Decline and remote cancellation. Physical lock-screen and signed-in React Native screen qualification remain pending. On iOS the extension offers Accept and Decline on the time-sensitive alert. After unlock, `RingActions` verifies the direct room, caller and active call before minting a single-use answer link or declining. Delivery still needs an iPhone check. kChat sends no push to this app: it rings while the app runs. See [notifications](notifications.md).
- **Mobile, full-screen permission.** Android 14 and later can withdraw `USE_FULL_SCREEN_INTENT` (the user, or the Play Store for an app that is not a dialer): every ring then shows as a heads-up notification only, never over the lock screen. Settings > Notifications shows a card while `NotificationManager.canUseFullScreenIntent()` is false (`VoiceNative.fullScreenRings`, read again when the app comes back), its Allow opening `ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT` (`ui/settingsSections.tsx`, `FullScreenRingsCard`). It covers Vibez rings too.
- **Desktop.** `rv-core/src/call_ring.rs` (`Rings`, tested there) and `Session::ring` / `incoming_call` / `dismiss_call` / `decline_call`, fed by `stream-room-messages` (`__my_messages__`) and Mattermost's `posted` / `post_edited` (`MmSync::call_signal`), announced by `SessionEvent::CallRing`. GTK: `chat_call_ring.rs` shows `widgets::incoming_call_alert` over the ringtone, with `can_close(false)` blocking Escape and the app's backdrop hook. Explicit responses retire the active ring before `force_close`, so both buttons and notification actions work; remote endings and account teardown remove the ring first and close without answering. `window.rs::on_call_ring` adds, while the window is not active, a notification (`Notifier::show_call`: Accept and Decline on `org.freedesktop.Notifications`, a click opening the call card elsewhere). SwiftUI: `RingingCallPrompt` (`Voice.swift`) over `AppModel.ringingCall`, the ringtone and the dock bouncing, and a `call` notification category with Accept and Decline (`Notifier.showCall`).
- **Desktop, accounts not on screen.** A call ringing on a background account (`supervisor::Notice::Call`, and Vibez's voice rings as `Notice::Voice`) shows its own prompt naming the server (`voice_session.incoming_on`), with the ringtone (silent in that account's do not disturb) and, while the window is behind, the call notification. Accept switches to that account, then joins (`Session::join_call` and the call window, or `ChatPage::accept_voice_ring` / `AppModel.answer` for a voice ring); Decline acts on the background session without switching. A second Teams call on the same account waits for the current prompt to close. Opening the account hands its ring to its own prompt. GTK: `AppWindow::ring_background` uses the same non-dismissible incoming alert and preserves remote/account force closure. SwiftUI: `BackgroundCallPrompt` over `AppModel.backgroundCall` passes `dismissible:false` to its modal overlay, as do `IncomingCall` and `RingingCallPrompt`. The shared `ModalStack` guards the actual Cancel callback, so backdrop and Escape cannot hide a call but programmatic remote/account removal still works. Its Kit regression covers the guard; actual macOS screen qualification remains pending.

## Hold music

While this side is connected and nobody else is in the call, an original saxophone loop
plays softly (`assets/sounds/hold-music.ogg`, about -23 LUFS, well under the ringback);
it stops the moment someone joins and comes back when everyone else left. Requested by
the maintainer on 2026-12-19 in the spirit of Slack's huddle music, but the project's own:
synthesized by `scripts/sounds/generate.mjs` (`loungeSax`), no recording, nothing of Slack's
([DEC-20261219-894f35](../decisions/DEC-20261219-894f35-hold-music-while-alone.md)).

- **The rule** (`Snapshot::alone` and `Snapshot::hold_music` in rv-core, `lib/holdMusic.ts`
  on mobile): connected (not connecting nor reconnecting) and not ended, every participant
  either this side or this account on another device (the same identity); never while the
  call rings someone, the ringback having the floor; never in a two-person call (a Teams
  call placed from a chat, a WhatsApp call, a Vibez direct room), which rings back, then
  ends with the other person. A Slack huddle is joined, never rung back: it goes straight to
  the hold music while nobody else is there.
- **Where**: GTK `native_call.rs` (huddles, Jitsi and kMeet, Mattermost, Teams channel and
  meeting calls) and `chat_voice.rs::voice_rings` (a Vibez session outside a direct room, in
  the tone slot after the ringtone and the ringback); SwiftUI `NativeCallWindow.swift` and
  Kit's `VoiceModel.rings` (`VoiceTone.holdMusic`, `CallSounds`), reading rv-ffi's `alone`;
  Android and iOS the call screen (`app/call/[callId].tsx`) and the Vibez controller
  (`lib/voice.ts`, only the session it connected), through the voice module's `holdMusic`
  (`VoiceSounds.holdMusic`, the iOS engine's `sound("hold-music")`); web `Voice.holdMusic`
  (`src/voice.ts`), Vibez sessions only.
- **Turned off** in Settings > Voice, "Hold music" (on by default): `rv_core::voice_prefs`
  (`voice-hold-music`, shared by GTK and SwiftUI), SecureStore `voice-hold-music` on mobile,
  `localStorage` `rv-hold-music` on the web. A change applies to the call in progress.
- Not yet heard live: the loop was checked by its waveform (seam, loudness, peak), the rule
  by unit tests (rv-core, mobile, Kit).

## Parity

Start, join, call card with Join, profile Call: both apps ([parity](../parity.md) §12). Meeting info with the token-free link: GTK (dialog), mobile (the call card's "Meeting information", an alert with Copy and Open in the browser) and SwiftUI (the call card's info button). Ringing in a direct room in all three; delivery while the app is closed only on mobile, by the Rocket.Chat push. The origin lock is the same rule on Android, Windows and macOS; Linux delegates to a browser.

## Sources

- [`apps/desktop/crates/rv-gtk/src/native_call.rs`](../../apps/desktop/crates/rv-gtk/src/native_call.rs), apps/desktop/crates/rv-gtk/src/call_chat.rs
- [`apps/desktop/crates/rv-core/src/voice.rs`](../../apps/desktop/crates/rv-core/src/voice.rs) (`Snapshot::hold_music`), [`apps/mobile/lib/holdMusic.ts`](../../apps/mobile/lib/holdMusic.ts), [`scripts/sounds/generate.mjs`](../../scripts/sounds/generate.mjs) (`loungeSax`)
- [`crates/rv-call/src/chime/video.rs`](../../crates/rv-call/src/chime/video.rs), crates/rv-call/src/chime/client.rs, apps/desktop/voice/src/call.rs (huddle video and screen share)
- [`crates/rv-voice-mobile/src/call.rs`](../../crates/rv-voice-mobile/src/call.rs), apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/JitsiCall.kt (Android's huddle screen share and Teams group sending)
- [`packages/provider-teams/src/calling.ts`](../../packages/provider-teams/src/calling.ts)
- [`apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift`](../../apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift)
- [`apps/desktop/crates/rv-core/src/supervisor.rs`](../../apps/desktop/crates/rv-core/src/supervisor.rs)
- [`apps/desktop/crates/rv-gtk/src/window.rs`](../../apps/desktop/crates/rv-gtk/src/window.rs)
- [`apps/mobile/lib/call.ts`](../../apps/mobile/lib/call.ts)
- [`apps/mobile/lib/callRing.ts`](../../apps/mobile/lib/callRing.ts)
- [`apps/mobile/ui/callRing.tsx`](../../apps/mobile/ui/callRing.tsx)
- apps/mobile/app/call-ring/[callId].tsx
- [`apps/mobile/lib/ringNonce.ts`](../../apps/mobile/lib/ringNonce.ts)
- [`apps/mobile/plugins/with-fcm-deeplink.js`](../../apps/mobile/plugins/with-fcm-deeplink.js)
- [`apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/IncomingCallActivity.kt`](../../apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/IncomingCallActivity.kt)
- [`apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/CallService.kt`](../../apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/CallService.kt)
- [`apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceModule.kt`](../../apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceModule.kt)
- [`apps/mobile/ui/settingsSections.tsx`](../../apps/mobile/ui/settingsSections.tsx)
- [`apps/mobile/plugins/ios-notification-service/NotificationService.swift`](../../apps/mobile/plugins/ios-notification-service/NotificationService.swift)
- [`packages/provider-api/src/origin.ts`](../../packages/provider-api/src/origin.ts)
- [`apps/mobile/lib/normalize.ts`](../../apps/mobile/lib/normalize.ts)
- apps/mobile/app/call/[callId].tsx
- [`apps/mobile/app/profile.tsx`](../../apps/mobile/app/profile.tsx)
- [`apps/mobile/ui/roomHeader.tsx`](../../apps/mobile/ui/roomHeader.tsx)
- [`apps/mobile/ui/messageRow.tsx`](../../apps/mobile/ui/messageRow.tsx)
- [`apps/mobile/app.json`](../../apps/mobile/app.json)
- [`apps/desktop/crates/rv-core/src/call.rs`](../../apps/desktop/crates/rv-core/src/call.rs)
- [`apps/desktop/crates/rv-core/src/actions.rs`](../../apps/desktop/crates/rv-core/src/actions.rs)
- [`apps/desktop/crates/rv-core/src/session.rs`](../../apps/desktop/crates/rv-core/src/session.rs)
- [`apps/desktop/crates/rv-core/src/call_ring.rs`](../../apps/desktop/crates/rv-core/src/call_ring.rs)
- [`apps/desktop/crates/rv-gtk/src/chat_call_ring.rs`](../../apps/desktop/crates/rv-gtk/src/chat_call_ring.rs)
- [`apps/desktop/crates/rv-gtk/src/widgets.rs`](../../apps/desktop/crates/rv-gtk/src/widgets.rs)
- [`apps/desktop/crates/rv-gtk/src/notifier.rs`](../../apps/desktop/crates/rv-gtk/src/notifier.rs)
- [`apps/desktop/macos/Sources/RocketVibe/Voice.swift`](../../apps/desktop/macos/Sources/RocketVibe/Voice.swift)
- [`apps/desktop/macos/Sources/RocketVibe/Modals.swift`](../../apps/desktop/macos/Sources/RocketVibe/Modals.swift)
- [`apps/desktop/macos/Sources/RocketVibeKit/Modals.swift`](../../apps/desktop/macos/Sources/RocketVibeKit/Modals.swift)
- [`apps/desktop/macos/Tests/RocketVibeKitTests/ModalsTests.swift`](../../apps/desktop/macos/Tests/RocketVibeKitTests/ModalsTests.swift)
- [`apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift`](../../apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift)
- [`apps/desktop/crates/rv-gtk/src/call_window.rs`](../../apps/desktop/crates/rv-gtk/src/call_window.rs)
- [`apps/desktop/crates/rv-gtk/src/chat.rs`](../../apps/desktop/crates/rv-gtk/src/chat.rs)
- [`apps/desktop/crates/rv-gtk/src/rows.rs`](../../apps/desktop/crates/rv-gtk/src/rows.rs)
- [`apps/desktop/crates/rv-native/src/windows_call.rs`](../../apps/desktop/crates/rv-native/src/windows_call.rs)
- [`apps/desktop/crates/rv-native/src/macos_call.rs`](../../apps/desktop/crates/rv-native/src/macos_call.rs)
- [`apps/desktop/macos/Sources/RocketVibe/CallWindow.swift`](../../apps/desktop/macos/Sources/RocketVibe/CallWindow.swift)
- [`apps/desktop/data/macos/Info.plist`](../../apps/desktop/data/macos/Info.plist)
- [`ROADMAP.md`](../../ROADMAP.md)
