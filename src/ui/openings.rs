//! Opening trainer: guided lessons, then practice games where the opponent
//! picks any of the taught replies, or now and then leaves the script.

use super::board_view::{BoardView, Scene};
use super::review::page;
use super::theme::*;
use super::widgets::{self, *};
use widgets::Area;
use super::{Goto, Shared};
use chesscore::board::*;
use chesscore::bots;
use chesscore::coach::{self, Grade};
use chesscore::game::Game;
use chesscore::profile::Profile;
use chesscore::repertoire::{key, Line, Opening, OPENINGS};
use chesscore::search::{Analysis, Limits};
use chesscore::service::Job;
use eframe::egui::*;
use std::time::{Duration, Instant};

/// How strong the opponent is when it leaves the script.
const STRAY_BOT: u32 = 1000;
/// One practice game in this many leaves the script.
const STRAY_ODDS: u64 = 5;

#[derive(PartialEq, Clone, Copy)]
enum State {
    /// The opponent moves at this time.
    Theirs(Instant),
    /// Waiting for the engine to pick a move that isn't in the lessons.
    Straying,
    Yours,
    Done,
    /// The opponent played something the lessons don't cover.
    Strayed,
}

struct Run {
    line: usize,
    /// Lesson with arrows, or a practice game.
    lesson: bool,
    game: Game,
    cursor: usize,
    state: State,
    /// Step at which the opponent leaves the script.
    stray_at: Option<usize>,
    wrong: Option<String>,
    misses: u8,
    hint: u8,
    /// No wrong moves and no hints so far.
    clean: bool,
    analysis: Option<Analysis>,
    show_move: bool,
}

#[derive(Default)]
pub struct OpeningsPage {
    open: Option<usize>,
    run: Option<Run>,
    view: BoardView,
    pending: Option<u64>,
    serial: u64,
}

fn learned(p: &Profile, o: &Opening, l: &Line) -> bool {
    p.openings.get(&key(o, l)).is_some_and(|s| s.learned)
}
fn solid(p: &Profile, o: &Opening, l: &Line) -> bool {
    p.openings.get(&key(o, l)).is_some_and(|s| s.streak >= 2)
}

impl OpeningsPage {
    #[cfg(feature = "devtools")]
    pub fn view_rect(&self) -> (Option<Rect>, bool) {
        (self.view.rect, self.view.flipped)
    }
    /// The expected move (scripted UI test only).
    #[cfg(feature = "devtools")]
    pub fn answer(&self) -> Option<Move> {
        let r = self.run.as_ref().filter(|r| r.state == State::Yours)?;
        Some(OPENINGS[self.open?].lines[r.line].steps[r.game.len()].mv)
    }
    /// Some other legal move (scripted UI test only).
    #[cfg(feature = "devtools")]
    pub fn wrong_answer(&self) -> Option<Move> {
        let a = self.answer()?;
        let p = *self.run.as_ref()?.game.now();
        p.legal_moves().iter().copied().find(|&m| m != a && m.promo().is_none() && p.make(m).status() != Status::Checkmate)
    }

    /// The engine was handed to another page; ask again when needed.
    pub fn forget_pending(&mut self) {
        self.pending = None;
    }

    pub fn on_analysis(&mut self, tag: u64, a: Analysis) {
        if self.pending == Some(tag) {
            self.pending = None;
            if let Some(r) = &mut self.run {
                r.analysis = Some(a);
            }
        }
    }

    /// The engine chose the opponent's off-script move.
    pub fn on_bot(&mut self, tag: u64, mv: Option<Move>, sh: &mut Shared) {
        if self.pending != Some(tag) {
            return;
        }
        self.pending = None;
        let (Some(o), Some(r), Some(m)) = (self.open, &mut self.run, mv) else { return };
        // It may have picked something a lesson covers after all; then try
        // again on the next move.
        r.stray_at = Some(r.game.len() + 2);
        let known = OPENINGS[o].lines.iter().position(|l| {
            l.steps.len() > r.game.len()
                && l.steps.iter().zip(&r.game.moves).all(|(s, x)| s.mv == *x)
                && l.steps[r.game.len()].mv == m
        });
        r.state = match known {
            Some(i) => {
                r.line = i;
                State::Yours
            }
            None => State::Strayed,
        };
        self.play(m, true, sh);
    }

