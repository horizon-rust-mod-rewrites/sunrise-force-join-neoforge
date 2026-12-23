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
    /// Optional override for the Sunrise 26.3 item ID used to render unknown modded items.
    pub placeholder_item_id: Option<i32>,
    /// Optional override for the Sunrise 26.3 entity type ID used for unknown modded entities.
    pub placeholder_entity_type_id: Option<i32>,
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
        let mut in_servers_array = false;
        for raw_line in input.lines() {
            let line = strip_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if in_servers_array {
                extract_quoted_strings(line, &mut cfg.servers);
                if line.contains(']') {
                    in_servers_array = false;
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
                            in_servers_array = true;
                        }
                    }
                    "placeholder_block_state_id" => {
                        if let Ok(v) = value.parse::<u32>() {
                            cfg.placeholder_block_state_id = Some(v);
                        }
                    }
                    "placeholder_item_id" => {
                        if let Ok(v) = value.parse::<i32>() {
                            cfg.placeholder_item_id = Some(v);
                        }
                    }
                    "placeholder_entity_type_id" => {
                        if let Ok(v) = value.parse::<i32>() {
                            cfg.placeholder_entity_type_id = Some(v);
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
}
