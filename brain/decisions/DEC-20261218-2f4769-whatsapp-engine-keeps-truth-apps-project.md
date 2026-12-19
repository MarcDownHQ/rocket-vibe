# DEC-20261218-2f4769 The WhatsApp engine keeps the account's truth and the apps project its replay

**Kind** Rule

**Status** active

**Who** Unknown who decided, implemented in e626643a2 (mobile projection) and 29b0a5c9f (engine projection).

**When** 2026-10-12

**What** Beside the protocol state, the WhatsApp engine keeps its own projection of the account (messages, reactions, names, photos, unread counts) in its sealed cache, ids `<chat>:<WhatsApp message id>` with the chat in canonical form (phone number over LID when the mapping is known) while `raw_chat` and `raw_sender` keep the addressing reactions, edits and revocations must reuse. It reads a message's text, attachment, quote and sender-made link preview from the protobuf, makes JPEG previews itself and asks for profile photos again weekly or when WhatsApp reports a change. The apps attach, ask for a replay and write only the rows that changed, coalesced into one transaction per burst; attachments and photos are plain local files.

**Why** The engine outlives the provider object and must replay whole after a restart without the phone; canonical ids keep one room per person whether WhatsApp addresses them by number or by LID.

**Where** `crates/rv-whatsapp/engine/src/projection.rs` `crates/rv-whatsapp/engine/src/content.rs` `crates/rv-whatsapp/engine/src/images.rs` `crates/rv-whatsapp/engine/src/avatars.rs` `packages/provider-whatsapp/src/projection.ts#WhatsAppProjection` `packages/provider-whatsapp/src/paths.ts`

**Tests** `crates/rv-whatsapp/engine/src/projection.rs` `crates/rv-whatsapp/engine/src/content.rs` `crates/rv-whatsapp/engine/src/images.rs` `packages/provider-whatsapp/src/projection.test.ts` `packages/provider-whatsapp/src/profile.test.ts`

**Evidence** Commits e626643a2 (mobile projection), 29b0a5c9f (engine projection), 38ee65ba5 (content), def4c5c1a (avatars, images). No legacy decision entry; brain/features/whatsapp.md describes the frames.

**Revisit** If WhatsApp drops dual number and LID addressing, or the apps' store becomes the engine's cache.
