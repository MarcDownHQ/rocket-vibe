# DEC-20261218-5b7d73 Post-readonly holders keep the composer in a read-only room

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 8c817d57d.

**When** 2026-10-11

**What** In a read-only Rocket.Chat room the composer stays when my global or room roles grant post-readonly (owners and moderators by default), whom the server lets post.

**Why** Hiding the composer for everyone in a read-only room left announcers unable to post.

**Where** `apps/mobile/ui/postReadonly.ts#useMayPostReadonly`

**Tests** `.github/workflows/mobile.yml` type-checks and lints the hook; no dedicated test exists.

**Evidence** Commit 8c817d57d (2026-10-11); brain/features/composer.md.

**Revisit** If Rocket.Chat changes how read-only rooms are posted to.
