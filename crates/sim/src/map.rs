//! Cell grid (`CMap`, `CMap_Cell`), map file loading and the navigation distance field.

use crate::math::{V3, cell_index, floor};
use crate::thing::ThingId;

/// Cell collide flags (CMap_Cell.as:1022-1038).
pub mod flag {
    pub const SOLID: u16 = 1;
    pub const LEDGE: u16 = 2;
    pub const CREATURE: u16 = 32;
    pub const PLAYER: u16 = 64;
    pub const OBJECT: u16 = 128;
    pub const EDGE: u16 = 256;
    pub const STATIC_IMPASSABLE: u16 = SOLID | LEDGE;
    pub const NON_MOVABLE: u16 = STATIC_IMPASSABLE | CREATURE | OBJECT | PLAYER;
    pub const NAVIGATION: u16 = STATIC_IMPASSABLE | OBJECT;
    pub const NO_SPAWN: u16 = CREATURE | OBJECT;
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub flags: u16,
    /// Navigation pass id (tick the labelling pass started) — `nID`.
    pub nav_id: i64,
    /// Navigation distance — `nDist` (i32::MAX = never labelled / undefined).
    pub nav_dist: i32,
    /// Mapwho bucket (insertion order; iterate reversed for AVM1 newest-first).
    pub objects: Vec<ThingId>,
    pub session: u32,
}

impl Cell {
    fn new(flags: u16) -> Cell {
        Cell { flags, nav_id: i64::MIN / 2, nav_dist: i32::MAX, objects: Vec::new(), session: 0 }
    }
}

/// Integer cell rectangle, inclusive bounds.
#[derive(Clone, Copy, Debug)]
pub struct CellRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavState {
    Finished,
    Restart,
    Resume,
}

/// Static description of a map, parsed from a `.map` file.
#[derive(Clone, Debug)]
pub struct MapDef {
    pub name: String,
    pub w: i32,
    pub h: i32,
    /// Per cell: 0 floor, otherwise the block height class (1..=3), for rendering.
    pub blocks: Vec<u8>,
    pub player_start: Vec<(i32, i32)>,
    pub player_spawns: Vec<(i32, i32)>,
    pub zombie_spawns: Vec<(i32, i32)>,
    pub devil_spawns: Vec<(i32, i32)>,
    pub barrels: Vec<(i32, i32)>,
    pub walls: Vec<(i32, i32)>,
    pub pickups: Vec<(i32, i32)>,
}

impl MapDef {
    /// Parse the text format described in SPEC §5.2.
    pub fn parse(src: &str) -> Result<MapDef, String> {
        let mut name = String::from("Unnamed");
        let mut lines = src.lines();
        for l in lines.by_ref() {
            let t = l.trim();
            if t == "---" {
                break;
            }
            if let Some((k, v)) = t.split_once('=')
                && k.trim() == "name"
            {
                name = v.trim().trim_matches('"').to_string();
            }
        }
        let rows: Vec<&str> = lines.map(|l| l.trim_end()).filter(|l| !l.is_empty()).collect();
        if rows.is_empty() {
            return Err("map has no grid".into());
        }
        let h = rows.len() as i32;
        let w = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0) as i32;
        let mut d = MapDef {
            name,
            w,
            h,
            blocks: vec![0; (w * h) as usize],
            player_start: vec![],
            player_spawns: vec![],
            zombie_spawns: vec![],
            devil_spawns: vec![],
            barrels: vec![],
            walls: vec![],
            pickups: vec![],
        };
        for (y, row) in rows.iter().enumerate() {
            for (x, ch) in row.chars().enumerate() {
                let p = (x as i32, y as i32);
                let i = (p.1 * w + p.0) as usize;
                match ch {
                    '#' => d.blocks[i] = 2,
                    '%' => d.blocks[i] = 1,
                    'O' => d.blocks[i] = 3,
                    '.' | ' ' => {}
                    '1' => d.player_start.push(p),
                    'p' => d.player_spawns.push(p),
                    'Z' => d.zombie_spawns.push(p),
                    'D' => d.devil_spawns.push(p),
                    'B' => d.barrels.push(p),
                    'W' => d.walls.push(p),
                    '+' => d.pickups.push(p),
                    c => return Err(format!("unknown map char {c:?} at {x},{y}")),
                }
            }
        }
        if d.player_start.is_empty() {
            return Err("map has no player start '1'".into());
        }
        Ok(d)
    }

    pub fn is_border(&self, x: i32, y: i32) -> bool {
        x == 0 || y == 0 || x == self.w - 1 || y == self.h - 1
    }
}

