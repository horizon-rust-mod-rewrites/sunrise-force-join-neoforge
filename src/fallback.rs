//! Fallback placeholder IDs for unmapped modded blocks, items, and entities.
//!
//! These mappers are registered with `sunrise_neoforge_bridge::api::register_fallback_*`
//! so any real mod port that registers a namespace-specific mapper automatically takes
//! precedence, while unclaimed modded content renders safely as placeholders instead of
//! crashing or disconnecting Sunrise.
//!
//! All default IDs below are verified **Sunrise 26.3 (protocol `777`)** and
//! **Horizon 26.4.1 (protocol `779`)** numeric IDs, because the bridge forwards
//! fallback mapper outputs directly to the target client.

use std::collections::BTreeMap;

use crate::config::ModConfig;
use crate::target::TARGET;
use crate::target::bridge::api::{EquippableSlot, MappedItem, entity_placeholders};

/// Default fallback vanilla block state ID (`minecraft:magenta_concrete`, opaque full cube):
/// `17_842` on Horizon `26.4.1` (`779`), `17_013` on Sunrise `26.3` (`777`), overridden when
/// `placeholder_block_state_id` is set in the config file.
pub const DEFAULT_PLACEHOLDER_BLOCK_STATE_ID: u32 = if TARGET.is_horizon_779() {
    17_842
} else {
    17_013
};

/// Default fallback vanilla block state ID for non-solid modded blocks
/// (`minecraft:structure_void`, pass-through with zero collision and no visual occlusion):
/// `17_661` on Horizon `26.4.1` (`779`), `16_832` on Sunrise `26.3` (`777`), overridden when
/// `placeholder_non_solid_block_state_id` is set in the config file.
pub const DEFAULT_NON_SOLID_PLACEHOLDER_BLOCK_STATE_ID: u32 = if TARGET.is_horizon_779() {
    17_661
} else {
    16_832
};

/// Default fallback item ID (`minecraft:magenta_concrete`):
/// `713` on Horizon `26.4.1` (`779`), `691` on Sunrise `26.3` (`777`), overridden when
/// `placeholder_item_id` is set in the config file.
pub const DEFAULT_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 713 } else { 691 };

/// Default category placeholder item IDs (Horizon `26.4.1` / `779` vs Sunrise `26.3` / `777`).
pub const DEFAULT_HELMET_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_091 } else { 1_068 }; // minecraft:leather_helmet
pub const DEFAULT_CHESTPLATE_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_092 } else { 1_069 }; // minecraft:leather_chestplate
pub const DEFAULT_LEGGINGS_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_093 } else { 1_070 }; // minecraft:leather_leggings
pub const DEFAULT_BOOTS_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_094 } else { 1_071 }; // minecraft:leather_boots
pub const DEFAULT_SWORD_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_068 } else { 1_045 }; // minecraft:iron_sword
pub const DEFAULT_PICKAXE_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_070 } else { 1_047 }; // minecraft:iron_pickaxe
pub const DEFAULT_AXE_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_071 } else { 1_048 }; // minecraft:iron_axe
pub const DEFAULT_SHOVEL_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_069 } else { 1_046 }; // minecraft:iron_shovel
pub const DEFAULT_HOE_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_072 } else { 1_049 }; // minecraft:iron_hoe
pub const DEFAULT_BOW_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_031 } else { 1_008 }; // minecraft:bow
pub const DEFAULT_SHIELD_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_471 } else { 1_446 }; // minecraft:shield
pub const DEFAULT_FOOD_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_030 } else { 1_007 }; // minecraft:apple
pub const DEFAULT_POTION_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_295 } else { 1_271 }; // minecraft:potion
pub const DEFAULT_BOOK_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_170 } else { 1_146 }; // minecraft:book
pub const DEFAULT_MUSIC_DISC_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_485 } else { 1_460 }; // minecraft:music_disc_13
pub const DEFAULT_SPAWN_EGG_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_306 } else { 1_282 }; // minecraft:pig_spawn_egg
pub const DEFAULT_INGOT_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_041 } else { 1_018 }; // minecraft:iron_ingot
pub const DEFAULT_NUGGET_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_481 } else { 1_456 }; // minecraft:iron_nugget
pub const DEFAULT_GEM_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_035 } else { 1_012 }; // minecraft:diamond
pub const DEFAULT_DUST_PLACEHOLDER_ITEM_ID: i32 = if TARGET.is_horizon_779() { 1_213 } else { 1_189 }; // minecraft:glowstone_dust

/// Safe vanilla entity type ID (`minecraft:armor_stand`, protocol ID `5` on both `777` and `779`)
/// used when a server spawns an unknown modded entity type not claimed by any addon mod.
pub const DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID: i32 = entity_placeholders::ARMOR_STAND;

/// Default rideable/seat/vehicle placeholder entity type ID (`minecraft:minecart`:
/// `86` on Sunrise `26.3` / `777`, `88` on Horizon `26.4.1` / `779`).
pub const DEFAULT_RIDEABLE_ENTITY_TYPE_ID: i32 = entity_placeholders::MINECART;

/// Default rideable watercraft placeholder entity type ID (`minecraft:oak_boat`:
/// `90` on Sunrise `26.3` / `777`, `92` on Horizon `26.4.1` / `779`).
pub const DEFAULT_WATERCRAFT_ENTITY_TYPE_ID: i32 = entity_placeholders::OAK_BOAT;

