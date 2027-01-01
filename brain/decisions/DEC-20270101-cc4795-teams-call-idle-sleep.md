# DEC-20270101-cc4795 Keep the computer awake during a Teams call

**Kind** Rule

**Status** active

**Who** The maintainer requested reliable Teams calls. The implementing agent chose a system idle sleep request scoped to the running desktop call.

**When** 2027-01-01

**What** GPUI, GTK and SwiftUI request protection from automatic idle sleep for a Teams call. Keep the same request during reconnection and handoff. Release it at the final local or remote end, before waiting for network cleanup. Leave display sleep, screen locking and deliberate sleep under the existing system policy.

**Why** A listener can go a long time without input. Tying the request to a window would keep the computer awake after a failed call. The signalling task spans replacement legs and can end while the window still displays the reason. A dedicated thread makes acquisition and release happen on the same thread on Windows and keeps blocking system calls off the signalling runtime.

**Where** `apps/desktop/Cargo.lock`, `apps/desktop/crates/rv-core/Cargo.toml`, `apps/desktop/crates/rv-core/src/teams_call.rs`, `apps/desktop/crates/rv-core/src/teams_call/awake.rs`, `apps/desktop/crates/rv-core/src/teams_call/running.rs`, `apps/desktop/crates/rv-core/tests/teams_call.rs`, `apps/desktop/macos/Package.swift`, `docs/protocol/rocketchat-inventory.json`, `docs/protocol/rocketchat-inventory.md`.

**Tests** `apps/desktop/crates/rv-core/src/teams_call/awake.rs`, `apps/desktop/crates/rv-core/tests/teams_call.rs`.

**Evidence** The lifecycle test checks normal release and cancellation. The Linux integration test checks the system inhibitor list for synthetic calls, including a delayed leave response. The operating system can deny the request. A failed request must leave calling available.

**Revisit** If another provider needs the same protection or a desktop environment suspends through an active idle inhibitor.
