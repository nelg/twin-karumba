//! Touch controls for phones and tablets (the Android build).
//!
//! - One finger anywhere on the screen steers: the heli flies to a point a little
//!   above the fingertip (like the mouse mode), so the finger doesn't hide it.
//!   Lift the finger and the heli hovers.
//! - FIRE and BOMB are see-through buttons stacked on the right (FIRE lower, BOMB
//!   above and a little in, along the thumb's arc), so the left hand steers.
//! - The crane works by itself: hover over a pilot, crate or fuel tank for a moment.
//! - A small pause button sits under the HUD on the right; the phone's Back button
//!   pauses too.
//!
//! Everything here is in art px (960x540), like the rest of the drawing code.
//! On a desktop, TK_TOUCH=1 turns touch mode on with the left mouse button as the
//! finger (for testing); TK_TOUCH_FINGER=x,y holds a fake finger down and
//! TK_TOUCH_TAPS="t:x,y;t:x,y" taps at those times (seconds, art px).

use crate::game::HUD_H;
use crate::level::{SCREEN_H, SCREEN_W};
use crate::pixel::draw_text_px_centered;
use macroquad::prelude::*;

/// How far above the fingertip the heli flies (art px; about 1 cm on a phone).
pub const FINGER_LIFT: f32 = 64.0;
/// A touch on FIRE shorter than this is a tap (switches auto-fire), not a hold.
const TAP_S: f32 = 0.25;

/// How the guns fire while a finger steers.
#[derive(Clone, Copy, PartialEq)]
pub enum FireMode {
    /// Guns fire by themselves while steering, when there's a target ahead.
    /// Tapping FIRE switches auto-fire off/on; holding FIRE always fires.
    Auto,
    /// Guns fire only while FIRE is held.
    Hold,
    /// Tap FIRE to start firing, tap again to stop (holding fires too).
    Sticky,
}

#[derive(Clone, Copy)]
pub struct Button {
    pub c: Vec2,
    pub r: f32,
}

impl Button {
    /// The touch area is a bit bigger than the drawn circle.
    pub fn hit(&self, p: Vec2) -> bool {
        p.distance(self.c) < self.r * 1.25
    }
}

pub const FIRE: Button = Button { c: Vec2::new(SCREEN_W - 80.0, SCREEN_H - 80.0), r: 56.0 };
pub const BOMB: Button = Button { c: Vec2::new(SCREEN_W - 122.0, SCREEN_H - 208.0), r: 46.0 };
pub const PAUSE: Button = Button { c: Vec2::new(SCREEN_W - 26.0, HUD_H + 26.0), r: 15.0 };

struct Finger {
    id: u64,
    pos: Vec2,
    phase: TouchPhase,
}

pub struct Touch {
    /// touch controls are on (always on Android)
    pub enabled: bool,
    /// a keyboard or game controller has been used: 2 players is allowed
    pub keyboard_seen: bool,
    pub mode: FireMode,
    /// Auto mode: auto-fire on. Sticky mode: firing.
    pub firing: bool,
    steer: Option<u64>,
    /// where the steering finger is (art px)
    pub finger: Option<Vec2>,
    fire_touch: Option<(u64, f32)>,
    pub fire_down: bool,
    pub bomb_down: bool,
    /// new touches this frame that weren't on a play button (art px)
    pub taps: Vec<Vec2>,
    pub pause_tap: bool,
    /// FIRE touched this frame
    pub fire_tap: bool,
    mouse_was_down: bool,
    /// test taps still to come (TK_TOUCH_TAPS) and the clock for them
    test_taps: Vec<(f32, Vec2)>,
    clock: f32,
}

impl Touch {
    pub fn new() -> Touch {
        let android = cfg!(target_os = "android");
        let enabled = android || std::env::var("TK_TOUCH").is_ok();
        let mode = match std::env::var("TK_FIRE_MODE").as_deref() {
            Ok("auto") => FireMode::Auto,
            Ok("sticky") => FireMode::Sticky,
            _ => FireMode::Hold,
        };
        Touch {
            enabled,
            keyboard_seen: !enabled,
            mode,
            firing: mode == FireMode::Auto,
            steer: None,
            finger: None,
            fire_touch: None,
            fire_down: false,
            bomb_down: false,
            taps: Vec::new(),
            pause_tap: false,
            fire_tap: false,
            mouse_was_down: false,
            test_taps: std::env::var("TK_TOUCH_TAPS")
                .unwrap_or_default()
                .split(';')
                .filter_map(|s| {
                    let (t, xy) = s.split_once(':')?;
                    let (x, y) = xy.split_once(',')?;
                    Some((t.parse().ok()?, vec2(x.parse().ok()?, y.parse().ok()?)))
                })
                .collect(),
            clock: 0.0,
        }
    }

