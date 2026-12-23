//! The game world: players, enemies, shots, bombs, pickups and level flow.
//!
//! Coordinates are WORLD art pixels: x runs along the level (0 .. ~18900), y is
//! 0 at the top of the screen and 540 at the bottom. The camera's left edge is
//! `cam_x`, which the forced scroll pushes right.
//!
//! Rust note: the world owns everything in `Vec`s. When one thing needs to change
//! another (a bullet killing an enemy), we loop with indices and collect "events"
//! (kills, sounds) to apply afterwards. That keeps the borrow checker happy without
//! needing shared pointers.

use crate::det::Det;
use crate::assets::{Sfx, Sprites};
use crate::fx::{AnimKind, Fx};
use crate::level::{Level, Thing, SCREEN_H, SCREEN_W, TILE};
use crate::pixel::draw_text_px_centered;
use crate::tuning::Cfg;
use macroquad::prelude::*;
use macroquad::rand::gen_range;
use std::f32::consts::PI;

pub const HUD_H: f32 = 23.0;

// Points on the KX-2 relative to the frame centre, in art px at scale 1.0
// (measured from kx2-p1-px-sheet frame 0; multiply by cfg.scale).
const GUN_TIP: Vec2 = vec2(65.0, 17.0);
pub const BOMB_MOUNT: Vec2 = vec2(-9.5, 24.0); // px-meta kx2.bomb_mount.torpedo_centre
pub const BELLY: Vec2 = vec2(-10.0, 18.0);
/// Level 3 fetch on foot: how far the load may be from the Midge, and walking speed (px/s).
const WALK_REACH: f32 = 110.0;
const WALK_SPEED: f32 = 70.0;
/// How long the Midge takes to turn round (s).
const TURN_S: f32 = 0.8;
/// seconds without a shield before one is dropped on the ground (random in this range)
const SHIELD_DROP_S: (f32, f32) = (45.0, 60.0);
const HITBOX_CENTRE: Vec2 = vec2(14.0, -3.0);
const LIVES_DIGIT: Vec2 = vec2(32.5, -10.5); // px-meta kx2.lives_digit

// ------------------------------------------------------------------ input

#[derive(Default, Clone, Copy)]
pub struct Input {
    pub mx: f32, // -1..1
    pub my: f32,
    pub fire: bool,
    pub bomb: bool,
    /// Crane button pressed this frame (lowers the hook over a pilot or ground item).
    pub crane: bool,
    /// Mouse mode: the heli chases this point (art px, screen space).
    pub mouse: Option<Vec2>,
    /// Touch play: the crane lowers by itself after hovering in range for a moment.
    pub auto_crane: bool,
}

/// Seconds to hover over a crane site before the auto crane (touch play) lowers the hook.
pub const AUTO_CRANE_S: f32 = 0.25;

// ------------------------------------------------------------------ players

#[derive(Clone, Copy, PartialEq)]
pub enum HoistKind {
    Pilot,
    Cache,
    Fuel, // barrel stack (fuel depot option C): lifted with the crane
    Gallium, // level 3's goal: a gallium canister
    Shield, // a shield dropped for a player who has none (every 45-60 s)
    Base, // level 5: a base's pad, where the crane lowers a gallium canister
}

pub struct Site {
    pub kind: HoistKind,
    pub x: f32,
    pub y: f32, // ground y
    pub done: bool,
    pub lift: f32, // 0..1 how far the pilot/crate has been lifted
    pub var: usize, // art variant (pilot A/B)
    /// only there in a 2-player game (extra pilots and fuel for the second ship)
    pub two_only: bool,
    /// only this player can pick it up (the dropped shields)
    pub owner: Option<usize>,
}

pub struct Player {
    pub id: usize,
    /// the little KX-M Midge (level 3) instead of the KX-2
    pub small: bool,
    /// 1 facing right, -1 facing left (the return leg of level 3)
    pub face: f32,
    pub joined: bool,
    pub out: bool, // no lives left
    pub alive: bool,
    pub x: f32,
    pub y: f32,
    pub lives: i32,
    pub score: i32,
    pub next_life: i32,
    pub fuel: f32,
    pub shield: f32,
    pub shield_flash: f32,
    /// in a dive (or climb) along a diagonal of a tall map (see update_player)
    pub follow: bool,
    pub laser: bool,
    /// level 2's green laser: kills in half the time
    pub laser_green: bool,
    /// seconds of continuous laser fire (resets when fire is let go)
    pub laser_hold: f32,
    /// > 0 while the laser is overheated: plain bullets until it cools down
    pub laser_hot: f32,
    /// landing gear out, 0..1 (landing at the airbase, takeoff in level 2)
    pub gear: f32,
    pub landed: bool,
    pub falling: bool,
    pub fall_vy: f32,
    pub dead_t: f32,
    pub invuln: f32,
    pub tilt: f32, // degrees, + = nose down
    pub move_x: f32,
    pub fire_cd: f32,
    pub reload_t: f32, // time since the last bomb left the clamps
    pub muzzle_t: f32,
    pub alarm_t: f32,
    pub laser_target: Option<u32>,
    pub laser_dwell: f32,
    pub laser_end: Option<Vec2>,
    /// where the beam turns on solar panels, on its way to laser_end
    pub laser_bends: Vec<Vec2>,
    /// the laser's own angle against the ship, degrees, + = down (set in level 4's briefing)
    pub laser_adj: f32,
    pub laser_snd: f32,
    pub hoist: Option<(usize, f32)>, // (site index, time)
    /// level 3 (the Midge has no crane): the pilot on foot fetching a site's load:
    /// (x, carrying it back)
    pub walker: Option<(f32, bool)>,
    /// the camera's direction last frame (the ship turns round with it), and the bomb
    /// key last frame (on the Midge it turns the ship round instead)
    pub cam_face: f32,
    pub bomb_was: bool,
    /// the Midge turning round: time left (0 = not turning) and the way it will face
    pub turn_t: f32,
    pub turn_to: f32,
    /// how long the ship has hovered in crane range (auto crane)
    pub crane_dwell: f32,
    /// seconds until a shield is dropped on the ground for this player (counts down
    /// only while the ship has no shield)
    pub shield_wait: f32,
    pub anim: f32,
}

impl Player {
    pub fn new(id: usize, cfg: &Cfg) -> Player {
        Player {
            id,
            small: false,
            face: 1.0,
            joined: false,
            out: false,
            alive: false,
            x: 0.0,
            y: 0.0,
            lives: cfg.lives,
            score: 0,
            next_life: cfg.life_first,
            fuel: 1.0,
            shield: 0.0,
            shield_flash: 0.0,
            follow: false,
            laser: false,
            laser_green: false,
            laser_hold: 0.0,
            laser_hot: 0.0,
            gear: 0.0,
            landed: false,
            falling: false,
            fall_vy: 0.0,
            dead_t: 0.0,
            invuln: 0.0,
            tilt: 0.0,
            move_x: 0.0,
            fire_cd: 0.0,
            reload_t: 10.0,
            muzzle_t: 0.0,
            alarm_t: 0.0,
            laser_target: None,
            laser_dwell: 0.0,
            laser_end: None,
            laser_bends: Vec::new(),
            laser_adj: 0.0,
            laser_snd: 0.0,
            hoist: None,
            walker: None,
            cam_face: 1.0,
            bomb_was: false,
            turn_t: 0.0,
            turn_to: 1.0,
            crane_dwell: 0.0,
            shield_wait: gen_range(SHIELD_DROP_S.0, SHIELD_DROP_S.1),
            anim: 0.0,
        }
    }

    /// A local point on the ship (art px at scale 1) rotated by the tilt, in world px.
    pub fn local(&self, p: Vec2, scale: f32) -> Vec2 {
        let a = self.rot();
        let (s, c) = a.dsin_cos();
        let mut q = p * scale;
        if self.small {
            // the Midge is about a third of the KX-2: its gun, winch and hitbox sit closer in
            q = p * 0.4;
        }
        q.x *= self.face;
        vec2(self.x + q.x * c - q.y * s, self.y + q.x * s + q.y * c)
    }

    /// The Midge's gun, in the world: it turns with the ship.
    pub fn nose_gun(&self) -> Vec2 {
        let (s, c) = self.rot().dsin_cos();
        let q = vec2(30.0 * self.face, 2.0);
        vec2(self.x + q.x * c - q.y * s, self.y + q.x * s + q.y * c)
    }

    /// Drawn rotation: the tilt is nose-down positive, mirrored when facing left.
    pub fn rot(&self) -> f32 {
        self.tilt.to_radians() * self.face
    }

    /// Hitbox as (centre, half size).
    pub fn hitbox(&self, cfg: &Cfg) -> (Vec2, Vec2) {
        if self.small {
            return (vec2(self.x, self.y + 2.0), vec2(22.0, 8.0));
        }
        (self.local(HITBOX_CENTRE, cfg.scale), vec2(cfg.hitbox_half.0, cfg.hitbox_half.1))
    }
}

// ------------------------------------------------------------------ projectiles

pub struct Bullet {
    pub owner: usize,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub dead: bool,
    /// level 3's proton bolt (the only thing that breaks boulders)
    pub proton: bool,
}

pub struct Bomb {
    pub owner: usize,
    pub x0: f32,
    pub y0: f32,
    pub vx: f32,
    pub g: f32,
    pub t: f32,
    pub fall_t: f32,
    pub phase: f32,
    pub back: bool,
    pub x: f32,
    pub y: f32,
    pub pitch: f32,
    pub dead: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum ShotKind {
    Bullet,
    Shell,
    Rocket,
    Flak { burst_y: f32 },
    FlakBurst,
}

pub struct Shot {
    pub kind: ShotKind,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub accel: f32,
    pub t: f32,
    pub dead: bool,
    pub hit_mask: [bool; 2], // flak bursts hurt each player once
}

#[derive(Clone, Copy, PartialEq)]
pub enum PickKind {
    Shield = 0,
    Fuel = 1,
    Life = 2,
    Laser = 3,
}

pub struct Pickup {
    pub owner: usize,
    pub kind: PickKind,
    pub x: f32,
    pub y: f32,
    pub t: f32,
    pub dead: bool,
}

// ------------------------------------------------------------------ enemies

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Fuel,
    Rocket,
    Tank,
    Flak,
    Turret,
    Whirler,
    Chopper,
    Truck,
    Tower,
    Pad,
    Drone,
    Fighter,
    Balloon,
    Mine,
    Radar,
    Rock,
    /// new whirler kinds: spinning blades (star burst), rotating cones (corkscrew snake),
    /// twin-panel fighters (pair weave, near H2 balloons)
    Blade,
    Cone,
    Panel,
    /// the laser bank at the end of level 1: only its back (core) can be hurt
    Bank,
    /// level 2 hot air balloon: drifts, doesn't shoot; shot down it falls and crushes what's below
    HotAir,
    /// level 3 (the gallium mines): cave spider (hangs, drops on a thread, walks),
    /// rolling boulder (proton bolts only), timed laser gate (roof to floor, can't be
    /// destroyed), roof crusher (can't be destroyed), switch (opens the next gate),
    /// web (a breakable block) and mine cart (rolls along its rail)
    Spider,
    Boulder,
    Gate,
    Crusher,
    Switch,
    Web,
    Cart,
}

impl Kind {
    /// Things that stand on the land (flying attackers keep clear of them).
    pub fn on_ground(self) -> bool {
        matches!(self, Kind::Fuel | Kind::Rocket | Kind::Tank | Kind::Flak | Kind::Turret | Kind::Truck | Kind::Tower | Kind::Pad | Kind::Radar | Kind::Bank)
    }

    /// Half width / height of the hitbox in art px (from enemies.json sizes).
    pub(crate) fn half(self) -> (f32, f32) {
        match self {
            Kind::Fuel => (20.0, 15.0),
            Kind::Rocket => (4.0, 11.0),
            Kind::Tank => (23.0, 15.0),
            Kind::Flak => (16.0, 13.0),
            Kind::Turret => (14.0, 10.0),
            Kind::Whirler => (11.0, 11.0),
            Kind::Chopper => (30.0, 11.0),
            Kind::Truck => (25.0, 17.0),
            Kind::Tower => (18.0, 27.0),
            Kind::Pad => (20.0, 6.0),
            Kind::Drone => (14.0, 9.0),
            Kind::Fighter => (21.0, 9.0),
            Kind::Balloon => (15.0, 22.0),
            Kind::HotAir => (17.0, 27.0),
            Kind::Mine => (9.0, 9.0),
            Kind::Radar => (14.0, 18.0),
            Kind::Rock => (9.0, 11.0),
            Kind::Blade => (11.0, 11.0),
            Kind::Cone => (11.0, 9.0),
            Kind::Panel => (12.0, 11.0),
            Kind::Bank => (16.0, 24.0),
            Kind::Spider => (24.0, 15.0),
            Kind::Boulder => (21.0, 21.0),
            Kind::Gate => (0.0, 0.0),
            Kind::Crusher => (17.0, 14.0),
            Kind::Switch => (8.0, 10.0),
            Kind::Web => (12.0, 12.0),
            Kind::Cart => (20.0, 12.0),
        }
    }
    fn score(self) -> i32 {
        match self {
            Kind::Fuel => 150,
            Kind::Rocket => 80,
            Kind::Tank => 200,
            Kind::Flak => 300,
            Kind::Turret => 200,
            Kind::Whirler => 100,
            Kind::Chopper => 400,
            Kind::Truck => 250,
            Kind::Tower => 300,
            Kind::Pad => 150,
            Kind::Drone => 150,
            Kind::Fighter => 500,
            Kind::Balloon => 200,
            Kind::HotAir => 300,
            Kind::Mine => 100,
            Kind::Radar => 1000,
            Kind::Rock => 0,
            Kind::Blade => 150,
            Kind::Cone => 150,
            Kind::Panel => 200,
            Kind::Bank => 0, // 10000 on its own when it blows
            Kind::Spider => 250,
            Kind::Boulder => 300,
            Kind::Gate | Kind::Crusher => 0,
            Kind::Switch => 500,
            Kind::Web => 10,
            Kind::Cart => 150,
        }
    }
    pub fn ground(self) -> bool {
        matches!(self, Kind::Fuel | Kind::Tank | Kind::Flak | Kind::Truck | Kind::Tower | Kind::Pad | Kind::Radar)
            || self == Kind::Rocket
    }
    fn ram_cost(self, cfg: &Cfg) -> f32 {
        match self {
            Kind::Balloon => cfg.ram_balloon,
            Kind::HotAir => 0.25,
            Kind::Drone => cfg.ram_drone,
            Kind::Fighter => cfg.ram_fighter,
            Kind::Whirler | Kind::Blade | Kind::Cone | Kind::Panel => cfg.ram_whirler,
            _ => cfg.shield_shot,
        }
    }
}

pub struct Enemy {
    pub id: u32,
    pub kind: Kind,
    pub x: f32,
    pub y: f32,
    pub ox: f32, // home position
    pub oy: f32,
    pub vx: f32,
    pub vy: f32,
    pub t: f32,
    pub cd: f32,
    pub cd2: f32,
    /// which level thing it came from (usize::MAX for twins and drops)
    pub src: usize,
    pub state: u8,
    pub n: i32,
    pub ang: f32,
    pub aim: f32,
    pub flip: bool,
    pub dead: bool,
    pub group: usize,
    pub member: usize,
    pub range: (f32, f32),
    pub elev: usize,
    pub target: usize,
    pub retarget: f32,
    pub fire_t: f32,
    pub dist: f32,
    pub var: usize, // art variant (see assets::Extras)
    pub hits: i32,  // bullet hits taken so far (armoured ground targets need cfg.armour_hits)
    /// size multiplier (level 3's boulders come in sizes; 1 for everything else)
    pub size: f32,
    /// swarm flyers: how far their pattern is bent up or down to keep clear of the land
    pub lift: f32,
}

impl Enemy {
    fn pos(&self) -> Vec2 {
        vec2(self.x, self.y)
    }

    fn new(id: u32, kind: Kind, x: f32, y: f32) -> Enemy {
        Enemy {
            id,
            kind,
            x,
            y,
            ox: x,
            oy: y,
            vx: 0.0,
            vy: 0.0,
            t: 0.0,
            cd: gen_range(0.3, 1.2),
            cd2: 0.0,
            src: usize::MAX,
            state: 0,
            n: 0,
            ang: 0.0,
            aim: 0.0,
            flip: false,
            dead: false,
            group: 0,
            member: 0,
            range: (x, x),
            elev: 0,
            target: 0,
            retarget: 0.0,
            fire_t: 0.0,
            dist: 0.0,
            var: 0,
            hits: 0,
            size: 1.0,
            lift: 0.0,
        }
    }
    /// Armoured targets take `cfg.armour_hits` bullets; everything else dies to one.
    /// (Bombs still kill anything in one go.)
    fn armoured(&self) -> bool {
        match self.kind {
            Kind::Tank | Kind::Truck | Kind::Turret | Kind::Tower | Kind::Flak | Kind::Radar | Kind::Pad | Kind::Rock | Kind::Bank | Kind::Boulder => true,
            Kind::Rocket => self.state == 0, // still sitting on its pad
            _ => false,
        }
    }
    fn contains(&self, p: Vec2, pad: f32) -> bool {
        let (mut hw, mut hh) = self.kind.half();
        (hw, hh) = (hw * self.size, hh * self.size);
        if self.kind == Kind::Fighter && self.var == 2 {
            (hw, hh) = (hw * 1.3, hh * 1.3); // level 2's bigger fighter
        }
        (p.x - self.x).abs() <= hw + pad && (p.y - self.y).abs() <= hh + pad
    }
}

pub struct Swarm {
    pub kind: Kind,
    pub cx: f32,
    pub cy: f32,
    pub ut: f32, // Whirler: time since unfurling. New kinds: pattern time (< 0 = still waiting)
    pub unfurled: bool,
    pub target: usize,
    pub n: usize,   // members
    pub amp: f32,   // cones: how far the snake dives (towards the player's height)
}

// ------------------------------------------------------------------ ending

/// A computer-controlled teammate (0 purple, 1 green) at the end of level 1 and the
/// start of level 2.
pub struct Mate {
    pub id: usize,
    pub x: f32,
    pub y: f32,
    /// 0 fly in facing left, 1 turn round, 2 formation, 3 landing, 4 landed, 5 leaving
    pub state: u8,
    pub t: f32,
    pub face_left: bool,
    pub gear: f32,
    pub anim: f32,
    pub cd: f32, // time to the next shot
}

/// A thundercloud: sucks ships up from below and throws lightning.
pub struct Storm {
    pub x: f32,
    pub y: f32, // centre of the cloud body
    pub cd: f32,
    pub strike_t: f32,
    pub strike_x: f32,
    pub bolt: usize,
    pub hit: bool,
}

/// A pilot walking from a landed ship into the base building.
pub struct Walker {
    pub who: usize, // sheet row: 0 P1, 1 P2, 2 purple, 3 green
    pub x: f32,
    pub y: f32,
    pub delay: f32,
    pub t: f32,
    pub inside: bool,
}

/// Codes typed on the start screen: (level, code).
pub const LEVEL_CODES: [(usize, &str); 4] = [(2, "4721"), (3, "8352"), (4, "6194"), (5, "3057")];

const TAKEOFF_S: f32 = 3.0;
const LAND_Y: f32 = 30.0; // heli centre above the ground when sitting on its wheels

// ------------------------------------------------------------------ game

#[derive(Clone, Copy, PartialEq)]
pub enum Phase {
    Playing,
    /// level 3: Commander Rhee's briefing at the Mars outpost (fire to launch)
    Briefing(f32),
    /// level 2 start: lift off from the airbase pads
    Takeoff(f32),
    /// level 1 end: land at the airbase, pilots walk in, level code shown
    Landing(f32),
    Clear(f32),
    Over(f32),
}

/// Level 5: a base to restock with gallium.
pub struct Base {
    pub name: String,
    pub x: f32,
    pub y: f32,
    /// seconds since its shield went up; 0 = no gallium yet
    pub up: f32,
    /// the enemy holds it: its aircraft come in waves (`wave`: how many have come)
    pub captured: bool,
    pub wave: usize,
}

/// The captured base's waves: (choppers, fighters).
const FORT_WAVES: [(usize, usize); 3] = [(2, 0), (0, 3), (2, 2)];
/// How far a base's shield dome reaches.
const DOME_R: f32 = 150.0;

/// A solar panel: a mirror for the players' lasers. Bombs blow it up.
pub struct Panel {
    /// the middle of the mirror
    pub x: f32,
    pub y: f32,
    /// hangs from a roof
    pub roof: bool,
    /// the mirror's slope in degrees: 0 lies flat, 45 leans like a /, 135 like a \
    pub slope: f32,
    pub dead: bool,
    /// > 0 just after a beam turned on it
    pub lit: f32,
}

impl Panel {
    /// From the middle of the mirror to one of its ends. It spans one tile across, so
    /// panels on neighbouring tiles touch, but a steep one is at most 32 art px long.
    pub fn arm(&self) -> Vec2 {
        let (s, c) = self.slope.to_radians().dsin_cos();
        vec2(c, -s) * (TILE / 2.0 / c.abs().max(0.01)).min(16.0)
    }

    /// The level file's letters: / and \ slope 45 degrees (\ hangs from a roof), the digits
    /// 0-8 slope 20 degrees each (2 = 40 degrees) and hang when the tile above is solid.
    fn from_thing(level: &Level, t: &Thing) -> Option<Panel> {
        let slope = match t.ch {
            '/' | '\\' => 45.0,
            '0'..='8' => t.ch.to_digit(10)? as f32 * 20.0,
            _ => return None,
        };
        let (x, above) = (t.x(), t.y() - TILE);
        let roof = t.ch == '\\' || (t.ch != '/' && level.solid(x, above));
        let y = if roof { roof_over(level, t) + PANEL_POST } else { floor_under(level, t) - PANEL_POST };
        Some(Panel { x, y, roof, slope, dead: false, lit: 0.0 })
    }
}

/// How far the middle of a panel's mirror is off the ground or the roof (art px).
const PANEL_POST: f32 = 18.0;
/// A beam turns on at most this many panels.
const MAX_BENDS: usize = 16;
/// Points for bombing a panel.
const PANEL_SCORE: i32 = 50;

/// What a thing stands on: the ground, or the metal block (%) right under it.
fn floor_under(level: &Level, t: &Thing) -> f32 {
    let y = t.y() + TILE;
    if !level.tall && level.block(t.x(), y) { y - TILE / 2.0 } else { level.ground_at(t.x(), t.y()) }
}

/// What a thing hangs from: the roof, or the metal block (%) right above it.
fn roof_over(level: &Level, t: &Thing) -> f32 {
    let y = t.y() - TILE;
    if !level.tall && level.block(t.x(), y) { y + TILE / 2.0 } else { level.ceil_at(t.x(), t.y()) }
}

/// What goes on from one level to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Carry {
    pub scores: [i32; 2],
    /// None in recordings from before lives went along: every level began with 3 then.
    pub lives: Option<[i32; 2]>,
}

pub struct Game {
    pub cfg: Cfg,
    pub players: [Player; 2],
    pub bullets: Vec<Bullet>,
    pub bombs: Vec<Bomb>,
    pub shots: Vec<Shot>,
    pub enemies: Vec<Enemy>,
    pub swarms: Vec<Swarm>,
    pub pickups: Vec<Pickup>,
    pub sites: Vec<Site>,
    pub bases: Vec<Base>,
    /// ships lost so far on this level (both players)
    pub deaths: u32,
    /// lives earned so far on this level (both players)
    pub earned: u32,
    pub fx: Fx,
    pub level_no: usize,
    pub bank_dead: bool,
    pub bank_boom: f32, // > 0 while the laser bank's chain of explosions runs
    pub bank_wreck: Option<Vec2>,
    pub bank_flash: f32,
    pub bank_lasers: Vec<(Vec2, Vec2)>,
    pub gate_t: f32, // 0 shut .. 1 open
    pub held: bool,  // the camera is stopped at the laser bank
    pub mates: Vec<Mate>,
    /// teammates' shots: position, velocity, which mate
    pub mate_shots: Vec<(Vec2, Vec2, usize)>,
    pub walkers: Vec<Walker>,
    pub panels: Vec<Panel>,
    /// level 4: the stronger shield, in its own hue
    pub gallium_shield: bool,
    pub laser_adjust: f32,
    /// level 5: ships start with bullets, and half of the pickups dropped are lasers
    pub start_bullets: bool,
    pub pads: Vec<Vec2>, // landing pads (x, ground y), left to right
    /// base buildings; the last one is where the pilots walk in at the end
    pub buildings: Vec<Vec2>,
    /// level 2 weather: thunderclouds, and overcast runs (x0, x1, underside y)
    pub storms: Vec<Storm>,
    pub overcast: Vec<(f32, f32, f32)>,
    /// radio message on screen: [who, line 1, line 2] and time shown; next `!` to play
    pub radio: Option<([String; 3], f32)>,
    pub radio_next: usize,
    /// players tucked inside the overcast or a thundercloud: enemies can't see them
    pub hidden: [bool; 2],
    pub code_t: f32, // > 0 while the level 2 code is on show
    pub debug_bank: bool, // F4: blow up the laser bank (testing)
    pub cam_x: f32,
    /// tall maps: the view's top edge, and how far along camera_path the view is
    pub cam_y: f32,
    pub path_s: f32,
    pub sec_s: Vec<f32>,
    pub hold_done: Vec<bool>,
    /// 1 flying right, -1 on a leg that flies right to left
    pub facing: f32,
    /// the current camera leg's slope: 1 on a 45 degree dive, -1 climbing, 0 level
    pub dive: f32,
    pub gallium: usize,
    pub goal_gallium: usize,
    /// level 3 gate columns opening: (col, 0 shut .. 1 open)
    pub doors: Vec<(usize, f32)>,
    /// level 3: the KX-M Midge with its proton cannon
    pub midge: bool,
    /// the maze section the camera is in (level 3), mazes already flown, and the camera's
    /// leftover offset from its path after a maze (eases away)
    pub maze: Option<usize>,
    pub maze_done: Vec<bool>,
    pub cam_off: Vec2,
    /// tall maps: in a well, the way it goes (1 down, -1 up; else 0)
    pub shaft: f32,
    pub scroll_mul: f32,
    pub spawned: Vec<bool>,
    /// things in the base (section 6 on) that were destroyed: they stay gone after a restart
    pub gone: Vec<bool>,
    pub swarm_of: Vec<Option<usize>>, // thing index -> whirler group number
    pub checkpoint: usize,             // section index
    pub sections: Vec<(usize, u32)>,
    pub time: f32,
    pub radar_off: Vec<(f32, f32)>, // (x, until)
    pub phase: Phase,
    pub next_id: u32,
    pub message: Option<(String, f32)>,
    pub lasers: Vec<(Vec2, Vec2, f32)>, // enemy laser beams this frame (from, to, alpha)
    pub telegraphs: Vec<Vec2>,
    pub sfx_queue: Vec<(&'static str, f32)>,
    pub hiscore: i32,
    pub god: bool,
    /// test (TK_REALFUEL): with TK_GOD, fuel still runs out (logged every half second)
    pub real_fuel: bool,
    /// test log: enemies that came on screen (that can be destroyed) and how many players destroyed
    pub seen: u32,
    pub kills: u32,
}

impl Base {
    /// No gallium can be landed yet: the enemy still has aircraft over it.
    pub fn locked(&self) -> bool {
        self.captured && self.up == 0.0 && self.wave <= FORT_WAVES.len()
    }
}

impl Game {
    /// `level_no` 1 or 2. `carry`: scores and lives brought over from the level before.
    pub fn new(cfg: Cfg, level: &Level, two_players: bool, hiscore: i32, level_no: usize, carry: Option<Carry>) -> Game {
        let sections = level.sections();
        level.gate_open.set(false);
        level.open_cols.borrow_mut().clear();
        // Group swarm letters (S whirlers, Q blades, Y cones, X panel fighters) that sit
        // close together into swarms.
        let mut swarm_of = vec![None; level.things.len()];
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for (i, t) in level.things.iter().enumerate() {
            if !"SQYX".contains(t.ch) {
                continue;
            }
            let found = groups.iter().position(|g| {
                g.iter().any(|&j| {
                    let o = &level.things[j];
                    o.ch == t.ch && (o.col as i32 - t.col as i32).abs() <= 4 && (o.row as i32 - t.row as i32).abs() <= 3
                })
            });
            match found {
                Some(g) => groups[g].push(i),
                None => groups.push(vec![i]),
            }
        }
        for (g, members) in groups.iter().enumerate() {
            for &i in members {
                swarm_of[i] = Some(g);
            }
        }
        // @ pilot, + supply cache, U crane fuel stack; p and f are the extra pilots and
        // fuel stacks that are only there in a 2-player game
        let mut sites: Vec<Site> = level
            .things
            .iter()
            .filter(|t| "@+pfU$c".contains(t.ch))
            .map(|t| Site {
                kind: match t.ch {
                    '@' | 'p' => HoistKind::Pilot,
                    '+' => HoistKind::Cache,
                    '$' => HoistKind::Gallium,
                    'c' => HoistKind::Base,
                    _ => HoistKind::Fuel,
                },
                x: t.x(),
                y: level.ground_at(t.x(), t.y()),
                done: false,
                lift: 0.0,
                var: t.col % 2,
                two_only: t.ch == 'p' || t.ch == 'f',
                owner: None,
            })
            .collect();
        // Fuel depots: B (gas globe) on airstrip metal, otherwise A (shoot it); every third
        // depot off the airstrip is C, a barrel stack you lift with the crane.
        let fuel_kinds = fuel_variants(level);
        for (i, t) in level.things.iter().enumerate() {
            if fuel_kinds[i] == Some(2) {
                sites.push(Site { kind: HoistKind::Fuel, x: t.x(), y: level.ground_at(t.x(), t.y()), done: false, lift: 0.0, var: 0, two_only: false, owner: None });
            }
        }
        sites.sort_by(|a, b| a.x.total_cmp(&b.x));
        let mut bases: Vec<Base> = Vec::new();
        for s in sites.iter_mut().filter(|s| s.kind == HoistKind::Base) {
            let k = bases.len();
            s.var = k; // which base it belongs to
            let name = level.bases.get(k).cloned().unwrap_or_else(|| format!("BASE {}", k + 1));
            bases.push(Base { name, x: s.x, y: s.y, up: 0.0, captured: level.captured == Some(k), wave: 0 });
        }
        let mut g = Game {
            players: [Player::new(0, &cfg), Player::new(1, &cfg)],
            cfg,
            bullets: Vec::new(),
            bombs: Vec::new(),
            shots: Vec::new(),
            enemies: Vec::new(),
            swarms: Vec::new(),
            pickups: Vec::new(),
            sites,
            bases,
            deaths: 0,
            earned: 0,
            fx: Fx::default(),
            level_no,
            bank_dead: false,
            bank_boom: 0.0,
            bank_wreck: None,
            bank_flash: 0.0,
            bank_lasers: Vec::new(),
            gate_t: 0.0,
            held: false,
            mates: Vec::new(),
            mate_shots: Vec::new(),
            walkers: Vec::new(),
            panels: level.things.iter().filter_map(|t| Panel::from_thing(level, t)).collect(),
            gallium_shield: level.gallium_shield,
            laser_adjust: level.laser_adjust,
            start_bullets: level.start_bullets,
            pads: level.things_of('_').map(|t| vec2(t.x(), level.ground_at(t.x(), t.y()))).collect(),
            buildings: level.things_of('B').map(|t| vec2(t.x(), level.ground_at(t.x(), t.y()))).collect(),
            storms: level
                .things_of('≡')
                .enumerate()
                .map(|(k, t)| Storm { x: t.x(), y: t.y(), cd: 1.5 + k as f32, strike_t: 0.0, strike_x: t.x(), bolt: 0, hit: false })
                .collect(),
            overcast: overcast_runs(level),
            radio: None,
            radio_next: 0,
            hidden: [false; 2],
            code_t: 0.0,
            debug_bank: false,
            cam_x: 0.0,
            cam_y: 0.0,
            path_s: 0.0,
            sec_s: Vec::new(),
            hold_done: vec![false; level.hold_cols.len()],
            facing: 1.0,
            dive: 0.0,
            gallium: 0,
            maze: None,
            maze_done: vec![false; level.mazes.len()],
            cam_off: Vec2::ZERO,
            shaft: 0.0,
            goal_gallium: level.goal_gallium,
            doors: Vec::new(),
            midge: level.ship_midge,
            scroll_mul: 1.0,
            spawned: vec![false; level.things.len()],
            gone: vec![false; level.things.len()],
            swarm_of,
            checkpoint: 0,
            sections,
            time: 0.0,
            radar_off: Vec::new(),
            phase: Phase::Playing,
            next_id: 1,
            message: None,
            lasers: Vec::new(),
            telegraphs: Vec::new(),
            sfx_queue: Vec::new(),
            hiscore,
            god: false,
            real_fuel: false,
            seen: 0,
            kills: 0,
        };
        if level.tall {
            g.setup_path_sections(level);
        }

        g.players[0].joined = true;
        g.players[1].joined = two_players;
        for p in g.players.iter_mut() {
            p.small = g.midge;
        }
        // Optional debug start column (TK_START_SECTION=1..5) for testing.
        if let Some(s) = crate::platform::option("TK_START_SECTION") {
            if let Ok(n) = s.parse::<usize>() {
                g.checkpoint = n.saturating_sub(1).min(g.sections.len() - 1);
            }
        }
        g.god = crate::platform::option("TK_GOD").is_some();
        g.real_fuel = crate::platform::option("TK_REALFUEL").is_some();
        if let Some(n) = crate::platform::option("TK_GALLIUM").and_then(|s| s.parse::<usize>().ok()) {
            g.gallium = n; // test: start already holding n gallium canisters
        }
        g.restart_at_checkpoint(level);
        if level.briefing.is_some() && g.checkpoint == 0 {
            g.phase = Phase::Briefing(0.0);
            g.message = None;
        }
        g.players[0].laser = crate::platform::option("TK_LASER").is_some(); // test: start with the laser
        if let Some(Carry { scores: sc, .. }) = carry {
            for i in 0..2 {
                g.players[i].score = sc[i];
                while g.players[i].next_life <= sc[i] {
                    g.players[i].next_life += g.cfg.life_every;
                }
            }
        }
        if level_no >= 2 && g.pads.len() >= 4 && g.checkpoint == 0 {
            // level 2 starts on the airbase pads: full fuel, shield, green laser
            g.phase = Phase::Takeoff(0.0);
            g.message = None;
            for i in 0..2 {
                let pad = g.pads[2 + i];
                let p = &mut g.players[i];
                p.x = pad.x;
                p.y = pad.y - LAND_Y;
                p.gear = 1.0;
                p.invuln = 0.0;
            }
            for id in 0..2 {
                let pad = g.pads[id];
                g.mates.push(Mate { id, x: pad.x, y: pad.y - LAND_Y, state: 4, t: 0.0, face_left: false, gear: 1.0, anim: id as f32, cd: 1.0 });
            }
        }
        if level_no >= 2 {
            for p in g.players.iter_mut() {
                p.lives = g.cfg.lives;
                p.fuel = 1.0;
                p.shield = 1.0;
                p.laser = !level.start_bullets;
                p.laser_green = p.laser;
            }
        }
        if let Some(lives) = carry.and_then(|c| c.lives) {
            for (p, n) in g.players.iter_mut().zip(lives) {
                // nobody gets a new ship for finishing: out of lives means out
                p.lives = n;
                if p.joined && n <= 0 {
                    p.out = true;
                    p.alive = false;
                }
            }
        }
        if level.briefing.is_some() && g.checkpoint == 0 {
            // the briefing comes before the take-off
            g.phase = Phase::Briefing(0.0);
        }
        if let Some(a) = crate::platform::option("TK_LASER_ANGLE").and_then(|s| s.parse::<f32>().ok()) {
            g.players[0].laser_adj = a.clamp(-g.laser_adjust, g.laser_adjust); // test: + = down
        }
        if g.midge {
            // the Midge has its proton cannon only
            for p in g.players.iter_mut() {
                p.laser = false;
                p.laser_green = false;
            }
        }
        g
    }

