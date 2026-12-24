//! Board representation, legal move generation, FEN / UCI / SAN.
//!
//! Squares are numbered a1 = 0 .. h8 = 63. Positions are small and copied on
//! every move, so there is no "unmake" to get wrong.

use std::fmt;
use std::sync::LazyLock;

pub const PAWN: u8 = 0;
pub const KNIGHT: u8 = 1;
pub const BISHOP: u8 = 2;
pub const ROOK: u8 = 3;
pub const QUEEN: u8 = 4;
pub const KING: u8 = 5;
/// Piece type of an empty square, and also the mailbox code for "empty".
pub const NONE: u8 = 7;

pub const WHITE: u8 = 0;
pub const BLACK: u8 = 1;

pub const NO_SQ: u8 = 64;

pub const FILE_A: u64 = 0x0101_0101_0101_0101;
pub const FILE_H: u64 = 0x8080_8080_8080_8080;
pub const RANK_1: u64 = 0xff;

pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

pub fn file_of(s: u8) -> u8 {
    s & 7
}
pub fn rank_of(s: u8) -> u8 {
    s >> 3
}
pub fn sq(file: u8, rank: u8) -> u8 {
    rank * 8 + file
}
#[inline(always)]
pub fn bb(s: u8) -> u64 {
    1u64 << s
}
pub fn sq_name(s: u8) -> String {
    format!("{}{}", (b'a' + file_of(s)) as char, (b'1' + rank_of(s)) as char)
}
pub fn parse_sq(s: &str) -> Option<u8> {
    let b = s.as_bytes();
    if b.len() != 2 || !(b'a'..=b'h').contains(&b[0]) || !(b'1'..=b'8').contains(&b[1]) {
        return None;
    }
    Some(sq(b[0] - b'a', b[1] - b'1'))
}

/// Iterate over the set squares of a bitboard.
pub struct Bits(pub u64);
impl Iterator for Bits {
    type Item = u8;
    #[inline(always)]
    fn next(&mut self) -> Option<u8> {
        if self.0 == 0 {
            None
        } else {
            let s = self.0.trailing_zeros() as u8;
            self.0 &= self.0 - 1;
            Some(s)
        }
    }
}

// ---------------------------------------------------------------- tables

struct Magic {
    mask: u64,
    magic: u64,
    shift: u32,
    offset: usize,
}

pub struct Tables {
    knight: [u64; 64],
    king: [u64; 64],
    pawn: [[u64; 64]; 2],
    between: Vec<[u64; 64]>,
    line: Vec<[u64; 64]>,
    rook_m: Vec<Magic>,
    bishop_m: Vec<Magic>,
    slides: Vec<u64>,
    z_psq: [[u64; 64]; 16],
    z_castle: [u64; 16],
    z_ep: [u64; 8],
    z_stm: u64,
}

pub fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

const ROOK_DIRS: [(i8, i8); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const BISHOP_DIRS: [(i8, i8); 4] = [(1, 1), (-1, 1), (1, -1), (-1, -1)];

fn slow_slide(s: u8, occ: u64, dirs: &[(i8, i8); 4], mask_only: bool) -> u64 {
    let mut out = 0;
    for &(df, dr) in dirs {
        let (mut f, mut r) = (file_of(s) as i8 + df, rank_of(s) as i8 + dr);
        while (0..8).contains(&f) && (0..8).contains(&r) {
            // Edge squares never matter as blockers.
            if mask_only && !((0..8).contains(&(f + df)) && (0..8).contains(&(r + dr))) {
                break;
            }
            let b = bb(sq(f as u8, r as u8));
            out |= b;
            if occ & b != 0 {
                break;
            }
            f += df;
            r += dr;
        }
    }
    out
}

fn build_magics(dirs: &[(i8, i8); 4], slides: &mut Vec<u64>, seed: &mut u64) -> Vec<Magic> {
    let mut out = Vec::with_capacity(64);
    for s in 0..64u8 {
        let mask = slow_slide(s, 0, dirs, true);
        let bits = mask.count_ones();
        let size = 1usize << bits;
        let shift = 64 - bits;
        let mut occs = Vec::with_capacity(size);
        let mut atts = Vec::with_capacity(size);
        let mut sub = 0u64;
        loop {
            occs.push(sub);
            atts.push(slow_slide(s, sub, dirs, false));
            sub = sub.wrapping_sub(mask) & mask;
            if sub == 0 {
                break;
            }
        }
        let offset = slides.len();
        slides.resize(offset + size, 0);
        let mut stamp = vec![0u32; size];
        let mut attempt = 0u32;
        let magic = 'search: loop {
            let m = splitmix(seed) & splitmix(seed) & splitmix(seed);
            if (mask.wrapping_mul(m) >> 56).count_ones() < 6 {
                continue;
            }
            attempt += 1;
            for (o, a) in occs.iter().zip(&atts) {
                let i = (o.wrapping_mul(m) >> shift) as usize;
                if stamp[i] != attempt {
                    stamp[i] = attempt;
                    slides[offset + i] = *a;
                } else if slides[offset + i] != *a {
                    continue 'search;
                }
            }
            break m;
        };
        out.push(Magic { mask, magic, shift, offset });
    }
    out
}

