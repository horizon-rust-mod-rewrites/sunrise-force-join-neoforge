//! Fallback NeoForge channel probing and disconnect-reason parsing.
//!
//! When a NeoForge 1.21.1 server rejects channel negotiation during Configuration,
//! `sunrise_neoforge_bridge` invokes registered `ChannelProbeProvider`s with a
//! [`ChannelProbeContext`] containing the server address, the decoded disconnect
//! summary, and the channels offered on that attempt.
//!
//! This module parses missing channels, version mismatches, and flow mismatches from
//! NeoForge's disconnect summary and maintains a per-server cache of learned channels
//! so subsequent connection attempts succeed automatically.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock};

/// Direction of a learned NeoForge channel (mirrors `sunrise_neoforge_bridge::api::ChannelFlow`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LearnedFlow {
    Serverbound,
    Clientbound,
    Bidirectional,
}

/// A channel learned from NeoForge negotiation disconnect summaries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnedChannel {
    pub id: String,
    pub version: String,
    pub flow: LearnedFlow,
    pub optional: bool,
}

impl LearnedChannel {
    pub fn new(id: impl Into<String>, version: impl Into<String>, flow: LearnedFlow) -> Self {
        Self {
            id: id.into(),
            version: version.into(),
            flow,
            optional: true,
        }
    }
}

static LEARNED_STORE: OnceLock<Mutex<HashMap<String, BTreeMap<String, LearnedChannel>>>> =
    OnceLock::new();

fn learned_store() -> &'static Mutex<HashMap<String, BTreeMap<String, LearnedChannel>>> {
    LEARNED_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Update the per-server learned channel cache from a NeoForge negotiation rejection
/// and return the complete set of learned channels for that server.
pub fn learn_from_rejection(
    server_address: &str,
    disconnect_reason: &str,
    offered: &[LearnedChannel],
) -> Vec<LearnedChannel> {
    let parsed = parse_disconnect_channels(disconnect_reason, offered);
    let Ok(mut store) = learned_store().lock() else {
        return parsed;
    };
    let entry = store.entry(server_address.to_owned()).or_default();

    // Seed with any already-offered channels so version/flow refinements preserve them.
    for ch in offered {
        entry.entry(ch.id.clone()).or_insert_with(|| ch.clone());
    }
    for ch in parsed {
        entry.insert(ch.id.clone(), ch);
    }

    entry.values().cloned().collect()
}

/// Parse NeoForge `modded_network_setup_failed` summary strings and generic disconnect
/// messages into [`LearnedChannel`] entries.
///
/// `sunrise_neoforge_bridge::neoforge::decode_setup_failed_summary` formats entries as:
/// `"<namespace>:<path>: <reason>; <namespace>:<path>: <reason>"`
pub fn parse_disconnect_channels(
    disconnect_reason: &str,
    offered: &[LearnedChannel],
) -> Vec<LearnedChannel> {
    let offered_map: HashMap<&str, &LearnedChannel> =
        offered.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut results: BTreeMap<String, LearnedChannel> = BTreeMap::new();

    for segment in disconnect_reason.split([';', '\n']) {
        let seg = segment.trim();
        if seg.is_empty() {
            continue;
        }

        // Case 1: Structured "<ns>:<path>: <detail>" or bare "<ns>:<path>" from decode_setup_failed_summary
        if let Some((id, detail)) = split_leading_resource_location(seg) {
            let mut ch = offered_map
                .get(id)
                .map(|existing| (*existing).clone())
                .unwrap_or_else(|| LearnedChannel::new(id, "1", LearnedFlow::Bidirectional));

            if let Some(version) = extract_expected_version(detail) {
                ch.version = version;
            }
            if let Some(flow) = extract_flow_hint(detail) {
                ch.flow = flow;
            }
            ch.optional = true;
            results.insert(ch.id.clone(), ch);
            continue;
        }

        // Case 2: Free-form disconnect text mentioning one or more resource locations
        for id in extract_resource_locations(seg) {
            if is_ignored_namespace(&id) {
                continue;
            }
            let mut ch = offered_map
                .get(id.as_str())
                .map(|existing| (*existing).clone())
                .unwrap_or_else(|| LearnedChannel::new(&id, "1", LearnedFlow::Bidirectional));

            if let Some(version) = extract_expected_version(seg) {
                ch.version = version;
            }
            if let Some(flow) = extract_flow_hint(seg) {
                ch.flow = flow;
            }
            ch.optional = true;
            results.insert(ch.id.clone(), ch);
        }
    }

    results.into_values().collect()
}

/// Split `"ns:path: detail"` or `"ns:path"` at the start of a segment.
fn split_leading_resource_location(seg: &str) -> Option<(&str, &str)> {
    let first_colon = seg.find(':')?;
    let ns = &seg[..first_colon];
    if !is_valid_namespace(ns) {
        return None;
    }
    let after_first = &seg[first_colon + 1..];
    let path_len = after_first
        .find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.' | '/')))
        .unwrap_or(after_first.len());
    if path_len == 0 {
        return None;
    }
    let id_end = first_colon + 1 + path_len;
    let id = &seg[..id_end];
    if is_ignored_namespace(id) {
        return None;
    }
    let rest = seg[id_end..].trim_start_matches([':', ' ', '-', ',']);
    Some((id, rest))
}