    /// The touches this frame, in art px. `to_art` turns window px into art px.
    fn fingers(&mut self, to_art: &dyn Fn(Vec2) -> Vec2) -> Vec<Finger> {
        let mut out: Vec<Finger> = touches().iter().map(|t| Finger { id: t.id, pos: to_art(t.position), phase: t.phase }).collect();
        if !cfg!(target_os = "android") {
            // desktop testing: the left mouse button is a finger
            let down = is_mouse_button_down(MouseButton::Left);
            let pos = to_art(mouse_position().into());
            let phase = match (self.mouse_was_down, down) {
                (false, true) => Some(TouchPhase::Started),
                (true, true) => Some(TouchPhase::Moved),
                (true, false) => Some(TouchPhase::Ended),
                _ => None,
            };
            self.mouse_was_down = down;
            if let Some(phase) = phase {
                out.push(Finger { id: 9999, pos, phase });
            }
            if let Some((x, y)) = std::env::var("TK_TOUCH_FINGER").ok().and_then(|s| s.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))) {
                let phase = if self.steer == Some(9998) { TouchPhase::Stationary } else { TouchPhase::Started };
                out.push(Finger { id: 9998, pos: vec2(x, y), phase });
            }
            if let Some(i) = self.test_taps.iter().position(|(t, _)| self.clock >= *t) {
                let (_, pos) = self.test_taps.remove(i);
                out.push(Finger { id: 9000 + i as u64, pos, phase: TouchPhase::Started });
            }
        }
        out
    }

    /// Reads the fingers. `playing`: the game is running (not paused), so the
    /// FIRE/BOMB/pause buttons and steering are live.
    pub fn update(&mut self, to_art: &dyn Fn(Vec2) -> Vec2, playing: bool, dt: f32) {
        // any real key (keyboard or controller button) allows 2 players
        if get_keys_pressed().iter().any(|k| !matches!(k, KeyCode::Back | KeyCode::Unknown | KeyCode::Home | KeyCode::Menu)) {
            self.keyboard_seen = true;
        }
        self.taps.clear();
        self.pause_tap = false;
        self.fire_tap = false;
        self.fire_down = false;
        self.bomb_down = false;
        if !self.enabled {
            return;
        }
        if !playing {
            self.steer = None;
            self.finger = None;
            self.fire_touch = None;
        }
        self.clock += dt;
        let fingers = self.fingers(to_art);
        if let Some((_, t)) = &mut self.fire_touch {
            *t += dt;
        }
        for f in &fingers {
            let live = !matches!(f.phase, TouchPhase::Ended | TouchPhase::Cancelled);
            if f.phase == TouchPhase::Started {
                if playing && FIRE.hit(f.pos) {
                    self.fire_touch = Some((f.id, 0.0));
                    self.fire_tap = true;
                } else if playing && BOMB.hit(f.pos) {
                    // held below
                } else if playing && PAUSE.hit(f.pos) {
                    self.pause_tap = true;
                } else {
                    self.taps.push(f.pos);
                    if playing && self.steer.is_none() {
                        self.steer = Some(f.id);
                    }
                }
            }
            if self.steer == Some(f.id) {
                if live {
                    self.finger = Some(f.pos);
                } else {
                    self.steer = None;
                    self.finger = None;
                }
                continue; // the steering finger never presses the buttons
            }
            if playing && live {
                self.fire_down |= FIRE.hit(f.pos) && self.fire_touch.is_some_and(|(id, _)| id == f.id);
                self.bomb_down |= BOMB.hit(f.pos);
            }
            if !live && self.fire_touch.is_some_and(|(id, _)| id == f.id) {
                let (_, held) = self.fire_touch.take().unwrap();
                if held < TAP_S && self.mode != FireMode::Hold {
                    self.firing = !self.firing;
                }
            }
        }
        // a finger that vanished without an end event
        if let Some(id) = self.steer {
            if !fingers.iter().any(|f| f.id == id) {
                self.steer = None;
                self.finger = None;
            }
        }
    }

    /// Where the heli should fly (art px, screen space), while a finger steers.
    pub fn target(&self) -> Option<Vec2> {
        self.finger.map(|f| f - vec2(0.0, FINGER_LIFT))
    }

    /// Guns firing this frame. `target_ahead`: something to shoot on screen ahead.
    pub fn fire(&self, target_ahead: bool) -> bool {
        self.fire_down
            || match self.mode {
                FireMode::Auto => self.firing && self.finger.is_some() && target_ahead,
                FireMode::Hold => false,
                FireMode::Sticky => self.firing,
            }
    }

    /// The buttons over the game.
    pub fn draw(&self, t: f32) {
        if !self.enabled {
            return;
        }
        let ink = |a: f32| Color::new(1.0, 1.0, 1.0, a);
        for (b, label, down) in [(FIRE, "FIRE", self.fire_down), (BOMB, "BOMB", self.bomb_down)] {
            draw_circle(b.c.x, b.c.y, b.r, Color::new(0.6, 0.7, 1.0, if down { 0.28 } else { 0.10 }));
            draw_circle_lines(b.c.x, b.c.y, b.r, 2.0, ink(if down { 0.6 } else { 0.32 }));
            draw_text_px_centered(label, b.c.x, b.c.y - 5.0, 2.0, ink(if down { 0.85 } else { 0.45 }), None);
        }
        // auto-fire state under the FIRE label
        let (state, lit) = match self.mode {
            FireMode::Auto => (if self.firing { "AUTO" } else { "AUTO OFF" }, self.firing),
            FireMode::Sticky => (if self.firing { "ON" } else { "OFF" }, self.firing),
            FireMode::Hold => ("", false),
        };
        if !state.is_empty() {
            let a = if lit { 0.55 + 0.15 * (t * 3.0).sin() } else { 0.3 };
            let c = if lit { Color::new(1.0, 0.85, 0.3, a) } else { ink(a) };
            draw_text_px_centered(state, FIRE.c.x, FIRE.c.y + 12.0, 1.0, c, None);
        }
        // pause: two bars in a ring
        let p = PAUSE.c;
        draw_circle(p.x, p.y, PAUSE.r, Color::new(0.0, 0.0, 0.1, 0.25));
        draw_circle_lines(p.x, p.y, PAUSE.r, 1.5, ink(0.4));
        draw_rectangle(p.x - 6.0, p.y - 7.0, 4.0, 14.0, ink(0.5));
        draw_rectangle(p.x + 2.0, p.y - 7.0, 4.0, 14.0, ink(0.5));
    }
}

