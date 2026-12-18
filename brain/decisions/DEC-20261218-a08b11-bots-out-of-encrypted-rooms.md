# DEC-20261218-a08b11 Bots stay out of encrypted rooms

**Kind** Rule

**Status** active

**Who** unknown, recorded with the bot contract in 4e321b573.

**When** 2026-10-08

**What** The server refuses a bot's membership in an encrypted room (`bot_encrypted_room`) and a group transition to encryption while a bot is a member (`crypto_bot_member`); a direct conversation with a bot stays plaintext.

**Why** An MLS plan must represent every member and a bot has no crypto device, so it would block every encrypted send; holding keys on the server would break the E2EE promise.

**Where** `apps/server/src/bots.rs#refuse_encrypted`; `apps/server/src/bots.rs#refuse_group`; `apps/desktop/crates/rv-core/src/native/bots.rs`.

**Tests** `apps/server/tests/bots.rs`.

**Evidence** Moved from brain/decisions.md, section 'Product scope'. A bot with its own device is a later project.

**Revisit** When bots get their own crypto device.
