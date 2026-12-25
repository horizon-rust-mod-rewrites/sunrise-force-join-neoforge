//! Fallback placeholder IDs for unmapped modded blocks, items, and entities.
//!
//! These mappers are registered with `sunrise_neoforge_bridge::api::register_fallback_*`
//! so any real mod port that registers a namespace-specific mapper automatically takes
//! precedence, while unclaimed modded content renders safely as placeholders instead of
//! crashing or disconnecting Sunrise.
//!
//! All default IDs below are verified **Sunrise 26.3 (protocol `777`)** numeric IDs,
//! because `sunrise_neoforge_bridge` forwards fallback mapper outputs directly to Sunrise.

use crate::config::ModConfig;

/// Default fallback vanilla Sunrise 26.3 (protocol `777`) block state ID
/// (`minecraft:magenta_concrete`, state ID `17_013`, opaque full cube), overridden when
/// `placeholder_block_state_id` is set in `sunrise-force-join-neoforge.toml`.
pub const DEFAULT_PLACEHOLDER_BLOCK_STATE_ID: u32 = 17_013;

/// Default fallback vanilla Sunrise 26.3 (protocol `777`) block state ID for non-solid
/// modded blocks (`minecraft:structure_void`, mapped from `767` state `12_549` -> `777`
/// state `16_832`, pass-through with zero collision and no visual occlusion), overridden
/// when `placeholder_non_solid_block_state_id` is set in `sunrise-force-join-neoforge.toml`.
pub const DEFAULT_NON_SOLID_PLACEHOLDER_BLOCK_STATE_ID: u32 = 16_832;

/// Default fallback Sunrise 26.3 (protocol `777`) item ID (`minecraft:magenta_concrete`,
/// protocol ID `691`), overridden when `placeholder_item_id` is set in
/// `sunrise-force-join-neoforge.toml`.
pub const DEFAULT_PLACEHOLDER_ITEM_ID: i32 = 691;

/// Safe vanilla Sunrise 26.3 (protocol `777`) entity type ID (`minecraft:armor_stand`,
/// protocol ID `5`) used when a server spawns an unknown modded entity type not claimed
/// by any addon mod.
pub const DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID: i32 = 5;

/// `ArmorStand.DATA_CLIENT_FLAGS` (index `15`, `BYTE`): small hitbox and model.
pub const ARMOR_STAND_FLAG_SMALL: u8 = 0x01;
/// `ArmorStand.DATA_CLIENT_FLAGS` (index `15`, `BYTE`): render arms.
pub const ARMOR_STAND_FLAG_SHOW_ARMS: u8 = 0x04;
/// `ArmorStand.DATA_CLIENT_FLAGS` (index `15`, `BYTE`): hide base plate.
pub const ARMOR_STAND_FLAG_NO_BASE_PLATE: u8 = 0x08;
/// `ArmorStand.DATA_CLIENT_FLAGS` (index `15`, `BYTE`): marker (zero clickable hitbox).
pub const ARMOR_STAND_FLAG_MARKER: u8 = 0x10;

/// Resolved fallback placeholder IDs from defaults + optional user config.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FallbackIds {
    pub block_state_id: u32,
    pub non_solid_block_state_id: u32,
    pub item_id: i32,
    pub entity_type_id: i32,
}

impl FallbackIds {
    pub fn from_config(cfg: &ModConfig) -> Self {
        Self {
            block_state_id: cfg
                .placeholder_block_state_id
                .unwrap_or(DEFAULT_PLACEHOLDER_BLOCK_STATE_ID),
            non_solid_block_state_id: cfg
                .placeholder_non_solid_block_state_id
                .unwrap_or(DEFAULT_NON_SOLID_PLACEHOLDER_BLOCK_STATE_ID),
            item_id: cfg.placeholder_item_id.unwrap_or(DEFAULT_PLACEHOLDER_ITEM_ID),
            entity_type_id: cfg
                .placeholder_entity_type_id
                .unwrap_or(DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID),
        }
    }
}

/// Config-driven fallback block, item, entity, and `ArmorStand` metadata policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FallbackPolicy {
    pub ids: FallbackIds,
    pub non_solid_block_patterns: Vec<String>,
    pub solid_block_patterns: Vec<String>,
    pub entity_marker: Option<bool>,
    pub entity_small: Option<bool>,
    pub non_clickable_entity_patterns: Vec<String>,
}

