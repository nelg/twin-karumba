//! Land drawing: bakes the level's terrain into pixel-art textures, a chunk at a time,
//! and draws the parallax sky layers.
//!
//! Works in ART pixels: each chunk texture is 1 texel per art px and is drawn with
//! nearest filtering, so every art pixel becomes a crisp 2x2 block at 1080p.
//! Colours follow `land/src/terrain_gen.py` (rim highlight, rim, textured body).

use crate::level::{Level, PALETTES, SCREEN_H, SCREEN_W, TILE};
use macroquad::prelude::*;
use std::collections::HashMap;

pub const CHUNK_W: usize = 512;
const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// Rim highlight, rim, body light..dark, per palette (from terrain_gen.py).
struct Pal {
    rim: [[u8; 3]; 2],
    body: [[u8; 3]; 4],
}

fn hex(s: &str) -> [u8; 3] {
    let v = u32::from_str_radix(&s[1..], 16).unwrap_or(0);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

fn pal(i: usize) -> Pal {
    let (rim, body): ([&str; 2], [&str; 4]) = match i {
        0 => (["#e4ff8a", "#9ad83a"], ["#7a8a3a", "#5a6a2a", "#3e4a1e", "#262e14"]),
        1 => (["#ffe0f4", "#ff8ad0"], ["#d0589e", "#a63c7c", "#78245a", "#4a1238"]),
        2 => (["#d8f4ff", "#6ac8ff"], ["#3a86d8", "#2a60aa", "#1c3e7a", "#10224a"]),
        3 => (["#fff0b0", "#ffb840"], ["#e07a22", "#b0521a", "#7a3412", "#4a1c0a"]),
        4 => (["#f0dcff", "#c08aff"], ["#8a5ad8", "#6a3cb0", "#482480", "#2a1250"]),
        5 => (["#dcfff4", "#5ae8c0"], ["#22b090", "#188470", "#0e5a4e", "#06362e"]),
        6 => (["#ffffff", "#bff4ff"], ["#9ad8f0", "#68aede", "#3e7cb8", "#1e4a80"]), // ice
        7 => (["#ffd2a0", "#f08a4a"], ["#c8542a", "#9a3a1e", "#6c2414", "#40120a"]), // mars
        8 => (["#e8eef8", "#a8b4c8"], ["#7a8498", "#5a6276", "#3e4456", "#262a38"]), // city
        9 => (["#e0a070", "#a86440"], ["#7a4a36", "#5a3426", "#3c2018", "#22120c"]), // mine
        10 => (["#c8d4e8", "#8a9ab8"], ["#5a6680", "#424c64", "#2c3448", "#181e2e"]), // secure
        12 => (["#ffcf8a", "#e0704a"], ["#8a3c5a", "#642a4c", "#431c3a", "#270f26"]), // front
        13 => (["#d8ff9a", "#7ed06a"], ["#3e7a6a", "#2c5a54", "#1e403e", "#102626"]), // works
        _ => (["#c8f4ff", "#70c8f0"], ["#4a5a9a", "#36407a", "#242a58", "#141634"]), // vault
    };
    Pal { rim: [hex(rim[0]), hex(rim[1])], body: [hex(body[0]), hex(body[1]), hex(body[2]), hex(body[3])] }
}

/// A CPU-side RGB image (used for the seamless 64x64 land textures).
pub struct RgbImg {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl RgbImg {
    pub fn from_png(bytes: &[u8]) -> RgbImg {
        let im = Image::from_file_with_format(bytes, Some(ImageFormat::Png)).expect("png");
        RgbImg { w: im.width as usize, h: im.height as usize, px: im.bytes }
    }
    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let i = ((y % self.h) * self.w + (x % self.w)) * 4;
        [self.px[i], self.px[i + 1], self.px[i + 2]]
    }
}

/// Cheap integer hash for per-pixel randomness that never changes between frames.
fn hash(x: u32, y: u32) -> u32 {
    let mut h = x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^ (h >> 16)
}

pub struct Terrain {
    /// textures[palette][variant] (variant 0 ground, 1 cave roof, 2 mountain)
    tex: Vec<Vec<RgbImg>>,
    chunks: HashMap<usize, Texture2D>,
    /// parallax layers: sky, far, mid per palette
    pub bg: Vec<[Texture2D; 3]>,
}

impl Terrain {
    pub fn new(tex: Vec<Vec<RgbImg>>, bg: Vec<[Texture2D; 3]>) -> Terrain {
        Terrain { tex, chunks: HashMap::new(), bg }
    }

    /// Palette for an art pixel, with an ordered-dither blend across ~40 px at section changes.
    fn pal_at(level: &Level, x: usize, y: usize) -> usize {
        let j = (BAYER[y % 4][x % 4] as f32 / 16.0 - 0.5) * 40.0;
        let col = ((x as f32 + j).max(0.0) / TILE) as usize;
        level.palette_at_col(col)
    }

    /// Tall maps: palette of an art pixel with the same dithered blend, in 2D.
    fn pal_at2(level: &Level, x: usize, y: usize) -> usize {
        let j = (BAYER[y % 4][x % 4] as f32 / 16.0 - 0.5) * 40.0;
        let col = ((x as f32 + j).max(0.0) / TILE) as usize;
        let row = ((y as f32 + j * 0.5).max(TILE) / TILE) as usize - 1;
        level.palette_at(col, row)
    }

    /// Bake one chunk of a tall map: every pixel that isn't in an open span is rock,
    /// with a rim along floors and roofs (no surface arrays: tunnels cross each other).
    fn bake_tall(&self, level: &Level, chunk: usize) -> Texture2D {
        let w = CHUNK_W;
        let h = level.height() as usize;
        let mut px = vec![0u8; w * h * 4];
        let pals: Vec<Pal> = (0..PALETTES.len()).map(pal).collect();
        let x0 = chunk * CHUNK_W;
        let lw = level.width as usize;
        let mut open = vec![false; h];
        for lx in 0..w {
            let x = x0 + lx;
            if x >= lw {
                break;
            }
            for y in 0..h {
                open[y] = level.span_at(x as f32 + 0.5, y as f32 + 0.5).is_some();
            }
            let col = (x as f32 / TILE) as usize;
            let mut last_open: i32 = -1000; // y of the last open pixel above
            for y in 0..h {
                if open[y] {
                    last_open = y as i32;
                    continue;
                }
                let d = y as i32 - last_open - 1; // depth below a floor surface
                let mut up = 1000; // distance to the open air below (roof depth)
                for k in 1..8 {
                    if y + k < h && open[y + k] {
                        up = k as i32 - 1;
                        break;
                    }
                }
                let row = ((y as f32 / TILE) as usize).max(1) - 1;
                let ch = level.tile(col, row.min(level.rows - 1));
                let p = Self::pal_at2(level, x, y);
                let c = if ch == '=' {
                    metal_px(x, d.min(up + 5).max(0))
                } else if d == 0 {
                    pals[p].rim[0]
                } else if d <= 2 || up == 0 {
                    pals[p].rim[1]
                } else if up <= 2 {
                    pals[p].body[0]
                } else {
                    let v = if ch == '▲' || ch == '█' { 2 } else if up < d { 1 } else { 0 };
                    let mut c = self.tex[p][v].at(x, y);
                    if d < 7 {
                        for k in 0..3 {
                            c[k] = c[k].saturating_add(((7 - d) * 4) as u8);
                        }
                    }
                    c
                };
                let i = (y * w + lx) * 4;
                px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        self.bake_walls(level, chunk, &mut px, h);
        let t = Texture2D::from_rgba8(w as u16, h as u16, &px);
        t.set_filter(FilterMode::Nearest);
        t
    }

    /// Bake one chunk of land into RGBA texels.
    fn bake(&self, level: &Level, chunk: usize) -> Texture2D {
        if level.tall {
            return self.bake_tall(level, chunk);
        }
        let w = CHUNK_W;
        let h = SCREEN_H as usize;
        let mut px = vec![0u8; w * h * 4];
        let pals: Vec<Pal> = (0..crate::level::PALETTES.len()).map(pal).collect();
        let x0 = chunk * CHUNK_W;
        let lw = level.ground_y.len();
        for lx in 0..w {
            let x = x0 + lx;
            if x >= lw {
                break;
            }
            let colinfo = level.col_at(x as f32);
            let gy = level.ground_y[x] as i32;
            let cy = level.ceil_y[x] as i32;
            let mut put = |y: i32, c: [u8; 3]| {
                if y >= 0 && (y as usize) < h {
                    let i = (y as usize * w + lx) * 4;
                    px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                }
            };
            // ---- ground ----
            let metal = colinfo.gtype == '=';
            let variant = if colinfo.gtype == '▲' || colinfo.gtype == '█' { 2 } else { 0 };
            for y in gy.max(0)..h as i32 {
                let d = y - gy;
                let p = Self::pal_at(level, x, y as usize);
                let c = if metal {
                    metal_px(x, d)
                } else if d == 0 {
                    pals[p].rim[0]
                } else if d <= 2 {
                    pals[p].rim[1]
                } else {
                    let mut c = self.tex[p][variant].at(x, y as usize);
                    if d < 7 {
                        // slightly lighter just under the rim
                        for k in 0..3 {
                            c[k] = c[k].saturating_add(((7 - d) * 4) as u8);
                        }
                    }
                    c
                };
                put(y, c);
            }
            // snow / crystal caps on the big peaks
            if colinfo.gtype == '▲' && gy < 250 {
                let n = if gy < 200 { 4 } else { 2 };
                for d in 0..n {
                    if d < 2 || (x as i32 + gy + d) % 3 != 0 {
                        put(gy + d, [236, 244, 255]);
                    }
                }
            }
            // grass tufts above the rim (not on metal or cliffs)
            if !metal && colinfo.gtype != '█' {
                let tuft = [0, 0, 1, 2, 3][(hash(x as u32, 7) % 5) as usize];
                let p = level.palette_at_col((x as f32 / TILE) as usize);
                for k in 0..tuft {
                    if (x * 7 + k) % 3 != 0 {
                        put(gy - 1 - k as i32, pals[p].rim[if k > 0 { 1 } else { 0 }]);
                    }
                }
            }
            // ---- cave roof ----
            if cy > 0 {
                let metal_roof = colinfo.ctype == '=';
                for y in 0..cy.min(h as i32) {
                    let d = cy - 1 - y;
                    let p = Self::pal_at(level, x, y as usize);
                    let c = if metal_roof {
                        if d < 2 {
                            [150, 156, 178]
                        } else if x % 32 == 0 || y % 24 == 0 {
                            [70, 76, 98]
                        } else {
                            [96, 104, 128]
                        }
                    } else if d == 0 {
                        pals[p].rim[1]
                    } else if d <= 2 {
                        pals[p].body[0]
                    } else {
                        self.tex[p][1].at(x, y as usize)
                    };
                    put(y, c);
                }
                if !metal_roof {
                    // drips / small stalactites
                    let p = level.palette_at_col((x as f32 / TILE) as usize);
                    let drip = [0, 0, 1, 2, 3][(hash(x as u32, 9) % 5) as usize] + if x % 5 == 0 { 1 } else { 0 };
                    for k in 0..drip {
                        if cy + k < gy {
                            put(cy + k, pals[p].body[0]);
                        }
                    }
                }
            }
        }
        self.bake_walls(level, chunk, &mut px, h);
        let t = Texture2D::from_rgba8(w as u16, h as u16, &px);
        t.set_filter(FilterMode::Nearest);
        t
    }

    /// Interior metal walls (`%` tiles: the base maze) into a baked chunk.
    fn bake_walls(&self, level: &Level, chunk: usize, px: &mut [u8], h: usize) {
        let w = CHUNK_W;
        let x0 = chunk * CHUNK_W;
        let lw = level.width as usize;
        for lx in 0..w {
            let x = x0 + lx;
            if x >= lw {
                break;
            }
            let c = (x as f32 / TILE) as usize;
            for r in 0..level.rows {
                if !level.wall_tile(c, r) {
                    continue;
                }
                let y0 = ((r + 1) as f32 * TILE) as i32;
                let y1 = ((r + 2) as f32 * TILE) as i32;
                // bevel: light top/left edges, dark bottom/right edges where the wall meets open air
                let open_up = r == 0 || !level.wall_tile(c, r - 1);
                let open_down = !level.wall_tile(c, r + 1);
                let open_left = c == 0 || !level.wall_tile(c - 1, r);
                let open_right = !level.wall_tile(c + 1, r);
                let fx = x as f32 - c as f32 * TILE;
                for y in y0..y1.min(h as i32) {
                    let fy = y - y0;
                    let mut col = if (x / 45 + (y as usize) / 45) % 2 == 0 { [92, 100, 126] } else { [84, 92, 118] };
                    if x % 45 == 0 || y % 45 == 0 {
                        col = [62, 68, 90];
                    }
                    if (x % 45 == 4 || x % 45 == 40) && (y % 45 == 4 || y % 45 == 40) {
                        col = [170, 176, 200]; // rivets
                    }
                    if open_up && fy < 2 {
                        col = if fy == 0 { [196, 202, 222] } else { [150, 156, 178] };
                    } else if open_down && (y1 - 1 - y) < 3 {
                        col = if (x / 6) % 2 == 0 { [250, 200, 60] } else { [40, 36, 50] }; // hazard stripe
                    } else if open_left && fx < 2.0 {
                        col = [170, 176, 200];
                    } else if open_right && fx > TILE - 2.0 {
                        col = [50, 54, 74];
                    }
                    let i = (y as usize * w + lx) * 4;
                    px[i..i + 4].copy_from_slice(&[col[0], col[1], col[2], 255]);
                }
            }
        }
    }

    /// Make sure the chunks covering [x0, x1] exist, and drop ones far behind.
    pub fn prepare(&mut self, level: &Level, x0: f32, x1: f32) {
        let a = (x0.max(0.0) as usize) / CHUNK_W;
        let b = (x1.max(0.0) as usize) / CHUNK_W + 1; // one chunk of look-ahead
        for c in a..=b {
            if c * CHUNK_W < level.width as usize && !self.chunks.contains_key(&c) {
                let t = self.bake(level, c);
                self.chunks.insert(c, t);
            }
        }
        // `retain` keeps only entries for which the closure returns true
        self.chunks.retain(|&c, _| c + 3 >= a && c <= b + 3);
    }

    /// Draws the baked land; on tall maps only the strip of it in view.
    pub fn draw_land_at(&self, cam_x: f32, cam_y: f32) {
        let a = (cam_x.max(0.0) as usize) / CHUNK_W;
        let b = ((cam_x + SCREEN_W) as usize) / CHUNK_W;
        for c in a..=b {
            if let Some(t) = self.chunks.get(&c) {
                let th = t.height();
                let y0 = (cam_y - 2.0).clamp(0.0, th);
                let y1 = (cam_y + SCREEN_H + 2.0).clamp(0.0, th);
                draw_texture_ex(
                    t,
                    (c * CHUNK_W) as f32,
                    y0,
                    WHITE,
                    DrawTextureParams { dest_size: Some(vec2(CHUNK_W as f32, y1 - y0)), source: Some(Rect::new(0.0, y0, CHUNK_W as f32, y1 - y0)), ..Default::default() },
                );
            }
        }
    }

    /// Draws the three parallax layers (sky, far hills, mid hills), crossfading the
    /// palette over 200 px after each section colour change. Drawn in world space.
    pub fn draw_sky_at(&self, level: &Level, cam_x: f32, cam_y: f32) {
        if level.tall {
            // the palette where the view's centre is (the mine, or the surface above it)
            let col = ((cam_x + SCREEN_W / 2.0) / TILE) as usize;
            let row = ((cam_y + SCREEN_H / 2.0) / TILE).max(1.0) as usize - 1;
            let p = level.palette_at(col, row);
            for (layer, speed) in [(0usize, 0.1f32), (1, 0.25), (2, 0.5)] {
                let tex = &self.bg[p][layer];
                let off = (cam_x * speed) % SCREEN_W;
                for k in 0..2 {
                    let x = cam_x - off + k as f32 * SCREEN_W;
                    draw_texture_ex(tex, x.floor(), cam_y, WHITE, DrawTextureParams { dest_size: Some(vec2(SCREEN_W + 0.5, SCREEN_H)), ..Default::default() });
                }
            }
            return;
        }
        let centre = cam_x + SCREEN_W / 2.0;
        let col = ((centre / TILE) as usize).min(level.pal.len() - 1);
        let cur = level.pal[col];
        // find where this palette started and what came before
        let mut start = col;
        while start > 0 && level.pal[start - 1] == cur {
            start -= 1;
        }
        let prev = if start > 0 { Some(level.pal[start - 1]) } else { None };
        let t = ((centre - start as f32 * TILE) / 200.0).clamp(0.0, 1.0);
        for (layer, speed) in [(0usize, 0.1f32), (1, 0.25), (2, 0.5)] {
            let mut draws: Vec<(usize, f32)> = Vec::new();
            match prev {
                Some(p) if t < 1.0 => {
                    draws.push((p, 1.0));
                    draws.push((cur, t));
                }
                _ => draws.push((cur, 1.0)),
            }
            for (p, alpha) in draws {
                let tex = &self.bg[p][layer];
                let off = (cam_x * speed) % SCREEN_W;
                for k in 0..2 {
                    let x = cam_x - off + k as f32 * SCREEN_W;
                    draw_texture_ex(
                        tex,
                        x.floor(),
                        0.0,
                        Color::new(1.0, 1.0, 1.0, alpha),
                        DrawTextureParams { dest_size: Some(vec2(SCREEN_W + 0.5, SCREEN_H)), ..Default::default() },
                    );
                }
            }
        }
    }

    pub fn clear(&mut self) {
        self.chunks.clear();
    }
}

/// Metal deck plating (hazard stripe, rivets, panel lines), from level_render.py.
fn metal_px(x: usize, d: i32) -> [u8; 3] {
    let y = d as usize;
    if d < 2 {
        return [190, 196, 214];
    }
    if d < 5 {
        return if ((x + y) / 4) % 2 == 1 { [255, 210, 74] } else { [30, 32, 44] };
    }
    if x % 32 == 0 || y % 24 == 0 {
        return [54, 58, 76];
    }
    if x % 32 == 3 && y % 24 == 3 {
        return [210, 214, 230];
    }
    if (y / 3) % 2 == 1 { [118, 126, 150] } else { [96, 104, 128] }
}

/// Load names helper for main: tex file name for palette p, variant v.
pub fn tex_name(p: usize, v: usize) -> String {
    format!("land/tex-{}-{}.png", PALETTES[p], v)
}
