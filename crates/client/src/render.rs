//! Procedural 2.5D renderer. Ground plane top-down at 32 px/cell; height lifts by
//! 32·sin45° px per unit (the original's projection). Painter's order by ground row, with
//! extruded blocks sorted at their front edge (equivalent to the original's cover layer).

use crate::input::{VIEW_H, VIEW_W, project};
use crate::session::Session;
use sim::event::DecalKind;
use macroquad::prelude::*;
use sim::consts::{CELL_PX, PROJ_K};
use sim::map::flag;
use sim::math::V3;
use sim::snapshot::{EntityState, eflag};
use sim::thing::Class;

/// Whether the floor render target must be flipped when drawn (render-target y convention).
const FLOOR_FLIP: bool = false;

const ZPX: f32 = (CELL_PX * PROJ_K) as f32;

fn hash(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 12)
}

fn shade(c: Color, k: f32) -> Color {
    Color::new((c.r * k).min(1.0), (c.g * k).min(1.0), (c.b * k).min(1.0), c.a)
}

fn with_alpha(c: Color, a: f32) -> Color {
    Color::new(c.r, c.g, c.b, c.a * a)
}

/// Block height (cells) and colours per height class.
fn block_style(class: u8) -> (f32, Color, Color) {
    match class {
        1 => (0.8, Color::from_hex(0x8a6a3e), Color::from_hex(0x5c4426)),
        3 => (2.0, Color::from_hex(0x7f8796), Color::from_hex(0x4c525d)),
        _ => (1.35, Color::from_hex(0x5d6574), Color::from_hex(0x363b45)),
    }
}

pub struct Renderer {
    floor: RenderTarget,
    floor_w: f32,
    floor_h: f32,
    floor_painted: bool,
    decals_drawn: usize,
    pub time: f32,
}

enum Item<'a> {
    Block(i32, i32),
    Ent(&'a EntityState, V3),
}

impl Renderer {
    pub fn new(s: &Session) -> Renderer {
        let (w, h) = (s.def.w as f32 * 32.0, s.def.h as f32 * 32.0);
        let rt = render_target(w as u32, h as u32);
        rt.texture.set_filter(FilterMode::Nearest);
        Renderer { floor: rt, floor_w: w, floor_h: h, floor_painted: false, decals_drawn: 0, time: 0.0 }
    }

    fn rt_camera(&self) -> Camera2D {
        Camera2D {
            zoom: vec2(2.0 / self.floor_w, 2.0 / self.floor_h),
            target: vec2(self.floor_w / 2.0, self.floor_h / 2.0),
            render_target: Some(self.floor.clone()),
            ..Default::default()
        }
    }

    fn paint_floor(&self, s: &Session) {
        clear_background(Color::from_hex(0x1b1d22));
        for y in 0..s.def.h {
            for x in 0..s.def.w {
                let h = hash(x, y);
                let base = 0.17 + (h % 7) as f32 * 0.006;
                let c = Color::new(base, base + 0.01, base + 0.03, 1.0);
                let (px, py) = (x as f32 * 32.0, y as f32 * 32.0);
                draw_rectangle(px, py, 32.0, 32.0, c);
                draw_rectangle_lines(px, py, 32.0, 32.0, 1.0, Color::new(0.11, 0.12, 0.14, 1.0));
                if h.is_multiple_of(11) {
                    draw_circle(px + (h % 23) as f32, py + (h / 23 % 23) as f32, 3.0 + (h % 5) as f32, Color::new(0.12, 0.13, 0.14, 0.6));
                }
                if h.is_multiple_of(17) {
                    draw_line(px + 4.0, py + (h % 28) as f32, px + 28.0, py + (h / 7 % 28) as f32, 1.0, Color::new(0.1, 0.1, 0.12, 0.8));
                }
            }
        }
    }

