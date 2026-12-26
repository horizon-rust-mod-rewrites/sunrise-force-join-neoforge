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
//!
//! # Retention & Bridge API Constraints
//! - Each connection is keyed by `(std::thread::ThreadId, SessionKey)` so a delayed
//!   `on_disconnect` cleanup from a previous connection on the same server/player/UUID
//!   cannot clear a replacement connection's records.
//! - Each tracked entity stores only its precomputed `Option<u8>` `ArmorStand` flags
//!   (no heap-allocated resource IDs retained). Both per-session entity counts
//!   ([`MAX_TRACKED_ENTITIES_PER_SESSION`]) and active session counts are bounded with
//!   FIFO eviction. If a live fallback entity or active session is evicted, the tracker
//!   fails closed and strips non-base metadata (`>= 8`) for untracked entity IDs (while
//!   keeping the logged-in player entity and known non-fallback spawns untouched) until
//!   `LOGIN`, `RESPAWN`, `START_CONFIGURATION`, or disconnect resets the state.
//! - Because `sunrise_neoforge_bridge::api::PacketFilter` is strictly a 1-to-1 payload
//!   replacement and cannot synthesize an extra packet during `ADD_ENTITY`, `ArmorStand`
//!   flags are applied starting on the entity's first `SET_ENTITY_DATA` packet. Native
//!   flag synthesis on `ADD_ENTITY` depends on `sunrise-neoforge-bridge#37` (and native
//!   metadata sanitization on `sunrise-neoforge-bridge#26`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use std::thread::{self, ThreadId};

use sunrise_neoforge_bridge::api::SessionInfo;

use crate::fallback::{DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID, FallbackPolicy};

/// NeoForge `1.21.1` (protocol `767`) Clientbound Play packet IDs watched by the tracker.
pub const S2C_767_BUNDLE_DELIMITER: i32 = 0x00;
pub const S2C_767_ADD_ENTITY: i32 = 0x01;
pub const S2C_767_CUSTOM_PAYLOAD: i32 = 0x19;
pub const S2C_767_LOGIN: i32 = 0x2B;
pub const S2C_767_REMOVE_ENTITIES: i32 = 0x42;
pub const S2C_767_RESPAWN: i32 = 0x47;
pub const S2C_767_SET_ENTITY_DATA: i32 = 0x58;
pub const S2C_767_START_CONFIGURATION: i32 = 0x69;
pub const S2C_767_UPDATE_TAGS: i32 = 0x78;

/// Maximum number of fallback-remapped entities retained per active session before FIFO eviction.
pub const MAX_TRACKED_ENTITIES_PER_SESSION: usize = 4_096;
/// Maximum number of distinct `(ThreadId, SessionKey)` entries retained before FIFO eviction.
const MAX_TRACKED_SESSIONS: usize = 64;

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

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ConnectionKey {
    thread_id: ThreadId,
    session: SessionKey,
}

impl ConnectionKey {
    fn from_current_thread(session: &SessionInfo) -> Self {
        Self {
            thread_id: thread::current().id(),
            session: SessionKey {
                server_address: session.server_address.clone(),
                player_name: session.player_name.clone(),
                player_uuid: session.player_uuid,
            },
        }
    }
}

#[derive(Debug, Default)]
struct SessionEntities {
    player_entity_id: Option<i32>,
    entities: HashMap<i32, Option<u8>>,
    order: VecDeque<i32>,
    known_non_fallback: HashSet<i32>,
    non_fallback_order: VecDeque<i32>,
    fail_closed_evicted: bool,
}

impl SessionEntities {
    fn insert(&mut self, entity_id: i32, armor_stand_flags: Option<u8>, max_entries: usize) {
        self.known_non_fallback.remove(&entity_id);
        if max_entries == 0 {
            self.entities.clear();
            self.order.clear();
            self.fail_closed_evicted = true;
            return;
        }
        if let Some(existing) = self.entities.get_mut(&entity_id) {
            *existing = armor_stand_flags;
            return;
        }
        while self.entities.len() >= max_entries {
            let Some(oldest) = self.order.pop_front() else {
                self.entities.clear();
                self.fail_closed_evicted = true;
                break;
            };
            if self.entities.remove(&oldest).is_some() {
                self.fail_closed_evicted = true;
            }
        }
        self.entities.insert(entity_id, armor_stand_flags);
        self.order.push_back(entity_id);
        if self.order.len() > max_entries.saturating_mul(2) {
            self.order.retain(|id| self.entities.contains_key(id));
        }
    }

