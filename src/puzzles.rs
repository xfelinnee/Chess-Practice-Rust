//! Puzzle pack: a compact binary file built into the program.
//!
//! Layout (little endian):
//!   "CPZ1", u32 count, count x u32 record offsets, then records sorted by rating.
//! Record: u16 rating, u32 theme bits, u64 occupancy, nibble per piece,
//!   u8 flags (stm | castling << 1), u8 ep square, u8 move count, u16 per move,
//!   u32 Lichess id (base 62 packed).

use crate::board::*;

static PACK: &[u8] = include_bytes!("../assets/puzzles.bin");

/// Themes offered in the app, in bit order. (Lichess tag, label, explanation)
pub const THEMES: &[(&str, &str, &str)] = &[
    ("mateIn1", "Mate in 1", "Deliver checkmate in one move."),
    ("mateIn2", "Mate in 2", "Force checkmate in two moves."),
    ("mateIn3", "Mate in 3", "Force checkmate in three moves."),
    ("mateIn4", "Mate in 4+", "Force checkmate in four or more moves."),
    ("fork", "Fork", "One piece attacks two targets at once."),
    ("pin", "Pin", "A piece can't move without exposing something more valuable behind it."),
    ("skewer", "Skewer", "A valuable piece must move and exposes the one behind it."),
    ("discoveredAttack", "Discovered attack", "Move one piece out of the way to unleash another."),
    ("hangingPiece", "Hanging piece", "Something is undefended or not defended enough."),
    ("trappedPiece", "Trapped piece", "A piece has no safe squares left."),
    ("deflection", "Deflection", "Drag a defender away from its job."),
    ("attraction", "Attraction", "Lure a piece onto a bad square."),
    ("sacrifice", "Sacrifice", "Give up material to get something bigger back."),
    ("backRankMate", "Back rank mate", "The king is stuck behind its own pawns."),
    ("doubleCheck", "Double check", "Check from two pieces at once: the king must move."),
    ("intermezzo", "In-between move", "Play a surprise move before the expected recapture."),
    ("quietMove", "Quiet move", "The key move is neither a check nor a capture."),
    ("defensiveMove", "Defensive move", "Find the move that holds everything together."),
    ("advancedPawn", "Advanced pawn", "A pawn close to promotion decides the game."),
    ("promotion", "Promotion", "Get a pawn to the last rank."),
    ("kingsideAttack", "Kingside attack", "Attack a king that castled short."),
    ("opening", "Opening", "Tactics from the first phase of the game."),
    ("middlegame", "Middlegame", "Tactics with most of the pieces on the board."),
    ("endgame", "Endgame", "Technique with few pieces left."),
];

pub fn theme_bit(tag: &str) -> Option<u32> {
    let tag = if tag == "mateIn5" { "mateIn4" } else { tag };
    THEMES.iter().position(|t| t.0 == tag).map(|i| 1 << i)
}

#[derive(Clone, Debug)]
pub struct Puzzle {
    pub index: usize,
    pub id: String,
    pub rating: u16,
    pub themes: u32,
    /// Position *before* the opponent's setup move.
    pub start: Position,
    /// moves[0] is the opponent's setup move, then solver and opponent alternate.
    pub moves: Vec<Move>,
}

fn u16_at(i: usize) -> u16 {
    u16::from_le_bytes(PACK[i..i + 2].try_into().unwrap())
}
fn u32_at(i: usize) -> u32 {
    u32::from_le_bytes(PACK[i..i + 4].try_into().unwrap())
}
fn offset(i: usize) -> usize {
    u32_at(8 + i * 4) as usize
}

pub fn count() -> usize {
    u32_at(4) as usize
}
pub fn rating(i: usize) -> u16 {
    u16_at(offset(i))
}
fn themes(i: usize) -> u32 {
    u32_at(offset(i) + 2)
}

