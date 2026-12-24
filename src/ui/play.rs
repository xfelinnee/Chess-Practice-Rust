//! Playing against a bot, with or without the coach watching.

use super::board_view::{eval_bar, BoardView, Scene};
use super::theme::*;
use super::widgets::{self, *};
use widgets::Area;
use super::{Goto, Shared};
use chesscore::board::*;
use chesscore::bots::{self, BOTS};
use chesscore::coach::{self, Grade, Report};
use chesscore::game::{Game, Outcome};
use chesscore::openings;
use chesscore::profile::{now, Lesson, SavedGame, StepIn};
use chesscore::search::{Analysis, Limits};
use chesscore::service::{Job, Reply};
use eframe::egui::*;
use std::time::{Duration, Instant};

#[derive(PartialEq, Clone, Copy)]
enum Phase {
    Setup,
    Playing,
    Over,
}

#[derive(PartialEq, Clone, Copy)]
enum Side {
    White,
    Random,
    Black,
}

pub struct Play {
    phase: Phase,
    // Setup choices
    pick: u32,
    side: Side,
    coached: bool,
    // The game
    pub game: Game,
    bot: u32,
    player: u8,
    /// Analysis of positions[i] (coached games only).
    evals: Vec<Option<Analysis>>,
    /// Verdict on moves[i].
    reports: Vec<Option<Report>>,
    /// Which position is on the board; equals game.len() when live.
    cursor: usize,
    view: BoardView,
    demo: Option<Demo>,
    /// Ply of a bad move we stopped the game for.
    halted: Option<usize>,
    show_better: bool,
    hint: u8,
    retrying: bool,
    /// Ply of a move that fixed an earlier mistake.
    praise: Option<usize>,
    result: Option<(String, String)>,
    rating_change: Option<f64>,
    // Background work
    pending: Option<(u64, usize)>,
    serial: u64,
    bot_tag: Option<u64>,
    bot_move: Option<Move>,
    bot_not_before: Instant,
    confirm_resign: bool,
}

impl Play {
    pub fn new(sh: &Shared) -> Play {
        let mut p = Play {
            phase: Phase::Setup,
            pick: sh.profile.last_bot,
            side: Side::White,
            coached: true,
            game: Game::default(),
            bot: sh.profile.last_bot,
            player: WHITE,
            evals: Vec::new(),
            reports: Vec::new(),
            cursor: 0,
            view: BoardView::default(),
            demo: None,
            halted: None,
            show_better: false,
            hint: 0,
            retrying: false,
            praise: None,
            result: None,
            rating_change: None,
            pending: None,
            serial: 0,
            bot_tag: None,
            bot_move: None,
            bot_not_before: Instant::now(),
            confirm_resign: false,
        };
        if let Some(s) = &sh.profile.unfinished {
            if let Some(g) = Game::from_uci(&s.moves) {
                p.begin(g, s.bot_elo, s.player, s.coached);
            }
        }
        p
    }

    /// Start (or continue) a game from any point.
    pub fn begin(&mut self, game: Game, bot: u32, player: u8, coached: bool) {
        let n = game.len();
        self.evals = vec![None; n + 1];
        self.reports = vec![None; n];
        self.cursor = n;
        self.game = game;
        self.bot = bot;
        self.pick = bot;
        self.player = player;
        self.coached = coached;
        self.phase = Phase::Playing;
        self.view.reset();
        self.view.flipped = player == BLACK;
        self.demo = None;
        self.halted = None;
        self.show_better = false;
        self.hint = 0;
        self.retrying = false;
        self.praise = None;
        self.result = None;
        self.rating_change = None;
        self.pending = None;
        self.bot_tag = None;
        self.bot_move = None;
        self.bot_not_before = Instant::now() + Duration::from_millis(500);
        self.confirm_resign = false;
    }

    #[cfg(feature = "devtools")]
    pub fn view_rect(&self) -> (Option<Rect>, bool) {
        (self.view.rect, self.view.flipped)
    }

