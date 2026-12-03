//! Client-side prediction of the local player's movement (SPEC §3.4): the same input → delta
//! rule and wall collision as `PlayerControl` + `PlayerCollide`, without creature pushes.

use crate::consts::{CREATURE_RADIUS, PLAYER_SPEED, PLAYER_WALL_RADIUS_FACTOR};
use crate::input::{InputFrame, btn};
use crate::map::{Map, flag};
use crate::math::V3;

fn qcollide(map: &Map, p: V3, r: f64) -> bool {
    map.cells_around(p, r, true).into_iter().any(|(x, y)| map.flags(x, y) & flag::STATIC_IMPASSABLE != 0)
}

/// One predicted tick of movement for `pos` under `input`.
pub fn predict_move(map: &Map, pos: V3, input: &InputFrame) -> V3 {
    let dy = if input.has(btn::UP) {
        -1.0
    } else if input.has(btn::DOWN) {
        1.0
    } else {
        0.0
    };
    let dx = if input.has(btn::LEFT) {
        -1.0
    } else if input.has(btn::RIGHT) {
        1.0
    } else {
        0.0
    };
    let d = V3::new(dx * PLAYER_SPEED, dy * PLAYER_SPEED, 0.0);
    if map.flags_at(pos) & (flag::STATIC_IMPASSABLE | flag::EDGE) != 0 {
        return pos;
    }
    let r = CREATURE_RADIUS * PLAYER_WALL_RADIUS_FACTOR;
    let mut q = pos.add(d);
    if !qcollide(map, q, r) {
        return q;
    }
    q.y = pos.y;
    if !qcollide(map, q, r) {
        return q;
    }
    q.y = pos.y + d.y;
    q.x = pos.x;
    if qcollide(map, q, r) { pos } else { q }
}
