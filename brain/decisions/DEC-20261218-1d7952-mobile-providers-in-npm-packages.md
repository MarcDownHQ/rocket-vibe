# DEC-20261218-1d7952 Mobile Slack, Teams and WhatsApp providers in npm packages

**Kind** ADR

**Status** active

**Who** The maintainer decided one package per provider (2026-10-23). The implementing agent chose to keep the Expo app out of the workspace.

**When** 2026-10-24

**What** Slack's, Teams' and WhatsApp's mobile providers live in `packages/provider-slack`, `packages/provider-teams` and `packages/provider-whatsapp`, over `packages/provider-api` for the contract, in a root npm workspace that `apps/mobile` is not a member of; packages ship TypeScript source read as is by Metro, `tsc` and Node, and the app's old paths re-export what moved. `apps/mobile/lib/provider.ts` extends the contract with what only the app's own servers offer; the WhatsApp Expo module stays in the app and is handed to its provider.

**Why** Hoisting the Expo app into the root workspace would move every native dependency path Gradle and autolinking read, for no gain; shipping source avoids a build step to forget; re-exports kept every screen unchanged.

**Where** `package.json` `package-lock.json` `packages/provider-api/package.json` `packages/provider-slack/package.json` `packages/provider-teams/package.json` `packages/provider-whatsapp/package.json` `apps/mobile/lib/provider.ts` `apps/mobile/providers/index.ts` `apps/mobile/package-lock.json` `apps/mobile/lib/emojis.ts` `apps/mobile/lib/downloadResolver.ts` `apps/mobile/lib/whatsappFiles.ts`

**Tests** `.github/workflows/mobile.yml` `apps/mobile/lib/whatsappFiles.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Mobile Slack and Teams leave the app for npm packages (2026-10-24)'. Commits f74315e88 (provider-api), f28783422 (provider-slack). The packages' own tests run through `npm test` at the root in mobile.yml; no test checks the workspace layout itself.

**Revisit** If Expo supports workspaces without moving native paths, or the packages need a build step.

**Alternatives** Keep providers inside `apps/mobile/providers/`; make `apps/mobile` a workspace member; publish built JavaScript.

**Consequences** The app keeps its own lockfile and resolves the packages through the root `node_modules`; the contract never names Vibez or the admin screens.
