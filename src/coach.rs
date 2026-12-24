//! The coach: grades a move from two engine analyses and explains, in plain
//! words, what went wrong and what the better move was for.

use crate::board::*;
use crate::eval::is_passed;
use crate::openings;
use crate::search::{mate_in, Analysis};
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, PartialEq, Eq, Debug, Serialize, Deserialize, PartialOrd, Ord, Hash)]
pub enum Grade {
    Brilliant,
    Great,
    Best,
    Excellent,
    Good,
    Book,
    Forced,
    Inaccuracy,
    Miss,
    Mistake,
    Blunder,
}

impl Grade {
    pub const ALL: [Grade; 11] = [
        Grade::Brilliant,
        Grade::Great,
        Grade::Best,
        Grade::Excellent,
        Grade::Good,
        Grade::Book,
        Grade::Forced,
        Grade::Inaccuracy,
        Grade::Miss,
        Grade::Mistake,
        Grade::Blunder,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Grade::Brilliant => "Brilliant",
            Grade::Great => "Great move",
            Grade::Best => "Best move",
            Grade::Excellent => "Excellent",
            Grade::Good => "Good",
            Grade::Book => "Book move",
            Grade::Forced => "Forced",
            Grade::Inaccuracy => "Inaccuracy",
            Grade::Miss => "Missed chance",
            Grade::Mistake => "Mistake",
            Grade::Blunder => "Blunder",
        }
    }
    /// Worth stopping the game for.
    pub fn is_error(self) -> bool {
        matches!(self, Grade::Miss | Grade::Mistake | Grade::Blunder)
    }
}

/// Everything the coach has to say about one move.
#[derive(Clone, Debug)]
pub struct Report {
    pub grade: Grade,
    /// Mover's winning chances (0-100) had they played the best move / as played.
    pub win_best: f64,
    pub win_played: f64,
    /// Centipawns after the move, from White's side (mates near +-30000).
    pub white_score: i32,
    pub best: Move,
    pub best_line: Vec<Move>,
    /// How the opponent should answer the move that was played.
    pub reply_line: Vec<Move>,
    /// What happened, without giving away the better move.
    pub text: String,
    /// The better move and what it does (empty when the move was fine).
    pub better: String,
}

/// Winning chances in percent for a centipawn score.
pub fn win_pct(score: i32) -> f64 {
    if let Some(m) = mate_in(score) {
        return if m > 0 { 100.0 } else { 0.0 };
    }
    let cp = score.clamp(-1500, 1500) as f64;
    50.0 + 50.0 * (2.0 / (1.0 + (-0.003_682_08 * cp).exp()) - 1.0)
}

/// Accuracy (0-100) of a single move from the winning chances it gave away.
pub fn move_accuracy(win_best: f64, win_played: f64) -> f64 {
    let loss = (win_best - win_played).max(0.0);
    (103.1668 * (-0.04354 * loss).exp() - 3.1669).clamp(0.0, 100.0)
}

pub fn game_accuracy(moves: &[f64]) -> Option<f64> {
    if moves.is_empty() {
        return None;
    }
    // Blend of mean and harmonic mean, so single disasters still show.
    let n = moves.len() as f64;
    let mean = moves.iter().sum::<f64>() / n;
    let harm = n / moves.iter().map(|a| 1.0 / a.max(5.0)).sum::<f64>();
    Some((mean + harm) / 2.0)
}

pub fn format_score(white: i32) -> String {
    match mate_in(white) {
        Some(0) => "#".into(),
        Some(m) => format!("{}M{}", if white < 0 { "-" } else { "" }, m.abs()),
        None => format!("{:+.1}", white as f64 / 100.0),
    }
}

const VALUE: [i32; 8] = [1, 3, 3, 5, 9, 100, 0, 0];

pub fn piece_name(pt: u8) -> &'static str {
    ["pawn", "knight", "bishop", "rook", "queen", "king"][pt as usize]
}

fn color_name(c: u8) -> &'static str {
    if c == WHITE { "White" } else { "Black" }
}

fn at(p: &Position, s: u8) -> String {
    format!("{} on {}", piece_name(p.type_on(s)), sq_name(s))
}

fn material(p: &Position, color: u8) -> i32 {
    (0..5).map(|t| VALUE[t] * p.of(color, t as u8).count_ones() as i32).sum()
}

