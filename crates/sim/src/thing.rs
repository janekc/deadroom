//! Thing arena (`CThing`, `CThing_Collection`) and per-kind data.

use crate::input::InputFrame;
use crate::math::V3;
use crate::weapons::WeaponInst;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ThingId {
    pub idx: u32,
    pub gn: u32,
}

/// Thing flags (CThing.as:90-95).
pub mod tflag {
    pub const COLLIDABLE: u8 = 1;
    pub const SORT_FLOOR: u8 = 16;
    pub const DEAD: u8 = 32;
}

/// Affect type bits (CThing_Affect.as:27-37).
pub mod affect {
    pub const BULLET: u16 = 1;
    pub const EXPLOSION: u16 = 4;
    pub const PUSH: u16 = 16;
    pub const ZOMBIE_ATTACK: u16 = 64;
    pub const PLAYER_LOS: u16 = 128;
    pub const DEVIL_ATTACK: u16 = 256;
    pub const FIREBALL: u16 = 512;
}

/// A queued attack (`CThing_Affect`), applied in the target's own next `Process`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Affect {
    pub kind: u16,
    pub damage: f64,
    /// Position of the affector (shot / explosion / zombie) when the affect was created.
    pub from: V3,
    /// Explosion radius (only for `EXPLOSION`).
    pub radius: f64,
    /// `mID` of the affector.
    pub gid: u32,
}

