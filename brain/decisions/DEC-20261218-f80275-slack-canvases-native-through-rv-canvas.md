# DEC-20261218-f80275 Slack canvases are read and written natively through rv-canvas

**Kind** ADR

**Status** active

**Who** Unknown who asked for editable canvases; the implementing agent chose Quip's collab protocol and one Rust engine for both apps, implemented in 92c52e9f5 and 45ae84bcc.

**When** 2026-11-04

**What** A Slack conversation's canvas is its notes, read and saved through Quip's canvas service (`/canvas/-/` on the web client's origin) the way Slack's web client does: protobuf sections whose text is an Automerge document, handled by one crate, `crates/rv-canvas`, that the desktop links and Android calls over JNI from the voice module's library as two pure calls (`read`, `plan`) while the app does the HTTP. Markdown has no underline, so an underline stays on text an edit leaves alone; the canvas HTML file Slack serves stays the read-only path when no engine is supplied.

**Why** The public `canvases.*` methods answer `not_allowed_token_type` to the browser session's xoxc token (seen 2026-11-03), so only the web client's own protocol can write; Hermes has no WebAssembly for Automerge, so one Rust engine serves both apps instead of a second implementation in JavaScript.

**Where** `crates/rv-canvas/src/lib.rs#load_request` `crates/rv-canvas/src/edit.rs` `crates/rv-canvas/src/inline.rs` `crates/rv-canvas/src/markdown.rs` `crates/rv-canvas/src/model.rs` `crates/rv-canvas/src/wire.rs` `crates/rv-canvas/Cargo.toml` `crates/rv-canvas/Cargo.lock` `crates/rv-canvas/rustfmt.toml` `crates/rv-voice-mobile/src/canvas.rs#read` `crates/rv-voice-mobile/src/canvas.rs#plan` `crates/rv-slack/src/canvas.rs#canvas_file` `packages/provider-slack/src/canvasEngine.ts#CanvasEngine` `packages/provider-slack/src/canvas.ts#canvasMarkdown`

**Tests** `crates/rv-canvas/src/edit.rs` `crates/rv-canvas/src/inline.rs` `crates/rv-canvas/src/markdown.rs` `crates/rv-canvas/src/wire.rs` `crates/rv-voice-mobile/src/canvas.rs` `crates/rv-slack/src/canvas.rs` `packages/provider-slack/src/canvas.test.ts` `.github/workflows/providers.yml`

**Evidence** Commits 92c52e9f5 (rv-canvas engine), cbc02b05c (offline probe), 45ae84bcc (desktop save, Android over JNI), 1f602a0bd (inline formatting and ticks). Wire shapes captured 2026-11-03, described in brain/features/notes.md and brain/architecture/slack-session.md (Canvases). No legacy decision entry.

**Revisit** If Slack opens `canvases.*` to session tokens, Hermes gains WebAssembly, or Quip's section format changes.

**Alternatives** The public `canvases.edit` with the session token (refused); an Automerge implementation in JavaScript on Android; canvases kept read-only.

**Consequences** Editing a canvas on Android needs the voice module's native library; the protobuf wire is maintained by hand in `wire.rs` against captures.
