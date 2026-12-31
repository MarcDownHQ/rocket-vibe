# Mobile transport

How the mobile app talks to the server: a listen-only DDP client, a defensive REST client, a reconnection driver with backoff, and a connection sequence (connection setup) that orders the two transports so nothing falls between them. All of it is pure TypeScript with injected sockets, clocks and `fetch`, so it is tested under Node against real HTTP servers rather than mocks.

The server-side contract these modules rely on is in [rocket-chat.md](rocket-chat.md); what the data does once it lands is in [../features/offline-and-sync.md](../features/offline-and-sync.md).

## Who owns what

| Module | Role |
|---|---|
| `apps/mobile/lib/ddp.ts` | `ClientDdp`: WebSocket, DDP handshake, `login`, ref-counted subscriptions, silence watchdog and liveness probe |
| `apps/mobile/lib/rest.ts` | `RestClient`: timeouts, 429 retries, one network retry, envelope checks, 2FA, token-rejected hook |
| `apps/mobile/lib/reconnect.ts` | `Reconnector`: exponential backoff with jitter, idempotent trigger, suspend / resume |
| `apps/mobile/lib/connectionSetup.ts` | `setUpConnection`: runs the stream and the REST catch-up in the order that leaves no gap |
| `apps/mobile/lib/deferredLogout.ts` | `finishPendingLogouts`: replays a logout the network interrupted |
| `apps/mobile/ui/sync.tsx` | `SyncProvider`: wires all of the above to the session, `AppState` and the database |
| `apps/mobile/ui/session.tsx` | session lifecycle, resume validation, revocation on a rejected token |
| `apps/mobile/ui/uploadProbe.ts` | a hook that probes the socket right after an upload ends |

The Rocket.Chat driver (`apps/mobile/providers/rocketchat/index.ts`) builds the `ClientDdp` on `<baseUrl with ws/wss>/websocket` and declares which streams to subscribe; `ui/sync.tsx` drives it without naming Rocket.Chat.

## DDP client (`lib/ddp.ts`)

States (`DdpState`): `closed`, `connecting` (negotiating), `connected` (handshake done, `login` pending), `authenticated` (logged in). `connect(authToken)` opens the socket, sends `connect` (version `1`), waits for `connected`, then calls `login` with `{resume: authToken}`, the REST token. Every wait (handshake, `login`, `sub`, probe) has a 10 s timeout (`timeoutMs`).

**Subscriptions are desired state, not wire state.** `subscribe(name, key)` is synchronous and works in any state: it records the intent in `wanted` (keyed `name|key`) and returns a release function. On every successful authentication the client replays all desired subscriptions, so the first connection and every reconnection use the same path. Entries are reference-counted: two screens observing the same room produce one `sub` on the wire (duplicates would make the server send every event twice). A `sub` in flight is shared (`inFlight`); one released while negotiating gets its `unsub` as soon as `ready` arrives. A `nosub` leaves the entry desired, retried at the next login. `reset()` forgets everything, used only at logout.

**`armedSubscriptions()`** resolves when every desired subscription has been answered (`ready`, `nosub`, or the socket died). It never rejects. It is the exact signal that the stream now covers: a REST read started after it cannot miss anything.

**Server pings and `error` frames.** The client answers the server's `ping` with `pong` (echoing the `id`), or the server drops the socket. A `msg: 'error'` frame (an out-of-sequence message, such as a `ping` before `connect`) carries `offendingMessage.id`; the client rejects that one wait instead of letting it hang until its timeout. Only `changed` frames become events (`{collection, eventKey, args}`); a listener that throws does not stop the others.

**Liveness.** A socket can die without `onclose` ever firing: the server's FIN leaves the OS socket in CLOSE-WAIT and nothing reaches JS. This was reproduced on the emulator after an attachment upload, with four sockets in CLOSE-WAIT and no message received afterwards. Rocket.Chat 8.5 pings every 30 s (first ping 15 s after `connected`), so the watchdog (every 15 s) treats 45 s of silence as a lost ping and sends its own `ping`; only a missing `pong` closes the socket. `checkAlive()` refuses to probe during negotiation (a ping before `connect` gets `Must connect first`, never a pong) but does probe in `connected`, which pongs.