pub static T: LazyLock<Box<Tables>> = LazyLock::new(|| {
    let mut seed = 0x1234_5678_9abc_def1u64;
    let mut slides = Vec::new();
    let rook_m = build_magics(&ROOK_DIRS, &mut slides, &mut seed);
    let bishop_m = build_magics(&BISHOP_DIRS, &mut slides, &mut seed);
    let mut t = Box::new(Tables {
        knight: [0; 64],
        king: [0; 64],
        pawn: [[0; 64]; 2],
        between: vec![[0; 64]; 64],
        line: vec![[0; 64]; 64],
        rook_m,
        bishop_m,
        slides,
        z_psq: [[0; 64]; 16],
        z_castle: [0; 16],
        z_ep: [0; 8],
        z_stm: 0,
    });
    for s in 0..64u8 {
        let (f, r) = (file_of(s) as i8, rank_of(s) as i8);
        let hit = |df: i8, dr: i8| {
            let (nf, nr) = (f + df, r + dr);
            if (0..8).contains(&nf) && (0..8).contains(&nr) {
                bb(sq(nf as u8, nr as u8))
            } else {
                0
            }
        };
        for (df, dr) in [(1, 2), (2, 1), (-1, 2), (-2, 1), (1, -2), (2, -1), (-1, -2), (-2, -1)] {
            t.knight[s as usize] |= hit(df, dr);
        }
        for df in -1..=1 {
            for dr in -1..=1 {
                if (df, dr) != (0, 0) {
                    t.king[s as usize] |= hit(df, dr);
                }
            }
        }
        t.pawn[0][s as usize] = hit(-1, 1) | hit(1, 1);
        t.pawn[1][s as usize] = hit(-1, -1) | hit(1, -1);
        for o in 0..64u8 {
            if o == s {
                continue;
            }
            for dirs in [&ROOK_DIRS, &BISHOP_DIRS] {
                if slow_slide(s, 0, dirs, false) & bb(o) != 0 {
                    t.between[s as usize][o as usize] =
                        slow_slide(s, bb(o), dirs, false) & slow_slide(o, bb(s), dirs, false);
                    t.line[s as usize][o as usize] = (slow_slide(s, 0, dirs, false)
                        & slow_slide(o, 0, dirs, false))
                        | bb(s)
                        | bb(o);
                }
            }
        }
    }
    for p in 0..16 {
        for s in 0..64 {
            t.z_psq[p][s] = splitmix(&mut seed);
        }
        t.z_castle[p] = splitmix(&mut seed);
    }
    for f in 0..8 {
        t.z_ep[f] = splitmix(&mut seed);
    }
    t.z_stm = splitmix(&mut seed);
    t
});

#[inline(always)]
fn magic_lookup(t: &Tables, m: &Magic, occ: u64) -> u64 {
    let i = m.offset + ((occ & m.mask).wrapping_mul(m.magic) >> m.shift) as usize;
    t.slides[i]
}
#[inline(always)]
pub fn rook_attacks(s: u8, occ: u64) -> u64 {
    let t = &**T;
    magic_lookup(t, &t.rook_m[s as usize], occ)
}
#[inline(always)]
pub fn bishop_attacks(s: u8, occ: u64) -> u64 {
    let t = &**T;
    magic_lookup(t, &t.bishop_m[s as usize], occ)
}
#[inline(always)]
pub fn knight_attacks(s: u8) -> u64 {
    T.knight[s as usize]
}
#[inline(always)]
pub fn king_attacks(s: u8) -> u64 {
    T.king[s as usize]
}
#[inline(always)]
pub fn pawn_attacks(color: u8, s: u8) -> u64 {
    T.pawn[color as usize][s as usize]
}
/// Squares strictly between two aligned squares (empty if not aligned).
pub fn between(a: u8, b: u8) -> u64 {
    T.between[a as usize][b as usize]
}
/// Whole line through two aligned squares, both included (0 if not aligned).
pub fn line(a: u8, b: u8) -> u64 {
    T.line[a as usize][b as usize]
}
pub fn piece_attacks(pt: u8, color: u8, s: u8, occ: u64) -> u64 {
    match pt {
        PAWN => pawn_attacks(color, s),
        KNIGHT => knight_attacks(s),
        BISHOP => bishop_attacks(s, occ),
        ROOK => rook_attacks(s, occ),
        QUEEN => rook_attacks(s, occ) | bishop_attacks(s, occ),
        KING => king_attacks(s),
        _ => 0,
    }
}