/// Default format template for synthesized fallback `ITEM_NAME`.
pub const DEFAULT_ITEM_NAME_FORMAT: &str = "{name}";
/// Default format template for synthesized fallback item `LORE`.
pub const DEFAULT_ITEM_LORE_FORMAT: &str = "{id}";

/// `ArmorStand.DATA_CLIENT_FLAGS` (index `15`, `BYTE`): small hitbox and model.
pub const ARMOR_STAND_FLAG_SMALL: u8 = 0x01;
/// `ArmorStand.DATA_CLIENT_FLAGS` (index `15`, `BYTE`): render arms.
pub const ARMOR_STAND_FLAG_SHOW_ARMS: u8 = 0x04;
/// `ArmorStand.DATA_CLIENT_FLAGS` (index `15`, `BYTE`): hide base plate.
pub const ARMOR_STAND_FLAG_NO_BASE_PLATE: u8 = 0x08;
/// `ArmorStand.DATA_CLIENT_FLAGS` (index `15`, `BYTE`): marker (zero clickable hitbox).
pub const ARMOR_STAND_FLAG_MARKER: u8 = 0x10;

/// Generic, mod-agnostic item placeholder categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ItemCategory {
    Helmet,
    Chestplate,
    Leggings,
    Boots,
    Sword,
    Pickaxe,
    Axe,
    Shovel,
    Hoe,
    Bow,
    Shield,
    Food,
    Potion,
    Book,
    MusicDisc,
    SpawnEgg,
    Ingot,
    Nugget,
    Gem,
    Dust,
}

impl ItemCategory {
    /// Return the default Sunrise 26.3 (`777`) vanilla item ID for this category.
    pub fn default_placeholder_item_id(self) -> i32 {
        match self {
            Self::Helmet => DEFAULT_HELMET_PLACEHOLDER_ITEM_ID,
            Self::Chestplate => DEFAULT_CHESTPLATE_PLACEHOLDER_ITEM_ID,
            Self::Leggings => DEFAULT_LEGGINGS_PLACEHOLDER_ITEM_ID,
            Self::Boots => DEFAULT_BOOTS_PLACEHOLDER_ITEM_ID,
            Self::Sword => DEFAULT_SWORD_PLACEHOLDER_ITEM_ID,
            Self::Pickaxe => DEFAULT_PICKAXE_PLACEHOLDER_ITEM_ID,
            Self::Axe => DEFAULT_AXE_PLACEHOLDER_ITEM_ID,
            Self::Shovel => DEFAULT_SHOVEL_PLACEHOLDER_ITEM_ID,
            Self::Hoe => DEFAULT_HOE_PLACEHOLDER_ITEM_ID,
            Self::Bow => DEFAULT_BOW_PLACEHOLDER_ITEM_ID,
            Self::Shield => DEFAULT_SHIELD_PLACEHOLDER_ITEM_ID,
            Self::Food => DEFAULT_FOOD_PLACEHOLDER_ITEM_ID,
            Self::Potion => DEFAULT_POTION_PLACEHOLDER_ITEM_ID,
            Self::Book => DEFAULT_BOOK_PLACEHOLDER_ITEM_ID,
            Self::MusicDisc => DEFAULT_MUSIC_DISC_PLACEHOLDER_ITEM_ID,
            Self::SpawnEgg => DEFAULT_SPAWN_EGG_PLACEHOLDER_ITEM_ID,
            Self::Ingot => DEFAULT_INGOT_PLACEHOLDER_ITEM_ID,
            Self::Nugget => DEFAULT_NUGGET_PLACEHOLDER_ITEM_ID,
            Self::Gem => DEFAULT_GEM_PLACEHOLDER_ITEM_ID,
            Self::Dust => DEFAULT_DUST_PLACEHOLDER_ITEM_ID,
        }
    }

    /// Parse a category key from `[item_category_placeholders]` case-insensitively.
    pub fn from_config_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "helmet" => Some(Self::Helmet),
            "chestplate" => Some(Self::Chestplate),
            "leggings" => Some(Self::Leggings),
            "boots" => Some(Self::Boots),
            "sword" => Some(Self::Sword),
            "pickaxe" => Some(Self::Pickaxe),
            "axe" => Some(Self::Axe),
            "shovel" => Some(Self::Shovel),
            "hoe" => Some(Self::Hoe),
            "bow" => Some(Self::Bow),
            "shield" => Some(Self::Shield),
            "food" => Some(Self::Food),
            "potion" => Some(Self::Potion),
            "book" => Some(Self::Book),
            "music_disc" => Some(Self::MusicDisc),
            "spawn_egg" => Some(Self::SpawnEgg),
            "ingot" => Some(Self::Ingot),
            "nugget" => Some(Self::Nugget),
            "gem" => Some(Self::Gem),
            "dust" => Some(Self::Dust),
            _ => None,
        }
    }

    /// Return the corresponding vanilla `minecraft:equippable` slot for wearable armor categories.
    pub fn equippable_slot(self) -> Option<EquippableSlot> {
        match self {
            Self::Helmet => Some(EquippableSlot::Head),
            Self::Chestplate => Some(EquippableSlot::Chest),
            Self::Leggings => Some(EquippableSlot::Legs),
            Self::Boots => Some(EquippableSlot::Feet),
            _ => None,
        }
    }
}

