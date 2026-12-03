//! Weapon definitions (Thing/Weapon/*.as constructors) and per-instance state with the
//! original's lazy upgrade application (`CUpgrades.ApplyUpgrade_Weapon`, CUpgrades.as:235-305).

use serde::{Deserialize, Serialize};

pub const INFINITE_AMMO: i32 = 999_999;
pub const NUM_WEAPONS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum WeaponId {
    Pistol = 0,
    Uzi = 1,
    Shotgun = 2,
    Barrel = 3,
    Grenade = 4,
    FakeWall = 5,
    Mine = 6,
    Rocket = 7,
    ChargePack = 8,
    Railgun = 9,
}

pub const ALL_WEAPONS: [WeaponId; NUM_WEAPONS] = [
    WeaponId::Pistol,
    WeaponId::Uzi,
    WeaponId::Shotgun,
    WeaponId::Barrel,
    WeaponId::Grenade,
    WeaponId::FakeWall,
    WeaponId::Mine,
    WeaponId::Rocket,
    WeaponId::ChargePack,
    WeaponId::Railgun,
];

impl WeaponId {
    pub fn from_index(i: usize) -> WeaponId {
        ALL_WEAPONS[i % NUM_WEAPONS]
    }
    pub fn def(self) -> &'static WeaponDef {
        &WEAPON_DEFS[self as usize]
    }
}

#[derive(Debug)]
pub struct WeaponDef {
    pub id: WeaponId,
    pub name: &'static str,
    pub short_name: &'static str,
    pub damage: f64,
    pub fire_rate: i32,
    pub ammo: i32,
    pub auto: bool,
    pub on_release: bool,
    pub range: f64,
}

/// Base stats, in roster order (InitWeapons, CThing_Creature_Player.as:305-317).
pub const WEAPON_DEFS: [WeaponDef; NUM_WEAPONS] = [
    // Pistol: Fire hard-codes range 8 (W/CThing_Weapon_Pistol.as:38)
    WeaponDef { id: WeaponId::Pistol, name: "Pistol", short_name: "Pistol", damage: 26.0, fire_rate: 8, ammo: INFINITE_AMMO, auto: false, on_release: false, range: 8.0 },
    WeaponDef { id: WeaponId::Uzi, name: "UZI", short_name: "UZI", damage: 35.0, fire_rate: 4, ammo: 100, auto: true, on_release: false, range: 8.0 },
    WeaponDef { id: WeaponId::Shotgun, name: "Shotgun", short_name: "Shotgun", damage: 51.0, fire_rate: 12, ammo: 20, auto: false, on_release: false, range: 7.0 },
    WeaponDef { id: WeaponId::Barrel, name: "Barrels", short_name: "Barrels", damage: 150.0, fire_rate: 1, ammo: 10, auto: false, on_release: false, range: 0.0 },
    WeaponDef { id: WeaponId::Grenade, name: "Grenades", short_name: "Grenades", damage: 150.0, fire_rate: 12, ammo: 20, auto: false, on_release: true, range: 6.0 },
    WeaponDef { id: WeaponId::FakeWall, name: "Fake Walls", short_name: "Walls", damage: 100.0, fire_rate: 1, ammo: 5, auto: false, on_release: false, range: 0.0 },
    WeaponDef { id: WeaponId::Mine, name: "Claymore", short_name: "Mines", damage: 100.0, fire_rate: 1, ammo: 10, auto: false, on_release: false, range: 0.0 },
    WeaponDef { id: WeaponId::Rocket, name: "Rocket Launcher", short_name: "Rockets", damage: 250.0, fire_rate: 12, ammo: 20, auto: false, on_release: false, range: 0.0 },
    WeaponDef { id: WeaponId::ChargePack, name: "Charge Packs", short_name: "Charges", damage: 150.0, fire_rate: 1, ammo: 10, auto: false, on_release: false, range: 0.0 },
    WeaponDef { id: WeaponId::Railgun, name: "Railgun", short_name: "Railgun", damage: 100.0, fire_rate: 5, ammo: 15, auto: false, on_release: false, range: 10.0 },
];

/// Upgrade flags of one weapon or object class (`CUpgrades[classID]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassUpgrades {
    pub double_damage: bool,
    pub quad_damage: bool,
    pub fast_fire: bool,
    pub rapid_fire: bool,
    pub big_bang: bool,
    pub bigger_bang: bool,
    pub cluster: bool,
    pub wide_shot: bool,
    pub wider_shot: bool,
    pub double_ammo: bool,
    pub quad_ammo: bool,
    pub long_shot: bool,
    pub infinite_range: bool,
    /// `IDCount` — bumps on every upgrade of this class.
    pub count: u32,
}

impl ClassUpgrades {
    pub fn bigbang(&self) -> u8 {
        if self.bigger_bang {
            2
        } else if self.big_bang {
            1
        } else {
            0
        }
    }
}

/// One player's instance of a weapon.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WeaponInst {
    pub id: WeaponId,
    pub active: bool,
    pub ammo: i32,
    pub total_ammo: i32,
    pub fire_rate_count: i32,
    pub damage: f64,
    pub fire_rate: i32,
    pub auto: bool,
    pub range: f64,
    pub wide_shot: u8,
    pub cluster: bool,
    pub bigbang: u8,
    pub applied: u32,
    /// Charge pack: next fire detonates.
    pub detonate: bool,
}

