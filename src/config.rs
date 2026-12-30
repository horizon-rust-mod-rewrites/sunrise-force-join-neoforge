//! Optional user configuration loaded from `sunrise-force-join-neoforge.toml`.
//!
//! Allows players to auto-proxy specific NeoForge servers without typing the `nf://`
//! prefix, and to customize the fallback placeholder block, item, and entity IDs.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

/// Default Minecraft server port when omitted.
pub const DEFAULT_MC_PORT: u16 = 25565;

/// Optional user configuration loaded from `sunrise-force-join-neoforge.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModConfig {
    /// Additional server addresses (e.g. `"play.example.org:25565"`) that should
    /// automatically route through `sunrise_neoforge_bridge` even without `nf://`.
    pub servers: Vec<String>,
    /// Optional override for the Sunrise 26.3 block state ID used to render unknown
    /// modded blocks (defaults to the fallback placeholder block state).
    pub placeholder_block_state_id: Option<u32>,
    /// Optional override for the Sunrise 26.3 block state ID used to render unknown
    /// non-solid modded blocks (defaults to `minecraft:structure_void`, state `16_832`).
    pub placeholder_non_solid_block_state_id: Option<u32>,
    /// Extra resource ID patterns (`"ns:path"`, `"ns:*"`, `"ns:prefix*"`, or path substring)
    /// forced to the non-solid placeholder block state.
    pub non_solid_block_patterns: Vec<String>,
    /// Resource ID patterns forced to stay solid even if matched by the built-in heuristic.
    pub solid_block_patterns: Vec<String>,
    /// Optional override for the Sunrise 26.3 item ID used to render unknown modded items.
    pub placeholder_item_id: Option<i32>,
    /// Enable or disable built-in generic item category placeholders (defaults to `true`).
    pub category_item_placeholders: Option<bool>,
    /// Per-category Sunrise 26.3 item ID overrides parsed from `[item_category_placeholders]`.
    pub item_category_placeholders: BTreeMap<String, i32>,
    /// Ordered `(pattern, item_id)` overrides parsed from `[item_placeholder_overrides]`.
    pub item_placeholder_overrides: Vec<(String, i32)>,
    /// Optional override for the Sunrise 26.3 entity type ID used for unknown modded entities.
    pub placeholder_entity_type_id: Option<i32>,
    /// Override for setting `ArmorStand` `Marker` (`0x10`) on fallback armor-stand entities.
    /// `None` auto-detects small/invisible/non-clickable modded entities.
    pub placeholder_entity_marker: Option<bool>,
    /// Override for setting `ArmorStand` `Small` (`0x01`) on fallback armor-stand entities.
    /// `None` mirrors `Marker` for each entity.
    pub placeholder_entity_small: Option<bool>,
    /// Extra entity resource ID patterns treated as non-clickable `Marker` entities when
    /// `placeholder_entity_marker` is `None`.
    pub non_clickable_entity_patterns: Vec<String>,
    /// Preserve original modded item identity (humanized `ITEM_NAME` + `"namespace:path"` lore)
    /// via `sunrise_neoforge_bridge`'s extended item mapper (defaults to `true`).
    pub preserve_item_identity: Option<bool>,
    /// Optional format template for synthesized fallback `ITEM_NAME` (`{name}`, `{id}`,
    /// `{namespace}`, `{path}`; defaults to `"{name}"`).
    pub item_name_format: Option<String>,
    /// Optional format template for synthesized fallback item lore (`{id}`, `{name}`,
    /// `{namespace}`, `{path}`; defaults to `"{id}"`).
    pub item_lore_format: Option<String>,
    /// Enable or disable generic rideable/seat/vehicle entity placeholders (`MINECART` /
    /// `OAK_BOAT`, defaults to `true`).
    pub rideable_entity_placeholders: Option<bool>,
    /// Optional override for the placeholder entity type ID used for rideable seats/vehicles
    /// (defaults to `minecraft:minecart`: `86` on `777`, `88` on `779`).
    pub placeholder_rideable_entity_type_id: Option<i32>,
    /// Optional override for the placeholder entity type ID used for rideable watercraft
    /// (defaults to `minecraft:oak_boat`: `90` on `777`, `92` on `779`).
    pub placeholder_watercraft_entity_type_id: Option<i32>,
    /// Extra entity resource ID patterns forced to the rideable vehicle/seat placeholder.
    pub rideable_entity_patterns: Vec<String>,
    /// Extra entity resource ID patterns forced to the watercraft placeholder.
    pub watercraft_entity_patterns: Vec<String>,
    /// Entity resource ID patterns excluded from rideable/watercraft heuristics so they keep
    /// the generic placeholder entity (`placeholder_entity_type_id`).
    pub non_rideable_entity_patterns: Vec<String>,
    /// Enable or disable the built-in AutoModpack (v4 & v5) Login/Configuration bypass
    /// (defaults to `true`).
    pub bypass_automodpack: Option<bool>,
    /// Optional explicit paths (relative to the config file directory or absolute) to external
    /// TOML/JSON mod compatibility manifests loaded in addition to auto-discovered manifests.
    pub compat_manifests: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveArray {
    Servers,
    NonSolidBlockPatterns,
    SolidBlockPatterns,
    NonClickableEntityPatterns,
    RideableEntityPatterns,
    WatercraftEntityPatterns,
    NonRideableEntityPatterns,
    CompatManifests,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Root,
    ItemCategoryPlaceholders,
    ItemPlaceholderOverrides,
    Unknown,
}

