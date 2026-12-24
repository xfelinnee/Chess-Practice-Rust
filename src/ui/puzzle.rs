//! Puzzles: rated, by level and theme, Puzzle Rush, and your own mistakes.

use super::board_view::{BoardView, Scene};
use super::theme::*;
use super::widgets::{self, *};
use widgets::Area;
use super::Shared;
use chesscore::board::*;
use chesscore::coach::{self, Grade, Report};
use chesscore::puzzles::{self, THEMES};
use chesscore::search::{Analysis, Limits};
use chesscore::service::Job;
use eframe::egui::*;
use std::time::{Duration, Instant};

pub const LEVELS: [u16; 7] = [200, 500, 1000, 1500, 2000, 2200, 2500];

#[derive(PartialEq, Clone, Copy, Debug)]
enum Mode {
    Rated,
    Practice,
    Rush,
    Mistakes,
}

#[derive(PartialEq, Clone, Copy)]
enum State {
    /// The opponent is about to play `line[next]`.
    Opponent(Instant),
    Solving,
    Solved,
    /// A wrong move is on the board.
    Wrong,
    /// Playing out the answer.
    Reveal(Instant),
    Revealed,
}

struct Active {
    /// Index in the puzzle pack, or None for one of your own mistakes.
    puzzle: Option<puzzles::Puzzle>,
    lesson: Option<usize>,
    pos: Position,
    last: Option<Move>,
    line: Vec<Move>,
    next: usize,
    solver: u8,
    state: State,
    /// Already counted as failed (wrong move, or the answer was shown).
    failed: bool,
    hinted: bool,
    hint: u8,
    change: Option<f64>,
    // Checking a move that differs from the stored answer
    wrong: Option<Move>,
    before: Option<Analysis>,
    after: Option<Analysis>,
    verdict: Option<Report>,
    reply: Option<Demo>,
}

struct Rush {
    kind: usize,
    ends: Option<Instant>,
    score: u32,
    strikes: u32,
    marks: Vec<(bool, u16)>,
    over: bool,
}

const RUSH_KINDS: [(&str, Option<u64>); 3] = [("3 minutes", Some(180)), ("5 minutes", Some(300)), ("Survival", None)];

pub struct PuzzlePage {
    mode: Mode,
    level: usize,
    theme: usize, // 0 = any, otherwise THEMES[theme - 1]
    cur: Option<Active>,
    rush: Option<Rush>,
    rush_kind: usize,
    view: BoardView,
    serial: u64,
    pending: Option<(u64, bool)>,
}

impl PuzzlePage {
    pub fn new(sh: &Shared) -> PuzzlePage {
        let r = sh.profile.puzzle_rating as u16;
        let level = (0..7).min_by_key(|&i| LEVELS[i].abs_diff(r)).unwrap();
        PuzzlePage {
            mode: Mode::Rated,
            level,
            theme: 0,
            cur: None,
            rush: None,
            rush_kind: 0,
            view: BoardView::default(),
            serial: 0,
            pending: None,
        }
    }

    #[cfg(feature = "devtools")]
    pub fn view_rect(&self) -> (Option<Rect>, bool) {
        (self.view.rect, self.view.flipped)
    }
    /// The expected next move (scripted UI test only).
    #[cfg(feature = "devtools")]
    pub fn answer(&self) -> Option<Move> {
        let c = self.cur.as_ref()?;
        (c.state == State::Solving).then(|| c.line[c.next])
    }
    /// Some legal move that is not the answer (scripted UI test only).
    #[cfg(feature = "devtools")]
    pub fn wrong_answer(&self) -> Option<Move> {
        let c = self.cur.as_ref()?;
        c.pos.legal_moves().iter().copied().find(|&m| {
            m.promo().is_none() && Some(m) != self.answer() && c.pos.make(m).status() != Status::Checkmate
        })
    }
    pub fn forget_pending(&mut self) {
        self.pending = None;
    }

    pub fn practise_theme(&mut self, bit: usize) {
        self.mode = Mode::Practice;
        self.theme = bit + 1;
        self.cur = None;
        self.rush = None;
    }
    pub fn practise_mistakes(&mut self) {
        self.mode = Mode::Mistakes;
        self.cur = None;
        self.rush = None;
    }

    pub fn on_analysis(&mut self, tag: u64, a: Analysis) {
        let Some((t, is_before)) = self.pending else { return };
        if t != tag {
            return;
        }
        self.pending = None;
        if let Some(c) = &mut self.cur {
            if is_before {
                c.before = Some(a);
            } else {
                c.after = Some(a);
            }
        }
    }

