//! Render-facing view of the world and its delta encoding (SPEC §3.3).
//! Solo play renders `View::capture` directly; online play rebuilds the same `View` from
//! `Snapshot` deltas.

use crate::event::Event;
use crate::math::{V3, angle_to_u16};
use crate::thing::{AnimKind, Kind, St, Thing, tflag};
use crate::weapons::NUM_WEAPONS;
use crate::world::World;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod eflag {
    pub const VISIBLE: u8 = 1;
    pub const DEAD: u8 = 2;
    pub const SORT_FLOOR: u8 = 4;
    pub const ARMED: u8 = 8;
    pub const EXPLODED: u8 = 16;
}

/// Quantised entity state. Positions in cells·256, z in cells·256, angle in 2π/256.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityState {
    pub uid: u32,
    pub class: u8,
    pub x: u16,
    pub y: u16,
    pub z: i16,
    pub angle: u8,
    pub anim: u8,
    pub frame: u8,
    pub life: u8,
    pub alpha: u8,
    pub flags: u8,
    pub owner: u8,
    pub radius: u8,
}

impl EntityState {
    pub fn pos(&self) -> V3 {
        V3::new(self.x as f64 / 256.0, self.y as f64 / 256.0, self.z as f64 / 256.0)
    }
    pub fn angle(&self) -> f64 {
        self.angle as f64 / 256.0 * crate::math::TAU
    }
    pub fn class(&self) -> crate::thing::Class {
        use crate::thing::Class::*;
        const C: [crate::thing::Class; 15] =
            [Player, Zombie, Devil, Barrel, Wall, Mine, ChargePack, Pickup, Bullet, Railgun, Rocket, Grenade, Cluster, Fireball, Explosion];
        C[(self.class as usize).min(14)]
    }

    pub fn from_thing(t: &Thing) -> EntityState {
        let q = |v: f64| (v * 256.0).clamp(0.0, 65535.0) as u16;
        let (anim, frame, life) = match t.kind.creature() {
            Some(c) => (
                anim_code(c.anim.kind, c.state),
                (c.anim.frame * 32.0).clamp(0.0, 255.0) as u8,
                ((c.life / c.max_life).clamp(0.0, 1.0) * 255.0) as u8,
            ),
            None => match &t.kind {
                Kind::Wall(w) => (0, 0, ((w.life / w.max_life).clamp(0.0, 1.0) * 255.0) as u8),
                Kind::Explosion(e) => (0, e.anim.clamp(0.0, 255.0) as u8, 255),
                _ => (0, 0, 255),
            },
        };
        let mut flags = 0;
        if t.mapwho.is_some() && World::player_visible(t) {
            flags |= eflag::VISIBLE;
        }
        if t.flags & tflag::DEAD != 0 {
            flags |= eflag::DEAD;
        }
        if t.flags & tflag::SORT_FLOOR != 0 {
            flags |= eflag::SORT_FLOOR;
        }
        match &t.kind {
            Kind::Mine(m) if m.armed => flags |= eflag::ARMED,
            Kind::ChargePack(c) if c.detonate => flags |= eflag::ARMED,
            Kind::Explosion(e) => {
                if e.exploded {
                    flags |= eflag::EXPLODED;
                }
                flags |= eflag::VISIBLE;
            }
            _ => {}
        }
        let angle = match &t.kind {
            Kind::Player(p) => p.aim,
            _ => t.angle,
        };
        let radius = match &t.kind {
            Kind::Explosion(e) => e.radius,
            _ => t.radius.unwrap_or(0.0),
        };
        EntityState {
            uid: t.uid,
            class: t.kind.class() as u8,
            x: q(t.pos.x),
            y: q(t.pos.y),
            z: (t.pos.z * 256.0).clamp(-32768.0, 32767.0) as i16,
            angle: (angle_to_u16(angle) >> 8) as u8,
            anim,
            frame,
            life,
            alpha: (t.alpha.clamp(0.0, 1.0) * 255.0) as u8,
            flags,
            owner: t.owner.unwrap_or(255),
            radius: (radius * 64.0).clamp(0.0, 255.0) as u8,
        }
    }
}

