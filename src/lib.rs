//! `sunrise-force-join-neoforge` — fallback force-join plugin for `sunrise_neoforge_bridge`.
//!
//! Plugs into `sunrise_neoforge_bridge::api` to supply:
//! 1. Dynamic NeoForge channel probing when a server rejects negotiation with unknown channels.
//! 2. Fallback block, item, and entity placeholder mappers for modded content not claimed by
//!    any namespace-specific addon mod.
//! 3. Optional config-driven server matching (`sunrise-force-join-neoforge.toml`) in addition
//!    to `sunrise_neoforge_bridge`'s built-in `nf://` prefix.

pub mod config;
pub mod fallback;
pub mod probe;

use std::sync::Once;

use mod_api::Hooks;
use sunrise_neoforge_bridge::api::{self, ChannelFlow, ChannelProbeContext, ChannelSpec, SessionInfo};

use crate::config::ModConfig;
use crate::fallback::FallbackIds;
use crate::probe::{LearnedChannel, LearnedFlow};

static REGISTERED: Once = Once::new();

fn to_learned_flow(flow: ChannelFlow) -> LearnedFlow {
    match flow {
        ChannelFlow::Serverbound => LearnedFlow::Serverbound,
        ChannelFlow::Clientbound => LearnedFlow::Clientbound,
        _ => LearnedFlow::Bidirectional,
    }
}

fn to_bridge_flow(flow: LearnedFlow) -> ChannelFlow {
    match flow {
        LearnedFlow::Serverbound => ChannelFlow::Serverbound,
        LearnedFlow::Clientbound => ChannelFlow::Clientbound,
        LearnedFlow::Bidirectional => ChannelFlow::Bidirectional,
    }
}

fn register_bridge_hooks() {
    REGISTERED.call_once(|| {
        let cfg = ModConfig::load();
        let ids = FallbackIds::from_config(&cfg);

        // 1. Dynamic fallback channel probing when negotiation fails on unknown server channels.
        api::register_channel_probe_provider(|ctx: &ChannelProbeContext| {
            let offered: Vec<LearnedChannel> = ctx
                .offered_channels
                .iter()
                .map(|spec| LearnedChannel {
                    id: spec.id.clone(),
                    version: spec.version.clone(),
                    flow: to_learned_flow(spec.flow),
                    optional: spec.optional,
                })
                .collect();

            let learned =
                probe::learn_from_rejection(&ctx.server_address, &ctx.disconnect_reason, &offered);

            if !learned.is_empty() {
                eprintln!(
                    "[force-join] learned {} NeoForge channel(s) for {} from negotiation rejection",
                    learned.len(),
                    ctx.server_address
                );
            }

            learned
                .into_iter()
                .map(|ch| {
                    ChannelSpec::new(ch.id, ch.version, to_bridge_flow(ch.flow), ch.optional)
                })
                .collect()
        });

        // 2. Fallback content mappers (only invoked when no namespace-specific addon claims an ID).
        let block_id = ids.block_state_id;
        api::register_fallback_block_mapper(move |_resource_id: &str| Some(block_id));

        let item_id = ids.item_id;
        api::register_fallback_item_mapper(move |_resource_id: &str| Some(item_id));

        let entity_id = ids.entity_type_id;
        api::register_fallback_entity_mapper(move |_resource_id: &str| Some(entity_id));

        // 3. Optional config-driven server matching without typing `nf://`.
        if !cfg.servers.is_empty() {
            let matcher_cfg = cfg.clone();
            api::register_server_matcher(move |raw_address: &str| {
                matcher_cfg.match_configured_server(raw_address)
            });
        }

        // 4. Lightweight session lifecycle logging.
        api::register_session_hooks(
            |session: &SessionInfo| {
                eprintln!(
                    "[force-join] joined NeoForge server {} as {}",
                    session.server_address, session.player_name
                );
            },
            |session: &SessionInfo| {
                eprintln!(
                    "[force-join] disconnected from NeoForge server {}",
                    session.server_address
                );
            },
        );
    });
}

pub struct Mod;

impl Default for Mod {
    fn default() -> Self {
        register_bridge_hooks();
        Self
    }
}

#[mod_api::sunrise_mod]
impl Hooks for Mod {}
