# DEC-20261218-a2d41c Vibez speaks SMTP only over verified TLS

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 8192acff7).

**When** 2026-10-01

**What** The SMTP configuration offers only `starttls` and `implicit_tls`, both requiring a certificate trusted for the configured host; there is no plaintext mode, so an untrusted relay or a certificate for another host never receives credentials or a code.

**Why** E-mails carry sign-in and recovery codes; a downgrade or a hijacked relay would hand them out.

**Where** `apps/server/src/mail.rs#TlsMode`

**Tests** `apps/server/src/mail/tls_tests.rs` `apps/server/tests/fixtures/mail-*`

**Evidence** Commit 8192acff7 adds the TLS tests and their self-signed certificate fixtures (`mail-cert.der`, `mail-cert.pem`, `mail-key.der`, test-only keys).

**Revisit** If an operator needs a local relay on loopback without TLS.