/// Resolved fallback placeholder IDs from defaults + optional user config.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FallbackIds {
    pub block_state_id: u32,
    pub non_solid_block_state_id: u32,
    pub item_id: i32,
    pub entity_type_id: i32,
    pub rideable_entity_type_id: i32,
    pub watercraft_entity_type_id: i32,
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
            rideable_entity_type_id: cfg
                .placeholder_rideable_entity_type_id
                .unwrap_or(DEFAULT_RIDEABLE_ENTITY_TYPE_ID),
            watercraft_entity_type_id: cfg
                .placeholder_watercraft_entity_type_id
                .unwrap_or(DEFAULT_WATERCRAFT_ENTITY_TYPE_ID),
        }
    }
}

/// Config-driven fallback block, item, entity, and `ArmorStand` metadata policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FallbackPolicy {
    pub ids: FallbackIds,
    pub non_solid_block_patterns: Vec<String>,
    pub solid_block_patterns: Vec<String>,
    pub category_item_placeholders: bool,
    pub item_category_placeholders: BTreeMap<ItemCategory, i32>,
    pub item_placeholder_overrides: Vec<(String, i32)>,
    pub preserve_item_identity: bool,
    pub item_name_format: String,
    pub item_lore_format: String,
    pub entity_marker: Option<bool>,
    pub entity_small: Option<bool>,
    pub non_clickable_entity_patterns: Vec<String>,
    pub rideable_entity_placeholders: bool,
    pub rideable_entity_patterns: Vec<String>,
    pub watercraft_entity_patterns: Vec<String>,
    pub non_rideable_entity_patterns: Vec<String>,
}