impl ModConfig {
    /// Load configuration from the first existing config file path, or return defaults.
    pub fn load() -> Self {
        Self::load_with_path().0
    }

    /// Load configuration together with the resolved file path that was loaded, if any.
    pub fn load_with_path() -> (Self, Option<PathBuf>) {
        for path in candidate_config_paths() {
            if let Ok(text) = fs::read_to_string(&path) {
                return (Self::parse_toml(&text), Some(path));
            }
        }
        (Self::default(), None)
    }

    /// Minimal zero-dependency parser for `sunrise-force-join-neoforge.toml`.
    pub fn parse_toml(input: &str) -> Self {
        let mut cfg = Self::default();
        let mut active_array: Option<ActiveArray> = None;
        let mut section = Section::Root;
        for raw_line in input.lines() {
            let line = strip_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(array_kind) = active_array {
                let target = match array_kind {
                    ActiveArray::Servers => &mut cfg.servers,
                    ActiveArray::NonSolidBlockPatterns => &mut cfg.non_solid_block_patterns,
                    ActiveArray::SolidBlockPatterns => &mut cfg.solid_block_patterns,
                    ActiveArray::NonClickableEntityPatterns => {
                        &mut cfg.non_clickable_entity_patterns
                    }
                    ActiveArray::RideableEntityPatterns => &mut cfg.rideable_entity_patterns,
                    ActiveArray::WatercraftEntityPatterns => &mut cfg.watercraft_entity_patterns,
                    ActiveArray::NonRideableEntityPatterns => {
                        &mut cfg.non_rideable_entity_patterns
                    }
                    ActiveArray::CompatManifests => &mut cfg.compat_manifests,
                };
                extract_quoted_strings(line, target);
                if contains_unquoted_char(line, ']') {
                    active_array = None;
                }
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') && !line.starts_with("[[") {
                let name = line[1..line.len() - 1].trim();
                section = match name {
                    "item_category_placeholders" => Section::ItemCategoryPlaceholders,
                    "item_placeholder_overrides" => Section::ItemPlaceholderOverrides,
                    _ => Section::Unknown,
                };
                continue;
            }
            if let Some((key, value)) = split_key_value(line) {
                let value = value.trim();
                match section {
                    Section::Root => match key.as_str() {
                        "servers" => {
                            extract_quoted_strings(value, &mut cfg.servers);
                            if value.contains('[') && !value.contains(']') {
                                active_array = Some(ActiveArray::Servers);
                            }
                        }
                        "non_solid_block_patterns" => {
                            extract_quoted_strings(value, &mut cfg.non_solid_block_patterns);
                            if value.contains('[') && !value.contains(']') {
                                active_array = Some(ActiveArray::NonSolidBlockPatterns);
                            }
                        }
                        "solid_block_patterns" => {
                            extract_quoted_strings(value, &mut cfg.solid_block_patterns);
                            if value.contains('[') && !value.contains(']') {
                                active_array = Some(ActiveArray::SolidBlockPatterns);
                            }
                        }
                        "non_clickable_entity_patterns" => {
                            extract_quoted_strings(value, &mut cfg.non_clickable_entity_patterns);
                            if value.contains('[') && !value.contains(']') {
                                active_array = Some(ActiveArray::NonClickableEntityPatterns);
                            }
                        }
                        "placeholder_block_state_id" => {
                            if let Some(v) = parse_u32(value) {
                                cfg.placeholder_block_state_id = Some(v);
                            }
                        }
                        "placeholder_non_solid_block_state_id" => {
                            if let Some(v) = parse_u32(value) {
                                cfg.placeholder_non_solid_block_state_id = Some(v);
                            }
                        }
                        "placeholder_item_id" => {
                            if let Some(v) = parse_i32(value) {
                                cfg.placeholder_item_id = Some(v);
                            }
                        }
                        "category_item_placeholders" => {
                            if let Some(v) = parse_bool(value) {
                                cfg.category_item_placeholders = Some(v);
                            }
                        }
                        "placeholder_entity_type_id" => {
                            if let Some(v) = parse_i32(value) {
                                cfg.placeholder_entity_type_id = Some(v);
                            }
                        }
                        "placeholder_entity_marker" => {
                            if let Some(v) = parse_bool(value) {
                                cfg.placeholder_entity_marker = Some(v);
                            }
                        }
                        "placeholder_entity_small" => {
                            if let Some(v) = parse_bool(value) {
                                cfg.placeholder_entity_small = Some(v);
                            }
                        }
                        "preserve_item_identity" => {
                            if let Some(v) = parse_bool(value) {
                                cfg.preserve_item_identity = Some(v);
                            }
                        }
                        "item_name_format" => {
                            if let Some(v) = parse_quoted_string(value) {
                                cfg.item_name_format = Some(v);
                            }
                        }
                        "item_lore_format" => {
                            if let Some(v) = parse_quoted_string(value) {
                                cfg.item_lore_format = Some(v);
                            }
                        }
                        "rideable_entity_placeholders" => {
                            if let Some(v) = parse_bool(value) {
                                cfg.rideable_entity_placeholders = Some(v);
                            }
                        }
                        "placeholder_rideable_entity_type_id" => {
                            if let Some(v) = parse_non_negative_i32(value) {
                                cfg.placeholder_rideable_entity_type_id = Some(v);
                            }
                        }
                        "placeholder_watercraft_entity_type_id" => {
                            if let Some(v) = parse_non_negative_i32(value) {
                                cfg.placeholder_watercraft_entity_type_id = Some(v);
                            }
                        }
                        "rideable_entity_patterns" => {
                            extract_quoted_strings(value, &mut cfg.rideable_entity_patterns);
                            if value.contains('[') && !value.contains(']') {
                                active_array = Some(ActiveArray::RideableEntityPatterns);
                            }
                        }
                        "watercraft_entity_patterns" => {
                            extract_quoted_strings(value, &mut cfg.watercraft_entity_patterns);
                            if value.contains('[') && !value.contains(']') {
                                active_array = Some(ActiveArray::WatercraftEntityPatterns);
                            }
                        }
                        "non_rideable_entity_patterns" => {
                            extract_quoted_strings(value, &mut cfg.non_rideable_entity_patterns);
                            if value.contains('[') && !value.contains(']') {
                                active_array = Some(ActiveArray::NonRideableEntityPatterns);
                            }
                        }
                        "bypass_automodpack" => {
                            if let Some(v) = parse_bool(value) {
                                cfg.bypass_automodpack = Some(v);
                            }
                        }
                        "compat_manifests" => {
                            extract_quoted_strings(value, &mut cfg.compat_manifests);
                            if contains_unquoted_char(value, '[')
                                && !contains_unquoted_char(value, ']')
                            {
                                active_array = Some(ActiveArray::CompatManifests);
                            }
                        }
                        _ => {}
                    },
                    Section::ItemCategoryPlaceholders => {
                        let normalized = key.trim().to_ascii_lowercase();
                        if !normalized.is_empty()
                            && let Some(v) = parse_non_negative_i32(value)
                        {
                            cfg.item_category_placeholders.insert(normalized, v);
                        }
                    }
                    Section::ItemPlaceholderOverrides => {
                        let pattern = key.trim();
                        if !pattern.is_empty()
                            && let Some(v) = parse_non_negative_i32(value)
                        {
                            if let Some((_, existing)) = cfg
                                .item_placeholder_overrides
                                .iter_mut()
                                .find(|(p, _)| p.eq_ignore_ascii_case(pattern))
                            {
                                *existing = v;
                            } else {
                                cfg.item_placeholder_overrides.push((pattern.to_owned(), v));
                            }
                        }
                    }
                    Section::Unknown => {}
                }
            }
        }
        cfg
    }

