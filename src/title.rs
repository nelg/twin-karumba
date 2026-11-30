//! The title screen's little show: the two KX-2s fly about, one on each side
//! (player 2's pink ship now and then flies right across to the left and back), and winch up pilots, crates and fuel that
//! scroll past on the land.
//!
//! Everything here is in "title space": x is a screen x (the land scrolls under
//! it), y is a world y, so it lines up with the land that is drawn lifted by LIFT.

use crate::assets::Sprites;
use crate::level::{Level, SCREEN_W};
use macroquad::prelude::*;
use macroquad::rand::gen_range;

/// How far the land is lifted on the title screen so it sits above the key boxes.
pub const LIFT: f32 = 84.0;
/// The land scroll speed on the title (px/s); main.rs moves its camera by the same.
pub const SCROLL: f32 = 45.0;
const SCALE: f32 = 0.8;
/// The winch point under the ship, at scale 1 (same as the game's BELLY).
const BELLY: Vec2 = vec2(-10.0, 18.0);

struct Item {
    x: f32,
    kind: usize, // 0 pilot, 1 crate, 2 fuel
    var: usize,
    lift: f32,  // 0 on the ground .. 1 up under the ship
    by: Option<usize>,
}

struct Heli {
    x: f32,
    y: f32,
    tx: f32,
    ty: f32,
    vx: f32,
    wait: f32,
    task: Option<usize>, // index into items
    hooked: bool,
    zone: (f32, f32),
    flip: bool,
    /// player 2's trips across: 0 none, 1 heading left, 2 coming back
    pass: u8,
    next_pass: f32,
}

impl Heli {
    fn belly(&self) -> Vec2 {
        let bx = if self.flip { -BELLY.x } else { BELLY.x };
        vec2(self.x + bx * SCALE, self.y + BELLY.y * SCALE)
    }
}

pub struct Show {
    helis: [Heli; 2],
    items: Vec<Item>,
    next_item: f32,
}

impl Show {
    pub fn new() -> Show {
        let heli = |zone: (f32, f32), flip: bool, y: f32| {
            let x = (zone.0 + zone.1) / 2.0;
            Heli { x, y, tx: x, ty: y, vx: 0.0, wait: 0.0, task: None, hooked: false, zone, flip, pass: 0, next_pass: gen_range(8.0, 14.0) }
        };
        Show {
            helis: [heli((75.0, 200.0), false, 300.0), heli((760.0, 885.0), false, 280.0)],
            items: Vec::new(),
            next_item: 1.5,
        }
    }

    /// Land height (world y) under screen x.
    fn ground(level: &Level, cam: f32, x: f32) -> f32 {
        // the lowest of a few samples, so the cargo never sits inside a slope
        let mut g = f32::MAX;
        for d in [-6.0, 0.0, 6.0] {
            g = g.min(level.ground(cam + x + d));
        }
        g
    }

