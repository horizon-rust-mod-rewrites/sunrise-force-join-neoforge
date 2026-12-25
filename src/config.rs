//! Optional user configuration loaded from `sunrise-force-join-neoforge.toml`.
//!
//! Allows players to auto-proxy specific NeoForge servers without typing the `nf://`
//! prefix, and to customize the fallback placeholder block, item, and entity IDs.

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveArray {
    Servers,
    NonSolidBlockPatterns,
    SolidBlockPatterns,
    NonClickableEntityPatterns,
}

impl ModConfig {
    /// Load configuration from the first existing config file path, or return defaults.
    pub fn load() -> Self {
        for path in candidate_config_paths() {
            if let Ok(text) = fs::read_to_string(&path) {
                return Self::parse_toml(&text);
            }
        }
        Self::default()
    }

    /// Minimal zero-dependency parser for `sunrise-force-join-neoforge.toml`.
    pub fn parse_toml(input: &str) -> Self {
        let mut cfg = Self::default();
        let mut active_array: Option<ActiveArray> = None;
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
                };
                extract_quoted_strings(line, target);
                if line.contains(']') {
                    active_array = None;
                }
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim();
                let value = value.trim();
                match key {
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
                    _ => {}
                }
            }
        }
        cfg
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
            if let Some(configured) = normalize_host_port(candidate) {
                if configured.eq_ignore_ascii_case(&target) {
                    return Some(target);
                }
            }
        }
        None
    }
}

fn candidate_config_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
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
    paths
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

    if let Some((host, port_str)) = cleaned.rsplit_once(':') {
        if !host.is_empty() && !host.contains(':') {
            if let Ok(port) = port_str.parse::<u16>() {
                return Some(format!("{host}:{port}"));
            }
        }
    }

    Some(format!("{cleaned}:{DEFAULT_MC_PORT}"))
}

fn strip_comment(line: &str) -> &str {
    let mut in_quote = false;
    for (idx, ch) in line.char_indices() {
        if ch == '"' {
            in_quote = !in_quote;
        } else if ch == '#' && !in_quote {
            return &line[..idx];
        }
    }
    line
}

fn extract_quoted_strings(segment: &str, out: &mut Vec<String>) {
    let mut chars = segment.chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            let mut buf = String::new();
            while let Some(ch) = chars.next() {
                if ch == '"' {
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

fn parse_bool(value: &str) -> Option<bool> {
    if value.eq_ignore_ascii_case("true") {
        Some(true)
    } else if value.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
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
}
