# DEC-20261222-689f2f The longest CI jobs avoid idle waits and repeated builds

**Kind** Rule

**Status** active

**Who** The maintainer asked for a shorter wait between a push and a mergeable pull request without weaker checks (2026-12-22); the implementing agent chose the means.

**When** 2026-12-22

**What** Desktop `linux` links its test binaries with mold (`mold -run`), and only them: the release build keeps the distribution's linker. The iOS job boots its simulator first, behind the build, and compiles the Rust engines in their own step before Xcode, whose script then finds them built. The WhatsApp engine's nextest profile starts its longest tests first. A test closes the clients and calls it opens, so its process ends with its last assertion.

**Why** Linking about 60 test binaries with GNU ld took half of the desktop build's CPU time (16 minutes against 8 with mold, measured on 4 cores in the same Fedora image). The simulator's first boot kept the iOS job waiting for four minutes after the build. The WhatsApp suite ended on a single 90 s test started last. Two mobile test files left a 90 s ring timer and a 60 s socket watchdog behind, two and a half minutes of idle waiting in every mobile run.

**Where** `.github/workflows/desktop.yml` `.github/workflows/mobile-ios.yml` `apps/mobile/scripts/ios-simulator-device.sh` `apps/mobile/scripts/ios-simulator-launch.sh` `apps/mobile/scripts/ios-native.sh` `apps/mobile/scripts/ios-simulator-build.sh` `crates/rv-whatsapp/.config/nextest.toml` `packages/provider-teams/src/calling.test.ts` `apps/mobile/lib/ddp.test.ts`

**Tests** `apps/mobile/lib/ddp.test.ts` `packages/provider-teams/src/calling.test.ts` `.github/workflows/mobile-ios.yml`

**Evidence** Actions API timings of 2026-12-07 to 2026-12-20; `ddp.test.ts` went from 60.4 s to 1.8 s and `calling.test.ts` from 92.6 s to 2.5 s with the same number of tests.

**Revisit** When Fedora's Rust links with a fast linker by default, or a runner image ships booted simulators.