#[derive(Clone, Debug)]
pub struct Map {
    pub w: i32,
    pub h: i32,
    pub cells: Vec<Cell>,
    invalid: Cell,
    // navigation field state (CMap_Cell static members)
    pub nav_state: NavState,
    pub nav_sid: i64,
    pub nav_sdist: i32,
    nav_list: Vec<(i32, i32)>,
    pub nav_full_scan_count: u32,
    session: u32,
}

impl Map {
    /// Build the runtime grid: blocks are Solid, the outer ring is EdgeOfMap|Solid (CMap.as:40-56).
    pub fn new(def: &MapDef) -> Map {
        let mut cells = Vec::with_capacity((def.w * def.h) as usize);
        for y in 0..def.h {
            for x in 0..def.w {
                let mut f = 0;
                if def.blocks[(y * def.w + x) as usize] > 0 {
                    f |= flag::SOLID;
                }
                if def.is_border(x, y) {
                    f |= flag::EDGE | flag::SOLID;
                }
                cells.push(Cell::new(f));
            }
        }
        Map {
            w: def.w,
            h: def.h,
            cells,
            invalid: Cell::new(flag::SOLID),
            nav_state: NavState::Finished,
            nav_sid: 0,
            nav_sdist: 0,
            nav_list: Vec::new(),
            nav_full_scan_count: 0,
            session: 0,
        }
    }

