# DEC-20261218-e0f81c Teams starts at the authentication boundary

**Kind** Rule

**Status** superseded

**Who** The maintainer had no Entra registration to supply. Who chose the approach is not recorded; documented in a17bae388.

**When** 2026-10-09

**What** Teams started with an isolated private read transport and runtime-validated DTOs, embedding no Microsoft-owned OAuth client id, with a transient browser-import panel next, independent of persistent account UI.

**Why** Building the foundation should not depend on enrolling an application identity, which remained acceptance work.

**Where** `crates/rv-teams/src/auth.rs`

**Tests** `crates/rv-teams/src/auth.rs`

**Evidence** Moved from brain/decisions.md, section 'Teams begins at the authentication boundary (2026-10-09)'. Commit a17bae388. Superseded by DEC-20261218-884aa7: the device code with Microsoft's own public client id replaced the browser import.

**Revisit** None; superseded by DEC-20261218-884aa7.
