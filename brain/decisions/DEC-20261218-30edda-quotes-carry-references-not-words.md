# DEC-20261218-30edda A quote carries a reference to its source, never a copy of private words

**Kind** Rule

**Status** active

**Who** unknown, implemented by the implementing agent in f8a587f25, 9884ce275, 7bf7faec0 and 10f300547.

**When** 2026-10-02

**What** On a Vibez account a quote selection is bound to the source's current cache and membership and only its reference enters the durable send body; quoting an encrypted message into an ordinary room puts the reference in the encrypted document and keeps the draft in the ordinary composer, so private words never reach its outbox, and an ordinary room's reader shows the quoted card from a volatile view that cannot author a private draft, message or ordinary SQL write.

**Why** Copying the quoted text would leak an encrypted message into a plain room or the plain cache, and would freeze a source the author may later edit or delete; a reference lets each reader resolve what it is allowed to see.

**Where** `apps/desktop/crates/rv-core/src/native/store/quotes.rs#QuoteSelection` `apps/desktop/crates/rv-core/src/native/crypto/enrollment/rooms/messages/quotes.rs#select_source_quote` `apps/desktop/crates/rv-core/src/native/crypto/enrollment/rooms/messages/quote_composer.rs#QuoteComposer` `apps/desktop/crates/rv-core/src/native/crypto/enrollment/rooms/messages/quote_reader.rs#QuoteReader` `apps/web/src/crypto/ordinary-quotes.ts#sameQuote` `apps/web/src/crypto/quote-sources.ts#quoteAttachments` `apps/web/src/crypto/quote-types.ts` `apps/web/src/ui/quote-card.tsx#QuoteCard`

**Tests** `apps/desktop/crates/rv-core/src/native/store/quotes/tests.rs` `apps/desktop/crates/rv-core/tests/native_crypto.rs` `apps/web/tests/private-quote-search.mjs`

**Evidence** f8a587f25 (bind desktop excerpts to source authors, 2026-10-02), 9884ce275 (private quotes, 2026-10-04), 7bf7faec0 and 10f300547 (cross-room private quotes, 2026-10-05). Who asked for reference-only quotes is not recorded.

**Revisit** When quotes may cross accounts or servers, decide how a reference resolves there.