/// Animation code: low 4 bits anim kind, high 4 bits coarse state.
pub fn anim_code(k: AnimKind, s: St) -> u8 {
    let a = k as u8;
    let st: u8 = match s {
        St::Attack => 1,
        St::BulletHit | St::ExplosionHit | St::ZombieHit => 2,
        St::Dying => 3,
        St::Dead => 4,
        St::Respawn => 5,
        _ => 0,
    };
    a | (st << 4)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WeaponView {
    pub active: bool,
    pub ammo: i32,
    pub total: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerState {
    pub slot: u8,
    pub uid: u32,
    pub life: f32,
    pub max_life: f32,
    pub current: u8,
    pub weapons: Vec<WeaponView>,
    pub invincible: u16,
    pub dead: bool,
    pub respawning: bool,
    pub x: f32,
    pub y: f32,
    /// Movement/knockback velocity (for prediction).
    pub vx: f32,
    pub vy: f32,
    pub stunned: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GlobalState {
    pub score: u64,
    pub multiplier: u16,
    pub mult_ratio: u8,
    pub level: u16,
    pub combo: u16,
    pub deaths: [u32; 2],
    pub paused: bool,
    pub zombies: u16,
    pub devils: u16,
    pub unlocked: Vec<bool>,
}

/// Everything the client renders for one tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub tick: u32,
    pub entities: BTreeMap<u32, EntityState>,
    pub players: [Option<PlayerState>; 2],
    pub global: GlobalState,
}

impl View {
    pub fn capture(w: &World) -> View {
        let mut entities = BTreeMap::new();
        for (_, t) in w.things.iter() {
            if !t.deleted || t.mapwho.is_some() {
                entities.insert(t.uid, EntityState::from_thing(t));
            }
        }
        View { tick: w.tick as u32, entities, players: [player_state(w, 0), player_state(w, 1)], global: global_state(w) }
    }

    /// Apply a delta (client side).
    pub fn apply(&mut self, s: &Snapshot) {
        if s.full {
            self.entities.clear();
        }
        self.tick = s.tick;
        for e in s.spawned.iter().chain(s.updated.iter()) {
            self.entities.insert(e.uid, *e);
        }
        for uid in &s.removed {
            self.entities.remove(uid);
        }
        for (i, p) in s.players.iter().enumerate() {
            if let Some(p) = p {
                self.players[i] = Some(p.clone());
            } else if s.full {
                self.players[i] = None;
            }
        }
        if let Some(g) = &s.global {
            self.global = g.clone();
        }
    }

    /// Diff `self` (previous) → `next` into a snapshot (server side).
    pub fn diff(&self, next: &View, full: bool) -> Snapshot {
        let mut s = Snapshot { tick: next.tick, full, ..Default::default() };
        for (uid, e) in &next.entities {
            match self.entities.get(uid) {
                None => s.spawned.push(*e),
                Some(old) if full || old != e => s.updated.push(*e),
                _ => {}
            }
        }
        if !full {
            s.removed = self.entities.keys().filter(|k| !next.entities.contains_key(k)).copied().collect();
        }
        for i in 0..2 {
            if full || self.players[i] != next.players[i] {
                s.players[i] = next.players[i].clone();
            }
        }
        if full || self.global != next.global {
            s.global = Some(next.global.clone());
        }
        s
    }
}

pub fn player_state(w: &World, slot: usize) -> Option<PlayerState> {
    let t = w.player(slot)?;
    let Kind::Player(p) = &t.kind else { return None };
    Some(PlayerState {
        slot: p.slot,
        uid: t.uid,
        life: p.c.life as f32,
        max_life: p.c.max_life as f32,
        current: p.current as u8,
        weapons: (0..NUM_WEAPONS).map(|i| WeaponView { active: p.weapons[i].active, ammo: p.weapons[i].ammo, total: p.weapons[i].total_ammo }).collect(),
        invincible: p.c.invincible.max(0) as u16,
        dead: t.dead() || matches!(p.c.state, St::Dying | St::Dead),
        respawning: p.c.state == St::Respawn,
        x: t.pos.x as f32,
        y: t.pos.y as f32,
        vx: p.c.delta.x as f32,
        vy: p.c.delta.y as f32,
        stunned: !matches!(p.c.state, St::PlayerControl),
    })
}

pub fn global_state(w: &World) -> GlobalState {
    GlobalState {
        score: w.score,
        multiplier: w.up.multiplier as u16,
        mult_ratio: (w.up.multiplier_ratio() * 255.0) as u8,
        level: w.up.level as u16,
        combo: w.up.multikill.max(0) as u16,
        deaths: w.deaths,
        paused: w.paused,
        zombies: w.count(crate::thing::Class::Zombie).max(0) as u16,
        devils: w.count(crate::thing::Class::Devil).max(0) as u16,
        unlocked: w.up.unlocked.clone(),
    }
}

/// One server tick, delta-encoded against the previous snapshot sent on the same socket.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub tick: u32,
    pub full: bool,
    /// Last `InputFrame.seq` applied for the receiving client.
    pub ack_seq: u32,
    pub spawned: Vec<EntityState>,
    pub updated: Vec<EntityState>,
    pub removed: Vec<u32>,
    pub players: [Option<PlayerState>; 2],
    pub global: Option<GlobalState>,
    pub events: Vec<Event>,
}