    /// Whether the AutoModpack Login/Configuration bypass is enabled (defaults to `true`).
    pub fn bypass_automodpack(&self) -> bool {
        self.bypass_automodpack.unwrap_or(true)
    }

    /// Match a raw server address against `self.servers` and return `"host:port"` if matched.
    ///
    /// Note: `nf://` addresses are already handled directly by `sunrise_neoforge_bridge`.
    pub fn match_configured_server(&self, address: &str) -> Option<String> {
        let trimmed = address.trim();
        if trimmed.is_empty() || strip_nf_prefix(trimmed).is_some() {
            return None;
        }
        let target = normalize_host_port(trimmed)?;
        for entry in &self.servers {
            let candidate = strip_nf_prefix(entry.trim()).unwrap_or(entry.trim());
            if let Some(configured) = normalize_host_port(candidate)
                && configured.eq_ignore_ascii_case(&target)
            {
                return Some(target);
            }
        }
        None
    }
}

fn candidate_config_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if crate::target::TARGET.is_horizon_779() {
        let horizon_file = "horizon-force-join-neoforge.toml";
        let sunrise_file = "sunrise-force-join-neoforge.toml";
        paths.push(PathBuf::from(horizon_file));
        paths.push(PathBuf::from("config").join(horizon_file));
        if let Ok(home) = std::env::var("HORIZON_HOME") {
            let base = PathBuf::from(home);
            paths.push(base.join(horizon_file));
            paths.push(base.join("config").join(horizon_file));
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            let base = PathBuf::from(appdata).join("horizon");
            paths.push(base.join(horizon_file));
            paths.push(base.join("config").join(horizon_file));
        }
        paths.push(PathBuf::from(sunrise_file));
        paths.push(PathBuf::from("config").join(sunrise_file));
        if let Ok(home) = std::env::var("HORIZON_HOME") {
            let base = PathBuf::from(home);
            paths.push(base.join(sunrise_file));
            paths.push(base.join("config").join(sunrise_file));
        }
        if let Ok(home) = std::env::var("SUNRISE_HOME") {
            let base = PathBuf::from(home);
            paths.push(base.join(sunrise_file));
            paths.push(base.join("config").join(sunrise_file));
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            let horizon_base = PathBuf::from(&appdata).join("horizon");
            paths.push(horizon_base.join(sunrise_file));
            paths.push(horizon_base.join("config").join(sunrise_file));
            let sunrise_base = PathBuf::from(appdata).join("sunrise");
            paths.push(sunrise_base.join(sunrise_file));
            paths.push(sunrise_base.join("config").join(sunrise_file));
        }
    } else {
        paths.push(PathBuf::from("sunrise-force-join-neoforge.toml"));
        paths.push(PathBuf::from("config").join("sunrise-force-join-neoforge.toml"));
        if let Ok(home) = std::env::var("SUNRISE_HOME") {
            let base = PathBuf::from(home);
            paths.push(base.join("sunrise-force-join-neoforge.toml"));
            paths.push(base.join("config").join("sunrise-force-join-neoforge.toml"));
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            let base = PathBuf::from(appdata).join("sunrise");
            paths.push(base.join("sunrise-force-join-neoforge.toml"));
            paths.push(base.join("config").join("sunrise-force-join-neoforge.toml"));
        }
    }
    paths
}

