//! `CMap_Collide`, `CMap_Affect` and the cell line tests (`CMap_Cell.LineIntersection*`), ported 1:1.

use crate::map::flag;
use crate::math::{V3, point_line_dist_sqr};
use crate::thing::{Affect, Thing, ThingId};
use crate::world::World;

#[derive(Clone, Copy, Debug)]
pub struct LineHit {
    pub thing: Option<ThingId>,
    pub poi: V3,
}

struct LineTag {
    p1: V3,
    p2: V3,
    xg: f64,
    yg: f64,
    xd: f64,
    yd: f64,
    gid: u32,
    flags: u16,
    map_only: bool,
}

fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

impl World {
    /// `Collide_Mapwho` (one-sided circle push-out). Returns (new point, collided).
    pub fn collide_mapwho(&self, mut p: V3, r: f64, gid: u32, height_test: bool) -> (V3, bool) {
        let mut hit = false;
        for (cx, cy) in self.map.cells_around(p, r, false) {
            for &oid in self.map.cell(cx, cy).objects.iter().rev() {
                let Some(o) = self.things.get(oid) else { continue };
                if !o.collidable() || o.gid == gid {
                    continue;
                }
                let orad = o.radius();
                let d = o.pos.dist2d(p);
                if !(d < r + orad) {
                    continue;
                }
                if height_test && !(p.z < o.pos.z + o.height) {
                    continue;
                }
                let push = p.sub(o.pos).scale((r + orad - d) / d);
                p = p.add(push);
                hit = true;
            }
        }
        (p, hit)
    }

    /// `QCollide_Map`: square [p-r, p+r] (floor-exact cells) against StaticImpassable.
    pub fn qcollide_map(&self, p: V3, r: f64) -> bool {
        self.map
            .cells_around(p, r, true)
            .into_iter()
            .any(|(x, y)| self.map.flags(x, y) & flag::STATIC_IMPASSABLE != 0)
    }

    /// `Collide_Map`: try p+d, then slide along x, then y. Returns (point, collided).
    pub fn collide_map(&self, p: V3, d: V3, r: f64) -> (V3, bool) {
        if self.map.flags_at(p) & flag::EDGE != 0 {
            return (p, false);
        }
        let mut q = p.add(d);
        if !self.qcollide_map(q, r) {
            return (q, false);
        }
        q.y = p.y;
        if !self.qcollide_map(q, r) {
            return (q, true);
        }
        q.y = p.y + d.y;
        q.x = p.x;
        if self.qcollide_map(q, r) { (p, true) } else { (q, true) }
    }

    /// `PlayerCollide`: returns the new position (delta is updated in place).
    pub fn player_collide(&self, t: &Thing, delta: &mut V3) -> V3 {
        let pos = t.pos;
        if self.map.flags_at(pos) & flag::STATIC_IMPASSABLE != 0 {
            return pos;
        }
        let r = t.radius();
        let mut res = pos;
        for _ in 0..3 {
            let mut collided = false;
            if self.settings.collisions {
                let (q, h) = self.collide_mapwho(pos.add(*delta), r, t.gid, false);
                collided |= h;
                delta.x = q.x - pos.x;
                delta.y = q.y - pos.y;
            }
            let (q, h) = self.collide_map(pos, *delta, r * crate::consts::PLAYER_WALL_RADIUS_FACTOR);
            collided |= h;
            res = q;
            if !collided {
                break;
            }
        }
        res
    }

    /// `CreatureCollide` (knockback): mapwho always, then walls with the full radius.
    pub fn creature_collide(&self, t: &Thing, delta: &mut V3) -> V3 {
        let pos = t.pos;
        if self.map.flags_at(pos) & flag::EDGE != 0 {
            return pos;
        }
        let r = t.radius();
        let (q, _) = self.collide_mapwho(pos.add(*delta), r, t.gid, false);
        delta.x = q.x - pos.x;
        delta.y = q.y - pos.y;
        let (q, _) = self.collide_map(pos, *delta, r);
        delta.x = q.x - pos.x;
        delta.y = q.y - pos.y;
        q
    }

