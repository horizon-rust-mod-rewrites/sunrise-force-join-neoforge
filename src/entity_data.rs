//! Fallback entity tracking and NeoForge `1.21.1` (`767`) `SET_ENTITY_DATA` sanitization.
//!
//! When `sunrise_neoforge_bridge` falls back to `sunrise-force-join-neoforge`'s entity
//! mapper (typically mapping an unknown modded entity to `minecraft:armor_stand`), any
//! subsequent `SET_ENTITY_DATA` (`0x58`) packet from the server may contain modded entity
//! metadata indices or serializers that collide with `ArmorStand` slots (`15..=21`) or
//! carry incompatible wire types.
//!
//! [`FallbackEntityTracker`] correlates the clientbound `ADD_ENTITY` (`0x01`) filter with
//! the immediate fallback entity mapper invocation on the same S2C connection thread. For
//! fallback-remapped entities, [`sanitize_fallback_entity_data_767`] keeps only safe base
//! `Entity` metadata (`0..=7`), strips everything else (including modded indices `>= 8`),
//! stops cleanly on unknown/unsized serializers, and optionally injects
//! `ArmorStand.DATA_CLIENT_FLAGS` (`index 15`, `BYTE`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;

use sunrise_neoforge_bridge::api::SessionInfo;

use crate::fallback::{DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID, FallbackPolicy};

/// NeoForge `1.21.1` (protocol `767`) Clientbound Play packet IDs watched by the tracker.
pub const S2C_767_ADD_ENTITY: i32 = 0x01;
pub const S2C_767_LOGIN: i32 = 0x2B;
pub const S2C_767_REMOVE_ENTITIES: i32 = 0x42;
pub const S2C_767_RESPAWN: i32 = 0x47;
pub const S2C_767_SET_ENTITY_DATA: i32 = 0x58;
pub const S2C_767_START_CONFIGURATION: i32 = 0x69;
pub const S2C_767_UPDATE_TAGS: i32 = 0x78;

/// Sentinel terminating `SynchedEntityData` entry lists.
const END_OF_DATA: u8 = 0xFF;
/// `ArmorStand.DATA_CLIENT_FLAGS` index in both `767` and `777`.
const ARMOR_STAND_DATA_CLIENT_FLAGS_INDEX: u8 = 15;
/// Maximum NBT recursion depth accepted when skipping embedded components/tags.
const MAX_NBT_DEPTH: usize = 64;
/// Maximum NBT array/list element count accepted when skipping embedded components/tags.
const MAX_NBT_COLLECTION_LEN: usize = 262_144;

