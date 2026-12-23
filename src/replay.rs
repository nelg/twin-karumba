//! Recording a run and playing it back.
//!
//! A recording is not video. It holds what the players pressed, frame by frame, plus the
//! starting number of the random generator. Playing the same controls into the same game
//! gives the same run, so a whole game fits in a small file. For that to work:
//! - the live game and a playback go through the same `apply()`, with rounded controls,
//! - the game's own code only uses random numbers from macroquad's global generator, which
//!   `begin()` seeds at the start of each level (nothing drawn on screen may use it),
//! - the maths has to be the same on every system (`det.rs`).
//!
//! A recording outlives updates of the game, as long as its levels stay the same (each has a
//! hash of its level file) and so do the rules of the game (`RULES`). The test
//! `old_recordings_still_play` fails when a change breaks old recordings.
//!
//! The file: "TKR1", then deflate-packed bytes: version, rules, then for each level played
//! its number, start values and frames. A frame is one byte of flags, and only what changed
//! since the frame before (see `Recorder::frame`).

use crate::game::{Carry, Game, Input, Phase};
use crate::level::Level;
use macroquad::prelude::*;

/// Add 1 when a change to the code or the tuning makes old recordings go wrong, and make
/// `tests/all-levels.tkr` again (see the README). Players then lose the runs they kept for
/// the hall of fame, so avoid it where you can.
const RULES: u8 = 2;

const MAGIC: &[u8; 4] = b"TKR1";
/// Frame times are counted in these, so that 60, 120 and 144 Hz all come out whole.
const TICKS: f32 = 7200.0;
/// Every so many frames the recording holds a checksum of the game.
const CHECK_EVERY: u32 = 300;
/// The mouse is rounded to 1/4 art px.
const MOUSE_STEP: f32 = 4.0;

// things that happen between frames, as bits
pub const LAUNCH: u8 = 1; // fire in the briefing: take off
pub const JOIN: u8 = 2; // player 2 drops in
pub const ANGLE_UP: u8 = 4; // touch: the laser angle buttons
pub const ANGLE_DOWN: u8 = 8;

/// One step of the game: everything that goes into it.
#[derive(Clone, Copy, Default)]
pub struct Frame {
    ticks: u8,
    acts: u8,
    inputs: [Input; 2],
}

/// How a level starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    pub level: usize, // 0 = level 1
    pub map: u32,     // the level's hash
    pub two: bool,
    pub hiscore: i32,
    pub carry: Option<Carry>,
    pub seed: u64,
}

impl Start {
    /// A new game of this level, with the random generator seeded.
    pub fn begin(&self, cfg: &crate::tuning::Cfg, level: &Level) -> Game {
        rand::srand(self.seed);
        Game::new(cfg.clone(), level, self.two, self.hiscore, self.level + 1, self.carry)
    }
}

/// One step of the game, live or played back.
pub fn apply(game: &mut Game, level: &Level, f: &Frame) {
    if f.acts & JOIN != 0 {
        game.join_p2(level);
    }
    if f.acts & (ANGLE_UP | ANGLE_DOWN) != 0 {
        let d = if f.acts & ANGLE_UP != 0 { -5.0 } else { 5.0 };
        let most = game.laser_adjust;
        let p = &mut game.players[0];
        p.laser_adj = (p.laser_adj.round() + d).clamp(-most, most);
    }
    if f.acts & LAUNCH != 0 && matches!(game.phase, Phase::Briefing(_)) {
        game.launch();
    }
    game.update(level, f.inputs, f.ticks as f32 / TICKS);
}

// FNV-1a
const HASH_START: u32 = 0x811c_9dc5;
fn hash_on(h: u32, bytes: &[u8]) -> u32 {
    bytes.iter().fold(h, |h, b| (h ^ *b as u32).wrapping_mul(0x0100_0193))
}

pub fn hash(bytes: &[u8]) -> u32 {
    hash_on(HASH_START, bytes)
}

