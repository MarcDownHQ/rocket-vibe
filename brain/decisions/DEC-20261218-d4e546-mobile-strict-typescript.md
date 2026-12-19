# DEC-20261218-d4e546 The mobile app type-checks strictly with explicit .ts imports

**Kind** Rule

**Status** active

**Who** The maintainer set strict TypeScript with zero implicit any as a non-negotiable constraint of the project.

**When** 2026-07-10

**What** `apps/mobile` compiles under `strict` with zero implicit `any`, imports modules with their `.ts` extension (`allowImportingTsExtensions`), loads Node's types and includes the provider packages' source (`packages/*/src`); `npx tsc --noEmit` runs on every mobile change.

**Why** Explicit `.ts` imports let Node run the same modules for the tests without a build step; the provider packages ship TypeScript source, so the app's compiler is what type-checks them; strictness forces every server document to be narrowed before use.

**Where** `apps/mobile/tsconfig.json`

**Tests** `.github/workflows/mobile.yml` runs npx tsc --noEmit

**Evidence** The constraint is stated in the project's standing instructions ('Strict TypeScript, zero implicit any'); the tsconfig dates from the Expo skeleton c0d6a4a3e (2026-07-10); the packages' include came with the provider packages (see DEC-20261218-1d7952). No dedicated test beyond the CI type-check.

**Revisit** If the mobile tests stop running the source directly under Node, or the provider packages start shipping compiled output.
