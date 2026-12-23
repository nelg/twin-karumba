//! The HUD bar: 23 art px across the top, over the level's marker lane.
//! P1 on the left, P2 on the right, high score and section lights in the middle
//! (layout from hud/src/hud_art.py).

use crate::assets::Sprites;
use crate::game::{Game, HUD_H};
use crate::level::SCREEN_W;
use crate::pixel::{draw_text_px, draw_text_px_centered, text_width};
use macroquad::prelude::*;

const OL: Color = Color::new(14.0 / 255.0, 12.0 / 255.0, 26.0 / 255.0, 1.0);

pub fn player_color(i: usize) -> Color {
    if i == 0 { Color::new(0.35, 0.92, 1.0, 1.0) } else { Color::new(1.0, 0.42, 0.92, 1.0) }
}

/// The gallium shield's colours (level 4): P1 emerald, P2 amber.
pub const GALLIUM: [Color; 2] = [Color::new(0.2, 1.0, 0.45, 1.0), Color::new(1.0, 0.7, 0.2, 1.0)];

fn bar(x: f32, y: f32, w: f32, h: f32, frac: f32, cols: [Color; 3]) {
    draw_rectangle(x - 1.0, y - 1.0, w + 2.0, h + 2.0, OL);
    draw_rectangle(x, y, w, h, Color::new(34.0 / 255.0, 30.0 / 255.0, 56.0 / 255.0, 1.0));
    let n = (w * frac.clamp(0.0, 1.0)).round();
    if n > 0.0 {
        draw_rectangle(x, y, n, h, cols[1]);
        draw_rectangle(x, y, n, 1.0, cols[0]);
        draw_rectangle(x, y + h - 1.0, n, 1.0, cols[2]);
    }
    // tick marks every 8 px
    let mut k = x + 8.0;
    while k < x + w {
        draw_rectangle(k, y + h - 1.0, 1.0, 1.0, OL);
        k += 8.0;
    }
}