    pub fn update(&mut self, dt: f32, level: &Level, cam: f32) {
        // new cargo comes in from the right on the land
        self.next_item -= dt;
        if self.next_item <= 0.0 {
            self.next_item = gen_range(2.2, 4.2);
            let kind = match gen_range(0, 5) {
                0 | 1 => 0,
                2 | 3 => 1,
                _ => 2,
            };
            self.items.push(Item { x: SCREEN_W + 30.0, kind, var: gen_range(0, 2), lift: 0.0, by: None });
        }
        for it in &mut self.items {
            if it.lift == 0.0 {
                it.x -= SCROLL * dt;
            }
        }

        let p1_y = self.helis[0].y;
        for i in 0..2 {
            let h = &mut self.helis[i];
            // player 2 now and then flies right across to the left side and back
            if i == 1 {
                h.next_pass -= dt;
                match h.pass {
                    0 if h.task.is_none() && h.next_pass <= 0.0 => {
                        h.pass = 1;
                        h.flip = true;
                        h.tx = 60.0;
                        // high or low, wherever player 1 isn't
                        h.ty = if p1_y > 230.0 + LIFT { 160.0 } else { 285.0 } + LIFT;
                    }
                    1 if (h.x - 60.0).abs() < 10.0 => {
                        h.pass = 2;
                        h.flip = false;
                        h.tx = (h.zone.0 + h.zone.1) / 2.0;
                    }
                    2 if h.x > h.zone.0 => {
                        h.pass = 0;
                        h.next_pass = gen_range(14.0, 26.0);
                    }
                    _ => {}
                }
            }
            // pick a job: the nearest free cargo coming into this ship's side
            if h.task.is_none() && h.wait <= 0.0 && h.pass == 0 {
                let mut best: Option<(usize, f32)> = None;
                for (k, it) in self.items.iter().enumerate() {
                    if it.by.is_none() && it.lift == 0.0 && it.x > h.zone.0 + 30.0 && it.x < h.zone.1 + 80.0 {
                        let d = (it.x - h.x).abs();
                        if best.is_none_or(|b| d < b.1) {
                            best = Some((k, d));
                        }
                    }
                }
                if let Some((k, _)) = best {
                    // player 2 lets about half go past for player 1
                    if i == 1 && gen_range(0, 2) == 0 {
                        self.items[k].by = Some(9);
                    } else {
                        self.items[k].by = Some(i);
                        h.task = Some(k);
                        h.hooked = false;
                    }
                }
            }
            let h = &mut self.helis[i];
            h.wait -= dt;
            match h.task {
                Some(k) => {
                    let it = &mut self.items[k];
                    let g = Self::ground(level, cam, it.x);
                    let bx = if h.flip { -BELLY.x } else { BELLY.x } * SCALE;
                    h.tx = it.x - bx;
                    h.ty = g - 62.0;
                    let close = (h.x - h.tx).abs() < 5.0 && (h.y - h.ty).abs() < 6.0;
                    if close || h.hooked {
                        h.hooked = true;
                        it.lift = (it.lift + dt * 0.9).min(1.0);
                    }
                    if it.lift >= 1.0 {
                        // aboard: off it goes, and the ship climbs away
                        it.by = Some(99);
                        h.task = None;
                        h.hooked = false;
                        h.wait = gen_range(0.6, 1.4);
                        h.tx = gen_range(h.zone.0, h.zone.1);
                        h.ty = gen_range(150.0, 260.0) + LIFT;
                    } else if !h.hooked && it.x < h.zone.0 - 15.0 {
                        it.by = None; // missed it: maybe the other ship gets it
                        h.task = None;
                    }
                }
                None if h.pass > 0 => {}
                None => {
                    if (h.x - h.tx).abs() < 8.0 && (h.y - h.ty).abs() < 8.0 || gen_range(0.0, 1.0) < dt * 0.15 {
                        h.tx = gen_range(h.zone.0, h.zone.1);
                        h.ty = gen_range(150.0, 280.0) + LIFT;
                    }
                }
            }
            // keep clear of the land
            let g = Self::ground(level, cam, h.x).min(Self::ground(level, cam, h.x + 40.0)).min(Self::ground(level, cam, h.x - 40.0));
            h.ty = h.ty.min(g - 58.0);
            // fly: quick but smooth, like the game
            let speed = if h.pass > 0 { 170.0 } else if h.task.is_some() { 150.0 } else { 90.0 };
            let d = vec2(h.tx - h.x, h.ty - h.y);
            let step = d.clamp_length_max(speed * dt);
            h.vx = step.x / dt.max(0.001);
            h.x += step.x;
            h.y += step.y;
        }
        // lifted cargo is gone once aboard; dropped off the left edge too
        self.items.retain(|it| it.by != Some(99) && it.x > -40.0);
        // indices moved: re-find each ship's job
        for h in &mut self.helis {
            h.task = None;
        }
        for (k, it) in self.items.iter().enumerate() {
            if let Some(b) = it.by {
                if b < 2 {
                    self.helis[b].task = Some(k);
                }
            }
        }
    }

    pub fn draw(&self, sp: &Sprites, level: &Level, cam: f32, t: f32) {
        let ex = &sp.ex;
        // cargo, on the land or rising on the rope
        for it in &self.items {
            let g = Self::ground(level, cam, it.x);
            let sheet = match it.kind {
                0 => &ex.pilot[it.var],
                1 => &ex.cache,
                _ => &ex.fuel[2],
            };
            let h = sheet.size(1.0).y;
            let mut y = g;
            if it.lift > 0.0 {
                if let Some(b) = it.by.filter(|&b| b < 2) {
                    let belly = self.helis[b].belly();
                    y = g - (g - (belly.y + h + 2.0)) * it.lift;
                    draw_line(cam + belly.x, belly.y, cam + it.x, y - h + 1.0, 1.0, Color::new(0.85, 0.85, 0.95, 1.0));
                }
            }
            let f = if it.kind == 0 && it.lift == 0.0 { ((t * 3.0) as usize) % 2 } else { 0 };
            sheet.draw(0, f, cam + it.x, y - h / 2.0 + 1.0, 1.0, 0.0, false, WHITE);
        }
        // a rope dangling while a ship lines up
        for h in &self.helis {
            if let Some(k) = h.task {
                if !h.hooked {
                    let b = h.belly();
                    let it = &self.items[k];
                    let g = Self::ground(level, cam, it.x);
                    let len = (24.0 - (h.x - h.tx).abs() * 0.2).clamp(4.0, (g - b.y - 14.0).max(4.0));
                    draw_line(cam + b.x, b.y, cam + b.x, b.y + len, 1.0, Color::new(0.85, 0.85, 0.95, 1.0));
                }
            }
        }
        for (i, h) in self.helis.iter().enumerate() {
            let dir = if h.flip { -1.0 } else { 1.0 };
            let tilt = (h.vx / 150.0 * 0.12 * dir).clamp(-0.12, 0.12) + 0.02 * (t * 1.3 + i as f32).sin();
            let bob = (t * 1.7 + i as f32 * 2.0).sin() * 1.5;
            sp.kx2[i].draw(0, ((t * 24.0) as usize + i * 3) % 8, cam + h.x, h.y + bob, SCALE, tilt * dir, h.flip, WHITE);
        }
    }
}