impl FallbackPolicy {
    pub fn from_config(cfg: &ModConfig) -> Self {
        Self {
            ids: FallbackIds::from_config(cfg),
            non_solid_block_patterns: cfg.non_solid_block_patterns.clone(),
            solid_block_patterns: cfg.solid_block_patterns.clone(),
            entity_marker: cfg.placeholder_entity_marker,
            entity_small: cfg.placeholder_entity_small,
            non_clickable_entity_patterns: cfg.non_clickable_entity_patterns.clone(),
        }
    }

    pub fn map_block(&self, resource_id: &str) -> u32 {
        if self.is_non_solid_block(resource_id) {
            self.ids.non_solid_block_state_id
        } else {
            self.ids.block_state_id
        }
    }

    pub fn is_non_solid_block(&self, resource_id: &str) -> bool {
        if self
            .solid_block_patterns
            .iter()
            .any(|p| matches_resource_pattern(resource_id, p))
        {
            return false;
        }
        if self
            .non_solid_block_patterns
            .iter()
            .any(|p| matches_resource_pattern(resource_id, p))
        {
            return true;
        }
        is_heuristic_non_solid_block(resource_id)
    }

    pub fn map_item(&self, _resource_id: &str) -> i32 {
        self.ids.item_id
    }

    pub fn map_entity(&self, _resource_id: &str) -> i32 {
        self.ids.entity_type_id
    }

    /// Compute optional `ArmorStand.DATA_CLIENT_FLAGS` (`index 15`, `BYTE`) for a
    /// fallback-remapped entity. Returns `None` when the configured placeholder entity
    /// is not `minecraft:armor_stand` or when neither `small` nor `marker` applies.
    pub fn armor_stand_client_flags(&self, resource_id: &str) -> Option<u8> {
        if self.ids.entity_type_id != DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID {
            return None;
        }
        let marker = self.entity_marker.unwrap_or_else(|| {
            self.non_clickable_entity_patterns
                .iter()
                .any(|p| matches_resource_pattern(resource_id, p))
                || is_heuristic_non_clickable_entity(resource_id)
        });
        let small = self.entity_small.unwrap_or(marker);
        let mut flags = 0u8;
        if small {
            flags |= ARMOR_STAND_FLAG_SMALL;
        }
        if marker {
            flags |= ARMOR_STAND_FLAG_MARKER;
        }
        if small || marker {
            flags |= ARMOR_STAND_FLAG_NO_BASE_PLATE;
        }
        (flags != 0).then_some(flags)
    }
}

/// Match a resource ID (`"namespace:path"`) against a case-insensitive user pattern.
///
/// - `"*"` matches everything.
/// - Patterns containing `':'`: trailing `'*'` matches prefix on full ID; otherwise exact match.
/// - Patterns without `':'`: match against the path portion (trailing `'*'` prefix,
///   leading `'*'` suffix, otherwise substring).
pub fn matches_resource_pattern(resource_id: &str, pattern: &str) -> bool {
    let pat = pattern.trim().to_ascii_lowercase();
    if pat.is_empty() {
        return false;
    }
    if pat == "*" {
        return true;
    }
    let id = resource_id.trim().to_ascii_lowercase();
    if pat.contains(':') {
        if let Some(prefix) = pat.strip_suffix('*') {
            id.starts_with(prefix)
        } else {
            id == pat
        }
    } else {
        let path = id.split_once(':').map_or(id.as_str(), |(_, p)| p);
        if let Some(prefix) = pat.strip_suffix('*') {
            path.starts_with(prefix)
        } else if let Some(suffix) = pat.strip_prefix('*') {
            path.ends_with(suffix)
        } else {
            path.contains(&pat)
        }
    }
}

