//! Shared bridge hook registration used by both the Sunrise and Horizon entrypoints.

use std::sync::{Arc, Once};

use crate::compat::{self, CompatManifest};
use crate::config::ModConfig;
use crate::entity_data::{
    FallbackEntityTracker, S2C_767_ADD_ENTITY, S2C_767_LOGIN, S2C_767_REMOVE_ENTITIES,
    S2C_767_RESPAWN, S2C_767_SET_ENTITY_DATA, decode_synthetic_spawn_flags_serializer,
};
use crate::fallback::FallbackPolicy;
use crate::probe::{self, LearnedChannel, LearnedFlow};
use crate::target::bridge::api::{
    self, ChannelFlow, ChannelProbeContext, ChannelSpec, EntityMapContext, SessionInfo,
};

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

pub(crate) fn register_bridge_hooks() {
    let (cfg, config_path) = ModConfig::load_with_path();
    let manifest = CompatManifest::load_for_config(&cfg, config_path.as_deref());
    register_bridge_hooks_with_config_and_manifest(&cfg, manifest);
}

#[cfg(test)]
pub(crate) fn register_bridge_hooks_with_config(cfg: &ModConfig) {
    register_bridge_hooks_with_config_and_manifest(cfg, CompatManifest::default());
}

pub(crate) fn register_bridge_hooks_with_config_and_manifest(
    cfg: &ModConfig,
    manifest: CompatManifest,
) {
    REGISTERED.call_once(|| {
        let policy = Arc::new(FallbackPolicy::from_config(cfg));
        let entity_tracker = Arc::new(FallbackEntityTracker::new());

        // 0. Data-driven external compat manifests (fallback priority so dedicated addons win).
        compat::register_compat_manifest(manifest);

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
        let block_policy = Arc::clone(&policy);
        api::register_fallback_block_mapper(move |resource_id: &str| {
            Some(block_policy.map_block(resource_id))
        });

        let item_policy = Arc::clone(&policy);
        api::register_fallback_extended_item_mapper(move |resource_id: &str| {
            Some(item_policy.map_item_extended(resource_id))
        });

        let entity_policy = Arc::clone(&policy);
        let mapper_tracker = Arc::clone(&entity_tracker);
        api::register_fallback_contextual_entity_mapper(move |ctx: &EntityMapContext<'_>| {
            let mapped = entity_policy.map_entity(ctx.resource_id);
            mapper_tracker.on_fallback_entity_mapped_with_context(ctx, mapped, &entity_policy);
            Some(mapped)
        });

        // 3. Coordinate spawn-time ArmorStand flags and SET_ENTITY_DATA sanitization for fallback entities.
        api::register_fallback_entity_data_serializer_decoder(
            decode_synthetic_spawn_flags_serializer,
        );

        let add_tracker = Arc::clone(&entity_tracker);
        api::register_clientbound_play_packet_filter(
            S2C_767_ADD_ENTITY,
            move |session, payload| add_tracker.filter_add_entity(session, payload),
        );

        let data_tracker = Arc::clone(&entity_tracker);
        api::register_clientbound_play_filter(S2C_767_SET_ENTITY_DATA, move |session, payload| {
            data_tracker.filter_set_entity_data(session, payload)
        });

        let meta_tracker = Arc::clone(&entity_tracker);
        api::register_fallback_entity_metadata_translator(move |ctx| {
            meta_tracker.translate_fallback_entity_metadata(ctx)
        });

        let remove_tracker = Arc::clone(&entity_tracker);
        api::register_clientbound_play_filter(S2C_767_REMOVE_ENTITIES, move |session, payload| {
            remove_tracker.on_remove_entities(session, payload);
            None
        });

        let login_tracker = Arc::clone(&entity_tracker);
        api::register_clientbound_play_filter(S2C_767_LOGIN, move |session, payload| {
            login_tracker.on_login(session, payload);
            None
        });

        let respawn_tracker = Arc::clone(&entity_tracker);
        api::register_clientbound_play_filter(S2C_767_RESPAWN, move |session, _payload| {
            respawn_tracker.on_respawn(session);
            None
        });

        let reconfig_tracker = Arc::clone(&entity_tracker);
        api::register_session_reconfigure_hook(move |session: &SessionInfo| {
            reconfig_tracker.clear_session(session);
        });

        // 4. AutoModpack (v4 & v5) Login and Configuration bypass.
        if cfg.bypass_automodpack() {
            crate::automodpack::register_automodpack_bypass();
        }

        // 5. Optional config-driven server matching without typing `nf://`.
        if !cfg.servers.is_empty() {
            let matcher_cfg = cfg.clone();
            api::register_server_matcher(move |raw_address: &str| {
                matcher_cfg.match_configured_server(raw_address)
            });
        }

        // 6. Lightweight session lifecycle logging and fallback entity cleanup.
        let disconnect_tracker = Arc::clone(&entity_tracker);
        api::register_session_hooks(
            |session: &SessionInfo| {
                eprintln!(
                    "[force-join] joined NeoForge server {} as {}",
                    session.server_address, session.player_name
                );
            },
            move |session: &SessionInfo| {
                disconnect_tracker.clear_session(session);
                eprintln!(
                    "[force-join] disconnected from NeoForge server {}",
                    session.server_address
                );
            },
        );
    });
}
