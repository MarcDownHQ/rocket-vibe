# DEC-20261218-aae30c Withdrawing a device is root-signed and permanent once confirmed

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit d8d8e9a83).

**When** 2026-10-05

**What** Withdrawing an enrolled device is a root-signed revocation, previewed then confirmed; once confirmed locally it is permanent, even before the server acknowledges it, and the protected original HTTP intention is replayed until it lands. On the server a withdrawal is durable independently of the HTTP device family, and its receipts belong to the sending controller, never the withdrawn device.

**Why** A lost or stolen device must stop being trusted by peers even if the withdrawing device goes offline mid-way, and the withdrawn device must not be able to read or undo the operation.

**Where** `crates/rv-crypto/src/account/revocations.rs#prepare_withdrawal` `crates/rv-crypto/src/account/revocations.rs#acknowledge_withdrawal` `apps/server/src/e2ee/revocations.rs#revoke` `crates/rv-crypto-mobile/src/withdrawals.rs`

**Tests** `crates/rv-crypto/src/account/revocations/tests.rs` `crates/rv-crypto/src/account/testing.rs` `apps/server/src/e2ee/revocations/tests.rs` `crates/rv-crypto-mobile/src/withdrawals/tests.rs`

**Evidence** Commits d8d8e9a83 ("withdraw enrolled devices through existing settings"), e3a6a8df9 (server revocations).

**Revisit** If a withdrawn device must be restorable.