    fn load(&mut self, sh: &mut Shared) {
        sh.coach.cancel();
        self.pending = None;
        self.view.reset();
        let mask = if self.theme > 0 { 1u32 << (self.theme - 1) } else { 0 };
        let (target, mask) = match self.mode {
            Mode::Mistakes => {
                self.load_lesson(sh);
                return;
            }
            Mode::Rated => (sh.profile.puzzle_rating as u16, 0),
            Mode::Practice => (LEVELS[self.level], mask),
            // Starts easy, then climbs with every solve.
            Mode::Rush => {
                let r = self.rush.as_ref().unwrap();
                (400 + (r.score + r.strikes) as u16 * 45, 0)
            }
        };
        let Some(z) = puzzles::pick(target, mask, &sh.profile.recent_puzzles, &mut sh.rng) else { return };
        sh.profile.remember_puzzle(z.index);
        let solver = z.start.stm ^ 1;
        let wait = if self.mode == Mode::Rush { 250 } else { 600 };
        self.view.flipped = solver == BLACK;
        self.cur = Some(Active {
            pos: z.start,
            last: None,
            line: z.moves.clone(),
            next: 0,
            solver,
            state: State::Opponent(Instant::now() + Duration::from_millis(wait)),
            puzzle: Some(z),
            ..Active::blank()
        });
    }

    fn load_lesson(&mut self, sh: &mut Shared) {
        let open: Vec<usize> = (0..sh.profile.lessons.len()).filter(|&i| sh.profile.lessons[i].solved < 2).collect();
        self.cur = None;
        // Prefer something other than the one just shown.
        while !open.is_empty() {
            let i = open[sh.random() as usize % open.len()];
            let l = &sh.profile.lessons[i];
            let parsed = Position::from_fen(&l.fen).ok().and_then(|p| Some((p, p.parse_uci(&l.best)?)));
            let Some((pos, best)) = parsed else {
                sh.profile.lessons.remove(i);
                return;
            };
            self.view.flipped = pos.stm == BLACK;
            self.cur = Some(Active {
                pos,
                solver: pos.stm,
                line: vec![best],
                state: State::Solving,
                lesson: Some(i),
                ..Active::blank()
            });
            break;
        }
    }

    /// Record the outcome once per puzzle.
    fn settle(&mut self, solved: bool, sh: &mut Shared) {
        let Some(c) = &mut self.cur else { return };
        match self.mode {
            Mode::Rated => {
                let z = c.puzzle.as_ref().unwrap();
                // A hint means no credit, but no penalty either.
                if !(solved && c.hinted) {
                    c.change = Some(sh.profile.rate_puzzle(z.rating, z.themes, solved));
                }
            }
            Mode::Practice => {
                let z = c.puzzle.as_ref().unwrap();
                sh.profile.count_puzzle(z.themes, solved && !c.hinted);
            }
            Mode::Rush => {
                let r = self.rush.as_mut().unwrap();
                r.marks.push((solved, c.puzzle.as_ref().unwrap().rating));
                if solved {
                    r.score += 1;
                } else {
                    r.strikes += 1;
                }
            }
            Mode::Mistakes => {
                if let Some(l) = c.lesson.and_then(|i| sh.profile.lessons.get_mut(i)) {
                    l.solved = if solved && !c.hinted { l.solved + 1 } else { 0 };
                }
            }
        }
        sh.profile.save();
    }

    fn fail(&mut self, sh: &mut Shared) {
        if self.cur.as_ref().is_some_and(|c| !c.failed) {
            self.cur.as_mut().unwrap().failed = true;
            self.settle(false, sh);
        }
    }

    fn solved(&mut self, sh: &mut Shared) {
        let c = self.cur.as_mut().unwrap();
        c.state = State::Solved;
        let first_time = !c.failed;
        if first_time {
            self.settle(true, sh);
        }
        sh.sound.play_good(sh.profile.settings.sound);
        if self.mode == Mode::Rush {
            self.next_in_rush(sh);
        }
    }

    fn next_in_rush(&mut self, sh: &mut Shared) {
        let r = self.rush.as_mut().unwrap();
        if r.strikes >= 3 {
            self.end_rush(sh);
        } else {
            self.load(sh);
        }
    }