const B62: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
pub fn pack_id(id: &str) -> Option<u32> {
    // 5 base-62 digits fit in 30 bits.
    if id.len() != 5 {
        return None;
    }
    id.bytes().try_fold(0u32, |a, c| Some(a * 62 + B62.iter().position(|&b| b == c)? as u32))
}
fn unpack_id(mut n: u32) -> String {
    let mut out = [0u8; 5];
    for c in out.iter_mut().rev() {
        *c = B62[(n % 62) as usize];
        n /= 62;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Serialise one puzzle (used by the import tool).
pub fn encode(rating: u16, themes: u32, start: &Position, moves: &[Move], id: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(48);
    out.extend(rating.to_le_bytes());
    out.extend(themes.to_le_bytes());
    out.extend(start.occ().to_le_bytes());
    let nib: Vec<u8> = Bits(start.occ())
        .map(|s| {
            let (c, pt) = start.piece_on(s).unwrap();
            c << 3 | pt
        })
        .collect();
    for pair in nib.chunks(2) {
        out.push(pair[0] | pair.get(1).copied().unwrap_or(0) << 4);
    }
    out.push(start.stm | start.castling << 1);
    out.push(start.ep);
    out.push(moves.len() as u8);
    for m in moves {
        out.extend(m.0.to_le_bytes());
    }
    out.extend(id.to_le_bytes());
    out
}

pub fn load(index: usize) -> Puzzle {
    let mut at = offset(index);
    let rating = u16_at(at);
    let themes = u32_at(at + 2);
    let occ = u64::from_le_bytes(PACK[at + 6..at + 14].try_into().unwrap());
    at += 14;
    let mut board = [None; 64];
    for (i, s) in Bits(occ).enumerate() {
        let n = PACK[at + i / 2] >> (4 * (i % 2)) & 15;
        board[s as usize] = Some((n >> 3, n & 7));
    }
    at += (occ.count_ones() as usize).div_ceil(2);
    let (flags, ep, n) = (PACK[at], PACK[at + 1], PACK[at + 2] as usize);
    at += 3;
    let moves = (0..n).map(|i| Move(u16_at(at + 2 * i))).collect();
    let id = unpack_id(u32_at(at + 2 * n));

    // Going through FEN keeps a single, well-tested way to build positions.
    let mut fen = String::new();
    for r in (0..8).rev() {
        for f in 0..8 {
            match board[sq(f, r) as usize] {
                None => fen.push('1'),
                Some((c, pt)) => {
                    let ch = b"pnbrqk"[pt as usize] as char;
                    fen.push(if c == WHITE { ch.to_ascii_uppercase() } else { ch });
                }
            }
        }
        if r > 0 {
            fen.push('/');
        }
    }
    let castling: String =
        "KQkq".chars().enumerate().filter(|(i, _)| flags >> 1 & 1 << i != 0).map(|(_, c)| c).collect();
    fen += &format!(
        " {} {} {}",
        if flags & 1 == 0 { 'w' } else { 'b' },
        if castling.is_empty() { "-".into() } else { castling },
        if ep == NO_SQ { "-".into() } else { sq_name(ep) },
    );
    let start = Position::from_fen(&fen).expect("puzzle pack position");
    Puzzle { index, id, rating, themes, start, moves }
}

fn lower_bound(r: u16) -> usize {
    let (mut lo, mut hi) = (0, count());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if rating(mid) < r {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Random puzzle near `target`, matching any of `theme_mask` (0 = anything),
/// avoiding `recent`. Widens the rating window until something fits.
pub fn pick(target: u16, theme_mask: u32, recent: &[u32], rng: &mut u64) -> Option<Puzzle> {
    let mut spread = 60u16;
    loop {
        let lo = lower_bound(target.saturating_sub(spread));
        let hi = lower_bound(target.saturating_add(spread));
        if hi > lo {
            let n = hi - lo;
            let first = splitmix(rng) as usize % n;
            // Walk from a random spot; good enough mixing and needs no index.
            for k in 0..n {
                let i = lo + (first + k) % n;
                if (theme_mask == 0 || themes(i) & theme_mask != 0) && !recent.contains(&(i as u32)) {
                    return Some(load(i));
                }
            }
        }
        if spread > 3000 {
            return None;
        }
        spread *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_puzzle_is_playable() {
        assert!(count() > 10_000, "puzzle pack missing");
        let mut last = 0;
        for i in 0..count() {
            let z = load(i);
            assert!(z.rating >= last, "sorted by rating");
            last = z.rating;
            assert!(z.moves.len() >= 2 && z.moves.len() % 2 == 0, "{}", z.id);
            let mut p = z.start;
            for &m in &z.moves {
                assert!(p.legal_moves().contains(&m), "{} {m:?}", z.id);
                p = p.make(m);
            }
            if z.themes & 0b1111 != 0 {
                assert_eq!(p.status(), Status::Checkmate, "{}", z.id);
            }
        }
    }

    #[test]
    fn picks_respect_filters() {
        let mut rng = 5;
        for target in [200, 500, 1000, 1500, 2000, 2200, 2500] {
            let z = pick(target, 0, &[], &mut rng).unwrap();
            assert!((z.rating as i32 - target as i32).abs() < 260, "{target} -> {}", z.rating);
            let fork = theme_bit("fork").unwrap();
            assert!(pick(target, fork, &[], &mut rng).unwrap().themes & fork != 0);
        }
    }
}
