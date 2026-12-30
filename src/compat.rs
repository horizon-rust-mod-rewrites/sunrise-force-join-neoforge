//! Data-driven mod compatibility manifests (TOML & JSON) for `sunrise_neoforge_bridge`.
//!
//! Allows modpacks and players to declare per-mod wire compatibility externally—without
//! hardcoding entries in Rust or rebuilding `.smod`/`.hmod`:
//! - `block_state_counts`: exact `"namespace:block" -> state_count` mappings registered via
//!   `api::register_fallback_block_state_schema` (yielding to any namespace-specific addon
//!   `register_block_state_counter` or `register_block_state_schema`).
//! - `command_argument_skippers`: declarative Brigadier `COMMANDS` argument property skip specs
//!   registered via `api::register_fallback_command_argument_skipper` (yielding to any
//!   namespace-specific addon `register_command_argument_skipper`).
//! - `data_component_skippers`: declarative `1.21.1` item `DataComponent` wire-skip specs
//!   registered via `api::register_fallback_data_component_decoder` (yielding to any
//!   namespace-specific addon `register_data_component_decoder`).

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use crate::config::{ModConfig, candidate_config_dirs};
use crate::target::bridge::api::{self, BlockStatePropertyDef, DecodedComponent};

/// Maximum accepted block state count per modded block (prevents pathological allocations).
pub const MAX_BLOCK_STATE_COUNT: u32 = 65_536;
/// Maximum number of sequential operations in a single composite wire-skip spec.
pub const MAX_WIRE_SKIP_OPS: usize = 32;
/// Maximum byte length allowed for `fixed:<N>` skip operations.
pub const MAX_FIXED_SKIP_BYTES: usize = 4_096;
/// Maximum character bound for Minecraft UTF-8 protocol strings.
const MAX_WIRE_STRING_CHARS: usize = 32_767;
/// Maximum NBT recursion depth when skipping `nbt_compound` / `nbt` payloads.
const MAX_NBT_DEPTH: usize = 64;
/// Maximum NBT list/array element count.
const MAX_NBT_CONTAINER_LEN: usize = 1_000_000;
/// Maximum JSON nesting depth.
const MAX_JSON_DEPTH: usize = 32;
/// Maximum number of unique diagnostic keys tracked for deduplication.
const MAX_WARN_KEYS: usize = 512;

/// Single primitive wire-skip operation for Minecraft `1.21.1` (protocol `767`) payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireSkipOp {
    /// 0 bytes (`unit`, `singleton`, `empty`, `none`).
    Unit,
    /// 1-byte boolean (`bool`, `boolean`).
    Bool,
    /// 1-byte integer (`byte`, `u8`, `i8`).
    Byte,
    /// 2-byte big-endian integer (`short`, `i16`, `u16`).
    Short,
    /// 4-byte big-endian integer (`int`, `i32`, `u32`).
    Int,
    /// 8-byte big-endian integer (`long`, `i64`, `u64`).
    Long,
    /// 4-byte big-endian IEEE 754 float (`float`, `f32`).
    Float,
    /// 8-byte big-endian IEEE 754 double (`double`, `f64`).
    Double,
    /// Minecraft VarInt (1..=5 bytes).
    VarInt,
    /// Minecraft VarLong (1..=10 bytes).
    VarLong,
    /// Minecraft VarInt length-prefixed UTF-8 string (`utf_string`, `string`, `resource_location`, `identifier`).
    UtfString,
    /// 16-byte big-endian UUID (`uuid`).
    Uuid,
    /// 8-byte packed `BlockPos` (`block_pos`).
    BlockPos,
    /// 1.21.1 unnamed-root network NBT compound (`nbt_compound`, root tag `0x00` or `0x0A`).
    NbtCompound,
    /// 1.21.1 unnamed-root network NBT tag (`nbt`, `nbt_tag`, any valid tag `0x00..=0x0C`).
    NbtTag,
    /// Exact fixed byte count (`fixed:<N>`).
    FixedBytes(usize),
}

impl WireSkipOp {
    /// Parse a single wire-skip primitive name (case-insensitive).
    pub fn parse(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("fixed:") {
            let n = rest.parse::<usize>().ok()?;
            return (n <= MAX_FIXED_SKIP_BYTES).then_some(Self::FixedBytes(n));
        }
        match lower.as_str() {
            "unit" | "singleton" | "empty" | "none" => Some(Self::Unit),
            "bool" | "boolean" => Some(Self::Bool),
            "byte" | "u8" | "i8" => Some(Self::Byte),
            "short" | "i16" | "u16" => Some(Self::Short),
            "int" | "i32" | "u32" => Some(Self::Int),
            "long" | "i64" | "u64" => Some(Self::Long),
            "float" | "f32" => Some(Self::Float),
            "double" | "f64" => Some(Self::Double),
            "varint" | "var_int" => Some(Self::VarInt),
            "varlong" | "var_long" => Some(Self::VarLong),
            "utf_string" | "utf8_string" | "string" | "resource_location" | "identifier" => {
                Some(Self::UtfString)
            }
            "uuid" => Some(Self::Uuid),
            "block_pos" | "blockpos" => Some(Self::BlockPos),
            "nbt_compound" | "compound_tag" | "compound" => Some(Self::NbtCompound),
            "nbt" | "nbt_tag" => Some(Self::NbtTag),
            _ => None,
        }
    }

    /// Skip this primitive from `reader`, returning `None` if the slice is truncated or invalid.
    fn skip(self, reader: &mut WireReader<'_>) -> Option<()> {
        match self {
            Self::Unit => Some(()),
            Self::Bool | Self::Byte => reader.skip(1),
            Self::Short => reader.skip(2),
            Self::Int | Self::Float => reader.skip(4),
            Self::Long | Self::Double | Self::BlockPos => reader.skip(8),
            Self::Uuid => reader.skip(16),
            Self::VarInt => {
                let _ = reader.varint()?;
                Some(())
            }
            Self::VarLong => {
                let _ = reader.varlong()?;
                Some(())
            }
            Self::UtfString => {
                let len = reader.varint()?;
                if len < 0 {
                    return None;
                }
                let len = len as usize;
                if len > MAX_WIRE_STRING_CHARS.saturating_mul(4) {
                    return None;
                }
                let raw = reader.bytes(len)?;
                std::str::from_utf8(raw).ok()?;
                Some(())
            }
            Self::NbtCompound => skip_network_nbt(reader, true),
            Self::NbtTag => skip_network_nbt(reader, false),
            Self::FixedBytes(n) => reader.skip(n),
        }
    }
}

/// Declarative wire-skip specification (one or more sequential [`WireSkipOp`] steps).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireSkipSpec {
    pub ops: Vec<WireSkipOp>,
}

impl WireSkipSpec {
    /// Parse a string spec such as `"singleton"`, `"nbt_compound"`, or `"varint+utf_string"`.
    pub fn parse_str(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let parts: Vec<&str> = trimmed.split('+').collect();
        Self::parse_slice(&parts)
    }