    fn end_rush(&mut self, sh: &mut Shared) {
        let Some(r) = &mut self.rush else { return };
        if r.over {
            return;
        }
        r.over = true;
        let best = &mut sh.profile.rush_best[r.kind];
        *best = (*best).max(r.score);
        sh.profile.save();
        sh.sound.play_end(sh.profile.settings.sound);
        self.view.flipped = false;
        self.cur = None;
    }

    fn apply(&mut self, m: Move, slide: bool, sh: &mut Shared) {
        let c = self.cur.as_mut().unwrap();
        sh.sound.play_for(&c.pos, m, sh.profile.settings.sound);
        if slide {
            self.view.slide(m.from(), m.to());
        } else {
            self.view.reset();
        }
        c.pos = c.pos.make(m);
        c.last = Some(m);
        c.next += 1;
        c.hint = 0;
        c.before = None;
    }

    fn player_move(&mut self, m: Move, sh: &mut Shared) {
        let c = self.cur.as_mut().unwrap();
        let mates = c.pos.make(m).status() == Status::Checkmate;
        if m == c.line[c.next] || mates {
            self.apply(m, false, sh);
            let c = self.cur.as_mut().unwrap();
            if mates || c.next >= c.line.len() {
                self.solved(sh);
            } else {
                c.state = State::Opponent(Instant::now() + Duration::from_millis(350));
            }
            return;
        }
        if self.mode == Mode::Rush {
            sh.sound.play_alert(sh.profile.settings.sound);
            self.fail(sh);
            self.next_in_rush(sh);
            return;
        }
        // Your own mistakes can have more than one good answer, so those wait
        // for the engine before being called wrong.
        sh.sound.play_for(&c.pos, m, sh.profile.settings.sound);
        c.wrong = Some(m);
        c.after = None;
        c.verdict = None;
        c.reply = None;
        c.state = State::Wrong;
        let lesson = c.lesson.is_some();
        self.view.reset();
        if !lesson {
            sh.sound.play_alert(sh.profile.settings.sound);
            self.fail(sh);
        }
    }

    fn tick(&mut self, ui: &Ui, sh: &mut Shared) {
        let now = Instant::now();
        if let Some(r) = &self.rush {
            if !r.over {
                if let Some(end) = r.ends {
                    if now >= end {
                        self.end_rush(sh);
                    } else {
                        ui.ctx().request_repaint_after(Duration::from_millis(200));
                    }
                }
            }
        }
        let Some(c) = &mut self.cur else { return };
        match c.state {
            State::Opponent(t) | State::Reveal(t) => {
                if now < t {
                    ui.ctx().request_repaint_after(t - now);
                    return;
                }
                let reveal = matches!(c.state, State::Reveal(_));
                let m = c.line[c.next];
                self.apply(m, true, sh);
                let c = self.cur.as_mut().unwrap();
                c.state = if !reveal {
                    State::Solving
                } else if c.next >= c.line.len() {
                    State::Revealed
                } else {
                    State::Reveal(now + Duration::from_millis(900))
                };
                ui.ctx().request_repaint();
            }
            State::Wrong => self.explain(ui, sh),
            _ => {}
        }
    }

    /// Ask the engine why the attempted move doesn't work.
    fn explain(&mut self, ui: &Ui, sh: &mut Shared) {
        let c = self.cur.as_mut().unwrap();
        let m = c.wrong.unwrap();
        if let Some(d) = &mut c.reply {
            d.tick(ui, &mut self.view);
        }
        if c.verdict.is_some() {
            return;
        }
        let q = c.pos.make(m);
        let ended = q.status() != Status::Ongoing;
        if let (Some(b), true) = (&c.before, c.after.is_some() || ended) {
            let mut b = b.clone();
            // The stored answer is authoritative.
            let best = c.line[c.next];
            if c.lesson.is_none() && b.best() != Some(best) {
                b.lines.retain(|l| l.pv[0] != best);
                let score = b.lines.first().map_or(0, |l| l.score);
                b.lines.insert(0, chesscore::search::Line { score, pv: vec![best] });
            }
            let r = coach::judge(&c.pos, m, &b, c.after.as_ref());
            let fine = c.lesson.is_some() && r.win_best - r.win_played <= 5.0 && r.grade < Grade::Inaccuracy;
            c.verdict = Some(r);
            if fine {
                self.apply(m, false, sh);
                self.solved(sh);
            } else if c.lesson.is_some() {
                sh.sound.play_alert(sh.profile.settings.sound);
                self.fail(sh);
            }
            return;
        }
        if self.pending.is_none() {
            let before = c.before.is_none();
            self.serial += 1;
            self.pending = Some((self.serial, before));
            let pos = if before { c.pos } else { q };
            sh.coach.submit(Job::Analyse {
                tag: self.serial,
                pos,
                past: vec![],
                limits: Limits::time(450),
                multipv: if before { 2 } else { 1 },
            });
        }
    }

