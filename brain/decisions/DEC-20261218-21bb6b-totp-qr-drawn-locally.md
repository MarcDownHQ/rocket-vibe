# DEC-20261218-21bb6b The authenticator QR code is drawn on the device

**Kind** Rule

**Status** active

**Who** unknown, implemented in 6fce40507 (web) and dc016a1a6 (mobile).

**When** 2026-10-12

**What** Setting up an authenticator shows the `otpauth://totp/` URI as a QR code computed locally by the `uqr` encoder (MIT), drawn as one SVG path with a four-module quiet zone on the web and as runs of plain views on mobile (above the key and an "Open in authenticator app" button); any other URI scheme draws nothing.

**Why** The URI carries the TOTP secret, so it must never go to a remote QR service or an image library that could see or store it.

**Where** `apps/web/src/totp-qr.ts#totpQr` `apps/web/src/totp-qr.ts#QUIET_ZONE` `apps/mobile/ui/totpQr.ts#totpQr` `apps/mobile/ui/qrCode.tsx#TotpQrCode`

**Tests** `apps/web/tests/totp-qr.test.ts` `apps/mobile/ui/totpQr.test.ts`

**Evidence** 6fce40507 and 903a72f1c (web, feat/totp-qr-code), dc016a1a6 and 53a3fc6ca (mobile), 2026-10-12; brain/features/settings.md, Authenticator QR code.

**Revisit** If `uqr` is abandoned, the platform offers a native QR view, or the server starts returning a rendered QR.
