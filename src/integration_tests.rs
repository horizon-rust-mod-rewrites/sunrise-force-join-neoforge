//! End-to-end integration tests exercising `force-join-neoforge` through the real
//! bridge TCP proxy (`777`/`779` client <-> `767` NeoForge server).

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Once;
use std::thread;
use std::time::Duration;

use crate::config::ModConfig;
use crate::fallback::{
    ARMOR_STAND_FLAG_MARKER, ARMOR_STAND_FLAG_NO_BASE_PLATE, ARMOR_STAND_FLAG_SMALL,
    DEFAULT_BOOTS_PLACEHOLDER_ITEM_ID, DEFAULT_CHESTPLATE_PLACEHOLDER_ITEM_ID,
    DEFAULT_HELMET_PLACEHOLDER_ITEM_ID, DEFAULT_INGOT_PLACEHOLDER_ITEM_ID,
    DEFAULT_LEGGINGS_PLACEHOLDER_ITEM_ID, DEFAULT_NON_SOLID_PLACEHOLDER_BLOCK_STATE_ID,
    DEFAULT_PLACEHOLDER_BLOCK_STATE_ID, DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
    DEFAULT_PLACEHOLDER_ITEM_ID, DEFAULT_RIDEABLE_ENTITY_TYPE_ID,
    DEFAULT_SWORD_PLACEHOLDER_ITEM_ID, DEFAULT_WATERCRAFT_ENTITY_TYPE_ID,
};
use crate::target::{TARGET, bridge};
use bridge::api::{self, EntityMetadataAction, EntityMetadataEntry777};

static ADDONS_REGISTERED: Once = Once::new();

const CLIENT_PROTOCOL: i32 = TARGET.protocol_version();

const ADDON_COGWHEEL_STATE_ID: u32 = 500;
const ADDON_WRENCH_ITEM_ID: i32 = 321;
const ADDON_CONTRAPTION_ENTITY_ID: i32 = api::entity_placeholders::MINECART;

const VANILLA_767_DANDELION_STATE: u32 = 2_075;
const VANILLA_TARGET_DANDELION_STATE: u32 = 3_813;
const VANILLA_767_ZOMBIE_ENTITY: i32 = 124;
const VANILLA_TARGET_ZOMBIE_ENTITY: i32 = if TARGET.is_horizon_779() { 156 } else { 154 };

const S2C_767_ADD_ENTITY: i32 = 0x01;
const S2C_767_BLOCK_UPDATE: i32 = 0x09;
const S2C_767_CONTAINER_SET_SLOT: i32 = 0x15;
const S2C_767_LOGIN: i32 = 0x2B;
const S2C_767_REMOVE_ENTITIES: i32 = 0x42;
const S2C_767_SET_ENTITY_DATA: i32 = 0x58;
const S2C_767_UPDATE_TAGS: i32 = 0x78;

const S2C_TARGET_ADD_ENTITY: i32 = 1;
const S2C_TARGET_BLOCK_UPDATE: i32 = if TARGET.is_horizon_779() { 9 } else { 8 };
const S2C_TARGET_CONTAINER_SET_SLOT: i32 = if TARGET.is_horizon_779() { 21 } else { 20 };
const S2C_TARGET_LOGIN: i32 = if TARGET.is_horizon_779() { 51 } else { 50 };
const S2C_TARGET_REMOVE_ENTITIES: i32 = if TARGET.is_horizon_779() { 79 } else { 78 };
const S2C_TARGET_SET_ENTITY_DATA: i32 = if TARGET.is_horizon_779() { 102 } else { 101 };
const S2C_TARGET_UPDATE_TAGS: i32 = if TARGET.is_horizon_779() { 138 } else { 137 };

