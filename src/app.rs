// The whole game: included by main.rs (the desktop and browser program) and by
// android.rs (the library the Android app loads), so each target has its own root file.

mod assets;
mod audio;
mod codes;
mod det;
mod fx;
mod game;
mod hall;
mod history;
mod hud;
mod level;
mod music;
mod pixel;
mod platform;
mod replay;
mod run;
mod scores;
mod terrain;
mod title;
mod touch;
mod tuning;
mod world;
mod xm;

use assets::{Sfx, Sprites};
use game::{Game, Input, Phase};
use level::{Level, SCREEN_H, SCREEN_W, TILE};
use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Equation};
use macroquad::prelude::*;
use pixel::{draw_text_px, draw_text_px_centered};
use terrain::{RgbImg, Terrain};
use macroquad::miniquad::conf::Icon;

fn conf() -> Conf {
    Conf {
        window_title: "Twin Karumba".to_owned(),
        window_width: 1280,
        window_height: 720,
        window_resizable: true,
        high_dpi: false,
        // opens full screen unless TK_WINDOWED is set (F11 toggles); always on phones.
        // In the browser the game fills the page and full screen is the browser's own (F11)
        fullscreen: cfg!(target_os = "android") || (!platform::WEB && std::env::var("TK_WINDOWED").is_err()),
        // the window's icon (the Android one, see packing/icon/README.md)
        icon: Some(Icon {
            small: *include_bytes!("../packing/icon/icon-16.rgba"),
            medium: *include_bytes!("../packing/icon/icon-32.rgba"),
            big: *include_bytes!("../packing/icon/icon-64.rgba"),
        }),
        // Linux desktops match this with StartupWMClass in packing/linux/twin-karumba.desktop
        platform: macroquad::miniquad::conf::Platform { linux_wm_class: "twin-karumba", ..Default::default() },
        ..Default::default()
    }
}

/// Android: the Java side (miniquad's MainActivity) loads the game as a library and
/// calls `quad_main`. `cargo quad-apk` normally adds this; android/build-apk.sh doesn't.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "C" fn quad_main() {
    main();
}

/// Android: MainActivity calls this when the app goes to the background (true) or
/// comes back (false). The sound stops at once, and the game is paused on return.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "C" fn Java_nz_ogilvie_twinkarumba_MainActivity_tkSetPaused(_env: *mut std::ffi::c_void, _class: *mut std::ffi::c_void, paused: u8) {
    audio::set_app_paused(paused != 0);
}

const VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
varying lowp vec2 uv;
varying lowp vec4 color;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1);
    color = color0 / 255.0;
    uv = texcoord;
}"#;

const ADD_FRAGMENT: &str = r#"#version 100
varying lowp vec2 uv;
varying lowp vec4 color;
uniform sampler2D Texture;
void main() {
    gl_FragColor = color * texture2D(Texture, uv);
}"#;

/// Final blit: optional CRT look (curve, scanlines, glow, vignette).
const CRT_FRAGMENT: &str = r#"#version 100
precision mediump float;
varying lowp vec2 uv;
varying lowp vec4 color;
uniform sampler2D Texture;
uniform float crt;
void main() {
    vec2 q = uv;
    if (crt < 0.5) {
        gl_FragColor = vec4(texture2D(Texture, q).rgb, 1.0);
        return;
    }
    vec2 c = q * 2.0 - 1.0;
    c *= 1.0 + 0.035 * vec2(c.y * c.y, c.x * c.x);
    q = c * 0.5 + 0.5;
    if (q.x < 0.0 || q.x > 1.0 || q.y < 0.0 || q.y > 1.0) {
        gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0);
        return;
    }
    vec3 col = texture2D(Texture, q).rgb;
    // cheap phosphor glow: blur a few taps and add the bright part
    vec2 px = vec2(1.0 / 960.0, 1.0 / 540.0);
    vec3 b = texture2D(Texture, q + vec2(px.x * 2.0, 0.0)).rgb + texture2D(Texture, q - vec2(px.x * 2.0, 0.0)).rgb
           + texture2D(Texture, q + vec2(0.0, px.y * 2.0)).rgb + texture2D(Texture, q - vec2(0.0, px.y * 2.0)).rgb;
    col += max(b * 0.25 - 0.45, 0.0) * 0.8;
    float scan = 0.78 + 0.22 * sin(q.y * 540.0 * 6.28318);
    col *= scan;
    // aperture grille
    float m = mod(gl_FragCoord.x, 3.0);
    col *= vec3(m < 1.0 ? 1.08 : 0.94, m >= 1.0 && m < 2.0 ? 1.08 : 0.94, m >= 2.0 ? 1.08 : 0.94);
    col *= 1.0 - 0.35 * dot(c * 0.7, c * 0.7);
    gl_FragColor = vec4(col * 1.12, 1.0);
}"#;

enum Screen {
    /// sel: the menu row (ONE_PLAYER ...)
    Title { sel: usize, t: f32, code: String, bad: f32, start_level: usize },
    /// lvl: index into the levels (0 = level 1)
    Play { game: Game, paused: bool, lvl: usize },
    /// players whose scores made the top 10, still to type a name: (player, score)
    Name { queue: Vec<(usize, i32)>, name: String, t: f32, marks: Vec<usize> },
    /// all levels done. `watched`: the end of a recording, not a game just played
    Winner { run: run::Run, t: f32, watched: bool },
    /// after it: join the online hall of fame?
    Publish(hall::Publish),
    /// the top-10 board; `marks` are the new entries to light up. `menu`: opened from the start
    /// menu, else it's the end of a game
    Board { t: f32, marks: Vec<usize>, menu: bool },
    /// the online hall of fame
    World(world::World),
}

// the start menu, top to bottom
const ONE_PLAYER: usize = 0;
const TWO_PLAYERS: usize = 1;
const LEVEL_CODE: usize = 2;
const HIGH_SCORES: usize = 3;
const WORLD_HALL: usize = 4;

fn title_screen() -> Screen {
    title_at(ONE_PLAYER, 1)
}

/// The start menu on row `sel`, with the level a code has unlocked.
fn title_at(sel: usize, start_level: usize) -> Screen {
    Screen::Title { sel, t: 0.0, code: String::new(), bad: 0.0, start_level }
}

/// Starts level `lvl` (0-based) and its recording. `carry`: scores and lives from the level before
/// (None starts a new run).
fn start_game(cfg: &tuning::Cfg, levels: &[Level], rec: &mut replay::Recorder, lvl: usize, two: bool, hiscore: i32, carry: Option<game::Carry>) -> Screen {
    let lvl = lvl.min(levels.len() - 1);
    let start = replay::Start { level: lvl, map: levels[lvl].hash, two, hiscore, carry, seed: (macroquad::miniquad::date::now() * 1000.0) as u64 };
    rec.start(&start, carry.is_none());
    Screen::Play { game: start.begin(cfg, &levels[lvl]), paused: false, lvl }
}

/// A recording being played back.
struct Watch {
    play: replay::Playback,
    /// seconds of the run still to show
    ahead: f32,
}

/// Opens a recording: the playback and its first level.
fn watch_file(file: &[u8], cfg: &tuning::Cfg, levels: &[Level]) -> Result<(Watch, Screen), String> {
    replay::Playback::check(file, levels)?;
    let mut play = replay::Playback::open(file)?;
    let start = play.next_level(levels.len()).ok_or("THE RECORDING IS EMPTY")?;
    let screen = Screen::Play { game: start.begin(cfg, &levels[start.level]), paused: false, lvl: start.level };
    Ok((Watch { play, ahead: 0.0 }, screen))
}

/// When the game is over: name entry for anyone on the board, else straight to the board.
/// `typed`: a name already typed for the hall of fame.
/// `auto_name`: no typing (a phone with no keyboard): scores go on the board under
/// this name (player 2 as "PLAYER 2") and the name entry is skipped.
fn after_game(scores: &[(usize, i32)], table: &mut scores::Table, auto_name: Option<String>, typed: String) -> Screen {
    let mut queue: Vec<(usize, i32)> = scores.iter().copied().filter(|s| table.qualifies(s.1)).collect();
    queue.sort_by(|a, b| b.1.cmp(&a.1));
    if let Some(me) = auto_name {
        let mut marks: Vec<usize> = Vec::new();
        for (who, score) in queue {
            let name = if who == 0 { me.clone() } else { "PLAYER 2".to_string() };
            if let Some(at) = table.insert(score, &name) {
                for m in marks.iter_mut() {
                    if *m >= at {
                        *m += 1;
                    }
                }
                marks.push(at);
            }
        }
        table.save("hiscores.txt");
        return Screen::Board { t: 0.0, marks, menu: false };
    }
    while get_char_pressed().is_some() {} // forget keys typed while playing
    if queue.is_empty() { Screen::Board { t: 0.0, marks: Vec::new(), menu: false } } else { Screen::Name { queue, name: typed, t: 0.0, marks: Vec::new() } }
}

/// Is this Ctrl key held as a fire key? Never in the browser: Ctrl with a move key
/// is a browser shortcut there (Ctrl+W closes the tab), so Ctrl doesn't fire.
fn ctrl_down(key: KeyCode) -> bool {
    !platform::WEB && is_key_down(key)
}

/// Right Ctrl pressed this frame as a fire key (never in the browser, see `ctrl_down`).
fn rctrl_pressed() -> bool {
    !platform::WEB && is_key_pressed(KeyCode::RightControl)
}

/// Keyboard and mouse mapping. In 1-player mode every scheme flies P1.
fn read_inputs(two: bool, mouse_mode: bool, mouse_pos: Vec2) -> [Input; 2] {
    let axis = |neg: &[KeyCode], pos: &[KeyCode]| {
        let n = neg.iter().any(|&k| is_key_down(k));
        let p = pos.iter().any(|&k| is_key_down(k));
        (p as i32 - n as i32) as f32
    };
    let any = |ks: &[KeyCode]| ks.iter().any(|&k| is_key_down(k));
    // P1: WASD, fire Space/F, bomb LeftShift/G  (+ arrows, Z, X when playing alone)
    // P2: arrows, fire RightCtrl/Enter/K, bomb RightShift/L
    let mut p1 = Input {
        mx: axis(&[KeyCode::A], &[KeyCode::D]),
        my: axis(&[KeyCode::W], &[KeyCode::S]),
        fire: any(&[KeyCode::Space, KeyCode::F]),
        bomb: any(&[KeyCode::LeftShift, KeyCode::G]),
        crane: is_key_pressed(KeyCode::E),
        mouse: None,
        auto_crane: false,
    };
    let p2 = Input {
        mx: axis(&[KeyCode::Left], &[KeyCode::Right]),
        my: axis(&[KeyCode::Up], &[KeyCode::Down]),
        fire: any(&[KeyCode::Enter, KeyCode::K, KeyCode::KpEnter]) || ctrl_down(KeyCode::RightControl),
        bomb: any(&[KeyCode::RightShift, KeyCode::L, KeyCode::Kp0]),
        crane: is_key_pressed(KeyCode::Slash) || is_key_pressed(KeyCode::RightAlt) || is_key_pressed(KeyCode::KpDecimal),
        mouse: None,
        auto_crane: false,
    };
    if !two {
        p1.mx = (p1.mx + p2.mx).clamp(-1.0, 1.0);
        p1.my = (p1.my + p2.my).clamp(-1.0, 1.0);
        p1.fire |= p2.fire || is_key_down(KeyCode::Z) || ctrl_down(KeyCode::LeftControl);
        p1.bomb |= p2.bomb || is_key_down(KeyCode::X) || is_key_down(KeyCode::C);
        p1.crane |= p2.crane || is_key_pressed(KeyCode::H);
    }
    if mouse_mode {
        p1.mouse = Some(mouse_pos);
        p1.fire |= is_mouse_button_down(MouseButton::Left);
        p1.bomb |= is_mouse_button_down(MouseButton::Right);
        p1.crane |= is_mouse_button_pressed(MouseButton::Middle);
    }
    if two { [p1, p2] } else { [p1, Input::default()] }
}

/// Touch: level 4's laser angle buttons in the briefing (up, down).
fn angle_pads() -> [touch::Pad; 2] {
    [touch::Pad::new(846.0, 300.0, 84.0, 60.0, "UP"), touch::Pad::new(846.0, 372.0, 84.0, 60.0, "DOWN")]
}