    /// `BounceCollide` (grenades, cluster shells): reflect `vel` on collision.
    pub fn bounce_collide(&self, t: &Thing, vel: &mut V3) -> bool {
        let pos = t.pos;
        let r = t.radius();
        let mut d = *vel;
        let (q, h1) = self.collide_mapwho(pos.add(d), r, t.gid, true);
        d.x = q.x - pos.x;
        d.y = q.y - pos.y;
        let (q, h2) = self.collide_map(pos, d, r);
        if h1 || h2 {
            let n = q.sub(pos.add(*vel)).normalize2d(1.0);
            let dot = 2.0 * (vel.x * n.x + vel.y * n.y);
            vel.x -= n.x * dot;
            vel.y -= n.y * dot;
            true
        } else {
            false
        }
    }

    /// `GenericCollide` (fireballs).
    pub fn generic_collide(&self, t: &Thing, vel: V3) -> bool {
        let pos = t.pos;
        let r = t.radius();
        let mut d = vel;
        let (q, h1) = self.collide_mapwho(pos.add(d), r, t.gid, false);
        d.x = q.x - pos.x;
        d.y = q.y - pos.y;
        let (_, h2) = self.collide_map(pos, d, r);
        h1 || h2
    }

    fn line_map(&self, cx: i32, cy: i32, l: &LineTag) -> Option<V3> {
        if self.map.flags(cx, cy) & flag::SOLID != flag::SOLID {
            return None;
        }
        let (x1, y1, x2, y2) = (cx as f64, cy as f64, cx as f64 + 1.0, cy as f64 + 1.0);
        let mut xp = None;
        let mut yp = None;
        if l.xd > 0.0 {
            let y = l.p1.y + (x1 - l.p1.x) * l.xg;
            if !(y < y1) && !(y > y2) {
                xp = Some(V3::new(x1, y, 0.0));
            }
        } else if l.xd < 0.0 {
            let y = l.p1.y + (x2 - l.p1.x) * l.xg;
            if !(y < y1) && !(y > y2) {
                xp = Some(V3::new(x2, y, 0.0));
            }
        }
        if l.yd > 0.0 {
            let x = l.p1.x + (y1 - l.p1.y) * l.yg;
            if !(x < x1) && !(x > x2) {
                yp = Some(V3::new(x, y1, 0.0));
            }
        } else if l.yd < 0.0 {
            let x = l.p1.x + (y2 - l.p1.y) * l.yg;
            if !(x < x1) && !(x > x2) {
                yp = Some(V3::new(x, y2, 0.0));
            }
        }
        match (xp, yp) {
            (Some(a), Some(b)) => {
                let p1 = V3::new(l.p1.x, l.p1.y, 0.0);
                Some(if a.dist2d_sqr(p1) < b.dist2d_sqr(p1) { a } else { b })
            }
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            _ => None,
        }
    }

    fn thing_on_line(&self, o: &Thing, l: &LineTag) -> bool {
        if o.gid == l.gid || o.affect_flags & l.flags == 0 {
            return false;
        }
        let r = o.radius();
        point_line_dist_sqr(o.pos.x, o.pos.y, l.p1.x, l.p1.y, l.p2.x, l.p2.y) < r * r
    }

    fn line_intersection(&self, cx: i32, cy: i32, l: &LineTag) -> Option<LineHit> {
        if let Some(p) = self.line_map(cx, cy, l) {
            return Some(LineHit { thing: None, poi: p });
        }
        if l.map_only {
            return None;
        }
        for &oid in self.map.cell(cx, cy).objects.iter().rev() {
            let Some(o) = self.things.get(oid) else { continue };
            if self.thing_on_line(o, l) {
                return Some(LineHit { thing: Some(oid), poi: V3::new(o.pos.x, o.pos.y, 0.0) });
            }
        }
        None
    }

    fn line_area(&mut self, x: f64, y: f64, w: f64, session: u32, l: &LineTag) -> Option<LineHit> {
        let cells = self.map.cells_rect_session(x, y, w, session);
        let mut best = f64::MAX;
        let mut res = None;
        let p1 = V3::new(l.p1.x, l.p1.y, 0.0);
        for (cx, cy) in cells {
            if let Some(h) = self.line_intersection(cx, cy, l) {
                let d = h.poi.dist2d_sqr(p1);
                if d < best {
                    best = d;
                    res = Some(h);
                }
            }
        }
        res
    }

