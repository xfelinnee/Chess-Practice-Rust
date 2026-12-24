//! Developer utilities. Not shipped with the app.
//!   devtool bench
//!   devtool import <lichess_db_puzzle.csv.zst> <assets/puzzles.bin> <per 50 rating points>
//!   devtool openings <ms per position> [threads]   check every opening lesson with the engine
//!   devtool match <A> <B> <games> [threads]
//!     players: bot:1500 | sf:1500 | nodes:20000 | weak:depth,slip,careful,sigma | strong:nodes,noise

use chesscore::board::*;
use chesscore::bots::{self, Params};
use chesscore::openings;
use chesscore::search::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

struct Uci {
    child: Child,
    input: ChildStdin,
    out: BufReader<ChildStdout>,
}
impl Uci {
    fn stockfish(elo: u32) -> Uci {
        let path = std::env::var("STOCKFISH").expect("set STOCKFISH to the exe path");
        let mut child =
            Command::new(path).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("start stockfish");
        let input = child.stdin.take().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let mut u = Uci { child, input, out };
        u.send("uci");
        u.wait("uciok");
        u.send("setoption name Hash value 16");
        u.send("setoption name UCI_LimitStrength value true");
        u.send(&format!("setoption name UCI_Elo value {elo}"));
        u.send("isready");
        u.wait("readyok");
        u
    }
    fn send(&mut self, s: &str) {
        writeln!(self.input, "{s}").unwrap();
        self.input.flush().unwrap();
    }
    fn wait(&mut self, prefix: &str) -> String {
        loop {
            let mut l = String::new();
            if self.out.read_line(&mut l).unwrap() == 0 {
                panic!("engine closed");
            }
            if l.starts_with(prefix) {
                return l.trim().to_string();
            }
        }
    }
}
impl Drop for Uci {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

enum Player {
    Bot(Box<Searcher>, Params),
    Sf(Uci),
}
fn player(spec: &str) -> Player {
    let (kind, arg) = spec.split_once(':').expect("kind:arg");
    let nums: Vec<f64> = arg.split(',').map(|x| x.parse().unwrap()).collect();
    let base = Params { depth: 1, slip: 0.0, careful: false, sigma: 0.0, nodes: 0, eval_noise: 0, book_plies: 0 };
    let p = match kind {
        "sf" => return Player::Sf(Uci::stockfish(nums[0] as u32)),
        "bot" => Params { book_plies: 0, ..bots::by_elo(nums[0] as u32).params },
        "nodes" => Params { nodes: nums[0] as u64, eval_noise: 4, ..base },
        "strong" => Params { nodes: nums[0] as u64, eval_noise: nums[1] as i32, ..base },
        "weak" => {
            Params { depth: nums[0] as i32, slip: nums[1], careful: nums[2] > 0.0, sigma: nums[3], ..base }
        }
        _ => panic!("unknown player {spec}"),
    };
    Player::Bot(Box::new(Searcher::new(4)), p)
}
impl Player {
    fn pick(&mut self, start: &str, moves: &[Move], pos: &Position, past: &[u64], rng: &mut u64) -> Move {
        match self {
            Player::Bot(s, p) => bots::choose(s, p, pos, past, moves.len(), rng).unwrap(),
            Player::Sf(u) => {
                let list: Vec<String> = moves.iter().map(|m| m.uci()).collect();
                u.send(&format!("position fen {start} moves {}", list.join(" ")));
                // Limited-strength Stockfish fixes its choice at depth 1 + skill
                // (at most 7 for the ratings used here), so deeper is wasted time.
                u.send("go depth 8");
                let l = u.wait("bestmove");
                pos.parse_uci(l.split(' ').nth(1).unwrap()).expect("legal engine move")
            }
        }
    }
}

/// White's result: 1, 0.5 or 0.
fn play(white: &mut Player, black: &mut Player, opening: &[Move], rng: &mut u64) -> (f64, usize) {
    let mut p = Position::start();
    let start = p.fen();
    let mut moves = Vec::new();
    let mut keys: Vec<u64> = Vec::new();
    for &m in opening {
        keys.push(p.key);
        p = p.make(m);
        moves.push(m);
    }
    loop {
        match p.status() {
            Status::Checkmate => return (if p.stm == WHITE { 0.0 } else { 1.0 }, moves.len()),
            Status::Ongoing => {}
            _ => return (0.5, moves.len()),
        }
        if keys.iter().filter(|&&k| k == p.key).count() >= 2 || moves.len() > 400 {
            return (0.5, moves.len());
        }
        let who = if p.stm == WHITE { &mut *white } else { &mut *black };
        let m = who.pick(&start, &moves, &p, &keys, rng);
        keys.push(p.key);
        moves.push(m);
        p = p.make(m);
    }
}

fn run_match(a: &str, b: &str, games: usize, threads: usize) {
    let next = Arc::new(AtomicUsize::new(0));
    let tally = Arc::new(Mutex::new((0usize, 0usize, 0usize, 0usize))); // W D L of A, plies
    let t0 = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            let (next, tally) = (next.clone(), tally.clone());
            s.spawn(move || {
                let (mut pa, mut pb) = (player(a), player(b));
                loop {
                    let g = next.fetch_add(1, Ordering::Relaxed);
                    if g >= games {
                        break;
                    }
                    // Pairs of games share an opening with colours swapped.
                    let mut orng = 1000 + (g / 2) as u64;
                    let mut p = Position::start();
                    let mut opening = Vec::new();
                    for _ in 0..6 {
                        let bm = openings::book_moves(&p);
                        if bm.is_empty() {
                            break;
                        }
                        let m = bm[splitmix(&mut orng) as usize % bm.len()];
                        opening.push(m);
                        p = p.make(m);
                    }
                    let mut rng = 77_777 + g as u64 * 7919;
                    let (r, plies) = if g % 2 == 0 {
                        play(&mut pa, &mut pb, &opening, &mut rng)
                    } else {
                        let (r, n) = play(&mut pb, &mut pa, &opening, &mut rng);
                        (1.0 - r, n)
                    };
                    let mut t = tally.lock().unwrap();
                    match r {
                        r if r > 0.9 => t.0 += 1,
                        r if r < 0.1 => t.2 += 1,
                        _ => t.1 += 1,
                    }
                    t.3 += plies;
                }
            });
        }
    });
    let (w, d, l, plies) = *tally.lock().unwrap();
    let n = (w + d + l) as f64;
    let score = (w as f64 + d as f64 / 2.0) / n;
    let elo = |s: f64| -400.0 * (1.0 / s.clamp(0.002, 0.998) - 1.0).log10();
    let var = (w as f64 * (1.0 - score).powi(2) + d as f64 * (0.5 - score).powi(2) + l as f64 * score.powi(2)) / n;
    let se = (var / n).sqrt().max(0.5 / n);
    println!(
        "{a} vs {b}: +{w} ={d} -{l}  score {:.1}%  Elo {:+.0} [{:+.0}, {:+.0}]  avg {} plies, {:.0}s",
        score * 100.0,
        elo(score),
        elo(score - 1.96 * se),
        elo(score + 1.96 * se),
        plies / n as usize,
        t0.elapsed().as_secs_f32()
    );
}

