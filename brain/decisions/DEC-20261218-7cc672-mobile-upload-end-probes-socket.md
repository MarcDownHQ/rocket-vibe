# DEC-20261218-7cc672 The end of an upload probes the socket at once

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 289add936.

**When** 2026-07-25

**What** Every upload goes through one Expo transport (attachments, avatar, server assets, custom emoji, binary objects) whose end calls reportUploadEnd, which probes the DDP socket immediately instead of waiting for the watchdog's missed ping.

**Why** A multipart upload can drop the DDP socket without onclose firing, leaving the client believing itself connected while no message arrives; the end of an upload is an exact signal, and hooking it to the transport covers every upload endpoint, present and future.

**Where** `apps/mobile/ui/uploadProbe.ts#reportUploadEnd` `apps/mobile/ui/transportUpload.ts#transportExpo`

**Tests** `apps/mobile/ui/uploadProbe.test.ts`

**Evidence** Commit 289add936 (2026-07-25, probe after an upload too); brain/architecture/mobile-transport.md.

**Revisit** If uploads leave the WebSocket's process or the socket gains a reliable close signal.
