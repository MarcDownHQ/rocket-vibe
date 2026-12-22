# DEC-20261218-190b18 WebViews are bounded to the call screen and provider sign-in

**Kind** Rule

**Status** active

**Who** The maintainer.

**When** 2026-07-12

**What** react-native-webview is used only by the call screen, locked on the origin the server designated, and (since 2026-10-17) by the kChat and Slack sign-in page restricted to provider pages; link previews of videos stay native cards.

**Why** The native Jitsi SDK targets RN 0.79 and bundles react-native-webrtc, a fragile bet against RN 0.86; the app holds camera and microphone during a call and Android cannot arbitrate them per origin, so the origin lock is the boundary.

**Where** `apps/mobile/app/call/[callId].tsx`; `apps/mobile/ui/signInWebView.tsx#SignInWebView`; `packages/provider-api/src/origin.ts#sameOrigin`; `apps/mobile/ui/embedCard.tsx`. `apps/mobile/lib/origin.ts`

**Tests** `packages/provider-api/src/origin.test.ts`; `apps/mobile/lib/call.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Mobile platform constraints'. Call WebView 61fc7d4c3 (2026-07-12); sign-in WebView dc435f86d (2026-10-17); ROADMAP.md section 4.2 records both exceptions.

**Revisit** If a maintained native Jitsi SDK supports the app's React Native version.
