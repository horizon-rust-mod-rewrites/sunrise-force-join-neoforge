//! AutoModpack (`automodpack:*`) Login and Configuration bypass handlers.
//!
//! Supports both AutoModpack v5 and v4 servers:
//! - **v5 Login (`automodpack:connect`)**: replies `understood = true` with `[0x00]`
//!   (`JoinOutcome.CONTINUE`), letting the server accept the connection without a modpack download.
//! - **v5 Configuration (`automodpack:connect`)**: replies with `[0x00]` on `automodpack:connect`
//!   so `ServerConfigSyncTask` finishes cleanly (registered with `optional = true` so servers
//!   without AutoModpack ignore the channel during NeoForge negotiation).
//! - **v4 Login (`automodpack:handshake`)**: echoes the server's VarInt-prefixed JSON handshake
//!   (`loaders`, `amVersion`, `mcVersion`) so loader and protocol-version checks pass, falling
//!   back to a default NeoForge 1.21.1 JSON payload if the server payload is empty or malformed.
//! - **v4 Login (`automodpack:data`)**: replies `understood = true` with the VarInt-prefixed
//!   UTF-8 string `"false"` (`clientHasUpdate = false`), signaling the modpack is up to date.
//!
//! All Login hooks are registered via [`api::register_fallback_login_query_handler`] so a real
//! native AutoModpack port can override them with [`api::register_login_query_handler`].

use crate::target::bridge::api::{
    self, ChannelFlow, ChannelSpec, LoginQueryResponse, PayloadAction, PayloadReply, SessionInfo,
};

/// AutoModpack v5 Login custom query and Configuration sync channel.
pub const CHANNEL_CONNECT: &str = "automodpack:connect";
/// AutoModpack v4 Login handshake custom query channel.
pub const CHANNEL_HANDSHAKE: &str = "automodpack:handshake";
/// AutoModpack v4 Login modpack-data custom query channel.
pub const CHANNEL_DATA: &str = "automodpack:data";

/// AutoModpack v5 `JoinOutcome.CONTINUE` wire ordinal (`0`).
pub const JOIN_OUTCOME_CONTINUE: u8 = 0;

/// Fallback AutoModpack v4 handshake JSON used only if the server payload is empty or malformed.
const FALLBACK_V4_HANDSHAKE_JSON: &str =
    r#"{"loaders":["neoforge"],"amVersion":"4.0.0","mcVersion":"1.21.1"}"#;

/// Maximum UTF-8 byte length accepted when decoding a Minecraft `FriendlyByteBuf.readUtf` string.
const MAX_MC_STRING_BYTES: usize = 32_767 * 3;

/// Register AutoModpack v4 and v5 bypass handlers with the bridge.
pub(crate) fn register_automodpack_bypass() {
    api::register_fallback_login_query_handler(CHANNEL_CONNECT, handle_connect_login_query);
    api::register_fallback_login_query_handler(CHANNEL_HANDSHAKE, handle_handshake_login_query);
    api::register_fallback_login_query_handler(CHANNEL_DATA, handle_data_login_query);

    api::register_config_channel(
        ChannelSpec::new(CHANNEL_CONNECT, "1", ChannelFlow::Bidirectional, true),
        handle_config_connect_payload,
    );
}

/// Handle AutoModpack v5 Login `automodpack:connect` query by replying `JoinOutcome.CONTINUE` (`0`).
pub fn handle_connect_login_query(
    _session: &SessionInfo,
    _payload: &[u8],
) -> LoginQueryResponse {
    LoginQueryResponse::Reply(vec![JOIN_OUTCOME_CONTINUE])
}

/// Handle AutoModpack v4 Login `automodpack:handshake` query by echoing a matching JSON handshake.
pub fn handle_handshake_login_query(
    _session: &SessionInfo,
    payload: &[u8],
) -> LoginQueryResponse {
    if is_valid_v4_handshake_payload(payload) {
        return LoginQueryResponse::Reply(payload.to_vec());
    }
    LoginQueryResponse::Reply(encode_mc_string(FALLBACK_V4_HANDSHAKE_JSON))
}

/// Handle AutoModpack v4 Login `automodpack:data` query by replying `"false"` (`no update needed`).
pub fn handle_data_login_query(
    _session: &SessionInfo,
    _payload: &[u8],
) -> LoginQueryResponse {
    LoginQueryResponse::Reply(encode_mc_string("false"))
}

