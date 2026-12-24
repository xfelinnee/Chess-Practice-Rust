//! Past games: pick one, see every move graded, retry the bad ones.

use super::board_view::{eval_bar, BoardView, Scene};
use super::theme::*;
use super::widgets::{self, *};
use widgets::Area;
use super::{Goto, Shared};
use chesscore::board::*;
use chesscore::bots;
use chesscore::coach::{self, Grade, Report};
use chesscore::game::Game;
use chesscore::profile::{date, Lesson, SavedGame};
use chesscore::search::{Analysis, Limits};
use chesscore::service::Job;
use eframe::egui::*;

struct Retry {
    ply: usize,
    tried: Option<Move>,
    after: Option<Analysis>,
    verdict: Option<Report>,
}

struct Open {
    saved: SavedGame,
    /// Where it lives in profile.games (matched by date and moves).
    game: Game,
    evals: Vec<Option<Analysis>>,
    reports: Vec<Option<Report>>,
    cursor: usize,
    demo: Option<Demo>,
    retry: Option<Retry>,
    finished: bool,
    copied: bool,
}

#[derive(Default)]
pub struct Review {
    open: Option<Open>,
    view: BoardView,
    serial: u64,
    /// (tag, position index); usize::MAX marks the retry check.
    pending: Option<(u64, usize)>,
}

impl Review {
    #[cfg(feature = "devtools")]
    pub fn view_rect(&self) -> (Option<Rect>, bool) {
        (self.view.rect, self.view.flipped)
    }
    pub fn forget_pending(&mut self) {
        self.pending = None;
    }

    pub fn open(&mut self, saved: SavedGame, evals: Vec<Option<Analysis>>) {
        let Some(game) = Game::from_uci(&saved.moves) else { return };
        let n = game.len();
        let evals = if evals.len() == n + 1 { evals } else { vec![None; n + 1] };
        self.view.reset();
        self.view.flipped = saved.player == BLACK;
        self.pending = None;
        self.open = Some(Open {
            saved,
            reports: vec![None; n],
            evals,
            cursor: 0,
            demo: None,
            retry: None,
            finished: false,
            copied: false,
            game,
        });
    }

    pub fn on_analysis(&mut self, tag: u64, a: Analysis) {
        let Some((t, i)) = self.pending else { return };
        if t != tag {
            return;
        }
        self.pending = None;
        if let Some(o) = &mut self.open {
            if i == usize::MAX {
                if let Some(r) = &mut o.retry {
                    r.after = Some(a);
                }
            } else {
                o.evals[i] = Some(a);
            }
        }
    }

    fn tick(&mut self, sh: &mut Shared) {
        let Some(o) = &mut self.open else { return };
        let n = o.game.len();
        for i in 0..n {
            if o.reports[i].is_some() {
                continue;
            }
            let ended = i + 1 == n && o.game.positions[n].status() != Status::Ongoing;
            if let (Some(b), true) = (&o.evals[i], o.evals[i + 1].is_some() || ended) {
                let r = coach::judge(&o.game.positions[i], o.game.moves[i], b, o.evals[i + 1].as_ref());
                o.reports[i] = Some(r);
            }
        }
        if !o.finished && o.reports.iter().all(|r| r.is_some()) {
            o.finished = true;
            o.saved.accuracy = accuracies(&o.reports);
            if let Some(g) = sh.profile.games.iter_mut().rev().find(|g| g.when == o.saved.when && g.moves == o.saved.moves) {
                g.accuracy = o.saved.accuracy;
            }
            for (i, r) in o.reports.iter().enumerate() {
                let r = r.as_ref().unwrap();
                if o.game.positions[i].stm == o.saved.player && r.grade.is_error() {
                    let fen = o.game.positions[i].fen();
                    // Don't reset progress on ones already being practised.
                    if !sh.profile.lessons.iter().any(|l| l.fen == fen) {
                        let played = o.game.moves[i].uci();
                        sh.profile.add_lesson(Lesson { fen, played, best: r.best.uci(), grade: r.grade, solved: 0 });
                    }
                }
            }
            sh.profile.save();
        }

        if self.pending.is_some() {
            return;
        }
        // A retry attempt goes first, then whatever is still missing.
        let mut job = None;
        if let Some(r) = &mut o.retry {
            if let (Some(m), None) = (r.tried, &r.verdict) {
                let p = o.game.positions[r.ply];
                let q = p.make(m);
                if r.after.is_some() || q.status() != Status::Ongoing {
                    r.verdict = Some(coach::judge(&p, m, o.evals[r.ply].as_ref().unwrap(), r.after.as_ref()));
                    let good = !r.verdict.as_ref().unwrap().grade.is_error();
                    let on = sh.profile.settings.sound;
                    if good { sh.sound.play_good(on) } else { sh.sound.play_alert(on) }
                } else {
                    let mut past = o.game.keys_before(r.ply);
                    past.push(p.key);
                    job = Some((usize::MAX, q, past, 1, 400_000));
                }
            }
        }
        if job.is_none() {
            job = (0..=n)
                .find(|&i| o.evals[i].is_none() && o.game.positions[i].status() == Status::Ongoing)
                .map(|i| (i, o.game.positions[i], o.game.keys_before(i), 2, 300_000));
        }
        if let Some((i, pos, past, multipv, nodes)) = job {
            self.serial += 1;
            self.pending = Some((self.serial, i));
            sh.coach.submit(Job::Analyse { tag: self.serial, pos, past, limits: Limits::nodes(nodes), multipv });
        }
    }

