# DEC-20261218-e7823f Repository gate runs only the touched apps' own gates

**Kind** Rule

**Status** active

**Who** The maintainer requested the shared baseline; the implementing agent chose how its project-owned lint and test hooks map onto the apps.

**When** 2026-12-19

**What** The baseline's project-owned hooks `.repo/lint` and `.repo/test` run each app's existing gate (mobile `npm run typecheck`/`lint`/`test`, web `check`/`format:check`/`test`, the root npm workspace, `apps/server/scripts/check.sh`, `apps/desktop/scripts/build.sh`, website `check`), only for the areas `.repo/areas` finds changed since `BASE_REF` (default `origin/master`), every area with `RV_ALL=1` or when no merge base exists; `.mise.toml` pins only shellcheck, which lints those three scripts.

**Why** Each app already owns a gate CI trusts, so the hooks reuse it rather than restating it, and scoping keeps a docs-only change from starting the desktop Docker build; node and rust stay pinned where the apps already pin them (the workflows' `node-version` and `dtolnay/rust-toolchain@1.97.1`, the desktop build container), so pinning them again in `.mise.toml` would create a second source that could disagree.

**Where** `.repo/areas` `.repo/lint` `.repo/test` `.mise.toml`

**Tests** `mise-tasks/check` runs `.repo/lint`; `mise-tasks/gate` runs `.repo/test`

**Evidence** Introduced with the baseline in e77a5962b; the scoping and the shellcheck-only pin are agent defaults, no dedicated test exists beyond the tasks that call the hooks.

**Revisit** When a new app or shared crate joins the repository (add its area), or if CI and the local gate disagree about what an app's gate is.