/// Play out a line and write it as "12. Nf3 Nc6 13. d4".
pub fn line_text(p: &Position, line: &[Move], max: usize) -> String {
    let mut p = *p;
    let mut s = String::new();
    for (i, &m) in line.iter().take(max).enumerate() {
        if !p.legal_moves().contains(&m) {
            break;
        }
        if i > 0 {
            s.push(' ');
        }
        if p.stm == WHITE {
            s += &format!("{}. ", p.fullmove);
        } else if i == 0 {
            s += &format!("{}... ", p.fullmove);
        }
        s += &p.san(m);
        p = p.make(m);
    }
    s
}

/// Material the side to move gains (in pawns) by following `line`, measured
/// once captures have died down.
fn line_gain(p: &Position, line: &[Move]) -> i32 {
    let us = p.stm;
    let base = material(p, us) - material(p, us ^ 1);
    let mut q = *p;
    let mut gain = 0;
    for (i, &m) in line.iter().take(10).enumerate() {
        if !q.legal_moves().contains(&m) {
            break;
        }
        q = q.make(m);
        let next_takes = line.get(i + 1).is_some_and(|n| n.is_capture());
        if !next_takes {
            gain = material(&q, us) - material(&q, us ^ 1) - base;
        }
    }
    gain
}

fn gain_words(points: i32) -> &'static str {
    match points {
        1 => "a pawn",
        2 => "two pawns",
        3 => "a piece",
        4 => "a piece and a pawn",
        5 => "a rook",
        6 => "two pieces",
        7 | 8 => "a lot of material",
        _ => "the queen's worth of material",
    }
}

/// A geometric idea created by a piece that has just moved.
#[derive(Clone, Debug, PartialEq)]
pub enum Motif {
    Fork(Vec<u8>),
    /// front piece, piece behind it
    Pin(u8, u8),
    Skewer(u8, u8),
    /// attacker that was uncovered, target
    Discovered(u8, u8),
}

/// Would taking the piece on `s` win something for `by`?
fn is_loose(p: &Position, s: u8, by_value: i32) -> bool {
    let (c, pt) = p.piece_on(s).unwrap();
    let defended = p.attackers(s, p.occ()) & p.colors[c as usize] != 0;
    pt == KING || VALUE[pt as usize] > by_value || !defended
}

/// What does `m` do tactically? Looks at the position after the move.
pub fn motif(p: &Position, m: Move) -> Option<Motif> {
    let us = p.stm;
    let them = us ^ 1;
    let after = p.make(m);
    let occ = after.occ();
    let s = m.to();
    let pt = after.type_on(s);
    let enemy = after.colors[them as usize];
    let big = enemy & !after.pieces[PAWN as usize];

    // If the piece can simply be taken, it isn't really forking anything.
    let mut opp_view = after;
    if after.stm != them {
        opp_view = after.make_null();
    }
    let hanging = opp_view.gen(true).iter().any(|c| c.to() == s && opp_view.see_ge(*c, 100));
    if hanging {
        return None;
    }

    let targets: Vec<u8> = Bits(piece_attacks(pt, us, s, occ) & big)
        .filter(|&t| is_loose(&after, t, VALUE[pt as usize]))
        .collect();
    if targets.len() >= 2 {
        return Some(Motif::Fork(targets));
    }

    if (BISHOP..=QUEEN).contains(&pt) {
        for front in Bits(piece_attacks(pt, us, s, occ) & big) {
            let ray = line(s, front);
            let through = piece_attacks(pt, us, s, occ ^ bb(front)) & ray & big & !bb(front);
            for back in Bits(through) {
                // `back` must be on the far side of `front`.
                if between(s, back) & bb(front) == 0 {
                    continue;
                }
                let (f, b) = (VALUE[after.type_on(front) as usize], VALUE[after.type_on(back) as usize]);
                let me = VALUE[pt as usize];
                if b > f && b > me {
                    return Some(Motif::Pin(front, back));
                }
                if f > b && f > me && is_loose(&after, back, me) {
                    return Some(Motif::Skewer(front, back));
                }
            }
        }
    }

    // A slider behind the square we left.
    for a in Bits(after.colors[us as usize] & !bb(s)) {
        let apt = after.type_on(a);
        if !(BISHOP..=QUEEN).contains(&apt) {
            continue;
        }
        let new = piece_attacks(apt, us, a, occ) & !piece_attacks(apt, us, a, p.occ());
        for t in Bits(new & big) {
            if between(a, t) & bb(m.from()) != 0 && is_loose(&after, t, VALUE[apt as usize]) {
                return Some(Motif::Discovered(a, t));
            }
        }
    }
    None
}