    /// Leaves the briefing: up off the pads (level 4), or straight into the mine (level 3).
    pub fn launch(&mut self) {
        for p in self.players.iter_mut() {
            p.laser_adj = p.laser_adj.round();
        }
        if !self.midge && self.pads.len() >= 4 {
            self.phase = Phase::Takeoff(0.0);
        } else {
            self.phase = Phase::Playing;
            self.message = Some(("SECTION 1".into(), 2.0));
        }
    }

    /// Where a player's laser goes from `tip` along `dir`: reflecting off each solar panel
    /// it meets as light does off a mirror, until it hits an enemy, the land or the edge of the view.
    /// Returns the panels it turned on with the points where it turned, its end, and the enemy.
    fn trace_laser(&self, level: &Level, tip: Vec2, dir: Vec2) -> (Vec<(usize, Vec2)>, Vec2, Option<usize>) {
        let (cam, cy) = (self.cam_x, self.cam_y);
        let (mut from, mut dir) = (tip, dir);
        let mut bends: Vec<(usize, Vec2)> = Vec::new();
        loop {
            let mut end_s = 0.0;
            while end_s < 1200.0 {
                let q = from + dir * end_s;
                if q.x > cam + SCREEN_W || q.x < cam || q.y < cy + HUD_H || q.y > cy + SCREEN_H || level.solid(q.x, q.y) {
                    break;
                }
                end_s += 3.0;
            }
            // the nearest panel on the way (not the one it just left)
            let last = bends.last().map(|b| b.0);
            let mut panel: Option<(usize, f32)> = None;
            if bends.len() < MAX_BENDS {
                for (k, pn) in self.panels.iter().enumerate() {
                    if Some(k) == last || pn.dead || (pn.x - from.x).abs() > 1200.0 {
                        continue;
                    }
                    if let Some(s) = ray_line(from, dir, vec2(pn.x, pn.y), pn.arm()) {
                        if s < end_s && panel.is_none_or(|p| s < p.1) {
                            panel = Some((k, s));
                        }
                    }
                }
            }
            let mut hit: Option<(usize, f32)> = None;
            for (k, e) in self.enemies.iter().enumerate() {
                if e.dead {
                    continue;
                }
                let (hw, hh) = e.kind.half();
                let s_hit = if bends.is_empty() {
                    // where the beam crosses the enemy's front edge, and its height there
                    let s_hit = ((e.x - hw).max(tip.x) - tip.x) / dir.x.max(0.2);
                    let y = tip.y + dir.y * ((e.x - tip.x) / dir.x.max(0.2));
                    ((e.y - y).abs() <= hh + 2.0 && e.x + hw > tip.x).then_some(s_hit)
                } else {
                    ray_box(from, dir, vec2(e.x, e.y), vec2(hw + 2.0, hh + 2.0))
                };
                if let Some(s) = s_hit {
                    if s < end_s && hit.is_none_or(|h| s < h.1) {
                        hit = Some((k, s));
                    }
                }
            }
            if let Some((k, s)) = hit {
                if panel.is_none_or(|p| s <= p.1) {
                    return (bends, from + dir * s, Some(k));
                }
            }
            let Some((k, s)) = panel else {
                return (bends, from + dir * end_s, None);
            };
            let at = from + dir * s;
            bends.push((k, at));
            let along = self.panels[k].arm().normalize();
            dir = (along * 2.0 * dir.dot(along) - dir).normalize();
            from = at;
        }
    }

    /// The gallium shield breaking: a blast that clears nearby enemies and their shots.
    fn shield_burst(&mut self, i: usize, level: &Level) {
        let c = vec2(self.players[i].x, self.players[i].y);
        let r = self.cfg.gallium_burst;
        self.players[i].invuln = self.players[i].invuln.max(0.8);
        self.fx.explode(c.x, c.y, 2.0);
        for s in self.shots.iter_mut() {
            if vec2(s.x, s.y).distance(c) < r {
                s.dead = true;
            }
        }
        for k in 0..self.enemies.len() {
            let e = &self.enemies[k];
            if !e.dead && e.pos().distance(c) < r {
                self.hit_enemy(k, i, 1, level);
            }
        }
    }

    /// True while the second player is in the game.
    fn two_active(&self) -> bool {
        self.players[1].joined && !self.players[1].out
    }

    /// Extra pilots/fuel (p, f) only count in a 2-player game.
    pub fn site_active(&self, s: &Site) -> bool {
        !s.done && (!s.two_only || self.two_active())
    }

    fn sfx(&mut self, name: &'static str, vol: f32) {
        self.sfx_queue.push((name, vol));
    }

    pub fn play_sounds(&mut self, sfx: &mut Sfx) {
        for (n, v) in self.sfx_queue.drain(..) {
            sfx.play(n, v);
        }
    }

    /// Length of the camera path (each leg counts its longer side, so a 45 degree leg
    /// moves both ways at the scroll speed).
    fn path_len(level: &Level) -> f32 {
        level.camera_path.windows(2).map(|w| (w[1].x - w[0].x).abs().max((w[1].y - w[0].y).abs())).sum()
    }

    /// View top-left at distance s along the path, and that leg's direction (sign x, sign y).
    pub fn path_at(level: &Level, s: f32) -> (Vec2, Vec2) {
        let mut left = s.max(0.0);
        for w in level.camera_path.windows(2) {
            let d = w[1] - w[0];
            let len = d.x.abs().max(d.y.abs());
            if left <= len || len <= 0.0 {
                let t = if len > 0.0 { left / len } else { 0.0 };
                return (w[0] + d * t.min(1.0), vec2(d.x.signum() * (d.x != 0.0) as i32 as f32, d.y.signum() * (d.y != 0.0) as i32 as f32));
            }
            left -= len;
        }
        let n = level.camera_path.len();
        let last = level.camera_path.last().copied().unwrap_or(Vec2::ZERO);
        let d = if n >= 2 { last - level.camera_path[n - 2] } else { vec2(1.0, 0.0) };
        (last, vec2(d.x.signum(), 0.0))
    }

    /// The camera on tall maps: the path averaged over a window of `path_ease_s` seconds
    /// of scrolling, so the view eases into and out of each 45 degree leg instead of
    /// turning at once. Returns the view top-left and the way it's moving (x: -1 or 1,
    /// y: -1..1, 1 = a full 45 degree dive).
    pub fn cam_at(level: &Level, s: f32, ease_s: f32) -> (Vec2, Vec2) {
        let total = Self::path_len(level);
        let pos = |s: f32| -> Vec2 {
            let half = (ease_s * level.scroll * TILE * 0.5).min(s).min(total - s).max(0.0);
            if half < 1.0 {
                return Self::path_at(level, s).0;
            }
            const N: usize = 24;
            let mut sum = Vec2::ZERO;
            for k in 0..=N {
                let w = if k == 0 || k == N { 0.5 } else { 1.0 };
                sum += Self::path_at(level, s - half + 2.0 * half * k as f32 / N as f32).0 * w;
            }
            sum / N as f32
        };
        let p = pos(s);
        let d = pos((s + 4.0).min(total)) - pos((s - 4.0).max(0.0));
        let raw = Self::path_at(level, s).1;
        let m = d.x.abs().max(d.y.abs());
        let dir = if m < 0.01 { raw } else { vec2(if d.x.abs() < 0.05 * m { raw.x } else { d.x.signum() }, d.y / m) };
        (p, dir)
    }

    /// The leg of the camera path at distance s.
    fn leg_at(level: &Level, s: f32) -> usize {
        let mut left = s.max(0.0);
        for (k, w) in level.camera_path.windows(2).enumerate() {
            let len = (w[1].x - w[0].x).abs().max((w[1].y - w[0].y).abs());
            if left <= len {
                return k;
            }
            left -= len;
        }
        level.camera_path.len().saturating_sub(2)
    }

    /// The view's height, and the slope of the path there (1 = 45 degrees down the way it
    /// goes). It goes by the land under the ships, not by how far the scroll is: the path
    /// gives the height for a ship SHIP_LEAD in from the side it comes from, so the view
    /// starts down (or up) a slope when the ships do.
    fn view_y(level: &Level, leg: usize, ship_x: f32) -> (f32, f32) {
        let path = &level.camera_path;
        let way = (path[leg + 1].x - path[leg].x).signum();
        let on = |k: usize| (path[k + 1].x - path[k].x) * way > 0.0;
        if !on(leg) {
            return (path[leg].y, 0.0);
        }
        let (mut a, mut b) = (leg, leg);
        while a > 0 && on(a - 1) {
            a -= 1;
        }
        while b + 2 < path.len() && on(b + 1) {
            b += 1;
        }
        let at = |x: f32| {
            let k = (a..=b).find(|&k| (path[k + 1].x - x) * way >= 0.0).unwrap_or(b);
            let t = ((x - path[k].x) / (path[k + 1].x - path[k].x)).clamp(0.0, 1.0);
            path[k].y + (path[k + 1].y - path[k].y) * t
        };
        let x = ship_x - if way > 0.0 { SHIP_LEAD } else { SCREEN_W - SHIP_LEAD };
        let y = (-2..=2).map(|k| at(x + k as f32 * TILE)).sum::<f32>() / 5.0;
        (y, (at(x + 2.0 * TILE * way) - at(x - 2.0 * TILE * way)) / (4.0 * TILE))
    }

    /// The ships the view follows.
    fn view_ships(&self) -> Vec<Vec2> {
        self.players.iter().filter(|p| p.joined && p.alive && !p.out && !p.falling).map(|p| vec2(p.x, p.y)).collect()
    }

    /// In a well (a straight up or down leg) the view only goes on as far as the land lets
    /// the ships: not while there is a floor under one of them (or a roof over it, going up).
    fn well_limit(&self, level: &Level, down: bool) -> f32 {
        let ships = self.view_ships().into_iter();
        if down {
            ships.map(|q| level.ground_at(q.x, q.y) - WELL_FLOOR).fold(f32::MAX, f32::min)
        } else {
            ships.map(|q| level.ceil_at(q.x, q.y) - WELL_ROOF).fold(f32::MIN, f32::max)
        }
    }

    /// Tall maps: where along the path each section starts. Marker digits count when
    /// the camera first reaches their column; the return-leg stages (stages_back) when
    /// the view's centre comes closest to their spot.
    fn setup_path_sections(&mut self, level: &Level) {
        let total = Self::path_len(level);
        let mut secs = Vec::new();
        let mut sec_s = Vec::new();
        for &(col, n) in &self.sections {
            let x = col as f32 * TILE;
            let mut s = 0.0;
            while s < total && Self::path_at(level, s).0.x + SCREEN_W * 0.25 < x {
                s += 4.0;
            }
            secs.push((col, n));
            sec_s.push(s);
        }
        for &(col, row) in &level.stages_back {
            let target = vec2(col as f32 * TILE, (row + 1) as f32 * TILE);
            let (mut best, mut bd) = (0.0, f32::MAX);
            let mut s = sec_s.last().copied().unwrap_or(0.0);
            while s < total {
                let c = Self::path_at(level, s).0 + vec2(SCREEN_W / 2.0, SCREEN_H / 2.0);
                let d = c.distance(target);
                if d < bd {
                    bd = d;
                    best = s;
                }
                s += 4.0;
            }
            secs.push((col, secs.len() as u32 + 1));
            sec_s.push((best - SCREEN_W * 0.3).max(0.0));
        }
        self.sections = secs;
        self.sec_s = sec_s;
    }

    /// Tall maps: the camera follows the path at the scroll speed, holding before each
    /// laser gate until a player is through it. Returns how far the view moved.
    fn scroll_path(&mut self, level: &Level, speed: f32, dt: f32) -> Vec2 {
        let old = vec2(self.cam_x, self.cam_y);
        let total = Self::path_len(level);
        // maze sections: the scroll stops and the camera follows the ships round the maze
        if let Some(k) = self.maze {
            let (c0, c1, r0, r1) = level.mazes[k];
            let ships: Vec<Vec2> = self.players.iter().filter(|p| p.joined && p.alive && !p.out).map(|p| vec2(p.x, p.y)).collect();
            if ships.iter().any(|q| q.x > (c1 as f32 + 1.0) * TILE) {
                // out the far side: back on the path where the camera is, easing onto it
                self.maze = None;
                self.maze_done[k] = true;
                let mut s = self.path_s;
                while s < total && Self::cam_at(level, s, self.cfg.path_ease_s).0.x < self.cam_x {
                    s += 1.0;
                }
                self.path_s = s;
                self.cam_off = vec2(self.cam_x, self.cam_y) - Self::cam_at(level, s, self.cfg.path_ease_s).0;
            } else {
                self.held = true;
                self.facing = 1.0;
                self.dive = 0.0;
                if !ships.is_empty() {
                    let c = ships.iter().fold(Vec2::ZERO, |a, &b| a + b) / ships.len() as f32;
                    let tx = (c.x - SCREEN_W * 0.45).clamp(c0 as f32 * TILE - 4.0 * TILE, (c1 as f32 + 6.0) * TILE - SCREEN_W);
                    let ty = (c.y - SCREEN_H * 0.5).clamp(r0 as f32 * TILE - TILE, (r1 as f32 + 2.0) * TILE - SCREEN_H);
                    let k = (dt * 3.0).min(1.0);
                    self.cam_x += (tx - self.cam_x) * k;
                    self.cam_y += (ty - self.cam_y) * k;
                }
                // the ships are not carried along: the camera follows them
                return Vec2::ZERO;
            }
        }
        // coming up to a maze: stop and hand the camera to the ships
        if self.facing > 0.0 {
            for (k, &(c0, ..)) in level.mazes.iter().enumerate() {
                if !self.maze_done[k] && self.cam_x + SCREEN_W * 0.6 > c0 as f32 * TILE && self.cam_x < c0 as f32 * TILE {
                    self.maze = Some(k);
                    self.held = true;
                    self.message = Some(("MAZE  FIND THE WAY THROUGH".into(), 2.5));
                    return Vec2::ZERO;
                }
            }
        }
        let mut s = (self.path_s + speed * dt).min(total);
        // `|` holds: the marker stops a little right of the view centre; let go once a
        // player has flown 8 tiles past it
        self.held = false;
        for (k, &c) in level.hold_cols.iter().enumerate() {
            if self.hold_done[k] {
                continue;
            }
            let hx = c as f32 * TILE;
            // (level 5: at a base it waits for the gallium instead)
            let go = match self.bases.iter().find(|b| (b.x - hx).abs() < 8.0 * TILE) {
                Some(b) => b.up > 1.2,
                None => self.players.iter().any(|p| p.alive && p.x > hx + 8.0 * TILE),
            };
            if go {
                self.hold_done[k] = true;
                continue;
            }
            let (pos, dir) = Self::path_at(level, s);
            // (2 px early: it still counts as held while the crane stops the scroll)
            if dir.x > 0.0 && pos.x + SCREEN_W * 0.55 > hx - 2.0 && self.cam_x < hx {
                // back off to the hold point
                while s > self.path_s && Self::path_at(level, s).0.x + SCREEN_W * 0.55 > hx {
                    s -= 1.0;
                }
                self.held = true;
            }
        }
        // a well: wait at the top (or the bottom), and on each shelf, for the way to be clear
        self.shaft = 0.0;
        let (pos, dir) = Self::path_at(level, s);
        if dir.x == 0.0 && dir.y != 0.0 {
            self.shaft = dir.y;
            let limit = self.well_limit(level, dir.y > 0.0);
            let over = ((pos.y - limit) * dir.y).max(0.0);
            s = (s - over).max(self.path_s);
        }
        self.path_s = s.max(self.path_s);
        let (pos, mut dir) = Self::cam_at(level, self.path_s, self.cfg.path_ease_s);
        self.cam_off *= 1.0 - (dt * 2.5).min(1.0);
        self.cam_x = pos.x + self.cam_off.x;
        let ships = self.view_ships();
        let ty = if self.shaft != 0.0 {
            dir.y = self.shaft;
            Self::path_at(level, self.path_s).0.y
        } else if ships.is_empty() {
            dir.y = 0.0;
            self.cam_y
        } else {
            let x = ships.iter().map(|q| q.x).sum::<f32>() / ships.len() as f32;
            let (y, slope) = Self::view_y(level, Self::leg_at(level, self.path_s), x);
            dir.y = slope.clamp(-1.0, 1.0);
            y
        };
        let step = VIEW_Y_SPEED * dt;
        self.cam_y += ((ty - self.cam_y) * (dt * 5.0).min(1.0)).clamp(-step, step);
        self.facing = if dir.x < 0.0 { -1.0 } else { 1.0 };
        self.dive = dir.y;
        vec2(self.cam_x, self.cam_y) - old
    }

    fn checkpoint_cam(&self, level: &Level) -> f32 {
        let col = self.sections.get(self.checkpoint).map(|s| s.0).unwrap_or(0);
        (col as f32 * TILE - 60.0).clamp(0.0, level.width - SCREEN_W)
    }

    /// Clears the screen and puts the players back at the current checkpoint.
    fn restart_at_checkpoint(&mut self, level: &Level) {
        self.cam_x = self.checkpoint_cam(level);
        if level.tall {
            self.path_s = if self.checkpoint == 0 { 0.0 } else { (self.sec_s.get(self.checkpoint).copied().unwrap_or(0.0) - 3.0 * TILE).max(0.0) };
            let (mut pos, mut dir) = Self::cam_at(level, self.path_s, self.cfg.path_ease_s);
            self.shaft = 0.0;
            let leg = Self::path_at(level, self.path_s).1;
            if leg.x != 0.0 {
                let x = pos.x + if leg.x > 0.0 { 150.0 } else { SCREEN_W - 150.0 };
                (pos.y, dir.y) = Self::view_y(level, Self::leg_at(level, self.path_s), x);
            } else {
                self.shaft = leg.y;
            }
            self.cam_x = pos.x;
            self.cam_y = pos.y;
            self.facing = if dir.x < 0.0 { -1.0 } else { 1.0 };
            self.dive = dir.y;
            self.maze = None;
            self.cam_off = Vec2::ZERO;
            for (k, m) in level.mazes.iter().enumerate() {
                // restarting at the stage marker just before a maze flies it again
                self.maze_done[k] = (m.1 as f32 * TILE) < self.cam_x || self.path_s > 0.0 && self.facing < 0.0;
            }
            // holds already behind the camera stay let go
            for (k, &c) in level.hold_cols.iter().enumerate() {
                self.hold_done[k] = (c as f32 * TILE) < self.cam_x + SCREEN_W * 0.5 || self.path_s > 0.0 && self.facing < 0.0;
            }
        }
        // level 5: bases already behind have their shields (after a debug jump); a fight for
        // the captured one starts again
        let start = self.sections.get(self.checkpoint).map_or(0.0, |s| s.0 as f32 * TILE);
        for (k, b) in self.bases.iter_mut().enumerate() {
            if b.x < start && b.up == 0.0 {
                b.up = 10.0;
                self.sites.iter_mut().filter(|s| s.kind == HoistKind::Base && s.var == k).for_each(|s| s.done = true);
            }
            if b.up == 0.0 {
                b.wave = 0;
            }
        }
        // fuel stacks are always back after a restart; dropped shields are gone
        for site in self.sites.iter_mut() {
            match site.kind {
                HoistKind::Fuel => {
                    site.done = false;
                    site.lift = 0.0;
                }
                HoistKind::Shield => site.done = true,
                _ => {}
            }
        }
        for p in self.players.iter_mut() {
            p.shield_wait = gen_range(SHIELD_DROP_S.0, SHIELD_DROP_S.1);
        }
        self.enemies.clear();
        self.swarms.clear();
        self.shots.clear();
        self.bullets.clear();
        self.bombs.clear();
        self.pickups.clear();
        self.bank_lasers.clear();
        self.mate_shots.clear();
        // restarting past the laser bank: it stays blown up and the gate stays open
        if let Some(h) = level.hold_col {
            if self.cam_x > h as f32 * TILE + 1.0 {
                self.bank_dead = true;
                self.gate_t = 1.0;
                level.gate_open.set(true);
            }
        }
        for (i, t) in level.things.iter().enumerate() {
            self.spawned[i] = if level.tall { self.gone[i] } else { t.x() < self.cam_x + 8.0 || self.gone[i] };
        }
        self.radio_next = level.radios.iter().filter(|r| (r.0 as f32) * TILE < self.cam_x + SCREEN_W * 0.5).count();
        for i in 0..2 {
            if self.players[i].joined && !self.players[i].out {
                let sx = if self.facing < 0.0 { SCREEN_W - 130.0 - 40.0 * i as f32 } else { 130.0 + 40.0 * i as f32 };
                self.respawn(i, level, sx);
            }
        }
        let n = self.sections.get(self.checkpoint).map(|s| s.1).unwrap_or(1);
        self.message = Some((format!("SECTION {n}"), 2.0));
    }

    fn safe_y(&self, level: &Level, x: f32) -> f32 {
        // tall maps: the open air nearest the middle of the view at this x
        let mut ry = self.cam_y + SCREEN_H * 0.5;
        if level.tall {
            for k in 0..120 {
                let d = (k / 2) as f32 * 6.0 * if k % 2 == 0 { 1.0 } else { -1.0 };
                if !level.solid(x, ry + d) {
                    ry += d;
                    break;
                }
            }
        }
        let top = level.ceil_at(x, ry).max(self.cam_y + HUD_H);
        let bot = level.ground_at(x, ry).min(self.cam_y + SCREEN_H);
        let mut y = (top + bot) / 2.0;
        // in open country fly a bit above the middle
        if level.ceil_at(x, ry) <= 0.0 {
            y = y.min(bot - 120.0).max(top + 60.0);
        }
        // inside the base maze: find the nearest open gap at least 60 px tall
        let clear = |y: f32| (-30..=30).step_by(6).all(|d| (-50..=50).step_by(25).all(|dx| !level.solid(x + dx as f32, y + d as f32)));
        if !clear(y) {
            for k in 1..60 {
                for cand in [y - k as f32 * 6.0, y + k as f32 * 6.0] {
                    if cand > top + 20.0 && cand < bot - 20.0 && clear(cand) {
                        return cand;
                    }
                }
            }
        }
        y
    }

    fn respawn(&mut self, i: usize, level: &Level, sx: f32) {
        let x = self.cam_x + sx;
        let y = self.safe_y(level, x);
        let invuln = self.cfg.invuln_s;
        let p = &mut self.players[i];
        p.alive = true;
        p.falling = false;
        p.x = x;
        p.y = y;
        p.fuel = 1.0;
        p.invuln = invuln;
        p.face = self.facing;
        p.cam_face = self.facing;
        p.turn_t = 0.0;
        p.tilt = 0.0;
        p.hoist = None;
        p.reload_t = 10.0;
        p.laser_target = None;
        p.follow = false;
        if self.level_no >= 4 {
            // level 4 is too thick with enemies to survive bare, and is built round the
            // laser: a new ship comes with both (level 5: bullets, and the laser is a pickup)
            p.shield = 1.0;
            p.laser = !self.start_bullets;
            p.laser_green = p.laser;
            p.laser_hot = 0.0;
        }
    }

    /// Debug: number keys 1-9 jump straight to that section (stage). Players who are
    /// out of lives come back so you can keep testing.
    /// Something worth shooting on screen ahead of player `i` (touch auto-fire only
    /// fires then, since every bullet burns fuel).
    pub fn target_ahead(&self, i: usize) -> bool {
        let p = &self.players[i];
        let right = self.cam_x + SCREEN_W;
        p.alive && self.enemies.iter().any(|e| !e.dead && e.x > p.x && e.x < right && (e.y - p.y).abs() < 110.0)
    }

    pub fn jump_to_section(&mut self, n: usize, level: &Level) {
        if n == 0 || n > self.sections.len() {
            return;
        }
        self.checkpoint = n - 1;
        self.phase = Phase::Playing;
        for p in self.players.iter_mut() {
            if p.joined {
                p.out = false;
                p.lives = p.lives.max(1);
            }
        }
        self.restart_at_checkpoint(level);
    }

    pub fn join_p2(&mut self, level: &Level) {
        if !self.players[1].joined {
            self.players[1] = Player::new(1, &self.cfg);
            self.players[1].joined = true;
            self.respawn(1, level, 120.0);
            self.sfx("checkpoint", 0.6);
        }
    }

    fn current_section(&self) -> usize {
        if !self.sec_s.is_empty() {
            return self.sec_s.iter().rposition(|&s| s <= self.path_s).unwrap_or(0);
        }
        let centre = self.cam_x + SCREEN_W / 2.0;
        self.sections.iter().rposition(|s| s.0 as f32 * TILE <= centre).unwrap_or(0)
    }

    pub fn section_info(&self) -> (usize, usize) {
        (self.current_section(), self.sections.len())
    }

    /// Is player i deep enough inside the overcast or a thundercloud to be out of sight?
    fn in_cloud(&self, i: usize) -> bool {
        let p = &self.players[i];
        if !p.alive {
            return false;
        }
        self.overcast.iter().any(|&(x0, x1, under)| p.x > x0 + OVERCAST_EDGE * 0.5 && p.x < x1 - OVERCAST_EDGE * 0.5 && p.y < under - 28.0)
            || self.storms.iter().any(|st| (p.x - st.x).abs() < 280.0 && (p.y - (st.y + 20.0)).abs() < 95.0)
    }

    fn nearest_player(&self, x: f32, y: f32) -> Option<usize> {
        let mut best = None;
        let mut bd = f32::MAX;
        for p in &self.players {
            if p.alive && !p.falling && !self.hidden[p.id] {
                let d = (p.x - x).powi(2) + (p.y - y).powi(2);
                if d < bd {
                    bd = d;
                    best = Some(p.id);
                }
            }
        }
        best
    }

    fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    // ============================================================== update

