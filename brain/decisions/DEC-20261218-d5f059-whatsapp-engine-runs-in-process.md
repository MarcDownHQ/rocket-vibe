# DEC-20261218-d5f059 WhatsApp engine runs inside the apps

**Kind** ADR

**Status** active

**Who** The maintainer decided the engine moves into the app on both sides. The implementing agent kept the Go helper's JSON line protocol and C exports.

**When** 2026-10-24

**What** The desktop links `rv-whatsapp-engine` into rv-core and runs it on a thread per account, carrying the Go helper's JSON line protocol over channels (one executable, no helper beside it); Android loads it as `librv_whatsapp.so`, exporting the four C functions the Go library did. A helper program named by `RV_WHATSAPP_HELPER` is still spoken to over pipes, only for tests and smoke runs driving a scripted peer. The Go engine and whatsmeow are deleted.

**Why** Keeping the frame-for-frame JSON protocol and the C exports meant rv-core, the GTK app, the Kotlin module and their tests did not change while the engine underneath was replaced; in process, there is no helper binary to ship or supervise.

**Where** `apps/desktop/crates/rv-core/src/whatsapp.rs#Runner` `crates/rv-whatsapp/engine/src/engine.rs` `crates/rv-whatsapp/engine/src/lib.rs` `crates/rv-whatsapp/engine/src/wire.rs` `crates/rv-whatsapp/engine/Cargo.toml` `crates/rv-whatsapp/android/src/lib.rs` `crates/rv-whatsapp/android/Cargo.toml` `apps/mobile/modules/whatsapp/android/src/main/java/com/rocketvibe/whatsapp/WhatsAppLibrary.kt` `apps/mobile/modules/whatsapp/build-android.mjs` `apps/mobile/modules/whatsapp/android/build.gradle` `packages/provider-whatsapp/src/native.ts` `packages/provider-whatsapp/src/frames.ts` `packages/provider-whatsapp/src/index.ts`

**Tests** `apps/mobile/modules/whatsapp/android/src/androidTest/java/com/rocketvibe/whatsapp/WhatsAppEngineTest.kt` `apps/desktop/crates/rv-core/tests/whatsapp.rs` `apps/desktop/scripts/smoke-whatsapp.sh` `apps/desktop/crates/rv-gtk/src/smoke/whatsapp.rs` `crates/rv-whatsapp/engine/tests/device.rs` `apps/desktop/crates/rv-core/tests/support/fake_whatsapp_sidecar.rs`

**Evidence** Moved from brain/decisions.md, section 'WhatsApp in Rust: whatsapp-rust vendored, our own Signal (2026-10-23)', paragraphs on the drop-in (2026-10-24) and the in-process move. Commit 55a96903b (Android runs the Rust engine).

**Revisit** If engine crashes start taking the app down, consider moving it back behind a process boundary.

**Alternatives** Keep a separate helper process per account; give rv-core and Kotlin a new native API.

**Consequences** An Android account linked with the Go engine links again once. A crash in the engine can take the app process down with it.
