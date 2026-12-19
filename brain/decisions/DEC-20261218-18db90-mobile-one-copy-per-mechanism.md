# DEC-20261218-18db90 One copy per mechanism in the mobile UI

**Kind** Rule

**Status** active

**Who** The maintainer requested the dedup workstreams; implemented in dd5c3b761 and e6065596c.

**When** 2026-07-31

**What** A mechanism the screens share lives in one module: one composer for rooms and threads with its mention, emoji and command completion strips and a formatting row other text fields reuse, one room header, one debounced search (300 ms), one MIME family table; a second copy is folded back, not kept in step.

**Why** The 2026-07-25 audit found duplicated mechanics already diverging (two MIME tables disagreeing on audio, composer logic copied between room and thread).

**Where** `apps/mobile/ui/composer.tsx#Composer` `apps/mobile/ui/mentionCompletion.tsx` `apps/mobile/ui/emojiCompletion.tsx` `apps/mobile/ui/commandCompletion.tsx` `apps/mobile/ui/formatRow.tsx` `apps/mobile/ui/roomHeader.tsx` `apps/mobile/ui/debouncedSearch.ts#useDebouncedSearch` `apps/mobile/ui/mime.ts#fileIcon`

**Tests** `apps/mobile/ui/mime.test.ts` `apps/mobile/lib/mentionCompletion.test.ts` `apps/mobile/lib/emojiCompletion.test.ts`

**Evidence** Commits dd5c3b761 (2026-07-31, workstream 14: one copy per mechanism, room screen split) and e6065596c (2026-07-31, workstream 13: one source per concept), 14bcdc665 (2026-11-06, formatting bars reusable by notes); apps/mobile/WORKSTREAMS.md.

**Revisit** If the mobile and desktop composers come to share code through a common core.