    // --------------------------------------------------------------- UI

    pub fn show(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if self.cur.is_none() && matches!(self.mode, Mode::Rated | Mode::Practice) {
            self.load(sh);
        }
        self.tick(ui, sh);
        if ui.input(|i| i.key_pressed(Key::F)) {
            self.view.flipped = !self.view.flipped;
        }
        let area = split(ui, false);
        sh.art.prepare(ui.ctx(), area.board.width() / 8.0);
        self.board(ui, sh, &area);
        panel(ui, area.panel, |ui| self.side_panel(ui, sh));
    }

    fn board(&mut self, ui: &mut Ui, sh: &mut Shared, area: &Area) {
        let start = Position::start();
        let mut arrows = Vec::new();
        let (mut badge, mut glow, mut movable) = (None, None, None);
        let (mut pos, mut last) = (start, None);
        if let Some(c) = &self.cur {
            (pos, last) = (c.pos, c.last);
            if let (State::Wrong, Some(m)) = (c.state, c.wrong) {
                pos = c.pos.make(m);
                last = Some(m);
                let known_bad = c.lesson.is_none() || c.verdict.is_some();
                if known_bad {
                    badge = Some((m.to(), Grade::Blunder));
                }
                if let Some(d) = &c.reply {
                    (pos, last) = d.current();
                    badge = None;
                } else if let Some(r) = c.verdict.as_ref().and_then(|v| v.reply_line.first()) {
                    arrows.push((r.from(), r.to(), RED));
                }
            }
            if c.state == State::Solving {
                movable = Some(c.solver);
                let m = c.line[c.next];
                match c.hint {
                    1 => glow = Some((m.from(), BLUE)),
                    2 => arrows.push((m.from(), m.to(), BLUE)),
                    _ => {}
                }
            }
            if c.state == State::Solved {
                badge = c.last.map(|m| (m.to(), Grade::Best));
            }
            let who = if c.solver == WHITE { "White to play" } else { "Black to play" };
            ui.painter().text(area.top.left_center(), Align2::LEFT_CENTER, who, bold(16.0), TEXT);
        }
        let scene =
            Scene { pos: &pos, last, movable, arrows, badge, glow, settings: &sh.profile.settings, art: &sh.art };
        if let Some(m) = self.view.show(ui, area.board, &scene) {
            self.player_move(m, sh);
            ui.ctx().request_repaint();
        }
    }

    fn side_panel(&mut self, ui: &mut Ui, sh: &mut Shared) {
        ui.label(head("Puzzles", 22.0));
        let in_rush = self.rush.as_ref().is_some_and(|r| !r.over);
        if !in_rush {
            let mut m = self.mode;
            let tabs = [(Mode::Rated, "Rated"), (Mode::Practice, "Practice"), (Mode::Rush, "Rush"), (Mode::Mistakes, "Mistakes")];
            if segmented(ui, &mut m, &tabs) {
                self.mode = m;
                self.cur = None;
                self.rush = None;
                if m == Mode::Mistakes {
                    self.load(sh);
                }
            }
        }
        match self.mode {
            Mode::Rated => self.rated_info(ui, sh),
            Mode::Practice => self.practice_info(ui),
            Mode::Rush => {
                self.rush_panel(ui, sh);
                return;
            }
            Mode::Mistakes => {
                let left = sh.profile.lessons.iter().filter(|l| l.solved < 2).count();
                if left == 0 {
                    card(ui, CARD, |ui| {
                        ui.label(head("Nothing to practice yet", 16.0));
                        ui.label(muted("Mistakes from coached games and reviewed games are collected here as puzzles. Solve one twice in a row and it's retired."));
                    });
                    return;
                }
                ui.label(muted(format!(
                    "{left} position{} from your own games. Find a better move than the one you played.",
                    if left == 1 { "" } else { "s" }
                )));
            }
        }
        self.solve_panel(ui, sh);
    }