    fn update_floor_rt(&mut self, s: &Session, view_cam: &Camera2D) {
        let need_paint = !self.floor_painted;
        let need_decals = self.decals_drawn < s.fx.decals.len();
        if !need_paint && !need_decals {
            return;
        }
        set_camera(&self.rt_camera());
        if need_paint {
            self.paint_floor(s);
            self.floor_painted = true;
        }
        if need_decals {
            for d in &s.fx.decals[self.decals_drawn..] {
                let (cx, cy) = (d.x.floor() as i32, d.y.floor() as i32);
                if s.map.flags(cx, cy) & flag::SOLID != 0 {
                    continue;
                }
                let (px, py) = (d.x * 32.0, d.y * 32.0);
                let rot = d.rot as f32 * 2.094;
                match d.kind {
                    DecalKind::Blood => {
                        let c = Color::new(0.35 + d.frame as f32 * 0.04, 0.02, 0.03, 0.55);
                        draw_ellipse(px, py, 7.0 + d.frame as f32 * 2.0, (7.0 + d.frame as f32) * 0.6, rot, c);
                        draw_circle(px + rot.cos() * 8.0, py + rot.sin() * 5.0, 2.0, c);
                    }
                    DecalKind::Scorch => {
                        draw_ellipse(px, py, 30.0, 18.0, rot, Color::new(0.05, 0.05, 0.05, 0.35));
                        draw_ellipse(px, py, 18.0, 11.0, rot, Color::new(0.03, 0.03, 0.03, 0.45));
                    }
                }
            }
            self.decals_drawn = s.fx.decals.len();
        }
        set_camera(view_cam);
    }

