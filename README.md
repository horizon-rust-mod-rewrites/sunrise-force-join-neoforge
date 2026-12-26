# Sunrise Force-Join NeoForge

A native Sunrise `26.3` plugin mod built on top of [`sunrise-neoforge-bridge`](https://github.com/horizon-rust-mod-rewrites/sunrise-neoforge-bridge) that lets you join modded NeoForge `1.21.1` servers even when you don't have Sunrise ports for every server mod installed.

## How it works

`sunrise-force-join-neoforge` contains **no mixins and no TCP proxy of its own**. Instead, it depends on `sunrise_neoforge_bridge` (`^0.1`) and plugs into its fallback API hooks:

- **Fallback channel probing (`register_channel_probe_provider`)**: When a NeoForge server rejects channel negotiation because of unrecognized modded channels, this mod parses the missing channel IDs, expected versions, and flows and feeds them back into `sunrise_neoforge_bridge` for subsequent connection attempts.
- **Fallback content placeholders (`register_fallback_block_mapper`, `register_fallback_item_mapper`, `register_fallback_entity_mapper`)**: Maps unclaimed modded block states, items, and entity types to safe Sunrise `26.3` placeholders (preventing client crashes or disconnects), including a pass-through non-solid block placeholder (`minecraft:structure_void`, state `16832`) for crops, plants, carpets, torches, cables, and pipes, and generic category-aware item placeholders (armor, tools/weapons, consumables, books, music discs, spawn eggs, ingots/nuggets/gems/dusts).
- **Fallback entity metadata sanitization (`register_clientbound_play_filter`)**: Tracks entities spawned through the fallback entity mapper (bounded FIFO retention per connection thread, failing closed to base-entity sanitization if a live fallback entity or active session is evicted while keeping the player entity and known non-fallback spawns untouched), strips incompatible modded `SET_ENTITY_DATA` indices/serializers while keeping safe base `Entity` fields (`0..=7`), and marks small/non-clickable entities (projectiles, seats, displays) with `ArmorStand` `Small` / `NoBasePlate` / `Marker` flags once the server sends the entity's first `SET_ENTITY_DATA` packet (because `sunrise_neoforge_bridge` filters rewrite packets 1-to-1 and cannot inject extra packets from `ADD_ENTITY`).
- **Optional auto-proxy server list (`register_server_matcher`)**: Lets you list NeoForge servers in `sunrise-force-join-neoforge.toml` so you don't have to prefix them with `nf://`.

Because `sunrise_neoforge_bridge` always checks namespace-specific addons first, installing real Sunrise ports alongside this mod (for example, a Create or server-password addon) automatically overrides the fallback placeholders for those mods.

## Installation (Players)

1. Download both **`sunrise_neoforge_bridge.smod`** and **`sunrise_force_join_neoforge.smod`**.
2. Drop both `.smod` files into your `sunrise-native-mods/` folder (or enable both in your Sunrise launcher).
3. Join any NeoForge `1.21.1` server using `nf://<host>:<port>` (e.g. `nf://play.example.org:25565`).

### Optional Configuration (`sunrise-force-join-neoforge.toml`)

Place `sunrise-force-join-neoforge.toml` in your Sunrise instance folder or `config/` directory:

```toml
# Optional: auto-proxy these servers without typing nf://
servers = [
    "play.example.org:25565",
]

# Optional: override fallback Sunrise 26.3 IDs
# placeholder_block_state_id = 17013            # minecraft:magenta_concrete
# placeholder_non_solid_block_state_id = 16832  # minecraft:structure_void
# placeholder_item_id = 691
# placeholder_entity_type_id = 5                # minecraft:armor_stand

# Optional: generic category-aware item placeholders (default = true)
# category_item_placeholders = true

# Optional: customize non-solid block classification (supports "ns:path", "ns:*", "ns:prefix*", or substring)
# non_solid_block_patterns = ["mymod:thin_*"]
# solid_block_patterns = ["mymod:torch_block"]

# Optional: control ArmorStand flags on fallback-remapped entities
# (omitted = auto-detect projectiles, seats, anchors, and displays;
#  applied starting on the entity's first SET_ENTITY_DATA packet)
# placeholder_entity_marker = true
# placeholder_entity_small = true
# non_clickable_entity_patterns = ["mymod:ghost_*"]

# Optional: override placeholder IDs per item category
# (keep TOML tables after all root-level options above)
# [item_category_placeholders]
# helmet = 1068       # minecraft:leather_helmet
# chestplate = 1069   # minecraft:leather_chestplate
# leggings = 1070     # minecraft:leather_leggings
# boots = 1071        # minecraft:leather_boots
# sword = 1045        # minecraft:iron_sword

# Optional: ordered pattern-to-item-ID overrides (first match wins; supports '*' wildcards)
# [item_placeholder_overrides]
# "mymod:*_wand" = 1060
```

## Building from Source

Requires the Sunrise `814d486a` SDK (`cargo-sunrise-mod`) and a local checkout or `.smod` of [`sunrise-neoforge-bridge`](https://github.com/horizon-rust-mod-rewrites/sunrise-neoforge-bridge):

```sh
cargo sunrise-mod check --with ../sunrise-neoforge-bridge
cargo sunrise-mod build --with ../sunrise-neoforge-bridge
```

## License

MIT — see [LICENSE](LICENSE).
