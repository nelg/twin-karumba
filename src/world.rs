//! The world hall of fame inside the game, opened from the start menu or the high scores.
//!
//! Nothing goes over the internet until the player opens this screen. With no answer
//! after a few seconds it shows the address of the hall's web page, also as a QR code.
//! Picking a run fetches its recording, and the game plays it.

use crate::hall::{Hall, Request};
use crate::hud::GALLIUM;
use crate::level::{SCREEN_H, SCREEN_W};
use crate::pixel::{draw_text_px, draw_text_px_centered, text_width};
use crate::run::Run;
use crate::touch::Pad;
use macroquad::prelude::*;
use qrcodegen::{QrCode, QrCodeEcc};
use serde_json::Value;

/// How long the hall has to answer, in seconds.
const WAIT: u64 = 5;
/// The same for a recording: those can be large.
const WAIT_RECORDING: u64 = 15;
/// Places on the screen at once, and how tall each is.
const ROWS: usize = 9;
const ROW_H: f32 = 30.0;
const LIST_Y: f32 = 84.0;

const FAILED: &str = "INTERNET CONNECTION FAILED";
const PROBLEM: &str = "THE HALL OF FAME HAS A PROBLEM";

/// Someone in the hall.
#[derive(Debug, PartialEq)]
struct Entry {
    id: String,
    name: String,
    score: i64,
    secs: i64,
    country: String,
    two: bool,
    /// what the medal depends on
    run: Run,
}

enum Step {
    Asking { request: Request, since: f64 },
    List(Vec<Entry>),
    /// the recording of the picked run is on its way
    Fetching { request: Request, since: f64, list: Vec<Entry> },
    Failed { why: String, qr: Option<QrCode> },
}

pub struct World {
    step: Step,
    /// the first place shown (a finger moves it by parts of a row)
    top: f32,
    /// the picked place
    pick: usize,
    /// why the picked run can't be watched
    note: String,
    finger: Option<f32>,
    /// until a held key moves the list again
    again: f32,
    t: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Retry,
    Watch,
    Page,
    Back,
}

/// What comes after this frame.
pub enum Next {
    Stay,
    Leave,
    /// play this recording. The run has what the recording doesn't say
    Watch(Vec<u8>, Run),
}

/// What the player did this frame.
pub struct Press {
    pub taps: Vec<Vec2>,
    /// where a finger is on the screen (its height)
    pub finger: Option<f32>,
    pub enter: bool,
    pub back: bool,
}

impl World {
    pub fn open(hall: &Hall) -> World {
        let request = Request::get(format!("{}/runs", hall.url), WAIT);
        World { step: Step::Asking { request, since: get_time() }, top: 0.0, pick: 0, note: String::new(), finger: None, again: 0.0, t: 0.0 }
    }

    /// Back from watching a run, or it can't be watched (then `note` says why).
    pub fn resume(&mut self, note: String) {
        self.note = note;
        self.t = 0.0;
    }

    /// The buttons at the bottom: each has a key too.
    fn pads(&self, touch: bool) -> Vec<(Act, Pad)> {
        let page = (Act::Page, "O: ", "OPEN THE WEBSITE");
        let acts = match self.step {
            Step::Asking { .. } | Step::Fetching { .. } => vec![(Act::Back, "ESC: ", "BACK")],
            Step::List(ref list) if list.is_empty() => vec![page, (Act::Back, "ESC: ", "BACK")],
            Step::List(_) => vec![(Act::Watch, "ENTER: ", "WATCH"), (Act::Page, "O: ", "ITS WEB PAGE"), (Act::Back, "ESC: ", "BACK")],
            Step::Failed { .. } => vec![(Act::Retry, "ENTER: ", "TRY AGAIN"), page, (Act::Back, "ESC: ", "BACK")],
        };
        let (w, gap) = (236.0, 14.0);
        let left = (SCREEN_W - acts.len() as f32 * (w + gap) + gap) / 2.0;
        let pad = |(i, (act, key, text)): (usize, (Act, &str, &str))| {
            let label = if touch { text.to_string() } else { format!("{key}{text}") };
            (act, Pad::new(left + i as f32 * (w + gap), SCREEN_H - 38.0, w, 30.0, &label))
        };
        acts.into_iter().enumerate().map(pad).collect()
    }

