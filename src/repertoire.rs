//! Opening lessons: a handful of sharp openings, each taught as a set of
//! short lines ("they fall for it", "they do this instead").
//! The content lives in assets/openings.txt.

use crate::board::*;
use std::sync::LazyLock;

pub struct Step {
    pub mv: Move,
    pub san: String,
    /// Your move: why to play it. Their move: what they are up to.
    pub text: &'static str,
}

pub struct Line {
    pub id: &'static str,
    pub title: &'static str,
    /// 3 common, 2 sometimes, 1 rare. A judgment for beginner games, not a statistic.
    pub weight: u32,
    pub steps: Vec<Step>,
    /// First step that no earlier line has taught.
    pub fresh: usize,
    pub payoff: &'static str,
}

pub struct Opening {
    pub id: &'static str,
    pub name: &'static str,
    pub side: u8,
    /// Part of the suggested first set.
    pub starter: bool,
    /// Piece type shown next to the name.
    pub icon: u8,
    pub hook: &'static str,
    pub about: &'static str,
    pub plan: &'static str,
    pub honest: &'static str,
    pub lines: Vec<Line>,
}

impl Opening {
    /// Has some learned line already covered `line` up to and including step `i`?
    pub fn taught(&self, line: usize, i: usize, learned: impl Fn(&Line) -> bool) -> bool {
        let want = &self.lines[line].steps[..=i];
        self.lines
            .iter()
            .any(|l| l.steps.len() > i && l.steps.iter().zip(want).all(|(a, b)| a.mv == b.mv) && learned(l))
    }
}

impl Line {
    /// The position before step `i`.
    pub fn position(&self, i: usize) -> Position {
        self.steps[..i].iter().fold(Position::start(), |p, s| p.make(s.mv))
    }
    pub fn ends_in_mate(&self) -> bool {
        self.position(self.steps.len()).status() == Status::Checkmate
    }
}

/// Name a line is remembered by in the profile.
pub fn key(o: &Opening, l: &Line) -> String {
    format!("{}/{}", o.id, l.id)
}

pub static OPENINGS: LazyLock<Vec<Opening>> = LazyLock::new(|| parse(include_str!("../assets/openings.txt")));