// ---------------------------------------------------------------- moves

const F_QUIET: u16 = 0;
const F_DOUBLE: u16 = 1;
const F_CASTLE_K: u16 = 2;
const F_CASTLE_Q: u16 = 3;
const F_CAPTURE: u16 = 4;
const F_EP: u16 = 5;
const F_PROMO: u16 = 8;

#[derive(Copy, Clone, PartialEq, Eq, Hash, Default)]
pub struct Move(pub u16);

impl Move {
    pub const NULL: Move = Move(0);
    fn new(from: u8, to: u8, flag: u16) -> Move {
        Move(from as u16 | (to as u16) << 6 | flag << 12)
    }
    #[inline(always)]
    pub fn from(self) -> u8 {
        (self.0 & 63) as u8
    }
    #[inline(always)]
    pub fn to(self) -> u8 {
        (self.0 >> 6 & 63) as u8
    }
    #[inline(always)]
    fn flag(self) -> u16 {
        self.0 >> 12
    }
    #[inline(always)]
    pub fn is_capture(self) -> bool {
        self.flag() & F_CAPTURE != 0
    }
    pub fn is_ep(self) -> bool {
        self.flag() == F_EP
    }
    pub fn is_castle(self) -> bool {
        matches!(self.flag(), F_CASTLE_K | F_CASTLE_Q)
    }
    pub fn promo(self) -> Option<u8> {
        (self.flag() & F_PROMO != 0).then(|| (self.flag() & 3) as u8 + KNIGHT)
    }
    pub fn is_null(self) -> bool {
        self.0 == 0
    }
    pub fn uci(self) -> String {
        let mut s = sq_name(self.from()) + &sq_name(self.to());
        if let Some(p) = self.promo() {
            s.push(b"pnbrqk"[p as usize] as char);
        }
        s
    }
}
impl fmt::Debug for Move {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.uci())
    }
}

/// Fixed-capacity move list, so move generation never allocates.
pub struct MoveList {
    data: [Move; 256],
    len: usize,
}
impl Default for MoveList {
    fn default() -> Self {
        MoveList { data: [Move::NULL; 256], len: 0 }
    }
}
impl MoveList {
    #[inline(always)]
    fn push(&mut self, m: Move) {
        self.data[self.len] = m;
        self.len += 1;
    }
}
impl std::ops::Deref for MoveList {
    type Target = [Move];
    fn deref(&self) -> &[Move] {
        &self.data[..self.len]
    }
}

// ---------------------------------------------------------------- position

#[derive(Copy, Clone)]
pub struct Position {
    pub pieces: [u64; 6],
    pub colors: [u64; 2],
    mailbox: [u8; 64],
    pub key: u64,
    pub stm: u8,
    /// Bits: 1 white O-O, 2 white O-O-O, 4 black O-O, 8 black O-O-O.
    pub castling: u8,
    /// Only set when a pawn is actually in place to capture en passant.
    pub ep: u8,
    pub halfmove: u8,
    pub fullmove: u16,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Status {
    Ongoing,
    Checkmate,
    Stalemate,
    FiftyMoves,
    InsufficientMaterial,
}

fn castle_mask(s: u8) -> u8 {
    match s {
        0 => !2,
        4 => !3,
        7 => !1,
        56 => !8,
        60 => !12,
        63 => !4,
        _ => !0,
    }
}

impl fmt::Debug for Position {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.fen())
    }
}

impl Position {
    pub fn start() -> Position {
        Position::from_fen(START_FEN).unwrap()
    }

