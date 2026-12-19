# DEC-20261218-6acead Mobile lib and db modules use erasable TypeScript only

**Kind** Rule

**Status** active

**Who** unknown who chose the lint rule; implemented in 9fbbb1f06 after the trap was hit twice.

**When** 2026-07-10

**What** `apps/mobile/eslint.config.js` extends Expo's flat config and forbids parameter properties and `enum` in `lib/` and `db/`, whose modules Node must load by stripping types for the tests; `npm run lint` runs in CI with the React hooks rules as errors.

**Why** Node only strips types and refuses syntax that emits code, so a single parameter property made a module, and every test importing it, unloadable; it happened twice before the rule existed.

**Where** `apps/mobile/eslint.config.js`

**Tests** `.github/workflows/mobile.yml` runs npm run lint

**Evidence** Commit 9fbbb1f06 (2026-07-10): the sync engine used a parameter property, 'same trap as in 1.6', the rule was added and checked on a trap file. No dedicated test.

**Revisit** If Node gains full TypeScript transformation, or the tests move to a compiling runner.
