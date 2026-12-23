# Sunrise Force-Join NeoForge

A native Sunrise `26.3` plugin mod built on top of [`sunrise-neoforge-bridge`](https://github.com/horizon-rust-mod-rewrites/sunrise-neoforge-bridge) that lets you join modded NeoForge `1.21.1` servers even when you don't have Sunrise ports for every server mod installed.

## How it works

`sunrise-force-join-neoforge` contains **no mixins and no TCP proxy of its own**. Instead, it depends on `sunrise_neoforge_bridge` (`^0.1`) and plugs into its fallback API hooks:

- **Fallback channel probing (`register_channel_probe_provider`)**: When a NeoForge server rejects channel negotiation because of unrecognized modded channels, this mod parses the missing channel IDs, expected versions, and flows and feeds them back into `sunrise_neoforge_bridge` for subsequent connection attempts.
- **Fallback content placeholders (`register_fallback_block_mapper`, `register_fallback_item_mapper`, `register_fallback_entity_mapper`)**: Maps any unknown modded block state, item, or entity type that no namespace-specific addon mod claims to safe placeholder IDs (bundled with purple-black checkerboard block/item assets), preventing client crashes or disconnects.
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
# placeholder_block_state_id = 13037
# placeholder_item_id = 579
# placeholder_entity_type_id = 3
```

## Building from Source

Requires the Sunrise `814d486a` SDK (`cargo-sunrise-mod`) and a local checkout or `.smod` of [`sunrise-neoforge-bridge`](https://github.com/horizon-rust-mod-rewrites/sunrise-neoforge-bridge):

```sh
cargo sunrise-mod check --with ../sunrise-neoforge-bridge
cargo sunrise-mod build --with ../sunrise-neoforge-bridge
```

## License

MIT — see [LICENSE](LICENSE).
