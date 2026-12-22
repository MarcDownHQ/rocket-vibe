# DEC-20261218-8a3d20 Real-client pilots run on disposable benches with fixture-only policies

**Kind** Rule

**Status** active

**Who** unknown, implemented in 997f03fed and 9916c7c85, then one overlay per pilot.

**When** 2026-10-01

**What** Desktop and mobile pilots against Vibez run in their own disposable Docker Compose projects (`docker/compose.native-pilot.yml` plus one overlay per scenario: security, files, email OTP, email settings, Swift OTP), separate from the development database and with no host ports or real account; time-dependent paths (expiring sessions, aged OTPs and devices) are reached by fixture-only SQL triggers and seeds applied to the pilot database, and the pilot scripts refuse any database but the disposable one and never print codes or tokens.

**Why** The clients' renewal, recovery and second-factor paths must be exercised in the shipped apps, and a production-only test endpoint or a shortened server timer would be a backdoor left in the binary; ageing rows in a throwaway database keeps the server unchanged, and the scripts' database guard keeps a pilot off real data.

**Where** `docker/compose.native-*.yml` `scripts/native-*.sql` `scripts/native-email-mobile-pilot.ts` `scripts/native-email-settings-mobile-pilot.ts` `scripts/native-factor-email-mobile-pilot.ts` `scripts/native-email-otp-desktop-seed.ts` `scripts/native-email-pilot-relay.mjs` `scripts/native-factors-pilot-proxy.mjs` `scripts/native-factors-pilot-seed.ts` `scripts/native-quotes-gtk-seed.ts` `scripts/native-room-controls-seed.ts` `scripts/native-operator-recovery-smoke.mjs`

**Tests** `.github/workflows/native-server.yml` brings up the pilot projects, whose compose services run the check SQL (`scripts/native-session-pilot-check.sql` and the other check SQL files) against the pilot database

**Evidence** `scripts/native-session-pilot.sql` (9916c7c85, 2026-10-01) states the intent: renewal exercised "in the actual clients without a production-only test endpoint"; `docker/compose.native-pilot.yml` arrives in 997f03fed (2026-10-01). Who chose the approach is not recorded.

**Revisit** If the server gains a supported clock or expiry override for tests, or if a pilot needs a real external service (mail, push).
