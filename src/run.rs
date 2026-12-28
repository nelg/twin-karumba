//! One whole game, from the first level to the last: how it was flown (for the winner
//! screen and the hall of fame), and the winner screen itself.

use crate::assets::Sprites;
use crate::det::Det;
use crate::game::Game;
use crate::hud::{GALLIUM, player_color};
use crate::level::{SCREEN_H, SCREEN_W};
use crate::pixel::{draw_text_px, draw_text_px_centered, text_width};
use macroquad::prelude::*;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Run {
    /// started from a level code
    pub code: bool,
    /// jumped to a stage, in any level
    pub skipped: bool,
    /// jumped to a stage in the level being flown (or the last one that was)
    pub skipped_here: bool,
    /// used a test switch
    pub test: bool,
    /// ships lost, by both players
    pub deaths: u32,
    /// lives earned, by both players
    pub earned: u32,
    /// pilots who were not picked up
    pub left: u32,
    /// flown with touch controls: "mobile", else "PC"
    pub touch: bool,
    pub secs: f32,
    pub scores: Vec<(usize, i32)>, // player (0, 1) and score
}

impl Run {
    /// A level is over: add up what happened in it.
    pub fn add(&mut self, g: &Game) {
        self.deaths += g.deaths;
        self.earned += g.earned;
        self.left += g.pilots_left();
        self.secs += g.time;
        self.test |= g.god;
        self.scores = g.scores();
    }

    /// The player jumped to a stage: this level doesn't count, and what's left of the run is
    /// like one from a level code.
    pub fn skip(&mut self) {
        self.skipped = true;
        self.skipped_here = true;
    }

    /// The next level starts: it counts again if all of its stages are flown.
    pub fn next_level(&mut self) {
        self.skipped_here = false;
    }

    /// Does the level being flown count for the hall of fame? Only with every stage flown.
    pub fn level_counts(&self) -> bool {
        !self.skipped_here && !self.test
    }

    /// From level 1 to the end with no codes and no jumps.
    pub fn full(&self) -> bool {
        !self.code && !self.skipped && !self.test
    }

    /// No more ships lost than lives earned: lives go on from level to level, so at the end
    /// there are 3 or more left (two players: 6 together).
    pub fn lives_kept(&self) -> bool {
        self.deaths <= self.earned
    }

    pub fn medal(&self) -> Option<Medal> {
        match self {
            r if !r.level_counts() => None,
            r if !r.full() => Some(Medal::Bronze),
            r if !r.lives_kept() || r.left > 0 => Some(Medal::Silver),
            _ => Some(Medal::Gold),
        }
    }

    /// An extra badge: gold, and not one ship lost.
    pub fn legendary(&self) -> bool {
        self.medal() == Some(Medal::Gold) && self.deaths == 0
    }

    pub fn platform(&self) -> &'static str {
        if self.touch { "MOBILE" } else { "PC" }
    }
}

/// Gold: the whole game with no level code, no more ships lost than lives earned, and no
/// pilot left behind.
/// Silver: the whole game with no level code. Bronze: got to the end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Medal {
    Gold,
    Silver,
    Bronze,
}

impl Medal {
    pub fn name(self) -> &'static str {
        ["GOLD", "SILVER", "BRONZE"][self as usize]
    }

    /// What it takes, in two lines.
    pub fn how(self) -> [&'static str; 2] {
        match self {
            Medal::Gold => ["THE WHOLE GAME IN 1 RUN, NO LEVEL CODES,", "3 OR MORE LIVES LEFT (2 PLAYERS: 6), SAVE EVERY PILOT"],
            Medal::Silver => ["THE WHOLE GAME IN 1 RUN, NO LEVEL CODES", ""],
            Medal::Bronze => ["EVERY LEVEL FINISHED, WITH LEVEL CODES,", "AND NO STAGES SKIPPED IN ANY OF THEM"],
        }
    }

    pub fn color(self) -> Color {
        [Color::new(1.0, 0.82, 0.25, 1.0), Color::new(0.8, 0.85, 0.95, 1.0), Color::new(0.88, 0.55, 0.3, 1.0)][self as usize]
    }

    /// On its ribbon, `r`: how big the disc is.
    pub fn draw(self, x: f32, y: f32, r: f32) {
        let c = self.color();
        let shade = |k: f32| Color::new(c.r * k, c.g * k, c.b * k, 1.0);
        for (side, blue) in [(-1.0, 0.75), (1.0, 0.55)] {
            let (a, b) = (vec2(x + side * r * 0.95, y - r * 2.0), vec2(x + side * r * 0.3, y - r * 2.0));
            let (d, e) = (vec2(x - side * r * 0.25, y - r * 0.5), vec2(x + side * r * 0.45, y - r * 0.5));
            draw_triangle(a, b, d, Color::new(0.2, 0.3, blue, 1.0));
            draw_triangle(a, d, e, Color::new(0.2, 0.3, blue, 1.0));
        }
        draw_circle(x, y, r, shade(0.6));
        draw_circle(x, y, r * 0.86, c);
        draw_circle(x, y, r * 0.7, shade(0.8));
        star_in(x, y, r * 0.55, 0.0, shade(1.0), Color::new((c.r + 1.0) / 2.0, (c.g + 1.0) / 2.0, (c.b + 1.0) / 2.0, 1.0));
    }
}

