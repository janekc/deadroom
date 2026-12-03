//! Deterministic, headless simulation of the remake (mechanics reverse-engineered from the
//! original Flash game; see SPEC.md). No rendering or platform dependencies.

// `!(a > b)` comparisons are deliberate: they reproduce ActionScript semantics for NaN/undefined.
#![allow(clippy::neg_cmp_op_on_partial_ord)]
// The original's routines take many loose parameters; ports keep the same shape.
#![allow(clippy::too_many_arguments)]
// `V3::add/sub` mirror CThing_Position.Add/Subtract.
#![allow(clippy::should_implement_trait)]

pub mod consts;
pub mod creature;
pub mod event;
pub mod fire;
pub mod input;
pub mod map;
pub mod maps;
pub mod math;
pub mod objects;
pub mod physics;
pub mod predict;
pub mod proto;
pub mod rng;
pub mod snapshot;
pub mod thing;
pub mod upgrades;
pub mod weapons;
pub mod world;

pub use event::Event;
pub use input::{InputFrame, WeaponCmd};
pub use world::{GameResult, Mode, Settings, World};