fn join(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [a] => a.clone(),
        [rest @ .., last] => format!("{} and {}", rest.join(", "), last),
    }
}

/// "forks your king and rook" - `whose` is "your" or "the".
fn motif_words(after: &Position, mo: &Motif, whose: &str) -> String {
    let nm = |s: u8| piece_name(after.type_on(s)).to_string();
    match mo {
        Motif::Fork(t) => {
            let mut t = t.clone();
            t.sort_by_key(|&s| -VALUE[after.type_on(s) as usize]);
            t.truncate(3);
            let names: Vec<String> = t.iter().map(|&s| nm(s)).collect();
            if names.len() == 2 && names[0] == names[1] {
                format!("forks {} two {}s", if whose == "your" { "your" } else { "the" }, names[0])
            } else {
                format!("forks {whose} {}", join(&names))
            }
        }
        Motif::Pin(f, b) => format!("pins {whose} {} to the {}", at(after, *f), nm(*b)),
        Motif::Skewer(f, b) => {
            format!("skewers {whose} {}: when it moves, the {} falls", nm(*f), at(after, *b))
        }
        Motif::Discovered(a, t) => {
            format!("uncovers an attack from the {} on {whose} {}", nm(*a), at(after, *t))
        }
    }
}

/// Which capture (if any) does the side to move have that wins material outright?
/// Quiet promotions are left out: there is no piece on the target square to name.
pub fn winning_capture(p: &Position) -> Option<Move> {
    let caps = p.gen(true);
    let mut best: Option<(i32, Move)> = None;
    for &c in caps.iter().filter(|c| c.is_capture() && !c.is_ep()) {
        for t in [900, 480, 300, 200, 100] {
            if p.see_ge(c, t) {
                if best.is_none_or(|b| t > b.0) {
                    best = Some((t, c));
                }
                break;
            }
        }
    }
    best.map(|b| b.1)
}

fn mate_in_one(p: &Position) -> Option<Move> {
    p.legal_moves().iter().copied().find(|&m| {
        let a = p.make(m);
        a.in_check() && a.legal_moves().is_empty()
    })
}

/// If the side to move did nothing, what would the opponent do to them?
pub fn threat_against_mover(p: &Position) -> Option<(Move, String)> {
    if p.in_check() {
        return None;
    }
    let opp = p.make_null();
    if let Some(m) = mate_in_one(&opp) {
        return Some((m, format!("{} is threatening checkmate with {}.", color_name(opp.stm), opp.san(m))));
    }
    if let Some(c) = winning_capture(&opp).filter(|&c| opp.see_ge(c, 200)) {
        return Some((c, format!("Your {} is under attack.", at(p, c.to()))));
    }
    let c = opp.gen(true).iter().copied().find(|&c| c.promo().is_some() && !c.is_capture() && opp.see_ge(c, 200))?;
    Some((c, format!("{} is about to promote a pawn on {}.", color_name(opp.stm), sq_name(c.to()))))
}

