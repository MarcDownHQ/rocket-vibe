# DEC-20261218-347e80 An encrypted room's view survives its sheets and pickers

**Kind** Rule

**Status** active

**Who** unknown, implemented in a4f1db846.

**When** 2026-10-06

**What** On Android the decrypted projection of an encrypted Vibez room stays alive while a formSheet of the room is on top or a picker launched from its composer is open; leaving for another screen, the background, a membership change or a new admission still dispose it at once.

**Why** Disposing on every blur emptied the room on each action sheet or picker, rebuilt it from the vault for seconds and dropped the attachment being picked.

**Where** `apps/mobile/ui/roomCover.ts#sheetOverRoom`; `apps/mobile/ui/roomCover.ts#systemPickerOpen`; `apps/mobile/ui/encryptedConversation.ts`.

**Tests** `apps/mobile/ui/roomCover.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Data model'. Fix a4f1db846 (2026-10-06).

**Revisit** If sheets stop being presented as children of the room route.