    pub fn update(&mut self, level: &Level, inputs: [Input; 2], dt: f32) {
        self.time += dt;
        self.lasers.clear();
        self.telegraphs.clear();
        if let Some((_, t)) = &mut self.message {
            *t -= dt;
            if *t <= 0.0 {
                self.message = None;
            }
        }
        match self.phase {
            Phase::Clear(t) => {
                self.phase = Phase::Clear(t + dt);
                self.fx.update(dt);
                for i in 0..2 {
                    let p = &mut self.players[i];
                    if p.alive {
                        p.x += 120.0 * dt; // fly off into the hangar
                        p.anim += dt;
                    }
                }
                return;
            }
            Phase::Over(t) => {
                self.phase = Phase::Over(t + dt);
                self.fx.update(dt);
                return;
            }
            Phase::Briefing(t) => {
                self.phase = Phase::Briefing(t + dt);
                if self.laser_adjust > 0.0 && t > 0.4 {
                    // level 4: up / down sets each player's laser angle
                    for i in 0..2 {
                        let a = self.players[i].laser_adj;
                        let b = (a + inputs[i].my * 18.0 * dt).clamp(-self.laser_adjust, self.laser_adjust);
                        self.players[i].laser_adj = if inputs[i].my == 0.0 { a.round() } else { b };
                        if a.round() != b.round() {
                            self.sfx("cannon", 0.15);
                        }
                    }
                }
                return;
            }
            Phase::Landing(t) => {
                self.phase = Phase::Landing(t + dt);
                self.update_landing(t + dt, dt);
                self.fx.update(dt);
                return;
            }
            Phase::Takeoff(t) => {
                let t = t + dt;
                self.phase = if t >= TAKEOFF_S { Phase::Playing } else { Phase::Takeoff(t) };
                self.update_takeoff(t, dt);
                self.fx.update(dt);
                if t >= TAKEOFF_S {
                    self.message = Some((format!("LEVEL {}", self.level_no), 2.0));
                }
                return;
            }
            Phase::Playing => {}
        }

        // ---- forced scroll ----
        // how hard each player pushes left/right: keys, or where the mouse / finger target is
        let cam = self.cam_x;
        let push = |p: &Player, i: &Input| match i.mouse {
            Some(m) => ((m.x + cam - p.x) / 40.0).clamp(-1.0, 1.0),
            None => i.mx,
        };
        // (pushes are measured along the way the camera is going: the return leg of level 3 flies right to left)
        let fc = self.facing;
        let any_back = self.players.iter().zip(inputs.iter()).any(|(p, i)| p.alive && push(p, i) * fc < -0.3);
        // pushing forward against the forward limit hurries the scroll along (low on fuel?)
        let fwd_x = self.cam_x + SCREEN_W * self.cfg.forward_limit - 8.0;
        let fwd_x_rev = self.cam_x + SCREEN_W * (1.0 - self.cfg.forward_limit) + 8.0;
        let hurry = !self.held
            && self.players.iter().zip(inputs.iter()).any(|(p, i)| p.alive && !p.falling && push(p, i) * fc > 0.3 && !(self.midge && i.mouse.is_none() && i.my.abs() > 0.3) && if fc > 0.0 { p.x >= fwd_x } else { p.x <= fwd_x_rev });
        let slow = if self.midge { self.cfg.midge_slow_back } else { self.cfg.scroll_slow_back };
        let target = if any_back { slow } else if hurry { self.cfg.scroll_hurry } else { 1.0 };
        let rate = (1.0 - slow) / self.cfg.scroll_recover_s.max(0.01);
        self.scroll_mul += (target - self.scroll_mul).clamp(-rate * dt, rate * dt);
        let hoisting = self.players.iter().any(|p| p.hoist.is_some());
        let mut speed = level.scroll * TILE * level.scroll_factor(self.cam_x + SCREEN_W / 2.0, self.cfg.cave_factor) * self.scroll_mul;
        if hoisting {
            speed = 0.0;
        }
        let max_cam = level.width - SCREEN_W;
        // the camera stops at the laser bank until its gate is open
        let limit = match level.hold_col {
            Some(c) if self.gate_t < 1.0 => (c as f32 * TILE).min(max_cam),
            _ => max_cam,
        };
        let old = self.cam_x;
        let scroll_d = if level.tall {
            let d = self.scroll_path(level, speed, dt);
            if self.path_s >= Self::path_len(level) - 0.5 && self.phase == Phase::Playing {
                if self.goal_gallium > 0 && self.gallium < self.goal_gallium {
                    self.send_back(level);
                    return;
                }
                self.start_landing();
                return;
            }
            d
        } else {
            self.cam_x = (self.cam_x + speed * dt).min(limit).max(old);
            self.held = self.gate_t < 1.0 && limit < max_cam && self.cam_x >= limit - 0.5;
            vec2(self.cam_x - old, 0.0)
        };
        let scroll_dx = scroll_d.x;
        let scroll_dy = scroll_d.y;
        // level 1 ends at the airbase: land on the pads
        // level 2 ends at a friendly base too (its last two pads are past the start four)
        let landing = if self.level_no == 1 { self.bank_dead && self.pads.len() >= 4 } else { self.pads.len() >= 6 };
        if !level.tall && landing && self.cam_x >= max_cam - 0.5 {
            self.start_landing();
            return;
        }
        // level 2 (preview) ends at the end of its map
        if !level.tall && self.level_no >= 2 && self.cam_x >= max_cam - 0.5 {
            self.phase = Phase::Clear(0.0);
            for p in self.players.iter_mut() {
                if p.joined && p.alive {
                    p.score += (p.fuel * 100.0).round() as i32 * 50;
                }
            }
            self.sfx_queue.push(("extra-life", 0.8));
            return;
        }

        for pn in self.panels.iter_mut() {
            pn.lit = (pn.lit - dt).max(0.0);
        }

        // ---- checkpoints ----
        let sec = self.current_section();
        if sec > self.checkpoint {
            self.checkpoint = sec;
            let n = self.sections[sec].1;
            self.message = Some((format!("SECTION {n}"), 2.0));
            self.sfx("checkpoint", 0.7);
            if level.tall && sec + 1 == self.sections.len() {
                if let Some(m) = &level.radio_back {
                    self.radio = Some((m.clone(), 0.0));
                }
            }
        }

        // ---- players ----
        for i in 0..2 {
            self.update_player(level, i, inputs[i], vec2(scroll_dx, scroll_dy), dt);
        }

        // a fetch cut short (the ship was lost): the load goes back on the ground
        for (k, site) in self.sites.iter_mut().enumerate() {
            if !site.done && site.lift > 0.0 && !self.players.iter().any(|p| p.alive && p.hoist.map(|h| h.0) == Some(k)) {
                site.lift = 0.0;
            }
        }
        for p in self.players.iter_mut() {
            if p.hoist.is_none() {
                p.walker = None;
            }
        }
        self.shield_drops(level, dt);

        self.spawn(level);
        self.hidden = [self.in_cloud(0), self.in_cloud(1)];
        self.update_swarms(dt);
        self.update_enemies(level, dt);
        self.update_air(level, dt);
        self.update_bases(dt);
        if level.tall {
            self.update_mine(level, dt);
        }
        // debug / tests: TK_BANK_DOWN blows the laser bank as soon as it is on screen
        if self.debug_bank || crate::platform::option("TK_BANK_DOWN").is_some() {
            if let Some(k) = self.enemies.iter().position(|e| e.kind == Kind::Bank && !e.dead && e.x < self.cam_x + SCREEN_W) {
                self.debug_bank = false;
                self.kill_enemy(k, Some(0), level);
            }
        }
        self.update_bank(level, dt);
        self.update_mates(level, dt);
        self.update_bullets(level, dt);
        self.update_bombs(level, dt);
        self.update_shots(level, dt);
        self.update_pickups(dt);
        self.collide_players(level);
        self.fx.update(dt);
        self.deaths(level, dt);

        // remove what scrolled away
        let cam = self.cam_x;
        let cy = self.cam_y;
        if self.base_fight() {
            // fighters that got past come round again
            for e in self.enemies.iter_mut().filter(|e| e.kind == Kind::Fighter && !e.dead && (e.x < cam - 120.0 || e.y < cy - 200.0)) {
                e.x = cam + SCREEN_W + 80.0;
                e.y = cy + 120.0;
                e.ang = PI;
                e.state = 0;
            }
        }
        self.enemies.retain(|e| !e.dead && e.x > cam - 200.0 && e.x < cam + SCREEN_W + 900.0 && e.y < cy + 700.0 && e.y > cy - 300.0);
        self.bullets.retain(|b| !b.dead);
        self.bombs.retain(|b| !b.dead);
        self.shots.retain(|s| !s.dead);
        self.pickups.retain(|p| !p.dead);
        self.radar_off.retain(|r| r.1 > self.time);
        for p in &self.players {
            self.hiscore = self.hiscore.max(p.score);
        }
    }

    fn update_player(&mut self, level: &Level, i: usize, inp: Input, scroll_d: Vec2, dt: f32) {
        let scroll_dx = scroll_d.x;
        let (facing, dive, midge) = (self.facing, self.dive, self.midge);
        let cfg = self.cfg.clone();
        let cam = self.cam_x;
        let cy = self.cam_y;
        // (in a well too: the ship has to cross to the open side)
        let held = self.held || self.shaft != 0.0;
        let leg = if level.tall { Self::leg_at(level, self.path_s) } else { 0 };
        let p = &mut self.players[i];
        if !p.joined || !p.alive {
            return;
        }
        let turning_back = midge && (inp.bomb || p.face != facing);
        p.anim += dt;
        p.invuln = (p.invuln - dt).max(0.0);
        p.shield_flash = (p.shield_flash - dt).max(0.0);
        p.fire_cd -= dt;
        p.reload_t += dt;
        p.muzzle_t -= dt;
        p.x += scroll_dx;
        // Where a tall map scrolls diagonally, pushing forward and down (or up) with it starts
        // a dive (or climb): the ship follows the slope by itself, also with the keys let go,
        // until the pilot pulls back or the slope ends. Up and down move it within the dive.
        let slope = if level.tall && !held { Self::view_y(level, leg, p.x).1 } else { 0.0 };
        if slope.abs() < 0.3 || turning_back || inp.mx * facing < -0.3 || inp.mouse.is_some() {
            p.follow = false;
        } else if slope.abs() > 0.5 && inp.mx * facing > 0.3 && inp.my * slope > 0.3 {
            p.follow = true;
        }
        let from_x = p.x - scroll_dx;
        // the heli goes along with the view; the Midge is a plane, and flies itself
        if !midge && !p.follow {
            p.y += scroll_d.y;
        }
        // turning round where the camera turns (the return leg flies right to left)
        if p.cam_face != facing {
            p.cam_face = facing;
            if midge && p.face != facing && p.turn_t <= 0.0 {
                p.turn_t = TURN_S;
                p.turn_to = facing;
            } else if !midge {
                p.face = facing;
                p.tilt = 0.0;
            }
        }
        // the Midge has no bombs: the bomb key turns it round to fly (and shoot) the other way
        if midge && inp.bomb && !p.bomb_was && p.turn_t <= 0.0 {
            p.turn_t = TURN_S;
            p.turn_to = -p.face;
        }
        p.bomb_was = inp.bomb;
        // the turn itself: a flat roll-over; the nose comes round halfway through
        if p.turn_t > 0.0 {
            p.turn_t = (p.turn_t - dt).max(0.0);
            if p.turn_t <= TURN_S * 0.5 {
                p.face = p.turn_to;
            }
            p.tilt *= 1.0 - (dt * 8.0).min(1.0);
        }
        let turning = p.turn_t > 0.0;

        if p.falling {
            // out of fuel: drop like a stone, nose down
            p.fall_vy += 500.0 * dt;
            p.y += p.fall_vy * dt;
            p.tilt = (p.tilt + 60.0 * dt).min(40.0);
            return;
        }

        // input -> movement (direct, no inertia)
        let (mut mx, mut my) = (inp.mx, inp.my);
        // level 3: sat on the ground while the pilot fetches something
        let parked = midge && p.hoist.is_some();
        if let Some(m) = inp.mouse {
            let d = vec2(m.x + cam - p.x, m.y + cy - p.y);
            let len = d.length();
            if len > 4.0 {
                let sp = (len * 6.0).min(cfg.mouse_speed);
                mx = d.x / len * sp / cfg.speed_x;
                my = d.y / len * sp / cfg.speed_y;
            } else {
                mx = 0.0;
                my = 0.0;
            }
        }
        // which way the stick is pushed, before braking takes the push back away (proton aim)
        let aim_push = mx * p.face;
        // the Midge, forward + up/down on keys or a pad: a steady 45 degree climb or dive
        // (the angle of the tunnels) at the scroll's speed; the ship slows to match the
        // scroll rather than the scroll speeding up (not in the mazes or at a hold, where
        // nothing scrolls and the ship flies freely)
        let diag = midge && !p.follow && !held && !parked && !turning && inp.mouse.is_none() && mx * p.face > 0.3 && my.abs() > 0.3;
        if diag {
            let v = (scroll_d.x.abs() / dt.max(1e-4)).max(level.scroll * TILE * 0.35);
            mx = 0.0;
            p.y += my.signum() * v * dt;
            my = 0.0;
        }
        // in a dive, up and down are gentler, and pushing forward is no faster along the slope
        // than it is on the level
        if p.follow {
            my *= SLOPE_NUDGE;
            mx /= (1.0 + slope * slope).sqrt();
        }
        if parked {
            mx = 0.0;
            my = 0.0;
        } else if turning {
            mx = 0.0; // no thrust either way while coming round
        } else if midge && mx * p.face < 0.0 {
            // the Midge is a plane, not a chopper: pulling back only brakes (the scroll slows),
            // it never flies backwards; turn round (bomb key) to fly the other way.
            // Braking also makes climbs and descents slow and gentle.
            mx = 0.0;
            my *= 0.45;
        } else if p.hoist.is_some() {
            mx *= 0.4;
            my *= 0.4;
        }
        p.x += mx * cfg.speed_x * dt;
        // the Midge dives more gently than it climbs
        let down_speed = if midge { cfg.midge_down_speed } else { cfg.speed_y };
        p.y += my * if my > 0.0 { down_speed } else { cfg.speed_y } * dt;
        p.move_x = mx;
        let half_w = if p.small { 34.0 } else { 64.0 * cfg.scale };
        // the whole screen is open while the camera waits at the laser bank
        if facing > 0.0 {
            let fwd = if held { cam + SCREEN_W - half_w } else { cam + SCREEN_W * cfg.forward_limit };
            p.x = p.x.clamp(cam + half_w, fwd.max(cam + half_w));
        } else {
            // flying right to left: the limits are mirrored
            let fwd = if held { cam + half_w } else { cam + SCREEN_W * (1.0 - cfg.forward_limit) };
            p.x = p.x.clamp(fwd.min(cam + SCREEN_W - half_w), cam + SCREEN_W - half_w);
        }
        if p.follow {
            p.y += Self::view_y(level, leg, p.x).0 - Self::view_y(level, leg, from_x).0;
        }
        let top = if p.small { 14.0 } else { 26.0 * cfg.scale };
        p.y = p.y.clamp(cy + HUD_H + top, cy + SCREEN_H - 10.0);
        // visual tilt eases in and out (nose down is positive, whichever way we face)
        let fwd_in = mx * p.face;
        let mut target = fwd_in.clamp(-1.0, 1.0) * cfg.tilt_deg;
        if diag {
            target = if inp.my > 0.0 { 45.0 } else { -45.0 };
        }
        // 45 degree dives: forward + down tips the nose down (the Midge a little less)
        if dive > 0.3 && fwd_in > 0.3 && my > 0.3 || p.follow && slope > 0.3 {
            target = if midge { cfg.midge_dive_deg } else { 60.0 };
        } else if p.follow && slope < -0.3 {
            target = if midge { -45.0 } else { -35.0 };
        }
        p.tilt += (target - p.tilt) * (dt * if target.abs() > 30.0 || p.tilt.abs() > 30.0 { 6.0 } else { 10.0 }).min(1.0);

        // fuel never stops falling (except with the Midge parked, engine idling, while the pilot is out)
        if !parked {
            p.fuel -= dt / cfg.fuel_tank_s;
        }
        if p.fuel < cfg.fuel_low {
            p.alarm_t -= dt;
            if p.alarm_t <= 0.0 {
                p.alarm_t = 1.0;
                self.sfx_queue.push(("fuel-low", 0.5));
            }
        }
        if p.fuel <= 0.0 && !self.god {
            p.fuel = 0.0;
            p.falling = true;
            p.fall_vy = 0.0;
            p.hoist = None;
            self.sfx_queue.push(("shield-down", 0.6));
            return;
        }
        if self.god && !self.real_fuel {
            p.fuel = p.fuel.max(0.3);
        }
        if self.real_fuel && i == 0 && (self.time * 2.0) as i32 != ((self.time - dt) * 2.0) as i32 {
            let (cx, cy, sec, gal) = (self.cam_x, self.cam_y, self.checkpoint, self.gallium);
            let p = &self.players[0];
            println!("FUEL t={:.1} fuel={:.3} sec={} gallium={} cam={:.0},{:.0} x={:.0},{:.0} hoist={} face={} turn={:.2} kills={}/{} score={} shield={:.2} wait={:.1}", self.time, p.fuel, sec + 1, gal, cx, cy, p.x, p.y, p.hoist.is_some(), p.face, p.turn_t, self.kills, self.seen, p.score, p.shield, p.shield_wait);
        }
        let p = &mut self.players[i];

        // ---- cannon / laser ----
        let tip = p.local(GUN_TIP, cfg.scale);
        p.laser_end = None;
        p.laser_bends.clear();
        // The laser uses no fuel, but after cfg.laser_overheat s of continuous fire it
        // overheats and the guns fall back to bullets for cfg.laser_cool s. Letting go
        // of fire before then resets it.
        if p.laser_hot > 0.0 {
            p.laser_hot -= dt;
            if p.laser_hot <= 0.0 {
                p.laser_hot = 0.0;
                if p.laser {
                    self.sfx_queue.push(("plasma-up", 0.5));
                }
            }
        }
        let laser_ok = p.laser && p.laser_hot <= 0.0;
        if !(inp.fire && laser_ok) {
            p.laser_hold = 0.0;
        }
        if inp.fire && laser_ok {
            p.laser_hold += dt;
            if p.laser_hold >= cfg.laser_overheat {
                p.laser_hold = 0.0;
                p.laser_hot = cfg.laser_cool;
                self.sfx_queue.push(("shield-down", 0.6));
                self.message = Some((format!("{}UP LASER OVERHEATED", i + 1), 1.5));
            }
        }
        let p = &mut self.players[i];
        if inp.fire && laser_ok && p.laser_hot <= 0.0 {
            // laser: instant beam along the ship's tilt (like the bullets) to the first
            // target or terrain. `s` is the distance along the beam.
            // (level 4: plus the angle picked in the briefing, and turning on solar panels)
            let a = (p.tilt + p.laser_adj).to_radians();
            let dir = vec2(a.dcos() * p.face, a.dsin());
            let (bends, end, hit) = self.trace_laser(level, tip, dir);
            for &(k, _) in &bends {
                self.panels[k].lit = 0.1;
            }
            let p = &mut self.players[i];
            if let Some(k) = hit {
                let e = &self.enemies[k];
                if p.laser_target == Some(e.id) {
                    p.laser_dwell += dt;
                } else {
                    p.laser_target = Some(e.id);
                    p.laser_dwell = 0.0;
                }
                let dwell = cfg.laser_dwell * if p.laser_green { cfg.green_laser_factor } else { 1.0 };
                if p.laser_dwell >= dwell || matches!(e.kind, Kind::Balloon | Kind::HotAir) {
                    p.laser_target = None;
                    self.hit_enemy(k, i, 1, level);
                }
            } else {
                p.laser_target = None;
            }
            let p = &mut self.players[i];
            p.laser_bends = bends.iter().map(|b| b.1).collect();
            p.laser_end = Some(end);
            p.laser_snd -= dt;
            if p.laser_snd <= 0.0 {
                p.laser_snd = 0.25;
                self.sfx_queue.push(("laser", 0.35));
            }
        } else if inp.fire && p.fire_cd <= 0.0 && p.turn_t <= 0.0 {
            let mine = self.bullets.iter().filter(|b| b.owner == i).count();
            if mine < cfg.max_bullets {
                let mut a = p.tilt.to_radians();
                let (mut from, mut speed) = (tip, cfg.bullet_speed);
                if midge {
                    // proton cannon: pull back fires up (25 degrees), push forward down (35); level,
                    // the bolt bends up to 5 degrees toward the nearest enemy ahead
                    // (in a dive or climb it fires where the nose points)
                    from = p.nose_gun();
                    speed = cfg.bullet_speed * 1.15;
                    let push = aim_push;
                    a = if p.follow || diag {
                        a
                    } else if push < -0.3 {
                        -cfg.proton_up_deg.to_radians()
                    } else if push > 0.3 {
                        cfg.proton_down_deg.to_radians()
                    } else {
                        let face = p.face;
                        let near = self
                            .enemies
                            .iter()
                            .filter(|e| !e.dead && (e.x - from.x) * face > 20.0 && (e.x - from.x).abs() < 700.0)
                            .min_by(|q, r| q.pos().distance(from).total_cmp(&r.pos().distance(from)));
                        match near {
                            Some(e) => (e.y - from.y).datan2((e.x - from.x).abs()).clamp(-5f32.to_radians(), 5f32.to_radians()),
                            None => 0.0,
                        }
                    };
                }
                let p = &mut self.players[i];
                self.bullets.push(Bullet { owner: i, x: from.x, y: from.y, vx: a.dcos() * speed * p.face, vy: a.dsin() * speed, dead: false, proton: midge });
                p.fire_cd = cfg.fire_interval;
                p.fuel -= cfg.fuel_per_shot; // every bullet and bomb burns a little fuel
                p.muzzle_t = 0.05;
                self.sfx_queue.push(("cannon", 0.3));
            }
        }

        // ---- bombs ----
        let p = &mut self.players[i];
        let mount_ready = p.reload_t >= cfg.reload_delay + cfg.reload_time;
        if inp.bomb && !midge && mount_ready && self.bombs.iter().filter(|b| b.owner == i).count() < cfg.bomb_max {
            let m = p.local(BOMB_MOUNT, cfg.scale);
            let v = mx.clamp(-1.0, 1.0);
            let theta = cfg.bomb_angle_stopped + (cfg.bomb_angle_forward - cfg.bomb_angle_stopped) * v.max(0.0)
                + (cfg.bomb_angle_backward - cfg.bomb_angle_stopped) * (-v).max(0.0)
                + gen_range(-cfg.bomb_jitter_angle, cfg.bomb_jitter_angle);
            let g = cfg.bomb_gravity * (1.0 + gen_range(-cfg.bomb_jitter_gravity, cfg.bomb_jitter_gravity));
            // landing point: march along the line at theta from vertical until it meets ground
            let (s, c) = theta.to_radians().dsin_cos();
            let mut d = 0.0;
            let mut land = vec2(m.x, level.ground_at(m.x, m.y));
            while d < 900.0 {
                let q = vec2(m.x + s * d, m.y + c * d);
                if q.y >= level.ground_at(q.x, q.y) {
                    land = q;
                    break;
                }
                d += 4.0;
            }
            let h = (land.y - m.y).max(10.0);
            let fall_t = (2.0 * h / g).sqrt();
            self.bombs.push(Bomb {
                owner: i,
                x0: m.x,
                y0: m.y,
                vx: (land.x - m.x) / fall_t,
                g,
                t: 0.0,
                fall_t,
                phase: gen_range(0.0, PI * 2.0),
                back: land.x < m.x,
                x: m.x,
                y: m.y,
                pitch: 0.0,
                dead: false,
            });
            p.reload_t = 0.0;
            p.fuel -= cfg.fuel_per_shot;
            self.sfx_queue.push(("bomb-drop", 0.5));
        }

        // ---- hoist (rescue pilots / lift supply caches) ----
        let p = &mut self.players[i];
        let belly = p.local(BELLY, cfg.scale);
        match p.hoist {
            Some((s, t)) if self.midge => {
                // the Midge sets down, the pilot climbs out, walks over, picks the load
                // up, carries it back and climbs in (the scroll waits)
                let site = &mut self.sites[s];
                let t = t + dt;
                // (looked for from a little higher up, unless that is in the roof)
                let from = if level.solid(p.x, p.y - 30.0) { p.y } else { p.y - 30.0 };
                let rest = level.ground_at(p.x, from) - 11.0;
                p.y += (rest - p.y) * (dt * 6.0).min(1.0);
                p.tilt *= 1.0 - (dt * 6.0).min(1.0);
                let x0 = p.x - 6.0 * p.face;
                let dist = (site.x - x0).abs();
                let (land, walk, grab) = (0.6, dist / WALK_SPEED, 0.5);
                let dir = (site.x - x0).signum();
                if t < land {
                    p.walker = None;
                } else if t < land + walk {
                    p.walker = Some((x0 + dir * (t - land) * WALK_SPEED, false));
                } else if t < land + walk + grab {
                    p.walker = Some((site.x, false));
                    if site.lift < 1.0 {
                        site.lift = 1.0;
                        self.sfx_queue.push(("door", 0.5));
                    }
                } else if t < land + 2.0 * walk + grab {
                    p.walker = Some((site.x - dir * (t - land - walk - grab) * WALK_SPEED, true));
                } else {
                    p.walker = None;
                    p.hoist = None;
                    site.done = true;
                    p.score += 1000;
                    self.hoist_reward(i, s, level);
                    return;
                }
                p.hoist = Some((s, t));
            }
            Some((s, t)) => {
                let site = &mut self.sites[s];
                let t = t + dt;
                site.lift = (t / cfg.hoist_time).min(1.0);
                if (belly.x - site.x).abs() > 40.0 || site.y - belly.y > cfg.hoist_height + 20.0 {
                    p.hoist = None; // flew away: cancel
                    site.lift = 0.0;
                } else if t >= cfg.hoist_time {
                    site.done = true;
                    p.hoist = None;
                    p.score += 1000;
                    self.hoist_reward(i, s, level);
                } else {
                    p.hoist = Some((s, t));
                }
            }
            None => {
                let two = self.players[1].joined && !self.players[1].out;
                let p = &mut self.players[i];
                let midge = self.midge;
                let ground = level.ground_at(p.x, p.y);
                let bases = &self.bases;
                let near = self.sites.iter().position(|site| {
                    (!site.two_only || two)
                        && site.owner.map_or(true, |o| o == i)
                        && !site.done
                        && !(site.kind == HoistKind::Base && bases[site.var].locked())
                        && if midge {
                            // low over flat ground near the load: set down and fetch it
                            (p.x - site.x).abs() < WALK_REACH && belly.y < site.y && site.y - belly.y < 120.0 && (ground - site.y).abs() < 14.0
                        } else {
                            (belly.x - site.x).abs() < 30.0 && belly.y < site.y && site.y - belly.y < cfg.hoist_height
                        }
                });
                // touch play: hovering in range for a moment lowers the hook by itself
                p.crane_dwell = if near.is_some() && inp.auto_crane { p.crane_dwell + dt } else { 0.0 };
                if let Some(k) = near {
                    if inp.crane || p.crane_dwell >= AUTO_CRANE_S {
                        p.hoist = Some((k, 0.0));
                        p.crane_dwell = 0.0;
                        self.sfx_queue.push(("door", 0.6));
                        self.sfx_queue.push(("winch", 0.6));
                    }
                }
            }
        }
    }

    /// What lifting / fetching site `s` gives player `i`.
    fn hoist_reward(&mut self, i: usize, s: usize, level: &Level) {
        let kind = self.sites[s].kind;
        let p = &mut self.players[i];
        match kind {
            HoistKind::Pilot => {
                p.lives += 1;
                self.earned += 1;
                self.message = Some(("PILOT RESCUED  +1 LIFE".into(), 2.0));
                self.sfx_queue.push(("extra-life", 0.8));
            }
            HoistKind::Cache => {
                p.fuel = 1.0;
                p.shield = 1.0;
                self.message = Some(("SUPPLIES  FUEL + SHIELD".into(), 2.0));
                self.sfx_queue.push(("fuel-up", 0.7));
                self.sfx_queue.push(("shield-on", 0.7));
            }
            HoistKind::Fuel => {
                p.fuel = 1.0;
                self.message = Some(("FUEL LIFTED  TANK FULL".into(), 2.0));
                self.sfx_queue.push(("fuel-up", 0.8));
            }
            HoistKind::Gallium => {
                p.score += 1500;
                self.gallium += 1;
                self.message = Some((format!("GALLIUM {}  OF {}", self.gallium, level.goal_gallium), 2.0));
                self.sfx_queue.push(("extra-life", 0.7));
            }
            HoistKind::Base => {
                // the gallium is down: the shield goes up, and the base fills the ships up
                p.score += 2500;
                for p in self.players.iter_mut().filter(|p| p.alive) {
                    p.fuel = 1.0;
                    p.shield = 1.0;
                }
                let k = self.sites[s].var;
                self.bases[k].up = 0.001;
                let n = self.bases.iter().filter(|b| b.up > 0.0).count();
                self.message = Some(if n == self.bases.len() {
                    ("ALL SHIELDS LINKED  THE LINE HOLDS".into(), 5.0)
                } else {
                    (format!("{} SHIELDED  {n} OF {}", self.bases[k].name, self.bases.len()), 3.0)
                });
                let (x, y) = (self.bases[k].x, self.bases[k].y);
                self.fx.flash(x, y, 320.0, 0.6, crate::hud::GALLIUM[0]);
                self.shots.clear();
                self.sfx_queue.push(("shield-on", 1.0));
                self.sfx_queue.push(("fuel-up", 0.7));
                self.sfx_queue.push(("extra-life", 0.8));
            }
            HoistKind::Shield => {
                p.shield = 1.0;
                p.shield_wait = gen_range(SHIELD_DROP_S.0, SHIELD_DROP_S.1);
                self.message = Some(("SHIELD UP".into(), 2.0));
                self.sfx_queue.push(("shield-on", 0.8));
            }
        }
    }

    /// True while enemy aircraft hold the captured base and the players are at it.
    fn base_fight(&self) -> bool {
        self.bases.iter().any(|b| b.wave > 0 && b.locked())
    }

    /// Enemy aircraft still to shoot down at the captured base (with the waves to come).
    pub fn aircraft_left(&self) -> usize {
        let Some(b) = self.bases.iter().find(|b| b.wave > 0 && b.locked()) else { return 0 };
        let more = self.two_active() as usize;
        let coming: usize = FORT_WAVES.iter().skip(b.wave).map(|w| w.0 + w.1 + more).sum();
        coming + self.enemies.iter().filter(|e| !e.dead && matches!(e.kind, Kind::Chopper | Kind::Fighter)).count()
    }

    /// Each player's score.
    pub fn scores(&self) -> Vec<(usize, i32)> {
        self.players.iter().filter(|p| p.joined).map(|p| (p.id, p.score)).collect()
    }

    /// Pilots on this level who were not rescued.
    pub fn pilots_left(&self) -> u32 {
        self.sites.iter().filter(|s| s.kind == HoistKind::Pilot && self.site_active(s)).count() as u32
    }

    /// Level 5: the bases' shields growing, and the fight for the captured one.
    fn update_bases(&mut self, dt: f32) {
        for b in self.bases.iter_mut().filter(|b| b.up > 0.0) {
            b.up += dt;
        }
        let cam = self.cam_x;
        let Some(k) = self.bases.iter().position(|b| b.captured && b.locked() && b.x > cam && b.x < cam + SCREEN_W) else { return };
        if !self.held || self.enemies.iter().any(|e| !e.dead && matches!(e.kind, Kind::Chopper | Kind::Fighter)) {
            return;
        }
        // the last wave is down: send the next, or the base is free
        let w = self.bases[k].wave;
        self.bases[k].wave += 1;
        let name = self.bases[k].name.clone();
        let Some(&(choppers, fighters)) = FORT_WAVES.get(w) else {
            self.message = Some((format!("{name} IS CLEAR  LOWER THE GALLIUM"), 4.0));
            self.sfx_queue.push(("checkpoint", 0.8));
            return;
        };
        if w == 0 {
            self.message = Some((format!("THE ENEMY HOLDS {name}  CLEAR THEM OUT"), 3.5));
        }
        for n in 0..choppers + fighters + self.two_active() as usize {
            let kind = if n < choppers || fighters == 0 { Kind::Chopper } else { Kind::Fighter };
            let id = self.new_id();
            let mut e = Enemy::new(id, kind, cam + SCREEN_W + 60.0 + n as f32 * 90.0, self.cam_y + 110.0 + (n % 3) as f32 * 75.0);
            if kind == Kind::Fighter {
                e.var = 2;
                e.ang = PI;
            }
            self.count_seen(kind);
            self.enemies.push(e);
        }
        self.sfx_queue.push(("fighter-pass", 0.6));
    }