    /// The coach engine was handed to another page; ask again when needed.
    pub fn forget_pending(&mut self) {
        self.pending = None;
    }

    pub fn on_analysis(&mut self, tag: u64, a: Analysis) {
        if let Some((t, i)) = self.pending {
            if t == tag {
                self.pending = None;
                if i < self.evals.len() {
                    self.evals[i] = Some(a);
                }
            }
        }
    }

    fn players_turn(&self) -> bool {
        self.phase == Phase::Playing && self.game.now().stm == self.player
    }
    fn live(&self) -> bool {
        self.cursor == self.game.len() && self.demo.is_none()
    }

    fn push(&mut self, m: Move, sh: &mut Shared, slide: bool) {
        sh.sound.play_for(self.game.now(), m, sh.profile.settings.sound);
        if slide {
            self.view.slide(m.from(), m.to());
        } else {
            self.view.reset();
        }
        self.game.push(m);
        self.evals.push(None);
        self.reports.push(None);
        self.cursor = self.game.len();
        self.hint = 0;
        self.demo = None;
        self.confirm_resign = false;
    }

    /// Rewind the actual game to `ply` half-moves.
    fn take_back_to(&mut self, ply: usize, sh: &mut Shared) {
        sh.coach.cancel();
        sh.bot.cancel();
        self.pending = None;
        self.bot_tag = None;
        self.bot_move = None;
        self.game.truncate(ply);
        self.evals.truncate(ply + 1);
        self.reports.truncate(ply);
        self.cursor = ply;
        self.halted = None;
        self.show_better = false;
        self.hint = 0;
        self.demo = None;
        self.phase = Phase::Playing;
        self.result = None;
        self.view.reset();
        self.bot_not_before = Instant::now() + Duration::from_millis(700);
        self.remember(sh);
    }

    fn saved(&self, result: &str, reason: &str) -> SavedGame {
        SavedGame {
            when: now(),
            bot_elo: self.bot,
            player: self.player,
            coached: self.coached,
            result: result.into(),
            reason: reason.into(),
            moves: self.game.uci(),
            opening: self.game.opening(self.game.len()).unwrap_or("").into(),
            accuracy: None,
        }
    }

    fn remember(&self, sh: &mut Shared) {
        sh.profile.unfinished =
            (self.phase == Phase::Playing && !self.game.is_empty()).then(|| self.saved("*", ""));
        sh.profile.save();
    }

    fn finish(&mut self, o: Outcome, sh: &mut Shared) {
        self.phase = Phase::Over;
        self.halted = None;
        self.cursor = self.game.len();
        let (code, score, title, why) = match o {
            Outcome::Win(c, how) => {
                let won = c == self.player;
                let title = if won { "You won" } else { "You lost" };
                (if c == WHITE { "1-0" } else { "0-1" }, won as u8 as f64, title, how)
            }
            Outcome::Draw(how) => ("1/2-1/2", 0.5, "Draw", how),
        };
        self.result = Some((title.into(), format!("by {why}")));
        if !self.coached {
            self.rating_change = Some(sh.profile.rate_game(self.bot, score));
        }
        let mut s = self.saved(code, why);
        s.accuracy = self.accuracy();
        sh.profile.games.push(s);
        if sh.profile.games.len() > 1000 {
            sh.profile.games.remove(0);
        }
        sh.profile.unfinished = None;
        sh.profile.save();
        sh.sound.play_end(sh.profile.settings.sound);
    }

    /// (white, black) accuracy, only once every move has a verdict.
    fn accuracy(&self) -> Option<(f64, f64)> {
        if self.reports.is_empty() || self.reports.iter().any(|r| r.is_none()) {
            return None;
        }
        accuracies(&self.reports)
    }