/// A number that changes if anything important in the game is different.
pub fn checksum(g: &Game) -> u32 {
    let mut h = HASH_START;
    let mut add = |v: u32| h = hash_on(h, &v.to_le_bytes());
    for p in &g.players {
        add(p.x.to_bits());
        add(p.y.to_bits());
        add(p.fuel.to_bits());
        add(p.score as u32);
        add(p.lives as u32);
    }
    add(g.cam_x.to_bits());
    add(g.cam_y.to_bits());
    add(g.enemies.len() as u32);
    for e in &g.enemies {
        add(e.x.to_bits());
        add(e.y.to_bits());
        add(e.dead as u32);
    }
    h
}

// ------------------------------------------------------------------ bytes

fn round_input(i: &Input) -> Input {
    let axis = |v: f32| (v.clamp(-1.0, 1.0) * 100.0).round() / 100.0;
    let px = |v: f32| (v.clamp(-4000.0, 4000.0) * MOUSE_STEP).round() / MOUSE_STEP;
    Input { mx: axis(i.mx), my: axis(i.my), mouse: i.mouse.map(|m| vec2(px(m.x), px(m.y))), ..*i }
}

fn buttons(i: &Input) -> u8 {
    i.fire as u8 | (i.bomb as u8) << 1 | (i.crane as u8) << 2 | (i.auto_crane as u8) << 3 | (i.mouse.is_some() as u8) << 4
}

fn mouse_steps(i: &Input) -> (i32, i32) {
    i.mouse.map(|m| ((m.x * MOUSE_STEP) as i32, (m.y * MOUSE_STEP) as i32)).unwrap_or((0, 0))
}

fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend(v.to_le_bytes());
}

// in the second byte of a level: 1 = two players, 2 = scores carried over, and
const JOINED: u8 = 4; // from another run than the level before it (src/history.rs)
const LIVES: u8 = 8; // the lives carried over: a byte per player, after the scores

// flags of a frame
const F_TICKS: u8 = 1;
const F_ACTS: u8 = 2;
const F_BUTTONS: [u8; 2] = [4, 8]; // P1, P2: buttons and stick
const F_MOUSE: u8 = 16; // P1's mouse moved a little: two signed bytes
const F_MOUSE_FAR: u8 = 32; // moved further: two 16 bit numbers
const F_CHECK: u8 = 64; // a checksum of the game before this frame
const F_END: u8 = 128; // no frame: this level's recording ends here

/// Records a run as it's played.
#[derive(Default)]
pub struct Recorder {
    bytes: Vec<u8>,
    last: Frame,
    left: f32, // the part of the frame time that didn't fill a tick
    frames: u32,
    open: bool,
    level_at: usize, // where this level begins in `bytes`
    carry: [i32; 2], // the scores it began with
}

impl Recorder {
    /// A level starts. `fresh`: a new run, else it goes on from the level before.
    pub fn start(&mut self, s: &Start, fresh: bool) {
        if fresh {
            self.bytes = header();
        } else {
            self.end();
        }
        self.level_at = self.bytes.len();
        self.carry = s.carry.unwrap_or_default().scores;
        self.bytes.push(s.level as u8 + 1);
        let lives = s.carry.and_then(|c| c.lives);
        self.bytes.push(s.two as u8 | (s.carry.is_some() as u8) << 1 | if lives.is_some() { LIVES } else { 0 });
        self.bytes.extend(s.map.to_le_bytes());
        put_i32(&mut self.bytes, s.hiscore);
        for c in s.carry.iter().flat_map(|c| c.scores) {
            put_i32(&mut self.bytes, c);
        }
        self.bytes.extend(lives.iter().flatten().map(|n| (*n).clamp(0, 255) as u8));
        self.bytes.extend(s.seed.to_le_bytes());
        self.last = Frame::default();
        self.left = 0.0;
        self.frames = 0;
        self.open = true;
    }

    fn end(&mut self) {
        if self.open {
            self.bytes.push(F_END);
            self.open = false;
        }
    }

