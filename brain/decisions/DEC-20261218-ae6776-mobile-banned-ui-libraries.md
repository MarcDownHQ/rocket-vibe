# DEC-20261218-ae6776 UI kits, JS markdown renderers and JS bottom sheets are banned

**Kind** Rule

**Status** active

**Who** The maintainer.

**When** 2026-07-09

**What** UI kits (NativeBase, Tamagui, gluestack, RN Paper), react-native-markdown-display, react-native-render-html and @gorhom/bottom-sheet are never added; bottom sheets are native formSheet presentations from react-native-screens through expo-router, and markdown is rendered from the server's AST into nested Text.

**Why** Each reimplements in JS a component the platform already has, or imposes a look that is not the platform's.

**Where** `apps/mobile/app/_layout.tsx` declares the formSheet routes; `apps/mobile/ui/markdown.tsx` renders the AST; `apps/mobile/package.json`.

**Tests** `.github/workflows/mobile.yml`.

**Evidence** Moved from brain/decisions.md, section 'Mobile platform constraints'. Roadmap 687585f4c (2026-07-09); native markdown renderer 3a4a8d9b4 (2026-07-10). No dedicated test enforces the ban.

**Revisit** If react-native-screens drops formSheet support.
