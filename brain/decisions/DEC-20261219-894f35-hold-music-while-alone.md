# DEC-20261219-894f35 Hold music while alone

**Kind** Rule

**Status** active

**Who** The maintainer asked for a saxophone hold-music loop while the user is alone in a call or huddle, in the spirit of Slack's huddle music but the project's own, and chose an original loop over Slack's file (2026-12-19). An agent chose, as defaults: to synthesize it from code like the other call sounds rather than use a CC0 recording, the tune, its length and level.

**When** 2026-12-19

**What** `hold-music.ogg` is an original eight-bar swing loop (F major, 96 bpm, 20 s) led by a synthesized saxophone over walking bass, Rhodes comping, ride and brushes, rendered by `loungeSax` in `scripts/sounds/generate.mjs` at about -23 LUFS (true peak about -13 dBFS) and encoded at Vorbis quality 0.1 to stay near 170 KB. No sample, no third-party melody: Slack's audio is never downloaded, copied or imitated.

**Why** Generated sounds carry no licence to track (DEC-20261218-8948a3); a CC0 recording would add a source to document and keep. The level sits well under the ringback so it waits in the background.

**Where** `scripts/sounds/generate.mjs#loungeSax` `scripts/sounds/encode.sh` `assets/sounds/hold-music.ogg`

**Tests** `scripts/sounds/generate.mjs` (the loop is rendered circularly; the seam, loudness and peak were measured with ffmpeg's ebur128 and a sample-difference check when the file was made)

**Evidence** Maintainer request of 2026-12-19; measured loop: 20.000 s, -23.1 LUFS integrated after encoding, seam step 0.0024 against a local 99.9th percentile of 0.0055.

**Revisit** If listeners find it too loud or too repetitive, or a recorded sax is wanted, which brings a licence to track.