fn register_fallback_then_addon_mappers() {
    ADDONS_REGISTERED.call_once(|| {
        // Register fallback mappers FIRST to verify registration-order independence.
        crate::register_bridge_hooks_with_config(&ModConfig::default());

        // Provide 1-state counters so the bridge reconstructs test block states 26_684..=26_689.
        for ns in ["create", "farmersdelight", "pipez", "mekanism"] {
            api::register_block_state_counter(ns, |_| Some(1));
        }

        // Then register namespace-specific addon mappers for `"create"`.
        api::register_block_mapper("create", |id| {
            (id == "create:cogwheel").then_some(ADDON_COGWHEEL_STATE_ID)
        });
        api::register_item_mapper("create", |id| {
            (id == "create:wrench").then_some(ADDON_WRENCH_ITEM_ID)
        });
        api::register_entity_mapper("create", |id| {
            (id == "create:contraption").then_some(ADDON_CONTRAPTION_ENTITY_ID)
        });
        api::register_entity_metadata_translator("create", |ctx| {
            if ctx.entity_resource_id == Some("create:contraption")
                && ctx.index_767 == 12
                && ctx.serializer_id_767 == 1
            {
                EntityMetadataAction::Replace(vec![EntityMetadataEntry777::new(
                    12,
                    1,
                    ctx.raw_value_767.to_vec(),
                )])
            } else {
                EntityMetadataAction::Default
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

fn push_nbt_string(out: &mut Vec<u8>, s: &str) {
    out.push(8);
    out.extend_from_slice(&(s.len() as u16).to_be_bytes());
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

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn u8(&mut self) -> u8 {
        let b = self.data[self.pos];
        self.pos += 1;
        b
    }

    fn bool(&mut self) -> bool {
        self.u8() != 0
    }

    fn i16(&mut self) -> i16 {
        let val = i16::from_be_bytes([self.data[self.pos], self.data[self.pos + 1]]);
        self.pos += 2;
        val
    }

    fn u16(&mut self) -> u16 {
        let val = u16::from_be_bytes([self.data[self.pos], self.data[self.pos + 1]]);
        self.pos += 2;
        val
    }

    fn i32(&mut self) -> i32 {
        let val = i32::from_be_bytes([
            self.data[self.pos],
            self.data[self.pos + 1],
            self.data[self.pos + 2],
            self.data[self.pos + 3],
        ]);
        self.pos += 4;
        val
    }

    fn i64(&mut self) -> i64 {
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&self.data[self.pos..self.pos + 8]);
        self.pos += 8;
        i64::from_be_bytes(bytes)
    }

    fn f32(&mut self) -> f32 {
        f32::from_bits(self.i32() as u32)
    }

    fn f64(&mut self) -> f64 {
        f64::from_bits(self.i64() as u64)
    }

    fn bytes(&mut self, len: usize) -> &'a [u8] {
        let slice = &self.data[self.pos..self.pos + len];
        self.pos += len;
        slice
    }

    fn varint(&mut self) -> i32 {
        let mut result = 0u32;
        let mut shift = 0u32;
        loop {
            let b = self.u8();
            result |= u32::from(b & 0x7F) << shift;
            if (b & 0x80) == 0 {
                return result as i32;
            }
            shift += 7;
            assert!(shift < 35);
        }
    }

    fn string(&mut self) -> String {
        let len = self.varint() as usize;
        String::from_utf8(self.bytes(len).to_vec()).unwrap()
    }

    fn skip_lp_vec3(&mut self) {
        let first = self.u8();
        if first == 0 {
            return;
        }
        let _second = self.u8();
        let _rest = self.i32();
        if (first & 0x04) != 0 {
            let _extra = self.varint();
        }
    }

    fn read_nbt_string_value(&mut self) -> String {
        let tag = self.u8();
        assert_eq!(tag, 8);
        let len = self.u16() as usize;
        String::from_utf8(self.bytes(len).to_vec()).unwrap()
    }
}

fn read_varint_from_stream(stream: &mut TcpStream) -> io::Result<i32> {
    let mut result = 0u32;
    let mut shift = 0u32;
    let mut byte = [0u8; 1];
    loop {
        stream.read_exact(&mut byte)?;
        result |= u32::from(byte[0] & 0x7F) << shift;
        if (byte[0] & 0x80) == 0 {
            return Ok(result as i32);
        }
        shift += 7;
        assert!(shift < 35);
    }
}

fn read_frame(stream: &mut TcpStream) -> io::Result<(i32, Vec<u8>)> {
    let frame_len = read_varint_from_stream(stream)? as usize;
    let mut buf = vec![0u8; frame_len];
    stream.read_exact(&mut buf)?;
    let mut r = Reader::new(&buf);
    let packet_id = r.varint();
    let payload = buf[r.pos..].to_vec();
    Ok((packet_id, payload))
}

fn encode_frozen_registry(registry_name: &str, entries: &[(i32, &str)]) -> Vec<u8> {
    let mut body = Vec::new();
    push_string(&mut body, registry_name);
    push_varint(&mut body, entries.len() as i32);
    for &(id, name) in entries {
        push_varint(&mut body, id);
        push_string(&mut body, name);
    }
    push_varint(&mut body, 0); // aliases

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

fn encode_set_slot(window_id: i8, state_id: i32, slot: i16, item_id: i32) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.push(window_id as u8);
    push_varint(&mut payload, state_id);
    payload.extend_from_slice(&slot.to_be_bytes());
    push_varint(&mut payload, 1); // count
    push_varint(&mut payload, item_id);
    push_varint(&mut payload, 0); // added components
    push_varint(&mut payload, 0); // removed components
    payload
}

fn encode_add_entity(entity_id: i32, entity_type: i32) -> Vec<u8> {
    let mut payload = Vec::new();
    push_varint(&mut payload, entity_id);
    payload.extend_from_slice(&[entity_id as u8; 16]);
    push_varint(&mut payload, entity_type);
    payload.extend_from_slice(&0.0f64.to_be_bytes());
    payload.extend_from_slice(&64.0f64.to_be_bytes());
    payload.extend_from_slice(&0.0f64.to_be_bytes());
    payload.extend_from_slice(&[0u8; 3]); // pitch, yaw, head_yaw
    push_varint(&mut payload, 0); // data
    payload.extend_from_slice(&[0u8; 6]); // vx, vy, vz (i16 x 3)
    payload
}

fn encode_login_767() -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&1i32.to_be_bytes()); // entity_id
    p.push(0); // hardcore
    push_varint(&mut p, 1);
    push_string(&mut p, "minecraft:overworld");
    push_varint(&mut p, 20); // max_players
    push_varint(&mut p, 8); // chunk_radius
    push_varint(&mut p, 8); // simulation_distance
    p.push(0); // reduced_debug_info
    p.push(1); // show_death_screen
    p.push(0); // do_limited_crafting
    push_varint(&mut p, 0); // dimension_type ordinal
    push_string(&mut p, "minecraft:overworld");
    p.extend_from_slice(&0i64.to_be_bytes()); // seed
    p.push(0); // gamemode
    p.push(0xFF); // previous gamemode (-1)
    p.push(0); // is_debug
    p.push(1); // is_flat
    p.push(0); // has_death_location
    push_varint(&mut p, 0); // portal_cooldown
    p.push(0); // enforces_secure_chat
    p
}

fn encode_update_tags_entity(entity_type_id: i32) -> Vec<u8> {
    let mut p = Vec::new();
    push_varint(&mut p, 1); // 1 registry
    push_string(&mut p, "minecraft:entity_type");
    push_varint(&mut p, 1); // 1 tag
    push_string(&mut p, "mod_x:projectiles");
    push_varint(&mut p, 1); // 1 entry
    push_varint(&mut p, entity_type_id);
    p
}

fn encode_remove_entities(ids: &[i32]) -> Vec<u8> {
    let mut p = Vec::new();
    push_varint(&mut p, ids.len() as i32);
    for &id in ids {
        push_varint(&mut p, id);
    }
    p
}

fn decode_remove_entities_777(payload: &[u8]) -> Vec<i32> {
    let mut r = Reader::new(payload);
    let count = r.varint();
    assert!(count >= 0);
    let mut ids = Vec::with_capacity(count as usize);
    for _ in 0..count {
        ids.push(r.varint());
    }
    assert_eq!(r.remaining(), 0);
    ids
}

fn decode_block_update_777(payload: &[u8]) -> (i64, i32) {
    let mut r = Reader::new(payload);
    let pos = r.i64();
    let state = r.varint();
    assert_eq!(r.remaining(), 0);
    (pos, state)
}

fn decode_set_slot_777(payload: &[u8]) -> (i32, i32, Vec<u8>) {
    let mut r = Reader::new(payload);
    let _window = r.varint();
    let _state = r.varint();
    let _slot = r.i16();
    let count = r.varint();
    assert_eq!(count, 1);
    let item_id = r.varint();
    let added_components = r.varint();
    let _removed_components = r.varint();
    let rest = r.bytes(r.remaining()).to_vec();
    (item_id, added_components, rest)
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn decode_add_entity_777(payload: &[u8]) -> (i32, i32) {
    let mut r = Reader::new(payload);
    let entity_id = r.varint();
    let _uuid = r.bytes(16);
    let mapped_type = r.varint();
    let _x = r.f64();
    let _y = r.f64();
    let _z = r.f64();
    r.skip_lp_vec3();
    let _pitch = r.u8();
    let _yaw = r.u8();
    let _head_yaw = r.u8();
    let _data = r.varint();
    assert_eq!(r.remaining(), 0);
    (entity_id, mapped_type)
}

#[derive(Debug, PartialEq)]
enum MetaValue {
    Byte(u8),
    Int(i32),
    Float(f32),
    Bool(bool),
    Pose(i32),
    OptText(Option<String>),
}

fn decode_set_entity_data_777(payload: &[u8]) -> (i32, Vec<(u8, i32, MetaValue)>) {
    let mut r = Reader::new(payload);
    let entity_id = r.varint();
    let mut entries = Vec::new();
    loop {
        let index = r.u8();
        if index == 0xFF {
            break;
        }
        let ser = r.varint();
        let val = match ser {
            0 => MetaValue::Byte(r.u8()),
            1 => MetaValue::Int(r.varint()),
            3 => MetaValue::Float(r.f32()),
            6 => {
                if r.bool() {
                    MetaValue::OptText(Some(r.read_nbt_string_value()))
                } else {
                    MetaValue::OptText(None)
                }
            }
            8 => MetaValue::Bool(r.bool()),
            20 => MetaValue::Pose(r.varint()),
            other => panic!("unexpected 777 serializer id {other} at index {index}"),
        };
        entries.push((index, ser, val));
    }
    assert_eq!(r.remaining(), 0);
    (entity_id, entries)
}

#[test]
fn end_to_end_precedence_non_solid_blocks_and_entity_data_sanitization() {
    register_fallback_then_addon_mappers();

    let server_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let server_port = server_listener.local_addr().unwrap().port();

    let server_thread = thread::spawn(move || {
        let (mut sock, _) = server_listener.accept().unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

        // 1. Handshake (rewritten to 767)
        let (id, hs) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x00);
        let mut r = Reader::new(&hs);
        assert_eq!(r.varint(), 767);
        assert_eq!(r.string(), "127.0.0.1");
        assert_eq!(r.u16(), server_port);
        assert_eq!(r.varint(), 2);

        // 2. Login
        let (id, hello) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x00);
        let mut r = Reader::new(&hello);
        assert_eq!(r.string(), "IntegrationTest");

        let mut lf = Vec::new();
        lf.extend_from_slice(&[0x22; 16]);
        push_string(&mut lf, "IntegrationTest");
        push_varint(&mut lf, 0);
        lf.push(1); // strict_error_handling
        write_frame(&mut sock, 0x02, &lf).unwrap();

        let (id, _ack) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x03);

        // 3. Frozen registry snapshots (block, item, entity_type)
        write_frame(
            &mut sock,
            0x01,
            &encode_frozen_registry(
                "minecraft:block",
                &[
                    (1_060, "create:cogwheel"),
                    (1_061, "create:unclaimed_part"),
                    (1_062, "farmersdelight:wild_cabbages"),
                    (1_063, "pipez:item_pipe"),
                    (1_064, "mekanism:steel_casing"),
                    (1_065, "farmersdelight:cabbage_crate"),
                ],
            ),
        )
        .unwrap();
        write_frame(
            &mut sock,
            0x01,
            &encode_frozen_registry(
                "minecraft:item",
                &[
                    (2_000, "create:wrench"),
                    (2_001, "mekanism:ingot_osmium"),
                    (2_002, "mod_a:mythril_helmet"),
                    (2_003, "mod_a:mythril_chestplate"),
                    (2_004, "mod_a:mythril_leggings"),
                    (2_005, "mod_a:mythril_boots"),
                    (2_006, "mod_a:ruby_sword"),
                    (2_007, "mod_a:mystery_cube"),
                ],
            ),
        )
        .unwrap();
        write_frame(
            &mut sock,
            0x01,
            &encode_frozen_registry(
                "minecraft:entity_type",
                &[
                    (200, "create:contraption"),
                    (201, "mod_x:magic_projectile"),
                    (202, "alexsmobs:grizzly_bear"),
                    (203, "furniture:oak_chair"),
                    (204, "ships:oak_sailboat"),
                ],
            ),
        )
        .unwrap();

        // 4. Enter Play
        write_frame(&mut sock, 0x03, &[]).unwrap();
        let (id, _fin_ack) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x03);

        write_frame(&mut sock, S2C_767_LOGIN, &encode_login_767()).unwrap();

        // 5. Block updates (TODO #1 & #3)
        for (idx, state_id) in [
            (0i64, 26_684u32), // create:cogwheel -> addon
            (1, 26_685),       // create:unclaimed_part -> solid fallback
            (2, 26_686),       // farmersdelight:wild_cabbages -> non-solid fallback
            (3, 26_687),       // pipez:item_pipe -> non-solid fallback
            (4, 26_688),       // mekanism:steel_casing -> solid fallback
            (5, 26_689),       // farmersdelight:cabbage_crate -> solid fallback (exclusion)
            (6, VANILLA_767_DANDELION_STATE),
        ] {
            write_frame(
                &mut sock,
                S2C_767_BLOCK_UPDATE,
                &encode_block_update(idx, state_id),
            )
            .unwrap();
        }

        // 6. Item slots (addon precedence + category placeholders + generic fallback)
        for (slot, item_id) in [
            (0i16, 2_000i32),
            (1, 2_001),
            (2, 2_002),
            (3, 2_003),
            (4, 2_004),
            (5, 2_005),
            (6, 2_006),
            (7, 2_007),
        ] {
            write_frame(
                &mut sock,
                S2C_767_CONTAINER_SET_SLOT,
                &encode_set_slot(0, 1, slot, item_id),
            )
            .unwrap();
        }

        // 7. Entity 500: addon create:contraption (untouched metadata)
        write_frame(&mut sock, S2C_767_ADD_ENTITY, &encode_add_entity(500, 200)).unwrap();
        let mut meta_500 = Vec::new();
        push_varint(&mut meta_500, 500);
        meta_500.extend_from_slice(&[12, 1]);
        push_varint(&mut meta_500, 77);
        meta_500.push(0xFF);
        write_frame(&mut sock, S2C_767_SET_ENTITY_DATA, &meta_500).unwrap();

        // 8. Entity 501: fallback mod_x:magic_projectile (sanitized + marker/small flags)
        write_frame(&mut sock, S2C_767_ADD_ENTITY, &encode_add_entity(501, 201)).unwrap();
        let mut meta_501 = Vec::new();
        push_varint(&mut meta_501, 501);
        meta_501.extend_from_slice(&[0, 0, 0x20]); // invisible
        meta_501.extend_from_slice(&[2, 6, 1]); // optional component
        push_nbt_string(&mut meta_501, "Fireball");
        meta_501.extend_from_slice(&[6, 21, 0]); // pose (767 ser 21 -> 777 ser 20)
        meta_501.extend_from_slice(&[9, 3]); // health float -> dropped
        meta_501.extend_from_slice(&0.0f32.to_be_bytes());
        meta_501.extend_from_slice(&[15, 0, 0x04]); // modded slot 15 -> dropped
        meta_501.extend_from_slice(&[16, 1]); // modded slot 16 -> dropped
        push_varint(&mut meta_501, 99);
        meta_501.extend_from_slice(&[25, 42, 0xDE, 0xAD]); // custom serializer -> stops cleanly
        write_frame(&mut sock, S2C_767_SET_ENTITY_DATA, &meta_501).unwrap();

        // 9. Entity 502: fallback alexsmobs:grizzly_bear (sanitized, NO marker flags in auto mode)
        write_frame(&mut sock, S2C_767_ADD_ENTITY, &encode_add_entity(502, 202)).unwrap();
        let mut meta_502 = Vec::new();
        push_varint(&mut meta_502, 502);
        meta_502.extend_from_slice(&[0, 0, 0x00]);
        meta_502.extend_from_slice(&[5, 8, 1]); // no_gravity
        meta_502.extend_from_slice(&[15, 0, 0x04]); // modded slot 15 -> dropped
        meta_502.extend_from_slice(&[16, 9]); // rotations -> dropped
        meta_502.extend_from_slice(&[0u8; 12]);
        meta_502.push(0xFF);
        write_frame(&mut sock, S2C_767_SET_ENTITY_DATA, &meta_502).unwrap();

        // 10. Entity 503: vanilla zombie followed immediately by UPDATE_TAGS referencing modded entity 201
        write_frame(
            &mut sock,
            S2C_767_ADD_ENTITY,
            &encode_add_entity(503, VANILLA_767_ZOMBIE_ENTITY),
        )
        .unwrap();
        write_frame(&mut sock, S2C_767_UPDATE_TAGS, &encode_update_tags_entity(201)).unwrap();
        let mut meta_503 = Vec::new();
        push_varint(&mut meta_503, 503);
        meta_503.extend_from_slice(&[9, 3]);
        meta_503.extend_from_slice(&20.0f32.to_be_bytes());
        meta_503.extend_from_slice(&[16, 8, 1]);
        meta_503.push(0xFF);
        write_frame(&mut sock, S2C_767_SET_ENTITY_DATA, &meta_503).unwrap();

        // 11. Remove entity 501, then respawn ID 501 as vanilla zombie (must NOT be sanitized)
        write_frame(&mut sock, S2C_767_REMOVE_ENTITIES, &encode_remove_entities(&[501])).unwrap();
        write_frame(
            &mut sock,
            S2C_767_ADD_ENTITY,
            &encode_add_entity(501, VANILLA_767_ZOMBIE_ENTITY),
        )
        .unwrap();
        let mut meta_501_zombie = Vec::new();
        push_varint(&mut meta_501_zombie, 501);
        meta_501_zombie.extend_from_slice(&[9, 3]);
        meta_501_zombie.extend_from_slice(&20.0f32.to_be_bytes());
        meta_501_zombie.push(0xFF);
        write_frame(&mut sock, S2C_767_SET_ENTITY_DATA, &meta_501_zombie).unwrap();

        // 12. Entity 504: fallback projectile receiving NO SET_ENTITY_DATA, followed by vanilla
        // zombie 505 and REMOVE_ENTITIES([504]). (Synthetic ArmorStand flags on ADD_ENTITY without
        // SET_ENTITY_DATA remain tracked under sunrise-neoforge-bridge#37.)
        write_frame(&mut sock, S2C_767_ADD_ENTITY, &encode_add_entity(504, 201)).unwrap();
        write_frame(
            &mut sock,
            S2C_767_ADD_ENTITY,
            &encode_add_entity(505, VANILLA_767_ZOMBIE_ENTITY),
        )
        .unwrap();
        let mut meta_505 = Vec::new();
        push_varint(&mut meta_505, 505);
        meta_505.extend_from_slice(&[9, 3]);
        meta_505.extend_from_slice(&18.0f32.to_be_bytes());
        meta_505.extend_from_slice(&[16, 8, 1]);
        meta_505.push(0xFF);
        write_frame(&mut sock, S2C_767_SET_ENTITY_DATA, &meta_505).unwrap();
        write_frame(&mut sock, S2C_767_REMOVE_ENTITIES, &encode_remove_entities(&[504])).unwrap();
        let mut meta_505_after = Vec::new();
        push_varint(&mut meta_505_after, 505);
        meta_505_after.extend_from_slice(&[9, 3]);
        meta_505_after.extend_from_slice(&16.0f32.to_be_bytes());
        meta_505_after.extend_from_slice(&[16, 8, 0]);
        meta_505_after.push(0xFF);
        write_frame(&mut sock, S2C_767_SET_ENTITY_DATA, &meta_505_after).unwrap();

        // 13. Rideable seat (506 -> MINECART), watercraft (507 -> OAK_BOAT), and second bear
        // (508 -> cached non-marker ArmorStand with zero synthetic SET_ENTITY_DATA).
        write_frame(&mut sock, S2C_767_ADD_ENTITY, &encode_add_entity(506, 203)).unwrap();
        write_frame(&mut sock, S2C_767_ADD_ENTITY, &encode_add_entity(507, 204)).unwrap();
        write_frame(&mut sock, S2C_767_ADD_ENTITY, &encode_add_entity(508, 202)).unwrap();

        // Keep socket alive until client reads all packets and sends keep-alive ack (0x18 in 777).
        let _ = read_frame(&mut sock);
    });

    let nf_addr = format!("nf://127.0.0.1:{server_port}");
    let proxy_addr = bridge::rewrite_join_address(&nf_addr);
    assert!(proxy_addr.starts_with("127.0.0.1:"));

    let mut client = TcpStream::connect(proxy_addr).unwrap();
    client.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

    // 1. Handshake (777 on Sunrise / 779 on Horizon)
    let mut hs = Vec::new();
    push_varint(&mut hs, CLIENT_PROTOCOL);
    push_string(&mut hs, "127.0.0.1");
    hs.extend_from_slice(&25565u16.to_be_bytes());
    push_varint(&mut hs, 2);
    write_frame(&mut client, 0x00, &hs).unwrap();

    // 2. Login
    let mut hello = Vec::new();
    push_string(&mut hello, "IntegrationTest");
    hello.extend_from_slice(&[0x22; 16]);
    write_frame(&mut client, 0x00, &hello).unwrap();

    let (id, lf) = read_frame(&mut client).unwrap();
    assert_eq!(id, 0x02);
    let mut r = Reader::new(&lf);
    assert_eq!(r.bytes(16), &[0x22; 16]);
    assert_eq!(r.string(), "IntegrationTest");
    assert_eq!(r.varint(), 0);
    assert_eq!(r.bytes(16), &[0u8; 16]);
    if TARGET.is_horizon_779() {
        assert_eq!(r.u8(), 0); // options (no compression)
    }
    assert_eq!(r.remaining(), 0);

    write_frame(&mut client, 0x03, &[]).unwrap();

    // 3. Proactive *:payloads and *:menu_extra Queries -> Offer -> Echo -> FinishConfiguration
    let (id, q_payload) = read_frame(&mut client).unwrap();
    assert_eq!(id, 0x01);
    assert_eq!(Reader::new(&q_payload).string(), TARGET.payloads_channel());
    let (id, mq_payload) = read_frame(&mut client).unwrap();
    assert_eq!(id, 0x01);
    assert_eq!(Reader::new(&mq_payload).string(), TARGET.menu_extra_channel());
    let mut offer = Vec::new();
    push_string(&mut offer, TARGET.payloads_channel());
    offer.extend_from_slice(&[0x01, 0x01, 0x00]);
    write_frame(&mut client, 0x02, &offer).unwrap();

    let (id, _o) = read_frame(&mut client).unwrap();
    assert_eq!(id, 0x01);
    let (id, _fin) = read_frame(&mut client).unwrap();
    assert_eq!(id, 0x03);
    write_frame(&mut client, 0x03, &[]).unwrap();

    // 4. LOGIN
    let (id, _login) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_LOGIN);

    // 5. Assert Block Updates
    for (expected_pos, expected_state, label) in [
        (0i64, ADDON_COGWHEEL_STATE_ID as i32, "create:cogwheel"),
        (
            1,
            DEFAULT_PLACEHOLDER_BLOCK_STATE_ID as i32,
            "create:unclaimed_part",
        ),
        (
            2,
            DEFAULT_NON_SOLID_PLACEHOLDER_BLOCK_STATE_ID as i32,
            "farmersdelight:wild_cabbages",
        ),
        (
            3,
            DEFAULT_NON_SOLID_PLACEHOLDER_BLOCK_STATE_ID as i32,
            "pipez:item_pipe",
        ),
        (
            4,
            DEFAULT_PLACEHOLDER_BLOCK_STATE_ID as i32,
            "mekanism:steel_casing",
        ),
        (
            5,
            DEFAULT_PLACEHOLDER_BLOCK_STATE_ID as i32,
            "farmersdelight:cabbage_crate",
        ),
        (6, VANILLA_TARGET_DANDELION_STATE as i32, "minecraft:dandelion"),
    ] {
        let (id, p) = read_frame(&mut client).unwrap();
        assert_eq!(id, S2C_TARGET_BLOCK_UPDATE, "packet mismatch for {label}");
        let (pos, state) = decode_block_update_777(&p);
        assert_eq!(pos, expected_pos, "pos mismatch for {label}");
        assert_eq!(state, expected_state, "state mismatch for {label}");
    }

    // 6. Assert Item Slots (mapped ID, preserved display name + lore, and armor EQUIPPABLE)
    for (expected_item, label, expected_name, is_fallback, is_armor) in [
        (ADDON_WRENCH_ITEM_ID, "create:wrench", None, false, false),
        (
            DEFAULT_INGOT_PLACEHOLDER_ITEM_ID,
            "mekanism:ingot_osmium",
            Some("Ingot Osmium"),
            true,
            false,
        ),
        (
            DEFAULT_HELMET_PLACEHOLDER_ITEM_ID,
            "mod_a:mythril_helmet",
            Some("Mythril Helmet"),
            true,
            true,
        ),
        (
            DEFAULT_CHESTPLATE_PLACEHOLDER_ITEM_ID,
            "mod_a:mythril_chestplate",
            Some("Mythril Chestplate"),
            true,
            true,
        ),
        (
            DEFAULT_LEGGINGS_PLACEHOLDER_ITEM_ID,
            "mod_a:mythril_leggings",
            Some("Mythril Leggings"),
            true,
            true,
        ),
        (
            DEFAULT_BOOTS_PLACEHOLDER_ITEM_ID,
            "mod_a:mythril_boots",
            Some("Mythril Boots"),
            true,
            true,
        ),
        (
            DEFAULT_SWORD_PLACEHOLDER_ITEM_ID,
            "mod_a:ruby_sword",
            Some("Ruby Sword"),
            true,
            false,
        ),
        (
            DEFAULT_PLACEHOLDER_ITEM_ID,
            "mod_a:mystery_cube",
            Some("Mystery Cube"),
            true,
            false,
        ),
    ] {
        let (id, p) = read_frame(&mut client).unwrap();
        assert_eq!(id, S2C_TARGET_CONTAINER_SET_SLOT, "packet mismatch for {label}");
        let (item_id, added_components, comp_bytes) = decode_set_slot_777(&p);
        assert_eq!(item_id, expected_item, "item mismatch for {label}");
        if is_fallback {
            let expected_min_components = if is_armor { 3 } else { 2 };
            assert!(
                added_components >= expected_min_components,
                "expected >= {expected_min_components} components for {label}, got {added_components}"
            );
            assert!(
                contains_subslice(&comp_bytes, label.as_bytes()),
                "expected original id lore for {label}"
            );
            if let Some(name) = expected_name {
                assert!(
                    contains_subslice(&comp_bytes, name.as_bytes()),
                    "expected humanized item name '{name}' for {label}"
                );
            }
        } else {
            assert_eq!(added_components, 0, "addon item {label} should not get fallback components");
        }
    }

    let expected_marker_flags =
        ARMOR_STAND_FLAG_SMALL | ARMOR_STAND_FLAG_NO_BASE_PLATE | ARMOR_STAND_FLAG_MARKER;

    // 7. Assert Entity 500 (addon create:contraption: first modded spawn probes and drops synthetic entry)
    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_ADD_ENTITY);
    assert_eq!(decode_add_entity_777(&p), (500, ADDON_CONTRAPTION_ENTITY_ID));

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_SET_ENTITY_DATA);
    assert_eq!(decode_set_entity_data_777(&p), (500, vec![]));

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_SET_ENTITY_DATA);
    assert_eq!(
        decode_set_entity_data_777(&p),
        (500, vec![(12, 1, MetaValue::Int(77))])
    );

    // 8. Assert Entity 501 (fallback projectile -> immediate spawn-time ArmorStand flags + sanitized server data)
    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_ADD_ENTITY);
    assert_eq!(
        decode_add_entity_777(&p),
        (501, DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID)
    );

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_SET_ENTITY_DATA);
    assert_eq!(
        decode_set_entity_data_777(&p),
        (501, vec![(15, 0, MetaValue::Byte(expected_marker_flags))])
    );

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_SET_ENTITY_DATA);
    assert_eq!(
        decode_set_entity_data_777(&p),
        (
            501,
            vec![
                (0, 0, MetaValue::Byte(0x20)),
                (2, 6, MetaValue::OptText(Some("Fireball".to_owned()))),
                (6, 20, MetaValue::Pose(0)),
                (15, 0, MetaValue::Byte(expected_marker_flags)),
            ]
        )
    );

    // 9. Assert Entity 502 (fallback bear -> first spawn caches None, sanitized server data has NO index 15)
    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_ADD_ENTITY);
    assert_eq!(
        decode_add_entity_777(&p),
        (502, DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID)
    );

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_SET_ENTITY_DATA);
    assert_eq!(decode_set_entity_data_777(&p), (502, vec![]));

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_SET_ENTITY_DATA);
    assert_eq!(
        decode_set_entity_data_777(&p),
        (
            502,
            vec![(0, 0, MetaValue::Byte(0x00)), (5, 8, MetaValue::Bool(true))]
        )
    );

    // 10. Assert Entity 503 (vanilla zombie unaffected by UPDATE_TAGS referencing modded entity)
    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_ADD_ENTITY);
    assert_eq!(decode_add_entity_777(&p), (503, VANILLA_TARGET_ZOMBIE_ENTITY));

    let (id, _tags) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_UPDATE_TAGS);

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_SET_ENTITY_DATA);
    assert_eq!(
        decode_set_entity_data_777(&p),
        (
            503,
            vec![
                (9, 3, MetaValue::Float(20.0)),
                (16, 8, MetaValue::Bool(true))
            ]
        )
    );

    // 11. Assert Entity 501 removed and respawned as vanilla zombie
    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_REMOVE_ENTITIES);
    assert_eq!(decode_remove_entities_777(&p), vec![501]);

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_ADD_ENTITY);
    assert_eq!(decode_add_entity_777(&p), (501, VANILLA_TARGET_ZOMBIE_ENTITY));

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_SET_ENTITY_DATA);
    assert_eq!(
        decode_set_entity_data_777(&p),
        (501, vec![(9, 3, MetaValue::Float(20.0))])
    );

    // 12. Assert Entity 504 (fallback projectile with NO server SET_ENTITY_DATA) STILL receives
    // spawn-time ArmorStand.DATA_CLIENT_FLAGS immediately and does not affect zombie 505.
    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_ADD_ENTITY);
    assert_eq!(
        decode_add_entity_777(&p),
        (504, DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID)
    );

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_SET_ENTITY_DATA);
    assert_eq!(
        decode_set_entity_data_777(&p),
        (504, vec![(15, 0, MetaValue::Byte(expected_marker_flags))])
    );

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_ADD_ENTITY);
    assert_eq!(decode_add_entity_777(&p), (505, VANILLA_TARGET_ZOMBIE_ENTITY));

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_SET_ENTITY_DATA);
    assert_eq!(
        decode_set_entity_data_777(&p),
        (
            505,
            vec![
                (9, 3, MetaValue::Float(18.0)),
                (16, 8, MetaValue::Bool(true))
            ]
        )
    );

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_REMOVE_ENTITIES);
    assert_eq!(decode_remove_entities_777(&p), vec![504]);

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_SET_ENTITY_DATA);
    assert_eq!(
        decode_set_entity_data_777(&p),
        (
            505,
            vec![
                (9, 3, MetaValue::Float(16.0)),
                (16, 8, MetaValue::Bool(false))
            ]
        )
    );

    // 13. Assert rideable seat (506 -> MINECART), watercraft (507 -> OAK_BOAT), and second bear
    // (508 -> cached PassThrough with zero synthetic SET_ENTITY_DATA).
    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_ADD_ENTITY);
    assert_eq!(decode_add_entity_777(&p), (506, DEFAULT_RIDEABLE_ENTITY_TYPE_ID));
    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_SET_ENTITY_DATA);
    assert_eq!(decode_set_entity_data_777(&p), (506, vec![]));

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_ADD_ENTITY);
    assert_eq!(decode_add_entity_777(&p), (507, DEFAULT_WATERCRAFT_ENTITY_TYPE_ID));
    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_SET_ENTITY_DATA);
    assert_eq!(decode_set_entity_data_777(&p), (507, vec![]));

    let (id, p) = read_frame(&mut client).unwrap();
    assert_eq!(id, S2C_TARGET_ADD_ENTITY);
    assert_eq!(decode_add_entity_777(&p), (508, DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID));

    // Signal server to exit cleanly.
    drop(client);
    server_thread.join().unwrap();
}

