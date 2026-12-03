//! Weapon selection, `CThing_Weapon.Update` and each weapon's `Fire`.

use crate::consts::*;
use crate::event::{Event, Sfx};
use crate::math::*;
use crate::thing::*;
use crate::weapons::{NUM_WEAPONS, WeaponId, shotgun_pellets};
use crate::world::{Mode, World};

/// Muzzle position for an aim angle (SPEC §2.2): forward + right-hand offset, at muzzle height.
pub fn muzzle(pos: V3, aim: f64) -> V3 {
    let f = dir(aim);
    let r = V3::new(-f.y, f.x, 0.0);
    let mut m = pos.add(f.scale(MUZZLE_FORWARD)).add(r.scale(MUZZLE_SIDE));
    m.z = MUZZLE_Z;
    m
}

impl World {
    fn packs_of(&self, slot: u8) -> usize {
        self.things
            .iter()
            .filter(|(_, t)| !t.deleted && matches!(&t.kind, Kind::ChargePack(c) if c.owner_slot == slot))
            .count()
    }

    fn weapon_empty(&self, p: &PlayerData, w: usize) -> bool {
        let wi = &p.weapons[w];
        if wi.id == WeaponId::ChargePack {
            self.packs_of(p.slot) == 0 && wi.ammo <= 0
        } else {
            wi.is_empty()
        }
    }

    /// `NextWeapon` / `PrevWeapon`: unlocked and non-empty, cyclic in roster order.
    pub(crate) fn cycle_weapon(&self, t: &Thing, step: i32) -> Option<usize> {
        let Kind::Player(p) = &t.kind else { return None };
        let n = NUM_WEAPONS as i32;
        let mut i = p.current as i32;
        for _ in 0..n {
            i = (i + step).rem_euclid(n);
            let iu = i as usize;
            if p.weapons[iu].active && !self.weapon_empty(p, iu) {
                return Some(iu);
            }
        }
        None
    }

    /// `SelectWeapon`: only if unlocked and not empty; resets the cooldown (`Reset`).
    pub(crate) fn select_weapon(&mut self, t: &mut Thing, w: usize) {
        let packs = match &t.kind {
            Kind::Player(p) => self.packs_of(p.slot),
            _ => return,
        };
        let Kind::Player(p) = &mut t.kind else { return };
        let empty = {
            let wi = &p.weapons[w];
            if wi.id == WeaponId::ChargePack { packs == 0 && wi.ammo <= 0 } else { wi.is_empty() }
        };
        if !p.weapons[w].active || empty {
            return;
        }
        p.current = w;
        let wi = &mut p.weapons[w];
        wi.fire_rate_count = 0;
        if wi.id == WeaponId::ChargePack {
            wi.detonate = packs > 0 && wi.ammo <= 0;
        }
    }

    pub(crate) fn detonate_packs(&mut self, slot: u8) {
        let ids: Vec<ThingId> = self
            .things
            .iter()
            .filter(|(_, t)| !t.deleted && matches!(&t.kind, Kind::ChargePack(c) if c.owner_slot == slot))
            .map(|(id, _)| id)
            .collect();
        for id in ids {
            if let Some(Kind::ChargePack(c)) = self.things.get_mut(id).map(|t| &mut t.kind) {
                c.detonate = true;
            }
        }
    }

    /// `CThing_Weapon.Update(FIRE)` for the selected weapon (CThing_Weapon.as:58-94).
    pub(crate) fn weapon_update(&mut self, id: ThingId, t: &mut Thing) {
        let (cur, empty, slot) = match &t.kind {
            Kind::Player(p) => (p.current, self.weapon_empty(p, p.current), p.slot),
            _ => return,
        };
        let cu = self.up.weapon[cur];
        let Kind::Player(p) = &mut t.kind else { return };
        p.weapons[cur].apply_upgrades(&cu);
        if empty {
            let name = p.weapons[cur].id.def().name;
            p.current = 0;
            p.weapons[0].fire_rate_count = 0;
            if slot == p.slot {
                self.msg_out_of_ammo(name);
            }
            return;
        }
        let w = &mut p.weapons[cur];
        w.fire_rate_count -= 1;
        if w.fire_rate_count > 0 {
            return;
        }
        w.fire_rate_count = 0;
        let def = w.id.def();
        let fire = if def.on_release && !w.auto {
            let r = p.fire_released;
            if r {
                p.fire_released = false;
                p.fire_pressed = false;
            }
            r
        } else if !w.auto {
            let r = p.fire_pressed;
            p.fire_pressed = false;
            r
        } else {
            p.fire_down
        };
        if fire {
            self.fire(id, t, cur);
        }
    }