    fn start(&mut self, line: usize, lesson: bool, sh: &mut Shared) {
        let o = &OPENINGS[self.open.unwrap()];
        sh.coach.cancel();
        self.pending = None;
        let theirs: Vec<usize> = (0..o.lines[line].steps.len())
            .filter(|i| i % 2 != o.side as usize && *i > 0)
            .collect();
        // Only once the basics are in: the first games should show the trap.
        let ready = o.lines.iter().filter(|l| learned(&sh.profile, o, l)).count() >= 2;
        let forced = cfg!(feature = "devtools") && std::env::var("CHESS_STRAY").is_ok();
        let stray = !lesson && ready && (forced || sh.random() % STRAY_ODDS == 0);
        let stray_at = stray.then(|| theirs[sh.random() as usize % theirs.len()]);
        let wait = Instant::now() + Duration::from_millis(600);
        self.view.reset();
        self.view.flipped = o.side == BLACK;
        self.run = Some(Run {
            line,
            lesson,
            game: Game::default(),
            cursor: 0,
            state: if o.side == WHITE { State::Yours } else { State::Theirs(wait) },
            stray_at,
            wrong: None,
            misses: 0,
            hint: 0,
            clean: true,
            analysis: None,
            show_move: false,
        });
    }

    /// Pick the opponent's plan for a practice game: common replies more often,
    /// well-known ones less often, never the same one twice running.
    fn start_game(&mut self, sh: &mut Shared) {
        let o = &OPENINGS[self.open.unwrap()];
        let last = self.run.as_ref().map(|r| r.line);
        let w: Vec<u32> = o
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| match () {
                _ if Some(i) == last => 0,
                _ if solid(&sh.profile, o, l) => l.weight,
                _ => l.weight * 3,
            })
            .collect();
        let mut at = (sh.random() % w.iter().sum::<u32>() as u64) as u32;
        let line = w.iter().position(|&x| {
            let here = at < x;
            at = at.wrapping_sub(if here { 0 } else { x });
            here
        });
        self.start(line.unwrap_or(0), false, sh);
    }

    /// Put a move on the board; the caller sets the state.
    fn play(&mut self, m: Move, slide: bool, sh: &mut Shared) {
        let r = self.run.as_mut().unwrap();
        sh.sound.play_for(r.game.now(), m, sh.profile.settings.sound);
        if slide {
            self.view.slide(m.from(), m.to());
        } else {
            self.view.reset();
        }
        r.game.push(m);
        r.cursor = r.game.len();
        r.wrong = None;
        r.misses = 0;
        r.hint = 0;
    }

    fn finish(&mut self, sh: &mut Shared) {
        let o = &OPENINGS[self.open.unwrap()];
        let r = self.run.as_mut().unwrap();
        r.state = State::Done;
        let l = &o.lines[r.line];
        let s = sh.profile.openings.entry(key(o, l)).or_default();
        // A first meeting is taught with arrows, so it can't count as a clean game.
        if !r.lesson && s.learned {
            s.streak = if r.clean { s.streak.saturating_add(1) } else { 0 };
        }
        s.learned = true;
        sh.profile.save();
        sh.sound.play_good(sh.profile.settings.sound);
    }

    fn your_move(&mut self, m: Move, sh: &mut Shared) {
        let o = &OPENINGS[self.open.unwrap()];
        let r = self.run.as_mut().unwrap();
        let want = &o.lines[r.line].steps[r.game.len()];
        let mates = r.game.now().make(m).status() == Status::Checkmate;
        if m != want.mv && !mates {
            r.wrong = Some(r.game.now().san(m));
            r.misses = r.misses.saturating_add(1);
            r.clean = false;
            sh.sound.play_alert(sh.profile.settings.sound);
            self.view.reset();
            return;
        }
        self.play(m, false, sh);
        let r = self.run.as_mut().unwrap();
        if mates || r.game.len() >= o.lines[r.line].steps.len() {
            self.finish(sh);
        } else {
            r.state = State::Theirs(Instant::now() + Duration::from_millis(550));
        }
    }

    fn tick(&mut self, ui: &Ui, sh: &mut Shared) {
        let (Some(o), Some(r)) = (self.open, &mut self.run) else { return };
        let n = r.game.len();
        match r.state {
            State::Theirs(at) => {
                let now = Instant::now();
                if r.cursor != n {
                    return;
                }
                if now < at {
                    ui.ctx().request_repaint_after(at - now);
                } else if r.stray_at == Some(n) {
                    r.state = State::Straying;
                } else {
                    let m = OPENINGS[o].lines[r.line].steps[n].mv;
                    r.state = State::Yours;
                    self.play(m, true, sh);
                }
            }
            State::Straying if self.pending.is_none() => {
                self.serial += 1;
                self.pending = Some(self.serial);
                let (pos, past) = (*r.game.now(), r.game.keys_before(n));
                let params = bots::by_elo(STRAY_BOT).params;
                let seed = sh.random();
                sh.coach.submit(Job::Bot { tag: self.serial, pos, past, params, ply: n, seed });
            }
            State::Strayed if self.pending.is_none() && r.analysis.is_none() && r.game.outcome().is_none() => {
                self.serial += 1;
                self.pending = Some(self.serial);
                let (pos, past) = (*r.game.now(), r.game.keys_before(n));
                sh.coach.submit(Job::Analyse { tag: self.serial, pos, past, limits: Limits::time(700), multipv: 1 });
            }
            _ => {}
        }
    }

    // --------------------------------------------------------------- UI

    pub fn show(&mut self, ui: &mut Ui, sh: &mut Shared) {
        self.tick(ui, sh);
        match self.open {
            None => self.list(ui, sh),
            Some(o) => {
                let area = split(ui, false);
                sh.art.prepare(ui.ctx(), area.board.width() / 8.0);
                if self.run.is_some() {
                    self.run_board(ui, sh, &area);
                    panel(ui, area.panel, |ui| self.run_panel(ui, sh));
                } else {
                    preview(&mut self.view, ui, sh, &area, &OPENINGS[o]);
                    panel(ui, area.panel, |ui| self.menu(ui, sh));
                }
            }
        }
    }

    fn list(&mut self, ui: &mut Ui, sh: &mut Shared) {
        sh.art.prepare(ui.ctx(), 64.0);
        page(ui, "Openings", |ui| {
            ui.label("Learn a trap, then play practice games where it comes up. You also learn what to do when they dodge it.");
            ui.label(muted("Only want a few? The three marked Start here cover White, 1.e4 and 1.d4."));
            for (side, title) in [(WHITE, "When you play White"), (BLACK, "When you play Black")] {
                ui.add_space(8.0);
                ui.label(head(title, 17.0));
                for (i, o) in OPENINGS.iter().enumerate().filter(|(_, o)| o.side == side) {
                    let r = opening_card(ui, o, sh);
                    note_button(o.name, &r);
                    if r.clicked() {
                        self.open = Some(i);
                        self.run = None;
                        self.view.reset();
                    }
                }
            }
        });
    }

    /// One opening: what it is, and every line in it.
    fn menu(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let o = &OPENINGS[self.open.unwrap()];
        ui.horizontal(|ui| {
            if btn(ui, "Back") {
                self.open = None;
            }
            ui.add_space(4.0);
            ui.label(head(o.name, 19.0));
        });
        ui.add_space(2.0);
        ui.label(o.about);
        let next = o.lines.iter().position(|l| !learned(&sh.profile, o, l));
        let started = o.lines.iter().any(|l| learned(&sh.profile, o, l));
        let mut go = None;
        if !started {
            if primary(ui, "Teach me") {
                go = Some((0, true));
            }
        } else {
            if primary(ui, "Play a practice game") {
                self.start_game(sh);
                return;
            }
            if let Some(n) = next {
                if btn(ui, "Learn the next what-if") {
                    go = Some((n, true));
                }
            }
        }
        ui.add_space(4.0);
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, l) in o.lines.iter().enumerate() {
                if i == 1 {
                    ui.add_space(4.0);
                    ui.label(muted("What if..."));
                }
                let r = line_row(ui, l, learned(&sh.profile, o, l), solid(&sh.profile, o, l));
                note_button(&format!("line {}", l.id), &r);
                if r.clicked() {
                    go = Some((i, true));
                }
            }
            ui.add_space(6.0);
            ui.label(RichText::new("How good is it really?").font(bold(14.0)));
            ui.label(muted(o.honest));
        });
        if let Some((l, lesson)) = go {
            self.start(l, lesson, sh);
        }
    }

    fn run_board(&mut self, ui: &mut Ui, sh: &mut Shared, area: &Area) {
        let o = &OPENINGS[self.open.unwrap()];
        let r = self.run.as_mut().unwrap();
        if let Some(c) = nav_keys(ui, r.cursor, r.game.len()) {
            go_to(&mut self.view, r, c);
        }
        if ui.input(|i| i.key_pressed(Key::F)) {
            self.view.flipped = !self.view.flipped;
        }
        let pos = r.game.positions[r.cursor];
        let last = r.cursor.checked_sub(1).map(|i| r.game.moves[i]);
        let live = r.cursor == r.game.len();
        let mut arrows = Vec::new();
        let mut glow = None;
        if live && r.state == State::Yours {
            let m = o.lines[r.line].steps[r.cursor].mv;
            if guided(r, sh, o) || r.hint >= 2 || r.misses >= 2 {
                arrows.push((m.from(), m.to(), GREEN));
            } else if r.hint == 1 {
                glow = Some((m.from(), BLUE));
            }
        }
        if live && r.show_move {
            if let Some(m) = r.analysis.as_ref().and_then(|a| a.best()) {
                arrows.push((m.from(), m.to(), BLUE));
            }
        }
        let (me, them) = ("You".to_string(), "Opponent".to_string());
        let mine_below = (o.side == BLACK) == self.view.flipped;
        let (top, bottom) = if mine_below { (&them, &me) } else { (&me, &them) };
        name_strip(ui, area.top, top, &pos, if self.view.flipped { WHITE } else { BLACK }, sh);
        name_strip(ui, area.bottom, bottom, &pos, if self.view.flipped { BLACK } else { WHITE }, sh);
        let r = self.run.as_ref().unwrap();
        let scene = Scene {
            pos: &pos,
            last,
            movable: (live && r.state == State::Yours).then_some(o.side),
            arrows,
            badge: (r.state == State::Done && live).then(|| (last.unwrap().to(), Grade::Best)),
            glow,
            settings: &sh.profile.settings,
            art: &sh.art,
        };
        if let Some(m) = self.view.show(ui, area.board, &scene) {
            self.your_move(m, sh);
            ui.ctx().request_repaint();
        }
    }

    fn run_panel(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let o = &OPENINGS[self.open.unwrap()];
        let r = self.run.as_mut().unwrap();
        let l = &o.lines[r.line];
        ui.horizontal(|ui| {
            ui.label(head(if r.lesson { "Lesson" } else { "Practice game" }, 18.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(Label::new(RichText::new(o.name).color(MUTED).size(13.0)).truncate());
            });
        });

        let mut act = None;
        let n = r.game.len();
        match r.state {
            State::Done => {
                card(ui, CARD, |ui| {
                    let title = if l.ends_in_mate() { "Checkmate!" } else { "That's the line" };
                    ui.label(head(title, 20.0));
                    if !r.lesson {
                        ui.label(RichText::new(l.title).color(GREEN));
                    }
                    ui.label(l.payoff);
                    ui.add_space(2.0);
                    let next = o.lines.iter().position(|l| !learned(&sh.profile, o, l));
                    if r.lesson {
                        if let Some(i) = next {
                            if primary(ui, "Next what-if") {
                                act = Some(Act::Lesson(i));
                            }
                            if btn(ui, "Play a practice game") {
                                act = Some(Act::Game);
                            }
                        } else if primary(ui, "Play a practice game") {
                            act = Some(Act::Game);
                        }
                    } else if primary(ui, "Next practice game") {
                        act = Some(Act::Game);
                    }
                    if r.game.outcome().is_none() && finish_button(ui, sh, "Play on against a bot") {
                        act = Some(Act::PlayOn);
                    }
                });
            }
            State::Strayed => {
                let san = r.game.san(n - 1);
                card(ui, CARD, |ui| {
                    ui.label(head(format!("{san} isn't in the lessons"), 17.0));
                    ui.label("Good. This happens in real games all the time, so don't look for the trap. Use the plan:");
                    ui.label(o.plan);
                    if r.show_move {
                        let p = r.game.now();
                        match r.analysis.as_ref().and_then(|a| a.lines.first()) {
                            Some(x) if !x.pv.is_empty() => {
                                let t = format!("{} {}.", p.san(x.pv[0]), coach::idea(p, x.pv[0], &x.pv, x.score));
                                ui.label(RichText::new(t).color(BLUE));
                            }
                            _ => {
                                ui.label(muted("Thinking..."));
                            }
                        }
                    } else if btn(ui, "Show me a good move") {
                        r.show_move = true;
                    }
                    ui.add_space(2.0);
                    if primary(ui, "Play on with the coach") {
                        act = Some(Act::PlayOn);
                    }
                    replace_note(ui, sh);
                    if btn(ui, "Next practice game") {
                        act = Some(Act::Game);
                    }
                });
            }
            _ => {
                // What they just did, and what to do about it.
                let teach = guided(r, sh, o);
                if n > 0 && r.state == State::Yours {
                    let s = &l.steps[n - 1];
                    card(ui, CARD, |ui| {
                        ui.label(RichText::new(format!("They play {}", s.san)).font(bold(15.0)).color(MUTED));
                        ui.label(s.text);
                    });
                }
                if r.state == State::Yours {
                    let s = &l.steps[n];
                    if let Some(w) = &r.wrong {
                        let more = if teach {
                            "Follow the green arrow."
                        } else if r.misses >= 2 {
                            "The arrow shows it."
                        } else {
                            "Try again, or ask for a hint."
                        };
                        note_card(ui, RED, &format!("{w} isn't the move here. {more}"));
                    }
                    let reveal = teach || r.hint >= 2 || r.misses >= 2;
                    card(ui, CARD, |ui| {
                        if reveal {
                            ui.label(RichText::new(format!("Play {}", s.san)).font(bold(18.0)).color(GREEN));
                            ui.label(s.text);
                        } else {
                            ui.label(head("Your move", 17.0));
                            if r.hint == 1 {
                                let what = r.game.now().type_on(s.mv.from());
                                ui.label(format!("Move the highlighted {}.", coach::piece_name(what)));
                            } else if n == 0 {
                                ui.label("No arrows this time. Play the opening from memory.");
                            }
                        }
                    });
                } else {
                    speech(ui, None, "Your opponent is thinking...");
                }
            }
        }

        let playing = !matches!(r.state, State::Done | State::Strayed);
        if let Some(c) = move_list(ui, &r.game, &[], r.cursor, ui.available_height() - 92.0) {
            go_to(&mut self.view, r, c);
        }
        if let Some(c) = nav_row(ui, r.cursor, n) {
            go_to(&mut self.view, r, c);
        }
        let hintable = playing && r.state == State::Yours && r.cursor == n && !guided(r, sh, o) && r.hint < 2 && r.misses < 2;
        let hint = if r.hint == 0 { "Hint" } else { "Show move" };
        match btn_row(ui, &[(hint, hintable), ("Start over", n > 0), ("Leave", true)]) {
            Some(0) => {
                r.hint += 1;
                r.clean = false;
            }
            Some(1) => act = Some(if r.lesson { Act::Lesson(r.line) } else { Act::Again }),
            Some(_) => act = Some(Act::Leave),
            None => {}
        }

        match act {
            Some(Act::Lesson(i)) => self.start(i, true, sh),
            Some(Act::Again) => {
                let line = r.line;
                self.start(line, false, sh);
            }
            Some(Act::Game) => self.start_game(sh),
            Some(Act::PlayOn) => {
                let bot = sh.profile.last_bot;
                sh.goto = Some(Goto::PlayFrom(r.game.clone(), bot, o.side));
                self.run = None;
            }
            Some(Act::Leave) => {
                sh.coach.cancel();
                self.pending = None;
                self.run = None;
                self.view.reset();
            }
            None => {}
        }
    }
}

