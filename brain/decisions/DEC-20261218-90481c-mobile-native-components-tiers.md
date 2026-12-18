# DEC-20261218-90481c Mobile UI uses native components in three tiers

**Kind** Rule

**Status** active

**Who** The maintainer.

**When** 2026-07-09

**What** Mobile UI is built from React Native primitives (tier 0), native bindings that expose an OS capability without imposing a look such as react-native-screens, safe area, expo-image, gesture handler and haptics (tier 1), and a short argued list of exceptions (tier 2): @shopify/flash-list, react-native-keyboard-controller and @rocket.chat/message-parser; any new UI dependency is justified in its commit against ROADMAP.md section 4.2.

**Why** The project exists to be faster and more native than the official client; flash-list recycles native views for thousands of messages, keyboard-controller syncs the composer with the keyboard frame where KeyboardAvoidingView is poor on Android, and message-parser is MIT pure JS with no UI.

**Where** `apps/mobile/package.json` lists the allowed dependencies; `apps/mobile/ui/kit.tsx`; `apps/mobile/ui/theme.ts`; `apps/mobile/ui/tappable.tsx#Tappable`; `apps/mobile/ui/tappableText.tsx#TappableText`; `apps/mobile/ui/toast.tsx#showToast`; `apps/mobile/ui/sheetMargin.ts#useSheetBottomMargin`; `apps/mobile/ui/keyboard.tsx`; `apps/mobile/ui/openingIndicator.tsx`.

**Tests** `.github/workflows/mobile.yml` builds and checks the app with these dependencies.

**Evidence** Moved from brain/decisions.md, section 'Mobile platform constraints'. Roadmap 687585f4c (2026-07-09), ROADMAP.md section 4.2. No automated check refuses a new UI dependency.

**Revisit** When a platform component the app needs has no tier 0 or tier 1 equivalent.
