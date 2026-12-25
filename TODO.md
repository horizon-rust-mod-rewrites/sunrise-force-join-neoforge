# Fallback & Play-Phase Compatibility TODO

Actionable follow-ups for `sunrise-force-join-neoforge` from the `767` ↔ `777` protocol and gameplay audit. Core packet, codec, and registry translation tasks live in [`sunrise-neoforge-bridge/TODO.md`](https://github.com/horizon-rust-mod-rewrites/sunrise-neoforge-bridge/blob/main/TODO.md).

---

## Fallback Mapper & Gameplay Ergonomics

- [ ] **[P3] Reduce collision rubberbanding for non-solid modded blocks** — `src/fallback.rs:16`, `src/lib.rs:101-103`
  - **Current behavior:** Every unmapped modded block state falls back to `DEFAULT_PLACEHOLDER_BLOCK_STATE_ID = 17_013` (`minecraft:magenta_concrete`, full opaque solid cube).
  - **Symptom:** Non-solid modded blocks (crops, wild plants, carpets, torches, cables, pipes) collide client-side as full solid cubes while the server lets players walk through, causing movement rubberbanding and visual occlusion.
  - **Fix:** Add an optional config setting (or heuristic/category override in `sunrise-force-join-neoforge.toml`) for a non-solid placeholder block state (e.g., pass-through/transparent placeholder) for known non-solid block patterns once `sunrise-neoforge-bridge` passes real resource IDs instead of `"unknown:block_state_{id}"`.

- [ ] **[P3] Coordinate fallback entity metadata once `SET_ENTITY_DATA` lands** — `src/fallback.rs:29`, `src/lib.rs:108-110`
  - **Current behavior:** Every unmapped modded entity falls back to `DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID = 5` (`minecraft:armor_stand`, `0.5 × 1.975` clickable hitbox).
  - **Symptom:** Because `sunrise-neoforge-bridge` currently drops `SET_ENTITY_DATA`, fallback armor stands cannot be marked `Marker` or `Small` and block clicks/raycasts for small or invisible modded entities (projectiles, seats, custom displays).
  - **Fix:** Once `sunrise-neoforge-bridge` implements `SET_ENTITY_DATA` (`0x58 → 0x65`), verify that fallback armor-stand entities don't receive incompatible modded entity metadata indices/serializers (strip/clamp out-of-range metadata for fallback-remapped entities or allow configuring a minimal marker flag).

- [ ] **[P3] Verify fallback precedence after `block_state_ids` fix in `sunrise-neoforge-bridge`** — `src/lib.rs:100-111`
  - Currently `sunrise-neoforge-bridge/src/remap.rs:91-95` emits synthetic `"unknown:block_state_{id}"` strings for modded block states `>26683`, which only works here because `register_fallback_block_mapper` ignores `_resource_id`.
  - After `sunrise-neoforge-bridge` populates real block resource IDs, add an integration test confirming namespace-specific addon mappers take precedence over `sunrise-force-join-neoforge`'s catch-all fallback mappers.
