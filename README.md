# Sunrise / Horizon Force-Join NeoForge

A native plugin mod for **Sunrise `26.3` (protocol `777`, `.smod`)** and **Horizon `26.4.1` (protocol `779`, `.hmod`)** built on top of [`sunrise-horizon-neoforge-bridge`](https://github.com/horizon-rust-mod-rewrites/sunrise-horizon-neoforge-bridge) that lets you join modded NeoForge `1.21.1` servers even when you don't have native ports for every server mod installed.

## How it works

This mod contains **no mixins and no TCP proxy of its own**. Instead, it depends on `sunrise_neoforge_bridge` (Sunrise) or `horizon_neoforge_bridge` (Horizon) (`^0.1`) and plugs into its fallback API hooks:

- **Fallback channel probing (`register_channel_probe_provider`)**: When a NeoForge server rejects channel negotiation because of unrecognized modded channels, this mod parses the missing channel IDs, expected versions, and flows into a bounded LRU per-server cache and feeds them back into the bridge for subsequent connection attempts.
- **Fallback content placeholders (`register_fallback_block_mapper`, `register_fallback_extended_item_mapper`, `register_fallback_contextual_entity_mapper`)**: Maps unclaimed modded block states, items, and entity types to safe target-specific placeholders (preventing client crashes or disconnects), including:
  - Pass-through non-solid block placeholder (`minecraft:structure_void`: state `16832` on Sunrise `777`, `17661` on Horizon `779`) for crops, plants, carpets, torches, cables, and pipes.
  - Generic category-aware item placeholders (armor, tools/weapons, consumables, books, music discs, spawn eggs, ingots/nuggets/gems/dusts) that preserve original item identity (humanized `ITEM_NAME` + `"namespace:path"` lore) and attach `minecraft:equippable` slot hints for armor categories.
  - Generic rideable entity placeholders (`minecraft:minecart` for seats/land/air vehicles, `minecraft:oak_boat` for watercraft) alongside `minecraft:armor_stand` for other entities.
- **Fallback entity metadata sanitization (`register_clientbound_play_packet_filter`, `register_clientbound_play_filter`, `register_fallback_entity_metadata_translator`, `register_fallback_entity_data_serializer_decoder`, `register_session_reconfigure_hook`)**: Tracks entities directly from `EntityMapContext` (bounded FIFO retention per connection thread, failing closed to base-entity sanitization if a live fallback entity or active session is evicted while keeping the player entity and known non-fallback spawns untouched), strips incompatible modded `SET_ENTITY_DATA` indices/serializers while keeping safe base `Entity` fields (`0..=7`), and emits `ArmorStand` `Small` / `NoBasePlate` / `Marker` flags immediately on `ADD_ENTITY` even when the server never sends `SET_ENTITY_DATA`.
- **AutoModpack bypass (`register_fallback_login_query_handler`, `register_config_channel`)**: Answers AutoModpack v5 (`automodpack:connect` Login query and Configuration sync with `JoinOutcome.CONTINUE`) and v4 (`automodpack:handshake` JSON echo and `automodpack:data` `"false"`) so players can join AutoModpack-enabled servers without downloading the modpack. Enabled by default (`bypass_automodpack = true`) and registered as a fallback so a real native AutoModpack port can override it.
- **Optional auto-proxy server list (`register_server_matcher`)**: Lets you list NeoForge servers in `horizon-force-join-neoforge.toml` (Horizon, falling back to `sunrise-force-join-neoforge.toml`) or `sunrise-force-join-neoforge.toml` (Sunrise) so you don't have to prefix them with `nf://`.
- **Data-driven mod compatibility manifests (`register_fallback_block_state_schema`, `register_fallback_command_argument_skipper`, `register_fallback_data_component_decoder`)**: Loads external TOML/JSON compat manifests declaring `block_state_counts`, `command_argument_skippers`, and `data_component_skippers` without rebuilding `.smod`/`.hmod`, while keeping namespace-specific addons higher precedence.

Because the bridge always checks namespace-specific addons first, installing real Sunrise/Horizon ports alongside this mod (for example, a Create or server-password addon) automatically overrides the fallback placeholders for those mods.

## Installation (Players)

### Sunrise `26.3`
1. Download both **`sunrise_neoforge_bridge.smod`** and **`sunrise_force_join_neoforge.smod`**.
2. Drop both `.smod` files into your `sunrise-native-mods/` folder (or enable both in your Sunrise launcher).
3. Join any NeoForge `1.21.1` server using `nf://<host>:<port>` (e.g. `nf://play.example.org:25565`).

### Horizon `26.4.1`
1. Download both **`horizon_neoforge_bridge.hmod`** and **`horizon_force_join_neoforge.hmod`**.
2. Install both `.hmod` files in your Horizon instance and build native mods via the Horizon launcher (`horizon-launcher native-build ... --trust-native-code`).
3. Join any NeoForge `1.21.1` server using `nf://<host>:<port>`.

### Optional Configuration (`horizon-force-join-neoforge.toml` / `sunrise-force-join-neoforge.toml`)

On Horizon, `horizon-force-join-neoforge.toml` is checked first (in `.`, `config/`, `$HORIZON_HOME`, `%APPDATA%/horizon`), then `sunrise-force-join-neoforge.toml` (`.`, `config/`, `$HORIZON_HOME`, `$SUNRISE_HOME`, `%APPDATA%/horizon`, `%APPDATA%/sunrise`). On Sunrise, `sunrise-force-join-neoforge.toml` is checked in `.`, `config/`, `$SUNRISE_HOME`, and `%APPDATA%/sunrise`.

```toml
# Optional: auto-proxy these servers without typing nf://
servers = [
    "play.example.org:25565",
]

# Optional: override fallback IDs (Sunrise 26.3 / 777 shown; Horizon 26.4.1 / 779 defaults in parentheses)
# placeholder_block_state_id = 17013            # minecraft:magenta_concrete (17842 on 779)
# placeholder_non_solid_block_state_id = 16832  # minecraft:structure_void (17661 on 779)
# placeholder_item_id = 691                     # minecraft:magenta_concrete (713 on 779)
# placeholder_entity_type_id = 5                # minecraft:armor_stand (5 on 779)

# Optional: generic category-aware item placeholders & identity preservation (default = true)
# category_item_placeholders = true
# preserve_item_identity = true
# item_name_format = "{name}"                   # supports {name}, {id}, {namespace}, {path}
# item_lore_format = "{id}"                     # supports {name}, {id}, {namespace}, {path}

# Optional: rideable seat/vehicle/watercraft entity placeholders (default = true)
# rideable_entity_placeholders = true
# placeholder_rideable_entity_type_id = 86      # minecraft:minecart (88 on 779)
# placeholder_watercraft_entity_type_id = 90    # minecraft:oak_boat (92 on 779)
# rideable_entity_patterns = ["mymod:broom"]
# watercraft_entity_patterns = ["mymod:surfboard"]
# non_rideable_entity_patterns = ["furniture:oak_chair"]

# Optional: bypass AutoModpack (v4 & v5) Login/Configuration checks (default = true)
# bypass_automodpack = true

# Optional: extra TOML/JSON mod compatibility manifests (relative to config directory or absolute)
# compat_manifests = ["pack-blocks.toml", "extra-skippers.json"]

# Optional: customize non-solid block classification (supports "ns:path", "ns:*", "ns:prefix*", or substring)
# non_solid_block_patterns = ["mymod:thin_*"]
# solid_block_patterns = ["mymod:torch_block"]

# Optional: control ArmorStand flags on fallback-remapped entities
# (omitted = auto-detect projectiles, anchors, and displays; emitted immediately on ADD_ENTITY)
# placeholder_entity_marker = true
# placeholder_entity_small = true
# non_clickable_entity_patterns = ["mymod:ghost_*"]

# Optional: override placeholder IDs per item category
# (keep TOML tables after all root-level options above)
# [item_category_placeholders]
# helmet = 1068       # minecraft:leather_helmet (1091 on 779)
# chestplate = 1069   # minecraft:leather_chestplate (1092 on 779)
# leggings = 1070     # minecraft:leather_leggings (1093 on 779)
# boots = 1071        # minecraft:leather_boots (1094 on 779)
# sword = 1045        # minecraft:iron_sword (1068 on 779)

# Optional: ordered pattern-to-item-ID overrides (first match wins; supports '*' wildcards)
# [item_placeholder_overrides]
# "mymod:*_wand" = 1060
```

### Data-Driven Mod Compatibility Manifests (TOML / JSON)

Place external compat manifest files alongside your config file (`sunrise-force-join-neoforge-compat.toml`/`.json`, or `horizon-force-join-neoforge-compat.toml`/`.json` on Horizon), drop multiple `.toml`/`.json` files into `sunrise-force-join-neoforge-compat/` (or `horizon-force-join-neoforge-compat/`), or reference them via `compat_manifests = [...]`:

```toml
[block_state_counts]
"create:cogwheel" = 6
"farmersdelight:tomatoes" = 8

[command_argument_skippers]
"ponder:config_path" = "singleton"
"mymod:enum_arg" = "utf_string"
"mymod:pair_arg" = ["varint", "bool"]

[data_component_skippers]
"omnicrossbow:honey_slick" = "bool"
"create:banktank_air" = "varint"
"sophisticatedcore:render_info_tag" = "nbt_compound"
```

Supported wire-skip primitives: `unit`/`singleton`, `bool`, `byte`, `short`, `int`, `long`, `float`, `double`, `varint`, `varlong`, `utf_string`/`string`, `uuid`, `block_pos`, `nbt_compound`, `nbt_tag`, `fixed:<N>`, or composite arrays / `+`-joined sequences (e.g. `["varint", "utf_string"]`). Manifest entries are registered as fallback hooks so dedicated namespace-specific addons always take precedence, and invalid entries are skipped safely with deduplicated warnings.

To generate an exact `block_state_counts` manifest for an entire NeoForge `1.21.1` modpack from a server's `--reports` dump (`reports/blocks.json`):

```sh
python3 scripts/generate_compat_manifest.py reports/blocks.json -o sunrise-force-join-neoforge-compat.toml
```

## Building from Source

Both targets live on the `main` branch. Horizon uses a flat staging overlay (`horizon/` + `scripts/stage_horizon.py`) because Horizon native builds forbid Cargo `[features]`. CI builds and uploads both `sunrise_force_join_neoforge-smod` and `horizon_force_join_neoforge-hmod` from `.github/workflows/build-smod.yml`.

### Sunrise `26.3` (`.smod`)
Requires the Sunrise `814d486a` SDK (`cargo-sunrise-mod`) and a local checkout of [`sunrise-horizon-neoforge-bridge`](https://github.com/horizon-rust-mod-rewrites/sunrise-horizon-neoforge-bridge):

```sh
cargo sunrise-mod check --with ../sunrise-horizon-neoforge-bridge
cargo sunrise-mod build --with ../sunrise-horizon-neoforge-bridge
# -> target/sunrise-mod/sunrise_force_join_neoforge.smod
```

### Horizon `26.4.1` (`.hmod`)
Requires the Horizon `050b3041` SDK (`cargo-horizon-mod`) and a staged copy of [`sunrise-horizon-neoforge-bridge`](https://github.com/horizon-rust-mod-rewrites/sunrise-horizon-neoforge-bridge):

```sh
python3 ../sunrise-horizon-neoforge-bridge/scripts/stage_horizon.py --out /tmp/horizon-neoforge-bridge-stage
python3 scripts/stage_horizon.py --out target/horizon-stage
cd target/horizon-stage
cargo horizon-mod build # packs .hmod; native mod-to-mod [dependencies] are linked by horizon-launcher native-build
cargo horizon-mod check target/horizon-mod/horizon_force_join_neoforge.hmod
# -> target/horizon-stage/target/horizon-mod/horizon_force_join_neoforge.hmod
```

## License

MIT — see [LICENSE](LICENSE).
