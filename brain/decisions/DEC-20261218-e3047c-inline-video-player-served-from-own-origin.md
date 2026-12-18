# DEC-20261218-e3047c The inline video player is a page of ours served from a reserved origin

**Kind** Rule

**Status** active

**Who** unknown, implemented in 17a592b39.

**When** 2026-10-01

**What** On the desktop an embedded video plays in a page of ours that holds the provider's embed in an iframe, served from `ORIGIN` (`https://player.rocket-vibe.invalid`, a name that resolves nowhere) which each web engine hands over itself, so the iframe's requests carry that origin as Referer; the window stays on that page, and a link the user follows out of the player opens in the browser.

**Why** YouTube refuses an embed loaded without a Referer (error 153), which a page loaded from a string or opened directly never sends; a reserved `.invalid` name gives a Referer without exposing or contacting any real host.

**Where** `apps/desktop/crates/rv-core/src/player.rs#ORIGIN` `apps/desktop/crates/rv-core/src/player.rs#navigation`

**Tests** `apps/desktop/crates/rv-core/src/player.rs` inline unit tests, run by `.github/workflows/desktop.yml`

**Evidence** 17a592b39 (inline video player, 2026-10-01); the YouTube error 153 behaviour is stated in the module doc. Who asked for inline playback is not recorded; the mobile WebView limits are a separate record.

**Revisit** When the providers' embeds stop requiring a Referer, or a native player can play them, drop the page.