pub const LEGENDARY: Color = Color::new(0.8, 0.5, 1.0, 1.0);

/// The Legendary badge: a violet gem with a gold star. `t`: a slow shimmer.
pub fn draw_legendary(x: f32, y: f32, r: f32, t: f32) {
    let c = LEGENDARY;
    let corner = |k: usize, q: f32| {
        let a = k as f32 * std::f32::consts::FRAC_PI_3 - std::f32::consts::FRAC_PI_2;
        vec2(x + q * a.dcos(), y + q * a.dsin())
    };
    draw_circle(x, y, r * 1.35, Color::new(c.r, c.g, c.b, 0.12 + 0.06 * (t * 2.0).dsin()));
    draw_poly(x, y, 6, r * 1.1, 30.0, Color::new(1.0, 0.82, 0.25, 1.0));
    for k in 0..6 {
        // each side of the gem catches the light in turn
        let k_light = 0.5 + 0.22 * (t * 2.0 + k as f32 * std::f32::consts::FRAC_PI_3).dsin();
        draw_triangle(vec2(x, y), corner(k, r * 0.96), corner(k + 1, r * 0.96), Color::new(c.r * k_light, c.g * k_light, c.b * k_light, 1.0));
    }
    star_in(x, y, r * 0.6, 0.0, Color::new(1.0, 0.82, 0.25, 1.0), Color::new(1.0, 0.93, 0.6, 1.0));
}

/// The corners of a five-pointed star.
fn star_corner(x: f32, y: f32, r: f32, spin: f32, k: usize) -> Vec2 {
    let a = spin - std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::PI / 5.0;
    let q = if k % 2 == 0 { r } else { r * 0.45 };
    vec2(x + q * a.dcos(), y + q * a.dsin())
}

fn star_in(x: f32, y: f32, r: f32, spin: f32, dark: Color, light: Color) {
    for k in 0..10 {
        draw_triangle(vec2(x, y), star_corner(x, y, r, spin, k), star_corner(x, y, r, spin, k + 1), if k % 2 == 0 { dark } else { light });
    }
}

/// A five-pointed star (`on`: gold, else an empty outline).
fn star(x: f32, y: f32, r: f32, on: bool, spin: f32) {
    if on {
        return star_in(x, y, r, spin, Color::new(1.0, 0.82, 0.25, 1.0), Color::new(1.0, 0.93, 0.6, 1.0));
    }
    for k in 0..10 {
        let (a, b) = (star_corner(x, y, r, spin, k), star_corner(x, y, r, spin, k + 1));
        draw_line(a.x, a.y, b.x, b.y, 1.5, Color::new(0.45, 0.45, 0.6, 1.0));
    }
}

/// Fireworks: each burst is worked out from the clock alone.
fn fireworks(t: f32) {
    for k in 0..7 {
        let age = t * 0.7 + k as f32 * 0.37;
        let (n, f) = (age.floor(), age.fract());
        // a made-up number per burst, always the same one
        let r = |s: f32| ((n * 12.9 + k as f32 * 78.2 + s) * 1.37).dsin() * 0.5 + 0.5;
        let (x, y) = (60.0 + r(1.0) * (SCREEN_W - 120.0), 40.0 + r(2.0) * 210.0);
        let c = [GALLIUM[0], GALLIUM[1], player_color(0), player_color(1), Color::new(1.0, 0.4, 0.35, 1.0)][(r(3.0) * 4.99) as usize];
        for i in 0..28 {
            let a = i as f32 * std::f32::consts::TAU / 28.0 + r(4.0);
            let d = 95.0 * (1.0 - (1.0 - f) * (1.0 - f)) * if i % 2 == 0 { 1.0 } else { 0.6 };
            let (px, py) = (x + a.dcos() * d, y + a.dsin() * d + 45.0 * f * f);
            draw_rectangle(px.round(), py.round(), 2.0, 2.0, Color::new(c.r, c.g, c.b, (1.0 - f).max(0.0)));
        }
    }
}