    fn empty() -> Position {
        Position {
            pieces: [0; 6],
            colors: [0; 2],
            mailbox: [NONE; 64],
            key: 0,
            stm: WHITE,
            castling: 0,
            ep: NO_SQ,
            halfmove: 0,
            fullmove: 1,
        }
    }

    #[inline(always)]
    pub fn occ(&self) -> u64 {
        self.colors[0] | self.colors[1]
    }
    #[inline(always)]
    pub fn of(&self, color: u8, pt: u8) -> u64 {
        self.pieces[pt as usize] & self.colors[color as usize]
    }
    #[inline(always)]
    pub fn type_on(&self, s: u8) -> u8 {
        self.mailbox[s as usize] & 7
    }
    pub fn piece_on(&self, s: u8) -> Option<(u8, u8)> {
        let c = self.mailbox[s as usize];
        (c != NONE).then_some((c >> 3, c & 7))
    }
    #[inline(always)]
    pub fn king(&self, color: u8) -> u8 {
        self.of(color, KING).trailing_zeros() as u8
    }

    #[inline(always)]
    fn put(&mut self, color: u8, pt: u8, s: u8) {
        self.pieces[pt as usize] |= bb(s);
        self.colors[color as usize] |= bb(s);
        self.mailbox[s as usize] = color << 3 | pt;
        self.key ^= T.z_psq[(color << 3 | pt) as usize][s as usize];
    }
    #[inline(always)]
    fn remove(&mut self, color: u8, pt: u8, s: u8) {
        self.pieces[pt as usize] ^= bb(s);
        self.colors[color as usize] ^= bb(s);
        self.mailbox[s as usize] = NONE;
        self.key ^= T.z_psq[(color << 3 | pt) as usize][s as usize];
    }

    /// Set the en-passant square only when a capture is pseudo-legally possible.
    fn set_ep(&mut self, target: u8) {
        if pawn_attacks(self.stm ^ 1, target) & self.of(self.stm, PAWN) != 0 {
            self.ep = target;
            self.key ^= T.z_ep[file_of(target) as usize];
        }
    }

    pub fn from_fen(fen: &str) -> Result<Position, String> {
        let mut parts = fen.split_whitespace();
        let mut p = Position::empty();
        let placement = parts.next().ok_or("empty FEN")?;
        let rows: Vec<&str> = placement.split('/').collect();
        if rows.len() != 8 {
            return Err("FEN needs 8 ranks".into());
        }
        for (i, row) in rows.iter().enumerate() {
            let mut f = 0u8;
            for ch in row.chars() {
                if let Some(d) = ch.to_digit(10) {
                    f += d as u8;
                } else {
                    let pt = "pnbrqk"
                        .find(ch.to_ascii_lowercase())
                        .ok_or_else(|| format!("bad piece '{ch}'"))? as u8;
                    if f > 7 {
                        return Err("rank too long".into());
                    }
                    p.put(ch.is_ascii_lowercase() as u8, pt, sq(f, 7 - i as u8));
                    f += 1;
                }
            }
            if f != 8 {
                return Err("rank has wrong length".into());
            }
        }
        if p.of(WHITE, KING).count_ones() != 1 || p.of(BLACK, KING).count_ones() != 1 {
            return Err("each side needs one king".into());
        }
        if parts.next() == Some("b") {
            p.stm = BLACK;
            p.key ^= T.z_stm;
        }
        for ch in parts.next().unwrap_or("-").chars() {
            // Ignore rights that the piece placement contradicts.
            let (bit, k, r, c) = match ch {
                'K' => (1, 4, 7, WHITE),
                'Q' => (2, 4, 0, WHITE),
                'k' => (4, 60, 63, BLACK),
                'q' => (8, 60, 56, BLACK),
                _ => continue,
            };
            if p.of(c, KING) & bb(k) != 0 && p.of(c, ROOK) & bb(r) != 0 {
                p.castling |= bit;
            }
        }
        p.key ^= T.z_castle[p.castling as usize];
        if let Some(e) = parts.next().and_then(parse_sq) {
            p.set_ep(e);
        }
        p.halfmove = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        p.fullmove = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
        if p.attackers(p.king(p.stm ^ 1), p.occ()) & p.colors[p.stm as usize] != 0 {
            return Err("side not to move is in check".into());
        }
        Ok(p)
    }