    /// Move everything along: verdicts, bot replies, the end of the game.
    fn tick(&mut self, ui: &Ui, sh: &mut Shared) {
        if self.phase != Phase::Playing {
            return;
        }
        let n = self.game.len();

        if self.coached {
            for i in n.saturating_sub(2)..n {
                self.judge(i, sh);
            }
            // The verdict comes before the end-of-game check so that even a
            // stalemate blunder on the last move is explained.
            if self.pending.is_none() && self.halted.is_none() {
                let ended = self.game.outcome().is_some();
                let want = [n.checked_sub(1), Some(n)].into_iter().flatten().find(|&i| {
                    let mine = self.game.positions[i].stm == self.player;
                    let needed = i == n && !ended || i + 1 == n && mine && self.reports[i].is_none();
                    needed && self.evals[i].is_none()
                });
                if let Some(i) = want {
                    let mine = self.game.positions[i].stm == self.player;
                    self.serial += 1;
                    self.pending = Some((self.serial, i));
                    sh.coach.submit(Job::Analyse {
                        tag: self.serial,
                        pos: self.game.positions[i],
                        past: self.game.keys_before(i),
                        limits: Limits::time(if mine { 650 } else { 400 }),
                        multipv: if mine { 2 } else { 1 },
                    });
                }
            }
        }

        if self.halted.is_some() {
            return;
        }
        let waiting_for_verdict =
            self.coached && n > 0 && self.game.positions[n - 1].stm == self.player && self.reports[n - 1].is_none();
        if waiting_for_verdict {
            return;
        }
        if let Some(o) = self.game.outcome() {
            self.finish(o, sh);
            return;
        }
        if self.game.now().stm != self.player && self.cursor == n && self.demo.is_none() {
            if let Some(m) = self.bot_move {
                let now = Instant::now();
                if now >= self.bot_not_before {
                    self.bot_move = None;
                    self.push(m, sh, true);
                    self.remember(sh);
                } else {
                    ui.ctx().request_repaint_after(self.bot_not_before - now);
                }
            } else if self.bot_tag.is_none() {
                self.serial += 1;
                self.bot_tag = Some(self.serial);
                let seed = sh.random();
                sh.bot.submit(Job::Bot {
                    tag: self.serial,
                    pos: *self.game.now(),
                    past: self.game.keys_before(n),
                    params: bots::by_elo(self.bot).params,
                    ply: n,
                    seed,
                });
            }
        }
    }

    fn poll_bot(&mut self, sh: &mut Shared) {
        while let Some(r) = sh.bot.poll() {
            if let Reply::Bot { tag, mv } = r {
                if Some(tag) == self.bot_tag {
                    self.bot_tag = None;
                    self.bot_move = mv;
                }
            }
        }
    }

    /// Grade moves[i] once the analyses it needs are in.
    fn judge(&mut self, i: usize, sh: &mut Shared) {
        if self.reports[i].is_some() {
            return;
        }
        let Some(before) = &self.evals[i] else { return };
        let ended = self.game.positions[i + 1].status() != Status::Ongoing;
        let after = self.evals[i + 1].as_ref();
        if after.is_none() && !ended {
            return;
        }
        let p = self.game.positions[i];
        let r = coach::judge(&p, self.game.moves[i], before, after);
        let mine = p.stm == self.player;
        if mine && r.grade.is_error() {
            sh.profile.add_lesson(Lesson {
                fen: p.fen(),
                played: self.game.moves[i].uci(),
                best: r.best.uci(),
                grade: r.grade,
                solved: 0,
            });
        }
        let stop = match sh.profile.settings.step_in {
            StepIn::Mistakes => r.grade.is_error(),
            StepIn::Blunders => r.grade == Grade::Blunder,
            StepIn::Never => false,
        };
        if mine && stop && i + 1 == self.game.len() {
            self.halted = Some(i);
            self.show_better = false;
            sh.sound.play_alert(sh.profile.settings.sound);
        } else if mine {
            if self.retrying && !r.grade.is_error() {
                self.praise = Some(i);
            }
            self.retrying = false;
        }
        self.reports[i] = Some(r);
    }

    // --------------------------------------------------------------- UI