    fn mark_non_fallback(&mut self, entity_id: i32, max_entries: usize) {
        if max_entries == 0 || self.known_non_fallback.contains(&entity_id) {
            return;
        }
        while self.known_non_fallback.len() >= max_entries {
            let Some(oldest) = self.non_fallback_order.pop_front() else {
                self.known_non_fallback.clear();
                break;
            };
            self.known_non_fallback.remove(&oldest);
        }
        self.known_non_fallback.insert(entity_id);
        self.non_fallback_order.push_back(entity_id);
        if self.non_fallback_order.len() > max_entries.saturating_mul(2) {
            self.non_fallback_order
                .retain(|id| self.known_non_fallback.contains(id));
        }
    }

    fn remove(&mut self, entity_id: i32) {
        self.entities.remove(&entity_id);
        self.known_non_fallback.remove(&entity_id);
    }

    fn reset_dimension(&mut self, preserve_player: bool) {
        self.entities.clear();
        self.order.clear();
        self.known_non_fallback.clear();
        self.non_fallback_order.clear();
        self.fail_closed_evicted = false;
        if !preserve_player {
            self.player_entity_id = None;
        }
    }

    fn should_fail_closed(&self, entity_id: i32) -> bool {
        self.fail_closed_evicted
            && self.player_entity_id != Some(entity_id)
            && !self.known_non_fallback.contains(&entity_id)
    }

    fn get(&self, entity_id: i32) -> Option<Option<u8>> {
        self.entities.get(&entity_id).copied()
    }

    #[cfg(test)]
    fn order_len(&self) -> usize {
        self.order.len()
    }
}

#[derive(Debug)]
struct TrackerState {
    sessions: HashMap<ConnectionKey, SessionEntities>,
    session_order: VecDeque<ConnectionKey>,
    max_sessions: usize,
    evicted_live_session: bool,
}

impl Default for TrackerState {
    fn default() -> Self {
        Self::with_max_sessions(MAX_TRACKED_SESSIONS)
    }
}

impl TrackerState {
    fn with_max_sessions(max_sessions: usize) -> Self {
        Self {
            sessions: HashMap::new(),
            session_order: VecDeque::new(),
            max_sessions,
            evicted_live_session: false,
        }
    }

    fn entry_mut(&mut self, key: ConnectionKey) -> &mut SessionEntities {
        if !self.sessions.contains_key(&key) {
            let cap = self.max_sessions.max(1);
            if self.max_sessions == 0 {
                self.sessions.clear();
                self.session_order.clear();
                self.evicted_live_session = true;
            }
            while self.sessions.len() >= cap {
                let Some(oldest) = self.session_order.pop_front() else {
                    if !self.sessions.is_empty() {
                        self.evicted_live_session = true;
                    }
                    self.sessions.clear();
                    break;
                };
                if self.sessions.remove(&oldest).is_some() {
                    self.evicted_live_session = true;
                }
            }
            self.session_order.push_back(key.clone());
            self.sessions.insert(key.clone(), SessionEntities::default());
            if self.session_order.len() > cap.saturating_mul(2) {
                self.session_order.retain(|k| self.sessions.contains_key(k));
            }
        }
        self.sessions.get_mut(&key).expect("session just inserted")
    }

    fn remove_session(&mut self, key: &ConnectionKey) {
        self.sessions.remove(key);
    }
}

thread_local! {
    static PENDING_ADD_ENTITY: RefCell<Option<(ConnectionKey, i32)>> = const { RefCell::new(None) };
}

/// Tracks entities whose `ADD_ENTITY` (`0x01`) packet fell through to the fallback entity
/// mapper so their `SET_ENTITY_DATA` (`0x58`) packets can be safely sanitized.
#[derive(Debug)]
pub struct FallbackEntityTracker {
    state: Mutex<TrackerState>,
    max_entities_per_session: usize,
}

impl Default for FallbackEntityTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl FallbackEntityTracker {
    pub fn new() -> Self {
        Self::with_max_entities_per_session(MAX_TRACKED_ENTITIES_PER_SESSION)
    }