fn parse(text: &'static str) -> Vec<Opening> {
    let mut all: Vec<Opening> = Vec::new();
    for (n, row) in text.lines().enumerate() {
        let row = row.trim();
        let bad = |why: &str| -> ! { panic!("openings.txt line {}: {why}: {row}", n + 1) };
        if row.is_empty() || row.starts_with('#') {
            continue;
        }
        if let Some(r) = row.strip_prefix("@ ") {
            let f: Vec<&str> = r.split(" | ").collect();
            let [id, name, side, hook] = f[..] else { bad("needs four fields") };
            all.push(Opening {
                id,
                name,
                side: if side.starts_with('w') { WHITE } else { BLACK },
                starter: side.contains('*'),
                icon: "PNBRQK".find(&side[side.len() - 1..]).unwrap_or_else(|| bad("bad icon")) as u8,
                hook,
                about: "",
                plan: "",
                honest: "",
                lines: Vec::new(),
            });
            continue;
        }
        let Some(o) = all.last_mut() else { bad("no opening yet") };
        if let Some(r) = row.strip_prefix("about: ") {
            o.about = r;
        } else if let Some(r) = row.strip_prefix("plan: ") {
            o.plan = r;
        } else if let Some(r) = row.strip_prefix("honest: ") {
            o.honest = r;
        } else if let Some(r) = row.strip_prefix("> ") {
            let f: Vec<&str> = r.split(" | ").collect();
            let [id, title, w] = f[..] else { bad("needs three fields") };
            let weight = w.parse().unwrap_or_else(|_| bad("bad weight"));
            o.lines.push(Line { id, title, weight, steps: Vec::new(), fresh: 0, payoff: "" });
        } else {
            let Some((l, earlier)) = o.lines.split_last_mut() else { bad("no line yet") };
            if let Some(r) = row.strip_prefix("after: ") {
                let sans: Vec<&str> = r.split(' ').collect();
                let from = earlier
                    .iter()
                    .find(|e| e.steps.len() >= sans.len() && e.steps.iter().zip(&sans).all(|(s, x)| s.san == *x))
                    .unwrap_or_else(|| bad("no earlier line goes this way"));
                l.steps = from.steps[..sans.len()].iter().map(|s| Step { mv: s.mv, san: s.san.clone(), text: s.text }).collect();
                l.fresh = l.steps.len();
            } else if let Some(r) = row.strip_prefix("= ") {
                l.payoff = r;
            } else if let Some((san, text)) = row.split_once(" :: ") {
                let p = l.position(l.steps.len());
                let mv = p.parse_san(san).unwrap_or_else(|| bad("illegal move"));
                l.steps.push(Step { mv, san: p.san(mv), text });
            } else {
                bad("not understood");
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn lessons_are_complete_and_consistent() {
        assert!(OPENINGS.len() >= 6 && OPENINGS.iter().filter(|o| o.starter).count() == 3);
        for o in OPENINGS.iter() {
            assert!(!o.about.is_empty() && !o.plan.is_empty() && !o.honest.is_empty(), "{}", o.id);
            let mut ids = HashSet::new();
            // One right answer per position, however it was reached.
            let mut answer: HashMap<u64, Move> = HashMap::new();
            for l in &o.lines {
                let name = key(o, l);
                assert!(ids.insert(l.id), "{name} appears twice");
                assert!((1..=3).contains(&l.weight) && !l.payoff.is_empty(), "{name}");
                assert!(l.fresh < l.steps.len(), "{name} teaches nothing");
                for (i, s) in l.steps.iter().enumerate() {
                    let p = l.position(i);
                    assert!(p.legal_moves().contains(&s.mv), "{name} {}", s.san);
                    if p.stm == o.side {
                        assert_eq!(*answer.entry(p.key).or_insert(s.mv), s.mv, "{name}: two answers at {}", s.san);
                    }
                }
                // Lessons finish on a move of yours, and mates are real.
                assert_eq!(l.position(l.steps.len() - 1).stm, o.side, "{name} ends on their move");
                // "Checkmate in N moves" must count right.
                if let Some(r) = l.payoff.strip_prefix("Checkmate in ") {
                    assert!(l.ends_in_mate(), "{name}");
                    let words = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "10"];
                    assert!(r.starts_with(words[l.steps.len().div_ceil(2)]), "{name}: mate on move {}", l.steps.len().div_ceil(2));
                }
            }
        }
    }

    #[test]
    fn only_taught_moves_are_asked_from_memory() {
        let o = OPENINGS.iter().find(|o| o.id == "stafford").unwrap();
        let at = |id| o.lines.iter().position(|l| l.id == id).unwrap();
        let knows = |ids: &'static [&str]| move |l: &Line| ids.contains(&l.id);
        // 5.e5 Ne4 comes from the "e5" lesson, though the "d4" line uses it too.
        assert!(!o.taught(at("d4"), 9, knows(&["main"])));
        assert!(o.taught(at("d4"), 7, knows(&["main"])));
        assert!(o.taught(at("d4"), 9, knows(&["main", "e5"])));
        assert!(!o.taught(at("d4"), 11, knows(&["main", "e5"])));
        assert!(!o.taught(0, 1, knows(&[])));
    }

    #[test]
    fn san_in_the_file_is_exact() {
        // A '#' or '+' in the text must match the board.
        for row in include_str!("../assets/openings.txt").lines() {
            if let Some((san, _)) = row.split_once(" :: ") {
                let found = OPENINGS.iter().flat_map(|o| &o.lines).flat_map(|l| &l.steps).any(|s| s.san == san);
                assert!(found || row.starts_with('#'), "{san} is written differently");
            }
        }
    }
}