    pub fn show(&mut self, ui: &mut Ui, sh: &mut Shared) {
        self.poll_bot(sh);
        self.tick(ui, sh);
        self.keys(ui);
        if let Some(d) = &mut self.demo {
            d.tick(ui, &mut self.view);
        }

        let area = split(ui, true);
        sh.art.prepare(ui.ctx(), area.board.width() / 8.0);
        self.board(ui, sh, &area);
        panel(ui, area.panel, |ui| match self.phase {
            Phase::Setup => self.setup_panel(ui, sh),
            _ => self.game_panel(ui, sh),
        });
    }

    fn keys(&mut self, ui: &Ui) {
        if self.phase == Phase::Setup {
            return;
        }
        if let Some(c) = nav_keys(ui, self.cursor, self.game.len()) {
            self.go_to(c);
        }
        if ui.input(|i| i.key_pressed(Key::F)) {
            self.view.flipped = !self.view.flipped;
        }
    }

    fn go_to(&mut self, c: usize) {
        self.demo = None;
        if c == self.cursor {
            return;
        }
        if c == self.cursor + 1 {
            let m = self.game.moves[self.cursor];
            self.view.slide(m.from(), m.to());
        } else if c + 1 == self.cursor {
            let m = self.game.moves[c];
            self.view.slide(m.to(), m.from());
        } else {
            self.view.reset();
        }
        self.cursor = c;
    }

    fn board(&mut self, ui: &mut Ui, sh: &mut Shared, area: &Area) {
        let (pos, last) = match &self.demo {
            Some(d) => d.current(),
            None => (self.game.positions[self.cursor], self.cursor.checked_sub(1).map(|i| self.game.moves[i])),
        };
        let mut arrows = Vec::new();
        let mut badge = None;
        let mut glow = None;
        if self.demo.is_none() {
            if let Some(i) = self.cursor.checked_sub(1) {
                if let Some(r) = &self.reports[i] {
                    badge = Some((self.game.moves[i].to(), r.grade));
                    if self.halted == Some(i) {
                        if self.show_better {
                            arrows.push((r.best.from(), r.best.to(), GREEN));
                        } else if let Some(m) = r.reply_line.first().filter(|_| r.grade != Grade::Miss) {
                            arrows.push((m.from(), m.to(), RED));
                        }
                    }
                }
            }
            if self.live() && self.players_turn() && self.hint > 0 {
                if let Some(m) = self.evals.last().and_then(|e| e.as_ref()).and_then(|a| a.best()) {
                    if self.hint == 1 {
                        glow = Some((m.from(), BLUE));
                    } else {
                        arrows.push((m.from(), m.to(), BLUE));
                    }
                }
            }
        }

        let bot = bots::by_elo(self.bot);
        let elo = if self.phase == Phase::Setup { bots::by_elo(self.pick) } else { bot };
        let me = format!("You ({:.0})", sh.profile.rating);
        let them = format!("{} ({})", elo.name, elo.elo);
        let (top, bottom) = if (self.player == BLACK) == self.view.flipped { (&them, &me) } else { (&me, &them) };
        name_strip(ui, area.top, top, &pos, if self.view.flipped { WHITE } else { BLACK }, sh);
        name_strip(ui, area.bottom, bottom, &pos, if self.view.flipped { BLACK } else { WHITE }, sh);

        if self.coached && self.phase != Phase::Setup && sh.profile.settings.eval_bar {
            let score = match &self.demo {
                Some(_) => None,
                None => (0..=self.cursor).rev().find_map(|i| {
                    let a = self.evals[i].as_ref()?;
                    let s = a.lines.first()?.score;
                    Some(if self.game.positions[i].stm == WHITE { s } else { -s })
                }),
            };
            eval_bar(ui, area.bar, score, self.view.flipped);
        }

        let can_move = self.live() && self.players_turn() && self.halted.is_none() && self.game.outcome().is_none();
        let scene = Scene {
            pos: &pos,
            last,
            movable: can_move.then_some(self.player),
            arrows,
            badge,
            glow,
            settings: &sh.profile.settings,
            art: &sh.art,
        };
        if let Some(m) = self.view.show(ui, area.board, &scene) {
            self.push(m, sh, false);
            let extra = sh.random() % 600;
            self.bot_not_before = Instant::now() + Duration::from_millis(350 + extra);
            self.remember(sh);
            ui.ctx().request_repaint();
        }
    }

