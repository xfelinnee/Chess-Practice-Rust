//! A game in progress or on record: the move list and every position in it.

use crate::board::*;
use crate::openings;

#[derive(Clone)]
pub struct Game {
    /// positions[i] is the board before moves[i]; one longer than `moves`.
    pub positions: Vec<Position>,
    pub moves: Vec<Move>,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Outcome {
    Win(u8, &'static str),
    Draw(&'static str),
}

impl Default for Game {
    fn default() -> Self {
        Game::from(Position::start())
    }
}

impl Game {
    pub fn from(p: Position) -> Game {
        Game { positions: vec![p], moves: Vec::new() }
    }
    pub fn from_uci(moves: &str) -> Option<Game> {
        let mut g = Game::default();
        for u in moves.split_whitespace() {
            let m = g.now().parse_uci(u)?;
            g.push(m);
        }
        Some(g)
    }
    pub fn uci(&self) -> String {
        self.moves.iter().map(|m| m.uci()).collect::<Vec<_>>().join(" ")
    }
    pub fn now(&self) -> &Position {
        self.positions.last().unwrap()
    }
    pub fn len(&self) -> usize {
        self.moves.len()
    }
    pub fn is_empty(&self) -> bool {
        self.moves.is_empty()
    }
    pub fn push(&mut self, m: Move) {
        let p = self.now().make(m);
        self.positions.push(p);
        self.moves.push(m);
    }
    /// Rewind so that only the first `n` moves remain.
    pub fn truncate(&mut self, n: usize) {
        self.moves.truncate(n);
        self.positions.truncate(n + 1);
    }
    /// Keys of the positions before `ply`, for repetition detection.
    pub fn keys_before(&self, ply: usize) -> Vec<u64> {
        self.positions[..ply].iter().map(|p| p.key).collect()
    }
    pub fn san(&self, i: usize) -> String {
        self.positions[i].san(self.moves[i])
    }
    pub fn outcome(&self) -> Option<Outcome> {
        let p = self.now();
        match p.status() {
            Status::Checkmate => return Some(Outcome::Win(p.stm ^ 1, "checkmate")),
            Status::Stalemate => return Some(Outcome::Draw("stalemate")),
            Status::InsufficientMaterial => return Some(Outcome::Draw("not enough material to win")),
            Status::FiftyMoves => return Some(Outcome::Draw("the fifty-move rule")),
            Status::Ongoing => {}
        }
        (self.positions.iter().filter(|q| q.key == p.key).count() >= 3).then_some(Outcome::Draw("repetition"))
    }
    /// The most specific opening name reached so far.
    pub fn opening(&self, upto: usize) -> Option<&'static str> {
        self.positions[..=upto.min(self.len())].iter().rev().find_map(openings::name)
    }
    pub fn pgn(&self, white: &str, black: &str, date: &str, result: &str) -> String {
        let mut s = format!(
            "[Event \"Practice game\"]\n[Site \"Chess Practice\"]\n[Date \"{date}\"]\n[Round \"-\"]\n[White \"{white}\"]\n[Black \"{black}\"]\n[Result \"{result}\"]\n\n"
        );
        for i in 0..self.len() {
            if i % 2 == 0 {
                s += &format!("{}. ", i / 2 + 1);
            }
            s += &self.san(i);
            s.push(' ');
        }
        s + result + "\n"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repetition_rewind_and_round_trip() {
        let mut g = Game::from_uci("g1f3 g8f6 f3g1 f6g8 g1f3 g8f6 f3g1").unwrap();
        assert_eq!(g.outcome(), None);
        g.push(g.now().parse_uci("f6g8").unwrap());
        assert_eq!(g.outcome(), Some(Outcome::Draw("repetition")));
        g.truncate(1);
        assert_eq!((g.len(), g.positions.len(), g.outcome()), (1, 2, None));
        assert_eq!(Game::from_uci(&g.uci()).unwrap().now().key, g.now().key);
    }

    #[test]
    fn mate_and_pgn() {
        let g = Game::from_uci("f2f3 e7e5 g2g4 d8h4").unwrap();
        assert_eq!(g.outcome(), Some(Outcome::Win(BLACK, "checkmate")));
        assert!(g.pgn("A", "B", "2026.01.01", "0-1").contains("1. f3 e5 2. g4 Qh4# 0-1"));
    }
}