    /// Parse a sequence of primitive spec names (e.g. `["varint", "utf_string"]`).
    pub fn parse_slice<S: AsRef<str>>(items: &[S]) -> Option<Self> {
        if items.is_empty() || items.len() > MAX_WIRE_SKIP_OPS {
            return None;
        }
        let mut ops = Vec::with_capacity(items.len());
        for item in items {
            ops.push(WireSkipOp::parse(item.as_ref())?);
        }
        Some(Self { ops })
    }

    /// Execute this skip spec against `remaining`, returning exact bytes consumed on success.
    pub fn skip(&self, remaining: &[u8]) -> Option<usize> {
        let mut reader = WireReader::new(remaining);
        for op in &self.ops {
            op.skip(&mut reader)?;
        }
        Some(reader.position())
    }
}

/// Diagnostic emitted when a compat manifest file or entry is invalid and safely skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatDiagnostic {
    pub key: String,
    pub message: String,
}

/// Data-driven per-mod wire compatibility manifest loaded from external TOML/JSON files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompatManifest {
    /// Exact `"namespace:block"` -> 1.21.1 block state count (`1..=MAX_BLOCK_STATE_COUNT`).
    pub block_state_counts: BTreeMap<String, u32>,
    /// Exact `"namespace:parser"` -> Brigadier command argument property skip spec.
    pub command_argument_skippers: BTreeMap<String, WireSkipSpec>,
    /// Exact `"namespace:component"` -> 1.21.1 data component payload skip spec.
    pub data_component_skippers: BTreeMap<String, WireSkipSpec>,
}

impl CompatManifest {
    /// Returns `true` if the manifest has no registered entries.
    pub fn is_empty(&self) -> bool {
        self.block_state_counts.is_empty()
            && self.command_argument_skippers.is_empty()
            && self.data_component_skippers.is_empty()
    }

    /// Merge another manifest into `self`, with `other` overriding conflicting keys.
    pub fn merge_from(&mut self, other: Self) {
        self.block_state_counts.extend(other.block_state_counts);
        self.command_argument_skippers
            .extend(other.command_argument_skippers);
        self.data_component_skippers
            .extend(other.data_component_skippers);
    }

    /// Discover and load all external compat manifests alongside the active config file,
    /// logging deduplicated warnings for any invalid files or entries.
    pub fn load_for_config(cfg: &ModConfig, config_path: Option<&Path>) -> Self {
        let paths = discover_manifest_paths(cfg, config_path);
        let (manifest, diagnostics) = Self::load_from_paths(&paths);
        emit_diagnostics(&diagnostics);
        manifest
    }

    /// Load and merge compat manifests from an ordered list of file paths (`.toml` or `.json`),
    /// failing safely on unreadable or invalid entries.
    pub fn load_from_paths(paths: &[PathBuf]) -> (Self, Vec<CompatDiagnostic>) {
        let mut combined = Self::default();
        let mut diagnostics = Vec::new();
        for path in paths {
            let source_label = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("compat-manifest");
            let source_key = path.to_string_lossy();
            let text = match fs::read_to_string(path) {
                Ok(t) => t,
                Err(err) => {
                    diagnostics.push(CompatDiagnostic {
                        key: format!("read:{source_key}"),
                        message: format!(
                            "failed to read compat manifest '{source_label}': {err}"
                        ),
                    });
                    continue;
                }
            };
            let text_str = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
            let is_json = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                || text_str.trim_start().starts_with('{');
            let (parsed, file_diags) = if is_json {
                Self::parse_json_with_source(text_str, source_label, &source_key)
            } else {
                Self::parse_toml_with_source(text_str, source_label, &source_key)
            };
            combined.merge_from(parsed);
            diagnostics.extend(file_diags);
        }
        (combined, diagnostics)
    }

    /// Parse a TOML compat manifest, emitting deduplicated warnings for invalid entries.
    pub fn parse_toml(input: &str) -> Self {
        let (manifest, diags) = Self::parse_toml_with_diagnostics(input, "inline.toml");
        emit_diagnostics(&diags);
        manifest
    }

    /// Parse a TOML compat manifest and return both the valid entries and collected diagnostics.
    pub fn parse_toml_with_diagnostics(
        input: &str,
        source_label: &str,
    ) -> (Self, Vec<CompatDiagnostic>) {
        Self::parse_toml_with_source(input, source_label, source_label)
    }

    fn parse_toml_with_source(
        input: &str,
        source_label: &str,
        source_key: &str,
    ) -> (Self, Vec<CompatDiagnostic>) {
        let input = input.strip_prefix('\u{FEFF}').unwrap_or(input);
        let mut manifest = Self::default();
        let mut diagnostics = Vec::new();
        let mut section = TomlSection::Root;
        let mut pending_array: Option<(TomlSection, String, usize, String)> = None;

        for (line_idx, raw_line) in input.lines().enumerate() {
            let line_no = line_idx + 1;
            let line = strip_toml_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }

            if let Some((arr_section, key, start_line, mut raw_buf)) = pending_array.take() {
                if line.starts_with('[') && line.ends_with(']') && !line.starts_with("[[") {
                    diagnostics.push(CompatDiagnostic {
                        key: format!("unterminated_array:{source_key}:{key}"),
                        message: format!(
                            "unterminated array for '{key}' in compat manifest '{source_label}' (line {start_line})"
                        ),
                    });
                    // Fall through to parse this line as a section header.
                } else {
                    raw_buf.push('\n');
                    raw_buf.push_str(line);
                    if find_unquoted_char(line, ']').is_some() {
                        match parse_toml_string_array(&raw_buf) {
                            Ok(items) => manifest.insert_spec_array(
                                arr_section,
                                &key,
                                &items,
                                source_label,
                                source_key,
                                &mut diagnostics,
                            ),
                            Err(err) => diagnostics.push(CompatDiagnostic {
                                key: format!("spec_arr:{source_key}:{key}"),
                                message: format!(
                                    "invalid skip spec array for '{key}' in '{source_label}' (line {start_line}): {err}"
                                ),
                            }),
                        }
                    } else {
                        pending_array = Some((arr_section, key, start_line, raw_buf));
                    }
                    continue;
                }
            }

            if line.starts_with('[') && line.ends_with(']') && !line.starts_with("[[") {
                let name = line[1..line.len() - 1].trim();
                section = match name {
                    "block_state_counts" => TomlSection::BlockStateCounts,
                    "command_argument_skippers" => TomlSection::CommandArgumentSkippers,
                    "data_component_skippers" => TomlSection::DataComponentSkippers,
                    other => {
                        diagnostics.push(CompatDiagnostic {
                            key: format!("section:{source_key}:{other}"),
                            message: format!(
                                "ignoring unknown compat manifest section '[{other}]' in '{source_label}' (line {line_no})"
                            ),
                        });
                        TomlSection::Unknown
                    }
                };
                continue;
            }

            let Some((raw_key, raw_value)) = split_toml_key_value(line) else {
                diagnostics.push(CompatDiagnostic {
                    key: format!("syntax:{source_key}:{line_no}"),
                    message: format!(
                        "ignoring malformed line {line_no} in compat manifest '{source_label}'"
                    ),
                });
                continue;
            };
            let key = raw_key.trim();
            let value = raw_value.trim();

            match section {
                TomlSection::BlockStateCounts => {
                    manifest.insert_block_state_count_str(
                        key,
                        value,
                        source_label,
                        source_key,
                        &mut diagnostics,
                    );
                }
                TomlSection::CommandArgumentSkippers | TomlSection::DataComponentSkippers => {
                    if value.starts_with('[') {
                        if find_unquoted_char(value, ']').is_some() {
                            match parse_toml_string_array(value) {
                                Ok(items) => manifest.insert_spec_array(
                                    section,
                                    key,
                                    &items,
                                    source_label,
                                    source_key,
                                    &mut diagnostics,
                                ),
                                Err(err) => diagnostics.push(CompatDiagnostic {
                                    key: format!("spec_arr:{source_key}:{key}"),
                                    message: format!(
                                        "invalid skip spec array for '{key}' in '{source_label}' (line {line_no}): {err}"
                                    ),
                                }),
                            }
                        } else {
                            pending_array =
                                Some((section, key.to_owned(), line_no, value.to_owned()));
                        }
                    } else if let Some(spec_str) = parse_toml_quoted_string(value) {
                        manifest.insert_spec_str(
                            section,
                            key,
                            &spec_str,
                            source_label,
                            source_key,
                            &mut diagnostics,
                        );
                    } else {
                        diagnostics.push(CompatDiagnostic {
                            key: format!("spec:{source_key}:{key}"),
                            message: format!(
                                "invalid skip spec value for '{key}' in '{source_label}' (line {line_no}); expected quoted string or string array"
                            ),
                        });
                    }
                }
                TomlSection::Root => {
                    diagnostics.push(CompatDiagnostic {
                        key: format!("root_key:{source_key}:{key}"),
                        message: format!(
                            "ignoring key '{key}' outside any compat manifest section in '{source_label}' (line {line_no})"
                        ),
                    });
                }
                TomlSection::Unknown => {}
            }
        }