    fn setup_panel(&mut self, ui: &mut Ui, sh: &mut Shared) {
        ui.label(head("Play a bot", 22.0));
        ui.add_space(2.0);
        let foot = 226.0;
        ScrollArea::vertical().max_height(ui.available_height() - foot).auto_shrink([false, true]).show(ui, |ui| {
            for b in &BOTS {
                let on = b.elo == self.pick;
                let r = bot_card(ui, b, on);
                note_button(&format!("bot {}", b.elo), &r);
                if r.clicked() {
                    self.pick = b.elo;
                }
            }
        });
        ui.add_space(4.0);
        ui.label(muted("Your pieces"));
        if segmented(ui, &mut self.side, &[(Side::White, "White"), (Side::Random, "Random"), (Side::Black, "Black")]) {
            self.view.flipped = self.side == Side::Black;
            self.player = if self.side == Side::Black { BLACK } else { WHITE };
        }
        ui.label(muted("Mode"));
        segmented(ui, &mut self.coached, &[(true, "With coach"), (false, "Rated, no help")]);
        ui.label(muted(if self.coached {
            "Explains mistakes, lets you take moves back. Unrated."
        } else {
            "Counts toward your rating. Review it afterwards."
        }));
        if primary(ui, "Start game") {
            let player = match self.side {
                Side::White => WHITE,
                Side::Black => BLACK,
                Side::Random => (sh.random() & 1) as u8,
            };
            sh.bot.cancel();
            sh.coach.cancel();
            sh.profile.last_bot = self.pick;
            sh.profile.save();
            self.begin(Game::default(), self.pick, player, self.coached);
        }
    }

    fn game_panel(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let name = self.game.opening(self.cursor).unwrap_or("Starting position");
        ui.horizontal(|ui| {
            ui.label(head(if self.coached { "With coach" } else { "Rated game" }, 18.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(Label::new(RichText::new(name).color(MUTED).size(13.0)).truncate());
            });
        });

        if self.phase == Phase::Over {
            self.over_card(ui, sh);
        }
        if self.demo.is_some() {
            if demo_card(ui, self.demo.as_ref().unwrap()) {
                self.demo = None;
                self.view.reset();
            }
        } else if self.coached {
            self.coach_card(ui, sh);
        }

        let foot = if self.phase == Phase::Over { 48.0 } else { 92.0 };
        let clicked = move_list(ui, &self.game, &self.reports, self.cursor, ui.available_height() - foot);
        if let Some(c) = clicked {
            self.go_to(c);
        }
        if let Some(c) = nav_row(ui, self.cursor, self.game.len()) {
            self.go_to(c);
        }
        if self.phase == Phase::Playing {
            self.actions(ui, sh);
        }
    }

