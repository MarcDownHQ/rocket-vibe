# DEC-20261218-f6eb5e Report is offered only for someone else's message or profile

**Kind** Rule

**Status** active

**Who** Unknown; implemented in cea5be736.

**When** 2026-10-07

**What** Report sits in the long-press sheet for someone else's message that is neither a system message nor deleted, never in a private Vibez conversation, and on another person's profile, only where the provider takes reports; the sheet swaps its actions for the report form and confirms with a toast.

**Why** A report of a private message would hand an administrator content they may not read, and one's own messages or system events have nothing to report.

**Where** `apps/mobile/ui/reportForm.tsx#ReportForm` `apps/mobile/app/message-actions.tsx` `apps/mobile/app/profile.tsx`

**Tests** `apps/mobile/lib/admin.test.ts`

**Evidence** Commit cea5be736 (2026-10-07, administration and reports); brain/features/administration.md.

**Revisit** If reports of private messages become possible with consent.