    pub fn show(&mut self, ui: &mut Ui, sh: &mut Shared) {
        self.tick(sh);
        if self.open.is_none() {
            self.list(ui, sh);
            return;
        }
        let o = self.open.as_mut().unwrap();
        if let Some(d) = &mut o.demo {
            d.tick(ui, &mut self.view);
        }
        if let Some(c) = nav_keys(ui, o.cursor, o.game.len()) {
            go_to(o, &mut self.view, c);
        }
        if ui.input(|i| i.key_pressed(Key::F)) {
            self.view.flipped = !self.view.flipped;
        }

        let area = split(ui, true);
        sh.art.prepare(ui.ctx(), area.board.width() / 8.0);
        self.board(ui, sh, &area);
        let mut close = false;
        panel(ui, area.panel, |ui| close = self.side_panel(ui, sh));
        if close {
            sh.coach.cancel();
            self.pending = None;
            self.open = None;
        }
    }

    fn board(&mut self, ui: &mut Ui, sh: &mut Shared, area: &Area) {
        let o = self.open.as_mut().unwrap();
        let c = o.cursor;
        let mut arrows = Vec::new();
        let mut badge = None;
        let mut movable = None;
        let (pos, last);
        if let Some(d) = &o.demo {
            (pos, last) = d.current();
        } else if let Some(r) = &o.retry {
            let base = o.game.positions[r.ply];
            match r.tried {
                Some(m) => {
                    (pos, last) = (base.make(m), Some(m));
                    badge = r.verdict.as_ref().map(|v| (m.to(), v.grade));
                }
                None => {
                    (pos, last) = (base, r.ply.checked_sub(1).map(|i| o.game.moves[i]));
                    movable = Some(base.stm);
                }
            }
        } else {
            (pos, last) = (o.game.positions[c], c.checked_sub(1).map(|i| o.game.moves[i]));
            if let Some(r) = c.checked_sub(1).and_then(|i| o.reports[i].as_ref()) {
                badge = Some((o.game.moves[c - 1].to(), r.grade));
                if !r.better.is_empty() {
                    arrows.push((r.best.from(), r.best.to(), GREEN));
                }
            }
        }
        let bot = bots::by_elo(o.saved.bot_elo);
        let names = ["You".to_string(), format!("{} ({})", bot.name, bot.elo)];
        let name_of = |color: u8| &names[(color != o.saved.player) as usize];
        let up = if self.view.flipped { WHITE } else { BLACK };
        name_strip(ui, area.top, name_of(up), &pos, up, sh);
        name_strip(ui, area.bottom, name_of(up ^ 1), &pos, up ^ 1, sh);

        let score = o.evals[c].as_ref().and_then(|a| a.lines.first()).map(|l| if o.game.positions[c].stm == WHITE { l.score } else { -l.score });
        let score = score.or_else(|| c.checked_sub(1).and_then(|i| o.reports[i].as_ref()).map(|r| r.white_score));
        eval_bar(ui, area.bar, if o.demo.is_none() && o.retry.is_none() { score } else { None }, self.view.flipped);

        let scene =
            Scene { pos: &pos, last, movable, arrows, badge, glow: None, settings: &sh.profile.settings, art: &sh.art };
        if let Some(m) = self.view.show(ui, area.board, &scene) {
            sh.sound.play_for(&pos, m, sh.profile.settings.sound);
            if let Some(r) = &mut o.retry {
                r.tried = Some(m);
                self.view.reset();
                // Let this jump ahead of the background review.
                sh.coach.cancel();
                self.pending = None;
                ui.ctx().request_repaint();
            }
        }
    }

