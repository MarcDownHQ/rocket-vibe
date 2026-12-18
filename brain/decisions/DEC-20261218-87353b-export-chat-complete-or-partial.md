# DEC-20261218-87353b Export chat is complete or says it is partial

**Kind** Rule

**Status** active

**Who** The maintainer requested the feature in WhatsApp's format and decided there is no message cap; the implementing agent chose the paging, the archive writer and the progress shape.

**When** 2026-12-05

**What** "Export chat" writes the whole conversation in WhatsApp's own text format (a `.txt`, or a `.zip` with the media at its root), paging every provider's history back to its first message, thread replies included, with no message cap (a WhatsApp account hands the job to its engine); a rate limit waits, other errors are retried three times, an export that cannot reach the start ends explicitly incomplete with its reason, the zip is written in one pass over a seekable file (ZIP64 past the classic limits), and GTK and SwiftUI run the same rv-core job and only poll its progress.

**Why** A capped or silently truncated export would pass for a full archive and lose history the user meant to keep; WhatsApp's format is one other tools already import, a streaming writer keeps a large history out of memory, and one job in rv-core keeps the format and the completeness rule identical on both desktop UIs.

**Where** `apps/desktop/crates/rv-gtk/src/export.rs` `apps/desktop/crates/rv-ffi/src/export.rs` `apps/desktop/crates/rv-core/src/export.rs#HISTORY_UNAVAILABLE` `apps/desktop/crates/rv-core/src/export/history.rs#download` `apps/desktop/crates/rv-core/src/export/archive.rs#Zip` `apps/mobile/app/export-chat.tsx` `apps/mobile/ui/exportChat.ts#canExport` `apps/mobile/lib/chatExport.ts#exportText` `apps/mobile/lib/chatExport.ts#collectHistory` `apps/mobile/lib/chatExport.ts#MEDIA_OMITTED` `apps/mobile/providers/rocketchat/history.ts` `apps/mobile/providers/mattermost/history.ts` `apps/web/src/chat-export.ts#EXPORT_PAGE` `apps/web/src/chat-export.worker.ts` `apps/web/src/export-chat.ts#exportChat` `apps/web/src/zip.ts#Zip` `apps/web/src/crypto/export.ts#encryptedHistory` `apps/desktop/macos/Sources/RocketVibe/ChatExport.swift` `apps/desktop/macos/Sources/RocketVibeKit/ChatExport.swift` `crates/rv-whatsapp/engine/src/export.rs` `crates/rv-whatsapp/engine/src/archive.rs`

**Tests** `apps/desktop/crates/rv-core/src/export.rs` (inline unit tests, run by `.github/workflows/desktop.yml`) `apps/mobile/lib/chatExport.test.ts` `apps/mobile/providers/rocketchat/export.test.ts` `apps/mobile/providers/mattermost/export.test.ts` `apps/mobile/providers/vibez/export.test.ts` `apps/web/tests/chat-export.test.ts` `apps/web/tests/chat-export.mjs` `apps/web/tests/zip.test.ts` `crates/rv-whatsapp/engine/src/export.rs` `crates/rv-whatsapp/engine/src/archive.rs` `packages/provider-slack/src/export.test.ts` `packages/provider-teams/src/export.test.ts` `packages/provider-whatsapp/src/export.test.ts`

**Evidence** brain/features/export-chat.md ("user request, 2026-12-05", "user decision: no 20k messages limit"). Commits 42572cdd2 (rv-core and rv-ffi), eb297c004 (GTK), ef542cf13 (docs), 2026-12-06; mobile provider tests in 176a7f8c7 (2026-12-06). History paging follows the probed fact that `{channels|groups|im}.history` caps `count` at 100.

**Revisit** If a provider exposes a server-side export (prefer it for that provider), if users ask for a bounded export of recent history, or if exports of encrypted Vibez rooms become possible on mobile.
