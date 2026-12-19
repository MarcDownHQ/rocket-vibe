# DEC-20261218-ad9f61 WhatsApp joins as a local linked device

**Kind** ADR

**Status** active

**Who** The maintainer wanted their personal WhatsApp in the apps' native interface. Who chose the linked-device route is not recorded; it was implemented in ec13890b1.

**When** 2026-10-12

**What** A personal WhatsApp account joins as a linked device of the user's phone (QR or pairing code) with its own keys, through a third-party implementation of WhatsApp's linked-device protocol running on the user's own device: no conversation, key or QR passes through a Vibez server. Its state reaches disk only sealed with AES-256-GCM under a 32-byte key from the system keychain (a Keystore-wrapped key on Android), and a state without its key fails closed rather than falling back to plaintext. A send is recorded before its network attempt and an ambiguous outcome is shown as unconfirmed, never replayed. It remains an experimental pilot.

**Why** Meta's Business Platform cannot read a personal account's conversations, and the EU interoperability route needs an agreement with Meta and does not import an existing account, so only the linked-device protocol meets the need. A relay through a server would be a different privacy boundary needing its own decision. A duplicate send is worse than a visible unconfirmed one, the same rule as the outboxes.

**Alternatives** Meta's Business Platform (no personal accounts); EU interoperability (agreement with Meta, no import of an existing account); a server-side relay (moves keys and messages off the device).

**Consequences** An unofficial protocol WhatsApp may change or refuse (client_outdated); live qualification only on an account a person links by hand; a native engine to build and package per platform.

**Where** `crates/rv-whatsapp/engine/src/vault.rs#Vault`, `apps/desktop/crates/rv-core/src/whatsapp.rs#storage_key`, `apps/desktop/crates/rv-core/src/whatsapp_session.rs#take_uncertain`, `apps/mobile/modules/whatsapp/android/src/main/java/com/rocketvibe/whatsapp/WhatsAppKeys.kt#WhatsAppKeys` `apps/desktop/crates/rv-ffi/src/whatsapp.rs` `apps/desktop/crates/rv-gtk/src/whatsapp_link.rs` `apps/desktop/crates/rv-gtk/src/chat_whatsapp.rs`, `apps/mobile/app/whatsapp-link.tsx` `apps/mobile/lib/whatsappUnlink.ts#unlinkWhatsApp` `apps/desktop/macos/Sources/RocketVibe/WhatsAppLink.swift` `apps/desktop/macos/Sources/RocketVibeKit/WhatsAppLinkModel.swift`

**Tests** `crates/rv-whatsapp/engine/src/vault.rs` (sealing tests), `apps/desktop/crates/rv-core/tests/whatsapp.rs`, `apps/mobile/modules/whatsapp/android/src/androidTest/java/com/rocketvibe/whatsapp/WhatsAppEngineTest.kt`, `.github/workflows/rv-whatsapp.yml`

**Evidence** Moved from brain/decisions.md, section 'WhatsApp through a local linked-device helper (2026-10-12)'. First shipped as a Go child process on whatsmeow (ec13890b1); the engine later became the vendored Rust whatsapp-rust run in process (legacy section 'WhatsApp in Rust', 2026-10-23, and 55a96903b), keeping these rules. The legacy entry's whatsmeow fork and shared in-memory SQLite left with the Go helper and are not carried over.

**Revisit** When WhatsApp refuses the client for good, when Meta offers an API for personal accounts, or before any server relay is considered.
