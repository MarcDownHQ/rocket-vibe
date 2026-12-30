# DEC-20261230-51f5f1 Mobile drawer scroll

**Kind** Rule

**Status** active

**Who** The maintainer reported that opening the server drawer interfered with scrolling. The implementation sets the horizontal threshold.

**When** 2026-12-30

**What** Keep the swipeable server drawer on Home. Wait for 20 points of horizontal travel in the intended direction and yield to vertical scrolling when vertical travel exceeds 15 points first.

**Why** The closed drawer used a zero minimum distance. On Android that independent activation condition could claim even a slow vertical drag before direction was known.

**Where** `apps/mobile/ui/serverRail.tsx` sets the swipe distance. `apps/mobile/patches/react-native-gesture-handler+2.32.0.patch` removes the independent distance condition from the drawer gesture.

**Tests** `apps/mobile/e2e/flows/06-server-drawer-scroll.yaml` checks slow vertical drags and horizontal open and close gestures on a scrollable room list.

**Evidence** On Android a slow drag stalled in the center but worked outside the drawer gesture area. With the patch the same drag scrolled in either direction and a horizontal swipe still opened the drawer.

**Revisit** When upgrading react-native-gesture-handler, check whether the drawer still activates on distance alone and remove the patch once the upstream gesture is directional.
