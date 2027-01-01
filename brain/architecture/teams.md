# Teams provider

Microsoft Teams is an experimental server kind behind the nine-activation login unlock
on Android, GTK and SwiftUI, beside Slack: a saved account signed in with a Microsoft
device code, its chats and channels in the local store, history, live updates over
Trouter, and text, edit, delete, react and mark read written back. It replaced the
transient browser-import read preview, gone from every app with its developer helper.
The protocol and its probes are in [MICROSOFT_TEAMS.md](../../docs/protocol/MICROSOFT_TEAMS.md).

## Sign-in

Device code against `login.microsoftonline.com/organizations/oauth2/v2.0`, with the
public client id of Microsoft's own Teams desktop and mobile apps (`1fec8e78-…`, probed
live; the web client `5e3ce6c0-…` is refused as confidential, AADSTS7000218). The app
asks `/devicecode`, shows the user code and Microsoft's page, then polls `/token` at the
interval Microsoft gives until approval, refusal (`declined`), expiry (`expired`) or
Cancel. The person signs in on Microsoft's page, MFA and conditional access included;
the app never sees a password. Only work or school accounts (`organizations`).

The account keeps the tenant id and the refresh token, nothing else: Android in the
session's SecureStore record (`teamsTenantId`, `teamsRefresh`), the desktop in its
account vault (`TeamsAccount`, `from_secret` / `write_secret`). Microsoft rotates the
refresh token on each use (about ninety days, sliding); each app writes the new one back
through a credential sink (`setTeamsCredentialSink`, `set_credential_sink`) the moment it
arrives, so a restart never reuses a spent token. Access tokens live in memory only,
one per audience: the aggregator, Spaces, and the chat service's Skype token from
`authsvc/v1.0/authz`. Authz also hands out the routes (chat service, aggregator,
Trouter, registrar, AMS, middle tier), each checked against Microsoft host suffixes
before use.

**What ends a session** (DEC-20261223-3719c1). Every bearer is held by audience and renewed
once when its service answers 401. Only the sign-in itself refused ends the account: the
refresh token refused for the Spaces audience, or `authz` answering 401 to a bearer just
renewed (one `authz` request at a time). Graph, Substrate or presence refused by a tenant's
policy fails that call alone. A `GET`, `PUT` or `DELETE` answered 429 (or 503 with
`Retry-After`) waits, three tries of at most five seconds; a `POST` is left to the outbox.
Polling for the device code outlives a network loss, a 429 and a 5xx. National clouds
(GCC High, DoD, 21Vianet) are not supported, nor is the claims challenge of continuous
access evaluation. Sign-out is local: the refresh token is dropped, no revocation is called.

## Rooms, history, reads

The aggregator's `api/v2/teams/users/me` lists every team with its channels and chats
(one-to-one, group, meeting) in one call: names, members, last message and my read
state. It leaves many chats out (seen on a live tenant: one group chat listed where
Teams showed dozens of one-to-one and meeting chats), so the chat service's own
`users/ME/conversations?view=...&pageSize=100&startTime=1` is also read, walked back
through `_metadata.backwardLink` on the chat host (at most 10 pages), and every chat it
lists that the snapshot lacks joins the list in the aggregator's shape (`listed_chat` /
`listedChat`: topic, kind, last message, `properties.consumptionhorizon`'s first field
as the horizon, and a one-to-one chat's two members read from its
`19:<a>_<b>@unq.gbl.spaces` id); channels (`@thread.tacv2`, `space`/`topic` threads),
`48:` system conversations and ordinary chats with no message are skipped, except my chat
with myself: `48:notes`, a `streamofnotes` thread (`productThreadType` `StreamOfNotes`, its
`originalThreadId` a `19:teamsstream_notes_…@thread.v2`), listed by the chat service past its
first page (probed read-only 2026-12-19). It shows under my name, as Teams' "(You)" chat, and a
live event naming its `19:teamsstream_notes_…` id is filed under `48:notes` (`SELF_CHAT`,
`conversation_of` / `conversationOf`). Mobile and desktop keep empty meeting chats. Pasting a full Teams `/l/meetup-join/` URL in
New conversation looks up the meeting thread. Opening it makes a local room that
survives refresh until Teams lists it. A validated invitation with `Oid` and `Tid`
also supplies the native join parameters when a pre-join roster returns 403 or
404 or does not yet identify the organizer. Meeting policy still controls access
to chat. Short `/meet/` URLs and scheduling a meeting are outside this path.

The unknown members
of every chat, the snapshot's included (a chat only I wrote in names nobody else from
its last message), are named from their short profiles (`listing` in `teams/sync.rs`,
`entries` in `packages/provider-teams/src/sync.ts`). That route's list shape was read only for ids
(the shapes probe); the other fields are the chat service's message and property names,
not yet seen in that list. Only `8:orgid:` people go to that route, one by
one when it refuses the list; the others, of other organisations, go to `fetchFederated`. A listing cut short (a page refused, or the ten-page limit) removes no
room. A chat Teams marks `hidden`, or whose history was hidden, is listed again once its last
message is one the list previews and is newer than the latest of `hiddenTime`,
`unpinnedTime` and `historyHiddenTime` (names and meaning read from other clients; on the one
account dumped, 2026-12-24, `hidden` was true on 54 chats of 86, some written that day, and none had
any of these times). `markedUnread` makes a chat unread, and a read is then sent even when my
horizon already covers it. A `ConversationUpdate` updates the chat it names; a
`ThreadUpdate` or a topic event reads the conversation again, so a rename, a member or a
read made elsewhere shows. A reconcile keeps the rooms the last catch-up filed,
so a chat the snapshot has not caught up with yet is not purged. A chat with no topic is named from its members, after its last message has taught
the directory the sender's name: bots and apps (`28:` members) are left out, and so is a
member whose name is still unknown while another's is known; a chat of me and one person
(bots aside) is that person's direct chat even when Teams says `isOneOnOne: false`
(`chat_room` / `chatRoom`). A channel is named "Team · Channel" (its own name stays
the room's `name`, which room information and the rename field show), the list dropping
the team under that team's own header; a channel whose name already starts with its team's
("Tech - GED" in "Tech") keeps its own name (`qualified_name` / `qualifiedName`). A channel's `isFavorite` is Teams' older "shown in
the team list" (every team's General carries it), not a favorite: a channel is a
favorite only when `isPinned`, a chat when `isFavorite` (the channel flag's name is
inferred, not yet seen on a pinned channel). Teams gives no unread count. On the desktops an
unread room counts the stored room messages from others past my `consumptionHorizon`, at
least one (`Store::unread_after`, `TeamsSync::row`): what arrived live while the app ran is
counted, what arrived while it was closed shows as one until the room is opened. Android
counts one per unread room (debt). A room is unread
from `isRead` (`isMessageRead`) when the entry carries it, else from a last message newer
than my `consumptionHorizon`, and never when the last message is mine. A last message that
is a `ThreadActivity/*` or `Control/*` event does not count (the store keeps none of them,
so nothing could be read past it), and a channel with no horizon at all (never opened, or
hidden in Teams) is read, as Teams shows it; a chat with no horizon stays unread. A channel
hidden from its team's list (`isFavorite: false`) is never unread, and a channel Teams
flags `isMessageRead: false` with no last message is read: on a real account (2026-10-28)
five channels carried that flag with no message and no horizon, two hidden ones had a message
past their horizon, and Teams showed none of them unread; in the probe tenant `isFavorite`
was true on exactly the channels its sidebar showed (`TEAMS_PROBE_UNREAD` in
`examples/teams-shapes.rs` dumps each channel's read fields) (`subscription` in
`crates/rv-teams/src/translate.rs`, `toSubscription` in
`packages/provider-teams/src/translate.ts`).

History comes from the chat service, `users/ME/conversations/<id>/messages`, newest
page first (50), with a `backwardLink` to the older page. Paging is backward only:
there is no window of the past, so `historyRange` (quote context) is refused. A
backward link is followed only on the chat service's own host and path. A page is
ordered by last change (`version`, probed 2026-12-24 on `48:notes`: six deleted messages came
before newer ones), which an edit, a reaction or a deletion moves, so none is read as
arrivals (DEC-20261223-596113): older pages follow the link the service gave, kept per
room, through up to ten empty pages, and the past ends only when no link is left. A
catch-up reads from the newest message held (`startTime`); after a full page the newest
one is read too, and the stored messages are replaced only when that page is full, starts
after the newest message held and holds none of them. A live message for a room that
missed some reads those first (`fill_before` / `fillBefore`), without notifying for them.
An export follows its links to the end, a thread up to ten pages.

Messages are `RichText/Html` or `Text`; the HTML becomes markdown (bold, italic,
strike, code, links, lists, mentions, Teams emoji as their glyph), scripts,
styles and remote images dropped. Teams writes a mention as one
`<span itemtype=".../Mention" itemid=N>` per word of the name, each `itemid` in
`properties.mentions` with the person's MRI: the spans of one person make one mention,
written `@<object id>` (the MRI's last part, one word the renderer reads whole) and
named back by the directory (`Session::mention_name`, the provider's `displayNames.mentions`);
a mention of me is the one naming my username, and a notification spells the names
out (`convert`, `spell_mentions` / `convert`, `spellMentions`). A reply quoting a message,
`<blockquote itemtype=".../Reply" itemid=<message id>>` with its author's
`<strong itemprop="mri">`, its `<span itemprop="time">` and its `<p itemprop="preview">`,
is left out of the text and becomes a quote attachment (author, text, time,
`message_link` to the message in Teams) shown as the other servers' quotes. Replying
sends the same block: the composer's `[ ](<link>) text` (the GTK reply bar's Teams
permalink, the Android app's `?msg=<rid>/<id>` link) is turned into that quote, built from
the original message read back by id, before the reply's paragraphs (`reply_target` /
`reply_quote` in `rv-teams` used by `Service::send`; `replyTarget` / `replyQuote` in
`provider-teams` used by `TeamsOutbox`); an unreadable original sends the reply alone.
Editing reads the current message and rebuilds only the blocks whose lines changed; the others
keep their own HTML, and clips, stickers, forwards, cards and reply blocks stay where they are
(`compose_edit` / `composeEdit`, DEC-20261223-965b3b). The edit box shows each mention token as `@<name>` when that name, sent
back, names that person alone (`Directory::editable`, `Session::edit_text`, rv-ffi's
`edit_text`, `editableText` on Android); before the PUT the people the current message
mentions are learned from its spans (`learn_mentioned` / `learnMentioned`), so a token or a
name of someone not met this session still goes out as mention spans and
`properties.mentions`. If that read fails or a reply block is unterminated, the provider
stops before the PUT. Ordinary blockquotes remain editable as part of the text.
Channel posts have a separate subject field on GTK, SwiftUI and mobile. The draft
and outbox encode the subject as U+2063 followed by a bold title and a blank line.
Only an explicitly marked channel root sends a subject. The chat request carries
it in `properties.subject` alongside mentions or files, outside the body HTML.
Edits can rename or clear the subject. Received posts keep the bold title convention
for older caches, so a first paragraph consisting entirely of bold text can also
appear as a title. The subject property is inferred from received message shapes.
A live create and edit still need verification. A reply carries `;messageid=<post>` in its `conversationLink`; Teams sends
no reply count, so each post's count and last reply time are counted from the replies
read with it and moved by every live reply or deletion (`Store::recount_threads` after
each Teams write on the desktops, `TeamsThreads` and the `thread` live event turned into
`thread-counters` on Android), which shows "N replies" under the post and opens its
thread. Ids are `<conversation>/<server id>`. Reactions are
`properties.emotions`, `PUT {"emotions":{"key":<key>,"value":<ms>}}` (captured from
the web app 2026-11-01, key `coolcat`). Keys that show the same are one reaction, a reaction already
on the message is added under its own key, and removing takes off every such key of mine
(`reaction_change` / `reactionChange`, DEC-20261223-16a966); `follow` and `acks` are not reactions. A key is a classic name (`like`, `heart`, `laugh`,
`surprised`, `sad`, `angry`), a Skype emoticon id (`launch`, `loudlycrying`, ...) or a
`<codepoints>_<name>` id (`1f389_partypopper`), whose name part is Microsoft's, not
Unicode's (`1f618_facethrowingakiss`). All 1,642 ids of Microsoft's "Teams Emoji
Reactions Reference" are frozen by `scripts/generate-teams-emoticons.mjs` into
`crates/rv-teams/data/teams-emoticons.tsv` and `provider-teams/src/emoticons.generated.ts`,
in the page's order, an id the page lists skin tones for marked `t` (`yes` has them, `like`
not). They are read both ways: a key shows as its table glyph's standard shortcode, the
glyph itself when it has none (`fistbump`, 🤜🤛), the shortcode lookup ignoring variation
selectors (`1f396_militarymedal` carries 🎖 without its FE0F) (`reaction_code` /
`reactionCode`); any emoji is sent as the first id the page lists for its glyph (😂 `cwl`,
🙂 `smile`, never `50th_smile`), and a skin tone on the first id listed with tones, plus
`-tone1` to `-tone5` (👍🏼 `yes-tone2`, as seen on a live tenant) (`reaction_key` /
`reactionKey`). The classic keys keep their glyphs from the page: `sad` is 🙁, `angry` 😠,
so 😢 goes as `cry` and 😭 as `loudlycrying`. Keys seen on a live tenant (2026-12-19) also
include a tenant's own emoji, `<name>;0-frc-d4-<hash>`, shown by its name, and ids the page
lacks (`likeWithFaceMSER`), shown by name. A glyph with no Teams id is refused
(the Android picker leaves it out; the desktops say so). An unknown key shows by its
name. The tenant's custom emoji (`GET {aggregator}/api/v1/customemoji/metadata`, empty on
the captured tenant) are indexed per account, including shortcuts. An authenticated
AMS image backs the picker and message. A reaction uses the entire opaque key
for both operations. Missing images fall back to the name. Reading moves my
`consumptionhorizon` to the newest message, never back: the newer of the newest stored
(or live) message and the aggregator entry's `lastMessage.id`, so an event the store never
keeps is still read past; the room's row turns read at once (`unmarked_newest` and
`note_marked` in `teams/sync.rs`, `markRead` in `providers/teams`). Opening a room reads
it once its latest page is loaded, as on Rocket.Chat and Mattermost (`Session::enter_room`,
Slack too); later arrivals are read while the window is focused at the bottom.

