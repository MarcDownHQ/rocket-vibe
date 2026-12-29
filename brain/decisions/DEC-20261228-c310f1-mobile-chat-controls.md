# DEC-20261228-c310f1 Mobile chat controls

**Kind** Rule

**Status** active

**Who** The maintainer chose the interaction. The implementation agent chose the layout and storage defaults.

**When** 2026-12-28

**What** Use a full-width Home with a labelled account drawer and an unread indicator. Expand the composer on focus or content. Keep Aa, the action row and Send inside its outline. Group available actions in the native attachment sheet with icons and separate Cancel. Put category icons below emoji results, accept shortcodes and English and French keywords, and remember recent choices by account.

**Why** A permanent column reduced room names to fragments. A drawer moves independently of the list. Keeping actions with their controls prevents confusion with dismissal and leaves space for the draft.

**Where** `apps/mobile/app/attach.tsx`, `apps/mobile/app/index.tsx`, `apps/mobile/assets/UNICODE-LICENSE.txt`, `apps/mobile/assets/emoji-keywords.json`, `apps/mobile/assets/fonts/RocketVibeIcons.ttf`, `apps/mobile/assets/icons/emoji-activities.svg`, `apps/mobile/assets/icons/emoji-flags.svg`, `apps/mobile/assets/icons/emoji-food.svg`, `apps/mobile/assets/icons/emoji-nature.svg`, `apps/mobile/assets/icons/emoji-objects.svg`, `apps/mobile/assets/icons/emoji-people.svg`, `apps/mobile/assets/icons/emoji-recent.svg`, `apps/mobile/assets/icons/emoji-symbols.svg`, `apps/mobile/assets/icons/emoji-travel.svg`, `apps/mobile/lib/storageKeys.ts`, `apps/mobile/scripts/generate-icons.mjs`, `apps/mobile/ui/attachmentSource.ts#AttachmentSource`, `apps/mobile/ui/composer.tsx#FormatRow`, `apps/mobile/ui/emojiChoices.ts#findEmoji`, `apps/mobile/ui/emojiHistory.ts#rememberEmoji`, `apps/mobile/ui/emojiPicker.tsx#EmojiGrid`, `apps/mobile/ui/holdMusicSetting.ts`, `apps/mobile/ui/icons.generated.ts`, `apps/mobile/ui/messages.ts`, `apps/mobile/ui/serverRail.tsx#ServerRail`, `apps/mobile/ui/session.tsx`, `apps/mobile/ui/settingsSections.tsx`, `apps/mobile/ui/social.tsx`, `docs/protocol/rocketchat-inventory.json`, `docs/protocol/rocketchat-inventory.md`.

**Tests** `apps/mobile/ui/emojiChoices.test.ts`.

**Evidence** The maintainer requested a discoverable switcher, grouped controls and scannable picker. Implementation defaults include a maximum drawer width of 360 points, 14 remembered picks per account and a device tone. The Unicode CLDR data and licence are shared with desktop.

**Revisit** When platform navigation conventions or the supported emoji catalog change.
