//! Fallback placeholder IDs for unmapped modded blocks, items, and entities.
//!
//! These mappers are registered with `sunrise_neoforge_bridge::api::register_fallback_*`
//! so any real mod port that registers a namespace-specific mapper automatically takes
//! precedence, while unclaimed modded content renders safely as placeholders instead of
//! crashing or disconnecting Sunrise.

use crate::config::ModConfig;

/// Default fallback vanilla block state ID (`minecraft:magenta_concrete`, state ID 13037),
/// overridden when `placeholder_block_state_id` is set in `sunrise-force-join-neoforge.toml`.
pub const DEFAULT_PLACEHOLDER_BLOCK_STATE_ID: u32 = 13_037;

/// Default fallback item ID (`minecraft:magenta_concrete` item, valid stackable item in 1.21.1 & 26.3),
/// overridden when `placeholder_item_id` is set in `sunrise-force-join-neoforge.toml`.
pub const DEFAULT_PLACEHOLDER_ITEM_ID: i32 = 579;

/// Safe vanilla entity type ID (`minecraft:armor_stand` = 3) used when a server spawns an
/// unknown modded entity type not claimed by any addon mod.
pub const DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID: i32 = 3;

/// Resolved fallback placeholder IDs from defaults + optional user config.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FallbackIds {
    pub block_state_id: u32,
    pub item_id: i32,
    pub entity_type_id: i32,
}

impl FallbackIds {
    pub fn from_config(cfg: &ModConfig) -> Self {
        Self {
            block_state_id: cfg
                .placeholder_block_state_id
                .unwrap_or(DEFAULT_PLACEHOLDER_BLOCK_STATE_ID),
            item_id: cfg.placeholder_item_id.unwrap_or(DEFAULT_PLACEHOLDER_ITEM_ID),
            entity_type_id: cfg
                .placeholder_entity_type_id
                .unwrap_or(DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_defaults_when_unconfigured() {
        let ids = FallbackIds::from_config(&ModConfig::default());
        assert_eq!(ids.block_state_id, DEFAULT_PLACEHOLDER_BLOCK_STATE_ID);
        assert_eq!(ids.item_id, DEFAULT_PLACEHOLDER_ITEM_ID);
        assert_eq!(ids.entity_type_id, DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID);
    }

    #[test]
    fn respects_config_overrides() {
        let cfg = ModConfig {
            servers: Vec::new(),
            placeholder_block_state_id: Some(35_724),
            placeholder_item_id: Some(1_659),
            placeholder_entity_type_id: Some(10),
        };
        let ids = FallbackIds::from_config(&cfg);
        assert_eq!(ids.block_state_id, 35_724);
        assert_eq!(ids.item_id, 1_659);
        assert_eq!(ids.entity_type_id, 10);
    }
}