    /// A player with no shield gets one dropped on flat ground ahead every 45-60 s
    /// (one each in a 2-player game). It goes away if it is left behind.
    fn shield_drops(&mut self, level: &Level, dt: f32) {
        let (cx, cy, face) = (self.cam_x, self.cam_y, self.facing);
        // dropped shields that scrolled out of sight are gone; the wait starts again
        for s in self.sites.iter_mut().filter(|s| s.kind == HoistKind::Shield && !s.done && s.lift == 0.0) {
            let behind = if face > 0.0 { s.x < cx - 60.0 } else { s.x > cx + SCREEN_W + 60.0 };
            if behind || s.y < cy - SCREEN_H || s.y > cy + 2.0 * SCREEN_H {
                s.done = true;
            }
        }
        for i in 0..2 {
            let p = &self.players[i];
            let waiting = self.sites.iter().any(|s| s.kind == HoistKind::Shield && !s.done && s.owner == Some(i));
            if !p.joined || p.out || !p.alive || p.shield > 0.01 || p.landed || waiting {
                continue;
            }
            let (px, py) = (p.x, p.y);
            let p = &mut self.players[i];
            p.shield_wait -= dt;
            if p.shield_wait > 0.0 {
                continue;
            }
            // flat, open ground on screen ahead of the ship
            let mut spot = None;
            for k in 0..40 {
                let x = px + face * (220.0 + k as f32 * 14.0) + if i == 1 { face * 40.0 } else { 0.0 };
                if x < cx + 30.0 || x > cx + SCREEN_W - 30.0 {
                    continue;
                }
                if level.solid(x, py) {
                    continue;
                }
                let g = level.ground_at(x, py);
                if g < cy + 60.0 || g > cy + SCREEN_H - 20.0 || g >= level.height() - 1.0 {
                    continue;
                }
                // a good wide flat patch (not the lip of a slope), clear of other loads
                let flat = (-6..=6).all(|k| (level.ground_at(x + k as f32 * 8.0, g - 12.0) - g).abs() < 2.5);
                let clear = !self.sites.iter().any(|s| !s.done && (s.x - x).abs() < 80.0);
                let room = !level.solid(x, g - 30.0) && !level.solid(x, g - 4.0);
                if flat && room && clear {
                    spot = Some((x, g));
                    break;
                }
            }
            match spot {
                Some((x, y)) => {
                    p.shield_wait = gen_range(SHIELD_DROP_S.0, SHIELD_DROP_S.1);
                    self.sites.push(Site { kind: HoistKind::Shield, x, y, done: false, lift: 0.0, var: 0, two_only: false, owner: Some(i) });
                    self.sfx_queue.push(("pickup", 0.5));
                }
                None => p.shield_wait = 1.0, // no ground in view: look again soon
            }
        }
    }

    // ---------------------------------------------------------- spawning

    fn spawn(&mut self, level: &Level) {
        let edge = self.cam_x + SCREEN_W + 64.0;
        for i in 0..level.things.len() {
            if self.spawned[i] {
                continue;
            }
            let t = &level.things[i];
            if level.tall {
                // tall maps: whatever comes into a margin round the view, from any side
                let (x, y) = (t.x(), t.y());
                if x < self.cam_x - 64.0 || x > edge || y < self.cam_y - 90.0 || y > self.cam_y + SCREEN_H + 90.0 {
                    continue;
                }
            } else if t.x() > edge {
                break; // things are sorted by column
            }
            self.spawned[i] = true;
            let (x, y) = (t.x(), t.y());
            let id = self.new_id();
            let on_ground = |k: Kind| {
                let mut e = Enemy::new(id, k, x, floor_under(level, t) - k.half().1);
                e.oy = e.y;
                e
            };
            let e = match t.ch {
                'F' => match fuel_variants(level)[i] {
                    Some(2) => None, // crane pickup: handled as a hoist site
                    v => {
                        let mut e = on_ground(Kind::Fuel);
                        e.var = v.unwrap_or(0);
                        Some(e)
                    }
                },
                'R' => Some(on_ground(Kind::Rocket)),
                'G' => Some(on_ground(Kind::Flak)),
                'D' => {
                    // B (bar antenna on a hut) where the base is busy, A (dish) elsewhere
                    let busy = level.things.iter().filter(|o| (o.col as i32 - t.col as i32).abs() <= 12 && "TVWGLFR".contains(o.ch)).count();
                    let mut e = on_ground(Kind::Radar);
                    e.var = if busy >= 4 { 1 } else { 0 };
                    Some(e)
                }
                'W' => Some(on_ground(Kind::Tower)),
                'L' => Some(on_ground(Kind::Pad)),
                'T' | 'V' => {
                    let k = if t.ch == 'T' { Kind::Tank } else { Kind::Truck };
                    let mut e = on_ground(k);
                    e.range = self.drive_range(level, x, y);
                    Some(e)
                }
                'C' => {
                    let mut e = Enemy::new(id, Kind::Turret, x, roof_over(level, t).max(TILE) + 10.0);
                    e.var = gen_range(0, 3);
                    e.aim = 2.2; // barrel pointing down and back
                    Some(e)
                }
                'K' => {
                    let mut e = Enemy::new(id, Kind::Rock, x, level.ceil_at(x, t.y()).max(TILE) + 11.0);
                    e.var = gen_range(0, 3);
                    Some(e)
                }
                'M' => {
                    let mut e = Enemy::new(id, Kind::Mine, x, y);
                    e.var = gen_range(0, 2);
                    Some(e)
                }
                'O' => Some(Enemy::new(id, Kind::Balloon, x, y)),
                'N' => {
                    // hangs curled up under the roof until a ship comes close
                    let mut e = Enemy::new(id, Kind::Spider, x, level.ceil_at(x, y).max(TILE) + 16.0);
                    e.oy = e.y;
                    Some(e)
                }
                'E' => {
                    // boulders come in sizes (header boulder_sizes); the exit shaft's big
                    // ones fill the tunnel, so they have to be shot
                    let size = level.boulder_sizes.iter().find(|b| b.0 == t.col).map_or(1.0, |b| b.1);
                    let mut e = Enemy::new(id, Kind::Boulder, x, level.ground_at(x, y) - 21.0 * size);
                    e.size = size;
                    e.oy = e.y;
                    Some(e)
                }
                'I' => {
                    // roof and floor emitters; the beam cycles on, warns, then goes off
                    let mut e = Enemy::new(id, Kind::Gate, x, y);
                    e.oy = level.ceil_at(x, y);
                    e.dist = level.ground_at(x, y);
                    e.t = (t.col % 5) as f32 * 0.6;
                    Some(e)
                }
                'q' => {
                    let mut e = Enemy::new(id, Kind::Crusher, x, y);
                    e.oy = level.ceil_at(x, y);
                    e.dist = level.ground_at(x, y);
                    e.t = (t.col % 4) as f32 * 0.7;
                    Some(e)
                }
                's' => Some(Enemy::new(id, Kind::Switch, x, y)),
                'w' => Some(Enemy::new(id, Kind::Web, x, y)),
                'v' => {
                    let mut e = Enemy::new(id, Kind::Cart, x, level.ground_at(x, y) - 12.0);
                    e.range = self.drive_range(level, x, y);
                    e.vx = 90.0;
                    Some(e)
                }
                'A' => {
                    let mut e = Enemy::new(id, Kind::HotAir, x, y);
                    e.var = (t.col * 7 + t.row) % 4; // envelope design
                    e.t = gen_range(0.0, 6.0);
                    Some(e)
                }
                'J' => {
                    let mut e = Enemy::new(id, Kind::Fighter, x, y);
                    if self.level_no >= 2 {
                        e.var = 2;
                    }
                    e.ang = PI; // heading left
                    self.sfx_queue.push(("fighter-pass", 0.5));
                    Some(e)
                }
                'H' => Some(Enemy::new(id, Kind::Chopper, x, y)),
                'S' | 'Q' | 'Y' | 'X' => {
                    self.spawn_swarm(level, i, false);
                    if self.two_active() {
                        self.spawn_swarm(level, i, true); // 2 players: a second swarm
                    }
                    None
                }
                'Z' => {
                    if self.bank_dead {
                        None
                    } else {
                        // the laser bank rides up and down in its slot, centred on the
                        // open height of the arena, facing out through the gap in the wall
                        let mut top = y;
                        while top > TILE && !level.solid(x, top - 2.0) {
                            top -= 2.0;
                        }
                        let mut bot = y;
                        while bot < level.height() && !level.solid(x, bot + 2.0) {
                            bot += 2.0;
                        }
                        let mut e = Enemy::new(id, Kind::Bank, x, (top + bot) / 2.0);
                        e.oy = e.y;
                        // swing: the open height less the bank's own height, halved
                        e.dist = ((bot - top) * 0.5 - 70.0).max(0.0); // dist: the swing
                        e.cd2 = 1.0;
                        Some(e)
                    }
                }
                _ => None,
            };
            if let Some(e) = e {
                // 2 players: twice the enemies. Each gets a twin a little way off.
                if self.two_active() {
                    if let Some(twin) = self.twin_of(&e, level) {
                        self.count_seen(twin.kind);
                        self.enemies.push(twin);
                    }
                }
                let mut e = e;
                e.src = i;
                self.count_seen(e.kind);
                self.enemies.push(e);
            }
        }
    }

    /// A copy of a freshly spawned enemy for the second player, placed where it fits.
    fn twin_of(&mut self, e: &Enemy, level: &Level) -> Option<Enemy> {
        let id = self.new_id();
        let mut t = Enemy::new(id, e.kind, e.x, e.y);
        t.var = e.var;
        t.ang = e.ang;
        t.aim = e.aim;
        t.range = e.range;
        match e.kind {
            Kind::Mine | Kind::Balloon | Kind::HotAir | Kind::Fighter | Kind::Chopper => {
                let dy = if e.y > 270.0 { -70.0 } else { 70.0 };
                t.x = e.x + 70.0;
                t.y = e.y + dy;
                t.ox = t.x;
                t.oy = t.y;
                let room = (-20..=20).step_by(10).all(|d| !level.solid(t.x + d as f32, t.y) && !level.solid(t.x, t.y + d as f32));
                (room && t.y > self.cam_y + HUD_H + 20.0).then_some(t)
            }
            Kind::Rocket | Kind::Flak | Kind::Tower | Kind::Tank | Kind::Truck => {
                for dx in [55.0, -55.0, 90.0, -90.0] {
                    let nx = e.x + dx;
                    let flat = (level.ground_at(nx, e.y) - level.ground_at(e.x, e.y)).abs() < 4.0 && level.slope_deg_at(nx, e.y).abs() < 12.0;
                    let free = self.enemies.iter().all(|o| o.dead || (o.x - nx).abs() > 40.0 || (o.y - e.y).abs() > 40.0);
                    if flat && free && level.col_at(nx).gtype == level.col_at(e.x).gtype {
                        t.x = nx;
                        t.ox = nx;
                        t.y = level.ground_at(nx, e.y) - e.kind.half().1;
                        t.oy = t.y;
                        return Some(t);
                    }
                }
                None
            }
            Kind::Turret => {
                for dx in [55.0, -55.0] {
                    let nx = e.x + dx;
                    if (level.ceil_at(nx, e.y) - level.ceil_at(e.x, e.y)).abs() < 3.0 && level.ceil_at(nx, e.y) > 0.0 {
                        t.x = nx;
                        t.ox = nx;
                        return Some(t);
                    }
                }
                None
            }
            _ => None, // fuel, radar, drone pads, rocks, the bank: just one
        }
    }

    /// Spawns the swarm that level thing `i` belongs to (all members at once).
    /// `copy`: the second swarm of a 2-player game (later, other colour, offset).
    fn spawn_swarm(&mut self, level: &Level, i: usize, copy: bool) {
        let Some(g) = self.swarm_of[i] else { return };
        let members: Vec<usize> = (0..level.things.len()).filter(|&j| self.swarm_of[j] == Some(g)).collect();
        let ch = level.things[i].ch;
        let kind = match ch {
            'Q' => Kind::Blade,
            'Y' => Kind::Cone,
            'X' => Kind::Panel,
            _ => Kind::Whirler,
        };
        let cx = members.iter().map(|&j| level.things[j].x()).sum::<f32>() / members.len() as f32;
        let mut cy = members.iter().map(|&j| level.things[j].y()).sum::<f32>() / members.len() as f32;
        let mut ut = 0.0;
        if copy {
            match kind {
                Kind::Whirler | Kind::Blade => cy += if cy < 270.0 { 90.0 } else { -90.0 },
                _ => {}
            }
            ut = match kind {
                Kind::Whirler => 0.0,
                Kind::Panel => -2.4,
                _ => -1.3,
            };
        }
        // cones dive towards the nearest player's height
        let py = self.nearest_player(cx, cy).map(|k| self.players[k].y).unwrap_or(270.0);
        let mut amp = (py - cy).clamp(-200.0, 200.0);
        if amp.abs() < 80.0 {
            amp = if cy < 270.0 { 120.0 } else { -120.0 };
        }
        let si = self.swarms.len();
        let n = members.len();
        self.swarms.push(Swarm { kind, cx: if copy && kind == Kind::Whirler { cx + 120.0 } else { cx }, cy, ut, unfurled: false, target: 0, n, amp });
        for (m, &j) in members.iter().enumerate() {
            self.spawned[j] = true;
            let th = &level.things[j];
            let id = self.new_id();
            let mut e = Enemy::new(id, kind, th.x(), th.y());
            e.ox = th.x() - cx;
            e.oy = th.y() - cy;
            e.group = si;
            e.member = m;
            e.flip = (g % 2 == 1) ^ copy; // colour row
            if kind != Kind::Whirler {
                e.x = self.cam_x + SCREEN_W + 200.0; // placed by the pattern
            }
            e.cd = gen_range(1.0, 3.0);
            self.count_seen(e.kind);
            self.enemies.push(e);
        }
        if !copy {
            self.sfx_queue.push(("swarm", 0.5));
        }
    }

    /// How far a tank/truck can drive from x: flat-ish ground, no cliffs or steep slopes.
    fn drive_range(&self, level: &Level, x: f32, y: f32) -> (f32, f32) {
        let ok = |xx: f32| level.slope_deg_at(xx, y).abs() <= self.cfg.tank_slope && level.col_at(xx).gtype != '█' && !level.block(xx, level.ground_at(xx, y) - 10.0);
        let mut a = x;
        while a > x - 260.0 && ok(a - 4.0) && (level.ground_at(a - 4.0, y) - level.ground_at(a, y)).abs() < 3.0 {
            a -= 4.0;
        }
        let mut b = x;
        while b < x + 260.0 && ok(b + 4.0) && (level.ground_at(b + 4.0, y) - level.ground_at(b, y)).abs() < 3.0 {
            b += 4.0;
        }
        (a + 20.0, (b - 20.0).max(a + 20.0))
    }

    // ---------------------------------------------------------- enemies

    fn update_swarms(&mut self, dt: f32) {
        let cfg = &self.cfg;
        let cam = self.cam_x;
        let players: Vec<(f32, f32, bool)> = self.players.iter().map(|p| (p.x, p.y, p.alive && !self.hidden[p.id])).collect();
        for s in &mut self.swarms {
            if s.kind != Kind::Whirler {
                s.ut += dt; // the new kinds fly a fixed pattern (see swarm_pos)
                continue;
            }
            if !s.unfurled {
                s.cx -= cfg.wh_enter_speed * dt;
                let near = players.iter().any(|&(x, y, a)| a && ((x - s.cx).powi(2) + (y - s.cy).powi(2)).sqrt() < 300.0);
                if s.cx - cam < cfg.wh_unfurl_frac * SCREEN_W || near {
                    s.unfurled = true;
                    // target the nearest player
                    let mut bd = f32::MAX;
                    for (k, &(x, y, a)) in players.iter().enumerate() {
                        let d = (x - s.cx).powi(2) + (y - s.cy).powi(2);
                        if a && d < bd {
                            bd = d;
                            s.target = k;
                        }
                    }
                }
            } else {
                s.ut += dt;
                s.cx -= cfg.wh_enter_speed * 0.35 * dt;
                // a hidden player can't be followed
                if players[s.target].2 {
                    let ty = players[s.target].1;
                    s.cy += (ty - s.cy).clamp(-cfg.wh_drift * dt, cfg.wh_drift * dt);
                }
            }
        }
    }

