//! Compile-time target platform configuration (`Sunrise 26.3 / 777` vs `Horizon 26.4.1 / 779`).
//!
//! This overlay replaces `src/target.rs` when staging the Horizon package via
//! `scripts/stage_horizon.py`, selecting [`TargetKind::Horizon779`].

pub(crate) use horizon_neoforge_bridge as bridge;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum TargetKind {
    #[default]
    Sunrise777,
    Horizon779,
}

impl TargetKind {
    #[inline]
    pub(crate) const fn is_horizon_779(self) -> bool {
        matches!(self, Self::Horizon779)
    }

    #[cfg(test)]
    #[inline]
    pub(crate) const fn protocol_version(self) -> i32 {
        match self {
            Self::Sunrise777 => 777,
            Self::Horizon779 => 779,
        }
    }

    #[cfg(test)]
    #[inline]
    pub(crate) const fn payloads_channel(self) -> &'static str {
        match self {
            Self::Sunrise777 => "sunrise:payloads",
            Self::Horizon779 => "horizon:payloads",
        }
    }

    #[cfg(test)]
    #[inline]
    pub(crate) const fn menu_extra_channel(self) -> &'static str {
        match self {
            Self::Sunrise777 => "sunrise:menu_extra",
            Self::Horizon779 => "horizon:menu_extra",
        }
    }
}

pub(crate) const TARGET: TargetKind = TargetKind::Horizon779;
