//! The top-10 high score table, kept in hiscores.txt as "score name" lines.

pub const MAX_NAME: usize = 10;

pub struct Table {
    pub entries: Vec<(i32, String)>, // best first, at most 10
}

impl Table {
    /// Reads the table, or makes a starter one. An old hiscore.txt (a single number)
    /// becomes an entry so nobody loses their best score.
    pub fn load(path: &std::path::Path, old: &std::path::Path) -> Table {
        let mut entries: Vec<(i32, String)> = std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let (s, n) = l.trim().split_once(' ').unwrap_or((l.trim(), ""));
                s.parse().ok().map(|s| (s, n.trim().to_string()))
            })
            .collect();
        if entries.is_empty() {
            let names = ["KARUMBA", "ROTOR", "CHINOOK", "TWIN", "HOVER", "WINCH", "CRANE", "PILOT", "FUEL", "SKY"];
            entries = names.iter().enumerate().map(|(i, n)| (10000 - i as i32 * 1000, n.to_string())).collect();
            if let Some(s) = std::fs::read_to_string(old).ok().and_then(|s| s.trim().parse::<i32>().ok()) {
                entries.push((s, "BEST".into()));
            }
        }
        let mut t = Table { entries };
        t.sort();
        t
    }

    fn sort(&mut self) {
        self.entries.sort_by(|a, b| b.0.cmp(&a.0));
        self.entries.truncate(10);
    }

    pub fn save(&self, path: &std::path::Path) {
        let text: String = self.entries.iter().map(|(s, n)| format!("{s} {n}\n")).collect();
        let _ = std::fs::write(path, text);
    }

    pub fn top(&self) -> i32 {
        self.entries.first().map(|e| e.0).unwrap_or(0)
    }

    /// True if this score would make the board.
    pub fn qualifies(&self, score: i32) -> bool {
        score > 0 && (self.entries.len() < 10 || score > self.entries.last().map(|e| e.0).unwrap_or(0))
    }

    /// Adds a score; returns its place (0 = top) if it made the board.
    pub fn insert(&mut self, score: i32, name: &str) -> Option<usize> {
        if !self.qualifies(score) {
            return None;
        }
        let name = if name.trim().is_empty() { "PILOT".to_string() } else { name.trim().to_uppercase() };
        let at = self.entries.iter().position(|e| score > e.0).unwrap_or(self.entries.len());
        self.entries.insert(at, (score, name));
        self.entries.truncate(10);
        (at < 10).then_some(at)
    }
}
