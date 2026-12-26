//! Small pixel-art helpers:
//! - `Canvas`: a pixel buffer painted in code, turned into a texture,
//! - a soft glow texture for additive blending,
//! - the 5x5 HUD font from hud/src/hudfont.py.

use macroquad::prelude::*;

pub type Rgba = [u8; 4];

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    px: Vec<Rgba>,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Canvas {
        Canvas { w, h, px: vec![[0, 0, 0, 0]; (w * h) as usize] }
    }
    pub fn set(&mut self, x: i32, y: i32, c: Rgba) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = c;
        }
    }
    pub fn to_texture(&self) -> Texture2D {
        let bytes: Vec<u8> = self.px.iter().flatten().copied().collect();
        let t = Texture2D::from_rgba8(self.w as u16, self.h as u16, &bytes);
        t.set_filter(FilterMode::Nearest);
        t
    }
}

/// Soft round glow, white, for additive blending (tint it with the draw colour).
pub fn glow_texture() -> Texture2D {
    let n = 64;
    let mut c = Canvas::new(n, n);
    for y in 0..n {
        for x in 0..n {
            let d = (((x as f32 + 0.5 - 32.0).powi(2) + (y as f32 + 0.5 - 32.0).powi(2)).sqrt() / 32.0).min(1.0);
            let a = (1.0 - d).powf(2.2);
            c.set(x, y, [255, 255, 255, (a * 255.0) as u8]);
        }
    }
    let t = c.to_texture();
    t.set_filter(FilterMode::Linear);
    t
}

// ---------------------------------------------------------------- HUD font

/// 5-row glyphs from hud/src/hudfont.py. '#' = lit.
fn glyph(c: char) -> &'static [&'static str] {
    match c {
        'A' => &[".#.", "#.#", "###", "#.#", "#.#"],
        'B' => &["##.", "#.#", "##.", "#.#", "##."],
        'C' => &[".##", "#..", "#..", "#..", ".##"],
        'D' => &["##.", "#.#", "#.#", "#.#", "##."],
        'E' => &["###", "#..", "##.", "#..", "###"],
        'F' => &["###", "#..", "##.", "#..", "#.."],
        'G' => &[".##", "#..", "#.#", "#.#", ".##"],
        'H' => &["#.#", "#.#", "###", "#.#", "#.#"],
        'I' => &["###", ".#.", ".#.", ".#.", "###"],
        'J' => &["..#", "..#", "..#", "#.#", ".#."],
        'K' => &["#.#", "#.#", "##.", "#.#", "#.#"],
        'L' => &["#..", "#..", "#..", "#..", "###"],
        'M' => &["#...#", "##.##", "#.#.#", "#...#", "#...#"],
        'N' => &["#..#", "##.#", "#.##", "#..#", "#..#"],
        'O' => &[".#.", "#.#", "#.#", "#.#", ".#."],
        'P' => &["##.", "#.#", "##.", "#..", "#.."],
        'Q' => &[".#.", "#.#", "#.#", "##.", ".##"],
        'R' => &["##.", "#.#", "##.", "#.#", "#.#"],
        'S' => &[".##", "#..", ".#.", "..#", "##."],
        'T' => &["###", ".#.", ".#.", ".#.", ".#."],
        'U' => &["#.#", "#.#", "#.#", "#.#", "###"],
        'V' => &["#.#", "#.#", "#.#", "#.#", ".#."],
        'W' => &["#...#", "#...#", "#.#.#", "#.#.#", ".#.#."],
        'X' => &["#.#", "#.#", ".#.", "#.#", "#.#"],
        'Y' => &["#.#", "#.#", ".#.", ".#.", ".#."],
        'Z' => &["###", "..#", ".#.", "#..", "###"],
        '0' => &["###", "#.#", "#.#", "#.#", "###"],
        '1' => &[".#.", "##.", ".#.", ".#.", "###"],
        '2' => &["##.", "..#", ".#.", "#..", "###"],
        '3' => &["##.", "..#", ".#.", "..#", "##."],
        '4' => &["#.#", "#.#", "###", "..#", "..#"],
        '5' => &["###", "#..", "##.", "..#", "##."],
        '6' => &[".##", "#..", "###", "#.#", "###"],
        '7' => &["###", "..#", ".#.", ".#.", ".#."],
        '8' => &["###", "#.#", "###", "#.#", "###"],
        '9' => &["###", "#.#", "###", "..#", "##."],
        '-' => &["...", "...", "###", "...", "..."],
        '.' => &[".", ".", ".", ".", "#"],
        ':' => &[".", "#", ".", "#", "."],
        '!' => &["#", "#", "#", ".", "#"],
        '+' => &["...", ".#.", "###", ".#.", "..."],
        '/' => &["..#", "..#", ".#.", "#..", "#.."],
        '\'' => &["#", "#", ".", ".", "."],
        ',' => &["..", "..", "..", ".#", "#."],
        '%' => &["#.#", "..#", ".#.", "#..", "#.#"],
        '(' => &[".#", "#.", "#.", "#.", ".#"],
        ')' => &["#.", ".#", ".#", ".#", "#."],
        _ => &["..", "..", "..", "..", ".."],
    }
}

/// Width of text in art px at scale s.
pub fn text_width(text: &str, s: f32) -> f32 {
    let cols: usize = text.chars().map(|c| glyph(c.to_ascii_uppercase())[0].len()).sum();
    (cols + text.chars().count()).saturating_sub(1) as f32 * s
}

/// Draws pixel-font text with its top-left at (x, y), art px. Optional drop shadow.
pub fn draw_text_px(text: &str, x: f32, y: f32, s: f32, color: Color, shadow: Option<Color>) {
    if let Some(sc) = shadow {
        draw_text_px(text, x + s.max(1.0), y + s.max(1.0), s, sc, None);
    }
    let mut cx = x;
    for ch in text.chars() {
        let g = glyph(ch.to_ascii_uppercase());
        for (gy, row) in g.iter().enumerate() {
            for (gx, b) in row.bytes().enumerate() {
                if b == b'#' {
                    draw_rectangle(cx + gx as f32 * s, y + gy as f32 * s, s, s, color);
                }
            }
        }
        cx += (g[0].len() + 1) as f32 * s;
    }
}

pub fn draw_text_px_centered(text: &str, cx: f32, y: f32, s: f32, color: Color, shadow: Option<Color>) {
    draw_text_px(text, (cx - text_width(text, s) / 2.0).round(), y, s, color, shadow);
}
