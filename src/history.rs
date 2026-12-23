//! The best finished run of each level, kept on disk with its recording.
//!
//! Players who use level codes finish the game over several evenings. When they get to the
//! end, their best run of each level is joined into one recording of the whole game for the
//! hall of fame.
//!
//! One save file per level, `level3.run`: a line of numbers, then the recording as base64
//! (in the browser a save file has to be text).

use crate::replay;
use crate::run::Run;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// One finished level.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// what each player scored in this level alone
    pub points: [i32; 2],
    pub two: bool,
    pub deaths: u32,
    pub left: u32,
    pub secs: f32,
    /// a recording of just this level
    pub file: Vec<u8>,
}

impl Piece {
    fn total(&self) -> i32 {
        self.points[0] + self.points[1]
    }

    fn text(&self) -> String {
        let [a, b] = self.points;
        format!("{a} {b} {} {} {} {}\n{}\n", self.two as u8, self.deaths, self.left, self.secs, STANDARD.encode(&self.file))
    }

    /// None if it's damaged, or from another version of the game (it can't be played any more).
    fn parse(text: &str) -> Option<Piece> {
        let mut lines = text.lines();
        let n: Vec<f32> = lines.next()?.split(' ').map_while(|x| x.parse().ok()).collect();
        // (whole numbers this small are exact in an f32)
        let [a, b, two, deaths, left, secs] = n[..] else { return None };
        let file = STANDARD.decode(lines.next()?).ok()?;
        let version = replay::Playback::open(&file).ok()?.version;
        let p = Piece { points: [a as i32, b as i32], two: two != 0.0, deaths: deaths as u32, left: left as u32, secs, file };
        (version == env!("CARGO_PKG_VERSION")).then_some(p)
    }
}

fn name(level: usize) -> String {
    format!("level{}.run", level + 1)
}

/// Keeps a finished level (0-based), if it's the best so far.
pub fn keep(level: usize, piece: &Piece) {
    let old = crate::platform::read_save(&name(level)).and_then(|t| Piece::parse(&t));
    if old.is_none_or(|old| piece.total() > old.total()) {
        crate::platform::write_save(&name(level), &piece.text());
    }
}

/// The best run of every level, or None if one is missing.
pub fn whole_game(levels: usize) -> Option<Vec<Piece>> {
    (0..levels).map(|l| Piece::parse(&crate::platform::read_save(&name(l))?)).collect()
}

/// All the levels as one run, and its recording.
pub fn join(pieces: &[Piece], touch: bool) -> Option<(Run, Vec<u8>)> {
    let mut run = Run { code: true, touch, ..Default::default() };
    let mut points = [0, 0];
    for p in pieces {
        points = [points[0] + p.points[0], points[1] + p.points[1]];
        run.deaths += p.deaths;
        run.left += p.left;
        run.secs += p.secs;
    }
    run.scores.push((0, points[0]));
    if pieces.iter().any(|p| p.two) {
        run.scores.push((1, points[1]));
    }
    let files: Vec<&[u8]> = pieces.iter().map(|p| &p.file[..]).collect();
    Some((run, replay::join(&files)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(level: usize, points: i32) -> Piece {
        let mut rec = replay::Recorder::default();
        rec.start(&replay::Start { level: 0, two: false, hiscore: 0, carry: None, seed: 1 }, true);
        rec.start(&replay::Start { level, two: false, hiscore: 0, carry: Some([5, 6]), seed: 7 + level as u64 }, false);
        Piece { points: [points, 0], two: false, deaths: 1, left: 2, secs: 61.25, file: rec.level_file() }
    }

    #[test]
    fn levels_join_into_a_whole_game() {
        let p = piece(3, 4500);
        assert_eq!(Piece::parse(&p.text()), Some(p));
        assert_eq!(Piece::parse("12 what"), None);

        let (run, file) = join(&[piece(0, 100), piece(1, 50)], true).unwrap();
        assert_eq!((run.scores, run.deaths, run.left, run.secs), (vec![(0, 150)], 2, 4, 122.5));
        let mut play = replay::Playback::open(&file).unwrap();
        for level in 0..2 {
            let start = play.next_level(5).unwrap();
            assert_eq!((start.level, start.carry, start.seed), (level, Some([5, 6]), 7 + level as u64));
            assert_eq!(play.skip_level(), Some(()));
        }
        assert!(play.next_level(5).is_none());
    }
}
