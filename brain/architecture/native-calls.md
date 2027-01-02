# Native calls (research, 2026-11-02)

The goal: calls on Teams, Rocket.Chat (Jitsi), kChat (kMeet) and Slack (huddles) carried
by the apps themselves, with no web page, no WebView and no browser: our own signalling
client per provider, our own WebRTC media, the existing call UI. This page records what the
research and the captures established, the architecture chosen, what is built ("Implementation
status": Jitsi and kMeet, Slack huddles, Teams calls placed from a chat, Mattermost's Calls plugin, WhatsApp direct and group calls, video, Teams' video), the order, and the captures still owed.
The fallback (a call window on the provider's web page; for Teams, since 2026-12-19, a message with
Open in Teams in the browser instead) is in [../features/calls.md](../features/calls.md); the decision is [DEC-20261218-b82117](../decisions/DEC-20261218-b82117-calls-go-native-on-every-provider.md).

## What the apps already ship

- **Desktop**: the `rv-voice` sidecar (`apps/desktop/voice`) links `livekit` 0.9.3, which
  re-exports `libwebrtc` 0.3.50 as `livekit::webrtc`: a full PeerConnection API (offer and
  answer, SDP, data channels, native audio and video sources). The audio chain in
  `audio.rs` (cpal, echo cancellation, RNNoise, voice gate, per-person mix) does not depend
  on LiveKit. The sidecar speaks JSON lines (`crates/rv-voice-protocol`). GStreamer is not
  linked anywhere in the desktop app.
- **Android**: Vibez voice is the local Kotlin module `modules/voice` over
  `io.livekit:livekit-android`, which bundles its own libwebrtc build with the `org.webrtc`
  PeerConnection API (ROADMAP §4.2 "1b"). `crates/rv-voice-mobile` is only RNNoise over
  JNI. Other providers therefore need no new native WebRTC dependency, and the
  `react-native-webrtc` and Jitsi RN SDK paths ROADMAP §4.2 rejects stay rejected.

## Architecture

- **`crates/rv-call`** (pure Rust, no media): one `CallSignaling` trait (join, leave, the
  local offer or answer, remote descriptions, ICE servers, roster, mute state, data-channel
  messages) with one adapter per protocol: `jitsi`, `chime`, `teams`, and `livekit` (the
  existing Vibez path, untouched).
- **Desktop**: `rv-voice` gains a generic connection mode driving `livekit::webrtc` from the
  adapter, and `rv-voice-protocol` a provider-tagged `connect`. The audio chain, devices,
  noise removal, participant and speaking events, the GTK and SwiftUI voice UI and the ring
  prompt are reused as they are.
- **Android**: `rv-call` over JNI as `rv-voice-mobile` is; a Kotlin `GenericCallEngine`
  beside `VoiceEngine` on the bundled `org.webrtc`; `VoiceService` and the call-style
  notification reused.
- **Fallback**: each adapter replaces the provider's call window only once proven; the
  WebView stays as the fallback until then, after which the ROADMAP §4.2 exception shrinks.

## Rocket.Chat (Jitsi) and kChat (kMeet): one adapter

Both are Jitsi Meet: XMPP over the server's `xmpp-websocket`, a MUC room, the focus
(Jicofo) sends a Jingle `session-initiate` once a second participant joins (alone in the
room no media session opens), the client answers, sources are added and removed with
`source-add` / `source-remove`. Media is plain WebRTC to the bridge (JVB): one BUNDLE,
DTLS-SRTP, the server offering (`a=setup:actpass`, the client answers `active`). The bridge
channel (dominant speaker, receiver video constraints) runs over the SCTP data channel when
`bridgeChannel.preferSctp`, else a `colibri-ws` WebSocket.

**chat.barrut.me** (captured live 2026-11-02, call started in `#test`):
- the provider is the Jitsi app (`video-conference.capabilities` `providerName: "jitsi"`,
  `VideoConf_Default_Provider = jitsi`); `video-conference.start` then
  `video-conference.join {callId, state}` answer `{url, providerName, callId, rid}`;
- the Jitsi server is **self-hosted, `meet.barrut.me`** (docker-jitsi-meet defaults): the
  join URL is `https://meet.barrut.me/RocketChat<call id>` with only hash parameters
  (`config.callDisplayName`, `config.startWithAudioMuted`, `config.startWithVideoMuted`,
  `config.prejoinPageEnabled`, `config.prejoinConfig.enabled`, `userInfo.displayName`,
  `config.desktopSharingChromeExtId`): **no JWT, anonymous XMPP**;
- `config.js`: `hosts.domain = meet.jitsi`, `hosts.muc = muc.meet.jitsi`,
  `websocket = wss://meet.barrut.me/xmpp-websocket` (the client adds `?room=<room>`),
  `bosh = https://meet.barrut.me/http-bind`, `bridgeChannel.preferSctp = true`,
  `p2p.enabled = true` (two people go peer to peer; a native client can disable it in its
  own MUC presence), `flags.sourceNameSignaling`, `sendMultipleVideoStreams`,
  `receiveMultipleVideoStreams` true, no E2EE configuration (the web client reports E2EE
  supported, off);
- the bridge's offer (2026-11-02): `a=group:BUNDLE 0 1 2`, audio `opus/48000/2` +
  `telephone-event`, extmaps ssrc-audio-level and transport-wide-cc; video AV1, VP8, H264,
  VP9 each with rtx, extmaps dependency-descriptor, abs-send-time, transport-wide-cc;
  `m=application UDP/DTLS/SCTP webrtc-datachannel` port 5000; the JVB candidate on UDP 10000
  of the server's public address; the peer connection had **no ICE servers** (no STUN, no
  TURN) and `bundlePolicy: max-bundle`.

**kMeet** (`kmeet.infomaniak.com/config.js`, read 2026-11-02; a live kChat call was not
captured, the kChat app being a cross-origin iframe inside kSuite the tools could not
drive):
- `hosts.domain = kmeet.infomaniak.com`, `hosts.muc = muc.kmeet.infomaniak.com`,
  `websocket = wss://kmeet.infomaniak.com/xmpp-websocket`, `bosh = /http-bind`;
- token auth: `tokenAuthUrl = https://welcome.infomaniak.com/api/components/meet/jwt?room={room}`;
  the `jwt` from `POST /conferences` and `/conferences/<id>/answer` (`docs/MATTERMOST.md`)
  is the XMPP credential, passed as `?room=<room>&token=<jwt>` on the websocket as
  lib-jitsi-meet does;
- P2P off (`enableP2P`, `p2p.enabled` false), `useStunTurn` true, `useTurnUdp` false (TURN
  over TCP/TLS only, the servers announced by XEP-0215 external services),
  `bridgeChannel.preferSctp` true, no E2EE configuration.

Reusable code: [gst-meet / lib-gst-meet](https://github.com/jbg/gst-meet) (Rust, MIT or
Apache-2.0) has the XMPP, Jingle, colibri layers and JWT login; take its signalling half
and plug libwebrtc instead of GStreamer and libnice. The Jingle to SDP translation follows
lib-jitsi-meet's `SDP.js`. Risks: Jitsi E2EE (per-frame keys over XMPP, "insertable
streams") is not LiveKit's frame encryption, so an encrypted Jitsi call is refused at
first. Feasibility high; desktop audio about 3 to 4 weeks, video 2 to 3 more, Android 2 to 3.

## Slack huddles (Amazon Chime SDK)

Confirmed in the user's capture (`app.slack.com_huddle.har`, 2026-11-02, a huddle started
in `#caca`):
- `POST /api/rooms.join` (form: `token`, `channel_id`, `regions`, `multidevice`, the usual
  `_x_*`) answers `call.call_id` and `call.free_willy` = **Chime meeting and attendee
  credentials**: `meeting.MeetingId`, `ExternalMeetingId`, `MeetingArn` (AWS us-east-1
  control plane), `MediaRegion` (`eu-west-3` here), `MediaPlacement.{AudioHostUrl
  (host:3478), AudioFallbackUrl (wss), SignalingUrl (wss://signal.<cell>.m.chime.aws/control/<meeting id>),
  TurnControlUrl (https://<n>.cell.us-east-1.meetings.chime.aws/v2/turn_sessions), ScreenDataUrl,
  ScreenSharingUrl, ScreenViewingUrl, EventIngestionUrl}`, `attendee.{AttendeeId,
  ExternalUserId, JoinToken, Capabilities.{Audio,Video,Content}}`; `huddles.get {huddle_id}`
  reads the huddle (participants, channels, `huddle_link`);
- the signalling WebSocket is `SignalingUrl` with query `X-Chime-Control-Protocol-Version`,
  `X-Amzn-Chime-Send-Close-On-Error`, `X-Amzn-Version`, `X-Amzn-User-Agent`, the JoinToken
  as `Sec-WebSocket-Protocol` (`_aws_wt_session`); binary protobuf frames (first ones 24 B
  each way, then a 152 B join, 288 B join ack, a 2324 B frame carrying the SDP offer);
