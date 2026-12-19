# DEC-20261218-c9b03b Web calls follow GTK's call page and are proven with real audio

**Kind** Rule

**Status** active

**Who** unknown, implemented in 4589e8ed8, 05c6bd242 and a645c0f3e.

**When** 2026-10-09

**What** The browser call page uses GTK's tile grid (16:9 tiles, 12 px gaps, last row centred), its listening and microphone controls, and its screen-share dialog with 720p, 1080p or 1440p at 15, 30 or 60 fps (1080p at 15 fps by default, remembered per browser); voice rooms are created, configured and disabled through the server's revisioned settings; connection tests in Firefox and Chromium exchange real audio RTP, and an actual ICE timeout reports the native failure, releases the pending call and allows a retry.

**Why** A reachable SFU WebSocket does not prove media flows, so only real RTP counts as connected; GTK's layout and defaults keep one call experience across apps.

**Where** `apps/web/src/voice-grid.ts#tileLayout` `apps/web/src/voice-share.ts#savedQuality` `apps/web/src/voice-audio.ts#MicrophoneGain` `apps/web/src/ui/voice.tsx#paintVoiceControls` `apps/web/src/voice-parity.css`

**Tests** `apps/web/tests/voice-grid.test.ts` `apps/web/tests/voice-connection.mjs` `apps/web/tests/voice-room-settings.mjs`

**Evidence** 4589e8ed8 (2026-10-09, GTK voice page), 05c6bd242 (2026-10-09, screen share and sound controls), a645c0f3e (2026-10-09, connection failures and Firefox calls), aac0ed47c (2026-10-12, voice room settings); brain/architecture/web-client.md, 'Media and security'.

**Revisit** If GTK's call page changes layout or share presets, or the LiveKit SDK exposes connection quality the tests could use instead.
