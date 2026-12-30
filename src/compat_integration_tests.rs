//! End-to-end integration tests for data-driven compat manifests and addon precedence
//! through the real bridge TCP proxy (`777`/`779` client <-> `767` NeoForge server).

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Once;
use std::thread;
use std::time::Duration;

use crate::compat::{self, CompatManifest};
use crate::config::ModConfig;
use crate::fallback::DEFAULT_PLACEHOLDER_BLOCK_STATE_ID;
use crate::target::{TARGET, bridge};
use bridge::api;

static COMPAT_TEST_REGISTERED: Once = Once::new();

const CLIENT_PROTOCOL: i32 = TARGET.protocol_version();
const ADDON_GEARBOX_STATE_ID: u32 = 500;
const AFTER_MULTI_STATE_ID: u32 = 501;

const S2C_767_BLOCK_UPDATE: i32 = 0x09;
const S2C_767_COMMANDS: i32 = 0x11;
const S2C_767_CONTAINER_SET_SLOT: i32 = 0x15;
const S2C_767_LOGIN: i32 = 0x2B;

const S2C_TARGET_BLOCK_UPDATE: i32 = if TARGET.is_horizon_779() { 9 } else { 8 };
const S2C_TARGET_COMMANDS: i32 = if TARGET.is_horizon_779() { 17 } else { 16 };
const S2C_TARGET_CONTAINER_SET_SLOT: i32 = if TARGET.is_horizon_779() { 21 } else { 20 };

fn register_compat_manifest_and_addon_overrides() {
    COMPAT_TEST_REGISTERED.call_once(|| {
        crate::register_bridge_hooks_with_config(&ModConfig::default());

        // Register data-driven manifest FIRST (fallback priority) with intentional conflicts
        // against dedicated addons to prove registration-order-independent addon precedence.
        let manifest = CompatManifest::parse_toml(
            r#"
            [block_state_counts]
            "compataddon:gearbox" = 99
            "manifestmod:multi_block" = 4
            "manifestmod:after_multi" = 1

            [command_argument_skippers]
            "ponder:config_path" = "singleton"
            "manifestmod:custom_str" = "utf_string"
            "addonmod:custom_arg" = "int"

            [data_component_skippers]
            "omnicrossbow:honey_slick" = "bool"
            "sophisticatedcore:render_info_tag" = "nbt_compound"
            "addonmod:custom_comp" = "int"
            "#,
        );
        compat::register_compat_manifest(manifest);

        // Register dedicated namespace-specific addons AFTER the manifest.
        api::register_block_state_counter("compataddon", |id| {
            (id == "compataddon:gearbox").then_some(1)
        });
        api::register_block_mapper("compataddon", |id| {
            (id == "compataddon:gearbox").then_some(ADDON_GEARBOX_STATE_ID)
        });
        // Give `manifestmod:after_multi` a distinct target state ID so the test proves
        // `manifestmod:multi_block` actually consumed all 4 states (`26_685..=26_688`).
        api::register_block_mapper("manifestmod", |id| {
            (id == "manifestmod:after_multi").then_some(AFTER_MULTI_STATE_ID)
        });
        // `addonmod:custom_arg` consumes 1 byte (bool) instead of manifest's 4 bytes (int).
        api::register_command_argument_skipper("addonmod", |id, rest| {
            (id == "addonmod:custom_arg" && !rest.is_empty()).then_some(1)
        });
        // `addonmod:custom_comp` consumes 1 byte (bool) and emits vanilla `minecraft:damage` = 7
        // (component ID 3 on both 777 and 779) instead of manifest's 4-byte skip.
        api::register_data_component_decoder("addonmod", |id, rest| {
            if id == "addonmod:custom_comp" && !rest.is_empty() {
                Some(api::DecodedComponent::translate(1, 3, vec![7]))
            } else {
                None
            }
        });
    });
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

fn push_string(out: &mut Vec<u8>, s: &str) {
    push_varint(out, s.len() as i32);
    out.extend_from_slice(s.as_bytes());
}

fn write_frame(stream: &mut TcpStream, packet_id: i32, payload: &[u8]) -> io::Result<()> {
    let mut body = Vec::with_capacity(5 + payload.len());
    push_varint(&mut body, packet_id);
    body.extend_from_slice(payload);
    let mut frame = Vec::with_capacity(5 + body.len());
    push_varint(&mut frame, body.len() as i32);
    frame.extend_from_slice(&body);
    stream.write_all(&frame)?;
    stream.flush()
}

fn read_varint_from_stream(stream: &mut TcpStream) -> io::Result<i32> {
    let mut val = 0u32;
    for shift in (0..35).step_by(7) {
        let mut b = [0u8; 1];
        stream.read_exact(&mut b)?;
        val |= u32::from(b[0] & 0x7F) << shift;
        if (b[0] & 0x80) == 0 {
            return Ok(val as i32);
        }
    }
    Err(io::Error::new(io::ErrorKind::InvalidData, "varint too long"))
}

fn read_frame(stream: &mut TcpStream) -> io::Result<(i32, Vec<u8>)> {
    let len = read_varint_from_stream(stream)? as usize;
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf)?;
    let mut pos = 0usize;
    let mut id = 0u32;
    for shift in (0..35).step_by(7) {
        let b = buf[pos];
        pos += 1;
        id |= u32::from(b & 0x7F) << shift;
        if (b & 0x80) == 0 {
            break;
        }
    }
    Ok((id as i32, buf[pos..].to_vec()))
}

