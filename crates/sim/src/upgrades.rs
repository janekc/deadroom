//! `CUpgrades`: level/wave table, combo multiplier, multiplier-indexed unlocks, difficulty.

use crate::math::{floor, pow};
use crate::weapons::{ClassUpgrades, NUM_WEAPONS, WeaponId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpTarget {
    /// Unlock a weapon for every player (`NW_*`).
    NewWeapon(WeaponId),
    Weapon(WeaponId),
    ObjBarrel,
    ObjMine,
    ObjChargePack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpProp {
    Unlock,
    FastFire,
    RapidFire,
    DoubleDamage,
    QuadDamage,
    DoubleAmmo,
    QuadAmmo,
    LongShot,
    InfiniteRange,
    WideShot,
    WiderShot,
    BigBang,
    BiggerBang,
    Cluster,
}

impl UpProp {
    pub fn label(self) -> &'static str {
        match self {
            UpProp::Unlock => "New weapon",
            UpProp::FastFire => "Auto Fire",
            UpProp::RapidFire => "Rapid Fire",
            UpProp::DoubleDamage => "Double Damage",
            UpProp::QuadDamage => "Quad Damage",
            UpProp::DoubleAmmo => "Double Ammo",
            UpProp::QuadAmmo => "Quad Ammo",
            UpProp::LongShot => "Long Shot",
            UpProp::InfiniteRange => "Infinite Range",
            UpProp::WideShot => "Wide Shot",
            UpProp::WiderShot => "Wider Shot",
            UpProp::BigBang => "Big Bang",
            UpProp::BiggerBang => "Bigger Bang",
            UpProp::Cluster => "Cluster Bombs",
        }
    }
}

use UpProp as P;
use UpTarget as T;
use WeaponId as W;

/// Multiplier index → upgrade (CUpgrades.as:453-510), in order.
pub const UNLOCKS: [(u16, UpTarget, UpProp); 58] = [
    (3, T::Weapon(W::Pistol), P::FastFire),
    (5, T::NewWeapon(W::Uzi), P::Unlock),
    (8, T::Weapon(W::Pistol), P::DoubleDamage),
    (10, T::NewWeapon(W::Shotgun), P::Unlock),
    (13, T::Weapon(W::Uzi), P::RapidFire),
    (15, T::NewWeapon(W::Barrel), P::Unlock),
    (17, T::Weapon(W::Uzi), P::DoubleAmmo),
    (18, T::Weapon(W::Shotgun), P::FastFire),
    (20, T::NewWeapon(W::Grenade), P::Unlock),
    (21, T::Weapon(W::Shotgun), P::DoubleAmmo),
    (23, T::Weapon(W::Uzi), P::LongShot),
    (26, T::Weapon(W::Barrel), P::DoubleAmmo),
    (30, T::NewWeapon(W::FakeWall), P::Unlock),
    (31, T::Weapon(W::Shotgun), P::WideShot),
    (32, T::ObjBarrel, P::BigBang),
    (33, T::Weapon(W::Grenade), P::Cluster),
    (35, T::Weapon(W::Shotgun), P::LongShot),
    (36, T::Weapon(W::Barrel), P::QuadAmmo),
    (37, T::Weapon(W::FakeWall), P::DoubleAmmo),
    (39, T::Weapon(W::Uzi), P::QuadAmmo),
    (40, T::NewWeapon(W::Mine), P::Unlock),
    (41, T::Weapon(W::Shotgun), P::QuadAmmo),
    (42, T::Weapon(W::Grenade), P::DoubleAmmo),
    (43, T::Weapon(W::Shotgun), P::RapidFire),
    (44, T::ObjBarrel, P::BiggerBang),
    (45, T::Weapon(W::Grenade), P::BigBang),
    (47, T::ObjMine, P::Cluster),
    (48, T::Weapon(W::Uzi), P::DoubleDamage),
    (50, T::NewWeapon(W::Rocket), P::Unlock),
    (51, T::Weapon(W::Shotgun), P::WiderShot),
    (52, T::Weapon(W::Grenade), P::QuadAmmo),
    (53, T::Weapon(W::FakeWall), P::QuadAmmo),
    (54, T::Weapon(W::Mine), P::DoubleAmmo),
    (55, T::NewWeapon(W::ChargePack), P::Unlock),
    (56, T::Weapon(W::Shotgun), P::DoubleDamage),
    (57, T::Weapon(W::Grenade), P::BiggerBang),
    (58, T::ObjMine, P::BigBang),
    (59, T::Weapon(W::Rocket), P::FastFire),
    (61, T::Weapon(W::Uzi), P::InfiniteRange),
    (62, T::ObjMine, P::BiggerBang),
    (63, T::ObjChargePack, P::Cluster),
    (64, T::Weapon(W::Mine), P::QuadAmmo),
    (66, T::Weapon(W::Rocket), P::DoubleAmmo),
    (68, T::Weapon(W::ChargePack), P::DoubleAmmo),
    (70, T::NewWeapon(W::Railgun), P::Unlock),
    (72, T::Weapon(W::Rocket), P::BigBang),
    (74, T::ObjChargePack, P::BigBang),
    (76, T::Weapon(W::ChargePack), P::QuadAmmo),
    (78, T::Weapon(W::Railgun), P::FastFire),
    (80, T::Weapon(W::Railgun), P::DoubleAmmo),
    (85, T::Weapon(W::Rocket), P::QuadAmmo),
    (90, T::Weapon(W::Uzi), P::QuadDamage),
    (95, T::ObjChargePack, P::BiggerBang),
    (100, T::Weapon(W::Railgun), P::RapidFire),
    (105, T::Weapon(W::Rocket), P::BiggerBang),
    (110, T::Weapon(W::Railgun), P::QuadAmmo),
    (120, T::Weapon(W::Rocket), P::RapidFire),
    (125, T::Weapon(W::Railgun), P::LongShot),
];

pub fn unlock_text(i: usize) -> String {
    let (_, t, p) = UNLOCKS[i];
    match t {
        T::NewWeapon(w) => format!("New weapon: {}", w.def().name),
        T::Weapon(w) => format!("{}: {}", w.def().name, p.label()),
        T::ObjBarrel => format!("Barrels: {}", p.label()),
        T::ObjMine => format!("Claymores: {}", p.label()),
        T::ObjChargePack => format!("Charge Packs: {}", p.label()),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LevelRow {
    pub zombie_spawn_rate: i32,
    pub zombie_count: i32,
    pub zombie_total: i32,
    pub speed_up: f64,
    pub devil_spawn_rate: i32,
    pub devil_count: i32,
    pub devil_total: i32,
}

/// `CUpgrades.InitLists` (CUpgrades.as:403-451). Built with mFPS = 25 regardless of game speed.
pub fn level_table(devils: bool) -> Vec<LevelRow> {
    let fps = 25.0;
    let (mut r8, mut r4, mut r5, mut r6, mut r7, mut r9): (f64, f64, f64, f64, f64, f64) = (fps, 10.0, 10.0, 10.0 * fps, 0.0, 0.0);
    let mut rows = vec![LevelRow::default()]; // index 0 unused
    for l in 1..=100 {
        let lf = l as f64;
        let mut row = LevelRow {
            zombie_spawn_rate: floor(r8) as i32,
            zombie_count: floor(r4) as i32,
            zombie_total: floor(r5) as i32,
            speed_up: (1.0 + lf / 100.0 * 10.0).min(5.0),
            ..Default::default()
        };
        r8 = (r8 - 1.0).max(1.0);
        r4 = (r4 + 5.0).min(60.0);
        r5 += 5.0;
        if devils {
            row.devil_spawn_rate = floor(r6) as i32;
            row.devil_count = floor(r7) as i32;
            row.devil_total = floor(r9) as i32;
            r7 = (if l == 1 { 1.0 } else { r7 + 0.3 }).min(5.0);
            r9 = if l == 1 { 1.0 } else { r9 + 0.25 };
            r6 = (r6 - 1.0).max(fps);
        }
        rows.push(row);
    }
    rows
}

/// `GetTicks(i)` (CUpgrades.as:678-687): multiplier decay timer for index i.
pub fn get_ticks(i: i32, fps: f64) -> f64 {
    let i = i.min(100) as f64;
    let n = 100.0 - (i - 1.0);
    pow(n, 2.5) / 100000.00000000003 * (fps * 3.0 - 3.0) + 3.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Difficulty {
    Beginner = 0,
    Intermediate = 1,
    Expert = 2,
    Nightmare = 3,
}

impl Difficulty {
    pub fn from_u8(v: u8) -> Difficulty {
        match v {
            1 => Difficulty::Intermediate,
            2 => Difficulty::Expert,
            3 => Difficulty::Nightmare,
            _ => Difficulty::Beginner,
        }
    }
    /// (start level, start multiplier) — CUpgrades.SetDifficulty (CUpgrades.as:101-134).
    pub fn start(self) -> (i32, i32) {
        match self {
            Difficulty::Beginner => (1, 1),
            Difficulty::Intermediate => (10, 10),
            Difficulty::Expert => (20, 30),
            Difficulty::Nightmare => (35, 50),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Difficulty::Beginner => "Beginner",
            Difficulty::Intermediate => "Intermediate",
            Difficulty::Expert => "Expert",
            Difficulty::Nightmare => "Nightmare",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Upgrades {
    pub rows: Vec<LevelRow>,
    pub level: i32,
    pub row: LevelRow,
    /// Alive counts (`Level.mZombieCount`, `Level.mDevilCount`).
    pub zombies_alive: i32,
    pub devils_alive: i32,
    pub spawn_zombie: i32,
    pub spawn_devil: i32,
    pub multiplier: i32,
    pub multiplier_tick: f64,
    pub multiplier_tick_total: f64,
    pub multikill: i32,
    pub multikill_tick: f64,
    pub weapon: [ClassUpgrades; NUM_WEAPONS],
    pub barrel: ClassUpgrades,
    pub mine: ClassUpgrades,
    pub chargepack: ClassUpgrades,
    pub unlocked: Vec<bool>,
    /// Weapons granted by `NW_*` (pistol always).
    pub weapons_unlocked: [bool; NUM_WEAPONS],
}

impl Upgrades {
    pub fn new(devils: bool) -> Upgrades {
        let rows = level_table(devils);
        let mut weapons_unlocked = [false; NUM_WEAPONS];
        weapons_unlocked[0] = true;
        Upgrades {
            row: rows[1],
            rows,
            level: 0,
            zombies_alive: 0,
            devils_alive: 0,
            spawn_zombie: 0,
            spawn_devil: 0,
            multiplier: 1,
            multiplier_tick: 0.0,
            multiplier_tick_total: 0.0,
            multikill: 0,
            multikill_tick: 100000.0,
            weapon: [ClassUpgrades::default(); NUM_WEAPONS],
            barrel: ClassUpgrades::default(),
            mine: ClassUpgrades::default(),
            chargepack: ClassUpgrades::default(),
            unlocked: vec![false; UNLOCKS.len()],
            weapons_unlocked,
        }
    }

    /// `__set__mLevel`: apply row min(L, 100), reset counters.
    pub fn set_level(&mut self, l: i32) {
        self.level = l;
        self.row = self.rows[l.clamp(1, 100) as usize];
        self.zombies_alive = 0;
        self.devils_alive = 0;
        self.spawn_zombie = self.row.zombie_spawn_rate;
        self.spawn_devil = self.row.devil_spawn_rate;
    }

    /// `__set__mMultiplier` — returns the indices into `UNLOCKS` newly activated.
    pub fn set_multiplier(&mut self, m: i32, fps: f64) -> Vec<usize> {
        let m = m.clamp(1, 999);
        self.multiplier = m;
        self.multiplier_tick = get_ticks(m, fps);
        self.multiplier_tick_total = self.multiplier_tick;
        let mut fired = Vec::new();
        if m > 1 {
            for (i, &(idx, t, p)) in UNLOCKS.iter().enumerate() {
                if idx as i32 == m && !self.unlocked[i] {
                    self.unlocked[i] = true;
                    self.apply(t, p);
                    fired.push(i);
                }
            }
        }
        fired
    }

    fn apply(&mut self, t: UpTarget, p: UpProp) {
        let cu = match t {
            UpTarget::NewWeapon(w) => {
                self.weapons_unlocked[w as usize] = true;
                return;
            }
            UpTarget::Weapon(w) => &mut self.weapon[w as usize],
            UpTarget::ObjBarrel => &mut self.barrel,
            UpTarget::ObjMine => &mut self.mine,
            UpTarget::ObjChargePack => &mut self.chargepack,
        };
        match p {
            P::Unlock => {}
            P::FastFire => cu.fast_fire = true,
            P::RapidFire => cu.rapid_fire = true,
            P::DoubleDamage => cu.double_damage = true,
            P::QuadDamage => cu.quad_damage = true,
            P::DoubleAmmo => cu.double_ammo = true,
            P::QuadAmmo => cu.quad_ammo = true,
            P::LongShot => cu.long_shot = true,
            P::InfiniteRange => cu.infinite_range = true,
            P::WideShot => cu.wide_shot = true,
            P::WiderShot => cu.wider_shot = true,
            P::BigBang => cu.big_bang = true,
            P::BiggerBang => cu.bigger_bang = true,
            P::Cluster => cu.cluster = true,
        }
        cu.count += 1;
    }

    /// `__set__mMultipleKill`
    pub fn set_multikill(&mut self, n: i32, fps: f64) {
        self.multikill = n;
        self.multikill_tick = if n > 0 { get_ticks(n, fps) / 6.0 } else { 100000.0 };
    }

    /// `LogKills(1)`: chain +1, multiplier +1. Returns unlock indices.
    pub fn log_kill(&mut self, fps: f64) -> Vec<usize> {
        let n = self.multikill + 1;
        self.set_multikill(n, fps);
        self.set_multiplier(self.multiplier + 1, fps)
    }

    /// Zombie removed from the alive count (`__set__mZombieCount` on decrease).
    pub fn zombie_killed(&mut self) {
        self.zombies_alive -= 1;
        self.row.zombie_total -= 1;
        if self.row.zombie_total < self.row.zombie_count {
            self.row.zombie_count = self.row.zombie_total;
        }
    }

    pub fn devil_killed(&mut self) {
        self.devils_alive -= 1;
        self.row.devil_total -= 1;
        if self.row.devil_total < self.row.devil_count {
            self.row.devil_count = self.row.devil_total;
        }
    }

    pub fn quota_done(&self) -> bool {
        !(self.row.zombie_count > 0) && !(self.row.devil_count > 0)
    }

    /// Combo/multiplier decay at the end of `CUpgrades.Process`. Returns unlocks (none on decrease).
    pub fn decay(&mut self, fps: f64) {
        self.multikill_tick -= 1.0;
        if self.multikill_tick < 0.0 {
            self.set_multikill(0, fps);
        }
        self.multiplier_tick -= 1.0;
        if self.multiplier_tick < 0.0 {
            self.set_multiplier(self.multiplier - 1, fps);
        }
    }

    /// `SetDifficulty`: walk level and multiplier up silently; returns unlock indices.
    pub fn set_difficulty(&mut self, start_level: i32, start_mult: i32, fps: f64) -> Vec<usize> {
        self.set_level(start_level);
        let mut all = Vec::new();
        for m in 2..=start_mult {
            all.extend(self.set_multiplier(m, fps));
        }
        all
    }

    /// 0..=1 remaining fraction of the multiplier timer (HUD bar); 0 at ×1.
    pub fn multiplier_ratio(&self) -> f64 {
        if self.multiplier <= 1 || self.multiplier_tick_total <= 0.0 {
            0.0
        } else {
            (self.multiplier_tick / self.multiplier_tick_total).clamp(0.0, 1.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn level_table_closed_forms() {
        let t = level_table(true);
        for (l, &r) in t.iter().enumerate().skip(1) {
            let lf = l as i32;
            assert_eq!(r.zombie_spawn_rate, (26 - lf).max(1), "L{l}");
            assert_eq!(r.zombie_count, (5 * lf + 5).min(60));
            assert_eq!(r.zombie_total, 5 * lf + 5);
            assert_eq!(r.devil_spawn_rate, 251 - lf);
            if l >= 2 {
                assert_eq!(r.devil_total, (1.0 + 0.25 * (l as f64 - 2.0)).floor() as i32);
            }
        }
        assert_eq!(t[1].devil_count, 0);
        assert_eq!(t[2].devil_count, 1);
        assert_eq!(t[6].devil_count, 2);
        assert_eq!(t[9].devil_count, 3);
        assert_eq!(t[12].devil_count, 3, "f64 accumulation quirk: 3.9999999999999996");
        assert_eq!(t[13].devil_count, 4);
        assert_eq!(t[16].devil_count, 5);
        assert!((t[1].speed_up - 1.1).abs() < 1e-12);
        assert_eq!(t[40].speed_up, 5.0);
    }
    #[test]
    fn get_ticks_table() {
        let f = |i| floor(get_ticks(i, 25.0)) as i32 + 1;
        assert_eq!(f(1), 75);
        assert_eq!(f(10), 60);
        assert_eq!(f(30), 34);
        assert_eq!(f(50), 17);
        assert_eq!(f(95), 4);
    }
    #[test]
    fn unlocks_fire_once_in_order() {
        let mut u = Upgrades::new(true);
        u.set_level(1);
        let mut got = vec![];
        for m in 2..=130 {
            got.extend(u.set_multiplier(m, 25.0));
        }
        assert_eq!(got.len(), 58);
        assert!(u.weapons_unlocked.iter().all(|&b| b));
        assert!(u.set_multiplier(5, 25.0).is_empty());
        assert!(u.weapon[WeaponId::Uzi as usize].rapid_fire);
        assert_eq!(u.barrel.bigbang(), 2);
    }
    #[test]
    fn kill_bookkeeping_clamps_cap() {
        let mut u = Upgrades::new(true);
        u.set_level(1);
        for _ in 0..10 {
            u.zombies_alive += 1;
            u.zombie_killed();
        }
        assert!(u.quota_done());
    }
    #[test]
    fn multiplier_decays_one_step() {
        let mut u = Upgrades::new(true);
        u.set_multiplier(3, 25.0);
        let mut ticks = 0;
        while u.multiplier == 3 {
            u.decay(25.0);
            ticks += 1;
        }
        assert_eq!(u.multiplier, 2);
        assert_eq!(ticks, floor(get_ticks(3, 25.0)) as i32 + 1);
    }
}
