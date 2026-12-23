//! Level loader: reads the shared ASCII level file (levels/level1.txt).
//!
//! Format (see the design brief): `key: value` header lines, a `---` line, then
//! 24 rows. Row 0 is the marker lane (section digits, palette letters, `<` `>`),
//! rows 1..23 are the playfield. Each character is one tile, 22.5 art px square.
//!
//! This follows `levels/src/level_render.py` (the reference parser) so all three
//! prototypes read the file the same way.

use crate::det::Det;
use macroquad::math::{vec2, Vec2};

pub const TILE: f32 = 22.5;
pub const SCREEN_W: f32 = 960.0;
pub const SCREEN_H: f32 = 540.0;

/// Terrain characters that are solid.
pub fn is_solid(c: char) -> bool {
    matches!(c, '#' | '=' | '~' | '▲' | '█')
}

/// Interior metal walls (not part of the ground or the roof): `%`. `&` is a gate,
/// solid until the game opens it.
pub fn is_block(c: char) -> bool {
    c == '%' || c == '&'
}

/// Palette names, in the order of the marker letters a..f.
/// Land palettes, picked by marker letters a..i (g ice, h mars, i city are level 2's).
/// j mine, k secure, l vault are level 3's. m front, n works are level 4's.
pub const PALETTES: [&str; 14] = ["green", "pink", "blue", "orange", "purple", "teal", "ice", "mars", "city", "mine", "secure", "vault", "front", "works"];
pub const PAL_LETTERS: &str = "abcdefghijklmn";

#[derive(Clone, Debug)]
pub struct Thing {
    pub col: usize,
    pub row: usize, // playfield row, 0 = just under the HUD lane
    pub ch: char,
}

impl Thing {
    /// Centre x of the tile, in world art px.
    pub fn x(&self) -> f32 {
        self.col as f32 * TILE + TILE / 2.0
    }
    /// Centre y of the tile, in art px.
    pub fn y(&self) -> f32 {
        (self.row as f32 + 1.0) * TILE + TILE / 2.0
    }
}

/// Per-column info from the grid.
#[derive(Clone, Copy)]
pub struct Column {
    pub ground: usize, // solid tiles counted up from the bottom
    pub gtype: char,   // type of the top ground tile
    pub ceil: usize,   // solid tiles counted down from the top of the playfield
    pub ctype: char,
}

pub struct Level {
    #[allow(dead_code)] // the `name:` header line, not shown in game yet
    pub name: String,
    /// Changes with any change to the level file: old recordings of it don't fit then.
    pub hash: u32,
    pub scroll: f32, // tiles per second
    pub cols: Vec<Column>,
    pub marks: Vec<char>,
    pub things: Vec<Thing>,
    pub pal: Vec<usize>, // palette index per column
    /// Surface heights per art px (index = world x). `ground_y[x]` is the y of the
    /// top of the land; `ceil_y[x]` is the y of the bottom of the cave roof (0 = none).
    pub ground_y: Vec<f32>,
    pub ceil_y: Vec<f32>,
    pub width: f32, // art px
    /// interior wall tiles (`%` and `&`), row-major over the playfield rows
    pub blocks: Vec<bool>,
    pub gates: Vec<(usize, usize)>, // (col, row) of `&` tiles
    pub gate_open: std::cell::Cell<bool>,
    /// level 3: gate columns opened one by one by their switches
    pub open_cols: std::cell::RefCell<Vec<usize>>,
    pub rows: usize, // playfield rows
    pub cols_n: usize,
    /// `|` in the marker lane: the camera stops there until the laser bank is destroyed
    pub hold_col: Option<usize>,
    /// radio messages: (marker column, [who, line 1, line 2]) for each `!` in the marker lane,
    /// in order, from the header's radio_1, radio_2, ...
    pub radios: Vec<(usize, [String; 3])>,
    /// a radio message for when the escort leaves at the start (header radio_takeoff)
    pub radio_takeoff: Option<[String; 3]>,
    /// taller than one screen (tile_rows > 24): the terrain is a full 2D grid of open
    /// spans per column, and the camera follows `camera_path`
    pub tall: bool,
    /// open air spans per column, (top y, bottom y) in world px (tall maps only)
    pub spans: Vec<Vec<(f32, f32)>>,
    /// true for hard-edged tiles (metal `=`, cliff `█`): no corner smoothing
    pub hard: Vec<bool>,
    /// view top-left waypoints in world px (tall maps)
    pub camera_path: Vec<Vec2>,
    /// every `|` in the marker lane
    pub hold_cols: Vec<usize>,
    /// extra section starts that can't go in the marker lane (return legs): (col, row)
    pub stages_back: Vec<(usize, usize)>,
    /// `boulder_sizes: col=size ...`: boulders bigger than usual (by their column)
    pub boulder_sizes: Vec<(usize, f32)>,
    /// columns/rows that use another palette: (c0, c1, r0, r1, palette)
    pub zones: Vec<(usize, usize, usize, usize, usize)>,
    /// maze sections (c0, c1, r0, r1 in tiles): the scroll stops and the camera follows
    /// the ships until one leaves by the right-hand side
    pub mazes: Vec<(usize, usize, usize, usize)>,
    pub goal_gallium: usize,
    pub ship_midge: bool,
    #[allow(dead_code)] // the `music:` header; the songs are picked in tuning.json
    pub music: String,
    pub briefing: Option<String>,
    /// level 4: the gallium shield (another hue, and hits cost less of it)
    pub gallium_shield: bool,
    /// level 4: how far (degrees, up or down) the laser may be adjusted in the briefing; 0 = not offered
    pub laser_adjust: f32,
    /// level 5 (`start_kit: gun=bullets`): ships start with bullets, not the laser
    pub start_bullets: bool,
    /// level 5: the names of the bases to restock with gallium, one for each `c` pad
    pub bases: Vec<String>,
    /// level 5: which of them (0 = the first) the enemy holds: its aircraft come first
    pub captured: Option<usize>,
    /// the column where the escort turns for home (header escort_leaves; else stage 2)
    pub escort_leaves: Option<usize>,
    /// a radio message for the start of the last return-leg stage (the next radio_N
    /// after the `!` markers' ones)
    pub radio_back: Option<[String; 3]>,
    /// the tile characters (tall maps only), row-major over the playfield rows
    pub grid: Vec<char>,
}