    pub fn fen(&self) -> String {
        let mut s = String::new();
        for r in (0..8).rev() {
            let mut gap = 0;
            for f in 0..8 {
                match self.piece_on(sq(f, r)) {
                    None => gap += 1,
                    Some((c, pt)) => {
                        if gap > 0 {
                            s += &gap.to_string();
                            gap = 0;
                        }
                        let ch = b"pnbrqk"[pt as usize] as char;
                        s.push(if c == WHITE { ch.to_ascii_uppercase() } else { ch });
                    }
                }
            }
            if gap > 0 {
                s += &gap.to_string();
            }
            if r > 0 {
                s.push('/');
            }
        }
        s += if self.stm == WHITE { " w " } else { " b " };
        if self.castling == 0 {
            s.push('-');
        }
        for (i, ch) in "KQkq".chars().enumerate() {
            if self.castling & 1 << i != 0 {
                s.push(ch);
            }
        }
        s.push(' ');
        s += &if self.ep == NO_SQ { "-".into() } else { sq_name(self.ep) };
        s + &format!(" {} {}", self.halfmove, self.fullmove)
    }

    /// All pieces of either colour attacking `s` given an occupancy.
    #[inline]
    pub fn attackers(&self, s: u8, occ: u64) -> u64 {
        (pawn_attacks(BLACK, s) & self.of(WHITE, PAWN))
            | (pawn_attacks(WHITE, s) & self.of(BLACK, PAWN))
            | (knight_attacks(s) & self.pieces[KNIGHT as usize])
            | (king_attacks(s) & self.pieces[KING as usize])
            | (rook_attacks(s, occ) & (self.pieces[ROOK as usize] | self.pieces[QUEEN as usize]))
            | (bishop_attacks(s, occ) & (self.pieces[BISHOP as usize] | self.pieces[QUEEN as usize]))
    }
    pub fn checkers(&self) -> u64 {
        self.attackers(self.king(self.stm), self.occ()) & self.colors[self.stm as usize ^ 1]
    }
    pub fn in_check(&self) -> bool {
        self.checkers() != 0
    }

    #[must_use]
    pub fn make(&self, m: Move) -> Position {
        let mut p = *self;
        let (us, them) = (self.stm, self.stm ^ 1);
        let (from, to) = (m.from(), m.to());
        let pt = self.type_on(from);
        if p.ep != NO_SQ {
            p.key ^= T.z_ep[file_of(p.ep) as usize];
            p.ep = NO_SQ;
        }
        p.halfmove = p.halfmove.saturating_add(1);
        if m.is_ep() {
            p.remove(them, PAWN, to ^ 8);
        } else if m.is_capture() {
            p.remove(them, self.type_on(to), to);
        }
        p.remove(us, pt, from);
        p.put(us, m.promo().unwrap_or(pt), to);
        if m.is_castle() {
            let (rf, rt) = if m.flag() == F_CASTLE_K { (from + 3, from + 1) } else { (from - 4, from - 1) };
            p.remove(us, ROOK, rf);
            p.put(us, ROOK, rt);
        }
        if pt == PAWN || m.is_capture() {
            p.halfmove = 0;
        }
        p.key ^= T.z_castle[p.castling as usize];
        p.castling &= castle_mask(from) & castle_mask(to);
        p.key ^= T.z_castle[p.castling as usize];
        p.stm = them;
        p.key ^= T.z_stm;
        if us == BLACK {
            p.fullmove += 1;
        }
        if m.flag() == F_DOUBLE {
            p.set_ep((from + to) / 2);
        }
        p
    }

    /// Pass the turn (used by the search and to ask "what is threatened?").
    #[must_use]
    pub fn make_null(&self) -> Position {
        let mut p = *self;
        if p.ep != NO_SQ {
            p.key ^= T.z_ep[file_of(p.ep) as usize];
            p.ep = NO_SQ;
        }
        p.stm ^= 1;
        p.key ^= T.z_stm;
        p.halfmove = p.halfmove.saturating_add(1);
        p
    }

    /// Pieces of `color` that shield their own king from a slider.
    pub fn pinned(&self, color: u8) -> u64 {
        let k = self.king(color);
        let them = self.colors[color as usize ^ 1];
        let rq = (self.pieces[ROOK as usize] | self.pieces[QUEEN as usize]) & them;
        let bq = (self.pieces[BISHOP as usize] | self.pieces[QUEEN as usize]) & them;
        let snipers = (rook_attacks(k, 0) & rq) | (bishop_attacks(k, 0) & bq);
        let mut pinned = 0;
        for s in Bits(snipers) {
            let b = between(k, s) & self.occ();
            if b.count_ones() == 1 {
                pinned |= b & self.colors[color as usize];
            }
        }
        pinned
    }

