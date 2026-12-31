# DEC-20261231-a82ce1 Teams' video sources stay unnamed

**Kind** Rule

**Status** active

**Who** The maintainer requires that camera and screen reach both sides of a Teams call. The implementing agent found the defect and chose the fix.

**When** 2026-12-31

**What** The plain SDP given to libwebrtc for a Teams call names no video source: every `a=ssrc` and `a=ssrc-group` line of a video section is left out, in an offer and in an answer, on the desktop and on mobile. The audio section keeps its own, which it needs.

**Why** A camera or a shared screen could freeze on its last picture for the rest of the call when either side started or stopped a video. While a call is negotiated anew, libwebrtc stops its receivers for a moment. A video packet that comes then is taken for one of an unnamed source. libwebrtc fails to make a stream that already exists, and still wires that stream to where unnamed sources are shown. With the source named, that is nowhere, so its pictures are decoded and dropped. With no source named it is the right place, and the same packet does no harm. Group calls already went without. Asking for the sink again after each negotiation would also work, but libwebrtc offers no way to do it.

**Where** `crates/rv-teams/src/sdp.rs#plain_section`, `packages/provider-teams/src/calling.ts#plainSection`, `apps/desktop/voice/src/call.rs#print_stats`

**Tests** `crates/rv-teams/src/sdp.rs`, `packages/provider-teams/src/calling.test.ts`, `apps/desktop/crates/rv-core/tests/teams_media.rs`

**Evidence** 2026-12-31, two real sidecars, four tests at once on two cores: before, 5 of 32 runs lost a picture for good; after, none of 32. libwebrtc's own log showed the pictures decoded with nowhere to go. See [native calls](../architecture/native-calls.md#teams-calls-placed-from-a-chat-audio-2026-11-06).

**Revisit** When libwebrtc no longer resets the sink of a stream it could not make (`ReCreateDefaultReceiveStream`), or when another provider's calls, whose sources are still named, show the same freeze.
