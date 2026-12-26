# rocket-vibe

Chat clients for Rocket.Chat, Mattermost / kChat, Slack, Teams, WhatsApp and our own Vibez server, and that server, in one monorepo: Android (`apps/mobile`, Expo / React Native, commands run from there), desktop (`apps/desktop`: UI-free `rv-core`, GPUI `rv-gpui`, SwiftUI `macos/`; every build in the Fedora container through `apps/desktop/scripts/build.sh`), web (`apps/web`, shipped inside the server), the Vibez server (`apps/server`), shared Rust (`crates/`), provider packages (`packages/`) and the site (`website/`). [GUIDE.md](GUIDE.md) has the layout, versions and releases, the environment and the shell traps.

Start at [brain/BRAIN.md](brain/BRAIN.md) and navigate by its indexes, not by grepping the tree. The brain describes every app without the source; the code wins when they disagree, and the branch that makes a page wrong fixes it. Probed server behaviour lives in [Rocket.Chat facts](brain/architecture/rocket-chat-facts.md) and [Mattermost and kChat facts](brain/architecture/mattermost-facts.md): read them before touching a provider, and add a newly probed fact there first, in the branch that relies on it.

## Decisions

Use `mise run why -- <path, symbol, ID or phrase>` before changing a rule. Record who decided what, when, where and why in the [register](brain/decisions/README.md): `mise run decision new <slug>` for a rule, `--adr` appended for an architecture decision, following the [brain skill](.claude/skills/brain/SKILL.md). Separate the maintainer's requirements from an agent's defaults and keep existing IDs. The repository is public: no private request, name or chat link in a record. Every tracked file outside narrative Markdown is cited by an active record; a changed file is covered by a new or edited record, or the commit body says `Decision: DEC-…` or `Decision-unchanged: path | reason`.

## Parity

The four apps (Android, GPUI, SwiftUI, web) aim at the same features and none is the reference: what one app does first, the others owe. [brain/parity.md](brain/parity.md) keeps the count, one row per feature with each app's status (`done`, `partial`, `missing`, `mapped`, `n/a`); the web app speaks to the Vibez server only, so another server's feature is `n/a` there.

- A visible feature or fix reaches all four apps in the same branch, or its row says which app owes what (`partial` or `missing`, with what is missing, repeated under Open debt). Never neither.
- The row moves in the same branch as the change, both ways: a new feature adds its row with all four statuses, an app that catches up sets `done` and leaves Open debt.
- `mapped` only when the platform meets the same need another way, and the note says how. An unintended difference is debt.
- Statuses are checked in the four apps' code, never in a changelog or memory.
- Enforced: `.repo/parity.py` (run by `.repo/lint`) rejects a row without a valid status per app or an owed cell without a note, and `brain/impact.json` maps every app's interface code to `brain/parity.md`, so the gate fails a branch that changes it without touching the page or saying why in the commit body: `Brain-unchanged: brain/parity.md | reason`.

## Invariants

- Native components and modules by default. No UI kit (NativeBase, Tamagui, gluestack, RN Paper), no `react-native-markdown-display`, no `@gorhom/bottom-sheet` (sheets are native `formSheet`), no pure-JS polyfill for heavy work (crypto goes through `react-native-quick-crypto`). No WebView beyond the bounded exceptions of `ROADMAP.md` §4.2 (the locked-origin call screen, the kChat / Slack sign-in page). Every UI dependency is justified in its commit against §4.2. A native module needs a dev-client rebuild.
- A click or tap outside any dialog, alert, sheet or overlay closes it like Escape or Cancel, in every app, never running the action or losing typed input (maintainer decision, 2026-10-07). A modal that cannot is a bug.
- `apps/mobile/android/` and `ios/` are generated (CNG): native customisation goes through a config plugin. Android builds are local (`expo prebuild` + `./gradlew`), never EAS.
- No secret in the repository; `.example` files document them.
- Strict TypeScript with no implicit `any`. New Architecture is mandatory (React Native 0.82+ ignores `newArchEnabled=false`).
- REST to act, DDP to listen: no DDP method calls on Rocket.Chat.

## Completion

- Multi-commit work goes on its own branch in a `wt` worktree. Layered commits with the branch name in brackets: mechanical, then behaviour, then tests and docs (`docs(brain): …` for pages and parity rows).
- Every visible change gets an entry under "Unreleased" in `apps/<app>/CHANGELOG.md` (`apps/server/CHANGELOG.md` for the server and the web client), in English.
- Run `mise run check` while editing. On the committed branch, `git fetch origin master` then `BASE_REF=origin/master mise run gate` (decisions and brain of the range, `.repo/lint`, `.repo/test` for the touched apps, the scan of new findings). `mise run audit` checks the whole history. Prove a change by running it: a real launch for app code.
- Use the shared `babysit-pr` skill. For every change open a topic branch PR on `MarcDownHQ/rocket-vibe`. Make it ready, verify CI and required approvals, then merge through GitHub with a merge commit to preserve the layers. Verify the resulting master and its workflows. Never push directly to master.
- Local review still requires an explicit request. When requested, use at most one initial review and one delta.
- The two-attempt limit covers OCR across the PR, including failures.
  A corrective push can cause an automatic CodeRabbit reaction. Respect
  its shared slot and push without asking again when delivery is authorized.
  Keep fixing verified defects after the last delta, especially High and
  Critical findings from any reviewer. Coordinate one batch per head,
  add regression evidence, run the gate and push the branch without asking
  for another review. Recheck earlier findings and the full corrective diff
  from the last reviewed SHA. Never waive required checks or approvals.
- Releases go through the [release skill](.claude/skills/release/SKILL.md), one version per app.
- `.repo/` except `lint`, `test`, `areas` and `parity.py`, `mise-tasks/`, `CLAUDE.md`, `brain/decisions/README.md`, the brain skill and `.github/workflows/{baseline,evidence}.yml` belong to the shared baseline: change them there, never here.
