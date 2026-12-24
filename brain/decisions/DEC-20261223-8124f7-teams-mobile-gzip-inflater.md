# DEC-20261223-8124f7 The mobile app inflates Teams pushes in TypeScript

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of the Teams audit to be fixed (2026-12-23); an agent chose the rules below.

**When** 2026-12-23

**What** `provider-teams` carries its own gzip reader for the zipped bodies Teams pushes (`cp` fields, zipped frames and call bodies), refusing anything that inflates beyond 1 MiB. No dependency is added.

**Why** React Native has no `DecompressionStream`, and its JavaScript engine offers no zlib. These bodies are a few kilobytes at most, so a native module, or a general compression package, would cost a rebuild and a dependency for one small read. This is not the heavy work the no-polyfill rule is about.

**Where** `packages/provider-teams/src/gzip.ts` `packages/provider-teams/src/trouter.ts` `packages/provider-teams/src/calling.ts`

**Tests** `packages/provider-teams/src/reliability.test.ts`

**Evidence** Checked against bodies packed by Node's zlib with stored, fixed and dynamic blocks.

**Revisit** If React Native gains `DecompressionStream`, or a native inflater joins the app for another reason.