/// `EntityDataSerializers` IDs in protocol `767` (`1.21.1`).
#[allow(dead_code)]
mod ser_767 {
    pub const BYTE: i32 = 0;
    pub const INT: i32 = 1;
    pub const LONG: i32 = 2;
    pub const FLOAT: i32 = 3;
    pub const STRING: i32 = 4;
    pub const COMPONENT: i32 = 5;
    pub const OPTIONAL_COMPONENT: i32 = 6;
    pub const ITEM_STACK: i32 = 7;
    pub const BOOLEAN: i32 = 8;
    pub const ROTATIONS: i32 = 9;
    pub const BLOCK_POS: i32 = 10;
    pub const OPTIONAL_BLOCK_POS: i32 = 11;
    pub const DIRECTION: i32 = 12;
    pub const OPTIONAL_UUID: i32 = 13;
    pub const BLOCK_STATE: i32 = 14;
    pub const OPTIONAL_BLOCK_STATE: i32 = 15;
    pub const COMPOUND_TAG: i32 = 16;
    pub const PARTICLE: i32 = 17;
    pub const PARTICLES: i32 = 18;
    pub const VILLAGER_DATA: i32 = 19;
    pub const OPTIONAL_UNSIGNED_INT: i32 = 20;
    pub const POSE: i32 = 21;
    pub const CAT_VARIANT: i32 = 22;
    pub const WOLF_VARIANT: i32 = 23;
    pub const FROG_VARIANT: i32 = 24;
    pub const OPTIONAL_GLOBAL_POS: i32 = 25;
    pub const PAINTING_VARIANT: i32 = 26;
    pub const SNIFFER_STATE: i32 = 27;
    pub const ARMADILLO_STATE: i32 = 28;
    pub const VECTOR3: i32 = 29;
    pub const QUATERNION: i32 = 30;
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SessionKey {
    server_address: String,
    player_name: String,
    player_uuid: [u8; 16],
}

impl SessionKey {
    fn from_session(session: &SessionInfo) -> Self {
        Self {
            server_address: session.server_address.clone(),
            player_name: session.player_name.clone(),
            player_uuid: session.player_uuid,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TrackedFallbackEntity {
    resource_id: String,
    mapped_type_id: i32,
}

thread_local! {
    static PENDING_ADD_ENTITY: RefCell<Option<(SessionKey, i32)>> = const { RefCell::new(None) };
}

/// Tracks entities whose `ADD_ENTITY` (`0x01`) packet fell through to the fallback entity
/// mapper so their `SET_ENTITY_DATA` (`0x58`) packets can be safely sanitized.
#[derive(Debug, Default)]
pub struct FallbackEntityTracker {
    sessions: Mutex<HashMap<SessionKey, HashMap<i32, TrackedFallbackEntity>>>,
}

impl FallbackEntityTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear any pending `ADD_ENTITY` correlation on the current thread.
    ///
    /// Invoked on non-spawn packets (e.g. `UPDATE_TAGS`, `START_CONFIGURATION`) so a
    /// fallback entity lookup triggered outside `ADD_ENTITY` can never attach to a
    /// stale vanilla or addon entity ID.
    pub fn clear_pending() {
        PENDING_ADD_ENTITY.with(|slot| {
            slot.borrow_mut().take();
        });
    }

    /// Record the entity ID from a clientbound `ADD_ENTITY` (`0x01`) packet before the
    /// bridge invokes entity mappers for it.
    pub fn on_add_entity(&self, session: &SessionInfo, payload: &[u8]) {
        Self::clear_pending();
        let mut r = SliceReader::new(payload);
        let Ok(entity_id) = r.varint() else {
            return;
        };
        let key = SessionKey::from_session(session);
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entities) = guard.get_mut(&key) {
            entities.remove(&entity_id);
        }
        drop(guard);
        PENDING_ADD_ENTITY.with(|slot| {
            *slot.borrow_mut() = Some((key, entity_id));
        });
    }

    /// Correlate a fallback entity mapper invocation with the pending `ADD_ENTITY` spawn
    /// on the current thread.
    pub fn on_fallback_entity_mapped(&self, resource_id: &str, mapped_type_id: i32) {
        let pending = PENDING_ADD_ENTITY.with(|slot| slot.borrow_mut().take());
        let Some((key, entity_id)) = pending else {
            return;
        };
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard.entry(key).or_default().insert(
            entity_id,
            TrackedFallbackEntity {
                resource_id: resource_id.to_owned(),
                mapped_type_id,
            },
        );
    }

    /// Drop tracked fallback entries for despawned entities from `REMOVE_ENTITIES` (`0x42`).
    pub fn on_remove_entities(&self, session: &SessionInfo, payload: &[u8]) {
        Self::clear_pending();
        let mut r = SliceReader::new(payload);
        let Ok(raw_count) = r.varint() else {
            return;
        };
        if raw_count < 0 {
            return;
        }
        let count = (raw_count as usize).min(r.remaining());
        let key = SessionKey::from_session(session);
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let Some(entities) = guard.get_mut(&key) else {
            return;
        };
        for _ in 0..count {
            let Ok(entity_id) = r.varint() else {
                break;
            };
            entities.remove(&entity_id);
        }
    }

    /// Clear all tracked fallback entities for a session (`LOGIN`, `RESPAWN`, disconnect).
    pub fn clear_session(&self, session: &SessionInfo) {
        Self::clear_pending();
        let key = SessionKey::from_session(session);
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(&key);
    }

    /// Sanitize a clientbound `SET_ENTITY_DATA` (`0x58`) packet when its entity ID was
    /// spawned through the fallback entity mapper. Returns `None` to leave vanilla and
    /// namespace-addon entities untouched.
    pub fn filter_set_entity_data(
        &self,
        session: &SessionInfo,
        payload: &[u8],
        policy: &FallbackPolicy,
    ) -> Option<Vec<u8>> {
        Self::clear_pending();
        let mut r = SliceReader::new(payload);
        let entity_id = r.varint().ok()?;
        let key = SessionKey::from_session(session);
        let tracked = {
            let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            guard.get(&key)?.get(&entity_id)?.clone()
        };
        let armor_stand_flags = (tracked.mapped_type_id == DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID)
            .then(|| policy.armor_stand_client_flags(&tracked.resource_id))
            .flatten();
        Some(sanitize_fallback_entity_data_767(payload, armor_stand_flags))
    }
}

/// Sanitize a `767` `ClientboundSetEntityDataPacket` payload for a fallback-remapped entity.
///
/// Preserves only base `Entity` metadata (`0..=7`) with matching wire serializers, drops
/// everything else (including modded slots `>= 8` and mismatched base types), stops cleanly
/// on unknown/unsized serializers, optionally appends `ArmorStand.DATA_CLIENT_FLAGS` (`15`,
/// `BYTE`), and always terminates with `0xFF`.
pub fn sanitize_fallback_entity_data_767(payload: &[u8], armor_stand_flags: Option<u8>) -> Vec<u8> {
    let mut r = SliceReader::new(payload);
    if r.varint().is_err() {
        return payload.to_vec();
    }
    let id_end = r.pos();

    let mut out = Vec::with_capacity(payload.len().min(256) + 8);
    out.extend_from_slice(&payload[..id_end]);

    loop {
        let entry_start = r.pos();
        let Ok(index) = r.u8() else {
            break;
        };
        if index == END_OF_DATA {
            break;
        }
        let Ok(serializer) = r.varint() else {
            break;
        };
        if skip_value_767(&mut r, serializer).is_err() {
            // Stop cleanly on unknown/unsized/truncated serializer while keeping earlier valid entries.
            break;
        }
        if is_safe_base_entity_entry(index, serializer) {
            out.extend_from_slice(&payload[entry_start..r.pos()]);
        }
    }

    if let Some(flags) = armor_stand_flags {
        out.push(ARMOR_STAND_DATA_CLIENT_FLAGS_INDEX);
        out.push(ser_767::BYTE as u8);
        out.push(flags);
    }

    out.push(END_OF_DATA);
    out
}

fn is_safe_base_entity_entry(index: u8, serializer: i32) -> bool {
    matches!(
        (index, serializer),
        (0, ser_767::BYTE)
            | (1, ser_767::INT)
            | (2, ser_767::OPTIONAL_COMPONENT | ser_767::COMPONENT)
            | (3, ser_767::BOOLEAN)
            | (4, ser_767::BOOLEAN)
            | (5, ser_767::BOOLEAN)
            | (6, ser_767::POSE)
            | (7, ser_767::INT)
    )
}

fn skip_value_767(r: &mut SliceReader<'_>, serializer: i32) -> Result<(), ()> {
    match serializer {
        ser_767::BYTE | ser_767::BOOLEAN => r.skip(1),
        ser_767::INT
        | ser_767::DIRECTION
        | ser_767::BLOCK_STATE
        | ser_767::OPTIONAL_BLOCK_STATE
        | ser_767::OPTIONAL_UNSIGNED_INT
        | ser_767::POSE
        | ser_767::CAT_VARIANT
        | ser_767::FROG_VARIANT
        | ser_767::SNIFFER_STATE
        | ser_767::ARMADILLO_STATE => r.varint().map(|_| ()),
        ser_767::LONG => r.skip_varlong(),
        ser_767::FLOAT => r.skip(4),
        ser_767::STRING => r.skip_string(),
        ser_767::COMPONENT | ser_767::COMPOUND_TAG => skip_nbt_value(r),
        ser_767::OPTIONAL_COMPONENT => {
            if r.bool()? {
                skip_nbt_value(r)
            } else {
                Ok(())
            }
        }
        ser_767::ITEM_STACK => {
            let count = r.varint()?;
            if count == 0 {
                Ok(())
            } else {
                // Non-empty ItemStacks contain version-specific component patches and never appear in 0..=7.
                Err(())
            }
        }
        ser_767::ROTATIONS | ser_767::VECTOR3 => r.skip(12),
        ser_767::BLOCK_POS => r.skip(8),
        ser_767::OPTIONAL_BLOCK_POS => {
            if r.bool()? {
                r.skip(8)
            } else {
                Ok(())
            }
        }
        ser_767::OPTIONAL_UUID => {
            if r.bool()? {
                r.skip(16)
            } else {
                Ok(())
            }
        }
        ser_767::PARTICLE | ser_767::PARTICLES => Err(()),
        ser_767::VILLAGER_DATA => {
            r.varint()?;
            r.varint()?;
            r.varint()?;
            Ok(())
        }
        ser_767::WOLF_VARIANT => {
            let holder = r.varint()?;
            if holder < 0 {
                return Err(());
            }
            if holder == 0 {
                r.skip_string()?;
                r.skip_string()?;
                r.skip_string()?;
                let count_plus_one = r.varint()?;
                if count_plus_one < 0 {
                    return Err(());
                }
                if count_plus_one == 0 {
                    r.skip_string()?;
                } else {
                    let count = (count_plus_one - 1) as usize;
                    if count > r.remaining() {
                        return Err(());
                    }
                    for _ in 0..count {
                        r.varint()?;
                    }
                }
            }
            Ok(())
        }
        ser_767::OPTIONAL_GLOBAL_POS => {
            if r.bool()? {
                r.skip_string()?;
                r.skip(8)?;
            }
            Ok(())
        }
        ser_767::PAINTING_VARIANT => {
            let holder = r.varint()?;
            if holder < 0 {
                return Err(());
            }
            if holder == 0 {
                r.varint()?;
                r.varint()?;
                r.skip_string()?;
            }
            Ok(())
        }
        ser_767::QUATERNION => r.skip(16),
        _ => Err(()),
    }
}

fn skip_nbt_value(r: &mut SliceReader<'_>) -> Result<(), ()> {
    let tag = r.u8()?;
    if tag == 0 {
        return Ok(());
    }
    skip_nbt_payload(r, tag, 0)
}

fn skip_nbt_string(r: &mut SliceReader<'_>) -> Result<(), ()> {
    let len = r.u16_be()? as usize;
    r.skip(len)
}

fn skip_nbt_payload(r: &mut SliceReader<'_>, tag: u8, depth: usize) -> Result<(), ()> {
    if depth > MAX_NBT_DEPTH {
        return Err(());
    }
    match tag {
        0 => Ok(()),
        1 => r.skip(1),
        2 => r.skip(2),
        3 | 5 => r.skip(4),
        4 | 6 => r.skip(8),
        7 => {
            let len = r.i32_be()?;
            if len < 0 || len as usize > r.remaining() {
                return Err(());
            }
            r.skip(len as usize)
        }
        8 => skip_nbt_string(r),
        9 => {
            let elem = r.u8()?;
            let len = r.i32_be()?;
            if len <= 0 {
                return Ok(());
            }
            let count = len as usize;
            if count > MAX_NBT_COLLECTION_LEN {
                return Err(());
            }
            if elem != 0 && count > r.remaining() {
                return Err(());
            }
            for _ in 0..count {
                skip_nbt_payload(r, elem, depth + 1)?;
            }
            Ok(())
        }
        10 => loop {
            let child = r.u8()?;
            if child == 0 {
                break Ok(());
            }
            skip_nbt_string(r)?;
            skip_nbt_payload(r, child, depth + 1)?;
        },
        11 => {
            let len = r.i32_be()?;
            if len < 0 {
                return Err(());
            }
            let bytes = (len as usize).checked_mul(4).ok_or(())?;
            if bytes > r.remaining() {
                return Err(());
            }
            r.skip(bytes)
        }
        12 => {
            let len = r.i32_be()?;
            if len < 0 {
                return Err(());
            }
            let bytes = (len as usize).checked_mul(8).ok_or(())?;
            if bytes > r.remaining() {
                return Err(());
            }
            r.skip(bytes)
        }
        _ => Err(()),
    }
}

struct SliceReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> SliceReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn pos(&self) -> usize {
        self.pos
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn skip(&mut self, n: usize) -> Result<(), ()> {
        let next = self.pos.checked_add(n).ok_or(())?;
        if next > self.data.len() {
            return Err(());
        }
        self.pos = next;
        Ok(())
    }