/// Unique candidate directories searched for config and compat manifest files.
pub(crate) fn candidate_config_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for path in candidate_config_paths() {
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

fn strip_nf_prefix(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    if bytes.len() >= 5 && bytes[..5].eq_ignore_ascii_case(b"nf://") {
        Some(&s[5..])
    } else {
        None
    }
}

/// Normalize `host`, `host:port`, `[ipv6]`, or `[ipv6]:port` into `"host:port"`.
pub fn normalize_host_port(raw: &str) -> Option<String> {
    let cleaned = raw.trim().trim_end_matches('/');
    if cleaned.is_empty() {
        return None;
    }
    if let Some(after_open) = cleaned.strip_prefix('[') {
        let (host, rest) = after_open.split_once(']')?;
        if host.is_empty() {
            return None;
        }
        let port = if let Some(port_str) = rest.strip_prefix(':') {
            port_str.parse::<u16>().ok()?
        } else if rest.is_empty() {
            DEFAULT_MC_PORT
        } else {
            return None;
        };
        return Some(format!("[{host}]:{port}"));
    }

    if let Some((host, port_str)) = cleaned.rsplit_once(':')
        && !host.is_empty()
        && !host.contains(':')
        && let Ok(port) = port_str.parse::<u16>()
    {
        return Some(format!("{host}:{port}"));
    }

    Some(format!("{cleaned}:{DEFAULT_MC_PORT}"))
}

fn strip_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match quote {
            Some('"') if ch == '\\' => escaped = true,
            Some(q) if ch == q => quote = None,
            Some(_) => {}
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch == '#' => return &line[..idx],
            None => {}
        }
    }
    line
}