/// Why is `m` a good move? Completes the sentence "Nf3 ..." .
pub fn idea(p: &Position, m: Move, line: &[Move], score: i32) -> String {
    let us = p.stm;
    let pt = p.type_on(m.from());
    let after = p.make(m);
    if let Some(n) = mate_in(score) {
        if n == 1 {
            return "is checkmate".into();
        }
        if n > 0 {
            return format!("forces checkmate in {n}");
        }
    }
    let gain = line_gain(p, line);
    if let Some(q) = m.promo() {
        return format!("promotes to a {}", piece_name(q));
    }
    let mo = motif(p, m);
    if m.is_capture() {
        let victim = if m.is_ep() { PAWN } else { p.type_on(m.to()) };
        let guarded = p.attackers(m.to(), p.occ()) & p.colors[us as usize ^ 1] != 0;
        let name = piece_name(victim);
        if p.see_ge(m, 100) {
            return if victim == PAWN {
                if guarded { "wins a pawn".into() } else { "picks up an undefended pawn".into() }
            } else if !guarded {
                // Right after a capture this may just be taking back.
                format!("{} the undefended {name}", if p.halfmove == 0 { "takes" } else { "wins" })
            } else if VALUE[victim as usize] > VALUE[pt as usize] {
                format!("wins the {name} for {} {}", if pt == PAWN { "just a" } else { "a" }, piece_name(pt))
            } else {
                format!("wins the {name}")
            };
        }
        if let Some(mo) = &mo {
            return format!("takes the {name} and {}", motif_words(&after, mo, "the"));
        }
        if gain >= 2 && gain < 20 {
            return format!("looks like a sacrifice, but it wins back {} with interest", gain_words(gain));
        }
        if !p.see_ge(m, -60) {
            return format!("gives up material on {} for a strong attack", sq_name(m.to()));
        }
        return format!("trades off the {name}");
    }
    if let Some(mo) = &mo {
        return motif_words(&after, mo, "the");
    }
    if gain >= 2 && gain < 20 {
        let how = if after.in_check() { "gives check and" } else { "sets up a tactic that" };
        return format!("{how} wins {}", gain_words(gain));
    }
    if p.in_check() {
        return if pt == KING { "gets the king out of check" } else { "deals with the check" }.into();
    }
    // Was something of ours en prise that this move rescues?
    if let Some((threat, _)) = threat_against_mover(p) {
        let still = after.gen(true).iter().any(|c| c.to() == threat.to() && after.see_ge(*c, 200));
        if threat.promo().is_some() && !threat.is_capture() {
            return "stops the pawn from promoting".into();
        }
        if threat.to() == m.from() {
            return format!("moves the attacked {} to safety", piece_name(pt));
        }
        if mate_in_one(&p.make_null()).is_some() && mate_in_one(&after).is_none() {
            return "stops the threat of checkmate".into();
        }
        if !still && p.type_on(threat.to()) != NONE {
            return format!("protects the {}", at(p, threat.to()));
        }
    }
    if m.is_castle() {
        return "gets the king to safety and brings a rook into the game".into();
    }
    if !after.in_check() {
        let next = after.make_null();
        if let Some(t) = mate_in_one(&next) {
            return format!("threatens checkmate with {}", next.san(t));
        }
        if let Some(t) = winning_capture(&next) {
            let new_threat = !p.see_ge_safe(t, 200) && next.see_ge(t, 200);
            if new_threat {
                return format!("attacks the {}", at(&after, t.to()));
            }
        }
    }
    let home = if us == WHITE { 0 } else { 7 };
    let r = if us == WHITE { rank_of(m.to()) } else { 7 - rank_of(m.to()) };
    let endgame = material(p, WHITE) + material(p, BLACK) <= 26;
    match pt {
        KNIGHT | BISHOP if rank_of(m.from()) == home => format!("develops the {}", piece_name(pt)),
        PAWN if is_passed(p, us, m.from()) && r >= 3 => "pushes the passed pawn closer to promotion".into(),
        PAWN if (2..=3).contains(&r) && (2..=5).contains(&file_of(m.to())) && p.fullmove <= 15 => {
            "claims space in the center".into()
        }
        ROOK if FILE_A << file_of(m.to()) & p.of(us, PAWN) == 0 && file_of(m.to()) != file_of(m.from()) => {
            "puts the rook on an open file".into()
        }
        KING if endgame => "brings the king into play, which matters in the endgame".into(),
        KNIGHT | BISHOP | ROOK | QUEEN => {
            let count = |q: &Position, s: u8| (piece_attacks(pt, us, s, q.occ()) & !q.colors[us as usize]).count_ones();
            if after.in_check() {
                format!("gives check and activates the {}", piece_name(pt))
            } else if count(&after, m.to()) >= count(p, m.from()) + 2 {
                format!("puts the {} on a more active square", piece_name(pt))
            } else {
                format!("improves the {} and keeps everything covered", piece_name(pt))
            }
        }
        PAWN if after.in_check() => "gives check and gains time".into(),
        PAWN if r >= 3 => "gains space and limits the enemy pieces".into(),
        PAWN => "makes the position more solid".into(),
        _ => "puts the king on a better square".into(),
    }
}