/// A big rectangular touch button (pause menu, number pad, name entry).
pub struct Pad {
    pub r: Rect,
    pub label: String,
}

impl Pad {
    pub fn new(x: f32, y: f32, w: f32, h: f32, label: &str) -> Pad {
        Pad { r: Rect::new(x, y, w, h), label: label.to_string() }
    }

    pub fn hit(&self, taps: &[Vec2]) -> bool {
        taps.iter().any(|p| self.r.contains(*p))
    }

    pub fn draw(&self, edge: Color) {
        self.draw_sized(edge, 2.0);
    }

    /// `size`: the label's text size (the 5x5 font, so the text is 5 x size px tall).
    pub fn draw_sized(&self, edge: Color, size: f32) {
        let r = self.r;
        draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.05, 0.05, 0.14, 0.9));
        draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, edge);
        draw_text_px_centered(&self.label, r.x + r.w / 2.0, r.y + r.h / 2.0 - 2.5 * size, size, WHITE, None);
    }
}

/// The pause menu buttons, top to bottom: resume, sound, CRT, quit to title.
pub fn pause_pads(sound_on: bool, crt_on: bool) -> [Pad; 4] {
    let (w, h, x) = (260.0, 40.0, SCREEN_W / 2.0 - 130.0);
    [
        Pad::new(x, 270.0, w, h, "RESUME"),
        Pad::new(x, 320.0, w, h, if sound_on { "SOUND ON" } else { "SOUND OFF" }),
        Pad::new(x, 370.0, w, h, if crt_on { "CRT ON" } else { "CRT OFF" }),
        Pad::new(x, 420.0, w, h, "QUIT TO TITLE"),
    ]
}

/// The level code screen (touch): the code boxes big at the top, the keys below,
/// covering the whole screen. Keys: 1-9, DEL, 0, OK.
pub fn number_pads() -> Vec<Pad> {
    let labels = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "DEL", "0", "OK"];
    let (w, h, gap) = (150.0, 70.0, 12.0);
    let x0 = SCREEN_W / 2.0 - (3.0 * w + 2.0 * gap) / 2.0;
    let y0 = 206.0;
    labels
        .iter()
        .enumerate()
        .map(|(i, l)| Pad::new(x0 + (i % 3) as f32 * (w + gap), y0 + (i / 3) as f32 * (h + gap), w, h, l))
        .collect()
}

/// Draws the level code screen: `code` typed so far, `t` for the cursor blink.
pub fn draw_code_screen(code: &str, t: f32) {
    let cx = SCREEN_W / 2.0;
    draw_rectangle(0.0, 0.0, SCREEN_W, SCREEN_H, Color::new(0.02, 0.02, 0.08, 1.0));
    let gold = Color::new(1.0, 0.9, 0.5, 1.0);
    draw_text_px_centered("LEVEL CODE", cx, 24.0, 4.0, gold, Some(Color::new(0.1, 0.03, 0.1, 1.0)));
    let (bw, bh, gap) = (70.0, 90.0, 16.0);
    let x0 = cx - (4.0 * bw + 3.0 * gap) / 2.0;
    for k in 0..4 {
        let x = x0 + k as f32 * (bw + gap);
        let y = 74.0;
        draw_rectangle(x, y, bw, bh, Color::new(0.06, 0.05, 0.14, 1.0));
        draw_rectangle_lines(x, y, bw, bh, 2.0, gold);
        if let Some(ch) = code.chars().nth(k) {
            draw_text_px_centered(&ch.to_string(), x + bw / 2.0 + 1.0, y + bh / 2.0 - 25.0, 10.0, WHITE, None);
        } else if k == code.len() && ((t * 3.0) as i32) % 2 == 0 {
            draw_rectangle(x + 15.0, y + bh - 16.0, bw - 30.0, 5.0, WHITE);
        }
    }
    for pd in number_pads() {
        pd.draw_sized(Color::new(0.5, 0.5, 0.7, 1.0), 4.0);
    }
}