impl FallbackPolicy {
    pub fn from_config(cfg: &ModConfig) -> Self {
        let item_category_placeholders = cfg
            .item_category_placeholders
            .iter()
            .filter_map(|(k, &v)| ItemCategory::from_config_key(k).map(|cat| (cat, v)))
            .collect();
        Self {
            ids: FallbackIds::from_config(cfg),
            non_solid_block_patterns: cfg.non_solid_block_patterns.clone(),
            solid_block_patterns: cfg.solid_block_patterns.clone(),
            category_item_placeholders: cfg.category_item_placeholders.unwrap_or(true),
            item_category_placeholders,
            item_placeholder_overrides: cfg.item_placeholder_overrides.clone(),
            preserve_item_identity: cfg.preserve_item_identity.unwrap_or(true),
            item_name_format: cfg
                .item_name_format
                .clone()
                .unwrap_or_else(|| DEFAULT_ITEM_NAME_FORMAT.to_owned()),
            item_lore_format: cfg
                .item_lore_format
                .clone()
                .unwrap_or_else(|| DEFAULT_ITEM_LORE_FORMAT.to_owned()),
            entity_marker: cfg.placeholder_entity_marker,
            entity_small: cfg.placeholder_entity_small,
            non_clickable_entity_patterns: cfg.non_clickable_entity_patterns.clone(),
            rideable_entity_placeholders: cfg.rideable_entity_placeholders.unwrap_or(true),
            rideable_entity_patterns: cfg.rideable_entity_patterns.clone(),
            watercraft_entity_patterns: cfg.watercraft_entity_patterns.clone(),
            non_rideable_entity_patterns: cfg.non_rideable_entity_patterns.clone(),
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

    pub fn map_item(&self, resource_id: &str) -> i32 {
        if let Some((_, item_id)) = self
            .item_placeholder_overrides
            .iter()
            .find(|(pattern, _)| matches_resource_pattern(resource_id, pattern))
        {
            return *item_id;
        }
        if self.category_item_placeholders
            && let Some(category) = classify_heuristic_item(resource_id)
        {
            return self
                .item_category_placeholders
                .get(&category)
                .copied()
                .unwrap_or_else(|| category.default_placeholder_item_id());
        }
        self.ids.item_id
    }

    /// Map a modded item to a vanilla placeholder [`MappedItem`] with optional display name,
    /// `"namespace:path"` lore, and `minecraft:equippable` slot hint for armor categories.
    pub fn map_item_extended(&self, resource_id: &str) -> MappedItem {
        let mut mapped = MappedItem::new(self.map_item(resource_id));
        if self.preserve_item_identity {
            let name = format_item_identity(&self.item_name_format, resource_id);
            mapped = mapped.with_item_name(name);
            let lore = format_item_identity(&self.item_lore_format, resource_id);
            if !lore.is_empty() {
                mapped = mapped.with_lore_line(lore);
            }
        } else {
            // Suppress bridge auto-synthesized ITEM_NAME when identity preservation is disabled.
            mapped = mapped.with_item_name("");
        }
        if self.category_item_placeholders
            && let Some(slot) = classify_heuristic_item(resource_id)
                .and_then(ItemCategory::equippable_slot)
        {
            mapped = mapped.with_equippable_slot(slot);
        }
        mapped
    }

    pub fn map_entity(&self, resource_id: &str) -> i32 {
        if self
            .non_rideable_entity_patterns
            .iter()
            .any(|p| matches_resource_pattern(resource_id, p))
        {
            return self.ids.entity_type_id;
        }
        if self
            .watercraft_entity_patterns
            .iter()
            .any(|p| matches_resource_pattern(resource_id, p))
        {
            return self.ids.watercraft_entity_type_id;
        }
        if self
            .rideable_entity_patterns
            .iter()
            .any(|p| matches_resource_pattern(resource_id, p))
        {
            return self.ids.rideable_entity_type_id;
        }
        if self.rideable_entity_placeholders {
            if is_heuristic_watercraft_entity(resource_id) {
                return self.ids.watercraft_entity_type_id;
            }
            if is_heuristic_rideable_entity(resource_id) {
                return self.ids.rideable_entity_type_id;
            }
        }
        self.ids.entity_type_id
    }

    /// Compute optional `ArmorStand.DATA_CLIENT_FLAGS` (`index 15`, `BYTE`) for a
    /// fallback-remapped entity. Returns `None` when the mapped placeholder entity
    /// is not `minecraft:armor_stand` or when neither `small` nor `marker` applies.
    pub fn armor_stand_client_flags(&self, resource_id: &str) -> Option<u8> {
        if self.map_entity(resource_id) != DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID {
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

/// Convert a Minecraft resource ID (e.g. `"mod_a:armor/mythril_helmet"`) into a readable
/// title-cased display name (e.g. `"Mythril Helmet"`).
pub fn humanize_resource_id(resource_id: &str) -> String {
    let trimmed = resource_id.trim();
    let path = trimmed.split_once(':').map_or(trimmed, |(_, p)| p);
    let leaf = path.rsplit('/').next().unwrap_or(path);
    let mut out = String::with_capacity(leaf.len());
    for word in leaf.split('_').filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            for up in first.to_uppercase() {
                out.push(up);
            }
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() {
        trimmed.to_owned()
    } else {
        out
    }
}

/// Render an item identity format template supporting `{name}`, `{id}`, `{namespace}`, and `{path}`.
pub fn format_item_identity(template: &str, resource_id: &str) -> String {
    let id = resource_id.trim();
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let name = humanize_resource_id(id);
    let mut out = String::with_capacity(template.len() + id.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        if let Some(tail) = after.strip_prefix("{name}") {
            out.push_str(&name);
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{id}") {
            out.push_str(id);
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{namespace}") {
            out.push_str(namespace);
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{path}") {
            out.push_str(path);
            rest = tail;
        } else {
            out.push('{');
            rest = &after[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Match a resource ID (`"namespace:path"`) against a case-insensitive user pattern.
///
/// - `"*"` matches everything.
/// - Patterns containing `':'`: match namespace and path separately when `'*'` is present,
///   otherwise exact match on the full ID.
/// - Patterns without `':'`: match against the path portion (wildcard `'*'` anywhere when
///   present, otherwise substring).
pub fn matches_resource_pattern(resource_id: &str, pattern: &str) -> bool {
    let pat = pattern.trim().to_ascii_lowercase();
    if pat.is_empty() {
        return false;
    }
    if pat == "*" {
        return true;
    }
    let id = resource_id.trim().to_ascii_lowercase();
    if let Some((pat_ns, pat_path)) = pat.split_once(':') {
        if pat.contains('*') {
            let Some((id_ns, id_path)) = id.split_once(':') else {
                return false;
            };
            matches_wildcard(id_ns, pat_ns) && matches_wildcard(id_path, pat_path)
        } else {
            id == pat
        }
    } else {
        let path = id.split_once(':').map_or(id.as_str(), |(_, p)| p);
        if pat.contains('*') {
            matches_wildcard(path, &pat)
        } else {
            path.contains(&pat)
        }
    }
}

fn matches_wildcard(text: &str, pattern: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(first) = parts.next() else {
        return false;
    };
    let Some(last) = parts.next_back() else {
        return text == first;
    };
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    for middle in parts {
        if middle.is_empty() {
            continue;
        }
        let Some(idx) = rest.find(middle) else {
            return false;
        };
        rest = &rest[idx + middle.len()..];
    }
    rest.ends_with(last)
}

/// Generic, mod-agnostic heuristic classification for fallback item placeholders.
pub fn classify_heuristic_item(resource_id: &str) -> Option<ItemCategory> {
    let id = resource_id.trim().to_ascii_lowercase();
    let path = id.split_once(':').map_or(id.as_str(), |(_, p)| p);
    if path.is_empty()
        || path
            .strip_prefix("item_")
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }

    let tokens: Vec<&str> = path.split(['_', '/']).filter(|t| !t.is_empty()).collect();
    let &last = tokens.last()?;
    let leaf = path.rsplit('/').next().unwrap_or(path);

    // Exclude structural/block/template/part items so they keep the generic cube placeholder.
    if tokens.iter().any(|t| matches!(*t, "encased" | "potted")) {
        return None;
    }
    if matches!(
        last,
        "block"
            | "blocks"
            | "ore"
            | "crate"
            | "bale"
            | "bag"
            | "sack"
            | "barrel"
            | "chest"
            | "casing"
            | "planks"
            | "log"
            | "logs"
            | "wood"
            | "leaves"
            | "sapling"
            | "stairs"
            | "slab"
            | "wall"
            | "fence"
            | "door"
            | "trapdoor"
            | "gate"
            | "brick"
            | "bricks"
            | "tile"
            | "tiles"
            | "pillar"
            | "stand"
            | "rack"
            | "shelf"
            | "bookshelf"
            | "table"
            | "cabinet"
            | "pedestal"
            | "statue"
            | "box"
            | "frame"
            | "sign"
            | "banner"
            | "carpet"
            | "template"
            | "trim"
            | "pattern"
            | "sherd"
            | "upgrade"
            | "mold"
            | "cast"
            | "head"
            | "blade"
            | "handle"
            | "grip"
            | "binding"
            | "rod"
            | "shaft"
            | "gear"
            | "plate"
            | "sheet"
            | "wire"
            | "pipe"
            | "cable"
            | "machine"
            | "furnace"
            | "press"
            | "mill"
            | "grinder"
            | "crusher"
            | "mixer"
            | "tank"
            | "lamp"
            | "lantern"
            | "torch"
            | "bush"
            | "crop"
            | "crops"
            | "plant"
            | "vine"
            | "flower"
            | "seeds"
            | "seed"
            | "cauldron"
            | "anvil"
    ) {
        return None;
    }

    if leaf == "spawn_egg" || leaf.ends_with("_spawn_egg") || leaf.starts_with("spawn_egg_") {
        return Some(ItemCategory::SpawnEgg);
    }
    if leaf == "music_disc" || leaf.starts_with("music_disc_") || leaf.ends_with("_music_disc") {
        return Some(ItemCategory::MusicDisc);
    }
    if leaf.starts_with("ingot_") {
        return Some(ItemCategory::Ingot);
    }
    if leaf.starts_with("nugget_") {
        return Some(ItemCategory::Nugget);
    }
    if leaf.starts_with("dust_") {
        return Some(ItemCategory::Dust);
    }
    if leaf.starts_with("gem_") {
        return Some(ItemCategory::Gem);
    }

    let category = match last {
        // Armor
        "helmet" | "helm" | "hood" | "crown" | "goggles" | "headgear" => ItemCategory::Helmet,
        "chestplate" | "cuirass" | "tunic" | "chestpiece" | "breastplate" | "robe" | "cloak"
        | "vest" => ItemCategory::Chestplate,
        "leggings" | "greaves" | "pants" | "trousers" => ItemCategory::Leggings,
        "boots" | "shoes" | "sandals" | "slippers" | "sabaton" | "sabatons" => ItemCategory::Boots,
        // Weapons & tools
        "sword" | "katana" | "rapier" | "claymore" | "scimitar" | "sabre" | "saber" | "dagger"
        | "knife" | "cutlass" | "glaive" | "halberd" | "machete" => ItemCategory::Sword,
        "pickaxe" | "paxel" | "mattock" => ItemCategory::Pickaxe,
        "axe" | "hatchet" | "battleaxe" | "greataxe" | "lumberaxe" | "tomahawk" => {
            ItemCategory::Axe
        }
        "shovel" | "spade" | "excavator" => ItemCategory::Shovel,
        "hoe" | "scythe" | "sickle" => ItemCategory::Hoe,
        "bow" | "longbow" | "shortbow" | "crossbow" => ItemCategory::Bow,
        "shield" | "buckler" => ItemCategory::Shield,
        // Consumables
        "potion" | "elixir" | "tonic" | "flask" | "vial" | "brew" | "nectar" | "draught"
        | "tea" | "coffee" | "juice" | "cider" | "smoothie" | "milkshake" | "soda" | "wine"
        | "ale" | "mead" => ItemCategory::Potion,
        "apple" | "bread" | "pie" | "cake" | "cookie" | "sandwich" | "burger" | "stew"
        | "soup" | "salad" | "steak" | "roast" | "bacon" | "sausage" | "jerky" | "cheese"
        | "berry" | "berries" | "fruit" | "donut" | "doughnut" | "muffin" | "cupcake"
        | "pancake" | "waffle" | "noodles" | "pasta" | "pizza" | "taco" | "burrito" | "sushi"
        | "dumpling" | "roll" | "bun" | "toast" | "omelette" | "tart" | "pudding" | "candy"
        | "chocolate" | "ration" | "rations" | "meal" | "feast" | "slice" | "fillet" | "chop"
        | "cutlet" | "skewer" | "kebab" | "curry" | "broth" | "porridge" => ItemCategory::Food,
        // Books & materials
        "book" | "tome" | "grimoire" | "codex" | "manual" | "guide" | "guidebook" | "journal"
        | "almanac" | "lexicon" | "compendium" | "scroll" => ItemCategory::Book,
        "ingot" => ItemCategory::Ingot,
        "nugget" => ItemCategory::Nugget,
        "gem" | "crystal" | "shard" => ItemCategory::Gem,
        "dust" | "powder" | "flour" => ItemCategory::Dust,
        _ => {
            if leaf.starts_with("cooked_")
                || leaf.starts_with("roasted_")
                || leaf.starts_with("baked_")
                || leaf.starts_with("fried_")
                || leaf.starts_with("grilled_")
                || leaf.starts_with("smoked_")
            {
                ItemCategory::Food
            } else {
                return None;
            }
        }
    };
    Some(category)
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
    if let Some(&last) = tokens.last()
        && matches!(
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
        )
    {
        return false;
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

fn is_excluded_from_rideable_heuristic(tokens: &[&str]) -> bool {
    tokens.iter().any(|t| {
        matches!(
            *t,
            "projectile"
                | "arrow"
                | "bolt"
                | "bullet"
                | "spell"
                | "beam"
                | "laser"
                | "particle"
                | "effect"
                | "display"
                | "hologram"
                | "text"
                | "label"
                | "item"
                | "drop"
                | "falling"
                | "part"
                | "wheel"
                | "engine"
                | "motor"
                | "sail"
                | "oar"
                | "paddle"
                | "anchor"
                | "hook"
                | "spawner"
                | "chest"
                | "crate"
                | "dummy"
                | "hitbox"
                | "marker"
        )
    })
}

/// Heuristic check for modded watercraft entities (boats, rafts, ships, submarines) that
/// should use a rideable boat placeholder (`minecraft:oak_boat`) instead of `ArmorStand`.
pub fn is_heuristic_watercraft_entity(resource_id: &str) -> bool {
    let id = resource_id.trim().to_ascii_lowercase();
    let path = id.split_once(':').map_or(id.as_str(), |(_, p)| p);
    if path.is_empty() || path.starts_with("entity_") {
        return false;
    }
    let tokens: Vec<&str> = path.split(['_', '/']).filter(|t| !t.is_empty()).collect();
    if tokens.is_empty() || is_excluded_from_rideable_heuristic(&tokens) {
        return false;
    }
    tokens.iter().any(|t| {
        matches!(
            *t,
            "boat"
                | "raft"
                | "canoe"
                | "kayak"
                | "skiff"
                | "ship"
                | "vessel"
                | "yacht"
                | "dinghy"
                | "gondola"
                | "sailboat"
                | "rowboat"
                | "motorboat"
                | "speedboat"
                | "submarine"
                | "submersible"
                | "ferry"
                | "barge"
                | "jetski"
                | "hovercraft"
        )
    })
}

/// Heuristic check for modded seats and land/air vehicles (chairs, stools, carts, cars,
/// trains, planes, airships) that should use a rideable vehicle placeholder (`minecraft:minecart`).
pub fn is_heuristic_rideable_entity(resource_id: &str) -> bool {
    let id = resource_id.trim().to_ascii_lowercase();
    let path = id.split_once(':').map_or(id.as_str(), |(_, p)| p);
    if path.is_empty() || path.starts_with("entity_") {
        return false;
    }
    let tokens: Vec<&str> = path.split(['_', '/']).filter(|t| !t.is_empty()).collect();
    if tokens.is_empty() || is_excluded_from_rideable_heuristic(&tokens) {
        return false;
    }
    tokens.iter().any(|t| {
        matches!(
            *t,
            "seat"
                | "sit"
                | "sittable"
                | "chair"
                | "stool"
                | "bench"
                | "couch"
                | "sofa"
                | "cushion"
                | "saddle"
                | "mount"
                | "rideable"
                | "vehicle"
                | "cart"
                | "minecart"
                | "carriage"
                | "wagon"
                | "chariot"
                | "sled"
                | "sleigh"
                | "car"
                | "truck"
                | "van"
                | "bus"
                | "jeep"
                | "buggy"
                | "rover"
                | "tractor"
                | "bike"
                | "bicycle"
                | "motorcycle"
                | "motorbike"
                | "scooter"
                | "atv"
                | "quad"
                | "train"
                | "locomotive"
                | "tram"
                | "trolley"
                | "monorail"
                | "plane"
                | "airplane"
                | "biplane"
                | "jet"
                | "helicopter"
                | "chopper"
                | "airship"
                | "zeppelin"
                | "blimp"
                | "glider"
                | "balloon"
                | "mech"
                | "mecha"
                | "speeder"
                | "hoverbike"
                | "contraption"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_target_defaults_when_unconfigured() {
        let ids = FallbackIds::from_config(&ModConfig::default());
        if TARGET.is_horizon_779() {
            assert_eq!(ids.block_state_id, 17_842);
            assert_eq!(ids.non_solid_block_state_id, 17_661);
            assert_eq!(ids.item_id, 713);
            assert_eq!(DEFAULT_HELMET_PLACEHOLDER_ITEM_ID, 1_091);
            assert_eq!(DEFAULT_SWORD_PLACEHOLDER_ITEM_ID, 1_068);
            assert_eq!(DEFAULT_INGOT_PLACEHOLDER_ITEM_ID, 1_041);
            assert_eq!(DEFAULT_DUST_PLACEHOLDER_ITEM_ID, 1_213);
        } else {
            assert_eq!(ids.block_state_id, 17_013);
            assert_eq!(ids.non_solid_block_state_id, 16_832);
            assert_eq!(ids.item_id, 691);
            assert_eq!(DEFAULT_HELMET_PLACEHOLDER_ITEM_ID, 1_068);
            assert_eq!(DEFAULT_SWORD_PLACEHOLDER_ITEM_ID, 1_045);
            assert_eq!(DEFAULT_INGOT_PLACEHOLDER_ITEM_ID, 1_018);
            assert_eq!(DEFAULT_DUST_PLACEHOLDER_ITEM_ID, 1_189);
        }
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
        // Rideable seat maps to MINECART by default, so ArmorStand flags do not apply.
        assert_eq!(auto_policy.map_entity("create:seat"), DEFAULT_RIDEABLE_ENTITY_TYPE_ID);
        assert_eq!(auto_policy.armor_stand_client_flags("create:seat"), None);
        let no_rideable = FallbackPolicy::from_config(&ModConfig {
            rideable_entity_placeholders: Some(false),
            ..ModConfig::default()
        });
        assert_eq!(
            no_rideable.armor_stand_client_flags("create:seat"),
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

    #[test]
    fn classifies_generic_item_categories_and_exclusions() {
        let policy = FallbackPolicy::from_config(&ModConfig::default());

        for (id, expected) in [
            ("mod_a:mythril_helmet", DEFAULT_HELMET_PLACEHOLDER_ITEM_ID),
            ("mod_a:scout_headgear", DEFAULT_HELMET_PLACEHOLDER_ITEM_ID),
            ("mod_a:mythril_chestplate", DEFAULT_CHESTPLATE_PLACEHOLDER_ITEM_ID),
            ("mod_a:steel_cuirass", DEFAULT_CHESTPLATE_PLACEHOLDER_ITEM_ID),
            ("mod_a:mythril_leggings", DEFAULT_LEGGINGS_PLACEHOLDER_ITEM_ID),
            ("mod_a:iron_greaves", DEFAULT_LEGGINGS_PLACEHOLDER_ITEM_ID),
            ("mod_a:mythril_boots", DEFAULT_BOOTS_PLACEHOLDER_ITEM_ID),
            ("mod_a:leather_shoes", DEFAULT_BOOTS_PLACEHOLDER_ITEM_ID),
            ("mod_a:ruby_sword", DEFAULT_SWORD_PLACEHOLDER_ITEM_ID),
            ("mod_a:shadow_katana", DEFAULT_SWORD_PLACEHOLDER_ITEM_ID),
            ("mod_a:cobalt_pickaxe", DEFAULT_PICKAXE_PLACEHOLDER_ITEM_ID),
            ("mod_a:bronze_axe", DEFAULT_AXE_PLACEHOLDER_ITEM_ID),
            ("mod_a:bronze_shovel", DEFAULT_SHOVEL_PLACEHOLDER_ITEM_ID),
            ("mod_a:bronze_hoe", DEFAULT_HOE_PLACEHOLDER_ITEM_ID),
            ("mod_a:elven_longbow", DEFAULT_BOW_PLACEHOLDER_ITEM_ID),
            ("mod_a:oak_buckler", DEFAULT_SHIELD_PLACEHOLDER_ITEM_ID),
            ("mod_a:berry_pie", DEFAULT_FOOD_PLACEHOLDER_ITEM_ID),
            ("mod_a:cooked_venison", DEFAULT_FOOD_PLACEHOLDER_ITEM_ID),
            ("mod_a:healing_elixir", DEFAULT_POTION_PLACEHOLDER_ITEM_ID),
            ("mod_a:field_guidebook", DEFAULT_BOOK_PLACEHOLDER_ITEM_ID),
            ("mod_a:music_disc_sunset", DEFAULT_MUSIC_DISC_PLACEHOLDER_ITEM_ID),
            ("mod_a:forest_spirit_spawn_egg", DEFAULT_SPAWN_EGG_PLACEHOLDER_ITEM_ID),
            ("mekanism:ingot_osmium", DEFAULT_INGOT_PLACEHOLDER_ITEM_ID),
            ("mod_a:osmium_ingot", DEFAULT_INGOT_PLACEHOLDER_ITEM_ID),
            ("mod_a:nugget_tin", DEFAULT_NUGGET_PLACEHOLDER_ITEM_ID),
            ("mod_a:tin_nugget", DEFAULT_NUGGET_PLACEHOLDER_ITEM_ID),
            ("mod_a:gem_sapphire", DEFAULT_GEM_PLACEHOLDER_ITEM_ID),
            ("mod_a:ruby_crystal", DEFAULT_GEM_PLACEHOLDER_ITEM_ID),
            ("mod_a:dust_sulfur", DEFAULT_DUST_PLACEHOLDER_ITEM_ID),
            ("mod_a:wheat_flour", DEFAULT_DUST_PLACEHOLDER_ITEM_ID),
            ("mod_a:armor/mythril_helmet", DEFAULT_HELMET_PLACEHOLDER_ITEM_ID),
        ] {
            assert_eq!(policy.map_item(id), expected, "unexpected mapping for {id}");
        }

        for excluded in [
            "mod:apple_crate",
            "mod:apple_sapling",
            "mod:iron_sword_blade",
            "mod:ruby_helmet_trim",
            "mod:osmium_ore",
            "mod:osmium_block",
            "mod:ingot_cast",
            "mod:cooked_beef_crate",
            "mod:potted_berry_bush",
            "unknown:item_2005",
            "mod:mystery_cube",
        ] {
            assert_eq!(
                policy.map_item(excluded),
                DEFAULT_PLACEHOLDER_ITEM_ID,
                "expected generic placeholder for {excluded}"
            );
        }
    }

    #[test]
    fn item_override_and_category_precedence() {
        let mut cfg = ModConfig {
            placeholder_item_id: Some(777),
            item_placeholder_overrides: vec![
                ("mymod:iron_*_wand".to_owned(), 1_450),
                ("mymod:*_helmet".to_owned(), 1_092),
                ("mymod:*".to_owned(), 1_060),
            ],
            ..ModConfig::default()
        };
        cfg.item_category_placeholders
            .insert("helmet".to_owned(), 1_080);
        cfg.item_category_placeholders
            .insert("sword".to_owned(), 1_050);

        let policy = FallbackPolicy::from_config(&cfg);
        assert_eq!(policy.map_item("mymod:iron_fire_wand"), 1_450);
        assert_eq!(policy.map_item("mymod:mythril_helmet"), 1_092);
        assert_eq!(policy.map_item("mymod:other_item"), 1_060);
        assert_eq!(policy.map_item("other:mythril_helmet"), 1_080);
        assert_eq!(policy.map_item("other:ruby_sword"), 1_050);
        assert_eq!(policy.map_item("other:copper_boots"), DEFAULT_BOOTS_PLACEHOLDER_ITEM_ID);
        assert_eq!(policy.map_item("other:mystery_cube"), 777);

        let disabled_cfg = ModConfig {
            placeholder_item_id: Some(777),
            category_item_placeholders: Some(false),
            item_placeholder_overrides: vec![("mymod:*_helmet".to_owned(), 1_092)],
            ..ModConfig::default()
        };
        let disabled = FallbackPolicy::from_config(&disabled_cfg);
        assert_eq!(disabled.map_item("mymod:mythril_helmet"), 1_092);
        assert_eq!(disabled.map_item("other:mythril_helmet"), 777);
        assert_eq!(disabled.map_item("other:ruby_sword"), 777);

        // Mid-string wildcard matching with namespace + path isolation.
        assert!(matches_resource_pattern("mymod:iron_fire_wand", "mymod:iron_*_wand"));
        assert!(!matches_resource_pattern("othermod:iron_fire_wand", "mymod:iron_*_wand"));
        assert!(matches_resource_pattern("mymod:alpha_beta_gamma", "*_beta_*"));
        assert!(!matches_resource_pattern("mymod:alpha_delta_gamma", "*_beta_*"));
        assert!(!matches_resource_pattern("bare_name", "mymod:*"));
    }

    #[test]
    fn extended_item_mapper_preserves_identity_and_armor_equippable_slots() {
        let policy = FallbackPolicy::from_config(&ModConfig::default());

        let helmet = policy.map_item_extended("mod_a:armor/mythril_helmet");
        assert_eq!(helmet.item_id, DEFAULT_HELMET_PLACEHOLDER_ITEM_ID);
        assert_eq!(helmet.item_name.as_deref(), Some("Mythril Helmet"));
        assert_eq!(helmet.lore, vec!["mod_a:armor/mythril_helmet".to_owned()]);
        assert_eq!(helmet.equippable_slot, Some(EquippableSlot::Head));

        let chest = policy.map_item_extended("mod_a:steel_cuirass");
        assert_eq!(chest.equippable_slot, Some(EquippableSlot::Chest));
        let legs = policy.map_item_extended("mod_a:iron_greaves");
        assert_eq!(legs.equippable_slot, Some(EquippableSlot::Legs));
        let boots = policy.map_item_extended("mod_a:leather_shoes");
        assert_eq!(boots.equippable_slot, Some(EquippableSlot::Feet));

        let sword = policy.map_item_extended("mod_a:ruby_sword");
        assert_eq!(sword.item_id, DEFAULT_SWORD_PLACEHOLDER_ITEM_ID);
        assert_eq!(sword.item_name.as_deref(), Some("Ruby Sword"));
        assert_eq!(sword.lore, vec!["mod_a:ruby_sword".to_owned()]);
        assert_eq!(sword.equippable_slot, None);

        let custom_fmt = FallbackPolicy::from_config(&ModConfig {
            item_name_format: Some("[{namespace}] {name}".to_owned()),
            item_lore_format: Some("Modded: {id}".to_owned()),
            ..ModConfig::default()
        });
        let formatted = custom_fmt.map_item_extended("mekanism:ingot_osmium");
        assert_eq!(formatted.item_name.as_deref(), Some("[mekanism] Ingot Osmium"));
        assert_eq!(formatted.lore, vec!["Modded: mekanism:ingot_osmium".to_owned()]);

        let no_identity = FallbackPolicy::from_config(&ModConfig {
            preserve_item_identity: Some(false),
            ..ModConfig::default()
        });
        let bare = no_identity.map_item_extended("mod_a:ruby_sword");
        assert_eq!(bare.item_name.as_deref(), Some(""));
        assert!(bare.lore.is_empty());
    }

    #[test]
    fn maps_rideable_seats_vehicles_and_watercraft_with_overrides() {
        let policy = FallbackPolicy::from_config(&ModConfig::default());

        for seat_or_vehicle in [
            "furniture:oak_chair",
            "mod:bar_stool",
            "mod:sittable_bench",
            "vehicles:rally_car",
            "railmod:steam_locomotive",
            "airmod:biplane",
            "mod:horse_carriage",
            "mod:minecart_hopper",
        ] {
            assert_eq!(
                policy.map_entity(seat_or_vehicle),
                DEFAULT_RIDEABLE_ENTITY_TYPE_ID,
                "expected MINECART for {seat_or_vehicle}"
            );
            assert_eq!(policy.armor_stand_client_flags(seat_or_vehicle), None);
        }

        for watercraft in [
            "ships:oak_sailboat",
            "mod:bamboo_raft",
            "mod:river_canoe",
            "mod:deep_submarine",
            "mod:fishing_boat",
        ] {
            assert_eq!(
                policy.map_entity(watercraft),
                DEFAULT_WATERCRAFT_ENTITY_TYPE_ID,
                "expected OAK_BOAT for {watercraft}"
            );
            assert_eq!(policy.armor_stand_client_flags(watercraft), None);
        }

        for non_rideable in [
            "alexsmobs:grizzly_bear",
            "mod_x:magic_projectile",
            "mod:boat_anchor",
            "mod:car_wheel",
            "mod:chair_hitbox",
            "mod:mountain_goat",
            "unknown:entity_201",
        ] {
            assert_eq!(
                policy.map_entity(non_rideable),
                DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
                "expected ArmorStand for {non_rideable}"
            );
        }

        let custom = FallbackPolicy::from_config(&ModConfig {
            placeholder_rideable_entity_type_id: Some(77),
            placeholder_watercraft_entity_type_id: Some(88),
            rideable_entity_patterns: vec!["mymod:broom".to_owned()],
            watercraft_entity_patterns: vec!["mymod:surfboard".to_owned()],
            non_rideable_entity_patterns: vec!["furniture:oak_chair".to_owned()],
            ..ModConfig::default()
        });
        assert_eq!(custom.map_entity("mymod:broom"), 77);
        assert_eq!(custom.map_entity("mymod:surfboard"), 88);
        assert_eq!(custom.map_entity("furniture:oak_chair"), DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID);
        assert_eq!(custom.map_entity("vehicles:rally_car"), 77);
        assert_eq!(custom.map_entity("ships:oak_sailboat"), 88);
    }
}