    fn rated_info(&self, ui: &mut Ui, sh: &Shared) {
        card(ui, CARD, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(muted("Puzzle rating"));
                    ui.horizontal(|ui| {
                        ui.label(head(format!("{:.0}", sh.profile.puzzle_rating), 28.0));
                        if let Some(d) = self.cur.as_ref().and_then(|c| c.change) {
                            let c = if d >= 0.0 { GREEN } else { RED };
                            ui.label(RichText::new(format!("{:+}", d.round() as i32)).font(bold(17.0)).color(c));
                        }
                    });
                });
                ui.add_space(28.0);
                ui.vertical(|ui| {
                    ui.label(muted("Streak"));
                    ui.label(head(sh.profile.streak.to_string(), 28.0));
                });
            });
        });
    }

    fn practice_info(&mut self, ui: &mut Ui) {
        ui.label(muted("Level"));
        let opts: Vec<(usize, String)> = LEVELS.iter().enumerate().map(|(i, l)| (i, l.to_string())).collect();
        let opts: Vec<(usize, &str)> = opts.iter().map(|(i, s)| (*i, s.as_str())).collect();
        let mut again = segmented(ui, &mut self.level, &opts);
        let label = if self.theme == 0 { "Any theme" } else { THEMES[self.theme - 1].1 };
        ComboBox::from_id_salt("theme").selected_text(label).width(ui.available_width()).height(420.0).show_ui(ui, |ui| {
            again |= ui.selectable_value(&mut self.theme, 0, "Any theme").changed();
            for (i, t) in THEMES.iter().enumerate() {
                again |= ui.selectable_value(&mut self.theme, i + 1, t.1).changed();
            }
        });
        if self.theme > 0 {
            ui.label(muted(THEMES[self.theme - 1].2));
        }
        if again {
            self.cur = None;
        }
    }

    fn solve_panel(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let Some(c) = &mut self.cur else { return };
        let mut next = false;
        let mut reveal = false;
        let mut retry = false;
        let mut watch = false;
        card(ui, CARD, |ui| match c.state {
            State::Opponent(_) => {
                ui.label(head("Watch your opponent's move", 17.0));
            }
            State::Solving => {
                ui.label(head("Your turn", 17.0));
                let side = if c.solver == WHITE { "White" } else { "Black" };
                ui.label(format!("Find the best move for {side}."));
                if let Some(l) = c.lesson.and_then(|i| sh.profile.lessons.get(i)) {
                    if let Some(m) = c.pos.parse_uci(&l.played) {
                        ui.label(muted(format!("In your game you played {}.", c.pos.san(m))));
                    }
                }
                if c.hint > 0 {
                    let m = c.line[c.next];
                    let t = format!("Look at your {} on {}.", coach::piece_name(c.pos.type_on(m.from())), sq_name(m.from()));
                    ui.label(RichText::new(t).color(BLUE));
                }
            }
            State::Solved => {
                let title = if c.failed || c.hinted { "Solved, with a little help" } else { "Correct!" };
                ui.label(RichText::new(title).font(bold(19.0)).color(GREEN));
            }
            State::Wrong => match &c.verdict {
                None if c.lesson.is_some() => {
                    ui.label("Checking your move...");
                }
                v => {
                    let san = c.wrong.map(|m| c.pos.san(m)).unwrap_or_default();
                    ui.label(RichText::new(format!("{san} isn't it")).font(bold(19.0)).color(RED));
                    match v {
                        Some(v) if v.grade.is_error() || v.grade == Grade::Inaccuracy => ui.label(&v.text),
                        Some(_) => ui.label("Not a bad move, but there is something stronger here."),
                        None => ui.label(muted("Working out why...")),
                    };
                }
            },
            State::Reveal(_) => {
                ui.label(head("Here's the answer", 17.0));
            }
            State::Revealed => {
                ui.label(head("That was the answer", 17.0));
                ui.label("Try to see why each move was forced.");
            }
        });
        match c.state {
            State::Solving => match btn_row(ui, &[(if c.hint == 0 { "Hint" } else { "Show move" }, c.hint < 2), ("Show answer", true)]) {
                Some(0) => {
                    c.hint += 1;
                    c.hinted = true;
                }
                Some(_) => reveal = true,
                None => {}
            },
            State::Wrong if c.lesson.is_none() || c.verdict.is_some() => {
                retry = primary(ui, "Try again");
                let can = c.verdict.as_ref().is_some_and(|v| !v.reply_line.is_empty()) && c.reply.is_none();
                match btn_row(ui, &[("Show me why", can), ("Show answer", true), ("Next puzzle", true)]) {
                    Some(0) => watch = true,
                    Some(1) => reveal = true,
                    Some(_) => next = true,
                    None => {}
                }
            }
            State::Solved | State::Revealed => {
                next = primary(ui, "Next puzzle") || ui.input(|i| i.key_pressed(Key::Space) || i.key_pressed(Key::Enter));
                if let Some(z) = &c.puzzle {
                    let names: Vec<&str> =
                        THEMES.iter().enumerate().filter(|(i, _)| z.themes & 1 << i != 0).map(|(_, t)| t.1).collect();
                    ui.label(muted(format!("Rated {}  ·  {}", z.rating, names.join(", "))));
                    ui.horizontal(|ui| {
                        ui.label(muted("Source:"));
                        ui.hyperlink_to("Lichess", format!("https://lichess.org/training/{}", z.id));
                    });
                }
            }
            _ => {}
        }
        if watch {
            let v = c.verdict.as_ref().unwrap();
            let m = c.wrong.unwrap();
            let line = v.reply_line.iter().copied().take(6).collect();
            c.reply = Some(Demo::new(c.pos.make(m), Some(m), line, ""));
        }
        if retry || reveal {
            c.wrong = None;
            c.verdict = None;
            c.reply = None;
            c.state = State::Solving;
            self.view.reset();
        }
        if reveal {
            self.fail(sh);
            self.cur.as_mut().unwrap().state = State::Reveal(Instant::now() + Duration::from_millis(400));
            ui.ctx().request_repaint();
        }
        if next {
            self.load(sh);
            ui.ctx().request_repaint();
        }
    }

    fn rush_panel(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let running = match &self.rush {
            Some(r) => {
                card(ui, CARD, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(head(r.score.to_string(), 44.0));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| match r.ends {
                            _ if r.over => {
                                ui.label(muted("Finished"));
                            }
                            Some(end) => {
                                let s = end.saturating_duration_since(Instant::now()).as_secs();
                                let c = if s < 20 { RED } else { TEXT };
                                ui.label(RichText::new(format!("{}:{:02}", s / 60, s % 60)).font(bold(28.0)).color(c));
                            }
                            None => {
                                ui.label(muted("No time limit"));
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        for i in 0..3 {
                            let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                            let hit = i < r.strikes;
                            ui.painter().circle_filled(rect.center(), 10.0, if hit { RED } else { RAIL });
                            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "×", bold(15.0), if hit { Color32::WHITE } else { MUTED });
                        }
                        ui.label(muted("Three strikes and you're out"));
                    });
                });
                if !r.marks.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                        for (ok, rating) in &r.marks {
                            let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                            ui.painter().rect_filled(rect, 5, if *ok { GREEN_DARK } else { RED });
                            ui.painter().text(rect.center(), Align2::CENTER_CENTER, if *ok { "✔" } else { "×" }, bold(13.0), Color32::WHITE);
                            resp.on_hover_text(format!("Rated {rating}"));
                        }
                    });
                }
                !r.over
            }
            None => false,
        };
        if running {
            if btn(ui, "Stop") {
                self.end_rush(sh);
            }
            return;
        }
        if self.rush.is_none() {
            ui.label("Solve as many as you can. They start easy and get harder. One wrong move is a strike.");
        }
        let opts: Vec<(usize, &str)> = RUSH_KINDS.iter().enumerate().map(|(i, k)| (i, k.0)).collect();
        segmented(ui, &mut self.rush_kind, &opts);
        ui.label(muted(format!("Your best: {}", sh.profile.rush_best[self.rush_kind])));
        if primary(ui, if self.rush.is_some() { "Go again" } else { "Start" }) {
            self.rush = Some(Rush {
                kind: self.rush_kind,
                ends: RUSH_KINDS[self.rush_kind].1.map(|s| Instant::now() + Duration::from_secs(s)),
                score: 0,
                strikes: 0,
                marks: Vec::new(),
                over: false,
            });
            self.load(sh);
        }
    }
}

impl Active {
    fn blank() -> Active {
        Active {
            puzzle: None,
            lesson: None,
            pos: Position::start(),
            last: None,
            line: Vec::new(),
            next: 0,
            solver: WHITE,
            state: State::Solving,
            failed: false,
            hinted: false,
            hint: 0,
            change: None,
            wrong: None,
            before: None,
            after: None,
            verdict: None,
            reply: None,
        }
    }
}
