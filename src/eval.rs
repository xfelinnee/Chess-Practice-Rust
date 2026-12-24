//! Static evaluation: tapered piece-square tables plus mobility, pawn
//! structure and king safety. Scores are centipawns for the side to move.

use crate::board::*;
use std::sync::LazyLock;

/// Middlegame / endgame pair.
#[derive(Copy, Clone, Default)]
struct S(i32, i32);
impl std::ops::AddAssign for S {
    #[inline(always)]
    fn add_assign(&mut self, o: S) {
        self.0 += o.0;
        self.1 += o.1;
    }
}
impl S {
    #[inline(always)]
    fn times(self, n: i32) -> S {
        S(self.0 * n, self.1 * n)
    }
}

const MG_VALUE: [i32; 6] = [82, 337, 365, 477, 1025, 0];
const EG_VALUE: [i32; 6] = [94, 281, 297, 512, 936, 0];

// The public-domain "PeSTO" tables, written from White's side with a8 first.
#[rustfmt::skip]
const MG: [[i32; 64]; 6] = [
    [0,0,0,0,0,0,0,0, 98,134,61,95,68,126,34,-11, -6,7,26,31,65,56,25,-20, -14,13,6,21,23,12,17,-23,
     -27,-2,-5,12,17,6,10,-25, -26,-4,-4,-10,3,3,33,-12, -35,-1,-20,-23,-15,24,38,-22, 0,0,0,0,0,0,0,0],
    [-167,-89,-34,-49,61,-97,-15,-107, -73,-41,72,36,23,62,7,-17, -47,60,37,65,84,129,73,44, -9,17,19,53,37,69,18,22,
     -13,4,16,13,28,19,21,-8, -23,-9,12,10,19,17,25,-16, -29,-53,-12,-3,-1,18,-14,-19, -105,-21,-58,-33,-17,-28,-19,-23],
    [-29,4,-82,-37,-25,-42,7,-8, -26,16,-18,-13,30,59,18,-47, -16,37,43,40,35,50,37,-2, -4,5,19,50,37,37,7,-2,
     -6,13,13,26,34,12,10,4, 0,15,15,15,14,27,18,10, 4,15,16,0,7,21,33,1, -33,-3,-14,-21,-13,-12,-39,-21],
    [32,42,32,51,63,9,31,43, 27,32,58,62,80,67,26,44, -5,19,26,36,17,45,61,16, -24,-11,7,26,24,35,-8,-20,
     -36,-26,-12,-1,9,-7,6,-23, -45,-25,-16,-17,3,0,-5,-33, -44,-16,-20,-9,-1,11,-6,-71, -19,-13,1,17,16,7,-37,-26],
    [-28,0,29,12,59,44,43,45, -24,-39,-5,1,-16,57,28,54, -13,-17,7,8,29,56,47,57, -27,-27,-16,-16,-1,17,-2,1,
     -9,-26,-9,-10,-2,-4,3,-3, -14,2,-11,-2,-5,2,14,5, -35,-8,11,2,8,15,-3,1, -1,-18,-9,10,-15,-25,-31,-50],
    [-65,23,16,-15,-56,-34,2,13, 29,-1,-20,-7,-8,-4,-38,-29, -9,24,2,-16,-20,6,22,-22, -17,-20,-12,-27,-30,-25,-14,-36,
     -49,-1,-27,-39,-46,-44,-33,-51, -14,-14,-22,-46,-44,-30,-15,-27, 1,7,-8,-64,-43,-16,9,8, -15,36,12,-54,8,-28,24,14],
];
#[rustfmt::skip]
const EG: [[i32; 64]; 6] = [
    [0,0,0,0,0,0,0,0, 178,173,158,134,147,132,165,187, 94,100,85,67,56,53,82,84, 32,24,13,5,-2,4,17,17,
     13,9,-3,-7,-7,-8,3,-1, 4,7,-6,1,0,-5,-1,-8, 13,8,8,10,13,0,2,-7, 0,0,0,0,0,0,0,0],
    [-58,-38,-13,-28,-31,-27,-63,-99, -25,-8,-25,-2,-9,-25,-24,-52, -24,-20,10,9,-1,-9,-19,-41, -17,3,22,22,22,11,8,-18,
     -18,-6,16,25,16,17,4,-18, -23,-3,-1,15,10,-3,-20,-22, -42,-20,-10,-5,-2,-20,-23,-44, -29,-51,-23,-15,-22,-18,-50,-64],
    [-14,-21,-11,-8,-7,-9,-17,-24, -8,-4,7,-12,-3,-13,-4,-14, 2,-8,0,-1,-2,6,0,4, -3,9,12,9,14,10,3,2,
     -6,3,13,19,7,10,-3,-9, -12,-3,8,10,13,3,-7,-15, -14,-18,-7,-1,4,-9,-15,-27, -23,-9,-23,-5,-9,-16,-5,-17],
    [13,10,18,15,12,12,8,5, 11,13,13,11,-3,3,8,3, 7,7,7,5,4,-3,-5,-3, 4,3,13,1,2,1,-1,2,
     3,5,8,4,-5,-6,-8,-11, -4,0,-5,-1,-7,-12,-8,-16, -6,-6,0,2,-9,-9,-11,-3, -9,2,3,-1,-5,-13,4,-20],
    [-9,22,22,27,27,19,10,20, -17,20,32,41,58,25,30,0, -20,6,9,49,47,35,19,9, 3,22,24,45,57,40,57,36,
     -18,28,19,47,31,34,39,23, -16,-27,15,6,9,17,10,5, -22,-23,-30,-16,-16,-23,-36,-32, -33,-28,-22,-43,-5,-32,-20,-41],
    [-74,-35,-18,-18,-11,15,4,-17, -12,17,14,17,17,38,23,11, 10,17,23,15,20,45,44,13, -8,22,24,27,26,33,26,3,
     -18,-4,21,24,27,23,9,-11, -19,-3,11,21,23,16,7,-9, -27,-11,4,13,14,4,-5,-17, -53,-34,-21,-11,-28,-14,-24,-43],
];

