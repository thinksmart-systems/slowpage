//! Annotation cards. Geometry is the 2026-11-20 22:42 set. Storage is the
//! local SQLite the route already assigned to SuperReader. A new note saves
//! through `on_return`. A card edit and a card reply save through `submit_card`.
//! This module does not call an agent and does not ship sample notes.

mod assets;
mod composer;
mod drafts;
mod geometry;
mod layout;
pub mod overview;
mod region;
mod store;
mod undo;

pub use assets::*;
pub use composer::*;
pub use geometry::*;
pub use layout::*;
pub use region::*;
pub use store::*;
pub use undo::*;

#[cfg(test)]
mod tests_composer;
#[cfg(test)]
mod tests_geometry;
#[cfg(test)]
mod tests_layout;