fn read_varint_slice(data: &[u8], pos: &mut usize) -> i32 {
    let mut val = 0u32;
    for shift in (0..35).step_by(7) {
        let b = data[*pos];
        *pos += 1;
        val |= u32::from(b & 0x7F) << shift;
        if (b & 0x80) == 0 {
            return val as i32;
        }
    }
    panic!("invalid varint");
}

fn encode_frozen_registry(registry_name: &str, entries: &[(i32, &str)]) -> Vec<u8> {
    let mut body = Vec::new();
    push_string(&mut body, registry_name);
    push_varint(&mut body, entries.len() as i32);
    for &(id, name) in entries {
        push_varint(&mut body, id);
        push_string(&mut body, name);
    }
    push_varint(&mut body, 0);

    let mut payload = Vec::new();
    push_string(&mut payload, "neoforge:frozen_registry");
    payload.extend_from_slice(&body);
    payload
}

fn encode_block_update(pos: i64, state_id: u32) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&pos.to_be_bytes());
    push_varint(&mut payload, state_id as i32);
    payload
}

fn encode_login_767() -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&1i32.to_be_bytes());
    p.push(0);
    push_varint(&mut p, 1);
    push_string(&mut p, "minecraft:overworld");
    push_varint(&mut p, 20);
    push_varint(&mut p, 10);
    push_varint(&mut p, 10);
    p.extend_from_slice(&[0, 1, 0]);
    push_varint(&mut p, 0);
    push_string(&mut p, "minecraft:overworld");
    p.extend_from_slice(&0i64.to_be_bytes());
    p.push(0);
    p.push(0xFF);
    p.extend_from_slice(&[0, 0, 0]);
    push_varint(&mut p, 0);
    p.push(0);
    p
}

fn decode_block_update_target(payload: &[u8]) -> (i64, i32) {
    let pos = i64::from_be_bytes(payload[..8].try_into().unwrap());
    let mut idx = 8;
    let state = read_varint_slice(payload, &mut idx);
    (pos, state)
}