        if let Some((_, key, _, _)) = pending_array {
            diagnostics.push(CompatDiagnostic {
                key: format!("unterminated_array:{source_key}:{key}"),
                message: format!(
                    "unterminated array for '{key}' in compat manifest '{source_label}'"
                ),
            });
        }

        (manifest, diagnostics)
    }

    /// Parse a JSON compat manifest, emitting deduplicated warnings for invalid entries.
    pub fn parse_json(input: &str) -> Self {
        let (manifest, diags) = Self::parse_json_with_diagnostics(input, "inline.json");
        emit_diagnostics(&diags);
        manifest
    }

    /// Parse a JSON compat manifest and return both the valid entries and collected diagnostics.
    pub fn parse_json_with_diagnostics(
        input: &str,
        source_label: &str,
    ) -> (Self, Vec<CompatDiagnostic>) {
        Self::parse_json_with_source(input, source_label, source_label)
    }

    fn parse_json_with_source(
        input: &str,
        source_label: &str,
        source_key: &str,
    ) -> (Self, Vec<CompatDiagnostic>) {
        let input = input.strip_prefix('\u{FEFF}').unwrap_or(input);
        let mut manifest = Self::default();
        let mut diagnostics = Vec::new();

        let root = match JsonParser::new(input).parse_root() {
            Ok(val) => val,
            Err(err) => {
                diagnostics.push(CompatDiagnostic {
                    key: format!("json_syntax:{source_key}"),
                    message: format!("invalid JSON in compat manifest '{source_label}': {err}"),
                });
                return (manifest, diagnostics);
            }
        };

        let JsonValue::Object(top) = root else {
            diagnostics.push(CompatDiagnostic {
                key: format!("json_root:{source_key}"),
                message: format!(
                    "compat manifest '{source_label}' root must be a JSON object"
                ),
            });
            return (manifest, diagnostics);
        };

        for (section_name, section_val) in top {
            match section_name.as_str() {
                "block_state_counts" => {
                    let JsonValue::Object(entries) = section_val else {
                        diagnostics.push(CompatDiagnostic {
                            key: format!("json_section:{source_key}:block_state_counts"),
                            message: format!(
                                "'block_state_counts' in '{source_label}' must be a JSON object"
                            ),
                        });
                        continue;
                    };
                    for (key, val) in entries {
                        match val {
                            JsonValue::Integer(n) => {
                                manifest.insert_block_state_count_i64(
                                    &key,
                                    n,
                                    source_label,
                                    source_key,
                                    &mut diagnostics,
                                );
                            }
                            _ => {
                                diagnostics.push(CompatDiagnostic {
                                    key: format!("block_count:{source_key}:{key}"),
                                    message: format!(
                                        "invalid block state count for '{key}' in '{source_label}'; expected positive integer"
                                    ),
                                });
                            }
                        }
                    }
                }
                "command_argument_skippers" | "data_component_skippers" => {
                    let section = if section_name == "command_argument_skippers" {
                        TomlSection::CommandArgumentSkippers
                    } else {
                        TomlSection::DataComponentSkippers
                    };
                    let JsonValue::Object(entries) = section_val else {
                        diagnostics.push(CompatDiagnostic {
                            key: format!("json_section:{source_key}:{section_name}"),
                            message: format!(
                                "'{section_name}' in '{source_label}' must be a JSON object"
                            ),
                        });
                        continue;
                    };
                    for (key, val) in entries {
                        match val {
                            JsonValue::String(s) => {
                                manifest.insert_spec_str(
                                    section,
                                    &key,
                                    &s,
                                    source_label,
                                    source_key,
                                    &mut diagnostics,
                                );
                            }
                            JsonValue::Array(arr) => {
                                let mut items = Vec::with_capacity(arr.len());
                                let mut valid = true;
                                for elem in arr {
                                    if let JsonValue::String(s) = elem {
                                        items.push(s);
                                    } else {
                                        valid = false;
                                        break;
                                    }
                                }
                                if valid {
                                    manifest.insert_spec_array(
                                        section,
                                        &key,
                                        &items,
                                        source_label,
                                        source_key,
                                        &mut diagnostics,
                                    );
                                } else {
                                    diagnostics.push(CompatDiagnostic {
                                        key: format!("spec:{source_key}:{key}"),
                                        message: format!(
                                            "invalid skip spec array for '{key}' in '{source_label}'; all elements must be strings"
                                        ),
                                    });
                                }
                            }
                            _ => {
                                diagnostics.push(CompatDiagnostic {
                                    key: format!("spec:{source_key}:{key}"),
                                    message: format!(
                                        "invalid skip spec for '{key}' in '{source_label}'; expected string or string array"
                                    ),
                                });
                            }
                        }
                    }
                }
                other => {
                    diagnostics.push(CompatDiagnostic {
                        key: format!("section:{source_key}:{other}"),
                        message: format!(
                            "ignoring unknown compat manifest key '{other}' in '{source_label}'"
                        ),
                    });
                }
            }
        }

        (manifest, diagnostics)
    }

    fn insert_block_state_count_str(
        &mut self,
        key: &str,
        raw_val: &str,
        source_label: &str,
        source_key: &str,
        diagnostics: &mut Vec<CompatDiagnostic>,
    ) {
        let cleaned: String = raw_val.chars().filter(|&c| c != '_').collect();
        match cleaned.parse::<i64>() {
            Ok(n) => {
                self.insert_block_state_count_i64(key, n, source_label, source_key, diagnostics)
            }
            Err(_) => diagnostics.push(CompatDiagnostic {
                key: format!("block_count:{source_key}:{key}"),
                message: format!(
                    "invalid block state count '{raw_val}' for '{key}' in '{source_label}'"
                ),
            }),
        }
    }

    fn insert_block_state_count_i64(
        &mut self,
        key: &str,
        n: i64,
        source_label: &str,
        source_key: &str,
        diagnostics: &mut Vec<CompatDiagnostic>,
    ) {
        let Some(id) = validate_modded_resource_id(key) else {
            diagnostics.push(CompatDiagnostic {
                key: format!("resource_id:{source_key}:{key}"),
                message: format!(
                    "invalid or vanilla resource ID '{key}' in block_state_counts ('{source_label}')"
                ),
            });
            return;
        };
        if n < 1 || n > i64::from(MAX_BLOCK_STATE_COUNT) {
            diagnostics.push(CompatDiagnostic {
                key: format!("block_count_range:{source_key}:{id}"),
                message: format!(
                    "out-of-range block state count {n} for '{id}' in '{source_label}' (must be 1..={MAX_BLOCK_STATE_COUNT})"
                ),
            });
            return;
        }
        self.block_state_counts.insert(id, n as u32);
    }

    fn insert_spec_str(
        &mut self,
        section: TomlSection,
        key: &str,
        raw_spec: &str,
        source_label: &str,
        source_key: &str,
        diagnostics: &mut Vec<CompatDiagnostic>,
    ) {
        let Some(id) = validate_modded_resource_id(key) else {
            diagnostics.push(CompatDiagnostic {
                key: format!("resource_id:{source_key}:{key}"),
                message: format!(
                    "invalid or vanilla resource ID '{key}' in '{source_label}'"
                ),
            });
            return;
        };
        let Some(spec) = WireSkipSpec::parse_str(raw_spec) else {
            diagnostics.push(CompatDiagnostic {
                key: format!("skip_spec:{source_key}:{id}:{raw_spec}"),
                message: format!(
                    "unknown or invalid skip spec '{raw_spec}' for '{id}' in '{source_label}'"
                ),
            });
            return;
        };
        self.insert_parsed_spec(section, id, spec);
    }

    fn insert_spec_array(
        &mut self,
        section: TomlSection,
        key: &str,
        items: &[String],
        source_label: &str,
        source_key: &str,
        diagnostics: &mut Vec<CompatDiagnostic>,
    ) {
        let Some(id) = validate_modded_resource_id(key) else {
            diagnostics.push(CompatDiagnostic {
                key: format!("resource_id:{source_key}:{key}"),
                message: format!(
                    "invalid or vanilla resource ID '{key}' in '{source_label}'"
                ),
            });
            return;
        };
        let Some(spec) = WireSkipSpec::parse_slice(items) else {
            diagnostics.push(CompatDiagnostic {
                key: format!("skip_spec_arr:{source_key}:{id}"),
                message: format!(
                    "invalid composite skip spec for '{id}' in '{source_label}'"
                ),
            });
            return;
        };
        self.insert_parsed_spec(section, id, spec);
    }

    fn insert_parsed_spec(&mut self, section: TomlSection, id: String, spec: WireSkipSpec) {
        match section {
            TomlSection::CommandArgumentSkippers => {
                self.command_argument_skippers.insert(id, spec);
            }
            TomlSection::DataComponentSkippers => {
                self.data_component_skippers.insert(id, spec);
            }
            TomlSection::Root | TomlSection::BlockStateCounts | TomlSection::Unknown => {}
        }
    }
}

