# DEC-20261218-4c7ba5 Vibez security changes run under one OS lease and send mail only on a gesture

**Kind** Rule

**Status** active

**Who** unknown, implemented by the implementing agent in 1eab921b2, 0336f621e, b06487b6f, 9c35bbb43 and d08c4f35e.

**When** 2026-10-01

**What** On the desktop every private security operation of a Vibez account (re-authentication proof, TOTP, device sessions, e-mail contact verification and removal, e-mail factor enrolment and one-time code delivery) shares one intent slot per account, held under an OS file lease that spans the HTTP call so GTK and SwiftUI on the same machine never run two at once; the original intent survives a lost acknowledgement, typed codes and former addresses are never stored, and mail is started, retried or resent only by an explicit gesture, never by a read or a resume.

**Why** Two apps sharing one keychain could otherwise interleave a proof and a factor change, a lost answer would make the user start over or send a second mail, and an automatic resend on resume would spend the server's mail budget and flood the inbox.

**Where** `apps/desktop/crates/rv-core/src/native/security.rs#Guard` `apps/desktop/crates/rv-core/src/native/security/email.rs#email_resume` `apps/desktop/crates/rv-core/src/native/security/email/removal.rs#email_remove` `apps/desktop/crates/rv-core/src/native/security/email_settings.rs#factor_email_start` `apps/desktop/crates/rv-core/src/native/security/factor_email.rs#send_email` `apps/desktop/crates/rv-core/src/native/factor_email.rs#Intent` `apps/desktop/macos/Sources/RocketVibe/SecuritySection.swift` `apps/desktop/macos/Sources/RocketVibeKit/SecurityModel.swift` `apps/desktop/macos/Sources/RocketVibeKit/DevicesModel.swift`

**Tests** `apps/desktop/crates/rv-core/tests/native_security.rs` `apps/desktop/crates/rv-core/tests/native_security_access.rs` `apps/desktop/crates/rv-core/tests/native_devices.rs` `apps/desktop/crates/rv-core/tests/native_email.rs` `apps/desktop/crates/rv-core/tests/native_factor_email.rs`

**Evidence** 1eab921b2 (security in GTK, 2026-10-01), ab2b3ec9a (device sessions, 2026-10-01), 0336f621e and b06487b6f (contact verification and removal, 2026-10-02), 9c35bbb43 and d08c4f35e (e-mail factor, 2026-10-02). The server side of the mail budget is recorded separately (e-mail budget backstop); who asked for the client lease is not recorded.

**Revisit** When the desktop runs a single process for GTK and SwiftUI, replace the file lease by an in-process lock.