    /// `Collide_Line`: nearest wall or thing along p1→p2, sampled in 1-cell steps.
    pub fn collide_line(&mut self, gid: u32, p1: V3, p2: V3, radius: f64, flags: u16, map_only: bool) -> Option<LineHit> {
        let d = p2.sub(p1);
        let mut n = d.len() / crate::consts::LINE_STEP;
        let (sx, sy) = (d.x / n, d.y / n);
        let l = LineTag { p1, p2, xg: d.y / d.x, yg: d.x / d.y, xd: sign(d.x), yd: sign(d.y), gid, flags, map_only };
        let session = self.map.next_session();
        let (mut rx, mut ry) = (p1.x - radius, p1.y - radius);
        let w = radius * 2.0;
        let mut hit = None;
        while n > 0.0 {
            hit = self.line_area(rx, ry, w, session, &l);
            if hit.is_some() {
                break;
            }
            n -= crate::consts::LINE_STEP;
            rx += sx;
            ry += sy;
        }
        if let Some(mut h) = hit {
            if let Some(tid) = h.thing {
                let tr = self.things.get(tid).map(|t| t.radius()).unwrap_or(0.0);
                let v = V3::new(h.poi.x - p1.x, h.poi.y - p1.y, 0.0);
                let len = v.len2d();
                let v = if len > 0.0 { v.scale((len - tr) / len) } else { v };
                h.poi = V3::new(p1.x + v.x, p1.y + v.y, 0.0);
            }
            return Some(h);
        }
        // final window, top-left at p2 (original quirk)
        self.line_area(p2.x, p2.y, w, session, &l)
    }

    /// `Affect_Line`: every matching thing along the segment (railgun pierce).
    pub fn affect_line(&mut self, gid: u32, p1: V3, p2: V3, radius: f64, a: &Affect) -> Vec<ThingId> {
        let d = p2.sub(p1);
        let mut n = d.len() / crate::consts::LINE_STEP;
        let (sx, sy) = (d.x / n, d.y / n);
        let l = LineTag { p1, p2, xg: d.y / d.x, yg: d.x / d.y, xd: sign(d.x), yd: sign(d.y), gid, flags: a.kind, map_only: false };
        let session = self.map.next_session();
        let (mut rx, mut ry) = (p1.x - radius, p1.y - radius);
        let w = radius * 2.0;
        let mut found = Vec::new();
        let mut windows = Vec::new();
        while n > 0.0 {
            windows.push((rx, ry));
            n -= crate::consts::LINE_STEP;
            rx += sx;
            ry += sy;
        }
        windows.push((p2.x, p2.y));
        for (x, y) in windows {
            for (cx, cy) in self.map.cells_rect_session(x, y, w, session) {
                for &oid in self.map.cell(cx, cy).objects.iter().rev() {
                    if let Some(o) = self.things.get(oid)
                        && self.thing_on_line(o, &l) {
                            found.push(oid);
                        }
                }
            }
        }
        for &id in &found {
            self.push_affect(id, a.clone());
        }
        found
    }

    /// `AffectArea(rect p±r)`: every object in the enlarged cell window with a matching flag and a
    /// different `mID` — no distance test here (CMap_Affect.as:18-48).
    pub fn affect_area(&mut self, p: V3, r: f64, a: &Affect) {
        let mut targets = Vec::new();
        for (cx, cy) in self.map.cells_around(p, r, false) {
            for &oid in self.map.cell(cx, cy).objects.iter().rev() {
                if let Some(o) = self.things.get(oid)
                    && o.affect_flags & a.kind != 0 && o.gid != a.gid {
                        targets.push(oid);
                    }
            }
        }
        for id in targets {
            self.push_affect(id, a.clone());
        }
    }

    /// `CMap_Cell.Affect`: every eligible object in one cell.
    pub fn affect_cell(&mut self, cx: i32, cy: i32, a: &Affect) {
        let targets: Vec<ThingId> = self
            .map
            .cell(cx, cy)
            .objects
            .iter()
            .rev()
            .copied()
            .filter(|&oid| self.things.get(oid).is_some_and(|o| o.affect_flags & a.kind != 0 && o.gid != a.gid))
            .collect();
        for id in targets {
            self.push_affect(id, a.clone());
        }
    }

    pub fn push_affect(&mut self, id: ThingId, a: Affect) {
        if let Some(t) = self.things.get_mut(id) {
            t.affectors.push(a);
        }
    }
}