    pub fn legal_moves(&self) -> MoveList {
        self.gen(false)
    }

    /// Legal moves; with `noisy` only captures and queen promotions.
    pub fn gen(&self, noisy: bool) -> MoveList {
        let mut out = MoveList::default();
        let us = self.stm;
        let them = us ^ 1;
        let own = self.colors[us as usize];
        let enemy = self.colors[them as usize];
        let occ = own | enemy;
        let k = self.king(us);
        let checkers = self.checkers();

        // King steps, seen without the king itself so it can't hide behind its shadow.
        let targets = king_attacks(k) & !own & if noisy { enemy } else { !0 };
        for to in Bits(targets) {
            if self.attackers(to, occ ^ bb(k)) & enemy & !bb(to) == 0 {
                out.push(Move::new(k, to, if enemy & bb(to) != 0 { F_CAPTURE } else { F_QUIET }));
            }
        }
        if checkers.count_ones() > 1 {
            return out;
        }
        // When in check, other pieces must capture the checker or block.
        let evade = if checkers != 0 { checkers | between(k, checkers.trailing_zeros() as u8) } else { !0 };
        let pinned = self.pinned(us);

        for pt in KNIGHT..=QUEEN {
            for from in Bits(self.of(us, pt)) {
                let mut a = piece_attacks(pt, us, from, occ) & !own & evade;
                if noisy {
                    a &= enemy;
                }
                if pinned & bb(from) != 0 {
                    a &= line(k, from);
                }
                for to in Bits(a) {
                    out.push(Move::new(from, to, if enemy & bb(to) != 0 { F_CAPTURE } else { F_QUIET }));
                }
            }
        }

        let up: i8 = if us == WHITE { 8 } else { -8 };
        let (start_rank, last_rank) = if us == WHITE { (1, 7) } else { (6, 0) };
        for from in Bits(self.of(us, PAWN)) {
            let allowed = evade & if pinned & bb(from) != 0 { line(k, from) } else { !0 };
            for to in Bits(pawn_attacks(us, from) & enemy & allowed) {
                push_pawn(&mut out, from, to, F_CAPTURE, last_rank, noisy);
            }
            let to = (from as i8 + up) as u8;
            if occ & bb(to) == 0 {
                if allowed & bb(to) != 0 && (!noisy || rank_of(to) == last_rank) {
                    push_pawn(&mut out, from, to, F_QUIET, last_rank, noisy);
                }
                if !noisy && rank_of(from) == start_rank {
                    let to2 = (to as i8 + up) as u8;
                    if occ & bb(to2) == 0 && allowed & bb(to2) != 0 {
                        out.push(Move::new(from, to2, F_DOUBLE));
                    }
                }
            }
            if self.ep != NO_SQ && pawn_attacks(us, from) & bb(self.ep) != 0 {
                // Two pawns leave the rank at once, so just test the result.
                let victim = self.ep ^ 8;
                let after = (occ ^ bb(from) ^ bb(victim)) | bb(self.ep);
                if self.attackers(k, after) & enemy & !bb(victim) == 0 {
                    out.push(Move::new(from, self.ep, F_EP));
                }
            }
        }

        if !noisy && checkers == 0 {
            let safe = |s: u8| self.attackers(s, occ) & enemy == 0;
            let rights = self.castling >> (us * 2);
            if rights & 1 != 0 && occ & (bb(k + 1) | bb(k + 2)) == 0 && safe(k + 1) && safe(k + 2) {
                out.push(Move::new(k, k + 2, F_CASTLE_K));
            }
            if rights & 2 != 0
                && occ & (bb(k - 1) | bb(k - 2) | bb(k - 3)) == 0
                && safe(k - 1)
                && safe(k - 2)
            {
                out.push(Move::new(k, k - 2, F_CASTLE_Q));
            }
        }
        out
    }

    pub fn insufficient_material(&self) -> bool {
        if self.pieces[PAWN as usize] | self.pieces[ROOK as usize] | self.pieces[QUEEN as usize] != 0 {
            return false;
        }
        let minors = self.pieces[KNIGHT as usize] | self.pieces[BISHOP as usize];
        if minors.count_ones() <= 1 {
            return true;
        }
        // Only bishops, all on one square colour.
        const LIGHT: u64 = 0x55aa_55aa_55aa_55aa;
        let b = self.pieces[BISHOP as usize];
        self.pieces[KNIGHT as usize] == 0 && (b & LIGHT == 0 || b & !LIGHT == 0)
    }