**Teardown.** `cleanUp()` is idempotent (a socket dying during `login` reaches it twice), detaches the old socket's handlers, rejects every pending wait and the in-flight handshake at once, forgets wire ids but keeps desired subscriptions, and fires `onLoss` only if the close was not voluntary. Each socket's handlers check `this.ws === ws`, because a closed socket's `onclose` often arrives after a new one opened.

## REST client (`lib/rest.ts`)

`RestClient` imports nothing from React Native. Headers: `X-Auth-Token` / `X-User-Id` unless the call is `anonymous`, plus `x-2fa-code` / `x-2fa-method` when a 2FA code is supplied.

- **Timeout 15 s** for every call, including response-body consumption and caller cancellation after headers. `/api/info` is included (`outsideApiV1` drops the `api/v1/` prefix without escaping the timeout). Mattermost/kChat's client applies the same lifetime to JSON and multipart responses. Once headers have arrived, a body failure is never a transport replay, including when `networkReplay` was requested.
- **429**: up to three retries, sleeping until `x-ratelimit-reset` (measured against the response's `Date`, `responseNow` in `lib/monotonic.ts`, the device clock only without it) plus 250 ms (exponential otherwise) plus up to 500 ms jitter, capped at 30 s. The sleep listens to the caller's `AbortSignal`, so cancelling does not wait out the backoff.
- **Network failure** (no HTTP response): `RestError` with `status: 0`. Only callers that set `networkReplay` (idempotent writes: profile, status) get one replay after 400 ms; it covers OkHttp reusing a dead keep-alive connection after idle time. `chat.sendMessage` never sets it, its dedup lives in the outbox.
- **Body**: read as text first, so an HTML page with a 200 is "non-JSON", not "unreachable". An empty 200 body is success (`logout`). 2FA is detected in both forms (`error` or `errorType` = `totp-required`) and raised as `TwoFactorError`.
- **Errors** carry `understoodResponse`, true only when the body has the Rocket.Chat envelope.

**Session death.** `isTokenRejected(e)` is the only predicate allowed to log the user out: status 401, not a 2FA challenge, envelope understood. When it holds on a non-anonymous call, `RestClient` calls `onTokenRejected(sentToken)` with the token captured before the request left. `ui/session.tsx` (`revoke`) ignores it if that token is no longer current, re-reads the stored session in case a new login wrote a fresh token under the same key, then erases the session traces and returns to the login screen, without calling `logout` (the token is already dead). This covers every call in the app (catch-up, `chat.syncMessages`, sends, presence) without touching call sites; before it, a token revoked elsewhere left the app looking like it had a network problem forever. Session resume at startup (`resumeSession`) is anonymous because the token travels in the body, so it applies `isTokenRejected` itself; any other failure keeps the session.

## Reconnection driver (`lib/reconnect.ts`)

`Reconnector` wraps one `connect` function (the whole connection setup). Delays: 0 for the first attempt, then 1 s, 2 s, 4 s... capped at 30 s, with "equal jitter" (half fixed, half random) so clients cut by the same incident do not retry together.

- `trigger()` is idempotent: a no-op if an attempt is scheduled; if one is in flight, the request is remembered and replayed when it ends. Without that, a socket lost during an otherwise successful attempt would be swallowed.
- A failed attempt increments the backoff and re-triggers; a success resets it.
- `suspend()` (background) disarms the scheduled timer and blocks any re-trigger; `resume()` (foreground) lifts the block and resets the backoff, so the user's return costs no wait. `stop()` (logout, unmount) is final.

Each attempt owns an abort signal. Suspending, stopping, replacing or failing the attempt aborts its remaining reads. Rocket.Chat passes the signal to `rooms.get`, `subscriptions.get` and `me`, including each 429 wait. An interrupted attempt adds no backoff on resume. If Android has already backgrounded the app during database setup, the driver starts suspended. See [the sync lifetime decision](../decisions/DEC-20261231-89e7ae-mobile-rocket-chat-sync-lifetime.md).

### Vibez discovery on resume

`NativeChat.connect()` waits for queued socket commits and checks the generation before starting discovery. Its initial discovery GET and the identity checks after snapshots share a generation's abort signal. Suspend, refresh and stop invalidate that generation and abort its discovery reads, freeing the single reconnect slot. The next attempt gets a fresh signal. The generation checks still discard a late reply. If the network returns a response despite cancellation, `NativeTransport.discover()` checks the signal before caching snapshot paging support. This keeps the next snapshot on the route selected by the current connection. A live discovery retains its 15 s timeout. Credential renewal, outbox writes and discovery outside connection setup are unaffected.

Run `node scripts/bench-vibez-discovery.mjs` from `apps/mobile`. To compare with an older checkout, save the same script outside the tree and run `node --input-type=module < /tmp/bench-vibez-discovery.mjs` from each checkout's `apps/mobile/scripts`. The script uses production `NativeChat`, `Reconnector` and `NativeTransport.discover` with mocked fetch, storage, account, catch-up, ticket and socket. Each dropped discovery gets no reply. The script suspends 1.1 s into each drop and resumes at 1.5 s. A healthy attempt costs five simulated round trips with real timers.

One warmed Node 26.14.0 run measured elapsed milliseconds from the final resume to online. These are synthetic timings, excluding device and server work.

| Round trip | Drops | 00c48c835 | With cancellation |
|---|---:|---:|---:|
| 10 ms | 0 | 52 | 53 |
| 200 ms | 0 | 1,005 | 1,005 |
| 200 ms | 1 | 14,517 | 1,012 |
| 200 ms | 3 | 14,527 | 1,005 |

Across all three drops, elapsed time from launch to online fell from 46,046 ms to 5,510 ms. Both runs made four attempts.

## Connection setup (`lib/connectionSetup.ts`)

The order of the two transports decides what can be lost. A REST read evaluated before the subscriptions are armed can miss what the server publishes in between, and it has already advanced the cursors, so nothing asks again. `setUpConnection` therefore does two reads:

1. **Immediately**, without waiting for the socket: what the user sees. Sequencing it behind DDP once cost 17 s (up to two minutes) between returning to the app and seeing an already-posted message.
2. **After `armedSubscriptions()`**: the read that guarantees. It waits for the server's `ready`, never for a delay.

The second read is skipped when the stream was already authenticated at the start (the first read then started after arming). The `then` callback (outbox flush, presence, one-per-session work) runs once after the first read. A stream failure is surfaced only at the end, so the backoff still applies but the user got their messages first. `isDiscarded` stops everything once the session is gone.

In `ui/sync.tsx`, `openStream` connects only if the socket is `closed`: after a REST-only failure the socket is still authenticated and `connect` would throw "already connected".

## Lifecycle wiring (`ui/sync.tsx`)

- Startup: database opened and migrated, then state `ready` so the UI shows SQLite at once, even offline. The initial streams are declared before any connection; the first connection setup goes through the same `Reconnector`, so an offline launch retries on its own.
- `onLoss` invalidates presence (it lives only on the stream) and triggers the driver.
- **Background**: `suspend()` then `ddp.close()` (voluntary, so no reconnection), presence invalidated. Android would kill the socket anyway under Doze, and each reconnection in background would cost a rate-limited catch-up. Desired subscriptions survive. A call signalled over the socket (Teams, WhatsApp) keeps it open meanwhile, reconnection included (`lib/callLink.ts`): see [native calls](native-calls.md#teams-calls-placed-from-a-chat-audio-2026-11-06).
- **Foreground**: `resume()`, a liveness probe if the socket still claims to be open, then `trigger()`.
- **After any upload** (attachment or avatar, same transport `ui/transportUpload.ts`), `reportUploadEnd()` probes the socket at once instead of waiting 45 s for the watchdog.
- Each successful connection setup bumps `generation`, which screens use as "the connection held since then" (see [../features/offline-and-sync.md](../features/offline-and-sync.md)).
- Unmount (logout, server switch): stop the driver first, then close and reset DDP, release hot rooms, purge every module-level store.

## Interrupted logout (`lib/deferredLogout.ts`)

Logging out is two server calls: `DELETE push.token` then `POST logout`, in that order since `logout` kills the token the delete needs. Offline, both fail silently and the server keeps pushing to a device with no account. `ui/session.tsx` queues the entry (base URL, uid, auth token, FCM token) in secure storage (`addPendingLogout` in `lib/sessionStore.ts`), and `finishPendingLogouts` replays it at the next start. Entries are keyed by base URL AND auth token (`queueLogout` / `dequeueLogout`): a second interrupted logout from the same server is appended, never replaces the first session's still-live token, and every read-modify-write of the list runs in one serial chain (`transactionSession` on the queue's key). The list keeps its shape, so entries from earlier builds (one per server) replay as they are. The entry is removed (by its token) when both calls succeed, or when the server rejects the token (nothing left to kill); a network failure keeps it. A 404 on `push.token` counts as done. When a live session registers the device's FCM token with a server (`ui/sync.tsx`), `forgetQueuedPushToken` clears that token from the server's queued entries (their `logout` stays), and the replay reads its entry again just before the `DELETE`, so an old logout never unregisters the push of the session now open. Keeping a live auth token is deliberate: it is the only way to kill it.

## Footguns

- Do not call `ddp.connect` on a non-closed client; check `state === 'closed'`.
- Do not hand-roll a delay to "wait for the stream": use `armedSubscriptions()`.
- Do not test `status === 401` to log out; use `isTokenRejected`, and never on an anonymous call.
- Do not keep a subscription's wire id across a reconnection; hold the release function from `subscribe`.
- `close()` alone does not stop the driver; suspend or stop it first.

## Sources

- [Vibez connection lifecycle](../../apps/mobile/providers/vibez/chat.ts), [transport](../../apps/mobile/providers/vibez/transport.ts), [regression tests](../../apps/mobile/providers/vibez/discovery.test.ts), [benchmark](../../apps/mobile/scripts/bench-vibez-discovery.mjs) and [DEC-20261227-14211a](../decisions/DEC-20261227-14211a-cancel-obsolete-mobile-vibez-discovery.md)
- [`apps/mobile/lib/requestDeadline.test.ts`](../../apps/mobile/lib/requestDeadline.test.ts)
- [`apps/mobile/providers/mattermost/client.ts`](../../apps/mobile/providers/mattermost/client.ts)
- [`apps/mobile/lib/ddp.ts`](../../apps/mobile/lib/ddp.ts)
- [`apps/mobile/lib/rest.ts`](../../apps/mobile/lib/rest.ts)
- [`apps/mobile/lib/monotonic.ts`](../../apps/mobile/lib/monotonic.ts)
- [`apps/mobile/lib/reconnect.ts`](../../apps/mobile/lib/reconnect.ts)
- [`apps/mobile/lib/connectionSetup.ts`](../../apps/mobile/lib/connectionSetup.ts)
- [`apps/mobile/lib/deferredLogout.ts`](../../apps/mobile/lib/deferredLogout.ts)
- [`apps/mobile/lib/auth.ts`](../../apps/mobile/lib/auth.ts)
- [`apps/mobile/lib/sessionStore.ts`](../../apps/mobile/lib/sessionStore.ts)
- [`apps/mobile/lib/pushToken.ts`](../../apps/mobile/lib/pushToken.ts)
- [`apps/mobile/lib/presence.ts`](../../apps/mobile/lib/presence.ts)
- [`apps/mobile/providers/rocketchat/index.ts`](../../apps/mobile/providers/rocketchat/index.ts)
- [`apps/mobile/ui/sync.tsx`](../../apps/mobile/ui/sync.tsx)
- [`apps/mobile/ui/session.tsx`](../../apps/mobile/ui/session.tsx)
- [`apps/mobile/ui/uploadProbe.ts`](../../apps/mobile/ui/uploadProbe.ts)
- [`apps/mobile/ui/transportUpload.ts`](../../apps/mobile/ui/transportUpload.ts)
- [`brain/architecture/rocket-chat-facts.md`](rocket-chat-facts.md)