impl Affect {
    /// `AffectThing`: damage actually dealt (explosion falloff, CThing_Affect_Explosion.as:15-34).
    pub fn damage_at(&self, target: V3) -> f64 {
        if self.kind == affect::EXPLOSION {
            let d = target.dist2d(self.from);
            if d > self.radius {
                return 0.0;
            }
            let r = d / self.radius;
            if r <= 0.5 {
                self.damage
            } else if r <= 0.75 {
                self.damage * 0.75
            } else {
                self.damage * 0.5
            }
        } else {
            self.damage
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum St {
    EnterMap,
    Wait,
    CellToCell,
    Turn,
    Sleep,
    GotoPlayer,
    Attack,
    RemoveObject,
    BulletHit,
    ExplosionHit,
    ZombieHit,
    Dying,
    Dead,
    PlayerControl,
    Respawn,
}

/// Animation slot (frame counts from the original character data; see notes/creatures_ai.md §1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnimKind {
    Stand,
    Walk,
    Attack,
    Hit1,
    Hit2,
    Dying,
    Dead,
}

impl AnimKind {
    pub fn frames(self) -> f64 {
        match self {
            AnimKind::Stand => 1.0,
            AnimKind::Walk => 8.0, // 5 frames played 0,1,2,3,4,3,2,1
            AnimKind::Attack => 4.0,
            AnimKind::Hit1 | AnimKind::Hit2 => 2.0,
            AnimKind::Dying => 5.0,
            AnimKind::Dead => 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Anim {
    pub kind: AnimKind,
    pub frame: f64,
}

impl Anim {
    pub fn new(kind: AnimKind) -> Anim {
        Anim { kind, frame: 0.0 }
    }
    /// `SetAnimation`: resets only when the animation actually changes.
    pub fn set(&mut self, kind: AnimKind) {
        if self.kind != kind {
            self.kind = kind;
            self.frame = 0.0;
        }
    }
    /// `Animate(s)`: returns true on the tick the frame counter wraps.
    pub fn animate(&mut self, s: f64) -> bool {
        let n = self.kind.frames();
        let cur = self.frame;
        let next = cur + s;
        self.frame = next % n;
        next >= n && next > cur
    }
    /// `Animate_RetObj`: (anim_end, new_integer_frame, frame_index).
    pub fn animate_ret(&mut self, s: f64) -> (bool, bool, u32) {
        let n = self.kind.frames();
        let cur = self.frame;
        let next = cur + s;
        self.frame = next % n;
        let end = next >= n && next > cur;
        let newf = (cur as u32) != (next as u32);
        (end, newf, self.frame as u32)
    }
}

/// Shared creature state (`CThing_Creature`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Creature {
    pub life: f64,
    pub max_life: f64,
    pub speed: f64,
    pub mass: f64,
    pub state: St,
    pub state_count: f64,
    pub return_state: St,
    pub base_state: St,
    pub delta: V3,
    pub anim: Anim,
    /// `mNewCell` + `mNewCell_Flags`.
    pub collide_cell: Option<((i32, i32), u16)>,
    pub direction_cell: (i32, i32),
    pub target_angle: f64,
    pub angle_delta: f64,
    pub return_angle: f64,
    pub invincible: i32,
    pub score: u32,
    pub damage: f64,
    // devil
    pub attack_angle: f64,
    pub damage_multiply: bool,
    pub can_attack: bool,
    pub fire_rate_count: i32,
    pub attack_range: f64,
    /// Last hit direction for rendering.
    pub hit_angle: f64,
}

impl Creature {
    pub fn new(life: f64, speed: f64, mass: f64) -> Creature {
        Creature {
            life,
            max_life: life,
            speed,
            mass,
            state: St::Wait,
            state_count: 0.0,
            return_state: St::Wait,
            base_state: St::Wait,
            delta: V3::ZERO,
            anim: Anim::new(AnimKind::Stand),
            collide_cell: None,
            direction_cell: (0, 0),
            target_angle: 0.0,
            angle_delta: 0.0,
            return_angle: 0.0,
            invincible: 0,
            score: 0,
            damage: 0.0,
            attack_angle: 0.0,
            damage_multiply: false,
            can_attack: false,
            fire_rate_count: 0,
            attack_range: 0.0,
            hit_angle: 0.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlayerData {
    pub c: Creature,
    pub slot: u8,
    pub weapons: Vec<WeaponInst>,
    pub current: usize,
    pub input: InputFrame,
    pub aim: f64,
    pub aim_dist: f64,
    /// `IsPressed` latch (set by a press edge, consumed by press-triggered weapons).
    pub fire_pressed: bool,
    /// `IsReleased` latch.
    pub fire_released: bool,
    pub fire_down: bool,
    /// Last movement result for animation ("moved"/"").
    pub moving: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Barrel {
    pub damage: f64,
    pub waiting_for_player: bool,
    pub growing: bool,
    pub bigbang: u8,
    pub cluster: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wall {
    pub life: f64,
    pub max_life: f64,
    pub waiting_for_player: bool,
    pub growing: bool,
    pub dying: i32,
    pub sleeping: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mine {
    pub damage: f64,
    pub test_flags: u16,
    pub waiting_clear: bool,
    pub counter: f64,
    pub armed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChargePack {
    pub damage: f64,
    pub detonate: bool,
    pub counter: f64,
    pub owner_slot: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pickup {
    pub delete_on_pickup: bool,
    pub life: i32,
    pub hidden_for: i32,
    pub home: (i32, i32),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bullet {
    pub damage: f64,
    pub dest: V3,
    pub life: i32,
    pub delay: bool,
    pub fired: bool,
    pub pierce: bool,
    pub drift: V3,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rocket {
    pub damage: f64,
    pub vel: V3,
    pub bigbang: u8,
    pub cluster: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Grenade {
    pub damage: f64,
    pub vel: V3,
    pub life: i32,
    pub bigbang: u8,
    pub cluster: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fireball {
    pub damage: f64,
    pub vel: V3,
    pub breaker: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Explosion {
    pub damage: f64,
    pub radius: f64,
    pub delay: i32,
    pub cluster: bool,
    pub bigbang: u8,
    pub exploded: bool,
    pub anim: f64,
    pub started: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Kind {
    Player(Box<PlayerData>),
    Zombie(Creature),
    Devil(Creature),
    Barrel(Barrel),
    Wall(Wall),
    Mine(Mine),
    ChargePack(ChargePack),
    Pickup(Pickup),
    Bullet(Bullet),
    Rocket(Rocket),
    Grenade(Grenade),
    Cluster(Grenade),
    Fireball(Fireball),
    Explosion(Explosion),
}

impl Kind {
    pub fn class(&self) -> Class {
        match self {
            Kind::Player(_) => Class::Player,
            Kind::Zombie(_) => Class::Zombie,
            Kind::Devil(_) => Class::Devil,
            Kind::Barrel(_) => Class::Barrel,
            Kind::Wall(_) => Class::Wall,
            Kind::Mine(_) => Class::Mine,
            Kind::ChargePack(_) => Class::ChargePack,
            Kind::Pickup(_) => Class::Pickup,
            Kind::Bullet(b) => {
                if b.pierce {
                    Class::Railgun
                } else {
                    Class::Bullet
                }
            }
            Kind::Rocket(_) => Class::Rocket,
            Kind::Grenade(_) => Class::Grenade,
            Kind::Cluster(_) => Class::Cluster,
            Kind::Fireball(_) => Class::Fireball,
            Kind::Explosion(_) => Class::Explosion,
        }
    }
    pub fn creature(&self) -> Option<&Creature> {
        match self {
            Kind::Player(p) => Some(&p.c),
            Kind::Zombie(c) | Kind::Devil(c) => Some(c),
            _ => None,
        }
    }
    pub fn creature_mut(&mut self) -> Option<&mut Creature> {
        match self {
            Kind::Player(p) => Some(&mut p.c),
            Kind::Zombie(c) | Kind::Devil(c) => Some(c),
            _ => None,
        }
    }
}

/// Entity class tag (also the wire `kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Class {
    Player = 0,
    Zombie = 1,
    Devil = 2,
    Barrel = 3,
    Wall = 4,
    Mine = 5,
    ChargePack = 6,
    Pickup = 7,
    Bullet = 8,
    Railgun = 9,
    Rocket = 10,
    Grenade = 11,
    Cluster = 12,
    Fireball = 13,
    Explosion = 14,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Thing {
    pub uid: u32,
    /// `mID`: hit-filter group (parent's id, or own uid).
    pub gid: u32,
    pub pos: V3,
    pub angle: f64,
    pub radius: Option<f64>,
    pub height: f64,
    pub flags: u8,
    pub affect_flags: u16,
    pub affectors: Vec<Affect>,
    pub mapwho: Option<(i32, i32)>,
    pub deleted: bool,
    /// Owning player slot (for placed objects, shots, explosions).
    pub owner: Option<u8>,
    /// 0..1 draw alpha.
    pub alpha: f32,
    pub kind: Kind,
}

impl Thing {
    pub fn radius(&self) -> f64 {
        self.radius.unwrap_or(f64::NAN)
    }
    pub fn collidable(&self) -> bool {
        self.flags & tflag::COLLIDABLE != 0
    }
    pub fn dead(&self) -> bool {
        self.flags & tflag::DEAD != 0
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Things {
    slots: Vec<Option<Thing>>,
    gens: Vec<u32>,
    free: Vec<u32>,
    /// Creation order (for newest-first processing).
    pub order: Vec<ThingId>,
    pub next_uid: u32,
}

impl Things {
    pub fn insert(&mut self, t: Thing) -> ThingId {
        let idx = if let Some(i) = self.free.pop() {
            self.slots[i as usize] = Some(t);
            i
        } else {
            self.slots.push(Some(t));
            self.gens.push(0);
            (self.slots.len() - 1) as u32
        };
        let id = ThingId { idx, gn: self.gens[idx as usize] };
        self.order.push(id);
        id
    }

    pub fn alloc_uid(&mut self) -> u32 {
        self.next_uid += 1;
        self.next_uid
    }

    pub fn get(&self, id: ThingId) -> Option<&Thing> {
        if self.gens.get(id.idx as usize) != Some(&id.gn) {
            return None;
        }
        self.slots[id.idx as usize].as_ref()
    }

    pub fn get_mut(&mut self, id: ThingId) -> Option<&mut Thing> {
        if self.gens.get(id.idx as usize) != Some(&id.gn) {
            return None;
        }
        self.slots[id.idx as usize].as_mut()
    }

    /// Temporarily remove a thing for processing (`put` it back afterwards).
    pub fn take(&mut self, id: ThingId) -> Option<Thing> {
        if self.gens.get(id.idx as usize) != Some(&id.gn) {
            return None;
        }
        self.slots[id.idx as usize].take()
    }

    pub fn put(&mut self, id: ThingId, t: Thing) {
        self.slots[id.idx as usize] = Some(t);
    }

    /// Permanently remove (dispose).
    pub fn remove(&mut self, id: ThingId) -> Option<Thing> {
        let t = self.take(id)?;
        self.gens[id.idx as usize] = self.gens[id.idx as usize].wrapping_add(1);
        self.free.push(id.idx);
        Some(t)
    }

    pub fn compact_order(&mut self) {
        let gens = &self.gens;
        let slots = &self.slots;
        self.order.retain(|id| gens[id.idx as usize] == id.gn && slots[id.idx as usize].is_some());
    }

    pub fn iter(&self) -> impl Iterator<Item = (ThingId, &Thing)> {
        self.order.iter().filter_map(move |&id| self.get(id).map(|t| (id, t)))
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anim_wrap_semantics() {
        let mut a = Anim::new(AnimKind::Attack);
        let ends: Vec<i32> = (0..20).filter(|_| a.animate(0.5)).collect();
        assert_eq!(ends, vec![7, 15]);
    }
}
