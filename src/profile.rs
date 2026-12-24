//! Everything remembered between sessions, kept in one small JSON file.

use crate::coach::Grade;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct SavedGame {
    /// Seconds since 1970, UTC.
    pub when: u64,
    pub bot_elo: u32,
    /// 0 white, 1 black.
    pub player: u8,
    pub coached: bool,
    /// "1-0", "0-1", "1/2-1/2" or "*" for a game still in progress.
    pub result: String,
    pub reason: String,
    pub moves: String,
    #[serde(default)]
    pub opening: String,
    /// Accuracy (white, black) once the game has been reviewed.
    #[serde(default)]
    pub accuracy: Option<(f64, f64)>,
}

/// How well one line of an opening is known.
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LineStat {
    pub learned: bool,
    /// Practice games in a row without a slip or a hint.
    pub streak: u8,
}

/// A position from one of the player's own games where they went wrong.
#[derive(Clone, Serialize, Deserialize)]
pub struct Lesson {
    pub fen: String,
    pub played: String,
    pub best: String,
    pub grade: Grade,
    /// Consecutive correct answers; retired at 2.
    #[serde(default)]
    pub solved: u8,
}

#[derive(Copy, Clone, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum StepIn {
    /// Mistakes, missed chances and blunders.
    Mistakes,
    Blunders,
    Never,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub sound: bool,
    pub board: usize,
    pub coordinates: bool,
    pub show_legal: bool,
    pub eval_bar: bool,
    pub step_in: StepIn,
    pub warn_threats: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            sound: true,
            board: 0,
            coordinates: true,
            show_legal: true,
            eval_bar: true,
            step_in: StepIn::Mistakes,
            warn_threats: true,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub settings: Settings,
    pub last_bot: u32,
    pub rating: f64,
    pub rated_games: u32,
    pub puzzle_rating: f64,
    pub puzzles_tried: u32,
    pub puzzles_solved: u32,
    pub streak: u32,
    pub best_streak: u32,
    /// Best Puzzle Rush score for 3 minutes, 5 minutes, survival.
    pub rush_best: [u32; 3],
    pub puzzle_history: Vec<f32>,
    pub recent_puzzles: Vec<u32>,
    /// (tried, solved) per theme bit.
    pub theme_stats: Vec<(u32, u32)>,
    /// Newest last.
    pub games: Vec<SavedGame>,
    pub lessons: Vec<Lesson>,
    pub unfinished: Option<SavedGame>,
    /// By "opening/line".
    pub openings: BTreeMap<String, LineStat>,
}
impl Default for Profile {
    fn default() -> Self {
        Profile {
            settings: Settings::default(),
            last_bot: 500,
            rating: 800.0,
            rated_games: 0,
            puzzle_rating: 800.0,
            puzzles_tried: 0,
            puzzles_solved: 0,
            streak: 0,
            best_streak: 0,
            rush_best: [0; 3],
            puzzle_history: Vec::new(),
            recent_puzzles: Vec::new(),
            theme_stats: Vec::new(),
            games: Vec::new(),
            lessons: Vec::new(),
            unfinished: None,
            openings: BTreeMap::new(),
        }
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Calendar date (UTC) from a timestamp: civil-from-days, H. Hinnant.
pub fn date(secs: u64) -> (i64, u32, u32) {
    let z = (secs / 86400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

fn expected(a: f64, b: f64) -> f64 {
    1.0 / (1.0 + 10f64.powf((b - a) / 400.0))
}

impl Profile {
    fn path() -> PathBuf {
        if let Ok(dir) = std::env::var("CHESS_PRACTICE_DATA") {
            return PathBuf::from(dir).join("profile.json");
        }
        let base = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| ".".into());
        base.join("ChessPractice").join("profile.json")
    }

    pub fn load() -> Profile {
        let path = Profile::path();
        let Ok(text) = std::fs::read_to_string(&path) else { return Profile::default() };
        serde_json::from_str(&text).unwrap_or_else(|_| {
            // Never overwrite something we couldn't read: set it aside instead.
            let _ = std::fs::rename(&path, path.with_extension(format!("unreadable-{}.json", now())));
            Profile::default()
        })
    }

    pub fn save(&self) {
        let path = Profile::path();
        let Ok(text) = serde_json::to_string(self) else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Write aside, then swap in, so a crash can't leave half a file.
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    /// Update the playing rating after a rated game; returns the change.
    pub fn rate_game(&mut self, bot: u32, score: f64) -> f64 {
        let k = if self.rated_games < 10 { 80.0 } else { 32.0 };
        let d = k * (score - expected(self.rating, bot as f64));
        self.rating = (self.rating + d).clamp(100.0, 3000.0);
        self.rated_games += 1;
        d
    }

    /// Update the puzzle rating after a rated puzzle; returns the change.
    pub fn rate_puzzle(&mut self, puzzle: u16, themes: u32, solved: bool) -> f64 {
        let k = if self.puzzles_tried < 20 { 60.0 } else { 20.0 };
        let d = k * (solved as u8 as f64 - expected(self.puzzle_rating, puzzle as f64));
        self.puzzle_rating = (self.puzzle_rating + d).clamp(200.0, 3200.0);
        self.puzzle_history.push(self.puzzle_rating as f32);
        if self.puzzle_history.len() > 500 {
            self.puzzle_history.remove(0);
        }
        self.count_puzzle(themes, solved);
        d
    }

    pub fn count_puzzle(&mut self, themes: u32, solved: bool) {
        self.puzzles_tried += 1;
        self.puzzles_solved += solved as u32;
        self.streak = if solved { self.streak + 1 } else { 0 };
        self.best_streak = self.best_streak.max(self.streak);
        self.theme_stats.resize(32, (0, 0));
        for (i, t) in self.theme_stats.iter_mut().enumerate() {
            if themes & 1 << i != 0 {
                t.0 += 1;
                t.1 += solved as u32;
            }
        }
    }

    pub fn remember_puzzle(&mut self, index: usize) {
        self.recent_puzzles.push(index as u32);
        if self.recent_puzzles.len() > 1500 {
            self.recent_puzzles.remove(0);
        }
    }

    /// Keep a mistake for later practice (once per position).
    pub fn add_lesson(&mut self, l: Lesson) {
        if let Some(old) = self.lessons.iter_mut().find(|o| o.fen == l.fen) {
            old.solved = 0;
            return;
        }
        self.lessons.push(l);
        if self.lessons.len() > 300 {
            self.lessons.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date(0), (1970, 1, 1));
        assert_eq!(date(951_782_400), (2000, 2, 29));
        assert_eq!(date(1_798_070_400), (2026, 12, 24));
    }

    #[test]
    fn ratings_move_the_right_way() {
        let mut p = Profile::default();
        assert!(p.rate_game(1500, 1.0) > 70.0);
        let r = p.rating;
        assert!(p.rate_game(200, 0.0) < 0.0 && p.rating < r);
        assert!(p.rate_puzzle(1500, 0b101, true) > 0.0);
        assert_eq!((p.streak, p.theme_stats[0], p.theme_stats[1], p.theme_stats[2]), (1, (1, 1), (0, 0), (1, 1)));
        p.rate_puzzle(1500, 1, false);
        assert_eq!((p.streak, p.best_streak), (0, 1));
    }

    #[test]
    fn old_files_still_load() {
        let p: Profile = serde_json::from_str(r#"{"rating": 1234.0, "settings": {"sound": false}}"#).unwrap();
        assert!(p.rating == 1234.0 && !p.settings.sound && p.settings.eval_bar);
    }
}