- the first capture missed the TURN step and the SDP; the second one
  (`app.slack.com_huddle2.har` plus a `webrtc_internals_dump.gz` "Create dump", 2026-11-02)
  has the whole signalling WebSocket, decoded with the SDK's own
  [SignalingProtocol.proto](https://github.com/aws/amazon-chime-sdk-js/blob/main/protocol/SignalingProtocol.proto).

**The whole Chime flow, end to end** (second capture):
1. `rooms.join {channel_id, regions, multidevice}` → `call.free_willy` as above (a huddle
   in a channel: `ExternalMeetingId` = `<team>-<call id>-<user>`, `huddle.external_unique_id`
   = the Chime `MeetingId`);
2. WebSocket to `SignalingUrl` with the JoinToken as subprotocol. Each binary frame is one
   type byte then a protobuf `SdkSignalFrame {timestamp_ms, type, <one body>}`; the client
   sends type `0x05`, the server's frames start with `0x02`
   ([DefaultSignalingClient.ts](https://github.com/aws/amazon-chime-sdk-js/blob/main/src/signalingclient/DefaultSignalingClient.ts));
3. the sequence: `PING_PONG`, then `JOIN {protocol_version 2, flags, client_details
   (client_source "amazon-chime-sdk-js", chime_sdk_version 3.32.0, platform, os),
   audio_session_id, wants_compressed_sdp, server_side_network_adaption}` (113 B);
   `JOIN_ACK {turn_credentials {username, password, ttl 300, uris: turn:ice.<cell>.m.chime.aws:3478?transport=udp,
   turns:...:443?transport=tcp}, video_subscription_limit 25, wants_compressed_sdp}`;
   `INDEX {num_participants, at_capacity, supported_receive_codec_intersection}`;
   `SUBSCRIBE {duplex RX, send_streams [{stream_id, group_id, track_label
   "AmazonChimeExpressAudio", media_type AUDIO, attendee_id, max_bitrate_kbps}],
   audio_host (the AudioHostUrl, :3478), audio_muted, compressed_sdp_offer}`;
   `SUBSCRIBE_ACK {duplex, allocations [{stream_id, group_id}], compressed_sdp_answer}`;
   `AUDIO_STREAM_ID_INFO {streams [{audio_stream_id, attendee_id, external_user_id, muted}]}`
   (who is in the huddle), then every ~100 ms `AUDIO_METADATA` (levels), every second
   `CLIENT_METRIC` (sent) and `BITRATES`, `DATA_MESSAGE {topic "awareness-sync-channel"}`,
   a `PING_PONG` every 10 s. No `LEAVE` in the capture (it ends before hanging up);
4. **TURN comes in the JOIN_ACK**: the capture has no request to `TurnControlUrl`, and the
   peer connection is created with
   `iceTransportPolicy: relay`, `bundlePolicy: max-bundle` and that single TURN host
   (webrtc-internals): all media goes through Chime's TURN;
5. **the SDP is compressed**: `deflateRaw` (pako); the server seeds each answer after the
   first on a socket with the previous answer as dictionary, the client's offers inflate
   with none (third capture, below)
   ([ZLIBTextCompressor.ts](https://github.com/aws/amazon-chime-sdk-js/blob/main/src/sdp/ZLIBTextCompressor.ts));
6. the SDP itself is plain WebRTC: client offer `setup:actpass`, server answer `passive`,
   `BUNDLE 0 1` (audio `sendrecv`, video `inactive` until a camera or share), `rtcp-mux`,
   UDP/TLS/RTP/SAVPF; offer codecs Opus, red, G722, PCMU/PCMA, CN, telephone-event, and for
   video VP8, VP9, H264, AV1 with rtx/red/ulpfec; the answer keeps Opus+red and
   VP8/VP9/H264/AV1+rtx; header extensions transport-wide-cc, abs-send-time, sdes:mid,
   rid, ssrc-audio-level (offer only), dependency-descriptor, video-layers-allocation.
   A second offer/answer pair follows once connected (renegotiation).

So the Slack side gives everything a native Chime client needs: credentials, signalling
sequence, TURN, SDP; built, see "Slack huddles" under "Implementation status". Video and
the screen share were decoded from a third capture, see "Slack huddles over Chime, video".
Still unseen: the main socket's `LEAVE` (the SDK's own is what is sent).

Media is standard WebRTC with the client always offering. AWS publishes the signalling for
custom media stacks: [amazon-chime-sdk-cpp signaling](https://github.com/aws/amazon-chime-sdk-cpp/blob/main/chime-sdk-signaling-cpp/README.md)
(its demo uses libwebrtc) and the `.proto` in
[amazon-chime-sdk-js](https://github.com/aws/amazon-chime-sdk-js/blob/main/src/signalingclient/SignalingClient.ts)
(Apache-2.0), which generate into Rust. The Chime Android SDK's media layer is a closed
binary, not usable. Risks: Slack's terms forbid unofficial clients (the xoxc session is
already that grey zone). Feasibility medium-high; audio about 3 to 5 weeks.

## Microsoft Teams

The [rusty-teams comparison](https://github.com/danieldaeschle/rusty-teams/tree/ebb5d844)
covers call registration, reconnection, media subscriptions and keep-alives.
The two independently registered sockets follow our tenant observations
in [Teams](teams.md). Both bound renewals by the allocation's lifetime.

From the user's HARs (2026-11-01/02, see [teams.md](teams.md) Live and Calls):
- ringing is Trouter `evt` 107 on the `SkypeSpacesWeb` registration; the ringing side calls
  `cc.skype.com` through `api.flightproxy.teams.microsoft.com/api/v2/ep/<host>/...`:
  `forked/.../attach` (registers its Trouter `callAgent` callback links), `incoming/.../progress`,
  `accept {callAcceptance, acceptedCallModalities, mediaRenegotiation links, SDP}`,
  `DELETE .../reject {callEnd}`; the conversation service on `conv.skype.com`
  (`updateEndpointState`, a group call's POST `conv/<id>` with `groupChat.threadId` and
  `meetingInfo`, `updateEndpointMetadata`, `leave`); the broker (`broker.skype.com`) is a
  30 s long poll;
- **auth: an `https://ic3.teams.office.com` bearer** (`scp` `Teams.AccessAsUser.All`) on every
  calling request (cc, conv, broker, `epconv`), read from "with sensitive data" HARs
  (2026-11-02, claims only). **Our own client mints it**: the device-code refresh token
  (client `1fec8e78`) redeemed for `https://ic3.teams.office.com/.default` answers 200 with
  the same `aud` and `scp` (`examples/teams-ic3.rs`, live, 2026-11-02). No FOCI hop is
  needed, unlike the web window. Whether the calling stack accepts our client's token is
  not yet proven: the only harmless GET available, an expired broker `subscribe` link,
  answers 404 `subCode 1001` ("message channel does not exist") with or without a token,
  so a first real call settles it;
- **outgoing 1:1 call** (`teams.cloud.microsoft_call_out.har`): one
  `POST https://api-emea.flightproxy.teams.microsoft.com/api/v2/epconv` (201) carrying
  `conversationRequest` (roster `Delta` with a `rosterUpdate` link, properties
  `allowConversationWithoutHost`, `enableGroupCallEventMessages`, and the conversation
  callbacks `conversationEnd`, `conversationUpdate`, `localParticipantUpdate`,
  `addParticipantSuccess/Failure`, `addModalitySuccess/Failure`, `confirmUnmute`,
  `receiveMessage`), `participants {from: {id 8:orgid:me, displayName, endpointId,
  participantId, languageId}, to: [{id 8:orgid:callee, participantId}]}`,
  `endpointCapabilities`, `clientEndpointCapabilities`, `endpointState`, and
  `callInvitation {callModalities: ["Audio"], links {progress, mediaAnswer, acceptance,
  redirection, end}, clientContentForMediaController {controlVideoStreaming, csrcInfo},
  mediaContent {blob: <SDP offer, setup:actpass>}}`. Every callback link is a path of
  the client's own Trouter `SkypeSpacesWeb` registration:
  `https://<trouter host>:3443/v4/f/<registration path>/callAgent/<endpoint>/<random>/...`.
  The answer is a `conversationController` URL plus ~30 conversation links (`leave`,
  `mute`/`unmute`, `addParticipant`, `addModality`, `updateEndpointState`,
  `updateEndpointMetadata`, `subscribe` and `brokerPublish` on the broker,
  `sendMessage`, ...), `state {isMultiParty, isMeetingActivated}` and `callLimits`.
  Then the broker long poll, `updateEndpointMetadata`, and `POST .../leave` (204) to hang
  up. The callee's SDP answer arrives on the `mediaAnswer` callback, i.e. over Trouter:
  these HARs hold no Trouter frames (its socket opened before recording), so its exact
  shape is still owed;
- **incoming call answered** (`..._call_in.har`): `forked/.../attach` (`requireMediaContent:
  false`, an `end` callback and an `additionalActions` conversation request with the same
  callbacks), `incoming/.../progress`, broker subscribe, a conv POST, then
  `incoming/.../accept {callAcceptance {acceptedBy, acceptedCallModalities: ["Audio"],
  links {mediaRenegotiation, transfer, replacement, balanceUpdate, retargetCompletion,
  controlVideoStreaming, updateMediaDescriptions}, mediaContent {blob: <SDP answer,
  setup:active, application sharing rejected with port 0>}}}`, `updateEndpointMetadata`,
  `leave`;
- **group call vs meeting**: both "group call" captures (`..._group_call.har`,
  `..._group_call2.har`) are **calls of a group chat**, not meetings: `epconv` with
  `groupChat {threadId: 19:...@thread.v2}`, `meetingInfo: null`, two `to` participants,
  `callModalities ["Audio", "ScreenViewer"]`, and an offer with one audio, ten
  `main-video`, one `applicationsharing-video` and the `x-data` m-lines. A meeting
  (`meetingInfo`, meetup-join) has not been captured;
- **screen sharing** (`..._screenshare.har`, 2026-11-02, the same `ic3` bearer on every
  request): starting a share is `POST {cc}/cc/v1/active/<call>/.../renegotiate
  {mediaNegotiation {callModalities, sender, links {mediaAnswer, rejection}, mediaContent
  {blob: SDP offer, negotiationTag, mediaLegId}}}` whose offer turns the
  `applicationsharing-video` m-line `sendonly` (audio `sendrecv`, `main-video` `inactive`,
  `x-data` `sendrecv`), plus `conv/<id>/updateParticipantProperties` with a
  `screenSharerAttributes` property; the answer comes back on the `mediaAnswer` callback
  and is confirmed by `POST {cc}/cc/v1/mediaAnswers/.../acknowledge`. Stopping is another
  `renegotiate` with that m-line rejected (one payload type, no direction). When the other
  side shares, the far end renegotiates and the client answers on
  `{cc}/cc/v1/negotiations/.../answer {mediaAnswer {mediaContent, clientContentForMediaController
  {controlVideoStreaming, csrcInfo}, links {mediaAcknowledgement}}}` with that m-line
  `recvonly`. The screen is captured at up to 1920x1080, 15 fps (`getDisplayMedia`,
  webrtc-internals);
- **still missing**: the Trouter frames of a call (the `mediaAnswer` on an outgoing call,
  the ring in a fresh session), where the relay (TURN/MRAS) credentials come from (no
  such request in these HARs), a meeting join, and a `chrome://webrtc-internals` dump of a
  Teams call (the 2026-11-02 dump holds only Slack's peer connection);
- the SDP (`application/sdp-ngc-1.0`): DTLS-SRTP, shared transport, Opus/G722/PCM, H264/AV1,
  transport-wide-cc, plus Microsoft extensions: an `m=x-data` SCTP channel,
  `a=x-ssrc-range` (100 video SSRCs reserved in a group call),
  `a=x-signaling-fb:* x-message app send:src recv:src,vc`, `a=label:main-audio` /
  `main-video` / `applicationsharing-video`, the profile written `RTP/SAVP`; libwebrtc
  carries it with SDP rewriting both ways;
- the window cannot be signed in for the user: the FOCI exchange to Teams' web client is
  refused (`AADSTS70000`, [teams.md](teams.md) Calls), so native is the only sign-in-free path.

Reference: [Microslop](https://github.com/brandonp2412/microslop) (MIT, Rust core) reports
1:1 audio against Microsoft's Test Call, video partial. Risks: Teams E2EE 1:1 calls and
Premium meeting E2EE are likely unjoinable; Microsoft changes the protocol silently and its
terms forbid unofficial clients. Feasibility medium for 1:1 audio (4 to 6 weeks), low for
meetings with video (2 to 3 months more).

## Implementation status

The native call views on GTK, SwiftUI and mobile play ringback for outgoing Teams calls to people
and WhatsApp calls. WhatsApp waits for the active peer because its local
audio connection can open before the answer. Microphone gain applies to
both call types. Android's WebRTC capture and LiveKit use the same microphone
processor, including optional RNNoise on mono audio at 48 kHz. Mobile
WhatsApp audio at 16 kHz skips RNNoise. The desktop sidecar and mobile
processors soften peaks above 28000 on the 16-bit signal after gain.

Teams accepts media control links from a late call acceptance. A rejected
share start stops capture and surfaces an error. For direct calls the roster
can withdraw a screen before the next offer arrives. Group subscriptions
track the presenter and media kind as well as the source ID. A terminated
video reader can be replaced when a stream ID returns.

The desktop and mobile Teams meeting subscriptions allow up to 3000 hundredths of a frame per second and 244800 macroblocks per second, enough for 30 pictures of 8160 blocks. This is a receive ceiling. The presenter’s selected quality and Teams’ sending limits still apply. The desktop sidecar spaces incoming Teams screen frames by 33 ms. Cameras, local previews and other providers keep their existing intervals (DEC-20270101-47c473).

Teams screen senders request WebRTC's maintain-resolution preference. Desktop
applies the quality budget even before the first server limit. Android bounds
each new capture size to 8160 blocks of 16 × 16 and updates the same projection
when its content changes size. The desktop receiver paces display against a
running deadline so arrival jitter does not halve the frame rate. With the
synthetic video source, `screen:2` sends motion at 1080p and `window:3` changes
text every five seconds and resizes to 1920 × 800 on the third page.

**Jitsi, desktop audio: built and checked live (2026-11-02).**
- `crates/rv-call` (own workspace, like the provider crates; CI in `providers.yml`): the `CallSignaling`
  trait (`next_event`, `answer`, `local_candidate`, `set_muted`, `leave`, `local_id`) and the Jitsi
  adapter. `jitsi/mod.rs` reads a meeting's join parameters from the host's `config.js` (both the
  object style and docker-jitsi-meet's `config.hosts.muc = 'muc.' + subdomain + ...` assignments;
  `Config::is_jitsi`), with no network code; `jitsi/client.rs`, behind the default `client` feature,
  is the XMPP connection: WebSocket with the `xmpp` subprotocol, SASL ANONYMOUS (kMeet's JWT on the
  URL as `?room=&token=`), resource bind, XEP-0215 TURN servers, the focus asked for the conference
  (retried while `ready='false'`), MUC presence (nick, `SourceInfo`, `audiomuted`), disco#info answered
  with audio-only features (no `rtp:video`, no `dtls-sctp`: Jicofo then offers one `audio` content and
  no data channel), XMPP pings every 25 s. `jitsi/sdp.rs` turns the focus's `session-initiate` into a
  Unified Plan offer: one `sendrecv` section (`mid` = the content name) for this client's microphone,
  then one `sendonly` section per remote audio source (`mid` `r<n>`, `a=msid:<endpoint> <source name>`,
  the bridge's own `jvb` sources skipped); `source-add` appends sections, `source-remove` makes them
  `inactive` with port 0 (never removed), each a local renegotiation. libwebrtc's answer becomes the
  `session-accept` (the first section's codecs, header extensions, our source `<endpoint>-a0`, ICE and
  DTLS `setup='active'`); later candidates go as `transport-info`. A peer-to-peer `session-initiate`
  from another occupant is declined with `session-terminate`, which keeps the call on the bridge.
- `rv-voice` (`call.rs`): `connect_jitsi` (rv-voice-protocol) runs one call: rv-call's session, one
  libwebrtc `PeerConnection` of its own (`PeerConnectionFactory::default`, the ICE servers XEP-0215
  gave), the microphone track from the same `NativeAudioSource` as LiveKit's, each remote track heard
  through `Audio::listen_rtc` under its stream id (the endpoint), participants with the room's display
  names (`Participant.name`), mute (track disabled and the MUC presence updated), deafen, devices,
  volumes.
- rv-core `VoiceController::connect_jitsi` (one start path with LiveKit's `connect`) and
  `voice::discover_jitsi` (the meeting host's `config.js`, 5 s); GTK `native_call.rs`: a Rocket.Chat
  call whose meeting is on a Jitsi Meet server opens a small native call window (who is in the call,
  who speaks, mute, deafen, hang up, length); no sidecar or a failed join opens the meeting's page.
- **Checked live** on meet.barrut.me: login, conference, room join and the audio-only offer with a
  browser in the room (signalling probe `examples/jitsi-join.rs`); then two sidecars in one test room,
  each sending a tone (`RV_VOICE_FAKE_AUDIO=sine`), each heard the other through the bridge (level 0.8,
  speaking) and left cleanly. With a web participant (2026-11-02, Jitsi Meet in Chrome, muted, joined to the
  same test room): the call stayed on the bridge (Jicofo's peer-to-peer offer declined), the browser
  received the native client's Opus and heard it (inbound level 0.37 once the page could play audio:
  an unclicked tab keeps its remote `<audio>` paused by autoplay rules and reports level 0), and the
  browser's hang-up removed it from the native roster at once (a closed tab only leaves when the
  server times it out). Browser to native was not run with a live microphone; two native clients
  hear each other through the bridge. kMeet (2026-11-02): the GTK call path takes kChat calls too, the
  `?jwt=` of the conference answer's URL becoming the XMPP token (`voice::meeting_token`, unit-tested).
  Live on kMeet (2026-11-04), in `rocketvibe-native-test-*` rooms: kMeet admits an anonymous join (no
  token): login, conference and room, one TURN server `turns:coturn.infomaniak.com:443?transport=tcp`
  (XEP-0215), the bridge's offer (1 audio section, 1 candidate) to each of two probes; two `rv-voice`
  sidecars (`RV_VOICE_FAKE_AUDIO=sine`) each heard the other at level 0.8. An invalid `?jwt=` makes
  SASL ANONYMOUS answer failure (`login refused`): the token is checked at login. A call started
  from kChat (a valid JWT) was not run natively: its token stayed in the browser (Chrome refused
  handing it to a local probe), so the user's "native kMeet call does not work" is not reproduced;
  GTK now logs why a native join fell back to the page (`native_call.rs`), the sidecar its rv-call
  error (`call: join failed: ...`). Not yet run: the GTK window itself against a real Rocket.Chat call (the
  sidecar path under it was), kMeet live, SwiftUI on a Mac, Android on a device, video.
- **SwiftUI (2026-11-02)**: rv-ffi `jitsi_call.rs` exports `start_jitsi_call(meeting_url, display_name,
  title)`, which discovers the meeting (`voice::discover_jitsi`, kMeet's `?jwt=` included) and joins it
  on a `VoiceController` of its own (one sidecar per call, as GTK's window), and `JitsiCallSession`
  (`state`: connected, ended, microphone, deafened, people with name, muted, speaking;
  `set_microphone`, `set_deafened`, `leave`). `CallWindow.show` tries it first when given the account's
  `displayName` (room call button, call card's Join, a Rocket.Chat or kChat ring answered on the open
  account) and opens `NativeCallWindow` (SwiftUI in an `NSWindow`, polled every 300 ms), the
  WKWebView page otherwise; a background account's ring and a profile's call button keep the page.
  Checked by the Linux build of RocketVibeKit's bindings and the macOS CI only.
- **Android (2026-11-02)**: `crates/rv-voice-mobile` (`call.rs`) wraps rv-call over JNI for
  `com.rocketvibe.voice.JitsiCall`: `start` (meeting URL, its host's `config.js` fetched by Kotlin,
  display name, kMeet's token) joins on a Tokio runtime of its own and returns a handle from a
  registry (a late call after `free` finds nothing; no raw pointer crosses JNI); a reader thread polls
  `next` for the session's events as JSON (`local`, `ice`, `offer`, `candidate`, `roster`, `ended`)
  and is the only one to `leave` and `free`; `answer`, `candidate` and `muted` go through the session's
  command channel. rv-call's `webpki-roots` feature adds Mozilla's roots, Android having none
  rustls-native-certs can read. `JitsiSession` (`JitsiCall.kt`) answers the bridge's offer with the
  `livekit.org.webrtc` LiveKit's SDK ships (its own `PeerConnectionFactory` and `JavaAudioDeviceModule`,
  hardware echo canceller and noise suppressor), hears each remote track by its stream id (the
  endpoint) and reads who speaks from the receivers' `audioLevel` three times a second. `VoiceEngine`
  carries it like a LiveKit room (`connectJitsi`: the same snapshot, `VoiceService`, mute and deafen),
  and the call screen (`app/call/[callId].tsx`) joins natively first for a Rocket.Chat or kChat call
  (`lib/call.ts` `nativeJitsi`), showing who is in the call and its controls, then falls back to the
  WebView for good if the join fails. Checked: host and Android cross-compile of the crate, its unit
  tests, the module's Kotlin against LiveKit's WebRTC (`:voice:compileDebugKotlin`); not run on a
  device (an emulator call needs a signed-in Rocket.Chat account).

### Slack huddles over Chime, audio (2026-11-06)

- **rv-call `chime`**: `proto.rs` writes and reads the few protobuf messages by hand (field numbers
  of the SDK's `SignalingProtocol.proto`), `mod.rs` builds the frames (`join`, `subscribe`,
  `audio_control`, `leave`, `ping_pong`) and reads who is in the call (`Roster`), `client.rs` is the
  socket: the join token as `Sec-WebSocket-Protocol: _aws_wt_session, <token>`, JOIN, JOIN_ACK's TURN
  servers, then the engine offers. The trait gained that direction: `Event::OfferWanted { relay_only }`,
  `CallSignaling::offer`, `Event::Answer`, as Chime's client always offers and takes no trickle. The
  SDP is raw deflate (`miniz_oxide`); the server's answers after the first need the previous one as
  dictionary (`inflate_answer`, see the video section).
  The server mixes everyone into one audio stream (`msid:audio audio`), so who speaks comes from
  AUDIO_METADATA, `Event::Levels` (minus decibels over the SDK's -42 to -14 dB); the volume of one
  person cannot be set.
- **Ending**: AUDIO_STATUS 200 is fine; 301 (joined elsewhere), 403, 409, 410 (meeting ended), 411
  (removed) are `Event::Over`, which is not rejoined; anything else is a loss, rejoined like Jitsi's
  with the same token. A meeting ends when its last attendee leaves: a rejoin then answers `refused:
  meeting unavailable`.
- **Sidecar** (`call.rs`): `Peer::Gathered`, the offer waiting for ICE. libwebrtc's
  `current_local_description` stays empty until the answer is set, so the offer's text gets the
  gathered candidates itself (`rv_call::sdp_with_candidates`). It goes when gathering completes, 500 ms
  after the first candidate (live, gathering had not said it was done after 5 s), or after 5 s.
- **Slack**: `rooms.join {channel_id, multidevice: false}` starts or joins the room's huddle
  (`regions` is optional: Slack then picks). `multidevice: true` gives the attendee a device suffix
  (`<team>-<huddle>-<user>-<device>`, `huddle_person` takes the third part). A free workspace answers
  `freemium_max_participants` to a second attendee of the same user. Attendees are named by the app
  (`Session::huddle_person_name`, `callPersonName`), read once each from Slack's directory.
- **Apps**: GTK `open_call` tries it first (`Session::join_huddle`, `native_call::open` with a
  `NativeCall` and `Names`), the huddle's page as the fallback (`open_huddle_page`); rv-ffi
  `Chat::start_huddle_call`, SwiftUI `CallWindow.show(chat:)`; Android `JitsiSession.startChime` over
  `rv-voice-mobile`'s `startChime`/`offer`, the call screen's `joinedHuddle` (microphone permission
  only), the browser as the fallback.
- **Checked live (2026-11-06)**, `rv-voice` with a tone against real huddles in a test channel,
  credentials from `rooms.join`, the user in the same huddle from Slack's web app: join, TURN (UDP
  relay), the answer, `connected` in under 2 s, held 4 min, LEAVE answered. The user heard the tone;
  their arrival, departure, voice levels and mute reached the roster. They heard a few hiccups: the
  stats (`RV_CALL_DEBUG=1`, every 5 s) showed 0 packets lost each way, 13 ms round trip, while the
  tone's own timer stalled 6 times in about 2 min, up to 119 ms, on a machine at load 12.8. So the
  evidence points at the loaded machine and the fake tone, not the path; no hiccup was matched to a
  stall one by one. Inbound runs about 230 packets a second against 50 sent, unexplained (padding
  probes, as the join declares bandwidth probing, is a guess). **Not run**: this client's playback (the
  tone mode plays nothing, so a remote voice was seen as packets and levels, never heard here); a real
  microphone in a huddle; the GTK window on a signed-in Slack account (none on the test machine);
  SwiftUI (macOS CI only); Android on a device (Kotlin and the Android cross-compile only).

### Slack huddles over Chime, video (2026-11-24)

Decoded from `app.slack.com_huddle2.har` (2026-11-23: two attendees of one Slack user, each turning a
camera on, then sharing a screen), both signalling sockets read frame by frame:

- **INDEX** (type 5, field 8) lists every remote video source each time; one with no source means
  none. Each: `stream_id`, `group_id`, `attendee_id`, `media_type` 2, `external_user_id`, width and
  height, field 15 the base stream, field 17 a codec number (8 for a camera, 11 for a screen: VP9 and
  AV1 by inference, the client offering those first). This client's own camera never appears in it.
- **A shared screen is a second attendee**, `<attendee>#content`, on a second socket to the same
  `SignalingUrl`. Its join token is the main one with `#content` appended, made by the client (no HTTP
  call). It JOINs, SUBSCRIBEs duplex 3 sending video only (stream 2, 1500 kbps), receives nothing and
  LEAVEs when the share stops. The main socket sees it in INDEX under the person's external id; with
  the JOIN asking for every temporal layer (field 12, `wants_all_temporal_layers_in_index`) it comes
  as three streams (base, layers 0 and 1, INDEX field 13). `ScreenSharingUrl` / `ScreenViewingUrl`
  were not used. Frame by frame: "Slack huddles over Chime, screen share".
- **Receiving**: SUBSCRIBE `receive_stream_ids` has one entry per video section of the offer, in
  m-line order: the stream to receive, or 0 for a sending or spare section. Each received one gets a
  `video_subscription_configuration` (mid, attendee, priority, target 600 kbps for a camera and
  10000 for a screen, adaptation 2 or 3). SUBSCRIBE_ACK maps the stream to an SSRC labelled `v_<mid>`;
  the answer's section is `sendonly`, `msid:v_<mid> track_<mid>`. A source gone: REMOTE_VIDEO_UPDATE
  (type 24, field 25) with its mid removed, then a SUBSCRIBE with 0 there.
- **Sending the camera**: duplex 3 and a second send stream (stream 2, group 2,
  `AmazonChimeExpressVideo`, media_type 2, 15 fps, 1400 kbps); off, duplex 1 and the audio stream
  alone. One encoding, no simulcast; dependency-descriptor and video-layers-allocation negotiated.
- **Answers are deflated with the previous answer on the same socket as preset dictionary**, every
  one after the first; the offers carry none.
- **Slack itself moves nothing**: `rooms.join` gives `Capabilities` Video and Content `SendReceive`;
  `sh_room_join`'s `participants_camera_on` and `participants_screenshare_on` stayed empty throughout.
  A share announces itself only in Chime data messages (`data-channel`, `browser:content`).

Built (desktop):

- **rv-call** `chime/video.rs`: `index_sources` (one source per attendee, its base stream; this
  attendee and its own `#content` left out), `Subscriptions` (the sources wanted, at most JOIN_ACK's
  `video_subscription_limit` and 16, each kept on its receive-only section across offers; the receive
  ids and configurations built from the offer's video sections; `remote` names each video by the
  answer's stream id `v_<mid>`, as libwebrtc gives a receiver this side created a random track id).
  `mod.rs`: `subscribe` (camera, receive ids, configurations), `remote_video_removed`,
  `inflate_answer` (the dictionary as a stored deflate block before the answer, `miniz_oxide` having
  no preset dictionary). `client.rs`: an INDEX change frees sections, sends `Event::Videos` and
  `Event::OfferWanted`, one SUBSCRIBE in flight at a time; `can_send` the camera, `set_video` offers
  again.
- **The trait** gained `CallSignaling::receive_videos`; the sidecar (`call.rs` `Call::add_receivers`)
  adds receive-only video transceivers up to it before each offer and never removes one. Chime's
  `offers_to_receive_video` turns true once a video was wanted and stays so: libwebrtc's legacy offer
  option at false makes every video section inactive (test
  `offers_carry_the_receiving_sections_asked_and_keep_them`).
- **Windows**: nothing huddle-specific; GTK shows the camera button from `Event::CallVideo`, the
  others' cameras in tiles and a screen on the stage as for Jitsi.
- **Android** (2026-11-26): `rv-voice-mobile`'s `offerWanted` event carries `receiveVideos` and
  `receiveVideo` (the session's `receive_videos` and `offers_to_receive_video`, read as it goes
  out, `session_event_json`); `JitsiSession` (`JitsiCall.kt`) keeps the most asked for in the session,
  adds receive-only video transceivers up to it before each offer (`addReceivers`, none removed) and
  sets `OfferToReceiveVideo` once video was wanted. The answer's `v_<mid>` streams name each track
  through the call's video list (`shown()` matches it by stream); the camera goes on a send-only
  section of its own, as for Mattermost. The call screen needed nothing: its camera button follows
  `canCamera`, true for Chime since the shared code's `can_send(Camera)`.
- **Not built**: PAUSE/RESUME of a group. **Not run** against a
  live huddle: the capture, unit tests and the sidecar's offer test only; Android by compiling (the
  Android cross-compile, `:voice:compileDebugKotlin`) and rv-voice-mobile's tests only.

### Slack huddles over Chime, screen share (2026-11-26)

The `#content` socket of `app.slack.com_huddle2.har`, read frame by frame (a 5 s share):

- **Socket**: the same `SignalingUrl` and query as the main one, subprotocol `_aws_wt_session,
  <join token>#content`. A PING, then a JOIN like the main one but for `server_side_network_adaption`
  1 (field 10) with no supported list (11), `wants_all_temporal_layers_in_index` false (12) and
  `disable_periodic_keyframe_request_on_content_sender` true (13); the main JOIN has 12 and 13 at 1
  (this client's sends neither). JOIN_ACK: TURN credentials of its own, `video_subscription_limit` 25.
  Its INDEX lists no source.
- **SUBSCRIBE**: first duplex 1 with an audio send stream (`AmazonChimeExpressAudio` under
  `<attendee>#content`) and the video section inactive, then duplex 3 adding stream 2, 15 fps,
  1500 kbps, `AmazonChimeExpressVideo`; `receive_stream_ids` one 0, no subscription configuration,
  `audio_host`, not muted. The SDK sends it again, unchanged, on each INDEX (seven in 5 s).
  SUBSCRIBE_ACK allocates the video stream 131 (group 4); BITRATES then names 131 to 133, the three
  temporal layers.
- **SDP**: `BUNDLE 0 1`, audio `sendrecv` with a track (the SDK's silent microphone), one video
  section `sendrecv` with one track; AV1 offered first, then H264, VP8, VP9 with rtx, red, ulpfec; no
  `rid`, no simulcast; the camera's header extensions. The answer: audio Opus and red, `msid:audio
  audio`; video `sendrecv`, H264 first, then VP8, VP9, AV1 with rtx. Answers after the first are
  deflated with the previous one as dictionary, as on the main socket.
- **Otherwise**: it receives AUDIO_METADATA, AUDIO_STREAM_ID_INFO and Slack's `awareness-sync-channel`
  broadcasts, and sends CLIENT_METRIC every second, one MEETING_SESSION_TIMING (type 43) and PINGs.
  LEAVE (type 9, empty) is answered by LEAVE_ACK in 60 ms, then the socket closes.
- **The main socket**: about 4.6 s before the content socket opens (the screen picker), the main
  attendee sends two DATA_MESSAGEs on topic `data-channel`, Slack's own protobuf: `{4: attendee,
  5: empty}` then `{4: attendee, 15: {1: "browser:content", 2: attendee}}`; the other attendee's
  share began the same way. Nothing announces the stop. INDEX then lists `<attendee>#content`, and
  AUDIO_STREAM_ID_INFO adds it as an audio stream under the person's external id until it leaves.
  Both sharers' `awareness-sync-channel` carried `contentView` some seconds into the share (meaning
  unknown; not sent here).

Built (desktop):

- **The trait**: `CallSignaling::screen_apart` and `screen_session` (false and `None` by default):
  a provider taking this side's screen as a session of its own. Other providers are untouched.
- **rv-call** `chime`: `Config::content` (`#content` after the attendee id and the token);
  `Session::screen_session` answers at once with a session whose task connects (`client.rs`
  `connect`) and JOINs as content (`join(.., content)`); its offers go in SUBSCRIBEs with the silent
  microphone and the screen at 1500 kbps; it ignores INDEX, stream infos and levels; a failed
  connection ends it with `Event::Ended`. `can_send(Screen)` is true on the main session, whose
  `set_video` with the screen newly on sends the two `data-channel` messages (`share_announced`). The
  roster drops every `#content` attendee: one counted as a person showed this side's share as another
  participant, and its silence overwrote a sharer's level.
- **Sidecar** (`call.rs`): `Videos.apart` keeps the screen off the main peer connection; once its
  capture is ready and the main peer connection exists, `sync_video` opens a `Share`: the screen
  session and a peer connection of its own from the same factory, a silent microphone (a
  `NativeAudioSource` given no frames) and the screen on a `sendrecv` section as Chrome offers it
  (whatever comes back on it is unused), offered after gathering as the main one is. Its peer connection connected, the main session is told the screen is sent.
  Stopping the capture closes it (peer connection closed, `leave` in the background). A share failing
  reports `screen_unavailable` before it connected and `screen_ended` after, stops the capture, and the
  call goes on. A main session lost or over leaves its share; a rejoin opens a new one while the
  capture runs. The windows needed nothing (`Event::CallVideo` shows the button); SwiftUI shares
  through the same sidecar, whose screen capture works on macOS.
- **Android** (2026-11-26): `rv-voice-mobile` (`call.rs`) adds `screenApart` (the session's
  `screen_apart`) to the `local` event; `Share(true)` from the Kotlin side opens the session
  `screen_session` gives inside the drive, whose events reach Kotlin wrapped as `{type: "share", event}`
  (its `local` first, so its end never ends the call), `shareOffer` passes it the offer, and `Share(false)`,
  or the call's end, leaves it. `JitsiSession` (`JitsiCall.kt`) keeps the screen off the call's peer
  connection; once the capture runs and the call's peer connection exists, `syncVideo` asks for the
  screen's session and its `offerWanted` opens a `Share`: a peer connection of its own from the same
  factory, a microphone track kept disabled (libwebrtc then sends silence; the phone's audio device is
  shared, so a source given no frames is not to be had) and the screen on a `sendrecv` transceiver, both on
  stream `<attendee>#content`, the capture's frames moved to its source; the offer goes once gathering
  completed, as the call's does. Connected, the call's session is told the screen is sent (`video`); the
  capture stopping closes it. A share failing (its session ended, an answer refused before it connected,
  its peer connection failed) stops the capture, tells the call screen `screenUnavailable` (a notice,
  "Couldn't share the screen") when nothing was sent yet, and the call goes on. A rejoin drops it with the
  media and opens a new one while the capture runs.
- **Not run** against a live huddle: whether Chime takes a microphone that sends no frame (Android's
  sends silence); whether the others' Slack clients show the share as they do Chrome's. Checked: the frames
  against the capture and the sidecar's offer, in unit tests; Android by compiling (`:voice:compileDebugKotlin`)
  and rv-voice-mobile's test of the screen's session (asked once, offered, left, ending without the call).

### Teams calls placed from a chat, audio (2026-11-06)

- **Who does what**: unlike Jitsi and Chime, the app speaks the signalling, because it needs the
  account's token refresh and Trouter socket; the sidecar only offers and carries the media
  (`Command::ConnectExternal`, `Event::LocalOffer`, `RemoteAnswer`, `RemoteRoster`, `RemoteEnded`; rv-voice
  `call::External`, not rejoinable). Android the same: `JitsiSession.startExternal`,
  `connectExternal` and the `localOffer` event, the signalling in `provider-teams` (`calling.ts`, a port).
- **The flow** (rv-teams `calling.rs`, rv-core `teams_call.rs`): the offer in Teams' dialect, then
  `POST https://api.flightproxy.teams.microsoft.com/api/v2/epconv` with the callbacks under the socket's
  route (`<surl>callAgent/<endpoint>/<random>/...`), bearer audience `https://ic3.teams.office.com`,
  which **our own client's token passes**. The answer arrives over Trouter as `callAcceptance`
  `.mediaContent.blob` (`mediaAnswer` is read too); `links.acknowledgement` wants
  `{callAcceptanceAcknowledgement: {links}}` or the call ends (430). Without an explicit HTTP
  acknowledgement link, the direct acceptance callback carries those links back in its Trouter
  reply. A failed HTTP acknowledgement can be retried on redelivery.
  A direct call plays ringback after `callProgress.status=ringing`. An early media connection
  does not count as pickup. Forwarding stops the tone, and a `forwardingDestinationType` of
  `voicemail` stays visible on acceptance. An end's code and sub-code give its reason
  (`End::reason` / `endReason`, DEC-20261231-4b3933), which differs once someone answered: 603 or
  sub-code 10603 declined, 486 busy, 408 or 10408 or 10486 no answer (then a timeout), 480 not
  available, 403 not allowed (then removed), 404 not found, 406, 410 and 1000 audio refused, 487
  cancelled, 450 or a 487 naming another fork answered elsewhere, 430, 5xx and 408/10056 a Teams
  failure, sub-code 5027 taken over on another device, 0 a plain end; any other shows its numbers.
  Only 408/10056 and 5027 were seen live. The voice log records the codes without participant
  details. Accepting a ring whose attach answers 404, 412 or 487 ends as cancelled.
  `rosterUpdate` is a delta keyed by MRI
  (`details.displayName`, `endpoints`: empty when gone). `links.leave` hangs up (204).
  In an answered call with a known counterpart and a media server, both clients compare
  the remote people before and after each accepted roster update. A details-only entry
  leaves presence unchanged. An explicit departure, empty endpoints or omission from a
  full roster can remove someone. When the last person leaves, the call stays up and
  its status says so until someone returns. Bots do not count. A new call or a return
  to direct media clears the notice. Reconnecting and voicemail take precedence.
- **The dialect, found against Teams itself**: port 9 with `c=0.0.0.0` answers
  `DisabledMediaNotSupported`, so the offer names a real address from a candidate, plus `a=rtcp:<port>`;
  profile `RTP/SAVP`, extension URIs with backslashes, `a=label:main-audio`, `x-ssrc-range`, UDP candidates
  only, without `generation`/`ufrag`/`network-id`. An audio-only offer is accepted, and answered without
  the `x-data` a browser's carries a section for. The answer keeps its audio section: `UDP/TLS/RTP/SAVPF`,
  forward slashes, UDP candidates without `MTURNID`, no `tcp-pass`, `a=x-*`, `a=label`, `a=ptime`.
  Teams' media server offers public UDP candidates, but a network blocking UDP leaves a 1:1 call with no
  path (found at an office, 2026-12-09: ICE failed with host candidates only, nothing sent). Every Teams
  call therefore starts with Teams' relays, as its web client does: `GET trap/tokens` (`RELAY_TOKENS`, the
  calling token, `api-version: 2`) answers `{tokens: [{realm, username, password}]}`, and the `"rtcmedia"`
  one becomes `turn:default.relay.teams.microsoft.com` by UDP 3478, TCP 443 and `turns:` 443
  (`relay_servers` in `crates/rv-teams/src/calling.rs`, `relayServers` in `calling.ts`). rv-core
  `teams_relays` gives them 5 s, a failure only logged, and passes them in `ConnectExternal.ice_servers`
  (Android: `ExternalMedia.iceServers`, JSON).
- **The first offer and answer** (2026-12-31). The desktop engine gathers for the whole call
  (`GatherContinually`), so libwebrtc never says it is complete: every offer and answer used to wait the
  full 5 s. `voice/src/gathering.rs` now lets a Teams one go once each kind of relay answered or was
  refused from every network, 1.3 s after it was made at the latest. Android gathers once, which does
  complete, with 5 s as its limit; it was not timed. A section lists at most twelve UDP candidates
  (`capped` in `sdp.rs` and `calling.ts`): a relay each way, the default route's network, one of each
  other network, then the rest. See DEC-20261231-ea4292.
- **Receiving audio alongside video** (2026-12-29). Microsoft's Test Call answered with a single
  audio source in `a=x-ssrc-range:N-N` and no standard `a=ssrc`. Only video negotiated the MID header
  extension. The desktop peer connected and Teams confirmed receipt of the microphone packets, yet
  the receiver reported no inbound audio. Giving WebRTC `a=ssrc:N cname:teams-audio` restored decoded
  speech with the same video section. On both remote offers and answers, the desktop and Android
  translators now supply that line only for sending audio with one nonzero, single-source range and
  no explicit source. Camera and screen routing keep their MIDs. See DEC-20261229-e4d65a.
- **Call record**. Every Teams call, placed or ringing, leaves a text record on the device, for "Copy call
  report" in Settings > Voice (DEC-20261231-f87871): rv-core `call_record.rs` (files in `calls/` beside
  `voice.log`), `provider-api` `callRecord.ts` (files kept by `apps/mobile/ui/callRecords.ts`). Lines take the
  recorder's own words and numbers only (`Fact`), so no name, address, link or key can enter one; an unknown
  word reads "unlisted". Times count from the call's start. The media engine adds its connection's states and
  a sample every ten seconds (packets each way, losses, round trip, silence each way, the selected pair's types,
  each share's size and rate): `Event::Media` and `Event::MediaState` from the sidecar, the `media` event of
  the Android module (`MediaNews.kt`). The iOS module sends none yet, so an iPhone's record has the steps alone.
  The last 50 calls are kept, and a report stops at 256 KB, newest first.
- **Leaving at any point calls the call off** (DEC-20261231-cbff80). Closing the window during the waits for the
  socket's address, the relays or the first offer places nothing; during a request to Teams, the conversation
  it creates is left once the answer comes; while a ring is answered, nothing is accepted. Both clients used to
  go on unseen with the microphone open. Desktop: `VoiceController::attempt` marks where the preparation
  begins, `disconnect` ends every wait since (`unless_left`), `close` is for a call that failed. Mobile: the call
  screen opens its voice session through `lib/callAttempt.ts`, whatever the provider, and `provider-teams`
  listens for the engine's `left` as soon as the session opens (`Presence`). SwiftUI can cancel Teams placement from its window.
  WhatsApp still opens that window only after placement on SwiftUI.
- **Android keeps the account connected during a call** (DEC-20261231-3fd300). The app used to close its
  socket as soon as it was no longer in front, which a permission dialog, the consent to share, a locked phone
  or the shared app all do: the answer to a share, a hold or the other side's hang-up was then lost.
  `lib/callLink.ts` holds the socket from the call screen's opening (before the microphone is asked for) until
  the voice engine no longer has the call (`callGone`), for the accounts that signal calls themselves
  (`signalledHere`: Teams, WhatsApp). JavaScript's timers stop behind another app, so the `RocketVibeCall`
  headless task (`ui/callTimers.ts`, started by the voice module's `keepTimers`) runs for as long.
  Checked on an Android 16 emulator in a WebRTC call with a browser: 18 s behind another app while sharing, then
  40 s locked, without a missed answer, message or hang-up. A live Teams call and a real phone were not.
- **Sharing on Android**. The call notification says "Sharing your screen" and has "Stop sharing", the call
  screen a banner with the same. Someone else's screen takes the stage before one's own (`lib/callStage.ts`),
  which becomes a small card, as on desktop. In full screen the app turns with the phone (`followRotation`),
  upright elsewhere.
- **Two-way media check**. The Linux voice workflow runs [the desktop test](../../apps/desktop/crates/rv-core/tests/teams_media.rs)
  against the sidecar it just built. Two local controllers exchange offers and answers through the
  Teams translators with the audio source and header extensions above. Each must decode the other
  participant's tone, follow independent mute and unmute, and receive moving camera and screen
  patterns under the right identity. To exercise both codecs from the 1:1 web capture, the test limits
  cameras to H.264 and shares to AV1. It checks colour and aspect ratio, both cameras at once,
  each side sharing in turn, restarting the first share, and stopping either feed while the other continues. It uses
  `RV_VOICE_FAKE_AUDIO=sine`, `RV_VOICE_FAKE_VIDEO=pattern` and `RV_VOICE_BIN` pointing to the
  built sidecar with `cargo test --locked -p rv-core --test teams_media -- --ignored` in the
  desktop workspace. It needs no tenant or credentials. Microsoft Test Call remains the live audio
  check. Neither exercise verifies ringing on another device or video through the Teams service.
- **Keeping it up** (found live, 2026-11-07): the `epconv` answer's `links.subscribe` is the
  conversation's broker, a long poll (`GET`, `x-usebatching: 1`) answering `{message, nextSubscribeUrl,
  expirationTimeInSec: 30}`: a client that stops polling loses its media about 35 s in (ICE disconnected,
  then failed, no `callEnd`), which the echo bot does not show. rv-core `hold_subscription` keeps polling at
  each `nextSubscribeUrl` for the whole call. As Teams' web client does, the app also `PUT`s
  `updateEndpointMetadata` and, once accepted, registers on `links.callLeg`
  (`{callAcceptanceAcknowledgement, callParticipantUpdate}`, both the same links). With these a call with a
  person ran 3 minutes with no loss.
- **Local media during hold** (DEC-20270102-8bd4e3). The desktop engine accepts
  `SetCallHeld` on externally signalled calls. It stops the share and its sound,
  closes the camera, pauses video senders and drops incoming playback and video.
  An unbuffered track with no input replaces the microphone. Replacement
  connections keep their normal directions with the same media restrictions.
  Resume uses a new camera capture and the latest mute and deafen choices.
  A matching `CallHeld` acknowledges the engine change only. The controller ends
  an unresponsive sidecar after one second.
  Android (DEC-20270102-d93534) checks the call ID before applying
  `setCallHeld` on the main thread. It detaches the tracks, suspends recording
  and playback and closes the captures. Each screen request expires on hold,
  including one waiting for Android consent or the projection service. A fresh
  peer connection keeps the audio and camera sections available through resume.
- **Local hold signalling** (DEC-20270102-b5962e). Both Teams providers retain the
  leg's Hold and Transfer links across partial updates, including a move during
  hold. Each call's `LocalHold` separates the press from sending the request.
  The controller must stop media and sharing first, then confirm the call is
  still a connected pair. Only a successful Hold reply with a trusted
  `holdResponse.links.resume` allows Resume. A queued Resume goes there once.
  A failed Resume keeps that address and media stays silent. A failed Hold
  allows retry or an explicit return to the call. A 404 or 410 ends the call.
  Late replies and completion pushes cannot reopen media.
- **Outgoing blind transfer protocol** (DEC-20270102-84c60c). The Rust and TypeScript
  providers can build a request for a third work account after local hold
  succeeds. Each attempt has separate callbacks and sends no call topic.
  A successful HTTP response leaves the attempt waiting. Acceptance starts
  a 60-second wait for completion. A numeric zero completes the transfer,
  as does the original peer leaving after acceptance. A timeout after
  acceptance gives an unknown result. Refusal, a failed completion or
  30 seconds without acceptance leaves the call held for retry or Resume.
  Live interoperability remains unverified.
- **TypeScript transfer controller** (DEC-20270102-12ec3e). An engine can supply
  `localHold.transfer` to open a chooser and confirm a target. Opening starts
  Hold unless the call is already held. Cancelling leaves the call held.
  The controller checks the current peer and leg before sending. It processes
  callbacks and deadlines outside the offer queue and blocks Resume while a
  result is pending. Leave stops the request and its timer. On success or an
  unknown outcome the engine receives the final status before the original
  call ends. On Android (DEC-20270102-3e68ba), a build with native hold
  support binds the controls to the current call. The inline picker uses
  Teams directory search and keeps the selected name locally for the
  confirmation and outcome. The result replaces the call retry page.
- **Desktop transfer controller** (DEC-20270102-04922f). The hold loop exposes
  `TransferAction` and `Snapshot.call_transfer` for a connected pair with
  both links. It checks the peer again before sending and uses the current
  address. A separate push receiver preserves the order of acceptance and
  hang-up even during a stalled media negotiation. Only success or an
  unknown result retains the target name after teardown.
- **Desktop transfer controls** (DEC-20270102-ab5c24). GPUI, GTK and SwiftUI
  replace the call tiles with a picker once Hold succeeds. The call account
  searches Teams for people. The picker shares the protocol's work account
  filter, drops duplicate IDs and shows the sign-in name when available.
  The confirmation names both sides and warns about voicemail. The voice
  controller checks the held peer again at confirmation. Cancel leaves
  the call held. A failed transfer allows retry or Resume. Success and an
  uncertain outcome replace the usual call retry actions with Close.
- **TypeScript hold controller** (DEC-20270102-8e3fd0). An engine can supply
  `localHold` to receive status and connect call actions. The media stop starts
  immediately. A share stop can take up to two seconds to be acknowledged.
  Failure to confirm a media change within two seconds ends the call. Requests
  run outside the offer queue, so the call can move or end during a hold.
  A replacement keeps media closed until an explicit return. The controller
  retains remote hold evidence and shows it only if it persists two seconds
  after resume. In a one-to-one call it excludes newly appearing bot IDs
  (`28:`) during this interval from the participant list until they leave.
  This assumes those bots provide hold music.
- **Desktop hold controller** (DEC-20270102-a9ca22). The desktop call loop accepts
  Hold, Resume and Back through the voice controller. A separate task handles
  the request while signalling processes offers and hang-up. It waits for the
  sidecar to confirm silence and gives a share stop up to two seconds from the
  press before using the latest Hold link. A failed sidecar acknowledgement
  ends the call. A refused Hold or Resume leaves media closed. The desktop
  controller follows the same peer, bot and replacement rules as TypeScript.
  GPUI, GTK and SwiftUI expose the controls (DEC-20270102-31ee8e). The three
  views use the same status, elapsed hold time and recovery actions from
  `Snapshot`. A failed Hold offers Back and, when possible, Try again. A
  failed Resume offers only Try again. Camera and screen controls stay
  hidden during local silence.
- **Android hold controls** (DEC-20270102-6c19c6). Placed, answered and waiting
  Teams calls connect the same actions through `teamsHold` when the Android
  voice module provides `setCallHeld`. Only the active call can act on its
  media acknowledgement. The share notice survives a refused Hold. The
  timer starts at acceptance. Older clients and iOS omit the controls.
- **Remote hold** (DEC-20270102-42347d). For a one-to-one call the clients interpret
  inactive audio on every device of the remote person as a hold. Any active audio
  stream clears it. Missing directions, mute and bot updates give no evidence of a hold.
  They also recognize a successful `retargetCompleted` with explicit code 0 and
  `audioBotType` equal to `audioPlayback`. Both signals are covered by simulated
  callbacks and await verification on Teams. They stop the outgoing share and hide
  its control until resume. A meeting member's hold only changes the roster label.
- **Hold and resume by offer**. An all-inactive offer in a one-to-one call also
  indicates a hold. A new active direct offer clears that indication. On the media
  server the roster can signal a hold even while media sections stay active.
  `call/mediaRenegotiation/` pushes `mediaNegotiation
  {mediaContent {blob, mediaLegId}, links {mediaAnswer}}`, answered by a `mediaAnswer` POST. **Teams
  renumbers the audio section's `a=mid` in such an offer**, which libwebrtc refuses ("The order of m-lines in
  subsequent offer doesn't match"): the offer goes to the sidecar (`Command::RemoteOffer`, `Event::LocalAnswer`)
  under the call's own `mid` (`renegotiation_offer`), and the answer goes back under Teams' `mid` with every
  section of its offer, refused ones at port 0 (`teams_answer`). A hold that was refused kept the microphone
  flowing to the other side. Android does the same through `remoteOffer`. **Teams' hold offer also gives
  extension id 3 another URI** (its `skype.com/.../fast_bandwidth_feedback`, where the call had
  transport-wide-cc), which libwebrtc refuses ("RTP extension ID reassignment not supported"; found live
  2026-11-14: Teams waited about 15 s for the answer, then dropped the media, and a resume stayed on hold).
  `renegotiation_offer` therefore fits the offer to the call's last plain SDP: an `a=extmap` whose id or URI
  that SDP binds otherwise is left out, so the answer declines it.
- **Frozen video after a renegotiation** (2026-12-31): with a video source named in the plain SDP (`a=ssrc`),
  a packet arriving while the receivers are stopped for the new negotiation made libwebrtc log "Receive stream
  for SSRC already exists", then `SetSink: nullptr`, then "not connected to a VideoSink" for each picture:
  decoded and never shown again. `plain_section` (`plainSection`) names no video source, so that sink is the
  right one ([DEC-20261231-a82ce1](../decisions/DEC-20261231-a82ce1-teams-video-sources-stay-unnamed.md)).
  `RV_CALL_DEBUG=1` prints each video's pictures sent, received and decoded. The Jitsi, Mattermost and Slack
  sections still name theirs.
- **What this side says of its share** (2026-12-31): starting until a picture was captured and Teams took it
  (its answer in a 1:1 call, `updateMediaDescriptions` in a hosted one, whose link must come within 5 s), then
  shared, then off with the reason. A hold (`on_hold`: every open audio and video section `inactive`), their
  screen in a 1:1 offer or a newer live screen in a hosted roster ends it before the answer goes out
  ([DEC-20261231-f2d74b](../decisions/DEC-20261231-f2d74b-a-share-is-said-only-while-it-runs.md)).
- **A refused offer**: Teams answers an offer it cannot take with a push on the offer's `rejection` link
  (`call/rejection/`) carrying `mediaNegotiationFailure` and `debugContent` (`CallEvent::Rejected`). The
  sidecar then rolls its local offer back (`Command::OfferRejected`, Android `offerRejected`), the layout
  withdraws the offer and the sending state returns to what was last agreed, so the next change is offered
  anew. Before (2026-12-09), the rejection was ignored: libwebrtc stayed in `have-local-offer`, refused the
  other side's next offer, and the call lost its sound, then Teams ended the conversation.
- **A late acceptance**: on a placed call Teams may push `callAcceptance` after `mediaAnswer`; it is
  acknowledged once, its `mediaRenegotiation` link adopted and the call leg registered once, or the
  renegotiation link is lost and no camera or share can be offered.
- **Ending**: the other side's `callEnd`/`conversationEnd` ends the voice session with `remote_ended`
  (a push whose URL ends in `conversation/conversationEnd/` carries the end in its body, not under that name),
  90 s without an answer with `no_answer`. Neither is a join failure (`Ended::is_join_failure`), so the page
  does not open: it would ring them again.
  When no `callEnd` reaches this endpoint (seen once: the call went on until its media failed), the calling
  registration's `evt` 116 push naming this conversation (`cp.conversationController`, gzip) ends it too
  (`frames::conversation_over`, `same_conversation`), believed only 5 s after the answer since the push that
  follows an answer is not yet known to be 115 rather than 116. Desktop uses arrival at the
  call queue for this check. A slow leg registration used to make an event that arrived at
  pickup look old enough to end the call. A 5.2 second delay reproduces this in the Linux
  call test. A later 116 for the same conversation still ends the call. Mobile does the same
  (`CallDeps.over`), and the push stops only the ring its `correlationId` names.
- **Who speaks**: one mixed stream, so a person's own level is known only with one person in the call.
- **Checked live (2026-11-06)**, Microsoft's Test Call (`UserInitiatedTestCall`, `to: []`, then the bot
  `28:cf28171e-...` invited by `addParticipant`; it rings no one), a tone from `rv-voice`, through
  `Session::place_teams_call` (`examples/teams-test-call.rs`; the signalling alone in rv-teams
  `examples/teams-echo.rs`): token taken, answer received, DTLS up, the bot heard as decoded audio (its tile
  speaking and silent in turn), 0 packets lost each way at 10 ms, roster, leave. **A person rung the same
  day**, the GTK AppImage calling an account in Teams' web app in the same tenant, four short calls (5 to 15 s):
  the native window opened, a decline ended it with its message and no page, the user heard audio both ways on a
  real microphone and speakers, the name and speaking indicator were right, and hanging up from either side
  ended it; 0 packets lost, no fallback. A call past 35 s died until the broker lease was held; with it a call
ran 3 minutes (2026-11-07). The `a=mid` rewrite for hold and resume is in place but not yet run with a person. The media server connects before the callee answers, so `connected`
  comes while it rings (the window shows "waiting" until someone else is in the roster). **Not run**: hold and resume after the
  `a=mid` fix; a group chat's call; another network; SwiftUI (macOS CI only), Android on a
  device (Kotlin compiled only). Channels and meetings: below.
- **Switching Teams calls on desktop** (DEC-20270101-76d2dc). An invitation during a live Teams call uses its own attachment link. An attachment failure leaves the existing voice process untouched. After attachment, offer validation and the replacement process greeting, the first process exits before the new process receives its microphone and connection commands. Only the call active at invitation time can be replaced.
- **Retrying Teams on GPUI, GTK and SwiftUI** (DEC-20270101-6bb0bb, DEC-20270101-715ca8). A refusal before media connects stays in the same window as an established call that drops. The call window owns the attempt from the start, including profile lookup. Each explicit retry gets its own controller, so a late reply from an older attempt cannot change the new one.
- **Retrying Teams on mobile** (DEC-20270101-def6dc). The call screen owns placement. A failed placement and a disconnected media session both show a reason. Retry mounts a new attempt. A call card keeps its meeting target, while a callback after a switch uses the current caller’s room and drops the original invitation and membership. Temporary ring keys cannot be dialled.
- **Replacing a Teams presenter** (DEC-20270101-36111a). GPUI, GTK and SwiftUI read the remote screen owner's identity from the voice controller when the source is chosen. The controller checks that identity under the same lock that starts the share. Mobile checks the active room and presenter again before opening the system capture prompt. Neither check covers changes after capture has been requested.
- **Teams computer sound** (DEC-20270101-804667). The voice sidecar accepts `SetScreenSound` for an attached external screen. It downmixes 48 kHz stereo to mono, keeps at most 50 ms queued and adds it to the processed microphone with saturation before WebRTC. Muting or deafening drops the capture. A fresh capture can start only on a still enabled share. Detaching the screen or replacing the media session clears the choice.
- **Idle sleep on desktop** (DEC-20270101-cc4795). Once a Teams call is placed, joined or answered, `carry` requests an idle sleep inhibitor through `keepawake`. The worker acquires and drops the request on the same thread. Linux uses logind, Windows uses the thread execution state and macOS uses IOKit. The call continues if the OS refuses. A reconnect or handoff keeps the request. A hang-up releases it even if the server is slow to confirm the leave.
- **Ending a Teams call** (DEC-20270101-e22743 and DEC-20270101-3636ad). A matching call end and a confirmed conversation end bypass the queue of ordinary signalling events. Both these events and a local hang-up cancel the running call’s requests, including the lease poll. A local leave is sent separately. A placement that has yet to return its leave link still cleans up a late success.
- **Switching Teams calls on mobile** (DEC-20270101-bebe74). The ring queue ties the answer action to the active engine room. Android and iOS compare it again before closing the original peer and opening the new one. On Android the transition through idle ends the first provider session. A second invitation that expires or stops ringing produces one missed notice unless answered elsewhere.
- **Incoming Teams ring duration** (DEC-20270101-2dd914). Desktop and mobile keep the first invitation’s deadline through duplicate events, waiting and account handoff. A matching end or pickup stops it immediately. With no end event the offer expires after 60 seconds. The 45-second limit for a lease poll is independent.
- **Answering an incoming call** (2026-11-11, from `teams.cloud.microsoft_call_in.har`): the ring
  push (`evt` 107, `gp`) carries the caller's offer (`callNotification.mediaContent.blob`, its
  `mediaLegId`), the `attach` link and the conversation's controller (`frames::Answering`, kept per
  room in `Session::teams_answerable`). Accept POSTs `attach {attach {requireMediaContent: false,
  links {end}}, additionalActions: [{name: join, url: <controller>, input {conversationRequest
  {roster, links}, participants {from}}}]}`, whose answer gives the call's links (`acceptance`,
  `subscribe`) and the conversation's (`leave`, `updateEndpointMetadata`, `calling::attached`); the
  sidecar answers the offer in answering mode (`ConnectExternal {answering: true}`, then
  `RemoteOffer`), and `acceptance` takes `callAcceptance {acceptedBy, acceptedCallModalities: [Audio],
  links, mediaContent {blob, mediaLegId}}` (answered by `callAcceptanceAcknowledgement`). The call
  then runs as a placed one (`drive` with the answer's mid: lease, metadata, renegotiations, end).
  When the attached incoming direct leg provides a progress link, clients post
  `callProgress {status: ringing, sender, phrase: ringing}` while preparing the answer. Failure
  of that update does not cancel pickup. The web client's `updateParticipantProperties` is
  still omitted. A live incoming call with these changes remains unverified. A ring without the offer
  goes the way a call card's Join does (a group chat's ring is joined, not answered: below). Android does the same in `provider-teams`
  (`answerExternalCall`, `connectExternal(..., answering)`). SwiftUI switches to a background
  account before answering its ring. `callKeepAliveInterval` (2700 s): the call
  leg is kept alive (below, 2026-12-19).
- **Channels and meeting chats** (2026-11-18, from `teams.cloud.microsoft_channelmeeting.har` and
  `teams.cloud.microsoft_calendarmeeting.har`): their call is the thread's own, joined rather than rung
  (`TeamsSync::thread_call`, Android `joinsInRoom`), from the call button and a call card's Join alike.
  The thread's document (`threads/<id>?threadProperties=1`) names it: a running call in
  `awareness_conversationLiveState:<n>` (a JSON string, `status: Active`, `meetingInfo {organizerId,
  tenantId}`, else `groupCallInitiator`), else the meeting chat's `meeting` (`organizerId`, `tenantId`,
  `meetingJoinUrl` whose last segment is the message, `0` for a Meet now); `calling::meeting_join`.
  **Joining** is two POSTs, as Teams' web client does: `epconv` with `conversationRequest` (no
  `callInvitation`), `groupChat {threadId, messageId}` and `meetingInfo {tenantId, organizerId}` resolves
  the conversation (`join_meeting`, answering its `conversationController`), then that controller takes the
  same join with `participants.to: []` and the `callInvitation` (`join_meeting_call`), answering the call's
  links (`subscribe`, `leave`, `updateEndpointMetadata`); the call then runs as a placed one. A channel with
  no running call **starts** one in a single `epconv`: `conversationType: huddleGroupCall`,
  `suppressDialout: true`, `groupChat {threadId, messageId: null}`, `to: []` (Teams' web client also lists
  the channel's people with `invitationType: nudge`; not sent). A channel's call is keyed `messageId: 0`:
  Teams' own rejoin used it. A meeting chat with neither, or any failure, is told with Open in Teams. **Not yet run
  live**: whether the meeting's media server answers by `call/acceptance/` as a person does, a lobby, the
  roster of a large meeting.

### Long calls: what ended them, and recovery (2026-11-05)

Two Rocket.Chat calls on meet.barrut.me closed by themselves after about an hour and a half. Nothing
was logged, so the exact trigger of those two is not known; the code showed why any trigger closed
the window without a word: the sidecar ended the call on the first of three events (the XMPP socket
gone, `PeerConnectionState::Failed`, a Jicofo `session-terminate`), rv-call ignored a Jicofo
`transport-replace` (its ICE restart or bridge move, which Jicofo then ends the participant for),
and every window closed on `snapshot.ended` whatever the reason. Now:
- **rv-call** (`jitsi/client.rs`): a socket with no frame for 90 s (`SILENCE`; pings every 25 s,
  `PING_EVERY`, are answered) is lost, even when TCP has not said so; a `transport-replace` from the
  focus ends the session at once (`transport_replaced`); `RV_CALL_DEBUG=1` prints each Jingle action
  and why a session ended.
- **rv-voice** (`call.rs`): `run` takes a joiner, not a join; a session lost on the way
  (`Stop::Lost`) is joined again with a new peer connection after 1, 2, 4, 8, 15 s
  (`REJOIN_DELAYS`; the count resets once a session connected), the window showing `Reconnecting`,
  the microphone and deafen choices kept and told to the room again. Commands still work between
  tries; hanging up stops at once. Only when every try failed is `Disconnected` sent, with the last
  reason. `RV_CALL_DEBUG=1` prints the peer connection's states.
- **Android** (`JitsiCall.kt`): the same loop in `JitsiSession.run`, a media `FAILED` recorded as
  the session's loss rather than ending the call, `reconnecting` read by `VoiceEngine` as the
  `reconnecting` state; only a first join that fails switches to the meeting's page.
- **Windows**: GTK `native_call.rs`, SwiftUI `NativeCallWindow.swift` and Android's call screen show
  "Reconnecting…" and, when a call ends other than by hanging up here, keep the window with "Call
  ended: <reason>" (`Ended::explained`, rv-core; rv-ffi `JitsiCallState.ended_reason`) and a Close
  button.
- **Evidence**: a 105-minute probe (two sidecars sending a tone, `RV_CALL_DEBUG=1`, a test room on
  meet.barrut.me) to see what the server does on a long call; see its result below.
- **The window that closed on long calls (2026-11-06)**: Jicofo ends the Jingle session of a participant
  alone in the room (`single-participant-timeout`, about 20 s) with a `session-terminate`, and offers a
  new session when someone joins. rv-call took that for the end of the call (`Ended("terminated")`), so
  the shipped 0.30.2 window closed: reproduced on meet.barrut.me with its own sidecar (B leaves, A
  `disconnected: terminated` 28 s later). The Jitsi web client stays in the room. Now rv-call emits
  `Event::MediaEnded`: the sidecar and Android close the peer connection and wait in the room for the next
  offer.
- **The socket lost during a long call (2026-11-06)**: two 0.30.2 sidecars in a test room, both staying:
  at 1 h 37 min 49 s one lost its signalling socket (`connection_lost`) and ended, the other one, alone,
  got `terminated` 20 s later and ended too. That is the reported 1 h 30. meet.barrut.me is behind
  Cloudflare, the other socket lived on on the same machine, and the media does not go through that socket:
  losing it must not end a call. Now it rejoins: a real socket shut down mid-call (`shutdown` on the
  sidecar's own descriptor) gave `reconnecting`, then connected and audio both ways 2 s later, with no
  `disconnected`. rv-call prints the socket's error to standard error.
- **A fresh factory per media session**: a second peer connection on a `PeerConnectionFactory` whose first
  connection closed gets the remote tracks but no audio frames (reproduced: A level 0.0 for C while C heard
  A; with a new factory A heard C at 0.8). `call.rs` `media()` makes the factory and the microphone track
  anew for each session, after `MediaEnded` and after a lost session alike. Android already rebuilt its
  factory (`dropMedia`).
- **Traces**: `rv_core::voice::set_log` (GTK `crashlog::dir()/voice.log`, rv-ffi `<cache>/voice.log`, kept
  under 4 MiB with one `voice.previous.log`) gives the sidecar its `RV_VOICE_LOG`; `call: lost`, `call:
  ended (reason)`, `call: media session ended` and the controller's `session ended` land there.

The windows are built from the Vibez voice page's parts: GTK `chat::voice` exports `controls`,
`avatar_card`, `avatar_frame`, `name_tag` and `Occupant`; SwiftUI `VoiceTileFace`,
`VoiceControlButton`, `VoiceHangUpButton`; Android `VoiceTile`, `VoiceCard`, `ControlButton` in
`ui/voice.tsx`. No photos (Jitsi occupants are not accounts): the initial. Devices: GTK's microphone
menu lists inputs and outputs (`VoiceController::devices`); SwiftUI and Android have no device menu
in a native call yet.

### Mattermost Calls plugin, audio (2026-11-11)

Self-hosted Mattermost's calls are the `com.mattermost.calls` plugin (v1.12.3 on the bench), an
SFU (rtcd) inside the server. Learnt from the plugin's compiled web bundle (its compiled builds
are MIT; the source is AGPL, read for the protocol only, never copied) and from rtcd's source,
then run on the bench. kChat has no such plugin: its calls stay kMeet's.

- **Signalling** (rv-call `mattermost`): the client opens **its own** `/api/v4/websocket`
  (`authentication_challenge`), then `custom_com.mattermost.calls_join {channelID, title, threadID}`;
  per-connection events carry `data.connID` (`_join` ack, `_error` refusal such as "insufficient
  permissions" when the channel's calls are off, `_signal` with `data.data` the JSON `{type, sdp |
  candidate}`); channel events (`_call_state` with `call` as a JSON string of sessions,
  `_user_joined`, `_user_left`, `_user_muted` / `_user_unmuted`, `_user_voice_on` / `_off`,
  `_call_end`). The client offers; **the SDP goes out as MessagePack** `{action: ..._sdp, seq,
  data: {data: <zlib of {type, sdp} JSON>}}` in a binary frame; candidates as `_ice {data: <JSON>}`.
  `_mute` / `_unmute` / `_leave` act. A session starts muted: the adapter unmutes once its offer
  went out unless the user muted.
- **The SFU forwards no one's audio until the client's data channel is open** (rtcd
  `handleDCNegotiation` waits on `dcOpenCh` before `handleTracks`): the offer opens one
  (`calls-dc`), which `CallSignaling::data_channel` asks the engine for (sidecar `ensure_pc`, Kotlin
  `peer()`). Without it the call connected but stayed silent both ways. SDP over the channel
  (`EnableDCSignaling`) and its lock messages are not used: the server takes its own lock.
- **Tracks** carry the sender's session id as their stream id, so `Member.id` is the session id
  and who speaks comes from the audio itself; names come from `GET /plugins/com.mattermost.calls/<channel>`
  (`call.sessions[].{session_id, user_id}`), read by the apps (rv-core `ensure_plugin_call_people`,
  the mobile `pluginCalls.personName`).
- **REST** (rv-core `mattermost/calls.rs`, mobile `pluginCalls.ts`): `/version` says the plugin
  runs, `/<channel>` whether its calls are `enabled` (else `/config` `DefaultEnabled`), `/config`
  the `ICEServersConfigs`, `/turn-credentials` when `NeedsTURNCredentials`. An unlicensed server has
  `GroupCallsAllowed: false`: direct messages only. Its `custom_calls` post (`start_at`, `end_at`)
  is the call card, `mmcalls:<channel>` its call id; a DM's running one rings like kChat's.
- **Checked live (2026-11-11)**, two `rv-voice` sidecars as `bob` and `rvadmin` in their DM on the
  bench, each with a tone: joined, the roster right, both tones received (0 lost), speaking shown
  from the audio, mute and unmute seen by the other side. **Not run**: the GTK and SwiftUI windows,
  Android, a channel call on a licensed server, TURN, ringing (off on the bench).
- On this machine the sidecar hung creating libwebrtc's factory while the GPU driver was stuck
  (`drm_sched_entity_flush`, the video encoders' probe): the test ran with `/dev/dri` hidden
  (`unshare -rm`). A machine in that state cannot start any native call.

### Video in native calls (2026-11-12)

- **rv-call** names video: `Event::Videos` (the whole list of remote cameras and screens, by track or
  stream id, whose, which kind), `can_send(kind)`, `video_stream(kind)` (the msid stream id of this
  side's camera or screen track), `set_video(LocalVideo)` (told after a track was attached or
  detached; the adapter renegotiates as its provider does), `offers_local_sections` (Jitsi: a local
  track goes on the first unused transceiver, which its offer's own section created; otherwise a
  fresh `SendOnly` transceiver, never one the server opened for someone else's track, which libwebrtc
  then refused to answer), `video_of(track, stream)` (a provider naming tracks in their ids),
  `data_channel` with `data_protocol` and `Event::DataMessage`.
- **Sidecar** (`call.rs` `Videos`, `sync_video`): the camera and screen captures of `video.rs` (the
  LiveKit path's) become tracks of the call's peer connection, made anew for each media session's
  factory; remote video tracks go to the app's frame stream (`video::watch_rtc`) under the member's id,
  this side's previews under `frames::LOCAL_PREVIEW`; `Event::CallVideo` says what the provider takes
  (`Snapshot::call_video`). A renegotiation offer goes out at once on a connected call; when the
  server's offer crosses it, this side rolls its own back, answers, offers again, and an answer it
  cannot set is answered by offering again (at most 3) rather than by rejoining.
- **Jitsi and kMeet**: the client announces `rtp:video`, `receive-multiple-video-streams`,
  `http://jitsi.org/tcc`, `urn:ietf:rfc:4588` (rtx) and `dtls-sctp`. Without transport-cc Jicofo offers
  no bandwidth feedback, and **without a bridge channel the bridge forwards no video at all**:
  meet.barrut.me offers neither SCTP nor a colibri WebSocket, and Jitsi's web client adds a `data`
  content to its `session-accept` itself (captured 2026-11-12); the client does the same (an
  `m=application` section in the synthetic offer, the data channel "JVB data channel", protocol
  `http://jitsi.org/protocols/colibri`) and sends `ReceiverVideoConstraints` (720 lines a camera, 1080
  a screen) over it, or over the bridge's WebSocket when one is offered. Each remote camera or screen is
  a receive section (`sdp.rs` `Stream`: a source name's SSRCs and groups; a simulcast camera received as
  its first layer and that layer's rtx, which the bridge forwards every layer under); this side's
  camera and screen go on two sections of their own (`video`, `screen`, VP8 first) and reach the focus
  as `source-add` / `source-remove` (`<endpoint>-v0` camera, `-v1` desktop, with `videoType`), read from
  libwebrtc's answer by their msid stream; `SourceInfo` in the presence says which are muted, and a
  muted remote camera is dropped from `Videos`.
- **Mattermost Calls plugin**: `/config` `AllowScreenSharing` and `EnableVideo` say what a member may
  send (`MattermostCall::screen`, `camera`); `screen_on {screenStreamID}` / `video_on {videoStreamID}` go
  before the offer carrying the track, `screen_off` / `video_off` after; the SFU names a forwarded track
  `<screen|video>_<sender session>_<random>` (`mattermost::video_of`). The plugin's web client learns the
  kind from a `MediaMap` data-channel message instead, not read here.
- **Checked live (2026-11-12)**: two sidecars (`RV_VOICE_FAKE_VIDEO=pattern`) on meet.barrut.me each
  decoded the other's camera (640x480) and screen (1280x720); Jitsi's web client in headless Chromium
  decoded the sidecar's camera and screen, and the sidecar its simulcast camera; on the Mattermost bench
  (`EnableVideo` off) screens both ways, a camera only in fits (the server does not carry them with
  video off). The GTK window against a real Jitsi call (`RV_SMOKE_NATIVE_CALL`, Fedora image under
  Xvfb): the peer's screen on the stage, both cameras in tiles. On this machine the sidecar's libwebrtc
  hangs creating its video codecs while `/dev/dri` is reachable (the stuck GPU driver above): tests ran
  with it hidden.
- **What is shared**: the screen button of a call window opens the same share picker as a Vibez room
  (GPUI `voice_menu::share_picker`, GTK `share_picker`, SwiftUI `SharePicker` on a `ShareTarget`), with
  the last quality kept; it closes with the call. Until 2026-12-31 the button shared the first screen
  without asking, except on Wayland. On macOS the picker checks the screen recording permission first.
- **Windows**: GTK `native_call.rs` (camera and screen buttons where the provider takes them, a camera
  in its tile, a shared screen, someone else's first, on a stage above the people); SwiftUI
  `NativeCallWindow.swift` over rv-ffi `JitsiCallSession` (`frame`, `set_camera` behind a camera button
  where `can_camera`, screen share); built and tested on a Mac (2026-11-24), not run in a call there.
- **The room's chat beside the call**: GTK `call_chat.rs` (the room's latest messages from the store,
  redrawn on its changes, and a composer posting through the outbox) behind a header button
  (`native_call::Opened::chat`); SwiftUI the room's `MessageList` and `Composer` on a `RoomModel` of
  its own (`AppModel::callChat`).
- **Android** (`JitsiCall.kt`, `NativeVideo.kt`, rv-voice-mobile's `local` event and `video`/`videoOf`
  calls): `JitsiSession` sends the front camera (Camera2) and the screen (media projection, `VoiceService`
  taking that foreground type while a native call shares), the captures outliving a media session; a
  track goes on the first unused section where the provider's offers carry this side's (Jitsi), else on a
  send-only section of its own; the data channel opens with its protocol, its messages waiting for it;
  crossing offers handled as on desktop. Remote videos are named from the call's list, else from the
  track's own ids, else shown as their stream's camera until the list comes. The call screen shows a
  camera in its tile, a shared screen on the stage with the people in a strip (`ScreenStage`, shared with
  the Vibez voice screen, [saying it waits](../decisions/DEC-20261231-7fe598-shared-screen-says-it-waits.md)
  until the view's first picture), camera and screen buttons only where the call can send them, and a chat button
  opening the call's room over the call. Checked by compiling only (Kotlin, TypeScript, rv-voice-mobile
  tests), not run on a device.
- **Owed**: the plugin's `MediaMap`. WhatsApp's
  video has its own path, below; Teams' is after it.

### WhatsApp 1:1 calls, audio (2026-11-11)

Unlike every other provider, WhatsApp's call is not WebRTC the sidecar can join: whatsapp-rust
(vendored, `crates/rv-whatsapp`) speaks it whole, signalling (`<offer>`, `<accept>`, the callKey
encrypted per device), the relay (one UDP socket, DTLS, SCTP and a data channel, `voip-relay-native`)
and its codecs: Meta's MLow (`voip-mlow`, pure Rust) and standard Opus (`voip-libopus`, the C libopus
that `opusic-sys` builds from its bundled source with CMake, statically). Its audio is PCM, 16 kHz mono
in 60 ms frames of 960 samples (`AudioSource` / `AudioSink` channels), whichever codec is on the wire.

- **Codecs** (2026-12-06): a call starts on MLow, or on Opus when the peer's capability says so at the
  accept. Inside the MLow profile a peer may send standard Opus behind MLow's CELT escape (a rewritten
  TOC) packet by packet, and three native Opus packets agreeing with the 60 ms cadence switch the call
  to Opus for good (the content probe, `CodecDecisionSource::Content`; it never switches back, and the
  switch is latched after a few changes). The library's `LibopusAudioCodec` (`src/voip/audio.rs`),
  installed per call by `with_platform_audio_codec` (`src/voip_control/wacore_backend.rs`), decodes both
  at 16 kHz (libopus resamples whatever band the peer encoded, fullband 48 kHz included) into the same
  jitter buffer MLow feeds, and encodes the microphone as standard Opus once the call is on Opus.
  Without it (before 2026-12-06) the escape frames were dropped as `CallEvent::ForeignAudio`, which the
  engine ignored, and a switch to Opus silenced the call both ways until it ended: nothing decoded the
  peer, and `on_mic` sent nothing, not even comfort noise (`outbound_frames_without_encoder`). That is
  the likely cause of choppy incoming audio and of audio lost for good once a screen share started, if
  the phone moves to Opus when its video starts; not confirmed with a phone. The engine now logs the
  codec switches, `AudioSilent`, `AudioReceptionStalled`, `AudioFormatMismatch` and a first
  `ForeignAudio`. Still owed in the library: once on Opus the probe no longer runs, so a peer going
  back to MLow would be fed to libopus and concealed as silence.
- **Build**: CMake and a C compiler wherever the engine builds: the Fedora image
  (`apps/desktop/docker/Dockerfile`, which `native-server.yml` builds too) and `desktop.yml`'s Fedora job,
  the AppImage's Arch (`scripts/appimage-build.sh`), Homebrew on macOS, MSYS2 on Windows (already there),
  the Swift image and the GitHub Ubuntu and macOS runners (already there). Android: `build-android.mjs`
  passes `ANDROID_NDK_HOME` and `ANDROID_PLATFORM`, so `opusic-sys` configures CMake with the NDK's
  toolchain file for each ABI. libopus is BSD-3-Clause, its `COPYING` the `opusic-sys` crate's `LICENSE`,
  so both licence notices carry it.

- **The engine** (`engine/src/calls.rs`) keeps each ringing call's `IncomingCall` (`Ringing.incoming`),
  answers (`accept_call`) or places (`place_call`) with PCM channels, and serves them on a TCP socket of
  its own on 127.0.0.1 (a random port, a token line first, then 1920-byte frames both ways), so the
  app's audio engine carries the sound whichever process holds the engine: rv-core's thread on desktop,
  the app's own process through JNA on Android. Its `call` frames say `placed` (the real call id),
  `connecting` (with `host:port#token`), `active` (media connected) and `ended`.
- **Desktop**: `WaSession::carry_call` sends the command, waits for `connecting`, starts the sidecar on
  it (`Command::ConnectPcm`), names the peer (`RemoteRoster`) and follows the frames, the microphone
  (`mute_call`) and the hang-up (`hangup_call`). The sidecar (`call::run_pcm`) taps the frames the room
  would hear (echo cancelled, denoised, `Mix::set_tap`), low-passes them at 6.8 kHz and keeps one sample
  in three (`pcm_rate::Decimator`, a 95-tap windowed sinc whose history spans the 10 ms frames; the
  three-sample average it replaced folded a 10 kHz sound back as 6 kHz at half its level) and sends a frame
  every 60 ms (silence while muted); the far side's frames are interpolated to 48 kHz stereo and fed to
  the mix 10 ms at a time behind an 80 ms cushion. Like a room's loop, it reopens a sound stream that died
  (`Mix::broken`, at most every 2 s, `device_lost`), follows the default devices, and logs the 5 s stats
  under `RV_VOICE_DEBUG`. Checked with an echo server: one frame every 60 ms,
  the echoed tone heard and shown speaking.
- **Android**: the provider's `carryWhatsAppCall` and the voice module's PCM mode
  (`JitsiSession.startPcm`: `AudioRecord` `VOICE_COMMUNICATION` with `AcousticEchoCanceler` and
  `NoiseSuppressor`, `AudioTrack` `USAGE_VOICE_COMMUNICATION`, 16 kHz). The library cross-compiles for
  arm64 with the call features, libopus included (checked 2026-12-06 with NDK 27.1).
- **SwiftUI** (2026-11-12): the same `carry_call` through rv-ffi (`jitsi_call::carry_whatsapp`,
  `WhatsAppChat.answerCall` / `startCall`), shown in `NativeCallWindow`; background accounts ring
  through `background.rs` `rings`, whose `phone_only` keeps "Answer on the phone".
- **Relay stack** (2026-12-19): the media channel is one unordered SCTP stream with no retransmits
  (`MEDIA_CHANNEL_TYPE`, `src/voip/transport/native.rs`) on rtc 0.21.4 (`rtc-sctp`, `rtc-dtls`,
  `rtc-datachannel`, `rtc-shared`, exact pins in `crates/rv-whatsapp/Cargo.toml`), as upstream
  whatsapp-rust runs. 0.21.0-beta.2, pinned until then, abandoned a no-retransmit chunk at its first
  send (FORWARD-TSN then skipped packets still in flight: about 12% of the messages lost on a 2% lossy
  link, `media_keeps_flowing_both_ways_through_minutes_of_loss`), never reset the T3 error counter on
  acknowledgments (after six expiries T3 stops abandoning), ignored a peer's dedicated
  Forward-TSN-Supported parameter (its FORWARD-TSN answered by an ERROR, our cumulative TSN frozen at
  the first loss) and sent unbounded SACK gap lists. Calls that went silent both ways after 4 to 5
  minutes, still connected (reported 2026-12-19, GTK), are put down to those stalls: inferred, not
  yet proved on a call.
- **Signalling and relays** (2026-12-19, taken from upstream whatsapp-rust 9b9fdb7e, 941404c1,
  73bfa95a, e0d8f51a; not yet run on a call):
  - As the caller, once the offer ack arrives, the library sends `<relaylatency>` (the relay it dials,
    its packed IPv4 address and `c2r_rtt`, to the devices the ack lists), and once the callee's
    `<accept>` is handled, `<transport p2p_cand_round="1" transport_message_type="1">` to the
    answering device (`src/voip/facade.rs`). Both carry an `id` on the outer `<call>`, without which
    the server ignores them; the server's ack is only logged. Missing, some relays never forwarded the
    callee's audio to us (one-way audio on outgoing calls).
  - A cross-region relay names its token `xtoken_id`, with `xrtt_ms` (`relay_parse.rs`). Read only as
    `token_id`, it defaulted to token 0, the allocate was signed with another relay's token and
    refused with 452, and an outgoing call ended about 2 s in. Normal and cross-region candidates are
    kept apart by `(relay_id, kind)`, each with its own token and RTT.
  - The inbound playout ceiling is 400 ms (`PLAYOUT_CAP`, plus `PLAYOUT_HEADROOM` above a larger
    target, `wacore/src/voip/engine.rs`), up from 150 ms, which trimmed speech on ordinary relay jitter.
  - Each relay is dialled on both media ports at once, 3478 and 3480 (`dial_candidates`,
    `src/voip/transport/native.rs`): 3480 is kept when both answer, the other when only it does. A
    relay advertising 3480 was dialled on 3480 alone, so one answering only on 3478 never connected
    (`RELAY_CONNECT_TIMEOUT`, 12 s) and the call ended about 10 s after answering.
- **Diagnostics**: under `RV_WHATSAPP_LOG` the engine logs every 30 s each hop of the audio (`health`,
  `engine/src/calls.rs`): frames from the app's microphone, RTP from the relay (and SRTP failures),
  frames decoded for playout, frames taken by the app's speaker, as a warning naming the hops that
  carried nothing; the relay events (allocated, allocate failed or timed out, reconnect timed out,
  outbound media dropped), the relay channel's end with its reason and inbound tally, and rtc-sctp's
  own warnings (`not using ForwardTSN`, `received FwdTSN but not enabled`, `retransmission failure:
  T3-rtx`). A call past 6 minutes with `RV_WHATSAPP_LOG=<file>` and `RV_VOICE_DEBUG=1` says which hop
  stopped: RTP stopping first is the relay link, RTP flowing with SRTP failures the keys, frames
  delivered but no speaker frames the app's socket or `rv-voice`.
- **Run with a phone** on GTK only (2026-12-19): the call carried sound both ways until it went
  silent after 4 to 5 minutes (above). Not run on Android or macOS. Group calls (built in the library) are not offered.

### WhatsApp group video

The `call_members` command returns the group's eligible members, excluding local identities. A group `place_call` requires a confirmed list of 1 to 31 current members. The engine uses the library's group-bound video offer with that exact list. It accepts full offers and ignores group notification fan-out. The group handle owns termination. An individual reject or departure cannot hang up the room.

The library mixes audio. The engine's `group_calls.rs` watches the authoritative roster, emits connected remote identities in `roster` call frames and matches pictures to sender, device and relay participant ID. On the video socket, kind 5 carries a zero-terminated member ID followed by the usual picture, kind 6 the stopped member ID. A departure, device replacement or three seconds without video retires that decoder. The desktop sidecar, Android and iOS each keep a separate decoder for every sending member. Direct calls retain the original wire format. See [the invitation rule](../decisions/DEC-20261220-ce0123-whatsapp-group-video.md) and [the media rule](../decisions/DEC-20261220-15ce8f-whatsapp-group-media.md).

### WhatsApp 1:1 calls, video (2026-11-21)

whatsapp-rust carries video as H.264 access units (Annex-B, Constrained Baseline, RFC 6184 packets,
FEC, PLI) and leaves the codec to its consumer (`src/voip/video.rs`). In a 1:1 call there is one
picture each way: the library's screen-share signalling is for group calls only, so a shared screen
goes out as this side's video.

- **The engine** (`engine/src/call_video.rs`): the call's socket takes a second connection,
  `<token> video` as its first line (the audio one stays the bare token), then messages of a kind byte,
  a little-endian `u32` length and a payload. From the app: a picture (`u32` 90 kHz timestamp, one
  access unit), sending on or off, a keyframe request. To the app: the peer's picture (keyframe and
  orientation bytes, timestamp, access unit), the peer sending on or off, a keyframe request, a refused
  switch. A video call is answered with the library's video endpoints, then this side's direction is
  stopped; the peer's switch to video (`UpgradeRequestV2`) is accepted the same way, so their picture
  shows while the camera stays off. Sending on resumes this side's direction (`resume_video`) or asks the
  peer to switch (`start_video`, state 11); a refusal or a lapse (`UpgradeReject`, `RejectByTimeout`)
  comes back as refused. The call frames and rv-core are unchanged: the app knows the socket already.
- **Desktop** (`voice/src/pcm_video.rs`, `h264.rs`): `run_pcm` opens the video connection and says
  `CallVideo {camera, screen}`; the captures of `video.rs` hand their pictures to a tap (`Capture::tap`),
  the screen's while shared, else the camera's, encoded at up to 1280x720 and 15 a second (0.8 Mb/s a
  camera, 1.2 a screen, a keyframe every 3 s and on request). The codecs are libwebrtc's own: its
  static library links OpenH264 2.6's encoder and FFmpeg's H.264 decoder on Linux, Windows and macOS
  (not Android's), called directly with their structs laid out from the shipped headers (sizes checked at
  compile time). macOS's FFmpeg has no H.264 decoder (`avcodec_find_decoder` finds none), so there
  `h264::Decoder` is VideoToolbox's (`videotoolbox.rs`): the Annex-B unit split into NAL units, a new
  SPS/PPS pair opening a new decompression session, the rest sent as one length-prefixed sample, decoded
  synchronously into NV12 and copied out as I420. The peer's pictures are decoded, turned by their orientation (quarter turns, clockwise)
  and shown as their camera; a failing decoder asks for a keyframe at most once a second.
  `video_declined` turns the captures off and rv-core's camera and screen wishes with them.
- **SwiftUI**: the same sidecar through rv-ffi's `JitsiCallSession`, shown in `NativeCallWindow` (the
  peer's camera in their tile, the screen button); `WhatsAppChat::call_answerable` and `background.rs`
  `phone_only` offer the phone fallback when the sidecar is unavailable. The camera goes out since the sidecar captures one
  on macOS, and the peer's camera is decoded by VideoToolbox (2026-11-24; the `h264` round trip passes on
  a Mac, CI never runs it there). Built on a Mac, not run in a call.
- **Android** (`modules/voice/android/.../PcmVideo.kt`, `JitsiCall.kt`): `JitsiSession.runPcm` opens the
  video connection beside the audio (`PcmVideo.open`, WebRTC's native library loaded first for its
  buffers) and only then says the call takes camera and screen (`canCamera`, `canScreen`), so the call
  screen shows its buttons and tiles as for any native call. The captures of `NativeVideo.kt` are tapped
  (the screen while shared, else the camera): one picture every 66 ms, cropped and scaled within
  1280x720 (720x1280 standing) in whole macroblocks, turned upright (`YuvHelper.I420Rotate`), then
  `MediaCodec`'s H.264 encoder (`H264Encoder`: `COLOR_FormatYUV420Flexible` through `getInputImage`,
  Constrained Baseline where the codec lists it else Baseline, level 3.1, 0.8 Mb/s a camera, 1.2 a
  screen, 15 a second, a keyframe every 3 s and on `PARAMETER_KEY_REQUEST_SYNC_FRAME`); its
  `BUFFER_FLAG_CODEC_CONFIG` output (SPS and PPS, Annex-B) is put before each keyframe that lacks them
  (`PcmVideoWire.accessUnit`). The peer's units go from the first keyframe to `MediaCodec`'s decoder
  (`H264Decoder`, low latency from Android 11) rendering onto a `SurfaceTextureHelper`'s surface, its
  orientation as the frames' rotation (`setFrameRotation`), the frames shown under the peer's roster id
  as their camera (`DecodedFeed`); a lost unit or a codec error asks for a keyframe at most once a
  second. A refusal stops both captures and emits `videoDeclined`, which the call screen shows as a
  notice. The framing, parameter sets, fit and clock are unit-tested (`PcmVideoWireTest`).
- **Checked** (2026-11-21): the encoder's output decoded back at its size (`h264` tests); the real
  sidecar against a stand-in engine echoing its pictures as the peer's (`~/.cache/rvtest/pcm-harness.py`,
  outside the repo): about 15 pictures a second out, sending on then off, the echo decoded, turned and
  shown under the peer's id. **Not run with a phone**: the orientation's direction, and what a phone
  makes of the stream, are unverified. Android: checked by compiling (Kotlin, an x86_64 debug build) and
  the framing's unit tests; not run on a device, against an engine or with a phone.

### Teams call video (2026-11-23)

- **What Teams does** (the 2026-11-02 HARs, and Teams' web calling bundle `calling-pluginless-*.js` the
  main HAR holds): a call's offer has `main-audio`, `main-video` (the cameras), `applicationsharing-video`
  (a shared screen) and the `data` (`m=x-data`, SCTP) sections, named by `a=label`. Teams' web client
  rebuilds its browser's SDP by label and renumbers the `a=mid`s between offers (its share went from mid 2
  to 4, the other side's to 5). In a 1:1 call (not `multiParty`), a camera or a screen starting is a
  renegotiation: the side starting it posts `renegotiate {mediaNegotiation {callModalities, sender, links
  {mediaAnswer, rejection}, mediaContent {blob, mediaLegId, negotiationTag}}}` (the tag is
  `<participantId>;v_1` for a camera, `;ss_1` for a screen), Teams answers on the `mediaAnswer` callback,
  and the answer is acknowledged by a POST on its `links.mediaAcknowledgement` (the web client's is empty, this client sends `{}`) (a `callAcceptance`'s
  is `links.acknowledgement`); the other side's renegotiation comes as `mediaNegotiation` (the hold path
  above), answered on its `links.mediaAnswer`, and Teams then pushes `mediaAcknowledgement`. The `renegotiate` link is `links.mediaRenegotiation` of a
  pushed `callAcceptance` on a placed call, and `callAcceptanceAcknowledgement.links.mediaRenegotiation`
  of the acceptance's own answer on a call answered here (`call_in` HAR). A call through Teams' media
  server (`multiParty`: group calls, meetings) sends no one's video until the client asks for a source
  (`controlVideoStreaming {controlInfo {sourceId, streamMsid, fmtParams}}`, over the data channel or the
  signalling), and Microslop's RTCP video source request (`PSFB` `AFB` type 1) is the native clients' form
  of it: the data channel's form is built (below), the RTCP one is not.
- **What a 1:1 call between two web clients showed** (the 2026-11-23 `video1` HAR): Teams never reuses a
  mid. Its first offer lists `applicationsharing-video` open under mid 2 (`inactive`); the web client
  answers it with port 0 and no mid, and its shares later took mids 6 and 5 (data being 3). A stopped share
  goes back to the placeholder `m=video 0 RTP/SAVP 34` with only its label, no mid; a camera turned off
  keeps `main-video` under its mid, `inactive`, its msid and sources kept. Video is H.264 (several
  profiles) and AV1 only, no VP8 or VP9. `callModalities` say `Audio` plus `Video` while the camera is on,
  `ScreenSharer` while sharing; the answers say `audio`, `screenViewer`.
- **What a group call showed** (the `video2` HAR, no websocket frames; the `video3` meeting the same, with
  its Trouter frames): the client's own offer lists ten `main-video` sections (mid 1 its camera with a range
  of 100 sources, 2 to 6 `sendrecv`, 7 to 10 `recvonly`), `applicationsharing-video` mid 11 and `data` mid
  12. Before any camera is on, mid 1 and 11 are already `sendrecv` transceivers with no track (`a=msid:-
  <track>`, sources and `FID` groups listed; mid 1's source line is Teams' `fake_attribute`), and the
  invitation's `mediaContent` carries `mediaDescriptions {descriptions: [mids 1 to 6 and 11, each
  recvonly], requestId: 1}` (the `recvonly` sections 7 to 10, audio and data are never listed) and
  `applyChannelParameters {multiChannelParameter {mids: ["*"], mediaParameter: "{sendSideBWSeed}"}}`. The
  media server answers every one of them `sendrecv` (no direction line), with its own range and
  `x-source-streamid` (mid 1 is 202, mid 11 is 212). The pushed `callAcceptance` (gzip, `call/acceptance/`)
  carries the links: `updateMediaDescriptions` (`{cc}/cc/v1/active/<call>/.../updateMediaDescriptions`,
  through the flight proxy), `applyChannelParameters` and `controlVideoStreaming` (`{cc}/cc/v1/mcProxy/...`).
  Turning the camera or a share on or off is no renegotiation: the client posts `updateMediaDescriptions
  {UpdateMediaDescriptions {mediaDescriptions {descriptions [{mid, direction, label?}], negotiationTag,
  requestId}}}` with the same seven mids, `sendrecv` and `label: main-video` on mid 1 while the camera is
  on, `sendonly` and `label: applicationsharing-video` on mid 11 while sharing, `recvonly` and no label
  otherwise; the tag is `<participantId>;v_1` for a camera change, `;ss_1` for a share's, and `requestId`
  counts on from the invitation's 1. Teams answers 200 `{code: 0, phrase: "Success."}` and pushes nothing
  for it but the next `rosterUpdate`, where this side's own endpoint shows `main-video` 202 or
  `applicationsharing-video` 212 `sendrecv` / `sendonly`, then `recvonly` again. Just before its camera
  first goes out (once a call) the client posts `applyChannelParameters {multiChannelParameter {mids:
  ["1"], mediaParameter: "{maxVideoSendCapabilities {caps {max-width 1280, max-height 1280, max-fps 30,
  max-streams 3, max-layers 3, sequence-number}}}"}}` (202, empty), and before a share starts
  `conv/<id>/updateParticipantProperties` with `screenSharerAttributes {sequenceNumber, value {source:
  1}}` on its own account (202). On the data channel, once this side's camera or share goes out, the
  server sends `vdclc {sourceId: <its section's stream id>, fmtParamsList: ["KeyFrame=1;max-br=..;
  max-fps=..;max-fs=..;rid=..;ssrc=.."]}` (what it wants of that stream, the first with a keyframe, the
  camera's at 320x180 for a small tile), again as that changes, and the client sends `ssbwe {BwMessage
  [{streamMsid, bw}]}`.
- **What a meeting's data channel showed** (the 2026-11-24 `video3` HAR with its socket frames, and
  `teams-datachannel.json` from a script wrapping `RTCPeerConnection.createDataChannel`, two accounts):
  the browser opens one in-band channel `main-channel` (id 0, no protocol) for the `x-data` section, which
  is a plain SCTP channel (`a=x-data-protocol:sctp`, no `sctp-port`). The media server's answer names every
  section by `a=x-source-streamid` (201 for mid 0 to 213 for the data, in m-line order), and each
  `rosterUpdate` push lists an endpoint's `call.mediaStreams` with its own ids the same way (`main-audio`
  414, `main-video` 415, `applicationsharing-video` 425, `data` 426) and `direction` `sendrecv` while that
  video is on, `recvonly` while off. Every message is a frame: `0x10` (its low 4 bits the high ones of the
  length that follows), the header's remaining length (`0x0f`, `0x13` for two receivers), the kind (`0x92`
  JSON, its `0x80` set on a message's first frame only; `0x80`, `0x81` carry the client's own events and a
  handshake with the other endpoint, not needed), the frame's number on two bytes, how many more frames the
  message takes, the sender's stream id, the receivers' count and ids (all big-endian; the server is
  `0xfffffffc`), `0x01`, then a JSON array. The number was first read as little-endian one byte later, the
  same bytes up to 256: from its 257th frame, some 4 minutes into a call, this side claimed that another
  followed. Corrected on 2027-01-01 from captures other projects describe. The client sends `syn {client_capabilities}` (answered `ack`), a `heartbeat {state: 0}`
  every second as the server does, and, a second after a remote video turns `sendrecv`, `sr
  {controlVideoStreaming {sequenceNumber, controlInfo {sourceId: 415, streamMsid: 202, fmtParams
  [{max-fs, max-mbps, max-fps, profile-level-id: 64001f}]}}}` putting that camera on its mid 1; a share
  went on its `applicationsharing-video` section (212), and `sourceId: -1` when the video stopped. The
  server answers `sr_res {result: ok, sequenceNumber}`, and sends `bwe`, `dsh` (dominant speakers' audio
  ids) and `vdclc` (what it wants of this side's own sending, a keyframe flag included).
- **The translation** (rv-teams `sdp.rs`): a `Layout` per call holds the plain sections libwebrtc
  negotiated, in their order. The audio keeps its section whatever mid Teams gives it (as before); a video
  section keeps its plain mid equal to Teams' own, since the other side's packets carry it (`sdes:mid`), so a
  video section under a mid the call has not seen becomes a new plain section after the others and the
  section Teams stopped listing is refused (port 0); `m=x-data` is refused, as Microslop does. Every
  section of Teams' libwebrtc takes no media on (the data section, a refused one) stays in the plain offer
  refused under its mid (`m=application 0` for the data), so libwebrtc never gives this side's new screen
  section a mid Teams already uses: before, the share took mid 3, Teams' data section. Each video
  section the other side sends gets `a=msid:teams-<mid>` (its own msid and `a=ssrc` msids dropped) and is
  named camera or screen by its label. This side's offer is labelled by the stream ids the sidecar gives
  its tracks (`<endpoint>-camera`, `<endpoint>-screen`); a section of its own takes the label over from one
  that only received, and a capture stopped is told as `recvonly` or `inactive`, its track gone.
  `modalities` fills `callModalities` (`Video`, `ScreenSharer`, `ScreenViewer`) in the accept, the answers
  and `renegotiate`. libwebrtc's `m=application` data section goes out as `m=x-data ... 127` with
  `x-data-protocol:sctp` and a made-up source range, and Teams' comes back as `UDP/DTLS/SCTP
  webrtc-datachannel` on port 5000; the stream id of each section is kept (`video_slots`, `data_stream`). A
  group call's `Layout::group` offers every receiving video section rather than one per label, the last one
  not labelled yet as the shared screen's; a receive-only section names the range `1-1`, as the web
  client's do.
- **Sharing again after the other person** (2026-12-29). In a 1:1 call the other person's share
  takes a new section. WebRTC can close the first share's section, so its retained sender refuses
  a new track. No offer followed and the share never reached the other person. Desktop and Android
  try the existing sender first. In a call that renegotiates video they replace it on refusal and
  offer the new section. A call with sections negotiated up front keeps those sections. The Linux
  media test requires moving frames after the handoff in both directions. See DEC-20261229-977a77.
- **The sidecar** (`call.rs` `External`, `ConnectExternal {video}`): it takes the camera and the screen;
  the camera goes on the first unused video section (the one receiving the other side's camera,
  `reuses_section`), the screen on a new send-only section, as the web client's share does. Each start or stop
  is offered anew (`set_video` asks for `OfferWanted`), and an offer waits for the last one's answer
  (`offers_in_turn`, `Call::deferred`). Its offers receive video (`offers_to_receive_video`): LiveKit's
  binding passes libwebrtc's legacy `offer_to_receive_video` as 0 unless told, which takes receiving out
  of every video section offered (the camera's section went send-only and the other side's camera
  stopped); with it, a placed call's first offer also carries a receive-only camera section, as the web
  client's does. An offer of Teams' crossing this side's rolls it back, answers, then
  offers again; a late answer to a new offer no longer ends a running call. `Command::RemoteVideos` names the
  other side's videos by stream, whose ([`other_side`](../decisions/DEC-20261231-d2b2e1-teams-shares-wait-and-show.md): the one
  person listed, bots aside, else the one the call is with) and which kind.
  `ConnectExternal {data_channel, receive_videos}` opens a data channel by its label and adds that many
  receive-only video sections (then the first of them is the camera's); `SendData` sends a binary message
  on it once open, and what arrives comes back as `Event::Data`. `ConnectExternal {video_up_front}`
  (`CallSignaling::video_up_front`) puts a camera and a screen section, both `sendrecv` with no track
  (`Videos::prepare`), in the first offer, before the receivers: a capture starting swaps its track in
  (`set_track`), a stop swaps in the track that sends nothing, and neither asks for an offer.
- **rv-core** (`teams_call.rs` `drive`): each new local offer (`VoiceController::local_offers`) goes through
  `renegotiate` once the call is answered; a `mediaAnswer` push answers it while it waits
  (`Layout::offering`), and an offer of Teams' meanwhile withdraws it. GTK and SwiftUI need no change: the
  window shows the camera and screen buttons from `CallVideo`, as for Jitsi. A channel or meeting call
  (`join_thread_call`) opens `main-channel` with five receiving sections (four cameras, one screen: this
  side's own camera and screen sections, offered up front, and three receive-only ones); once answered it
  sends `syn`, a heartbeat every second, and (rv-teams `datachannel.rs` `Routing`) asks for each roster
  source turning live on a free section of its kind and for nothing there when it stops, the videos then
  named after whose source each section carries. A fifth camera is not shown. This side's own camera and
  share there go as the web client's do: the group `Layout` keeps the own sections' directions as
  libwebrtc offers them and records the sections that may send; the invitation carries their
  `mediaDescriptions`, all `recvonly` (`calling::describe_media`); and once accepted, each change of what
  the sidecar sends (its own participant's `camera` / `screen`) is posted one at a time to the
  acceptance's `updateMediaDescriptions` link (`sdp::media_descriptions`, `sending_steps`), after
  `applyChannelParameters` before the camera first goes out (one stream, one layer, 1280x1280 at 30) and
  `updateParticipantProperties` before each share. A 1:1 call keeps `renegotiate`.
- **Checked** (2026-11-23): the translation against SDP shaped like the HARs' (camera and screen received,
  a renumbered screen section, this side's share taking the label over, a stopped camera), the external
  signalling's offers, and the controller's new offers and `RemoteVideos` against the fake sidecar. The real
  sidecar (`RV_VOICE_FAKE_VIDEO=pattern`) driven with Teams' web offer from `_call_out` made plain, the other
  side's camera turned on, through a script outside the repo: libwebrtc took every translated offer and
  answer, the other side's camera track came up under its stream and was shown on its member, the camera
  went out `sendrecv` on `main-video`, the screen on a new `applicationsharing-video` section, and each
  stop was offered anew as `inactive` (run again after the reserved mids on 2026-11-24: the share took mid 4
  and offered H.264 and AV1). That run also found that taking a stopped capture off its sender
  crashed the sidecar in every native call (webrtc-sys dereferences the track it is given): the sender now
  gets a track that sends nothing. **Not run
  against Teams**: a group call's channel and requests (the real sidecar's offer went through the
  translation and a Teams-shaped answer outside the repo: the data channel and five slots, stream ids
  202 to 207); this side's own camera or share in a group call (the up-front sections were checked on
  the real libwebrtc offer in the sidecar's tests, `sendrecv` with `msid`, sources and `FID` like the web
  client's, and the requests against the capture's shapes): whether the media server forwards this
  side's video without an `ssbwe` of its own (`vdclc` is honoured for the share since 2027-01-01, not for
  the camera), whether `applyChannelParameters` matters to it, whether it takes a one-source range
  where the web client reserves 100, and the made-up `sequence-number` 1 of the camera's capabilities; a
  group chat's call went the 1:1 way, no data channel, until 2026-12-19 (below); whether Teams takes `renegotiate` from this client, whether it minds a stopped share
  told as `inactive` on its mid where its web client goes back to the placeholder, whether Teams' native
  clients renegotiate as its web client does, and the codec the two sides settle on. Answered at an office
  on 2026-12-09 (log and HARs): Teams takes `renegotiate`, but only when every offer keeps the call's slots,
  in its order: audio, `main-video`, `applicationsharing-video`, `data`. An offer that dropped the refused
  `x-data` section was refused (`mediaNegotiationFailure`), so neither camera nor share reached the other
  side. `teams_offer` (and `teamsOffer`) now sorts a 1:1 offer's sections by slot and puts back each closed
  slot with no open section as Teams' placeholder (`m=video 0 RTP/SAVP 34` + its label, `m=x-data 0 RTP/SAVP
  127` + `a=label:data`), outside the BUNDLE.
- **Android** (2026-11-23): `packages/provider-teams/src/calling.ts` ports `sdp.rs` (`Layout`, `teamsOffer`,
  `plainAnswer`, `plainOffer`, `teamsAnswer`, `remoteVideos`, `modalities`, with its unit tests in
  `calling.test.ts`) and `drive` (`RunningCall` in `running.ts`: one push or offer at a time, an offer made before Teams took a
  placed call waiting for its acceptance); `ExternalCallEngine` (`packages/provider-api/src/calls.ts`) gains
  `offers`, `sending` and `videos`. The Kotlin call (`JitsiCall.kt` `startExternal(identity, answering, video)`)
  is the sidecar's `External`: camera on the first unused video section (`reused`), screen on a send-only
  transceiver of its own, streams `<identity>-camera` / `<identity>-screen`, a new offer per start or stop
  only from a stable connection (`offerInTurn`, `deferred`), Teams' offer crossing this side's rolling it back
  (`remoteOffer`), a refused first answer ending the call and a late one ignored (`remoteAnswer`), and
  `remoteVideos` feeding the naming the Jitsi path uses (`shown`). Its offers carry `OfferToReceiveVideo`
  (org.webrtc leaves video sections alone without it, where LiveKit's Rust binding defaulted to stripping
  their receiving), so a placed call offers a camera section from the start. The call screen
  (`app/call/[callId].tsx` `externalVideo`) opens the call with video and so shows the camera and screen
  buttons. The fixes the 2026-11-23 capture led to (the answer acknowledged on `mediaAcknowledgement`,
  `negotiationTag`, Teams' other mids reserved) are ported. Group calls (2026-11-24): `calling.ts` takes
  `Layout.group`, the x-data translation (`teamsData` / `plainData`), `streams`, `videoSlots` and
  `dataStream`, and `packages/provider-teams/src/datachannel.ts` ports `datachannel.rs` byte for byte (JSON
  keys in serde_json's sorted order); `joinThreadCall` starts the engine with `{dataChannel: 'main-channel',
  receiveVideos: 5}` and `RunningCall` greets, beats every second (cleared when the call ends) and routes as
  `drive` does. The Kotlin call adds the receive-only transceivers before its first offer (the camera's
  `addTrack` then reuses the first) and opens the channel ordered and in-band; `sendData` queues until it is
  open and what arrives reaches JS as the `data` event (bytes as a number array). **Checked**: compiled and
  unit-tested only, not run on a device nor against Teams. This side's camera and share in a group call
  (2026-11-26) go as on the desktop: `joinThreadCall` starts the engine with `videoUpFront` and three
  receivers, the Kotlin call adding a camera and a screen transceiver, `sendrecv` with no track, before
  them (`prepareVideo`) and swapping their tracks with no new offer; the invitation carries
  `mediaDescriptions` (`describeMedia`, all `recvonly`); `RunningCall`, once accepted with the
  `updateMediaDescriptions` link, posts each change the engine reports (`ExternalCallEngine.sent`, the call
  screen reading the local member's camera and screen) one at a time (`sendingSteps`,
  `updateMediaDescriptionsBody`), after `applyChannelParameters` (`cameraCapabilitiesBody`, its parameter
  in serde_json's sorted keys) before the camera first goes out and `updateParticipantProperties`
  (`screenSharerBody`) before each share. 1:1 calls keep `renegotiate`. Compiled and unit-tested only
  (rv-teams' tests ported, and the run against a fake engine).

### Teams group chat calls, shared screens and upkeep (2026-12-19)

- **What was wrong**: a group chat's call card Join (and any Join outside a channel or a meeting chat)
  opened Teams' page in an app window that the app cannot sign in, so it showed Teams' logo; a group
  chat's call placed here went the 1:1 way, so Teams' media server, which sends no video until asked,
  never sent its shared screens; and since 2026-12-15 a 1:1 call hid the other side's share whenever
  the roster listed its screen stream without saying it was live, which a roster that does not follow
  1:1 renegotiations (or lags them) does.
- **Now** (rv-core `teams_call.rs` `place_teams_call`, Android `calls.ts` `placeExternal`): a group chat's
  `Target::Join` (a call card's Join), `Target::Room` (the call button) and `Target::Incoming` (its ring,
  even one carrying an offer) read the thread's document and join the call running there
  (`calling::running_call`: `awareness_conversationLiveState` `Active`, `groupCallInitiator` as organizer,
  message `0`) the way a channel's running call is joined; the call button with none running places one
  ringing the chat's people with the group layout (data channel, five sections, media descriptions); a
  Join with none running fails and is told. Teams' web calling bundle joins a thread's active call from
  the same live state (`groupCallInitiator`, `conversationUrl`); whether its conversation service takes
  the initiator as organizer is **not yet run against Teams**.
- **Video requests** (`route`): each `controlVideoStreaming` request goes on the data channel as before
  and, when the acceptance names one, to the call leg's `links.controlVideoStreaming` as
  `{controlVideoStreaming: {sequenceNumber, controlInfo}}` (`calling::control_video`), from a clean-room
  review of other clients relayed on 2026-12-19; a late acceptance's link replaces it. Not yet run.
- **Upkeep** (DEC-20270101-5df04e). The broker poll retries for the life of the conversation,
  after 1, 2, 4 and then 5 seconds between failures. A success resets the delay. A 404 or 410
  on a continuation returns to the original subscription address. That fallback is a client
  assumption, still to check against Teams.
  The call leg gets a keep-alive at 90% of `callKeepAliveInterval`, bounded to 5 to 60 seconds.
  Transient failures retry after 2, 5, 15 and 30 seconds, each capped at the usual interval.
  When the socket reconnects, a new callback address is registered immediately or, at the same
  address, a keep-alive goes out immediately. A 404 or 410 for the current leg ends the call as
  `remote_ended` even if the end push was lost. Late replies for a replaced leg are ignored.
  Failure of the conversation's notification address alone cannot end the call.
- **1:1 shares** (`Retired`, Android `RetiredScreens`): the other side's screen section is hidden only
  once the roster told its screen live and then not live (a share stopped without a new offer); a new
  share takes a new mid (Teams never reuses one), so it shows at once.
- **A video section on a taken mid** (2026-12-31, `video_place` / `videoPlace`): Teams may give a video
  section the mid the call's data or audio section holds here, so it goes to libwebrtc under that mid and a
  `v`. Later offers find it again under that name. Before, each added another: from the second on libwebrtc
  refused the offer for its duplicate mid, and the refused layout was kept, so every later offer failed too. An offer the engine refuses now leaves the layout alone. Such a
  section leaves out the `sdes:mid` extension: its packets would name a mid libwebrtc does not know, and it
  drops them without an error. Checked between two sidecars, not with Teams. See DEC-20261231-e49553.
- **Their share, until it plays** (DEC-20270101-aa355f): the data channel and the link carry each request
  without waiting for each other. `Watch` asks again after 2, 4, 8, then every 15 s until the engine tells a
  picture of it (`SharedScreen {pictures, packets}`, once a second), and when packets bring no picture for 5 s.
  A still screen is no freeze. `Routing` puts the newest sharer on the one section for a screen.
- **The server's wish for this side's share**: pushed to the `controlVideoStreaming` callback (`controlInfo`,
  a list or one entry, `fmtParams` a string) or on the data channel as `vdclc`, its `sourceId` the stream id
  the server gave our section, in its SDP or in the roster. `max-fs` is squares of 16 pixels a side, `max-fps`
  hundredths of a picture a second, `max-mbps` squares a second, `max-br` read as kbit/s (its unit is
  disputed, this is the lower reading), `KeyFrame=1` a complete picture. A zero is taken as a pause, which
  nobody has seen live. `Wish` reads it, `Wished` tells the engine each once and keeps complete pictures 0.5 s
  apart, and `ScreenWanted` (`screenWanted` on mobile) has the sender scale, slow or pause the screen. Turning
  the encoding off and on is what makes the next picture complete.
- **Live test owed**: a group chat call started from Teams with a colleague sharing a screen, joined from
  its card (`RV_CALL_DEBUG=1` shows `joined the call of`, `asking for` and `video request`); the same
  started here from the call button; a 1:1 call where the other side shares, stops and shares again;
  a call past 45 minutes.

### Teams calls staying up (2026-12-19)

Android and the desktop core wait up to 20 seconds for the Trouter route before placing or answering a call.
They keep the endpoint ID across reconnects and register callback URLs again when the route changes: the
call leg and the conversation are each told until they take the new one (DEC-20270101-c13f6a).
A channel joins the live message ID. A meeting can admit someone after an initial lobby response.
The roster drops stale changes and excludes inactive and waiting endpoints.

Direct calls restart ICE on the existing connection after a five-second interruption. A media server call
waits ten seconds and negotiates a replacement connection while the previous one can still carry audio.
A failed connection can restart immediately. A restart has 20 seconds to connect before the next one, and none
is made while the chat socket is down, as its answer comes through it: the app tells the engine with
`Signalling {up}` (`signalling` on Android). The call says "Reconnecting" and is given up 70 s after the cut,
no earlier than 30 s after the socket is back, and after 120 s at the latest (`voice/src/recovery.rs`,
`Recovery.kt`, DEC-20270101-1ee240). On iPhone nothing is restarted. A direct call that becomes a group call answers the fresh offer on a new connection.
The SDP translator preserves extension lines and expands folded video sections before negotiation.

Live checks still needed on each client include admission from a lobby, a channel with a running call,
a switch from direct to group while sharing, and a network change during a share. Verify that audio and
video return, the roster stays current, and no browser opens without a click. See DEC-20261219-de9d9a.

### Teams calls that move (2026-12-23)

One voice session carries the call through these, on the desktop (`teams_call/running.rs`: `carry` runs each
call in turn, `drive` one of them) and on mobile (`packages/provider-teams/src/running.ts`, `RunningCall`):

- **Merge**: someone else merging calls pushes `call/replacement/` on the running call, its body an invitation
  like a ring's `gp`. It is attached to and answered on a new peer connection, then the old call is left. The
  old one keeps running when the merge is refused.
- **Another device takes the call**: `callEnd`, or a conversation end under any name, with subcode 5027. The
  call ends here with `duplicate_identity` and no `leave`.
- **Transfer**: `callTransfer` names a target and two links. `transferAcceptance` is posted, the target is
  called with `transferor` and `clientTransferContext`, then `transferCompletion {code}` tells how it went
  (0 taken, 480 unanswered, 500 not placed). The old call stays up while the target rings.
- **An early `mediaAnswer`** on a direct call is what a ringing client prepared. It is applied once
  `callAcceptance` comes. The media server's answer is taken at once.
- **Microphone**: `updateEndpointState` takes a sequence and the state, sent again twice because Teams drops
  the first after a join. Group calls name `endpointProperties {preheatProperties: 0}`, direct ones
  `FullInformation`. `serverMuted` on this endpoint's audio streams is an organizer's mute, lifted by a POST
  on the conversation's `unmute` link.
- **Offers**: this side's are given 35 s. An offer refused because another negotiation runs (491) goes out
  again after 0.2 to 1.5 s, then 2, 4, 8 s, then every 10 s, for 90 s; answering Teams' own offer sends it at
  once and starts the waits over, and a change taken back meanwhile sends nothing (DEC-20261231-d2b2e1).
  One that cannot be answered gets `mediaNegotiationFailure` 488 on its
  `rejection` link. Each outgoing offer uses a fresh callback ID for its
  answer and rejection. A new offer from Teams retires both callbacks.
  The leg's general callback can also carry a reply while an offer is pending.
  The initial answer can still arrive before pickup (DEC-20270102-4e4b1d).
- **Media descriptions during a move** (DEC-20270102-4e4b1d). After HTTP 406
  the controllers retry on the current description link at two-second intervals
  for up to 30 seconds from the first refused request. A fifth 491 or a
  permanent refusal stops retries. If the screen has yet to be announced,
  the share ends and the presenter sees the refusal. Success, a new connection
  or a change to what is being sent clears the retry state.
- **Rosters** may hold only what changed: this endpoint missing from one is checked with a keep-alive on the
  call leg, and 404, 406 or 410 there ends the call.

Checked by tests against a fake calling service only. Live checks owed: a merge started by someone else, a
transfer to another person, a move to a phone, an organizer's mute, and a muted microphone as others see it.
iOS and SwiftUI are compiled in CI only. See DEC-20261223-c1fbeb.

## Order

Jitsi first (open protocol, a Rust reference, the server offers, two providers at once;
chat.barrut.me's own Jitsi has no token and no TURN to fight), then Chime for Slack
(official open signalling, credentials already reach the client), then Teams 1:1 audio,
Teams meetings and video last.

## Captures still owed

- **kMeet**: one live call in `#testtest` from the kChat app itself (the `/conferences`
  answer's `url` shape, the XMPP `session-initiate`, the TURN servers from XEP-0215).
- **Slack**: nothing blocking (the second capture has credentials, signalling, TURN and SDP, the
  third cameras and screen shares). Useful later: the main socket's `LEAVE`. A huddle opens in its own
  window: Chrome's DevTools setting "Auto-open DevTools for popups" catches it from the start.
- **Teams**: whether the call leg takes the keep-alive as sent (2026-12-19, below); the
  `mediaAnswer` push answering this side's `renegotiate`; the pushes of a meeting join (the HARs of
  2026-11-18 hold its requests, not the socket). The outgoing call's answer was read live
  (2026-11-06), the auth audience, its creating request and screen sharing captured (2026-11-02),
  a meeting join and a channel call (2026-11-18), a meeting's data channel and roster sources
  (2026-11-24).

