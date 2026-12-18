# DEC-20261218-c862bf Web screens render with React 19 over the existing controller

**Kind** ADR

**Status** active

**Who** The maintainer requested React; the controller boundary was the implementing agent's choice.

**When** 2026-10-10

**What** React 19 and TypeScript own the browser screens while Vite builds the bundle embedded in the server; the controller keeps its tested session, queues, membership fences and MLS worker, and native contenteditable/media hosts and scoped page builders are explicit adapters.

**Why** React replaces hand-built DOM updates without a second account store or a new design system.

**Where** `apps/web/package.json` `apps/web/vite.config.js` `apps/web/src/ui/application.tsx` `apps/web/src/main.ts` `docs/WEB_REACT.md` `apps/web/index.html` `apps/web/package-lock.json` `apps/web/tsconfig.json` `apps/web/.gitignore` `apps/web/src/env.d.ts` `apps/web/src/ui/state.ts#ViewState` `apps/web/src/ui/context.tsx#AppContext` `apps/web/src/ui/portals.tsx#PortalViews` `apps/web/src/ui/banners.tsx#timelineBanner` `apps/web/src/ui/controls.tsx#ActionButton` `apps/web/src/ui/rooms.tsx#RoomList` `apps/web/src/ui/messages.tsx#Timeline` `apps/web/src/ui/login.tsx#LoginScreen` `apps/web/src/ui/profile.tsx#userProfile` `apps/web/src/ui/menu.tsx#messageMenu` `apps/web/src/render.ts#RowActions`

**Tests** `.github/workflows/web-client.yml` `apps/web/tests/visual.mjs` `apps/web/tests/profiles.mjs`

**Evidence** Moved from brain/decisions.md, section 'Web React architecture, 2026-10-10'. 65b0f9983 (2026-10-10).

**Revisit** If React's rendering cost shows in long conversations or a second store creeps in.

**Alternatives** Keeping direct DOM builders.

**Consequences** UI code depends on React and its release cadence; adapters must stay thin.