fn decode_set_slot_target(payload: &[u8]) -> (i32, i32, Vec<u8>) {
    let mut pos = 0usize;
    let _window = read_varint_slice(payload, &mut pos);
    let _state = read_varint_slice(payload, &mut pos);
    pos += 2; // slot i16
    let count = read_varint_slice(payload, &mut pos);
    assert!(count > 0);
    let item_id = read_varint_slice(payload, &mut pos);
    let added = read_varint_slice(payload, &mut pos);
    let _removed = read_varint_slice(payload, &mut pos);
    (item_id, added, payload[pos..].to_vec())
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn end_to_end_compat_manifest_and_addon_precedence() {
    register_compat_manifest_and_addon_overrides();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let server_port = listener.local_addr().unwrap().port();

    let server_thread = thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

        let (id, _) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x00);
        let (id, _) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x00);

        let mut lf = Vec::new();
        lf.extend_from_slice(&[0x55; 16]);
        push_string(&mut lf, "CompatTester");
        push_varint(&mut lf, 0);
        lf.push(1);
        write_frame(&mut sock, 0x02, &lf).unwrap();
        let (id, _) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x03);

        // Configuration: register modded blocks, command argument parsers, and data components.
        write_frame(
            &mut sock,
            0x01,
            &encode_frozen_registry(
                "minecraft:block",
                &[
                    (1_060, "compataddon:gearbox"),
                    (1_061, "manifestmod:multi_block"),
                    (1_062, "manifestmod:after_multi"),
                ],
            ),
        )
        .unwrap();
        write_frame(
            &mut sock,
            0x01,
            &encode_frozen_registry(
                "minecraft:command_argument_type",
                &[
                    (200, "ponder:config_path"),
                    (201, "manifestmod:custom_str"),
                    (202, "addonmod:custom_arg"),
                ],
            ),
        )
        .unwrap();
        write_frame(
            &mut sock,
            0x01,
            &encode_frozen_registry(
                "minecraft:data_component_type",
                &[
                    (200, "omnicrossbow:honey_slick"),
                    (201, "sophisticatedcore:render_info_tag"),
                    (202, "addonmod:custom_comp"),
                ],
            ),
        )
        .unwrap();

        write_frame(&mut sock, 0x03, &[]).unwrap();
        loop {
            let (cid, _) = read_frame(&mut sock).unwrap();
            if cid == 0x03 {
                break;
            }
        }

        write_frame(&mut sock, S2C_767_LOGIN, &encode_login_767()).unwrap();

        // 1. Block updates:
        //    - compataddon:gearbox (26_684) has count 1 (dedicated addon beats manifest's 99)
        //    - manifestmod:multi_block occupies 26_685..=26_688 (count 4 from manifest)
        //    - manifestmod:after_multi starts at 26_689 (count 1 from manifest)
        write_frame(&mut sock, S2C_767_BLOCK_UPDATE, &encode_block_update(10, 26_684)).unwrap();
        write_frame(&mut sock, S2C_767_BLOCK_UPDATE, &encode_block_update(11, 26_688)).unwrap();
        write_frame(&mut sock, S2C_767_BLOCK_UPDATE, &encode_block_update(12, 26_689)).unwrap();

        // 2. COMMANDS with modded parsers + trailing literal node "tail"
        let mut cmds = Vec::new();
        push_varint(&mut cmds, 5);
        cmds.push(0x00);
        push_varint(&mut cmds, 4);
        for c in [1, 2, 3, 4] {
            push_varint(&mut cmds, c);
        }
        cmds.push(0x02);
        push_varint(&mut cmds, 0);
        push_string(&mut cmds, "cfg");
        push_varint(&mut cmds, 200);
        cmds.push(0x02);
        push_varint(&mut cmds, 0);
        push_string(&mut cmds, "msg");
        push_varint(&mut cmds, 201);
        push_string(&mut cmds, "hello");
        cmds.push(0x02);
        push_varint(&mut cmds, 0);
        push_string(&mut cmds, "flag");
        push_varint(&mut cmds, 202);
        cmds.push(1);
        cmds.push(0x01);
        push_varint(&mut cmds, 0);
        push_string(&mut cmds, "tail");
        push_varint(&mut cmds, 0);
        write_frame(&mut sock, S2C_767_COMMANDS, &cmds).unwrap();

        // 3. CONTAINER_SET_SLOT with manifest-skipped + addon-decoded + trailing vanilla component
        let mut slot = Vec::new();
        slot.push(0);
        push_varint(&mut slot, 1);
        slot.extend_from_slice(&0i16.to_be_bytes());
        push_varint(&mut slot, 1);
        push_varint(&mut slot, 1);
        push_varint(&mut slot, 4);
        push_varint(&mut slot, 0);
        push_varint(&mut slot, 200);
        slot.push(1);
        push_varint(&mut slot, 201);
        slot.extend_from_slice(&[10, 8, 0, 1, b'k', 0, 1, b'v', 0]);
        push_varint(&mut slot, 202);
        slot.push(1);
        push_varint(&mut slot, 2); // minecraft:max_damage = 123
        push_varint(&mut slot, 123);
        write_frame(&mut sock, S2C_767_CONTAINER_SET_SLOT, &slot).unwrap();

        let _ = read_frame(&mut sock);
    });

    let nf_addr = format!("nf://127.0.0.1:{server_port}");
    let proxy_addr = bridge::rewrite_join_address(&nf_addr);
    let mut client = TcpStream::connect(proxy_addr).unwrap();
    client.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

    let mut hs = Vec::new();
    push_varint(&mut hs, CLIENT_PROTOCOL);
    push_string(&mut hs, "127.0.0.1");
    hs.extend_from_slice(&25565u16.to_be_bytes());
    push_varint(&mut hs, 2);
    write_frame(&mut client, 0x00, &hs).unwrap();

    let mut hello = Vec::new();
    push_string(&mut hello, "CompatTester");
    hello.extend_from_slice(&[0x55; 16]);
    write_frame(&mut client, 0x00, &hello).unwrap();

    let (id, _) = read_frame(&mut client).unwrap();
    assert_eq!(id, 0x02);
    write_frame(&mut client, 0x03, &[]).unwrap();

    let (id, _) = read_frame(&mut client).unwrap();
    assert_eq!(id, 0x01);
    let (id, _) = read_frame(&mut client).unwrap();
    assert_eq!(id, 0x01);
    let mut offer = Vec::new();
    push_string(&mut offer, TARGET.payloads_channel());
    offer.extend_from_slice(&[0x01, 0x01, 0x00]);
    write_frame(&mut client, 0x02, &offer).unwrap();

    loop {
        let (cid, _) = read_frame(&mut client).unwrap();
        if cid == 0x03 {
            write_frame(&mut client, 0x03, &[]).unwrap();
            break;
        }
    }

    let mut block_updates = Vec::new();
    let mut commands_payload = None;
    let mut slot_payload = None;

    for _ in 0..24 {
        let (pid, payload) = read_frame(&mut client).unwrap();
        if pid == S2C_TARGET_BLOCK_UPDATE {
            block_updates.push(decode_block_update_target(&payload));
        } else if pid == S2C_TARGET_COMMANDS {
            commands_payload = Some(payload);
        } else if pid == S2C_TARGET_CONTAINER_SET_SLOT {
            slot_payload = Some(payload);
        }
        if block_updates.len() == 3 && commands_payload.is_some() && slot_payload.is_some() {
            break;
        }
    }

    assert_eq!(
        block_updates,
        vec![
            (10, ADDON_GEARBOX_STATE_ID as i32),
            (11, DEFAULT_PLACEHOLDER_BLOCK_STATE_ID as i32),
            (12, AFTER_MULTI_STATE_ID as i32),
        ]
    );

    let cmds_out = commands_payload.expect("missing translated COMMANDS packet");
    let mut cr_pos = 0usize;
    let out_node_count = read_varint_slice(&cmds_out, &mut cr_pos);
    assert_eq!(out_node_count, 5, "COMMANDS tree must not truncate modded parsers");
    assert!(
        contains_subslice(&cmds_out, b"tail"),
        "trailing literal node after modded parsers must survive"
    );

    let slot_out = slot_payload.expect("missing translated CONTAINER_SET_SLOT packet");
    let (item_id, added_count, raw_comps) = decode_set_slot_target(&slot_out);
    assert_eq!(item_id, 1);
    assert_eq!(added_count, 2);
    assert!(contains_subslice(&raw_comps, &[3, 7]));
    assert!(contains_subslice(&raw_comps, &[2, 123]));

    drop(client);
    server_thread.join().unwrap();
}
