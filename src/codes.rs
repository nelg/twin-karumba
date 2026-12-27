//! The level codes. In the released game every device has its own, so a code only works where
//! it was earned. They come from a random number that's saved at the first start: phones and
//! browsers don't tell a game which device it's on, so a saved number does that job.
//!
//! That's only when the game is compiled with `TK_RANDOM_CODES=1` in the environment, as the
//! GitHub builds are. Any other build has the codes in `FIXED`, which are handy for testing.

use crate::replay::hash;

const FILE: &str = "level-codes.txt";

/// Was the game compiled with random codes?
const RANDOM: bool = option_env!("TK_RANDOM_CODES").is_some();

/// The codes of a test build, from level 2.
const FIXED: [&str; crate::game::LEVELS - 1] = ["4721", "8352", "6194", "3057"];

pub struct Codes(Vec<String>);

impl Codes {
    /// This device's codes, for a game with `levels` levels.
    pub fn load(levels: usize) -> Codes {
        if !RANDOM {
            return Codes(FIXED.map(String::from).to_vec());
        }
        let saved = crate::platform::read_save(FILE).and_then(|s| s.trim().parse().ok());
        Codes::from_seed(saved.unwrap_or_else(new_seed), levels)
    }

    fn from_seed(seed: u64, levels: usize) -> Codes {
        let mut codes: Vec<String> = Vec::new();
        for level in 2..=levels as u64 {
            // no two levels with the same code: then try the next number
            let code = (0u64..).map(|k| make(seed, level, k)).find(|c| !codes.contains(c));
            codes.extend(code);
        }
        Codes(codes)
    }

    /// The code that starts at `level` (2 is the first with one).
    pub fn of(&self, level: usize) -> Option<&str> {
        self.0.get(level.checked_sub(2)?).map(|c| c.as_str())
    }

    /// The level a typed code starts at.
    pub fn level(&self, code: &str) -> Option<usize> {
        self.0.iter().position(|c| c == code).map(|i| i + 2)
    }
}

fn make(seed: u64, level: u64, k: u64) -> String {
    let bytes: Vec<u8> = [seed, level, k].iter().flat_map(|n| n.to_le_bytes()).collect();
    let h = hash(&bytes);
    format!("{:04}", (h ^ h >> 16) % 10_000)
}

/// Makes this device's number and saves it. (Not from macroquad's random numbers: recordings
/// depend on those.)
fn new_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    // Rust note: the standard hash maps start from random numbers of the system. In the
    // browser they don't, and the clock has to do
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(macroquad::miniquad::date::now().to_bits());
    let seed = h.finish();
    crate::platform::write_save(FILE, &seed.to_string());
    seed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A build from GitHub that lost the flag would give everyone the same codes.
    #[test]
    fn github_builds_have_random_codes() {
        if std::env::var("GITHUB_ACTIONS").is_ok() {
            assert!(RANDOM, "compile with TK_RANDOM_CODES=1");
        }
    }

    #[test]
    fn every_device_has_its_own() {
        let mut seen = std::collections::HashSet::new();
        for seed in 0..500 {
            let codes = Codes::from_seed(seed, 5);
            for level in 2..=5 {
                let code = codes.of(level).unwrap();
                assert!(code.len() == 4 && code.bytes().all(|b| b.is_ascii_digit()), "{code}");
                assert_eq!(codes.level(code), Some(level));
            }
            assert_eq!((codes.of(1), codes.of(6)), (None, None));
            seen.insert(codes.0.concat());
        }
        assert_eq!(seen.len(), 500);
        // the same device keeps them, also when the game gets more levels
        assert_eq!(Codes::from_seed(7, 5).0, Codes::from_seed(7, 8).0[..4]);
    }
}
