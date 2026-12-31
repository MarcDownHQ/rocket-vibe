# DEC-20261231-164d87 Mobile install progress

**Kind** Rule

**Status** active

**Who** The maintainer requested immediate progress with cancellation and failure handling. The implementation chooses the recovery delay.

**When** 2026-12-31

**What** Tapping Install in the Android APK build shows a spinner through preparation and the pending installer session. After ten continuous foreground seconds with a pending session, show recovery actions. Only a pending confirmation can be reopened. Cancellation and failure stop progress and allow retry.

**Why** Android can return to the old app after the user accepts the update but before it replaces the package. Prompting for confirmation again during this interval suggests the tap failed. A delayed recovery action still lets users recover if the system prompt never opens.

**Where** `apps/mobile/lib/appUpdates.ts#installControls` selects the actions. `apps/mobile/ui/appUpdates.tsx#useInstallControls` tracks foreground time. `apps/mobile/ui/messages.ts` supplies the progress label.

**Tests** `apps/mobile/lib/appUpdates.test.ts` covers the handoff, delayed recovery, cancellation, failure, completion and restoring only a validated download for the staged version.

**Evidence** In an Android 16 emulator upgrade, the old activity resumed after the installer closed and accepted input for about 1.5 seconds before package replacement stopped it.

**Revisit** If Android exposes a reliable distinction between waiting for consent and finishing an approved installation, use it to decide when to offer recovery.