    /// Rounds a live frame to what the recording can hold, and records it.
    pub fn frame(&mut self, game: &Game, acts: u8, inputs: [Input; 2], dt: f32) -> Frame {
        let want = dt * TICKS + self.left;
        // screens don't tick evenly: stay with the last frame's time while it's near enough,
        // and make up the difference later (smoother, and a much smaller recording)
        let last = self.last.ticks as f32;
        let ticks = if (want - last).abs() < 20.0 { last } else { want.round() }.clamp(1.0, 240.0);
        self.left = (want - ticks).clamp(-24.0, 24.0);
        let f = Frame { ticks: ticks as u8, acts, inputs: [round_input(&inputs[0]), round_input(&inputs[1])] };
        if !self.open {
            return f;
        }
        let mut flags = 0u8;
        let mut data: Vec<u8> = Vec::new();
        if self.frames > 0 && self.frames % CHECK_EVERY == 0 {
            flags |= F_CHECK;
            data.extend(checksum(game).to_le_bytes());
        }
        if f.ticks != self.last.ticks {
            flags |= F_TICKS;
            data.push(f.ticks);
        }
        if acts != 0 {
            flags |= F_ACTS;
            data.push(acts);
        }
        for k in 0..2 {
            let (a, b) = (&f.inputs[k], &self.last.inputs[k]);
            if buttons(a) != buttons(b) || a.mx != b.mx || a.my != b.my {
                flags |= F_BUTTONS[k];
                data.extend([buttons(a), (a.mx * 100.0).round() as i8 as u8, (a.my * 100.0).round() as i8 as u8]);
            }
        }
        let (m, was) = (mouse_steps(&f.inputs[0]), mouse_steps(&self.last.inputs[0]));
        let d = (m.0 - was.0, m.1 - was.1);
        if d != (0, 0) {
            if let (Ok(x), Ok(y)) = (i8::try_from(d.0), i8::try_from(d.1)) {
                flags |= F_MOUSE;
                data.extend([x as u8, y as u8]);
            } else {
                flags |= F_MOUSE_FAR;
                data.extend((m.0 as i16).to_le_bytes());
                data.extend((m.1 as i16).to_le_bytes());
            }
        }
        self.bytes.push(flags);
        self.bytes.extend(data);
        self.last = f;
        self.frames += 1;
        f
    }

    /// The recording so far, as a file.
    pub fn file(&self) -> Vec<u8> {
        self.pack(self.bytes.clone())
    }

    /// A recording of only the level being played.
    pub fn level_file(&self) -> Vec<u8> {
        self.pack([&header()[..], &self.bytes[self.level_at..]].concat())
    }

    fn pack(&self, mut raw: Vec<u8>) -> Vec<u8> {
        if self.open {
            raw.push(F_END);
        }
        pack(&raw)
    }

    /// What each player scored in this level alone.
    pub fn points(&self, game: &Game) -> [i32; 2] {
        [0, 1].map(|k| (game.players[k].score - self.carry[k]).max(0))
    }
}

/// The version of the game that made it, and its rules.
fn header() -> Vec<u8> {
    let v = env!("CARGO_PKG_VERSION").as_bytes();
    [&[v.len() as u8], v, &[RULES]].concat()
}

fn pack(raw: &[u8]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend(miniz_oxide::deflate::compress_to_vec(raw, 8));
    out
}

/// Makes one recording out of recordings of single levels, each marked as joined.
pub fn join(files: &[&[u8]]) -> Option<Vec<u8>> {
    let mut raw = header();
    for file in files {
        let p = Playback::open(file).ok()?;
        let mut level = p.bytes[p.at..].to_vec();
        *level.get_mut(1)? |= JOINED;
        raw.extend(level);
    }
    Some(pack(&raw))
}

