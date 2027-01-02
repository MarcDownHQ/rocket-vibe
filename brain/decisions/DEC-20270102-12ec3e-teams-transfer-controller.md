# DEC-20270102-12ec3e Teams transfer controller

**Kind** Rule

**Status** active

**Who** Implementer choice for the TypeScript Teams provider.

**When** 2027-01-02

**What** Offer transfer through an optional control on the local hold session. Start hold when the chooser opens. Recheck the peer and leg at confirmation. Block Resume while a request or result is outstanding. Keep the original call held on cancellation or failure. Report the terminal outcome before ending media.

**Why** A transfer can fail after acceptance. Resuming automatically or during an attempt could expose media. Push handling and deadlines must keep working while requests or offers are pending.

**Where** `packages/provider-api/src/calls.ts`, `packages/provider-api/src/callRecord.ts`, `packages/provider-teams/src/holdControl.ts`, `packages/provider-teams/src/transferControl.ts`, `packages/provider-teams/src/running.ts`.

**Tests** `packages/provider-teams/src/running.test.ts`.

**Evidence** Simulated Teams calls with a controlled clock, fake media engine and recorded requests.

**Revisit** Check transfer and teardown on a live tenant with three test accounts after connecting the app controls.
