# DEC-20261218-79901e LF line endings for container scripts and byte-exact fixtures

**Kind** Rule

**Status** active

**Who** unknown, implemented by the implementing agents in 7a3fa5b4d and extended in later commits (latest c0fefc57d).

**When** 2026-09-30

**What** `.gitattributes` forces LF on the shell scripts that run in Linux containers, on the protocol and crypto fixtures, the generated Vibez TypeScript, the emoji alias table and the whole web client, marks binary assets and signed update fixtures `-text`, and keeps upstream licence files and the built web bundle free of whitespace rewriting.

**Why** The server and desktop gates run their scripts inside Linux containers even from a Windows checkout, where CRLF breaks a shebang; fixtures and generated files are compared byte for byte (schema diff, `--check` generators, signed update payloads verified by minisign), so a converted line ending is a false failure or a broken signature.

**Where** `.gitattributes`

**Tests** `.github/workflows/desktop.yml` builds and tests on Windows runners; `apps/server/scripts/check.sh` diffs the schema and regenerated files byte for byte

**Evidence** 7a3fa5b4d (2026-09-30) added the file for the native verification script; c0fefc57d (2026-11-30) added the update fixtures after a Windows checkout broke their signatures. No dedicated test checks the attributes themselves.

**Revisit** If the gates stop running in Linux containers, or a new byte-compared fixture or generated file is added (it needs its own line).
