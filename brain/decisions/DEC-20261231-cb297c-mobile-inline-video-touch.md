# DEC-20261231-cb297c Mobile inline video touch

**Kind** Rule

**Status** active

**Who** The maintainer reported unreliable tap controls and video escaping its frame. The implementing agent chose the inline surface and touch handling.

**When** 2026-12-31

**What** The active inline video card takes the React Native touch responder before its message row. Android renders the player in a texture within the scrolling view. Poster actions and the standalone preview keep their existing behavior.

**Why** The parent can open message actions on a touch inside the active player. An independently composited video surface does not reliably follow the transform and clipping of an inverted list during overscroll.

**Where** `apps/mobile/ui/videoPlayer.tsx#InlineVideo`.

**Tests** `apps/mobile/e2e/flows/07-inline-video.yaml`.

**Evidence** In an inverted FlashList on Android a long press on the running player reached the row. With the new responder it stayed with the player. Taps showed native controls, pause and fullscreen worked and a vertical swipe still scrolled.

**Revisit** Recheck on updates of Expo Video, React Native or FlashList.
