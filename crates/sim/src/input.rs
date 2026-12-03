//! Per-tick player input (`InputFrame`, SPEC §3.3).

use serde::{Deserialize, Serialize};

pub mod btn {
    pub const UP: u8 = 1;
    pub const DOWN: u8 = 2;
    pub const LEFT: u8 = 4;
    pub const RIGHT: u8 = 8;
    pub const FIRE_HELD: u8 = 16;
    pub const FIRE_PRESSED: u8 = 32;
    pub const FIRE_RELEASED: u8 = 64;
    pub const DETONATE: u8 = 128;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeaponCmd {
    #[default]
    None,
    /// Weapon slot 0..=9 (pistol = 0 … railgun = 9; key = (slot+1) % 10).
    Select(u8),
    Next,
    Prev,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputFrame {
    pub seq: u32,
    pub buttons: u8,
    /// Aim angle, 2π/65536 units (0 = east, clockwise on screen).
    pub aim: u16,
    /// Distance from the player to the aim point on the aim plane, cells·256.
    pub aim_dist: u16,
    pub weapon: WeaponCmd,
}

impl InputFrame {
    #[inline]
    pub fn has(&self, b: u8) -> bool {
        self.buttons & b != 0
    }
    pub fn aim_angle(&self) -> f64 {
        crate::math::angle_from_u16(self.aim)
    }
    pub fn aim_distance(&self) -> f64 {
        self.aim_dist as f64 / 256.0
    }
    /// Input used when a client's frame is missing: keep held state, drop edges.
    pub fn repeat(&self) -> InputFrame {
        InputFrame {
            seq: self.seq,
            buttons: self.buttons & !(btn::FIRE_PRESSED | btn::FIRE_RELEASED | btn::DETONATE),
            aim: self.aim,
            aim_dist: self.aim_dist,
            weapon: WeaponCmd::None,
        }
    }
}