/// Reads a recording back, frame by frame.
pub struct Playback {
    bytes: Vec<u8>,
    at: usize,
    last: Frame,
    /// The version of the game that made it.
    pub version: String,
    rules: u8,
    /// Checksums that matched, and that didn't (then the picture isn't the real run any more).
    pub good: u32,
    pub bad: u32,
}

impl Playback {
    pub fn open(file: &[u8]) -> Result<Playback, String> {
        let packed = file.strip_prefix(MAGIC).ok_or("NOT A TWIN KARUMBA RECORDING")?;
        // (the limit is hours of play: a made-up file can't fill the memory)
        let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(packed, 64 << 20).map_err(|_| "THE RECORDING IS DAMAGED")?;
        let mut p = Playback { bytes, at: 0, last: Frame::default(), version: String::new(), rules: 0, good: 0, bad: 0 };
        let n = p.byte().unwrap_or(0) as usize;
        let v = p.take(n).ok_or("THE RECORDING IS DAMAGED")?;
        p.version = String::from_utf8_lossy(&v).into_owned();
        p.rules = p.byte().ok_or("THE RECORDING IS DAMAGED")?;
        Ok(p)
    }

    /// Does it play on this game? If so, the numbers (0-based) of the levels in it.
    pub fn check(file: &[u8], levels: &[Level]) -> Result<Vec<usize>, String> {
        let mut p = Playback::open(file)?;
        if p.rules != RULES {
            return Err(format!("RECORDED ON VERSION {}", p.version));
        }
        let mut found = Vec::new();
        while let Some(s) = p.next_level(levels.len()) {
            if s.map != levels[s.level].hash {
                return Err(format!("LEVEL {} HAS CHANGED SINCE VERSION {}", s.level + 1, p.version));
            }
            found.push(s.level);
            while p.read_frame().is_some() {}
        }
        if found.is_empty() { Err("THE RECORDING IS EMPTY".into()) } else { Ok(found) }
    }

    fn take(&mut self, n: usize) -> Option<Vec<u8>> {
        let v = self.bytes.get(self.at..self.at + n)?.to_vec();
        self.at += n;
        Some(v)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|v| v[0])
    }

    fn i32(&mut self) -> Option<i32> {
        self.take(4).map(|v| i32::from_le_bytes([v[0], v[1], v[2], v[3]]))
    }

    /// The next level's start, or None at the end of the run.
    pub fn next_level(&mut self, levels: usize) -> Option<Start> {
        let level = self.byte()? as usize;
        let bits = self.byte()?;
        let map = self.i32()? as u32;
        let hiscore = self.i32()?;
        let mut carry = if bits & 2 != 0 { Some(Carry { scores: [self.i32()?, self.i32()?], lives: None }) } else { None };
        if bits & LIVES != 0 {
            let v = self.take(2)?;
            carry.get_or_insert_default().lives = Some([v[0] as i32, v[1] as i32]);
        }
        let s = self.take(8)?;
        let mut seed = [0u8; 8];
        seed.copy_from_slice(&s);
        self.last = Frame::default();
        if level == 0 || level > levels {
            return None;
        }
        Some(Start { level: level - 1, map, two: bits & 1 != 0, hiscore, carry, seed: u64::from_le_bytes(seed) })
    }

    /// The next frame of this level, or None at its end. Compares the checksums on the way.
    pub fn frame(&mut self, game: &Game) -> Option<Frame> {
        let (check, f) = self.read_frame()?;
        match check {
            Some(c) if c == checksum(game) => self.good += 1,
            Some(_) => self.bad += 1,
            None => {}
        }
        Some(f)
    }

    /// The next frame, and the checksum of the game before it if there is one.
    fn read_frame(&mut self) -> Option<(Option<u32>, Frame)> {
        let flags = self.byte()?;
        if flags & F_END != 0 {
            return None;
        }
        let check = if flags & F_CHECK != 0 { Some(self.i32()? as u32) } else { None };
        let mut f = Frame { acts: 0, ..self.last };
        if flags & F_TICKS != 0 {
            f.ticks = self.byte()?;
        }
        if flags & F_ACTS != 0 {
            f.acts = self.byte()?;
        }
        for k in 0..2 {
            if flags & F_BUTTONS[k] != 0 {
                let v = self.take(3)?;
                let (b, i) = (v[0], &mut f.inputs[k]);
                i.fire = b & 1 != 0;
                i.bomb = b & 2 != 0;
                i.crane = b & 4 != 0;
                i.auto_crane = b & 8 != 0;
                i.mouse = if b & 16 != 0 { i.mouse.or(Some(Vec2::ZERO)) } else { None };
                i.mx = v[1] as i8 as f32 / 100.0;
                i.my = v[2] as i8 as f32 / 100.0;
            }
        }
        if flags & (F_MOUSE | F_MOUSE_FAR) != 0 {
            let was = mouse_steps(&f.inputs[0]);
            let m = if flags & F_MOUSE != 0 {
                let v = self.take(2)?;
                (was.0 + v[0] as i8 as i32, was.1 + v[1] as i8 as i32)
            } else {
                let v = self.take(4)?;
                (i16::from_le_bytes([v[0], v[1]]) as i32, i16::from_le_bytes([v[2], v[3]]) as i32)
            };
            if f.inputs[0].mouse.is_some() {
                f.inputs[0].mouse = Some(vec2(m.0 as f32, m.1 as f32) / MOUSE_STEP);
            }
        }
        self.last = f;
        Some((check, f))
    }
}

