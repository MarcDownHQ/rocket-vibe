# DEC-20261218-6b6d36 Web video reduction uses WebCodecs with Mediabunny

**Kind** Rule

**Status** active

**Who** Not recorded; implemented in 7bbbea2c8.

**When** 2026-10-11

**What** The web reduces videos with WebCodecs and Mediabunny (MPL-2.0, unmodified, pinned at least two weeks old) loaded only in the reduction worker's chunk, out of the service worker's precache; the CSP keeps `worker-src 'self'`.

**Why** Mediabunny does demux, codec pipeline and MP4 mux in one dependency-free package; the alternatives were mp4box (demux only) plus the deprecated mp4-muxer; MPL-2.0 unmodified only asks its notice ship; allowing blob: workers for alpha merging is not worth it since canvas recordings go out in original quality.

**Where** `apps/web/src/video-reduce.worker.ts` `apps/web/src/video-reduce.ts` `apps/web/src/video-plan.ts` `apps/web/package.json` `apps/web/scripts/licenses.mjs` `apps/web/scripts/build-shell.mjs` `apps/server/src/web.rs#serve`

**Tests** `apps/web/tests/video-reduce.mjs` `apps/web/tests/video-plan.test.ts` `apps/server/src/web.rs` asserts the CSP

**Evidence** Moved from brain/decisions.md, section 'Web video reduction through Mediabunny, 2026-10-11'. 7bbbea2c8 (2026-10-11), brain 60f3c010c.

**Revisit** If Mediabunny's licence or maintenance changes, or browsers ship a native muxer.
