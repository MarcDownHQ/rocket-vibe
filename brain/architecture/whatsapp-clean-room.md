# WhatsApp engine: clean-room rewrite (plan)

**Status: plan, nothing built yet.** The apps run the engine vendored from whatsapp-rust ([shared-crates.md](shared-crates.md#rv-whatsapp-the-whatsapp-engine)). This page plans its replacement, `crates/rv-wa`. The decision is [DEC-20261231-8a3647](../decisions/DEC-20261231-8a3647-whatsapp-clean-room-engine.md). Back to [index.md](index.md).

## Starting point

Rust lines at 4fda39a10, tests and generated code included:

| Part | Lines | Under the strict rule |
|---|---|---|
| `crates/rv-signal` | 3,034 | Clean: written from the specifications, checked against a black box |
| `src`, `wacore/src`, `wacore/{binary,noise,derive}`, `waproto`, `storages`, `transports`, `http_clients` | about 531,000 | Replaced |
| `wacore/src/signal` | 2,683 | Replaced: our code, but written from the vendored client's code and tests |
| `wacore/appstate`, `wacore/crypto` | 3,800 | Replaced: our code, but on the vendored interface |
| `tests` | 25,358 | Dropped with the tree: a writer may not read them |
| `engine`, `android` | about 10,500 | Ours, by agents who read the vendored tree: audited, then kept or rewritten file by file |

`wire.rs`, `vault.rs`, `projection.rs`, `archive.rs` and `images.rs` name no vendored type, so they are the likeliest to be kept. `content.rs`, `actions.rs`, `receive.rs` and `engine.rs` are written around vendored types and are rewritten.

## Rules

**Allowed sources**
- whatspec's published data (`generated/`: the JSON indexes, `WAProto.proto`, the token tables), never its generated Rust.
- Public specifications: Signal's, the Noise Protocol Framework, WhatsApp's security whitepaper, the RFCs, protobuf.
- Traffic and behaviour observed on our own accounts, between official clients or with our engine. The capture notes hold shapes only, never content, numbers or keys.
- `crates/rv-signal`, and the JSON protocol as `rv-core` reads it (`apps/desktop/crates/rv-core/src/whatsapp.rs`).

**Forbidden to whoever writes `rv-wa`**
- The source, tests, fixtures and documentation of whatsapp-rust, whatsmeow, Baileys or any other WhatsApp client, wherever they are: `crates/rv-whatsapp`, a local clone, the web, a search result.
- This repository's history and diffs of `crates/rv-whatsapp`, and the pages that report what was read there: the WhatsApp sections of [native-calls.md](native-calls.md), "Regenerating" in [canaries.md](canaries.md), the `rv-whatsapp` section of [shared-crates.md](shared-crates.md), `docs/WHATSAPP_HANDOFF.md` beyond its IPC contract, and the records that cite the vendored tree.

**Three roles, never one agent in two of them**

| Role | Reads | Writes |
|---|---|---|
| Writer | Allowed sources only | `crates/rv-wa` and its tests |
| Oracle keeper | The vendored tree | A black-box program around it, never committed, and the recorded runs. Tells writers only accepted, refused, or the bytes that came out |
| Auditor | Both | Verdicts: file names and "close" or "not close", never the code or how it differs |

An agent that has opened a forbidden source in a session is not a writer in it. Writers start in a fresh session, in a sparse worktree without `crates/rv-whatsapp`.

**Proof kept in the repository.** `crates/rv-wa/PROVENANCE.md` has a line per module: its sources, the facts no source gave and how each was observed. A constant without a source does not merge. The auditor compares every module before it merges.

**Limit.** A model may have seen public WhatsApp clients in training, so isolation alone proves less than it would for a person. The provenance file and the audit are there for that reason.

## Why beside, not inside

Replacing one vendored module at a time would keep WhatsApp working at each step, but every new module would have to take the vendored client's types and boundaries. The seam is therefore ours: the JSON commands and frames. `rv-core` already speaks them over pipes to a program named by `RV_WHATSAPP_HELPER`, a tests-only path, so the new engine can run in the real desktop app long before it ships.

## Scope

What the apps use today, and nothing more: linking by QR and by phone number, messages in personal and group chats (send, receive, reply, edit, delete, react), receipts, typing and presence, attachments, history, names, photos, search, read state, archive, favourites, export, calls.

Out of scope, although the vendored tree has them: newsletters, communities management, bots, business tools, passkeys, telemetry, SQLite storage, a plugin system.

## Modules

In order. Each is one branch or a few, merges on its own with its tests, and ships nothing until module 13.

| # | Module | Delivers | Sources | Done when |
|---|---|---|---|---|
| 0 | Ground | Crate, CI job, `PROVENANCE.md`, a check that `rv-wa` neither depends on nor names the vendored crates, the oracle, the auditor's procedure | - | CI refuses a dependency on `crates/rv-whatsapp` |
| 1 | `schema` | Our generator: protobuf types, tokens, enums, A/B properties, settings-sync actions, request shapes | whatspec data | Regenerates identically; every message of the `.proto` round-trips |
| 2 | `node` | The binary node codec and addresses (phone number, LID, group, device) | whatspec tokens, observed frames | Both directions agree with the oracle, fuzzed; hostile input never panics |
| 3 | `link` | WebSocket, framing, Noise handshake, certificate check, keepalive, reconnection | Noise specification, observed handshakes | Handshakes with a scripted server of ours and with WhatsApp |
| 4 | `pair` | QR and phone-number linking, login, logout, device identity, our own sealed state | Whitepaper, whatspec | **A test phone links, reconnects and unlinks** |
| 5 | `keys` | Prekeys, sessions and sender keys stored natively on `rv-signal`, device lists, phone number to LID mapping | Signal specifications, whitepaper, whatspec | No `SessionStructure` conversion; state survives a kill at any step |
| 6 | `receive` | Decryption, acknowledgements, retries, the offline queue, message wrappers, edits and deletions, history | whatspec, observation | **Messages and history from a phone appear in the desktop app** |
| 7 | `send` | Personal and group sends to every device, my other devices, server acknowledgement, edits, deletions, reactions, receipts, typing | whatspec, observation | A phone, WhatsApp Web and a group of three read everything |
| 8 | `media` | Encrypted upload and download, streaming, size limits, retry of an expired file | Whitepaper, observation | Every attachment kind both ways; oracle decrypts ours and we decrypt its |
| 9 | `settings` | The settings sync: archive, favourites, read state, contacts, with its integrity checks | Whitepaper, whatspec | Changes travel both ways; a wrong MAC is refused |
| 10 | `people` | Contacts, groups and members, photos, names, presence, privacy settings that change receipts | whatspec | The `names`, `avatar`, `profile` and `found` frames match the current engine's for one account |
| 11 | `engine` | The JSON commands and frames, the projection, the export, the Android and iOS entry points | `rv-core`'s side of the protocol | The existing `rv-core` and app tests pass on it unchanged |
| 12 | `calls` | Personal calls with audio then video, group calls | See the gate | A real call each way on desktop, Android and iOS |
| 13 | Switch | State handover, release, removal | - | See below |

Modules 1 and 2 need no account. From module 3 a dedicated test number is needed, never a personal one, since an unfinished client can get an account restricted.

## The calls gate

Calls are the one part the allowed sources may not cover: WhatsApp's low-bitrate codec, MLow, has no public specification we know of. Before writing module 12, and as early as module 7 allows, one question is settled by observing real calls: **do phones accept a call that offers only standard Opus (RFC 6716), alone and in a group?**

- **Yes**: calls are written on Opus, SRTP, STUN and the observed signalling.
- **No**: the maintainer chooses between deriving the codec from observation, keeping the vendored codec alone in its own crate under its MIT notice as a named exception, or shipping without calls.

By default the switch waits for calls: users have them today.

## State handover and switch

1. The vendored engine gains one exporter, written by the oracle keeper: a neutral, documented file with the device's credentials, Signal sessions and sender keys as WhatsApp's protobuf structures, settings-sync keys and the projection. The new engine reads that format, so accounts should not need linking again. If a handover fails, the account asks to be linked once and keeps the old state until that succeeds.
2. The new engine runs behind a developer switch, on test accounts, until every row above holds and [parity.md](../parity.md) shows no loss.
3. It ships as the default in one release of the apps, the old engine still present for a way back.
4. The next release deletes `crates/rv-whatsapp`, its workflow, its notice in the apps' licences and `VENDOR.md`, and points the [canaries](canaries.md) at `rv-wa`'s generated files.

## The vendored engine meanwhile

It is frozen. A fix goes in only when WhatsApp stops working or for security, by agents outside the writer role, and is listed in `crates/rv-whatsapp/VENDOR.md` as today. A new WhatsApp Web snapshot is applied only if the canary's drift breaks something. New WhatsApp features wait for `rv-wa`.

## Open points for the maintainer

- A dedicated phone number for module 3 onwards.
- The answer at the calls gate, if Opus alone is refused.

## Sources

- [`crates/rv-whatsapp/VENDOR.md`](../../crates/rv-whatsapp/VENDOR.md)
- [`crates/rv-whatsapp/engine/src/wire.rs`](../../crates/rv-whatsapp/engine/src/wire.rs)
- [`crates/rv-signal/tests/oracle.rs`](../../crates/rv-signal/tests/oracle.rs)
- [`apps/desktop/crates/rv-core/src/whatsapp.rs`](../../apps/desktop/crates/rv-core/src/whatsapp.rs)
- [whatspec](https://github.com/oxidezap/whatspec)
