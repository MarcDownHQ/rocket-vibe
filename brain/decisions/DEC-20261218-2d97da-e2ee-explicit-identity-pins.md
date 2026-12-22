# DEC-20261218-2d97da E2EE trust is explicit: pins, certificates and no silent new root

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 654d5ac51).

**When** 2026-10-03

**What** Each account signs its devices with a client-owned root; peers are pinned explicitly and persistently, reading peers never accepts a new root, and only authenticated withdrawals from an already pinned root are learned implicitly. A device's vault selection is never created by a read, and a renewal keeps the accepted baseline until its registration is acknowledged; only signed public ceremony material crosses the mobile bridge.

**Why** Silently accepting a changed root is exactly the attack end-to-end encryption must surface (a server inserting its own key).

**Where** `crates/rv-crypto/src/identity.rs#Issuer` `crates/rv-crypto/src/account.rs#Coordinator` `crates/rv-crypto/src/account/peers.rs#RootChoice` `crates/rv-crypto/src/installation.rs#Installation` `crates/rv-crypto/src/account/renewal.rs#renew` `crates/rv-crypto-mobile/src/identity.rs` `crates/rv-crypto-mobile/src/peers.rs`

**Tests** `crates/rv-crypto/src/identity/tests.rs` `crates/rv-crypto/src/installation/tests.rs` `crates/rv-crypto/src/account/renewal/tests.rs`

**Evidence** Commits 654d5ac51 ("certify devices and persist explicit identity trust"), e4a40daf0 (account ceremony), ed57f9675 (peer review), 28776ff06 (installation), b447d48f3 (renewal); crates/rv-crypto/IDENTITY.md and ENROLLMENT.md.

**Revisit** If key transparency or a third-party directory is introduced.