/// Parses "c,r c,r ..." pairs.
fn pairs(v: &str) -> Vec<(usize, usize)> {
    v.split_whitespace()
        .filter_map(|p| {
            let (a, b) = p.split_once(',')?;
            Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
        })
        .collect()
}

impl Level {
    pub fn parse(text: &str) -> Level {
        // Windows line endings (CRLF, e.g. from a git checkout on Windows) become plain \n,
        // or the header and the rows would be misread.
        let text = &text.replace("\r\n", "\n");
        // Split header and grid. `split_once` returns Option<(&str, &str)>.
        let (head, grid) = text.split_once("---\n").unwrap_or(("", text));
        let mut name = String::from("Level");
        let mut scroll = 3.0;
        let mut rows = 24;
        let mut radio_text: Vec<(String, [String; 3])> = Vec::new();
        let (mut camera_path, mut stages_back, mut zones) = (Vec::new(), Vec::new(), Vec::new());
        let mut mazes: Vec<(usize, usize, usize, usize)> = Vec::new();
        let mut boulder_sizes: Vec<(usize, f32)> = Vec::new();
        let (mut goal_gallium, mut ship_midge, mut music, mut briefing) = (0, false, String::new(), None);
        let (mut gallium_shield, mut laser_adjust, mut start_bullets) = (false, 0.0, false);
        let (mut bases, mut captured) = (Vec::new(), None);
        let mut escort_leaves = None;
        for line in head.lines() {
            if let Some((k, v)) = line.split_once(':') {
                // comments in brackets after the value are notes for people
                let v = v.split("  (").next().unwrap_or(v);
                match k.trim() {
                    "camera_path" => camera_path = pairs(v).iter().map(|&(c, r)| vec2(c as f32 * TILE, r as f32 * TILE)).collect(),
                    "stages_back" => {
                        stages_back = v.split_whitespace().filter_map(|t| t.split_once('@')).flat_map(|(_, cr)| pairs(cr)).collect();
                    }
                    "boulder_sizes" => {
                        // col=size ...: the boulder (E) in that column is drawn and hits that much bigger
                        boulder_sizes = v.split_whitespace().filter_map(|t| t.split_once('=')).filter_map(|(c, z)| Some((c.parse().ok()?, z.parse().ok()?))).collect();
                    }
                    "mazes" => {
                        // c0-c1,r0-r1 c0-c1,r0-r1 ...
                        for t in v.split_whitespace() {
                            let r = (|| -> Option<(usize, usize, usize, usize)> {
                                let (cs, rs) = t.split_once(',')?;
                                let (c0, c1) = cs.split_once('-')?;
                                let (r0, r1) = rs.split_once('-')?;
                                Some((c0.parse().ok()?, c1.parse().ok()?, r0.parse().ok()?, r1.parse().ok()?))
                            })();
                            mazes.extend(r);
                        }
                    }
                    "exit_zone" => {
                        // c0-c1,r0-r1=palette letter
                        let parse = || -> Option<(usize, usize, usize, usize, usize)> {
                            let (area, pl) = v.trim().split_once('=')?;
                            let (cs, rs) = area.split_once(',')?;
                            let (c0, c1) = cs.split_once('-')?;
                            let (r0, r1) = rs.split_once('-')?;
                            let p = PAL_LETTERS.find(pl.trim().chars().next()?)?;
                            Some((c0.trim().parse().ok()?, c1.trim().parse().ok()?, r0.trim().parse().ok()?, r1.trim().parse().ok()?, p))
                        };
                        zones.extend(parse());
                    }
                    "goal" => goal_gallium = v.trim().strip_prefix("gallium=").and_then(|n| n.trim().parse().ok()).unwrap_or(0),
                    "ship" => ship_midge = v.trim() == "midge",
                    "music" => music = v.trim().to_string(),
                    "briefing" => briefing = Some(v.trim().to_string()),
                    "shield" => gallium_shield = v.trim() == "gallium",
                    "laser_adjust" => laser_adjust = v.trim().parse().unwrap_or(0.0),
                    "start_kit" => start_bullets = v.split_whitespace().any(|w| w == "gun=bullets"),
                    "bases" => bases = v.split('|').map(|x| x.trim().to_string()).collect(),
                    "captured" => captured = v.trim().parse::<usize>().ok().and_then(|n| n.checked_sub(1)),
                    "escort_leaves" => escort_leaves = v.trim().parse().ok(),
                    "name" => name = v.trim().to_string(),
                    "scroll" => scroll = v.trim().parse().unwrap_or(3.0),
                    "tile_rows" => rows = v.trim().parse().unwrap_or(24),
                    k if k.starts_with("radio_") => {
                        // who|line 1|line 2
                        let mut parts = v.trim().splitn(3, '|').map(|x| x.trim().to_string());
                        let msg = [parts.next().unwrap_or_default(), parts.next().unwrap_or_default(), parts.next().unwrap_or_default()];
                        radio_text.push((k[6..].to_string(), msg));
                    }
                    _ => {}
                }
            }
        }
        // Columns count characters (code points), not bytes, so collect into Vec<char>.
        let mut lines: Vec<Vec<char>> = grid.trim_end_matches('\n').split('\n').map(|l| l.chars().collect()).collect();
        lines.resize(rows, Vec::new());
        let width = lines.iter().map(|l| l.len()).max().unwrap_or(0);
        for l in lines.iter_mut() {
            l.resize(width, ' ');
        }
        let marks = lines[0].clone();
        let play = &lines[1..];
        let pf = play.len();

        let mut cols = Vec::with_capacity(width);
        for x in 0..width {
            let mut g = 0;
            while g < pf && is_solid(play[pf - 1 - g][x]) {
                g += 1;
            }
            let mut c = 0;
            while c < pf - g && is_solid(play[c][x]) {
                c += 1;
            }
            cols.push(Column {
                ground: g,
                gtype: if g > 0 { play[pf - g][x] } else { ' ' },
                ceil: c,
                ctype: if c > 0 { play[c - 1][x] } else { ' ' },
            });
        }
        let mut things = Vec::new();
        for (y, row) in play.iter().enumerate() {
            for (x, &ch) in row.iter().enumerate() {
                if !is_solid(ch) && !is_block(ch) && ch != ' ' && ch != '.' {
                    things.push(Thing { col: x, row: y, ch });
                }
            }
        }
        things.sort_by(|a, b| a.col.cmp(&b.col));
        let mut pal = Vec::with_capacity(width);
        let mut cur = 0;
        for &m in &marks {
            if let Some(i) = PAL_LETTERS.find(m) {
                cur = i;
            }
            pal.push(cur);
        }
        let mut blocks = vec![false; pf * width];
        let mut gates = Vec::new();
        for (y, row) in play.iter().enumerate() {
            for (x, &ch) in row.iter().enumerate() {
                if is_block(ch) {
                    blocks[y * width + x] = true;
                    if ch == '&' {
                        gates.push((x, y));
                    }
                }
            }
        }
        let hold_col = marks.iter().position(|&c| c == '|');
        let hold_cols = marks.iter().enumerate().filter(|(_, c)| **c == '|').map(|(i, _)| i).collect();
        let tall = pf > 23;
        // open spans per column and hard tiles (tall maps)
        let mut spans = Vec::new();
        let mut hard = Vec::new();
        if tall {
            for x in 0..width {
                let mut v = Vec::new();
                let mut r = 0;
                while r < pf {
                    if is_solid(play[r][x]) {
                        r += 1;
                        continue;
                    }
                    let a = r;
                    while r < pf && !is_solid(play[r][x]) {
                        r += 1;
                    }
                    // the top row's top edge is open sky (y 0)
                    let top = if a == 0 { 0.0 } else { (a + 1) as f32 * TILE };
                    v.push((top, (r + 1) as f32 * TILE));
                }
                spans.push(v);
                hard.push(false);
            }
            for x in 0..width {
                hard[x] = (0..pf).any(|r| matches!(play[r][x], '=' | '█') && (r == 0 || !is_solid(play[r - 1][x]) || (r + 1 < pf && !is_solid(play[r + 1][x]))));
            }
        }
        let find = |k: &str| radio_text.iter().find(|r| r.0 == k).map(|r| r.1.clone());
        let radios = marks
            .iter()
            .enumerate()
            .filter(|(_, c)| **c == '!')
            .enumerate()
            .filter_map(|(n, (col, _))| find(&(n + 1).to_string()).map(|m| (col, m)))
            .collect();
        let radio_takeoff = find("takeoff");
        let n_marks = marks.iter().filter(|c| **c == '!').count();
        let radio_back = if stages_back.is_empty() { None } else { find(&(n_marks + 1).to_string()) };
        let mut lvl = Level {
            name,
            hash: crate::replay::hash(text.as_bytes()),
            scroll,
            cols,
            marks,
            things,
            pal,
            ground_y: Vec::new(),
            ceil_y: Vec::new(),
            width: width as f32 * TILE,
            blocks,
            gates,
            gate_open: std::cell::Cell::new(false),
            open_cols: std::cell::RefCell::new(Vec::new()),
            rows: pf,
            cols_n: width,
            hold_col,
            radios,
            radio_takeoff,
            tall,
            spans,
            hard,
            camera_path,
            hold_cols,
            stages_back,
            boulder_sizes,
            zones,
            mazes,
            goal_gallium,
            ship_midge,
            music,
            briefing,
            gallium_shield,
            laser_adjust,
            start_bullets,
            bases,
            captured,
            escort_leaves,
            radio_back,
            grid: if tall { play.iter().flat_map(|r| r.iter().copied()).collect() } else { Vec::new() },
        };
        lvl.build_surfaces(pf);
        lvl
    }