/// Heuristic check for modded blocks that are typically non-solid / pass-through on the server
/// (crops, wild plants, carpets, torches, thin fixtures, cables, pipes, conduits).
pub fn is_heuristic_non_solid_block(resource_id: &str) -> bool {
    let id = resource_id.trim().to_ascii_lowercase();
    let path = id.split_once(':').map_or(id.as_str(), |(_, p)| p);
    if path.is_empty() || path.starts_with("block_state_") {
        return false;
    }

    let tokens: Vec<&str> = path.split(['_', '/']).filter(|t| !t.is_empty()).collect();
    if tokens.is_empty() {
        return false;
    }

    // Solid exclusions first to avoid false positives on structural/container blocks
    // (e.g. `farmersdelight:cabbage_crate`, `create:encased_fluid_pipe`, `ae2:cable_facade`).
    if tokens.iter().any(|t| matches!(*t, "encased" | "potted")) {
        return false;
    }
    if let Some(&last) = tokens.last() {
        if matches!(
            last,
            "block"
                | "blocks"
                | "crate"
                | "bale"
                | "bag"
                | "sack"
                | "barrel"
                | "chest"
                | "casing"
                | "facade"
                | "planks"
                | "log"
                | "logs"
                | "wood"
                | "stairs"
                | "slab"
                | "bricks"
                | "brick"
                | "ore"
                | "pillar"
                | "cabinet"
                | "table"
                | "box"
                | "planter"
                | "pot"
                | "tile"
                | "tiles"
                | "wall"
                | "fence"
                | "door"
                | "trapdoor"
                | "gate"
                | "machine"
                | "generator"
                | "furnace"
                | "tank"
                | "frame"
                | "shelf"
                | "drawer"
                | "desk"
                | "rack"
                | "storage"
                | "lamp"
                | "lantern"
                | "head"
                | "skull"
                | "statue"
                | "pedestal"
                | "altar"
                | "column"
                | "cooker"
                | "stove"
                | "oven"
                | "brazier"
                | "press"
                | "pump"
                | "valve"
                | "boiler"
                | "kiln"
                | "smelter"
                | "mill"
                | "crusher"
                | "grinder"
                | "mixer"
                | "burner"
                | "heater"
                | "reactor"
                | "turbine"
                | "compressor"
                | "extractor"
                | "collector"
                | "spawner"
                | "dispenser"
                | "dropper"
                | "hopper"
                | "crafter"
                | "cauldron"
                | "anvil"
        ) {
            return false;
        }
    }

    if path.starts_with("wild_")
        || path.ends_with("_pressure_plate")
        || path == "pressure_plate"
    {
        return true;
    }

    tokens.iter().any(|t| {
        matches!(
            *t,
            // Crops & wild plants
            "crop"
                | "crops"
                | "plant"
                | "plants"
                | "grass"
                | "tallgrass"
                | "fern"
                | "bush"
                | "shrub"
                | "flower"
                | "flowers"
                | "blossom"
                | "petal"
                | "petals"
                | "vine"
                | "vines"
                | "ivy"
                | "lichen"
                | "sapling"
                | "sprout"
                | "sprouts"
                | "shoot"
                | "shoots"
                | "seedling"
                | "reed"
                | "reeds"
                | "cattail"
                | "clover"
                | "mushroom"
                | "fungus"
                | "roots"
                | "weed"
                | "weeds"
                | "herb"
                | "herbs"
                | "seagrass"
                | "kelp"
                | "coral"
                | "lily"
                | "lotus"
                | "bramble"
                | "thorn"
                | "thorns"
                | "wildflower"
                | "wildflowers"
                | "foliage"
                | "cabbages"
                | "tomatoes"
                | "onions"
                | "rice"
                | "panicles"
                | "corn"
                | "barley"
                | "oat"
                | "oats"
                | "rye"
                | "flax"
                | "hemp"
                | "cotton"
                | "garlic"
                | "lettuce"
                | "pepper"
                | "peppers"
                | "strawberry"
                | "blueberry"
                | "blackberry"
                | "raspberry"
                | "cranberry"
                // Carpets, torches, thin pass-through fixtures
                | "carpet"
                | "rug"
                | "mat"
                | "torch"
                | "sconce"
                | "candle"
                | "button"
                | "lever"
                | "rail"
                | "rails"
                | "sign"
                | "banner"
                | "fire"
                | "tripwire"
                | "string"
                | "rope"
                | "web"
                | "cobweb"
                // Cables, pipes, conduits, ducts, wires, tubes
                | "cable"
                | "cables"
                | "pipe"
                | "pipes"
                | "conduit"
                | "conduits"
                | "duct"
                | "ducts"
                | "wire"
                | "wires"
                | "tube"
                | "tubes"
                | "transporter"
                | "conductor"
        )
    })
}

