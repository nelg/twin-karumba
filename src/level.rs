//! Level loader: reads the shared ASCII level file (levels/level1.txt).
//!
//! Format (see the design brief): `key: value` header lines, a `---` line, then
//! 24 rows. Row 0 is the marker lane (section digits, palette letters, `<` `>`),
//! rows 1..23 are the playfield. Each character is one tile, 22.5 art px square.
//!
//! This follows `levels/src/level_render.py` (the reference parser) so all three
//! prototypes read the file the same way.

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
pub const PALETTES: [&str; 9] = ["green", "pink", "blue", "orange", "purple", "teal", "ice", "mars", "city"];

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
    pub name: String,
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
    pub rows: usize, // playfield rows
    pub cols_n: usize,
    /// `|` in the marker lane: the camera stops there until the laser bank is destroyed
    pub hold_col: Option<usize>,
    /// radio messages: (marker column, [who, line 1, line 2]) for each `!` in the marker lane,
    /// in order, from the header's radio_1, radio_2, ...
    pub radios: Vec<(usize, [String; 3])>,
    /// a radio message for when the escort leaves at the start (header radio_takeoff)
    pub radio_takeoff: Option<[String; 3]>,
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
        for line in head.lines() {
            if let Some((k, v)) = line.split_once(':') {
                match k.trim() {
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
            if let Some(i) = "abcdefghi".find(m) {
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
        let find = |k: &str| radio_text.iter().find(|r| r.0 == k).map(|r| r.1.clone());
        let radios = marks
            .iter()
            .enumerate()
            .filter(|(_, c)| **c == '!')
            .enumerate()
            .filter_map(|(n, (col, _))| find(&(n + 1).to_string()).map(|m| (col, m)))
            .collect();
        let radio_takeoff = find("takeoff");
        let mut lvl = Level {
            name,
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
            rows: pf,
            cols_n: width,
            hold_col,
            radios,
            radio_takeoff,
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
        y >= self.ground(x) || (y <= self.ceil(x) && self.ceil(x) > 0.0) || self.block(x, y)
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
        !(self.gate_open.get() && self.gates.contains(&(c, r)))
    }

    /// True if the tile is a `%` wall (drawn baked into the land; gates are drawn by the game).
    pub fn wall_tile(&self, c: usize, r: usize) -> bool {
        c < self.cols_n && r < self.rows && self.blocks[r * self.cols_n + c] && !self.gates.contains(&(c, r))
    }

    /// Things with this letter, in column order.
    pub fn things_of(&self, ch: char) -> impl Iterator<Item = &Thing> {
        self.things.iter().filter(move |t| t.ch == ch)
    }

    /// Slope angle of the ground at x in degrees (0 = flat). Positive = rising to the right.
    pub fn slope_deg(&self, x: f32) -> f32 {
        let a = self.ground(x - 4.0);
        let b = self.ground(x + 4.0);
        ((a - b) / 8.0).atan().to_degrees()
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