struct EvalTables {
    /// [color][piece][square], from White's point of view (Black negative).
    psq: [[[S; 64]; 6]; 2],
    /// Squares in front of a pawn on its own and adjacent files.
    passed: [[u64; 64]; 2],
    adjacent: [u64; 8],
    king_zone: [u64; 64],
}

static E: LazyLock<Box<EvalTables>> = LazyLock::new(|| {
    let mut t = Box::new(EvalTables {
        psq: [[[S(0, 0); 64]; 6]; 2],
        passed: [[0; 64]; 2],
        adjacent: [0; 8],
        king_zone: [0; 64],
    });
    for f in 0..8 {
        if f > 0 {
            t.adjacent[f] |= FILE_A << (f - 1);
        }
        if f < 7 {
            t.adjacent[f] |= FILE_A << (f + 1);
        }
    }
    for p in 0..6 {
        for s in 0..64 {
            let w = S(MG_VALUE[p] + MG[p][s ^ 56], EG_VALUE[p] + EG[p][s ^ 56]);
            t.psq[0][p][s] = w;
            t.psq[1][p][s ^ 56] = S(-w.0, -w.1);
        }
    }
    for s in 0..64u8 {
        let files = t.adjacent[file_of(s) as usize] | FILE_A << file_of(s);
        let r = rank_of(s) as u32;
        t.passed[0][s as usize] = if r == 7 { 0 } else { files & (!0u64 << ((r + 1) * 8)) };
        t.passed[1][s as usize] = files & ((1u64 << (r * 8)) - 1);
        t.king_zone[s as usize] = king_attacks(s) | bb(s);
    }
    t
});

