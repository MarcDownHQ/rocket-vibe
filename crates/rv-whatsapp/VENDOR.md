# Vendored: whatsapp-rust

This directory is [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) at commit
`d73c3cc1` (2026-10-23), MIT, copyright João Lucas de Oliveira Lopes (`LICENSE`). It is
an interim engine, frozen until the clean-room one replaces it whole
([DEC-20261231-8a3647](../../brain/decisions/DEC-20261231-8a3647-whatsapp-clean-room-engine.md),
[plan](../../brain/architecture/whatsapp-clean-room.md)). Whoever writes that engine must not
open this directory. The commits after the vendoring one say what changed.

The whatspec-generated artifacts (and the hand-written files upstream changed with them)
were brought to upstream `85ef0e29` (2026-11-16, WhatsApp Web 2.3000.1054751086, whatspec
`2ff4453`); the rest of the tree is still `d73c3cc1`. See `brain/architecture/canaries.md`,
"Regenerating", for how.

Left out on purpose ([DEC-20261218-bcfd66](../../brain/decisions/DEC-20261218-bcfd66-whatsapp-engine-vendored-from-whatsapp-rust.md)):

| Upstream path | Why |
|---|---|
| `wacore/libsignal` | Signal's AGPL-3.0 library copied in under an MIT label. Replaced by `crates/rv-signal`, written clean room: never read, ported or copied here. |
| `wacore/appstate` | The settings sync, a declared port of whatsmeow (MPL-2.0). Rewritten in place with the same public interface; only its action catalogue (`schemas.rs`, `schemas_unlisted.rs`), generated from whatspec's extraction, is upstream's. |
| `tools`, `benches`, `scripts`, `examples`, `agent_docs`, `.github`, `.cargo`, `.config`, `rust-toolchain.toml`, `release.toml`, `Dockerfile`, `AGENTS.md`, `CLAUDE.md` | Upstream's own tooling, benchmarks, release and agent setup; `tools/oracle-*` also runs Meta's WebAssembly. |
| `plugins` | Opt-in metrics and WhatsApp telemetry (WAM) plugins: the apps send no telemetry to Meta. |
| `tests/bench-integration` | Benchmarks; its only dependency outside the permissive allow-list (MPL-2.0 `colored`) came with it. |
| `tests/api-consumer` (but its `src/`, which three tests include), `tests/sqlite-interop`, `tests/sqlite-sdk-browser` | Separate projects that build the library as an outside crate; nothing here builds them. |
| `tests/noise_frame_size_contract.rs`, `wacore/benches/sender_key_derivation_benchmark.rs` | They swap the AGPL crate's pluggable crypto provider, or reach into its records' internals; neither exists on `rv-signal`. |

Kept although it carries its own risk, by user decision: the calls code, its MLow audio
codec included (`wacore/src/voip/mlow`), whose tables and test data were taken from
WhatsApp's own WebAssembly.

The workspace manifest lists only what is here: the members, workspace dependencies,
examples and benchmarks of the left-out parts are gone.

Fixes ported one by one from later upstream commits, MIT, the rest of those commits left out
([DEC-20261223-6e9ac6](../../brain/decisions/DEC-20261223-6e9ac6-whatsapp-shows-every-message-and-ports-upstream-fixes.md)):

| Upstream commit | What |
|---|---|
| `af2e018c` (#1814) | A chat's inbound lane holds two offline batches. |
| `1c02a23c` (#2438), `a40b9b6f` (#2441) | Retries asked by my own devices are answered as such. |
| `158df347` (#2271), `467283f4` (#2343) | Adapted: long offline syncs, stream errors, bytes read with the server hello. |
| `3c7875ef` (#2228) | Short offline call offers ring; ours asks for the `e` attribute. |
| `a8f8f30e` (#2463) | RTP padding removed before the decoders. |
| `af1dd489` (#2272) | The idea only: the admin stamp on a deletion. |
| `6f5d8674` (#2114) | A membership notice patches the stored member list. Its `prekeys.rs` and recovery test changes are left out. |
| `9242aad9` (#2260) | A group relay endpoint without `auth_token_id` is used. |

Added for rocket-vibe:

| Path | What |
|---|---|
| `wacore/src/signal` (`wacore::signal`) | The engine's Signal layer on `crates/rv-signal`: its storage (sessions as protobuf records, sender key records, the counter lease and the session checkout), the stores' traits and the cipher functions. Written from the engine's own code and tests, never from the AGPL crate. |
| `wacore/crypto` (`wacore-crypto`) | The symmetric primitives the AGPL crate used to provide (AES-GCM, AES-CBC, HMAC, SHA-2), on RustCrypto. |
| `InMemoryBackend::snapshot` / `restore` (`wacore/src/store/in_memory.rs`) | Everything the in-memory backend holds as one serializable value, so the engine keeps its state in memory and only writes it to disk sealed. |
| `engine` (`rv-whatsapp-engine`) | The engine rocket-vibe runs in its apps: the JSON protocol rv-core speaks (the Go helper's, field for field) and the sealed state file, on the client above. |
| `android` (`rv-whatsapp-android`) | The engine as Android's `librv_whatsapp.so`, its four C functions called through JNA. |
| `waproto` codec wrappers | `record_structure_*`, `session_structure_*`, `identity_key_pair_to_vec`, the pinned encoders `wacore::signal` needs (`clippy.toml` routes protobuf encoding through them). |

Otherwise the vendored code changed where it used the AGPL crate: it calls `rv-signal`'s
types and functions (`PublicKey::try_from`, `sign`, `agree`, the wire messages' fields,
no post-quantum ratchet switch) through `wacore::signal`, and its tests were adapted the
same way. One pinned size moved (`client_size_pins_runtime_cache_config_saving`: the
`Client` is 216 bytes smaller on `rv-signal`'s types). Formatting: upstream formats with a
nightly `rustfmt`; its files are
left as they came, `cargo fmt --check` covers only the crates written here.