enum Act {
    Lesson(usize),
    Game,
    Again,
    PlayOn,
    Leave,
}

/// Show arrows and answers: always in lessons, and in practice games for
/// moves that have never been taught.
fn guided(r: &Run, sh: &Shared, o: &Opening) -> bool {
    r.lesson || !o.taught(r.line, r.game.len(), |l| learned(&sh.profile, o, l))
}

fn go_to(view: &mut BoardView, r: &mut Run, c: usize) {
    if c == r.cursor {
        return;
    }
    if c == r.cursor + 1 {
        let m = r.game.moves[r.cursor];
        view.slide(m.from(), m.to());
    } else if c + 1 == r.cursor {
        let m = r.game.moves[c];
        view.slide(m.to(), m.from());
    } else {
        view.reset();
    }
    r.cursor = c;
}

fn replace_note(ui: &mut Ui, sh: &Shared) {
    if sh.profile.unfinished.is_some() {
        ui.label(muted("This replaces your unfinished game."));
    }
}

fn finish_button(ui: &mut Ui, sh: &Shared, label: &str) -> bool {
    let hit = btn(ui, label);
    replace_note(ui, sh);
    hit
}

/// The main line's final position, as a taste of what you are learning.
fn preview(view: &mut BoardView, ui: &mut Ui, sh: &Shared, area: &Area, o: &Opening) {
    let l = &o.lines[0];
    let n = l.steps.len();
    let pos = l.position(n);
    view.flipped = o.side == BLACK;
    let last = l.steps[n - 1].mv;
    let scene = Scene {
        pos: &pos,
        last: Some(last),
        movable: None,
        arrows: vec![],
        badge: Some((last.to(), Grade::Best)),
        glow: None,
        settings: &sh.profile.settings,
        art: &sh.art,
    };
    view.show(ui, area.board, &scene);
    let text = if l.ends_in_mate() { "Where you want to end up: checkmate" } else { "Where you want to end up" };
    ui.painter().text(area.top.left_center(), Align2::LEFT_CENTER, text, bold(15.0), MUTED);
}