/// `join_hint`: show "2UP PRESS FIRE TO JOIN" (not on a phone without keyboard or controller).
pub fn draw(g: &Game, sp: &Sprites, t: f32, join_hint: bool) {
    draw_rectangle(0.0, 0.0, SCREEN_W, HUD_H, Color::new(20.0 / 255.0, 16.0 / 255.0, 38.0 / 255.0, 0.94));
    draw_rectangle(0.0, HUD_H - 2.0, SCREEN_W, 1.0, Color::new(90.0 / 255.0, 80.0 / 255.0, 140.0 / 255.0, 1.0));
    draw_rectangle(0.0, HUD_H - 1.0, SCREEN_W, 1.0, OL);
    for i in 0..2 {
        let p = &g.players[i];
        let col = player_color(i);
        let x0 = if i == 0 { 6.0 } else { SCREEN_W - 330.0 };
        if !p.joined {
            if join_hint && ((t * 2.0) as i32) % 2 == 0 {
                draw_text_px("2UP  PRESS FIRE TO JOIN", x0 + 40.0, 8.0, 1.0, col, None);
            }
            continue;
        }
        draw_text_px(&format!("{}UP", i + 1), x0, 3.0, 1.0, col, None);
        draw_text_px(&format!("{:07}", p.score), x0, 10.0, 2.0, WHITE, Some(OL));
        // lives as tiny KX-2 icons
        let lx = x0 + 66.0;
        let icons = if p.lives > 6 { 1 } else { p.lives.max(0) };
        for k in 0..icons {
            sp.kx2[i].draw(0, 0, lx + 10.0 + k as f32 * 16.0, 13.0, 0.09, 0.0, false, WHITE);
        }
        if p.lives > 6 {
            // too many for a row (lives carry over from level to level): one and a number
            draw_text_px(&format!("X{}", p.lives), lx + 24.0, 8.0, 2.0, WHITE, None);
        }
        if p.out {
            draw_text_px("GAME OVER", lx, 9.0, 1.0, Color::new(1.0, 0.4, 0.4, 1.0), None);
        }
        // gauges
        let gx = x0 + 170.0;
        let low = p.fuel < g.cfg.fuel_low;
        let fuel_col = if low {
            if ((t * 4.0) as i32) % 2 == 0 { Color::new(1.0, 0.25, 0.25, 1.0) } else { Color::new(0.5, 0.1, 0.1, 1.0) }
        } else {
            Color::new(1.0, 0.82, 0.29, 1.0)
        };
        draw_text_px("FUEL", gx, 4.0, 1.0, if low { fuel_col } else { Color::new(1.0, 0.9, 0.6, 1.0) }, None);
        bar(gx + 22.0, 4.0, 80.0, 5.0, p.fuel, [Color::new(1.0, 1.0, 0.8, 1.0), fuel_col, Color::new(0.6, 0.4, 0.1, 1.0)]);
        let col = if g.gallium_shield { GALLIUM[i] } else { col };
        draw_text_px("SHLD", gx, 13.0, 1.0, col, None);
        let sc = Color::new(col.r * 0.8, col.g * 0.8, col.b * 0.8, 1.0);
        bar(gx + 22.0, 13.0, 80.0, 5.0, p.shield, [WHITE, sc, Color::new(col.r * 0.4, col.g * 0.4, col.b * 0.5, 1.0)]);
        if p.laser {
            // laser: heat while firing; when overheated, HOT and the cool-down bar
            let lc = if p.laser_green { Color::new(0.4, 1.0, 0.5, 1.0) } else { col };
            if p.laser_hot > 0.0 {
                let blink = ((t * 4.0) as i32) % 2 == 0;
                draw_text_px("HOT", gx + 108.0, 4.0, 1.0, if blink { Color::new(1.0, 0.35, 0.3, 1.0) } else { Color::new(0.6, 0.2, 0.2, 1.0) }, None);
                let k = 1.0 - p.laser_hot / g.cfg.laser_cool;
                bar(gx + 108.0, 13.0, 30.0, 4.0, k, [WHITE, Color::new(0.6, 0.6, 0.7, 1.0), Color::new(0.3, 0.3, 0.4, 1.0)]);
            } else {
                draw_text_px("LASER", gx + 108.0, 4.0, 1.0, lc, None);
                let heat = p.laser_hold / g.cfg.laser_overheat;
                let hc = if heat > 0.8 { Color::new(1.0, 0.45, 0.2, 1.0) } else { Color::new(1.0, 0.8, 0.3, 1.0) };
                bar(gx + 108.0, 13.0, 30.0, 4.0, heat, [WHITE, hc, Color::new(0.5, 0.2, 0.1, 1.0)]);
            }
        }
    }
    // centre: high score and section lights
    let cx = SCREEN_W / 2.0;
    let hi = format!("HI {:07}", g.hiscore);
    draw_text_px(&hi, cx - text_width(&hi, 1.0) / 2.0, 3.0, 1.0, Color::new(1.0, 0.9, 0.6, 1.0), None);
    let (cur, n) = g.section_info();
    let sx = cx - (n as f32 * 10.0) / 2.0;
    for k in 0..n {
        let x = sx + k as f32 * 10.0;
        draw_rectangle(x, 12.0, 8.0, 6.0, OL);
        let c = if k < cur {
            Color::new(1.0, 0.82, 0.29, 1.0)
        } else if k == cur {
            if ((t * 4.0) as i32) % 2 == 0 { WHITE } else { Color::new(0.24, 0.21, 0.35, 1.0) }
        } else {
            Color::new(0.24, 0.21, 0.35, 1.0)
        };
        draw_rectangle(x + 1.0, 13.0, 6.0, 4.0, c);
    }
    // level 3: gallium canisters lifted, out of the goal
    if g.goal_gallium > 0 {
        let txt = format!("GALLIUM {}/{}", g.gallium, g.goal_gallium);
        let c = if g.gallium >= g.goal_gallium { Color::new(0.5, 1.0, 0.6, 1.0) } else { Color::new(0.47, 0.9, 1.0, 1.0) };
        draw_text_px(&txt, sx + n as f32 * 10.0 + 8.0, 12.0, 1.0, c, None);
    }
    // level 5: bases restocked, or the aircraft still over the captured one
    if !g.bases.is_empty() {
        let left = g.aircraft_left();
        let done = g.bases.iter().filter(|b| b.up > 0.0).count();
        let (txt, c) = if left > 0 { (format!("ENEMY AIRCRAFT {left}"), Color::new(1.0, 0.4, 0.35, 1.0)) } else { (format!("BASES {done}/{}", g.bases.len()), GALLIUM[0]) };
        draw_text_px(&txt, sx + n as f32 * 10.0 + 8.0, 12.0, 1.0, c, None);
    }
    let _ = draw_text_px_centered;
}