    /// One frame.
    pub fn update(&mut self, hall: &Hall, press: Press, dt: f32) -> Next {
        self.t += dt;
        let mut act = self.pads(true).into_iter().find(|(_, p)| p.hit(&press.taps)).map(|(act, _)| act);
        if press.back {
            act = Some(Act::Back);
        } else if is_key_pressed(KeyCode::O) {
            act = Some(Act::Page);
        } else if press.enter && self.t > 0.3 {
            act = match self.step {
                Step::Asking { .. } | Step::Fetching { .. } => None,
                Step::List(ref list) => Some(if list.is_empty() { Act::Back } else { Act::Watch }),
                Step::Failed { .. } => Some(Act::Retry),
            };
        }
        match act {
            Some(Act::Back) => match std::mem::replace(&mut self.step, Step::List(Vec::new())) {
                Step::Fetching { list, .. } => self.step = Step::List(list),
                _ => return Next::Leave,
            },
            Some(Act::Page) => match &self.step {
                Step::List(list) if !list.is_empty() => crate::platform::open_page(&format!("{}?run={}", hall.page, list[self.pick].id)),
                Step::List(_) | Step::Failed { .. } => crate::platform::open_page(&hall.page),
                _ => {}
            },
            Some(Act::Retry) => *self = World::open(hall),
            Some(Act::Watch) => {
                if let Step::List(list) = &mut self.step {
                    let list = std::mem::take(list);
                    let request = Request::get(format!("{}/runs/{}/recording", hall.url, list[self.pick].id), WAIT_RECORDING);
                    self.note.clear();
                    self.step = Step::Fetching { request, since: get_time(), list };
                }
            }
            _ => {}
        }
        match &mut self.step {
            Step::Asking { request, since } => {
                let answer = match request.poll() {
                    Some((status, answer)) => read_list(status, &String::from_utf8_lossy(&answer)),
                    // the real clock: a slow computer must not wait longer
                    None if get_time() - *since > WAIT as f64 => read_list(0, ""),
                    None => return Next::Stay,
                };
                self.t = 0.0;
                self.step = match answer {
                    Ok(list) => Step::List(list),
                    Err(why) => Step::Failed { why, qr: qr_code(&hall.page) },
                };
            }
            Step::List(list) => {
                let last = list.len().saturating_sub(ROWS) as f32;
                let was = self.pick;
                // the keys move the pick, and the list goes with it
                let keys = rows_moved(&mut self.again, dt);
                if keys != 0.0 {
                    self.pick = (self.pick as f32 + keys).clamp(0.0, list.len().saturating_sub(1) as f32) as usize;
                    self.top = self.top.clamp((self.pick + 1).saturating_sub(ROWS) as f32, self.pick as f32);
                }
                // (a notch of the wheel is 1 on some systems and 120 on others)
                let wheel = mouse_wheel().1;
                if wheel != 0.0 {
                    self.top = (self.top - wheel.signum()).clamp(0.0, last);
                }
                if let (Some(old), Some(now)) = (self.finger, press.finger) {
                    self.top = (self.top + (old - now) / ROW_H).clamp(0.0, last);
                }
                // a tap or click on a row picks it; and the pick stays in sight
                let top = self.top.round() as usize;
                if let Some(row) = press.taps.iter().find_map(|&p| row_at(p)).filter(|r| top + r < list.len()) {
                    self.pick = top + row;
                }
                self.pick = self.pick.clamp(top, (top + ROWS - 1).min(list.len().saturating_sub(1)).max(top));
                if self.pick != was {
                    self.note.clear();
                }
            }
            Step::Fetching { request, since, list } => {
                let (status, file) = match request.poll() {
                    Some(answer) => answer,
                    None if get_time() - *since > WAIT_RECORDING as f64 => (0, Vec::new()),
                    None => return Next::Stay,
                };
                let entry = &list[self.pick];
                let run = Run { code: entry.run.code, touch: entry.run.touch, ..Default::default() };
                self.note = match status {
                    200 => String::new(),
                    0 => FAILED.into(),
                    404 => "THIS RUN IS NOT IN THE HALL ANY MORE".into(),
                    _ => PROBLEM.into(),
                };
                self.t = 0.0;
                self.step = Step::List(std::mem::take(list));
                if status == 200 {
                    return Next::Watch(file, run);
                }
            }
            Step::Failed { .. } => {}
        }
        self.finger = press.finger;
        Next::Stay
    }

