# DEC-20261218-d5f82e The desktop is Rust with a UI-free core

**Kind** ADR

**Status** active

**Who** The maintainer.

**When** 2026-09-22

**What** The desktop app is Rust: rv-core ports the mobile lib, whose tests are its spec, and holds the display rules both desktop UIs need (timeline grouping, room avatar rule, i18n table) so they are written once.

**Why** GTK and SwiftUI front ends must behave the same, and the mobile tests already specify the protocol behaviour.

**Where** `apps/desktop/crates/rv-core/src/lib.rs`; `apps/desktop/crates/rv-core/src/timeline.rs`; `apps/desktop/crates/rv-core/src/i18n.rs`. `apps/desktop/crates/rv-gtk/Cargo.toml` `apps/desktop/crates/rv-gtk/src/main.rs` `apps/desktop/crates/rv-gtk/src/message_list.rs` `apps/desktop/crates/rv-gtk/src/markdown_view.rs` `apps/desktop/crates/rv-gtk/src/thread.rs` `apps/desktop/crates/rv-gtk/src/details.rs` `apps/desktop/crates/rv-gtk/src/cards.rs`; `apps/desktop/macos/Sources/RocketVibe/ThreadView.swift`; `apps/desktop/macos/Sources/RocketVibeKit/Formatting.swift`

**Tests** `apps/desktop/scripts/build.sh` runs fmt, clippy and the rv-core tests; `.github/workflows/desktop.yml`.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. rv-core created in 6c533cd78 (2026-09-22).

**Revisit** If a front end needs a rule rv-core cannot express without UI types.

**Alternatives** A Qt 6 / C++ port (tried as an experiment); writing rules in each UI.

**Consequences** Every UI-independent rule goes into rv-core; front ends only draw.