fn contains_unquoted_char(s: &str, target: char) -> bool {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in s.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match quote {
            Some('"') if ch == '\\' => escaped = true,
            Some(q) if ch == q => quote = None,
            Some(_) => {}
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch == target => return true,
            None => {}
        }
    }
    false
}

fn split_key_value(line: &str) -> Option<(String, &str)> {
    let trimmed = line.trim_start();
    if let Some(first) = trimmed.chars().next()
        && (first == '"' || first == '\'')
    {
        let rest = &trimmed[first.len_utf8()..];
        let end = rest.find(first)?;
        let key = rest[..end].to_owned();
        let after_quote = rest[end + first.len_utf8()..].trim_start();
        let value = after_quote.strip_prefix('=')?;
        return Some((key, value));
    }
    let (key, value) = trimmed.split_once('=')?;
    Some((key.trim().to_owned(), value))
}

fn extract_quoted_strings(segment: &str, out: &mut Vec<String>) {
    let mut chars = segment.chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            let mut buf = String::new();
            while let Some(ch) = chars.next() {
                if ch == '\\' {
                    match chars.next() {
                        Some('"') => buf.push('"'),
                        Some('\\') => buf.push('\\'),
                        Some('n') => buf.push('\n'),
                        Some('t') => buf.push('\t'),
                        Some(other) => {
                            buf.push('\\');
                            buf.push(other);
                        }
                        None => break,
                    }
                    continue;
                }
                if ch == '"' {
                    break;
                }
                buf.push(ch);
            }
            if !buf.is_empty() {
                out.push(buf);
            }
        } else if c == '\'' {
            let mut buf = String::new();
            for ch in chars.by_ref() {
                if ch == '\'' {
                    break;
                }
                buf.push(ch);
            }
            if !buf.is_empty() {
                out.push(buf);
            }
        }
    }
}

