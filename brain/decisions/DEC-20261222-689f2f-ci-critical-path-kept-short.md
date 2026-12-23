# DEC-20261222-689f2f The longest CI jobs avoid idle waits and repeated builds

**Kind** Rule

**Status** active

**Who** The maintainer asked for a shorter wait between a push and a mergeable pull request without weaker checks (2026-12-22); the implementing agent chose the means.

**When** 2026-12-22

**What** Desktop `linux` links its test binaries with mold (`mold -run`), and only them: the release build keeps the distribution's linker. Its `dnf` and `lint`'s leave a mirror slower than 100 kB/s for 20 s (`minrate`, `timeout`). The iOS job compiles the Rust engines in their own step before Xcode, whose script then finds them built. The WhatsApp engine's nextest profile starts its longest tests first. A test closes the clients and calls it opens, so its process ends with its last assertion.

**Why** Linking about 60 test binaries with GNU ld took half of the desktop build's CPU time (16 minutes against 8 with mold, measured on 4 cores in the same Fedora image). `dnf` stays by default with any mirror above 1 kB/s: on 2026-12-23 one at 15 KiB/s held `linux` for 83 minutes, out of 88. Booting the simulator behind the build was tried and dropped: on a three-core runner the steps beside it took nine minutes more, for the four it saved. The WhatsApp suite ended on a single 90 s test started last. Two mobile test files left a 90 s ring timer and a 60 s socket watchdog behind, two and a half minutes of idle waiting in every mobile run.

**Where** `.github/workflows/desktop.yml` `.github/workflows/mobile-ios.yml` `apps/mobile/scripts/ios-native.sh` `crates/rv-whatsapp/.config/nextest.toml` `packages/provider-teams/src/calling.test.ts` `apps/mobile/lib/ddp.test.ts`

**Tests** `apps/mobile/lib/ddp.test.ts` `packages/provider-teams/src/calling.test.ts` `.github/workflows/mobile-ios.yml`

**Evidence** Actions API timings of 2026-12-07 to 2026-12-20, and the iOS runs of 2026-12-22 with and without the early boot; `ddp.test.ts` went from 60.4 s to 1.8 s and `calling.test.ts` from 92.6 s to 2.5 s with the same number of tests; against a mirror held to 15 KiB/s, installing gcc and rust took 81 s with the two options and had not finished after 150 s without.

**Revisit** When Fedora's Rust links with a fast linker by default.
