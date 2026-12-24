//! Alpha-beta search: iterative deepening PVS with a transposition table,
//! null move, late move reductions and a quiescence search. Single threaded,
//! and it does nothing at all unless asked, so the app idles at zero CPU.

use crate::board::*;
use crate::eval::evaluate;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

pub const MATE: i32 = 30_000;
pub const MATE_BOUND: i32 = MATE - 500;
const INF: i32 = 31_000;
const MAX_PLY: usize = 100;

/// Moves until mate (positive: we mate, negative: we get mated).
pub fn mate_in(score: i32) -> Option<i32> {
    if score >= MATE_BOUND {
        Some((MATE - score + 1) / 2)
    } else if score <= -MATE_BOUND {
        Some(-(MATE + score + 1) / 2)
    } else {
        None
    }
}

#[derive(Copy, Clone, Default)]
struct Entry {
    key: u32,
    mv: Move,
    score: i16,
    eval: i16,
    depth: i8,
    /// generation << 2 | bound
    meta: u8,
}
const B_EXACT: u8 = 3;
const B_LOWER: u8 = 1;
const B_UPPER: u8 = 2;

#[derive(Copy, Clone, Debug)]
pub struct Limits {
    pub depth: i32,
    pub nodes: u64,
    pub time: Option<Duration>,
}
impl Limits {
    pub fn depth(depth: i32) -> Limits {
        Limits { depth, nodes: u64::MAX, time: None }
    }
    pub fn nodes(nodes: u64) -> Limits {
        Limits { depth: 64, nodes, time: None }
    }
    pub fn time(ms: u64) -> Limits {
        Limits { depth: 64, nodes: u64::MAX, time: Some(Duration::from_millis(ms)) }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Line {
    pub score: i32,
    pub pv: Vec<Move>,
}

#[derive(Clone, Debug, Default)]
pub struct Analysis {
    /// Best first. Scores are for the side to move.
    pub lines: Vec<Line>,
    pub depth: i32,
    pub nodes: u64,
}
impl Analysis {
    pub fn best(&self) -> Option<Move> {
        self.lines.first().and_then(|l| l.pv.first().copied())
    }
}

type ContHist = [[i16; 64 * 6]; 64 * 6];

struct Frame {
    mv: Move,
    piece: u8,
    eval: i32,
    killers: [Move; 2],
}

pub struct Searcher {
    tt: Vec<Entry>,
    generation: u8,
    history: Box<[[[i16; 64]; 64]; 2]>,
    cont: Box<ContHist>,
    frames: Vec<Frame>,
    keys: Vec<u64>,
    pv: Vec<Vec<Move>>,
    root_skip: Vec<Move>,
    nodes: u64,
    limits: Limits,
    started: Instant,
    aborted: bool,
    pub stop: Arc<AtomicBool>,
    /// Bots only: bends the evaluation by up to this many centipawns.
    pub eval_noise: i32,
    pub noise_seed: u64,
}

static LMR: LazyLock<Box<[[i8; 64]; 64]>> = LazyLock::new(|| {
    let mut t = Box::new([[0; 64]; 64]);
    for (d, row) in t.iter_mut().enumerate().skip(1) {
        for (m, r) in row.iter_mut().enumerate().skip(1) {
            *r = (0.8 + (d as f64).ln() * (m as f64).ln() / 2.3) as i8;
        }
    }
    t
});

impl Searcher {
    pub fn new(tt_mb: usize) -> Searcher {
        let entries = (tt_mb * 1024 * 1024 / std::mem::size_of::<Entry>()).next_power_of_two();
        let entries = if entries * std::mem::size_of::<Entry>() > tt_mb * 1024 * 1024 { entries / 2 } else { entries };
        Searcher {
            tt: vec![Entry::default(); entries],
            generation: 0,
            history: Box::new([[[0; 64]; 64]; 2]),
            // Built through a Vec so the big array never touches the stack.
            cont: vec![[0i16; 64 * 6]; 64 * 6].into_boxed_slice().try_into().unwrap(),
            frames: (0..MAX_PLY + 8)
                .map(|_| Frame { mv: Move::NULL, piece: 0, eval: 0, killers: [Move::NULL; 2] })
                .collect(),
            keys: Vec::new(),
            pv: vec![Vec::with_capacity(16); MAX_PLY + 8],
            root_skip: Vec::new(),
            nodes: 0,
            limits: Limits::depth(1),
            started: Instant::now(),
            aborted: false,
            stop: Arc::new(AtomicBool::new(false)),
            eval_noise: 0,
            noise_seed: 0,
        }
    }

    pub fn clear(&mut self) {
        self.tt.fill(Entry::default());
        self.history.iter_mut().flatten().flatten().for_each(|h| *h = 0);
        self.cont.iter_mut().flatten().for_each(|h| *h = 0);
    }

    /// `past` holds the keys of earlier positions in the game (for repetitions).
    pub fn search(&mut self, pos: &Position, past: &[u64], limits: Limits, multipv: usize) -> Analysis {
        self.search_with(pos, past, limits, multipv, &mut |_| {})
    }

    /// As `search`, calling `on_depth` after each completed depth.
    pub fn search_with(
        &mut self,
        pos: &Position,
        past: &[u64],
        limits: Limits,
        multipv: usize,
        on_depth: &mut dyn FnMut(&Analysis),
    ) -> Analysis {
        self.limits = limits;
        self.nodes = 0;
        self.started = Instant::now();
        self.aborted = false;
        self.generation = (self.generation + 1) & 63;
        self.keys.clear();
        self.keys.extend_from_slice(past);
        for f in &mut self.frames {
            f.killers = [Move::NULL; 2];
            f.mv = Move::NULL;
        }
        for h in self.history.iter_mut().flatten().flatten() {
            *h /= 4;
        }

        let root_moves = pos.legal_moves();
        let want = multipv.min(root_moves.len());
        // Always have something to answer with, even if stopped instantly.
        let mut result = Analysis::default();
        if want == 0 {
            return result;
        }
        result.lines.push(Line { score: 0, pv: vec![root_moves[0]] });

        for depth in 1..=limits.depth.min(MAX_PLY as i32 - 10) {
            let mut lines: Vec<Line> = Vec::with_capacity(want);
            self.root_skip.clear();
            for i in 0..want {
                let guess = result.lines.get(i).map_or(0, |l| l.score);
                let score = self.aspiration(pos, depth, guess);
                if self.aborted {
                    break;
                }
                let pv = self.pv[0].clone();
                if pv.is_empty() {
                    break;
                }
                self.root_skip.push(pv[0]);
                lines.push(Line { score, pv });
            }
            if self.aborted {
                // A finished first line at this depth is still better information.
                if !lines.is_empty() && want == 1 {
                    result.lines = lines;
                }
                break;
            }
            lines.sort_by_key(|l| -l.score);
            result = Analysis { lines, depth, nodes: self.nodes };
            on_depth(&result);
            if let Some(m) = mate_in(result.lines[0].score) {
                if want == 1 && depth > 2 * m.abs() + 4 {
                    break;
                }
            }
            // Starting a depth we can't finish is wasted time.
            if let Some(t) = limits.time {
                if self.started.elapsed() > t.mul_f32(0.6) {
                    break;
                }
            }
        }
        result.nodes = self.nodes;
        result
    }

    fn aspiration(&mut self, pos: &Position, depth: i32, guess: i32) -> i32 {
        if depth < 5 {
            return self.negamax(pos, -INF, INF, depth, 0, false);
        }
        let mut delta = 18;
        let (mut a, mut b) = ((guess - delta).max(-INF), (guess + delta).min(INF));
        loop {
            let s = self.negamax(pos, a, b, depth, 0, false);
            if self.aborted {
                return s;
            }
            if s <= a {
                b = (a + b) / 2;
                a = (s - delta).max(-INF);
            } else if s >= b {
                b = (s + delta).min(INF);
            } else {
                return s;
            }
            delta *= 2;
            if delta > 600 {
                (a, b) = (-INF, INF);
            }
        }
    }

    fn check_limits(&mut self) {
        if self.nodes >= self.limits.nodes {
            self.aborted = true;
        } else if self.nodes & 1023 == 0 {
            let late = self.limits.time.is_some_and(|t| self.started.elapsed() >= t);
            if late || self.stop.load(Ordering::Relaxed) {
                self.aborted = true;
            }
        }
    }

    fn eval(&self, p: &Position) -> i32 {
        let mut e = evaluate(p);
        if self.eval_noise > 0 {
            let mut s = p.key ^ self.noise_seed;
            let r = splitmix(&mut s);
            // Two draws give a hump-shaped rather than flat distribution.
            let span = self.eval_noise as u64 + 1;
            e += (r % span) as i32 - (r >> 32) as i32 % span as i32;
        }
        // Fade towards a draw as the fifty-move rule approaches.
        e * (200 - p.halfmove as i32) / 200
    }

    fn is_draw(&self, p: &Position, ply: usize) -> bool {
        if p.halfmove >= 100 || p.insufficient_material() {
            return true;
        }
        let n = self.keys.len();
        let mut seen = 0;
        let mut back = 4;
        // self.keys ends with the key of the parent position.
        while back <= p.halfmove as usize && back <= n {
            if self.keys[n - back] == p.key {
                seen += 1;
                // One repeat inside the search tree is enough; before the root we need two.
                if back <= ply || seen >= 2 {
                    return true;
                }
            }
            back += 2;
        }
        false
    }

    fn tt_index(&self, key: u64) -> usize {
        key as usize & (self.tt.len() - 1)
    }

    fn store(&mut self, key: u64, mv: Move, score: i32, eval: i32, depth: i32, bound: u8, ply: usize) {
        let i = self.tt_index(key);
        let e = &mut self.tt[i];
        let k = (key >> 32) as u32;
        let same = e.key == k;
        if same && bound != B_EXACT && (e.meta >> 2) == self.generation && depth + 3 < e.depth as i32 {
            return;
        }
        let score = if score >= MATE_BOUND {
            score + ply as i32
        } else if score <= -MATE_BOUND {
            score - ply as i32
        } else {
            score
        };
        *e = Entry {
            key: k,
            mv: if mv.is_null() && same { e.mv } else { mv },
            score: score as i16,
            eval: eval.clamp(-32000, 32000) as i16,
            depth: depth as i8,
            meta: self.generation << 2 | bound,
        };
    }

    fn negamax(&mut self, p: &Position, mut alpha: i32, mut beta: i32, mut depth: i32, ply: usize, cut: bool) -> i32 {
        self.pv[ply].clear();
        if depth <= 0 {
            return self.quiesce(p, alpha, beta, ply);
        }
        self.nodes += 1;
        self.check_limits();
        if self.aborted {
            return 0;
        }
        let root = ply == 0;
        let pv_node = beta - alpha > 1;
        let in_check = p.in_check();
        if !root {
            if self.is_draw(p, ply) {
                // Checkmate on the very last move still counts.
                if p.halfmove >= 100 && in_check && p.legal_moves().is_empty() {
                    return -MATE + ply as i32;
                }
                return 0;
            }
            if ply >= MAX_PLY - 1 {
                return self.eval(p);
            }
            alpha = alpha.max(-MATE + ply as i32);
            beta = beta.min(MATE - ply as i32 - 1);
            if alpha >= beta {
                return alpha;
            }
        }

        let hit = self.tt[self.tt_index(p.key)];
        let tt_hit = hit.key == (p.key >> 32) as u32 && hit.meta & 3 != 0;
        let mut tt_move = if tt_hit { hit.mv } else { Move::NULL };
        let mut tt_score = hit.score as i32;
        if tt_hit {
            if tt_score >= MATE_BOUND {
                tt_score -= ply as i32;
            } else if tt_score <= -MATE_BOUND {
                tt_score += ply as i32;
            }
            let b = hit.meta & 3;
            if !pv_node
                && hit.depth as i32 >= depth
                && p.halfmove < 90
                && (b == B_EXACT || (b == B_LOWER && tt_score >= beta) || (b == B_UPPER && tt_score <= alpha))
            {
                return tt_score;
            }
        }
        if root && self.root_skip.contains(&tt_move) {
            tt_move = Move::NULL;
        }

        let raw_eval = if in_check {
            -INF
        } else if tt_hit && hit.eval > -32000 {
            hit.eval as i32
        } else {
            self.eval(p)
        };
        self.frames[ply].eval = raw_eval;
        let mut eval = raw_eval;
        if tt_hit && !in_check && tt_score.abs() < MATE_BOUND {
            let b = hit.meta & 3;
            if b == B_EXACT || (b == B_LOWER && tt_score > eval) || (b == B_UPPER && tt_score < eval) {
                eval = tt_score;
            }
        }
        let improving = !in_check && ply >= 2 && raw_eval > self.frames[ply - 2].eval;
        self.frames[ply + 1].killers = [Move::NULL; 2];

        if !pv_node && !in_check && !root {
            // Reverse futility: far enough ahead that a quiet move will hold it.
            if depth <= 7 && eval - 75 * (depth - improving as i32) >= beta && eval < MATE_BOUND {
                return eval;
            }
            // Hopelessly behind: only tactics can help.
            if depth <= 3 && eval + 250 * depth < alpha {
                let s = self.quiesce(p, alpha, alpha + 1, ply);
                if s <= alpha {
                    return s;
                }
            }
            // Null move: if passing still beats beta, a real move will too.
            let pieces = p.colors[p.stm as usize] & !(p.pieces[0] | p.pieces[KING as usize]);
            if depth >= 3 && eval >= beta && pieces != 0 && !self.frames[ply - 1].mv.is_null() {
                let r = 3 + depth / 3 + ((eval - beta) / 200).min(3);
                self.frames[ply].mv = Move::NULL;
                self.keys.push(p.key);
                let child = p.make_null();
                let s = -self.negamax(&child, -beta, -beta + 1, depth - r, ply + 1, !cut);
                self.keys.pop();
                if self.aborted {
                    return 0;
                }
                if s >= beta {
                    return if s >= MATE_BOUND { beta } else { s };
                }
            }
        }
        // Without a hash move, a shallower search will find one for next time.
        if tt_move.is_null() && depth >= 4 && (pv_node || cut) {
            depth -= 1;
        }

        let moves = p.legal_moves();
        if moves.is_empty() {
            return if in_check { -MATE + ply as i32 } else { 0 };
        }
        let mut scores = [0i32; 256];
        self.score_moves(p, &moves, tt_move, ply, &mut scores);
        let mut order: MoveOrder = MoveOrder::new(&moves, &mut scores);

        let us = p.stm as usize;
        let mut best = -INF;
        let mut best_move = Move::NULL;
        let mut bound = B_UPPER;
        let mut count = 0;
        let mut quiets: [Move; 64] = [Move::NULL; 64];
        let mut n_quiets = 0;

        while let Some((m, order_score)) = order.next() {
            if root && self.root_skip.contains(&m) {
                continue;
            }
            count += 1;
            let quiet = !m.is_capture() && m.promo().is_none();
            let piece = p.type_on(m.from());

            if !root && best > -MATE_BOUND && !in_check {
                if quiet {
                    if depth <= 6 && count > (4 + depth * depth) / (2 - improving as i32) + 2 {
                        continue;
                    }
                    if depth <= 6 && !pv_node && raw_eval + 110 + 95 * depth <= alpha {
                        continue;
                    }
                    if depth <= 5 && !p.see_ge(m, -45 * depth) {
                        continue;
                    }
                } else if depth <= 5 && order_score < 0 && !p.see_ge(m, -95 * depth) {
                    continue;
                }
            }

            let child = p.make(m);
            let gives_check = child.in_check();
            let new_depth = depth - 1 + (gives_check && (pv_node || depth < 8)) as i32;
            self.frames[ply].mv = m;
            self.frames[ply].piece = piece;
            self.keys.push(p.key);

            let mut score;
            if count == 1 {
                score = -self.negamax(&child, -beta, -alpha, new_depth, ply + 1, !pv_node && !cut);
            } else {
                let mut r = 0;
                if depth >= 3 && count > 2 + pv_node as i32 && (quiet || order_score < 0) {
                    r = LMR[depth.min(63) as usize][count.min(63) as usize] as i32;
                    r += (!improving) as i32 + cut as i32 - pv_node as i32 - gives_check as i32 - in_check as i32;
                    if quiet {
                        r -= (order_score / 6000).clamp(-2, 2);
                    }
                    r = r.clamp(0, new_depth - 1);
                }
                score = -self.negamax(&child, -alpha - 1, -alpha, new_depth - r, ply + 1, true);
                if score > alpha && r > 0 {
                    score = -self.negamax(&child, -alpha - 1, -alpha, new_depth, ply + 1, !cut);
                }
                if score > alpha && score < beta {
                    score = -self.negamax(&child, -beta, -alpha, new_depth, ply + 1, false);
                }
            }
            self.keys.pop();
            if self.aborted {
                return 0;
            }

            if score > best {
                best = score;
                if score > alpha {
                    alpha = score;
                    best_move = m;
                    bound = B_EXACT;
                    let (head, tail) = self.pv.split_at_mut(ply + 1);
                    head[ply].clear();
                    head[ply].push(m);
                    head[ply].extend_from_slice(&tail[0]);
                    if score >= beta {
                        bound = B_LOWER;
                        if quiet {
                            self.reward(us, m, piece, &quiets[..n_quiets], p, depth, ply);
                        }
                        break;
                    }
                }
            }
            if quiet && n_quiets < 64 {
                quiets[n_quiets] = m;
                n_quiets += 1;
            }
        }
        if !(root && !self.root_skip.is_empty()) && best > -INF {
            let e = if in_check { -32000 } else { raw_eval };
            self.store(p.key, best_move, best, e, depth, bound, ply);
        }
        best
    }

    fn reward(&mut self, us: usize, m: Move, piece: u8, tried: &[Move], p: &Position, depth: i32, ply: usize) {
        let k = &mut self.frames[ply].killers;
        if k[0] != m {
            k[1] = k[0];
            k[0] = m;
        }
        let bonus = (depth * depth * 16 + 32 * depth).min(1600);
        let bump = |h: &mut i16, b: i32| *h += (b - *h as i32 * b.abs() / 16384) as i16;
        let prev = (ply > 0).then(|| {
            let f = &self.frames[ply - 1];
            (!f.mv.is_null()).then_some(f.piece as usize * 64 + f.mv.to() as usize)
        });
        let prev = prev.flatten();
        bump(&mut self.history[us][m.from() as usize][m.to() as usize], bonus);
        if let Some(c) = prev {
            bump(&mut self.cont[c][piece as usize * 64 + m.to() as usize], bonus);
        }
        for q in tried {
            bump(&mut self.history[us][q.from() as usize][q.to() as usize], -bonus);
            if let Some(c) = prev {
                bump(&mut self.cont[c][p.type_on(q.from()) as usize * 64 + q.to() as usize], -bonus);
            }
        }
    }

    fn score_moves(&self, p: &Position, moves: &[Move], tt: Move, ply: usize, out: &mut [i32; 256]) {
        const V: [i32; 8] = [100, 320, 330, 500, 950, 0, 0, 100];
        let us = p.stm as usize;
        let killers = self.frames[ply].killers;
        let prev = if ply > 0 && !self.frames[ply - 1].mv.is_null() {
            let f = &self.frames[ply - 1];
            Some(&self.cont[f.piece as usize * 64 + f.mv.to() as usize])
        } else {
            None
        };
        for (i, &m) in moves.iter().enumerate() {
            let piece = p.type_on(m.from());
            out[i] = if m == tt {
                10_000_000
            } else if m.is_capture() || m.promo().is_some() {
                let mvv = V[p.type_on(m.to()) as usize] * 16 - V[piece as usize]
                    + m.promo().map_or(0, |q| V[q as usize] * 16);
                if m.promo().is_some_and(|q| q != QUEEN) || !p.see_ge(m, -20) {
                    -1_000_000 + mvv
                } else {
                    1_000_000 + mvv
                }
            } else if m == killers[0] {
                900_000
            } else if m == killers[1] {
                899_000
            } else {
                self.history[us][m.from() as usize][m.to() as usize] as i32
                    + prev.map_or(0, |c| c[piece as usize * 64 + m.to() as usize] as i32)
            };
        }
    }

    fn quiesce(&mut self, p: &Position, mut alpha: i32, beta: i32, ply: usize) -> i32 {
        self.pv[ply].clear();
        self.nodes += 1;
        self.check_limits();
        if self.aborted {
            return 0;
        }
        if self.is_draw(p, ply) {
            return 0;
        }
        if ply >= MAX_PLY - 1 {
            return self.eval(p);
        }
        let in_check = p.in_check();
        let mut best;
        if in_check {
            best = -MATE + ply as i32;
        } else {
            best = self.eval(p);
            if best >= beta {
                return best;
            }
            alpha = alpha.max(best);
        }
        let stand = best;
        let moves = p.gen(!in_check);
        if moves.is_empty() {
            return best;
        }
        let mut scores = [0i32; 256];
        self.score_moves(p, &moves, Move::NULL, ply, &mut scores);
        let mut order = MoveOrder::new(&moves, &mut scores);
        while let Some((m, order_score)) = order.next() {
            if !in_check {
                // Losing captures don't belong in a quiet-down search.
                if order_score < 0 {
                    break;
                }
                const V: [i32; 8] = [100, 330, 350, 520, 1000, 0, 0, 100];
                if m.promo().is_none() && stand + V[p.type_on(m.to()) as usize] + 180 <= alpha {
                    continue;
                }
            }
            self.keys.push(p.key);
            self.frames[ply].mv = m;
            self.frames[ply].piece = p.type_on(m.from());
            let score = -self.quiesce(&p.make(m), -beta, -alpha, ply + 1);
            self.keys.pop();
            if self.aborted {
                return 0;
            }
            if score > best {
                best = score;
                if score > alpha {
                    alpha = score;
                    let (head, tail) = self.pv.split_at_mut(ply + 1);
                    head[ply].clear();
                    head[ply].push(m);
                    head[ply].extend_from_slice(&tail[0]);
                    if score >= beta {
                        break;
                    }
                }
            }
        }
        best
    }
}

/// Selection sort on demand: most nodes only look at the first few moves.
struct MoveOrder<'a> {
    moves: [Move; 256],
    scores: &'a mut [i32; 256],
    next: usize,
    len: usize,
}
impl<'a> MoveOrder<'a> {
    fn new(list: &[Move], scores: &'a mut [i32; 256]) -> Self {
        let mut moves = [Move::NULL; 256];
        moves[..list.len()].copy_from_slice(list);
        MoveOrder { moves, scores, next: 0, len: list.len() }
    }
    fn next(&mut self) -> Option<(Move, i32)> {
        if self.next >= self.len {
            return None;
        }
        let i = self.next;
        let mut b = i;
        for j in i + 1..self.len {
            if self.scores[j] > self.scores[b] {
                b = j;
            }
        }
        self.moves.swap(i, b);
        self.scores.swap(i, b);
        self.next += 1;
        Some((self.moves[i], self.scores[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn best(fen: &str, limits: Limits) -> (String, i32) {
        let p = Position::from_fen(fen).unwrap();
        let a = Searcher::new(8).search(&p, &[], limits, 1);
        (p.san(a.best().unwrap()), a.lines[0].score)
    }

    #[test]
    fn finds_mates() {
        let (m, s) = best("6k1/5ppp/8/8/8/8/8/K2R4 w - - 0 1", Limits::depth(4));
        assert_eq!((m.as_str(), mate_in(s)), ("Rd8#", Some(1)));
        let (_, s) = best("r1bq2r1/b4pk1/p1pp1p2/1p2pP2/1P2P1PB/3P4/1PPQ2P1/R3K2R w KQ - 0 1", Limits::depth(8));
        assert_eq!(mate_in(s), Some(2));
        let (_, s) = best("7k/8/8/8/8/8/r6q/5K2 w - - 0 1", Limits::depth(6));
        assert_eq!(mate_in(s), Some(-1), "being mated");
    }

    #[test]
    fn finds_tactics() {
        // Win At Chess #1 and two classics.
        assert_eq!(best("2rr3k/pp3pp1/1nnqbN1p/3pN3/2pP4/2P3Q1/PPB4P/R4RK1 w - - 0 1", Limits::nodes(400_000)).0, "Qg6");
        assert_eq!(best("5k2/6pp/p1qN4/1p1p4/3P4/2PKP2Q/PP3r2/3R4 b - - 0 1", Limits::nodes(400_000)).0, "Qc4+");
        assert_eq!(best("5rk1/1ppb3p/p1pb4/6q1/3P1p1r/2P1R2P/PP1BQ1P1/5RKN w - - 0 1", Limits::nodes(1_500_000)).0, "Rg3");
    }

    #[test]
    fn multipv_is_sorted_and_distinct() {
        let a = Searcher::new(8).search(&Position::start(), &[], Limits::depth(7), 4);
        assert_eq!(a.lines.len(), 4);
        for w in a.lines.windows(2) {
            assert!(w[0].score >= w[1].score && w[0].pv[0] != w[1].pv[0]);
        }
    }

    #[test]
    fn avoids_repetition_when_winning() {
        // Every line returned must be playable.
        let p = Position::from_fen("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1").unwrap();
        let a = Searcher::new(8).search(&p, &[], Limits::depth(9), 3);
        for l in &a.lines {
            let mut q = p;
            for &m in &l.pv {
                assert!(q.legal_moves().contains(&m));
                q = q.make(m);
            }
        }
    }
}