/// Register a loaded [`CompatManifest`] with `sunrise_neoforge_bridge::api` using fallback hooks
/// so dedicated namespace-specific addons always take higher precedence regardless of mod load order.
pub fn register_compat_manifest(manifest: CompatManifest) {
    if manifest.is_empty() {
        return;
    }

    let block_count = manifest.block_state_counts.len();
    let cmd_count = manifest.command_argument_skippers.len();
    let comp_count = manifest.data_component_skippers.len();
    let shared = Arc::new(manifest);

    if block_count > 0 {
        let blocks = Arc::clone(&shared);
        api::register_fallback_block_state_schema(move |resource_id: &str| {
            let count = *blocks.block_state_counts.get(resource_id)?;
            Some(synthesize_count_schema(count))
        });
    }

    if cmd_count > 0 {
        let cmds = Arc::clone(&shared);
        api::register_fallback_command_argument_skipper(
            move |resource_id: &str, remaining: &[u8]| {
                let spec = cmds.command_argument_skippers.get(resource_id)?;
                spec.skip(remaining)
            },
        );
    }

    if comp_count > 0 {
        let comps = Arc::clone(&shared);
        api::register_fallback_data_component_decoder(
            move |resource_id: &str, remaining: &[u8]| {
                let spec = comps.data_component_skippers.get(resource_id)?;
                spec.skip(remaining).map(DecodedComponent::skip)
            },
        );
    }

    eprintln!(
        "[force-join][compat] registered manifest entries: {block_count} block_state_counts, {cmd_count} command_argument_skippers, {comp_count} data_component_skippers"
    );
}

/// Build a compact [`BlockStatePropertyDef`] list whose value-count product equals `count`.
///
/// For `count == 1`, returns an empty schema (product = `1`). For larger counts, factors `count`
/// into small radices so large state counts do not allocate thousands of property value strings.
pub(crate) fn synthesize_count_schema(count: u32) -> Vec<BlockStatePropertyDef> {
    if count <= 1 {
        return Vec::new();
    }
    if count <= 64 {
        return vec![BlockStatePropertyDef::new(
            "_state",
            (0..count).map(|i| i.to_string()),
        )];
    }

    // Factor into prime factors, then greedily combine adjacent factors up to <= 32.
    let mut primes = Vec::new();
    let mut rem = count;
    let mut d = 2u32;
    while d.saturating_mul(d) <= rem {
        while rem % d == 0 {
            primes.push(d);
            rem /= d;
        }
        d += if d == 2 { 1 } else { 2 };
    }
    if rem > 1 {
        primes.push(rem);
    }

    let mut radices: Vec<u32> = Vec::new();
    for p in primes {
        if let Some(last) = radices.last_mut()
            && last.saturating_mul(p) <= 32
        {
            *last *= p;
        } else {
            radices.push(p);
        }
    }

    radices
        .into_iter()
        .enumerate()
        .map(|(idx, radix)| {
            BlockStatePropertyDef::new(
                format!("_state_{idx}"),
                (0..radix).map(|i| i.to_string()),
            )
        })
        .collect()
}

/// Validate a modded Minecraft `"namespace:path"` resource identifier (rejecting vanilla `"minecraft:*"`).
pub fn validate_modded_resource_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    let (ns, path) = trimmed.split_once(':')?;
    if ns.is_empty() || path.is_empty() || ns == "minecraft" {
        return None;
    }
    let valid_ns = ns
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.'));
    let valid_path = path.bytes().all(|b| {
        b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.' | b'/')
    });
    (valid_ns && valid_path).then_some(trimmed)
}

