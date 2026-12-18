# DEC-20261218-fb2e13 Mobile shows an action only where the server can do it

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 7e7c10ead, e4a40daf0 and 9c541c524.

**When** 2026-10-01

**What** Room management, device sessions, the security block and the encrypted identity, group and trust controls appear only when the account's server advertises the capability (and, for encryption, the native crypto module loaded), and room controls follow the room's permissions.

**Why** One app serves several server kinds and versions; a button the server cannot honour fails after the user acted.

**Where** `apps/mobile/ui/roomManagement.tsx#RoomCommands` `apps/mobile/app/room-info.tsx` `apps/mobile/ui/devices.tsx#hasDevices` `apps/mobile/ui/nativeSecurity.tsx#hasNativeSecurity` `apps/mobile/ui/encryptedIdentity.tsx#hasEncryptedIdentity` `apps/mobile/ui/encryptedGroup.tsx#EncryptedGroupSection` `apps/mobile/ui/encryptedTrust.tsx#EncryptedTrustSection`

**Tests** `apps/mobile/providers/vibez/chat.test.ts` `apps/mobile/providers/vibez/cryptoIdentity.test.ts`

**Evidence** Commits 7e7c10ead (2026-10-01, native authentication settings), a41ea4440, ed57f9675 and e4a40daf0 (2026-10-04, encrypted group, trust and identity), 9c541c524 (2026-10-07, room management); brain/features/room-info-and-profiles.md and settings.md.

**Revisit** If every supported server offers the same feature set.
