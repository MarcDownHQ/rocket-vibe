# DEC-20261218-6a9389 rv-crypto is tested on Linux, Windows and macOS with real keystores

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commits 46377b8db and 07ed01232).

**When** 2026-10-24

**What** CI runs rv-crypto's fmt, clippy and tests with both features on Linux, Windows and macOS through nextest (eight at a time on Windows, the slowest first per `.config/nextest.toml`), plus `delivery_smoke` against a real server and PostgreSQL.

**Why** The vault depends on each OS's keychain and file locking, which only a real run on that OS exercises, and the slow MLS tests exceeded the Windows runner's time unless scheduled first.

**Where** `crates/rv-crypto/.config/nextest.toml` `crates/rv-crypto/examples/delivery_smoke.rs`

**Tests** `.github/workflows/native-server.yml`

**Evidence** Commits 46377b8db (delivery_smoke, 2026-10-04) and 07ed01232 (nextest profile, 2026-10-24). brain/architecture/shared-crates.md, rv-crypto.

**Revisit** If a platform drops out of the desktop or mobile targets.