    /// Smooths the blocky grid into surfaces, like the reference parser:
    /// meadows (~) roll, rock slopes, cliffs (█) and metal (=) keep hard edges.
    fn build_surfaces(&mut self, pf: usize) {
        let h = (pf as f32 + 1.0) * TILE;
        let n = self.cols.len();
        let w = self.width as usize;
        let top = |c: &Column| h - c.ground as f32 * TILE;
        let bot = |c: &Column| if c.ceil > 0 { TILE + c.ceil as f32 * TILE } else { 0.0 };
        let interp = |x: f32, ceiling: bool| -> f32 {
            let i = ((x / TILE) as usize).min(n - 1);
            let f = (x % TILE) / TILE;
            let j = if f >= 0.5 { (i + 1).min(n - 1) } else { i.saturating_sub(1) };
            let (ci, cj) = (&self.cols[i], &self.cols[j]);
            let (a, mut b) = if ceiling { (bot(ci), bot(cj)) } else { (top(ci), top(cj)) };
            if ceiling && a == 0.0 {
                return 0.0;
            }
            if ceiling && b == 0.0 {
                b = a;
            }
            let (ti, tj) = if ceiling { (ci.ctype, cj.ctype) } else { (ci.gtype, cj.gtype) };
            let hard = |t: char| t == '█' || t == '=';
            if hard(ti) || hard(tj) {
                return a;
            }
            let t = (f - 0.5).abs();
            let s = if ti == '~' || tj == '~' { t * t * (3.0 - 2.0 * t) } else { t };
            a + (b - a) * s
        };
        let mut gs: Vec<f32> = (0..w).map(|x| interp(x as f32, false)).collect();
        let cs: Vec<f32> = (0..w).map(|x| interp(x as f32, true)).collect();
        // two light smoothing passes on soft ground
        for _ in 0..2 {
            let prev = gs.clone();
            for x in 0..w {
                let t = self.cols[((x as f32 / TILE) as usize).min(n - 1)].gtype;
                if t != '█' && t != '=' {
                    gs[x] = (prev[x.saturating_sub(3)] + prev[x] + prev[(x + 3).min(w - 1)]) / 3.0;
                }
            }
        }
        self.ground_y = gs;
        self.ceil_y = cs;
    }