    fn actions(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if self.confirm_resign {
            match btn_row(ui, &[("Yes, resign", true), ("Keep playing", true)]) {
                Some(0) => {
                    self.confirm_resign = false;
                    sh.bot.cancel();
                    sh.coach.cancel();
                    self.pending = None;
                    self.finish(Outcome::Win(self.player ^ 1, "resignation"), sh);
                }
                Some(_) => self.confirm_resign = false,
                None => {}
            }
            return;
        }
        if !self.coached {
            match btn_row(ui, &[("Flip board", true), ("Resign", true)]) {
                Some(0) => self.view.flipped = !self.view.flipped,
                Some(_) => self.leave_or_confirm(sh),
                None => {}
            }
            return;
        }
        if !self.live() {
            // Rewound: offer to carry on from here for real.
            let back = self.cursor < self.game.len() && self.demo.is_none();
            match btn_row(ui, &[("Play from here", back), ("Back to game", true)]) {
                Some(0) => self.take_back_to(self.cursor, sh),
                Some(_) => {
                    self.demo = None;
                    self.view.reset();
                    self.cursor = self.game.len();
                }
                None => {}
            }
            return;
        }
        let my_last = (0..self.game.len()).rev().find(|&i| self.game.positions[i].stm == self.player);
        let ready = self.players_turn() && self.evals.last().is_some_and(|e| e.is_some());
        let hint = if self.hint == 0 { "Hint" } else { "Show move" };
        match btn_row(ui, &[(hint, ready && self.hint < 2), ("Take back", my_last.is_some()), ("Resign", true)]) {
            Some(0) => self.hint += 1,
            Some(1) => {
                self.retrying = false;
                self.take_back_to(my_last.unwrap(), sh);
            }
            Some(_) => self.leave_or_confirm(sh),
            None => {}
        }
    }

    /// Nothing to resign before the first move: just go back to the setup screen.
    fn leave_or_confirm(&mut self, sh: &mut Shared) {
        if self.game.len() < 2 {
            self.to_setup(sh);
        } else {
            self.confirm_resign = true;
        }
    }

    fn to_setup(&mut self, sh: &mut Shared) {
        sh.bot.cancel();
        sh.coach.cancel();
        sh.profile.unfinished = None;
        sh.profile.save();
        self.begin(Game::default(), self.bot, if self.side == Side::Black { BLACK } else { WHITE }, self.coached);
        self.phase = Phase::Setup;
    }

    fn over_card(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let (title, why) = self.result.clone().unwrap_or_default();
        card(ui, CARD, |ui| {
            ui.horizontal(|ui| {
                ui.label(head(title, 21.0));
                ui.label(muted(why));
            });
            if let Some(d) = self.rating_change {
                let change = if d.abs() < 0.5 { "no change".into() } else { format!("{d:+.0}") };
                ui.label(format!("Rating {:.0}  ({change})", sh.profile.rating));
            }
            if primary(ui, "Review this game") {
                let saved = sh.profile.games.last().cloned();
                if let Some(saved) = saved {
                    sh.goto = Some(Goto::Review(saved, std::mem::take(&mut self.evals)));
                    self.evals = vec![None; self.game.len() + 1];
                }
            }
            match btn_row(ui, &[("Rematch", true), ("New game", true)]) {
                Some(0) => self.begin(Game::default(), self.bot, self.player ^ 1, self.coached),
                Some(_) => self.to_setup(sh),
                None => {}
            }
        });
    }

    fn coach_card(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if let Some(i) = self.halted {
            self.mistake_card(ui, sh, i);
            return;
        }
        // Looking back: show what was said about that move.
        if self.cursor < self.game.len() || self.phase == Phase::Over {
            if let Some(i) = self.cursor.checked_sub(1) {
                if let Some(r) = &self.reports[i] {
                    report_card(ui, &self.game.san(i), r);
                }
            }
            return;
        }
        let n = self.game.len();
        if !self.players_turn() {
            let judging = n > 0 && self.reports[n - 1].is_none();
            speech(ui, None, if judging { "Looking at your move..." } else { "Your opponent is thinking..." });
            return;
        }

        let mine = n.checked_sub(2).and_then(|i| self.reports[i].as_ref());
        let theirs = n.checked_sub(1).and_then(|i| self.reports[i].as_ref());
        let mut say = String::new();
        let mut grade = None;
        if let Some(r) = mine {
            grade = Some(r.grade);
            if self.praise == Some(n - 2) {
                say += "Much better. ";
            }
            say += &r.text;
            // Real mistakes stop the game instead, so the answer isn't spoiled there.
            if matches!(r.grade, Grade::Good | Grade::Inaccuracy) {
                say = format!("{say} {}", r.better);
            }
        }
        if n == 0 {
            say = "Your move. Aim for the center, bring your pieces out, and castle early.".into();
        }
        if self.hint == 1 {
            if let Some(h) = self.evals[n].as_ref().and_then(|a| coach::hint(self.game.now(), a)) {
                (say, grade) = (h, None);
            }
        } else if self.hint == 2 {
            if let Some(a) = &self.evals[n] {
                let (l, p) = (&a.lines[0], self.game.now());
                say = format!("{} {}.", p.san(l.pv[0]), coach::idea(p, l.pv[0], &l.pv, l.score));
                grade = None;
            }
        }
        if say.is_empty() {
            say = "Your move.".into();
        }
        speech(ui, grade, &say);

        if self.hint == 0 {
            if let Some(r) = theirs.filter(|r| r.grade.is_error()) {
                let m = self.game.san(n - 1);
                let note = if r.grade == Grade::Miss {
                    format!("{m} let you off the hook. Make the most of it.")
                } else {
                    format!("{m} was a mistake by your opponent. Can you punish it?")
                };
                note_card(ui, GREEN, &note);
            } else if sh.profile.settings.warn_threats && !openings::is_known(self.game.now()) {
                if let Some((_, t)) = coach::threat_against_mover(self.game.now()) {
                    note_card(ui, AMBER, &t);
                }
            }
        }
    }