    pub fn draw(&self, hall: &Hall, touch: bool, clock: f32) {
        let cx = SCREEN_W / 2.0;
        let sh = Some(Color::new(0.05, 0.03, 0.12, 1.0));
        let (gold, soft) = (Color::new(1.0, 0.85, 0.3, 1.0), Color::new(0.8, 0.85, 1.0, 1.0));
        draw_rectangle(0.0, 0.0, SCREEN_W, SCREEN_H, Color::new(0.02, 0.01, 0.06, 0.78));
        draw_text_px_centered("WORLD HALL OF FAME", cx, 24.0, 5.0, gold, sh);
        match &self.step {
            Step::Asking { .. } => {
                let dots = ".".repeat(1 + (clock * 3.0) as usize % 3);
                draw_text_px_centered(&format!("ASKING THE HALL{dots}"), cx, 210.0, 3.0, WHITE, sh);
            }
            Step::List(list) if list.is_empty() => {
                draw_text_px_centered("NOBODY HAS MADE IT TO THE END YET", cx, 170.0, 3.0, WHITE, sh);
                draw_text_px_centered("THE FIRST PLACE IS FREE", cx, 210.0, 2.0, GALLIUM[0], sh);
                crate::run::draw_medal_help(370.0, clock);
            }
            Step::List(list) | Step::Fetching { list, .. } => {
                let top = self.top.round() as usize;
                for (i, e) in list.iter().enumerate().skip(top).take(ROWS) {
                    let y = LIST_Y + (i - top) as f32 * ROW_H;
                    e.draw(i, y, clock);
                    if i == self.pick {
                        let glow = 0.7 + 0.3 * (clock * 4.0).sin();
                        draw_rectangle_lines(48.0, y, SCREEN_W - 96.0, ROW_H - 3.0, 3.0, Color::new(1.0, 1.0, 1.0, glow));
                    }
                }
                if matches!(self.step, Step::Fetching { .. }) {
                    let dots = ".".repeat(1 + (clock * 3.0) as usize % 3);
                    draw_text_px_centered(&format!("FETCHING THE RECORDING{dots}"), cx, 60.0, 2.0, GALLIUM[0], sh);
                } else if !self.note.is_empty() {
                    draw_text_px_centered(&self.note, cx, 60.0, 2.0, Color::new(1.0, 0.45, 0.4, 1.0), sh);
                } else if list.len() > ROWS {
                    let how = if touch { "DRAG FOR MORE, TAP A RUN TO PICK IT" } else { "UP / DOWN: PICK A RUN" };
                    let text = format!("{} TO {} OF {}   {how}", top + 1, (top + ROWS).min(list.len()), list.len());
                    draw_text_px_centered(&text, cx, 60.0, 2.0, soft, sh);
                }
                crate::run::draw_medal_help(370.0, clock);
            }
            Step::Failed { why, qr } => {
                draw_text_px_centered(why, cx, 84.0, 4.0, Color::new(1.0, 0.45, 0.4, 1.0), sh);
                if let Some(qr) = qr {
                    draw_text_px_centered("SEE THE HALL OF FAME IN A BROWSER:", cx, 136.0, 2.0, WHITE, sh);
                    draw_qr(qr, cx, 164.0);
                    let address = hall.page.trim_start_matches("https://");
                    draw_text_px_centered(address, cx, 400.0, 3.0, GALLIUM[0], sh);
                    if address.chars().any(|c| c.is_ascii_lowercase()) {
                        // the game's letters are all capitals, web addresses aren't
                        draw_text_px_centered("TYPE IT IN SMALL LETTERS", cx, 426.0, 2.0, soft, sh);
                    }
                }
            }
        }
        for (act, pad) in self.pads(touch) {
            pad.draw(if act == Act::Back { soft } else { GALLIUM[0] });
        }
    }
}

impl Entry {
    fn draw(&self, place: usize, y: f32, clock: f32) {
        let sh = Some(Color::new(0.05, 0.03, 0.12, 1.0));
        let soft = Color::new(0.8, 0.85, 1.0, 1.0);
        let medal = self.run.medal().unwrap_or(crate::run::Medal::Bronze);
        let c = medal.color();
        draw_rectangle(48.0, y, SCREEN_W - 96.0, ROW_H - 3.0, Color::new(c.r * 0.2, c.g * 0.2, c.b * 0.25, 0.7));
        let right = |text: &str, x: f32, s: f32, c: Color| draw_text_px(text, x - text_width(text, s), y + 6.0 + (3.0 - s) * 2.5, s, c, sh);
        right(&(place + 1).to_string(), 96.0, 3.0, soft);
        medal.draw(120.0, y + 17.0, 7.0);
        if self.run.legendary() {
            crate::run::draw_legendary(144.0, y + 13.0, 8.0, clock);
        }
        draw_text_px(&self.name, 162.0, y + 6.0, 3.0, c, sh);
        right(&self.score.to_string(), 566.0, 3.0, WHITE);
        let s = self.secs;
        right(&format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60), 666.0, 2.0, soft);
        draw_text_px(&self.country, 690.0, y + 8.0, 2.0, soft, sh);
        draw_text_px(self.run.platform(), 730.0, y + 8.0, 2.0, soft, sh);
        if self.two {
            draw_text_px("2 PLAYERS", 806.0, y + 8.0, 2.0, crate::hud::player_color(1), sh);
        }
    }
}

