//! The seven opponents.
//!
//! Weak bots are not just "engine with random moves": most of the time they
//! play sensible shallow chess, and some of the time they *slip* - they stop
//! looking at the opponent's replies, which is how people actually hang
//! pieces and walk into mates. Strong bots play straight engine chess with a
//! fixed node budget, so their strength doesn't depend on the computer.

use crate::board::*;
use crate::eval::evaluate;
use crate::openings;
use crate::search::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// Search depth when paying attention (weak bots).
    pub depth: i32,
    /// Chance per move of not looking at the opponent's replies.
    pub slip: f64,
    /// While slipping, still notice that the moved piece itself can be taken.
    pub careful: bool,
    /// Random spread, in centipawns, added to every move's score.
    pub sigma: f64,
    /// Node budget; when non-zero the fields above are ignored.
    pub nodes: u64,
    pub eval_noise: i32,
    pub book_plies: usize,
}

pub struct Bot {
    pub elo: u32,
    pub name: &'static str,
    pub blurb: &'static str,
    pub params: Params,
}

const WEAK: Params =
    Params { depth: 1, slip: 0.0, careful: false, sigma: 0.0, nodes: 0, eval_noise: 0, book_plies: 0 };

pub static BOTS: [Bot; 7] = [
    Bot {
        elo: 200,
        name: "Pip",
        blurb: "Just learned the rules. Hangs pieces.",
        params: Params { depth: 1, slip: 0.73, sigma: 145.0, ..WEAK },
    },
    Bot {
        elo: 500,
        name: "Hazel",
        blurb: "Grabs what looks free, ignores your threats.",
        params: Params { depth: 1, slip: 0.45, sigma: 90.0, book_plies: 2, ..WEAK },
    },
    Bot {
        elo: 1000,
        name: "Otto",
        blurb: "Knows the basics. Drops a piece now and then.",
        params: Params { depth: 2, slip: 0.30, careful: true, sigma: 62.0, book_plies: 6, ..WEAK },
    },
    Bot {
        elo: 1500,
        name: "Mara",
        blurb: "Solid club player. You'll need real tactics.",
        params: Params { depth: 3, slip: 0.03, careful: true, sigma: 30.0, book_plies: 8, ..WEAK },
    },
    Bot {
        elo: 2000,
        name: "Viktor",
        blurb: "Expert. Punishes every loose piece.",
        params: Params { nodes: 4_500, eval_noise: 25, book_plies: 12, ..WEAK },
    },
    Bot {
        elo: 2200,
        name: "Ines",
        blurb: "Master strength. Accurate and patient.",
        params: Params { nodes: 6_000, eval_noise: 22, book_plies: 14, ..WEAK },
    },
    Bot {
        elo: 2500,
        name: "Atlas",
        blurb: "Grandmaster strength. Good luck.",
        params: Params { nodes: 12_500, eval_noise: 12, book_plies: 16, ..WEAK },
    },
];

pub fn by_elo(elo: u32) -> &'static Bot {
    BOTS.iter().min_by_key(|b| b.elo.abs_diff(elo)).unwrap()
}

fn unit(rng: &mut u64) -> f64 {
    (splitmix(rng) >> 11) as f64 / (1u64 << 53) as f64
}
fn gauss(rng: &mut u64) -> f64 {
    (-2.0 * unit(rng).max(1e-12).ln()).sqrt() * (std::f64::consts::TAU * unit(rng)).cos()
}

/// Pick a move. `past` holds the keys of earlier positions, `ply` the game length so far.
pub fn choose(
    engine: &mut Searcher,
    params: &Params,
    pos: &Position,
    past: &[u64],
    ply: usize,
    rng: &mut u64,
) -> Option<Move> {
    let moves = pos.legal_moves();
    if moves.len() <= 1 {
        return moves.first().copied();
    }
    if ply < params.book_plies {
        let book = openings::book_moves(pos);
        if !book.is_empty() {
            return Some(book[splitmix(rng) as usize % book.len()]);
        }
    }

    if params.nodes > 0 {
        engine.eval_noise = params.eval_noise;
        engine.noise_seed = splitmix(rng);
        // Scores bent by one game's noise must not leak into the next search.
        engine.clear();
        let best = engine.search(pos, past, Limits::nodes(params.nodes), 1).best();
        engine.eval_noise = 0;
        return best;
    }

    let slipping = unit(rng) < params.slip;
    let mut keys = past.to_vec();
    keys.push(pos.key);
    let mut best = (f64::MIN, moves[0]);
    for &m in moves.iter() {
        let after = pos.make(m);
        let score = if after.legal_moves().is_empty() {
            // Checkmate is easy to see when it's right there; stalemate less so.
            if after.in_check() { 3000 } else { 0 }
        } else if slipping {
            let mut s = -evaluate(&after);
            if params.careful {
                s -= worst_loss_on(&after, m.to());
            }
            s
        } else {
            let a = engine.search(&after, &keys, Limits::depth(params.depth), 1);
            if engine_was_stopped(engine) {
                return Some(best.1);
            }
            -a.lines[0].score
        };
        let s = score.clamp(-1500, 1500) as f64 + gauss(rng) * params.sigma;
        let s = if score >= 3000 { s + 400.0 } else { s };
        if s > best.0 {
            best = (s, m);
        }
    }
    Some(best.1)
}

fn engine_was_stopped(e: &Searcher) -> bool {
    e.stop.load(std::sync::atomic::Ordering::Relaxed)
}

/// Rough material lost if the opponent simply captures on `s`.
fn worst_loss_on(after: &Position, s: u8) -> i32 {
    const V: [i32; 8] = [100, 320, 330, 500, 950, 0, 0, 0];
    let v = V[after.type_on(s) as usize];
    let caps = after.gen(true);
    for t in [v, v - 100, v - 330, v - 500] {
        if t > 0 && caps.iter().any(|&c| c.to() == s && after.see_ge(c, t)) {
            return t;
        }
    }
    0
}
