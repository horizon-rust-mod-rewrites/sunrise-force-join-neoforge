//! Fallback NeoForge channel probing and disconnect-reason parsing.
//!
//! When a NeoForge 1.21.1 server rejects channel negotiation during Configuration,
//! `sunrise_neoforge_bridge` invokes registered `ChannelProbeProvider`s with a
//! [`ChannelProbeContext`] containing the server address, the decoded disconnect
//! summary, and the channels offered on that attempt.
//!
//! This module parses missing channels, version mismatches, and flow mismatches from
//! NeoForge's disconnect summary and maintains a bounded per-server LRU cache of learned
//! channels so subsequent connection attempts succeed automatically without unbounded
//! memory growth across long-running sessions.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};

/// Maximum number of distinct servers retained in [`LEARNED_STORE`] before LRU eviction.
pub const MAX_LEARNED_SERVERS: usize = 64;
/// Maximum number of learned channels retained per server entry.
pub const MAX_LEARNED_CHANNELS_PER_SERVER: usize = 4_096;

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

/// Bounded LRU per-server cache of learned NeoForge channels.
#[derive(Debug)]
struct LearnedStore {
    servers: HashMap<String, BTreeMap<String, LearnedChannel>>,
    lru_order: VecDeque<String>,
    max_servers: usize,
    max_channels_per_server: usize,
}

impl LearnedStore {
    fn new(max_servers: usize, max_channels_per_server: usize) -> Self {
        Self {
            servers: HashMap::new(),
            lru_order: VecDeque::new(),
            max_servers,
            max_channels_per_server,
        }
    }

    fn touch_lru(&mut self, server_address: &str) {
        if let Some(pos) = self.lru_order.iter().position(|k| k == server_address) {
            self.lru_order.remove(pos);
        }
        self.lru_order.push_back(server_address.to_owned());
    }

    fn record_and_get(
        &mut self,
        server_address: &str,
        offered: &[LearnedChannel],
        parsed: Vec<LearnedChannel>,
    ) -> Vec<LearnedChannel> {
        if self.max_servers == 0 || self.max_channels_per_server == 0 {
            return parsed;
        }

        if !self.servers.contains_key(server_address) {
            while self.servers.len() >= self.max_servers {
                let Some(oldest) = self.lru_order.pop_front() else {
                    self.servers.clear();
                    break;
                };
                self.servers.remove(&oldest);
            }
            self.servers
                .insert(server_address.to_owned(), BTreeMap::new());
        }
        self.touch_lru(server_address);

        let max_channels = self.max_channels_per_server;
        let entry = self
            .servers
            .get_mut(server_address)
            .expect("server entry just inserted");

        // Seed with any already-offered channels so version/flow refinements preserve them.
        for ch in offered {
            if entry.contains_key(&ch.id) {
                continue;
            }
            if entry.len() < max_channels {
                entry.insert(ch.id.clone(), ch.clone());
            }
        }
        for ch in parsed {
            if entry.contains_key(&ch.id) || entry.len() < max_channels {
                entry.insert(ch.id.clone(), ch);
            }
        }

        entry.values().cloned().collect()
    }
}

static LEARNED_STORE: OnceLock<Mutex<LearnedStore>> = OnceLock::new();