fn opening_card(ui: &mut Ui, o: &Opening, sh: &Shared) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, 8, if r.hovered() { CARD_HOVER } else { CARD });
    if r.has_focus() {
        p.rect_stroke(rect, 8, Stroke::new(1.0, MUTED), StrokeKind::Inside);
    }
    let icon = Rect::from_center_size(rect.left_center() + vec2(36.0, 0.0), vec2(44.0, 44.0));
    sh.art.piece(p, icon, o.side, o.icon, Color32::WHITE);
    let x = rect.left() + 72.0;
    let name = p.text(pos2(x, rect.top() + 11.0), Align2::LEFT_TOP, o.name, bold(17.0), TEXT);
    if o.starter {
        let g = p.layout_no_wrap("Start here".into(), bold(12.0), Color32::WHITE);
        let tag = Rect::from_min_size(pos2(name.right() + 10.0, rect.top() + 12.0), g.size() + vec2(14.0, 5.0));
        p.rect_filled(tag, 9, GREEN_DARK);
        p.galley(tag.min + vec2(7.0, 2.5), g, Color32::WHITE);
    }
    p.text(pos2(x, rect.top() + 36.0), Align2::LEFT_TOP, o.hook, regular(14.0), MUTED);
    let done = o.lines.iter().filter(|l| learned(&sh.profile, o, l)).count();
    let bar = Rect::from_min_size(pos2(rect.right() - 134.0, rect.top() + 40.0), vec2(118.0, 6.0));
    p.text(pos2(bar.right(), rect.top() + 14.0), Align2::RIGHT_TOP, format!("{done} of {} learned", o.lines.len()), regular(13.0), MUTED);
    p.rect_filled(bar, 3, RAIL);
    let mut full = bar;
    full.set_width(bar.width() * done as f32 / o.lines.len() as f32);
    p.rect_filled(full, 3, GREEN);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

fn line_row(ui: &mut Ui, l: &Line, learned: bool, solid: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, 7, if r.hovered() || r.has_focus() { CARD_HOVER } else { CARD });
    p.text(rect.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, l.title, regular(14.5), TEXT);
    let (text, color) = match (solid, learned) {
        (true, _) => ("Solid", GREEN),
        (_, true) => ("Learned", GREEN),
        _ => (["Rare", "Sometimes", "Common"][l.weight as usize - 1], MUTED),
    };
    p.text(rect.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, text, if solid { bold(13.0) } else { regular(13.0) }, color);
    r.on_hover_cursor(CursorIcon::PointingHand)
}
