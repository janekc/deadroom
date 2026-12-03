//! Vector and angle math. All transcendental functions go through `libm` so native and
//! wasm builds produce bit-identical results (required for replay tests and prediction).

use serde::{Deserialize, Serialize};

pub const PI: f64 = core::f64::consts::PI;
pub const TAU: f64 = core::f64::consts::TAU;

#[inline]
pub fn sin(a: f64) -> f64 {
    libm::sin(a)
}
#[inline]
pub fn cos(a: f64) -> f64 {
    libm::cos(a)
}
#[inline]
pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}
#[inline]
pub fn sqrt(v: f64) -> f64 {
    libm::sqrt(v)
}
#[inline]
pub fn pow(a: f64, b: f64) -> f64 {
    libm::pow(a, b)
}
#[inline]
pub fn floor(v: f64) -> f64 {
    libm::floor(v)
}
/// ActionScript `Math.round`: rounds half up (towards +inf), unlike Rust's `round`.
#[inline]
pub fn as_round(v: f64) -> f64 {
    libm::floor(v + 0.5)
}
/// `x & 0xFFFFFF` style truncation used by the original to index cells (floor for x >= 0).
#[inline]
pub fn cell_index(v: f64) -> i32 {
    if v.is_nan() { 0 } else { v as i32 }
}

/// `CThing_Position`: x east, y south, z up, in cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl V3 {
    pub const ZERO: V3 = V3 { x: 0.0, y: 0.0, z: 0.0 };
    #[inline]
    pub const fn new(x: f64, y: f64, z: f64) -> V3 {
        V3 { x, y, z }
    }
    #[inline]
    pub fn add(self, o: V3) -> V3 {
        V3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    #[inline]
    pub fn sub(self, o: V3) -> V3 {
        V3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    #[inline]
    pub fn scale(self, s: f64) -> V3 {
        V3::new(self.x * s, self.y * s, self.z * s)
    }
    #[inline]
    pub fn scale2d(self, s: f64) -> V3 {
        V3::new(self.x * s, self.y * s, self.z)
    }
    #[inline]
    pub fn len(self) -> f64 {
        sqrt(self.x * self.x + self.y * self.y + self.z * self.z)
    }
    #[inline]
    pub fn len2d(self) -> f64 {
        sqrt(self.x * self.x + self.y * self.y)
    }
    #[inline]
    pub fn dist_sqr(self, o: V3) -> f64 {
        let d = self.sub(o);
        d.x * d.x + d.y * d.y + d.z * d.z
    }
    #[inline]
    pub fn dist2d(self, o: V3) -> f64 {
        let dx = self.x - o.x;
        let dy = self.y - o.y;
        sqrt(dx * dx + dy * dy)
    }
    #[inline]
    pub fn dist2d_sqr(self, o: V3) -> f64 {
        let dx = self.x - o.x;
        let dy = self.y - o.y;
        dx * dx + dy * dy
    }
    /// `CThing_Position.Normalize(len)`: 3D, unchanged if all components are zero.
    pub fn normalize(self, l: f64) -> V3 {
        let m = self.len();
        if self.x == 0.0 && self.y == 0.0 && self.z == 0.0 {
            return self;
        }
        self.scale(l / m)
    }
    /// `Normalize2D(len)`: x/y only, z kept.
    pub fn normalize2d(self, l: f64) -> V3 {
        let m = self.len2d();
        if self.x == 0.0 && self.y == 0.0 {
            return self;
        }
        V3::new(self.x * l / m, self.y * l / m, self.z)
    }
    #[inline]
    pub fn is_zero(self) -> bool {
        self.x == 0.0 && self.y == 0.0 && self.z == 0.0
    }
    /// Cell containing this point.
    #[inline]
    pub fn cell(self) -> (i32, i32) {
        (cell_index(self.x), cell_index(self.y))
    }
    /// Centre of the containing cell (z = 0) — `__get__mCellCentre`.
    #[inline]
    pub fn cell_centre(self) -> V3 {
        V3::new(floor(self.x) + 0.5, floor(self.y) + 0.5, 0.0)
    }
    /// `toAngleZ`: heading of the x/y components.
    #[inline]
    pub fn angle(self) -> f64 {
        correct(atan2(self.y, self.x))
    }
}

/// `CThing_Angle.Correct`: wrap to [0, 2π).
#[inline]
pub fn correct(a: f64) -> f64 {
    let r = (a + 200.0 * PI) % TAU;
    if r < 0.0 { r + TAU } else { r }
}

/// Unit vector of an angle (`mDelta`).
#[inline]
pub fn dir(a: f64) -> V3 {
    V3::new(cos(a), sin(a), 0.0)
}

/// 8-way direction index of an angle: `round(a/(π/4)) & 7` (0 = E, 2 = S, 4 = W, 6 = N).
#[inline]
pub fn dir8(a: f64) -> u8 {
    (as_round(correct(a) / (PI / 4.0)) as i64 & 7) as u8
}

/// Integer grid step for an 8-way direction (diagonals not normalised).
pub const DIR_DELTA: [(i32, i32); 8] =
    [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];

#[inline]
pub fn dir8_angle(d: u8) -> f64 {
    (d & 7) as f64 * PI / 4.0
}

/// `CThing_Angle.AngleDifference`: signed shortest difference `to - from` in (-π, π].
pub fn angle_diff(from: f64, to: f64) -> f64 {
    let mut d = correct(to) - correct(from);
    while d > PI {
        d -= TAU;
    }
    while d <= -PI {
        d += TAU;
    }
    d
}

/// `TurnAngle`: +1 / -1 for the shortest rotation sense.
#[inline]
pub fn turn_sign(from: f64, to: f64) -> f64 {
    if angle_diff(from, to) >= 0.0 { 1.0 } else { -1.0 }
}

/// Squared distance from point to the infinite line through a, b (`QDistance_PointToLine_SQR`).
pub fn point_line_dist_sqr(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let l2 = dx * dx + dy * dy;
    if l2 == 0.0 {
        let ex = px - ax;
        let ey = py - ay;
        return ex * ex + ey * ey;
    }
    let cross = (px - ax) * dy - (py - ay) * dx;
    cross * cross / l2
}

/// `CMath.Range`
#[inline]
pub fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo { lo } else if v > hi { hi } else { v }
}

/// Quantise an angle to the 16-bit wire format and back.
#[inline]
pub fn angle_to_u16(a: f64) -> u16 {
    (as_round(correct(a) / TAU * 65536.0) as i64 & 0xFFFF) as u16
}
#[inline]
pub fn angle_from_u16(v: u16) -> f64 {
    v as f64 / 65536.0 * TAU
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dir8_matches_original_order() {
        assert_eq!(dir8(0.0), 0);
        assert_eq!(dir8(PI / 2.0), 2);
        assert_eq!(dir8(PI), 4);
        assert_eq!(dir8(-PI / 2.0), 6);
        assert_eq!(dir8(PI / 4.0 - 0.01), 1);
    }
    #[test]
    fn as_round_half_up() {
        assert_eq!(as_round(-0.5), 0.0);
        assert_eq!(as_round(2.5), 3.0);
        assert_eq!(as_round(-1.5), -1.0);
    }
    #[test]
    fn angle_quantise_roundtrip() {
        for i in 0..64 {
            let a = i as f64 * TAU / 64.0;
            assert!(angle_diff(a, angle_from_u16(angle_to_u16(a))).abs() < 1e-4);
        }
    }
}
