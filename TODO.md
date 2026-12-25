# Fallback & Play-Phase Compatibility TODO

Actionable follow-ups for `sunrise-force-join-neoforge` from the `767` ↔ `777` protocol and gameplay audit. Core packet, codec, and registry translation tasks live in [`sunrise-neoforge-bridge/TODO.md`](https://github.com/horizon-rust-mod-rewrites/sunrise-neoforge-bridge/blob/main/TODO.md).

---

## Fallback Mapper & Gameplay Ergonomics

- [x] **[P3] Reduce collision rubberbanding for non-solid modded blocks** — `src/fallback.rs`, `src/config.rs`, `src/lib.rs`
  - **Done:** Added `DEFAULT_NON_SOLID_PLACEHOLDER_BLOCK_STATE_ID = 16_832` (`minecraft:structure_void`, pass-through / zero collision / transparent), `FallbackPolicy`, built-in non-solid block heuristics with solid exclusions (e.g., crates, bales, encased pipes, facades, walls/fences/doors), and optional `placeholder_non_solid_block_state_id`, `non_solid_block_patterns`, and `solid_block_patterns` overrides in `sunrise-force-join-neoforge.toml`.

- [x] **[P3] Coordinate fallback entity metadata once `SET_ENTITY_DATA` lands** — `src/entity_data.rs`, `src/fallback.rs`, `src/config.rs`, `src/lib.rs`
  - **Done:** Added `FallbackEntityTracker` (per-connection thread isolation, precomputed `Option<u8>` flags, bounded FIFO retention) and `sanitize_fallback_entity_data_767` wired via `sunrise_neoforge_bridge::api::register_clientbound_play_filter` (`ADD_ENTITY`, `SET_ENTITY_DATA`, `REMOVE_ENTITIES`, `LOGIN`, `RESPAWN`, `UPDATE_TAGS`, `START_CONFIGURATION`). Fallback-remapped entities retain only safe base `Entity` metadata (`0..=7`), drop modded/mismatched slots (stopping cleanly on unknown serializers), and optionally set `ArmorStand.DATA_CLIENT_FLAGS` (`Small`, `NoBasePlate`, `Marker`) automatically for projectiles/seats/displays or via `placeholder_entity_marker`, `placeholder_entity_small`, and `non_clickable_entity_patterns`. *(Caveat: because `sunrise_neoforge_bridge::api::PacketFilter` replaces packets 1-to-1 and cannot inject extra packets during `ADD_ENTITY`, `ArmorStand` flags apply starting on the entity's first `SET_ENTITY_DATA` packet.)*

- [x] **[P3] Verify fallback precedence after `block_state_ids` fix in `sunrise-neoforge-bridge`** — `src/integration_tests.rs`
  - **Done:** Added an end-to-end TCP proxy integration test against the real `sunrise_neoforge_bridge` proxy (sending `neoforge:frozen_registry` snapshots for blocks, items, and entities) registering fallback mappers *before* namespace-specific `"create"` addon mappers and verifying addon precedence, unclaimed fallback routing, non-solid block classification, vanilla pass-through, `UPDATE_TAGS` pending-spawn clearing, and `SET_ENTITY_DATA` sanitization.