/// Handle AutoModpack v5 Configuration `automodpack:connect` sync payload by replying `[0x00]`.
pub fn handle_config_connect_payload(
    _session: &SessionInfo,
    _payload: &[u8],
    reply: &mut PayloadReply,
) -> PayloadAction {
    reply.send(CHANNEL_CONNECT, &[JOIN_OUTCOME_CONTINUE]);
    PayloadAction::Handled
}

fn is_valid_v4_handshake_payload(payload: &[u8]) -> bool {
    let Some((text, trailing)) = decode_mc_string(payload) else {
        return false;
    };
    if trailing != 0 {
        return false;
    }
    let trimmed = text.trim();
    trimmed.starts_with('{')
        && trimmed.ends_with('}')
        && trimmed.contains("\"loaders\"")
        && trimmed.contains("\"amVersion\"")
}

fn push_varint(out: &mut Vec<u8>, value: i32) {
    let mut u = value as u32;
    loop {
        let mut b = (u & 0x7F) as u8;
        u >>= 7;
        if u != 0 {
            b |= 0x80;
        }
        out.push(b);
        if u == 0 {
            break;
        }
    }
}

fn read_varint(bytes: &[u8]) -> Option<(i32, usize)> {
    let mut result = 0i32;
    let mut shift = 0u32;
    for (idx, &b) in bytes.iter().enumerate() {
        result |= ((b & 0x7F) as i32) << shift;
        if (b & 0x80) == 0 {
            return Some((result, idx + 1));
        }
        shift += 7;
        if shift >= 35 {
            return None;
        }
    }
    None
}

fn encode_mc_string(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(5 + s.len());
    push_varint(&mut out, s.len() as i32);
    out.extend_from_slice(s.as_bytes());
    out
}

fn decode_mc_string(bytes: &[u8]) -> Option<(&str, usize)> {
    let (len, consumed) = read_varint(bytes)?;
    if len < 0 || (len as usize) > MAX_MC_STRING_BYTES {
        return None;
    }
    let end = consumed.checked_add(len as usize)?;
    if end > bytes.len() {
        return None;
    }
    let text = std::str::from_utf8(&bytes[consumed..end]).ok()?;
    Some((text, bytes.len() - end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_session() -> SessionInfo {
        SessionInfo::new("127.0.0.1:25565", "Tester", [0u8; 16])
    }

    #[test]
    fn v5_connect_login_query_replies_with_continue() {
        let payload = encode_mc_string(r#"{"probe":false,"packName":"TestPack"}"#);
        let resp = handle_connect_login_query(&test_session(), &payload);
        assert_eq!(resp, LoginQueryResponse::Reply(vec![JOIN_OUTCOME_CONTINUE]));
    }

    #[test]
    fn v5_config_connect_payload_replies_with_continue_and_consumes() {
        let payload = encode_mc_string(r#"{"packName":"TestPack"}"#);
        let mut reply = PayloadReply::new();
        let action = handle_config_connect_payload(&test_session(), &payload, &mut reply);
        assert_eq!(action, PayloadAction::Handled);
        let mut expected = PayloadReply::new();
        expected.send(CHANNEL_CONNECT, &[JOIN_OUTCOME_CONTINUE]);
        assert_eq!(reply, expected);
    }

    #[test]
    fn v4_handshake_login_query_echoes_valid_server_json() {
        let json = r#"{"loaders":["neoforge","fabric"],"amVersion":"4.1.2","mcVersion":"1.21.1"}"#;
        let payload = encode_mc_string(json);
        let resp = handle_handshake_login_query(&test_session(), &payload);
        assert_eq!(resp, LoginQueryResponse::Reply(payload));
    }

    #[test]
    fn v4_handshake_login_query_uses_fallback_json_on_empty_or_malformed_payload() {
        let expected = LoginQueryResponse::Reply(encode_mc_string(FALLBACK_V4_HANDSHAKE_JSON));

        assert_eq!(handle_handshake_login_query(&test_session(), &[]), expected);
        assert_eq!(
            handle_handshake_login_query(&test_session(), &encode_mc_string("not-json")),
            expected
        );
        assert_eq!(
            handle_handshake_login_query(
                &test_session(),
                &encode_mc_string(r#"{"only":"unrelated"}"#)
            ),
            expected
        );
    }

    #[test]
    fn v4_data_login_query_replies_false_string() {
        let payload = encode_mc_string(r#"{"link":"https://example.invalid/pack"}"#);
        let resp = handle_data_login_query(&test_session(), &payload);
        assert_eq!(
            resp,
            LoginQueryResponse::Reply(vec![5, b'f', b'a', b'l', b's', b'e'])
        );
    }
}