    fn fire(&mut self, _id: ThingId, t: &mut Thing, cur: usize) {
        let Kind::Player(p) = &mut t.kind else { return };
        let slot = p.slot;
        let aim = p.aim;
        let aim_dist = p.aim_dist;
        let w = p.weapons[cur].clone();
        let m = muzzle(t.pos, aim);
        let gid = t.gid;
        let mut used = true;
        let flash = |me: &mut World, sfx: Sfx| {
            me.ev(Event::Muzzle { x: m.x as f32, y: m.y as f32, z: m.z as f32, angle: aim as f32, slot });
            me.sound(sfx, m);
        };
        match w.id {
            WeaponId::Pistol | WeaponId::Uzi => {
                flash(self, if w.id == WeaponId::Pistol { Sfx::Pistol } else { Sfx::Uzi });
                let range = if w.id == WeaponId::Pistol { 8.0 } else { w.range };
                self.spawn_bullet(m, aim, gid, slot, w.damage, range, false, false);
            }
            WeaponId::Shotgun => {
                flash(self, Sfx::Shotgun);
                for (deg, delayed) in shotgun_pellets(w.wide_shot) {
                    self.spawn_bullet(m, aim + deg * PI / 180.0, gid, slot, w.damage, w.range, delayed, false);
                }
            }
            WeaponId::Railgun => {
                flash(self, Sfx::Railgun);
                self.spawn_bullet(m, aim, gid, slot, w.damage, w.range, false, true);
            }
            WeaponId::Rocket => {
                flash(self, Sfx::Rocket);
                self.spawn_rocket(m, aim, gid, slot, w.damage, w.bigbang, w.cluster);
            }
            WeaponId::Grenade => {
                let power = self.grenade_power_for(aim_dist);
                self.spawn_grenade(m, aim, gid, slot, w.damage, power, w.bigbang, w.cluster);
            }
            WeaponId::Barrel | WeaponId::FakeWall | WeaponId::Mine | WeaponId::ChargePack => {
                let c = m.cell();
                if w.id == WeaponId::ChargePack && w.detonate {
                    self.detonate_packs(slot);
                    if let Kind::Player(p) = &mut t.kind {
                        p.weapons[cur].detonate = false;
                    }
                    return;
                }
                if w.id == WeaponId::ChargePack {
                    self.sound(Sfx::PlaceMine, m);
                }
                if self.map.child_count(c.0, c.1) > 1 {
                    used = false;
                } else {
                    let centre = V3::new(c.0 as f64 + 0.5, c.1 as f64 + 0.5, 0.0);
                    match w.id {
                        WeaponId::Barrel => {
                            self.sound(Sfx::PlaceBarrel, centre);
                            self.spawn_barrel(centre, w.damage, Some(slot));
                        }
                        WeaponId::FakeWall => {
                            self.sound(Sfx::PlaceBarrel, centre);
                            self.spawn_wall(centre, Some(slot));
                        }
                        WeaponId::Mine => {
                            self.sound(Sfx::PlaceMine, centre);
                            let dm = self.settings.mode == Mode::Deathmatch;
                            self.spawn_mine(centre, gid, slot, w.damage, dm);
                        }
                        _ => {
                            self.spawn_chargepack(centre, gid, slot, w.damage);
                            if let Kind::Player(p) = &mut t.kind {
                                p.weapons[cur].detonate = true;
                            }
                        }
                    }
                }
            }
        }
        if used && let Kind::Player(p) = &mut t.kind {
            p.weapons[cur].decrement();
        }
    }
}