    /// Returns true to go back to the list.
    fn side_panel(&mut self, ui: &mut Ui, sh: &mut Shared) -> bool {
        let o = self.open.as_mut().unwrap();
        let mut close = false;
        let me = o.saved.player;
        ui.horizontal(|ui| {
            ui.label(head("Game review", 20.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = btn(ui, "All games");
                if btn(ui, if o.copied { "Copied" } else { "Copy PGN" }) {
                    ui.ctx().copy_text(pgn(&o.saved, &o.game));
                    o.copied = true;
                }
            });
        });
        let done = o.reports.iter().filter(|r| r.is_some()).count();
        if !o.finished {
            let f = done as f32 / o.game.len().max(1) as f32;
            ui.add(ProgressBar::new(f).desired_height(6.0).fill(GREEN));
            ui.label(muted(format!("Reviewing move {} of {}", done, o.game.len())));
        } else if let Some(acc) = o.saved.accuracy {
            let (mine, theirs) = if me == WHITE { acc } else { (acc.1, acc.0) };
            card(ui, CARD, |ui| {
                ui.horizontal(|ui| {
                    stat(ui, "Your accuracy", &format!("{mine:.0}%"));
                    ui.add_space(14.0);
                    stat(ui, "Opponent", &format!("{theirs:.0}%"));
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    for g in Grade::ALL {
                        if g == Grade::Forced {
                            continue;
                        }
                        let n = o
                            .reports
                            .iter()
                            .enumerate()
                            .filter(|(i, r)| o.game.positions[*i].stm == me && r.as_ref().unwrap().grade == g)
                            .count();
                        if n > 0 {
                            let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                            badge(ui.painter(), r.center(), 9.0, g);
                            resp.on_hover_text(g.label());
                            ui.label(n.to_string());
                            ui.add_space(5.0);
                        }
                    }
                });
            });
        }
        if let Some(c) = graph(ui, o) {
            go_to(o, &mut self.view, c);
        }

        if let Some(d) = &o.demo {
            if demo_card(ui, d) {
                o.demo = None;
                self.view.reset();
            }
        } else if o.retry.is_some() {
            retry_card(ui, o, &mut self.view);
        } else if let Some(i) = o.cursor.checked_sub(1) {
            if let Some(r) = o.reports[i].clone() {
                let san = o.game.san(i);
                report_card(ui, &san, &r);
                let mine = o.game.positions[i].stm == me;
                let bad = !r.better.is_empty();
                match btn_row(ui, &[("Retry", bad && mine), ("Better line", bad), ("What follows", !r.reply_line.is_empty())]) {
                    Some(0) => {
                        o.retry = Some(Retry { ply: i, tried: None, after: None, verdict: None });
                        self.view.reset();
                    }
                    Some(1) => {
                        let line = r.best_line.iter().copied().take(8).collect();
                        let before = i.checked_sub(1).map(|k| o.game.moves[k]);
                        o.demo = Some(Demo::new(o.game.positions[i], before, line, "The better line"));
                    }
                    Some(_) => {
                        let line = r.reply_line.iter().copied().take(8).collect();
                        o.demo = Some(Demo::new(o.game.positions[i + 1], Some(o.game.moves[i]), line, "Best play from here"));
                    }
                    None => {}
                }
            }
        } else {
            speech(ui, None, "Step through the game with the arrow keys, or jump straight to your mistakes.");
        }

        if let Some(c) = move_list(ui, &o.game, &o.reports, o.cursor, ui.available_height() - 92.0) {
            go_to(o, &mut self.view, c);
        }
        if let Some(c) = nav_row(ui, o.cursor, o.game.len()) {
            go_to(o, &mut self.view, c);
        }
        let next_bad = |from: usize| {
            (from..o.game.len()).find(|&i| {
                o.game.positions[i].stm == me
                    && o.reports[i].as_ref().is_some_and(|r| r.grade.is_error() || r.grade == Grade::Inaccuracy)
            })
        };
        let target = next_bad(o.cursor).or_else(|| next_bad(0));
        let can_play = o.game.positions[o.cursor].status() == Status::Ongoing;
        match btn_row(ui, &[("Next mistake", target.is_some()), ("Play from here", can_play)]) {
            Some(0) => go_to(o, &mut self.view, target.unwrap() + 1),
            Some(_) => {
                let mut g = o.game.clone();
                g.truncate(o.cursor);
                sh.goto = Some(Goto::PlayFrom(g, o.saved.bot_elo, me));
            }
            None => {}
        }
        close
    }

