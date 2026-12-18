# DEC-20261218-a42c0f The mobile Vibez driver trusts only its pinned, validated transport

**Kind** Rule

**Status** active

**Who** unknown, implemented in 7a3fa5b4d and 205b19697 when the native protocol reached mobile.

**When** 2026-09-30

**What** The mobile Vibez driver talks through one transport bound to the discovered server identity: credentials only in headers, redirects refused, every response decoded against the generated protocol types before use, remote file names and emoji descriptors treated as data never as a local path or URL, and a feature offered only when both the server's capability and this app support it.

**Why** A Vibez server's answers drive what the device stores and opens; a redirect, an unvalidated shape or a name used as a path would let a server or a proxy steer the app outside its account.

**Where** `apps/mobile/providers/vibez/transport.ts` `apps/mobile/providers/vibez/validation.ts#decodeNative` `apps/mobile/providers/vibez/auth.ts#checkIdentity` `apps/mobile/providers/vibez/fileDescriptors.ts` `apps/mobile/providers/vibez/customEmojis.ts`

**Tests** `apps/mobile/providers/vibez/transport.test.ts` `apps/mobile/providers/vibez/files.test.ts` `apps/mobile/providers/vibez/parity.test.ts` `apps/mobile/providers/vibez/customEmojis.test.ts`

**Evidence** Commits 7a3fa5b4d (2026-09-30, protocol and transport), 8fe11b858 (2026-10-03, file descriptors) and 44f935a56 (2026-10-03, custom emoji catalogue).

**Revisit** If the protocol gains a v2 or another transport (a socket) carries commands.
