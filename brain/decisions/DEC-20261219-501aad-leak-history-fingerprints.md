# DEC-20261219-501aad Reviewed leak-scan false positives in history are listed by fingerprint

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of the security scan to be fixed (2026-12-19); the implementing agent triaged the history and chose the fingerprint list.

**When** 2026-12-19

**What** `.betterleaksignore` lists, one fingerprint (`commit:path:rule:line`) per line, the 743 secret-scan matches found in the published history (every branch and tag on the remote) when the shared baseline was adopted. Each was reviewed as not a secret: disposable passwords of tests, smoke scripts, pilot compose files and CI databases; public test vectors and key-agreement fixtures; the minisign public key in the desktop install script; WhatsApp's binary token dictionary vendored from whatsapp-rust; interface strings about passwords; `Cargo.lock` lines; and the emoji alias pair `flag_pw` in the committed web bundle. A new match is never added here without the same review, and a real secret is rotated, not listed.

**Why** The baseline's full audit scans all history, which cannot be rewritten on a published branch, and Betterleaks reads `.betterleaksignore` from the repository root by default. Fingerprints pin each accepted match to one commit and line, so a new occurrence of the same text still fails the scan. The emoji pair that would have recurred with every web rebuild is removed at its source instead (DEC-20261218-319db9).

**Where** `.betterleaksignore`

**Tests** `.repo/scan` runs Betterleaks over the history; with the list it reported no match on 2026-12-19.

**Evidence** Triage of the 2026-12-19 scan, grouped by file and matched value; no group held a credential in use.

**Revisit** When a scan reports a new match: fix it at its source, or review it and add its fingerprint with the reason in the commit.