    fn list(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let mut pick = None;
        page(ui, "Your games", |ui| {
            if sh.profile.games.is_empty() {
                card(ui, CARD, |ui| {
                    ui.label(head("No games yet", 17.0));
                    ui.label(muted("Finish a game against a bot and it shows up here, ready to be reviewed move by move."));
                });
            }
            for g in sh.profile.games.iter().rev() {
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::click());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let p = ui.painter();
                p.rect_filled(rect, 8, if r.hovered() || r.has_focus() { CARD_HOVER } else { CARD });
                let (word, color) = outcome_word(g);
                p.text(rect.left_center() + vec2(16.0, 0.0), Align2::LEFT_CENTER, word, bold(16.0), color);
                let b = bots::by_elo(g.bot_elo);
                let x = rect.left() + 82.0;
                let side = if g.player == WHITE { "White" } else { "Black" };
                p.text(pos2(x, rect.top() + 10.0), Align2::LEFT_TOP, format!("{} ({}), you had {side}", b.name, b.elo), bold(15.0), TEXT);
                let opening = if g.opening.is_empty() { "Unusual opening" } else { &g.opening };
                p.text(pos2(x, rect.top() + 31.0), Align2::LEFT_TOP, opening, regular(13.0), MUTED);
                let (y, m, d) = date(g.when);
                let right = rect.right() - 16.0;
                p.text(pos2(right, rect.top() + 10.0), Align2::RIGHT_TOP, format!("{y}-{m:02}-{d:02}"), regular(13.0), MUTED);
                let note = match g.accuracy {
                    Some(a) => format!("{:.0}% accuracy", if g.player == WHITE { a.0 } else { a.1 }),
                    None => "Not reviewed".into(),
                };
                let note = format!("{}  ·  {note}", if g.coached { "With coach" } else { "Rated" });
                p.text(pos2(right, rect.top() + 31.0), Align2::RIGHT_TOP, note, regular(13.0), MUTED);
                note_button("saved game", &r);
                if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    pick = Some(g.clone());
                }
            }
        });
        if let Some(g) = pick {
            self.open(g, vec![]);
        }
    }
}

fn outcome_word(g: &SavedGame) -> (&'static str, Color32) {
    match (g.result.as_str(), g.player) {
        ("1-0", WHITE) | ("0-1", BLACK) => ("Won", GREEN),
        ("1/2-1/2", _) => ("Draw", MUTED),
        _ => ("Lost", RED),
    }
}

fn pgn(s: &SavedGame, g: &Game) -> String {
    let b = bots::by_elo(s.bot_elo);
    let bot = format!("{} (bot {})", b.name, b.elo);
    let (w, k) = if s.player == WHITE { ("You", bot.as_str()) } else { (bot.as_str(), "You") };
    let (y, m, d) = date(s.when);
    g.pgn(w, k, &format!("{y}.{m:02}.{d:02}"), &s.result)
}

