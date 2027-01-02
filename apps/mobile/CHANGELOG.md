# Changelog

Notable changes to the mobile app. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
versions follow [Semantic Versioning](https://semver.org/). The version lives in
`app.json` (with `package.json` and `android.versionCode`); a `mobile-vX.Y.Z` tag publishes the
release, and its notes are that version's section here.

## [Unreleased]

### Added

- Transfer a one-to-one Teams call to a colleague on Android when Teams offers it. Check both names before confirming. If the transfer fails, retry or resume the held call.
- On Android, choose Hold in a one-to-one Teams call when available. Resume keeps your mute and camera choices. Start a new screen share if needed. If Hold fails, the other person cannot hear you until you return to the call.
- When someone puts you on hold in a one-to-one Teams call, the call shows who did it and stops your screen share. Choose Share again after you resume. In a meeting, a participant on hold is marked in the list and your share continues.

- In a one-to-one call that Teams moves to a media server, the call now tells you when you're the only person left. You can stay connected and wait for someone to rejoin.

- A red border marks your live screen preview in a Teams call, including full screen. It disappears when sharing stops or the call reconnects.

- Zoom into a shared screen in a Teams call. Open it full screen, pinch or double-tap to zoom, drag to move around, and tap the fit button to see the whole screen.
- When someone is presenting in a Teams call, you can now cancel or choose “Share instead” before replacing their screen.
- During a Teams call, choose End and answer or Decline when another person calls. If the second caller has already hung up, your first call continues with the same microphone setting.
- If someone else calls on Teams while a call is ringing, their call appears next if they are still waiting. Otherwise you get a missed-call notice unless you answered elsewhere.
- Files you send in Teams chats and channels now include a thumbnail when available. If the preview fails, the file still sends.
- Settings > Voice has "Copy call report". It copies what your last Teams calls did, step by step, to send when a call goes wrong. It holds no name, number, address or message.
- While you share your screen in a call, a banner and the call notification say so, both with "Stop sharing". The banner says "Starting to share your screen…" until a picture is captured and, in a Teams call, Teams accepted it.
- When someone shares their screen in a call, the call says it is waiting for the picture until the first one arrives. It used to show an empty dark area.

### Fixed

- When Teams moves a call, screen sharing now retries temporary refusals for up to 30 seconds. Late replies to an earlier share request no longer interrupt its replacement.
- Teams meetings can now receive shared screens at up to 30 fps when the presenter and connection support it.
- Experimental Google Translate now uses the Google Translate web app’s batch endpoint to avoid redirects from the previous endpoint.

- Incoming Teams calls can ring for up to a minute. Ringing still stops as soon as the caller hangs up or you answer elsewhere.
- A failed Teams call stays on screen and tells you what went wrong. You can call again or rejoin from the same screen when the call has a chat or meeting.
- Hanging up a Teams call works even when a network request stalls. If Teams refuses a token, the app retries once. A failed decline now tells you that the call may still ring on another device.
- Teams calls from phone numbers, personal accounts and groups without a chat now ring. If you can’t answer on this device, you can still decline. A delayed invitation no longer rings after the call has ended.
- Teams screen sharing on Android now follows rotations and keeps tall displays within the size agreed for the call. It prioritizes text detail when the connection slows.
- On Android, Teams calls now ring in the background when you turn on Receive in the background for that account under Settings > Notifications. You can answer or decline from the incoming call notification.
- Teams calls keep trying to renew the connection through a long outage. After reconnecting, the app checks whether the call ended while it was offline and closes it if it did.
- Teams calls reach the app again within about a second when their connection drops. It used to take 20 seconds, during which a call could be missed. A connection about to expire is replaced before it ends.
- If Teams calls have not been able to reach the app for 30 seconds, the account says "Calls are not reaching this app".
- On Android, a Teams call now survives a change of network, such as from Wi-Fi to mobile data. The call says "Reconnecting…" and comes back once the network does. It gives up after 70 seconds, or two minutes while Teams cannot be reached. It used to give up after about a minute even when it had no way to come back.
- On Android, in a Teams call with more than two people, someone's shared screen is asked for again until its picture arrives, and when it freezes. It was asked for once, so a lost request left it dark.
- Someone who joins a call while you share a screen that does not move now sees it within a second. They could see nothing until something on it changed. In a Teams call, your share also follows the size Teams asks for.
- In a Teams call with more than two people, asking for someone's camera or screen could stop working after about four minutes. It no longer does.
- A Teams call whose connection moves keeps working when Teams refuses the new address the first time. A call placed while the app reconnects waits for the new address instead of using the old one.
- In a one-to-one Teams call, a share or a camera started while Teams is busy now goes out as soon as Teams takes it. It used to be dropped after about six seconds. The call keeps trying for 90 seconds, then says the share was refused.
- In a one-to-one Teams call, the other person's camera and shared screen now show even when Teams has not said who is in the call yet, or when a recorder or a bot is in it too.
- On iPhone, in a Teams call, a share or a camera started at the same moment as a change on the other side is no longer lost.
- Inline video stays inside its message when Android stretches the list at the bottom. Touches on the playing video go to its controls without opening message actions.
- Android APK updates show a spinner from the moment you tap Install while Android finishes the update. If you cancel or installation fails, you can retry.
- Rocket.Chat rooms and unread counts refresh without waiting for your profile photo or a request left over from before you switched apps.
- On Android, a slow Rocket.Chat notification preview gets more time to load in the background. A duplicate push can no longer replace a recovered preview with “New message”.
- Fixed a Teams call that could stop showing the other person's camera or shared screen after Teams changed the call's video more than once.
- A Teams call that ends now says why: declined, busy, no answer, not available, not allowed, answered on another device and more. A code the app does not know is shown so you can report it.
- Accepting a Teams call just after the caller gave up says the call was cancelled. It used to ring them back.
- Hanging up right after placing a Teams call now stops it ringing on the other side.
- In a Teams call, the other person's camera or shared screen no longer freezes on its last picture when either of you starts or stops a camera or a share.
- A share that ends by itself now says why: someone else started sharing, the call was put on hold, Teams refused it, or nothing could be captured. It could go on looking shared while nobody saw it. It starts again only when you ask.
- Going back while a call is still being placed, joined or answered now calls it off, whatever the service. It could go on unseen with your microphone open. Hanging up from the notification at that point closes the screen instead of offering another way to call.
- WhatsApp stops ringing for a pending call when a linked device answers or declines and only the outcome arrives.
- A Teams or WhatsApp call stays connected when you lock the phone, open another app or answer a system dialog. Android used to cut the account's connection, so the call missed the other person picking up, hanging up or sharing.
- Sharing your screen in a Teams call no longer fails when you open the app you want to show.
- When you and someone else both share a screen, theirs is now the large one and yours a small card. A shared screen opened in full screen turns with the phone.
- With several networks active, such as a VPN, a Teams call no longer sends the other side a long list of addresses, which Teams can refuse.

## [0.34.0] - 2026-12-30

### Added

- A new build option creates an Android App Bundle for Google Play. Play handles updates for that build. The GitHub APK keeps its built-in updater.

### Changed

- Choosing an emoji closes the picker and returns you to the message so you can keep typing.
- A tinted row and accent bar mark the active server. The server header and emoji skin tone button have more breathing room.
- Arrows appear when the formatting tools extend past the edge of a message or note. Tap to page through them or swipe as before.

### Fixed

- Pinch and double-tap now zoom around the detail you picked. Dragging stops at the image edges, and pinching no longer competes with gallery swipes.
- Slow vertical swipes now scroll the conversation list even where you can swipe right to open the server menu.
- Tapping View update repeatedly opens just one screen. The notice stays out of the way of the update controls there and in Settings.
- Fixed one-way audio on Teams calls where the other person could hear you but you could not hear them.
- Fixed restarting a screen share in a one-to-one Teams call after the other person shared their screen.
- One-to-one Teams calls now play ringback when Teams reports ringing, show forwarding and voicemail, and distinguish signalling failures from hang-ups.

## [0.33.0] - 2026-12-29

### Added

- Translate a draft before sending. Compare the original, translation and translation back into your language, then choose whether to use the result. Sending stays separate.

### Changed

- Tap the server name or swipe right on Home to switch accounts. The room list gets the full screen width, and the server icon shows unread activity elsewhere.
- The composer expands as you write. Formatting and Send stay inside the message bar. Tap + for labelled actions with icons, including GIFs, stickers, polls and scheduling when available.
- Find emoji by English or French keywords, browse recent and server emoji, choose a skin tone and long-press a result to see its shortcode.

### Fixed

- A late response from a cancelled Vibez connection can no longer change how the app downloads the next snapshot.
- After reconnecting, large chat histories take less time to clean up when rooms are still live and within the message limit.
- Inline translations keep the controls tucked away until you open them. Stop auto-translation takes effect immediately.
- Message actions has a distinct settings icon.
- WhatsApp chats archived on your phone now stay in a separate, collapsed Archived section without unread badges or message notifications. New messages follow your phone’s Keep chats archived setting.
- Vibez reconnects sooner when you return to the app after losing the network during server discovery.

## [0.32.0] - 2026-12-24

### Added

- Receive Slack, Mattermost, kChat and Teams messages with the app closed (Android). These servers send the app no push, so turn on Receive in the background in Settings > Notifications, per account: it keeps the connection open under a permanent notification and uses some battery.
- iPhone: calls from a Vibez server ring on the system's call screen, also when the phone is locked or RocketVibe is closed. The server needs an Apple push key.
- iPhone: share the whole screen and the sound of its apps in a call, also after leaving RocketVibe. WhatsApp calls share the picture only.
- Vibez: message yourself. Your own name is now in the search when you start a conversation (needs a server that supports it).
- Run personal AI prompts and HTTP actions on a message, or automatically in a room with an optional text filter. Results stay inline and private. Unlocked Google Translate now supports confirmed room rules.

- Translate messages inline with a provider of your choice. You can enable automatic translation for one language in a room. Experimental mode also offers manual Google Translate without a key.
- Start and answer WhatsApp group video calls. Call the group or pick up to 31 people, then expand any participant’s camera.

- Long-press a WhatsApp chat to add it to Favorites or remove it once your phone’s list has synced.
- Tap a camera to see it full screen, even from the strip beside a presentation. Tap again to return.
- Small videos show a first frame and play in the conversation with native fullscreen controls. Tap a PDF preview to swipe and zoom through its pages.
- Several pictures in one message show as a gallery: two side by side, three or four in a grid, more with a "+N" tile. The viewer swipes through all of them.
- A small text or code file shows its first lines, with Show more.
- Hold music: while nobody else is in a call or huddle, an original saxophone tune plays softly, stopping as soon as someone joins and back when everyone else left (never while ringing, nor in a two-person call). A new Settings > Voice page turns it off.
- `@` completion asks the server once typing pauses, so people who never wrote in the room can be mentioned: the room's members on Rocket.Chat, Mattermost, kChat and Teams, the server's people search otherwise. Names match without regard to case or accents, and the display name shows beside the username.
- Teams group chats offer "Everyone" first in `@` completion, sent as Teams' own mention of the whole chat. Mattermost and kChat offer `@channel`, Slack `@channel` and `@here`.
- Teams tries the YouTube app card when the chat allows it. A regular link preview with the video title and thumbnail remains available if the app cannot answer.
- Teams loads the organization's custom emoji for messages and reactions. Edits keep quotes, files, titles and previews for links that remain in the message.
- Slack web sign-in discovers Enterprise Grid workspaces. Room activity updates presence, new DM searches omit strangers, and emoji aliases work when reading and removing reactions.
- kChat shows typing in the open room and scheduled absences as Away. It distinguishes a locked workspace from a refused token and stops ringing when another device answers.

### Changed

- The app's identifier is now `dev.marcdown.rocketvibe`. Android installs it as a new app beside the old one: download it from the releases page, sign in again, then remove the old app. The old app cannot update itself to this version.
- Notifications go through a new Firebase project, `rocketvibe-1e913`. A Rocket.Chat or Vibez server that notifies the app needs that project's service account; with the former one, only the old app is notified.
- The app is now called RocketVibe on the home screen, in notifications and in permission requests.
- Vibez: a room's unread count and mention badge leave out thread replies, which only count in Threads. Opening the room now always clears its badge.

### Fixed

- Rocket.Chat 8.9: tables show again. The message looked empty, or kept only the text after the table.
- Teams: a mention of the whole chat, a team or a channel is highlighted with its full name, and counts as a mention of you. Only its first word was highlighted when the name had several, as in "Tout le monde".
- Mattermost and kChat: `@channel` is highlighted like `@all` and `@here`, and clicking it no longer looks for a person of that name.
- Slack: a direct conversation you closed in Slack leaves the list, and comes back with its next message.
- Teams: choosing Offline now shows you offline. Teams accepted it and changed nothing.
- Mattermost and kChat: a conversation you had read could stay without its unread count, and without a notification, when new messages came after a restart.
- Mattermost and kChat: thread replies count as unread when your account has Collapsed Reply Threads off, as in the official app. They were never counted.
- Opening the app no longer clears the notifications of conversations you have not read (Android).
- A conversation left open no longer marks new messages read while the app is in the background.
- Teams: reactions that look the same now count as one. Clicking a reaction adds yours to it instead of starting a second one in Teams, and removing it takes yours off completely.
- Teams: voice notes, video clips, stickers, call recordings, shared contacts and locations, forwarded messages, meeting posts and Loop links now show. A message the app cannot draw says what it is instead of disappearing or showing empty.
- Teams: a message or file blocked by your organization says so in words instead of a technical name.
- Teams: more bot cards are readable, including cards sent beside a text.
- Teams: a finished chat call no longer keeps its Join button.
- Teams: editing a message no longer deletes clips, stickers, forwarded messages or cards from it.
- Teams: bold and italic text, links, code, special characters and nested or numbered lists read as they do in Teams, and lists you type keep their levels and numbers.
- A Teams call ending elsewhere no longer stops another one ringing here, and a call Teams says is over closes.
- Teams calls follow a merge started by someone else, and a transfer to another person.
- A Teams call you take over on another device now closes here, and no longer risks being hung up there.
- Others see your microphone as muted in a Teams call, and an organizer muting you shows here.
- An outgoing Teams call keeps ringing until the person picks up, and stops when they decline. A camera or share started while Teams was changing the call is offered again.
- WhatsApp: messages the app cannot draw (polls, events, lists, invitations and others) now show a line saying what they are, with their words. Messages with a group mention, spoilers, round video notes and edited captions no longer go missing.
- WhatsApp: a long absence no longer loses a busy chat's messages in a reconnection loop, and a dropped or refused connection is noticed and retried. A message your phone asks this device for again no longer stays on "Waiting for this message".
- WhatsApp: reading a chat on your phone keeps what arrived afterwards unread. A call offered during a short disconnect rings. Only the author or a group admin can delete a message.
- Slack: messages written by apps show their full content, files shared from other organizations or services show as attachments, and user groups show their name. A block the app cannot draw says what it is.
- Slack: messages deleted while the app was closed disappear. Rooms you mute, leave or that are archived or renamed elsewhere follow at once, and people joining or leaving no longer mark a room unread.
- Slack: a slow read in one room no longer delays new messages in the others.
- Rocket.Chat: messages an administrator prunes disappear from the open room at once.
- Mattermost and kChat: posts from a webhook you created count as unread instead of marking the channel read.
- Teams: a message sent again after the connection dropped no longer shows twice.
- Teams: files can be sent again. The app was sending them to Microsoft in a form it does not accept.
- Teams: sending a file never replaces another file of the same name in OneDrive or SharePoint. Older messages keep the file they were sent with.
- Teams: large files go up in pieces and continue after a network drop. A slow upload is no longer cut off.
- Teams: a file sent to a group chat with a guest or someone outside your organization goes out, shared with everyone Microsoft can share it with.
- Teams: a message Microsoft put off, or whose answer was lost, is sent again by itself within seconds instead of waiting for the next reconnection.
- Teams: one service refused by your organization no longer signs you out. You are asked to sign in again only when Microsoft ends the sign-in itself.
- Teams: scrolling back no longer stops early in a room with recent edits or reactions, and messages missed while away no longer leave a hole.
- Teams: a chat renamed, read, marked unread or hidden in Teams follows here, and rooms no longer vanish when Teams answers with part of the list.
- Teams: live messages and calls no longer go quiet after a token expires or a renewal fails.
- Teams: a typed table arrives as a table instead of raw `|` text. Blank lines between paragraphs are kept in both directions, without extra gaps before lists.
- Rocket.Chat: a message over the server's length limit no longer fails for good. The app offers to send it as a text file, also when you retry one that already failed.
- Slack Enterprise Grid workspaces that restrict the room list show their rooms and direct messages again. Slack had retired the method that listed them.
- A WhatsApp call that ended before delivery no longer rings. Declining on one device leaves the others available until the caller dismisses them. Paused video keeps reporting reception. Media transfers stop on rate or storage limits, and settings sync respects server retry delays.
- Teams renews live registrations before they expire. Closing a kMeet call cancels an unjoined start or leaves a joined meeting.

- WhatsApp calls: outgoing calls send the relay and transport messages the server expects, which keeps the other person's voice from going missing; calls through a cross-region relay no longer end about 2 s after starting; a relay that answers on only one of its two ports is still reached; speech is no longer clipped on ordinary network jitter.
- Saving an image or video whose name has spaces, accents or a curly apostrophe (a macOS screenshot, for example) no longer fails with "Couldn't save this file".
- X post cards show the post's author and text again: X's embed endpoint now refuses every request, so the apps fall back to X's oEmbed endpoint (no picture or author photo from it).
- X post links in Teams, Slack, Mattermost and kChat rooms show the post's author and text when the server sent no preview, as on Rocket.Chat.
- Teams: a group chat's call card Join, call button and ring now join the call natively, through Teams' media server, so its shared screens show; a Teams call the app cannot carry now says so with an Open in Teams button (in the browser) instead of loading Teams' web app in the call screen.
- Teams: a 1:1 call no longer hides the other side's shared screen when Teams' roster does not report it live.
- Teams: calls now keep their call leg alive, so they no longer end after about 45 minutes; video requests in group calls also go through Teams' signalling.
- Teams reactions show every Teams emoji as the emoji, including the military medal and other emoji Teams writes without a variation selector, instead of `:militarymedal:`. An emoji with no name of its own shows as itself, and an organization's own emoji by its name. Reacting sends the id Teams uses for the emoji, for example `cwl` for 😂, `cry` for 😢 and `yes-tone2` for 👍🏼.
- Editing a Teams message with a mention shows `@Name` instead of the person's id, and saving keeps it a Teams mention. Editing a Slack message keeps a mention of someone not yet named a mention.
- A Teams message blocked for its file type shows "sent a file Teams blocked: its file type is not permitted" with the file name instead of an empty "(edited)" message. Attaching a file type Teams blocks by default, such as `.exe` or `.msi`, is refused before sending.
- The Teams chat with yourself is back in the room list, under your name.
- WhatsApp calls run their relay link on a newer SCTP and DTLS stack, which fixes stalls on slightly lossy connections, the likely cause of calls losing their sound both ways after a few minutes, and loses fewer packets.
- Teams calls now wait for meeting admission and retry interrupted connections. Channel calls use the active call ID, and shared screens can resume after a network change.
- A video, audio or text file the server sends without a type, such as a Teams `annexe.mp4`, is recognised by its name and gets its player or preview instead of a bare file row.
- Pressing a section title of the room list no longer lights up a tall block with the title at its bottom.
- Editing a Slack message no longer has Slack re-parse its links and mentions.
- Choosing "Busy" on a Teams account sets Busy, not Do not disturb, so your official Teams apps keep notifying you.
- A Teams invitation that waits for the person to accept now shows in the chat, with who was invited.

## [0.31.0] - 2026-12-15

### Added

- Teams channel posts have their own cards and a separate subject field when composing or editing. Reply in thread is available on posts with no replies.
- Teams Activity above Threads shows reactions, mentions and replies from chat and channel notifications. The bell still opens local history.
- Teams meeting chats open from full invitation links in New conversation, including before the first post.
- Teams Notes follows Loop edits and saves after a pause. Rocket Vibe editors share cursor positions. Overlapping edits pause autosave.
- Paste image in the attachment menu stages a separate copy for each paste.
- Native calls offer microphone volume and limit loud peaks. WebRTC calls also offer noise suppression. Direct Teams and outgoing WhatsApp calls play ringback.
- iOS support for Vibez encryption, ZIP exports, Slack sign-in and Canvas, WhatsApp linking and voice notes, native voice and video calls, and direct call actions in notifications.
- On iOS, save documents and audio to Files, manage reminder alerts in notification settings and check for App Store releases. WhatsApp background refresh depends on when iOS wakes the app.

### Fixed

- Rocket.Chat now removes messages deleted on another device while you were offline, including in a chat with yourself. Pending sends stay in place.
- Starting a Teams group chat now reopens an existing unnamed chat when its current members exactly match your selection, even before anyone has sent a message.
- New Teams group chats now open when Teams returns the chat ID in a response header or directly in the response body.
- Teams sends bare HTTP and HTTPS addresses as clickable links. Editing a quoted reply preserves the original quote and its message link.
- Teams preserves underscores in addresses and separates mentions from the text that follows. Multi-word names stay available during completion.
- Teams shows pasted images inline, loads directory photos, keeps known presence on incomplete reports and opens quoted messages with their cached text.
- Teams removes stopped shares and handles rejected screen sharing. Reaction buttons show a pointer with a mouse.
- The server sidebar now shows the full provider logo on iOS, including WhatsApp.
- WhatsApp linking now hides expired QR codes and lets you request a fresh one without closing the sheet.

## [0.30.0] - 2026-12-10

### Added

- Teams: cards posted by Workflows, connectors and bots (alerts, build results) show as cards with their title, details, color and link buttons, instead of being hidden.
- Cards from integrations and bots show their icon beside the title: the logo of a Teams Workflows or Uptime Kuma alert, a Rocket.Chat or Mattermost attachment's `thumb_url`.

### Fixed

- Teams: a table in a message shows as a table, instead of its cells run together on one line.

## [0.29.2] - 2026-12-09

### Fixed

- A Teams chat no longer offers to reply in a thread, which only a team's channel has: the reply failed. Reply with a quote instead.
- Teams calls you place connect on networks that block UDP (offices, some Wi-Fi): the app now goes through Teams' relays as its web app does.
- Turning your camera on or sharing your screen in a Teams call reaches the other side: Teams refused the app's change of the call.
- A Teams call no longer loses its sound, then ends, after Teams refused a change of the call.

## [0.29.1] - 2026-12-08

### Fixed

- Teams shows new messages, notifications and incoming calls live again: since early December, Teams stopped sending live updates to the app, which now connects the way Teams' web app does.
- Teams shows your colleagues' status changes live again: Microsoft started refusing the app's presence subscription in early December.
- Teams chats no longer keep an old last message in the list, nor miss a new message's unread badge, when Teams' room list falls behind: the list now follows Teams' chat service.
- A new Teams chat you started shows the other person's name instead of their raw id (`8:orgid:…`).

## [0.29.0] - 2026-12-06

### Added

- Export chat, as in WhatsApp and in its text format, on every server: the whole conversation from its first message, with or without its media (zipped), shared from the room information or a direct message's profile. WhatsApp exports reach past what the app keeps by asking the phone for older messages; an export that cannot reach the start says why and is kept only as a partial file. A Vibez private room cannot be exported yet.
- Media and files for every conversation, as in WhatsApp: from the room information or the person's profile in a direct message, a grid of the pictures and videos and a list of the other files, opened like the same attachment in the conversation.
- On a WhatsApp account, tapping a person's chat header opens their profile with their photo, name, phone number and about text.
- Swipe a message to the right to reply to it, as in WhatsApp: the row follows the finger, a reply icon grows beside it, and released past the threshold the quote is armed in the composer. Works in rooms and threads on every server that offers quoted replies.
- On a Vibez server, administrators set the upload quota per account (in MiB or GiB) and the instance's e-mails per minute from a Limits card on the administration Dashboard.

### Security

- On a Vibez server, the pictures of image cards and of the sticker shelf now come through the server, as in the web app, instead of straight from the site that hosts them: that site no longer sees your address.

### Fixed

- Several photos or videos sent at once on WhatsApp (an album) are one line in the notification saying how many ("📷 3 photos"), as on the phone, instead of one line and one sound per picture; a burst of WhatsApp messages in one chat sounds once.
- A WhatsApp call you place no longer ends the moment the person answers, nor when one of their devices (WhatsApp on a computer, a phone already in a call) cannot take it while the others still ring.
- WhatsApp calls decode the standard Opus audio a phone can send instead of the usual codec: incoming audio no longer drops out in pieces, and a call whose phone switches to Opus (as it may once video or a screen share starts) is no longer silent both ways until it ends.
- WhatsApp (experimental): an account whose link already ended (the device removed from the phone) can now be signed out of instead of failing.
- On a Vibez server, a removed or changed profile photo or username no longer comes back for a moment when a live update read just before the change arrives after it.
- On a Vibez server, creating, joining or opening a room past the server's limits (too many rooms at once, too many rooms for an account) says so instead of a generic failure.
- An encrypted file whose posting was interrupted is no longer posted twice when the app retries it.
- Locking end-to-end encryption or signing out while the E2E password is being checked no longer stores the unlocked key again.
- Teams (experimental): a shared notes table with an absurd size no longer freezes the app; it is left unread.
- The Slack and kChat sign-in page only accepts its answer from the provider's own page.
- WhatsApp (experimental): saving the session from several tasks at once can no longer bring back an older state.
- WhatsApp (experimental): an attachment opened from two places at once is downloaded once, and two downloads no longer write into each other's file.
- A link on a web page or in another app can no longer open a call, the settings or any other screen of the app: only room links open it from outside, and answering a ringing call only works once, from the app's own ringing notification.
- A link the app refuses no longer leaves it on a wrong screen when it starts the app, and opening the app from the launcher starts on the conversation list.
- A reply typed in a notification is offered only in a room the app knows is not encrypted, and a retry after "Reply not sent" no longer posts the same reply twice when the first one did arrive.
- Signing out offline twice from the same server no longer forgets the first sign-out, and signing in again before it goes through no longer stops notifications on the new session.
- Slack (experimental): reading a canvas now gives up after the usual timeout, stops when the account closes, and refuses an oversized or redirected answer.
- Vibez: a device whose batch of invitation keys was lost before the server accepted it (expired, used, or made for an older device registration) publishes a fresh batch instead of staying uninvitable to encrypted rooms.
- Vibez: setting the clock back no longer blocks publishing invitation keys or approving a new device until the clock catches up.
- Vibez: setting the clock back no longer blocks creating or changing an encrypted room, or sending, receiving and reading its messages, until the clock catches up.
- Vibez: after the server asks to slow down, setting the clock back no longer keeps requests refused until the clock catches up, and setting it forward no longer skips the wait.
- Vibez: a recovery email asked too soon waits out the server's delay, at most five minutes, even when the clock was set back.
- Rocket.Chat: after the server asks to slow down, the phone waits the time the server asked for even when its clock is off from the server's.
- Update checks refused by GitHub resume after at most an hour, even with the phone's clock off or set back.

## [0.28.0] - 2026-11-29

### Added

- Calls inside the app (Rocket.Chat's Jitsi, kChat's kMeet, Mattermost's Calls plugin) show the others' cameras and shared screens, and send your camera and screen where the server takes them (Mattermost: a screen, and a camera when the plugin enables video).
- The call screen has a chat button: the call's room opens over it while the call goes on, and Back returns to the call.
- WhatsApp (experimental): 1:1 video calls ring and are answered inside the app, your camera off; during a 1:1 call you see the other person's camera and can send your camera or your screen. If they refuse the switch to video, a notice says so and your camera and screen sharing turn off. Group calls stay on the phone.
- Teams (experimental): calls run in the app show the other person's camera and shared screen, and send your camera and your screen.
- Teams (experimental): group calls and meetings run in the app show up to four people's cameras and a shared screen (not yet tried against Teams).
- Slack (experimental): huddles run in the app show the others' cameras and shared screens, and send your camera and your screen (not yet tried in a live huddle).
- Teams (experimental): in group calls and meetings run in the app, your camera and your screen go out as Teams' web client sends them (not yet tried against Teams).

## [0.27.0] - 2026-11-18

### Added

- Teams (experimental): calls in channels and meeting chats run in the app, audio only: the call button and a call card's Join join the call already running there, or the meeting, and a channel with no call starts one. Teams' page stays the fallback.
- Voice: speaking with the microphone off in a voice room shows a reminder that you are muted (nothing is sent).
- WhatsApp (experimental): calls ring in the app, and a 1:1 call is answered and placed inside it, audio only; video and group calls stay on the phone.
- Teams (experimental): an incoming call is answered inside the app, audio only, when Teams sends its offer with the ring; its page stays the fallback.
- Mattermost: calls through the server's Calls plugin run inside the app, audio only: the room's call button where the channel's calls are on, Join on the call card, and a direct message's call rings.
- Notes: Slack canvases keep bold, italic, strikethrough, code and links, and checklist items can be ticked; the whole formatting bar is available there.
- Notes: Teams task lists show assignees, due dates and buckets; single tasks can be added and removed, and a save can create a new table or task list.
- Teams (experimental): a call started in a chat runs inside the app, audio only, with no Microsoft sign-in in a web page; Teams' page stays the fallback. It stays up past the first half minute and holds and resumes when the other side does.
- Mattermost and kChat: a Threads view at the top of the room list gathers the threads you follow across your teams, with an unread badge, Followed and Unread tabs and "Mark all as read". Opening a thread marks it read and leaves its channel unread, and the thread screen's bell now works there too.
- Threads view: filter chips (All, Participated, Mentioned, Others) in the Followed and Unread tabs; a thread in a direct conversation counts as participated
- Slack (experimental): the Threads view reads Slack's own, with mark as read and following a thread; it refreshes on thread activity, on coming back to the app and every 30 seconds while on screen
- Vibez: the Threads view and following a thread, on a server that announces them
- Teams (experimental): the Threads view lists the channel threads from your Teams activity (replies to you, replies in threads you took part in, mentions), about three weeks back. Unread and "Mark all as read" are kept on the phone; Teams itself is not told.
- Slack (experimental): a huddle runs inside the app, audio only (who is there, who speaks, mute, deafen, hang up); the browser stays the fallback when the join fails.
- Notes: the editor has a formatting row (bold, italic, strikethrough, heading, link, code, quote, lists), and going back keeps an unsaved edit for when you reopen the notes. Slack canvases offer the block formats only, since they keep no inline formatting.
- Server rail: a server can be disabled with a long press on its tile: it stays on the rail, greyed and after the others, keeps its session and is no longer read in the background, until enabled again without signing in.
- Teams (experimental): "Seen" / "Seen by" under your latest message, from how far the others read the chat (Teams' read positions), read when the room opens and refreshed while it stays open.
- Teams (experimental): Reply quotes a message, as Teams does: the reply is sent with the quoted message's author, time and text.
- Teams (experimental): a chat's notes show and edit the page's real blocks: bullet and numbered lists, checklists with their ticks, quotes, code blocks, tables (cells, column titles, adding or removing rows and columns) and task lists (titles and ticks). A change made meanwhile in Teams keeps your draft. A new table or task list, or adding or removing a single task, is not done from here.
- Slack (experimental): a conversation's canvas can be edited in the app's Notes: the blocks you changed are written into the canvas itself, headings, lists, quotes and code included, and a change made meanwhile in Slack keeps your draft. Bold, italic and links are not shown or kept in a block you edit, and a checklist cannot be ticked.

### Fixed

- Teams (experimental): putting a call on hold and resuming it from Teams works; the hold went unanswered, so Teams dropped the call after about 15 seconds or left it on hold.
- Teams (experimental): new messages arrive live again, including those you send from Teams itself; Teams closed the live connection every few seconds, and messages sent before it came back showed only after a refresh.
- WhatsApp (experimental): chats read on the phone no longer show up as unread again in the app, which happened when the phone's read arrived ahead of its messages, mostly on reconnecting.
- Android: coming back to the app after leaving it with the keyboard open no longer leaves a keyboard-sized blank under the composer.
- Notes: a Slack canvas with formatting no longer shows raw HTML tags, and a Teams page just summarised by Teams no longer reads as an older version.
- Slack (experimental): a Giphy or Tenor GIF posted by an app or pasted as a link now shows and plays; a pasted image's preview no longer leaves a card reading "370x208px image", and cards show their links, mentions and colours.
- Mattermost and kChat: reading a channel no longer marks its threads as read.
- Native Jitsi and kMeet calls: being left alone in a call no longer ends it. The server ends a lone participant's media session after about 20 seconds; the app took that for the end of the call and the window closed. It now stays in the room and the sound comes back as soon as someone returns.
- Notes: saving after someone else changed them while you edited now always warns you and keeps your draft; a background refresh could let the save overwrite their change.
- Teams (experimental): opening a chat Teams keeps hidden, from a search or a profile, lists it again.
- Teams (experimental): a GIF sent from Teams' picker shows as an animated image with its link; the message was empty.
- Teams (experimental): a line break in a Teams message no longer adds two spaces at the start of the next line.
- Teams (experimental): people shown by their id ("8:orgid:…") in system messages, call cards, authors and reactions are named once their profile is read, the rows stored earlier included; someone adding themselves to a channel reads "joined the channel".
- Teams (experimental): your status no longer drops to offline while the app is connected: the app now counts as one of your devices, as Teams' own clients do. "Keep my status online" (on by default) is in Settings, account.
- Teams (experimental): a room's last message in the list no longer goes back to an older one when Teams' list lags behind a message just received.
- Teams (experimental): starting a conversation with someone could create a chat Teams never knew when the people search spelled their id in capitals; the first message now always reaches the right chat, also when the other person wrote first meanwhile.
- Native Jitsi and kMeet calls no longer just close: a call lost on the way shows "Reconnecting…" and joins again, keeping the microphone and sound choices; if it cannot, the screen stays and says why the call ended. A failure after the call had connected no longer switches to the web page.
- Teams (experimental): a new chat no longer starts with "X added X to the channel". Chat members are added "to the chat", people adding themselves when a chat is created and a one-to-one's members are not shown, as in Teams; "channel" stays for channels.
- Teams (experimental): a reaction's tooltip names the people who reacted instead of their Teams ids: unknown people are looked up before a page of messages is stored.
- Teams (experimental): formatting you type reaches Teams formatted: code blocks, inline code, bold, italic, strikethrough, headings, lists, quotes and links are sent as the HTML Teams renders; they arrived as plain text with the markdown signs.
- Teams (experimental): people's presence follows Teams live. It was read only when the account connected, so a colleague could stay "Busy" long after a call; the app now asks Teams to push their changes and reads them again every two minutes.
- Teams (experimental): a first message from someone you never talked to shows at once, in its new chat; it could take up to a minute or more to appear.
- Mattermost and kChat: scrolling up no longer stops while older history exists. A page holding only deleted posts ended the history, and after a restart paging could not start from an older message on screen; it now follows the server's own "older posts" answer and pages from the message shown.
- Teams (experimental): a chat's notes show their formatting (headings, bold, italic, strikethrough, links, lists) instead of plain text.
- Slack (experimental): a canvas no longer offers an edit Slack refuses: notes from Slack are read-only, since Slack accepts canvas changes only from its own clients.

### Changed

- Server rail: another server's dot turns red when it holds a mention or an unread direct message; plain unread keeps the usual colour.
- The app now looks for updates in the project's new home, `MarcDownHQ/rocket-vibe` on GitHub. Versions up to 0.26.1 no longer find in-app updates since the move: install this one by hand once.
- The native call screen now looks like the Vibez voice screen: a tile per person whose border lights while they speak, and the same control buttons.


## [0.26.1] - 2026-11-02

### Fixed

- Server rail: an account whose server has no icon of its own now shows its service's logo (Rocket.Chat, Mattermost, kChat, Slack, Microsoft Teams, WhatsApp) instead of RocketVibe's; only a Vibez server without an icon keeps RocketVibe's.

## [0.26.0] - 2026-11-02

### Added

- Rocket.Chat and kChat: a Jitsi Meet or kMeet call runs inside the app, audio only (who is in the call and who speaks, mute, deafen, hang up), instead of the meeting's web page; a call that cannot be joined this way opens the page as before.
- Teams (experimental): a chat's Notes tab shows its notes (the Loop page Teams keeps for the chat), rendered like messages, read-only; the chat shows when they were created.
- Slack (experimental): the Notes screen shows a conversation's canvas, rendered like messages, and edits it as markdown (saved over the version you read, created if the conversation has none).
- Vibez: a Notes screen in every room that is not encrypted, one markdown document its members read and anyone who may post edits, rendered like messages, saved against the version you read (a save made meanwhile keeps your text and says so).
- Teams (experimental): incoming calls ring, with the same prompt as other servers' calls. Decline declines it in Teams; Accept opens the conversation in the call screen, where Teams answers it once signed in there.
- Teams (experimental): start a group chat with two or more people from New conversation, and rename a group chat from its settings.
- Teams (experimental): react with any emoji Teams offers, not only the six classic ones.

### Fixed

- Teams (experimental): a topic change is named after the person who made it, not shown as the conversation's id ("19:…@thread.v2 changed the topic").
- Teams (experimental): every reaction Teams offers shows its emoji (🚀 rather than ":launch:"), skin tones included: the app now reads Microsoft's full list of Teams reaction ids.
- Mattermost and kChat: a reaction with a skin tone shows its emoji (👎🏼 rather than ":-1_medium_light_skin_tone:"), and one picked here is sent in Mattermost's own form.
- A server or account with no icon of its own, or whose icon cannot be read, shows the app's icon on the server rail instead of the host's initial.
- Teams (experimental): calls open in the app's call screen instead of Teams' app or the browser, and the call button in a chat starts a call with its people (it opened the conversation, and a started call's link was mangled on the way); a channel no longer offers one. The first call asks to sign in to Microsoft once.

## [0.25.1] - 2026-10-29

### Fixed

- WhatsApp (experimental): the reaction picker offers every emoji; it showed only those Rocket.Chat has a name for.
- Teams (experimental): an Office document shared in a conversation is downloaded by its own path rather than its viewer page, which could not be downloaded.

## [0.25.0] - 2026-10-28

### Added

- Teams (experimental): start a one-to-one chat from New conversation. People are searched across your organisation, as in Teams' own search box, and the chat opens at once; the first message sent creates it on Teams' side. Group chats cannot be started yet.

### Fixed

- Teams (experimental): the first message to someone you never wrote to is delivered; Teams refused it (404) because the chat did not exist yet, so the app now creates the chat first.
- Teams (experimental): channels still showing "1" while Teams shows nothing unread now read as Teams does: a channel hidden from its team's list is never unread, and one Teams flags unread with no message to read is read.
- Teams (experimental): a chat with one person and a bot is named after the person, not "Name, 28:…", and opens as their direct chat; a channel already named after its team reads "Tech - GED", not "Tech · Tech - GED".
- Teams (experimental): a mention shows the person's whole name ("@Marc-Etienne BARRUT", not "@Marc-Etienne" then "BARRUT"), a mention of me is highlighted, and a notification names the people mentioned.
- Teams (experimental): a reply quoting a message shows the quote as a quote card, its author and text apart, instead of the author glued to the text above stray spaces.
- Teams (experimental): reactions such as :loudlycrying: and :smilerobot: show their emoji (😭, 🤖) instead of their name.
- Rocket.Chat, Mattermost and kChat: `@name` and `#name` show as plain text when no such person or room exists, instead of as a mention or a room link. On Rocket.Chat only the people and rooms the server lists for the message stay links; on Mattermost and kChat a username the server does not know and any `#word` (Mattermost links rooms with `~`) stay text. Messages already stored keep their old look until the server sends them again.
- Slack (experimental): "New conversation" finds people and opens a direct conversation with one of them, or a group one with several; it only answered "Search failed".
- Teams (experimental): one-to-one, group and meeting chats missing from the list now show: chats are also read from Teams' own conversation list, page by page, the people in a one-to-one chat named from their profiles, and a chat Teams marks hidden shows again once it has a message. A Teams account no longer offers "New conversation", whose search could only fail.
- Teams (experimental): a channel post shows its subject as a bold title above its text, in the room and the room list, and shows "N replies" under it when it has replies, opening its thread; replies were kept out of the room with no way to reach them. Editing a post with a subject keeps the subject out of its text.
- Teams (experimental): a channel is named after its team too ("Tech · General") wherever it is not under its team's header, in Unread, Favorites and the room's header, so each team's General can be told apart. Channels Teams only shows in the team list (every team's General) are no longer listed as favorites.
- Teams (experimental): channels no longer stay unread for good. A channel never opened or hidden in Teams, or whose last activity is a membership or topic event, showed a "1" that opening it could not clear; opening a room now marks it read up to the last message Teams lists, even when nothing new arrived while the app was open, and its badge goes at once.


## [0.24.0] - 2026-10-25

### Added

- A long press on a link in a message offers to open it or copy its address, instead of the message's actions, whose Copy took the whole message.

### Changed

- Encrypted Vibez conversations respond several times faster, most of all in rooms with some history: the encryption engine no longer decrypts and re-verifies its whole saved state several times for each step of a send.
- WhatsApp (experimental): the WhatsApp engine is rewritten in Rust on whatsapp-rust, the same as the desktop's, in place of the Go engine on whatsmeow. Existing WhatsApp accounts must be linked again once: the new engine cannot read the old one's saved state. The linked device is named Rocket Vibe on the phone, and Settings > App > Open-source licences lists the Rust crates it is built from.

## [0.23.0] - 2026-10-24

### Added

- Microsoft Teams (experimental): images show in the conversation, both those pasted into a message and the preview of an image file.
- Microsoft Teams (experimental): send a file in a chat, not only a channel. Like the Teams app, it is stored in your OneDrive's Microsoft Teams Chat Files folder and shared with the chat's members, without an email.

## [0.22.0] - 2026-10-24

### Fixed
- Microsoft Teams: presence (who is online, away or busy, and setting your own status) now works against the live service, which needed a Microsoft sign-in token for the presence service rather than the chat token.

### Added
- Rename a channel from its information: on Rocket.Chat with the right to edit the room (its address changes with it), the display name on Mattermost and kChat, and the name on Slack and Microsoft Teams (experimental). An empty name is refused. On Slack, the room information (name, topic, purpose and member count) now opens too.
- Microsoft Teams (experimental): calls. A call started in a conversation shows as a call card with Join, and once over as the call's length; Join on a channel call opens the call itself, and the call button (or Join on a chat call) the conversation, in the Teams app (or the browser). The app does not carry a Teams call's audio or video itself.
- Microsoft Teams (experimental): send a file to a channel. It is stored in the channel's SharePoint folder, like the Teams app does, and shows as a downloadable file; no inline image preview yet, and a chat cannot receive files this way.
- Microsoft Teams (experimental): pin and unpin a channel message, see which messages are pinned, and list a room's pinned messages (among its latest 200) in the pinned panel, which shows no saved tab on Teams.
- Microsoft Teams (experimental): download a file shared in a conversation.
- Microsoft Teams (experimental): the room's member list, each person with their role (read-only; Teams offers no add, remove or role change here).
- Microsoft Teams (experimental): search a room's messages (through Microsoft Search); matches show their text, author and time and open the room. Teams' search index has no per-message id, so it cannot jump to the exact message.
- Microsoft Teams (experimental): a room information panel showing the conversation's name, kind and topic, and a profile card on tapping an author or a direct conversation showing their name, work email and whether the account is a bot. The room topic, the profile card and presence (who is online, away or busy) are all read from the live service.

## [0.21.0] - 2026-10-22

### Added

- Settings > Notifications warns when Android does not let the app show an incoming call over the lock screen (Android 14 and later can withdraw it), and its Allow opens the system setting.
- Microsoft Teams as an experimental server kind, behind the nine-activation unlock: sign in with a Microsoft device code (the app shows the code and opens Microsoft's page), then chats and channels with their unread state, history, live new messages, edits, reactions and deletions, and sending, editing, deleting, reacting, marking read, the typing indicator, channel thread replies and presence (who is online, away or busy; setting your own status).
- Group direct messages on Rocket.Chat, Mattermost and kChat accounts: in New conversation, tick several people (up to seven), remove one by tapping their chip, then Start.

### Fixed

- Mattermost and kChat: the first message of a conversation the app did not know yet (a group conversation someone else just started) counts once in the unread badge, not twice.
- Mattermost and kChat: a room no longer keeps 1 unread for good after someone joins, leaves, is added or is removed live; opening it clears it again.
- Mattermost and kChat: a direct or group conversation created elsewhere now shows in the list when its first message is your own, a conversation from past the list's limit comes back with a new message (the oldest one leaving), and on kChat a group conversation you are added to shows without waiting for a message.
- A profile photo with transparent parts (a kChat bot's logo) no longer shows the coloured tile and its initial through it.
- A bot account (kChat, Mattermost, Vibez, or a Rocket.Chat account with the bot role) no longer reads "Offline" on its profile: bots show no presence, and a kChat or Mattermost bot's direct conversation no longer carries a presence dot.
- Mattermost, kChat, Slack and Teams: the room list's preview follows an edit of the last message, and a deleted last message gives way to the one before it (or to nothing) instead of staying in the list. The room keeps its place. A Vibez room's preview no longer shows a thread reply.
- New conversation finds people on Mattermost and kChat accounts, where every search failed.
- Rocket.Chat (Jitsi) and kChat (kMeet) calls go on with the app in the background or the phone locked: the microphone, the camera and the sound no longer cut and the call no longer drops. An ongoing call notification shows the call and hangs up.
- The message bar's buttons line up, the polls, stickers and GIFs button reads "GIF" instead of a second smiley, and the formatting row no longer touches the bar.

### Removed

- The experimental Teams browser-import read preview and its developer browser helper, replaced by the Teams server kind.

## [0.20.0] - 2026-10-17

### Added

- A long press on a reaction under a message shows who reacted: a sheet with a tab per emoji and the people behind it, you first.
- Switching server reopens the room you last had open on that server, unless a link or a notification opens another one.
- Tables written with pipes (`| a | b |`), as Mattermost and Slack integrations post them, show as a grid that scrolls sideways when it is too wide.
- Mattermost and kChat: a link to another post shows that post as a quote under the message, with its files and its author's name, as the official apps do.
- Mattermost and kChat: a reminder the server posts ("Hi there, here's your reminder about this message…") reads in the app's language.
- A post from a Mattermost or kChat incoming webhook, or a Rocket.Chat message sent under an alias, shows under its own name and picture, with the BOT badge for an integration or a bot account (kChat's Euria too), and is grouped apart from its poster's own messages.
- Mattermost and kChat: the buttons of integration cards are drawn and work, in the room and in a post only you can see (kChat's Delete and View reminders): the integration's answer shows as a note only you see or opens its page, and a refusal says "This action failed".
- Mattermost and kChat: the menus of integration cards work too: a tap opens a sheet with the integration's choices, or people or channels searched as you type, and the choice goes to the integration, which answers like a button.

### Changed

- A private room shows a lock on its coloured tile, so it no longer looks like a public channel, which keeps `#`. Encrypted rooms keep their grey lock.
- Mattermost and kChat: a mention shows the person's name under the account's name format, as the official apps do, instead of the username, also for someone the app had not met yet.
- Integration cards (kChat's Euria requests, Mattermost bots) show their text above the card, and their titles, texts and field values formatted: emoji, links, bold.
- Mattermost and kChat: a post only you can see (a command's answer, kChat's confirmation of a reminder) now shows its cards too, and a reminder's confirmation reads in the app's language with its due time instead of the server's English.
- kChat signs in with one button, in a sign-in page inside the app; the personal API token field is gone.
- Experimental Slack accounts sign in with one button, in a sign-in page inside the app, with no browser helper or pasted session; several workspaces are offered to choose from.

### Fixed

- Signing out of one server opens another server you are still signed in to, rather than the server choice with no way back.
- The sign-in page forgets the previous server type's error when you switch type.

## [0.19.0] - 2026-10-15

### Added

- Experimental Slack accounts: behind the experimental unlock (activate the login icon nine times), Slack is a server kind; pair with the browser helper or paste a session, and the account is saved with its conversations, unread counts, history and threads like any other server's. New messages, edits, deletions, reactions, reads and typing arrive live, and you can send messages and thread replies, edit, delete, react and mark read. Slack's emoji, skin tones, custom emoji and status emoji show as in Slack, and a huddle appears as a call card; joining one, or starting one from the call button, opens it in Slack in your browser. Custom emoji whose names have accented letters show too. Images, videos, voice messages and files sent in Slack show in the conversation. You can also send files, search a conversation, pin and save messages (Slack's "saved for later" are your starred messages), and see and set presence.

- An experimental Teams browser-import preview under the same nine-activation unlock as Slack: one-use public-key pairing, native conversation/history views and session-expiry checks. A separate development browser helper is required; real Teams sign-in remains unverified, and persistent accounts, sync and sending are still pending.

### Changed

- WhatsApp is now offered only behind the experimental unlock (activate the login icon nine times), like Slack. The experimental panel no longer has a Slack preview: Slack is a server kind of the login page.

## [0.18.1] - 2026-10-14

### Fixed

- Text messages send again on kChat accounts. Since 0.14.0 every one of them failed ("Failed, retry"), while pictures and files still went out.

## [0.18.0] - 2026-10-14

### Added

- A link to a post on X (Twitter) shows as a card like the post: the author's name, handle and photo, the text, and its picture or video image, as the server collected them. A tap opens the post in the X app or the browser. Rocket.Chat servers collect nothing from X, so on a Rocket.Chat account the app reads the post from X itself (only there).

## [0.17.0] - 2026-10-14

### Changed

- The RocketVibe server is now called Vibez: the server choice at sign-in, labels and messages say Vibez. Saved accounts on such a server must be added again. This version needs Vibez 0.7.0 or later: older RocketVibe servers are no longer recognised, and encrypted rooms from before the rename no longer open.

## [0.16.0] - 2026-10-13

### Added

- Create a channel or a private group on Rocket.Chat accounts: "Create a room" in the room list, with a name and the Private switch. The new room opens at once, and a refused name says why (already taken, or not accepted by the server).
- Activity: a bell in the home header lists the messages that mention you, replies in your threads and your messages others reacted to, newest first, from the messages already on the phone, with the rooms that have unread mentions above them. A tap opens the message, or its thread.

### Changed

- The app's own sounds (incoming call ringtone, ringback, voice session cues) play 30 % quieter.

## [0.15.0] - 2026-10-13

### Added

- Experimental WhatsApp accounts on Android: choose WhatsApp among the server types to link a personal account with a code typed in WhatsApp (or a QR for another phone). Its chats, names, profile photos, messages, reactions, edits, deletions and unread counts appear like any account; photos, videos, voice notes and documents show in the timeline and can be sent, voice notes recorded in the app arriving as real WhatsApp voice notes; you can reply quoting a message, react, edit, delete and read, and see who is typing (and be seen); New conversation finds your contacts, groups or any WhatsApp number; files show while they send. Settings > App lists the open-source licences of the WhatsApp engine. New messages notify with Reply and Mark as read, and "Receive in the background" (notification settings) keeps the account connected with the app closed, under a permanent notification.

### Fixed

- Keep incoming calls visible until Accept or Decline. Tapping outside or pressing Back cannot dismiss the call, including the Android lock-screen prompt; remote cancellation, expiry and account teardown still close it.

## [0.14.0] - 2026-10-12

### Added

- RocketVibe administrators can create, share, list and revoke account invitation codes.
- RocketVibe servers accept a verified email address in place of the username at sign-in.
- Setting up an authenticator on a RocketVibe account shows a QR code of the setup link to scan, next to the key for manual entry, and an "Open in authenticator app" action that hands the link to an authenticator on the same phone.

### Fixed

- The RocketVibe Security settings keep showing the account's status after a change that needed a fresh identity confirmation. The unfinished change (email address, authenticator, backup codes, email codes) appears with Continue and Cancel and completes once the identity is confirmed; "Try again" only appears after a failure.
- Verifying an email address already linked to another RocketVibe account says so instead of showing a generic failure.
- The sign-in field reads "Username" when redeeming a recovery code or an invitation, which take a username only.
- Scope Mattermost and kChat searches to the current channel, direct conversation or group before the server's result limit, so busy teams no longer hide older room matches.
- Mattermost and kChat protected media now belongs to its account and live session. Logout and account switching remove media credentials and cached copies, and late downloads cannot restore them.
- Typing /giphy opens a compact GIF grid immediately. Search updates as you type in both the command and sharing-menu pickers; choosing a GIF highlights it, and Enter or the shared Send button sends it. Search changes discard old selections and stale responses, and cancellation preserves the draft.
- Isolate account databases with a SHA-256 identity, preserve unambiguous legacy drafts and pending sends during upgrade, and reconcile existing reminders with the new identity.
- Commit optimistic messages and their outbox entries together, so a failed queue write leaves no orphaned message.
- Keep Rocket.Chat, Mattermost and kChat HTTP deadlines and cancellation active until the response body finishes.
- Recover Mattermost and kChat sends by a persistent operation marker. Ambiguous legacy matches remain visible for manual retry instead of silently discarding a new identical message.
- Fold room-list sections (unread, favorites, rooms, direct messages, sidebar categories) per account instead of across every server. Each signed-in account starts from the folds shared before, once, and signing out drops the account's folds.

## [0.13.0] - 2026-10-11

### Added

- Quick polls, game-night RSVP cards, private sticker shelves and ephemeral voice reactions on RocketVibe servers in unencrypted rooms.
- A GIF search and selection picker for /giphy, preserving the draft on cancel and supporting thread replies. RocketVibe needs server GIPHY configuration; installed clients also support Rocket.Chat commands.preview.


## [0.12.0] - 2026-10-11

### Added

- Android can check GitHub for a newer mobile APK from Settings > App, show an optional update notice, download with progress and SHA-256 verification, and install through Android confirmation while retaining app data. Update checks and installation recovery work independently of chat accounts.
- "Remind me" in a message's actions, on every server: in 1 hour, in 3 hours, tomorrow at 09:00, or a day and time you pick, up to a year ahead. At that time a notification shows the room, the author and the start of the message, even with the app closed, and opens the message (its thread for a reply). The reminder is kept on the phone only; when Android would deliver it late (exact alarms off, the default from Android 14), the app explains it once and offers "Alarms and reminders", and the Reminders list keeps an Allow banner until it is granted; "Cancel reminder" on the message, or the Reminders list in Settings, removes it, and signing out removes the account's reminders.
- A Read-only switch in the room settings of a Rocket.Chat room (with the right to edit it), saved only when switched; the composer follows the new state. On a RocketVibe server, the room information's member list can now remove a member (confirmed) and add one by username, a member's name opens their profile, and the list reloads after a role change or a membership change.
- A call started in a direct conversation on Rocket.Chat or kChat rings: the incoming call
  card with the ringtone, Accept opens the call, Decline tells the server, a tap outside
  only silences it. On Rocket.Chat the push rings it over the lock screen on Android
  (Accept and Decline in the notification) and as a time-sensitive alert on iOS; kChat
  sends no push to this app, so it rings while the app runs.

### Fixed

- On Rocket.Chat, owners and moderators can still write in a read-only room: the composer stays open for whoever the server lets post there.
- Native Android builds explicitly compile Expo's generated package list so a clean or cached build cannot launch with its modules missing.

## [0.11.0] - 2026-10-11

### Added

- On RocketVibe servers, "Send later" (the chevron beside send, or a long press on send) schedules the typed text: in 1 hour, tomorrow at 08:00, or a day and time you pick, up to 30 days ahead; in a thread it schedules a reply. The server sends it even if the app is closed. A "N scheduled" chip above the composer lists the room's scheduled messages, to cancel one, or to remove one that could not be sent and see why. Not offered in end-to-end encrypted rooms.
- On a RocketVibe account in do not disturb, an incoming call shows in the open app without ringing.
- On RocketVibe servers, read receipts: under your latest message, "Seen" in a direct conversation, "Seen by" and up to three names (then how many others) in a group, updated live. Settings > My account has a "Share read receipts" switch under Privacy; turned off, others no longer see how far you read and you no longer see how far they did.
- The home header can hide or show the server bar directly. A bottom account bar offers my activity from the avatar through a compact native sheet, shows its presence badge and keeps Settings within reach.

- On RocketVibe servers, Settings > Notifications offers "Do not disturb": mute notifications for 1 hour or until 08:00, or set daily quiet hours (22:00 to 08:00 by default, in the phone's time zone). Messages still arrive; push notifications and call rings stop meanwhile.
- A filter field at the top of the room list narrows it to the rooms whose name matches, accents and case aside, best matches first, as the desktop's Ctrl+K switcher ranks them.
- On Rocket.Chat servers, a button in the room header lists the room's threads, all of them or only the ones you follow, latest reply first; a bell on each thread and in the thread's header follows or unfollows it.
- On Rocket.Chat servers, a long press on a room in the list marks it as unread, or as read when it has unread messages.
- On Rocket.Chat servers, the room's information sheet chooses the room's own notifications: default, all messages, mentions or nothing, applied to push and desktop alike.
- The room list shows the time of each room's last message (the hour today, the weekday this week, the date beyond), and the unread badge reads `@n` in pink when you are mentioned, as on the desktop.
- Mentions of you, `@all` and `@here` stand out on a pink tint, as on the desktop.
- Email addresses in messages open the mail app.
- A line break typed in a list item continues the list (`- `, `* `, `1. `), and one on an empty item ends it, as on the desktop.
- A video call card offers "Meeting information": the meeting's link without your personal token, to copy or open in the browser.
- On Rocket.Chat servers, "Forward" in a message's actions sends it, as a quote, to another room you pick.
- A search button in the room list searches messages across every room, among those already on the device, newest first; a result opens the room at the message.
- On Rocket.Chat servers, a thread reply can also be sent to the room ("Also send to the room" above the thread composer).
- On Rocket.Chat servers, the room information sheet shares an invite link to a channel or group (for owners, moderators and admins), valid 7 days, in the server's own address.
- On Rocket.Chat servers, discussions: their card in the parent room opens them (joining a public one), and "Start a discussion" on a message or "New discussion" in the room information creates one.
- A formatting row ("Aa" beside the emoji button): bold, italic, strike, link, code, code block, quote and lists, around the selection, as on the desktop.
- On Rocket.Chat servers, the room information sheet lists the room's members (owners and moderators first, searchable), each opening its profile; a long press makes or removes a moderator or an owner, or removes someone from the room, as your rights allow.
- On Rocket.Chat servers, those allowed to edit a room change its topic, description and announcement from its information sheet.
- My profile can remove my photo (Rocket.Chat and RocketVibe), after a confirmation.

### Changed

- The interface draws its icons with the desktop's monochrome GNOME Adwaita icons, tinted by the theme, instead of colour emoji that looked different on every phone: buttons, headers, menus, settings, administration, voice controls, attachments and file types.
- Screen readers say what those icons alone show: an encrypted room, a voice participant's muted microphone, sound, camera or shared screen, the state of checkboxes.
- The composer is laid out like the desktop's: a single outlined field holding attach, emoji and microphone, lit cyan while typing, and a round send button that stays in place, dimmed while there is nothing to send, and turns into stop while recording.

### Fixed

- On Mattermost and kChat, a thread's "N replies" moves as soon as someone answers, not at the next catch-up.
- On Mattermost and kChat, search in a channel asks the server for that channel's matches only, so a busy team no longer leaves it empty.
- On Mattermost and kChat, a star set or removed in another client shows at once, and a starred message no longer loses its star when it is edited or reacted to.
- On Mattermost and kChat, a muted channel no longer turns bold nor rises into Unread for ordinary messages; a mention still shows its badge.
- On Mattermost and kChat, a room that changed more than a thousand times while the app was away reloads its newest messages instead of keeping a history with holes.
- On Mattermost and kChat, a message whose send answer was lost (a network drop) is looked for before it goes out again, instead of posting it twice once the server has forgotten it.
- On Mattermost and kChat, a message sent again while the server is still saving the first attempt stays "sending" until it shows, instead of turning "not sent".

- Quote cards show emoji as glyphs instead of their `:shortcodes:`.
- The room list previews a reply by its own words and a forwarded message as "↪ Quoted message", no longer by the raw quote link.

- A message the server refused no longer goes out again on every send: it waits for "Retry", so a few refused messages can no longer use up Rocket.Chat's 10 requests a minute and hold back the next message.
- A message sent while the server restarts behind its proxy (a 5xx answer) stays queued instead of showing "not sent".
- Signing out of a RocketVibe server, or switching accounts from it, now forgets that account's names, profile cards, call status and badge, as signing out of Rocket.Chat already did.
- Private quotes and source previews now use the latest verified message edit.
- Keep device-invitation controls available to a room member before MLS admission, while preserving server refusals for an already accepted group.

## [0.10.0] - 2026-10-09

### Added

- The server bar shows each server's own icon when it has one, and administrators set or remove it from the Dashboard (Rocket.Chat and RocketVibe).
- Server administration: administrators add custom emoji (name, aliases, image) and delete them, on Rocket.Chat and RocketVibe servers.
- Settings > Accounts can hide the server bar, giving its width to the conversation list; switching and adding a server stay on that page.

### Fixed

- Rocket.Chat: people are named the way the server says (`UI_Use_Real_Name`): usernames by default, real names when the server shows them, in notifications too, which showed real names while the app showed usernames. Search shows a channel's display name like the list.

## [0.9.1] - 2026-10-09

### Fixed

- RocketVibe workflow messages retain their BOT identity through live author-profile updates when connected to the updated native server.

## [0.9.0] - 2026-10-09

### Added

- A pill over the top of a room, "N new messages since HH:MM", while the first unread
  message is above the view; a tap scrolls to it.
- Bots on a RocketVibe server: a "My bots" settings page lists your bot accounts, creates
  one (when the administrator allows it), edits its description and scopes (each explained,
  with the API routes it opens), creates keys shown once with a ready-to-copy `curl` example,
  revokes keys, renames the bot, sets or removes its photo and deletes a bot. A "BOT" badge marks bots in messages, profiles (with their
  owner) and room members; the administration dashboard has the "Users can create bots"
  switch, and its Users list marks RocketVibe bots and no longer offers making a bot an
  administrator. A room with a bot member cannot be encrypted, and the app says so.
- Workflows on a RocketVibe server: a "Workflows" settings page lists your automations
  (trigger in words, on or off, last run and its error) and edits them: a name, the bot
  they act through, a trigger (a slash command, a schedule by hour, day or week in your
  time zone, someone joining a room, a reaction in a room (any emoji or one), a message
  containing some text, or a webhook whose URL is shown once; the room triggers fire for
  people only, never for a bot), and steps to
  add, reorder and remove (send a message, wait, call an HTTP service, ask a form), with
  the variables each text may use one tap away. Save, test now (a command is tried by
  typing it), turn off, delete and the last 50 runs. A form a workflow posts shows as a card in the room; its recipient, or any
  member, answers it in a native sheet, and the card then says who answered. A form field
  can ask for a person, among a list picked in the editor or any member of the room, and
  a choice or a person field can take several answers, ticked as checkboxes. Workflow
  commands appear in the composer's command list of the rooms where they are offered.

- Mattermost servers: sign in with your username and password (and your MFA code), then
  read and write as on Rocket.Chat: rooms, unread counts and mentions, live messages,
  threads, files, reactions, edits, deletions, pins, saved messages, search in a room,
  room information and profiles, who is typing and presence. Push is not available on
  these servers yet.
- kChat (Infomaniak): choose kChat, no address to type, then sign in with your
  Infomaniak account in the browser or paste an Infomaniak API token, and pick your
  kChat server when the account has several.
- Mattermost and kChat: the server's custom emoji show in messages, reactions, the picker
  and completion.
- kChat: a room read in another kChat app is marked read here at once.
- Mattermost and kChat: people show under your account's name setting (first and last
  name by default on kChat), with their status emoji; conversations you closed in kChat
  stay hidden, and only as many direct messages as your account asks are listed. Both
  settings are in My account, shared with kChat's own apps. Integrations' cards show.
- kChat: start a kMeet call from a room and join one from its card, as with Rocket.Chat's
  calls.
- Mattermost and kChat: the room list follows your sidebar, with your own categories as
  sections in your order and your favourites; favouriting a room from its information
  updates the server's sidebar too.
- The login screen's server type picker offers Mattermost and kChat; in automatic mode
  a Mattermost server and a kChat address are recognised on their own.
### Fixed

- Settings pages keep the field being typed in above the keyboard instead of leaving it
  hidden under it.

## [0.8.0] - 2026-10-08

### Added

- React with any emoji: the message sheet offers the 5 emoji you react with most on this
  account (counted on the phone only), then "+" opens the emoji picker, the server's custom
  emoji included (standard emoji only in a private RocketVibe conversation). On Rocket.Chat a
  reaction goes out under a name the server accepts, and the picker hides the emoji it
  refuses.
- Server administration for administrators, from the settings or a long press on the open
  server's tile: a dashboard (version and whether a newer release exists, uptime, database,
  users, rooms, messages, uploads, open reports), the moderation of reported messages and
  accounts (reasons, dismiss, delete the message, deactivate), every room, discussions and
  teams included, and every account with its actions (admin right, activation, deletion).
  On Rocket.Chat and RocketVibe.
- Rocket.Chat administration: the dashboard opens on the server's last computed figures,
  dated, and a refresh asks for new ones; a figure the account may not read shows as
  unknown instead of failing the dashboard. Deactivating or deleting the last owner of rooms
  asks again, naming the rooms that will be deleted and those whose owner changes; deleting
  says that the person's direct messages go too. A reported message the administrator
  cannot reach offers Rocket.Chat's own deletion of all that author's reported messages,
  explicitly. A message from an encrypted room reads "Encrypted message".
- Report a message from its sheet, or a user from their profile, with a reason the
  administrators read.
- RocketVibe: a deleted account's messages stay, signed "Deleted user".
- Settings show the app's version, in the new App category.

### Changed

- Settings are grouped in categories (My account, Notifications, Language, Encryption,
  Security, Devices, Accounts, App), each on its own page and shown only when it has
  something for the account; Sign out sits at the bottom of the list.
- A tap outside a dialog, or Back, closes it like Cancel, never running its confirming
  action.
- A tap outside the incoming call prompt, or Back, ignores the call: the prompt hides and
  the ringing stops, but the call is not declined.

### Fixed

- Closing the message sheet before its action finished no longer leaves the room as well.

## [0.7.0] - 2026-10-07

### Added

- Voice on a RocketVibe server, Discord style: voice channels you enter with a tap and
  can also write in, and a call in any room from the header's call button. A voice
  screen shows a card per person, lit up while they speak, with microphone, sound,
  speaker and leave controls and the chat one tap away; the people connected appear
  under each room of the list, and a "Voice connected" panel stays at its foot. The
  call keeps going in the background, with an ongoing call notification to mute or leave.
- Calling someone in a direct message rings them, with an original ringtone: a full
  screen incoming call, even locked, to accept or decline. A missed, declined or
  finished call shows its outcome in the conversation, and calling back is one tap.
- "Create a room" on a RocketVibe server, voice channels included.
- An owner can turn a room into a voice channel, or back, from its information's edit form.
- In a voice session, turn your camera on (off by default) and share your screen: one
  screen at a time in a room, a new share replacing the current one. The shared screen
  takes most of the screen, with everyone in a column at its right. The shared screen
  carries its apps' sound (media, games), never the voice chat.
- Voice options beside the microphone: where the sound goes, the input volume with a live
  level meter, the output volume, noise removal (RNNoise, on by default), deafen and the
  screen share's quality.
- A long press on someone in a voice session sets their volume (up to 200 %) or mutes them
  for you only; the choice is remembered.
- The people of a voice session fill the screen as large tiles, and a whisper now lights
  up its tile.
- Tap a shared screen to watch it full screen.
- A direct call ends for you too when the other person hangs up, and you are taken back to
  the conversation when it ends.
- The noise remover also closes your microphone between words, so typing no longer goes
  through.
- Calling again from a direct conversation where you were left alone in the call rings the
  other person once more.
- Voice in encrypted rooms, end-to-end encrypted: the server relays sound it cannot
  hear, under a key only the room's devices share, renewed when its members change.
- Slash commands on a RocketVibe server: /topic, /invite, /kick, /leave, /join,
  /msg and /status run on the server; /me, /shrug, /tableflip, /unflip,
  /lennyface and /gimme are written by the app, so they also work in encrypted
  rooms (on Rocket.Chat too).
- Typing "/" lists every command in a panel that narrows as you type; tap one to
  complete it.
- A server rail down the home screen's left edge: a button per signed-in server to
  switch in one tap, "+" to add one, and a dot on a server with unread messages
  (checked every minute while the app is open).
- The sign-in screen offers the server type under the address: automatic (the default),
  Rocket.Chat or RocketVibe. A forced type is probed alone, for a server whose proxy hides
  what the automatic detection looks for.
- A Rocket.Chat server whose reverse proxy refuses `/.well-known/` (a 403, as on
  chat.barrut.me) is found again: only a positive RocketVibe answer stops the Rocket.Chat
  probe; it used to report "no Rocket.Chat reachable at this address".
- RocketVibe entries concern the native RocketVibe server provider. Rocket.Chat accounts keep
  all their features, and both providers' accounts live side by side in the existing account
  switcher. Native capabilities not implemented yet (production E2EE, among others) stay
  disabled.
- Everything about RocketVibe end-to-end encryption (E2EE) in the entries without a
  "RocketVibe:" prefix near the end of this list is experimental. Production E2EE stays
  disabled, and the panels sit behind the experimental E2EE capabilities.
- Connection to Rocket.Chat and RocketVibe servers in the same screens: room list, search for
  people and DMs, Markdown, text, history and persistent drafts. Sessions stay in the Keystore;
  SQLite keeps messages, cursors and the send queue.
- RocketVibe: the journal resumes after an interruption, sends are replayed with the same
  identifier, and a room's local data is purged when you leave it. A change of server identity
  or generation asks you to sign in again.
- RocketVibe: sign-up on invitation in the existing sign-in screen. Resuming after a lost
  response keeps the same account, and the flow checks the server's identity and generation
  before saving the session.
- RocketVibe: two-factor authentication in the existing form, with an authenticator app (TOTP)
  or a backup code. An interrupted validation resumes from secure storage without consuming a
  second code or touching another account.
- RocketVibe: password recovery with an operator code in the existing sign-in. Your identity
  and conversations are kept, old sessions are revoked, a lost confirmation can be resumed, and
  encryption keys are preserved.
- RocketVibe: a password recovery code can be requested by e-mail in the existing form, with the
  original request resumed from secure storage and the retry delay kept. Clearing the form is
  explicit, and signing in after a reset keeps the installed factors.
- RocketVibe: sessions are renewed before they expire. The saved intent resumes after a lost
  response, and signing in again keeps the account's drafts and outbox.
- RocketVibe: connected devices in the existing settings, with names, activity and expiry
  dates, and revocation after a recent sign-in. Alerts kept from a former account cannot act on
  the new one.
- RocketVibe: server capabilities are checked at every reconnection and limited to the features
  the app supports. Provider diagnostics carry a request identifier.
- RocketVibe: the server's delay is respected after a `429`, without losing the account or
  reconnecting too early. Resuming was tested after a real cursor expiry, with the draft and the
  offline send kept.

- RocketVibe: TOTP setup, private backup codes, replacement and deactivation in the existing
  settings. Interrupted operations resume from secure storage, and codes stay recoverable until
  you confirm them.
- RocketVibe: private e-mail address in the existing settings, with a verification code,
  delivery status and resume from secure storage after an interruption. The typed code stays
  transient, and an old verification never replaces the next one.
- RocketVibe: e-mail codes for sign-in and identity confirmation in the existing screens, with
  explicit delivery and the same candidate resumed from secure storage after a lost response.
  Resends keep the same code and expiry, and the typed code only lives in memory.
- RocketVibe: e-mail codes can be enabled and removed in the existing settings, with a
  confirmation tied to the contact and the factors shown, the receipt resumed from secure
  storage and the shared backup codes presented. Another installed factor is kept, and the
  address must be released from the profile before it is replaced or removed.
- RocketVibe: a profile protected by e-mail only shows as active and can regenerate its shared
  backup codes without SMTP. Requesting or resuming an identity confirmation code clears the
  previous input.
- RocketVibe: the e-mail contact can be removed after confirmation, with the original intent
  resumed from secure storage and a private receipt until you tap Done. A delayed cancellation
  keeps the next contact, and the flow still works without SMTP.
- RocketVibe: a rejected address can be dismissed explicitly before a new entry, without
  blocking the form or erasing the contact already verified.
- RocketVibe: identity confirmation on the current device before a sensitive action, without a
  new session. Typed passwords and codes stay transient, and callbacks from an old screen or
  account cannot start an action.

- RocketVibe: room information shows the topic, description, announcement, member count and
  read-only state from the active provider. It refreshes after a change and hides its data once
  you leave the room. Long texts scroll in the sheet.
- RocketVibe: settings, paginated member list, roles and leaving a room in the existing room
  sheet, according to your current permissions. Interrupted commands resume from their original
  receipt, and a rejected form is kept until you reread it or clear it. The last owner must pass
  the role on before leaving.
- RocketVibe: search and membership for public rooms in the existing screen. An interrupted
  creation keeps its identity in SQLite so it can be retried after reconnecting or restarting
  without creating a second room.
- RocketVibe: the composer follows your effective permissions after a settings or role change.
  Owners and moderators can write in a read-only room, and members see the existing message. An
  old response restores no permission after you leave or after a new room version.
- RocketVibe: favorites in the existing room sheet. Only the confirmed preference changes the
  room's ranking. A pending request shows Resume, and a refusal allows an explicit clear.
  Rocket.Chat keeps its official action through the active provider.
- RocketVibe: confirmed unread and mention badges, and the existing new-messages bar with the
  position captured when you open the room. Read timers use a confirmed message that is really
  visible in the list for the open membership, not just the last cached message. A burst does not
  push the timer back, and going to the background or closing saves what was already seen.
  Badges stay confirmed offline, and the bar remains after acknowledgement.
- RocketVibe: reads and favorites resume from SQLite after an interruption. The observed
  message is kept and the original favorite receipt is recovered, without restoring an old
  preference.
- RocketVibe: presence in DMs and typing in the existing composers, expiring after an outage and
  stopping when the app is suspended. @here mentions target the members present when you send.
- RocketVibe: search in a room's messages through the native provider, in the existing screen.
  Results are temporary, permissions are checked, and Enter reruns the search. Rocket.Chat
  search uses its own provider.
- RocketVibe: system lines for room creations, members and settings changes in the existing
  rows, in French or English, without creating unread counts or message actions on these events.

- RocketVibe: confirmed native messages are rendered by the existing components from a typed
  document shared with the desktop app. The composer's bold, italic and strikethrough
  conventions are kept. Code, quotes, link labels and escaped mentions never become active
  mentions, and Markdown images stay literal until native files arrive.
- RocketVibe: edit and delete in the existing action sheet, according to server permissions.
  Intents and revisions are kept in SQLite and resume after an interruption, and the text of a
  rejected edit stays recoverable when you reopen it. A concurrent conflict is shown without
  overwriting the new text.
- RocketVibe: edits and deletions in the existing screens, with an edit marker, local erasure,
  and revisions that stop a late history from restoring the text. A reset replaces the
  confirmed history while keeping the drafts and send queue of rooms you can still access.
- RocketVibe: editing a native reply keeps its quote references, even if the source was deleted
  or you lost access to it. The saved intent keeps the same content across an outage and a
  restart. An old edit without captured content keeps its draft and asks you to submit again.
- RocketVibe: reactions in the existing action sheet and pills. Emoji aliases are deduplicated,
  and SQLite intents resume after a lost response or restart without changing message order.
- RocketVibe: public pins and personal stars in the existing actions and lists. Intents resume
  after a restart, and stars stay private and keep their state when the message is updated.
- RocketVibe: sends resume after a temporary failure or a lost response, even when the socket
  stays connected. Retries keep the SQLite identity, respect `Retry-After`, and stop when the
  account is suspended or signed out.
- RocketVibe: sends resume automatically after permissions are revalidated, without marking the
  persistent intent as permanently refused.
- RocketVibe: native threads in the existing screen, with a reply counter, quotes in a thread, a
  separate draft and a reply that survives an outage. Reading a thread leaves the others unread.
  Deleting its root keeps the draft and blocks new replies.
- RocketVibe: native quotes in the existing Reply action, banner and composer, including
  without added text. References go to the durable queue, and a rejected selection keeps the
  words you typed. An unavailable source shows an explicit label and its private preview is
  erased.
- RocketVibe: quotes can be nested two levels deep in the existing cards. Each source keeps its
  own permissions, and removing a child source erases its private text without hiding the parent
  that is still accessible, even after a restart.
- RocketVibe: quotes feed the existing cards from a cache that separates references from allowed
  excerpts. Edits, deletions and access removals at the source update the quotes in other
  rooms, and older replies do not restore a deleted excerpt. The SQLite migration is additive,
  and native text is kept even if it looks like an old Rocket.Chat prefix.
- RocketVibe: quotes keep the source message's files, with a protected thumbnail for images and
  a compact summary for documents, voice messages and videos. Removal from the source room or
  deletion of the message removes access to them.
- RocketVibe: file upload with progress, resume after a restart and cancellation from the
  existing controls. Native images, voice messages, videos and documents go through a verified
  private cache and the current players. Streaming from disk requires rebuilding the app with
  the new native module.
- RocketVibe: custom server emojis appear in the existing pickers, completion, messages and
  reactions. Protected images are removed after a catalog update or an account change.
- RocketVibe: integration cards show author, title, text, color and fields in the current
  message rows, for Rocket.Chat and RocketVibe. Native cards follow room permissions and message
  search.
- RocketVibe: link previews for articles, images and videos use the existing cards, with private
  thumbnails tied to the message and to room access. The viewer keeps zoom and saving to the
  gallery, and an edit, an access removal or an account change removes the pixels from memory.
  The native server enables them when an object volume is configured.

- RocketVibe: edit your profile, status and photo in "My profile", with the language
  synchronized with native preferences. A save whose confirmation was lost resumes after a
  restart without overwriting a more recent change. Rejected forms stay recoverable, and a
  username change can ask for the existing identity confirmation. The verified address is
  changed from the security section of the settings.
- RocketVibe: user profiles in the existing sheet, from an author or a mention, with native
  username, name, bio and photo. Identity changes also update messages and DM avatars. Protected
  photos go through the provider and a bounded memory cache purged on account change, and
  preloading refuses responses from the account you left.
- RocketVibe: calls are wired to the room and profile buttons, the call card and the existing
  Jitsi screen. An interrupted attempt resumes the same call on the next tap, even after a
  restart, and account or membership changes and late responses are controlled. The Rocket.Chat
  flow stays available. Media qualification on Jitsi and on a phone is still open.
- RocketVibe: native links per instance and epoch, with proxy paths kept and the registered
  account checked before an explicit switch. The existing menus can copy a message link, and
  notifications also point to the message or thread, with authorized resolution and
  highlighting in the current screens.
- RocketVibe on Android: FCM registrations tied to the RocketVibe account, content fetched
  through a private session, conversation notifications and idempotent deferred replies. Links
  and notification removal respect the instance and account. The Rocket.Chat flow stays
  available. Firebase and phone qualification is still open.

- Crypto vault on Android: a local Kotlin and Rust Expo module tied to the existing provider's
  session lifecycle. Keys and checkpoints stay in the private engine, and small platform records
  are wrapped by a non-exportable Android Keystore key and excluded from automatic backups.
- The vault opens without implicit creation and initializes locally on request. Copied, removed
  or corrupted vaults are refused, and it closes for good after suspension or an account or HTTP
  device change. The Android system lock is held until the real write ends, even after the view
  closes.
- The Gradle build is reproducible for ARM64 and x86-64, with generated Kotlin bindings and an
  instrumentation test on the real Keystore. This storage base does not yet enable pairing,
  groups or the mobile E2EE composer.
- Encrypted pairing on Android: the existing settings use the Rust identity ceremony shared with
  the desktop app. It covers explicit creation, fingerprint comparison on another device,
  preview, a separate approval and manual transfer of the public codes.
- The original registration is kept in the vault before any HTTP call. A lost response resumes
  by reading the receipt without a second submission, and a device or account change, closing
  or a signed revocation refuse late actions. The flow was tested through the Kotlin bindings
  and the real Android Keystore on an emulator. Full groups, mobile conversations and the full
  flow in the installed app still need qualification.
- Encrypted groups on Android: room information and a DM contact's sheet use the same Rust
  engine as the desktop app. They cover publishing invitation keys, creation, adds, removals and
  rotation, membership and re-admission, and received transitions.
- A preview of the recipients and fingerprints comes before a separate confirmation. Consents
  and originals stay in Rust, a lost response is resumed by receipt without a second
  submission, and an abandonment is kept before it is sent to the server.
- The view is tied to the room membership, the projection and the current HTTP device. A new
  submission revalidates the right to send, and an accepted decision stays recoverable read-only.
  Wiring the conversations and the full GUI qualification are still open.
- Contacts' identities: the existing user sheet lets you explicitly view the encrypted identity,
  with a first contact pinned but not verified, fingerprint comparison, and replacement of a
  changed root while keeping the old fingerprint.
- An opaque preview comes before a separate confirmation of the devices. Pins and consents stay
  in the Rust vault. A learned signed revocation stays blocking after reopening and after a
  server omission, and an account or device change or closing prevents a late action. The sheet
  scrolls when available so the actions stay reachable.
- Encrypted conversations on Android: reading and sending text in the existing list and
  composer, with history kept in the Rust vault and the exact order of the private journal.
- Separate private drafts per thread and membership, saved on each keystroke with no network
  request and no write to the ordinary tables. Suspension, sign-out and a membership change
  close the view and hide its content.
- A lost response resumes the original intent by receipt, an abandonment is durable, and the
  abandoned document is restored into an empty draft.
- Times are local observations, and the history is what the vault retained. Actions, search,
  archives and private files are not wired yet.
- Encrypted threads: open and reply in the existing thread screen, with the root and replies
  from the private journal, exact order and a draft separate from the room. A send can be
  resumed or abandoned and its draft restored in the same vault. Leaving the screen or
  suspending the app closes the view and removes the clear text.
- Counters show the replies kept on this device. A root missing from the vault leaves the
  available replies readable and blocks a new send. Full archives are still to come.
- Encrypted quotes: the existing reply menu and banner quote a retained private message,
  including a thread reply. A quote alone can be sent, and only its identifier and revision
  enter the MLS document, with no copy of the excerpt.
- Cards are resolved in the vault, with access checked for each room, two levels and cycle
  cutting. An unavailable source loses its excerpt, and leaving the screen or suspending the
  app also erases the composer preview. A resume keeps the original ciphertext after a lost
  response or a reopening.
- Android can quote an encrypted message in an ordinary room, from the same actions and the same
  composer. Sending keeps only the reference, the server checks the device's history access, and
  no excerpt is provided. Cards and the banner read the allowed sources from the native vault
  into a volatile projection. A removal, a membership change, closing or suspension erase the
  private words, which are never copied to SQLite.
- Existing private cards also read plain sources from their cache, checking the membership and
  the room's unencrypted status. An edit or a removal refreshes the excerpt, and neither an old
  membership nor the ordinary rows of a room that became encrypted can restore it. Encrypted
  descendants are rebuilt in the volatile view, without copying their words to SQLite.
- Reply in another conversation: the existing action sheet offers a destination among the joined
  conversations where sending is allowed, with local search. Private and plain sources can be
  quoted into the allowed ordinary or encrypted destinations, and the composer stays that of the
  chosen room.
- Protected sending accepts plain and private references in the same MLS document. Scope,
  membership, private membership and revision are reread before preparation, and the original
  packet stays recoverable after a lost response. Previews are rechecked when returning to the
  composer and erased when it closes.
- Local encrypted history: conversations read already verified documents from the local archive
  once the warm cache is forgotten, covering older pages, thread roots and counters, and the
  last page after reopening. A removed membership hides its projection. Settled messages
  leave the warm cache and, once settled, the operation registry by themselves, so
  conversations keep receiving past 64 and 8,192 messages and quotes can pick sources from
  the whole verified history. Portable history recovery
  remains open.
- Identity recovery: the existing settings prepare an encrypted copy of the identity and
  temporarily show its code. Publishing requires confirming that the code was kept outside the
  app, and resuming or abandoning keep the original intent after a lost response or a restart.
- A new device can verify its code, then recover the identity with its own keys. Sensitive
  fields are erased when closing or going to the background. This flow does not restore history
  yet.
- Device removal: the existing settings list the other encrypted devices and offer review,
  explicit confirmation and resume of the signed removal, asking for a recent sign-in check
  when needed. The proof and the original request stay in the vault. A lost response, a view
  change or an omission from the directory does not restore the device, and a resume reads the
  receipt before any original send. Conversations must still refresh their recipients, and
  installed qualification and history recovery remain open.
- Device renewal: the existing settings show the certificate expiry and let you request its
  renewal, including after expiry, keeping the same root, incarnation, signing key and vault
  selection. Explicit approval and registration resume their original operation after an
  interruption. The authenticated directory keeps the owner's expired certificates to allow
  this, while correspondents see the valid ones.
- The existing room controls report the renewed certificate from the verified MLS leaf. An
  explicit update and a journal resume gate new sends. The Rust bridge exercises two devices and
  the reception of the renewed commit. Installed qualification is still open.
- The room controls explicitly offer "Replace and reinvite" for a renewed peer. This choice
  pairs the removal of the old device with its addition using a fresh package, and a removal
  alone does not reinvite it. A stale certificate in the view or an unapproved device refuses
  the preparation. The new membership removes the old message cache, and historical archive
  recovery and installed qualification remain open.
- Encrypted history from your other devices, in the existing encryption settings: a new
  device asks for it and shows a fingerprint; another device of the account lists the request,
  shows the rooms and message counts to share, and shares after you compare the fingerprint.
  The new device then imports it page by page and the server copy is deleted. Scrolling past
  the device's own oldest message then continues into the recovered messages, with the time
  the sharing device received them.
- History backup with its own code (`rvh1-…`, separate from the identity code), in the same
  settings: enabling shows the code and publishes once it is saved, other devices join with
  the code, devices holding it upload their encrypted history as messages arrive, and a new
  device restores it with the code alone, even with no other device left. A device approved
  through a history share receives the key with it.
- Edit and delete your own encrypted messages from the message's long-press sheet, in rooms
  and threads. The change is encrypted like a message: other members see the new text with an
  "edited" mark, or the message disappears. Until the server accepts it, the message shows the
  change as pending, with retry and cancel.
- React to encrypted messages from the long-press sheet or the reaction chips, in rooms and
  threads; the server never learns the emoji. Search in an encrypted room runs on the device
  over its private history, recovered history included, and finds edited messages by their
  new text; nothing is sent to the server.
- Send and open files in encrypted rooms: each file is encrypted on the phone before upload,
  its key travels only inside the encrypted message, and the server stores an object it cannot
  read. Images, audio and video show inline as in other rooms; files open, save and share.
- The key that seals this device's encrypted data is renewed every 30 days, and on request
  from the encryption settings, which show when it was last renewed. The old key is
  destroyed, so an old copy of the data can no longer be opened; expired publication keys
  are destroyed along the way.
- Hand control of the account to another of your devices while sharing history with it:
  "Share and hand over control" gives it the account's root key, so it can approve and
  withdraw devices too. The choice is explicit and cannot be taken back.

### Removed

- Jitsi video calls on a RocketVibe server: its rooms call through voice. Rocket.Chat
  calls are unchanged.

### Changed

- The encryption settings no longer warn that device enrollment is experimental:
  native end-to-end encryption is on by default on RocketVibe servers.

## [0.6.0] - 2026-10-06

### Changed

- Tapping a search result now opens the room at that message. A pinned, starred or searched
  message older than what the room has loaded shows the conversation around it, whatever its
  age, instead of "Message not found in recent history". Scrolling reads on in both
  directions; the button at the bottom, or sending a message, comes back to the latest
  messages.

- The app moves its local data, settings and notification links to new internal names on
  the first launch after the update. You stay signed in, with your messages, language,
  collapsed sections and unsent messages; notifications already on screen still open and
  still take replies.

### Fixed

- RocketVibe: confirming an encrypted group review (creation, update, admission) no longer
  fails now and then with "Operation unavailable" while the room is open.
- RocketVibe: an encrypted group update received after the room was read is no longer
  offered for a review that could only fail with "Operation unavailable": reading the room applies it.
- RocketVibe: an open encrypted room refreshes about four times faster: a refresh no longer
  re-checks the device over the network before each of its steps, nor re-reads the same
  directories and member devices several times.
- RocketVibe: an encrypted room stays on screen under its action sheets and while a photo or a
  file is being picked: it no longer empties and reloads for seconds, a picked attachment is
  no longer lost, and an edit, a quote or a reaction no longer fails because the room closed
  under it. The room still closes as soon as it is left.
- RocketVibe: attachments staged in an encrypted room are sent with their caption; the caption
  alone went out and the attachments stayed behind.
- RocketVibe: a quote of an encrypted message, and the "Replying to" banner, name its author
  instead of showing an id.
- Encrypted images keep their proportions; they were cropped into a square.
- The download progress bar of an image, a video or a file shows again.
- Deleting a message asks for confirmation first, as on desktop.
- Files, photos and voice messages can be sent in a thread, encrypted RocketVibe threads
  included; the thread shows their progress and a Retry on failure.
- RocketVibe: a voice message or an audio file in an encrypted room plays: its decrypted copy
  was deleted at each refresh of the room, before the player opened it.
- The send button dims while an encrypted message is being sent, and the composer says it is
  updating the encrypted messages instead of "This channel is read-only".
- RocketVibe: after a member's role or rights change in an encrypted room, the encrypted
  group offers to replace that member's device, the update the group needs before anyone
  can write again.
- RocketVibe: when a member of an encrypted group is not trusted yet, the room information
  says so and what to do (pin their identity and approve their device in their profile)
  instead of a generic "Operation unavailable". The group review names members instead of
  showing their account ids.
- RocketVibe: signed-in devices and the encryption settings load when the settings open
  right after launch; they used to say "Devices could not be managed" until refreshed.
- Avatar tiles take their colour from the person or room again; every tile had the same
  one.
- The room information and profile sheets scroll when their content is taller than the
  screen: the end of a long section, such as the confirmation of an encrypted group
  review, used to sit below the screen, out of reach.
- RocketVibe: an encryption action no longer fails because the open room is reading its
  messages at the same moment; it waits for that read to finish.
- In a RocketVibe private room not yet encrypted, the room info offers the encrypted group
  as on desktop: a member prepares this device for invitations, and the owner creates the
  group. A phone used to be able to join only a group created without it.
- RocketVibe: an obsolete edit keeps the words you typed and reports a conflict, even if the
  cache already received the new version of the message.
- RocketVibe: the cache detects a removal followed by a rejoin even after a missed event and a
  new snapshot, and purges the earlier private history, drafts and intents. A role change keeps
  the current membership's intents, and the first membership witness also purges the intents of
  older caches that had none.
- RocketVibe: open composers and forms start empty on a new membership. Late saves and sends
  from the old composer can no longer overwrite a new draft or requeue the old text, and a role
  change keeps the current draft. A late read callback cannot cross a removal followed by a
  rejoin.

## [0.5.0] - 2026-10-03

### Added

- Slash commands: a `/` at the start of a message suggests the server commands you can run
  in the room, with their parameters and what they do; sending runs it, in the thread when
  you are in one. The server's reply (a room not found, `/help`) shows above the input,
  visible to you alone. A rejected command comes back into the input.

### Fixed

- A long press on a link or a mention opens the message actions, as anywhere else in the
  message; it used to open nothing.

## [0.4.0] - 2026-09-30

### Added

- A Favorites section in the room list, after Unread, for the rooms marked as favorite on
  the server (as in the official client); a room's info screen adds it there or removes it.

### Fixed

- The last-message preview in the room list showed markdown syntax (code delimiters,
  asterisks, link brackets): it now reads as plain text.

## [0.3.1] - 2026-09-29

### Fixed

- Attachments prepared in a room but not yet sent were lost when switching rooms: they now
  wait until you come back.

## [0.3.0] - 2026-09-29

### Added

- Encrypted room: once unlocked, you write in it as anywhere else. The message goes out
  encrypted (mentions still notify); while locked, it waits for the unlock instead of failing.
  You can also edit your messages and reply in a thread there.
- Encrypted room: photos, sounds and videos sent encrypted are displayed (decrypted on the
  device, up to 25 MB), and any encrypted file can be shared or saved in the clear.
  You can also attach files there: they go out encrypted, name and caption included.

### Fixed

- An encrypted room created by an old web client (AES-128 room key) is readable again once
  unlocked, instead of showing only "chiffrés, non pris en charge" ("encrypted, not
  supported") messages.

## [0.2.0] - 2026-09-29

### Added

- Room list: tapping a section title (Unread, Channels, Direct messages) collapses or
  expands it; collapsed, it shows its number of conversations, and the state is kept from
  one launch to the next.
- Room: once scrolled more than a screen up the history, a round button at the bottom right
  brings you back to the latest messages in one gesture.
- Messages: pin and unpin, add to and remove from favorites, from a message's actions. A 📌
  button in the room header opens its pinned messages and your favorites; tapping one scrolls
  the conversation back to it and highlights it, loading older history if needed.
- Composer: attachments wait to be sent as chips (thumbnail or icon, name, format and size,
  ✕ to remove); you can attach several at once, preview them with a tap, and the typed text
  goes out as the first one's caption.

### Changed

- A file the server rejects (size, type) is rejected as soon as it is attached, no longer at
  send time.

### Fixed

- A message's actions follow your actual rights on the server: no more "Épingler" ("Pin")
  without the permission, and a moderator can edit or delete other people's messages.
- A sent file keeps its original name; a copy made by the picker went out under a random
  cache name.
- Sharing to the app while it was not running does open the share screen, on the first try;
  and a share is no longer replayed on every later opening of the app.

## [0.1.0] - 2026-09-27

First published version: Android, for Rocket.Chat 8 or later.

### Added

- Password login with two-factor authentication (TOTP, email, password), session kept in
  secure storage.
- Offline first: one SQLite database per server and per account, which the UI observes;
  REST to act, DDP to listen, automatic reconnection and catch-up.
- Room list by activity, in sections (unread, channels, direct messages), with presence,
  previews, unread badges, and search for people and rooms.
- Message list: native markdown, emojis (custom ones included), mentions, quotes, threads,
  reactions, pinning, editing and deletion, per-room drafts.
- Two-step file upload (photos, downscaled videos, documents, voice messages), with
  progress, resume and cancel.
- Built-in audio and video playback, link previews, and YouTube / Dailymotion / Vimeo cards.
- Typing indicator, "new messages" bar, search within a room.
- FCM push notifications with hidden content, fetched on receipt; reply from the
  notification; room opened by a `rocketvibe://` link.
- Reading end-to-end encrypted rooms after unlocking.
- Jitsi video calls.
- Sharing from other apps to a room.
- Profiles, room info, my profile (status, photo, information).
- Interface in French and English.

[Unreleased]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.34.0...HEAD
[0.34.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.33.0...mobile-v0.34.0
[0.33.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.32.0...mobile-v0.33.0
[0.32.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.31.0...mobile-v0.32.0
[0.31.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.30.0...mobile-v0.31.0
[0.30.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.29.2...mobile-v0.30.0
[0.29.2]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.29.1...mobile-v0.29.2
[0.29.1]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.29.0...mobile-v0.29.1
[0.29.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.28.0...mobile-v0.29.0
[0.28.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.27.0...mobile-v0.28.0
[0.27.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.26.1...mobile-v0.27.0
[0.26.1]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.26.0...mobile-v0.26.1
[0.26.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.25.1...mobile-v0.26.0
[0.25.1]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.25.0...mobile-v0.25.1
[0.25.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.24.0...mobile-v0.25.0
[0.24.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.23.0...mobile-v0.24.0
[0.23.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.22.0...mobile-v0.23.0
[0.22.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.21.0...mobile-v0.22.0
[0.21.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.20.0...mobile-v0.21.0
[0.20.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.19.0...mobile-v0.20.0
[0.19.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.18.1...mobile-v0.19.0
[0.18.1]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.18.0...mobile-v0.18.1
[0.18.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.17.0...mobile-v0.18.0
[0.17.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.16.0...mobile-v0.17.0
[0.16.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.15.0...mobile-v0.16.0
[0.15.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.14.0...mobile-v0.15.0
[0.14.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.13.0...mobile-v0.14.0
[0.13.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.12.0...mobile-v0.13.0
[0.12.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.11.0...mobile-v0.12.0
[0.11.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.10.0...mobile-v0.11.0
[0.10.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.9.1...mobile-v0.10.0
[0.9.1]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.9.0...mobile-v0.9.1
[0.9.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.8.0...mobile-v0.9.0
[0.8.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.7.0...mobile-v0.8.0
[0.7.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.6.0...mobile-v0.7.0
[0.6.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.5.0...mobile-v0.6.0
[0.5.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.4.0...mobile-v0.5.0
[0.4.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.3.1...mobile-v0.4.0
[0.3.1]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.3.0...mobile-v0.3.1
[0.3.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.2.0...mobile-v0.3.0
[0.2.0]: https://github.com/MarcDownHQ/rocket-vibe/compare/mobile-v0.1.0...mobile-v0.2.0
[0.1.0]: https://github.com/MarcDownHQ/rocket-vibe/releases/tag/mobile-v0.1.0