## Blocked messages

Teams blocks a message carrying a file of a type its "weaponizable file protection"
refuses (on by default; Microsoft's default list of 53 extensions, `exe`, `msi`, `dll`,
`iso`, `jar`, ..., which a tenant may turn off or replace, Learn page dated 2026-12-03;
it does not apply to the chat with myself). Probed read-only on 2026-12-19 on four such
messages: the chat service keeps the message with `content` `""`, an `edittime`, no
`properties.files`, `properties.atp` a JSON string `[{"URL": <the file's OneDrive
address>, "Sdata", "Xsdata"}]` and `properties.policyViolation` an object `{dlpAction: 2,
state: 1, verdictDetails: 0, violationType: "wft", justificationText:
"LinkScannerViolationHandler", genericStreamItemId}`. The apps show it as the event
`rv-blocked-file` naming the file (the last segment of the `atp` address, or the
`files` names), "sent a file Teams blocked: its file type is not permitted", never an empty
"(edited)" message; any other `policyViolation` is `rv-blocked` (`blocked` /
`blocked` in `rv-teams` and `provider-teams`). A file whose extension is on the default
list is refused before upload with the composer's "refuses .exe files" error
(`blocked_extension` in `Session::attach_in`, `blockedExtension` in `TeamsUploads.validate`);
a tenant's own list is not read.

## Message kinds

`kinds::read` / `readKind` turn each `messagetype` into a shape the apps already draw, and a kind
with none into a system event naming it, never an empty or missing row (DEC-20261223-c0a710).
`crates/rv-teams/tests/messages.json` is the corpus both providers read.

| Kind | Shown as |
|---|---|
| `Text`, `RichText`, `RichText/Html`, `Collaborate`, `Embed`, `RichText/Files` | text, then its meeting, pictures, clips, files and cards |
| `RichText/Sms` | text |
| `RichText/Media_Card` | cards (below), else `rv-unsupported-card` |
| `RichText/Media_CallRecording`, `Media_LocalRecording` | the file once saved on SharePoint or the object store, else `rv-recording-started`, `-stopped`, `-saved` or `-failed` by `RecordingStatus` (0, 202, 200, other), from the one who started or stopped it |
| `RichText/Media_CallTranscript`, a recording of a transcript alone | `rv-transcript` in a one-to-one chat, hidden elsewhere as in Teams |
| Skype's `<URIObject>` (picture, sticker, clip, voice note, file) | the media, or its name where it is out of reach |
| `RichText/Contacts`, `RichText/Location` | `rv-shared-contact`, `rv-shared-location` |
| Polls, scheduled calls, any other `RichText/*` | `rv-unsupported-poll`, `rv-unsupported-call`, `rv-unsupported` with the kind's name |
| `ThreadActivity/MemberJoined`, `MemberLeft`, `ConsentInvites` (with `friendlynames`), `PictureUpdate` | `rv-chat-joined`, `rv-chat-left`, `rv-chat-invited`, `room_changed_avatar` |
| `Control/*`, other thread events, `Media_MeetingObjects`, `Media_CallLog*`, a recording without `contentTypes` | nothing, as in Teams |

- **Media in the HTML** (`media.rs` / `media.ts`): pasted pictures, Giphy, stickers on Microsoft's
  CDNs, `<video itemtype=".../AMSVideo">` clips and links to an object of the store, which become
  its file. Voice notes come as a `card.audio` in `properties.cards`. An object named by
  `*.asm.skype.com` is asked of the account's own `ams` gateway (`routed`).
- **Forwarded messages**: `<blockquote itemtype=".../Forward">` with
  `properties.originalMessageContext` (then `originalMessageContext1`, ...) for the author, time,
  files and cards. Shown as a quote; its link is kept only when the message comes from this room.
- **Cards beside a text**: `properties.cards`, except the `app-preview-card-*` of a link the text
  holds. A Loop component (`componentUrl`) is a card linking to its page.
- **Meeting posts**: `properties.meeting` is a card with the title, the time (which joins it); once
  cancelled, 🚫 and the time struck through.
- **Shared files outside SharePoint and OneDrive** show their name and link.

Not checked on live messages, each needing one of the kind sent from Teams to a test chat: the
end of a chat call carrying `<callId>`; `properties.meeting`; the files of a forwarded message;
reading a voice note, a clip and an `asm.skype.com` object with our token; the full size view
`imgpsh_fullsize` of a pasted picture; the emotion key of a saved message (`star`);
`annotationsSummary` counts; `deletionTime`. Objects on `asyncgw.teams.live.com`, consent
invitations and member renames are not read.

## Live

On desktop, allocation, the socket.io handshake and the WebSocket upgrade use the same
HTTP/1.1 client for each connection (DEC-20270101-514265). Both chat and calls use its
proxy and bypass settings, including the proxy environment variables and supported macOS
and Windows settings. A failed tunnel stays failed. The upgrade follows no redirects and
checks the server's acceptance key before passing the stream to tungstenite. Route checks
use the connected peer, which may be the proxy. Media still takes its own path.