/// Level 4's briefing: each player's ship with its laser at the angle picked so far.
fn draw_angle_choice(game: &Game, sp: &Sprites, t: f32, tc: &touch::Touch) {
    let n = if game.players[1].joined { 2 } else { 1 };
    let (x, w) = (330.0, if tc.enabled { 500.0 } else { 600.0 });
    let h = if n == 2 { 96.0 } else { 196.0 };
    for i in 0..n {
        let p = &game.players[i];
        let c = hud::player_color(i);
        let y = 262.0 + i as f32 * 100.0;
        draw_rectangle(x, y, w, h, Color::new(0.04, 0.055, 0.09, 1.0));
        draw_rectangle_lines(x, y, w, h, 2.0, c);
        let a = p.laser_adj.round();
        let label = if a == 0.0 { "LEVEL".to_string() } else { format!("{} {}", a.abs(), if a < 0.0 { "UP" } else { "DOWN" }) };
        draw_text_px(&format!("{}UP LASER ANGLE", i + 1), x + 10.0, y + 8.0, 1.0, c, None);
        draw_text_px(&label, x + 10.0, y + 20.0, 3.0, WHITE, None);
        // the ship, the limits of the adjustment (dim) and the beam
        let ship = vec2(x + 130.0, y + h / 2.0);
        let tip = ship + vec2(46.0, 12.0);
        let reach = w - 200.0;
        let ray = |deg: f32| {
            let v = vec2(1.0, deg.to_radians().tan());
            // the true angle, cut off where the beam would leave the box
            let room = if deg < 0.0 { tip.y - y - 4.0 } else { y + h - 4.0 - tip.y };
            tip + v * reach.min(room / v.y.abs().max(0.001))
        };
        for d in [-game.laser_adjust, 0.0, game.laser_adjust] {
            let q = ray(d);
            let mut u = 0.0;
            while u < 1.0 {
                let (m, o) = (tip + (q - tip) * u, tip + (q - tip) * (u + 0.012));
                draw_line(m.x, m.y, o.x, o.y, 1.0, Color::new(0.3, 0.4, 0.55, 0.8));
                u += 0.03;
            }
        }
        let q = ray(a);
        draw_line(tip.x, tip.y, q.x, q.y, 5.0, Color::new(0.2, 1.0, 0.4, 0.25 + 0.08 * (t * 20.0).sin()));
        draw_line(tip.x, tip.y, q.x, q.y, 2.0, Color::new(0.6, 1.0, 0.7, 1.0));
        sp.kx2[i].draw(0, ((t * 24.0) as usize) % 8, ship.x, ship.y, 0.62, 0.0, false, WHITE);
    }
    if tc.enabled {
        for pd in angle_pads() {
            pd.draw(hud::player_color(0));
        }
    }
    let how = if tc.enabled { "UP / DOWN: ADJUST   TAP ELSEWHERE: TAKE OFF" } else { "UP / DOWN: ADJUST THE LASER    FIRE: TAKE OFF" };
    let blink = ((t * 2.5) as i32) % 5 != 0;
    draw_text_px_centered(how, SCREEN_W / 2.0, 486.0, 2.0, if blink { WHITE } else { Color::new(0.6, 0.7, 0.8, 1.0) }, None);
    draw_text_px_centered("THE ANGLE STAYS SET FOR LEVEL 4 ONLY", SCREEN_W / 2.0, 508.0, 1.0, Color::new(0.6, 0.75, 0.85, 1.0), None);
}

/// Autopilot in a maze: breadth-first search over the tiles (keeping a tile of clearance
/// all round) to the far side, then steer for a tile a few steps along the way.
fn maze_pilot(g: &Game, level: &Level, k: usize) -> Option<Input> {
    use std::collections::VecDeque;
    let p = &g.players[0];
    let (c0, c1, r0, r1) = level.mazes[k];
    let (x0, x1, y0, y1) = (c0 as i32 - 8, c1 as i32 + 8, r0 as i32 - 3, r1 as i32 + 4);
    let (w, h) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
    let centre = |c: i32, r: i32| vec2((c as f32 + 0.5) * TILE, (r as f32 + 0.5) * TILE);
    let free = |c: i32, r: i32| (-1..=1).all(|dc| (-1..=1).all(|dr| { let q = centre(c + dc, r + dr); !level.solid(q.x, q.y) }));
    let start = ((p.x / TILE) as i32, (p.y / TILE) as i32);
    let idx = |c: i32, r: i32| ((r - y0) as usize) * w + (c - x0) as usize;
    let inside = |c: i32, r: i32| c >= x0 && c <= x1 && r >= y0 && r <= y1;
    if !inside(start.0, start.1) {
        return None;
    }
    let mut prev = vec![usize::MAX; w * h];
    let mut q = VecDeque::new();
    // start from the nearest free tile
    let mut s0 = None;
    'find: for d in 0..4 {
        for dc in -d..=d {
            for dr in -d..=d {
                let (c, r) = (start.0 + dc, start.1 + dr);
                if inside(c, r) && free(c, r) {
                    s0 = Some((c, r));
                    break 'find;
                }
            }
        }
    }
    let s0 = s0?;
    prev[idx(s0.0, s0.1)] = idx(s0.0, s0.1);
    q.push_back(s0);
    let mut goal = None;
    while let Some((c, r)) = q.pop_front() {
        if c >= c1 as i32 + 3 {
            goal = Some((c, r));
            break;
        }
        for (dc, dr) in [(1, 0), (0, -1), (0, 1), (-1, 0)] {
            let (nc, nr) = (c + dc, r + dr);
            if inside(nc, nr) && prev[idx(nc, nr)] == usize::MAX && free(nc, nr) {
                prev[idx(nc, nr)] = idx(c, r);
                q.push_back((nc, nr));
            }
        }
    }
    let goal = goal?;
    let mut chain = vec![idx(goal.0, goal.1)];
    while *chain.last().unwrap() != idx(s0.0, s0.1) {
        let n = prev[*chain.last().unwrap()];
        chain.push(n);
    }
    chain.reverse();
    let step = chain[chain.len().min(4) - 1];
    let (tc, tr) = ((step % w) as i32 + x0, (step / w) as i32 + y0);
    let t = centre(tc, tr);
    let mx = ((t.x - p.x) / 20.0).clamp(-1.0, 1.0);
    let my = ((t.y - p.y) / 20.0).clamp(-1.0, 1.0);
    // the Midge can't fly backwards: turn round (bomb key) when the way goes the other way
    let turn = mx * p.face < -0.7 && !p.bomb_was && p.turn_t <= 0.0;
    Some(Input { mx, my, fire: true, bomb: turn, crane: true, mouse: None, auto_crane: false })
}

/// Simple autopilot used for automated screenshots/testing (TK_AUTOPILOT=1).
fn autopilot(g: &Game, level: &Level) -> Input {
    let p = &g.players[0];
    if !p.alive || matches!(g.phase, Phase::Briefing(_)) {
        return Input::default();
    }
    if let Some(k) = g.maze {
        if let Some(inp) = maze_pilot(g, level, k) {
            return inp;
        }
    }
    let f = g.facing;
    let mut lo = f32::MAX;
    let mut hi: f32 = 0.0;
    let mut d = -70.0;
    while d < 140.0 {
        // along the tunnel: on a 45 degree leg the way ahead drops (or climbs) as it goes
        let x = p.x + d * f;
        let y = p.y + d.max(0.0) * g.dive;
        lo = lo.min(level.ground_at(x, y));
        hi = hi.max(level.ceil_at(x, y).max(g.cam_y + game::HUD_H));
        d += 6.0;
    }
    let mut target = ((lo + hi) / 2.0).min(lo - 70.0).max(hi + 50.0);
    if level.tall {
        // tunnels: aim for the middle of the open span a little way ahead
        let x = p.x + if f < 0.0 { 110.0 } else { 60.0 } * f;
        let guess = p.y + 60.0 * g.dive;
        let mut found = None;
        for k in 0..80 {
            let d = (k / 2) as f32 * 6.0 * if k % 2 == 0 { 1.0 } else { -1.0 };
            if let Some((a, b)) = level.span_at(x, guess + d) {
                found = Some((a.max(g.cam_y + game::HUD_H), b.min(g.cam_y + SCREEN_H)));
                break;
            }
        }
        if let Some((a, b)) = found {
            // the way out (right to left) only climbs, and the view waits for the ship
            // before it does: keep up under the roof where the way up starts
            // (not up into the roof over the ship's own tail, though)
            let a = if f < 0.0 {
                let (c, h) = p.hitbox(&g.cfg);
                (0..=8).map(|k| level.ceil_at(c.x - h.x - 12.0 + (h.x + 12.0) * k as f32 / 4.0, c.y)).fold(a, f32::max)
            } else {
                a
            };
            target = if f < 0.0 && b - a > 150.0 { a + 60.0 } else { (a + b) / 2.0 };
        }
    }
    // a well: across to where the way is open, then down (or up) through it
    let mut gap = None;
    if g.shaft != 0.0 {
        let edge = |x: f32| [-55.0, 0.0, 55.0].iter().map(|d| if g.shaft > 0.0 { level.ground_at(x + d, p.y) } else { -level.ceil_at(x + d, p.y) }).fold(f32::MAX, f32::min);
        let here = edge(p.x) * g.shaft;
        target = if g.shaft > 0.0 { here - 60.0 } else { here + 60.0 };
        gap = (1..60).flat_map(|k| [p.x - k as f32 * 12.0, p.x + k as f32 * 12.0]).find(|&x| !level.solid(x, p.y) && edge(x) > edge(p.x) + 45.0).or(Some(p.x));
    }
    // dip down to the crane height over a pilot, cache or crane fuel tank just ahead
    let fetch = |s: &game::Site| !s.done && s.owner.map_or(true, |o| o == 0) && (s.x - p.x) * f > -20.0 && (s.x - p.x) * f < 160.0 && (!level.tall || (s.y - p.y).abs() < 200.0 || s.kind == game::HoistKind::Base);
    let fetch = |s: &game::Site| fetch(s) && !(s.kind == game::HoistKind::Base && g.bases[s.var].locked());
    if let Some(s) = g.sites.iter().find(|s| fetch(s)) {
        target = s.y - 60.0;
    }
    // line up on the nearest flying enemy ahead (bullets fly straight ahead), if the way is clear
    let ahead = |e: &game::Enemy| !e.dead && (e.x - p.x) * f > 40.0 && (e.x - p.x).abs() < 560.0;
    let crane_near = g.sites.iter().any(|s| fetch(s));
    if !crane_near && !level.tall {
        if let Some(e) = g.enemies.iter().filter(|e| ahead(e) && !e.kind.ground()).min_by(|a, b| (a.x - p.x).abs().total_cmp(&(b.x - p.x).abs())) {
            if e.y > hi + 40.0 && e.y < lo - 50.0 {
                target = e.y;
            }
        }
    }
    let my = ((target - p.y) / 30.0).clamp(-1.0, 1.0);
    let mut want = if f < 0.0 { g.cam_x + SCREEN_W - 330.0 } else { g.cam_x + 330.0 };
    if g.held && level.tall {
        want = g.cam_x + SCREEN_W - 120.0; // through the laser gate
        // at a base (level 5): over its pad, once the enemy is gone
        if let Some(b) = g.bases.iter().find(|b| b.up == 0.0 && b.x > g.cam_x && b.x < g.cam_x + SCREEN_W) {
            want = if b.locked() { g.cam_x + 330.0 } else { b.x - (p.local(game::BELLY, g.cfg.scale).x - p.x) };
        }
    }
    if let Some(x) = gap {
        want = x;
    }
    let mut mx = ((want - p.x) / 60.0).clamp(-1.0, 1.0);
    // the Midge can't fly backwards: pulling back only brakes the scroll, so the autopilot never does
    if g.midge && mx * f < 0.0 {
        mx = 0.0;
    }
    // a slope: forward and down (or up) with it, then the ship follows it by itself
    let mut my = my;
    if level.tall && !g.held && g.shaft == 0.0 && g.dive.abs() > 0.5 && p.hoist.is_none() {
        mx = mx.max(0.0) * f.max(0.0) + mx.min(0.0) * (-f).max(0.0);
        if !p.follow {
            (mx, my) = (f, g.dive.signum());
        }
    }
    // shoot whatever is lined up ahead (every shot costs a little fuel)
    let band = if g.midge { 260.0 } else { 40.0 };
    let fire = g.enemies.iter().any(|e| ahead(e) && (e.y - p.y).abs() < band);
    // bombs: drop when the predicted landing point is on a ground target (fuel tanks too)
    let mut bomb = false;
    if !g.midge {
        let c = &g.cfg;
        let m = p.local(game::BOMB_MOUNT, c.scale);
        let v = mx.clamp(-1.0, 1.0);
        let theta = c.bomb_angle_stopped + (c.bomb_angle_forward - c.bomb_angle_stopped) * v.max(0.0) + (c.bomb_angle_backward - c.bomb_angle_stopped) * (-v).max(0.0);
        let tan = theta.to_radians().tan();
        bomb = g.enemies.iter().any(|e| {
            !e.dead && e.kind.ground() && e.y > m.y + 20.0 && {
                let land_x = m.x + tan * (e.y - m.y);
                (land_x - e.x).abs() < 22.0
            }
        });
    }
    // test: TK_AUTOPILOT=low skims the ground with the laser on (for the solar panels)
    if crate::platform::option("TK_AUTOPILOT").as_deref() == Some("low") {
        let floor = (0..12).map(|k| level.ground_at(p.x - 60.0 + k as f32 * 14.0, p.y)).fold(f32::MAX, f32::min);
        return Input { mx, my: ((floor - 34.0 - p.y) / 30.0).clamp(-1.0, 1.0), fire: p.laser_hold < g.cfg.laser_overheat * 0.8, bomb: false, crane: false, mouse: None, auto_crane: false };
    }
    Input { mx, my, fire, bomb, crane: true, mouse: None, auto_crane: false }
}