/// Explain what the opponent gets after a bad move.
fn why_bad(p: &Position, played: Move, after: &Position, line: &[Move], score_for_opp: i32, win_best: f64, best: Move) -> String {
    let us = p.stm;
    let Some(&reply) = line.first() else { return String::new() };
    let reply_san = after.san(reply);
    let san = p.san(played);
    if let Some(n) = mate_in(score_for_opp) {
        if n == 1 {
            return format!("This allows checkmate on the spot: {reply_san}.");
        }
        if n > 0 {
            return format!("This lets your opponent force checkmate in {n}, starting with {reply_san}.");
        }
    }
    let after_reply = after.make(reply);
    if let (Some(q), false) = (reply.promo(), reply.is_capture()) {
        return format!("This lets a pawn through: {reply_san} makes a new {}.", piece_name(q));
    }
    if reply.is_capture() && after.see_ge(reply, 100) {
        let s = reply.to();
        let victim = if reply.is_ep() { PAWN } else { after.type_on(s) };
        let name = piece_name(victim);
        let guarded = after.attackers(s, after.occ()) & after.colors[us as usize] != 0;
        let taker = piece_name(after.type_on(reply.from()));
        if s == played.to() {
            let was_capture = played.is_capture() && p.type_on(played.to()) != NONE;
            if was_capture && p.see_ge(played, -20) {
                let got = piece_name(p.type_on(played.to()));
                return if got == name {
                    format!("Trading {name}s with {san} helps your opponent here.")
                } else {
                    format!("Trading your {name} for that {got} helps your opponent here.")
                };
            }
            return if was_capture {
                let got = piece_name(p.type_on(played.to()));
                format!("The {got} on {} was protected. After {reply_san} you have given up a {name} for a {got}.", sq_name(s))
            } else if !guarded {
                format!("Your {name} isn't protected on {}, so {reply_san} just takes it.", sq_name(s))
            } else {
                format!("Your {name} on {} can be taken by a {taker}: {reply_san}.", sq_name(s))
            };
        }
        // Was the same capture already there before we moved?
        let before = p.make_null();
        let already = !p.in_check()
            && before.legal_moves().iter().any(|c| c.from() == reply.from() && c.to() == s && before.see_ge(*c, 100));
        let place = sq_name(s);
        if already {
            return format!("Your {name} on {place} was already under attack, and this leaves it there. {reply_san} wins it.");
        }
        let used_to_guard = piece_attacks(p.type_on(played.from()), us, played.from(), p.occ()) & bb(s) != 0;
        if used_to_guard {
            return format!(
                "Your {} was protecting the {name} on {place}. Now {reply_san} wins it.",
                piece_name(p.type_on(played.from()))
            );
        }
        if between(reply.from(), s) & bb(played.from()) != 0 {
            return format!("Moving that piece opened a line to your {name} on {place}, and {reply_san} wins it.");
        }
        return format!("This leaves your {name} on {place} hanging: {reply_san} wins it.");
    }
    let gain = line_gain(after, line);
    let cost = if (1..20).contains(&gain) { format!(" It costs you {}.", gain_words(gain)) } else { String::new() };
    if let Some(mo) = motif(after, reply) {
        return format!("{reply_san} {}.{cost}", motif_words(&after_reply, &mo, "your"));
    }
    if gain >= 1 && gain < 20 {
        return format!("After {reply_san} you end up losing {}.", gain_words(gain));
    }

    if win_best >= 75.0 && win_best - win_pct(-score_for_opp) > 10.0 {
        return format!("You were winning here, but this lets it slip. After {reply_san} your opponent is back in the game.");
    }

    if best.is_capture() && p.see_ge(best, 100) {
        return "There was something to win here, and this passes it up.".into();
    }

    // Nothing concrete is lost, so look for a positional reason.
    let pt = p.type_on(played.from());
    let rights = |q: &Position| q.castling >> (us * 2) & 3;
    if rights(p) != 0 && rights(after) == 0 && !played.is_castle() {
        return "This gives up your right to castle, so your king stays in the middle.".into();
    }
    if p.fullmove <= 10 {
        if pt == QUEEN {
            return "Your queen is out early, and your opponent can gain time by attacking it.".into();
        }
        let home = if us == WHITE { 0 } else { 7 };
        if (pt == KNIGHT || pt == BISHOP) && rank_of(played.from()) != home {
            return "That moves the same piece again while others are still waiting to come out.".into();
        }
        if pt == PAWN && !(2..=5).contains(&file_of(played.from())) {
            return "A pawn move on the side doesn't help you develop or fight for the center.".into();
        }
    }
    if pt == PAWN && !p.in_check() {
        let k = p.king(us);
        if (file_of(k) as i32 - file_of(played.from()) as i32).abs() <= 1 && !(3..=4).contains(&file_of(k)) {
            return "Pushing that pawn loosens the cover around your king.".into();
        }
    }
    format!("It gives your opponent an easier game after {reply_san}.")
}

