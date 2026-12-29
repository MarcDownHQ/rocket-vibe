# DEC-20261218-d0e5c9 Desktop logs stay small and the previous run's log is kept

**Kind** Rule

**Status** active

**Who** unknown, implemented in b77a9af9c and 9b9a5f927.

**When** 2026-09-29

**What** GLib and GTK messages are written once when repeated back to back, then counted, and the whole output stops at a cap; the log of this run and of the one before it, and every panic with its backtrace (`crash.log`), are kept where the user can reach them, on Windows in the local app data folder rather than the cache.

**Why** A GTK critical fired on every window message once filled a log with four million copies; Windows has no console and Disk Cleanup empties GLib's cache folder, so traces to send after a crash must live elsewhere.

**Where** `apps/desktop/crates/rv-desktop/src/logs.rs` `apps/desktop/crates/rv-desktop/src/crashlog.rs`

**Tests** `apps/desktop/crates/rv-desktop/src/logs.rs`

**Evidence** Commits b77a9af9c (2026-09-29, crash log, and the logs within reach) and 9b9a5f927 (2026-09-30, repeats counted, output cap). logs.rs has inline tests of the limiter; crashlog.rs has none.

**Revisit** If logs are ever sent automatically, which would need consent and redaction.