    /// Draw the whole world into `view_cam` (logical 640×480 letterboxed camera).
    pub fn draw_world(&mut self, s: &Session, alpha: f32, view_cam: &Camera2D) {
        self.update_floor_rt(s, view_cam);
        let cam = s.cam;
        // floor
        draw_texture_ex(
            &self.floor.texture,
            -cam.x,
            -cam.y,
            WHITE,
            DrawTextureParams { dest_size: Some(vec2(self.floor_w, self.floor_h)), flip_y: FLOOR_FLIP, ..Default::default() },
        );
        // collect drawables in view
        let x0 = ((cam.x / 32.0).floor() as i32 - 1).max(0);
        let x1 = (((cam.x + VIEW_W) / 32.0).ceil() as i32 + 1).min(s.def.w - 1);
        let y0 = ((cam.y / 32.0).floor() as i32 - 1).max(0);
        let y1 = (((cam.y + VIEW_H) / 32.0).ceil() as i32 + 4).min(s.def.h - 1);
        let mut items: Vec<(f32, u8, Item)> = Vec::new();
        for y in y0..=y1 {
            for x in x0..=x1 {
                if s.map.flags(x, y) & flag::SOLID != 0 {
                    items.push(((y + 1) as f32 * 32.0, 1, Item::Block(x, y)));
                }
            }
        }
        let my_uid = s.cur.players[s.my_slot as usize].as_ref().map(|p| p.uid);
        for (uid, e) in &s.cur.entities {
            let mut p = e.pos();
            if let Some(prev) = s.prev.entities.get(uid) {
                let a = alpha as f64;
                let q = prev.pos();
                if q.dist2d(p) < 3.0 {
                    p = V3::new(q.x + (p.x - q.x) * a, q.y + (p.y - q.y) * a, q.z + (p.z - q.z) * a);
                }
            }
            if Some(*uid) == my_uid
                && let Some(mp) = s.my_pos(alpha)
            {
                p.x = mp.x;
                p.y = mp.y;
            }
            let sp = project(V3::new(p.x, p.y, 0.0), cam);
            if sp.x < -64.0 || sp.x > VIEW_W + 64.0 || sp.y < -96.0 || sp.y > VIEW_H + 96.0 {
                continue;
            }
            let key = if e.flags & eflag::SORT_FLOOR != 0 { (p.y.floor() * 32.0) as f32 } else { (p.y * 32.0) as f32 };
            let layer = match e.class() {
                Class::Mine | Class::ChargePack | Class::Pickup => 0,
                _ => 2,
            };
            items.push((key, layer, Item::Ent(e, p)));
        }
        items.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)));
        // shadows first (flat on the floor)
        for (_, _, it) in &items {
            if let Item::Ent(e, p) = it {
                self.shadow(e, *p, cam);
            }
        }
        for (_, _, it) in &items {
            match it {
                Item::Block(x, y) => self.block(s, *x, *y, cam),
                Item::Ent(e, p) => self.entity(s, e, *p, cam),
            }
        }
        self.effects(s, cam);
        // explosion flash
        if s.fx.flash >= 0.2 {
            draw_rectangle(0.0, 0.0, VIEW_W, VIEW_H, Color::new(1.0, 0.95, 0.85, s.fx.flash * 0.35));
        }
    }

    fn block(&self, s: &Session, x: i32, y: i32, cam: Vec2) {
        let class = s.def.blocks[(y * s.def.w + x) as usize].max(if s.def.is_border(x, y) { 2 } else { 1 });
        let (h, top, front) = block_style(class);
        let lift = h * ZPX;
        let (px, py) = (x as f32 * 32.0 - cam.x, y as f32 * 32.0 - cam.y);
        let below_solid = s.map.flags(x, y + 1) & flag::SOLID != 0;
        if !below_solid {
            draw_rectangle(px, py + 32.0 - lift, 32.0, lift, front);
            draw_line(px, py + 32.0 - 1.0, px + 32.0, py + 32.0 - 1.0, 2.0, shade(front, 0.6));
            // vertical seams
            draw_line(px + 0.5, py + 32.0 - lift, px + 0.5, py + 32.0, 1.0, shade(front, 0.8));
        }
        let ty = py - lift;
        let h2 = hash(x, y);
        let topc = shade(top, 0.94 + (h2 % 5) as f32 * 0.025);
        draw_rectangle(px, ty, 32.0, 32.0, topc);
        // outline where the neighbouring top is lower/absent
        let edge = shade(top, 0.62);
        let other = |dx: i32, dy: i32| {
            let (nx, ny) = (x + dx, y + dy);
            if s.map.flags(nx, ny) & flag::SOLID == 0 {
                return -1.0;
            }
            if nx < 0 || ny < 0 || nx >= s.def.w || ny >= s.def.h {
                return h;
            }
            let c = s.def.blocks[(ny * s.def.w + nx) as usize].max(if s.def.is_border(nx, ny) { 2 } else { 1 });
            block_style(c).0
        };
        if other(0, -1) < h {
            draw_line(px, ty + 1.0, px + 32.0, ty + 1.0, 2.0, shade(top, 1.25));
        }
        if other(0, 1) < h {
            draw_line(px, ty + 31.0, px + 32.0, ty + 31.0, 2.0, edge);
        }
        if other(-1, 0) < h {
            draw_line(px + 1.0, ty, px + 1.0, ty + 32.0, 2.0, edge);
        }
        if other(1, 0) < h {
            draw_line(px + 31.0, ty, px + 31.0, ty + 32.0, 2.0, edge);
        }
        if class == 1 {
            draw_line(px + 4.0, ty + 4.0, px + 28.0, ty + 28.0, 1.5, shade(top, 0.75));
            draw_line(px + 28.0, ty + 4.0, px + 4.0, ty + 28.0, 1.5, shade(top, 0.75));
        } else if class == 3 {
            draw_circle(px + 16.0, ty + 16.0, 9.0, shade(top, 1.1));
        }
    }

    fn shadow(&self, e: &EntityState, p: V3, cam: Vec2) {
        if e.flags & eflag::VISIBLE == 0 {
            return;
        }
        let g = project(V3::new(p.x, p.y, 0.0), cam);
        let a = e.alpha as f32 / 255.0;
        let r = match e.class() {
            Class::Player | Class::Zombie => 11.0,
            Class::Devil => 14.0,
            Class::Barrel | Class::Wall => 13.0,
            Class::Grenade | Class::Cluster | Class::Fireball | Class::Rocket => 4.0,
            _ => 0.0,
        };
        if r > 0.0 && e.flags & eflag::DEAD == 0 {
            draw_ellipse(g.x, g.y + 1.0, r, r * 0.45, 0.0, Color::new(0.0, 0.0, 0.0, 0.35 * a));
        }
    }

    fn entity(&self, s: &Session, e: &EntityState, p: V3, cam: Vec2) {
        if e.flags & eflag::VISIBLE == 0 {
            return;
        }
        let a = e.alpha as f32 / 255.0;
        let g = project(V3::new(p.x, p.y, 0.0), cam);
        let ang = e.angle() as f32;
        let t = self.time;
        match e.class() {
            Class::Player => {
                let slot = e.owner;
                let body = if slot == 0 { Color::from_hex(0x2bb3a8) } else { Color::from_hex(0xe0a032) };
                let weapon = s.cur.players[(slot as usize).min(1)].as_ref().map(|ps| ps.current).unwrap_or(0);
                draw_humanoid(g, ang, e, a, Look { body, dark: Color::from_hex(0x2a2f38), fig: Figure::Operator { weapon } }, t);
            }
            Class::Zombie => draw_humanoid(g, ang, e, a, Look { body: Color::from_hex(0x6f8f5a), dark: Color::from_hex(0x3f4a33), fig: Figure::Zombie }, t),
            Class::Devil => draw_humanoid(g, ang, e, a, Look { body: Color::from_hex(0xb3262e), dark: Color::from_hex(0x5a1418), fig: Figure::Fiend }, t),
            Class::Barrel => {
                let top = g.y - 0.95 * ZPX;
                let c = with_alpha(Color::from_hex(0xc0392b), a);
                draw_rectangle(g.x - 10.0, top, 20.0, g.y - top, c);
                draw_rectangle(g.x - 10.0, top + 6.0, 20.0, 3.0, with_alpha(Color::from_hex(0x7b241c), a));
                draw_rectangle(g.x - 10.0, g.y - 8.0, 20.0, 3.0, with_alpha(Color::from_hex(0x7b241c), a));
                draw_ellipse(g.x, top, 10.0, 5.0, 0.0, with_alpha(Color::from_hex(0xe74c3c), a));
                draw_text("!", g.x - 3.0, top + 18.0, 18.0, with_alpha(Color::from_hex(0xf9e79f), a));
            }
            Class::Wall => {
                let lift = 1.0 * ZPX;
                let life = e.life as f32 / 255.0;
                let front = with_alpha(Color::from_hex(0x46505c), a);
                let top = with_alpha(Color::from_hex(0x6f7c8a), a);
                draw_rectangle(g.x - 15.0, g.y + 14.0 - lift, 30.0, lift, front);
                draw_rectangle(g.x - 15.0, g.y - 18.0 - lift + 16.0, 30.0, 30.0, top);
                if life < 0.66 {
                    draw_line(g.x - 10.0, g.y - lift, g.x + 2.0, g.y - lift + 12.0, 2.0, with_alpha(BLACK, 0.6 * a));
                }
                if life < 0.33 {
                    draw_line(g.x + 8.0, g.y - lift - 2.0, g.x - 4.0, g.y - lift + 10.0, 2.0, with_alpha(BLACK, 0.6 * a));
                }
            }
            Class::Mine => {
                draw_circle(g.x, g.y, 6.0, Color::from_hex(0x3d3d3d));
                draw_circle_lines(g.x, g.y, 6.0, 1.0, Color::from_hex(0x777777));
                let blink = if e.flags & eflag::ARMED != 0 { (t * 12.0).sin() > 0.0 } else { (t * 2.0).sin() > 0.6 };
                if blink {
                    draw_circle(g.x, g.y - 2.0, 2.0, Color::from_hex(0xff3030));
                }
            }
            Class::ChargePack => {
                draw_rectangle(g.x - 6.0, g.y - 6.0, 12.0, 9.0, Color::from_hex(0x6b5b2e));
                let on = if e.flags & eflag::ARMED != 0 { (t * 20.0).sin() > 0.0 } else { true };
                if on {
                    draw_circle(g.x + 3.0, g.y - 4.0, 2.0, Color::from_hex(0x40ff70));
                }
            }
            Class::Pickup => {
                let bob = (t * 3.0 + p.x as f32).sin() * 3.0;
                let y = g.y - 10.0 + bob;
                draw_circle(g.x, y, 13.0, with_alpha(Color::new(1.0, 1.0, 0.6, 0.12), a));
                draw_rectangle(g.x - 8.0, y - 8.0, 16.0, 16.0, with_alpha(Color::from_hex(0x2e86c1), a));
                draw_rectangle(g.x - 2.0, y - 6.0, 4.0, 12.0, with_alpha(WHITE, a));
                draw_rectangle(g.x - 6.0, y - 2.0, 12.0, 4.0, with_alpha(WHITE, a));
            }
            Class::Rocket => {
                let c = project(p, cam);
                let d = vec2(ang.cos(), ang.sin()) * 7.0;
                draw_line(c.x - d.x, c.y - d.y, c.x + d.x, c.y + d.y, 4.0, Color::from_hex(0xbfc5cc));
                draw_circle(c.x - d.x * 1.2, c.y - d.y * 1.2, 3.0, Color::from_hex(0xffa040));
            }
            Class::Grenade | Class::Cluster => {
                let c = project(p, cam);
                draw_circle(c.x, c.y, if e.class() == Class::Grenade { 4.0 } else { 3.0 }, Color::from_hex(0x3e5a2a));
                draw_circle(c.x - 1.0, c.y - 1.0, 1.5, Color::from_hex(0x9bbf7a));
            }
            Class::Fireball => {
                let c = project(p, cam);
                let r = (e.radius as f32 / 64.0 * 32.0).clamp(5.0, 14.0);
                draw_circle(c.x, c.y, r + 4.0, Color::new(1.0, 0.4, 0.1, 0.3));
                draw_circle(c.x, c.y, r, Color::from_hex(0xff7a1a));
                draw_circle(c.x, c.y, r * 0.5, Color::from_hex(0xffe08a));
            }
            Class::Explosion => {
                if e.flags & eflag::EXPLODED != 0 {
                    let k = e.frame as f32 / sim::consts::EXPLOSION_LINGER as f32;
                    let r = e.radius as f32 / 64.0 * 32.0 * (0.6 + k * 0.4);
                    draw_circle(g.x, g.y - 10.0, r, Color::new(1.0, 0.6, 0.2, 0.35 * (1.0 - k)));
                }
            }
            Class::Bullet | Class::Railgun => {}
        }
    }

    fn effects(&self, s: &Session, cam: Vec2) {
        for tr in &s.fx.tracers {
            let a = project(tr.a, cam);
            let b = project(tr.b, cam);
            if tr.rail {
                let k = tr.life / 0.35;
                draw_line(a.x, a.y, b.x, b.y, 5.0 * k, Color::new(0.4, 0.7, 1.0, 0.35 * k));
                draw_line(a.x, a.y, b.x, b.y, 1.5, Color::new(0.85, 0.95, 1.0, k));
            } else {
                draw_line(a.x, a.y, b.x, b.y, 1.0, Color::new(1.0, 0.95, 0.7, 0.8));
            }
        }
        for p in &s.fx.particles {
            let c = project(p.pos, cam);
            let k = (p.life / p.max).clamp(0.0, 1.0);
            draw_circle(c.x, c.y, p.size * 0.5, with_alpha(p.color, k));
        }
    }
}