/// Where save files go: next to the executable in a single-file build, else beside assets/.
#[macroquad::main(conf)]
async fn main() {
    // test: TK_RENDER_XM=song.xm:out.raw:seconds writes the song as raw 16-bit stereo and quits
    if let Ok(spec) = std::env::var("TK_RENDER_XM") {
        let parts: Vec<&str> = spec.split(':').collect();
        let module = xm::Module::parse(&std::fs::read(parts[0]).expect("read xm")).expect("parse xm");
        let mut p = xm::Player::new(std::sync::Arc::new(module), audio::RATE);
        let secs: f32 = parts.get(2).and_then(|s| s.parse().ok()).unwrap_or(30.0);
        // TK_RENDER_MUTE=6,7,8,9 silences those channels (e.g. the extra in-game leads)
        for ch in std::env::var("TK_RENDER_MUTE").unwrap_or_default().split(',').filter_map(|c| c.trim().parse().ok()) {
            p.snap_channel_gain(ch, 0.0);
        }
        // TK_RENDER_SWAP=1:5,10:5 plays those channels on another instrument
        for t in std::env::var("TK_RENDER_SWAP").unwrap_or_default().split(',') {
            if let Some((c, i)) = t.split_once(':').and_then(|(c, i)| Some((c.parse().ok()?, i.parse().ok()?))) {
                p.swap_instruments(&[(c, i)]);
            }
        }
        // TK_RENDER_ORDER=3 starts at that pattern
        if let Some(o) = std::env::var("TK_RENDER_ORDER").ok().and_then(|o| o.parse().ok()) {
            p.goto(o);
        }
        let mut buf = vec![0f32; (secs * audio::RATE as f32) as usize * 2];
        p.mix(&mut buf);
        let bytes: Vec<u8> = buf.iter().flat_map(|x| (((x * 0.5).tanh() * 32000.0) as i16).to_le_bytes()).collect();
        std::fs::write(parts[1], bytes).expect("write");
        return;
    }
    // ---------------- load ----------------
    let tuning = tuning::Tuning::parse(&assets::read_text("tuning.json"));
    let cfg = tuning::Cfg::from(&tuning);
    let levels = [
        Level::parse(&assets::read_text("levels/level1.txt")),
        Level::parse(&assets::read_text("levels/level2.txt")),
        Level::parse(&assets::read_text("levels/level3.txt")),
        Level::parse(&assets::read_text("levels/level4.txt")),
        Level::parse(&assets::read_text("levels/level5.txt")),
    ];
    let mut last_lvl = 0usize;
    let sprites = Sprites::load();
    // title logo: "chrome" (default) or "sunset", set by title.logo in tuning.json
    let logo = {
        let style = if tuning.s("title.logo", "chrome") == "sunset" { "sunset" } else { "chrome" };
        Logo {
            tex: assets::texture(&format!("sprites/logo-{style}.png")),
            flash: assets::texture(&format!("sprites/logo-{style}-flash.png")),
        }
    };
    let glow = pixel::glow_texture();
    let mut land_tex = Vec::new();
    let mut bgs = Vec::new();
    for (p, name) in level::PALETTES.iter().enumerate() {
        land_tex.push((0..3).map(|v| RgbImg::from_png(&assets::read(&terrain::tex_name(p, v)))).collect());
        let l = |k: &str| assets::texture(&format!("land/bg-{name}-{k}.png"));
        bgs.push([l("sky"), l("far"), l("mid")]);
    }
    let mut terrain = Terrain::new(land_tex, bgs);
    let mut sfx = Sfx::load();
    eprintln!("sound output: {}", sfx.audio.backend);
    let mut music = music::Director::load(
        &sfx.audio,
        &tuning.s("music.p2_lead", "flute"),
        &tuning.s("music.level2_song", "fifth-rotor"),
    );
    music.title(&sfx.audio);
    let mut music_on = crate::platform::option("TK_MUTE").is_none();
    sfx.audio.set_master(if music_on { 1.0 } else { 0.0 });

    let add = load_material(
        ShaderSource::Glsl { vertex: VERTEX, fragment: ADD_FRAGMENT },
        MaterialParams {
            pipeline_params: PipelineParams {
                color_blend: Some(BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::One)),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .expect("additive shader");
    let crt = load_material(
        ShaderSource::Glsl { vertex: VERTEX, fragment: CRT_FRAGMENT },
        MaterialParams { uniforms: vec![UniformDesc::new("crt", UniformType::Float1)], ..Default::default() },
    )
    .expect("crt shader");

    let rt = render_target(1920, 1080);
    rt.texture.set_filter(FilterMode::Nearest);

    let mut table = scores::Table::load("hiscores.txt", "hiscore.txt");
    let mut hiscore = table.top();
    let mut screen = title_screen();
    // CRT mode is on by default; TK_CRT=0 starts without it (V or F2 toggles)
    let mut crt_on = crate::platform::option("TK_CRT").is_none_or(|v| v != "0");
    let mut full = !platform::WEB && std::env::var("TK_WINDOWED").is_err();
    let mut mouse_mode = false;
    // touch controls (Android, or TK_TOUCH=1 for testing); `numpad`: the level code pad is open
    let mut tc = touch::Touch::new();
    let fill = cfg!(target_os = "android") || crate::platform::option("TK_FILL").is_some();
    let mut numpad = false;
    let mut title_cam = 0.0f32;
    // the run being played is recorded; `watch`: a recording being played back instead
    let mut rec = replay::Recorder::default();
    let hall = hall::Hall::new(&tuning);
    let codes = codes::Codes::load(game::LEVELS);
    let menu_rows = if hall.url.is_empty() { WORLD_HALL } else { WORLD_HALL + 1 };
    let mut menu_at = (ONE_PLAYER, 1); // where the start menu was left: the row, and the level to start at
    // how this game is being flown (test switches don't make a clean run)
    let test_run = ["TK_PLAY", "TK_START_SECTION", "TK_GALLIUM", "TK_LASER", "TK_LASER_ANGLE"].iter().any(|o| platform::option(o).is_some());
    let mut run = run::Run { test: test_run, ..Default::default() };
    let mut acts = 0u8; // what happens before the next frame (replay::LAUNCH ...)
    let mut watch: Option<Watch> = None;
    let mut hall_left: Option<world::World> = None; // the hall, while a run from it plays
    let mut notice = (String::new(), 0.0f32); // a message on the title, and how long it stays
    let shake_rng = rand::RandGenerator::new(); // not the game's own random numbers
    let mut show = title::Show::new();
    let mut rotor: Option<u64> = None;

    // test hooks: TK_AUTOPILOT, TK_SHOTS="t:path,t:path", TK_QUIT=seconds, TK_PLAY=1|2
    let autopilot_on = crate::platform::option("TK_AUTOPILOT").is_some();
    let steps: u32 = crate::platform::option("TK_STEPS").and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut shots: Vec<(f32, String)> = std::env::var("TK_SHOTS")
        .unwrap_or_default()
        .split(',')
        .filter_map(|s| s.split_once(':').and_then(|(t, p)| t.parse().ok().map(|t| (t, p.to_string()))))
        .collect();
    let quit_at: Option<f32> = std::env::var("TK_QUIT").ok().and_then(|s| s.parse().ok());
    // TK_LEVEL=2 starts on level 2 (with TK_PLAY)
    let test_level: usize = crate::platform::option("TK_LEVEL").and_then(|s| s.parse().ok()).unwrap_or(1);
    if let Some(n) = crate::platform::option("TK_PLAY") {
        screen = start_game(&cfg, &levels, &mut rec, test_level - 1, n == "2", hiscore, None);
        music.level = test_level;
    }
    // TK_REPLAY=file plays a recording (in the browser ?replay=address)
    if let Some(name) = crate::platform::option("TK_REPLAY") {
        let opened = match load_file(&name).await {
            Ok(file) => watch_file(&file, &cfg, &levels),
            Err(_) => Err("CAN'T READ THE RECORDING".into()),
        };
        match opened {
            Ok((w, s)) => {
                if let Screen::Play { lvl, .. } = &s {
                    music.level = *lvl + 1;
                }
                watch = Some(w);
                screen = s;
            }
            Err(e) => {
                platform::log(&format!("replay: {e}"));
                notice = (e, 8.0);
            }
        }
    }
    let fixed_dt = std::env::var("TK_FIXED_DT").is_ok();
    let mut clock = 0.0f32;
    platform::ready();

    loop {
        let dt = if fixed_dt { 1.0 / 60.0 } else { get_frame_time().min(1.0 / 30.0) };
        clock += dt;

        let lvl = match &screen {
            Screen::Play { lvl, .. } => *lvl,
            _ => 0,
        };
        let level = &levels[lvl];
        if lvl != last_lvl {
            terrain.clear(); // new land to bake
            last_lvl = lvl;
        }
        let typing = matches!(screen, Screen::Name { .. }) || matches!(&screen, Screen::Publish(p) if p.typing());

        // ---------- global keys ----------
        // (in the browser F11 is the browser's own full screen, and the page handles Alt+Enter)
        if !platform::WEB && (is_key_pressed(KeyCode::F11) || (is_key_pressed(KeyCode::Enter) && is_key_down(KeyCode::LeftAlt))) {
            full = !full;
            set_fullscreen(full);
        }
        if is_key_pressed(KeyCode::F2) || (is_key_pressed(KeyCode::V) && !typing) {
            crt_on = !crt_on;
        }
        if is_key_pressed(KeyCode::M) && !typing {
            mouse_mode = !mouse_mode;
        }
        if is_key_pressed(KeyCode::N) && !typing {
            music_on = !music_on; // N = all sound on/off
            sfx.audio.set_master(if music_on { 1.0 } else { 0.0 });
        }

        // mouse position in art px
        let (sw, sh) = (screen_width(), screen_height());
        // phones (and TK_FILL=1): stretch to fill the whole screen; otherwise keep 16:9
        // with black bars
        let (scale_x, scale_y) = if fill {
            (sw / SCREEN_W, sh / SCREEN_H)
        } else {
            let k = (sw / SCREEN_W).min(sh / SCREEN_H);
            (k, k)
        };
        let (ox, oy) = ((sw - SCREEN_W * scale_x) / 2.0, (sh - SCREEN_H * scale_y) / 2.0);
        let (mx, my) = mouse_position();
        let mouse_art = vec2((mx - ox) / scale_x, (my - oy) / scale_y);
        let to_art = |p: Vec2| vec2((p.x - ox) / scale_x, (p.y - oy) / scale_y);
        // (no FIRE / BOMB / steering in a briefing: its own buttons sit in the same corner)
        let flying = matches!(&screen, Screen::Play { paused: false, game, .. } if !matches!(game.phase, Phase::Briefing(_)));
        tc.update(&to_art, flying, dt);
        // Android's Back button: pauses the game (again: back to the title)
        let back = is_key_pressed(KeyCode::Back);
        // Android: coming back from the background pauses the game
        if audio::take_resumed() {
            if let Screen::Play { paused, .. } = &mut screen {
                *paused = true;
            }
        }

        // a click on a menu or its buttons (on a phone every tap is also a mouse click)
        let click = (is_mouse_button_pressed(MouseButton::Left) && !tc.enabled).then_some(mouse_art);
        let on_buttons: Vec<Vec2> = tc.taps.iter().copied().chain(click).collect();

        // ---------- update ----------
        let mut next: Option<Screen> = None;
        match &mut screen {
            Screen::Title { sel, t, code, bad, start_level } => {
                *t += dt;
                *bad -= dt;
                title_cam += title::SCROLL * dt;
                show.update(dt, &levels[0], title_cam % (levels[0].width - SCREEN_W * 2.0));
                if is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W) {
                    *sel = sel.saturating_sub(1);
                }
                if is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S) || is_key_pressed(KeyCode::Tab) {
                    *sel = (*sel + 1).min(menu_rows - 1);
                }
                // touch: tap a menu row; the level code box opens a number pad
                let mut pad_digit: Option<u8> = None;
                let mut pad_del = false;
                let mut touch_start = false;
                let mut quit_tap = false;
                let mut open = false; // a tap or click on the high scores or the hall
                let touch_only = tc.enabled && !tc.keyboard_seen;
                if numpad {
                    if !tc.taps.is_empty() {
                        for pd in touch::number_pads() {
                            if pd.hit(&tc.taps) {
                                match pd.label.as_str() {
                                    "DEL" => pad_del = true,
                                    "OK" => numpad = false,
                                    d => pad_digit = d.parse().ok(),
                                }
                            }
                        }
                    }
                } else if let Some(&tap) = tc.taps.first() {
                    // only the FIRE button starts; menu rows just select
                    if touch::QUIT.hit(tap) {
                        quit_tap = true;
                    } else if touch::FIRE.hit(tap) {
                        if *sel >= LEVEL_CODE {
                            *sel = ONE_PLAYER;
                        }
                        touch_start = true;
                    } else {
                        match title_row(tap, menu_rows, touch_only) {
                            Some(LEVEL_CODE) => {
                                *sel = LEVEL_CODE;
                                numpad = true;
                                code.clear();
                            }
                            Some(TWO_PLAYERS) if !tc.keyboard_seen => {} // needs a keyboard or controller
                            Some(r) => {
                                *sel = r;
                                open = r >= HIGH_SCORES;
                            }
                            None => {}
                        }
                    }
                }
                // the mouse: a click on a row picks it, and starts the game or opens the board
                let row = click.and_then(|p| title_row(p, menu_rows, false));
                if let Some(r) = row {
                    *sel = r;
                }
                if *sel == LEVEL_CODE {
                    // the level code box: type 4 digits
                    let digits = [
                        (KeyCode::Key0, KeyCode::Kp0), (KeyCode::Key1, KeyCode::Kp1), (KeyCode::Key2, KeyCode::Kp2), (KeyCode::Key3, KeyCode::Kp3),
                        (KeyCode::Key4, KeyCode::Kp4), (KeyCode::Key5, KeyCode::Kp5), (KeyCode::Key6, KeyCode::Kp6), (KeyCode::Key7, KeyCode::Kp7),
                        (KeyCode::Key8, KeyCode::Kp8), (KeyCode::Key9, KeyCode::Kp9),
                    ];
                    for (d, &(a, b)) in digits.iter().enumerate() {
                        if (is_key_pressed(a) || is_key_pressed(b) || pad_digit == Some(d as u8)) && code.len() < 4 {
                            code.push(char::from(b'0' + d as u8));
                            sfx.play("cannon", 0.3);
                        }
                    }
                    if is_key_pressed(KeyCode::Backspace) || pad_del {
                        code.pop();
                    }
                    if code.len() == 4 {
                        numpad = false;
                        match codes.level(code) {
                            Some(l) => {
                                *start_level = l;
                                *sel = ONE_PLAYER;
                                *bad = 0.0;
                                sfx.play("extra-life", 0.7);
                            }
                            None => {
                                *bad = 1.5;
                                *start_level = 1;
                                sfx.play("shield-down", 0.6);
                            }
                        }
                        code.clear();
                    }
                } else {
                    if is_key_pressed(KeyCode::Key1) {
                        *sel = ONE_PLAYER;
                    }
                    if is_key_pressed(KeyCode::Key2) {
                        *sel = TWO_PLAYERS;
                    }
                    let start = [KeyCode::Space, KeyCode::Enter, KeyCode::Z, KeyCode::F, KeyCode::Key1, KeyCode::Key2, KeyCode::KpEnter]
                        .iter()
                        .any(|&k| is_key_pressed(k))
                        || rctrl_pressed()
                        || click.is_some()
                        || touch_start
                        || open;
                    if start && *t > 0.4 && *sel >= HIGH_SCORES {
                        sfx.play("checkpoint", 0.5);
                        // (a phone has buttons for these, no row to go back to)
                        menu_at = (if touch_only { ONE_PLAYER } else { *sel }, *start_level);
                        next = Some(if *sel == HIGH_SCORES { Screen::Board { t: 0.0, marks: Vec::new(), menu: true } } else { Screen::World(world::World::open(&hall)) });
                    } else if start && *t > 0.4 {
                        sfx.play("checkpoint", 0.7);
                        music.level = *start_level;
                        run = run::Run { code: *start_level > 1, test: test_run, ..Default::default() };
                        next = Some(start_game(&cfg, &levels, &mut rec, *start_level - 1, *sel == TWO_PLAYERS, hiscore, None));
                    }
                }
                // Esc quits from the title (a browser tab has nothing to quit to)
                if !platform::WEB && is_key_pressed(KeyCode::Escape) {
                    break;
                }
                if quit_tap && !cfg!(target_os = "android") {
                    break; // desktop touch testing: like Esc
                }
                if back || quit_tap {
                    if numpad {
                        numpad = false;
                        *sel = ONE_PLAYER;
                    } else if cfg!(target_os = "android") {
                        // Back or QUIT on the title leaves the game
                        table.save("hiscores.txt");
                        std::process::exit(0);
                    }
                }
            }
            Screen::Name { queue, name, t, marks } => {
                *t += dt;
                while let Some(c) = get_char_pressed() {
                    let c = c.to_ascii_uppercase();
                    if (c.is_ascii_alphanumeric() || c == ' ' || c == '-' || c == '.') && name.chars().count() < scores::MAX_NAME {
                        name.push(c);
                    }
                }
                if is_key_pressed(KeyCode::Backspace) {
                    name.pop();
                }
                // touch: the phone's keyboard comes up (a tap brings it back), OK finishes
                let ok_tap = tc.enabled && name_ok_pad().hit(&tc.taps);
                if tc.enabled && (*t <= dt * 1.5 || (!tc.taps.is_empty() && !ok_tap)) {
                    macroquad::miniquad::window::show_keyboard(true);
                }
                if (is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || ok_tap) && *t > 0.3 {
                    let (_, score) = queue.remove(0);
                    if let Some(at) = table.insert(score, name) {
                        for m in marks.iter_mut() {
                            if *m >= at {
                                *m += 1;
                            }
                        }
                        marks.push(at);
                    }
                    table.save("hiscores.txt");
                    hiscore = table.top();
                    sfx.play("checkpoint", 0.6);
                    name.clear();
                    *t = 0.0;
                    if queue.is_empty() {
                        if tc.enabled {
                            macroquad::miniquad::window::show_keyboard(false);
                        }
                        next = Some(Screen::Board { t: 0.0, marks: marks.clone(), menu: false });
                    }
                }
            }
            Screen::Winner { run, t, watched } => {
                *t += dt;
                title_cam += 45.0 * dt;
                let go = [KeyCode::Space, KeyCode::Enter, KeyCode::Escape, KeyCode::KpEnter].iter().any(|&k| is_key_pressed(k)) || rctrl_pressed()
                    || !tc.taps.is_empty()
                    || back;
                if go && *t > 3.4 {
                    next = Some(if *watched {
                        title_screen()
                    } else if hall.takes(run) {
                        while get_char_pressed().is_some() {} // forget keys typed while playing
                        Screen::Publish(hall::Publish::new(run.clone(), rec.file(), &levels, auto_name(&tc).filter(|n| n != "PILOT")))
                    } else {
                        after_game(&run.scores, &mut table, auto_name(&tc), String::new())
                    });
                }
            }
            Screen::Publish(p) => {
                title_cam += 45.0 * dt;
                let mut press = hall::Press {
                    typed: std::iter::from_fn(get_char_pressed).collect(),
                    delete: is_key_pressed(KeyCode::Backspace),
                    yes: is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter),
                    no: is_key_pressed(KeyCode::Escape) || back,
                    touch: tc.enabled,
                };
                if tc.enabled {
                    let [yes, no] = hall::pads();
                    press.yes |= yes.hit(&tc.taps);
                    press.no |= no.hit(&tc.taps);
                    // a tap anywhere else brings up the phone's keyboard
                    if !tc.taps.is_empty() {
                        macroquad::miniquad::window::show_keyboard(p.typing() && !press.yes && !press.no);
                    }
                }
                if p.update(&hall, press, dt) {
                    next = Some(after_game(&p.run.scores, &mut table, auto_name(&tc), p.names[0].clone()));
                }
            }
            Screen::Board { t, menu, .. } => {
                *t += dt;
                title_cam += 45.0 * dt;
                let to_hall = !hall.url.is_empty() && (is_key_pressed(KeyCode::H) || board_hall_pad(false).hit(&on_buttons));
                let skip = [KeyCode::Space, KeyCode::Enter, KeyCode::Escape, KeyCode::KpEnter].iter().any(|&k| is_key_pressed(k)) || rctrl_pressed()
                    || !tc.taps.is_empty()
                    || back;
                // (at the end of a game, keys still held from playing don't skip it)
                let wait = if *menu { 0.2 } else { 1.0 };
                if to_hall && *t > wait {
                    if !*menu {
                        menu_at = (if tc.keyboard_seen { WORLD_HALL } else { ONE_PLAYER }, 1);
                    }
                    sfx.play("checkpoint", 0.5);
                    next = Some(Screen::World(world::World::open(&hall)));
                } else if (*t > 12.0 && !*menu) || (skip && *t > wait) {
                    next = Some(if *menu { title_at(menu_at.0, menu_at.1) } else { title_screen() });
                }
            }
            Screen::World(w) => {
                title_cam += 45.0 * dt;
                let press = world::Press {
                    taps: on_buttons,
                    finger: touches().first().map(|f| to_art(f.position).y),
                    enter: is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Space) || rctrl_pressed(),
                    back: is_key_pressed(KeyCode::Escape) || back,
                };
                match w.update(&hall, press, dt) {
                    world::Next::Stay => {}
                    world::Next::Leave => next = Some(title_at(menu_at.0, menu_at.1)),
                    world::Next::Watch(file, flown) => match watch_file(&file, &cfg, &levels) {
                        Ok((opened, s)) => {
                            if let Screen::Play { lvl, .. } = &s {
                                music.level = *lvl + 1;
                            }
                            run = flown;
                            watch = Some(opened);
                            next = Some(s);
                        }
                        Err(e) => w.resume(format!("{e}. WATCH IT ON ITS WEB PAGE")),
                    },
                }
            }
            Screen::Play { game, paused, lvl } if watch.is_some() => {
                // a recording plays: pause, hold right (or a finger) to run it 4x, Esc to stop
                let w = watch.as_mut().expect("checked above");
                if is_key_pressed(KeyCode::P) || is_key_pressed(KeyCode::Pause) || tc.pause_tap {
                    *paused = !*paused;
                }
                let (mut stop, taps) = (is_key_pressed(KeyCode::Escape) || back, &tc.taps);
                if *paused && tc.enabled && !tc.pause_tap && !taps.is_empty() {
                    let pads = touch::pause_pads(music_on, crt_on);
                    *paused = !pads[0].hit(taps);
                    if pads[1].hit(taps) {
                        music_on = !music_on;
                        sfx.audio.set_master(if music_on { 1.0 } else { 0.0 });
                    }
                    crt_on ^= pads[2].hit(taps);
                    stop |= pads[3].hit(taps);
                }
                let quick = is_key_down(KeyCode::Right) || is_key_down(KeyCode::D) || !touches().is_empty();
                if !*paused {
                    w.ahead += dt * steps as f32 * if quick { 4.0 } else { 1.0 };
                }
                while w.ahead > 0.0 && next.is_none() {
                    if let Some(f) = w.play.frame(game) {
                        replay::apply(game, level, &f);
                        run.touch |= f.touch();
                        w.ahead -= f.secs();
                    } else if let Some(start) = w.play.next_level(levels.len()) {
                        run.add(game);
                        music.level = start.level + 1;
                        next = Some(Screen::Play { game: start.begin(&cfg, &levels[start.level]), paused: false, lvl: start.level });
                    } else {
                        let p = &game.players[0];
                        let (good, bad) = (w.play.good, w.play.bad);
                        platform::log(&format!("replay done: level {} score {} lives {} checks {good} right, {bad} wrong, end {:08x}", *lvl + 1, p.score, p.lives, replay::checksum(game)));
                        run.add(game);
                        let won = *lvl + 1 == levels.len() && game.code_t > 0.0;
                        next = Some(if won { Screen::Winner { run: run.clone(), t: 0.0, watched: true } } else { title_screen() });
                    }
                }
                game.play_sounds(&mut sfx);
                if stop {
                    next = Some(title_screen());
                }
            }
            Screen::Play { game, paused, lvl } => {
                if back {
                    if *paused {
                        next = Some(title_screen());
                    } else {
                        *paused = true;
                    }
                } else if is_key_pressed(KeyCode::P) || is_key_pressed(KeyCode::Pause) || tc.pause_tap {
                    *paused = !*paused;
                } else if *paused && tc.enabled && !tc.taps.is_empty() {
                    // the touch pause menu
                    let pads = touch::pause_pads(music_on, crt_on);
                    if pads[0].hit(&tc.taps) {
                        *paused = false;
                    } else if pads[1].hit(&tc.taps) {
                        music_on = !music_on;
                        sfx.audio.set_master(if music_on { 1.0 } else { 0.0 });
                    } else if pads[2].hit(&tc.taps) {
                        crt_on = !crt_on;
                    } else if pads[3].hit(&tc.taps) {
                        next = Some(title_screen());
                    } else if let Some(i) = touch::section_pads(game.sections.len()).iter().position(|pd| pd.hit(&tc.taps)) {
                        // beta: jump to that section and play on
                        game.jump_to_section(i + 1, level);
                        run.skip();
                        *paused = false;
                    }
                }
                if is_key_pressed(KeyCode::Escape) {
                    next = Some(title_screen());
                }
                // debug: F4 blows up the laser bank
                if is_key_pressed(KeyCode::F4) {
                    game.debug_bank = true;
                    run.skip();
                }
                // debug: F3 swaps to level 2's music (Fifth Rotor) and back
                if is_key_pressed(KeyCode::F3) {
                    music.level = if music.level == 1 { 2 } else { 1 };
                }
                // 1-9 and 0 (= 10) on the top row or keypad jump to that section
                let digits = [
                    (KeyCode::Key1, KeyCode::Kp1), (KeyCode::Key2, KeyCode::Kp2), (KeyCode::Key3, KeyCode::Kp3),
                    (KeyCode::Key4, KeyCode::Kp4), (KeyCode::Key5, KeyCode::Kp5), (KeyCode::Key6, KeyCode::Kp6),
                    (KeyCode::Key7, KeyCode::Kp7), (KeyCode::Key8, KeyCode::Kp8), (KeyCode::Key9, KeyCode::Kp9),
                    (KeyCode::Key0, KeyCode::Kp0), // 0 = section 10
                ];
                for (i, &(a, b)) in digits.iter().enumerate() {
                    if touch::SECTION_SKIP && i < game.sections.len() && (is_key_pressed(a) || is_key_pressed(b)) {
                        game.jump_to_section(i + 1, level);
                        run.skip();
                    }
                }
                if !*paused {
                    let mut inputs = read_inputs(game.players[1].joined, mouse_mode, mouse_art);
                    if autopilot_on {
                        inputs[0] = autopilot(game, level);
                    }
                    // touch: the heli moves with the finger (like a trackpad); FIRE, BOMB and the auto crane
                    if tc.enabled {
                        let p = &game.players[0];
                        if let Some(target) = tc.target(vec2(p.x - game.cam_x, p.y - game.cam_y)) {
                            inputs[0].mouse = Some(target);
                        }
                        inputs[0].fire |= tc.fire(game.target_ahead(0));
                        inputs[0].bomb |= tc.bomb_down;
                        inputs[0].auto_crane = true;
                    }
                    // P2 drops in by pressing their fire key, only mid-level: on the
                    // level-complete screen Enter means "go on", not "player 2 joins"
                    if !game.players[1].joined
                        && matches!(game.phase, Phase::Playing)
                        && ([KeyCode::Enter, KeyCode::K, KeyCode::KpEnter].iter().any(|&k| is_key_pressed(k)) || rctrl_pressed())
                    {
                        acts |= replay::JOIN;
                    }
                    let fire_now = rctrl_pressed() || [KeyCode::Space, KeyCode::Enter, KeyCode::KpEnter, KeyCode::F, KeyCode::Z]
                        .iter()
                        .any(|&k| is_key_pressed(k))
                        || tc.fire_tap
                        || !tc.taps.is_empty();
                    let frame = rec.frame(game, std::mem::take(&mut acts), inputs, dt);
                    replay::apply(game, level, &frame);
                    // test: TK_STEPS=n plays n steps per drawn frame (quick autopilot runs)
                    for _ in 1..steps {
                        if autopilot_on && matches!(game.phase, Phase::Playing | Phase::Takeoff(_) | Phase::Landing(_)) {
                            let inputs = [autopilot(game, level), Input::default()];
                            let frame = rec.frame(game, 0, inputs, dt);
                            replay::apply(game, level, &frame);
                        }
                    }
                    game.play_sounds(&mut sfx);
                    hiscore = hiscore.max(game.hiscore);
                    if let Phase::Briefing(t) = game.phase {
                        // the briefing: fire launches the Midge (tests go on by themselves)
                        // (level 4, touch: the angle buttons first; a tap anywhere else goes on)
                        let mut on_pad = false;
                        if tc.enabled && game.laser_adjust > 0.0 {
                            for (pd, act) in angle_pads().iter().zip([replay::ANGLE_UP, replay::ANGLE_DOWN]) {
                                if pd.hit(&tc.taps) {
                                    acts |= act;
                                    on_pad = true;
                                }
                            }
                        }
                        if t > 1.0 && !on_pad && (fire_now || (crate::platform::option("TK_AUTOPILOT").is_some() && t > 2.0)) {
                            acts |= replay::LAUNCH;
                        }
                    }
                    match game.phase {
                        Phase::Clear(t) if t > 8.0 => next = Some(after_game(&game.scores(), &mut table, auto_name(&tc), String::new())),
                        // (time to read what the medals take, or fire)
                        Phase::Over(t) if t > 9.0 || (t > 2.5 && fire_now) => next = Some(after_game(&game.scores(), &mut table, auto_name(&tc), String::new())),
                        // level 1 done: the code is showing; fire (or a few seconds) goes on to level 2
                        Phase::Landing(_) if game.code_t > 8.0 || (game.code_t > 1.8 && fire_now) => {
                            run.add(game);
                            run.touch |= tc.enabled;
                            if run.level_counts() || hall.test {
                                let two = game.players[1].joined;
                                let piece = history::Piece { points: rec.points(game), two, deaths: game.deaths, earned: game.earned, left: game.pilots_left(), secs: game.time, file: rec.level_file() };
                                history::keep(*lvl, &piece, &levels);
                            }
                            if *lvl + 1 < levels.len() {
                                run.next_level();
                                let [a, b] = &game.players;
                                let carry = game::Carry { scores: [a.score, b.score], lives: Some([a.lives, if b.joined { b.lives } else { cfg.lives }]) };
                                music.level = *lvl + 2;
                                next = Some(start_game(&cfg, &levels, &mut rec, *lvl + 1, game.players[1].joined, hiscore, Some(carry)));
                            } else {
                                // all of them done
                                next = Some(Screen::Winner { run: run.clone(), t: 0.0, watched: false });
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        if let Some(mut n) = next {
            numpad = false;
            // a run from the hall is over: back to the hall
            if matches!(n, Screen::Title { .. }) {
                if let Some(mut w) = hall_left.take() {
                    w.resume(String::new());
                    n = Screen::World(w);
                }
            }
            if matches!(n, Screen::Title { .. } | Screen::Winner { .. } | Screen::World(_)) {
                watch = None;
                music.title(&sfx.audio);
                music.level = 1;
            }
            if let Screen::World(w) = std::mem::replace(&mut screen, n) {
                hall_left = watch.is_some().then_some(w);
            }
            acts = 0;
        }
        let lvl = match &screen {
            Screen::Play { lvl, .. } => *lvl,
            _ => 0,
        };
        let level = &levels[lvl];
        if lvl != last_lvl {
            terrain.clear();
            last_lvl = lvl;
        }
        if let Screen::Play { game, paused, .. } = &screen {
            music.update(&sfx.audio, game, level, *paused);
        }
        // rotor hum while flying
        let flying = matches!(&screen, Screen::Play { paused: false, .. });
        if flying && rotor.is_none() {
            rotor = sfx.play_loop("rotor-loop", 0.12);
        } else if !flying {
            if let Some(r) = rotor.take() {
                sfx.stop(r);
            }
        }
        sfx.end_frame();
        sfx.audio.pump();

        // ---------- draw into the 1920x1080 target, in art px ----------
        let cam_x = match &screen {
            Screen::Play { game, .. } => game.cam_x,
            _ => title_cam % (level.width - SCREEN_W * 2.0),
        };
        let cam_y = match &screen {
            Screen::Play { game, .. } => (game.cam_y * 2.0).round() / 2.0,
            _ => 0.0,
        };
        let shake = match &screen {
            Screen::Play { game, .. } => game.fx.shake,
            _ => 0.0,
        };
        let (sx, sy) = if shake > 0.0 { (shake_rng.gen_range(-shake, shake) * 0.5, shake_rng.gen_range(-shake, shake) * 0.5) } else { (0.0, 0.0) };
        // snap the camera to half art pixels (= whole screen pixels at 1080p)
        let cam_snap = (cam_x * 2.0).round() / 2.0;
        terrain.prepare(level, cam_snap - 64.0, cam_snap + SCREEN_W + 64.0);
        // the title lifts the land so it sits above the key boxes
        let lift = if matches!(&screen, Screen::Title { .. }) { title::LIFT } else { 0.0 };
        let mut world_cam = Camera2D::from_display_rect(Rect::new(cam_snap + sx, cam_y + sy + lift, SCREEN_W, SCREEN_H));
        world_cam.render_target = Some(rt.clone());
        world_cam.zoom.y = -world_cam.zoom.y; // render targets are stored bottom-up
        set_camera(&world_cam);
        clear_background(BLACK);
        terrain.draw_sky_at(level, cam_snap, cam_y);
        terrain.draw_land_at(cam_snap, cam_y);
        match &screen {
            Screen::Play { game, .. } => game.draw_world(level, &sprites, &glow, &add),
            Screen::Name { .. } | Screen::Board { .. } | Screen::Winner { .. } | Screen::Publish(_) | Screen::World(_) => {}
            Screen::Title { t, .. } => {
                // fill under the lifted land, then the two KX-2s at work
                // deep ground under the lifted land, darkening downwards
                for k in 0..6 {
                    let a = 0.55 + k as f32 * 0.09;
                    let y = SCREEN_H - 14.0 + k as f32 * 4.0;
                    draw_rectangle(cam_snap - 8.0, y, SCREEN_W + 16.0, 4.0, Color::new(0.07, 0.08, 0.04, a));
                }
                draw_rectangle(cam_snap - 8.0, SCREEN_H + 10.0, SCREEN_W + 16.0, lift, Color::new(0.07, 0.08, 0.04, 1.0));
                show.draw(&sprites, level, cam_snap, *t);
            }
        }

        // ---------- screen-space overlay (HUD, text) ----------
        let mut ui_cam = Camera2D::from_display_rect(Rect::new(0.0, 0.0, SCREEN_W, SCREEN_H));
        ui_cam.render_target = Some(rt.clone());
        ui_cam.zoom.y = -ui_cam.zoom.y;
        set_camera(&ui_cam);
        match &screen {
            Screen::Play { game, paused, .. } => {
                hud::draw(game, &sprites, clock, !tc.enabled || tc.keyboard_seen);
                if let Phase::Briefing(t) = game.phase {
                    let a = (t / 0.4).min(1.0);
                    let page = match game.level_no {
                        5.. => &sprites.briefing5,
                        4 => &sprites.briefing4,
                        _ => &sprites.briefing,
                    };
                    draw_texture_ex(page, 0.0, 0.0, Color::new(1.0, 1.0, 1.0, a), DrawTextureParams { dest_size: Some(vec2(SCREEN_W, SCREEN_H)), ..Default::default() });
                    if game.laser_adjust > 0.0 {
                        draw_angle_choice(game, &sprites, clock, &tc);
                    }
                }
                // (somebody else's run doesn't give away this device's codes)
                game.draw_message(if watch.is_some() { None } else { codes.of(game.level_no + 1) });
                if game.code_t > 1.2 && watch.is_none() && run.skipped_here {
                    draw_text_px_centered("STAGES SKIPPED: THIS LEVEL DOESN'T COUNT FOR THE HALL OF FAME", SCREEN_W / 2.0, 290.0, 1.0, Color::new(1.0, 0.6, 0.45, 1.0), None);
                }
                if let Phase::Over(t) = game.phase {
                    run::draw_medal_help(296.0, t);
                }
                if watch.is_some() {
                    let how = if tc.enabled && !tc.keyboard_seen { "RECORDING    HOLD A FINGER DOWN: FASTER    PAUSE TO STOP" } else { "RECORDING    HOLD RIGHT: FASTER    P: PAUSE    ESC: STOP" };
                    draw_text_px_centered(how, SCREEN_W / 2.0, SCREEN_H - 14.0, 1.0, Color::new(1.0, 1.0, 0.7, 0.8), Some(BLACK));
                }
                if !*paused && matches!(game.phase, Phase::Playing) {
                    tc.draw(clock, game.midge);
                }
                if *paused {
                    draw_rectangle(0.0, 0.0, SCREEN_W, SCREEN_H, Color::new(0.0, 0.0, 0.05, 0.5));
                    draw_text_px_centered("PAUSED", SCREEN_W / 2.0, 200.0, 6.0, WHITE, Some(BLACK));
                    if tc.enabled {
                        for pd in touch::pause_pads(music_on, crt_on) {
                            pd.draw(Color::new(0.6, 0.7, 1.0, 1.0));
                        }
                        let secs = touch::section_pads(if watch.is_some() { 0 } else { game.sections.len() });
                        if !secs.is_empty() {
                            draw_text_px_centered("A LEVEL WITH SKIPPED STAGES DOESN'T COUNT FOR THE HALL OF FAME", SCREEN_W / 2.0, 464.0, 1.0, WHITE, Some(BLACK));
                            draw_text_px_centered("SKIP TO SECTION (BETA)", SCREEN_W / 2.0, 476.0, 2.0, Color::new(1.0, 0.85, 0.4, 1.0), Some(BLACK));
                        }
                        for (i, pd) in secs.iter().enumerate() {
                            // the section being played has a gold edge
                            let edge = if i == game.checkpoint { Color::new(1.0, 0.85, 0.3, 1.0) } else { Color::new(0.6, 0.7, 1.0, 1.0) };
                            pd.draw(edge);
                        }
                    } else {
                        draw_text_px_centered("P RESUME   ESC TITLE   V CRT   M MOUSE   N SOUND", SCREEN_W / 2.0, 290.0, 2.0, WHITE, None);
                    }
                }
            }
            Screen::Title { sel, t, code, bad, start_level } => {
                draw_title(*sel, menu_rows, *t, hiscore, &sprites, &logo, mouse_mode, crt_on, code, *bad, *start_level, &tc);
                if notice.1 > 0.0 {
                    notice.1 -= dt;
                    draw_rectangle(SCREEN_W / 2.0 - 240.0, 266.0, 480.0, 20.0, Color::new(0.02, 0.02, 0.08, 1.0));
                    draw_text_px_centered(&notice.0, SCREEN_W / 2.0, 271.0, 2.0, Color::new(1.0, 0.5, 0.4, 1.0), Some(BLACK));
                }
                if tc.enabled && !numpad {
                    draw_touch_buttons(*t); // on top of the key boxes
                    touch::draw_quit();
                }
                if numpad {
                    touch::draw_code_screen(code, *t);
                }
                // Android: what the sound output is doing (bottom of the title screen)
                let snd = audio::status();
                if !snd.is_empty() && !numpad {
                    // for now always shown, to track down phones with no sound
                    let ok = snd.starts_with("AAUDIO");
                    let c = if ok { Color::new(0.6, 0.9, 0.6, 1.0) } else { Color::new(1.0, 0.5, 0.5, 1.0) };
                    let master = if music_on { "" } else { "  (SOUND OFF)" };
                    let paused = if audio::app_paused() { "  (APP PAUSED)" } else { "" };
                    draw_text_px_centered(&format!("{}{master}{paused}", snd.to_uppercase()), SCREEN_W / 2.0, SCREEN_H - 22.0, 2.0, c, Some(BLACK));
                }
            }
            Screen::Name { queue, name, t, .. } => {
                draw_name_entry(queue[0], name, *t, clock);
                if tc.enabled {
                    name_ok_pad().draw(hud::player_color(queue[0].0));
                }
            }
            Screen::Winner { run, t, watched } => run::draw_winner(run, &sprites, cfg.scale, *t, *watched),
            Screen::Publish(p) => p.draw(tc.enabled && !tc.keyboard_seen, clock),
            Screen::Board { t, marks, menu } => {
                draw_board(&table, marks, *t, *menu);
                if !hall.url.is_empty() {
                    board_hall_pad(!tc.enabled || tc.keyboard_seen).draw(hud::GALLIUM[0]);
                }
            }
            Screen::World(w) => w.draw(&hall, tc.enabled && !tc.keyboard_seen, clock),
        }

        // ---------- present ----------
        set_default_camera();
        clear_background(BLACK);
        gl_use_material(&crt);
        crt.set_uniform("crt", if crt_on { 1.0f32 } else { 0.0f32 });
        draw_texture_ex(&rt.texture, ox, oy, WHITE, DrawTextureParams { dest_size: Some(vec2(SCREEN_W * scale_x, SCREEN_H * scale_y)), ..Default::default() });
        gl_use_default_material();

        // automated screenshots
        if let Some(i) = shots.iter().position(|(t, _)| clock >= *t) {
            let (_, path) = shots.remove(i);
            // render target rows are stored bottom-up; flip and make opaque for the PNG
            let mut img = rt.texture.get_texture_data();
            let (w, h) = (img.width as usize, img.height as usize);
            let mut out = img.bytes.clone();
            for y in 0..h {
                let src = &img.bytes[(h - 1 - y) * w * 4..(h - y) * w * 4];
                out[y * w * 4..(y + 1) * w * 4].copy_from_slice(src);
            }
            for a in out.iter_mut().skip(3).step_by(4) {
                *a = 255;
            }
            img.bytes = out;
            img.export_png(&path);
        }
        if quit_at.is_some_and(|q| clock >= q) {
            break;
        }
        next_frame().await;
    }
    table.save("hiscores.txt");
    // test: TK_RECORD=file keeps the recording of the last run
    if let Ok(name) = std::env::var("TK_RECORD") {
        let file = rec.file();
        eprintln!("recording: {} bytes to {name}", file.len());
        if let Err(e) = std::fs::write(&name, file) {
            eprintln!("recording: {e}");
        }
    }
}

/// The name for the high scores when there's nothing to type with (a phone with
/// no keyboard): the owner's name from the phone's device name ("Glen's Pixel"
/// gives GLEN), else PILOT. None when a keyboard is there: then the player types.
fn auto_name(tc: &touch::Touch) -> Option<String> {
    if !tc.enabled || tc.keyboard_seen {
        return None;
    }
    // MainActivity writes the phone's device name here when the app starts
    let device = platform::read_save("device-name.txt").unwrap_or_default();
    Some(owner_from_device_name(&device))
}

fn owner_from_device_name(device: &str) -> String {
    let device = device.trim().replace('\u{2019}', "'");
    let owner = device.split_once("'s ").or_else(|| device.split_once("' ")).map(|(a, _)| a).unwrap_or("");
    let name: String = owner
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '-' || *c == '.')
        .take(scores::MAX_NAME)
        .collect();
    let name = name.trim().to_string();
    if name.is_empty() { "PILOT".to_string() } else { name }
}

/// The title menu rows (art px). `touch_only`: a phone, where the last two are buttons
/// below the help instead, big enough for a thumb.
fn title_rows(touch_only: bool) -> [f32; 5] {
    if touch_only { [172.0, 198.0, 224.0, 0.0, 0.0] } else { [160.0, 182.0, 204.0, 226.0, 248.0] }
}

const TITLE_ITEMS: [&str; 5] = ["1 PLAYER", "2 PLAYERS", "LEVEL CODE", "HIGH SCORES", "WORLD HALL OF FAME"];

/// The high scores and the hall on a phone's start screen.
fn title_pad(row: usize) -> touch::Pad {
    touch::Pad::new(SCREEN_W / 2.0 - 290.0 + (row - HIGH_SCORES) as f32 * 250.0, 384.0, 240.0, 48.0, TITLE_ITEMS[row])
}

/// Which of the `rows` menu rows a tap or click is on, if any.
fn title_row(p: Vec2, rows: usize, touch_only: bool) -> Option<usize> {
    let cx = SCREEN_W / 2.0;
    let ys = title_rows(touch_only);
    (0..rows).find(|&i| {
        if touch_only && i >= HIGH_SCORES {
            return title_pad(i).hit(&[p]);
        }
        let above = if touch_only { 6.0 } else { 4.0 };
        p.x > cx - 140.0 && p.x < cx + 140.0 && p.y > ys[i] - above && p.y < ys[i] - above + ys[1] - ys[0]
    })
}

/// From the high scores to the world hall of fame.
fn board_hall_pad(keys: bool) -> touch::Pad {
    touch::Pad::new(SCREEN_W / 2.0 - 130.0, 452.0, 260.0, 32.0, if keys { "H: WORLD HALL OF FAME" } else { "WORLD HALL OF FAME" })
}

/// The OK button under the name box (touch).
fn name_ok_pad() -> touch::Pad {
    touch::Pad::new(SCREEN_W / 2.0 - 60.0, 310.0, 120.0, 40.0, "OK")
}

/// The title logo picture plus a white copy for the light sweep.
struct Logo {
    tex: Texture2D,
    flash: Texture2D,
}

#[allow(clippy::too_many_arguments)]
fn draw_title(sel: usize, rows: usize, t: f32, hiscore: i32, sp: &Sprites, logo: &Logo, mouse_mode: bool, crt_on: bool, code: &str, bad: f32, start_level: usize, tc: &touch::Touch) {
    // a phone with no keyboard or controller: touch help instead of the key boxes, 1 player only
    let touch_only = tc.enabled && !tc.keyboard_seen;
    let cx = SCREEN_W / 2.0;
    let shadow = Some(Color::new(0.05, 0.03, 0.12, 1.0));
    draw_rectangle(0.0, 0.0, SCREEN_W, SCREEN_H, Color::new(0.02, 0.01, 0.06, 0.35));
    draw_text_px_centered(&format!("HI {:07}", hiscore), cx, 30.0, 2.0, Color::new(1.0, 0.9, 0.6, 1.0), None);
    // logo picture (title.logo in tuning.json: chrome or sunset) with a light sweep
    let (lw, lh) = (logo.tex.width(), logo.tex.height());
    let (lx, ly) = ((cx - lw / 2.0).round(), (98.0 - lh / 2.0).round());
    draw_texture(&logo.tex, lx, ly, WHITE);
    // the sweep: thin slices of the white copy, brightest in the middle of the band
    let sweep = ((t * 0.5) % 1.5) * (lw + 120.0) - 60.0;
    let mut sx = (sweep - 40.0).max(0.0);
    while sx < (sweep + 40.0).min(lw) {
        let a = (1.0 - (sx - sweep).abs() / 40.0) * 0.55;
        let src = Rect::new(sx, 0.0, 2.0, lh);
        let params = DrawTextureParams { source: Some(src), dest_size: Some(vec2(2.0, lh)), ..Default::default() };
        draw_texture_ex(&logo.flash, lx + sx, ly, Color::new(1.0, 1.0, 1.0, a), params);
        sx += 2.0;
    }
    draw_text_px_centered("TANDEM ROTOR ASSAULT", cx, 135.0, 2.0, Color::new(1.0, 0.82, 0.3, 1.0), Some(Color::new(0.1, 0.03, 0.1, 1.0)));
    // menu with a torpedo cursor
    let rows_y = title_rows(touch_only);
    for (i, item) in TITLE_ITEMS.iter().enumerate().take(rows) {
        if touch_only && i >= HIGH_SCORES {
            title_pad(i).draw(Color::new(0.6, 0.7, 1.0, 1.0));
            continue;
        }
        let y = rows_y[i];
        let c = if i == sel { WHITE } else { Color::new(0.6, 0.6, 0.75, 1.0) };
        if i == TWO_PLAYERS && touch_only {
            // greyed out until a keyboard or controller is used
            draw_text_px(item, cx - 90.0, y, 3.0, Color::new(0.35, 0.35, 0.45, 1.0), shadow);
            draw_text_px("KEYBOARD OR PAD", cx + 104.0, y + 4.0, 2.0, Color::new(0.5, 0.5, 0.62, 1.0), shadow);
            continue;
        }
        draw_text_px(item, cx - 90.0, y, 3.0, c, shadow);
        if i == sel {
            sp.torpedo[0].draw(0, 0, cx - 120.0 + (t * 6.0).sin() * 3.0, y + 7.0, 0.8, 0.0, false, WHITE);
        }
    }
    // the code box: four digit cells
    for k in 0..4 {
        let x = cx + 46.0 + k as f32 * 20.0;
        let y = rows_y[LEVEL_CODE] - 2.0;
        let edge = if sel == LEVEL_CODE { Color::new(1.0, 0.9, 0.5, 1.0) } else { Color::new(0.45, 0.45, 0.6, 1.0) };
        draw_rectangle(x, y, 16.0, 19.0, Color::new(0.06, 0.05, 0.14, 0.95));
        draw_rectangle_lines(x, y, 16.0, 19.0, 1.0, edge);
        if let Some(ch) = code.chars().nth(k) {
            draw_text_px_centered(&ch.to_string(), x + 8.5, y + 3.0, 3.0, WHITE, None);
        } else if sel == LEVEL_CODE && k == code.len() && ((t * 3.0) as i32) % 2 == 0 {
            draw_rectangle(x + 4.0, y + 15.0, 8.0, 2.0, WHITE);
        }
    }
    // one line under the menu: about the level code, else PRESS FIRE
    let msg_y = 272.0;
    if bad > 0.0 {
        draw_text_px_centered("WRONG CODE", cx, msg_y, 2.0, Color::new(1.0, 0.35, 0.4, 1.0), shadow);
    } else if start_level > 1 && sel < LEVEL_CODE {
        draw_text_px_centered(&format!("CODE OK  PRESS FIRE TO START AT LEVEL {start_level}"), cx, msg_y, 2.0, Color::new(0.4, 1.0, 0.5, 1.0), shadow);
    } else if sel == LEVEL_CODE {
        let ask = if tc.enabled && !tc.keyboard_seen { "TAP IN THE 4 DIGIT CODE" } else { "TYPE THE 4 DIGIT CODE" };
        draw_text_px_centered(ask, cx, msg_y, 2.0, Color::new(0.8, 0.85, 1.0, 1.0), shadow);
    } else if ((t * 2.0) as i32) % 2 == 0 {
        draw_text_px_centered("PRESS FIRE", cx, msg_y, 2.0, Color::new(1.0, 1.0, 0.6, 1.0), None);
    }
    if touch_only {
        draw_touch_help(t, tc.mode);
        return;
    }
    // key boxes: P1 cyan on the left, P2 pink on the right
    let p1 = [("MOVE", "W A S D"), ("FIRE", "SPACE / F"), ("BOMB", "L-SHIFT / G"), ("CRANE", "E")];
    // in the browser Ctrl isn't a fire key and there's nothing to quit to
    let p2_fire = if platform::WEB { "ENTER / K" } else { "R-CTRL / ENTER" };
    let p2 = [("MOVE", "ARROW KEYS"), ("FIRE", p2_fire), ("BOMB", "R-SHIFT / L"), ("CRANE", "/  OR  R-ALT")];
    // at the bottom corners, leaving the middle for the two helis
    key_box(24.0, SCREEN_H - 132.0, "PLAYER 1", &p1, hud::player_color(0), t);
    key_box(SCREEN_W - 24.0 - 300.0, SCREEN_H - 132.0, "PLAYER 2", &p2, hud::player_color(1), t);
    let note = Color::new(0.8, 0.85, 1.0, 1.0);
    // a soft dark band so the help lines read over the hills
    draw_rectangle(cx - 148.0, 287.0, 296.0, 52.0, Color::new(0.02, 0.02, 0.08, 0.5));
    draw_rectangle(cx - 150.0, 289.0, 300.0, 48.0, Color::new(0.02, 0.02, 0.08, 0.5));
    draw_text_px_centered("CRANE = WINCH UP PILOTS, CRATES AND FUEL. HOVER LOW OVER THEM", cx, 292.0, 1.0, Color::new(1.0, 0.9, 0.5, 1.0), shadow);
    draw_text_px_centered("PLAYING ALONE: EITHER SET OF KEYS WORKS (ALSO Z FIRE, X BOMB, H CRANE)", cx, 304.0, 1.0, note, shadow);
    draw_text_px_centered("PLAYER 2 CAN JOIN ANY TIME WITH THEIR FIRE KEY", cx, 316.0, 1.0, note, shadow);
    let quit = if platform::WEB { "" } else { "   ESC QUIT" };
    let hint = format!("M MOUSE {}   V CRT {}   N SOUND   P PAUSE   F11 FULL SCREEN{quit}", if mouse_mode { "ON" } else { "OFF" }, if crt_on { "ON" } else { "OFF" });
    draw_text_px_centered(&hint, cx, 328.0, 1.0, note, shadow);
}

/// A box listing one player's keys, keys drawn as dark key caps.
fn key_box(x: f32, y: f32, title: &str, rows: &[(&str, &str)], col: Color, t: f32) {
    let (w, h) = (300.0, 124.0);
    draw_rectangle(x, y, w, h, Color::new(col.r * 0.16, col.g * 0.16, col.b * 0.2 + 0.04, 0.92));
    draw_rectangle_lines(x, y, w, h, 2.0, col);
    draw_text_px(title, x + 10.0, y + 9.0, 2.0, col, Some(Color::new(0.02, 0.02, 0.06, 1.0)));
    for (i, (label, keys)) in rows.iter().enumerate() {
        let ry = y + 34.0 + i as f32 * 22.0;
        draw_text_px(label, x + 12.0, ry + 3.0, 2.0, col, None);
        let kw = pixel::text_width(keys, 2.0) + 10.0;
        let kx = x + 96.0;
        let crane = *label == "CRANE";
        // the crane key gets a pulsing gold edge so it's easy to spot
        let edge = if crane { Color::new(1.0, 0.85, 0.3, 0.6 + 0.4 * (t * 4.0).sin().abs()) } else { Color::new(0.5, 0.5, 0.65, 1.0) };
        draw_rectangle(kx, ry, kw, 17.0, Color::new(0.15, 0.15, 0.24, 1.0));
        draw_rectangle(kx, ry + 15.0, kw, 2.0, Color::new(0.07, 0.07, 0.12, 1.0));
        draw_rectangle_lines(kx, ry, kw, 17.0, 1.0, edge);
        draw_text_px(keys, kx + 5.0, ry + 3.0, 2.0, WHITE, None);
    }
}

/// See-through FIRE and BOMB buttons where they'll be in the game; FIRE pulses
/// because pressing it starts the game.
fn draw_touch_buttons(t: f32) {
    let glow = 0.5 + 0.5 * (t * 4.0).sin().abs();
    for (b, label, pulse) in [(touch::FIRE, "FIRE", true), (touch::BOMB, "BOMB", false)] {
        let a = if pulse { 0.4 + 0.5 * glow } else { 0.4 };
        draw_circle(b.c.x, b.c.y, b.r, Color::new(0.6, 0.7, 1.0, if pulse { 0.12 + 0.12 * glow } else { 0.12 }));
        draw_circle_lines(b.c.x, b.c.y, b.r, 2.0, Color::new(1.0, 1.0, if pulse { 0.6 } else { 1.0 }, a));
        draw_text_px_centered(label, b.c.x, b.c.y - 5.0, 2.0, Color::new(1.0, 1.0, 1.0, 0.6 + 0.3 * if pulse { glow } else { 0.0 }), None);
    }
}

/// The title's help for touch play: how to fly, the buttons, the crane.
fn draw_touch_help(t: f32, mode: touch::FireMode) {
    let fire_help = match mode {
        touch::FireMode::Auto => "GUNS FIRE BY THEMSELVES. TAP FIRE: AUTO ON/OFF",
        touch::FireMode::Hold => "RIGHT THUMB: HOLD FIRE TO SHOOT, BOMB ABOVE IT",
        touch::FireMode::Sticky => "RIGHT THUMB: TAP FIRE TO START/STOP, BOMB ABOVE",
    };
    let cx = SCREEN_W / 2.0;
    let shadow = Some(Color::new(0.05, 0.03, 0.12, 1.0));
    let col = hud::player_color(0);
    draw_rectangle(cx - 290.0, 284.0, 580.0, 70.0, Color::new(0.02, 0.02, 0.08, 0.6));
    draw_rectangle_lines(cx - 290.0, 284.0, 580.0, 70.0, 1.0, Color::new(col.r, col.g, col.b, 0.6));
    let note = Color::new(0.8, 0.85, 1.0, 1.0);
    let gold = Color::new(1.0, 0.9, 0.5, 0.75 + 0.25 * (t * 3.0).sin());
    draw_text_px_centered("DRAG ANYWHERE TO FLY: THE HELI MOVES WITH YOUR FINGER", cx, 289.0, 2.0, note, shadow);
    draw_text_px_centered(fire_help, cx, 305.0, 2.0, note, shadow);
    draw_text_px_centered("CRANE: JUST HOVER LOW OVER PILOTS AND CRATES", cx, 321.0, 2.0, gold, shadow);
    draw_text_px_centered("BACK PAUSES.  KEYBOARD OR PAD: 2 PLAYERS", cx, 337.0, 2.0, note, shadow);
}

fn draw_name_entry(who: (usize, i32), name: &str, t: f32, clock: f32) {
    let cx = SCREEN_W / 2.0;
    let col = hud::player_color(who.0);
    let sh = Some(Color::new(0.05, 0.03, 0.12, 1.0));
    draw_rectangle(0.0, 0.0, SCREEN_W, SCREEN_H, Color::new(0.02, 0.01, 0.06, 0.6));
    draw_text_px_centered("NEW HIGH SCORE", cx, 110.0, 5.0, Color::new(1.0, 0.85, 0.3, 1.0), sh);
    draw_text_px_centered(&format!("PLAYER {}   {:07}", who.0 + 1, who.1), cx, 170.0, 3.0, col, sh);
    draw_text_px_centered("TYPE YOUR NAME AND PRESS ENTER", cx, 220.0, 2.0, WHITE, sh);
    let (bw, bh) = (360.0, 44.0);
    draw_rectangle(cx - bw / 2.0, 250.0, bw, bh, Color::new(0.06, 0.05, 0.14, 0.95));
    draw_rectangle_lines(cx - bw / 2.0, 250.0, bw, bh, 2.0, col);
    let shown = if ((clock * 3.0) as i32) % 2 == 0 && name.chars().count() < scores::MAX_NAME { format!("{name}_") } else { name.to_string() };
    draw_text_px_centered(&shown, cx, 258.0, 5.0, WHITE, None);
    let _ = t;
}

fn draw_board(table: &scores::Table, marks: &[usize], t: f32, menu: bool) {
    let cx = SCREEN_W / 2.0;
    let sh = Some(Color::new(0.05, 0.03, 0.12, 1.0));
    draw_rectangle(0.0, 0.0, SCREEN_W, SCREEN_H, Color::new(0.02, 0.01, 0.06, 0.55));
    draw_text_px_centered("TOP 10 PILOTS", cx, 60.0, 5.0, Color::new(1.0, 0.85, 0.3, 1.0), sh);
    for (i, (score, name)) in table.entries.iter().enumerate() {
        let y = 130.0 + i as f32 * 32.0;
        let lit = marks.contains(&i) && ((t * 4.0) as i32) % 2 == 0;
        let c = if lit { Color::new(0.4, 1.0, 0.5, 1.0) } else if i == 0 { Color::new(1.0, 0.9, 0.6, 1.0) } else { WHITE };
        draw_text_px(&format!("{:>2}", i + 1), cx - 230.0, y, 3.0, c, sh);
        draw_text_px(name, cx - 170.0, y, 3.0, c, sh);
        let sc = format!("{:07}", score);
        draw_text_px(&sc, cx + 230.0 - pixel::text_width(&sc, 3.0), y, 3.0, c, sh);
    }
    if (menu || t > 1.0) && ((t * 2.0) as i32) % 2 == 0 {
        draw_text_px_centered("PRESS FIRE", cx, 500.0, 2.0, Color::new(1.0, 1.0, 0.6, 1.0), None);
    }
}

#[cfg(test)]
mod flyer_tests {
    use super::*;
    use crate::game::Kind;

    /// What went wrong on a flight, in frames.
    #[derive(Default, Debug)]
    struct Bad {
        fighters: i32, // a fighter touching the land or a thing standing on it
        swarms: i32,   // the same for the spinners
        deep: i32,     // any flyer right inside the land
        shaking: i32,  // a flyer jumping up and down from frame to frame
        tight: i32,    // pickups dropped with no room to fetch them
    }

    /// Flies a level on the autopilot (2 players, god mode) with the random numbers from `seed`.
    fn fly(n: usize, seed: u64) -> Bad {
        let tuning = tuning::Tuning::parse(&assets::read_text("tuning.json"));
        let level = Level::parse(&assets::read_text(&format!("levels/level{n}.txt")));
        macroquad::rand::srand(seed);
        let mut g = Game::new(tuning::Cfg::from(&tuning), &level, true, 0, n, None);
        g.god = true;
        let mut bad = Bad::default();
        let mut last = std::collections::HashMap::new(); // height and last step of each flyer
        for _ in 0..60 * 420 {
            if matches!(g.phase, Phase::Briefing(_)) {
                g.launch();
            }
            let inp = autopilot(&g, &level);
            g.update(&level, [inp, inp], 1.0 / 60.0);
            for q in g.pickups.iter().filter(|q| q.t < 0.02) {
                if (-35..=35).any(|d| [-30.0, 0.0, 30.0].iter().any(|x| level.solid(q.x + x, q.y + d as f32))) {
                    bad.tight += 1;
                    eprintln!("level {n} seed {seed} pickup x={:.0} y={:.0}", q.x, q.y);
                }
            }
            for e in g.enemies.iter().filter(|e| !e.dead && matches!(e.kind, Kind::Whirler | Kind::Blade | Kind::Cone | Kind::Panel | Kind::Fighter)) {
                if e.x < g.cam_x || e.x > g.cam_x + SCREEN_W {
                    continue;
                }
                let (y, step) = last.get(&e.id).copied().unwrap_or((e.y, 0.0));
                let now: f32 = e.y - y;
                bad.shaking += (now * step < 0.0 && now.abs().min(step.abs()) > 5.0) as i32;
                last.insert(e.id, (e.y, now));
                // inside a thing standing on the land (fuel tank, tank, tower...)?
                let (fw, fh) = e.kind.half();
                let on_thing = g.enemies.iter().any(|o| {
                    let (ow, oh) = o.kind.half();
                    !o.dead && o.kind.on_ground() && !(o.kind == Kind::Rocket && o.state != 0) && (o.x - e.x).abs() < ow + fw * 0.6 && (o.y - e.y).abs() < oh + fh * 0.6
                });
                if on_thing || level.solid(e.x, e.y + 6.0) || level.solid(e.x, e.y - 6.0) {
                    let count = if e.kind == Kind::Fighter { &mut bad.fighters } else { &mut bad.swarms };
                    *count += 1;
                    if *count <= 5 {
                        eprintln!("level {n} seed {seed} {:?} x={:.0} y={:.0} t={:.1}", e.kind, e.x, e.y, g.time);
                    }
                }
                bad.deep += [-8.0, 0.0, 8.0].iter().all(|d| level.solid(e.x, e.y + d)) as i32;
            }
            if g.cam_x > level.width - SCREEN_W * 1.5 {
                break;
            }
        }
        eprintln!("level {n} seed {seed}: cam_x {:.0}/{:.0} {bad:?}", g.cam_x, level.width);
        assert!(g.cam_x > level.width * 0.6, "level {n} was not flown");
        bad
    }

    /// Levels 1 and 2. (With seeds 4, 31, 36, 1006 and 2019 the scroll once dragged a
    /// fighter into a hill.)
    #[test]
    fn flyers_keep_out_of_the_land() {
        let _alone = replay::ONE_GAME.lock();
        for (n, seed) in [(1, 4), (1, 2019), (2, 4), (2, 31), (2, 36), (2, 1006), (2, 2019)] {
            let bad = fly(n, seed);
            assert!(bad.fighters == 0 && bad.swarms == 0 && bad.deep == 0 && bad.shaking < 10 && bad.tight == 0, "level {n}: {bad:?}");
        }
    }

    /// Levels 4 and 5 are full of walls, roofs and turrets. A flyer may clip a corner there,
    /// but not fly through the buildings (it was 600 deep frames in level 4).
    #[test]
    fn flyers_go_round_buildings() {
        let _alone = replay::ONE_GAME.lock();
        for (n, seed) in [(4, 1), (4, 2), (5, 1), (5, 2)] {
            let bad = fly(n, seed);
            assert!(bad.fighters < 60 && bad.deep < 120 && bad.shaking < 40 && bad.tight == 0, "level {n}: {bad:?}");
        }
    }

    /// On the diagonals of levels 3 (the Midge) and 5 (the heli): the view follows the land
    /// under the ship, and forward with down (or up), then no keys at all, flies along the
    /// tunnel without touching it. Pulling back ends it.
    #[test]
    fn dives_follow_the_slope() {
        let _alone = replay::ONE_GAME.lock();
        let cfg = tuning::Cfg::from(&tuning::Tuning::parse(&assets::read_text("tuning.json")));
        for (n, least) in [(3, 800), (5, 300)] {
            let level = Level::parse(&assets::read_text(&format!("levels/level{n}.txt")));
            macroquad::rand::srand(5);
            let mut g = Game::new(cfg.clone(), &level, false, 0, n, None);
            g.god = true;
            let (mut free, mut frames, mut touching, mut jumps) = (false, 0, 0, 0);
            for _ in 0..60 * 900 {
                if matches!(g.phase, Phase::Briefing(_)) {
                    g.launch();
                }
                let p = &g.players[0];
                let (c, h) = p.hitbox(&cfg);
                let (roof, floor) = (level.ceil_at(c.x, c.y), level.ground_at(c.x, c.y));
                // let go of the keys once in a dive in the middle of the tunnel
                free = p.follow && p.hoist.is_none() && (free || floor - roof > 90.0 && (roof + floor - 2.0 * c.y).abs() < 30.0);
                let inp = if free { Input::default() } else { autopilot(&g, &level) };
                let (x, view) = (p.x, g.cam_y);
                g.update(&level, [inp, Input::default()], 1.0 / 60.0);
                let p = &g.players[0];
                if free && p.follow && p.x != x {
                    let (c, _) = p.hitbox(&cfg);
                    frames += 1;
                    if [(0.0, -h.y), (0.0, h.y), (-h.x, 0.0), (h.x, 0.0)].iter().any(|d| level.solid(c.x + d.0, c.y + d.1)) {
                        touching += 1;
                        eprintln!("level {n} touches at {:.0},{:.0}", c.x / 22.5, c.y / 22.5);
                    }
                }
                jumps += (g.maze.is_none() && (g.cam_y - view).abs() > 8.0) as i32;
                if g.code_t > 0.0 {
                    break;
                }
            }
            eprintln!("level {n}: {frames} frames hands off, {touching} touching, {jumps} jumps");
            assert!(g.code_t > 0.0, "level {n} isn't finished");
            assert!(frames >= least && touching * 20 < frames && jumps == 0);
        }
    }

    /// Pulling back ends a dive, up and down don't, and it doesn't start on the level.
    #[test]
    fn dives_start_and_stop() {
        let _alone = replay::ONE_GAME.lock();
        let cfg = tuning::Cfg::from(&tuning::Tuning::parse(&assets::read_text("tuning.json")));
        let level = Level::parse(&assets::read_text("levels/level3.txt"));
        let mut g = Game::new(cfg, &level, false, 0, 3, None);
        g.god = true;
        g.launch();
        let keys = |mx: f32, my: f32| [Input { mx, my, ..Default::default() }, Input::default()];
        while g.dive < 0.9 {
            let inp = if g.phase == Phase::Playing { autopilot(&g, &level) } else { Input::default() };
            // (without the autopilot's own dive)
            let mx = if g.dive > 0.2 { 0.0 } else { inp.mx };
            g.update(&level, [Input { mx, ..inp }, Input::default()], 1.0 / 60.0);
            assert!(!g.players[0].follow);
        }
        for (mx, my, on) in [(1.0, 0.0, false), (0.0, 1.0, false), (1.0, 1.0, true), (0.0, 0.0, true), (0.0, -1.0, true), (0.0, 1.0, true), (1.0, 0.0, true), (-1.0, 0.0, false), (0.0, 0.0, false)] {
            for _ in 0..5 {
                g.update(&level, keys(mx, my), 1.0 / 60.0);
            }
            assert_eq!(g.players[0].follow, on, "keys {mx} {my}");
        }
        // nose down in a dive, and nose up out of one: the bolts leave the gun, the way it points
        for (dive, down) in [(true, 1.0), (false, -1.0)] {
            g.bullets.clear();
            g.players[0].fire_cd = 0.0;
            g.players[0].tilt = 40.0 * down;
            g.players[0].follow = dive;
            let inp = Input { mx: 1.0, my: down, fire: true, ..Default::default() };
            g.update(&level, [inp, Input::default()], 1.0 / 60.0);
            let (p, b) = (&g.players[0], &g.bullets[0]);
            assert_eq!(p.follow, dive);
            let nose = p.nose_gun() - vec2(p.x, p.y);
            let way = vec2(b.vx, b.vy).normalize();
            let off = vec2(b.x, b.y) - p.nose_gun();
            assert!((way.y.asin() - p.tilt.to_radians()).abs() < 0.05, "bolt {way} tilt {}", p.tilt);
            assert!(nose.y * down > 15.0 && off.dot(vec2(-way.y, way.x)).abs() < 3.0, "gun {nose} bolt off by {off}");
        }
    }
}
