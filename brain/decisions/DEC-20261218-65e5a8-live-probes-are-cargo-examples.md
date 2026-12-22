# DEC-20261218-65e5a8 Live protocol probes are cargo examples that print no secret

**Kind** Rule

**Status** active

**Who** Unknown who decided; the probes were written by the implementing agents, first in b7e21980a.

**When** 2026-10-22

**What** Probes against real Teams and Slack services are cargo examples beside the crate they exercise, run by hand and compiled by CI's `clippy --all-targets` but never run there. They touch only the user's own account (read-only, or Microsoft's echo test call, which rings no one), keep tokens in `~/.cache/rv-teams-probe/` outside the repository, and print shapes, counts, ids or hashes, or at most the user's own data, never a token; `canvas-probe` is the offline half of a live canvas check, working on captured files.

**Why** There is no test tenant or spare account (DEC-20261218-735985), so private-protocol facts are probed on the user's own account, and the output must be safe to paste into the brain or a commit.

**Where** `crates/rv-teams/examples/teams-authz.rs` `crates/rv-teams/examples/teams-echo.rs` `crates/rv-teams/examples/teams-feed.rs` `crates/rv-teams/examples/teams-foci.rs` `crates/rv-teams/examples/teams-ic3.rs` `crates/rv-teams/examples/teams-live-probe.rs` `crates/rv-teams/examples/teams-shapes.rs` `crates/rv-canvas/examples/canvas-probe.rs`

**Tests** `.github/workflows/providers.yml`

**Evidence** Commits b7e21980a (teams-shapes, 2026-10-22), 36e27d37c (teams-live-probe, 2026-11-14), cbc02b05c (canvas-probe, 2026-11-04). No dedicated test: providers.yml only compiles the examples. No legacy decision entry.

**Revisit** If a dedicated Teams tenant or Slack workspace becomes available, so probes can run as scheduled checks.