fn encode_login_custom_query(transaction_id: i32, channel: &str, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    push_varint(&mut out, transaction_id);
    push_string(&mut out, channel);
    out.extend_from_slice(data);
    out
}

fn decode_login_custom_query_answer(payload: &[u8]) -> (i32, bool, Vec<u8>) {
    let mut r = Reader::new(payload);
    let tx_id = r.varint();
    let understood = r.bool();
    let rest = r.bytes(r.remaining()).to_vec();
    (tx_id, understood, rest)
}

#[test]
fn end_to_end_automodpack_v5_login_and_configuration_bypass() {
    register_fallback_then_addon_mappers();

    let server_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let server_port = server_listener.local_addr().unwrap().port();

    let server_thread = thread::spawn(move || {
        let (mut sock, _) = server_listener.accept().unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

        // 1. Handshake + Login Hello
        let (id, _) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x00);
        let (id, _) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x00);

        // 2. AutoModpack v5 Login CUSTOM_QUERY (automodpack:connect, queryId = -102)
        let mut connect_json = Vec::new();
        push_string(&mut connect_json, r#"{"probe":false,"packName":"Modpack"}"#);
        write_frame(
            &mut sock,
            0x04,
            &encode_login_custom_query(-102, crate::automodpack::CHANNEL_CONNECT, &connect_json),
        )
        .unwrap();

        let (id, ans) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x02);
        assert_eq!(
            decode_login_custom_query_answer(&ans),
            (-102, true, vec![crate::automodpack::JOIN_OUTCOME_CONTINUE])
        );

        // 3. Unhandled Login CUSTOM_QUERY still defaults to understood = false
        write_frame(
            &mut sock,
            0x04,
            &encode_login_custom_query(7, "unknown:query", &[1, 2, 3]),
        )
        .unwrap();

        let (id, ans) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x02);
        assert_eq!(decode_login_custom_query_answer(&ans), (7, false, Vec::new()));

        // 4. Login Finished -> Configuration
        let mut lf = Vec::new();
        lf.extend_from_slice(&[0x33; 16]);
        push_string(&mut lf, "AutoModpackV5");
        push_varint(&mut lf, 0);
        lf.push(1);
        write_frame(&mut sock, 0x02, &lf).unwrap();

        let (id, _) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x03);

        // 5. AutoModpack v5 Configuration sync payload (automodpack:connect)
        let mut cfg_payload = Vec::new();
        push_string(&mut cfg_payload, crate::automodpack::CHANNEL_CONNECT);
        cfg_payload.extend_from_slice(&connect_json);
        write_frame(&mut sock, 0x01, &cfg_payload).unwrap();

        let (id, reply_frame) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x02);
        let mut rr = Reader::new(&reply_frame);
        assert_eq!(rr.string(), crate::automodpack::CHANNEL_CONNECT);
        assert_eq!(
            rr.bytes(rr.remaining()),
            &[crate::automodpack::JOIN_OUTCOME_CONTINUE]
        );

        // 6. Finish Configuration
        write_frame(&mut sock, 0x03, &[]).unwrap();
        let (id, _) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x03);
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
    push_string(&mut hello, "AutoModpackV5");
    hello.extend_from_slice(&[0x33; 16]);
    write_frame(&mut client, 0x00, &hello).unwrap();

    let (id, _lf) = read_frame(&mut client).unwrap();
    assert_eq!(id, 0x02);
    write_frame(&mut client, 0x03, &[]).unwrap();

    // Proactive *:payloads and *:menu_extra queries + FinishConfiguration
    let (id, _) = read_frame(&mut client).unwrap();
    assert_eq!(id, 0x01);
    let (id, _) = read_frame(&mut client).unwrap();
    assert_eq!(id, 0x01);
    let mut offer = Vec::new();
    push_string(&mut offer, TARGET.payloads_channel());
    offer.extend_from_slice(&[0x01, 0x01, 0x00]);
    write_frame(&mut client, 0x02, &offer).unwrap();

    let (id, _) = read_frame(&mut client).unwrap();
    assert_eq!(id, 0x01);
    let (id, _) = read_frame(&mut client).unwrap();
    assert_eq!(id, 0x03);
    write_frame(&mut client, 0x03, &[]).unwrap();

    drop(client);
    server_thread.join().unwrap();
}