pub enum Figure {
    Operator { weapon: u8 },
    Zombie,
    Fiend,
}

/// Procedural figure: legs, torso, arms/weapon pointing along `ang`, head. Screen-space parts
/// are placed at projected heights (1 unit = 22.6 px).
pub struct Look {
    pub body: Color,
    pub dark: Color,
    pub fig: Figure,
}

pub fn draw_humanoid(g: Vec2, ang: f32, e: &EntityState, alpha: f32, look: Look, t: f32) {
    let Look { body, dark, fig } = look;
    let state = e.anim >> 4;
    let anim = e.anim & 15;
    let frame = e.frame as f32 / 32.0;
    let dead = state == 3 || state == 4;
    let hit = state == 2;
    let scale = if matches!(fig, Figure::Fiend) { 1.2 } else { 1.0 };
    let a = alpha;
    if dead {
        // collapsed body on the floor
        let k = if state == 4 { 1.0 } else { (frame / 5.0).min(1.0) };
        let len = 10.0 + 6.0 * k;
        let c = with_alpha(shade(body, 0.7), a);
        draw_ellipse(g.x, g.y - 6.0 * (1.0 - k), len * scale, 6.0 * scale, ang, c);
        draw_circle(g.x + ang.cos() * len * scale, g.y + ang.sin() * len * 0.5 * scale - 4.0 * (1.0 - k), 5.0 * scale, with_alpha(shade(body, 0.85), a));
        return;
    }
    let body = if hit { Color::new(1.0, 0.85, 0.85, 1.0) } else { body };
    let (dx, dy) = (ang.cos(), ang.sin());
    // perpendicular (screen) for legs/arms spread
    let (rx, ry) = (-dy, dx * 0.5);
    let walk = if anim == 1 { (frame * std::f32::consts::PI / 2.0).sin() } else { 0.0 };
    let hunch = if matches!(fig, Figure::Zombie) { 4.0 } else { 0.0 };
    let z = |u: f32| g.y - u * ZPX * scale;
    // legs
    for side in [-1.0f32, 1.0] {
        let lx = g.x + rx * 4.0 * side * scale;
        let ly = g.y + ry * 4.0 * side;
        let off = walk * 3.0 * side;
        draw_line(lx, ly + off * 0.3, lx + dx * off, z(0.5) + ly - g.y, 4.5 * scale, with_alpha(dark, a));
    }
    let torso_top = z(1.1) + hunch;
    let torso_bot = z(0.45);
    let tw = 9.0 * scale;
    let behind = dy < -0.2;
    let arm = |weapon: bool| {
        let sx = g.x + dx * 2.0;
        let sy = z(0.85) + hunch;
        let reach = match fig {
            Figure::Zombie => 13.0 + if state == 1 { (frame * 1.6).sin() * 6.0 } else { 0.0 },
            Figure::Fiend => 10.0,
            Figure::Operator { weapon: w } => 10.0 + [2.0, 6.0, 9.0, 0.0, 2.0, 0.0, 0.0, 10.0, 0.0, 12.0][w as usize % 10],
        };
        let ex = sx + dx * reach * scale;
        let ey = sy + dy * reach * 0.55 * scale;
        if weapon {
            draw_line(sx, sy, ex, ey, 4.0, with_alpha(Color::from_hex(0x23262b), a));
            draw_line(sx, sy, sx + dx * 6.0, sy + dy * 3.0, 4.0, with_alpha(body, a));
        } else {
            for side in [-1.0f32, 1.0] {
                let ox = rx * 5.0 * side;
                let oy = ry * 5.0 * side;
                draw_line(sx + ox, sy + oy, ex + ox, ey + oy, 3.5 * scale, with_alpha(shade(body, 0.85), a));
            }
        }
    };
    let is_op = matches!(fig, Figure::Operator { .. });
    if behind {
        arm(is_op);
    }
    draw_rectangle(g.x - tw, torso_top, tw * 2.0, torso_bot - torso_top, with_alpha(body, a));
    draw_rectangle(g.x - tw, torso_bot - 3.0, tw * 2.0, 3.0, with_alpha(dark, a));
    // head
    let hx = g.x + dx * if matches!(fig, Figure::Zombie) { 4.0 } else { 1.0 };
    let hy = z(1.32) + hunch + dy * 1.5;
    let hr = 6.5 * scale;
    match fig {
        Figure::Operator { .. } => {
            draw_circle(hx, hy, hr, with_alpha(shade(body, 0.8), a));
            // visor facing the aim
            if dy > -0.4 {
                draw_ellipse(hx + dx * 2.5, hy + 1.0 + dy * 1.5, 4.5, 2.2, 0.0, with_alpha(Color::from_hex(0x0e1a22), a));
                draw_ellipse(hx + dx * 2.5 - 1.0, hy + dy * 1.5, 1.5, 0.8, 0.0, with_alpha(Color::new(0.6, 0.9, 1.0, 0.8), a));
            }
        }
        Figure::Zombie => {
            draw_circle(hx, hy, hr * 0.9, with_alpha(Color::from_hex(0x8faa72), a));
            if dy > -0.4 {
                draw_circle(hx + dx * 2.0 - 2.0, hy, 1.3, with_alpha(Color::from_hex(0xd8ff6a), a));
                draw_circle(hx + dx * 2.0 + 2.0, hy, 1.3, with_alpha(Color::from_hex(0xd8ff6a), a));
            }
        }
        Figure::Fiend => {
            draw_circle(hx, hy, hr, with_alpha(shade(body, 1.1), a));
            for side in [-1.0f32, 1.0] {
                let bx = hx + side * 5.0;
                draw_triangle(vec2(bx - 2.0, hy - 4.0), vec2(bx + 2.0, hy - 4.0), vec2(bx + side * 3.0, hy - 12.0), with_alpha(Color::from_hex(0x2b0a0a), a));
            }
            if dy > -0.4 {
                let glow = 0.7 + (t * 6.0).sin() * 0.3;
                draw_circle(hx + dx * 2.0 - 2.5, hy, 1.6, with_alpha(Color::new(1.0, 0.8 * glow, 0.2, 1.0), a));
                draw_circle(hx + dx * 2.0 + 2.5, hy, 1.6, with_alpha(Color::new(1.0, 0.8 * glow, 0.2, 1.0), a));
            }
            if state == 1 {
                draw_circle(g.x + dx * 12.0, z(1.0) + dy * 6.0, 5.0, Color::new(1.0, 0.5, 0.1, 0.6 * a));
            }
        }
    }
    if !behind {
        arm(is_op);
    }
}