const MOB_BASE: [i32; 6] = [0, 4, 6, 7, 13, 0];
const MOB: [S; 6] = [S(0, 0), S(5, 4), S(5, 5), S(3, 5), S(1, 5), S(0, 0)];
const ATTACK_WEIGHT: [i32; 6] = [0, 22, 20, 32, 55, 0];
const PASSED: [S; 8] =
    [S(0, 0), S(0, 6), S(0, 12), S(6, 28), S(18, 52), S(38, 95), S(60, 150), S(0, 0)];

pub fn is_passed(p: &Position, color: u8, s: u8) -> bool {
    E.passed[color as usize][s as usize] & p.of(color ^ 1, PAWN) == 0
}

fn all_pawn_attacks(color: u8, pawns: u64) -> u64 {
    if color == WHITE {
        (pawns & !FILE_A) << 7 | (pawns & !FILE_H) << 9
    } else {
        (pawns & !FILE_A) >> 9 | (pawns & !FILE_H) >> 7
    }
}

pub fn evaluate(p: &Position) -> i32 {
    let e = &**E;
    let occ = p.occ();
    let mut total = S(0, 0);
    let mut phase = 0;

    for us in 0..2u8 {
        let them = us ^ 1;
        let sign = if us == WHITE { 1 } else { -1 };
        let mut side = S(0, 0);
        let own_pawns = p.of(us, PAWN);
        let their_pawns = p.of(them, PAWN);
        let pawn_guard = all_pawn_attacks(them, their_pawns);
        let own_guard = all_pawn_attacks(us, own_pawns);
        let their_king = p.king(them);
        let own_king = p.king(us);
        let zone = e.king_zone[their_king as usize];
        let safe_area = !(p.colors[us as usize] | pawn_guard);
        let mut danger = 0;
        let mut attackers = 0;

        for s in Bits(own_pawns) {
            total += e.psq[us as usize][0][s as usize];
            let f = file_of(s) as usize;
            if own_pawns & e.adjacent[f] == 0 {
                side += S(-11, -14);
            }
            let ahead = e.passed[us as usize][s as usize];
            let file = FILE_A << f;
            if ahead & file & own_pawns != 0 {
                side += S(-6, -18);
            }
            if ahead & their_pawns == 0 && ahead & file & own_pawns == 0 {
                let r = if us == WHITE { rank_of(s) } else { 7 - rank_of(s) } as usize;
                side += PASSED[r];
                let stop = if us == WHITE { s + 8 } else { s - 8 };
                if occ & bb(stop) != 0 {
                    side += S(-4, -8 * (r as i32 - 1).max(0));
                }
                if own_guard & bb(s) != 0 {
                    side += S(6, 4 * r as i32);
                }
                if r >= 3 {
                    // In endgames the kings race for the square in front.
                    let d = |k: u8| {
                        (file_of(k) as i32 - file_of(stop) as i32)
                            .abs()
                            .max((rank_of(k) as i32 - rank_of(stop) as i32).abs())
                    };
                    side += S(0, (d(their_king) * 5 - d(own_king) * 3) * (r as i32 - 2));
                }
            }
        }

        for pt in KNIGHT..=QUEEN {
            for s in Bits(p.of(us, pt)) {
                total += e.psq[us as usize][pt as usize][s as usize];
                phase += [0, 1, 1, 2, 4][pt as usize];
                // Look through our own queens/rooks along shared lines.
                let through = match pt {
                    BISHOP => occ ^ p.of(us, QUEEN),
                    ROOK => occ ^ p.of(us, QUEEN) ^ p.of(us, ROOK),
                    _ => occ,
                };
                let att = piece_attacks(pt, us, s, through);
                let mob = (att & safe_area).count_ones() as i32 - MOB_BASE[pt as usize];
                side += MOB[pt as usize].times(mob);
                let hits = (att & zone).count_ones() as i32;
                if hits > 0 {
                    attackers += 1;
                    danger += ATTACK_WEIGHT[pt as usize] + 8 * hits;
                }
                if pawn_guard & bb(s) != 0 {
                    side += S(-32, -24);
                }
                if pt == KNIGHT || pt == BISHOP {
                    let r = if us == WHITE { rank_of(s) } else { 7 - rank_of(s) };
                    let kickable = e.passed[us as usize][s as usize]
                        & e.adjacent[file_of(s) as usize]
                        & their_pawns;
                    if (3..=5).contains(&r) && own_guard & bb(s) != 0 && kickable == 0 {
                        side += if pt == KNIGHT { S(24, 14) } else { S(14, 6) };
                    }
                }
                if pt == ROOK {
                    let file = FILE_A << file_of(s);
                    if file & own_pawns == 0 {
                        side += if file & their_pawns == 0 { S(27, 8) } else { S(13, 6) };
                    }
                }
            }
        }
        if p.of(us, BISHOP).count_ones() >= 2 {
            side += S(24, 46);
        }

        total += e.psq[us as usize][KING as usize][own_king as usize];
        // Pawn shelter: missing pawns near our king.
        let kf = file_of(own_king).clamp(1, 6);
        for f in kf - 1..=kf + 1 {
            let file = FILE_A << f;
            let front = e.passed[us as usize][own_king as usize] | (RANK_1 << (rank_of(own_king) * 8));
            let shield = file & own_pawns & front;
            if shield == 0 {
                side += S(-16, 0);
                if file & their_pawns == 0 {
                    side += S(-12, 0);
                }
            } else {
                let near = if us == WHITE {
                    rank_of(shield.trailing_zeros() as u8)
                } else {
                    7 - rank_of(63 - shield.leading_zeros() as u8)
                };
                side += S(-6 * (near as i32 - 1).clamp(0, 3), 0);
            }
        }
        if attackers >= 2 {
            let d = if p.of(us, QUEEN) != 0 { danger } else { danger / 2 };
            side += S((d * d / 150).min(420), d / 8);
        }
        total += side.times(sign);
    }

    let phase = phase.min(24);
    let mut score = (total.0 * phase + total.1 * (24 - phase)) / 24;

    // Without pawns, a small material edge usually can't be converted.
    let strong = if score > 0 { WHITE } else { BLACK };
    if p.of(strong, PAWN) == 0 {
        let val = |c: u8| {
            (p.of(c, KNIGHT) | p.of(c, BISHOP)).count_ones() * 3
                + p.of(c, ROOK).count_ones() * 5
                + p.of(c, QUEEN).count_ones() * 9
        };
        if val(strong) <= val(strong ^ 1) + 3 {
            score /= 6;
        }
    } else if phase <= 2
        && p.pieces[KNIGHT as usize] == 0
        && p.of(WHITE, BISHOP).count_ones() == 1
        && p.of(BLACK, BISHOP).count_ones() == 1
        && phase == 2
    {
        // Opposite-coloured bishops.
        let c = |s: u8| (file_of(s) + rank_of(s)) & 1;
        if c(p.of(WHITE, BISHOP).trailing_zeros() as u8) != c(p.of(BLACK, BISHOP).trailing_zeros() as u8) {
            score = score * 6 / 10;
        }
    }
    (if p.stm == WHITE { score } else { -score }) + 12
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mirroring the board and swapping colours must not change the score.
    #[test]
    fn symmetric() {
        for fen in [
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
            "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
            "8/P5k1/3b4/8/2B5/1p6/8/6K1 w - - 0 1",
        ] {
            let mut parts = fen.split(' ');
            let rows: Vec<String> = parts
                .next()
                .unwrap()
                .split('/')
                .rev()
                .map(|r| {
                    r.chars()
                        .map(|c| if c.is_ascii_uppercase() { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() })
                        .collect()
                })
                .collect();
            let flipped = format!("{} b - - 0 1", rows.join("/"));
            let a = evaluate(&Position::from_fen(fen).unwrap());
            let b = evaluate(&Position::from_fen(&flipped).unwrap());
            assert_eq!(a, b, "{fen}");
        }
    }
}