    fn u8(&mut self) -> Result<u8, ()> {
        let &b = self.data.get(self.pos).ok_or(())?;
        self.pos += 1;
        Ok(b)
    }

    fn bool(&mut self) -> Result<bool, ()> {
        Ok(self.u8()? != 0)
    }

    fn u16_be(&mut self) -> Result<u16, ()> {
        if self.remaining() < 2 {
            return Err(());
        }
        let val = u16::from_be_bytes([self.data[self.pos], self.data[self.pos + 1]]);
        self.pos += 2;
        Ok(val)
    }

    fn i32_be(&mut self) -> Result<i32, ()> {
        if self.remaining() < 4 {
            return Err(());
        }
        let val = i32::from_be_bytes([
            self.data[self.pos],
            self.data[self.pos + 1],
            self.data[self.pos + 2],
            self.data[self.pos + 3],
        ]);
        self.pos += 4;
        Ok(val)
    }

    fn varint(&mut self) -> Result<i32, ()> {
        let mut result = 0u32;
        let mut shift = 0u32;
        loop {
            let byte = self.u8()?;
            result |= u32::from(byte & 0x7F) << shift;
            if (byte & 0x80) == 0 {
                return Ok(result as i32);
            }
            shift += 7;
            if shift >= 35 {
                return Err(());
            }
        }
    }