/// Grade `played`. `before` is the analysis of `p` (two lines if possible),
/// `after` the analysis of the resulting position (None if the game is over).
pub fn judge(p: &Position, played: Move, before: &Analysis, after: Option<&Analysis>) -> Report {
    let us = p.stm;
    let q = p.make(played);
    let sign = if us == WHITE { 1 } else { -1 };
    let status = q.status();
    let played_score = match (status, after) {
        (Status::Checkmate, _) => crate::search::MATE,
        (Status::Ongoing, Some(a)) if !a.lines.is_empty() => {
            let s = -a.lines[0].score;
            // One ply further from mate than the child thinks.
            if mate_in(s).is_some() { s - s.signum() } else { s }
        }
        _ => 0,
    };
    let best = before.best().unwrap_or(played);
    let best_score = before.lines.first().map_or(played_score, |l| l.score);
    let win_played = win_pct(played_score);
    let is_best = played == best || status == Status::Checkmate;
    // The two searches can disagree slightly; never report a negative loss.
    let win_best = if is_best { win_played } else { win_pct(best_score).max(win_played) };
    let loss = win_best - win_played;
    let best_line = before.lines.first().map(|l| l.pv.clone()).unwrap_or_default();
    let reply_line = after.and_then(|a| a.lines.first()).map(|l| l.pv.clone()).unwrap_or_default();
    let second = before.lines.get(1).map(|l| win_pct(l.score));
    let missed_mate = !is_best && mate_in(best_score).is_some_and(|m| (1..=3).contains(&m)) && {
        !mate_in(played_score).is_some_and(|m| m > 0)
    };

    // Losing something is a mistake; only a chance passed up counts as a miss.
    let punished = line_gain(&q, &reply_line) >= 1 || mate_in(played_score).is_some_and(|m| m < 0);
    let recapture = played.is_capture() && p.halfmove == 0;
    let grade = if status == Status::Checkmate {
        Grade::Best
    } else if p.legal_moves().len() == 1 {
        Grade::Forced
    } else if openings::is_known(&q) && loss < 10.0 {
        Grade::Book
    } else if loss > 10.0 && win_best >= 70.0 && win_played >= 45.0 && !punished {
        Grade::Miss
    } else if loss > 20.0 {
        Grade::Blunder
    } else if loss > 10.0 {
        Grade::Mistake
    } else if loss > 5.0 || missed_mate {
        Grade::Inaccuracy
    } else if is_best || loss < 0.5 {
        let only = second.is_some_and(|s| win_best - s > 15.0);
        let offered = Bits(q.colors[us as usize] & !q.pieces[PAWN as usize] & !q.pieces[KING as usize])
            .any(|s| q.gen(true).iter().any(|c| c.to() == s && q.see_ge(*c, 200)));
        let was_loose = !p.in_check() && winning_capture(&p.make_null()).is_some_and(|c| p.make_null().see_ge(c, 200));
        let took = if played.is_capture() { VALUE[p.type_on(played.to()) as usize] } else { 0 };
        if is_best && offered && !was_loose && took < 3 && win_played >= 50.0 && second.is_some_and(|s| s < 97.0 && win_best - s > 5.0) {
            Grade::Brilliant
        } else if is_best && only && !recapture && !p.in_check() {
            Grade::Great
        } else {
            Grade::Best
        }
    } else if loss > 2.0 {
        Grade::Good
    } else {
        Grade::Excellent
    };

    let san = p.san(played);
    let best_san = p.san(best);
    let better = |lead: &str| format!("{lead} {best_san}, which {}.", idea(p, best, &best_line, best_score));
    let none = String::new;
    let (text, better) = match grade {
        _ if status == Status::Checkmate => ("Checkmate! Well played.".into(), none()),
        _ if status == Status::Stalemate && win_best > 80.0 => (
            "That's stalemate: your opponent has no legal move, so a winning game ends in a draw.".into(),
            better("Better was"),
        ),
        Grade::Book => match openings::name(&q) {
            Some(n) => (format!("{n}. A well-known opening move."), none()),
            None => ("A well-known opening move.".into(), none()),
        },
        Grade::Forced => ("The only legal move.".into(), none()),
        Grade::Brilliant => {
            (format!("You gave up material and it works. {san} {}.", idea(p, played, &best_line, best_score)), none())
        }
        Grade::Great => (
            format!("The only move that keeps your position together. {san} {}.", idea(p, played, &best_line, best_score)),
            none(),
        ),
        Grade::Best => {
            let line: &[Move] = if played == best { &best_line } else { &[] };
            (format!("{san} {}.", idea(p, played, line, played_score)), none())
        }
        Grade::Excellent | Grade::Good => (format!("{san} is fine."), better("Slightly better was")),
        Grade::Miss => {
            let what = if missed_mate {
                "You missed a forced checkmate."
            } else {
                "You had something much stronger here, and the chance is gone for now."
            };
            (what.into(), better("The chance was"))
        }
        Grade::Inaccuracy if missed_mate => ("You missed a forced checkmate.".into(), better("It started with")),
        Grade::Inaccuracy | Grade::Mistake | Grade::Blunder => {
            (why_bad(p, played, &q, &reply_line, -played_score, win_best, best), better("Better was"))
        }
    };

    Report {
        grade,
        win_best,
        win_played,
        white_score: played_score * sign,
        best,
        best_line,
        reply_line,
        text,
        better,
    }
}
/// First hint: point at the piece without giving away the move.
pub fn hint(p: &Position, a: &Analysis) -> Option<String> {
    let l = a.lines.first()?;
    let m = *l.pv.first()?;
    let nudge = if mate_in(l.score).is_some_and(|n| n > 0) {
        "There's a forced checkmate here."
    } else if p.see_ge(m, 100) && m.is_capture() {
        "Something can be taken for free."
    } else {
        match motif(p, m) {
            Some(Motif::Fork(_)) => "Look for a double attack.",
            Some(Motif::Pin(..)) => "Look for a pin.",
            Some(Motif::Skewer(..)) => "Look for a skewer.",
            Some(Motif::Discovered(..)) => "Look for a discovered attack.",
            None if threat_against_mover(p).is_some() => "Check what your opponent is threatening first.",
            None if m.is_castle() => "Think about your king's safety.",
            None => "No fireworks here, just a good solid move.",
        }
    };
    Some(format!("{nudge} Look at your {}.", at(p, m.from())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::{Limits, Searcher};

    fn report(fen: &str, uci: &str) -> Report {
        let p = Position::from_fen(fen).unwrap();
        let m = p.parse_uci(uci).unwrap();
        let mut s = Searcher::new(8);
        let a = s.search(&p, &[], Limits::nodes(200_000), 2);
        let q = p.make(m);
        let b = s.search(&q, &[p.key], Limits::nodes(200_000), 1);
        judge(&p, m, &a, (!b.lines.is_empty()).then_some(&b))
    }

    #[test]
    fn hanging_a_piece() {
        // White plays Nf3-e5?? into d6xe5.
        let r = report("rnbqkbnr/ppp2ppp/3pp3/8/3PP3/5N2/PPP2PPP/RNBQKB1R w KQkq - 0 4", "f3e5");
        assert_eq!(r.grade, Grade::Blunder);
        assert!(r.text.contains("Your knight") && r.text.contains("dxe5"), "{}", r.text);
    }

    #[test]
    fn walking_into_mate() {
        let r = report("rnbqkbnr/pppp1ppp/8/4p3/8/5P2/PPPPP1PP/RNBQKBNR w KQkq - 0 2", "g2g4");
        assert_eq!(r.grade, Grade::Blunder);
        assert!(r.text.contains("Qh4#"), "{}", r.text);
    }

    #[test]
    fn missing_mate() {
        let r = report("6k1/5ppp/8/8/8/8/5PPP/3RR1K1 w - - 0 1", "g1f1");
        assert!(r.grade >= Grade::Inaccuracy && r.text.contains("checkmate"), "{:?} {}", r.grade, r.text);
    }

    #[test]
    fn delivering_mate_and_book() {
        let r = report("6k1/5ppp/8/8/8/8/5PPP/3RR1K1 w - - 0 1", "d1d8");
        assert_eq!(r.grade, Grade::Best);
        let r = report(START_FEN, "e2e4");
        assert_eq!(r.grade, Grade::Book);
        assert!(r.text.contains("King's Pawn"));
    }

    #[test]
    fn stalemate_is_called_out() {
        let r = report("7k/8/6K1/8/8/8/8/5Q2 w - - 0 1", "f1f7");
        assert!(r.text.contains("stalemate"), "{:?} {}", r.grade, r.text);
        assert!(r.grade.is_error());
    }

    #[test]
    fn removing_the_defender() {
        // The knight on f3 guards the bishop on h4.
        let r = report("rnb1k2r/ppppbppp/8/8/7B/5N2/PPP1PPPP/RN2KB1R w KQkq - 0 5", "f3d4");
        assert!(r.text.contains("was protecting the bishop on h4"), "{:?} {}", r.grade, r.text);
    }

    #[test]
    fn motifs() {
        let p = |f: &str| Position::from_fen(f).unwrap();
        let q = p("r3k3/8/8/3N4/8/8/8/4K3 w - - 0 1");
        assert!(matches!(motif(&q, q.parse_uci("d5c7").unwrap()), Some(Motif::Fork(_))));
        let q = p("4k3/8/2n5/8/8/8/8/4KB2 w - - 0 1");
        assert!(matches!(motif(&q, q.parse_uci("f1b5").unwrap()), Some(Motif::Pin(..))));
        let q = p("4q3/8/8/4k3/8/8/8/K6R w - - 0 1");
        assert!(matches!(motif(&q, q.parse_uci("h1e1").unwrap()), Some(Motif::Skewer(..))));
    }

    #[test]
    fn promotion_threats_and_trades() {
        // Black threatens b1=Q; no piece stands on b1 to name.
        let p = Position::from_fen("6k1/5ppp/8/8/8/8/1p3PPP/4R1K1 w - - 0 1").unwrap();
        let q = Position::from_fen("6k1/5ppp/8/8/8/6P1/1p3P1P/6K1 w - - 0 1").unwrap();
        assert!(threat_against_mover(&q).unwrap().1.contains("promote"));
        idea(&p, p.parse_uci("e1b1").unwrap(), &[], 0);
        // Bxc6 dxc6 is a trade, not a hanging bishop.
        let r = report("r1bq1bnr/pppp1kpp/2n5/1B2pp2/1P1P4/2P1P2N/P4PPP/RNBQK2R w KQ - 1 7", "b5c6");
        assert!(!r.text.contains("just takes"), "{}", r.text);
    }

    /// Every comment on a few hundred random positions must come out without panicking.
    #[test]
    fn comments_never_panic() {
        let mut s = Searcher::new(4);
        let mut seed = 3;
        for _ in 0..60 {
            let mut p = Position::start();
            for ply in 0..160 {
                let moves = p.legal_moves();
                if p.status() != Status::Ongoing {
                    break;
                }
                let m = moves[splitmix(&mut seed) as usize % moves.len()];
                if ply % 3 == 0 {
                    let a = s.search(&p, &[], Limits::nodes(1500), 2);
                    let b = s.search(&p.make(m), &[], Limits::nodes(1500), 1);
                    let r = judge(&p, m, &a, (!b.lines.is_empty()).then_some(&b));
                    assert!(!r.text.is_empty());
                    hint(&p, &a);
                    threat_against_mover(&p);
                }
                p = p.make(m);
            }
        }
    }

    #[test]
    fn accuracy_scale() {
        assert!(move_accuracy(60.0, 60.0) > 99.0);
        assert!(move_accuracy(80.0, 30.0) < 15.0);
        assert!(win_pct(0) == 50.0 && win_pct(29_990) == 100.0);
    }
}