## Sources

- [`apps/desktop/voice/Cargo.toml`](../../apps/desktop/voice/Cargo.toml), apps/desktop/voice/src/audio.rs
- [`apps/mobile/modules/voice`](../../apps/mobile/modules/voice), crates/rv-voice-mobile
- crates/rv-voice-protocol
- [`docs/MATTERMOST.md`](../../docs/MATTERMOST.md) (kMeet conferences)
- [`apps/desktop/voice/src/call.rs`](../../apps/desktop/voice/src/call.rs), apps/desktop/voice/src/video.rs, crates/rv-call/src/jitsi/sdp.rs,
  apps/desktop/crates/rv-gtk/src/native_call.rs, apps/desktop/crates/rv-gtk/src/call_chat.rs,
  apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift
- [`apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/NativeVideo.kt`](../../apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/NativeVideo.kt),
  apps/mobile/app/call/[callId].tsx, crates/rv-voice-mobile/src/call.rs
- [`apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/PcmVideo.kt`](../../apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/PcmVideo.kt),
  apps/mobile/modules/voice/android/src/test/java/com/rocketvibe/voice/PcmVideoWireTest.kt,
  crates/rv-whatsapp/engine/src/call_video.rs
- [`crates/rv-whatsapp/engine/src/calls.rs`](../../crates/rv-whatsapp/engine/src/calls.rs), crates/rv-whatsapp/src/voip/audio.rs,
  crates/rv-whatsapp/src/voip_control/wacore_backend.rs, crates/rv-whatsapp/wacore/src/voip/engine.rs
  (`on_audio_rtp`, `switch_audio_codec`, `on_mic`), apps/mobile/modules/whatsapp/build-android.mjs