    #[inline]
    pub fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h
    }

    #[inline]
    pub fn cell(&self, x: i32, y: i32) -> &Cell {
        if self.in_bounds(x, y) { &self.cells[(y * self.w + x) as usize] } else { &self.invalid }
    }

    #[inline]
    pub fn cell_mut(&mut self, x: i32, y: i32) -> Option<&mut Cell> {
        if self.in_bounds(x, y) { Some(&mut self.cells[(y * self.w + x) as usize]) } else { None }
    }

    #[inline]
    pub fn flags(&self, x: i32, y: i32) -> u16 {
        self.cell(x, y).flags
    }

    #[inline]
    pub fn flags_at(&self, p: V3) -> u16 {
        let (x, y) = p.cell();
        self.flags(x, y)
    }

    pub fn set_flag(&mut self, x: i32, y: i32, f: u16) {
        if let Some(c) = self.cell_mut(x, y) {
            c.flags |= f;
        }
    }

    pub fn clear_flag(&mut self, x: i32, y: i32, f: u16) {
        if let Some(c) = self.cell_mut(x, y) {
            c.flags &= !f;
        }
    }

    /// Flags of the neighbour in direction d; diagonals OR in both orthogonals (`NavReal_d`,
    /// `CollideFlagsInDirection`) — no corner cutting.
    pub fn nav_real(&self, x: i32, y: i32, d: u8) -> u16 {
        let d = d & 7;
        let (dx, dy) = crate::math::DIR_DELTA[d as usize];
        let mut f = self.flags(x + dx, y + dy);
        if d & 1 == 1 {
            let (ax, ay) = crate::math::DIR_DELTA[((d + 7) & 7) as usize];
            let (bx, by) = crate::math::DIR_DELTA[((d + 1) & 7) as usize];
            f |= self.flags(x + ax, y + ay) | self.flags(x + bx, y + by);
        }
        f
    }

    /// `GetCellBounds` (enlarged): left = round(L)-1, right = round(R).
    pub fn bounds(&self, l: f64, t: f64, r: f64, b: f64) -> CellRect {
        use crate::math::as_round;
        CellRect {
            left: (as_round(l) as i32 - 1).max(0),
            top: (as_round(t) as i32 - 1).max(0),
            right: (as_round(r) as i32).min(self.w - 1),
            bottom: (as_round(b) as i32).min(self.h - 1),
        }
    }

    /// `GetCellBounds_Min` (exact floor).
    pub fn bounds_min(&self, l: f64, t: f64, r: f64, b: f64) -> CellRect {
        CellRect {
            left: (floor(l) as i32).max(0),
            top: (floor(t) as i32).max(0),
            right: (floor(r) as i32).min(self.w - 1),
            bottom: (floor(b) as i32).min(self.h - 1),
        }
    }

    /// Cells of a rect around `p` with half size `r` (row-major, as `GetCellList_Area`).
    pub fn cells_around(&self, p: V3, r: f64, min: bool) -> Vec<(i32, i32)> {
        if p.x.is_nan() || p.y.is_nan() {
            return Vec::new();
        }
        let b = if min {
            self.bounds_min(p.x - r, p.y - r, p.x + r, p.y + r)
        } else {
            self.bounds(p.x - r, p.y - r, p.x + r, p.y + r)
        };
        let mut v = Vec::new();
        for y in b.top..=b.bottom {
            for x in b.left..=b.right {
                v.push((x, y));
            }
        }
        v
    }

    /// New line-test session id (`mCurrentSessionID`).
    pub fn next_session(&mut self) -> u32 {
        self.session = self.session.wrapping_add(1);
        self.session
    }

    /// `GetCellList_Area_FilterSessionID` over an explicit rect (x, y = top-left, size w).
    pub fn cells_rect_session(&mut self, x: f64, y: f64, w: f64, session: u32) -> Vec<(i32, i32)> {
        if x.is_nan() || y.is_nan() {
            return Vec::new();
        }
        let b = self.bounds(x, y, x + w, y + w);
        let mut v = Vec::new();
        for cy in b.top..=b.bottom {
            for cx in b.left..=b.right {
                if let Some(c) = self.cell_mut(cx, cy)
                    && c.session != session
                {
                    c.session = session;
                    v.push((cx, cy));
                }
            }
        }
        v
    }

    // ------------------------------------------------------------------ mapwho
    pub fn mapwho_add(&mut self, cell: (i32, i32), id: ThingId) {
        if let Some(c) = self.cell_mut(cell.0, cell.1) {
            c.objects.push(id);
        }
    }

    pub fn mapwho_remove(&mut self, cell: (i32, i32), id: ThingId) {
        if let Some(c) = self.cell_mut(cell.0, cell.1)
            && let Some(i) = c.objects.iter().position(|o| *o == id)
        {
            c.objects.remove(i);
        }
    }

    /// `mChildCount` of a cell.
    pub fn child_count(&self, x: i32, y: i32) -> usize {
        self.cell(x, y).objects.len()
    }

    // ------------------------------------------------------------------ navigation field
    /// `NF_4`: label a cell if it is navigable and not yet labelled in this pass.
    fn nf4(&mut self, x: i32, y: i32) {
        let sid = self.nav_sid;
        let sdist = self.nav_sdist;
        let Some(c) = self.cell_mut(x, y) else { return };
        if c.flags & flag::NAVIGATION == 0 && c.nav_id != sid {
            c.nav_id = sid;
            c.nav_dist = sdist;
            self.nav_list.push((x, y));
        }
    }

    fn nav_ring(&mut self) {
        let prev = std::mem::take(&mut self.nav_list);
        for &(x, y) in &prev {
            self.nf4(x + 1, y);
            self.nf4(x, y + 1);
            self.nf4(x - 1, y);
            self.nf4(x, y - 1);
        }
        self.nav_sdist += 1;
    }

    /// `Nav_Restart` + `Nav_Update`, deterministic: 5 rings per tick, no time budget.
    /// `tick` replaces getTimer() as the pass id.
    pub fn nav_update(&mut self, seeds: &[(i32, i32)], tick: i64) {
        self.nav_full_scan_count = 0;
        if self.nav_state == NavState::Finished {
            self.nav_state = NavState::Restart;
        }
        if self.nav_state == NavState::Restart {
            self.nav_sid = tick;
            self.nav_sdist = 0;
            self.nav_list.clear();
            for &(x, y) in seeds {
                self.nf4(x, y);
            }
        }
        for _ in 0..crate::consts::NAV_RINGS_PER_TICK {
            if self.nav_list.is_empty() {
                break;
            }
            self.nav_ring();
        }
        self.nav_state = if self.nav_list.is_empty() { NavState::Finished } else { NavState::Resume };
    }

    /// Is this cell's navigation label from a recent pass (`nSTimer - nID < 2000 ms`)?
    pub fn nav_fresh(&self, x: i32, y: i32, stale_ticks: i64) -> bool {
        self.nav_sid - self.cell(x, y).nav_id < stale_ticks
    }

    /// `Nav_VD`: valid-direction bit mask (no corner cutting).
    pub fn nav_vd(&self, x: i32, y: i32, f: u16) -> u8 {
        let mut vd: u8 = 0xFF;
        // E clears E, SE, NE; S clears S, SE, SW; W clears W, SW, NW; N clears N, NW, NE.
        if self.flags(x + 1, y) & f != 0 {
            vd &= !(1 << 0 | 1 << 1 | 1 << 7);
        }
        if self.flags(x, y + 1) & f != 0 {
            vd &= !(1 << 2 | 1 << 1 | 1 << 3);
        }
        if self.flags(x - 1, y) & f != 0 {
            vd &= !(1 << 4 | 1 << 3 | 1 << 5);
        }
        if self.flags(x, y - 1) & f != 0 {
            vd &= !(1 << 6 | 1 << 5 | 1 << 7);
        }
        for d in [1u8, 3, 5, 7] {
            if vd & (1 << d) != 0 {
                let (dx, dy) = crate::math::DIR_DELTA[d as usize];
                if self.flags(x + dx, y + dy) & f != 0 {
                    vd &= !(1 << d);
                }
            }
        }
        vd
    }

    /// `Nav_Direction(cDir, tDir, flags, tForceIt)` → direction or None (-1).
    pub fn nav_direction(&mut self, x: i32, y: i32, cdir: u8, tdir: u8, f: u16, force: bool, stale_ticks: i64, rng: &mut crate::rng::Rng) -> Option<u8> {
        if !self.nav_fresh(x, y, stale_ticks) {
            return self.nav_real_dir(x, y, tdir, cdir, f, rng);
        }
        let here = self.cell(x, y).nav_dist;
        let nd = |m: &Map, d: u8| {
            let (dx, dy) = crate::math::DIR_DELTA[d as usize];
            m.cell(x + dx, y + dy).nav_dist
        };
        if nd(self, tdir) < here && self.nav_real(x, y, tdir) & f == 0 {
            return Some(tdir);
        }
        if nd(self, cdir) < here && self.nav_real(x, y, cdir) & f == 0 {
            return Some(cdir);
        }
        if !force {
            self.nav_full_scan_count += 1;
            if self.nav_full_scan_count > crate::consts::NAV_FULL_SCAN_MAX {
                return None;
            }
        }
        let vd = self.nav_vd(x, y, f);
        if vd == 0 {
            return None;
        }
        // sortOn(nDist, DESCENDING) iterated from the end = ascending nDist; ties by index.
        let mut order: Vec<u8> = (0..8).collect();
        order.sort_by_key(|&d| (nd(self, d), d));
        order.into_iter().find(|&d| vd & (1 << d) != 0)
    }

    /// `NavReal_Dir(d2 = tDir, d1 = cDir)`: greedy fallback when the field is stale.
    pub fn nav_real_dir(&self, x: i32, y: i32, d2: u8, d1: u8, f: u16, rng: &mut crate::rng::Rng) -> Option<u8> {
        let free = |d: u8| self.nav_real(x, y, d & 7) & f == 0;
        if free(d2) {
            return Some(d2);
        }
        let s: i32 = if d1 == d2 {
            rng.below(2) as i32 * 2 - 1
        } else if free(d1) {
            return Some(d1);
        } else {
            let (a, b) = (d2 as i32, d1 as i32);
            if a > b {
                if (a - b).abs() > 4 { -1 } else { 1 }
            } else if (a - b).abs() > 4 {
                1
            } else {
                -1
            }
        };
        let d2i = d2 as i32;
        if d2 & 1 == 0 {
            let c = ((d2i + 2 * s) & 7) as u8;
            if free(c) {
                return Some(c);
            }
            let c = ((d2i - 2 * s) & 7) as u8;
            if free(c) {
                return Some(c);
            }
            None
        } else {
            let mut r = 1;
            while r <= 3 {
                let c = ((d2i + r * s) & 7) as u8;
                if free(c) {
                    return Some(c);
                }
                let c = ((d2i - r * s) & 7) as u8;
                if free(c) {
                    return Some(c);
                }
                r += 2;
            }
            None
        }
    }

    /// First orthogonal neighbour (E, S, W, N) that is not StaticImpassable (`ValidMoveDirection`).
    pub fn valid_move_direction(&self, x: i32, y: i32) -> Option<u8> {
        [0u8, 2, 4, 6].into_iter().find(|&d| {
            let (dx, dy) = crate::math::DIR_DELTA[d as usize];
            self.flags(x + dx, y + dy) & flag::STATIC_IMPASSABLE == 0
        })
    }

    /// Cell index helper for positions.
    pub fn cell_of(p: V3) -> (i32, i32) {
        (cell_index(p.x), cell_index(p.y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const M: &str = "name = t\n---\n#######\n#1....#\n#.###.#\n#.....#\n#######\n";
    #[test]
    fn parse_and_border() {
        let d = MapDef::parse(M).unwrap();
        assert_eq!((d.w, d.h), (7, 5));
        let m = Map::new(&d);
        assert!(m.flags(0, 0) & flag::EDGE != 0);
        assert!(m.flags(3, 2) & flag::SOLID != 0);
        assert_eq!(m.flags(1, 1), 0);
        assert_eq!(m.flags(-1, 3), flag::SOLID);
    }
    #[test]
    fn bfs_first_ring_quirk_and_walls() {
        let d = MapDef::parse(M).unwrap();
        let mut m = Map::new(&d);
        for t in 0..4 {
            m.nav_update(&[(1, 1)], 100 + t);
            if m.nav_state == NavState::Finished {
                break;
            }
        }
        assert_eq!(m.cell(1, 1).nav_dist, 0);
        assert_eq!(m.cell(2, 1).nav_dist, 0); // first ring keeps 0 (original off-by-one)
        assert_eq!(m.cell(3, 1).nav_dist, 1);
        assert_eq!(m.cell(1, 3).nav_dist, 1);
        assert_eq!(m.cell(3, 3).nav_dist, 3);
        assert_eq!(m.cell(3, 2).nav_dist, i32::MAX); // solid never labelled
    }
}