    fn mistake_card(&mut self, ui: &mut Ui, sh: &mut Shared, i: usize) {
        let r = self.reports[i].clone().unwrap();
        let san = self.game.san(i);
        let line_len = r.reply_line.len();
        let mut act = None;
        card(ui, CARD, |ui| {
            grade_title(ui, &san, r.grade);
            ui.label(&r.text);
            if self.show_better {
                ui.label(RichText::new(&r.better).color(GREEN));
            }
            ui.add_space(2.0);
            if primary(ui, "Take it back and try again") {
                act = Some(0);
            }
            let second = if self.show_better { "Play it out" } else { "Show better move" };
            if let Some(k) = btn_row(ui, &[("Show me why", line_len > 0), (second, true)]) {
                act = Some(1 + k);
            }
            if btn(ui, "Keep going anyway") {
                act = Some(3);
            }
        });
        match act {
            Some(0) => {
                self.retrying = true;
                self.take_back_to(i, sh);
            }
            Some(1) => {
                let mut line = vec![];
                line.extend(r.reply_line.iter().take(6));
                self.demo = Some(Demo::new(self.game.positions[i + 1], Some(self.game.moves[i]), line, "How it gets punished"));
            }
            Some(2) if self.show_better => {
                let line = r.best_line.iter().copied().take(6).collect();
                self.demo = Some(Demo::new(self.game.positions[i], None, line, "The better way"));
            }
            Some(2) => self.show_better = true,
            Some(_) => {
                self.halted = None;
                self.retrying = false;
                self.bot_not_before = Instant::now() + Duration::from_millis(300);
                ui.ctx().request_repaint();
            }
            None => {}
        }
    }
}

fn bot_card(ui: &mut Ui, b: &bots::Bot, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    let p = ui.painter();
    let fill = if on || r.hovered() { CARD_HOVER } else { CARD };
    p.rect_filled(rect, 8, fill);
    if on {
        p.rect_stroke(rect, 8, Stroke::new(2.0, GREEN), StrokeKind::Inside);
    } else if r.has_focus() {
        p.rect_stroke(rect, 8, Stroke::new(1.0, MUTED), StrokeKind::Inside);
    }
    p.text(rect.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, b.elo, bold(20.0), if on { GREEN } else { TEXT });
    let x = rect.left() + 78.0;
    p.text(pos2(x, rect.top() + 8.0), Align2::LEFT_TOP, b.name, bold(15.0), TEXT);
    let g = p.layout(b.blurb.into(), regular(12.0), MUTED, rect.right() - x - 8.0);
    p.galley(pos2(x, rect.top() + 27.0), g, MUTED);
    r.on_hover_cursor(CursorIcon::PointingHand)
}