fn parse_u32(value: &str) -> Option<u32> {
    let cleaned: String = value.chars().filter(|&c| c != '_').collect();
    cleaned.parse::<u32>().ok()
}

fn parse_i32(value: &str) -> Option<i32> {
    let cleaned: String = value.chars().filter(|&c| c != '_').collect();
    cleaned.parse::<i32>().ok()
}

fn parse_non_negative_i32(value: &str) -> Option<i32> {
    parse_i32(value).filter(|&v| v >= 0)
}

fn parse_bool(value: &str) -> Option<bool> {
    if value.eq_ignore_ascii_case("true") {
        Some(true)
    } else if value.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

fn parse_quoted_string(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(ch);
            }
        }
        return Some(out);
    }
    if let Some(inner) = trimmed.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        return Some(inner.to_owned());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_configured_servers_and_overrides() {
        let cfg = ModConfig::parse_toml(
            r#"
            # Auto-proxy servers without nf:// prefix
            servers = [
                "modded.example.org:25570",
                "local.example.net"
            ]
            placeholder_block_state_id = 12345
            placeholder_item_id = 777
            placeholder_entity_type_id = 42
            "#,
        );
        assert_eq!(cfg.placeholder_block_state_id, Some(12345));
        assert_eq!(cfg.placeholder_item_id, Some(777));
        assert_eq!(cfg.placeholder_entity_type_id, Some(42));
        assert_eq!(
            cfg.match_configured_server("MODDED.EXAMPLE.ORG:25570").as_deref(),
            Some("MODDED.EXAMPLE.ORG:25570")
        );
        assert_eq!(
            cfg.match_configured_server("local.example.net").as_deref(),
            Some("local.example.net:25565")
        );
        assert_eq!(cfg.match_configured_server("other.example.com"), None);
    }

    #[test]
    fn defers_nf_prefix_to_bridge() {
        let cfg = ModConfig::parse_toml(r#"servers = ["nf://play.example.org:25565"]"#);
        assert_eq!(cfg.match_configured_server("nf://play.example.org:25565"), None);
        assert_eq!(
            cfg.match_configured_server("play.example.org").as_deref(),
            Some("play.example.org:25565")
        );
    }

    #[test]
    fn parses_non_solid_and_entity_metadata_options() {
        let cfg = ModConfig::parse_toml(
            r#"
            placeholder_block_state_id = 17_013
            placeholder_non_solid_block_state_id = 16_832
            placeholder_item_id = 6_91
            placeholder_entity_type_id = 5
            placeholder_entity_marker = true
            placeholder_entity_small = FALSE
            non_solid_block_patterns = [
                "mymod:thin_*",
                "pipe" # inline comment
            ]
            solid_block_patterns = ["mymod:torch_block", "create:encased_fluid_pipe"]
            non_clickable_entity_patterns = [
                "custommod:ghost_*",
                "hologram"
            ]
            "#,
        );
        assert_eq!(cfg.placeholder_block_state_id, Some(17_013));
        assert_eq!(cfg.placeholder_non_solid_block_state_id, Some(16_832));
        assert_eq!(cfg.placeholder_item_id, Some(691));
        assert_eq!(cfg.placeholder_entity_type_id, Some(5));
        assert_eq!(cfg.placeholder_entity_marker, Some(true));
        assert_eq!(cfg.placeholder_entity_small, Some(false));
        assert_eq!(
            cfg.non_solid_block_patterns,
            vec!["mymod:thin_*".to_owned(), "pipe".to_owned()]
        );
        assert_eq!(
            cfg.solid_block_patterns,
            vec![
                "mymod:torch_block".to_owned(),
                "create:encased_fluid_pipe".to_owned()
            ]
        );
        assert_eq!(
            cfg.non_clickable_entity_patterns,
            vec!["custommod:ghost_*".to_owned(), "hologram".to_owned()]
        );
    }

    #[test]
    fn ignores_invalid_scalar_and_bool_values() {
        let cfg = ModConfig::parse_toml(
            r#"
            placeholder_non_solid_block_state_id = not_a_number
            placeholder_entity_marker = maybe
            placeholder_entity_small = 1
            "#,
        );
        assert_eq!(cfg.placeholder_non_solid_block_state_id, None);
        assert_eq!(cfg.placeholder_entity_marker, None);
        assert_eq!(cfg.placeholder_entity_small, None);
    }

    #[test]
    fn parses_item_category_and_override_sections() {
        let cfg = ModConfig::parse_toml(
            r#"
            category_item_placeholders = false

            [item_category_placeholders]
            helmet = 1_080 # minecraft:iron_helmet
            SWORD = 1050
            invalid = -5
            bad = nope

            [item_placeholder_overrides]
            "mymod:*_wand" = 1_060
            'mymod:special_item' = 1012 # inline comment
            bare_pattern = 1007
            "MYMOD:*_wand" = 1061
            "negative:item" = -1
            "hash#key" = 1018 # trailing comment

            [unknown_future_section]
            category_item_placeholders = true
            helmet = 999
            "#,
        );
        assert_eq!(cfg.category_item_placeholders, Some(false));
        assert_eq!(cfg.item_category_placeholders.len(), 2);
        assert_eq!(cfg.item_category_placeholders.get("helmet"), Some(&1_080));
        assert_eq!(cfg.item_category_placeholders.get("sword"), Some(&1_050));
        assert_eq!(
            cfg.item_placeholder_overrides,
            vec![
                ("mymod:*_wand".to_owned(), 1_061),
                ("mymod:special_item".to_owned(), 1_012),
                ("bare_pattern".to_owned(), 1_007),
                ("hash#key".to_owned(), 1_018),
            ]
        );
    }

    #[test]
    fn parses_category_item_placeholders_true() {
        let cfg = ModConfig::parse_toml("category_item_placeholders = TRUE\n");
        assert_eq!(cfg.category_item_placeholders, Some(true));
    }

    #[test]
    fn parses_full_readme_layout_with_tables_at_bottom() {
        let cfg = ModConfig::parse_toml(
            r#"
            servers = ["play.example.org:25565"]
            placeholder_block_state_id = 17013
            placeholder_non_solid_block_state_id = 16832
            placeholder_item_id = 691
            placeholder_entity_type_id = 5
            category_item_placeholders = true
            non_solid_block_patterns = ["mymod:thin_*"]
            solid_block_patterns = ["mymod:torch_block"]
            placeholder_entity_marker = true
            placeholder_entity_small = false
            non_clickable_entity_patterns = ["mymod:ghost_*"]
            bypass_automodpack = false

            [item_category_placeholders]
            helmet = 1068
            sword = 1045

            [item_placeholder_overrides]
            "mymod:*_wand" = 1060
            "#,
        );
        assert_eq!(cfg.servers, vec!["play.example.org:25565".to_owned()]);
        assert_eq!(cfg.placeholder_block_state_id, Some(17013));
        assert_eq!(cfg.placeholder_non_solid_block_state_id, Some(16832));
        assert_eq!(cfg.placeholder_item_id, Some(691));
        assert_eq!(cfg.placeholder_entity_type_id, Some(5));
        assert_eq!(cfg.category_item_placeholders, Some(true));
        assert_eq!(cfg.non_solid_block_patterns, vec!["mymod:thin_*".to_owned()]);
        assert_eq!(cfg.solid_block_patterns, vec!["mymod:torch_block".to_owned()]);
        assert_eq!(cfg.placeholder_entity_marker, Some(true));
        assert_eq!(cfg.placeholder_entity_small, Some(false));
        assert_eq!(
            cfg.non_clickable_entity_patterns,
            vec!["mymod:ghost_*".to_owned()]
        );
        assert_eq!(cfg.bypass_automodpack, Some(false));
        assert!(!cfg.bypass_automodpack());
        assert!(ModConfig::default().bypass_automodpack());
        assert_eq!(cfg.item_category_placeholders.get("helmet"), Some(&1068));
        assert_eq!(cfg.item_category_placeholders.get("sword"), Some(&1045));
        assert_eq!(
            cfg.item_placeholder_overrides,
            vec![("mymod:*_wand".to_owned(), 1060)]
        );
    }

    #[test]
    fn orders_candidate_config_paths_for_target() {
        let paths = candidate_config_paths();
        assert!(!paths.is_empty());
        if crate::target::TARGET.is_horizon_779() {
            assert_eq!(paths[0], PathBuf::from("horizon-force-join-neoforge.toml"));
            assert_eq!(
                paths[1],
                PathBuf::from("config").join("horizon-force-join-neoforge.toml")
            );
            let first_sunrise = paths
                .iter()
                .position(|p| {
                    p.file_name().and_then(|n| n.to_str()) == Some("sunrise-force-join-neoforge.toml")
                })
                .expect("expected sunrise config fallback on Horizon");
            assert!(first_sunrise >= 2);
            assert!(
                paths[..first_sunrise]
                    .iter()
                    .all(|p| p.file_name().and_then(|n| n.to_str())
                        == Some("horizon-force-join-neoforge.toml"))
            );
        } else {
            assert_eq!(paths[0], PathBuf::from("sunrise-force-join-neoforge.toml"));
            assert_eq!(
                paths[1],
                PathBuf::from("config").join("sunrise-force-join-neoforge.toml")
            );
            assert!(
                paths
                    .iter()
                    .all(|p| p.file_name().and_then(|n| n.to_str())
                        == Some("sunrise-force-join-neoforge.toml"))
            );
        }
    }

    #[test]
    fn parses_item_identity_and_rideable_entity_options() {
        let cfg = ModConfig::parse_toml(
            r#"
            preserve_item_identity = false
            item_name_format = "[{namespace}] {name}"
            item_lore_format = "ID: {id}"
            rideable_entity_placeholders = true
            placeholder_rideable_entity_type_id = 86
            placeholder_watercraft_entity_type_id = 90
            rideable_entity_patterns = [
                "mymod:*_mount",
                "other:hoverboard"
            ]
            watercraft_entity_patterns = ["mymod:jet_ski"]
            non_rideable_entity_patterns = ["mymod:decorative_chair"]
            "#,
        );
        assert_eq!(cfg.preserve_item_identity, Some(false));
        assert_eq!(cfg.item_name_format.as_deref(), Some("[{namespace}] {name}"));
        assert_eq!(cfg.item_lore_format.as_deref(), Some("ID: {id}"));
        assert_eq!(cfg.rideable_entity_placeholders, Some(true));
        assert_eq!(cfg.placeholder_rideable_entity_type_id, Some(86));
        assert_eq!(cfg.placeholder_watercraft_entity_type_id, Some(90));
        assert_eq!(
            cfg.rideable_entity_patterns,
            vec!["mymod:*_mount".to_owned(), "other:hoverboard".to_owned()]
        );
        assert_eq!(cfg.watercraft_entity_patterns, vec!["mymod:jet_ski".to_owned()]);
        assert_eq!(
            cfg.non_rideable_entity_patterns,
            vec!["mymod:decorative_chair".to_owned()]
        );
    }

    #[test]
    fn parses_compat_manifests_inline_and_multiline() {
        let cfg = ModConfig::parse_toml(
            r#"
            compat_manifests = [
                "pack-blocks.toml",
                "extra/custom.json",
            ]
            "#,
        );
        assert_eq!(
            cfg.compat_manifests,
            vec!["pack-blocks.toml".to_owned(), "extra/custom.json".to_owned()]
        );
    }

    #[test]
    fn parses_compat_manifests_windows_paths_single_quotes_and_brackets() {
        let cfg = ModConfig::parse_toml(
            r#"
            compat_manifests = [
                "C:\\Users\\Alice\\[1.21.1]-pack.toml",
                'D:\Mods\[extra]\compat.json',
            ]
            "#,
        );
        assert_eq!(
            cfg.compat_manifests,
            vec![
                r"C:\Users\Alice\[1.21.1]-pack.toml".to_owned(),
                r"D:\Mods\[extra]\compat.json".to_owned(),
            ]
        );
    }
}
