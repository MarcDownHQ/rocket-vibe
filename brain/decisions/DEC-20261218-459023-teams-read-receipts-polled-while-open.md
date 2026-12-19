# DEC-20261218-459023 Teams read receipts are read from consumption horizons while a room is open

**Kind** Rule

**Status** active

**Who** Unknown who decided, implemented in 257d8a322.

**When** 2026-11-04

**What** On a Teams account, read receipts show how far the open room's other members read, taken from the chat service's `consumptionhorizons` when the room opens and every 30 s (`REFRESH_MS`) while it stays open, mirroring the desktop's `TeamsSync::read_receipt`.

**Why** The apps consume no live horizon event, and reading only the open room bounds the polling to one conversation.

**Where** `packages/provider-teams/src/receipts.ts#teamsReadReceipts` `packages/provider-teams/src/receipts.ts#REFRESH_MS`

**Tests** `packages/provider-teams/src/receipts.test.ts`

**Evidence** Commit 257d8a322. No legacy decision entry.

**Revisit** If Trouter is found to push horizon changes the apps can subscribe to.