/// What each medal takes: on the game over and hall of fame screens.
pub fn draw_medal_help(y: f32, t: f32) {
    let (x, w, h) = (SCREEN_W / 2.0 - 148.0, 296.0, 124.0);
    draw_rectangle(x, y, w, h, Color::new(0.06, 0.05, 0.12, 0.88));
    draw_rectangle_lines(x, y, w, h, 2.0, Medal::Gold.color());
    draw_text_px_centered("FINISH THE GAME, WIN A MEDAL", SCREEN_W / 2.0, y + 9.0, 2.0, Medal::Gold.color(), None);
    for (i, m) in [Medal::Gold, Medal::Silver, Medal::Bronze].into_iter().enumerate() {
        let row = y + 38.0 + i as f32 * 23.0;
        m.draw(x + 18.0, row + 3.0, 6.5);
        let [a, b] = m.how();
        draw_text_px(&format!("{}: {a}", m.name()), x + 34.0, row - 5.0, 1.0, m.color(), None);
        draw_text_px(b, x + 34.0, row + 5.0, 1.0, WHITE, None);
    }
    let row = y + 38.0 + 3.0 * 23.0;
    draw_legendary(x + 18.0, row + 1.0, 7.0, t);
    draw_text_px("LEGENDARY: GOLD, AND NOT ONE SHIP LOST", x + 34.0, row - 2.0, 1.0, LEGENDARY, None);
}

