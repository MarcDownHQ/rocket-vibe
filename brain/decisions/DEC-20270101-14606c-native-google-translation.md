# DEC-20270101-14606c Native Google translation

**Kind** Rule

**Status** active

**Who** The maintainer chose the Google batch endpoint on mobile and desktop and kept the existing browser endpoint. The agent chose the response checks.

**When** 2027-01-01

**What** After the experimental unlock, send one MkEWBc request per translation to translate.google.com on native clients. Keep the web client on translate.googleapis.com. Never retry through a second service. Leave Google Cloud Translation unchanged.

**Why** A sample request to the old endpoint redirected to a challenge. The batch endpoint returned a translation but did not allow the browser origin to read it. Both endpoints are unofficial.

**Where** `apps/desktop/crates/rv-core/src/translation.rs#google_reply`, `packages/message-actions/src/translation.ts#googleBatch`, `apps/mobile/ui/personalActions.ts#AccountActions`

**Tests** `apps/desktop/crates/rv-core/src/translation.rs#native_google_form_and_framed_response`, `apps/mobile/lib/translation.test.ts`

**Evidence** Anonymous form posts with sample text on 2027-01-01 returned a prefixed JSON array with a nested string in the MkEWBc frame. The third field of each segment marked a preceding space in English and French, and was null between Japanese sentences. The response to a cross-origin request lacked Access-Control-Allow-Origin.

**Revisit** When the RPC contract or browser origin policy changes.