    fn update_enemies(&mut self, level: &Level, dt: f32) {
        let cfg = self.cfg.clone();
        let cam = self.cam_x;
        let cy = self.cam_y;
        let cam_y = self.cam_y;
        let fight = self.base_fight();
        let flak_off: Vec<(f32, f32)> = self.radar_off.clone();
        let time = self.time;
        let mut new_shots: Vec<Shot> = Vec::new();
        let mut new_enemies: Vec<Enemy> = Vec::new();
        let mut kills: Vec<usize> = Vec::new();
        let mut sounds: Vec<(&'static str, f32)> = Vec::new();
        let mut lasers: Vec<(Vec2, Vec2, f32)> = Vec::new();
        let mut telegraphs: Vec<Vec2> = Vec::new();
        let nearest: Vec<Option<usize>> = self.enemies.iter().map(|e| self.nearest_player(e.x, e.y)).collect();
        let pl: Vec<(f32, f32, bool)> = self.players.iter().map(|p| (p.x, p.y, p.alive && !p.falling && !self.hidden[p.id])).collect();
        let mut next_id = self.next_id;
        let l2 = self.level_no >= 2;
        // things standing on the land (fuel tanks, tanks, towers...): flyers keep clear of
        // them as they do of the land itself
        let obstacles: Vec<Obstacle> = self.enemies.iter().filter(|e| !e.dead && e.kind.on_ground() && !(e.kind == Kind::Rocket && e.state != 0)).map(Obstacle::of).collect();

        for (k, e) in self.enemies.iter_mut().enumerate() {
            if e.dead {
                continue;
            }
            e.t += dt;
            e.cd -= dt;
            e.fire_t -= dt;
            e.retarget -= dt;
            if e.retarget <= 0.0 {
                e.retarget = cfg.retarget_s;
                if let Some(n) = nearest[k] {
                    e.target = n;
                }
            }
            // lost sight of its target in a cloud: switch to one it can see
            if !pl[e.target].2 {
                if let Some(n) = nearest[k] {
                    e.target = n;
                }
            }
            let (px, py, palive) = pl[e.target];
            let dx = px - e.x;
            let dy = py - e.y;
            let on_screen = e.x < cam + SCREEN_W + 20.0 && e.x > cam - 20.0;
            // helper: aimed shot at the player's current position (no lead)
            let aimed = |x: f32, y: f32, speed: f32, kind: ShotKind| {
                let d = vec2(px - x, py - y).normalize_or_zero() * speed;
                Shot { kind, x, y, vx: d.x, vy: d.y, accel: 0.0, t: 0.0, dead: false, hit_mask: [false; 2] }
            };
            match e.kind {
                Kind::Fuel | Kind::Radar => {}
                // level 3's mine hazards move in update_mine
                Kind::Spider | Kind::Boulder | Kind::Gate | Kind::Crusher | Kind::Switch | Kind::Web | Kind::Cart => {}
                Kind::Rocket => {
                    if e.state == 0 {
                        let ahead = e.x - px;
                        if palive && ahead < cfg.rocket_trigger && ahead > -40.0 {
                            e.state = 1;
                            e.vy = -cfg.rocket_speed;
                            sounds.push(("rocket-launch", 0.5));
                        }
                    } else {
                        e.vy -= cfg.rocket_accel * dt;
                        e.y += e.vy * dt;
                        if e.y < -60.0 || (level.ceil_at(e.x, e.y) > 0.0 && e.y - 11.0 <= level.ceil_at(e.x, e.y)) {
                            kills.push(k);
                        }
                    }
                }
                Kind::Tank | Kind::Truck => {
                    let is_tank = e.kind == Kind::Tank;
                    e.flip = dx > 0.0; // face the player
                    let slope = level.slope_deg_at(e.x, e.y);
                    // effective barrel elevations given the ground tilt
                    let tilt = if e.flip { slope } else { -slope };
                    let elevs: Vec<f32> = if is_tank { cfg.tank_elev.clone() } else { vec![cfg.truck_elev] };
                    let a = (-(dy)).datan2(dx.abs()).to_degrees(); // angle up to the player
                    let mut best = 0;
                    for (i, el) in elevs.iter().enumerate() {
                        if (a - (el + tilt)).abs() < (a - (elevs[best] + tilt)).abs() {
                            best = i;
                        }
                    }
                    e.elev = best;
                    let eff = elevs[best] + tilt;
                    let diff = a - eff;
                    let in_range = dx.abs() < 650.0 && dy < 0.0 && palive && on_screen;
                    if in_range && diff.abs() < cfg.tank_tol && e.cd <= 0.0 {
                        let dir = vec2(if e.flip { 1.0 } else { -1.0 } * eff.to_radians().dcos(), -eff.to_radians().dsin());
                        let tip = vec2(e.x, e.y - 8.0) + dir * 22.0;
                        if is_tank {
                            new_shots.push(Shot { kind: ShotKind::Shell, x: tip.x, y: tip.y, vx: dir.x * cfg.e_shell_speed * 0.55, vy: dir.y * cfg.e_shell_speed * 0.55, accel: 0.0, t: 0.0, dead: false, hit_mask: [false; 2] });
                            e.cd = cfg.tank_cooldown;
                            e.fire_t = 0.15;
                            sounds.push(("tank-cannon", 0.5));
                        } else {
                            e.n = cfg.truck_salvo;
                            e.cd2 = 0.0;
                            e.aim = eff;
                            e.cd = cfg.truck_cooldown;
                        }
                    } else if in_range {
                        // drive to get the angle right: steeper than the barrel -> back off
                        let toward = dx.signum();
                        let dir = if diff > 0.0 { -toward } else { toward };
                        let sp = if is_tank { cfg.tank_speed } else { cfg.truck_speed };
                        let nx = (e.x + dir * sp * dt).clamp(e.range.0, e.range.1);
                        e.dist += (nx - e.x).abs();
                        e.x = nx;
                    }
                    // truck salvo
                    if e.n > 0 {
                        e.cd2 -= dt;
                        if e.cd2 <= 0.0 {
                            e.n -= 1;
                            e.cd2 = cfg.truck_gap;
                            let dir = vec2(if e.flip { 1.0 } else { -1.0 } * e.aim.to_radians().dcos(), -e.aim.to_radians().dsin());
                            let tip = vec2(e.x, e.y - 10.0) + dir * 20.0;
                            new_shots.push(Shot { kind: ShotKind::Rocket, x: tip.x, y: tip.y, vx: dir.x * cfg.e_rocket_speed, vy: dir.y * cfg.e_rocket_speed, accel: cfg.e_rocket_accel, t: 0.0, dead: false, hit_mask: [false; 2] });
                            sounds.push(("rocket-launch", 0.4));
                        }
                    }
                    e.y = level.ground_at(e.x, e.y) - e.kind.half().1;
                    e.ang = -slope.to_radians();
                }
                Kind::Tower => {
                    // angle from pointing left (0) through up (90) to right (180)
                    let want = (-(dy)).datan2(-dx).to_degrees();
                    let want = if want < 0.0 { if dx < 0.0 { 0.0 } else { 180.0 } } else { want };
                    let step = cfg.tower_turn * dt;
                    e.aim += (want - e.aim).clamp(-step, step);
                    let dist = (dx * dx + dy * dy).sqrt();
                    if e.n > 0 {
                        e.cd2 -= dt;
                        if e.cd2 <= 0.0 {
                            e.n -= 1;
                            e.cd2 = 0.12;
                            e.fire_t = 0.1;
                            let a = e.aim.to_radians();
                            let tip = vec2(e.x - a.dcos() * 16.0, e.y - 18.0 - a.dsin() * 12.0);
                            new_shots.push(aimed(tip.x, tip.y, cfg.e_bullet_speed * 0.5, ShotKind::Bullet));
                            sounds.push(("enemy-shot", 0.35));
                        }
                    } else if palive && on_screen && e.cd <= 0.0 && dist < cfg.tower_range && (want - e.aim).abs() < 10.0 && line_of_sight(level, vec2(e.x, e.y - 20.0), vec2(px, py)) {
                        e.n = cfg.tower_burst;
                        e.cd = cfg.tower_cooldown;
                    }
                }
                Kind::Flak => {
                    let disabled = flak_off.iter().any(|r| (r.0 - e.x).abs() < cfg.radar_range && r.1 > time);
                    if palive && on_screen && !disabled && e.cd <= 0.0 && dy < -40.0 && dx.abs() < 700.0 {
                        e.cd = cfg.flak_cooldown;
                        e.fire_t = 0.12;
                        let mut s = aimed(e.x, e.y - 14.0, cfg.e_shell_speed * 0.6, ShotKind::Flak { burst_y: py });
                        s.vx += 0.0;
                        new_shots.push(s);
                        sounds.push(("tank-cannon", 0.3));
                    }
                }
                Kind::Pad => {
                    let ahead = e.x - px;
                    if palive && e.n < cfg.drone_launches && e.cd <= 0.0 && ahead < cfg.drone_trigger && ahead > -100.0 {
                        e.n += 1;
                        e.cd = 1.5;
                        next_id += 1;
                        let mut d = Enemy::new(next_id, Kind::Drone, e.x, e.y - 14.0);
                        d.target = e.target;
                        new_enemies.push(d);
                        sounds.push(("rocket-launch", 0.3));
                    }
                }
                Kind::Drone => {
                    // clear of the rock at (x, y): the drone's body plus a little room above and below
                    let clear = |x: f32, y: f32| !level.solid(x, y) && !level.solid(x, y - 12.0) && !level.solid(x, y + 12.0);
                    if e.state == 0 {
                        e.y -= cfg.drone_climb * dt;
                        // level off at the player's height, under the HUD, or before it hits a roof
                        if (e.y - py).abs() < cfg.drone_tol || e.y < py || e.y < cy + HUD_H + 20.0 || level.solid(e.x, e.y - 18.0) {
                            e.state = 1;
                            e.vx = if dx < 0.0 { -cfg.drone_speed } else { cfg.drone_speed };
                            e.flip = dx > 0.0;
                            e.vy = 0.0;
                        }
                    } else {
                        // looks ahead and steers round the land: up or down to the nearest
                        // clear height, or turns back if the way is shut; otherwise it drifts
                        // towards the player's height
                        let dir = e.vx.signum();
                        let look = e.x + dir * 70.0;
                        let mut want = (py - e.y).clamp(-1.0, 1.0) * cfg.drone_climb * 0.35;
                        if !clear(look, e.y) || !clear(e.x + dir * 30.0, e.y) {
                            let mut found = None;
                            for step in 1..=24 {
                                let off = step as f32 * 8.0;
                                if clear(look, e.y - off) && clear(e.x + dir * 30.0, e.y - off * 0.5) {
                                    found = Some(-off);
                                    break;
                                }
                                if clear(look, e.y + off) && clear(e.x + dir * 30.0, e.y + off * 0.5) {
                                    found = Some(off);
                                    break;
                                }
                            }
                            match found {
                                Some(off) => want = off.signum() * cfg.drone_climb,
                                None => {
                                    e.vx = -e.vx;
                                    e.flip = !e.flip;
                                    want = 0.0;
                                }
                            }
                        } else if want > 0.0 && !clear(e.x, e.y + 20.0) || want < 0.0 && !clear(e.x, e.y - 20.0) {
                            want = 0.0; // don't drift into the floor or roof
                        }
                        e.vy += (want - e.vy) * (dt * 6.0).min(1.0);
                        e.x += e.vx * dt;
                        e.y += e.vy * dt;
                    }
                    if level.solid(e.x, e.y) && e.state == 1 {
                        kills.push(k);
                    }
                }
                Kind::Fighter if l2 => {
                    // Level 2 fighters wander about the screen and stay until shot down.
                    // Every 3-8 s the nose glows (state 11) for cfg.l2_fighter_warn s, then
                    // they fire one aimed shot. ox/oy = the spot they're heading for
                    // (ox is screen-relative, so they keep up with the scroll).
                    if e.state < 10 {
                        e.state = 10;
                        e.cd = gen_range(cfg.l2_fighter_fire.0, cfg.l2_fighter_fire.1);
                        e.retarget = 0.0;
                        e.cd2 = 0.0;
                    }
                    e.cd2 -= dt;
                    let pick = |e: &mut Enemy| {
                        for _ in 0..12 {
                            let rx = gen_range(0.35, 0.92) * SCREEN_W;
                            let wx = cam + rx;
                            let top = level.ceil_at(wx, cam_y + SCREEN_H * 0.5).max(cam_y + HUD_H) + 45.0;
                            let bot = level.ground_at(wx, cam_y + SCREEN_H * 0.5) - 55.0;
                            if bot > top {
                                e.ox = rx;
                                e.oy = gen_range(top, bot);
                                return;
                            }
                        }
                    };
                    if e.cd2 <= 0.0 {
                        e.cd2 = gen_range(1.2, 2.8);
                        pick(e);
                    }
                    let tx = cam + e.ox;
                    let d = vec2(tx - e.x, e.oy - e.y);
                    let sp = cfg.fighter_speed * cfg.l2_fighter_speed;
                    let (from_x, from_y) = (e.x, e.y);
                    // turn towards the target point; keep the nose pointing left-ish
                    let want = d.y.datan2(d.x);
                    let mut diff = want - e.ang;
                    while diff > PI {
                        diff -= 2.0 * PI;
                    }
                    while diff < -PI {
                        diff += 2.0 * PI;
                    }
                    if d.length() > 12.0 {
                        e.ang += diff.clamp(-3.0 * dt, 3.0 * dt);
                        let v = vec2(e.ang.dcos(), e.ang.dsin()) * sp * (d.length() / 120.0).min(1.0);
                        let (nx, ny) = (e.x + v.x * dt + 0.0, e.y + v.y * dt);
                        if level.solid(nx, ny) || level.solid(nx - 24.0, ny) || level.solid(nx + 24.0, ny) {
                            e.cd2 = 0.0; // heading into the land: pick somewhere else
                        } else {
                            e.x = nx;
                            e.y = ny;
                        }
                    }
                    // never drift off the left of the screen
                    e.x = e.x.max(cam + 40.0);
                    // the scroll can carry it into a hill or a tank: rise (or dip) clear of it
                    e.lift = 0.0;
                    e.y = steer_clear(level, &obstacles, e, from_x, from_y, e.y, cam_y, dt);
                    if e.cd <= cfg.l2_fighter_warn && e.state == 10 {
                        e.state = 11; // nose glows: about to fire
                    }
                    if e.cd <= 0.0 {
                        e.state = 10;
                        e.cd = gen_range(cfg.l2_fighter_fire.0, cfg.l2_fighter_fire.1);
                        if palive {
                            let face = if e.ang.dcos() < 0.0 { -1.0 } else { 1.0 };
                            new_shots.push(aimed(e.x + face * 33.0, e.y, cfg.e_bullet_speed * 0.5, ShotKind::Bullet));
                            sounds.push(("enemy-shot", 0.45));
                        }
                    }
                }
                Kind::Fighter => {
                    // heading `ang`: PI = flying left
                    if e.state == 0 {
                        let want = (dy).datan2(dx);
                        let mut diff = want - e.ang;
                        while diff > PI {
                            diff -= 2.0 * PI;
                        }
                        while diff < -PI {
                            diff += 2.0 * PI;
                        }
                        let step = cfg.fighter_turn.to_radians() * dt;
                        if palive && dx < 0.0 {
                            e.ang += diff.clamp(-step, step);
                        }
                        let dist = (dx * dx + dy * dy).sqrt();
                        if palive && dx < 0.0 && dist < cfg.fighter_range.1 && dist > cfg.fighter_range.0 * 0.5 && e.n == 0 {
                            e.n = cfg.fighter_burst;
                            e.cd2 = 0.0;
                        }
                        if e.n > 0 {
                            e.cd2 -= dt;
                            if e.cd2 <= 0.0 {
                                e.n -= 1;
                                e.cd2 = cfg.fighter_gap;
                                new_shots.push(aimed(e.x - 20.0, e.y + 2.0, cfg.e_bullet_speed * 0.5, ShotKind::Bullet));
                                sounds.push(("enemy-shot", 0.35));
                                if e.n == 0 {
                                    e.state = 1; // pull past the player and leave left
                                    e.aim = if dy > 0.0 { -1.0 } else { 1.0 };
                                }
                            }
                        }
                        if dx > -60.0 && e.state == 0 && dist < 160.0 {
                            e.state = 1;
                            e.aim = if dy > 0.0 { -1.0 } else { 1.0 };
                        }
                    } else {
                        let want = PI - e.aim * 0.45;
                        let step = cfg.fighter_turn.to_radians() * 1.5 * dt;
                        let mut diff = want - e.ang;
                        while diff > PI {
                            diff -= 2.0 * PI;
                        }
                        while diff < -PI {
                            diff += 2.0 * PI;
                        }
                        e.ang += diff.clamp(-step, step);
                    }
                    let sp = cfg.fighter_speed * if e.state == 1 { 1.3 } else { 1.0 };
                    // look ahead along the heading: turn hard away from land in the way
                    // (up over a hill, down under a cave roof)
                    let probe = |d: f32, a: f32| level.solid(e.x + a.dcos() * d, e.y + a.dsin() * d);
                    if probe(70.0, e.ang) || probe(40.0, e.ang) {
                        let hard = 6.0 * dt;
                        let lr = if e.ang.dcos() < 0.0 { -1.0 } else { 1.0 }; // flying left: up = turn +
                        let up = e.ang - lr * 0.7;
                        let down = e.ang + lr * 0.7;
                        if !probe(70.0, up) && (up.dsin() < 0.0 || probe(70.0, down)) {
                            e.ang -= lr * hard;
                        } else if !probe(70.0, down) {
                            e.ang += lr * hard;
                        } else {
                            e.ang -= lr * hard;
                        }
                    }
                    let nx = e.x + e.ang.dcos() * sp * dt;
                    let ny = e.y + e.ang.dsin() * sp * dt;
                    // never into the land: slide along it instead
                    let (top, bot) = open_band(level, &obstacles, nx, e.y, 12.0, Kind::Fighter.half(), cam_y);
                    let hh = Kind::Fighter.half().1 + 3.0;
                    e.x = nx;
                    e.y = if bot - top > 2.0 * hh + 4.0 { ny.clamp(top + hh, bot - hh) } else { ny };
                    if level.solid(e.x, e.y) {
                        kills.push(k); // flew into a wall it couldn't get round
                    }
                }
                Kind::Chopper => {
                    // hover ahead of the player, bob, match height slowly, fire straight back
                    if e.state == 0 {
                        let hold_x = (px + cfg.chop_hold).min(cam + SCREEN_W - 50.0);
                        e.x += (hold_x - e.x).clamp(-260.0 * dt, 260.0 * dt);
                        e.oy += (py - e.oy).clamp(-cfg.chop_follow * dt, cfg.chop_follow * dt);
                        let gy = level.ground_at(e.x, e.y) - 30.0;
                        let cy = level.ceil_at(e.x, e.y).max(cam_y + HUD_H) + 20.0;
                        e.oy = e.oy.clamp(cy, gy);
                        e.y = e.oy + (e.t * 2.0).dsin() * cfg.chop_bob * 0.5;
                        if e.cd <= 0.0 && palive && on_screen {
                            e.cd = cfg.chop_fire;
                            new_shots.push(Shot { kind: ShotKind::Bullet, x: e.x - 30.0, y: e.y + 4.0, vx: -cfg.e_bullet_speed * 0.5, vy: 0.0, accel: 0.0, t: 0.0, dead: false, hit_mask: [false; 2] });
                            sounds.push(("enemy-shot", 0.35));
                        }
                        if e.t > cfg.chop_stay && !fight {
                            e.state = 1;
                        }
                    } else {
                        e.x += 200.0 * dt;
                        e.y -= 120.0 * dt;
                        if e.y < -40.0 {
                            e.dead = true;
                        }
                    }
                }
                Kind::Whirler | Kind::Blade | Kind::Cone => {} // moved by their swarm below
                Kind::Panel => {
                    // twin-panel fighters take the odd potshot
                    if palive && e.cd <= 0.0 && e.x > cam + 40.0 && e.x < cam + SCREEN_W - 20.0 && dx < 0.0 {
                        e.cd = gen_range(2.2, 3.6);
                        new_shots.push(aimed(e.x - 12.0, e.y, cfg.e_bullet_speed * 0.4, ShotKind::Bullet));
                        sounds.push(("enemy-shot", 0.3));
                    }
                }
                Kind::Bank => {
                    // idle, then the mouths glow, then three beams fire to the right
                    // (it is drawn facing right: its core, the weak spot, is on the left)
                    if !on_screen {
                        continue;
                    }
                    e.cd2 -= dt;
                    // slow up-and-down ride (it holds a little slower while firing)
                    let speed = if e.state == 2 { 0.35 } else { 0.8 };
                    e.fire_t += dt * speed; // fire_t: where it is in its ride
                    e.y = e.oy + e.dist * e.fire_t.dsin();
                    let mouths = [e.y - 22.0, e.y - 2.0, e.y + 18.0];
                    let mx = e.x + 84.0;
                    match e.state {
                        0 => {
                            if e.cd2 <= 0.0 {
                                e.state = 1;
                                e.cd2 = cfg.bank_telegraph;
                            }
                        }
                        1 => {
                            for &y in &mouths {
                                telegraphs.push(vec2(mx, y));
                            }
                            if e.cd2 <= 0.0 {
                                e.state = 2;
                                e.cd2 = cfg.bank_on;
                                sounds.push(("enemy-laser", 0.6));
                            }
                        }
                        _ => {
                            for &y in &mouths {
                                let mut l = 0.0;
                                while l < 900.0 && !level.solid(mx + l, y) {
                                    l += 4.0;
                                }
                                // alpha < 0: drawn with the bank's own beam art
                                lasers.push((vec2(mx, y), vec2(mx + l, y), -1.0));
                            }
                            if e.cd2 <= 0.0 {
                                e.state = 0;
                                e.cd2 = cfg.bank_idle;
                            }
                        }
                    }
                }
                Kind::HotAir => {
                    if e.state == 9 {
                        // shot down: falls, tumbling, and flattens whatever it lands on
                        e.vy += 320.0 * dt;
                        e.y += e.vy * dt;
                        e.ang += dt * 2.0;
                        if level.solid(e.x, e.y + 26.0) {
                            e.state = 10;
                        }
                    } else {
                        // slow drift up and down, a little sway
                        e.y = e.oy + (e.t * 0.55).dsin() * 34.0;
                        e.x = e.ox + (e.t * 0.35).dsin() * 10.0;
                    }
                }
                Kind::Balloon => {
                    e.y = e.oy + (e.t * 2.0 * PI / cfg.balloon_period).dsin() * cfg.balloon_bob;
                    e.x = e.ox + (e.t * 1.3).dsin() * 4.0;
                }
                Kind::Mine => {
                    if palive {
                        let d = vec2(dx, dy).normalize_or_zero() * cfg.mine_drift * dt;
                        if !level.solid(e.x + d.x * 4.0, e.y + d.y * 4.0) {
                            e.x += d.x;
                            e.y += d.y;
                        }
                    }
                }
                Kind::Rock => {
                    if e.state == 0 {
                        if pl.iter().any(|&(x, y, a)| a && y > e.y && x + cfg.rocks_trigger >= e.x - 30.0 && x < e.x + 40.0) {
                            e.state = 1;
                        }
                    } else {
                        e.vy += cfg.rocks_gravity * dt;
                        e.y += e.vy * dt;
                        if e.y + 8.0 >= level.ground_at(e.x, e.y) {
                            kills.push(k);
                        }
                    }
                }
                Kind::Turret => {
                    // 0 idle, 1 telegraph (glow), 2 laser on
                    let ang = (-(dy)).datan2(dx).to_degrees().rem_euclid(360.0);
                    let gun = turret_gun_len(e.var);
                    let mount = vec2(e.x, e.y + 1.0);
                    if e.state == 0 && palive {
                        // the barrel follows the player inside its downward arc
                        let want = dy.datan2(dx).clamp(0.35, PI - 0.35);
                        let step = 2.5 * dt;
                        e.aim += (want - e.aim).clamp(-step, step);
                    }
                    match e.state {
                        0 => {
                            let in_arc = ang >= cfg.turret_arc.0 && ang <= cfg.turret_arc.1;
                            if palive && on_screen && e.cd <= 0.0 && in_arc && dy.abs() + dx.abs() < 700.0 {
                                e.state = 1;
                                e.cd2 = cfg.turret_telegraph;
                                e.aim = dy.datan2(dx).clamp(0.35, PI - 0.35); // locked now
                            }
                        }
                        1 => {
                            telegraphs.push(mount + vec2(e.aim.dcos(), e.aim.dsin()) * gun);
                            e.cd2 -= dt;
                            if e.cd2 <= 0.0 {
                                e.state = 2;
                                e.cd2 = cfg.turret_on;
                                sounds.push(("enemy-laser", 0.5));
                            }
                        }
                        _ => {
                            let dir = vec2(e.aim.dcos(), e.aim.dsin());
                            let from = mount + dir * gun;
                            let mut l = 0.0;
                            while l < 900.0 && !level.solid(from.x + dir.x * l, from.y + dir.y * l) {
                                l += 4.0;
                            }
                            lasers.push((from, from + dir * l, (e.cd2 / cfg.turret_on).clamp(0.0, 1.0)));
                            e.cd2 -= dt;
                            if e.cd2 <= 0.0 {
                                e.state = 0;
                                e.cd = cfg.turret_cooldown;
                            }
                        }
                    }
                }
            }
        }
        // the new whirler kinds fly their swarm's pattern (screen space, set each frame),
        // bent round the land
        for e in self.enemies.iter_mut().filter(|e| matches!(e.kind, Kind::Blade | Kind::Cone | Kind::Panel) && !e.dead) {
            let s = &self.swarms[e.group];
            match swarm_pos(s, e.member) {
                Some(p) => {
                    let (from_x, from_y) = (e.x, e.y);
                    e.x = cam + p.x;
                    let want = p.y.clamp(HUD_H + 14.0, SCREEN_H - 14.0);
                    let was_waiting = from_x >= cam + SCREEN_W + 150.0;
                    e.y = steer_clear(level, &obstacles, e, from_x, if was_waiting { want } else { from_y }, want, cam_y, dt);
                    let gone = match e.kind {
                        Kind::Blade => s.ut > 8.5,
                        _ => s.ut > 2.0 && p.x < -50.0,
                    };
                    if gone {
                        e.dead = true;
                    }
                }
                None => {
                    e.x = cam + SCREEN_W + 200.0; // still waiting off screen
                }
            }
        }
        // whirlers follow their swarm, bent round the land
        for e in self.enemies.iter_mut().filter(|e| e.kind == Kind::Whirler && !e.dead) {
            let s = &self.swarms[e.group];
            let (from_x, from_y) = (e.x, e.y);
            let want = if !s.unfurled {
                e.x = s.cx + e.ox;
                s.cy + e.oy
            } else {
                let a = e.member as f32 * cfg.wh_phase_step + cfg.wh_omega * s.ut;
                let r = cfg.wh_r0 + cfg.wh_growth * s.ut + e.member as f32 * 6.0;
                e.x = s.cx + a.dcos() * r;
                s.cy + a.dsin() * r * 0.8
            };
            e.y = steer_clear(level, &obstacles, e, from_x, from_y, want, cam_y, dt);
            if s.unfurled {
                if s.ut > 10.0 {
                    e.dead = true;
                }
            }
        }
        self.next_id = next_id;
        self.shots.extend(new_shots);
        self.enemies.extend(new_enemies);
        self.sfx_queue.extend(sounds);
        self.lasers = lasers;
        self.telegraphs = telegraphs;
        for k in kills {
            if !self.enemies[k].dead {
                self.kill_enemy(k, None, level);
            }
        }
    }

    /// The laser bank's death throes, the gate opening, and the scroll starting again.
    fn update_bank(&mut self, level: &Level, dt: f32) {
        self.bank_flash -= dt;
        if !self.bank_dead {
            return;
        }
        if self.bank_boom > 0.0 {
            self.bank_boom -= dt;
            if let Some(w) = self.bank_wreck {
                if gen_range(0.0, 1.0) < 0.35 {
                    let (x, y) = (w.x + gen_range(-50.0, 50.0), w.y + gen_range(-40.0, 40.0));
                    self.fx.explode(x, y, gen_range(0.8, 1.8));
                    self.sfx_queue.push(("explode-big", 0.5));
                }
            }
            if self.bank_boom <= 0.0 {
                self.message = Some(("LASER DOWN  FLY OUT THROUGH THE GAP".into(), 2.5));
                self.sfx_queue.push(("door", 0.8));
            }
            return;
        }
        if self.gate_t < 1.0 {
            self.gate_t = (self.gate_t + dt / 1.5).min(1.0);
            if self.gate_t > 0.6 {
                level.gate_open.set(true);
            }
        }
    }

    /// Teammates: they fly in from the right after the bank, turn round and fly with
    /// the players (keeping clear of the hills) until the airbase.
    /// Level 2 air: falling hot air balloons, thunderclouds and radio messages.
    fn update_air(&mut self, level: &Level, dt: f32) {
        let cam = self.cam_x;
        // shot-down hot air balloons crush whatever they fall on
        for k in 0..self.enemies.len() {
            let (kind, state, x, y, by) = {
                let e = &self.enemies[k];
                (e.kind, e.state, e.x, e.y, e.target)
            };
            if kind != Kind::HotAir || self.enemies[k].dead || state < 9 {
                continue;
            }
            let owner = if by < 2 { Some(by) } else { None };
            for j in 0..self.enemies.len() {
                let o = &self.enemies[j];
                if j != k && !o.dead && o.kind != Kind::Bank && o.contains(vec2(x, y + 24.0), 14.0) {
                    self.kill_enemy(j, owner, level);
                }
            }
            if state == 10 {
                self.enemies[k].state = 11;
                self.kill_enemy(k, owner, level);
                self.fx.explode(x, y + 10.0, 1.3);
            }
        }
        // thunderclouds: an updraft below them, jolts inside, and lightning
        let mut struck = Vec::new();
        for st in &mut self.storms {
            if st.x < cam - 500.0 || st.x > cam + SCREEN_W + 500.0 {
                continue;
            }
            let bottom = st.y + 85.0;
            for p in self.players.iter_mut() {
                if !p.alive || !p.joined {
                    continue;
                }
                if (p.x - st.x).abs() < 230.0 && p.y > st.y - 85.0 && p.y < bottom + 180.0 {
                    if p.y > bottom - 20.0 {
                        let pull = 1.0 - ((p.y - bottom) / 180.0).clamp(0.0, 1.0);
                        p.y -= 240.0 * pull * dt;
                    }
                    // rough air
                    p.y += gen_range(-1.6, 1.6);
                    p.tilt += gen_range(-3.0, 3.0);
                }
            }
            st.strike_t -= dt;
            st.cd -= dt;
            if st.cd <= 0.0 && st.x > cam && st.x < cam + SCREEN_W {
                st.cd = gen_range(2.0, 4.0);
                st.strike_t = 0.35;
                st.strike_x = st.x + gen_range(-170.0, 170.0);
                st.bolt = gen_range(0, 4);
                st.hit = false;
                struck.push(vec2(st.strike_x, bottom + 150.0));
            }
            if st.strike_t > 0.0 && !st.hit {
                for (i, p) in self.players.iter_mut().enumerate() {
                    if p.alive && p.joined && (p.x - st.strike_x).abs() < 28.0 && p.y > bottom - 10.0 && p.y < bottom + 380.0 {
                        // lightning never costs a life: it takes the laser and the shield
                        st.hit = true;
                        p.laser = false;
                        p.laser_green = false;
                        p.shield = 0.0;
                        self.message = Some((format!("{}UP STRUCK BY LIGHTNING", i + 1), 2.0));
                    }
                }
            }
        }
        for q in struck {
            self.fx.flash(q.x, q.y, 260.0, 0.25, Color::new(0.8, 0.85, 1.0, 1.0));
            self.sfx_queue.push(("explode-big", 0.4));
        }
        // radio: the escort's farewell after takeoff, then one per `!` marker
        if let Some((_, t)) = &mut self.radio {
            *t += dt;
            if *t > 5.0 {
                self.radio = None;
            }
        }
        if let Some((col, msg)) = level.radios.get(self.radio_next) {
            if cam + SCREEN_W * 0.5 >= *col as f32 * TILE {
                self.radio = Some((msg.clone(), 0.0));
                self.radio_next += 1;
                self.sfx_queue.push(("checkpoint", 0.4));
            }
        }
    }

    fn update_mates(&mut self, level: &Level, dt: f32) {
        let cam = self.cam_x;
        // they join once we are out of the base (its back wall has gone off the left
        // edge), so they never have to fly through the walls
        let out = level.hold_col.map_or(true, |h| cam > (h + 42) as f32 * TILE);
        if self.level_no == 1 && self.bank_dead && self.gate_t >= 1.0 && self.mates.is_empty() && self.bank_boom <= 0.0 && out {
            for id in 0..2 {
                let y = 100.0 + id as f32 * 60.0;
                self.mates.push(Mate { id, x: cam + SCREEN_W + 80.0 + id as f32 * 70.0, y, state: 0, t: 0.0, face_left: true, gear: 0.0, anim: id as f32, cd: 0.6 + id as f32 * 0.3 });
            }
            self.message = Some(("TEAMMATES INBOUND".into(), 2.0));
            self.sfx_queue.push(("checkpoint", 0.6));
        }
        // the players' average height, to fly alongside
        let alive: Vec<&Player> = self.players.iter().filter(|p| p.alive).collect();
        let py = if alive.is_empty() { 200.0 } else { alive.iter().map(|p| p.y).sum::<f32>() / alive.len() as f32 };
        let ships: Vec<Vec2> = alive.iter().map(|p| vec2(p.x, p.y)).collect();
        // the highest a ship can safely be (top) and lowest (bottom) over a stretch of land
        let band = |x0: f32, x1: f32| {
            let (mut top, mut bot) = (HUD_H + 30.0, SCREEN_H);
            let mut x = x0;
            while x < x1 {
                bot = bot.min(level.ground(x));
                if level.ceil(x) > 0.0 {
                    top = top.max(level.ceil(x) + 45.0);
                }
                x += 8.0;
            }
            (top, bot - 60.0)
        };
        // level 2: near the end of the first section they turn round and head home
        let leave = self.level_no >= 2 && level.escort_leaves.or(self.sections.get(1).map(|s| s.0)).is_some_and(|c| cam + SCREEN_W * 0.75 > c as f32 * TILE);
        let mut farewell = false;
        let mut new_shots = Vec::new();
        for m in &mut self.mates {
            if leave && m.state == 2 {
                m.state = 6;
                m.t = 0.0;
                farewell = true;
            }
            m.t += dt;
            m.anim += dt;
            m.cd -= dt;
            match m.state {
                0 | 1 | 2 => {
                    let (mut tx, mut ty) = match m.state {
                        0 => (m.x - 320.0 * dt, m.y),
                        1 => (m.x + 60.0 * dt, m.y),
                        _ => (cam + 260.0 + m.id as f32 * 90.0, py + if m.id == 0 { -80.0 } else { 80.0 }),
                    };
                    // in formation they lean towards whatever they're shooting at
                    let target = self.enemies.iter().filter(|e| {
                        !e.dead && !matches!(e.kind, Kind::Fuel | Kind::Pad | Kind::Rock) && e.x > m.x + 30.0 && e.x < cam + SCREEN_W - 10.0 && (e.y - m.y).abs() < 160.0
                    }).min_by(|a, b| (a.x - m.x).abs().total_cmp(&(b.x - m.x).abs()));
                    if m.state == 2 {
                        if let Some(e) = target {
                            ty = ty * 0.5 + e.y * 0.5;
                            if m.cd <= 0.0 {
                                m.cd = gen_range(0.28, 0.5);
                                let from = vec2(m.x + 40.0, m.y + 6.0);
                                let d = (vec2(e.x, e.y) - from).normalize_or_zero();
                                new_shots.push((from, d * 620.0, m.id));
                            }
                        }
                    }
                    // give the players room: slide past rather than sit on top of them
                    for q in &ships {
                        if (q.x - m.x).abs() < 110.0 && (q.y - ty).abs() < 60.0 {
                            ty = if ty < q.y { q.y - 60.0 } else { q.y + 60.0 };
                        }
                    }
                    // never into the land: keep inside the safe band ahead and below
                    let (top, bot) = band(m.x - 70.0, m.x + 200.0);
                    ty = ty.clamp(top, bot.max(top));
                    // no room above or below a player here (the mountain): fly on ahead instead
                    if m.state == 2 && ships.iter().any(|q| (q.x - tx).abs() < 110.0 && (q.y - ty).abs() < 55.0) {
                        tx += 170.0;
                    }
                    m.x += (tx - m.x).clamp(-320.0 * dt, 320.0 * dt);
                    m.y += (ty - m.y).clamp(-240.0 * dt, 240.0 * dt);
                    // and if the land still got close (a steep slope), climb straight away
                    if level.solid(m.x + 40.0, m.y + 34.0) || level.solid(m.x - 40.0, m.y + 34.0) {
                        m.y -= 260.0 * dt;
                    }
                    if m.state == 0 && m.x < cam + SCREEN_W * (0.62 + m.id as f32 * 0.1) {
                        m.state = 1;
                        m.t = 0.0;
                    } else if m.state == 1 {
                        // turn round: the sprite squashes to nothing and comes back facing right
                        if m.t > 0.25 {
                            m.face_left = false;
                        }
                        if m.t > 0.5 {
                            m.state = 2;
                        }
                    }
                }
                5 => {
                    // level 2: off on their own mission, up and away to the right
                    m.x += 260.0 * dt;
                    m.y -= 110.0 * dt;
                }
                6 => {
                    // level 2 escort going home: turn round, then out past the left edge
                    if m.t > 0.25 {
                        m.face_left = true;
                    }
                    if m.t > 0.5 {
                        m.x -= 300.0 * dt;
                        let (top, bot) = band(m.x - 200.0, m.x + 70.0);
                        let ty = (m.y - 20.0 * dt).clamp(top, bot.max(top));
                        m.y += (ty - m.y).clamp(-200.0 * dt, 200.0 * dt);
                    }
                }
                _ => {}
            }
        }
        if !new_shots.is_empty() {
            self.sfx_queue.push(("cannon", 0.12));
        }
        self.mate_shots.extend(new_shots);
        if farewell {
            self.radio = level.radio_takeoff.clone().map(|m| (m, 0.0));
        }
        self.mates.retain(|m| (m.state != 5 || m.y > -80.0) && (m.state != 6 || m.x > cam - 120.0));

        // their shots: straight lines that pop whatever they touch (never the players)
        let mut kills = Vec::new();
        for s in &mut self.mate_shots {
            s.0 += s.1 * dt;
            if level.solid(s.0.x, s.0.y) {
                s.1 = Vec2::ZERO;
                continue;
            }
            if let Some(k) = self.enemies.iter().position(|e| !e.dead && e.kind != Kind::Rock && e.contains(s.0, 2.0)) {
                kills.push(k);
                s.1 = Vec2::ZERO;
            }
        }
        self.mate_shots.retain(|s| s.1 != Vec2::ZERO && s.0.x < cam + SCREEN_W + 20.0 && s.0.y > 0.0 && s.0.y < SCREEN_H);
        for k in kills {
            if self.enemies[k].kind == Kind::Bank {
                continue;
            }
            self.kill_enemy(k, None, level);
        }
    }

    /// Level 3: back at the outpost without enough gallium. Back down the mine to try
    /// again from stage 2: the canisters already lifted still count, the mine fills up
    /// again (enemies, switches and gates reset) and the tanks are refilled.
    fn send_back(&mut self, level: &Level) {
        let (n, g) = (self.gallium, self.goal_gallium);
        self.checkpoint = 1.min(self.sections.len() - 1);
        for k in self.gone.iter_mut() {
            *k = false;
        }
        level.open_cols.borrow_mut().clear();
        self.doors.clear();
        self.restart_at_checkpoint(level);
        for p in self.players.iter_mut() {
            p.fuel = 1.0;
        }
        self.message = Some((format!("ONLY {n} OF {g} GALLIUM  GO BACK DOWN"), 4.0));
        self.sfx_queue.push(("shield-down", 0.8));
    }

    /// The camera has reached the airbase: everyone heads for a pad.
    fn start_landing(&mut self) {
        self.phase = Phase::Landing(0.0);
        self.message = Some(("HOME BASE  LAND ON THE PADS".into(), 3.0));
        self.shots.clear();
        self.bullets.clear();
        self.bombs.clear();
        self.pickups.clear();
        self.mate_shots.clear();
        for p in self.players.iter_mut() {
            p.laser_end = None;
            p.hoist = None;
        }
        for m in &mut self.mates {
            m.state = 3;
            m.face_left = false;
        }
    }

    fn update_landing(&mut self, t: f32, dt: f32) {
        let pads = self.pads.clone();
        let door = self.buildings.last().map(|b| b.x).unwrap_or(f32::MAX);
        // the players land on the last two pads, teammates on the two before them
        let n = pads.len();
        let mut new_walkers = Vec::new();
        // fly to (x, ground - 110), then sink onto the wheels with the gear down
        let fly = |x: &mut f32, y: &mut f32, gear: &mut f32, pad: Vec2| -> bool {
            let dx = pad.x - *x;
            *x += dx.clamp(-170.0 * dt, 170.0 * dt);
            let ty = if dx.abs() > 6.0 { pad.y - 110.0 } else { pad.y - LAND_Y };
            *y += (ty - *y).clamp(-150.0 * dt, if dx.abs() > 6.0 { 150.0 } else { 70.0 } * dt);
            if dx.abs() < 40.0 {
                *gear = (*gear + dt * 2.0).min(1.0);
            }
            dx.abs() < 1.0 && (*y - (pad.y - LAND_Y)).abs() < 0.5
        };
        for i in 0..2 {
            let p = &mut self.players[i];
            if !p.joined || !p.alive || p.landed {
                if p.landed {
                    p.anim += dt * 0.3; // rotors winding down
                }
                continue;
            }
            p.anim += dt;
            p.tilt *= 1.0 - (dt * 5.0).min(1.0);
            p.shield = 0.0;
            if let Some(&pad) = pads.get((n + i).wrapping_sub(2)) {
                if fly(&mut p.x, &mut p.y, &mut p.gear, pad) {
                    p.landed = true;
                    new_walkers.push(Walker { who: i, x: pad.x + 12.0, y: pad.y - 10.5, delay: 0.6, t: 0.0, inside: false });
                }
            }
        }
        for m in &mut self.mates {
            m.anim += if m.state == 4 { dt * 0.3 } else { dt };
            if m.state != 3 {
                continue;
            }
            if let Some(&pad) = pads.get((n + m.id).wrapping_sub(4)) {
                if fly(&mut m.x, &mut m.y, &mut m.gear, pad) {
                    m.state = 4;
                    new_walkers.push(Walker { who: 2 + m.id, x: pad.x + 12.0, y: pad.y - 10.5, delay: 0.3, t: 0.0, inside: false });
                }
            }
        }
        self.walkers.extend(new_walkers);
        for w in &mut self.walkers {
            if w.inside {
                continue;
            }
            w.delay -= dt;
            if w.delay > 0.0 {
                continue;
            }
            w.t += dt;
            w.x += 75.0 * dt;
            if w.x >= door {
                w.inside = true;
                self.sfx_queue.push(("door", 0.4));
            }
        }
        // everyone inside: the level 2 code
        let landed_all = self.players.iter().all(|p| !p.joined || !p.alive || p.landed) && self.mates.iter().all(|m| m.state == 4);
        let all_in = !self.walkers.is_empty() && self.walkers.iter().all(|w| w.inside);
        if self.code_t <= 0.0 && ((landed_all && all_in) || t > 25.0) {
            self.code_t = 0.001;
            for p in self.players.iter_mut() {
                if p.joined && p.alive {
                    p.score += (p.fuel * 100.0).round() as i32 * 50; // fuel bonus
                }
            }
            self.sfx_queue.push(("extra-life", 0.8));
        } else if self.code_t > 0.0 {
            self.code_t += dt;
        }
        for p in &self.players {
            self.hiscore = self.hiscore.max(p.score);
        }
    }

    /// Level 2 start: rotors spin up on the pads, then everyone lifts off.
    fn update_takeoff(&mut self, t: f32, dt: f32) {
        let rise = ((t - 1.2) / (TAKEOFF_S - 1.2)).clamp(0.0, 1.0);
        let pads = self.pads.clone();
        for i in 0..2 {
            let p = &mut self.players[i];
            if !p.joined || p.out {
                continue;
            }
            p.alive = true;
            p.anim += dt * (0.3 + 0.7 * (t / 1.2).min(1.0));
            if let Some(&pad) = pads.get(2 + i) {
                p.y = pad.y - LAND_Y - 130.0 * ease(rise);
                p.x = pad.x;
            }
            p.gear = 1.0 - ((t - 1.6) / 0.6).clamp(0.0, 1.0);
        }
        for m in &mut self.mates {
            m.anim += dt;
            if let Some(&pad) = pads.get(m.id) {
                if m.state == 4 {
                    m.y = pad.y - LAND_Y - 130.0 * ease(rise);
                    m.gear = 1.0 - ((t - 1.6) / 0.6).clamp(0.0, 1.0);
                    if t > TAKEOFF_S - 0.3 {
                        m.state = 2; // they fly with us to the end of the first section
                    }
                }
            }
        }
    }

    // ---------------------------------------------------------- kills

    /// `amount` hits on enemy k from player `by`: armoured things need several
    /// (cfg.armour_hits, the laser bank cfg.bank_hp), everything else dies.
    fn hit_enemy(&mut self, k: usize, by: usize, amount: i32, level: &Level) {
        let e = &mut self.enemies[k];
        let need = match e.kind {
            Kind::Bank => self.cfg.bank_hp,
            _ if e.armoured() => self.cfg.armour_hits,
            _ => 1,
        };
        e.hits += amount;
        if e.hits >= need {
            self.kill_enemy(k, Some(by), level);
            return;
        }
        let (x, y, bank) = (e.x, e.y, e.kind == Kind::Bank);
        if bank {
            self.bank_flash = 0.08;
            self.fx.sparks(x - 14.0, y + gen_range(-14.0, 14.0), 5, 150.0, Color::new(1.0, 0.8, 0.4, 1.0));
            self.sfx_queue.push(("shield-hit", 0.3));
        }
    }

    /// Destroys enemy k. `by` = the player who gets the points.
    fn kill_enemy(&mut self, k: usize, by: Option<usize>, level: &Level) {
        if matches!(self.enemies[k].kind, Kind::Gate | Kind::Crusher) {
            return; // can't be destroyed
        }
        if self.enemies[k].kind == Kind::Switch && !self.enemies[k].dead {
            let x = self.enemies[k].x;
            self.open_next_gate(level, x);
        }
        let mut blasts: Vec<(f32, f32, Option<usize>)> = Vec::new();
        self.kill_one(level, k, by, &mut blasts);
        // balloon blasts chain: anything touching the explosion dies
        while let Some((x, y, owner)) = blasts.pop() {
            let r = self.cfg.balloon_blast;
            self.fx.explode(x, y, 2.4);
            self.fx.flash(x, y, r * 1.6, 0.5, Color::new(1.0, 0.85, 0.5, 1.0));
            for j in 0..self.enemies.len() {
                let e = &self.enemies[j];
                if !e.dead && vec2(e.x - x, e.y - y).length() < r + e.kind.half().0 * 0.5 {
                    self.kill_one(level, j, owner, &mut blasts);
                }
            }
            for s in &mut self.shots {
                if vec2(s.x - x, s.y - y).length() < r {
                    s.dead = true;
                }
            }
            for i in 0..2 {
                let p = &self.players[i];
                if p.alive && p.invuln <= 0.0 {
                    let (c, h) = p.hitbox(&self.cfg);
                    let q = vec2(x.clamp(c.x - h.x, c.x + h.x), y.clamp(c.y - h.y, c.y + h.y));
                    if q.distance(vec2(x, y)) < r {
                        self.hurt_player(i, self.cfg.ram_balloon, level);
                    }
                }
            }
        }
    }

    fn count_seen(&mut self, k: Kind) {
        if !matches!(k, Kind::Gate | Kind::Crusher | Kind::Pad) {
            self.seen += 1;
        }
    }

    fn kill_one(&mut self, level: &Level, k: usize, by: Option<usize>, blasts: &mut Vec<(f32, f32, Option<usize>)>) {
        let e = &mut self.enemies[k];
        if e.dead {
            return;
        }
        e.dead = true;
        let (kind, x, y, src) = (e.kind, e.x, e.y, e.src);
        if by.is_some() {
            self.kills += 1;
        }
        // in the base (section 6 on), shot mines, rocks and the bank stay gone after a restart
        if self.level_no == 1 && matches!(kind, Kind::Mine | Kind::Rock | Kind::Bank) && src < self.gone.len() {
            let base = self.sections.iter().find(|s| s.1 == 6).map(|s| s.0 as f32 * TILE);
            if base.is_some_and(|b| x >= b - TILE) {
                self.gone[src] = true;
            }
        }
        let big = matches!(kind, Kind::Fuel | Kind::Tank | Kind::Truck | Kind::Tower | Kind::Radar | Kind::Flak);
        if kind == Kind::HotAir && self.enemies[k].state < 9 {
            // first hit: the envelope bursts and it drops (it stays an enemy while it falls)
            let e = &mut self.enemies[k];
            e.dead = false;
            e.state = 9;
            e.vy = 20.0;
            e.target = by.unwrap_or(usize::MAX);
            self.fx.sparks(x, y - 14.0, 12, 160.0, Color::new(1.0, 0.7, 0.4, 1.0));
            self.sfx_queue.push(("explode-small", 0.6));
            if let Some(p) = by {
                self.players[p].score += kind.score();
            }
            return;
        }
        if kind == Kind::Balloon {
            blasts.push((x, y, by));
            self.sfx_queue.push(("explode-big", 0.9));
        } else if kind == Kind::Bank {
            // the laser bank goes up: a chain of explosions, then the gate opens
            self.bank_dead = true;
            self.bank_boom = 2.2;
            self.bank_wreck = Some(vec2(x + 29.0, y + 2.0));
            self.fx.explode(x + 20.0, y, 3.0);
            self.fx.flash(x + 20.0, y, 200.0, 0.6, Color::new(1.0, 0.8, 0.5, 1.0));
            self.sfx_queue.push(("explode-big", 1.0));
            self.message = Some(("LASER BANK DESTROYED".into(), 2.5));
            self.lasers.clear();
            if let Some(p) = by {
                self.players[p].score += 10000;
            }
            // and it leaves fuel for everyone still flying
            for p in 0..2 {
                if self.players[p].joined && !self.players[p].out {
                    let fx = x - 40.0 - p as f32 * 26.0;
                    self.pickups.push(Pickup { owner: p, kind: PickKind::Fuel, x: fx, y: y - 20.0 + p as f32 * 30.0, t: 0.0, dead: false });
                    self.pickups.push(Pickup { owner: p, kind: PickKind::Fuel, x: fx - 40.0, y: y + 10.0 + p as f32 * 30.0, t: 0.0, dead: false });
                }
            }
            return;
        } else if kind == Kind::Rock {
            self.fx.sparks(x, y + 6.0, 10, 120.0, Color::new(0.8, 0.7, 0.6, 1.0));
            return;
        } else if kind == Kind::Boulder {
            // no fireball: it cracks and crumbles into rubble
            let size = self.enemies[k].size;
            self.fx.anim(AnimKind::BoulderBreak, x, y, 0.0, 0.08, size);
            self.fx.sparks(x, y, 14, 140.0, Color::new(0.75, 0.55, 0.4, 1.0));
            self.sfx_queue.push(("explode-small", 0.6));
        } else {
            self.fx.explode(x, y, if big { 1.5 } else { 1.0 });
            self.sfx_queue.push((if big { "explode-big" } else { "explode-small" }, 0.6));
        }
        if let Some(p) = by {
            let pl = &mut self.players[p];
            pl.score += kind.score();
            if kind == Kind::Fuel {
                pl.fuel = (pl.fuel + self.cfg.fuel_depot).min(1.0);
                self.sfx_queue.push(("fuel-up", 0.7));
            }
            if kind == Kind::Radar {
                self.radar_off.push((x, self.time + self.cfg.radar_time));
                self.message = Some(("RADAR DOWN  FLAK OFFLINE".into(), 2.0));
            }
            // extra lives by score: drop a 1UP for this player
            if pl.score >= pl.next_life {
                pl.next_life += self.cfg.life_every;
                let (cx, cy) = self.pickup_spot(level, self.cam_x + SCREEN_W * 0.8, self.cam_y + 200.0);
                self.pickups.push(Pickup { owner: p, kind: PickKind::Life, x: cx, y: cy, t: 0.0, dead: false });
            }
            // random pickup drops, only what this player can use
            let swarmer = matches!(kind, Kind::Whirler | Kind::Blade | Kind::Cone | Kind::Panel);
            if !swarmer && gen_range(0.0, 1.0) < self.cfg.drop_chance {
                let pl = &self.players[p];
                let r = gen_range(0.0, 1.0);
                // no fuel over 80% full or with fuel to pick up on screen, no laser if the
                // ship has one (or is the Midge): a shield boost instead, if it isn't full
                let (cx, cy) = (self.cam_x, self.cam_y);
                let on_screen = |fx: f32, fy: f32| fx > cx - 20.0 && fx < cx + SCREEN_W + 20.0 && fy > cy - 20.0 && fy < cy + SCREEN_H + 20.0;
                let fuel_near = self.sites.iter().any(|s| s.kind == HoistKind::Fuel && self.site_active(s) && on_screen(s.x, s.y))
                    || self.enemies.iter().any(|e| !e.dead && e.kind == Kind::Fuel && on_screen(e.x, e.y))
                    || self.pickups.iter().any(|q| !q.dead && q.owner == p && q.kind == PickKind::Fuel);
                let want_fuel = pl.fuel <= 0.8 && !fuel_near;
                let want_laser = !pl.laser && !self.midge;
                let pk = if pl.shield < 0.34 && r < 0.4 {
                    Some(PickKind::Shield)
                } else if want_laser && r > if self.start_bullets { 0.5 } else { 0.8 } {
                    Some(PickKind::Laser)
                } else if want_fuel {
                    Some(PickKind::Fuel)
                } else if pl.shield < 0.999 {
                    Some(PickKind::Shield)
                } else {
                    None
                };
                if let Some(pk) = pk {
                    let (x, py) = self.pickup_spot(level, x, if kind.ground() { y - 30.0 } else { y });
                    self.pickups.push(Pickup { owner: p, kind: pk, x, y: py, t: 0.0, dead: false });
                }
            }
        }
    }

    /// Where a pickup dropped at (x, y) goes: the nearest height with room for a ship to
    /// fetch it without hitting the land, a roof or something standing on them.
    fn pickup_spot(&self, level: &Level, x: f32, y: f32) -> (f32, f32) {
        let things: Vec<Obstacle> = self.enemies.iter().filter(|e| !e.dead && e.kind.on_ground() && (e.x - x).abs() < 160.0).map(Obstacle::of).collect();
        let solid = |x: f32, y: f32| level.solid(x, y) || things.iter().any(|o| x > o.0 && x < o.1 && y > o.2 && y < o.3);
        let (top, bot) = (self.cam_y + HUD_H + 20.0, self.cam_y + SCREEN_H - 20.0);
        let y = y.clamp(top, bot);
        // as much room as there is: the whole gap, or less where it is narrow
        for gap in [PICKUP_GAP, 60.0, 45.0, 30.0] {
            let clear = |y: f32| (-4..=4).all(|i| (0..=8).all(|j| !solid(x + i as f32 * 15.0, y - gap + j as f32 * gap / 4.0)));
            let spot = (0..40).flat_map(|i| [y - i as f32 * 6.0, y + i as f32 * 6.0]).find(|&y| y >= top && y <= bot && clear(y));
            if let Some(y) = spot {
                return (x, y);
            }
        }
        (x, y)
    }

    /// Level 3: spiders, boulders, laser gates, crushers, carts and webs.
    fn update_mine(&mut self, level: &Level, dt: f32) {
        let cam = self.cam_x;
        let ships: Vec<(usize, Vec2, Vec2)> = (0..2)
            .filter(|&i| self.players[i].alive && !self.players[i].falling)
            .map(|i| {
                let (c, h) = self.players[i].hitbox(&self.cfg);
                (i, c, h)
            })
            .collect();
        let mut hurt: Vec<usize> = Vec::new();
        let mut gone: Vec<usize> = Vec::new();
        for (k, e) in self.enemies.iter_mut().enumerate() {
            if e.dead {
                continue;
            }
            match e.kind {
                Kind::Spider => match e.state {
                    0 => {
                        // a ship close by (and below): drop on the thread
                        if ships.iter().any(|(_, c, _)| (c.x - e.x).abs() < 170.0 && c.y > e.y) {
                            e.state = 1;
                        }
                    }
                    1 => {
                        e.y += 170.0 * dt;
                        let floor = level.ground_at(e.x, e.y - 4.0) - 15.0;
                        if e.y >= floor {
                            e.y = floor;
                            e.state = 2;
                            let near = ships.iter().min_by(|a, b| (a.1.x - e.x).abs().total_cmp(&(b.1.x - e.x).abs()));
                            e.vx = if near.is_some_and(|n| n.1.x > e.x) { 70.0 } else { -70.0 };
                        }
                    }
                    _ => {
                        // walk the floor, turning at walls and drops
                        let nx = e.x + e.vx * dt;
                        let ahead = nx + e.vx.signum() * 26.0;
                        let g0 = level.ground_at(e.x, e.y);
                        let g1 = level.ground_at(ahead, e.y);
                        if level.solid(ahead, e.y) || (g1 - g0).abs() > 16.0 {
                            e.vx = -e.vx;
                        } else {
                            e.x = nx;
                            e.y = level.ground_at(e.x, e.y - 6.0) - 15.0;
                        }
                        e.flip = e.vx > 0.0;
                    }
                },
                Kind::Boulder => {
                    if e.state == 0 {
                        if e.x < cam + SCREEN_W - 30.0 && e.x > cam {
                            // roll downhill
                            let l = level.ground_at(e.x - 30.0, e.y - 10.0);
                            let r = level.ground_at(e.x + 30.0, e.y - 10.0);
                            let v = 130.0 - (e.size - 1.0) * 20.0; // the big ones are a bit slower
                            e.vx = if r > l { v } else { -v };
                            e.state = 1;
                        }
                    } else {
                        e.x += e.vx * dt;
                        let r = 21.0 * e.size;
                        e.ang += e.vx * dt / r;
                        e.y = level.ground_at(e.x, e.y + r - 33.0) - r;
                        if level.solid(e.x + e.vx.signum() * (r + 2.0), e.y + r - 25.0) || e.x < cam - 60.0 || e.x > cam + SCREEN_W + 60.0 {
                            gone.push(k);
                        }
                    }
                }
                Kind::Gate => {
                    // on 1.6 s, off 1.6 s, then 0.6 s of warning flicker
                    let ph = e.t % 3.8;
                    e.state = if ph < 1.6 { 2 } else if ph >= 3.2 { 1 } else { 0 };
                    if e.state == 2 {
                        for (i, c, h) in &ships {
                            if (c.x - e.x).abs() < h.x + 4.0 && c.y + h.y > e.oy && c.y - h.y < e.dist {
                                hurt.push(*i);
                            }
                        }
                    }
                }
                Kind::Crusher => {
                    // waits, slams down, holds, winds back up
                    let ph = e.t % 2.6;
                    let ext = if ph < 0.9 {
                        0.0
                    } else if ph < 1.15 {
                        ((ph - 0.9) / 0.25).powi(2)
                    } else if ph < 1.8 {
                        1.0
                    } else {
                        1.0 - (ph - 1.8) / 0.8
                    };
                    let travel = 90f32.min(e.dist - e.oy - 40.0).max(0.0);
                    e.fire_t = ext;
                    e.y = e.oy + 14.0 + ext * travel + 13.0;
                    for (i, c, h) in &ships {
                        if (c.x - e.x).abs() < h.x + 17.0 && (c.y - e.y).abs() < h.y + 14.0 {
                            hurt.push(*i);
                        }
                        // the shaft is in the way too
                        if (c.x - e.x).abs() < h.x + 5.0 && c.y - h.y < e.y && c.y + h.y > e.oy {
                            hurt.push(*i);
                        }
                    }
                }
                Kind::Cart => {
                    e.x += e.vx * dt;
                    if e.x < e.range.0 || e.x > e.range.1 {
                        e.vx = -e.vx;
                        e.x = e.x.clamp(e.range.0, e.range.1);
                    }
                    e.y = level.ground_at(e.x, e.y - 6.0) - 12.0;
                    e.flip = e.vx > 0.0;
                }
                _ => {}
            }
        }
        for k in gone {
            let e = &mut self.enemies[k];
            e.dead = true;
            let (x, y) = (e.x, e.y);
            self.fx.explode(x, y, 1.4);
            self.sfx_queue.push(("explode-small", 0.5));
        }
        hurt.dedup();
        for i in hurt {
            let cost = self.cfg.shield_shot;
            self.hurt_player(i, cost, level);
        }
        // webs: solid until shot away, the ship can't push through
        for i in 0..2 {
            if !self.players[i].alive {
                continue;
            }
            let (c, h) = self.players[i].hitbox(&self.cfg);
            for e in self.enemies.iter().filter(|e| !e.dead && e.kind == Kind::Web) {
                let (hw, hh) = e.kind.half();
                let ox = h.x + hw - (c.x - e.x).abs();
                let oy = h.y + hh - (c.y - e.y).abs();
                if ox > 0.0 && oy > 0.0 {
                    let p = &mut self.players[i];
                    if ox < oy {
                        p.x += if c.x < e.x { -ox } else { ox };
                    } else {
                        p.y += if c.y < e.y { -oy } else { oy };
                    }
                }
            }
        }
        // switch gates sliding up
        for d in self.doors.iter_mut() {
            d.1 = (d.1 + dt / 1.2).min(1.0);
            if d.1 > 0.6 && !level.open_cols.borrow().contains(&d.0) {
                level.open_cols.borrow_mut().push(d.0);
            }
        }
    }

    /// Level 3: a switch was shot; the next `&` gate to its right opens.
    fn open_next_gate(&mut self, level: &Level, x: f32) {
        let col = (x / TILE) as usize;
        let Some(first) = level.gates.iter().map(|g| g.0).filter(|&c| c > col && !self.doors.iter().any(|d| d.0 == c)).min() else { return };
        let mut cols: Vec<usize> = level.gates.iter().map(|g| g.0).filter(|&c| c >= first && c <= first + 2).collect();
        cols.sort();
        cols.dedup();
        for c in cols {
            self.doors.push((c, 0.0));
        }
        self.message = Some(("SWITCH HIT  GATE OPENING".into(), 2.0));
        self.sfx_queue.push(("door", 0.8));
    }

    /// A hit on a player: the shield soaks `cost` if it is up, otherwise the ship is lost.
    fn hurt_player(&mut self, i: usize, cost: f32, level: &Level) {
        let p = &mut self.players[i];
        if !p.alive || p.invuln > 0.0 {
            return;
        }
        if p.shield > 0.0 {
            p.shield = p.shield - cost * if self.gallium_shield { self.cfg.gallium_factor } else { 1.0 };
            p.shield = if p.shield < 0.005 { 0.0 } else { p.shield };
            let burst = self.gallium_shield && p.shield <= 0.0;
            p.shield_flash = 0.15;
            self.sfx_queue.push((if p.shield <= 0.0 { "shield-down" } else { "shield-hit" }, 0.7));
            if burst {
                self.shield_burst(i, level);
            }
            return;
        }
        if self.god {
            return;
        }
        self.kill_player(i);
    }

    fn kill_player(&mut self, i: usize) {
        let p = &mut self.players[i];
        if !p.alive {
            return;
        }
        p.alive = false;
        self.deaths += 1;
        p.dead_t = 0.0;
        p.lives -= 1;
        p.laser = false;
        p.shield = 0.0;
        p.hoist = None;
        let (x, y) = (p.x, p.y);
        self.fx.explode(x, y, 2.5);
        self.sfx_queue.push(("player-die", 0.9));
        for s in &mut self.sites {
            if !s.done {
                s.lift = 0.0;
            }
        }
    }

    fn deaths(&mut self, level: &Level, dt: f32) {
        for i in 0..2 {
            let p = &mut self.players[i];
            if p.joined && !p.alive && !p.out {
                p.dead_t += dt;
                if p.lives <= 0 && p.dead_t > 1.0 {
                    p.out = true;
                }
            }
        }
        let joined: Vec<usize> = (0..2).filter(|&i| self.players[i].joined && !self.players[i].out).collect();
        if joined.is_empty() {
            self.phase = Phase::Over(0.0);
            return;
        }
        let all_down = joined.iter().all(|&i| !self.players[i].alive);
        let wait = joined.iter().all(|&i| self.players[i].alive || self.players[i].dead_t > 2.0);
        if all_down && wait {
            // everyone is down: back to the checkpoint
            self.restart_at_checkpoint(level);
        } else if !all_down {
            // co-op: a downed player comes back in place
            for &i in &joined {
                if !self.players[i].alive && self.players[i].dead_t > 2.0 {
                    self.respawn(i, level, 120.0);
                }
            }
        }
    }

    // ---------------------------------------------------------- projectiles

    fn update_bullets(&mut self, level: &Level, dt: f32) {
        let cam = self.cam_x;
        let cy = self.cam_y;
        for bi in 0..self.bullets.len() {
            let (ox, oy) = (self.bullets[bi].x, self.bullets[bi].y);
            let (vx, vy) = (self.bullets[bi].vx, self.bullets[bi].vy);
            let owner = self.bullets[bi].owner;
            // sweep in small steps so fast bullets don't skip thin enemies
            let steps = 4;
            let mut hit = false;
            for s in 1..=steps {
                let q = vec2(ox + vx * dt * s as f32 / steps as f32, oy + vy * dt * s as f32 / steps as f32);
                if level.solid(q.x, q.y) {
                    self.fx.sparks(q.x, q.y, 3, 90.0, Color::new(0.6, 0.9, 1.0, 1.0));
                    hit = true;
                    break;
                }
                if let Some(k) = self.enemies.iter().position(|e| !e.dead && e.kind != Kind::Gate && e.contains(q, 2.0)) {
                    let need = if self.enemies[k].kind == Kind::Boulder {
                        // bigger boulders take more bolts: 2, 3 or 4
                        (self.cfg.armour_hits as f32 + (self.enemies[k].size - 1.0) * 1.1).round() as i32
                    } else if self.enemies[k].armoured() {
                        self.cfg.armour_hits
                    } else {
                        1
                    };
                    if self.enemies[k].kind == Kind::Crusher {
                        self.fx.sparks(q.x, q.y, 4, 110.0, Color::new(0.8, 0.85, 1.0, 1.0));
                    } else if self.enemies[k].kind == Kind::Bank {
                        self.hit_enemy(k, owner, 1, level);
                    } else if self.enemies[k].hits + 1 >= need {
                        self.kill_enemy(k, Some(owner), level);
                    } else {
                        self.enemies[k].hits += 1;
                        // a dent: sparks and a quick flash so you can see it counted
                        self.fx.sparks(q.x, q.y, 6, 140.0, Color::new(1.0, 0.9, 0.6, 1.0));
                        self.fx.flash(q.x, q.y, 18.0, 0.12, Color::new(1.0, 0.8, 0.5, 0.8));
                        self.sfx_queue.push(("shield-hit", 0.35));
                    }
                    hit = true;
                    break;
                }
                // shooting enemy shots down: rockets and shells pop
                if let Some(si) = self.shots.iter().position(|s| !s.dead && matches!(s.kind, ShotKind::Rocket | ShotKind::Shell) && vec2(s.x, s.y).distance(q) < 7.0) {
                    self.shots[si].dead = true;
                    self.fx.explode(q.x, q.y, 0.5);
                    hit = true;
                    break;
                }
            }
            let b = &mut self.bullets[bi];
            b.x += vx * dt;
            b.y += vy * dt;
            if hit || b.x > cam + SCREEN_W + 20.0 || b.x < cam - 20.0 || b.y < cy || b.y > cy + SCREEN_H {
                b.dead = true;
            }
        }
    }

    fn update_bombs(&mut self, level: &Level, dt: f32) {
        let cfg = self.cfg.clone();
        for bi in 0..self.bombs.len() {
            let b = &mut self.bombs[bi];
            b.t += dt;
            let fade = (b.t / 0.15).min(1.0);
            let w = cfg.bomb_wobble_px * (2.0 * PI * cfg.bomb_wobble_hz * b.t + b.phase).dsin() * fade;
            b.x = b.x0 + b.vx * b.t + 0.6 * w;
            b.y = b.y0 + 0.5 * b.g * b.t * b.t + 0.25 * w;
            let k = (b.t / b.fall_t).clamp(0.0, 1.0);
            let smooth = k * k * (3.0 - 2.0 * k);
            let target = if b.back { 180.0 - cfg.bomb_impact_pitch } else { cfg.bomb_impact_pitch };
            b.pitch = target * smooth + cfg.bomb_wobble_pitch * (2.0 * PI * cfg.bomb_wobble_hz * b.t + b.phase * 1.7).dsin() * fade;
            let (x, y, owner) = (b.x, b.y, b.owner);
            let nose = vec2(x, y + 4.0);
            let mut boom = level.solid(nose.x, nose.y) || y > self.cam_y + SCREEN_H;
            if !boom {
                boom = self.enemies.iter().any(|e| !e.dead && e.kind != Kind::Rock && e.contains(nose, 2.0))
                    || self.panels.iter().any(|pn| !pn.dead && vec2(pn.x, pn.y).distance(nose) < 14.0);
            }
            if boom {
                self.bombs[bi].dead = true;
                self.fx.anim(AnimKind::GroundBlast, x, y - 10.0, 0.0, 0.05, 1.0);
                self.fx.flash(x, y, 40.0, 0.3, Color::new(1.0, 0.7, 0.3, 0.9));
                self.fx.sparks(x, y, 8, 200.0, Color::new(1.0, 0.8, 0.4, 1.0));
                self.sfx_queue.push(("bomb-hit", 0.7));
                // solar panels in reach break
                for pn in self.panels.iter_mut().filter(|pn| !pn.dead && vec2(pn.x, pn.y).distance(vec2(x, y)) < 34.0) {
                    pn.dead = true;
                    self.fx.explode(pn.x, pn.y, 0.7);
                    self.fx.sparks(pn.x, pn.y, 10, 220.0, Color::new(0.6, 0.85, 1.0, 1.0));
                    self.players[owner].score += PANEL_SCORE;
                }
                // blast radius: kills ground and air targets touching it
                for k in 0..self.enemies.len() {
                    let e = &self.enemies[k];
                    if !e.dead && e.kind != Kind::Rock {
                        let (hw, hh) = e.kind.half();
                        let q = vec2(x.clamp(e.x - hw, e.x + hw), y.clamp(e.y - hh, e.y + hh));
                        if q.distance(vec2(x, y)) < 22.0 {
                            if e.kind == Kind::Bank {
                                self.hit_enemy(k, owner, 3, level);
                            } else {
                                self.kill_enemy(k, Some(owner), level);
                            }
                        }
                    }
                }
            }
        }
    }

    fn update_shots(&mut self, level: &Level, dt: f32) {
        let cam = self.cam_x;
        let cy = self.cam_y;
        let cfg = self.cfg.clone();
        let mut hurts: Vec<(usize, f32)> = Vec::new();
        for s in &mut self.shots {
            s.t += dt;
            match s.kind {
                ShotKind::Rocket => {
                    let v = vec2(s.vx, s.vy);
                    let n = v.normalize_or_zero();
                    s.vx += n.x * s.accel * dt;
                    s.vy += n.y * s.accel * dt;
                    if gen_range(0.0, 1.0) < 0.6 {
                        self.fx.parts.push(crate::fx::Particle { x: s.x - n.x * 8.0, y: s.y - n.y * 8.0, vx: gen_range(-20.0, 20.0), vy: gen_range(-20.0, 20.0), life: 0.4, max: 0.4, size: 3.0, color: Color::new(0.5, 0.45, 0.55, 0.5), glow: false, gravity: -20.0 });
                    }
                }
                ShotKind::Flak { burst_y } => {
                    if s.y <= burst_y || s.t > 1.5 {
                        s.kind = ShotKind::FlakBurst;
                        s.t = 0.0;
                        s.vx = 0.0;
                        s.vy = 0.0;
                        self.fx.anim(AnimKind::Flak, s.x, s.y, 0.0, cfg.flak_time / 6.0 * 1.6, 1.4);
                        self.fx.flash(s.x, s.y, cfg.flak_radius * 1.4, 0.3, Color::new(1.0, 0.6, 0.3, 0.8));
                        self.sfx_queue.push(("flak-burst", 0.5));
                    }
                }
                ShotKind::FlakBurst => {
                    if s.t > cfg.flak_time {
                        s.dead = true;
                    }
                }
                _ => {}
            }
            s.x += s.vx * dt;
            s.y += s.vy * dt;
            if s.kind != ShotKind::FlakBurst && (level.solid(s.x, s.y) || s.x < cam - 30.0 || s.x > cam + SCREEN_W + 60.0 || s.y < cy - 30.0 || s.y > cy + SCREEN_H + 10.0) {
                if level.solid(s.x, s.y) && s.x > cam && s.x < cam + SCREEN_W {
                    self.fx.sparks(s.x, s.y, 3, 80.0, Color::new(1.0, 0.6, 0.4, 1.0));
                }
                s.dead = true;
                continue;
            }
            // hits on players
            for p in &self.players {
                if !p.alive || p.invuln > 0.0 || s.dead {
                    continue;
                }
                let (c, h) = p.hitbox(&cfg);
                let r = if s.kind == ShotKind::FlakBurst { cfg.flak_radius } else { 3.0 };
                let q = vec2(s.x.clamp(c.x - h.x, c.x + h.x), s.y.clamp(c.y - h.y, c.y + h.y));
                if q.distance(vec2(s.x, s.y)) <= r {
                    if s.kind == ShotKind::FlakBurst {
                        if !s.hit_mask[p.id] {
                            s.hit_mask[p.id] = true;
                            hurts.push((p.id, cfg.shield_shot));
                        }
                    } else {
                        s.dead = true;
                        hurts.push((p.id, cfg.shield_shot));
                    }
                }
            }
        }
        // enemy laser beams
        for &(a, b, _) in &self.lasers {
            for p in &self.players {
                if p.alive && p.invuln <= 0.0 {
                    let (c, h) = p.hitbox(&cfg);
                    if seg_box(a, b, c, h) {
                        hurts.push((p.id, cfg.shield_shot * 0.05)); // continuous drain while in the beam
                        if p.shield <= 0.0 {
                            hurts.push((p.id, 1.0));
                        }
                    }
                }
            }
        }
        for (i, c) in hurts {
            self.hurt_player(i, c, level);
        }
    }

    fn update_pickups(&mut self, dt: f32) {
        let life = self.cfg.pickup_life;
        let cfg = self.cfg.clone();
        for pk in &mut self.pickups {
            pk.t += dt;
            if pk.t > life {
                pk.dead = true;
                continue;
            }
            let p = &mut self.players[pk.owner];
            if p.alive {
                let (c, h) = p.hitbox(&cfg);
                if (pk.x - c.x).abs() < h.x + 10.0 && (pk.y - c.y).abs() < h.y + 10.0 {
                    pk.dead = true;
                    p.score += 100;
                    let snd = match pk.kind {
                        PickKind::Shield => {
                            p.shield = 1.0;
                            "shield-on"
                        }
                        PickKind::Fuel => {
                            p.fuel = (p.fuel + cfg.fuel_can).min(1.0);
                            "fuel-up"
                        }
                        PickKind::Life => {
                            p.lives += 1;
                            self.earned += 1;
                            "extra-life"
                        }
                        PickKind::Laser => {
                            p.laser = true;
                            p.laser_green |= self.level_no >= 2; // level 2's laser is the green one
                            "plasma-up"
                        }
                    };
                    self.sfx_queue.push((snd, 0.7));
                }
            }
        }
    }

    /// Terrain, enemy bodies and the boss against each player.
    fn collide_players(&mut self, level: &Level) {
        let cfg = self.cfg.clone();
        for i in 0..2 {
            let p = &self.players[i];
            if !p.alive {
                continue;
            }
            let (c, h) = p.hitbox(&cfg);
            // terrain: sample points around the hitbox
            let mut crash = false;
            for (fx, fy) in [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (-1.0, 0.0), (0.5, 1.0), (-0.5, 1.0), (0.5, -1.0), (-0.5, -1.0)] {
                if level.solid(c.x + fx * h.x, c.y + fy * h.y) {
                    crash = true;
                    break;
                }
            }
            // the laser bank's body is as hard as the walls (its core faces left)
            for e in &self.enemies {
                if e.kind == Kind::Bank && !e.dead {
                    let (bx, by) = (e.x + 29.0, e.y + 2.0);
                    if c.x + h.x > bx - 40.0 && c.x - h.x < bx + 56.0 && (c.y - by).abs() < h.y + 40.0 {
                        crash = true;
                    }
                }
            }
            if crash {
                if p.falling || !self.god {
                    if p.invuln <= 0.0 || p.falling {
                        self.kill_player(i);
                    } else {
                        // just respawned inside something: nudge to the safe middle
                        let y = self.safe_y(level, c.x);
                        self.players[i].y = y;
                    }
                }
                continue;
            }
            if p.falling {
                continue;
            }
            // enemy bodies (rams)
            for k in 0..self.enemies.len() {
                let e = &self.enemies[k];
                if e.dead || matches!(e.kind, Kind::Bank | Kind::Gate | Kind::Crusher | Kind::Web) {
                    continue;
                }
                let (hw, hh) = e.kind.half();
                let shrink = 0.8;
                if (e.x - c.x).abs() < h.x + hw * shrink && (e.y - c.y).abs() < h.y + hh * shrink {
                    let p = &self.players[i];
                    if p.invuln > 0.0 {
                        continue;
                    }
                    let cost = e.kind.ram_cost(&cfg);
                    let had_shield = p.shield > 0.0;
                    if e.kind != Kind::Rock {
                        self.kill_enemy(k, Some(i), level);
                    } else {
                        self.enemies[k].dead = true;
                    }
                    if had_shield {
                        self.hurt_player(i, cost, level);
                    } else if !self.god {
                        self.kill_player(i);
                        break;
                    }
                }
            }
        }
    }

    // ============================================================== drawing

    pub fn draw_world(&self, level: &Level, sp: &Sprites, glow: &Texture2D, add: &Material) {
        let t = self.time;
        // airbase: pads and the building
        for (k, pad) in self.pads.iter().enumerate() {
            // start pads: purple, green, P1, P2; the last two are always P1 and P2
            let n = self.pads.len();
            let role = if k + 2 >= n { 2 + k + 2 - n } else { k % 4 };
            let c = [Color::new(0.75, 0.5, 1.0, 1.0), Color::new(0.4, 1.0, 0.5, 1.0), crate::hud::player_color(0), crate::hud::player_color(1)][role];
            draw_rectangle(pad.x - 34.0, pad.y - 3.0, 68.0, 3.0, Color::new(0.16, 0.15, 0.24, 1.0));
            draw_rectangle(pad.x - 34.0, pad.y - 3.0, 68.0, 1.0, c);
            draw_rectangle(pad.x - 30.0, pad.y - 4.0, 4.0, 1.0, Color::new(1.0, 0.9, 0.4, 1.0));
            draw_rectangle(pad.x + 26.0, pad.y - 4.0, 4.0, 1.0, Color::new(1.0, 0.9, 0.4, 1.0));
        }
        let last = self.buildings.len().saturating_sub(1);
        for (bi, &b) in self.buildings.iter().enumerate() {
            // the door opens as the pilots reach it (only the last building takes them in)
            let near = if bi < last { f32::MAX } else { self.walkers.iter().filter(|w| !w.inside && w.delay <= 0.0).map(|w| b.x - w.x).fold(f32::MAX, f32::min) };
            let frame = if near < 30.0 { 2 } else if near < 70.0 { 1 } else { 0 };
            let h = sp.building.size(1.0).y;
            sp.building.draw(0, frame, b.x, b.y - h / 2.0 + 1.0, 1.0, 0.0, false, WHITE);
        }
        // the gate in the base wall slides up into the roof
        if !level.gates.is_empty() {
            let mut cols: Vec<usize> = level.gates.iter().map(|g| g.0).collect();
            cols.sort();
            cols.dedup();
            for c in cols {
                let open = if level.tall { self.doors.iter().find(|d| d.0 == c).map_or(0.0, |d| d.1) } else { self.gate_t };
                if open >= 1.0 || (c as f32 * TILE) < self.cam_x - TILE || (c as f32 * TILE) > self.cam_x + SCREEN_W {
                    continue;
                }
                let rs: Vec<usize> = level.gates.iter().filter(|g| g.0 == c).map(|g| g.1).collect();
                let y0 = (*rs.iter().min().unwrap() + 1) as f32 * TILE;
                let y1 = (*rs.iter().max().unwrap() + 2) as f32 * TILE;
                let bot = y1 - (y1 - y0) * ease(open);
                let x = c as f32 * TILE;
                draw_rectangle(x, y0, TILE, bot - y0, Color::new(0.3, 0.3, 0.4, 1.0));
                let mut yy = y0 + 6.0;
                while yy < bot - 6.0 {
                    draw_rectangle(x + 2.0, yy, TILE - 4.0, 2.0, Color::new(0.45, 0.46, 0.58, 1.0));
                    yy += 10.0;
                }
                let mut k = 0;
                while (k as f32) * 4.0 < TILE {
                    let col = if k % 2 == 0 { Color::new(1.0, 0.8, 0.25, 1.0) } else { Color::new(0.15, 0.14, 0.2, 1.0) };
                    draw_rectangle(x + k as f32 * 4.0, bot - 5.0, 4.0, 5.0, col);
                    k += 1;
                }
                draw_rectangle(x, y0, 1.0, bot - y0, Color::new(0.7, 0.7, 0.8, 1.0));
            }
        }
        if let Some(w) = self.bank_wreck {
            sp.bank.draw(0, 8, w.x, w.y, 1.0, 0.0, true, WHITE);
        }
        self.draw_bases(sp, t);
        // hoist sites
        for s in &self.sites {
            if s.kind == HoistKind::Base {
                continue; // drawn with its base
            }
            if !self.site_active(s) || self.midge && s.lift >= 1.0 {
                continue; // (level 3: being carried by a pilot on foot, drawn below)
            }
            let rope_y = s.y - (s.y - self.hoist_belly_y(s)) * s.lift;
            let ex = &sp.ex;
            let sheet = match s.kind {
                HoistKind::Pilot => &ex.pilot[s.var.min(1)],
                HoistKind::Cache => &ex.cache,
                HoistKind::Fuel => &ex.fuel[2],
                HoistKind::Gallium | HoistKind::Base => &sp.gallium,
                HoistKind::Shield => &sp.shield_crate[s.owner.unwrap_or(0)],
            };
            let f = match s.kind {
                HoistKind::Pilot => ((t * 3.0) as usize) % 2,
                HoistKind::Gallium => ((t * 6.0) as usize) % 4,
                HoistKind::Shield => ((t * 6.0) as usize) % 4,
                _ => 0,
            };
            let h = sheet.size(1.0).y;
            sheet.draw(0, f, s.x, rope_y - h / 2.0 + 1.0, 1.0, 0.0, false, WHITE);
            // crane hint when a ship is in range
            if s.lift == 0.0 {
                for p in &self.players {
                    if p.alive && p.hoist.is_none() && s.owner.map_or(true, |o| o == p.id) {
                        let belly = p.local(BELLY, self.cfg.scale);
                        let in_range = if self.midge {
                            (p.x - s.x).abs() < WALK_REACH && belly.y < s.y && s.y - belly.y < 120.0
                        } else {
                            (belly.x - s.x).abs() < 30.0 && belly.y < s.y && s.y - belly.y < self.cfg.hoist_height
                        };
                        if in_range && ((t * 4.0) as i32) % 2 == 0 {
                            let c = if p.id == 0 { Color::new(0.35, 0.92, 1.0, 1.0) } else { Color::new(1.0, 0.42, 0.92, 1.0) };
                            crate::pixel::draw_text_px_centered(if self.midge { "LAND" } else { "CRANE" }, s.x, s.y - h - 14.0, 1.0, c, Some(Color::new(0.05, 0.03, 0.1, 1.0)));
                            draw_triangle(vec2(s.x - 3.0, s.y - h - 7.0), vec2(s.x + 3.0, s.y - h - 7.0), vec2(s.x, s.y - h - 3.0), c);
                        }
                    }
                }
            }
        }
        // Mars scenery (not solid): domes, turning dishes, rocket gantries
        for th in level.things.iter().filter(|t| matches!(t.ch, 'u' | 'y' | 'x')) {
            let x = th.x();
            if x < self.cam_x - 80.0 || x > self.cam_x + SCREEN_W + 80.0 {
                continue;
            }
            let g = level.ground_at(x, th.y());
            let (sheet, f) = match th.ch {
                'u' => (&sp.dome, 0),
                'y' => (&sp.dish, ((t * 1.5 + th.col as f32) as usize) % 4),
                _ => (&sp.gantry, ((t * 2.0) as usize) % 2),
            };
            let h = sheet.size(1.0).y;
            sheet.draw(0, f, x, g - h / 2.0 + 1.0, 1.0, 0.0, false, WHITE);
        }
        // solar panels (level 4)
        for pn in self.panels.iter().filter(|p| !p.dead && p.x > self.cam_x - 60.0 && p.x < self.cam_x + SCREEN_W + 60.0) {
            let f = if pn.lit > 0.0 { 4 } else { ((t * 3.0 + pn.x * 0.01) as usize) % 4 };
            // sheet rows 0-8: slopes of 0-160 degrees in steps of 20; row 9: 45 degrees
            let row = if pn.slope == 45.0 { 9 } else { (pn.slope / 20.0) as usize };
            sp.solar[pn.roof as usize].draw(row, f, pn.x, pn.y, 1.0, 0.0, false, WHITE);
        }
        // enemies
        for e in &self.enemies {
            if !e.dead {
                self.draw_enemy(e, level, sp);
            }
        }
        // clouds (the flight home over the mountain)
        for th in level.things.iter().filter(|t| t.ch == '*') {
            let x = th.x();
            if x > self.cam_x - 120.0 && x < self.cam_x + SCREEN_W + 120.0 {
                let c = &sp.clouds[1 + th.col % 3];
                c.draw(0, 0, x, th.y() + (t * 0.5 + th.col as f32).dsin() * 3.0, 2.0, 0.0, false, Color::new(1.0, 1.0, 1.0, 0.95));
            }
        }
        // teammates and walking pilots
        for m in &self.mates {
            let rot = if m.state == 2 || m.state == 0 { 0.03 * (m.anim * 2.0).dsin() } else { 0.0 };
            let frame = ((m.anim * 24.0) as usize) % 8;
            if m.gear > 0.0 {
                sp.gear.draw(0, ((m.gear * 4.0).round() as usize).min(4), m.x, m.y, self.cfg.scale, rot, m.face_left, WHITE);
            }
            if m.state == 1 || (m.state == 6 && m.t < 0.5) {
                // turning round: squash to nothing and back
                let k = ((m.t / 0.5) * PI).dcos().abs().max(0.05);
                let sz = sp.mates[m.id].size(self.cfg.scale);
                draw_texture_ex(
                    &sp.mates[m.id].tex,
                    m.x - sz.x * k / 2.0,
                    m.y - sz.y / 2.0,
                    WHITE,
                    DrawTextureParams { dest_size: Some(vec2(sz.x * k, sz.y)), source: Some(Rect::new(frame as f32 * 400.0, 0.0, 400.0, 240.0)), flip_x: m.face_left, ..Default::default() },
                );
            } else {
                sp.mates[m.id].draw(0, frame, m.x, m.y, self.cfg.scale, rot, m.face_left, WHITE);
            }
        }
        for (p, v, id) in &self.mate_shots {
            let c = if *id == 0 { Color::new(0.85, 0.5, 1.0, 1.0) } else { Color::new(0.5, 1.0, 0.55, 1.0) };
            let d = v.normalize_or_zero() * 9.0;
            draw_line(p.x - d.x, p.y - d.y, p.x, p.y, 3.0, Color::new(c.r, c.g, c.b, 0.45));
            draw_line(p.x - d.x, p.y - d.y, p.x, p.y, 1.5, WHITE);
        }
        // pickups
        for pk in &self.pickups {
            let blink = pk.t > self.cfg.pickup_life - 2.0 && ((pk.t * 10.0) as i32) % 2 == 0;
            if !blink {
                let y = pk.y + (pk.t * 3.0).dsin() * 3.0;
                sp.pickups[pk.owner].draw(pk.kind as usize, ((t * 8.0) as usize) % 4, pk.x, y, 1.0, 0.0, false, WHITE);
            }
        }
        // bombs
        for b in &self.bombs {
            let f = ((b.pitch / 10.0).round().clamp(0.0, 12.0)) as usize;
            sp.torpedo[b.owner].draw(0, f, b.x, b.y, 0.7, 0.0, false, WHITE);
        }
        // enemy shots
        for s in &self.shots {
            let rot = s.vy.datan2(s.vx);
            match s.kind {
                ShotKind::Bullet => sp.e_bullet.draw(0, ((t * 20.0) as usize) % 2, s.x, s.y, 1.0, rot + PI, false, WHITE),
                ShotKind::Shell | ShotKind::Flak { .. } => sp.shell.draw(0, ((t * 20.0) as usize) % 2, s.x, s.y, 1.0, rot + PI, false, WHITE),
                ShotKind::Rocket => sp.rocket.draw(0, ((t * 20.0) as usize) % 4, s.x, s.y, 1.0, rot + PI, false, WHITE),
                ShotKind::FlakBurst => {}
            }
        }
        // players (P2 drawn above P1; fades when the ships overlap)
        for i in 0..2 {
            self.draw_player(i, level, sp);
        }
        // level 3: pilots out on foot fetching a load
        for p in &self.players {
            let (Some((x, carrying)), Some((k, _))) = (p.walker, p.hoist) else { continue };
            let site = &self.sites[k];
            let dir = if carrying { (p.x - site.x).signum() } else { (site.x - p.x).signum() };
            let ph = sp.pilot_walk.size(1.0).y;
            let gy = level.ground_at(x, site.y - 20.0);
            let still = (x - site.x).abs() < 0.5 && !carrying;
            let f = if still { 0 } else { ((t * 14.0) as usize) % 6 };
            sp.pilot_walk.draw(p.id, f, x, gy - ph / 2.0, 1.0, 0.0, dir < 0.0, WHITE);
            if carrying {
                let ex = &sp.ex;
                let sheet = match site.kind {
                    HoistKind::Pilot => &ex.pilot[site.var.min(1)],
                    HoistKind::Cache => &ex.cache,
                    HoistKind::Fuel => &ex.fuel[2],
                    HoistKind::Gallium | HoistKind::Base => &sp.gallium,
                    HoistKind::Shield => &sp.shield_crate[p.id],
                };
                let sc = 0.55;
                let h = sheet.size(sc).y;
                sheet.draw(0, 0, x, gy - ph + 4.0 - h / 2.0, sc, 0.0, false, WHITE);
            }
        }
        for w in &self.walkers {
            if w.inside {
                continue;
            }
            let f = if w.delay > 0.0 { 0 } else { ((w.t * 14.0) as usize) % 6 };
            sp.pilot_walk.draw(w.who, f, w.x, w.y, 1.0, 0.0, false, WHITE);
        }

        // player bullets
        for b in &self.bullets {
            if b.proton {
                sp.proton.draw(0, ((t * 20.0) as usize) % 3, b.x, b.y, 1.0, b.vy.datan2(b.vx), false, WHITE);
            } else {
                sp.bullet[b.owner].draw(0, ((t * 30.0) as usize) % 2, b.x, b.y, 1.0, b.vy.datan2(b.vx), false, WHITE);
            }
        }
        // explosions (normal blend) and smoke
        for a in &self.fx.anims {
            if a.t < 0.0 {
                continue;
            }
            let f = (a.t / a.frame_time) as usize;
            match a.kind {
                AnimKind::Explosion => sp.explosion.draw(0, f.min(7), a.x, a.y, a.scale, a.rot, false, WHITE),
                AnimKind::GroundBlast => sp.ground_blast.draw(0, f.min(7), a.x, a.y, a.scale, 0.0, false, WHITE),
                AnimKind::Flak => sp.flak.draw(0, f.min(5), a.x, a.y, a.scale, 0.0, false, WHITE),
                AnimKind::BoulderBreak => sp.boulder_break.draw(0, f.min(6), a.x, a.y, a.scale, 0.0, false, WHITE),
            }
        }
        self.fx.draw_solid();

        // ---------- additive glow pass ----------
        gl_use_material(add);
        let g = |x: f32, y: f32, r: f32, c: Color| {
            draw_texture_ex(glow, x - r, y - r, c, DrawTextureParams { dest_size: Some(vec2(r * 2.0, r * 2.0)), ..Default::default() });
        };
        let pc = [Color::new(0.3, 0.9, 1.0, 1.0), Color::new(1.0, 0.35, 0.9, 1.0)];
        self.draw_domes();
        for b in &self.bullets {
            let mut c = pc[b.owner];
            c.a = 0.55;
            g(b.x, b.y, 12.0, c);
        }
        for s in &self.shots {
            match s.kind {
                ShotKind::FlakBurst => {}
                ShotKind::Rocket => g(s.x, s.y, 14.0, Color::new(1.0, 0.5, 0.2, 0.6)),
                _ => g(s.x, s.y, 9.0, Color::new(1.0, 0.4, 0.5, 0.6)),
            }
        }
        for pk in &self.pickups {
            let mut c = pc[pk.owner];
            c.a = 0.35 + 0.15 * (t * 6.0).dsin();
            g(pk.x, pk.y, 22.0, c);
        }
        for a in &self.fx.anims {
            if a.t >= 0.0 {
                if a.kind != AnimKind::BoulderBreak {
                    let k = 1.0 - (a.t / (a.frame_time * 8.0)).min(1.0);
                    g(a.x, a.y, 30.0 * a.scale, Color::new(1.0, 0.6, 0.25, 0.5 * k));
                }
            }
        }
        // muzzle flashes
        for p in &self.players {
            if p.alive && p.muzzle_t > 0.0 {
                let tip = p.local(GUN_TIP, self.cfg.scale);
                sp.muzzle.draw(p.id, ((t * 40.0) as usize) % 3, tip.x + 3.0, tip.y, 1.0, p.tilt.to_radians(), false, WHITE);
                g(tip.x, tip.y, 14.0, pc[p.id]);
            }
            // player laser beam
            if let Some(end) = p.laser_end {
                let tip = p.local(GUN_TIP, self.cfg.scale);
                let seg: f32 = 40.0;
                let f = ((t * 30.0) as usize) % 4;
                // about to overheat: the hot beam; level 2: green
                let hot = p.laser_hold > self.cfg.laser_overheat - 0.5;
                let (beam, head, gc) = if hot {
                    (&sp.laser_hot, &sp.laser_head_hot, Color::new(1.0, 0.5, 0.2, 1.0))
                } else if p.laser_green {
                    (&sp.laser_green, &sp.laser_head_green, Color::new(0.3, 1.0, 0.4, 1.0))
                } else {
                    (&sp.laser[p.id], &sp.laser_head[p.id], pc[p.id])
                };
                // one straight run from bend to bend
                let mut from = tip;
                for &to in p.laser_bends.iter().chain(std::iter::once(&end)) {
                    let len = (to - from).length();
                    let dir = (to - from).normalize_or_zero();
                    let rot = dir.y.datan2(dir.x);
                    let mut d = 0.0;
                    while d < len {
                        let w = seg.min(len - d);
                        let q = from + dir * d;
                        beam.draw_stretch(0, f, q.x, q.y - 5.0, w, 10.0, rot, q, WHITE);
                        d += seg;
                    }
                    if to != end {
                        g(to.x, to.y, 24.0, gc);
                    }
                    from = to;
                }
                head.draw(0, f % 3, end.x, end.y, 1.2, 0.0, false, WHITE);
                g(end.x, end.y, 18.0, gc);
            }
            // thruster glow
            if p.alive {
                let jet = p.local(vec2(-72.0, -6.0), self.cfg.scale);
                g(jet.x, jet.y, 14.0 + (t * 30.0).dsin() * 2.0, Color::new(pc[p.id].r, pc[p.id].g, pc[p.id].b, 0.45));
            }
        }
        // enemy lasers and telegraphs
        for &(a, b, alpha) in &self.lasers {
            if alpha < 0.0 {
                // the laser bank's beams
                let f = ((t * 20.0) as usize) % 2;
                let mut x = a.x;
                while x < b.x {
                    let w = 16.0f32.min(b.x - x);
                    sp.bank_beam.draw_stretch(0, f, x, a.y - 5.0, w, 10.0, 0.0, vec2(x, a.y), WHITE);
                    x += 16.0;
                }
                g(a.x, a.y, 14.0, Color::new(1.0, 0.3, 0.3, 0.8));
                g(b.x, b.y, 16.0, Color::new(1.0, 0.4, 0.4, 0.8));
                continue;
            }
            let d = b - a;
            let len = d.length();
            let ang = d.y.datan2(d.x);
            let f = ((t * 30.0) as usize) % 4;
            let mut l = 0.0;
            while l < len {
                let w = 40.0f32.min(len - l);
                let p0 = a + d / len * l;
                sp.e_laser.draw_stretch(0, f, p0.x, p0.y - 5.0, w, 10.0, ang, p0, Color::new(1.0, 1.0, 1.0, 0.5 + alpha * 0.5));
                l += 40.0;
            }
            g(b.x, b.y, 16.0, Color::new(1.0, 0.3, 0.5, 0.8));
        }
        for &p in &self.telegraphs {
            let k = 0.5 + 0.5 * (t * 30.0).dsin();
            g(p.x, p.y, 10.0 + 8.0 * k, Color::new(1.0, 0.3, 0.4, 0.8));
        }
        // shields glow a little
        for p in &self.players {
            if p.alive && p.shield > 0.0 {
                let mut c = if self.gallium_shield { crate::hud::GALLIUM[p.id] } else { pc[p.id] };
                c.a = 0.18;
                g(p.x + 8.0, p.y - 2.0, 80.0, c);
            }
        }
        // level 2 fighters: the nose glows before they fire
        for e in &self.enemies {
            if e.kind == Kind::Fighter && e.state == 11 && !e.dead {
                let face = if e.ang.dcos() < 0.0 { -1.0 } else { 1.0 };
                let charge = (1.0 - e.cd / self.cfg.l2_fighter_warn).clamp(0.0, 1.0);
                let step = ((charge * 4.0) as usize).min(3);
                sp.fighter_glow.draw(0, step, e.x + face * 33.0, e.y, 1.0, 0.0, face > 0.0, WHITE);
                g(e.x + face * 33.0, e.y, 8.0 + 10.0 * charge, Color::new(1.0, 0.35, 0.3, 0.6));
            }
        }
        // the laser bank's core glows
        for e in &self.enemies {
            if e.kind == Kind::Bank && !e.dead {
                g(e.x - 4.0, e.y, 30.0 + 4.0 * (t * 10.0).dsin(), Color::new(1.0, 0.55, 0.2, 0.55));
            }
        }
        self.fx.draw_glow(glow);
        gl_use_default_material();

        // hoist ropes
        for p in self.players.iter().filter(|_| !self.midge) {
            if let Some((s, _)) = p.hoist {
                let belly = p.local(BELLY, self.cfg.scale);
                let site = &self.sites[s];
                let y = site.y - (site.y - belly.y) * site.lift - 16.0;
                draw_line(belly.x, belly.y, site.x, y, 1.0, Color::new(0.85, 0.85, 0.95, 1.0));
            }
        }

        // clouds in front of everything: ships inside them are hidden
        for st in &self.storms {
            if st.x < self.cam_x - 500.0 || st.x > self.cam_x + SCREEN_W + 500.0 {
                continue;
            }
            if st.strike_t > 0.0 {
                // the bolt hangs from the cloud's underside
                sp.lightning[st.bolt].draw(0, 0, st.strike_x, st.y + 85.0 + 190.0, 2.0, 0.0, false, WHITE);
            }
            let k = ((st.x / TILE) as usize) % 2;
            let flash = if st.strike_t > 0.15 { 1.0 } else { 0.9 };
            sp.thunder[k].draw(0, 0, st.x, st.y + 30.0, 2.0, 0.0, false, Color::new(flash, flash, flash, 0.96));
        }
        for &(x0, x1, under) in &self.overcast {
            if x1 < self.cam_x - 100.0 || x0 > self.cam_x + SCREEN_W + 100.0 {
                continue;
            }
            draw_overcast(sp, x0, x1, under, self.cam_x, t);
        }
    }

    fn hoist_belly_y(&self, s: &Site) -> f32 {
        // where the lifted pilot/crate ends up (under whichever ship is hoisting it)
        for p in &self.players {
            if let Some((k, _)) = p.hoist {
                if std::ptr::eq(&self.sites[k], s) {
                    return p.local(BELLY, self.cfg.scale).y + 16.0;
                }
            }
        }
        s.y
    }

    /// Level 5: each base's pad, and the canister going down to it on the crane.
    fn draw_bases(&self, sp: &Sprites, t: f32) {
        let ink = Some(Color::new(0.05, 0.03, 0.1, 1.0));
        for s in self.sites.iter().filter(|s| s.kind == HoistKind::Base && s.x > self.cam_x - 200.0 && s.x < self.cam_x + SCREEN_W + 200.0) {
            let b = &self.bases[s.var];
            let c = if b.locked() { Color::new(1.0, 0.3, 0.25, 1.0) } else { crate::hud::GALLIUM[0] };
            draw_rectangle(s.x - 26.0, s.y - 4.0, 52.0, 4.0, Color::new(0.13, 0.13, 0.2, 1.0));
            draw_rectangle(s.x - 26.0, s.y - 4.0, 52.0, 1.0, c);
            for k in 0..4 {
                let on = b.up > 0.0 || (t * 4.0) as usize % 4 == k;
                draw_rectangle(s.x - 23.0 + k as f32 * 14.0, s.y - 3.0, 4.0, 2.0, Color::new(c.r, c.g, c.b, if on { 1.0 } else { 0.3 }));
            }
            let h = sp.gallium.size(1.0).y;
            let f = ((t * 6.0) as usize) % 4;
            let top = self.hoist_belly_y(s);
            if b.up > 0.0 || s.lift > 0.0 {
                // on the pad, or on its way down from the belly
                let y = if b.up > 0.0 { s.y - 3.0 } else { top + (s.y - 3.0 - top) * s.lift };
                sp.gallium.draw(0, f, s.x, y - h / 2.0, 1.0, 0.0, false, WHITE);
                continue;
            }
            // a marker over the pad, and what to do there
            let y = s.y - 30.0 + (t * 4.0).dsin() * 3.0;
            draw_triangle(vec2(s.x - 7.0, y - 9.0), vec2(s.x + 7.0, y - 9.0), vec2(s.x, y), c);
            crate::pixel::draw_text_px_centered(if b.locked() { "ENEMY HELD" } else { "GALLIUM" }, s.x, y - 20.0, 1.0, c, ink);
            let near = self.players.iter().any(|p| {
                let belly = p.local(BELLY, self.cfg.scale);
                p.alive && p.hoist.is_none() && (belly.x - s.x).abs() < 30.0 && belly.y < s.y && s.y - belly.y < self.cfg.hoist_height
            });
            if near && !b.locked() && ((t * 4.0) as i32) % 2 == 0 {
                crate::pixel::draw_text_px_centered("CRANE", s.x, y - 30.0, 1.0, WHITE, ink);
            }
        }
    }

    /// The bases' shield domes (in the additive glow pass).
    fn draw_domes(&self) {
        let g = crate::hud::GALLIUM[0];
        let col = |a: f32| Color::new(g.r, g.g, g.b, a);
        let linked = !self.bases.is_empty() && self.bases.iter().all(|b| b.up > 1.5);
        for b in self.bases.iter().filter(|b| b.up > 0.0 && b.x > self.cam_x - 200.0 && b.x < self.cam_x + SCREEN_W + 200.0) {
            let r = DOME_R * ease(b.up.min(1.0));
            let n = 40;
            let at = |i: usize, r: f32| {
                let a = PI + PI * i as f32 / n as f32;
                vec2(b.x + r * a.dcos() * 1.15, b.y + r * a.dsin())
            };
            let flash = (1.5 - b.up).max(0.0);
            for i in 0..n {
                let ripple = 0.8 + 0.2 * (self.time * 3.0 - i as f32 * 0.5).dsin();
                draw_triangle(vec2(b.x, b.y), at(i, r), at(i + 1, r), col(0.05 + 0.12 * flash));
                for (d, a) in [(0.0, 0.75), (-3.0, 0.3), (-7.0, 0.15)] {
                    let (p, q) = (at(i, r + d), at(i + 1, r + d));
                    draw_line(p.x, p.y, q.x, q.y, 2.0, col(a * ripple));
                }
            }
            if linked {
                // the shields join up: beams both ways along the line
                let y = b.y - r;
                let reach = ((b.up - 1.5) * 900.0).min(SCREEN_W);
                for (w, a) in [(12.0, 0.15), (5.0, 0.35), (2.0, 0.9)] {
                    let w = w * (0.85 + 0.15 * (self.time * 20.0).dsin());
                    draw_line(b.x - reach, y, b.x + reach, y, w, col(a));
                    draw_line(b.x, y, b.x, y - reach * 0.6, w, col(a));
                }
            }
        }
    }

    fn draw_player(&self, i: usize, _level: &Level, sp: &Sprites) {
        let p = &self.players[i];
        if !p.joined || !p.alive {
            return;
        }
        if p.invuln > 0.0 && ((p.invuln * 12.0) as i32) % 2 == 0 {
            return;
        }
        let cfg = &self.cfg;
        let rot = p.rot();
        // overlap fade: P2 drawn on top fades when the ships overlap a lot
        let mut alpha = 1.0;
        if i == 1 && self.players[0].alive {
            let (a, b) = (&self.players[0], p);
            let (w, h) = (130.0 * cfg.scale, 50.0 * cfg.scale);
            let ox = (w - (a.x - b.x).abs()).max(0.0);
            let oy = (h - (a.y - b.y).abs()).max(0.0);
            if ox * oy / (w * h) > cfg.overlap_fade {
                alpha = cfg.top_alpha;
            }
        }
        let col = Color::new(1.0, 1.0, 1.0, alpha);
        // mounted torpedo under the stub wing (drawn first so the wing hides the reload)
        let ready_at = cfg.reload_delay;
        if p.reload_t >= ready_at && !p.falling {
            let k = ((p.reload_t - ready_at) / cfg.reload_time).min(1.0);
            let ease = 1.0 - (1.0 - k).powi(3);
            let bounce = if k >= 1.0 { ((p.reload_t - ready_at - cfg.reload_time) / 0.12).min(1.0) } else { 0.0 };
            let off = -cfg.reload_slide * (1.0 - ease) + (bounce * PI).dsin() * 1.0;
            let m = p.local(BOMB_MOUNT + vec2(0.0, off), cfg.scale);
            sp.torpedo[i].draw(0, 0, m.x, m.y, 0.7, rot, false, col);
        }
        // the ship: row 0 = flying, 1 = rescue (crew door), 3 = cargo ramp
        let row = match p.hoist {
            Some((s, _)) => {
                if self.sites[s].kind == HoistKind::Pilot { 1 } else { 3 }
            }
            None => 0,
        };
        let frame = ((p.anim * 24.0) as usize) % 8;
        let bob = if p.move_x.abs() < 0.1 && p.gear <= 0.0 { (p.anim * 3.0).dsin() * 1.0 } else { 0.0 };
        if p.gear > 0.0 {
            sp.gear.draw(0, ((p.gear * 4.0).round() as usize).min(4), p.x, p.y + bob, cfg.scale, rot, false, col);
        }
        if p.small {
            // the KX-M Midge: 4 frames, row 1 while the proton pods fire
            let f = ((p.anim * 12.0) as usize) % 4;
            let r = if p.muzzle_t > -0.05 { 1 } else { 0 };
            // turning round: the ship rolls over, narrowing to edge-on and widening the other
            // way, with a little hop and the far (darker) side showing past halfway
            let u = 1.0 - p.turn_t / TURN_S;
            let (sx, lift, shade) = if p.turn_t > 0.0 {
                ((PI * u).dcos().abs().max(0.08), -(PI * u).dsin() * 7.0, 1.0 - 0.35 * (PI * u).dsin())
            } else {
                (1.0, 0.0, 1.0)
            };
            let c2 = Color::new(col.r * shade, col.g * shade, col.b * shade, col.a);
            let y = p.y + bob + lift;
            sp.midge[i].draw_squash(r, f, p.x, y, 1.0, sx, rot, p.face < 0.0, c2);
            if p.shield > 0.0 {
                let f = if p.shield_flash > 0.0 { 8 } else { ((p.anim * 12.0) as usize) % 8 };
                let a = 0.55 + 0.45 * p.shield;
                sp.shield[i].draw(0, f, p.x, y, 0.42, rot, p.face < 0.0, Color::new(1.0, 1.0, 1.0, a * alpha));
            }
            return;
        }
        sp.kx2[i].draw(row, frame, p.x, p.y + bob, cfg.scale, rot, false, col);
        // lives digit on the hull
        let d = p.lives.clamp(0, 9) as f32;
        let dp = p.local(LIVES_DIGIT, cfg.scale);
        let (dw, dh) = (3.0 * cfg.scale, 5.0 * cfg.scale);
        draw_texture_ex(
            &sp.hull_digits,
            dp.x - dw / 2.0,
            dp.y - dh / 2.0 + bob,
            col,
            DrawTextureParams { dest_size: Some(vec2(dw, dh)), source: Some(Rect::new(d * 6.0, 0.0, 6.0, 10.0)), rotation: rot, ..Default::default() },
        );
        // shield force field
        if p.shield > 0.0 {
            let f = if p.shield_flash > 0.0 { 8 } else { ((p.anim * 12.0) as usize) % 8 };
            let a = 0.55 + 0.45 * p.shield;
            (if self.gallium_shield { &sp.shield_gallium } else { &sp.shield })[i].draw(0, f, p.x, p.y + bob, cfg.scale, rot, false, Color::new(1.0, 1.0, 1.0, a * alpha));
        }
        if self.god && crate::platform::option("TK_SHOW_HITBOX").is_some() {
            let (c, h) = p.hitbox(cfg);
            draw_rectangle_lines(c.x - h.x, c.y - h.y, h.x * 2.0, h.y * 2.0, 1.0, RED);
        }
    }

    fn draw_enemy(&self, e: &Enemy, level: &Level, sp: &Sprites) {
        let t = self.time;
        let w = WHITE;
        let ex = &sp.ex;
        let anim4 = ((e.t * 10.0) as usize) % 4;
        match e.kind {
            Kind::Fuel => ground_draw(&ex.fuel[e.var.min(1)], 0, e, false),
            Kind::Flak => ground_draw(&ex.flak, if e.fire_t > 0.0 { 1 } else { 0 }, e, false),
            Kind::Radar => ground_draw(&ex.radar[e.var.min(1)], ((t * 4.0) as usize) % 4, e, false),
            Kind::Turret => {
                let v = e.var.min(2);
                let body = &ex.turret[v];
                let bs = body.size(1.0);
                // hang from the roof: top of the sprite at the top of the hitbox
                let (top_x, top_y) = (e.x - bs.x / 2.0, e.y - e.kind.half().1);
                let mount = vec2(top_x, top_y) + ex.turret_mount[v] * 0.5;
                let gun = &ex.turret_gun[v];
                let gs = gun.size(1.0);
                let piv = ex.turret_pivot[v] * 0.5;
                gun.draw_stretch(0, 0, mount.x - piv.x, mount.y - piv.y, gs.x, gs.y, e.aim, mount, w);
                let glow = e.state == 1 && ((t * 16.0) as i32) % 2 == 0;
                body.draw(0, if glow { 1 } else { 0 }, e.x, top_y + bs.y / 2.0, 1.0, 0.0, false, w);
            }
            Kind::Mine => ex.mine[e.var.min(1)].draw(0, ((t * 3.0) as usize) % 2, e.x, e.y, 1.0, 0.0, false, w),
            Kind::Rock => {
                let r = &ex.rock[e.var.min(2)];
                let top = e.y - e.kind.half().1;
                r.draw(0, 0, e.x, top + r.size(1.0).y / 2.0, 1.0, if e.state == 1 { (e.t * 3.0).dsin() * 0.3 } else { 0.0 }, false, w);
            }
            Kind::Rocket => {
                if e.state == 0 {
                    let gy = level.ground_at(e.x, e.y);
                    draw_rectangle(e.x - 8.0, gy - 4.0, 16.0, 4.0, Color::new(0.35, 0.35, 0.45, 1.0));
                    draw_rectangle(e.x - 8.0, gy - 4.0, 16.0, 1.0, Color::new(0.7, 0.7, 0.8, 1.0));
                }
                sp.rocket.draw(0, anim4, e.x, e.y, 1.0, -PI / 2.0, false, w);
                if e.state > 0 {
                    // exhaust
                    draw_rectangle(e.x - 1.5, e.y + 11.0, 3.0, 4.0 + (t * 40.0).dsin().abs() * 4.0, Color::new(1.0, 0.8, 0.3, 1.0));
                }
            }
            Kind::Tank => {
                let f = ((e.dist / 3.0) as usize) % 4;
                sp.tank.draw(e.elev.min(2), f, e.x, e.y - 3.0, 1.0, e.ang, e.flip, w);
            }
            Kind::Truck => {
                let f = ((e.dist / 3.0) as usize) % 4;
                let row = if e.cd > 0.5 { 1 } else { 0 };
                sp.truck.draw(row, f, e.x, e.y - 3.0, 1.0, e.ang, e.flip, w);
            }
            Kind::Tower => {
                let f = ((e.aim / 30.0).round().clamp(0.0, 6.0)) as usize;
                sp.tower.draw(if e.fire_t > 0.0 { 1 } else { 0 }, f, e.x, e.y - 4.0, 1.0, 0.0, false, w);
            }
            Kind::Pad => {
                sp.pad.draw(0, 0, e.x, e.y, 1.0, 0.0, false, w);
                if e.n < self.cfg.drone_launches && e.cd <= 0.0 {
                    sp.drone.draw(0, anim4, e.x, e.y - 14.0, 1.0, 0.0, false, w);
                }
            }
            Kind::Drone => sp.drone.draw(0, ((e.t * 20.0) as usize) % 4, e.x, e.y, 1.0, 0.0, e.flip, w),
            Kind::Fighter if self.level_no >= 2 => {
                // facing whichever way it's flying, tilted a little with its climb
                let left = e.ang.dcos() < 0.0;
                let tilt = if left { e.ang - PI } else { e.ang };
                let tilt = (tilt + PI).rem_euclid(2.0 * PI) - PI;
                sp.fighter_l2.draw(0, anim4, e.x, e.y, 1.0, tilt.clamp(-0.25, 0.25), !left, w);
            }
            Kind::Fighter => {
                let rot = e.ang - PI;
                sp.fighter.draw(if e.state == 1 { 1 } else { 0 }, anim4, e.x, e.y, 1.0, rot, false, w);
            }
            Kind::Whirler => {
                let f = ((e.t * 14.0) as usize + e.member) % 6;
                sp.whirler.draw(if e.flip { 1 } else { 0 }, f, e.x, e.y, 1.0, 0.0, false, w);
            }
            Kind::Balloon => sp.balloon.draw(0, anim4, e.x, e.y, 1.0, 0.0, false, w),
            Kind::HotAir => {
                // falling: the envelope is gone, so just the basket and a flame trail tumble down
                let f = if e.state >= 9 { 1 } else { ((e.t * 4.0) as usize) % 4 };
                let rot = if e.state >= 9 { 0.4 * e.ang.dsin() } else { 0.04 * (e.t * 0.8).dsin() };
                let c = if e.state >= 9 { Color::new(0.55, 0.4, 0.35, 1.0) } else { w };
                sp.hot_air.draw(e.var, f, e.x, e.y, 1.0, rot, false, c);
            }
            Kind::Spider => {
                if e.state < 2 {
                    // the thread from the roof
                    let roof = level.ceil_at(e.x, e.y);
                    draw_line(e.x, roof, e.x, e.y - 16.0, 1.0, Color::new(0.85, 0.85, 0.9, 0.8));
                    sp.spider.draw(1, ((e.t * 2.0) as usize) % 2, e.x, e.y, 1.0, 0.0, false, w);
                } else {
                    sp.spider.draw(0, ((e.t * 12.0) as usize) % 6, e.x, e.y - 4.0, 1.0, 0.0, e.flip, w);
                }
            }
            Kind::Boulder => sp.boulder.draw(0, ((-e.ang / (PI / 4.0)).rem_euclid(8.0)) as usize % 8, e.x, e.y, e.size, 0.0, false, w),
            Kind::Gate => {
                let (roof, floor) = (e.oy, e.dist);
                let em = &sp.gate_emitter;
                let eh = em.size(1.0).y;
                let lit = if e.state > 0 { 0 } else { 1 };
                if e.state > 0 {
                    let f = if e.state == 2 { ((t * 16.0) as usize) % 4 } else { 4 + ((t * 10.0) as usize) % 2 };
                    let bw = sp.gate_beam.size(1.0).x;
                    sp.gate_beam.draw_stretch(0, f, e.x - bw / 2.0, roof + eh * 0.6, bw, floor - roof - eh * 1.2, 0.0, Vec2::ZERO, w);
                }
                em.draw(0, lit, e.x, roof + eh / 2.0, 1.0, 0.0, false, w);
                draw_texture_ex(
                    &em.tex,
                    e.x - em.size(1.0).x / 2.0,
                    floor - eh,
                    w,
                    DrawTextureParams { dest_size: Some(em.size(1.0)), source: Some(Rect::new(lit as f32 * em.fw, 0.0, em.fw, em.fh)), flip_y: true, ..Default::default() },
                );
            }
            Kind::Crusher => {
                let travel = 90f32.min(e.dist - e.oy - 40.0).max(0.0);
                // the art's six frames: extension 0, .2, .45, .7, .9, 1 of 90 px
                let ext = e.fire_t * travel / 90.0;
                let f = [0.0, 0.2, 0.45, 0.7, 0.9, 1.0].iter().position(|&v| v >= ext - 0.08).unwrap_or(5);
                let sz = sp.crusher.size(1.0);
                sp.crusher.draw(0, f, e.x, e.oy + sz.y / 2.0, 1.0, 0.0, false, w);
            }
            Kind::Switch => sp.switch.draw(0, 0, e.x, e.y, 1.0, 0.0, false, w),
            Kind::Web => {
                // silky strands across the tile
                let c = Color::new(0.88, 0.9, 0.95, 0.75);
                let (x0, y0) = (e.x - 11.0, e.y - 11.0);
                for k in 0..4 {
                    let o = k as f32 * 7.0;
                    draw_line(x0 + o, y0, x0 + 22.0 - o, y0 + 22.0, 1.0, c);
                    draw_line(x0, y0 + o, x0 + 22.0, y0 + 22.0 - o, 1.0, c);
                }
                draw_rectangle(x0, y0, 22.0, 22.0, Color::new(0.85, 0.88, 0.95, 0.12));
            }
            Kind::Cart => {
                // its rail first
                let (a, b) = e.range;
                let mut x = a - 44.0;
                while x < b + 44.0 {
                    draw_texture_ex(&sp.rail, x, e.y + 10.0, w, DrawTextureParams { dest_size: Some(vec2(32.0, 8.0)), ..Default::default() });
                    x += 32.0;
                }
                sp.cart.draw(0, ((e.x / 6.0) as usize) % 4, e.x, e.y - 2.0, 1.0, 0.0, e.flip, w);
            }
            Kind::Blade => sp.blade.draw(e.flip as usize, ((e.t * 18.0) as usize + e.member) % 8, e.x, e.y, 1.0, 0.0, false, w),
            Kind::Cone => sp.cone.draw(e.flip as usize, ((e.t * 14.0) as usize + e.member) % 8, e.x, e.y, 1.0, 0.0, false, w),
            Kind::Panel => sp.panel.draw(e.flip as usize, ((e.t * 12.0) as usize + e.member * 2) % 8, e.x, e.y, 1.0, 0.0, false, w),
            Kind::Bank => {
                // drawn facing right (flipped): the core on the left is the weak spot
                let hp = self.cfg.bank_hp;
                let f = if self.bank_flash > 0.0 {
                    4 + ((t * 20.0) as usize) % 2
                } else if e.hits * 2 >= hp {
                    6 + ((t * 6.0) as usize) % 2
                } else {
                    ((t * 8.0) as usize) % 4
                };
                sp.bank.draw(0, f, e.x + 29.0, e.y + 2.0, 1.0, 0.0, true, w);
            }
            Kind::Chopper => {
                let frame = ((e.t * 24.0) as usize) % 4;
                ex.chopper.draw(0, frame, e.x, e.y, 1.0, 0.08 * (e.t * 2.0).dsin(), false, w);
            }
        }
    }

    /// The radio panel: who is talking (in their colour) and two lines of text.
    fn draw_radio(&self) {
        let Some((msg, t)) = &self.radio else { return };
        if *t < 0.0 {
            return;
        }
        let col = match msg[0].as_str() {
            "purple" => Color::new(0.8, 0.55, 1.0, 1.0),
            "green" => Color::new(0.45, 1.0, 0.55, 1.0),
            _ => Color::new(1.0, 0.9, 0.5, 1.0),
        };
        let slide = (t * 4.0).min(1.0) * ((5.0 - t) * 4.0).clamp(0.0, 1.0);
        let (w, h) = (330.0, 52.0);
        let x = SCREEN_W - w - 14.0;
        let y = HUD_H + 8.0 - (1.0 - slide) * 70.0;
        draw_rectangle(x, y, w, h, Color::new(0.03, 0.03, 0.08, 0.88));
        draw_rectangle_lines(x, y, w, h, 2.0, col);
        // a little speaker that pulses while they talk
        let r = 5.0 + 2.0 * (t * 12.0).dsin().abs();
        draw_circle(x + 18.0, y + 26.0, r, col);
        let who = format!("{} ONE", msg[0].to_uppercase());
        crate::pixel::draw_text_px(&who, x + 34.0, y + 6.0, 1.0, col, None);
        crate::pixel::draw_text_px(&msg[1], x + 34.0, y + 20.0, 1.0, WHITE, None);
        crate::pixel::draw_text_px(&msg[2], x + 34.0, y + 32.0, 1.0, WHITE, None);
    }

    pub fn draw_message(&self) {
        self.draw_radio();
        if let Some((m, t)) = &self.message {
            if *t > 0.3 || ((t * 20.0) as i32) % 2 == 0 {
                draw_text_px_centered(m, SCREEN_W / 2.0, 150.0, 3.0, Color::new(1.0, 0.95, 0.7, 1.0), Some(Color::new(0.1, 0.05, 0.2, 1.0)));
            }
        }
        match self.phase {
            Phase::Landing(_) if self.code_t > 0.0 => {
                let t = self.code_t;
                let sh = Some(Color::new(0.1, 0.05, 0.2, 1.0));
                draw_rectangle(SCREEN_W / 2.0 - 230.0, 100.0, 460.0, 200.0, Color::new(0.03, 0.02, 0.08, 0.82));
                draw_rectangle_lines(SCREEN_W / 2.0 - 230.0, 100.0, 460.0, 200.0, 2.0, Color::new(1.0, 0.82, 0.3, 1.0));
                draw_text_px_centered(&format!("LEVEL {} COMPLETE", self.level_no), SCREEN_W / 2.0, 116.0, 4.0, Color::new(1.0, 0.85, 0.3, 1.0), sh);
                if t > 0.6 {
                    for p in &self.players {
                        if p.joined {
                            let s = format!("{}UP  SCORE {:07}", p.id + 1, p.score);
                            draw_text_px_centered(&s, SCREEN_W / 2.0, 160.0 + p.id as f32 * 20.0, 2.0, crate::hud::player_color(p.id), None);
                        }
                    }
                }
                let next = self.level_no + 1;
                if t > 1.2 {
                    if let Some(&(_, code)) = LEVEL_CODES.iter().find(|c| c.0 == next) {
                        draw_text_px_centered(&format!("LEVEL {next} CODE"), SCREEN_W / 2.0, 214.0, 2.0, WHITE, sh);
                        let blink = t < 3.0 && ((t * 6.0) as i32) % 2 == 1;
                        if !blink {
                            draw_text_px_centered(code, SCREEN_W / 2.0, 234.0, 6.0, Color::new(0.4, 1.0, 0.5, 1.0), sh);
                        }
                        draw_text_px_centered(&format!("PRESS FIRE FOR LEVEL {next}"), SCREEN_W / 2.0, 280.0, 1.0, Color::new(0.8, 0.85, 1.0, 1.0), None);
                    } else {
                        // that was the last one
                        draw_text_px_centered("ALL FIVE BASES ARE SAFE", SCREEN_W / 2.0, 226.0, 3.0, crate::hud::GALLIUM[0], sh);
                        draw_text_px_centered("PRESS FIRE", SCREEN_W / 2.0, 280.0, 1.0, Color::new(0.8, 0.85, 1.0, 1.0), None);
                    }
                }
            }
            Phase::Clear(t) => {
                draw_text_px_centered("END OF LEVEL 2 PREVIEW", SCREEN_W / 2.0, 130.0, 4.0, Color::new(1.0, 0.85, 0.3, 1.0), Some(Color::new(0.2, 0.05, 0.1, 1.0)));
                if t > 1.0 {
                    draw_text_px_centered("MORE OF LEVEL 2 COMING SOON", SCREEN_W / 2.0, 180.0, 3.0, WHITE, Some(Color::new(0.1, 0.05, 0.2, 1.0)));
                }
                if t > 2.0 {
                    for p in &self.players {
                        if p.joined {
                            let s = format!("{}UP  SCORE {:07}", p.id + 1, p.score);
                            let c = if p.id == 0 { Color::new(0.4, 0.95, 1.0, 1.0) } else { Color::new(1.0, 0.45, 0.95, 1.0) };
                            draw_text_px_centered(&s, SCREEN_W / 2.0, 230.0 + p.id as f32 * 26.0, 2.0, c, None);
                        }
                    }
                }
            }
            Phase::Over(_) => {
                draw_text_px_centered("GAME OVER", SCREEN_W / 2.0, 220.0, 6.0, Color::new(1.0, 0.3, 0.4, 1.0), Some(Color::new(0.1, 0.02, 0.1, 1.0)));
            }
            _ => {}
        }
    }
}

/// True if no terrain blocks the straight line from a to b.
fn line_of_sight(level: &Level, a: Vec2, b: Vec2) -> bool {
    let d = b - a;
    let n = (d.length() / 8.0) as i32;
    for i in 1..n {
        let p = a + d * (i as f32 / n as f32);
        if level.solid(p.x, p.y) {
            return false;
        }
    }
    true
}

/// How far along the ray from `o` (direction `d`, unit length) it enters the box
/// (centre c, half size h), if it does.
fn ray_box(o: Vec2, d: Vec2, c: Vec2, h: Vec2) -> Option<f32> {
    let (mut near, mut far) = (0.0f32, f32::MAX);
    for (o, d, c, h) in [(o.x, d.x, c.x, h.x), (o.y, d.y, c.y, h.y)] {
        if d.abs() < 1e-5 {
            if (o - c).abs() > h {
                return None;
            }
            continue;
        }
        let (a, b) = ((c - h - o) / d, (c + h - o) / d);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near <= far).then_some(near)
}

/// How far along the ray from `o` (direction `d`) it crosses the line from `c - arm` to
/// `c + arm`, if it does.
fn ray_line(o: Vec2, d: Vec2, c: Vec2, arm: Vec2) -> Option<f32> {
    let across = d.perp_dot(arm);
    if across.abs() < 1e-4 {
        return None; // side on
    }
    let s = (c - o).perp_dot(arm) / across;
    let u = (c - o).perp_dot(d) / across;
    (s > 0.01 && u.abs() <= 1.0).then_some(s)
}

/// Segment (a, b) against an axis-aligned box (centre c, half size h).
fn seg_box(a: Vec2, b: Vec2, c: Vec2, h: Vec2) -> bool {
    let n = 24;
    (0..=n).any(|i| {
        let p = a + (b - a) * (i as f32 / n as f32);
        (p.x - c.x).abs() <= h.x && (p.y - c.y).abs() <= h.y
    })
}

/// Draws a ground sprite with its bottom on the bottom of the enemy's hitbox.
fn ground_draw(sheet: &crate::assets::Sheet, frame: usize, e: &Enemy, flip: bool) {
    let h = sheet.size(1.0).y;
    let bottom = e.y + e.kind.half().1;
    sheet.draw(0, frame, e.x, bottom - h / 2.0 + 1.0, 1.0, 0.0, flip, WHITE);
}

/// Barrel length of each ceiling turret (art px), so lasers start at the muzzle.
fn turret_gun_len(var: usize) -> f32 {
    [19.0, 24.0, 22.0][var.min(2)]
}

/// Which fuel depot art each level thing gets: Some(0) A (shoot), Some(1) B (airstrip),
/// Some(2) C (crane). None for things that aren't fuel depots.
fn fuel_variants(level: &Level) -> Vec<Option<usize>> {
    let mut n = 0;
    level
        .things
        .iter()
        .map(|t| {
            if t.ch != 'F' {
                return None;
            }
            if level.ship_midge {
                return Some(2); // level 3: every fuel stack is fetched on foot
            }
            if level.col_at(t.x()).gtype == '=' {
                return Some(1);
            }
            n += 1;
            Some(if n % 3 == 0 { 2 } else { 0 })
        })
        .collect()
}

fn ease(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Where member k of a new-kind swarm is, in SCREEN px (add cam_x for the world),
/// or None while it is still waiting to come on. The maths follows the art thread's
/// patterns_preview.py.
/// Tall maps: how far right of a camera path point the ship is that it gives the height for.
const SHIP_LEAD: f32 = 10.0 * TILE;
/// How far down the view a floor in a well has to be before the view waits there, and how
/// far down a roof.
const WELL_FLOOR: f32 = 16.0 * TILE;
const WELL_ROOF: f32 = 8.0 * TILE;
/// How much of the usual climb and dive speed up and down give on a slope.
const SLOPE_NUDGE: f32 = 0.6;
/// The fastest the view follows the land up or down, px/s.
const VIEW_Y_SPEED: f32 = 400.0;

/// Room above and below a dropped pickup (a ship is about 27 px high).
const PICKUP_GAP: f32 = 75.0;

/// A thing standing on the land, as a box flyers keep out of: (left, right, top, bottom).
#[derive(Clone, Copy)]
struct Obstacle(f32, f32, f32, f32);

impl Obstacle {
    fn of(e: &Enemy) -> Obstacle {
        let (hw, hh) = e.kind.half();
        let (hw, hh) = (hw * e.size, hh * e.size);
        Obstacle(e.x - hw, e.x + hw, e.y - hh, e.y + hh)
    }
}

/// The open air at world x around height y: (roof, floor) over x-hw..x+hw, the HUD
/// lane counting as roof. Things on the land (`obs`) within the flyer's half width
/// `fw` of that stretch count as land: they raise the floor, unless the flyer (half
/// height `fh`) is under one, when it lowers the roof.
fn open_band(level: &Level, obs: &[Obstacle], x: f32, y: f32, hw: f32, (fw, fh): (f32, f32), cam_y: f32) -> (f32, f32) {
    let (mut top, mut bot) = (cam_y + HUD_H, f32::MAX);
    for o in obs {
        if o.1 < x - hw - fw || o.0 > x + hw + fw {
            continue;
        }
        // (it stands on the land, so it is a floor unless the flyer is well under it)
        if y < o.3 + fh {
            bot = bot.min(o.2);
        } else {
            top = top.max(o.3);
        }
    }
    let mut xx = x - hw;
    loop {
        let xc = xx.min(x + hw);
        top = top.max(level.ceil_at(xc, y));
        bot = bot.min(level.ground_at(xc, y));
        if xc >= x + hw {
            break;
        }
        xx += 8.0;
    }
    (top, bot)
}

/// Where a swarm flyer flies this frame: its pattern height `want`, bent up or down
/// (eased, through `e.lift`) to keep clear of the land just ahead and under it.
/// `from_x`, `from_y`: where it was last frame (in open air).
fn steer_clear(level: &Level, obs: &[Obstacle], e: &mut Enemy, from_x: f32, from_y: f32, want: f32, cam_y: f32, dt: f32) -> f32 {
    const ROOM: f32 = 8.0; // clearance above the land / below a roof
    const AHEAD: f32 = 70.0; // looks this far along its flight (and a little behind)
    const RATE: f32 = 520.0; // px/s it can bend its path by
    let (fw, hh) = (e.kind.half().0 * e.size, e.kind.half().1 * e.size);
    let dir = if e.x < from_x - 0.01 { -1.0 } else { 1.0 };
    let mid = e.x + dir * (AHEAD - 16.0) * 0.5;
    let (top, bot) = open_band(level, obs, mid, from_y, AHEAD * 0.5 + 8.0, (fw, hh), cam_y);
    let (lo, hi) = (top + hh + ROOM, bot - hh - ROOM);
    let mut need = if hi < lo { (lo + hi) * 0.5 } else { want.clamp(lo, hi) } - want;
    // a wall across its way (the band says nothing about those): over or under it,
    // whichever is nearer
    let hits = |x: f32, y: f32| level.solid(x, y) || level.solid(x, y - hh) || level.solid(x, y + hh);
    let wall = |y: f32| (0..6).map(|i| e.x + dir * i as f32 * 16.0).find(|&x| hits(x, y));
    let blocked = wall(from_y);
    if let Some(x) = blocked {
        let on_view = |y: f32| y > cam_y + HUD_H + hh && y < cam_y + SCREEN_H - hh;
        let ways = || (1..60).flat_map(|i| [from_y - i as f32 * 8.0, from_y + i as f32 * 8.0]).filter(|&y| on_view(y));
        let clear = ways().find(|&y| wall(y - ROOM).is_none() && wall(y + ROOM).is_none());
        if let Some(y) = clear.or_else(|| ways().find(|&y| !hits(x, y - ROOM) && !hits(x, y + ROOM))) {
            need = y - want;
        }
    }
    let step = RATE * dt;
    e.lift += (need - e.lift).clamp(-step, step);
    if blocked.is_none() && [-ROOM, ROOM].iter().any(|d| wall(want + e.lift + d).is_some()) {
        e.lift = from_y - want; // not back into it until it is past
    }
    // whatever the easing says, it never ends up inside the land right where it is
    let y = want + e.lift;
    let (t0, b0) = open_band(level, obs, e.x, from_y, 6.0, (fw, hh), cam_y);
    let (l0, h0) = (t0 + hh, b0 - hh);
    if h0 >= l0 {
        let c = y.clamp(l0, h0);
        e.lift = c - want;
        c
    } else {
        y
    }
}

fn swarm_pos(s: &Swarm, k: usize) -> Option<Vec2> {
    let t = s.ut;
    if t < 0.0 {
        return None;
    }
    match s.kind {
        // star burst: bunch, star, spin, shrink, expand, exit across the top to the right
        Kind::Blade => {
            let ang = k as f32 / s.n.max(1) as f32 * 2.0 * PI;
            let mut cx = 1000.0 - 380.0 * ease(t / 1.5);
            let mut cy = s.cy;
            let mut r = 6.0;
            let mut spin = 0.0;
            if t > 1.5 {
                r = 6.0 + 104.0 * ease((t - 1.5) / 1.0);
            }
            if t > 2.5 {
                spin = 3.2 * (t - 2.5);
            }
            if t > 4.0 {
                r = 110.0 - 80.0 * ease((t - 4.0) / 0.8);
            }
            if t > 4.8 {
                let u = ease((t - 4.8) / 0.9);
                r = 30.0 + 110.0 * u;
                cy = s.cy - 150.0 * u;
            }
            if t > 5.7 {
                cx += 420.0 * (t - 5.7);
                r = 140.0 - 60.0 * ease((t - 5.7) / 0.8);
            }
            let a = ang + spin;
            Some(vec2(cx + r * a.dcos(), cy + r * 0.8 * a.dsin()))
        }
        // corkscrew snake: follow the leader, dive to the player's height, one loop, out left
        Kind::Cone => {
            let tt = t - k as f32 * 0.16;
            if tt < 0.0 {
                return None;
            }
            let (x, y) = if tt > 1.9 && tt < 3.5 {
                let u = (tt - 1.9) / 1.6 * 2.0 * PI;
                (1000.0 - 230.0 * 1.9 - 70.0 * u.dsin(), s.cy + s.amp * (1.9f32 * 1.6).dsin() - 70.0 * (1.0 - u.dcos()))
            } else if tt >= 3.5 {
                (1000.0 - 230.0 * (tt - 1.6), s.cy + s.amp * ((tt - 1.6) * 1.6).dsin())
            } else {
                (1000.0 - 230.0 * tt, s.cy + s.amp * (tt * 1.6).dsin())
            };
            Some(vec2(x, y))
        }
        // pair weave: pairs fly figure-8s round centres drifting left, mirrored
        _ => {
            let (pair, side) = (k / 2, k % 2);
            let tt = t - pair as f32 * 0.7;
            if tt < 0.0 {
                return None;
            }
            let pairs = s.n.div_ceil(2) as f32;
            let cx = 1000.0 - 120.0 * tt;
            let cy = s.cy - (pairs - 1.0) * 55.0 + pair as f32 * 110.0;
            let sg = if side == 1 { 1.0 } else { -1.0 };
            Some(vec2(cx + 55.0 * (1.7 * tt + sg).dsin(), cy + sg * 38.0 * (3.4 * tt).dsin()))
        }
    }
}

/// How far in from each end the overcast thins out (px).
const OVERCAST_EDGE: f32 = 420.0;

/// One overcast run. It never just stops: out from each end come wisps, then
/// fluffy clouds, and the solid band thins and lifts as it reaches its edge.
fn draw_overcast(sp: &Sprites, x0: f32, x1: f32, under: f32, cam: f32, t: f32) {
    let h = under + 22.0;
    let tex = &sp.overcast.tex;
    let (aw, ah) = (sp.overcast.fw, sp.overcast.fh);
    // the band, in 4 px slices so its ends can fade and thin
    let (from, to) = ((x0).max(cam - 20.0), (x1).min(cam + SCREEN_W + 20.0));
    let mut x = (from / 4.0).floor() * 4.0;
    while x < to {
        let d = (x - x0).min(x1 - x).max(0.0);
        let f = (d / OVERCAST_EDGE).min(1.0);
        let f = f * f * (3.0 - 2.0 * f);
        if f > 0.01 {
            let sh = h * (0.45 + 0.55 * f);
            let sx = 100.0 + x.rem_euclid(aw - 212.0); // skip the art's own ragged ends
            draw_texture_ex(
                tex,
                x,
                0.0,
                Color::new(1.0, 1.0, 1.0, 0.97 * f),
                DrawTextureParams { dest_size: Some(vec2(4.5, sh)), source: Some(Rect::new(sx, 0.0, 4.0, ah)), ..Default::default() },
            );
        }
        x += 4.0;
    }
    // loose clouds at both ends: fluffy ones close in, wisps further out
    let hash = |n: u32| -> f32 {
        let mut v = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
        v ^= v >> 15;
        v = v.wrapping_mul(0x2C1B_3C6D);
        v ^= v >> 12;
        (v & 0xFFFF) as f32 / 65535.0
    };
    for (side, edge) in [(-1.0f32, x0), (1.0, x1)] {
        if edge + 1000.0 < cam || edge - 1000.0 > cam + SCREEN_W {
            continue;
        }
        let seed = (edge as u32).wrapping_mul(31);
        // wisps, 250..950 px out, high up
        for k in 0..6u32 {
            let r = |j: u32| hash(seed + k * 7 + j);
            let out = 250.0 + 700.0 * (k as f32 + r(1)) / 6.0;
            let y = HUD_H + 20.0 + (under - HUD_H) * (0.15 + 0.5 * r(2)) + (t * 0.4 + k as f32).dsin() * 3.0;
            let a = 0.75 * (1.0 - out / 1000.0) + 0.15;
            let w = &sp.wisps[(r(3) * 4.0) as usize % 4];
            w.draw(0, 0, if side < 0.0 { edge - out } else { edge + out }, y, 0.9 + 0.5 * r(4), 0.0, r(5) > 0.5, Color::new(1.0, 1.0, 1.0, a));
        }
        // fluffy clouds, from just inside the band to 420 px out, sitting lower nearer the band
        for k in 0..9u32 {
            let r = |j: u32| hash(seed + 500 + k * 7 + j);
            let out = -180.0 + 600.0 * (k as f32 + r(1)) / 9.0;
            let near = 1.0 - ((out + 180.0) / 600.0);
            let y = HUD_H + 10.0 + (under - 40.0 - HUD_H) * (0.2 + 0.7 * near * r(2) + 0.1 * r(3));
            let c = &sp.clouds[[0usize, 4, 1, 2, 3][(r(4) * 5.0) as usize % 5]];
            let sc = 1.4 + 0.8 * r(5) * (0.5 + near);
            c.draw(0, 0, if side < 0.0 { edge - out } else { edge + out }, y + (t * 0.5 + k as f32).dsin() * 2.0, sc, 0.0, r(6) > 0.5, Color::new(1.0, 1.0, 1.0, 0.8 + 0.15 * near));
        }
    }
}

/// The overcast band: runs of columns with `▒`, each with the y of its underside.
fn overcast_runs(level: &Level) -> Vec<(f32, f32, f32)> {
    let mut bottom: Vec<Option<usize>> = vec![None; level.cols_n];
    for t in level.things_of('▒') {
        let b = &mut bottom[t.col];
        *b = Some(b.map_or(t.row, |r| r.max(t.row)));
    }
    let mut runs: Vec<(f32, f32, f32)> = Vec::new();
    let mut c = 0;
    while c < level.cols_n {
        if bottom[c].is_none() {
            c += 1;
            continue;
        }
        let start = c;
        let mut low = 0;
        while c < level.cols_n && bottom[c].is_some() {
            low = low.max(bottom[c].unwrap());
            c += 1;
        }
        // playfield row r sits below the HUD lane: its bottom edge is (r + 2) tiles down
        let (x0, x1, under) = (start as f32 * TILE, c as f32 * TILE, (low + 2) as f32 * TILE);
        // short breaks in the `▒` don't make a gap: the band carries straight on
        match runs.last_mut() {
            Some(r) if x0 - r.1 < 10.0 * TILE => {
                r.1 = x1;
                r.2 = r.2.max(under);
            }
            _ => runs.push((x0, x1, under)),
        }
    }
    runs
}