#[test]
fn end_to_end_automodpack_v4_login_handshake_and_data_bypass() {
    register_fallback_then_addon_mappers();

    let server_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let server_port = server_listener.local_addr().unwrap().port();

    let server_thread = thread::spawn(move || {
        let (mut sock, _) = server_listener.accept().unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

        let (id, _) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x00);
        let (id, _) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x00);

        // 1. AutoModpack v4 Login handshake (automodpack:handshake, queryId = -100)
        let mut hs_json = Vec::new();
        push_string(
            &mut hs_json,
            r#"{"loaders":["neoforge"],"amVersion":"4.0.0","mcVersion":"1.21.1"}"#,
        );
        write_frame(
            &mut sock,
            0x04,
            &encode_login_custom_query(-100, crate::automodpack::CHANNEL_HANDSHAKE, &hs_json),
        )
        .unwrap();

        let (id, ans) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x02);
        assert_eq!(decode_login_custom_query_answer(&ans), (-100, true, hs_json));

        // 2. AutoModpack v4 Login data (automodpack:data, queryId = -101)
        let mut data_json = Vec::new();
        push_string(&mut data_json, r#"{"link":"https://example.invalid/pack"}"#);
        write_frame(
            &mut sock,
            0x04,
            &encode_login_custom_query(-101, crate::automodpack::CHANNEL_DATA, &data_json),
        )
        .unwrap();

        let (id, ans) = read_frame(&mut sock).unwrap();
        assert_eq!(id, 0x02);
        let mut expected_false = Vec::new();
        push_string(&mut expected_false, "false");
        assert_eq!(
            decode_login_custom_query_answer(&ans),
            (-101, true, expected_false)
        );

        // 3. Login Finished
        let mut lf = Vec::new();
        lf.extend_from_slice(&[0x44; 16]);
        push_string(&mut lf, "AutoModpackV4");
        push_varint(&mut lf, 0);
        lf.push(1);
        write_frame(&mut sock, 0x02, &lf).unwrap();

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
    push_string(&mut hello, "AutoModpackV4");
    hello.extend_from_slice(&[0x44; 16]);
    write_frame(&mut client, 0x00, &hello).unwrap();

    let (id, _lf) = read_frame(&mut client).unwrap();
    assert_eq!(id, 0x02);

    drop(client);
    server_thread.join().unwrap();
}
