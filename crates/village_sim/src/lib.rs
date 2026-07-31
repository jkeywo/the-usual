//! Authoritative, deterministic village simulation.
//!
//! The first executable slice deliberately keeps the world small: it loads a
//! scenario and its people from RON, assigns stable runtime identifiers, and
//! advances an explicit fixed tick. Later slices add movement and actions to
//! the same scheduling contract.

mod autonomy;
mod command;
mod content;
mod draw;
mod events;
mod ids;
mod initiatives;
mod save;
mod sim;
mod time;
mod world;

pub(crate) use autonomy::*;
pub use command::*;
pub use content::*;
pub(crate) use draw::*;
pub use events::*;
pub use ids::*;
pub use initiatives::*;
pub use save::*;
pub use sim::*;
pub use time::*;
pub(crate) use world::*;

#[cfg(test)]
mod tests;