/// The row on the screen under a tap or click.
fn row_at(p: Vec2) -> Option<usize> {
    let row = ((p.y - LIST_Y) / ROW_H).floor();
    (p.x > 48.0 && p.x < SCREEN_W - 48.0 && row >= 0.0 && row < ROWS as f32).then_some(row as usize)
}

/// How far the keys move the pick this frame, in rows. Holding a key goes on.
fn rows_moved(again: &mut f32, dt: f32) -> f32 {
    let keys = [(KeyCode::Up, -1.0), (KeyCode::W, -1.0), (KeyCode::Down, 1.0), (KeyCode::S, 1.0), (KeyCode::PageUp, -(ROWS as f32)), (KeyCode::PageDown, ROWS as f32)];
    let mut rows = 0.0;
    *again -= dt;
    for (key, by) in keys {
        if is_key_pressed(key) {
            rows += by;
            *again = 0.35;
        } else if is_key_down(key) && *again <= 0.0 {
            rows += by;
            *again = 0.07;
        }
    }
    rows
}

/// The hall's answer to GET /runs: everyone, best first.
fn read_list(status: u16, text: &str) -> Result<Vec<Entry>, String> {
    if status == 0 {
        return Err(FAILED.into());
    }
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    match v.get("runs").and_then(|r| r.as_array()) {
        Some(runs) if status == 200 => Ok(runs.iter().map(read_entry).collect()),
        _ => Err(PROBLEM.into()),
    }
}

fn read_entry(v: &Value) -> Entry {
    let number = |k: &str| v.get(k).and_then(|x| x.as_i64()).unwrap_or(0);
    let word = |k: &str, most: usize| v.get(k).and_then(|x| x.as_str()).map(|x| x.chars().take(most).collect::<String>());
    let name = word("name", crate::scores::MAX_NAME).unwrap_or_default();
    let second = word("name2", crate::scores::MAX_NAME);
    let run = Run {
        code: number("codes") != 0,
        deaths: number("deaths") as _,
        earned: number("earned") as _,
        left: number("left_behind") as _,
        touch: word("platform", 10).as_deref() == Some("mobile"),
        ..Default::default()
    };
    Entry {
        id: word("id", 8).unwrap_or_default(),
        two: second.is_some(),
        name: second.map_or(name.clone(), |s| format!("{name} + {s}")),
        // two players: the better one's score decides the place
        score: number("score").max(number("score2")),
        secs: number("secs"),
        country: word("country", 2).unwrap_or_default(),
        run,
    }
}

/// None when there's no page to go to.
fn qr_code(address: &str) -> Option<QrCode> {
    if address.is_empty() { None } else { QrCode::encode_text(address, QrCodeEcc::Medium).ok() }
}

/// `y`: its top. Dark on light, with the empty edge that phones look for.
fn draw_qr(qr: &QrCode, cx: f32, y: f32) {
    let (n, edge) = (qr.size(), 4);
    let dot = (220.0 / (n + 2 * edge) as f32).floor();
    let side = (n + 2 * edge) as f32 * dot;
    let x = (cx - side / 2.0).round();
    draw_rectangle(x, y, side, side, WHITE);
    for (i, j) in (0..n).flat_map(|i| (0..n).map(move |j| (i, j))).filter(|&(i, j)| qr.get_module(i, j)) {
        draw_rectangle(x + (i + edge) as f32 * dot, y + (j + edge) as f32 * dot, dot, dot, BLACK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::Medal;

    #[test]
    fn lists() {
        let text = r#"{"runs":[
            {"id":"ja5t6m8d","name":"ACE","name2":null,"score":512300,"score2":null,"secs":3500,"codes":0,"deaths":0,"earned":6,"left_behind":0,"platform":"pc","country":"NZ"},
            {"name":"GLEN","name2":"SAM","score":388450,"score2":402100,"secs":3300,"codes":1,"deaths":9,"earned":8,"left_behind":0,"platform":"mobile","country":null}]}"#;
        let list = read_list(200, text).unwrap();
        assert_eq!((list[0].name.as_str(), list[0].run.medal(), list[0].run.legendary(), list[0].two), ("ACE", Some(Medal::Gold), true, false));
        assert_eq!((list[1].name.as_str(), list[1].score, list[1].run.medal(), list[1].two), ("GLEN + SAM", 402100, Some(Medal::Bronze), true));
        assert_eq!((list[1].run.platform(), list[1].country.as_str()), ("MOBILE", ""));
        assert_eq!(read_list(200, r#"{"runs":[]}"#), Ok(vec![]));
        assert_eq!(list[0].id, "ja5t6m8d");
        assert_eq!(read_list(0, ""), Err("INTERNET CONNECTION FAILED".into()));
        assert!(read_list(500, r#"{"error":"x"}"#).is_err() && read_list(200, "<html>").is_err());
    }
}
