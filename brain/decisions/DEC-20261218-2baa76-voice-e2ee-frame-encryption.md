# DEC-20261218-2baa76 Encrypted rooms keep voice end to end with an MLS-derived frame key

**Kind** ADR

**Status** active

**Who** Not recorded; implemented around 9f94f4016 (brain) with the server, crypto and client changes of 2026-10-07.

**When** 2026-10-07

**What** An encrypted room's call uses LiveKit frame encryption in shared-key mode at index 0, keyed by an MLS exporter secret of the room's group at its epoch, in its own LiveKit room (`rve:`) that plaintext clients cannot join.

**Why** Membership and rotation then come from the MLS group and the server learns nothing; shared-key mode is the one scheme the Android, Swift and Rust SDKs share; a rotation is a short silence, never plaintext.

**Where** `crates/rv-crypto/src/groups.rs#VOICE_LABEL` `crates/rv-crypto/src/delivery.rs#voice_key` `crates/rv-crypto-mobile/src/groups.rs#voice_key` `apps/server/src/voice.rs#parse_sfu_room` `apps/web/src/crypto/voice.ts#encryptedVoice` `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceEngine.kt#setSharedKey` `apps/mobile/providers/vibez/cryptoGroups.ts#voiceKey` `apps/desktop/crates/rv-core/src/voice.rs#VoiceKey`

**Tests** `apps/server/tests/voice.rs` (an_encrypted_room_takes_only_encrypted_voice); `crates/rv-crypto-mobile/src/group_tests.rs` (voice_key); `apps/desktop/crates/rv-core/tests/voice.rs` (an_encrypted_session_connects_with_its_key_and_follows_new_epochs); `apps/mobile/providers/vibez/cryptoGroups.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Voice'. Brain 9f94f4016 (2026-10-07). Known limit recorded in docs/protocol/E2EE_REVIEW.md: LiveKit frames do not authenticate the sender among members.

**Revisit** If LiveKit gains per-sender keys in all SDKs, or a member-impersonation risk must be closed.

**Alternatives** No voice in encrypted rooms; per-sender keys (not shared by all SDKs); server-known keys.

**Consequences** The voice key is the only group secret that leaves Rust (to JS and Kotlin on Android, over the sidecar pipe on desktop), accepted because it opens only this epoch's voice; a member can impersonate another inside the call.