fn go_to(o: &mut Open, view: &mut BoardView, c: usize) {
    o.demo = None;
    o.retry = None;
    if c == o.cursor + 1 {
        let m = o.game.moves[o.cursor];
        view.slide(m.from(), m.to());
    } else if c + 1 == o.cursor {
        let m = o.game.moves[c];
        view.slide(m.to(), m.from());
    } else {
        view.reset();
    }
    o.cursor = c;
}

fn retry_card(ui: &mut Ui, o: &mut Open, view: &mut BoardView) {
    let (mut again, mut stop) = (false, false);
    let r = o.retry.as_ref().unwrap();
    let p = o.game.positions[r.ply];
    card(ui, CARD, |ui| match (&r.tried, &r.verdict) {
        (None, _) => {
            ui.label(head("Find a better move", 17.0));
            ui.label(muted(format!("You played {}.", o.game.san(r.ply))));
            stop = btn(ui, "Give up");
        }
        (Some(_), None) => {
            ui.label("Checking your move...");
        }
        (Some(m), Some(v)) => {
            grade_title(ui, &p.san(*m), v.grade);
            ui.label(&v.text);
            let ok = v.grade < Grade::Inaccuracy;
            match btn_row(ui, &[("Try again", !ok), (if ok { "Continue" } else { "Give up" }, true)]) {
                Some(0) => again = true,
                Some(_) => stop = true,
                None => {}
            }
        }
    });
    if again {
        o.retry.as_mut().unwrap().tried = None;
        o.retry.as_mut().unwrap().after = None;
        o.retry.as_mut().unwrap().verdict = None;
        view.reset();
    }
    if stop {
        o.retry = None;
        view.reset();
    }
}

/// Winning chances over the game; click to jump. Returns the chosen position.
fn graph(ui: &mut Ui, o: &Open) -> Option<usize> {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::click());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 6, Color32::from_rgb(0x3b, 0x39, 0x36));
    let n = o.game.len().max(1);
    let x = |i: usize| rect.left() + rect.width() * i as f32 / n as f32;
    let y = |white: i32| rect.bottom() - rect.height() * coach::win_pct(white) as f32 / 100.0;
    let mut prev = pos2(rect.left(), y(20));
    let mut area = Mesh::default();
    for (i, r) in o.reports.iter().enumerate() {
        let Some(r) = r else { break };
        let q = pos2(x(i + 1), y(r.white_score));
        // One mesh for the whole area, so no seams show between moves.
        let k = area.vertices.len() as u32;
        for v in [prev, q, pos2(q.x, rect.bottom()), pos2(prev.x, rect.bottom())] {
            area.colored_vertex(v, Color32::from_rgb(0xdf, 0xdc, 0xd6));
        }
        area.add_triangle(k, k + 1, k + 2);
        area.add_triangle(k, k + 2, k + 3);
        prev = q;
    }
    p.add(Shape::mesh(area));
    p.hline(rect.x_range(), rect.center().y, Stroke::new(1.0, Color32::from_rgb(0x8a, 0x86, 0x80)));
    for (i, r) in o.reports.iter().enumerate() {
        if let Some(r) = r.as_ref().filter(|r| r.grade.is_error() && o.game.positions[i].stm == o.saved.player) {
            p.circle(pos2(x(i + 1), y(r.white_score)), 4.0, grade_color(r.grade), Stroke::new(1.0, RAIL));
        }
    }
    p.vline(x(o.cursor), rect.y_range(), Stroke::new(2.0, GREEN));
    let at = resp.interact_pointer_pos().filter(|_| resp.clicked())?;
    Some((((at.x - rect.left()) / rect.width() * n as f32).round() as usize).min(o.game.len()))
}

pub fn stat(ui: &mut Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(muted(label));
        ui.label(head(value, 26.0));
    });
}

/// A scrolling page with a title, for screens without a board.
pub fn page(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let full = ui.max_rect();
    let w = (full.width() - 48.0).min(820.0);
    let rect = Rect::from_min_size(pos2(full.center().x - w / 2.0, full.top() + 24.0), vec2(w, full.height() - 36.0));
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        ui.label(head(title, 26.0));
        ui.add_space(8.0);
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, add);
    });
}
