//! Sending a finished run to the online hall of fame (the service is in `hall/`).
//!
//! Requests run on their own thread (in the browser: as a fetch by the page), and the
//! game asks now and then if there's an answer yet. Looking at the hall is in `world.rs`.

use crate::hud::{GALLIUM, player_color};
use crate::level::{Level, SCREEN_H, SCREEN_W};
use crate::pixel::draw_text_px_centered;
use crate::run::{Medal, Run};
use crate::touch::Pad;
use macroquad::prelude::*;
use serde_json::Value;

/// A place in the hall: its id, and the key that lets the player change the entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub id: String,
    pub key: String,
}

/// A question to the hall, on its way.
pub struct Request {
    #[cfg(not(target_arch = "wasm32"))]
    answer: std::sync::mpsc::Receiver<(u16, Vec<u8>)>,
    /// room for the answer
    #[cfg(target_arch = "wasm32")]
    room: Vec<u8>,
}

impl Request {
    /// Sends a run. `address`: the whole address, with the run's numbers in it. `file`: the recording.
    pub fn send(address: String, file: Vec<u8>) -> Request {
        Request::start(address, Some(file), 60)
    }

    /// Asks for what's at an address, for `secs` seconds at most.
    pub fn get(address: String, secs: u64) -> Request {
        Request::start(address, None, secs)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start(address: String, file: Option<Vec<u8>>, secs: u64) -> Request {
        // Rust note: a channel hands the answer from the thread to the game loop
        let (tx, answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(Some(std::time::Duration::from_secs(secs)))
                .http_status_as_error(false)
                .build()
                .into();
            let asked = match file {
                Some(file) => agent.post(&address).header("Content-Type", "application/octet-stream").send(&file[..]),
                None => agent.get(&address).call(),
            };
            // (an answer that stops halfway counts as not reached)
            let result = asked.and_then(|mut r| Ok((r.status().as_u16(), r.body_mut().read_to_vec()?))).unwrap_or_else(|e| {
                crate::platform::log(&format!("hall of fame: {e}"));
                (0, Vec::new())
            });
            let _ = tx.send(result);
        });
        Request { answer }
    }

    #[cfg(target_arch = "wasm32")]
    fn start(address: String, file: Option<Vec<u8>>, secs: u64) -> Request {
        use crate::platform::js;
        let room = if file.is_some() { 2000 } else { 2 << 20 }; // a recording is 1.5 MB at most
        unsafe {
            match file {
                Some(file) => js::tk_hall_send(address.as_ptr(), address.len(), file.as_ptr(), file.len(), secs as u32),
                None => js::tk_hall_get(address.as_ptr(), address.len(), secs as u32),
            }
        }
        Request { room: vec![0; room] }
    }

    /// The hall's answer once it's there: the HTTP status (0: not reached) and what it sent.
    pub fn poll(&mut self) -> Option<(u16, Vec<u8>)> {
        #[cfg(not(target_arch = "wasm32"))]
        return self.answer.try_recv().ok();
        #[cfg(target_arch = "wasm32")]
        {
            let mut status = 0u32;
            let n = unsafe { crate::platform::js::tk_hall_poll(&mut status, self.room.as_mut_ptr(), self.room.len()) };
            (n >= 0).then(|| (status as u16, self.room[..n as usize].to_vec()))
        }
    }
}

fn read_answer(status: u16, text: &str) -> Result<Placed, String> {
    if status == 0 {
        return Err("CAN'T REACH THE HALL OF FAME".into());
    }
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let get = |k: &str| v.get(k).and_then(|x| x.as_str()).map(|x| x.to_string());
    match (get("id"), get("key")) {
        (Some(id), Some(key)) if status == 201 => Ok(Placed { id, key }),
        _ => Err(get("error").unwrap_or_else(|| format!("THE HALL ANSWERED {status}")).to_uppercase()),
    }
}