impl WeaponInst {
    /// Fresh instance (constructor values) — `AddWeapon` builds one on every unlock/pickup.
    pub fn new(id: WeaponId, active: bool) -> WeaponInst {
        let d = id.def();
        WeaponInst {
            id,
            active,
            ammo: d.ammo,
            total_ammo: d.ammo,
            fire_rate_count: 0,
            damage: d.damage,
            fire_rate: d.fire_rate,
            auto: d.auto,
            range: d.range,
            wide_shot: 0,
            cluster: false,
            bigbang: 0,
            applied: u32::MAX,
            detonate: false,
        }
    }

    pub fn infinite(&self) -> bool {
        self.total_ammo == INFINITE_AMMO
    }

    /// `ApplyUpgrade_Weapon`: recompute from original stats when the class changed.
    pub fn apply_upgrades(&mut self, u: &ClassUpgrades) {
        if self.applied == u.count {
            return;
        }
        self.applied = u.count;
        let d = self.id.def();
        let mult = if u.quad_damage {
            4.0
        } else if u.double_damage {
            2.0
        } else {
            1.0
        };
        self.damage = d.damage * mult;
        if u.rapid_fire {
            self.fire_rate = crate::math::as_round((d.fire_rate as f64 / 4.0).max(2.0)) as i32;
            self.fire_rate_count = 0;
            self.auto = true;
        } else {
            self.fire_rate = d.fire_rate;
            self.auto = d.auto || u.fast_fire;
        }
        self.bigbang = u.bigbang();
        self.cluster = u.cluster;
        self.wide_shot = if u.wider_shot {
            2
        } else if u.wide_shot {
            1
        } else {
            0
        };
        if d.ammo != INFINITE_AMMO {
            let m = if u.quad_ammo {
                Some(4)
            } else if u.double_ammo {
                Some(2)
            } else {
                None
            };
            if let Some(m) = m {
                // every re-application with an ammo flag refills (parity quirk)
                self.total_ammo = d.ammo * m;
                self.ammo = self.total_ammo;
            }
        }
        self.range = if u.infinite_range {
            100.0
        } else if u.long_shot {
            d.range * 1.5
        } else {
            d.range
        };
    }

    /// `DecrementAmmo`
    pub fn decrement(&mut self) {
        if self.total_ammo != INFINITE_AMMO {
            self.ammo -= 1;
        }
        self.fire_rate_count = self.fire_rate;
    }

    /// `EmptyWeapon`
    pub fn empty(&mut self) {
        if !self.infinite() {
            self.ammo = 0;
        }
    }

    /// `WeaponEmpty` (charge packs additionally consider placed packs — handled by caller).
    pub fn is_empty(&self) -> bool {
        self.ammo <= 0
    }
}

/// Shotgun pellet angle offsets in degrees and whether the pellet is delayed one tick
/// (CThing_Weapon_Shotgun.as:40-59).
pub fn shotgun_pellets(wide_shot: u8) -> Vec<(f64, bool)> {
    let mut v = vec![(0.0, false)];
    let step = 1.25 * (wide_shot as f64 + 1.0);
    let mut off = step;
    let pairs = if wide_shot != 0 { 2 } else { 1 };
    for i in 0..pairs {
        let delayed = i >= 1;
        v.push((-off, delayed));
        v.push((off, delayed));
        off += step;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shotgun_fans() {
        let a: Vec<f64> = shotgun_pellets(0).iter().map(|p| p.0).collect();
        assert_eq!(a, vec![0.0, -1.25, 1.25]);
        let b: Vec<f64> = shotgun_pellets(1).iter().map(|p| p.0).collect();
        assert_eq!(b, vec![0.0, -2.5, 2.5, -5.0, 5.0]);
        let c: Vec<f64> = shotgun_pellets(2).iter().map(|p| p.0).collect();
        assert_eq!(c, vec![0.0, -3.75, 3.75, -7.5, 7.5]);
    }
    #[test]
    fn rapid_fire_and_ammo_upgrades() {
        let mut w = WeaponInst::new(WeaponId::Uzi, true);
        let mut u = ClassUpgrades { rapid_fire: true, count: 1, ..Default::default() };
        w.apply_upgrades(&u);
        assert_eq!((w.fire_rate, w.auto), (2, true));
        u.double_ammo = true;
        u.count = 2;
        w.ammo = 3;
        w.apply_upgrades(&u);
        assert_eq!((w.ammo, w.total_ammo), (200, 200));
        let mut r = WeaponInst::new(WeaponId::Railgun, true);
        r.apply_upgrades(&ClassUpgrades { rapid_fire: true, count: 1, ..Default::default() });
        assert_eq!(r.fire_rate, 2); // round(max(1.25, 2))
        let mut p = WeaponInst::new(WeaponId::Pistol, true);
        p.apply_upgrades(&ClassUpgrades { double_damage: true, count: 1, ..Default::default() });
        assert_eq!(p.damage, 52.0);
    }
}