    fn skip_varlong(&mut self) -> Result<(), ()> {
        let mut shift = 0u32;
        loop {
            let byte = self.u8()?;
            if (byte & 0x80) == 0 {
                return Ok(());
            }
            shift += 7;
            if shift >= 70 {
                return Err(());
            }
        }
    }

    fn skip_string(&mut self) -> Result<(), ()> {
        let len = self.varint()?;
        if len < 0 || len as usize > self.remaining() {
            return Err(());
        }
        self.skip(len as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ModConfig;
    use crate::fallback::{
        ARMOR_STAND_FLAG_MARKER, ARMOR_STAND_FLAG_NO_BASE_PLATE, ARMOR_STAND_FLAG_SMALL,
    };

    fn push_varint(buf: &mut Vec<u8>, v: i32) {
        let mut u = v as u32;
        loop {
            let mut b = (u & 0x7F) as u8;
            u >>= 7;
            if u != 0 {
                b |= 0x80;
            }
            buf.push(b);
            if u == 0 {
                break;
            }
        }
    }

    fn push_string(buf: &mut Vec<u8>, s: &str) {
        push_varint(buf, s.len() as i32);
        buf.extend_from_slice(s.as_bytes());
    }

    fn push_nbt_string(buf: &mut Vec<u8>, s: &str) {
        buf.push(8);
        buf.extend_from_slice(&(s.len() as u16).to_be_bytes());
        buf.extend_from_slice(s.as_bytes());
    }

    fn parse_entries(payload: &[u8]) -> (i32, Vec<(u8, i32, Vec<u8>)>) {
        let mut r = SliceReader::new(payload);
        let entity_id = r.varint().unwrap();
        let mut entries = Vec::new();
        loop {
            let idx = r.u8().unwrap();
            if idx == END_OF_DATA {
                break;
            }
            let ser = r.varint().unwrap();
            let start = r.pos();
            skip_value_767(&mut r, ser).unwrap();
            entries.push((idx, ser, payload[start..r.pos()].to_vec()));
        }
        assert_eq!(r.remaining(), 0);
        (entity_id, entries)
    }

    #[test]
    fn keeps_safe_base_entries_and_strips_modded_and_mismatched_entries() {
        let mut payload = Vec::new();
        push_varint(&mut payload, 42);

        // Safe base entries (0..=7)
        payload.extend_from_slice(&[0, ser_767::BYTE as u8, 0x20]);
        payload.extend_from_slice(&[1, ser_767::INT as u8]);
        push_varint(&mut payload, 300);
        payload.extend_from_slice(&[2, ser_767::OPTIONAL_COMPONENT as u8, 1]);
        push_nbt_string(&mut payload, "Custom");
        payload.extend_from_slice(&[3, ser_767::BOOLEAN as u8, 1]);
        payload.extend_from_slice(&[4, ser_767::BOOLEAN as u8, 1]);
        payload.extend_from_slice(&[5, ser_767::BOOLEAN as u8, 1]);
        payload.extend_from_slice(&[6, ser_767::POSE as u8, 0]);
        payload.extend_from_slice(&[7, ser_767::INT as u8, 12]);

        // Mismatched serializer on base slot 0 -> dropped.
        payload.extend_from_slice(&[0, ser_767::INT as u8, 5]);

        // Modded entries covering complex 767 serializers -> all skipped & dropped.
        payload.extend_from_slice(&[15, ser_767::BYTE as u8, 0x04]); // modded slot 15
        payload.extend_from_slice(&[16, ser_767::ROTATIONS as u8]);
        payload.extend_from_slice(&[0u8; 12]);
        payload.extend_from_slice(&[17, ser_767::COMPOUND_TAG as u8, 10, 8]);
        payload.extend_from_slice(&1u16.to_be_bytes());
        payload.push(b'k');
        payload.extend_from_slice(&1u16.to_be_bytes());
        payload.push(b'v');
        payload.push(0); // TAG_End
        payload.extend_from_slice(&[18, ser_767::VECTOR3 as u8]);
        payload.extend_from_slice(&[0u8; 12]);
        payload.extend_from_slice(&[19, ser_767::QUATERNION as u8]);
        payload.extend_from_slice(&[0u8; 16]);
        // Inline wolf variant (holder=0, 3 textures, tag biome set)
        payload.extend_from_slice(&[20, ser_767::WOLF_VARIANT as u8, 0]);
        push_string(&mut payload, "minecraft:w");
        push_string(&mut payload, "minecraft:t");
        push_string(&mut payload, "minecraft:a");
        payload.push(0);
        push_string(&mut payload, "minecraft:is_forest");
        // Inline painting variant (holder=0, w, h, asset_id)
        payload.extend_from_slice(&[21, ser_767::PAINTING_VARIANT as u8, 0, 2, 1]);
        push_string(&mut payload, "minecraft:kebab");
        payload.push(END_OF_DATA);

        let flags = ARMOR_STAND_FLAG_SMALL | ARMOR_STAND_FLAG_NO_BASE_PLATE | ARMOR_STAND_FLAG_MARKER;
        let out = sanitize_fallback_entity_data_767(&payload, Some(flags));
        let (entity_id, entries) = parse_entries(&out);
        assert_eq!(entity_id, 42);
        assert_eq!(entries.len(), 9);
        assert_eq!(entries[0], (0, ser_767::BYTE, vec![0x20]));
        assert_eq!(entries[1].0, 1);
        assert_eq!(entries[2].0, 2);
        assert_eq!(entries[3], (3, ser_767::BOOLEAN, vec![1]));
        assert_eq!(entries[4], (4, ser_767::BOOLEAN, vec![1]));
        assert_eq!(entries[5], (5, ser_767::BOOLEAN, vec![1]));
        assert_eq!(entries[6], (6, ser_767::POSE, vec![0]));
        assert_eq!(entries[7], (7, ser_767::INT, vec![12]));
        assert_eq!(entries[8], (15, ser_767::BYTE, vec![flags]));
    }

    #[test]
    fn terminates_cleanly_on_unknown_serializer_or_non_empty_item_stack() {
        let mut with_custom = Vec::new();
        push_varint(&mut with_custom, 7);
        with_custom.extend_from_slice(&[0, ser_767::BYTE as u8, 0x01]);
        with_custom.extend_from_slice(&[18, 42, 0xDE, 0xAD, 0xBE, 0xEF]);

        let out = sanitize_fallback_entity_data_767(&with_custom, None);
        let (entity_id, entries) = parse_entries(&out);
        assert_eq!(entity_id, 7);
        assert_eq!(entries, vec![(0, ser_767::BYTE, vec![0x01])]);

        let mut with_item = Vec::new();
        push_varint(&mut with_item, 8);
        with_item.extend_from_slice(&[5, ser_767::BOOLEAN as u8, 1]);
        with_item.extend_from_slice(&[9, ser_767::ITEM_STACK as u8, 1, 1, 0, 0]);
        with_item.push(END_OF_DATA);

        let out = sanitize_fallback_entity_data_767(&with_item, Some(ARMOR_STAND_FLAG_MARKER));
        let (entity_id, entries) = parse_entries(&out);
        assert_eq!(entity_id, 8);
        assert_eq!(
            entries,
            vec![
                (5, ser_767::BOOLEAN, vec![1]),
                (15, ser_767::BYTE, vec![ARMOR_STAND_FLAG_MARKER]),
            ]
        );
    }

    #[test]
    fn tracker_manages_spawn_update_tags_remove_and_session_reset() {
        let tracker = FallbackEntityTracker::new();
        let policy = FallbackPolicy::from_config(&ModConfig::default());
        let session = SessionInfo::new("play.example.org:25565", "Tester", [1u8; 16]);

        let mut add_10 = Vec::new();
        push_varint(&mut add_10, 10);
        let mut meta_10 = Vec::new();
        push_varint(&mut meta_10, 10);
        meta_10.extend_from_slice(&[0, ser_767::BYTE as u8, 0x20]);
        meta_10.extend_from_slice(&[12, ser_767::INT as u8, 99]);
        meta_10.push(END_OF_DATA);

        // Fallback entity spawn sets pending and tracks entity 10.
        tracker.on_add_entity(&session, &add_10);
        tracker.on_fallback_entity_mapped("mod_x:magic_projectile", DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID);
        let filtered = tracker
            .filter_set_entity_data(&session, &meta_10, &policy)
            .expect("fallback entity metadata must be sanitized");
        let (_, entries) = parse_entries(&filtered);
        assert_eq!(
            entries,
            vec![
                (0, ser_767::BYTE, vec![0x20]),
                (
                    15,
                    ser_767::BYTE,
                    vec![
                        ARMOR_STAND_FLAG_SMALL
                            | ARMOR_STAND_FLAG_NO_BASE_PLATE
                            | ARMOR_STAND_FLAG_MARKER
                    ]
                ),
            ]
        );

        // Stale pending spawn cleared before unrelated fallback lookup (e.g. UPDATE_TAGS).
        let mut add_11 = Vec::new();
        push_varint(&mut add_11, 11);
        tracker.on_add_entity(&session, &add_11);
        FallbackEntityTracker::clear_pending();
        tracker.on_fallback_entity_mapped("mod_x:magic_projectile", DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID);
        let mut meta_11 = Vec::new();
        push_varint(&mut meta_11, 11);
        meta_11.push(END_OF_DATA);
        assert_eq!(tracker.filter_set_entity_data(&session, &meta_11, &policy), None);

        // REMOVE_ENTITIES stops tracking entity 10.
        let mut remove = Vec::new();
        push_varint(&mut remove, 1);
        push_varint(&mut remove, 10);
        tracker.on_remove_entities(&session, &remove);
        assert_eq!(tracker.filter_set_entity_data(&session, &meta_10, &policy), None);

        // Re-track and clear entire session.
        tracker.on_add_entity(&session, &add_10);
        tracker.on_fallback_entity_mapped("alexsmobs:grizzly_bear", DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID);
        assert!(tracker.filter_set_entity_data(&session, &meta_10, &policy).is_some());
        tracker.clear_session(&session);
        assert_eq!(tracker.filter_set_entity_data(&session, &meta_10, &policy), None);
    }
}