fn learned_store() -> &'static Mutex<LearnedStore> {
    LEARNED_STORE.get_or_init(|| {
        Mutex::new(LearnedStore::new(
            MAX_LEARNED_SERVERS,
            MAX_LEARNED_CHANNELS_PER_SERVER,
        ))
    })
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
    store.record_and_get(server_address, offered, parsed)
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

            let offered_ver = offered_map.get(id).map(|c| c.version.as_str());
            if let Some(version) = extract_expected_version(detail, offered_ver) {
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
            let offered_ver = offered_map.get(id.as_str()).map(|c| c.version.as_str());
            let mut ch = offered_map
                .get(id.as_str())
                .map(|existing| (*existing).clone())
                .unwrap_or_else(|| LearnedChannel::new(&id, "1", LearnedFlow::Bidirectional));

            if let Some(version) = extract_expected_version(seg, offered_ver) {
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
        if let Some((ns, path)) = tok.split_once(':')
            && is_valid_namespace(ns)
            && is_valid_path(path)
        {
            out.push(format!("{ns}:{path}"));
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
fn extract_expected_version(detail: &str, offered_version: Option<&str>) -> Option<String> {
    let lower = detail.to_ascii_lowercase();
    fn clean_tokens(after: &str) -> impl Iterator<Item = String> + '_ {
        after.split_whitespace().filter_map(|raw| {
            let cleaned: String = raw
                .trim_start_matches(['"', '\'', '(', '[', ':'])
                .chars()
                .take_while(|c| !matches!(c, '"' | '\'' | ')' | ']' | ',' | ';'))
                .collect();
            if cleaned.is_empty() {
                None
            } else {
                Some(cleaned)
            }
        })
    }

    // NeoForge 21.1.248 `NetworkComponentNegotiator.validateComponent(server, client, "client")`
    // emits `neoforge.network.negotiation.failure.version.mismatch <server_ver> <client_ver>`,
    // even though `en_us.json` describes them in the reverse order. Prefer `first` (wire order),
    // unless `first` matches our offered version and `second` differs.
    let raw_marker = "version.mismatch ";
    if let Some(pos) = lower.find(raw_marker) {
        let after = detail[pos + raw_marker.len()..].trim_start();
        let mut tokens = clean_tokens(after);
        let first = tokens.next();
        let second = tokens.next();
        return match (first, second) {
            (Some(a), Some(b)) => {
                if offered_version.is_some_and(|cur| a == cur && b != cur) {
                    Some(b)
                } else {
                    Some(a)
                }
            }
            (Some(a), None) => Some(a),
            (None, _) => None,
        };
    }

    let missing_marker = "version.server.missing ";
    if let Some(pos) = lower.find(missing_marker) {
        let after = detail[pos + missing_marker.len()..].trim_start();
        if let Some(server_ver) = clean_tokens(after).next() {
            return Some(server_ver);
        }
    }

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
///
/// - `flow.server.missing <client_flow>` means the server expects `Bidirectional`.
/// - `flow.server.mismatch <client_flow> <server_flow>` puts the server flow second.
/// - `flow.client.mismatch <server_flow> <client_flow>` puts the server flow first.
fn extract_flow_hint(detail: &str) -> Option<LearnedFlow> {
    let lower = detail.to_ascii_lowercase();
    if lower.contains("flow.server.missing") {
        return Some(LearnedFlow::Bidirectional);
    }

    let upper = detail.to_ascii_uppercase();
    let needles = [
        ("BIDIRECTIONAL", LearnedFlow::Bidirectional),
        ("SERVERBOUND", LearnedFlow::Serverbound),
        ("CLIENTBOUND", LearnedFlow::Clientbound),
    ];
    let mut matches: Vec<(usize, LearnedFlow)> = Vec::new();
    let mut pos = 0;
    while pos < upper.len() {
        let rest = &upper[pos..];
        let next = needles
            .iter()
            .filter_map(|&(needle, flow)| rest.find(needle).map(|off| (pos + off, needle.len(), flow)))
            .min_by_key(|&(abs, _, _)| abs);
        let Some((abs, len, flow)) = next else {
            break;
        };
        matches.push((abs, flow));
        pos = abs + len;
    }

    if lower.contains("flow.server.mismatch") {
        matches.get(1).or_else(|| matches.first()).map(|&(_, flow)| flow)
    } else {
        matches.first().map(|&(_, flow)| flow)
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

    #[test]
    fn parses_raw_neoforge_flow_and_version_translation_keys() {
        let offered = vec![
            LearnedChannel::new("create:toolbox_dispose_all", "1", LearnedFlow::Bidirectional),
            LearnedChannel::new("sable:stop_tracking_sub_level", "1", LearnedFlow::Serverbound),
            LearnedChannel::new("create:sync_rail_graph", "1", LearnedFlow::Clientbound),
            LearnedChannel::new("mod_a:swapped", "1", LearnedFlow::Clientbound),
            LearnedChannel::new("mod_b:missing_ver", "1", LearnedFlow::Serverbound),
            LearnedChannel::new("mod_c:server_missing_flow", "1", LearnedFlow::Serverbound),
            LearnedChannel::new("mod_d:server_mismatch_flow", "1", LearnedFlow::Serverbound),
        ];
        let summary = concat!(
            "create:toolbox_dispose_all: neoforge.network.negotiation.failure.mod ",
            "neoforge.network.negotiation.failure.flow.client.missing SERVERBOUND; ",
            "sable:stop_tracking_sub_level: neoforge.network.negotiation.failure.mod ",
            "neoforge.network.negotiation.failure.flow.client.mismatch CLIENTBOUND SERVERBOUND; ",
            "create:sync_rail_graph: neoforge.network.negotiation.failure.mod ",
            "neoforge.network.negotiation.failure.version.mismatch 6.0.10 1; ",
            "mod_a:swapped: neoforge.network.negotiation.failure.mod ",
            "neoforge.network.negotiation.failure.version.mismatch 1 2.3.4; ",
            "mod_b:missing_ver: neoforge.network.negotiation.failure.mod ",
            "neoforge.network.negotiation.failure.version.server.missing 2.5.0; ",
            "mod_c:server_missing_flow: neoforge.network.negotiation.failure.mod ",
            "neoforge.network.negotiation.failure.flow.server.missing SERVERBOUND; ",
            "mod_d:server_mismatch_flow: neoforge.network.negotiation.failure.mod ",
            "neoforge.network.negotiation.failure.flow.server.mismatch SERVERBOUND CLIENTBOUND"
        );
        let learned = parse_disconnect_channels(summary, &offered);
        assert_eq!(learned.len(), 7);

        let toolbox = learned.iter().find(|c| c.id == "create:toolbox_dispose_all").unwrap();
        assert_eq!(toolbox.flow, LearnedFlow::Serverbound);

        let sable = learned.iter().find(|c| c.id == "sable:stop_tracking_sub_level").unwrap();
        assert_eq!(sable.flow, LearnedFlow::Clientbound);

        let rail = learned.iter().find(|c| c.id == "create:sync_rail_graph").unwrap();
        assert_eq!(rail.version, "6.0.10");
        assert_eq!(rail.flow, LearnedFlow::Clientbound);

        let swapped = learned.iter().find(|c| c.id == "mod_a:swapped").unwrap();
        assert_eq!(swapped.version, "2.3.4");
        assert_eq!(swapped.flow, LearnedFlow::Clientbound);

        let missing_ver = learned.iter().find(|c| c.id == "mod_b:missing_ver").unwrap();
        assert_eq!(missing_ver.version, "2.5.0");

        let srv_missing = learned.iter().find(|c| c.id == "mod_c:server_missing_flow").unwrap();
        assert_eq!(srv_missing.flow, LearnedFlow::Bidirectional);

        let srv_mismatch = learned.iter().find(|c| c.id == "mod_d:server_mismatch_flow").unwrap();
        assert_eq!(srv_mismatch.flow, LearnedFlow::Clientbound);
    }

    #[test]
    fn learned_store_evicts_least_recently_used_server() {
        let mut store = LearnedStore::new(2, 16);

        let s1 = store.record_and_get(
            "s1.example.org:25565",
            &[],
            vec![LearnedChannel::new("mod_a:net", "1", LearnedFlow::Bidirectional)],
        );
        assert_eq!(s1.len(), 1);

        let s2 = store.record_and_get(
            "s2.example.org:25565",
            &[],
            vec![LearnedChannel::new("mod_b:net", "1", LearnedFlow::Bidirectional)],
        );
        assert_eq!(s2.len(), 1);

        // Touch s1 so s2 becomes the least recently used entry.
        let s1_again = store.record_and_get(
            "s1.example.org:25565",
            &[],
            vec![LearnedChannel::new("mod_a:extra", "2", LearnedFlow::Clientbound)],
        );
        assert_eq!(s1_again.len(), 2);

        // Inserting s3 must evict s2, keeping s1 and s3.
        let s3 = store.record_and_get(
            "s3.example.org:25565",
            &[],
            vec![LearnedChannel::new("mod_c:net", "1", LearnedFlow::Serverbound)],
        );
        assert_eq!(s3.len(), 1);
        assert_eq!(store.servers.len(), 2);
        assert!(store.servers.contains_key("s1.example.org:25565"));
        assert!(!store.servers.contains_key("s2.example.org:25565"));
        assert!(store.servers.contains_key("s3.example.org:25565"));
    }

    #[test]
    fn learned_store_caps_channels_per_server_while_allowing_updates() {
        let mut store = LearnedStore::new(4, 2);

        let r1 = store.record_and_get(
            "cap.example.org:25565",
            &[],
            vec![
                LearnedChannel::new("mod:a", "1", LearnedFlow::Bidirectional),
                LearnedChannel::new("mod:b", "1", LearnedFlow::Bidirectional),
                LearnedChannel::new("mod:c", "1", LearnedFlow::Bidirectional),
            ],
        );
        assert_eq!(r1.len(), 2);
        assert!(r1.iter().any(|c| c.id == "mod:a"));
        assert!(r1.iter().any(|c| c.id == "mod:b"));
        assert!(!r1.iter().any(|c| c.id == "mod:c"));

        // Updating an existing channel still succeeds at capacity.
        let r2 = store.record_and_get(
            "cap.example.org:25565",
            &[],
            vec![LearnedChannel::new("mod:a", "2.0", LearnedFlow::Clientbound)],
        );
        assert_eq!(r2.len(), 2);
        let a = r2.iter().find(|c| c.id == "mod:a").unwrap();
        assert_eq!(a.version, "2.0");
        assert_eq!(a.flow, LearnedFlow::Clientbound);
    }
}