/// "LEVEL 2", "LEVELS 1, 2 AND 4"
fn level_list(levels: &[usize]) -> String {
    let n: Vec<String> = levels.iter().map(|l| (l + 1).to_string()).collect();
    match &n[..] {
        [one] => format!("LEVEL {one}"),
        [first @ .., last] => format!("LEVELS {} AND {last}", first.join(", ")),
        [] => String::new(),
    }
}

/// Text as part of a web address.
pub fn escape(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The hall's addresses, from tuning.json (`hall.url` empty: there's no hall yet, and the
/// game doesn't offer it).
pub struct Hall {
    pub url: String,
    pub page: String,
    /// test: TK_HALL points at a hall on this computer, and takes test runs too
    pub test: bool,
}

impl Hall {
    pub fn new(tuning: &crate::tuning::Tuning) -> Hall {
        let local = crate::platform::option("TK_HALL").filter(|u| u.starts_with("http://localhost:"));
        Hall { test: local.is_some(), url: local.unwrap_or_else(|| tuning.s("hall.url", "")), page: tuning.s("hall.page", "") }
    }

    /// May this run go in? Not if stages of its last level were skipped, or with test switches.
    /// (Skipped stages in an earlier level: then the best run of each level goes in.)
    pub fn takes(&self, run: &Run) -> bool {
        !self.url.is_empty() && (run.level_counts() || self.test)
    }
}

enum Step {
    /// these levels (0-based) have no finished run yet, so there's no whole game to publish
    Missing(Vec<usize>),
    /// typing this player's name
    Name(usize),
    Sending(Request),
    Placed(Placed),
    Failed(String),
}

/// After the winner screen: would you like to be in the hall of fame?
pub struct Publish {
    pub run: Run,
    /// what goes in: this run, or the best run of each level (then `joined`)
    entry: Run,
    joined: bool,
    file: Vec<u8>,
    pub names: Vec<String>,
    step: Step,
    t: f32,
}

/// What the player did on the publish screen this frame.
pub struct Press {
    pub typed: Vec<char>,
    pub delete: bool,
    pub yes: bool,
    pub no: bool,
    /// touch play: a phone doesn't have to type, no name is PILOT then
    pub touch: bool,
}

/// The two buttons for touch play.
pub fn pads() -> [Pad; 2] {
    [Pad::new(SCREEN_W / 2.0 - 190.0, 316.0, 180.0, 44.0, ""), Pad::new(SCREEN_W / 2.0 + 10.0, 316.0, 180.0, 44.0, "")]
}

impl Publish {
    /// `file`: the recording. A run from a level code, or with skipped stages, is only
    /// part of the game: then the best run of each level goes in. They all have to be on this device.
    pub fn new(run: Run, mut file: Vec<u8>, levels: &[Level], name: Option<String>) -> Publish {
        let mut entry = run.clone();
        let mut joined = false;
        let mut step = Step::Name(0);
        if !run.full() {
            match crate::history::whole_game(levels) {
                Ok(pieces) => {
                    if let Some((r, f)) = crate::history::join(&pieces, run.touch) {
                        (entry, file, joined) = (r, f, true);
                    }
                }
                Err(missing) => step = Step::Missing(missing),
            }
        }
        let mut names = vec![String::new(); run.scores.len().max(1)];
        names[0] = name.unwrap_or_default();
        Publish { run, entry, joined, file, names, step, t: 0.0 }
    }

    pub fn typing(&self) -> bool {
        matches!(self.step, Step::Name(_))
    }

    /// One frame. True when the player is finished here.
    pub fn update(&mut self, hall: &Hall, press: Press, dt: f32) -> bool {
        self.t += dt;
        let ready = self.t > 0.3;
        let (yes, no) = (press.yes && ready, press.no && ready);
        match &mut self.step {
            Step::Missing(_) => return yes || no,
            Step::Name(k) => {
                let name = &mut self.names[*k];
                for c in press.typed.iter().map(|c| c.to_ascii_uppercase()) {
                    if (c.is_ascii_alphanumeric() || " -.".contains(c)) && name.len() < crate::scores::MAX_NAME {
                        name.push(c);
                    }
                }
                if press.delete {
                    name.pop();
                }
                if no {
                    return true;
                }
                if yes && press.touch && name.trim().is_empty() {
                    *name = "PILOT".into();
                }
                if yes && !name.trim().is_empty() {
                    self.t = 0.0;
                    if *k + 1 < self.names.len() {
                        *k += 1;
                    } else {
                        self.send(hall);
                    }
                }
            }
            Step::Sending(up) => {
                if let Some((status, answer)) = up.poll() {
                    self.t = 0.0;
                    self.step = match read_answer(status, &String::from_utf8_lossy(&answer)) {
                        Ok(p) => {
                            crate::platform::log(&format!("hall of fame: run {}", p.id));
                            Step::Placed(p)
                        }
                        Err(e) => Step::Failed(e),
                    };
                }
            }
            Step::Placed(p) => {
                if yes {
                    // the key goes after the #, which browsers don't send to the website
                    crate::platform::open_page(&format!("{}?run={}#key={}", hall.page, p.id, p.key));
                }
                return yes || no;
            }
            Step::Failed(_) => {
                if yes {
                    self.t = 0.0;
                    self.send(hall);
                } else if no {
                    return true;
                }
            }
        }
        false
    }

    fn send(&mut self, hall: &Hall) {
        let mut a = format!("{}/runs?name={}&deaths={}&earned={}&left={}", hall.url, escape(&self.names[0]), self.entry.deaths, self.entry.earned, self.entry.left);
        a += &format!("&score={}", self.entry.scores.first().map_or(0, |s| s.1));
        if let Some(s) = self.entry.scores.get(1) {
            a += &format!("&score2={}", s.1);
        }
        if let Some(name) = self.names.get(1) {
            a += &format!("&name2={}", escape(name));
        }
        self.step = Step::Sending(Request::send(a, self.file.clone()));
    }

    pub fn draw(&self, touch: bool, clock: f32) {
        let cx = SCREEN_W / 2.0;
        let sh = Some(Color::new(0.05, 0.03, 0.12, 1.0));
        let (gold, soft) = (Color::new(1.0, 0.85, 0.3, 1.0), Color::new(0.8, 0.85, 1.0, 1.0));
        draw_rectangle(0.0, 0.0, SCREEN_W, SCREEN_H, Color::new(0.02, 0.01, 0.06, 0.72));
        draw_text_px_centered("HALL OF FAME", cx, 84.0, 6.0, gold, sh);
        crate::run::draw_medal_help(396.0, clock);
        // test runs have none, and go in as bronze
        let medal = self.run.medal().unwrap_or(Medal::Bronze);
        for side in [-1.0, 1.0] {
            medal.draw(cx + side * 190.0, 106.0, 17.0);
        }
        let (yes, no) = match &self.step {
            Step::Missing(levels) => {
                draw_text_px_centered("ALMOST THERE", cx, 170.0, 4.0, WHITE, sh);
                draw_text_px_centered(&format!("TO GET IN, ALSO FINISH {}", level_list(levels)), cx, 224.0, 2.0, medal.color(), sh);
                draw_text_px_centered("THE HALL NEEDS A FINISHED RUN OF EVERY LEVEL ON THIS DEVICE, WITH NO STAGES SKIPPED.", cx, 262.0, 1.0, soft, None);
                draw_text_px_centered("YOUR BEST RUN OF EACH LEVEL IS KEPT. THEN FINISH THE LAST LEVEL AGAIN TO PUBLISH.", cx, 276.0, 1.0, soft, None);
                ("OK", "")
            }
            Step::Name(k) => {
                let col = player_color(*k);
                let who = if self.names.len() > 1 { format!("PLAYER {}, TYPE YOUR NAME", k + 1) } else { "TYPE YOUR NAME TO JOIN EVERYONE WHO MADE IT TO THE END".into() };
                draw_text_px_centered(&who, cx, 168.0, 2.0, WHITE, sh);
                if touch {
                    draw_text_px_centered("TAP THE NAME TO CHANGE IT", cx, 186.0, 1.0, soft, None);
                }
                draw_rectangle(cx - 180.0, 200.0, 360.0, 44.0, Color::new(0.06, 0.05, 0.14, 0.95));
                draw_rectangle_lines(cx - 180.0, 200.0, 360.0, 44.0, 2.0, col);
                let name = &self.names[*k];
                let cursor = ((clock * 3.0) as i32) % 2 == 0 && name.len() < crate::scores::MAX_NAME;
                draw_text_px_centered(&format!("{name}{}", if cursor { "_" } else { "" }), cx, 208.0, 5.0, WHITE, None);
                let [a, b] = if self.joined {
                    let points: i32 = self.entry.scores.iter().map(|s| s.1).sum();
                    let best = format!("YOUR BEST RUN OF EACH LEVEL GOES IN: {points} POINTS");
                    draw_text_px_centered(&best, cx, 152.0, 1.0, medal.color(), None);
                    ["YOUR NAME, RESULTS AND THE RECORDINGS OF THOSE LEVELS WILL BE PUBLIC ON THE WEBSITE.", "THE RECORDING IS WHAT YOU PRESSED, NOT YOUR SCREEN OR SOUND."]
                } else {
                    ["YOUR NAME, RESULTS AND THE RECORDING OF THIS RUN WILL BE PUBLIC ON THE WEBSITE.", "THE RECORDING IS WHAT YOU PRESSED, NOT YOUR SCREEN OR SOUND."]
                };
                draw_text_px_centered(a, cx, 268.0, 1.0, soft, None);
                draw_text_px_centered(b, cx, 282.0, 1.0, soft, None);
                ("PUBLISH", "NO THANKS")
            }
            Step::Sending(_) => {
                let dots = ".".repeat(1 + (clock * 3.0) as usize % 3);
                draw_text_px_centered(&format!("SENDING YOUR RUN{dots}"), cx, 210.0, 3.0, WHITE, sh);
                return;
            }
            Step::Placed(_) => {
                draw_text_px_centered(&format!("YOU ARE IN, WITH {}!", medal.name()), cx, 176.0, 5.0, medal.color(), sh);
                if self.run.legendary() {
                    draw_text_px_centered("AND THE LEGENDARY BADGE", cx, 210.0, 2.0, crate::run::LEGENDARY, sh);
                }
                draw_text_px_centered("ADD YOUR COUNTRY, A SOCIAL NAME OR A VIDEO,", cx, 236.0, 2.0, WHITE, sh);
                draw_text_px_centered("AND SHARE THE LINK TO YOUR RUN, ON YOUR PAGE.", cx, 258.0, 2.0, WHITE, sh);
                ("OPEN MY PAGE", "DONE")
            }
            Step::Failed(why) => {
                draw_text_px_centered("THAT DIDN'T WORK", cx, 180.0, 4.0, Color::new(1.0, 0.45, 0.4, 1.0), sh);
                draw_text_px_centered(why, cx, 236.0, 2.0, WHITE, sh);
                ("TRY AGAIN", "DONE")
            }
        };
        if touch {
            for (mut pad, (label, c)) in pads().into_iter().zip([(yes, GALLIUM[0]), (no, soft)]).filter(|(_, (label, _))| !label.is_empty()) {
                pad.label = label.into();
                pad.draw(c);
            }
        } else {
            let keys = if no.is_empty() { format!("ENTER: {yes}") } else { format!("ENTER: {yes}      ESC: {no}") };
            draw_text_px_centered(&keys, cx, 330.0, 2.0, Color::new(1.0, 1.0, 0.6, 1.0), sh);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers() {
        assert_eq!(read_answer(201, r#"{"id":"a","key":"b"}"#), Ok(Placed { id: "a".into(), key: "b".into() }));
        assert_eq!(read_answer(409, r#"{"error":"in already"}"#), Err("IN ALREADY".into()));
        assert_eq!(read_answer(502, "<html>"), Err("THE HALL ANSWERED 502".into()));
        assert_eq!(level_list(&[1]), "LEVEL 2");
        assert_eq!(level_list(&[0, 1, 3]), "LEVELS 1, 2 AND 4");
        assert_eq!(escape("A B&C"), "A%20B%26C");
    }
}