fn discover_manifest_paths(cfg: &ModConfig, config_path: Option<&Path>) -> Vec<PathBuf> {
    let mut base_dirs: Vec<PathBuf> = Vec::new();
    if let Some(cfg_path) = config_path {
        let dir = cfg_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        base_dirs.push(dir);
    } else {
        base_dirs.extend(candidate_config_dirs());
    }

    let file_names: &[&str] = if crate::target::TARGET.is_horizon_779() {
        &[
            "sunrise-force-join-neoforge-compat.toml",
            "sunrise-force-join-neoforge-compat.json",
            "horizon-force-join-neoforge-compat.toml",
            "horizon-force-join-neoforge-compat.json",
        ]
    } else {
        &[
            "sunrise-force-join-neoforge-compat.toml",
            "sunrise-force-join-neoforge-compat.json",
        ]
    };

    let dir_names: &[&str] = if crate::target::TARGET.is_horizon_779() {
        &[
            "sunrise-force-join-neoforge-compat",
            "horizon-force-join-neoforge-compat",
        ]
    } else {
        &["sunrise-force-join-neoforge-compat"]
    };

    let mut discovered = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut push_unique = |path: PathBuf| {
        let key = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if seen.insert(key) {
            discovered.push(path);
        }
    };

    // 1. Auto-discovered single files and drop-in directories (lowest priority first so
    //    higher-priority directories override lower-priority ones when merged).
    for dir in base_dirs.iter().rev() {
        for name in file_names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                push_unique(candidate);
            }
        }
        for subdir_name in dir_names {
            let subdir = dir.join(subdir_name);
            if let Ok(entries) = fs::read_dir(&subdir) {
                let mut files: Vec<PathBuf> = entries
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| {
                        p.is_file()
                            && p.extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(|ext| {
                                    ext.eq_ignore_ascii_case("toml")
                                        || ext.eq_ignore_ascii_case("json")
                                })
                    })
                    .collect();
                files.sort();
                for file in files {
                    push_unique(file);
                }
            }
        }
    }

    // 2. Explicit `compat_manifests = [...]` entries from config (highest priority among manifests).
    let explicit_base = base_dirs
        .first()
        .cloned()
        .unwrap_or_else(|| PathBuf::from("."));
    for entry in &cfg.compat_manifests {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        let raw_path = PathBuf::from(trimmed);
        let resolved = if raw_path.is_absolute() {
            raw_path
        } else {
            explicit_base.join(raw_path)
        };
        push_unique(resolved);
    }

    discovered
}

fn emit_diagnostics(diagnostics: &[CompatDiagnostic]) {
    for diag in diagnostics {
        warn_once(&diag.key, &diag.message);
    }
}

fn warn_once(key: &str, message: &str) {
    static SEEN: OnceLock<Mutex<(HashSet<String>, bool)>> = OnceLock::new();
    let state = SEEN.get_or_init(|| Mutex::new((HashSet::new(), false)));
    if let Ok(mut guard) = state.lock() {
        if guard.0.contains(key) {
            return;
        }
        if guard.0.len() >= MAX_WARN_KEYS {
            if !guard.1 {
                guard.1 = true;
                eprintln!(
                    "[force-join][compat] warning: reached diagnostic limit ({MAX_WARN_KEYS}); suppressing further compat manifest warnings"
                );
            }
            return;
        }
        guard.0.insert(key.to_owned());
    }
    eprintln!("[force-join][compat] warning: {message}");
}

// ===========================================================================
// Minimal 1.21.1 wire & network NBT reader
// ===========================================================================

struct WireReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> WireReader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn position(&self) -> usize {
        self.pos
    }

    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        if end > self.buf.len() {
            return None;
        }
        let slice = &self.buf[self.pos..end];
        self.pos = end;
        Some(slice)
    }

    fn skip(&mut self, n: usize) -> Option<()> {
        let _ = self.bytes(n)?;
        Some(())
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.bytes(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        let b = self.bytes(2)?;
        Some(u16::from_be_bytes([b[0], b[1]]))
    }

    fn i32(&mut self) -> Option<i32> {
        let b = self.bytes(4)?;
        Some(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn varint(&mut self) -> Option<i32> {
        let mut result: u32 = 0;
        for shift in (0..35).step_by(7) {
            let b = self.u8()?;
            result |= u32::from(b & 0x7F) << shift;
            if (b & 0x80) == 0 {
                return Some(result as i32);
            }
        }
        None
    }

    fn varlong(&mut self) -> Option<i64> {
        let mut result: u64 = 0;
        for shift in (0..70).step_by(7) {
            let b = self.u8()?;
            result |= u64::from(b & 0x7F) << shift;
            if (b & 0x80) == 0 {
                return Some(result as i64);
            }
        }
        None
    }
}

fn skip_network_nbt(r: &mut WireReader<'_>, require_compound: bool) -> Option<()> {
    let root_tag = r.u8()?;
    if root_tag == 0 {
        return Some(());
    }
    if require_compound && root_tag != 10 {
        return None;
    }
    skip_nbt_payload(r, root_tag, 0)
}

fn skip_nbt_payload(r: &mut WireReader<'_>, tag: u8, depth: usize) -> Option<()> {
    if depth > MAX_NBT_DEPTH {
        return None;
    }
    match tag {
        0 => Some(()),
        1 => r.skip(1),
        2 => r.skip(2),
        3 | 5 => r.skip(4),
        4 | 6 => r.skip(8),
        7 => {
            let len = r.i32()?;
            if len < 0 || len as usize > MAX_NBT_CONTAINER_LEN {
                return None;
            }
            r.skip(len as usize)
        }
        8 => {
            let len = r.u16()? as usize;
            r.skip(len)
        }
        9 => {
            let elem_tag = r.u8()?;
            let len = r.i32()?;
            if len <= 0 {
                return Some(());
            }
            if elem_tag == 0 {
                return None;
            }
            let len = len as usize;
            if len > MAX_NBT_CONTAINER_LEN {
                return None;
            }
            for _ in 0..len {
                skip_nbt_payload(r, elem_tag, depth + 1)?;
            }
            Some(())
        }
        10 => loop {
            let child_tag = r.u8()?;
            if child_tag == 0 {
                return Some(());
            }
            let name_len = r.u16()? as usize;
            r.skip(name_len)?;
            skip_nbt_payload(r, child_tag, depth + 1)?;
        },
        11 => {
            let len = r.i32()?;
            if len < 0 || len as usize > MAX_NBT_CONTAINER_LEN {
                return None;
            }
            r.skip((len as usize).checked_mul(4)?)
        }
        12 => {
            let len = r.i32()?;
            if len < 0 || len as usize > MAX_NBT_CONTAINER_LEN {
                return None;
            }
            r.skip((len as usize).checked_mul(8)?)
        }
        _ => None,
    }
}

// ===========================================================================
// Zero-dependency TOML helpers
// ===========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TomlSection {
    Root,
    BlockStateCounts,
    CommandArgumentSkippers,
    DataComponentSkippers,
    Unknown,
}

fn strip_toml_comment(line: &str) -> &str {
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

fn split_toml_key_value(line: &str) -> Option<(String, &str)> {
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

fn parse_toml_quoted_string(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        let mut out = String::with_capacity(rest.len());
        let mut chars = rest.chars();
        let mut closed = false;
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next()? {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
                continue;
            }
            if ch == '"' {
                closed = true;
                break;
            }
            out.push(ch);
        }
        if !closed || !chars.as_str().trim().is_empty() {
            return None;
        }
        return Some(out);
    }
    if let Some(rest) = trimmed.strip_prefix('\'') {
        let (inner, trailing) = rest.split_once('\'')?;
        if !trailing.trim().is_empty() {
            return None;
        }
        return Some(inner.to_owned());
    }
    None
}

fn find_unquoted_char(s: &str, target: char) -> Option<usize> {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match quote {
            Some('"') if ch == '\\' => escaped = true,
            Some(q) if ch == q => quote = None,
            Some(_) => {}
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch == target => return Some(idx),
            None => {}
        }
    }
    None
}