Trouter v4: allocate (`/v4/a`), socket.io 0.9 handshake (with `cor_id` and `con_num`,
else 400), WebSocket, `user.authenticate` with the Skype token, then a registrar POST
for the endpoint, whose `registrationId` is the socket's `epid`. Two sockets, one registration
each, as Teams' web app does (HAR 2026-12-08): `TeamsCDLWebWorker` for chat and presence
(`tc.ua` `TeamsCDL`, reporting `user.activity`), and `SkypeSpacesWeb` for calls, which Teams
pushes to no other (`tc.ua` `SkypeSpaces`, silent). **Since about 2026-12-04 a calling
registration on the chat socket's path silences its chat pushes** (no `NewMessage`, no
`ConversationUpdate`, no ring, while the registrar still answers `202` and presence still
arrives; probed 2026-12-08 against otherwise identical sockets). The calls socket opens with
the account, stays through the chat one's losses and connects again on its own after its own:
within 1 s, then 2, 4, 8, 15 and 30 s (`live::Role`, `CALLS_RETRY`; `trouter.ts` `startCalls`,
`retryCalls`). A minute before its end the next one is opened and registered, then it closes.
After 30 s without one the account says "Calls are not reaching this app" (`calls_lost`,
DEC-20270101-c13f6a). A refused calling registration leaves chat working. A placed call's
callbacks still live under the chat socket's path (`call_route`), which is forgotten when that
socket closes.
The two registrations each last up to an hour and renew every 40 minutes.
A shorter allocation bounds the registration and ends the socket. After
100 seconds without traffic the client reconnects. Asked to prove itself (`LiveHandle::prove`,
`checkAlive`), a socket sends a heartbeat and is replaced after 4 s of silence: when a call's media is cut,
and on the desktops when this machine reaches Trouter from another address (DEC-20270101-1ee240). A Skype token refused at the
allocation, the handshake, the socket or the registrar is asked for anew once; a
registration that fails to renew is tried again after 5 s, up to 120 s apart, while the
held one has more than a minute left. A push received while the socket registers counts.
On the desktops a wall clock over ten seconds ahead of the monotonic one means the machine
slept, and the socket is opened again (DEC-20261223-fe0b5f). The clean-room comparison
used [rusty-teams](https://github.com/danieldaeschle/rusty-teams/tree/ebb5d844)
for registration, edits, reactions and tenant emoji. See the [provider
references](../../docs/protocol/MICROSOFT_TEAMS.md).

Mobile and desktop limit each calling request to 15 seconds and the conversation lease poll to 45 seconds. This includes obtaining the token, a single retry after a refused token and reading the response body. Calling and relay requests ask for a fresh calling bearer on 401. Decline uses the Skype token and refreshes it once on 401. HTTP 404 and 410 mean there is no invitation left to decline. See DEC-20270101-e22743 and DEC-20270101-3636ad.

A call push is a request to the path's root with a JSON body `{"evt", ...}`: `evt` 107
rings, `gp` being base64 JSON with `callNotification` (`from {id, displayName}`, `links
{attach, progress, reject, ...}`, the caller's SDP), `conversationInvitation`
(`conversationController`, `isMultiParty`), `groupContext` (null for a 1:1) and
`debugContent.callId`; `evt` 115 (answered on another endpoint) and 116 (conversation
over) carry `cp`, base64 gzip JSON whose `correlationId` is that call id
(`frames::call_push`, `callPush`). The clients remember ended IDs even when
the invitation has not arrived yet. For a missing or already occupied chat they use `teams-ring:<callId>`
to look up the original invitation and never use that key as a conversation link.
On mobile, a waiting group invitation reserves the chat key so it uses the attachment link instead of joining by roster. A separate local action ID becomes the voice session ID on pickup. A failed attachment cannot release a microphone belonging to another ID.

Desktop also uses the invitation key during an active Teams call, so End and answer goes through the attachment link even for a group. If no attachment is possible, only Decline is available. The [desktop controller](desktop-core.md) releases the first microphone before the second starts.
A waiting invitation that ends with 116 generates a missed-call notice. A 115 clears it silently.
After answering, the call's own events arrive on
`/callAgent/<id>/...` paths (`rosterUpdate`, `conversationEnd`, `call/end`). Pushed requests (`3:` frames)
are answered with the headers they named themselves with, events that ask for it are
acknowledged, and a body zipped by header (`x-microsoft-skype-content-encoding`) or by its
first bytes is inflated (mobile: `gzip.ts`, DEC-20261223-8124f7). For a direct
`call/acceptance/` request without a separate acknowledgement link, desktop and Android
return the call's callback links in the reply body (DEC-20261229-67931e). Chat pushes carry
`NewMessage`, `MessageUpdate` (edits by `edittime`, reactions by `emotions`, deletions
by `deletetime`) and `ConversationUpdate`. Every conversation arrives on the one socket;
nothing is subscribed per room. A new message also rewrites its room's last message and
unread state. A message from a conversation neither list holds yet (someone new writing
first: the aggregator lags, and the chat service's list is read at most once a minute)
is filed at once from that conversation's own document (`GET users/ME/conversations/<id>`),
kept as pending until a list has it (`TeamsSync::adopt`, `TeamsSync.adopt`); it showed
up to a minute late before 2026-11-03. Presence is pushed only for the people Unified
Presence was asked to watch: after each registration the apps subscribe them with
`POST {unifiedPresence}/v1/pubsub/subscriptions/<chat registrationId>`
`{trouterUri: <surl>/unifiedPresenceService, shouldPurgePreviousSubscriptions: false,
subscriptionsToAdd: [{mri, source: "ups"}], subscriptionsToRemove: []}` (the web app's
request, HAR 2026-11-01; answers `addStatuses` `20200`). Since early December 2026 that
subscription also needs `x-ms-client-user-agent`, `x-ms-client-version` and
`x-ms-correlation-id`, each missing one answering 400 `Missing mandatory header` (probed
2026-12-07; `presence_subscription_headers`, `presenceSubscriptionHeaders`, which add the
registration as `x-ms-endpoint-id` like the web app); `getpresence` and `me/endpoints` still
pass without them. The changes arrive as requests
to that path, `{presence: [{mri, presence: {availability, activity}}]}`
(`frames::presence_push`, `presencePush`). Presence is also read again every two minutes,
a missed push being otherwise wrong until the next reconnection (before 2026-11-03 it was
read only at connection setup, so a colleague stayed "Busy" long after a call).
The handshake answers `<sid>:70:70:xhr-polling`, and **Trouter pushes no heartbeat**: the
client sends `2::` every 30 s (answered `8::`), or Trouter closes the socket cleanly about
85 s after connecting (probed 2026-11-14, `teams-live-probe` example; before that fix both
apps lost every live push in the gap until they reconnected). Trouter sends
`trouter.message_loss` (`droppedIndicators [{tag, etag}]`) right after connecting, and again
every few seconds until the client answers `5:::{"name":"trouter.processed_message_loss",
"args":<the event's args>}` (`frames::processed_message_loss`, `processedMessageLossFrame`;
mobile, which closed on every one, reconnected in a loop). Answered, it came back no more
in a 190 s run. Desktop catches up on it; mobile acknowledges the ones sent while it
registers (its connection setup catches up after) and reconnects on a later one, then
catches up; a dropped socket reconnects, then catches up.

**My own presence.** Teams' web app declares each connection as one of my presence
endpoints, `PUT {unifiedPresence}/v1/me/endpoints/ {id: <chat registrationId>,
availability, activity, activityReporting: "Transport", deviceType}` (HAR 2026-11-01),
and says on the socket that it is active, `5:::{"name":"user.activity","args":[{"state":
"active","cv":...}]}`. Without that endpoint my status followed my other clients only,
offline once Teams itself closed, and dropped when the user switched away from the
account (seen 2026-11-06). The apps now do the same at every registration
(`Service::announce_endpoint`, `TeamsClient.announceEndpoint`, `frames::user_activity`,
`activityFrame`) and repeat the activity every 150 s while "Keep my status online" is on
(per account, on by default: desktop `rv_core::keep_online`, the server rail's menu;
mobile Settings, the open account only); off, the endpoint is declared Away and the
socket inactive. Background desktop accounts stay connected, so they keep it too.

**Lagging lists.** The aggregator's snapshot trails live pushes by minutes: a list
refresh keeps a room's newer last message and read state (`translate::keep_newer_last`,
`keepNewerLast`, by message id then compose time), the preview having gone back to an
older message before 2026-11-06. The snapshot can also stay behind for good on a chat
(a one-to-one chat's row was seen a month old, its messages missing from the unread
list): a chat the chat service also lists takes that copy's newer last message and later
read horizon, the snapshot's read flags then dropped (`catch_up_listed`, `catchUpListed`).
On the desktops the room list and the open room are also caught up every two minutes
(with the presence refresh), a push Trouter dropped showing otherwise only once the
room was reopened, and in its row never.

## Writes

A message goes out as HTML (`POST …/messages`) with a client id derived from the
outbox row (digits, stable across retries). Teams mints the message id, so delivery is
proved by finding my message carrying that client id in the conversation; a lost answer
or a replay looks for it before sending again, and a window full of other messages
marks the row uncertain rather than sending twice. Teams does not deduplicate on the
client id (probed 2026-12-23 in a self chat): each `POST` of the same one answers 201
with a new id (`OriginalArrivalTime`), is stored and pushed as a message of its own; a
deleted message's `MessageUpdate` still carries it. So an explicit Retry looks before
posting too, as does every automatic resend: a send answered 429, 5xx or nothing stays
pending and its queue runs again after 2, 5, 15 then 30 s (or what `Retry-After` asks),
four lost sends marking the row uncertain (DEC-20261223-ccf79b). An edit answered 404
within a minute of the send is tried again. Typing goes at most every 20 s per room, and
never in a channel. An accepted `POST` is delivered under the id it answered, and copies that
exist anyway show as the oldest one, an edit or delete going to all of them
(`sent_copies` in both stores, DEC-20261223-e95307). Edit is a `PUT` of the message,
delete a `DELETE`, a reaction a `PUT` / `DELETE` of `properties?name=emotions`.

**Files** (DEC-20261223-986740). A file is stored under a name OneDrive accepts and never
over another one: up to 4 MiB in one `PUT` with `conflictBehavior=rename`, above in an
upload session of 5 MiB pieces that resumes where Graph says, under a free name found
first. The message carries the item Graph answered, by id. A chat's invitation refused
whole is asked member by member, and stands once one of them has the file; the chat with
myself invites nobody. `upload.rs` in `rv-teams`, `upload.ts` in `provider-teams`, whose
pieces go through `transportBinaryExpo` (`FileToSend.part`). Not run live.

**Link previews travel with the message (probed 2026-12-19 on messages Teams web
sent).** Teams clients draw the preview a message carries and compute none for a
received one, so a message sent without it stays a bare link everywhere. Teams web
writes, for the first link, `properties.links`: a JSON string of
`[{"@type": "http://schema.skype.com/HyperLink", "itemid": "0", "url", "previewenabled",
"preview": {"previewurl", "previewmeta", "title", "description"}}]`. `previewurl` is
the URL preview service's image proxy (`<ams>/urlp/v1/url/image/Thumbnail?url=…`) and
`previewmeta` its `{width, height}`. The service answers `GET <ams>/urlp/v1/url/info?url=<link>`
(skype token in asyncgw's `authorization: skype_token` form) with `title`,
`description`, `site`, `category`, `thumbnail`, `thumbnail_meta`, `largethumbnail`
and `favicon`. For YouTube it reads only the consent page (title " - YouTube").
Teams web then attaches the YouTube app's Adaptive Card instead:
`properties.cards` (`appId` `com.microsoft.teamspace.tab.youtube`, `cardClientId`
`app-preview-card-ps<hex>`, a `Media` element, title, channel, views, an "Open"
`tab/tabInfoAction`), an `<span itemtype="http://schema.skype.com/InputExtension"
itemid=<cardClientId>>` after the HTML, and `previewenabled: false` on the link.
Anchors may carry `itemtype=".../HyperLink"` and a random `itemid`. The empty
properties are sent as `"[]"`. An upstream reference client writes the entry after
the post with `PUT …/messages/<id>/properties?name=links`, for the first public link
only (not SharePoint, OneDrive or Office), when two of image, title and description
exist. The providers do the same (`previews.rs` and `Service::add_preview` in
`rv-teams`; `linkPreviews.ts` and `TeamsOutbox` in `provider-teams`), with YouTube's oEmbed title and channel
and the `i.ytimg.com` thumbnail through `<ams>/urlp/v1/url/content?url=` for a YouTube
link when a native card is unavailable. Before posting, a YouTube URL gets at
most two seconds for the chat's enabled YouTube extension. The chat
entitlements identify its bot. The first valid Adaptive Card returned by
`composeExtension/queryLink` goes into `properties.cards`, tied by its
`cardClientId` to an `InputExtension` span, and disables the ordinary preview.
The request and result have fixture coverage. A live send remains unverified.

Edits rebuild mentions from the original message and current text, stamp
`edittime`, retain files, AMS references, quoted messages, importance and the
subject unless edited, and keep preview entries for links still in the body.
The client reconstructs inline images from allowed hosts. It leaves service
state such as other people's reactions to the service.

**A mention of the whole chat** (probed the same day) is one
`<span itemtype=".../Mention" itemid=N>` holding the client's localized word
("Everyone", "Tout le monde") and the mention `{"mentionType": "everyone", "mri":
<the chat's thread id>, "displayName": <that word>}`. Teams offers it in group and
meeting chats. Channels use `mentionType` `team` (with the team's `@thread.tacv2` id)
and, unprobed, `channel`. The composers offer `Everyone` first in a group chat
(`translate::everyone_room`) and `compose_message` / `composeMessage` turn a typed
`@Everyone` into that mention.

**A received group mention keeps its name in the message's text**, between two U+2060
word joiners: `@<U+2060>ID Capture<U+2060>` (`GROUP_MARK`, `groupMention`). A name can hold
spaces, and no directory would name a token back after a restart. The whole chat reads
`Everyone`, whatever the sender's language, as in Teams; a team, a channel or a tag its own
name. `parse::tree` and the phone's `messageTree` read it as one `MENTION_USER` node with
`group: true`: highlighted as addressed to me, no profile behind it. Editing, copying and
notifications drop the joiners (`spell_mentions`, `spellMentions`). In 90 conversations read
on 2026-12-24, the types were `person`, `everyone` (one span, "Tout le monde") and `team`
(one span per word); `channel` and `tag` stay unprobed.

`@` completion reads the room's roster (`GET /v1/threads/<rid>`, cached five minutes
per room), names unknown members from their profiles, and adds the
tenant's people search (the Substrate suggestions of a new chat) when few members match.
It inserts `@<display name>`, which `compose_message` matches against the directory.

## Done so far

Chats and channels, unread state, history, live messages/edits/reactions/deletions,
and send, edit, delete, react, mark read, the typing indicator, channel thread replies (a `Control/Typing`
chat-service message, the one feature past the core that reuses the already-probed
`/messages` endpoint), pinning/unpinning a channel post (write through the CSA aggregator,
the pinned state read back from the message's `properties.pinned`) and sending a file to a channel
(uploaded to its SharePoint folder through Graph, then a chat-service message carrying it as
`properties.files`) and calls handed to Teams itself (call cards from `Event/Call`, Join opening the
call's or the conversation's deep link, see the table below). Android
hides every refused action through `TEAMS_CAPABILITIES`; GTK and SwiftUI hide the refused message
actions (`Session::provider_actions` offers pins but not saves, so the marked panel shows its
pinned tab only). A new one-to-one chat is started from the people search on all three (below).

## Remaining parity, and what each needs

Three features reach the apps from the already-probed hosts (chat service for
typing and thread replies/reads; aggregator for rooms). Every feature below is gated
on one of two things the current inputs do not give, stated per feature so the work is
scoped for a later live pass. "Host" is whether the service address is known (the authz
`regionGtms` map in the capture holds only `chatServiceAfd`, `chatSvcAggAfd`,
`teamsPushServiceAfd`; `middleTier` is discovered too). "Shape" is whether the request
body / response is captured. Verification for every one is a live probe on a self-owned
test tenant.

| Feature | Host | Request/response shape | Blocker |
|---|---|---|---|
| Profiles (name, email, bot) | middleTier (discovered) | `POST beta/users/fetchShortProfile`, body = array of MRIs, Spaces bearer; response `{value:[{displayName, userPrincipalName, email, mri, type, userType}]}` (`profiles`/`profile` in `teams/sync.rs`, `profileFields` in `providers/teams`) | WORKING, verified live 2026-10-22 (probe run 4): the Spaces bearer answers 200; the earlier 204s were the probe sending the aggregator bearer, not the client. No job title in the short profile, so the card shows name, email and the bot flag. Avatars still owed (authenticated image load) |
| Room information (read) | chat service (have) | `GET users/ME/conversations/<id>` → `threadProperties.topic` (`room_info` in `teams/sync.rs`, `roomInfo` in `providers/teams`); the member count comes from the roster (`GET /v1/threads/<rid>`), since the conversation document carries none | Topic verified live (probe 2026-10-22: GET conversations/<id> answered 200 with a real `threadProperties.topic`). The panel shows name, kind, topic and member count (room_info fetches the roster and counts it, both apps). Neither the conversation document nor the threads document carries a description: the threads `properties` has `topic` but no `description` (probe run 9, 2026-10-22), so a room description is not a chat-service field at all here (it lives in Graph team metadata, the same new-audience class as files), and the panel shows name, kind, topic and member count. Editing a room is owed, reachable through the internal chat service (the web app's path), not Graph: the Graph path (`PATCH /chats/{id}` or `/teams/{id}/channels/{id}`, needing `Chat.ReadWrite` / `ChannelSettings.ReadWrite.All`) is a dead end for this client (probe run 11 lacks the scopes; a re-auth requesting them is refused AADSTS65002). But the web app edits a topic through the chat service with the skype token, and the chat service's `properties` endpoint is a write target (GET 405). The exact topic-write method/body is to be captured from the web app, then wired like edit/delete/react |
| Members roster (read) | chat service (have) | `GET /v1/threads/<rid>` → `members[].{id: <mri>, role}` (`members`/`roster_page` in `teams/sync.rs`, `listMembers`/`rosterPage` in `providers/teams`), verified live 2026-10-22 (probe run 6). The `conversations/<id>/members` sub-resource 404s; the roster lives on the threads service | Implemented read-only on all apps: the member list shows each person and their role, no add/remove/role-change (Teams gives no such route here, so no rights travel with it) |
| Room favorites (toggle) | aggregator (have) | `POST/DELETE teams/users/me/pinnedChannels`, body NOT captured | Read side: a chat's `isFavorite`, a channel's `isPinned` (a channel's `isFavorite` means "shown in the team list"); the write body is unknown |
| Files (attachments) | Microsoft Graph (`Files.ReadWrite.All`/`Sites.ReadWrite.All`), minted from the same refresh token | A shared file's SharePoint/OneDrive url is downloaded through `GET /shares/u!{base64url(url)}/driveItem/content`, which answers **302** to a pre-signed url (follow it for the bytes); upload is `PUT /me/drive/root:/{name}:/content`. Verified live end to end 2026-10-22 (probe run 12, with the user's authorization for Graph + live writes): a probe file uploaded (201), downloaded directly and through `/shares` (both 302), then deleted (204). The chat-service skype token does NOT reach this (AMS call-recording href 403s it, probe run 6); the Graph token does | **Download and upload implemented for channels and chats on all three.** The chat-service message's `properties.files[]` (a JSON string) carries each file as `{title, fileInfo.fileUrl}`; `file_attachments` in `teams/translate.rs` keeps only SharePoint/OneDrive files (`is_graph_share`) as the renderer's RC attachment `{title, title_link, type:"file", size}`, so a file message shows a file row (rv-core `content::files` counts `type:"file"` as an uploaded file even on another host; until 2026-10-29 it required a `/`-relative link, so every Teams file fell through to a link card that opened the SharePoint page and nothing downloaded). The url is the file's own path: `objectUrl` first, then `fileInfo.fileUrl`, `fileUrl`, `fileInfo.shareUrl`, an Office viewer page (`/_layouts/15/Doc.aspx?sourcedoc=`, which Graph `/shares` cannot resolve) only when nothing else is there (`shared_file_url` / `sharedFileUrl`; seen on the work tenant 2026-10-29, where a `.docx` carried only its viewer page as `fileUrl`). A shared image with no object-store preview becomes an image attachment whose `image_url` is its SharePoint url, read by `Media::fetch` through `TeamsSync::fetch_image` → `Service::fetch_share_preview` (Graph `/shares/u!{base64url}/driveItem/thumbnails/0/large/content`, else `/driveItem/content`, redirects followed without the bearer); desktop only, mobile still shows it as a file row. On tap, `Session::download_with_progress` routes a Teams SharePoint url through `TeamsSync::download_file` (Graph `/shares/u!{base64url}/driveItem/content` with the Graph bearer, following the 302 without auth, streaming to disk) instead of the shared `download_protected`. rv-core, so GTK and SwiftUI both get it with no view change. Mobile wires the same: `toMessage` parses `properties.files` (`fileAttachments`/`isGraphShare` in `packages/provider-teams/src/translate.ts`), and a tap resolves the SharePoint url to its pre-signed Graph download url before the transfer. Because the mediaAuth flow is a per-origin bearer that the Graph `/shares` resolve step does not fit, the resolve goes through a standalone registry (`packages/provider-api/src/downloadResolver.ts`, like `packages/provider-api/src/mediaAuth.ts`): the Teams provider registers a resolver keyed by the account base url (`client.downloadUrl` reads `@microsoft.graph.downloadUrl` from `GET /shares/u!{base64url}/driveItem`, which needs no auth), and `FileAttachment` passes it as the transfer's `resolve`. Logic-tested; the installed Android run is outstanding (needs a dev-client rebuild and a real file). **Upload (channel):** the clean path does NOT go through Graph `ChannelMessage.Send` (which would mix send paths and break the outbox echo) nor a chat (which needs `Chat.ReadWrite`, AADSTS65002): instead the bytes go to the channel's SharePoint **files folder** via the Graph **drive** (parent team from `me/joinedTeams`, folder from `teams/<g>/channels/<id>/filesFolder`, then `PUT /drives/<drive>/items/<folder>:/<name>:/content`), the item re-read for its `sharepointIds`, and a chat-service `/messages` POST carries it as `properties.files` (the same shape read back) with a stable `clientmessageid` for dedup. Verified live end to end 2026-10-23 (`TEAMS_PROBE_UPLOAD`: joinedTeams 200 → filesFolder 200 → upload 201 → sendMessage 201 → the message reads back with `properties.files` → self-cleaned). Desktop: `TeamsSync::{channel_drive,parent_team,upload_file,file_ref}` + `send_file`, driven by `Uploads::post_teams`; GTK and SwiftUI get it through rv-core with no view change (the legacy composer already enables attach). Mobile: `TeamsUploadQueue` (`packages/provider-teams/src/uploads.ts`) over the shared upload table, with a **binary-PUT transport** (`transportBinaryExpo`, expo `BINARY_CONTENT` + PUT) chosen for Teams in `ui/sync.tsx`, since the shared multipart-POST transport does not fit Graph `/content`; the client holds the Graph discovery (`channelDrive`/`parentTeam`/`fileRef`). A chat's file goes to my OneDrive's `Microsoft Teams Chat Files` folder (made when missing), then is shared with the chat's other members by AAD object id from the thread roster (`driveItem/invite`, `sendInvitation: false`, read; verified live 2026-10-24 on a channel's members: 200, 2 grants read back), through `TeamsSync::chat_files_folder` / `share_with_chat` (mobile `TeamsClient.chatFilesFolder` / `shareWithChat`, `isChat` from the room list); a channel's thread roster lists only me, Graph `teams/<g>/channels/<c>/members` lists its members. SharePoint-REST (addStub/StartUpload/FinishUpload) + a separate SharePoint token audience, the web app's own path, are avoided; the Graph path reuses the token already minted for download |
| Images (object store) | asyncgw (`routes.ams`, e.g. `fr-prod.asyncgw.teams.microsoft.com`) | A pasted image is `<img src="https://<region>.asyncgw.teams.microsoft.com/v1/objects/<id>/views/imgo">` in the message HTML; a file's preview is `properties.files[].filePreview.{previewUrl,previewWidth,previewHeight}` with the object in `amsreferences`. Reading `views/imgo` takes `authorization: skype_token <skype>` (or the `ic3.teams.office.com` bearer): 200 `image/jpeg`, 401 without (probed live 2026-10-24). The 2026-10-24 probe created an attached object with the ic3 bearer, client version, migration, origin and referrer headers. It did not override the User-Agent | Reading IMPLEMENTED on all three: `is_teams_image` / `inline_images` / `file_attachments` (`teams/translate.rs`, mobile `isTeamsImage` / `fileAttachments` in `packages/provider-teams/src/translate.ts`) turn them into `image_url` attachments with `image_dimensions`; the desktop media cache routes them to `TeamsSync::fetch_image` (`MediaCache::for_teams`), mobile registers a media lease on the `ams` origin renewed with every skype token (`TeamsOptions.onSkype`). On send, desktop and mobile request the drive item's medium Graph thumbnail and fetch its signed URL without a bearer. For a JPEG or PNG up to 512 KiB, they create a `pish/image` with `POST /v1/objects/` in Attached mode with read permission for the destination conversation. Only a successful `PUT .../content/imgpsh` adds the view URL, dimensions and object reference to the file message. Failure or a four-second timeout leaves the file card intact (DEC-20261231-12572c) |
| Message pins (channel) | CSA aggregator (have, aggregator bearer) | `POST`/`DELETE {aggregator}/api/v1/teams/<team>/channels/<channel>/posts/<post>/pin` → 201 / 204 (the aggregator bearer, NOT the skype token, NOT Graph). The pinned state is a per-message property: the chat-service message doc carries `properties.pinned` (a JSON string `{creatorId, pinnedTime}`) under the `supportsMessageProperties` view the client already uses, so the pin reflects on ingest with no extra read. The dedicated list routes (`pinnedmessages`, `posts/pinned`) answer 400, and Teams' web app makes no request when its pinned view opens (HAR of 2026-10-23): it filters the messages it holds on `properties.pinned`. Captured + verified live 2026-10-23 by a self-cleaning pin round-trip (probe `TEAMS_PROBE_PIN`): pin 201, read-back shows `properties.pinned`, unpin 204. The GRAPH path stays a dead end (`/chats/{id}/pinnedMessages` needs `Chat.ReadWrite`, refused AADSTS65002). | IMPLEMENTED on all three (channel only; a chat has no parent team here). Desktop: `TeamsSync::set_pinned` + `team_of` + `aggregator_call` (`teams/sync.rs`, `teams/actions.rs`), routed in `Session::pin`/`unpin`, `provider_actions.pins = true`; the flag from `properties.pinned` in `teams/translate.rs`. Mobile: `TeamsClient.setPinned` + `TeamsMessageActions.setPinned`, the provider's `pin`/`unpin` resolving the team from `rooms.entries`, `TEAMS_CAPABILITIES.marks = true` with `stars = false` (an optional capability falling back to `marks`, hiding the star actions and the starred tab). **Pinned panel**, like the web app: the room's newest 200 messages read with that view, the pinned ones listed newest first (`TeamsSync::pinned`, `Session::marked`; mobile `teamsPinned` in `packages/provider-teams/src/index.ts`); an older pin is not listed. The panel drops its starred tab when the provider has no stars (`marked.rs`, `MarkedView` through `RoomModel.supportsStars`, `app/marked-messages.tsx`). Personal saves are owed (Teams has no personal save on this surface). |
| Channel rename | Teams' templates service under the aggregator host's `/fabric/` route, a `https://templates.teams.microsoft.com` AAD bearer (minted from the same refresh token) | `PATCH {aggregator with /api/csa/ → /fabric/}/templates/api/teams/<groupId>/channels/OID:<substrateGroupId>@<tenant>?forceSync=false {"displayName"}` → 204; an unchanged name answers 400. `groupId` (the team's Graph group) and `substrateGroupId` sit on the aggregator channel entry. Every other token (skype, Spaces, aggregator, Graph, ...) answers 401 `NoAuthenticationToken`. Captured from the web app (the scope from its `/oauth2/v2.0/token` request in a HAR), verified live 2026-10-23 by a self-restoring rename (`TEAMS_PROBE_RENAME`: 204, Graph read the new name, restored 204) | IMPLEMENTED on all three, channels only (a chat has no team): `TeamsSync::rename` / `renamable` (`Tokens::templates`), `TeamsClient.rename` (`TokenSet.templates`) with the provider's `editableSettings` / `saveRoomSettings`; the entry's `displayName` is rewritten so the room list follows. Topic and description through this route are not probed |
| Group chat rename | chat service (have) | `PUT {chat}/v1/threads/<id>/properties?name=topic {"topic": <name>}` answers 200 `{}` (captured from the web app 2026-11-01) | IMPLEMENTED on all three for a group chat (not a one-to-one, nor a meeting's): `TeamsSync::rename` / `saveRoomSettings`, the entry's `title` rewritten so the room list follows; not run live |
| People and group search | Substrate (`substrate.office.com`), the same AAD bearer as message search | `POST /search/api/v1/suggestions?scenario=peoplepicker.newChat` with `Scenario.Name` set to the same value and an `EntityRequests` entry each for `People` and `Chat`. The web capture on 2026-12-15 returned an existing, empty group in the first search. After the second selection Teams fetched that thread’s messages without posting to `/v1/threads`. People supply `DisplayName`, `MRI` or `ExternalDirectoryObjectId`, and `UserPrincipalName`. For chats, `MatchingMembers` only describes the search hit. `ChatMembers` can omit the signed-in user and truncate a large group. Check the count including self against `TotalChatMembersCount`. The middle tier's `POST {middleTier}/beta/users/searchV2?...&source=newChat` with the query as a JSON string body and the Spaces bearer also answers 200 (`value[]`: `displayName`, `mri`, `objectId`, `userPrincipalName`); its `GET ?searchTerm=` answers 400 `InvalidUserId`. Probe run 7 (`TEAMS_PROBE_PEOPLE`), 2026-10-28 | IMPLEMENTED on all three by `Service::new_chat_suggestions` and `TeamsClient.searchPeople`. The picker excludes self and mailing lists, and remembers complete, unnamed group suggestions across searches. |
| Direct message creation | chat service (have) | A one-to-one chat's id is `19:<oidA>_<oidB>@unq.gbl.spaces`, the two directory ids in ascending order (seen 2026-10-28 when the web app started one); the web app posts the first message there. A group chat is created by the web app (captured 2026-11-01) with `POST {chat}/v1/threads {members:[{id, role:"Admin"} for me and each other person], properties:{threadType:"chat"}}`, answered 201 `{threadResource:{id:"19:<hex>@thread.v2", ...}}`; its first message is then posted there like any chat's. Both providers send the Skype token and the Spaces bearer with the client version on this request, following [the messaging client’s headers](https://github.com/hickeroar/msteams-mcp/blob/main/src/utils/api-config.ts). A 401 renews both credentials once. Both providers accept [alternate response formats](https://github.com/hickeroar/msteams-mcp/blob/main/src/api/chatsvc-messaging.ts#L996-L1012) including top-level `id` or `threadId` and a 201 with a group ID in the `Location` header. They extract the ID without following the URL or repeating the POST. A missing ID after creation prompts the user to check their chats before retrying | IMPLEMENTED on all three for one person (`translate::one_on_one_id` / `oneOnOneId`): the chat is listed at once from a synthetic entry (`new_one_on_one`), kept across catch-ups until Teams lists it (`TeamsSync.pending`, `TeamsRooms.pending`); its first message is sent to that id like any chat's. A first message into a never-written 1:1 answers **404** (seen live 2026-10-28), so on a 404 for an `@unq.gbl.spaces` id the apps create the chat with `POST {chat}/v1/threads {members:[{id, role:"Admin"} x2], properties:{threadType:"chat", fixedRoster:"true", uniquerosterthread:"true"}}` and post again (`Service::send`, `TeamsOutbox`; `one_on_one_thread` / `oneOnOneThread`). That create request is the shape community Teams clients use, not captured from the web app; not yet confirmed live. A 409 on that create (the other person's first message created it meanwhile) is taken as created and the message is posted (2026-11-06). Directory ids are lower-cased before the id is computed: a people search can spell `ExternalDirectoryObjectId` in capitals, which named a chat Teams never knew (2026-11-06). For two or more other people, Start checks the suggested group and then known unnamed chats with the same member IDs, newest first. It reads `GET {chat}/v1/threads/{id}?view=msnp24Equivalent&threadProperties=1` before reopening a match. A changed roster, named chat or 404 skips that candidate. An unavailable roster stops the operation. If none match, the apps create a group (`Service::create_group_chat` / `TeamsClient.createGroupChat`, `group_thread` / `groupThread`) and list it immediately using `new_group_chat` / `newGroupChat`. The entry stays in `pending` until Teams lists it. The search responses were replayed offline with a simulated roster. |
| Presence | unifiedPresence (discovered) | `POST v1/presence/getpresence/` body `[{mri}]`, `PUT v1/me/forceavailability/` (`Offline` needs `activity: OffWork`: alone it answers 200 and changes nothing; the same PUT without a body gives the automatic status back; probed 2026-12-24), both with an AAD bearer for the `https://presence.teams.microsoft.com` scope | WORKING, verified live 2026-10-22: getpresence answers `[{mri, etag, status, presence:{availability, activity, deviceType, lastActiveTime}}]`; the client reads `presence.availability`. Choosing "Busy" sends `Busy`, never `DoNotDisturb`, which would silence the account's official Teams clients. The skypetoken is refused (401); the presence bearer is a separate cached token |
| Chat Notes tab (a Loop page, its lists, quotes, code blocks, tables and task lists edited natively, [notes](../features/notes.md)) | chat service + SharePoint Embedded, a SharePoint AAD bearer for the tenant's host (`https://<tenant>.sharepoint.com`, minted from the same refresh token) | Opening the tab in the web app sends `POST {chat}/v1/threads/<id>/files {"type":"loop","subType":"loopThread"}` (201 the first time), answering `{driveId, fileReferenceId, uri}`: a `loop_loopThread.loop` file in a SharePoint Embedded container (`<host>/contentstorage/CSP_<guid>`) holding that chat's folder only, so neither the drive nor the item can be predicted for another chat (probe 2026-11-02, `TEAMS_PROBE_NOTES`: the container's root lists one `19_…_thread_v2` folder, the page is found by path inside it). `GET {chat}/v1/threads/<id>/files` answers 405 and the thread's properties name no file. The page reads with our tokens: `GET <host>/_api/v2.1/drives/{driveId}/items/{itemId}/opStream/snapshots/trees/latest?ump=1` answers 200 JSON `{blobs (base64), trees[0].entries (paths), ops, latestSequenceNumber}` (the web app asks the binary `application/ms-fluid` form with a multipart POST). The text is a Fluid merge-tree: the summary at `.app/.channels/<component>/.channels/text/content/header` (`segmentTexts`: strings, `{text, props}` and paragraph markers `{marker:{refType:1}, props:{nodeType:"Paragraph", markerId}}`), then the trailing `ops` (`type` 0 insert of `seg` at `pos1`, 1 remove `pos1..pos2`, 2 annotate), each segment's `props.attribution` naming its author. | IMPLEMENTED on all three, read (2026-11-02) and edited (2026-11-03): the page is located from the `ThreadActivity/FileAdd` event Teams posts when the notes are created (`<subtype>loopThread</subtype>`, its `<uri>`'s `nav` naming drive `d` and item `f`), kept as the system message `rv-notes-created`; no write, the create-or-get `POST …/files` is never sent (Teams' web app itself goes straight to the page for a chat that has notes). Later ops: `GET …/opStream?ump=1&filter=sequenceNumber ge N and sequenceNumber le M` (an open range answers 400). Read live (`TEAMS_PROBE_NOTES_READ`, `TEAMS_NOTES_DUMP` writes the raw snapshot). Editing: `POST …/opStream/joinSession`, then socket.io at `wss://<push host>/socket.io/?EIO=4&transport=websocket`, namespace `/fluid` (the `deltaStreamSocketUrl` path), `connect_document` write mode with a `https://pushchannel.1drv.ms` bearer (`Tokens::push`; a SharePoint bearer is refused "Invalid token"), `submitOp` once our join is sequenced; verified live 2026-11-03 (`TEAMS_NOTES_APPEND` / `TEAMS_NOTES_SET`). Compressed or chunked op batches skipped. See [notes](../features/notes.md). |
| Search | Substrate (`substrate.office.com`), AAD bearer for that scope | `POST /search/api/v2/query`, body `{Cvid, Scenario:{Name:"teamsmessages"}, EntityRequests:[{EntityType:"Message", ContentSources:["Teams"], Query:{QueryString}, Size}]}` answers 200 (probe run 5, 2026-10-22). Hits at `EntitySets[0].ResultSets[0].Results[].Source`: `ClientThreadId`/`ClientConversationId` (the `19:` conversation id), `From.EmailAddress.Name`, `Preview`, `DateTimeSent`, `HitHighlightedSummary`. The asyncgw `/msgsearch/v2/search` path is a dead 404. | IMPLEMENTED as a partial (`search` in `teams/sync.rs`/`search_hits`, `searchMessages`/`searchHits` in `providers/teams`): a per-room search queries Substrate globally and keeps the hits whose `ClientConversationId`/`ClientThreadId` is the room. The hit carries an Exchange item id, not the chat-service message id, and `From` only a display name, so the result has a synthetic ID and the directory supplies an author MRI when known. Desktop replaces the synthetic ID with the message and thread IDs only for a unique delivered row matching the room, sender, full text and sent time at the precision given. Other hits still open the room. |
| Calls | Placed from a chat, and any call of a channel or a meeting chat: natively, on our own token ([native-calls](native-calls.md#teams-calls-placed-from-a-chat-audio-2026-11-06); [video](native-calls.md#teams-call-video-2026-11-23)), Teams' page the fallback. Otherwise Teams itself (deep links), like Slack's huddles; the calling service (`calling_trouterUrl`, flightproxy `epconv`/`conv` with an SDP offer, captured 2026-10-23) is NOT used | A call is an `Event/Call` chat-service message. Its start (`callStarted`, a `callId`) is a channel's reply-chain root, and its content is never rewritten after the call. In a chat the end replies to nothing and is tied to its start by the `<callId>` both carry, across a restart through the stored card (`learn_calls`, `prepare` / `learnCalls`, DEC-20261223-22f614). In a channel its end is a separate `Event/Call` reply on that root (`parentMessageId`, or `;messageid=` in the history's `conversationLink`) with `<ended/>`, `callEventType` `callEnded` and each participant's `<duration>` in seconds. Read from a live channel call, 2026-10-23. Teams' web app joins a channel call by `https://teams.microsoft.com/l/meetup-join/<thread, %3a/%40 escaped>/<callStarted message id>?context={"Tid":"<tenant>","Oid":"<organizer object id>"}`, the organizer being the start message's author (read in the web app's call metadata in a HAR, 2026-10-23). Deep links: `https://teams.microsoft.com/l/channel/<channel>/<name>?groupId=<Graph group id>&tenantId=<tenant>` and `https://teams.microsoft.com/l/chat/<chat>/conversations?tenantId=<tenant>` | IMPLEMENTED on all three as a hand-off, no native media (a WebRTC stack is out of scope; user decision 2026-10-23: open a web view on the call like kChat and Slack). The start is a `videoconf` card whose call id is its own message id; the end is drawn in its place (the start's id and time, a message id being its arrival time) as a `videoconf-ended` with the longest participant duration, its newer `updated_at` replacing the running card in either store whatever arrives first. A channel card's Join and info link open the call itself (`meetup_link`, the start message re-read for its author's `8:orgid:` object id, `TeamsSync::join_url`); a chat card's Join opens the conversation's deep link (its page shows the running call's Join), a channel's group id read from its aggregator entry (`groupId`), else from Graph (`me/joinedTeams` scan, as for uploads). The header call button starts a call in a chat with Teams' call link `https://teams.microsoft.com/l/call/0/0?users=<upn>,<upn>&login_hint=<my upn>`: the chat's members but me and the bots (`call_people` / `callPeople`), named by the middle tier's `fetchShortProfile` `userPrincipalName` (`TeamsSync::ring_url`, `teamsCalls.start`); when no name can be read it falls back to the conversation's page. Every room has a call button (`Session::room_callable`, rv-ffi `call_available(rid)`, mobile `calls.available(room)`): a channel's or a meeting chat's call, from that button or a card's Join, is the thread's own, joined natively or started in a channel (`TeamsSync::thread_call`, mobile `joinsInRoom`; 2026-11-18). Desktop: `call_message`/`call_card`/`channel_link`/`chat_link`/`call_link` in `teams/translate.rs`, `TeamsSync::call_url`/`page_url`/`join_url`, routed by `Session::start_call`/`join_call`/`call_link`. Every app keeps the call in its own window on Teams' web app, never Teams' app or the browser (user decision 2026-10-31, like kChat and Slack): GTK Linux a Chromium-family app window on a persistent profile of its own per Teams account (`call-window-teams-<object id>`, `translate::call_profile`, `call_window::open_teams`); GTK Windows/macOS WebView2/WKWebView (`rv_native::call_window`, persistent store); SwiftUI `CallWindow`; Android the call screen's WebView with a desktop Chrome user agent (Teams' web app sends a phone's browser to its store page). All are locked to Microsoft's own https pages and their blobs (`call_allowed` / `callAllowed`), camera and microphone granted only there. The window starts signed out once: nothing the client holds signs it in like Slack's `d` cookie (Teams' web app keeps MSAL tokens in browser storage, issued to its own client id `5e3ce6c0`, while ours come from the device-code client `1fec8e78`), so the user signs in to Microsoft once in that window (`login_hint` pre-fills the address, unverified), and the persistent store keeps it for later calls. From 2026-10-29 to 2026-10-31 the call went to Teams' app or the default browser instead (`app_link`), reverted at the user's request. Mobile: `teamsCalls` (`packages/provider-teams/src/calls.ts`), a started call's link passed through `join` unchanged. Incoming calls ring on all three (2026-11-02): the `SkypeSpacesWeb` registration receives `evt` 107 (see Live), which rings the existing call prompt on the conversation it comes from, a 1:1 by both ids (`one_on_one_id`), a group by a `19:...@thread` id in `groupContext` (a group ring that names none is not shown); 115/116 for the same call, or 60 s without an end event, stop it (`Session::teams_call`, mobile `callSignal` and `CallRinger`'s `ring`/`rung-over` signals, which ends the call the push's `cp` names, any ringing one when it names none). Decline sends `DELETE` to the ring's `links.reject` with `{"callEnd":{"code":603,"subCode":0,"phrase":"CallEndReasonLocalUserInitiated","resultCategories":["Success"]}}` and the Skype token, on Microsoft calling hosts only (`Service::decline_call`, `TeamsClient.declineCall`); Teams' web app sends that same body (captured 2026-11-02, 202) but to the incoming leg's `reject`, a link it only gets from an `attach` that registers its own callback paths, which this client does not make, so the ring's own link is used (unverified live). Accept opens the conversation in the call window, where Teams' web app (signed in) receives the same forked ring: answering there works only if that window is up and signed in before the caller gives up. **The calling stack authenticates with an `https://ic3.teams.office.com` bearer** (`Teams.AccessAsUser.All`, every cc/conv/broker/`epconv` request of the 2026-11-02 "with sensitive data" HARs), and our own client mints it from the same refresh token (`examples/teams-ic3.rs`, 200, same `aud` and `scp`, live 2026-11-02): a native client needs no web-client token. An outgoing 1:1 call is one `POST api-emea.flightproxy.teams.microsoft.com/api/v2/epconv` with the offer and Trouter `callAgent` callbacks; details and what is still owed in [native-calls.md](native-calls.md#microsoft-teams). **Pre-signing the window is not possible** (FOCI probe, 2026-11-02, `examples/teams-foci.rs`): our refresh token is a family-of-client-ids token (redeeming it for its own client `1fec8e78` returns `foci: "1"`), but redeeming it for the Teams web client `5e3ce6c0` is refused with **AADSTS70000 `invalid_grant`** for every scope and authority (tenant / organizations / common, with and without `Origin: https://teams.microsoft.com`). So the client cannot mint a web-client token to seed the window's MSAL cache the way the Slack huddle window is seeded; the one-time in-window sign-in stays, and the only way to a sign-in-free call is a native calling stack (WebRTC), out of scope. Answering in the app itself needs the calling service's `attach`/`progress`/`accept` with an SDP answer, a WebRTC stack this client does not have. Ringing is unverified live. Unverified in an installed app |
| Push | `teamsPushServiceAfd` (have) | FCM registration + registrar channel | Large native surface (killed-app delivery) |
| Quote context | chat service (have) | n/a | Real Teams limit: history pages backward only, no permalink quote |

Nothing has run against more than one tenant; installed Android and macOS runs are
outstanding. See [parity](../parity.md#19-experimental-integrations).

## Mobile

packages/provider-teams/: `auth.ts` (device code, approval, routes, tokens, resume),
`client.ts` (one credential per audience, one renewal on 401), `translate.ts`, `sync.ts`
(`TeamsSync`, `TeamsTranslator`, `TeamsRooms`), `trouter.ts` (`TeamsTrouter`, the
Listener), `gzip.ts`, `outbox.ts` (`TeamsOutbox`, `TeamsMessageActions`), `uploads.ts` and
`upload.ts` (files), `later.ts` (the next pass of a queue), `index.ts`
(`createTeamsProvider`, `TEAMS_CAPABILITIES`). app/login.tsx offers the kind behind
the unlock: a button asks the code, which shows with a button opening Microsoft's page
and Cancel; approval connects the account like any other. lib/sessionTransport.ts
resumes it; ui/session.tsx registers the credential sink.

## Teams across clients

- GTK, SwiftUI and mobile show a separate [Teams Activity feed](../features/activity.md#desktop)
  above Threads and follow [Loop edits](../features/notes.md#desktop) while
  Notes is open.
- `compose_message` and `composeMessage` write mention spans and the matching `properties.mentions`
  for a known directory token or unambiguous display name in prose. An incoming
  span ends the mention even if another word follows it immediately. Teams quotes
  prefer a stored original and jump to a matching permalink in the same room.
  An uncached incoming quote can only show the preview Teams supplied.
- Each clipboard image gets its own filename. On mobile choose Paste image in the attachment menu. Teams file posts still use
  SharePoint. New pasted images display inline without a filename link.
- The media cache resolves Teams user avatars through Microsoft Graph using
  the directory object ID and the existing Graph token. An unavailable photo
  leaves the initial in place. Presence reads start with the signed-in user
  and run in groups of 100. Missing availability stays unknown and explicit
  offline reports are honored. The two-minute refresh also renews the endpoint.

## Desktop

crates/rv-teams/src/: `auth.rs`, `client.rs`, `upload.rs`, `translate.rs`, `frames.rs`, `live.rs` (the
Trouter actor behind the shared `LiveEvent` feed), `service.rs` (every call once signed in);
rv-core/src/teams/: `sync.rs` and `actions.rs`, which call the service and write the store, and the conversion of rv-teams' `Session`, wired as
`Backend::Teams` in session.rs and `ServerKind::Teams`. GTK login.rs shows the code and
Microsoft's link (`show_teams_code`) and waits with Cancel (window.rs
`start_teams_login`); rv-ffi teams.rs exposes `TeamsSignIn` to SwiftUI's LoginModel and
LoginView. Rocket.Chat's own GIFs, stickers, encryption settings, server icon and X
cards are left out of Teams accounts (`info.teams`, `is_teams`).


### Round 4 (2026-11-04)

- **Chat membership events**: `ThreadActivity/AddMember` / `DeleteMember` carry `<initiator>` and one `<target>` per person. In a channel they stay `au` / `ru` ("to the channel"); in a chat they become `rv-chat-added` / `rv-chat-removed` ("to the chat"), the initiator left out of the targets; nothing left (a chat being created) or a one-to-one (`@unq.gbl.spaces`) shows nothing, as in Teams (`membership` in `translate.rs` / `translate.ts`).
- **Names before storing**: `unknown_people` / `unknownPeople` list a page's reactors, authors and event people the directory lacks; the sync reads their short profiles in batches before storing the page (history, catch-up, threads, pins, live messages), so reactions store names, not MRIs.
- **Names after storing**: rows stored before a person's profile was read (or by an older version) keep the MRI as author, in system texts and in reactions. Once a session the sync lists them (`Store::unnamed_people`, mobile `Store.unnamedPeople`), reads the missing profiles and rewrites those rows (`Writer::rename_person`, mobile `renamePerson`; the name JSON-escaped inside reactions); every profile read later does the same. A channel `AddMember` whose targets are all its initiator is `uj` ("joined the channel"), `DeleteMember` likewise `ul`.
- **Message HTML**: outside `<pre>`, whitespace collapses and never starts a line (`push_text`, TS `push`): the source's line breaks and indentation after a `<br>` or `</p>` are layout. An `<img>` on Giphy's hosts (`itemtype` `…/Giphy`, the picker's GIF) becomes an image attachment titled "GIF" whose link is the GIF itself, fetched without credentials like any foreign image (`is_giphy` / `isGiphy`); a sticker of Microsoft's CDNs is one too; other foreign images stay dropped. The HTML corpus both providers read is `crates/rv-teams/tests/html.json`.
- **Tables**: a `<table>` (Teams' own, `itemprop="copy-paste-table"`, a cell per `<td>` holding `<p>`s) becomes a GFM pipe table the local parser renders, its first row the header (Teams sends no `<th>`), a cell's lines joined by spaces, `|` escaped, short rows padded; a table nested in a cell stays that cell's text, and an unclosed one is closed at the end (`Table` in `rv-teams/src/translate.rs`, `finishTable` in `provider-teams/src/translate.ts`).
- **Bot cards**: a Workflows, connector or bot post is `messagetype: RichText/Media_Card` whose `content` is a `<URIObject type="SWIFT.1">` placeholder ("Card - access it on go.skype.com/cards.unsupported") holding the Bot Framework activity base64 in `<Swift b64="…">`, its cards in `attachments[].{contentType, content}`; the author is the bot's `28:` MRI, `imdisplayname` its name ("Workflows"), `properties.onbehalfof` the person whose flow posted it (read on a real channel, 2026-12-10). `cards` (`rv-teams/src/cards.rs`, `provider-teams/src/cards.ts`) turns each Adaptive, hero, thumbnail or Office 365 connector card into a Rocket.Chat card attachment: the first bold or large TextBlock the title, the other text blocks the text, FactSet facts the fields, `Action.OpenUrl` links after the text, the first `good` / `attention` / `warning` / `accent` container style (or a connector's `themeColor`) the color, an image ahead of the first words (a hero card's first image, a connector's `activityImage`) the `thumb_url` icon; the placeholder text is dropped. A card's images come through Teams' proxy, `https://<region>.asyncgw.teams.microsoft.com/urlp/v1/url/content?url=<original>`, which answers 401 bare and 200 with the skype token (probed 2026-12-10), so `is_teams_image` / `isTeamsImage` accept that path too. A list, receipt, sign-in or unknown card shows its words, rows and links; one of nothing else shows its buttons under `Card`, and an unreadable payload is `rv-unsupported-card` (`activity` / `cardActivity`).
- **New thread replies (desktop)**: a `thread_seen (root, seen)` table (store migration) holds, per channel post, the time up to which its replies were looked at. A live reply from someone else creates it just before the reply when absent (`thread_reply_arrived`), so threads never followed here count nothing; my own reply and opening the thread (`load_thread`, up to its newest reply) move it forward (`thread_seen`). `MessageRow::thread_unread` counts the replies after it; GTK and SwiftUI show "N replies · K new". A live reply from someone else in a channel thread I wrote the post or a reply in marks the channel unread (`set_unread_mark`), as Teams does for followed threads. Mobile owes both.
- **Sending formatting** (`compose.rs` / `compose.ts`): `to_html` / `toHtml` turn typed markdown into the tags the receive side reads (`convert`): `<pre><code>`, `<code>`, `<b>`, `<i>`, `<s>`, `<h1>`..`<h6>`, `<ul>`/`<ol>`/`<li>`, `<blockquote>`, `<a href>`, plain `<p>` lines. Both providers wrap bare HTTP and HTTPS addresses in anchors outside code and existing links. Tests cover the outbound HTML and its conversion back to text. The captures from the Teams web composer contained no formatted messages. A blank line between two paragraphs goes out as `<p>&nbsp;</p>`, blank lines around any other block are dropped (Teams spaces those itself), and a markdown table becomes `<table itemprop="copy-paste-table">` with `<td><p>` cells. Teams accepts and stores these forms, and a plain `<table>` with `<th>` (probed 2026-12-23); how each of its clients draws them was not looked at. On receipt, headings, quotes and lists keep to lines of their own (DEC-20261223-874ec4).
- **Read receipts**: see [read-receipts](../features/read-receipts.md#teams).

## Sources

- [`crates/rv-teams/src/kinds.rs`](../../crates/rv-teams/src/kinds.rs)
- [`crates/rv-teams/src/media.rs`](../../crates/rv-teams/src/media.rs)
- [`crates/rv-teams/src/compose.rs`](../../crates/rv-teams/src/compose.rs)
- [`crates/rv-teams/tests/messages.json`](../../crates/rv-teams/tests/messages.json)
- [`crates/rv-teams/tests/html.json`](../../crates/rv-teams/tests/html.json)
- [`packages/provider-teams/src/kinds.ts`](../../packages/provider-teams/src/kinds.ts)
- [`packages/provider-teams/src/media.ts`](../../packages/provider-teams/src/media.ts)
- [`packages/provider-teams/src/compose.ts`](../../packages/provider-teams/src/compose.ts)
- [`crates/rv-teams/src/previews.rs`](../../crates/rv-teams/src/previews.rs)
- [`crates/rv-teams/tests/fixtures/urlp-info.json`](../../crates/rv-teams/tests/fixtures/urlp-info.json)
- [`packages/provider-teams/src/linkPreviews.ts`](../../packages/provider-teams/src/linkPreviews.ts)
- [`packages/provider-teams/src/mentions.ts`](../../packages/provider-teams/src/mentions.ts)
- [`packages/provider-teams/src/auth.ts`](../../packages/provider-teams/src/auth.ts)
- [`packages/provider-teams/src/client.ts`](../../packages/provider-teams/src/client.ts)
- [`packages/provider-teams/src/translate.ts`](../../packages/provider-teams/src/translate.ts)
- [`packages/provider-teams/src/cards.ts`](../../packages/provider-teams/src/cards.ts)
- [`packages/provider-teams/src/sync.ts`](../../packages/provider-teams/src/sync.ts)
- [`packages/provider-teams/src/trouter.ts`](../../packages/provider-teams/src/trouter.ts)
- [`packages/provider-teams/src/outbox.ts`](../../packages/provider-teams/src/outbox.ts)
- [`packages/provider-teams/src/index.ts`](../../packages/provider-teams/src/index.ts)
- [`packages/provider-teams/src/provider.test.ts`](../../packages/provider-teams/src/provider.test.ts)
- [`packages/provider-teams/src/reliability.test.ts`](../../packages/provider-teams/src/reliability.test.ts)
- [`packages/provider-teams/src/upload.ts`](../../packages/provider-teams/src/upload.ts)
- [`apps/desktop/crates/rv-core/tests/teams_reliability.rs`](../../apps/desktop/crates/rv-core/tests/teams_reliability.rs)
- [`apps/mobile/app/login.tsx`](../../apps/mobile/app/login.tsx)
- [`apps/mobile/lib/sessionTransport.ts`](../../apps/mobile/lib/sessionTransport.ts)
- [`crates/rv-teams/src/`](../../crates/rv-teams/src)
- [`apps/desktop/crates/rv-core/src/teams/`](../../apps/desktop/crates/rv-core/src/teams)
- [`apps/desktop/crates/rv-core/src/session.rs`](../../apps/desktop/crates/rv-core/src/session.rs)
- [`apps/desktop/crates/rv-gtk/src/login.rs`](../../apps/desktop/crates/rv-gtk/src/login.rs)
- [`apps/desktop/crates/rv-gtk/src/window.rs`](../../apps/desktop/crates/rv-gtk/src/window.rs)
- [`apps/desktop/crates/rv-ffi/src/teams.rs`](../../apps/desktop/crates/rv-ffi/src/teams.rs)
- [`apps/desktop/macos/Sources/RocketVibeKit/LoginModel.swift`](../../apps/desktop/macos/Sources/RocketVibeKit/LoginModel.swift)
- [`apps/desktop/macos/Sources/RocketVibe/LoginView.swift`](../../apps/desktop/macos/Sources/RocketVibe/LoginView.swift)
- [`docs/protocol/MICROSOFT_TEAMS.md`](../../docs/protocol/MICROSOFT_TEAMS.md)
