# DEC-20261218-108000 Vibez client features are proven by disposable pilots with real processes and a real keyring

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent from 997f03fed on.

**When** 2026-10-01

**What** Each Vibez client feature of the desktop apps (sign-in and session reuse, email one-time codes, email settings, security settings, files and emoji, cross-room quotes) is proven by a disposable Compose pilot that runs a real Vibez server and several real GTK or Swift processes, each under a fresh D-Bus session whose own Secret Service is unlocked before the app starts; a restarted process must read its identity and token back from that keyring, never from an injected login, and the keyring must hold only private metadata.

**Why** Restart, lost acknowledgements and secret storage only fail across real processes and a real Secret Service; an app whose first call activates a second, locked keyring daemon loses its saved accounts, which an in-process test never sees.

**Where** `apps/desktop/scripts/unlock-keyring.sh` `apps/desktop/scripts/native-smoke.sh` `apps/desktop/scripts/native-security-smoke.sh` `apps/desktop/scripts/native-email-otp-smoke.sh` `apps/desktop/scripts/native-email-settings-smoke.sh` `apps/desktop/scripts/native-files-smoke.sh` `apps/desktop/scripts/native-quotes-smoke.sh` `apps/desktop/macos/scripts/native-smoke.sh` `apps/desktop/macos/scripts/native-security-smoke.sh` `apps/desktop/macos/scripts/native-email-otp-smoke.sh` `apps/desktop/macos/scripts/native-email-settings-smoke.sh` `apps/desktop/macos/scripts/native-files-smoke.sh`

**Tests** `apps/desktop/macos/Tests/RocketVibeKitTests/NativeProviderTests.swift` `apps/desktop/macos/Tests/RocketVibeKitTests/NativeSecurityTests.swift` `apps/desktop/macos/Tests/RocketVibeKitTests/NativeEmailFactorTests.swift` `apps/desktop/macos/Tests/RocketVibeKitTests/NativeEmailSettingsTests.swift` `apps/desktop/macos/Tests/RocketVibeKitTests/NativeFilesTests.swift` `apps/desktop/macos/Tests/RocketVibeKitTests/NativeEmojiTests.swift`; `.github/workflows/native-server.yml` runs every pilot

**Evidence** Commits 997f03fed and b9d9c13af (first pilots, 2026-10-01), 1eab921b2 and c45cdc696 (security, 2026-10-01), 1f11eba88 and e0ee062d1 (email, 2026-10-02), e11af4182 (quotes, 2026-10-02), 21405c9f5 (files, 2026-10-03), d55ef9f79 (unlock-keyring, 2026-10-12); the pilots' Compose projects are DEC-20261218-8a3d20. The keyring-daemon failure is the reason written in `unlock-keyring.sh`.

**Revisit** If the apps stop storing secrets in Secret Service on Linux, or the pilots move into the server's own integration tests.