/// The winner screen: the war is over. `watched`: the end of a recording.
pub fn draw_winner(run: &Run, sp: &Sprites, scale: f32, t: f32, watched: bool) {
    let cx = SCREEN_W / 2.0;
    let sh = Some(Color::new(0.05, 0.03, 0.12, 1.0));
    draw_rectangle(0.0, 0.0, SCREEN_W, SCREEN_H, Color::new(0.02, 0.01, 0.07, 0.72));
    fireworks(t);
    let gold = Color::new(1.0, 0.85, 0.3, 1.0);
    draw_text_px_centered("MISSION COMPLETE", cx, 34.0, 7.0, gold, sh);
    draw_text_px_centered("FIVE SHIELDS, ONE LINE. THE WAR IS OVER.", cx, 84.0, 2.0, GALLIUM[0], sh);

    // the flight comes past: the escort, then the players
    let fly = |k: f32| -260.0 + (1.0 - (1.0 - (t / 2.2 - k * 0.12).clamp(0.0, 1.0)).powi(3)) * (cx + 260.0);
    let f = ((t * 24.0) as usize) % 8;
    let bob = |k: f32| (t * 2.0 + k).dsin() * 3.0;
    sp.mates[0].draw(0, f, fly(2.0) - 190.0, 158.0 + bob(1.0), scale, 0.0, false, WHITE);
    sp.mates[1].draw(0, f, fly(2.0) + 190.0, 158.0 + bob(2.0), scale, 0.0, false, WHITE);
    let n = run.scores.len().max(1);
    for i in 0..n {
        let x = fly(0.0) + if n == 2 { [-60.0, 60.0][i] } else { 0.0 };
        let y = 178.0 + i as f32 * 26.0 + bob(3.0 + i as f32);
        sp.kx2[i].draw(0, f, x, y, scale, 0.0, false, WHITE);
        sp.shield_gallium[i].draw(0, ((t * 12.0) as usize) % 4, x, y, scale, 0.0, false, Color::new(1.0, 1.0, 1.0, 0.8));
    }

    // how it was flown: these three decide the medal
    let rows = [
        ("NO LEVEL CODES", run.full(), if run.code { "STARTED FROM A LEVEL CODE".into() } else if !run.full() { "SKIPPED STAGES".into() } else { "FLOWN FROM LEVEL 1 TO THE END".to_string() }),
        (if run.scores.len() > 1 { "6 OR MORE LIVES LEFT" } else { "3 OR MORE LIVES LEFT" }, run.lives_kept(), if run.deaths == 0 { "NO SHIPS LOST".into() } else { format!("SHIPS LOST: {}   LIVES EARNED: {}", run.deaths, run.earned) }),
        ("NO PILOT LEFT BEHIND", run.left == 0, match run.left { 0 => "EVERYONE IS HOME".into(), 1 => "1 PILOT LEFT BEHIND".into(), d => format!("{d} PILOTS LEFT BEHIND") }),
    ];
    for (i, (what, won, note)) in rows.iter().enumerate() {
        let k = ((t - 1.6 - i as f32 * 0.5) / 0.3).clamp(0.0, 1.0);
        if k <= 0.0 {
            continue;
        }
        let (w, x, y) = (276.0, cx - 432.0 + i as f32 * 294.0, 262.0);
        let edge = if *won { gold } else { Color::new(0.35, 0.35, 0.5, 1.0) };
        draw_rectangle(x, y, w, 118.0, Color::new(0.05, 0.04, 0.12, 0.92 * k));
        draw_rectangle_lines(x, y, w, 118.0, 2.0, Color::new(edge.r, edge.g, edge.b, k));
        star(x + w / 2.0, y + 38.0, 26.0 * (2.0 - k), *won, if *won { (t * 1.5 + i as f32).dsin() * 0.12 } else { 0.0 });
        draw_text_px_centered(what, x + w / 2.0, y + 76.0, 2.0, if *won { gold } else { Color::new(0.7, 0.7, 0.8, 1.0) }, sh);
        draw_text_px_centered(note, x + w / 2.0, y + 98.0, 1.0, WHITE, None);
    }
    if let Some(m) = run.medal().filter(|_| t > 3.4) {
        let x = cx - 294.0;
        // it drops in with a small bounce
        let drop = (1.0 - ((t - 3.4) / 0.35).min(1.0)).powi(2) * 40.0;
        m.draw(x, 452.0 - drop, 24.0);
        draw_text_px_centered(&format!("{} MEDAL", m.name()), x, 488.0, 3.0, m.color(), sh);
        let next = match m {
            Medal::Gold if run.legendary() => "THE BEST THERE IS",
            Medal::Gold => "FOR THE LEGENDARY BADGE: DON'T LOSE A SHIP",
            Medal::Silver => "FOR GOLD: HAVE 3 LIVES LEFT (2 PLAYERS: 6), SAVE EVERY PILOT",
            Medal::Bronze if run.skipped => "FOR SILVER: FLY EVERY STAGE, FROM LEVEL 1, WITHOUT A CODE",
            Medal::Bronze => "FOR SILVER: START FROM LEVEL 1, WITHOUT A CODE",
        };
        draw_text_px_centered(next, x, 510.0, 1.0, WHITE, None);
        if run.legendary() && t > 4.2 {
            let x = cx + 294.0;
            let k = 1.0 + (1.0 - ((t - 4.2) / 0.35).min(1.0)).powi(2) * 0.8;
            draw_legendary(x, 440.0, 26.0 * k, t);
            draw_text_px_centered("LEGENDARY", x, 488.0, 3.0, LEGENDARY, sh);
            draw_text_px_centered("GOLD, AND NOT ONE SHIP LOST", x, 510.0, 1.0, WHITE, None);
        }
    }
    if t > 3.4 {
        let mut y = 402.0;
        for &(id, score) in &run.scores {
            let line = format!("{}UP  {score:07}", id + 1);
            draw_text_px(&line, cx - text_width(&line, 3.0) / 2.0, y, 3.0, player_color(id), sh);
            y += 26.0;
        }
        let s = run.secs as u32;
        let time = if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) };
        draw_text_px_centered(&format!("TIME {time}   FLOWN ON {}", run.platform()), cx, 458.0, 2.0, Color::new(0.8, 0.85, 1.0, 1.0), sh);
        if ((t * 2.0) as i32) % 2 == 0 {
            draw_text_px_centered(if watched { "END OF THE RECORDING  PRESS FIRE" } else { "PRESS FIRE" }, cx, 498.0, 2.0, Color::new(1.0, 1.0, 0.6, 1.0), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medals() {
        let run = Run::default();
        assert_eq!(run.medal(), Some(Medal::Gold));
        assert!(run.legendary());
        assert!(!Run { deaths: 1, earned: 1, ..run.clone() }.legendary());
        assert!(!Run { left: 1, ..run.clone() }.legendary());
        assert_eq!(Run { deaths: 2, earned: 2, ..run.clone() }.medal(), Some(Medal::Gold));
        assert_eq!(Run { deaths: 3, earned: 2, ..run.clone() }.medal(), Some(Medal::Silver));
        assert_eq!(Run { left: 1, ..run.clone() }.medal(), Some(Medal::Silver));
        assert_eq!(Run { code: true, ..run.clone() }.medal(), Some(Medal::Bronze));
        assert_eq!(Run { test: true, ..run }.medal(), None);
    }

    /// A level only counts if all its stages were flown, and the run is never more than bronze.
    #[test]
    fn skipped_stages() {
        let mut run = Run::default();
        assert!(run.level_counts() && run.full());
        run.skip();
        assert!(!run.level_counts());
        assert_eq!(run.medal(), None);
        run.next_level();
        assert!(run.level_counts() && !run.full());
        assert_eq!(run.medal(), Some(Medal::Bronze));
        run.test = true;
        run.next_level();
        assert!(!run.level_counts());
        assert_eq!(run.medal(), None);
    }
}
