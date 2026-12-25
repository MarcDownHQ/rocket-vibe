# DEC-20261225-fa8294 The iPhone app goes to TestFlight, signed by hand

**Kind** Rule

**Status** active

**Who** The maintainer asked for the iPhone app on TestFlight, for internal testers only. The signing design is an agent default.

**When** 2026-12-25

**What** A `mobile-v*` tag, or a dispatch of the mobile workflow with `testflight`, archives the iOS app for iPhones and uploads it to App Store Connect for internal testers. `RV_IOS_STORE_BUILD` turns a prebuild into a store build: the Release configuration of every target is signed with the team's Apple Distribution certificate and a profile named `RocketVibe App Store <target>`, and push uses Apple's production environment. The build number is the workflow's run number and attempt. The upload is marked for internal testing only. The GitHub release does not wait for it. The app declares nothing about encryption: App Store Connect asks for each build, and the maintainer answers.

**Why** Xcode's automatic signing on a fresh runner needs an Admin API key and a registered iPhone, and leaves a new development certificate behind at each run. A stored certificate and named profiles need only the key the repository already has. Internal testing needs no Apple review, which the unofficial Slack, Teams and WhatsApp clients may not pass. The app has its own end-to-end encryption, so the export answer is a legal statement that no default should make.

**Where** `apps/mobile/plugins/with-ios-store-signing.js` `apps/mobile/scripts/ios-profiles.mjs` `apps/mobile/scripts/ios-testflight.sh` `apps/mobile/app.json` `.github/workflows/mobile.yml`

**Tests** `apps/mobile/plugins/with-ios-store-signing.test.mjs`; `apps/mobile/scripts/ios-testflight.sh` checks the archive's extensions, signature and push environment before the upload.

**Evidence** A prebuild on Linux with a build number gives the four targets their profile, the same build number and the production push entitlement; without one it keeps automatic signing. No build has reached Apple yet.

**Revisit** When testers outside the team are wanted: a build marked internal can never be given to them, and Apple reviews the first external one. When the certificate or the profiles expire, after a year.