fn bench() {
    let mut s = Searcher::new(32);
    let (mut nodes, t0) = (0, Instant::now());
    for fen in [
        START_FEN,
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
        "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        "2rq1rk1/pb1n1ppN/4p3/1pb5/3P1Pn1/P1N5/1PQ1B1PP/R1B2RK1 b - - 0 16",
    ] {
        s.clear();
        let p = Position::from_fen(fen).unwrap();
        let a = s.search(&p, &[], Limits::time(1500), 1);
        nodes += a.nodes;
        println!("depth {:2} score {:5} {:8} nodes  {}", a.depth, a.lines[0].score, a.nodes, p.san(a.best().unwrap()));
    }
    println!("{:.2} M nodes/s", nodes as f64 / t0.elapsed().as_secs_f64() / 1e6);
}

/// The Lichess file is many zstd frames with skippable frames in between.
struct Frames<R: Read> {
    src: R,
    buf: Vec<u8>,
    at: usize,
}
impl<R: Read> Read for Frames<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        use ruzstd::decoding::errors::{FrameDecoderError::ReadFrameHeaderError, ReadFrameHeaderError::*};
        while self.at == self.buf.len() {
            self.buf.clear();
            self.at = 0;
            match ruzstd::decoding::StreamingDecoder::new(&mut self.src) {
                Ok(mut d) => {
                    d.read_to_end(&mut self.buf)?;
                }
                Err(ReadFrameHeaderError(SkipFrame { length, .. })) => {
                    std::io::copy(&mut (&mut self.src).take(length as u64), &mut std::io::sink())?;
                }
                Err(ReadFrameHeaderError(MagicNumberReadError(_))) => return Ok(0), // end of file
                Err(e) => return Err(std::io::Error::other(e)),
            }
        }
        let n = out.len().min(self.buf.len() - self.at);
        out[..n].copy_from_slice(&self.buf[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// Turn the Lichess CSV into the compact pack the app embeds.
fn import(src: &str, dst: &str, per_bucket: usize) {
    use chesscore::puzzles::*;
    let file = BufReader::with_capacity(1 << 20, std::fs::File::open(src).unwrap());
    let mut rd = BufReader::with_capacity(1 << 20, Frames { src: file, buf: Vec::new(), at: 0 });
    // One reservoir per 50 rating points keeps every level well stocked.
    let mut buckets: Vec<(usize, Vec<String>)> = vec![(0, Vec::new()); 70];
    let (mut rng, mut total, mut line) = (42u64, 0usize, String::new());
    loop {
        line.clear();
        if rd.read_line(&mut line).unwrap() == 0 {
            break;
        }
        let c: Vec<&str> = line.split(',').collect();
        let Ok(rating) = c[3].parse::<usize>() else { continue };
        total += 1;
        let (rd, pop, plays): (i32, i32, i32) = (c[4].parse().unwrap(), c[5].parse().unwrap(), c[6].parse().unwrap());
        if rd > 90 || pop < 85 || plays < 200 {
            continue;
        }
        let b = &mut buckets[(rating / 50).min(69)];
        b.0 += 1;
        if b.1.len() < per_bucket {
            b.1.push(line.clone());
        } else {
            let k = splitmix(&mut rng) as usize % b.0;
            if k < per_bucket {
                b.1[k] = line.clone();
            }
        }
    }
    println!("{total} puzzles read");
    let mut recs: Vec<(u16, Vec<u8>)> = Vec::new();
    for (i, (seen, rows)) in buckets.iter().enumerate() {
        if *seen > 0 {
            print!("{}:{}/{} ", i * 50, rows.len(), seen);
        }
        for r in rows {
            let c: Vec<&str> = r.split(',').collect();
            let start = Position::from_fen(c[1]).unwrap();
            let mut p = start;
            let moves: Vec<Move> = c[2]
                .split(' ')
                .map(|u| {
                    let m = p.parse_uci(u).unwrap_or_else(|| panic!("{} {u}", c[0]));
                    p = p.make(m);
                    m
                })
                .collect();
            let themes = c[7].split(' ').filter_map(theme_bit).fold(0, |a, b| a | b);
            let Some(id) = pack_id(c[0]) else { continue };
            let rating = c[3].parse().unwrap();
            recs.push((rating, encode(rating, themes, &start, &moves, id)));
        }
    }
    recs.sort_by_key(|r| r.0);
    let mut out = b"CPZ1".to_vec();
    out.extend((recs.len() as u32).to_le_bytes());
    let mut at = 8 + recs.len() * 4;
    for r in &recs {
        out.extend((at as u32).to_le_bytes());
        at += r.1.len();
    }
    for r in &recs {
        out.extend(&r.1);
    }
    std::fs::write(dst, &out).unwrap();
    println!("\n{} puzzles written, {:.1} MB", recs.len(), out.len() as f64 / 1e6);
}

/// Print the coach's comments on a bot game, to read them for sense.
fn comment(elo: u32, seed: u64) {
    use chesscore::{coach, game::Game};
    let (mut g, mut s, mut rng) = (Game::default(), Searcher::new(16), seed);
    let params = bots::by_elo(elo).params;
    while g.outcome().is_none() && g.len() < 90 {
        let m = bots::choose(&mut s, &params, g.now(), &g.keys_before(g.len()), g.len(), &mut rng).unwrap();
        g.push(m);
    }
    s.clear();
    let evals: Vec<Analysis> = (0..=g.len())
        .map(|i| s.search(&g.positions[i], &g.keys_before(i), Limits::nodes(60_000), 2))
        .collect();
    for i in 0..g.len() {
        let after = (!evals[i + 1].lines.is_empty()).then_some(&evals[i + 1]);
        let r = coach::judge(&g.positions[i], g.moves[i], &evals[i], after);
        println!("{} | {} | {:?} {:.0}->{:.0} | {} | {}", g.positions[i].fen(), g.san(i), r.grade, r.win_best, r.win_played, r.text, r.better);
    }
}

/// Draw the app icon from the knight artwork.
fn icon(dst: &str) {
    use resvg::{tiny_skia, usvg};
    let svg = include_str!("../../assets/pieces/knight.svg")
        .replace("FILL", "#f8f6f1")
        .replace("LINE", "#24331a")
        .replace("DETAIL", "#24331a")
        .replace("</style>", "</style><rect width=\"100\" height=\"100\" rx=\"20\" fill=\"#57862f\"/><g transform=\"translate(11 9) scale(.8)\">")
        .replace("</svg>", "</g></svg>");
    let tree = usvg::Tree::from_str(&svg, &Default::default(), &Default::default()).unwrap();
    let pngs: Vec<(u32, Vec<u8>)> = [16u32, 32, 48, 256]
        .into_iter()
        .map(|px| {
            let mut map = tiny_skia::Pixmap::new(px, px).unwrap();
            let k = px as f32 / 100.0;
            resvg::render(&tree, tiny_skia::Transform::from_scale(k, k), &mut map.as_mut());
            (px, map.encode_png().unwrap())
        })
        .collect();
    let mut out = vec![0, 0, 1, 0, pngs.len() as u8, 0];
    let mut at = 6 + 16 * pngs.len() as u32;
    for (px, data) in &pngs {
        out.extend([*px as u8, *px as u8, 0, 0, 1, 0, 32, 0]); // 256 is stored as 0
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        at += data.len() as u32;
    }
    pngs.iter().for_each(|p| out.extend(&p.1));
    std::fs::write(dst, out).unwrap();
}

/// Score every move in the lessons and print a table; suspicious moves of ours are flagged.
fn check_openings(ms: u64, threads: usize) {
    use chesscore::repertoire::{key, OPENINGS};
    use std::collections::HashMap;
    let mut want: HashMap<u64, Position> = HashMap::new();
    for l in OPENINGS.iter().flat_map(|o| &o.lines) {
        for i in 0..=l.steps.len() {
            let p = l.position(i);
            if p.status() == Status::Ongoing {
                want.insert(p.key, p);
            }
        }
    }
    let jobs: Vec<Position> = want.into_values().collect();
    let next = AtomicUsize::new(0);
    let done: Mutex<HashMap<u64, Analysis>> = Mutex::new(HashMap::new());
    std::thread::scope(|s| {
        for _ in 0..threads {
            std::thread::Builder::new().stack_size(8 << 20).spawn_scoped(s, || {
                let mut e = Searcher::new(32);
                while let Some(p) = jobs.get(next.fetch_add(1, Ordering::SeqCst)) {
                    e.clear();
                    let a = e.search(p, &[], Limits::time(ms), 1);
                    done.lock().unwrap().insert(p.key, a);
                }
            }).unwrap();
        }
    });
    let done = done.into_inner().unwrap();
    // Centipawns for the side the lesson is about.
    let score = |p: &Position, side: u8| match done.get(&p.key) {
        Some(a) => a.lines[0].score * if p.stm == side { 1 } else { -1 },
        None if p.status() == Status::Checkmate => MATE * if p.stm == side { -1 } else { 1 },
        None => 0,
    };
    println!("{} positions", jobs.len());
    for o in OPENINGS.iter() {
        for l in &o.lines {
            let end = l.position(l.steps.len());
            println!("\n{}  \"{}\"  ends {:+}", key(o, l), l.title, score(&end, o.side));
            if let Some(a) = done.get(&end.key) {
                println!("    next: {}", chesscore::coach::line_text(&end, &a.lines[0].pv, 7));
            }
            for (i, s) in l.steps.iter().enumerate().skip(l.fresh) {
                let p = l.position(i);
                let (b, a) = (score(&p, o.side), score(&p.make(s.mv), o.side));
                let ours = p.stm == o.side;
                let flag = if ours && b - a > 70 { " <<<<" } else { "" };
                let pv = done.get(&p.key).map_or(String::new(), |x| chesscore::coach::line_text(&p, &x.lines[0].pv, 5));
                println!("  {} {:8} {:+6} -> {:+6}{flag}   best {pv}", if ours { "ME  " } else { "them" }, s.san, b, a);
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(|s| s.as_str()).collect::<Vec<_>>()[..] {
        ["bench"] => bench(),
        ["openings", ms] => check_openings(ms.parse().unwrap(), 6),
        ["openings", ms, t] => check_openings(ms.parse().unwrap(), t.parse().unwrap()),
        ["icon", dst] => icon(dst),
        ["import", src, dst, per_bucket] => import(src, dst, per_bucket.parse().unwrap()),
        ["comment", elo, seed] => comment(elo.parse().unwrap(), seed.parse().unwrap()),
        ["match", a, b, n] => run_match(a, b, n.parse().unwrap(), 8),
        ["match", a, b, n, t] => run_match(a, b, n.parse().unwrap(), t.parse().unwrap()),
        _ => eprintln!("see the top of src/bin/devtool.rs for usage"),
    }
}