    pub fn col_at(&self, x: f32) -> &Column {
        let i = ((x / TILE).max(0.0) as usize).min(self.cols.len() - 1);
        &self.cols[i]
    }

    /// Ground surface y at world x (art px). Off the ends of the level counts as the edge value.
    pub fn ground(&self, x: f32) -> f32 {
        let i = (x.max(0.0) as usize).min(self.ground_y.len() - 1);
        self.ground_y[i]
    }

    /// Cave roof bottom y at world x, or 0.0 when there is no roof.
    pub fn ceil(&self, x: f32) -> f32 {
        let i = (x.max(0.0) as usize).min(self.ceil_y.len() - 1);
        self.ceil_y[i]
    }

    /// True if the point is inside solid land. The HUD lane (y < TILE) counts as open sky.
    pub fn solid(&self, x: f32, y: f32) -> bool {
        if self.tall {
            return self.span_at(x, y).is_none() || self.block(x, y);
        }
        y >= self.ground(x) || (y <= self.ceil(x) && self.ceil(x) > 0.0) || self.block(x, y)
    }

    /// Tall maps: the open span around (x, y). Roofs and floors are first softened
    /// (each column's edge averaged with the matching edges either side, so steps of a
    /// tile every few columns become slopes and corners round off like natural rock,
    /// by up to a tile),
    /// then joined in straight lines between column centres (45 degree tunnels stay
    /// straight). Hard (`█` / `=`) columns keep their exact edges.
    pub fn span_at(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        if x < 0.0 || x >= self.width {
            return if y < self.height() { Some((0.0, self.height())) } else { None };
        }
        let n = self.spans.len();
        let i = ((x / TILE) as usize).min(n - 1);
        let f = (x % TILE) / TILE;
        let j = if f >= 0.5 { (i + 1).min(n - 1) } else { i.saturating_sub(1) };
        let t = (f - 0.5).abs();
        for &(a, b) in &self.spans[i] {
            let (mut top, mut bot) = (a, b);
            if let Some((c, d)) = self.matching(j, a, b, y) {
                if !self.hard[i] && !self.hard[j] {
                    let (ta, ba) = self.softened(i, a, b, y);
                    let (tc, bc) = self.softened(j, c, d, y);
                    if a > 0.0 && c > 0.0 {
                        top = ta + (tc - ta) * t;
                    }
                    bot = ba + (bc - ba) * t;
                }
            }
            if y >= top && y < bot {
                return Some((top, bot));
            }
        }
        None
    }