    pub fn status(&self) -> Status {
        if self.legal_moves().is_empty() {
            return if self.in_check() { Status::Checkmate } else { Status::Stalemate };
        }
        if self.insufficient_material() {
            Status::InsufficientMaterial
        } else if self.halfmove >= 100 {
            Status::FiftyMoves
        } else {
            Status::Ongoing
        }
    }

    /// Static exchange evaluation: does playing `m` win at least `threshold`?
    pub fn see_ge(&self, m: Move, threshold: i32) -> bool {
        const V: [i32; 8] = [100, 320, 330, 500, 950, 20000, 0, 0];
        if m.is_castle() {
            return threshold <= 0;
        }
        let (from, to) = (m.from(), m.to());
        let mut gain = if m.is_ep() { 100 } else { V[self.type_on(to) as usize] };
        let mut on_sq = self.type_on(from);
        if let Some(p) = m.promo() {
            gain += V[p as usize] - 100;
            on_sq = p;
        }
        let mut bal = gain - threshold;
        if bal < 0 {
            return false;
        }
        bal -= V[on_sq as usize];
        if bal >= 0 {
            return true;
        }
        let mut occ = (self.occ() ^ bb(from)) | bb(to);
        if m.is_ep() {
            occ ^= bb(to ^ 8);
        }
        let diag = self.pieces[BISHOP as usize] | self.pieces[QUEEN as usize];
        let orth = self.pieces[ROOK as usize] | self.pieces[QUEEN as usize];
        let mut atts = self.attackers(to, occ) & occ;
        let mut side = self.stm ^ 1;
        loop {
            let mine = atts & self.colors[side as usize];
            if mine == 0 {
                break;
            }
            let mut pt = PAWN;
            while self.pieces[pt as usize] & mine == 0 {
                pt += 1;
            }
            // A king may not capture into a defended square.
            if pt == KING && atts & self.colors[side as usize ^ 1] != 0 {
                break;
            }
            occ ^= bb((self.pieces[pt as usize] & mine).trailing_zeros() as u8);
            if pt == PAWN || pt == BISHOP || pt == QUEEN {
                atts |= bishop_attacks(to, occ) & diag;
            }
            if pt == ROOK || pt == QUEEN {
                atts |= rook_attacks(to, occ) & orth;
            }
            atts &= occ;
            side ^= 1;
            bal = -bal - 1 - V[pt as usize];
            if bal >= 0 {
                break;
            }
        }
        side != self.stm
    }

    /// `see_ge` for a move taken from a neighbouring position: false if it isn't
    /// even a capture by the same side here.
    pub fn see_ge_safe(&self, m: Move, threshold: i32) -> bool {
        self.legal_moves().contains(&m) && self.see_ge(m, threshold)
    }

    pub fn parse_uci(&self, s: &str) -> Option<Move> {
        self.legal_moves().iter().copied().find(|m| m.uci() == s)
    }

    pub fn san(&self, m: Move) -> String {
        let pt = self.type_on(m.from());
        let mut s = String::new();
        if m.is_castle() {
            s += if m.to() > m.from() { "O-O" } else { "O-O-O" };
        } else {
            if pt == PAWN {
                if m.is_capture() {
                    s.push((b'a' + file_of(m.from())) as char);
                }
            } else {
                s.push(b"PNBRQK"[pt as usize] as char);
                let rivals: Vec<Move> = self
                    .legal_moves()
                    .iter()
                    .copied()
                    .filter(|o| o.to() == m.to() && o.from() != m.from() && self.type_on(o.from()) == pt)
                    .collect();
                if !rivals.is_empty() {
                    let same_file = rivals.iter().any(|o| file_of(o.from()) == file_of(m.from()));
                    let same_rank = rivals.iter().any(|o| rank_of(o.from()) == rank_of(m.from()));
                    let name = sq_name(m.from());
                    if !same_file {
                        s += &name[..1];
                    } else if !same_rank {
                        s += &name[1..];
                    } else {
                        s += &name;
                    }
                }
            }
            if m.is_capture() {
                s.push('x');
            }
            s += &sq_name(m.to());
            if let Some(p) = m.promo() {
                s.push('=');
                s.push(b"PNBRQK"[p as usize] as char);
            }
        }
        let after = self.make(m);
        if after.in_check() {
            s.push(if after.legal_moves().is_empty() { '#' } else { '+' });
        }
        s
    }

