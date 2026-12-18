# DEC-20261218-46079e Experimental providers stay behind a nine-tap unlock

**Kind** Rule

**Status** active

**Who** The maintainer requested the hidden unlock (2026-10-09). The two-second gap is an implementation choice of unrecorded authorship.

**When** 2026-10-09

**What** Slack and Teams, the experimental provider kinds, are hidden on the login screen until its icon is activated nine times with no gap over two seconds; the device keeps the unlock across launches, and a Hide experimental integrations link removes it. The gate controls discoverability, not authorization.

**Why** Unqualified providers stay out of ordinary users' reach while remaining testable on a real device.

**Where** `apps/mobile/lib/experimentalUnlock.ts#ExperimentalUnlock`, `apps/mobile/app/login.tsx`, `apps/desktop/crates/rv-gtk/src/experimental_preview.rs#Preview.unlock`, `apps/desktop/crates/rv-gtk/src/login.rs#smoke_experimental_unlock`, `apps/desktop/crates/rv-ffi/src/slack.rs#set_experimental_providers`, `apps/desktop/macos/Sources/RocketVibe/LoginView.swift` `website/src/scripts/unlock.ts` (the showcase site hides the same networks behind the Konami code or nine clicks on its rocket); `apps/mobile/ui/experimentalProviders.ts`

**Tests** `apps/mobile/lib/experimentalUnlock.test.ts`, `apps/desktop/crates/rv-gtk/src/smoke.rs` (eight taps do not unlock, the ninth does and persists), `apps/desktop/scripts/smoke.sh`

**Evidence** Moved from brain/decisions.md, section 'Experimental provider access'. Commits fe4874982 (hidden Slack preview) and a983fbc42 (2026-10-09). The legacy entry's 'transient reads first' stage is history: Slack and Teams are now saved account kinds behind the same unlock.

**Revisit** When Slack or Teams leaves the experimental tier.