    /// The span in column `col` that matches the span (a, b) next door: of those that
    /// overlap it, the one nearest y (where a wall ends next door, a span both sides of
    /// its tip overlaps; the biggest overlap would put a phantom roof over the far one).
    fn matching(&self, col: usize, a: f32, b: f32, y: f32) -> Option<(f32, f32)> {
        let dist = |s: &(f32, f32)| (s.0 - y).max(y - s.1).max(0.0);
        let over = |s: &(f32, f32)| s.1.min(b) - s.0.max(a);
        self.spans
            .get(col)?
            .iter()
            .filter(|s| s.0 < b && s.1 > a)
            .min_by(|p, q| dist(p).total_cmp(&dist(q)).then(over(q).total_cmp(&over(p))))
            .copied()
    }

    /// Column `col`'s span (a, b) with its roof and floor averaged with the matching
    /// spans either side (the roof only where both are roofs, not open sky).
    fn softened(&self, col: usize, a: f32, b: f32, y: f32) -> (f32, f32) {
        if self.hard[col] {
            return (a, b);
        }
        let (mut ts, mut tn, mut bs, mut bn) = (a, 1.0, b, 1.0);
        for k in [col.wrapping_sub(1), col + 1] {
            if k >= self.spans.len() || self.hard[k] {
                continue;
            }
            if let Some((c, d)) = self.matching(k, a, b, y) {
                if a > 0.0 && c > 0.0 {
                    ts += c;
                    tn += 1.0;
                }
                bs += d;
                bn += 1.0;
            }
        }
        // (at most a tile either way: cliffs and ledges only get their corners rounded)
        let (top, bot) = ((ts / tn).clamp(a - TILE, a + TILE), (bs / bn).clamp(b - TILE, b + TILE));
        if bot - top < TILE { (a, b) } else { (top, bot) }
    }