fn parse_toml_string_array(raw: &str) -> Result<Vec<String>, &'static str> {
    let trimmed = raw.trim();
    let Some(rest) = trimmed.strip_prefix('[') else {
        return Err("expected '[' to start array");
    };
    let Some(close_idx) = find_unquoted_char(rest, ']') else {
        return Err("unterminated array");
    };
    let trailing = rest[close_idx + 1..].trim();
    if !trailing.is_empty() {
        return Err("unexpected trailing characters after ']'");
    }
    let inner = &rest[..close_idx];
    let mut items = Vec::new();
    let mut chars = inner.chars().peekable();

    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let Some(&delim) = chars.peek() else {
            break;
        };
        if delim != '"' && delim != '\'' {
            return Err("all array elements must be quoted strings");
        }
        chars.next();
        let mut buf = String::new();
        let mut closed = false;
        while let Some(ch) = chars.next() {
            if delim == '"' && ch == '\\' {
                match chars.next() {
                    Some('"') => buf.push('"'),
                    Some('\\') => buf.push('\\'),
                    Some('n') => buf.push('\n'),
                    Some('t') => buf.push('\t'),
                    Some(other) => {
                        buf.push('\\');
                        buf.push(other);
                    }
                    None => return Err("unterminated escape sequence in array string"),
                }
                continue;
            }
            if ch == delim {
                closed = true;
                break;
            }
            buf.push(ch);
        }
        if !closed {
            return Err("unterminated string in array");
        }
        if buf.is_empty() {
            return Err("empty string element in array");
        }
        items.push(buf);

        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        match chars.peek() {
            Some(',') => {
                chars.next();
            }
            None => break,
            Some(_) => return Err("expected ',' or ']' after array element"),
        }
    }

    Ok(items)
}

// ===========================================================================
// Zero-dependency JSON parser
// ===========================================================================

