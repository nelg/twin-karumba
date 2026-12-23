//! The best finished run of each level, kept on disk with its recording.
//!
//! Players who use level codes finish the game over several evenings. When they get to the
//! end, their best run of each level is joined into one recording of the whole game for the
//! hall of fame.
//!
//! One save file per level, `level3.run`: a line of numbers, then the recording as base64
//! (in the browser a save file has to be text).

use crate::level::Level;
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
    pub earned: u32,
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
        format!("{a} {b} {} {} {} {} {}\n{}\n", self.two as u8, self.deaths, self.left, self.secs, self.earned, STANDARD.encode(&self.file))
    }

    /// None if it's damaged. `fits` says if it still plays on this version of the game.
    fn parse(text: &str) -> Option<Piece> {
        let mut lines = text.lines();
        let n: Vec<f32> = lines.next()?.split(' ').map_while(|x| x.parse().ok()).collect();
        // (whole numbers this small are exact in an f32)
        let [a, b, two, deaths, left, secs, earned] = n[..] else { return None };
        let file = STANDARD.decode(lines.next()?).ok()?;
        Some(Piece { points: [a as i32, b as i32], two: two != 0.0, deaths: deaths as u32, earned: earned as u32, left: left as u32, secs, file })
    }
}

/// The kept run of a level (0-based), if there is one that still plays.
fn load(level: usize, levels: &[Level]) -> Option<Piece> {
    let piece = Piece::parse(&crate::platform::read_save(&name(level))?)?;
    (replay::Playback::check(&piece.file, levels) == Ok(vec![level])).then_some(piece)
}

fn name(level: usize) -> String {
    format!("level{}.run", level + 1)
}

/// Keeps a finished level (0-based), if it's the best so far.
pub fn keep(level: usize, piece: &Piece, levels: &[Level]) {
    if load(level, levels).is_none_or(|old| piece.total() > old.total()) {
        crate::platform::write_save(&name(level), &piece.text());
    }
}

/// The best run of every level, or the (0-based) levels that have none.
pub fn whole_game(levels: &[Level]) -> Result<Vec<Piece>, Vec<usize>> {
    let all: Vec<Option<Piece>> = (0..levels.len()).map(|l| load(l, levels)).collect();
    let missing: Vec<usize> = (0..all.len()).filter(|&l| all[l].is_none()).collect();
    if missing.is_empty() { Ok(all.into_iter().flatten().collect()) } else { Err(missing) }
}

/// All the levels as one run, and its recording.
pub fn join(pieces: &[Piece], touch: bool) -> Option<(Run, Vec<u8>)> {
    let mut run = Run { code: true, touch, ..Default::default() };
    let mut points = [0, 0];
    for p in pieces {
        points = [points[0] + p.points[0], points[1] + p.points[1]];
        run.deaths += p.deaths;
        run.earned += p.earned;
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

    fn piece(level: usize, points: i32, levels: &[Level]) -> Piece {
        let mut rec = replay::Recorder::default();
        let start = |level: usize, carry| replay::Start { level, map: levels[level].hash, two: false, hiscore: 0, carry, seed: 7 + level as u64 };
        rec.start(&start(0, None), true);
        rec.start(&start(level, Some(crate::game::Carry { scores: [5, 6], lives: Some([2, 3]) })), false);
        Piece { points: [points, 0], two: false, deaths: 1, earned: 3, left: 2, secs: 61.25, file: rec.level_file() }
    }

    #[test]
    fn levels_join_into_a_whole_game() {
        let mut levels: Vec<Level> = [1, 2].map(|n| Level::parse(&crate::assets::read_text(&format!("levels/level{n}.txt")))).into();
        let p = piece(1, 4500, &levels);
        assert_eq!(Piece::parse(&p.text()), Some(p));
        assert_eq!(Piece::parse("12 what"), None);

        let (run, file) = join(&[piece(0, 100, &levels), piece(1, 50, &levels)], true).unwrap();
        assert_eq!((run.scores, run.deaths, run.earned, run.left, run.secs), (vec![(0, 150)], 2, 6, 4, 122.5));
        assert_eq!(replay::Playback::check(&file, &levels), Ok(vec![0, 1]));
        levels[1].hash += 1;
        assert!(replay::Playback::check(&file, &levels).unwrap_err().starts_with("LEVEL 2 HAS CHANGED"));
    }
}