    /// Height of the whole map in world px.
    pub fn height(&self) -> f32 {
        (self.rows + 1) as f32 * TILE
    }

    /// The land under the point (x, y): its surface y. On tall maps this is the floor of
    /// the tunnel the point is in; for a point inside rock it is y itself.
    pub fn ground_at(&self, x: f32, y: f32) -> f32 {
        if !self.tall {
            return self.ground(x);
        }
        self.span_at(x, y).map_or(y, |s| s.1)
    }

    /// The cave roof over the point (x, y), or 0.0 when it is open sky.
    pub fn ceil_at(&self, x: f32, y: f32) -> f32 {
        if !self.tall {
            return self.ceil(x);
        }
        self.span_at(x, y).map_or(y, |s| s.0)
    }

    /// Tile character at (col, row) on tall maps (' ' off the map).
    pub fn tile(&self, col: usize, row: usize) -> char {
        if col < self.cols_n && row < self.rows && !self.grid.is_empty() {
            self.grid[row * self.cols_n + col]
        } else {
            ' '
        }
    }

    /// Palette of a tile, counting the header's palette zones.
    pub fn palette_at(&self, col: usize, row: usize) -> usize {
        for &(c0, c1, r0, r1, p) in &self.zones {
            if col >= c0 && col <= c1 && row >= r0 && row <= r1 {
                return p;
            }
        }
        self.palette_at_col(col)
    }

    /// True inside an interior wall tile (or a closed gate).
    pub fn block(&self, x: f32, y: f32) -> bool {
        if x < 0.0 || y < TILE {
            return false;
        }
        let (c, r) = ((x / TILE) as usize, (y / TILE) as usize - 1);
        if c >= self.cols_n || r >= self.rows || !self.blocks[r * self.cols_n + c] {
            return false;
        }
        if self.gates.contains(&(c, r)) && (self.gate_open.get() || self.open_cols.borrow().contains(&c)) {
            return false;
        }
        true
    }

    /// True if the tile is a `%` wall (drawn baked into the land; gates are drawn by the game).
    pub fn wall_tile(&self, c: usize, r: usize) -> bool {
        c < self.cols_n && r < self.rows && self.blocks[r * self.cols_n + c] && !self.gates.contains(&(c, r))
    }

    /// Things with this letter, in column order.
    pub fn things_of(&self, ch: char) -> impl Iterator<Item = &Thing> {
        self.things.iter().filter(move |t| t.ch == ch)
    }

    /// Slope of the floor under (x, y).
    pub fn slope_deg_at(&self, x: f32, y: f32) -> f32 {
        let a = self.ground_at(x - 4.0, y);
        let b = self.ground_at(x + 4.0, y);
        ((a - b) / 8.0).datan().to_degrees()
    }

    /// Section start columns (digits in the marker lane) as (col, digit).
    pub fn sections(&self) -> Vec<(usize, u32)> {
        // any digit starts a section; they are numbered in order (so a level can have more than 9)
        self.marks.iter().enumerate().filter(|(_, c)| c.is_ascii_digit()).enumerate().map(|(n, (i, _))| (i, n as u32 + 1)).collect()
    }

    /// Scroll speed factor at world x: `<` slows (cave), `>` restores, `}` speeds up.
    pub fn scroll_factor(&self, x: f32, cave_factor: f32) -> f32 {
        let col = ((x / TILE) as usize).min(self.marks.len() - 1);
        for i in (0..=col).rev() {
            match self.marks[i] {
                '<' => return cave_factor,
                '>' => return 1.0,
                '}' => return 1.8, // the flight home after the laser bank
                ')' => return 1.3, // a little faster (level 2's Mars stage)
                _ => {}
            }
        }
        1.0
    }

    pub fn palette_at_col(&self, col: usize) -> usize {
        self.pal[col.min(self.pal.len() - 1)]
    }
}