fn extract_resource_locations(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw_tok in text.split(|c: char| {
        c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'')
    }) {
        let tok = raw_tok.trim_end_matches([':', '.']);
        if let Some((ns, path)) = tok.split_once(':') {
            if is_valid_namespace(ns) && is_valid_path(path) {
                out.push(format!("{ns}:{path}"));
            }
        }
    }
    out
}

fn is_valid_namespace(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.'))
}

fn is_valid_path(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'_' | b'-' | b'.' | b'/')
        })
}

fn is_ignored_namespace(id: &str) -> bool {
    id.starts_with("minecraft:")
        || id.starts_with("neoforge:")
        || id.starts_with("c:")
        || id.starts_with("http:")
        || id.starts_with("https:")
}

/// Extract an expected NeoForge channel version from a mismatch detail string.
fn extract_expected_version(detail: &str) -> Option<String> {
    let lower = detail.to_ascii_lowercase();
    for marker in [
        "expected ",
        "server version ",
        "server: ",
        "version: ",
        "version ",
    ] {
        if let Some(pos) = lower.find(marker) {
            let after = &detail[pos + marker.len()..];
            let token: String = after
                .trim_start_matches(['"', '\'', '(', '[', ':'])
                .chars()
                .take_while(|c| {
                    c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+')
                })
                .collect();
            if !token.is_empty() && token.bytes().any(|b| b.is_ascii_digit()) {
                return Some(token);
            }
        }
    }
    None
}

/// Infer channel flow from NeoForge flow mismatch messages.
fn extract_flow_hint(detail: &str) -> Option<LearnedFlow> {
    let upper = detail.to_ascii_uppercase();
    if upper.contains("BIDIRECTIONAL") {
        Some(LearnedFlow::Bidirectional)
    } else if upper.contains("SERVERBOUND") {
        Some(LearnedFlow::Serverbound)
    } else if upper.contains("CLIENTBOUND") {
        Some(LearnedFlow::Clientbound)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_structured_setup_failed_summary() {
        let summary = "create:network: Version mismatch, expected 6.0.10; serverpassword:challenge: Missing on client (CLIENTBOUND); serverpassword:proof: Missing on client (SERVERBOUND)";
        let learned = parse_disconnect_channels(summary, &[]);
        assert_eq!(learned.len(), 3);

        let create = learned.iter().find(|c| c.id == "create:network").unwrap();
        assert_eq!(create.version, "6.0.10");
        assert_eq!(create.flow, LearnedFlow::Bidirectional);
        assert!(create.optional);

        let challenge = learned
            .iter()
            .find(|c| c.id == "serverpassword:challenge")
            .unwrap();
        assert_eq!(challenge.flow, LearnedFlow::Clientbound);

        let proof = learned
            .iter()
            .find(|c| c.id == "serverpassword:proof")
            .unwrap();
        assert_eq!(proof.flow, LearnedFlow::Serverbound);
    }

    #[test]
    fn preserves_existing_version_when_refining_flow() {
        let offered = vec![LearnedChannel::new(
            "sophisticatedcore:main",
            "1.4.80",
            LearnedFlow::Bidirectional,
        )];
        let summary = "sophisticatedcore:main: Flow mismatch (CLIENTBOUND)";
        let learned = parse_disconnect_channels(summary, &offered);
        assert_eq!(learned.len(), 1);
        assert_eq!(learned[0].id, "sophisticatedcore:main");
        assert_eq!(learned[0].version, "1.4.80");
        assert_eq!(learned[0].flow, LearnedFlow::Clientbound);
    }

    #[test]
    fn parses_freeform_disconnect_and_ignores_vanilla_namespaces() {
        let msg = "Server rejected missing channels: mod_a:net, minecraft:brand, neoforge:register, mod_b:sync/v2";
        let learned = parse_disconnect_channels(msg, &[]);
        assert_eq!(learned.len(), 2);
        assert_eq!(learned[0].id, "mod_a:net");
        assert_eq!(learned[1].id, "mod_b:sync/v2");
    }

    #[test]
    fn per_server_cache_accumulates_across_probe_rounds() {
        let server = "probe-test.example.org:25565";
        let round1 = learn_from_rejection(server, "mod_one:cfg: Missing on client", &[]);
        assert_eq!(round1.len(), 1);

        let round2 = learn_from_rejection(
            server,
            "mod_two:play: Version mismatch, server: 2.5.0",
            &round1,
        );
        assert_eq!(round2.len(), 2);
        assert!(round2.iter().any(|c| c.id == "mod_one:cfg"));
        assert!(
            round2
                .iter()
                .any(|c| c.id == "mod_two:play" && c.version == "2.5.0")
        );
    }
}