enum JsonValue {
    Null,
    Bool,
    Integer(i64),
    Float,
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn parse_root(&mut self) -> Result<JsonValue, &'static str> {
        self.skip_ws();
        let val = self.parse_value(0)?;
        self.skip_ws();
        if self.pos != self.bytes.len() {
            return Err("trailing characters after JSON root");
        }
        Ok(val)
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, &'static str> {
        if depth > MAX_JSON_DEPTH {
            return Err("JSON nesting depth exceeded");
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'"') => self.parse_string().map(JsonValue::String),
            Some(b't') => self.expect_literal(b"true").map(|()| JsonValue::Bool),
            Some(b'f') => self.expect_literal(b"false").map(|()| JsonValue::Bool),
            Some(b'n') => self.expect_literal(b"null").map(|()| JsonValue::Null),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(_) => Err("unexpected token in JSON"),
            None => Err("unexpected end of JSON input"),
        }
    }

    fn expect_literal(&mut self, lit: &[u8]) -> Result<(), &'static str> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err("invalid JSON literal")
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, &'static str> {
        self.pos += 1; // '{'
        self.skip_ws();
        let mut entries = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(entries));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err("expected string key in JSON object");
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err("expected ':' after JSON object key");
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(entries));
                }
                _ => return Err("expected ',' or '}' in JSON object"),
            }
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, &'static str> {
        self.pos += 1; // '['
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            let val = self.parse_value(depth)?;
            items.push(val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(items));
                }
                _ => return Err("expected ',' or ']' in JSON array"),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, &'static str> {
        self.pos += 1; // '"'
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = self.peek().ok_or("unterminated JSON escape")?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                return Err("unpaired high surrogate in JSON string");
                            }
                            self.pos += 2;
                            let low = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err("invalid low surrogate in JSON string");
                            }
                            let cp = 0x10000
                                + ((u32::from(code) - 0xD800) << 10)
                                + (u32::from(low) - 0xDC00);
                            let ch = char::from_u32(cp)
                                .ok_or("invalid unicode surrogate pair in JSON string")?;
                            out.push(ch);
                        } else if let Some(ch) = char::from_u32(u32::from(code)) {
                            out.push(ch);
                        } else {
                            return Err("invalid unicode escape in JSON string");
                        }
                    }
                    _ => return Err("invalid escape sequence in JSON string"),
                }
            } else if b < 0x20 {
                return Err("unescaped control character in JSON string");
            } else {
                let start = self.pos;
                while self.pos < self.bytes.len()
                    && !matches!(self.bytes[self.pos], b'"' | b'\\' | 0x00..=0x1F)
                {
                    self.pos += 1;
                }
                let s = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|_| "invalid UTF-8 in JSON string")?;
                out.push_str(s);
            }
        }
        Err("unterminated JSON string")
    }

    fn parse_hex4(&mut self) -> Result<u16, &'static str> {
        if self.pos + 4 > self.bytes.len() {
            return Err("truncated \\uXXXX escape in JSON string");
        }
        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
            .map_err(|_| "invalid \\uXXXX escape")?;
        self.pos += 4;
        u16::from_str_radix(hex, 16).map_err(|_| "invalid hex in \\uXXXX escape")
    }

    fn parse_number(&mut self) -> Result<JsonValue, &'static str> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let mut has_digits = false;
        while let Some(b'0'..=b'9') = self.peek() {
            has_digits = true;
            self.pos += 1;
        }
        if !has_digits {
            return Err("invalid JSON number");
        }
        let mut is_float = false;
        if self.peek() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            let mut frac_digits = false;
            while let Some(b'0'..=b'9') = self.peek() {
                frac_digits = true;
                self.pos += 1;
            }
            if !frac_digits {
                return Err("invalid JSON fraction");
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let mut exp_digits = false;
            while let Some(b'0'..=b'9') = self.peek() {
                exp_digits = true;
                self.pos += 1;
            }
            if !exp_digits {
                return Err("invalid JSON exponent");
            }
        }
        if is_float {
            Ok(JsonValue::Float)
        } else {
            let text = std::str::from_utf8(&self.bytes[start..self.pos])
                .map_err(|_| "invalid JSON integer")?;
            let n = text.parse::<i64>().map_err(|_| "JSON integer overflow")?;
            Ok(JsonValue::Integer(n))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn parses_toml_manifest_all_sections_and_composites() {
        let toml = r#"
            # Pack compatibility manifest
            [block_state_counts]
            "create:cogwheel" = 6
            "farmersdelight:tomatoes" = 4_096

            [command_argument_skippers]
            "ponder:config_path" = "singleton"
            "mymod:enum_arg" = "utf_string"
            "mymod:pair_arg" = ["varint", "bool"]
            "mymod:plus_arg" = "varint+utf_string"

            [data_component_skippers]
            "omnicrossbow:honey_slick" = "bool"
            "create:banktank_air" = "varint"
            "sophisticatedcore:render_info_tag" = "nbt_compound"
            "mymod:fixed_blob" = "fixed:12"
            "mymod:multi" = [
                "uuid",
                "block_pos",
            ]
        "#;

        let (manifest, diags) = CompatManifest::parse_toml_with_diagnostics(toml, "test.toml");
        assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
        assert_eq!(manifest.block_state_counts.get("create:cogwheel"), Some(&6));
        assert_eq!(
            manifest.block_state_counts.get("farmersdelight:tomatoes"),
            Some(&4_096)
        );
        assert_eq!(
            manifest.command_argument_skippers.get("ponder:config_path"),
            Some(&WireSkipSpec {
                ops: vec![WireSkipOp::Unit]
            })
        );
        assert_eq!(
            manifest.command_argument_skippers.get("mymod:pair_arg"),
            Some(&WireSkipSpec {
                ops: vec![WireSkipOp::VarInt, WireSkipOp::Bool]
            })
        );
        assert_eq!(
            manifest.command_argument_skippers.get("mymod:plus_arg"),
            Some(&WireSkipSpec {
                ops: vec![WireSkipOp::VarInt, WireSkipOp::UtfString]
            })
        );
        assert_eq!(
            manifest
                .data_component_skippers
                .get("omnicrossbow:honey_slick"),
            Some(&WireSkipSpec {
                ops: vec![WireSkipOp::Bool]
            })
        );
        assert_eq!(
            manifest
                .data_component_skippers
                .get("sophisticatedcore:render_info_tag"),
            Some(&WireSkipSpec {
                ops: vec![WireSkipOp::NbtCompound]
            })
        );
        assert_eq!(
            manifest.data_component_skippers.get("mymod:fixed_blob"),
            Some(&WireSkipSpec {
                ops: vec![WireSkipOp::FixedBytes(12)]
            })
        );
        assert_eq!(
            manifest.data_component_skippers.get("mymod:multi"),
            Some(&WireSkipSpec {
                ops: vec![WireSkipOp::Uuid, WireSkipOp::BlockPos]
            })
        );
    }

    #[test]
    fn parses_json_manifest_and_skips_invalid_entries_safely() {
        let json = r#"{
            "block_state_counts": {
                "create:cogwheel": 6,
                "minecraft:stone": 1,
                "badmod:zero": 0,
                "badmod:huge": 999999,
                "badmod:str": "nope"
            },
            "command_argument_skippers": {
                "ponder:config_path": "singleton",
                "badmod:unknown": "not_a_real_type"
            },
            "data_component_skippers": {
                "omnicrossbow:honey_slick": "bool",
                "mymod:composite": ["varint", "string"],
                "no_colon": "int"
            },
            "unknown_section": {}
        }"#;

        let (manifest, diags) = CompatManifest::parse_json_with_diagnostics(json, "test.json");
        assert_eq!(manifest.block_state_counts.len(), 1);
        assert_eq!(manifest.block_state_counts.get("create:cogwheel"), Some(&6));
        assert_eq!(manifest.command_argument_skippers.len(), 1);
        assert_eq!(manifest.data_component_skippers.len(), 2);
        assert_eq!(diags.len(), 7, "expected 7 diagnostics, got: {diags:?}");

        // Invalid JSON syntax fails safely without panicking.
        let (bad, bad_diags) = CompatManifest::parse_json_with_diagnostics("{not json", "bad.json");
        assert!(bad.is_empty());
        assert_eq!(bad_diags.len(), 1);
    }

    #[test]
    fn wire_skip_specs_consume_exact_bytes_and_reject_truncated_payloads() {
        // unit / singleton
        assert_eq!(WireSkipSpec::parse_str("unit").unwrap().skip(&[0xAA]), Some(0));
        assert_eq!(WireSkipSpec::parse_str("singleton").unwrap().skip(&[]), Some(0));

        // bool, int, float, varlong, uuid, block_pos
        assert_eq!(WireSkipSpec::parse_str("bool").unwrap().skip(&[1, 99]), Some(1));
        assert_eq!(WireSkipSpec::parse_str("bool").unwrap().skip(&[]), None);
        assert_eq!(WireSkipSpec::parse_str("int").unwrap().skip(&[0, 0, 0, 42, 7]), Some(4));
        assert_eq!(WireSkipSpec::parse_str("int").unwrap().skip(&[0, 0, 0]), None);
        assert_eq!(WireSkipSpec::parse_str("float").unwrap().skip(&[0; 5]), Some(4));
        assert_eq!(WireSkipSpec::parse_str("varint").unwrap().skip(&[0xAC, 0x02, 0xFF]), Some(2));
        assert_eq!(WireSkipSpec::parse_str("varint").unwrap().skip(&[0x80, 0x80, 0x80, 0x80, 0x80]), None);
        assert_eq!(WireSkipSpec::parse_str("varlong").unwrap().skip(&[0x80, 0x01, 0xFF]), Some(2));
        assert_eq!(WireSkipSpec::parse_str("uuid").unwrap().skip(&[0; 20]), Some(16));
        assert_eq!(WireSkipSpec::parse_str("block_pos").unwrap().skip(&[0; 10]), Some(8));
        assert_eq!(WireSkipSpec::parse_str("fixed:5").unwrap().skip(&[0; 9]), Some(5));
        assert_eq!(WireSkipSpec::parse_str("fixed:5").unwrap().skip(&[0; 4]), None);

        // utf_string / string
        let mut s = vec![5u8];
        s.extend_from_slice(b"hello");
        s.push(0xEE);
        assert_eq!(WireSkipSpec::parse_str("utf_string").unwrap().skip(&s), Some(6));
        assert_eq!(WireSkipSpec::parse_str("string").unwrap().skip(&[5, b'h', b'i']), None);
        assert_eq!(WireSkipSpec::parse_str("string").unwrap().skip(&[2, 0xFF, 0xFE]), None);

        // nbt_compound: empty (TAG_End)
        assert_eq!(WireSkipSpec::parse_str("nbt_compound").unwrap().skip(&[0x00, 0x99]), Some(1));
        // nbt_compound: rejects non-compound root tag
        assert_eq!(WireSkipSpec::parse_str("nbt_compound").unwrap().skip(&[0x03, 0, 0, 0, 1]), None);
        // nbt_compound: nested compound with int, string, list of bytes, and trailing marker
        let mut nbt = vec![
            10, // root TAG_Compound (unnamed in 1.21.1 network NBT)
            3, 0, 1, b'x', 0, 0, 0, 7, // TAG_Int "x" = 7
            8, 0, 1, b's', 0, 2, b'o', b'k', // TAG_String "s" = "ok"
            9, 0, 1, b'l', 1, 0, 0, 0, 2, 11, 22, // TAG_List<Byte> "l" = [11, 22]
            0, // TAG_End
        ];
        let expected_len = nbt.len();
        nbt.push(0xDE); // trailing byte belonging to next component
        assert_eq!(
            WireSkipSpec::parse_str("nbt_compound").unwrap().skip(&nbt),
            Some(expected_len)
        );
        // truncated NBT fails safely
        assert_eq!(
            WireSkipSpec::parse_str("nbt_compound")
                .unwrap()
                .skip(&nbt[..expected_len - 1]),
            None
        );

        // composite spec
        let mut comp = vec![0x01]; // varint 1
        comp.push(3);
        comp.extend_from_slice(b"abc");
        comp.push(1); // bool true
        comp.push(0xFE); // trailing
        let spec = WireSkipSpec::parse_slice(&["varint", "utf_string", "bool"]).unwrap();
        assert_eq!(spec.skip(&comp), Some(6));
    }

    #[test]
    fn synthesize_count_schema_matches_exact_state_count() {
        for count in [1, 2, 3, 6, 16, 64, 65, 97, 256, 257, 1000, 1024, 4096, 65_536] {
            let schema = synthesize_count_schema(count);
            let product: u32 = schema.iter().map(|p| p.values.len() as u32).product();
            assert_eq!(product, count, "mismatch for count={count}");
        }
    }

    #[test]
    fn loads_and_merges_multiple_manifests_from_disk() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("sfjn-compat-test-{nanos}"));
        let dropin = dir.join("sunrise-force-join-neoforge-compat");
        fs::create_dir_all(&dropin).unwrap();

        let cfg_path = dir.join("sunrise-force-join-neoforge.toml");
        fs::write(&cfg_path, "compat_manifests = [\"override.json\"]\n").unwrap();

        fs::write(
            dir.join("sunrise-force-join-neoforge-compat.toml"),
            "[block_state_counts]\n\"mod_a:block\" = 4\n\"mod_a:overridden\" = 2\n",
        )
        .unwrap();
        fs::write(
            dropin.join("01-extra.json"),
            r#"{"command_argument_skippers":{"ponder:config_path":"singleton"}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("override.json"),
            r#"{"block_state_counts":{"mod_a:overridden":8},"data_component_skippers":{"omnicrossbow:honey_slick":"bool"}}"#,
        )
        .unwrap();

        let cfg = ModConfig::parse_toml(&fs::read_to_string(&cfg_path).unwrap());
        let paths = discover_manifest_paths(&cfg, Some(&cfg_path));
        let (manifest, diags) = CompatManifest::load_from_paths(&paths);
        assert!(diags.is_empty(), "unexpected diags: {diags:?}");
        assert_eq!(manifest.block_state_counts.get("mod_a:block"), Some(&4));
        assert_eq!(
            manifest.block_state_counts.get("mod_a:overridden"),
            Some(&8)
        );
        assert!(
            manifest
                .command_argument_skippers
                .contains_key("ponder:config_path")
        );
        assert!(
            manifest
                .data_component_skippers
                .contains_key("omnicrossbow:honey_slick")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_non_empty_tag_end_nbt_list_and_accepts_empty_one() {
        // TAG_List (9) of TAG_End (0) with length 0 is valid (empty list).
        let empty_list = [9u8, 0, 0, 0, 0, 0, 0xAA];
        assert_eq!(
            WireSkipSpec::parse_str("nbt_tag").unwrap().skip(&empty_list),
            Some(6)
        );
        // TAG_List (9) of TAG_End (0) with length > 0 is malformed and must be rejected.
        let bad_list = [9u8, 0, 0, 0x0F, 0x42, 0x40];
        assert_eq!(
            WireSkipSpec::parse_str("nbt_tag").unwrap().skip(&bad_list),
            None
        );
    }

    #[test]
    fn toml_rejects_malformed_arrays_root_keys_and_handles_bom_and_json_surrogates() {
        let toml = "\u{FEFF}            stray_root_key = 1\n            [command_argument_skippers]\n            \"mymod:valid\" = [\"varint\", \"bool\"]\n            \"mymod:bad_num\" = [\"varint\", 123]\n            \"mymod:bad_empty\" = [\"varint\", \"\"]\n            \"mymod:bad_bracket\" = [\"varint\", \"bad]op\"]\n";
        let (manifest, diags) = CompatManifest::parse_toml_with_diagnostics(toml, "edge.toml");
        assert_eq!(manifest.command_argument_skippers.len(), 1);
        assert!(manifest.command_argument_skippers.contains_key("mymod:valid"));
        assert_eq!(diags.len(), 4, "expected 4 diagnostics, got: {diags:?}");

        // UTF-8 BOM + UTF-16 surrogate pair in JSON metadata must parse cleanly.
        let json = "\u{FEFF}{\"_note\": \"\\uD83D\\uDE00\", \"block_state_counts\": {\"mymod:ok\": 3}}";
        let (jmanifest, jdiags) = CompatManifest::parse_json_with_diagnostics(json, "bom.json");
        assert_eq!(jmanifest.block_state_counts.get("mymod:ok"), Some(&3));
        assert_eq!(jdiags.len(), 1);
    }

    #[test]
    fn unterminated_array_does_not_swallow_following_section_and_rejects_escaped_quote() {
        let toml = r#"
            [command_argument_skippers]
            "mymod:broken" = [
                "varint",

            [data_component_skippers]
            "mymod:good" = "bool"
            "mymod:bad_escape" = "bool\"
            "mymod:two_tokens" = "bool" "int"
        "#;
        let (manifest, diags) = CompatManifest::parse_toml_with_diagnostics(toml, "unterm.toml");
        assert!(manifest.command_argument_skippers.is_empty());
        assert_eq!(
            manifest.data_component_skippers.get("mymod:good"),
            Some(&WireSkipSpec {
                ops: vec![WireSkipOp::Bool]
            })
        );
        assert_eq!(manifest.data_component_skippers.len(), 1);
        assert_eq!(diags.len(), 3, "expected 3 diagnostics, got: {diags:?}");
    }

    #[test]
    fn duplicate_basenames_in_different_dirs_keep_distinct_diagnostic_keys() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("sfjn-compat-dedup-{nanos}"));
        let dir_a = root.join("pack-a");
        let dir_b = root.join("pack-b");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();
        let file_a = dir_a.join("compat.json");
        let file_b = dir_b.join("compat.json");
        fs::write(&file_a, "{bad").unwrap();
        fs::write(&file_b, "{bad").unwrap();

        let (_, diags) = CompatManifest::load_from_paths(&[file_a, file_b]);
        assert_eq!(diags.len(), 2);
        assert_ne!(diags[0].key, diags[1].key);

        let _ = fs::remove_dir_all(&root);
    }
}
