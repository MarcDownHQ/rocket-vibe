# DEC-20261218-5923e5 Vibez writes are idempotent on the client's operation id

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent with the server bootstrap (commit 7a3fa5b4d).

**When** 2026-09-30

**What** A message's id is the client's `operation_id`, and operation ids share one namespace per user across messages, uploads, room commands, reactions and encryption: replaying the same content returns the existing result or its receipt, different content under the same id answers 409; receipts keep fingerprints, never message text.

**Why** A mobile client loses acknowledgements on flaky networks; a replay must be safe without the client guessing whether its first attempt landed (the Rocket.Chat duplicate-send traps in brain/architecture/rocket-chat-facts.md), and receipts must not become a second copy of private text.

**Where** `apps/server/src/store.rs#send_fingerprint` `apps/server/src/message_actions.rs#apply` `apps/server/src/reactions.rs#apply`

**Tests** `apps/server/tests/native_client.rs` (rust_client_exchanges_and_replays_on_real_server, mobile_retries_lost_acknowledgement_with_real_socket) `apps/server/tests/server.rs`

**Evidence** Commits 7a3fa5b4d, 6a0f0f4af (message_actions.rs) and b690a4191 (reactions.rs). brain/architecture/server.md, section Data.

**Revisit** If operation ids must be shared across devices of one user for a joint action, or receipts must expire sooner.
