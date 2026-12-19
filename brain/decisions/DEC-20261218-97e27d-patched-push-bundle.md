# DEC-20261218-97e27d The server bundle is patched so official apps keep their push

**Kind** Rule

**Status** active

**Who** The maintainer, as the target server's administrator.

**When** 2026-09-24

**What** docker/patch-push.mjs patches the Rocket.Chat bundle to route only appName rocket-vibe tokens natively and leave others on the gateway, and adds an apns block for iOS.

**Why** Rocket.Chat's gateway versus native choice is global; without the patch, enabling native push would cut the official apps' push.

**Where** `docker/patch-push.mjs`; `docker/compose.yml` mounts the patched bundle per version.

**Tests** `.github/workflows/mobile.yml` exercises the push plugins; the patch itself has no dedicated test.

**Evidence** Moved from brain/decisions.md, section 'Push'. Implemented in 4a3770b9b (2026-09-24); not yet verified on the target server (docs/PUSH.md).

**Revisit** On every Rocket.Chat upgrade of the target server, or if Rocket.Chat routes push per app id natively.