    /// Construct a tracker enforcing a custom per-session entity retention limit (FIFO eviction).
    pub fn with_max_entities_per_session(max_entities_per_session: usize) -> Self {
        Self {
            state: Mutex::new(TrackerState::with_max_sessions(MAX_TRACKED_SESSIONS)),
            max_entities_per_session,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_limits(max_entities_per_session: usize, max_sessions: usize) -> Self {
        Self {
            state: Mutex::new(TrackerState::with_max_sessions(max_sessions)),
            max_entities_per_session,
        }
    }

    /// Clear any pending `ADD_ENTITY` correlation on the current thread.
    ///
    /// Invoked on non-spawn packets (e.g. `BUNDLE_DELIMITER`, `CUSTOM_PAYLOAD`, `UPDATE_TAGS`)
    /// so a fallback entity lookup triggered outside `ADD_ENTITY` can never attach to a
    /// stale vanilla or addon entity ID.
    pub fn clear_pending() {
        PENDING_ADD_ENTITY.with(|slot| {
            slot.borrow_mut().take();
        });
    }

    /// Reset per-dimension tracking on `LOGIN` (`0x2B`) and record the local player entity ID.
    pub fn on_login(&self, session: &SessionInfo, payload: &[u8]) {
        Self::clear_pending();
        let player_entity_id = payload
            .get(..4)
            .map(|b| i32::from_be_bytes([b[0], b[1], b[2], b[3]]));
        let key = ConnectionKey::from_current_thread(session);
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let session_entities = guard.entry_mut(key);
        session_entities.reset_dimension(false);
        session_entities.player_entity_id = player_entity_id;
    }

    /// Reset per-dimension tracking on `RESPAWN` (`0x47`), preserving `player_entity_id`.
    pub fn on_respawn(&self, session: &SessionInfo) {
        Self::clear_pending();
        let key = ConnectionKey::from_current_thread(session);
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(session_entities) = guard.sessions.get_mut(&key) {
            session_entities.reset_dimension(true);
        }
    }

    /// Record the entity ID from a clientbound `ADD_ENTITY` (`0x01`) packet before the
    /// bridge invokes entity mappers for it.
    pub fn on_add_entity(&self, session: &SessionInfo, payload: &[u8]) {
        Self::clear_pending();
        let mut r = SliceReader::new(payload);
        let Ok(entity_id) = r.varint() else {
            return;
        };
        let key = ConnectionKey::from_current_thread(session);
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let session_entities = guard.entry_mut(key.clone());
        session_entities.remove(entity_id);
        session_entities.mark_non_fallback(entity_id, self.max_entities_per_session);
        drop(guard);
        PENDING_ADD_ENTITY.with(|slot| {
            *slot.borrow_mut() = Some((key, entity_id));
        });
    }

    /// Correlate a fallback entity mapper invocation with the pending `ADD_ENTITY` spawn
    /// on the current thread, precomputing optional `ArmorStand` flags from `policy`.
    pub fn on_fallback_entity_mapped(
        &self,
        resource_id: &str,
        mapped_type_id: i32,
        policy: &FallbackPolicy,
    ) {
        let pending = PENDING_ADD_ENTITY.with(|slot| slot.borrow_mut().take());
        let Some((key, entity_id)) = pending else {
            return;
        };
        let armor_stand_flags = (mapped_type_id == DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID)
            .then(|| policy.armor_stand_client_flags(resource_id))
            .flatten();
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .entry_mut(key)
            .insert(entity_id, armor_stand_flags, self.max_entities_per_session);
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
        let key = ConnectionKey::from_current_thread(session);
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(session_entities) = guard.sessions.get_mut(&key) else {
            return;
        };
        for _ in 0..count {
            let Ok(entity_id) = r.varint() else {
                break;
            };
            session_entities.remove(entity_id);
        }
    }

    /// Clear all tracked fallback entities for the current connection (`START_CONFIGURATION`, disconnect).
    pub fn clear_session(&self, session: &SessionInfo) {
        Self::clear_pending();
        let key = ConnectionKey::from_current_thread(session);
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove_session(&key);
    }

    /// Sanitize a clientbound `SET_ENTITY_DATA` (`0x58`) packet when its entity ID was
    /// spawned through the fallback entity mapper, or fail closed to base-entity sanitization
    /// if a live fallback entity or active session was evicted. Returns `None` to leave
    /// known vanilla, local player, and namespace-addon entities untouched.
    pub fn filter_set_entity_data(&self, session: &SessionInfo, payload: &[u8]) -> Option<Vec<u8>> {
        Self::clear_pending();
        let mut r = SliceReader::new(payload);
        let entity_id = r.varint().ok()?;
        let key = ConnectionKey::from_current_thread(session);
        let armor_stand_flags = {
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            match guard.sessions.get(&key) {
                Some(session_entities) => {
                    if let Some(flags) = session_entities.get(entity_id) {
                        flags
                    } else if session_entities.should_fail_closed(entity_id) {
                        None
                    } else {
                        return None;
                    }
                }
                None => {
                    if guard.evicted_live_session {
                        None
                    } else {
                        return None;
                    }
                }
            }
        };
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
            | (2, ser_767::OPTIONAL_COMPONENT)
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
            if elem == 0 || count > r.remaining() {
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
        // Non-optional COMPONENT (5) on base slot 2 -> dropped (vanilla 767 uses OPTIONAL_COMPONENT=6).
        payload.extend_from_slice(&[2, ser_767::COMPONENT as u8]);
        push_nbt_string(&mut payload, "WrongSerializer");

        // Modded entries covering complex 767 serializers -> all skipped & dropped.
        payload.extend_from_slice(&[15, ser_767::BYTE as u8, 0x04]); // modded slot 15
        payload.extend_from_slice(&[16, ser_767::ROTATIONS as u8]);
        payload.extend_from_slice(&[0u8; 12]);
        payload.extend_from_slice(&[17, ser_767::COMPOUND_TAG as u8, 10, 8]);
        payload.extend_from_slice(&1u16.to_be_bytes());
        payload.push(b'k');
        payload.extend_from_slice(&1u16.to_be_bytes());
        payload.push(b'v');
        // Zero-length TAG_End list inside compound -> valid and skipped cleanly.
        payload.push(9);
        payload.extend_from_slice(&1u16.to_be_bytes());
        payload.push(b'e');
        payload.push(0); // TAG_End element type
        payload.extend_from_slice(&0i32.to_be_bytes()); // len = 0
        payload.push(0); // TAG_End closing compound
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
        assert_eq!(entries[2].1, ser_767::OPTIONAL_COMPONENT);
        assert_eq!(entries[3], (3, ser_767::BOOLEAN, vec![1]));
        assert_eq!(entries[4], (4, ser_767::BOOLEAN, vec![1]));
        assert_eq!(entries[5], (5, ser_767::BOOLEAN, vec![1]));
        assert_eq!(entries[6], (6, ser_767::POSE, vec![0]));
        assert_eq!(entries[7], (7, ser_767::INT, vec![12]));
        assert_eq!(entries[8], (15, ser_767::BYTE, vec![flags]));
    }

    #[test]
    fn rejects_positive_length_tag_end_nbt_list_immediately() {
        let mut payload = Vec::new();
        push_varint(&mut payload, 9);
        payload.extend_from_slice(&[0, ser_767::BYTE as u8, 0x20]);
        // Slot 16 COMPOUND_TAG carrying TAG_List(elem=TAG_End, len=262_144).
        payload.extend_from_slice(&[16, ser_767::COMPOUND_TAG as u8, 9, 0]);
        payload.extend_from_slice(&(MAX_NBT_COLLECTION_LEN as i32).to_be_bytes());
        payload.push(END_OF_DATA);

        let out = sanitize_fallback_entity_data_767(&payload, Some(ARMOR_STAND_FLAG_MARKER));
        let (entity_id, entries) = parse_entries(&out);
        assert_eq!(entity_id, 9);
        assert_eq!(
            entries,
            vec![
                (0, ser_767::BYTE, vec![0x20]),
                (15, ser_767::BYTE, vec![ARMOR_STAND_FLAG_MARKER]),
            ]
        );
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
        tracker.on_fallback_entity_mapped(
            "mod_x:magic_projectile",
            DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
            &policy,
        );
        let filtered = tracker
            .filter_set_entity_data(&session, &meta_10)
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
        tracker.on_fallback_entity_mapped(
            "mod_x:magic_projectile",
            DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
            &policy,
        );
        let mut meta_11 = Vec::new();
        push_varint(&mut meta_11, 11);
        meta_11.push(END_OF_DATA);
        assert_eq!(tracker.filter_set_entity_data(&session, &meta_11), None);

        // REMOVE_ENTITIES stops tracking entity 10.
        let mut remove = Vec::new();
        push_varint(&mut remove, 1);
        push_varint(&mut remove, 10);
        tracker.on_remove_entities(&session, &remove);
        assert_eq!(tracker.filter_set_entity_data(&session, &meta_10), None);

        // Re-track and clear entire session.
        tracker.on_add_entity(&session, &add_10);
        tracker.on_fallback_entity_mapped(
            "alexsmobs:grizzly_bear",
            DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
            &policy,
        );
        assert!(tracker.filter_set_entity_data(&session, &meta_10).is_some());
        tracker.clear_session(&session);
        assert_eq!(tracker.filter_set_entity_data(&session, &meta_10), None);
    }

    #[test]
    fn tracker_isolates_overlapping_reconnects_by_thread() {
        use std::sync::{Arc, Barrier};

        let tracker = Arc::new(FallbackEntityTracker::new());
        let policy = Arc::new(FallbackPolicy::from_config(&ModConfig::default()));
        let session = SessionInfo::new("play.example.org:25565", "Tester", [9u8; 16]);
        let after_old_clear = Arc::new(Barrier::new(2));
        let after_new_track = Arc::new(Barrier::new(2));

        let mut add = Vec::new();
        push_varint(&mut add, 77);
        let mut meta = Vec::new();
        push_varint(&mut meta, 77);
        meta.extend_from_slice(&[0, ser_767::BYTE as u8, 0x01]);
        meta.extend_from_slice(&[12, ser_767::INT as u8, 42]);
        meta.push(END_OF_DATA);

        let old_tracker = Arc::clone(&tracker);
        let old_policy = Arc::clone(&policy);
        let old_session = session.clone();
        let old_add = add.clone();
        let old_b1 = Arc::clone(&after_new_track);
        let old_b2 = Arc::clone(&after_old_clear);
        let old_conn = thread::spawn(move || {
            old_tracker.on_add_entity(&old_session, &old_add);
            old_tracker.on_fallback_entity_mapped(
                "alexsmobs:grizzly_bear",
                DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
                &old_policy,
            );
            old_b1.wait();
            old_tracker.clear_session(&old_session);
            old_b2.wait();
        });

        let new_tracker = Arc::clone(&tracker);
        let new_policy = Arc::clone(&policy);
        let new_session = session;
        let new_conn = thread::spawn(move || {
            new_tracker.on_add_entity(&new_session, &add);
            new_tracker.on_fallback_entity_mapped(
                "mod_x:magic_projectile",
                DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
                &new_policy,
            );
            after_new_track.wait();
            after_old_clear.wait();
            let filtered = new_tracker
                .filter_set_entity_data(&new_session, &meta)
                .expect("old connection disconnect must not clear replacement connection");
            let (_, entries) = parse_entries(&filtered);
            assert_eq!(
                entries,
                vec![
                    (0, ser_767::BYTE, vec![0x01]),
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
        });

        old_conn.join().unwrap();
        new_conn.join().unwrap();
    }

    #[test]
    fn tracker_evicts_oldest_and_compacts_order_queue() {
        let tracker = FallbackEntityTracker::with_max_entities_per_session(2);
        let policy = FallbackPolicy::from_config(&ModConfig::default());
        let session = SessionInfo::new("cap.example.org:25565", "Tester", [2u8; 16]);

        let make_id = |id: i32| {
            let mut buf = Vec::new();
            push_varint(&mut buf, id);
            buf
        };
        let make_meta = |id: i32| {
            let mut buf = make_id(id);
            buf.push(END_OF_DATA);
            buf
        };

        for id in [1, 2, 3] {
            tracker.on_add_entity(&session, &make_id(id));
            tracker.on_fallback_entity_mapped(
                "alexsmobs:grizzly_bear",
                DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
                &policy,
            );
        }

        // Entity 1 evicted FIFO -> fails closed (strips modded entries, no ArmorStand flags);
        // entities 2 and 3 remain actively tracked.
        let mut evicted_meta = make_id(1);
        evicted_meta.extend_from_slice(&[0, ser_767::BYTE as u8, 0x01]);
        evicted_meta.extend_from_slice(&[18, ser_767::INT as u8, 99]);
        evicted_meta.push(END_OF_DATA);
        let evicted_out = tracker
            .filter_set_entity_data(&session, &evicted_meta)
            .expect("evicted fallback entity must fail closed");
        assert_eq!(
            parse_entries(&evicted_out),
            (1, vec![(0, ser_767::BYTE, vec![0x01])])
        );
        assert!(tracker.filter_set_entity_data(&session, &make_meta(2)).is_some());
        assert!(tracker.filter_set_entity_data(&session, &make_meta(3)).is_some());

        // Churn spawn/remove to verify FIFO order queue stays compacted.
        for id in 10..60 {
            tracker.on_add_entity(&session, &make_id(id));
            tracker.on_fallback_entity_mapped(
                "alexsmobs:grizzly_bear",
                DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
                &policy,
            );
            let mut rem = Vec::new();
            push_varint(&mut rem, 1);
            push_varint(&mut rem, id);
            tracker.on_remove_entities(&session, &rem);
        }
        let key = ConnectionKey::from_current_thread(&session);
        let guard = tracker.state.lock().unwrap();
        let session_entities = guard.sessions.get(&key).unwrap();
        assert!(session_entities.entities.len() <= 2);
        assert!(session_entities.order_len() <= 4);
    }

    #[test]
    fn tracker_churn_under_cap_does_not_trigger_fail_closed() {
        let tracker = FallbackEntityTracker::with_max_entities_per_session(2);
        let policy = FallbackPolicy::from_config(&ModConfig::default());
        let session = SessionInfo::new("churn.example.org:25565", "Tester", [3u8; 16]);

        for id in 1..20 {
            let mut add = Vec::new();
            push_varint(&mut add, id);
            tracker.on_add_entity(&session, &add);
            tracker.on_fallback_entity_mapped(
                "alexsmobs:grizzly_bear",
                DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
                &policy,
            );
            let mut rem = Vec::new();
            push_varint(&mut rem, 1);
            push_varint(&mut rem, id);
            tracker.on_remove_entities(&session, &rem);
        }

        let mut unknown_meta = Vec::new();
        push_varint(&mut unknown_meta, 999);
        unknown_meta.extend_from_slice(&[9, ser_767::FLOAT as u8]);
        unknown_meta.extend_from_slice(&20.0f32.to_be_bytes());
        unknown_meta.push(END_OF_DATA);
        assert_eq!(tracker.filter_set_entity_data(&session, &unknown_meta), None);
    }

    #[test]
    fn tracker_fails_closed_after_eviction_while_preserving_player_and_known_vanilla() {
        let tracker = FallbackEntityTracker::with_max_entities_per_session(2);
        let policy = FallbackPolicy::from_config(&ModConfig::default());
        let session = SessionInfo::new("evict.example.org:25565", "Tester", [4u8; 16]);

        let make_id = |id: i32| {
            let mut buf = Vec::new();
            push_varint(&mut buf, id);
            buf
        };
        let make_meta_with_modded = |id: i32| {
            let mut buf = make_id(id);
            buf.extend_from_slice(&[0, ser_767::BYTE as u8, 0x20]);
            buf.extend_from_slice(&[18, ser_767::INT as u8, 123]);
            buf.push(END_OF_DATA);
            buf
        };

        // LOGIN sets player entity ID 1.
        tracker.on_login(&session, &1i32.to_be_bytes());

        // Vanilla entity 10 spawned before eviction.
        tracker.on_add_entity(&session, &make_id(10));
        FallbackEntityTracker::clear_pending();

        // Spawn 3 fallback entities (cap = 2): 100 evicted, 101 and 102 remain tracked.
        tracker.on_add_entity(&session, &make_id(100));
        tracker.on_fallback_entity_mapped(
            "alexsmobs:grizzly_bear",
            DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
            &policy,
        );
        tracker.on_add_entity(&session, &make_id(101));
        tracker.on_fallback_entity_mapped(
            "alexsmobs:grizzly_bear",
            DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
            &policy,
        );
        tracker.on_add_entity(&session, &make_id(102));
        tracker.on_fallback_entity_mapped(
            "mod_x:magic_projectile",
            DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
            &policy,
        );

        // Vanilla entity 11 spawned after eviction.
        tracker.on_add_entity(&session, &make_id(11));
        FallbackEntityTracker::clear_pending();

        // Player entity 1 and known vanilla entities 10 & 11 stay untouched.
        assert_eq!(
            tracker.filter_set_entity_data(&session, &make_meta_with_modded(1)),
            None
        );
        assert_eq!(
            tracker.filter_set_entity_data(&session, &make_meta_with_modded(10)),
            None
        );
        assert_eq!(
            tracker.filter_set_entity_data(&session, &make_meta_with_modded(11)),
            None
        );

        // Evicted fallback entity 100 and unknown entity 999 fail closed (slot 18 stripped).
        for id in [100, 999] {
            let out = tracker
                .filter_set_entity_data(&session, &make_meta_with_modded(id))
                .expect("expected fail-closed sanitization");
            assert_eq!(
                parse_entries(&out),
                (id, vec![(0, ser_767::BYTE, vec![0x20])])
            );
        }

        // Still-tracked projectile 102 keeps its ArmorStand flags.
        let proj_out = tracker
            .filter_set_entity_data(&session, &make_meta_with_modded(102))
            .expect("tracked projectile must be sanitized with flags");
        assert_eq!(
            parse_entries(&proj_out),
            (
                102,
                vec![
                    (0, ser_767::BYTE, vec![0x20]),
                    (
                        15,
                        ser_767::BYTE,
                        vec![
                            ARMOR_STAND_FLAG_SMALL
                                | ARMOR_STAND_FLAG_NO_BASE_PLATE
                                | ARMOR_STAND_FLAG_MARKER
                        ],
                    ),
                ]
            )
        );

        // RESPAWN clears fail_closed_evicted and tracked entities while preserving player ID 1.
        tracker.on_respawn(&session);
        assert_eq!(
            tracker.filter_set_entity_data(&session, &make_meta_with_modded(999)),
            None
        );
        assert_eq!(
            tracker.filter_set_entity_data(&session, &make_meta_with_modded(1)),
            None
        );
    }

    #[test]
    fn tracker_fails_closed_when_max_entities_is_zero() {
        let tracker = FallbackEntityTracker::with_max_entities_per_session(0);
        let policy = FallbackPolicy::from_config(&ModConfig::default());
        let session = SessionInfo::new("zero.example.org:25565", "Tester", [5u8; 16]);

        let mut add = Vec::new();
        push_varint(&mut add, 50);
        tracker.on_add_entity(&session, &add);
        tracker.on_fallback_entity_mapped(
            "mod_x:magic_projectile",
            DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
            &policy,
        );

        let mut meta = Vec::new();
        push_varint(&mut meta, 50);
        meta.extend_from_slice(&[0, ser_767::BYTE as u8, 0x01]);
        meta.extend_from_slice(&[18, ser_767::INT as u8, 7]);
        meta.push(END_OF_DATA);
        let out = tracker
            .filter_set_entity_data(&session, &meta)
            .expect("max_entities=0 must fail closed");
        assert_eq!(parse_entries(&out), (50, vec![(0, ser_767::BYTE, vec![0x01])]));
    }

    #[test]
    fn tracker_fails_closed_after_global_session_eviction() {
        let tracker = FallbackEntityTracker::with_limits(2, 1);
        let policy = FallbackPolicy::from_config(&ModConfig::default());
        let session_a = SessionInfo::new("a.example.org:25565", "Alpha", [6u8; 16]);
        let session_b = SessionInfo::new("b.example.org:25565", "Beta", [7u8; 16]);

        let mut add = Vec::new();
        push_varint(&mut add, 42);
        tracker.on_add_entity(&session_a, &add);
        tracker.on_fallback_entity_mapped(
            "alexsmobs:grizzly_bear",
            DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
            &policy,
        );

        // Inserting session B evicts live session A globally.
        tracker.on_add_entity(&session_b, &add);
        tracker.on_fallback_entity_mapped(
            "alexsmobs:grizzly_bear",
            DEFAULT_PLACEHOLDER_ENTITY_TYPE_ID,
            &policy,
        );

        let mut meta = Vec::new();
        push_varint(&mut meta, 42);
        meta.extend_from_slice(&[0, ser_767::BYTE as u8, 0x02]);
        meta.extend_from_slice(&[18, ser_767::INT as u8, 99]);
        meta.push(END_OF_DATA);

        let out = tracker
            .filter_set_entity_data(&session_a, &meta)
            .expect("evicted session must fail closed");
        assert_eq!(parse_entries(&out), (42, vec![(0, ser_767::BYTE, vec![0x02])]));
    }
}