- [`crates/rv-call/src/mattermost`](../../crates/rv-call/src/mattermost), apps/desktop/crates/rv-core/src/mattermost/calls.rs,
  apps/mobile/providers/mattermost/pluginCalls.ts
- The Calls plugin 1.12.3 (`mattermost-plugin-calls-v1.12.3-linux-amd64.tar.gz`, its webapp
  bundle) and https://github.com/mattermost/rtcd (`service/rtc/sfu.go`, `session.go`, `dc.go`)
- [`brain/features/calls.md`](../features/calls.md), brain/architecture/teams.md, brain/architecture/slack-session.md
- [`crates/rv-teams/examples/teams-ic3.rs`](../../crates/rv-teams/examples/teams-ic3.rs) (ic3 token probe), crates/rv-teams/examples/teams-foci.rs
- [`crates/rv-teams/src/sdp.rs`](../../crates/rv-teams/src/sdp.rs), crates/rv-teams/src/calling.rs, apps/desktop/crates/rv-core/src/teams_call.rs
  (Teams' video), Teams' web calling bundle `calling-pluginless-*.js` in `teams.cloud.microsoft.har`,
  `teams.cloud.microsoft_screenshare.har`, Microslop's `crates/ost-microsoft/src/calling/rtcp.rs`
- [`packages/provider-teams/src/calling.ts`](../../packages/provider-teams/src/calling.ts), packages/provider-teams/src/calling.test.ts,
  packages/provider-teams/src/datachannel.ts, packages/provider-teams/src/datachannel.test.ts,
  packages/provider-api/src/calls.ts, apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/JitsiCall.kt
  (Teams' video on Android)
- [`crates/rv-teams/src/datachannel.rs`](../../crates/rv-teams/src/datachannel.rs), crates/rv-call/src/lib.rs (`video_up_front`), captures 2026-11-23/24
  `teams.cloud.microsoft_video2.har`, `teams.cloud.microsoft_video3.har`, `teams-datachannel.json`
  (a group call's and a meeting's own camera and share)
- https://github.com/aws/amazon-chime-sdk-js/blob/main/protocol/SignalingProtocol.proto
- https://github.com/aws/amazon-chime-sdk-js/blob/main/src/signalingclient/DefaultSignalingClient.ts
- https://github.com/aws/amazon-chime-sdk-js/blob/main/src/sdp/ZLIBTextCompressor.ts
- Captures 2026-11-02: chat.barrut.me `#test` call, meet.barrut.me/config.js,
  kmeet.infomaniak.com/config.js, `app.slack.com_huddle.har`, `WebRTC Internals.html`,
  `teams.cloud.microsoft*.har` (incl. `_call_out`, `_call_in`, `_group_call`, `_group_call2`)
- https://github.com/jbg/gst-meet, https://docs.rs/crate/lib-gst-meet/latest
- https://github.com/aws/amazon-chime-sdk-cpp, https://github.com/aws/amazon-chime-sdk-js
- [`crates/rv-call/src/chime/video.rs`](../../crates/rv-call/src/chime/video.rs), crates/rv-call/src/chime/client.rs, crates/rv-call/src/chime/mod.rs,
  crates/rv-call/src/lib.rs, apps/desktop/voice/src/call.rs (huddle video and screen share); capture 2026-11-23 `app.slack.com_huddle2.har` (both Chime sockets, camera and share)
- https://github.com/brandonp2412/microslop