    pub fn parse_san(&self, text: &str) -> Option<Move> {
        let clean = |s: &str| s.trim_end_matches(['+', '#', '!', '?']).to_string();
        let want = clean(text);
        self.legal_moves().iter().copied().find(|&m| clean(&self.san(m)) == want)
    }

    pub fn perft(&self, depth: u32) -> u64 {
        let moves = self.legal_moves();
        if depth <= 1 {
            return if depth == 0 { 1 } else { moves.len() as u64 };
        }
        moves.iter().map(|&m| self.make(m).perft(depth - 1)).sum()
    }
}

fn push_pawn(out: &mut MoveList, from: u8, to: u8, flag: u16, last_rank: u8, noisy: bool) {
    if rank_of(to) == last_rank {
        out.push(Move::new(from, to, flag | F_PROMO | 3));
        if !noisy {
            for p in [0, 2, 1] {
                out.push(Move::new(from, to, flag | F_PROMO | p));
            }
        }
    } else {
        out.push(Move::new(from, to, flag));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIWI: &str = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";

    fn perft(fen: &str, depth: u32, want: u64) {
        assert_eq!(Position::from_fen(fen).unwrap().perft(depth), want, "{fen}");
    }
    // Published reference counts (chessprogramming.org "Perft Results").
    #[test]
    fn perft_start() {
        perft(START_FEN, 5, 4_865_609);
    }
    #[test]
    fn perft_kiwipete() {
        perft(KIWI, 4, 4_085_603);
    }
    #[test]
    fn perft_ep_pins() {
        perft("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", 5, 674_624);
    }
    #[test]
    fn perft_promotions() {
        perft("r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1", 4, 422_333);
        perft("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8", 4, 2_103_487);
    }
    #[test]
    fn perft_middlegame() {
        perft("r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10", 4, 3_894_594);
    }

    /// Incremental hash, FEN round trip, SAN round trip and noisy movegen on random games.
    #[test]
    fn random_games_are_consistent() {
        let mut seed = 7;
        for _ in 0..150 {
            let mut p = Position::start();
            for _ in 0..120 {
                let moves = p.legal_moves();
                if moves.is_empty() {
                    break;
                }
                let again = Position::from_fen(&p.fen()).unwrap();
                assert_eq!(again.key, p.key, "{}", p.fen());
                let noisy = p.gen(true).len();
                let want = moves
                    .iter()
                    .filter(|m| !m.is_ep() && (m.promo() == Some(QUEEN) || (m.is_capture() && m.promo().is_none())))
                    .count()
                    + moves.iter().filter(|m| m.is_ep()).count();
                assert_eq!(noisy, want, "{}", p.fen());
                for &m in moves.iter() {
                    assert_eq!(p.parse_san(&p.san(m)), Some(m), "{} {m:?}", p.fen());
                }
                p = p.make(moves[splitmix(&mut seed) as usize % moves.len()]);
            }
        }
    }

    #[test]
    fn see() {
        let p = Position::from_fen("1k1r4/1pp4p/p7/4p3/8/P5P1/1PP4P/2K1R3 w - - 0 1").unwrap();
        assert!(p.see_ge(p.parse_uci("e1e5").unwrap(), 100));
        let p = Position::from_fen("1k1r3q/1ppn3p/p4b2/4p3/8/P2N2P1/1PP1R1BP/2K1Q3 w - - 0 1").unwrap();
        let m = p.parse_uci("d3e5").unwrap();
        assert!(!p.see_ge(m, 0) && p.see_ge(m, -220));
    }

    #[test]
    fn endings() {
        let st = |f: &str| Position::from_fen(f).unwrap().status();
        assert_eq!(st("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1"), Status::Stalemate);
        assert_eq!(st("7k/6Q1/6K1/8/8/8/8/8 b - - 0 1"), Status::Checkmate);
        assert_eq!(st("7k/8/6K1/8/8/8/8/6N1 b - - 0 1"), Status::InsufficientMaterial);
        assert_eq!(st("7k/8/6K1/8/8/8/8/6R1 b - - 100 90"), Status::FiftyMoves);
    }
}
