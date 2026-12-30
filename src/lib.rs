//! `sunrise-force-join-neoforge` — fallback force-join plugin for `sunrise_neoforge_bridge`.
//!
//! Plugs into `sunrise_neoforge_bridge::api` to supply:
//! 1. Dynamic NeoForge channel probing when a server rejects negotiation with unknown channels.
//! 2. Fallback block, item, and entity placeholder mappers for modded content not claimed by
//!    any namespace-specific addon mod.
//! 3. Optional config-driven server matching (`sunrise-force-join-neoforge.toml`) in addition
//!    to `sunrise_neoforge_bridge`'s built-in `nf://` prefix.
//! 4. AutoModpack (`automodpack:*`) Login and Configuration bypass handlers (v4 & v5).
//! 5. Data-driven TOML/JSON mod compatibility manifests (`block_state_counts`,
//!    `command_argument_skippers`, `data_component_skippers`).

pub mod automodpack;
pub mod compat;
#[cfg(test)]
mod compat_integration_tests;
pub mod config;
pub mod entity_data;
pub mod fallback;
#[cfg(test)]
mod integration_tests;
pub mod probe;
pub(crate) mod register;
pub(crate) mod target;

use mod_api::Hooks;

#[cfg(test)]
pub(crate) use register::register_bridge_hooks_with_config;

pub struct Mod;

impl Default for Mod {
    fn default() -> Self {
        register::register_bridge_hooks();
        Self
    }
}

#[mod_api::sunrise_mod]
impl Hooks for Mod {}
