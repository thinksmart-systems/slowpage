//! Linux/Omarchy material & accessibility preferences adapter.
use std::sync::{Mutex, OnceLock};

use nsh_core::GlassEffect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    Contents,
    Title,
    ImmersiveButton,
    MarginToggle,
    Menu,
    Drawer,
    WideColumn,
    MarginCard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Face {
    Solid,
    Glass,
    Vibrancy(()),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fill {
    Clear,
    Paper,
    Field,
}

#[derive(Default)]
struct AccessOverride {
    motion: Option<bool>,
    transparency: Option<bool>,
}

fn access() -> std::sync::MutexGuard<'static, AccessOverride> {
    static OVERRIDE: OnceLock<Mutex<AccessOverride>> = OnceLock::new();
    OVERRIDE
        .get_or_init(|| Mutex::new(AccessOverride::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn force_reduce_motion(value: Option<bool>) {
    access().motion = value;
}

pub(crate) fn force_reduce_transparency(value: Option<bool>) {
    access().transparency = value;
}

pub(crate) fn reduce_motion() -> bool {
    access()
        .motion
        .unwrap_or_else(|| std::env::var("SPIKE_REDUCE_MOTION").as_deref() == Ok("1"))
}

pub(crate) fn reduce_transparency() -> bool {
    access().transparency.unwrap_or(false)
}

pub(crate) fn glass_runtime() -> bool {
    false
}

pub(crate) fn base_shows() -> bool {
    false
}

pub(crate) fn glass() -> GlassEffect {
    GlassEffect::Regular
}

pub(crate) fn face(_slot: Slot) -> Face {
    Face::Solid
}

pub(crate) fn root_fill_now(_shell: bool, surface_paper: bool) -> Fill {
    if surface_paper {
        Fill::Paper
    } else {
        Fill::Field
    }
}

pub fn prove_material_host() -> Result<(), String> {
    Ok(())
}