/// Heuristic check for small, invisible, or non-clickable modded entities (projectiles,
/// seats, anchors, custom displays/VFX) that should receive `ArmorStand` `Marker`/`Small`.
pub fn is_heuristic_non_clickable_entity(resource_id: &str) -> bool {
    let id = resource_id.trim().to_ascii_lowercase();
    let path = id.split_once(':').map_or(id.as_str(), |(_, p)| p);
    if path.is_empty() || path.starts_with("entity_") {
        return false;
    }

    path.split(['_', '/']).any(|t| {
        matches!(
            t,
            // Projectiles
            "projectile"
                | "arrow"
                | "bolt"
                | "bullet"
                | "shot"
                | "pellet"
                | "dart"
                | "missile"
                | "rocket"
                | "fireball"
                | "snowball"
                | "orb"
                | "shard"
                | "spear"
                | "javelin"
                | "dagger"
                | "knife"
                | "boomerang"
                | "shuriken"
                | "grenade"
                | "bomb"
                | "thrown"
                | "spell"
                | "beam"
                | "laser"
                | "spark"
                | "wave"
                | "slash"
                // Seats & anchors
                | "seat"
                | "sit"
                | "chair"
                | "stool"
                | "cushion"
                | "mount"
                | "anchor"
                | "dummy"
                | "marker"
                | "hitbox"
                | "part"
                | "camera"
                | "hook"
                | "bobber"
                | "leash"
                | "rope"
                | "chain"
                | "knot"
                | "falling"
                // Custom displays / VFX
                | "display"
                | "hologram"
                | "text"
                | "label"
                | "nametag"
                | "floating"
                | "particle"
                | "effect"
                | "cloud"
                | "aura"
                | "ring"
                | "trail"
                | "smoke"
                | "flame"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_sunrise_26_3_defaults_when_unconfigured() {
        let ids = FallbackIds::from_config(&ModConfig::default());
        assert_eq!(ids.block_state_id, 17_013);
        assert_eq!(ids.non_solid_block_state_id, 16_832);
        assert_eq!(ids.item_id, 691);
        assert_eq!(ids.entity_type_id, 5);
        assert_eq!(ids.block_state_id, DEFAULT_PLACEHOLDER_BLOCK_STATE_ID);
        assert_eq!(
            ids.non_solid_block_state_id,
            DEFAULT_NON_SOLID_PLACEHOLDER_BLOCK_STATE_ID
        );
        assert_eq!(ids.item_id, DEFAULT_PLACEHOLDER_ITEM_ID);
        assert_eq!(ids.entity_type_id, DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID);
    }

    #[test]
    fn respects_config_overrides() {
        let cfg = ModConfig {
            placeholder_block_state_id: Some(35_724),
            placeholder_non_solid_block_state_id: Some(2_363),
            placeholder_item_id: Some(1_659),
            placeholder_entity_type_id: Some(10),
            ..ModConfig::default()
        };
        let ids = FallbackIds::from_config(&cfg);
        assert_eq!(ids.block_state_id, 35_724);
        assert_eq!(ids.non_solid_block_state_id, 2_363);
        assert_eq!(ids.item_id, 1_659);
        assert_eq!(ids.entity_type_id, 10);
    }

    #[test]
    fn classifies_non_solid_and_solid_modded_blocks() {
        let policy = FallbackPolicy::from_config(&ModConfig::default());

        for non_solid in [
            "farmersdelight:wild_cabbages",
            "farmersdelight:rice_panicles",
            "pipez:item_pipe",
            "ae2:fluix_glass_cable",
            "mod:stone_button",
            "mod:obsidian_pressure_plate",
            "decorative:plush_carpet",
            "torches:wall_torch",
            "mekanism:basic_universal_cable",
            "mekanism:basic_logistical_transporter",
            "biomesoplenty:wildflower",
            "mod:plants/hanging_vine",
        ] {
            assert_eq!(
                policy.map_block(non_solid),
                DEFAULT_NON_SOLID_PLACEHOLDER_BLOCK_STATE_ID,
                "expected non-solid placeholder for {non_solid}"
            );
        }

        for solid in [
            "mekanism:steel_casing",
            "farmersdelight:cabbage_crate",
            "farmersdelight:rice_bale",
            "create:encased_fluid_pipe",
            "ae2:cable_facade",
            "biomesoplenty:potted_wildflower",
            "mymod:torch_block",
            "mymod:iron_bars",
            "mymod:oak_glass_pane",
            "mymod:copper_fence",
            "mymod:stone_wall",
            "mymod:brass_door",
            "mymod:hatch_trapdoor",
            "mymod:oak_gate",
            "mymod:rice_cooker",
            "mymod:fire_brazier",
            "mymod:pipe_press",
            "mymod:reed_mill",
            "unknown:block_state_30000",
        ] {
            assert_eq!(
                policy.map_block(solid),
                DEFAULT_PLACEHOLDER_BLOCK_STATE_ID,
                "expected solid placeholder for {solid}"
            );
        }
    }

    #[test]
    fn pattern_overrides_control_block_classification() {
        let cfg = ModConfig {
            non_solid_block_patterns: vec!["custom:*".to_owned(), "thin_*".to_owned(), "mesh".to_owned()],
            solid_block_patterns: vec!["custom:solid_cube".to_owned(), "pipez:item_pipe".to_owned()],
            ..ModConfig::default()
        };
        let policy = FallbackPolicy::from_config(&cfg);

        assert_eq!(
            policy.map_block("custom:anything"),
            DEFAULT_NON_SOLID_PLACEHOLDER_BLOCK_STATE_ID
        );
        assert_eq!(
            policy.map_block("custom:solid_cube"),
            DEFAULT_PLACEHOLDER_BLOCK_STATE_ID
        );
        assert_eq!(
            policy.map_block("pipez:item_pipe"),
            DEFAULT_PLACEHOLDER_BLOCK_STATE_ID
        );
        assert_eq!(
            policy.map_block("other:thin_panel"),
            DEFAULT_NON_SOLID_PLACEHOLDER_BLOCK_STATE_ID
        );
        assert_eq!(
            policy.map_block("other:copper_mesh_grid"),
            DEFAULT_NON_SOLID_PLACEHOLDER_BLOCK_STATE_ID
        );
        assert!(matches_resource_pattern("a:foo_bar", "*_bar"));
        assert!(!matches_resource_pattern("a:foo_bar", "a:foo"));
        assert!(!matches_resource_pattern("a:foo_bar", "  "));
    }

    #[test]
    fn computes_armor_stand_client_flags_combinations() {
        let auto_policy = FallbackPolicy::from_config(&ModConfig::default());
        assert_eq!(
            auto_policy.armor_stand_client_flags("mod_x:magic_projectile"),
            Some(ARMOR_STAND_FLAG_SMALL | ARMOR_STAND_FLAG_NO_BASE_PLATE | ARMOR_STAND_FLAG_MARKER)
        );
        assert_eq!(
            auto_policy.armor_stand_client_flags("create:seat"),
            Some(ARMOR_STAND_FLAG_SMALL | ARMOR_STAND_FLAG_NO_BASE_PLATE | ARMOR_STAND_FLAG_MARKER)
        );
        assert_eq!(
            auto_policy.armor_stand_client_flags("holo:text_display"),
            Some(ARMOR_STAND_FLAG_SMALL | ARMOR_STAND_FLAG_NO_BASE_PLATE | ARMOR_STAND_FLAG_MARKER)
        );
        assert_eq!(
            auto_policy.armor_stand_client_flags("alexsmobs:grizzly_bear"),
            None
        );
        assert_eq!(auto_policy.armor_stand_client_flags("unknown:entity_201"), None);

        let pattern_cfg = ModConfig {
            non_clickable_entity_patterns: vec!["mymod:wisp".to_owned()],
            ..ModConfig::default()
        };
        let pattern_policy = FallbackPolicy::from_config(&pattern_cfg);
        assert_eq!(
            pattern_policy.armor_stand_client_flags("mymod:wisp"),
            Some(ARMOR_STAND_FLAG_SMALL | ARMOR_STAND_FLAG_NO_BASE_PLATE | ARMOR_STAND_FLAG_MARKER)
        );

        let marker_only = FallbackPolicy::from_config(&ModConfig {
            placeholder_entity_marker: Some(true),
            placeholder_entity_small: Some(false),
            ..ModConfig::default()
        });
        assert_eq!(
            marker_only.armor_stand_client_flags("alexsmobs:grizzly_bear"),
            Some(ARMOR_STAND_FLAG_NO_BASE_PLATE | ARMOR_STAND_FLAG_MARKER)
        );

        let disabled = FallbackPolicy::from_config(&ModConfig {
            placeholder_entity_marker: Some(false),
            placeholder_entity_small: Some(false),
            ..ModConfig::default()
        });
        assert_eq!(disabled.armor_stand_client_flags("mod_x:magic_projectile"), None);

        let small_only = FallbackPolicy::from_config(&ModConfig {
            placeholder_entity_marker: Some(false),
            placeholder_entity_small: Some(true),
            ..ModConfig::default()
        });
        assert_eq!(
            small_only.armor_stand_client_flags("mod_x:magic_projectile"),
            Some(ARMOR_STAND_FLAG_SMALL | ARMOR_STAND_FLAG_NO_BASE_PLATE)
        );

        let custom_entity = FallbackPolicy::from_config(&ModConfig {
            placeholder_entity_type_id: Some(154),
            placeholder_entity_marker: Some(true),
            placeholder_entity_small: Some(true),
            ..ModConfig::default()
        });
        assert_eq!(custom_entity.armor_stand_client_flags("mod_x:magic_projectile"), None);
    }
}