impl Frame {
    /// Flown with touch controls?
    pub fn touch(&self) -> bool {
        self.inputs[0].auto_crane
    }

    /// How long the frame took when it was played, in seconds.
    pub fn secs(&self) -> f32 {
        self.ticks as f32 / TICKS
    }
}

/// Tests run at the same time but the game's random generator is shared by all of them,
/// so any test that flies a game holds this while it does.
#[cfg(test)]
pub static ONE_GAME: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    /// A recorded flight (uneven frame times, first on the keys, then on the mouse) plays
    /// back to exactly the same end.
    #[test]
    fn a_recording_plays_back_the_same() {
        let _alone = ONE_GAME.lock();
        let cfg = crate::tuning::Cfg::from(&crate::tuning::Tuning::parse(&crate::assets::read_text("tuning.json")));
        let level = Level::parse(&crate::assets::read_text("levels/level5.txt"));
        let start = Start { level: 0, map: level.hash, two: true, hiscore: 7, carry: Some(Carry { scores: [100, 200], lives: Some([5, 1]) }), seed: 42 };
        let mut rec = Recorder::default();
        rec.start(&start, true);
        let mut game = start.begin(&cfg, &level);
        for n in 0..6000 {
            let auto = crate::autopilot(&game, &level);
            let k = n as f32 * 0.01;
            let mouse = (n > 3000).then(|| vec2(330.0 + 120.33 * libm::sinf(k), 270.0 + 90.7 * libm::cosf(k * 1.7)));
            let acts = if n == 100 { LAUNCH } else { 0 };
            let f = rec.frame(&game, acts, [Input { mouse, ..auto }, auto], 1.0 / (60.0 + (n % 90) as f32));
            apply(&mut game, &level, &f);
        }
        let end = checksum(&game);

        let mut play = Playback::open(&rec.file()).unwrap();
        assert_eq!(play.next_level(1), Some(start.clone()));
        let mut again = start.begin(&cfg, &level);
        while let Some(f) = play.frame(&again) {
            apply(&mut again, &level, &f);
        }
        assert_eq!((play.good, play.bad), (19, 0));
        assert_eq!(checksum(&again), end);
        assert_eq!(play.next_level(1), None);
    }

    /// Makes `tests/all-levels.tkr` again (after adding 1 to `RULES`):
    /// `cargo test --release record_all_levels -- --ignored`
    #[test]
    #[ignore]
    fn record_all_levels() {
        let _alone = ONE_GAME.lock();
        let cfg = crate::tuning::Cfg::from(&crate::tuning::Tuning::parse(&crate::assets::read_text("tuning.json")));
        let mut rec = Recorder::default();
        let mut carry = None;
        for n in 0..5 {
            let level = Level::parse(&crate::assets::read_text(&format!("levels/level{}.txt", n + 1)));
            let start = Start { level: n, map: level.hash, two: false, hiscore: 0, carry, seed: 1001 + n as u64 };
            rec.start(&start, n == 0);
            let mut game = start.begin(&cfg, &level);
            game.god = true;
            game.debug_bank = true;
            let mut left = 60 * 900;
            while game.code_t <= 8.0 {
                let acts = if matches!(game.phase, Phase::Briefing(t) if t > 2.0) { LAUNCH } else { 0 };
                let f = rec.frame(&game, acts, [crate::autopilot(&game, &level), Input::default()], 1.0 / 60.0);
                apply(&mut game, &level, &f);
                left -= 1;
                assert!(left > 0, "level {} isn't finished", n + 1);
            }
            carry = Some(Carry { scores: [game.players[0].score, 0], lives: Some([game.players[0].lives, cfg.lives]) });
        }
        std::fs::write("tests/all-levels.tkr", rec.file()).unwrap();
    }

    /// The autopilot's flight through every level, recorded earlier (see
    /// `record_all_levels`). If this fails, old recordings don't play right any more: see `RULES`.
    #[test]
    fn old_recordings_still_play() {
        let _alone = ONE_GAME.lock();
        let file = include_bytes!("../tests/all-levels.tkr");
        let cfg = crate::tuning::Cfg::from(&crate::tuning::Tuning::parse(&crate::assets::read_text("tuning.json")));
        let levels: Vec<Level> = (1..=5).map(|n| Level::parse(&crate::assets::read_text(&format!("levels/level{n}.txt")))).collect();
        assert_eq!(Playback::check(file, &levels), Ok(vec![0, 1, 2, 3, 4]));
        let mut play = Playback::open(file).unwrap();
        while let Some(start) = play.next_level(levels.len()) {
            let level = &levels[start.level];
            let mut game = start.begin(&cfg, level);
            game.god = true;
            game.debug_bank = true;
            while let Some(f) = play.frame(&game) {
                apply(&mut game, level, &f);
            }
            assert_eq!(play.bad, 0, "level {}", start.level + 1);
            assert!(game.code_t > 0.0, "level {} isn't finished", start.level + 1);
        }
        assert!(play.good > 400);
    }

    #[test]
    fn lives_go_on_to_the_next_level() {
        let _alone = ONE_GAME.lock();
        let cfg = crate::tuning::Cfg::from(&crate::tuning::Tuning::parse(&crate::assets::read_text("tuning.json")));
        let level = Level::parse(&crate::assets::read_text("levels/level2.txt"));
        let begin = |carry| Start { level: 1, map: level.hash, two: true, hiscore: 0, carry, seed: 1 }.begin(&cfg, &level);
        let game = begin(Some(Carry { scores: [9, 9], lives: Some([5, 0]) }));
        assert_eq!((game.players[0].lives, game.players[0].alive, game.players[0].out), (5, true, false));
        assert_eq!((game.players[1].lives, game.players[1].alive, game.players[1].out), (0, false, true));
        let fresh = begin(None);
        assert_eq!((fresh.players[0].lives, fresh.players[1].lives), (3, 3));
        // player 1 is out and player 2 flies on
        let mut alone = begin(Some(Carry { scores: [9, 9], lives: Some([0, 1]) }));
        for _ in 0..900 {
            apply(&mut alone, &level, &Frame { ticks: 120, ..Default::default() });
        }
        let p = &alone.players[0];
        assert_eq!((p.lives, p.alive, p.out), (0, false, true));
    }

    #[test]
    fn damaged_files_are_refused() {
        assert!(Playback::open(b"hello").is_err());
        assert!(Playback::open(b"TKR1 not packed").is_err());
    }
}
