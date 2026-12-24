//! The window: navigation, shared state, and the simpler pages.

mod board_view;
mod openings;
mod play;
mod puzzle;
mod review;
#[cfg(feature = "devtools")]
mod script;
mod sound;
pub mod theme;
mod widgets;

use chesscore::board::*;
use chesscore::bots::BOTS;
use chesscore::game::Game;
use chesscore::profile::{now, Profile, SavedGame, StepIn};
use chesscore::puzzles::THEMES;
use chesscore::search::Analysis;
use chesscore::service::{Reply, Service};
use eframe::egui::{self, *};
use review::{page, stat};
use theme::*;

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Page {
    Play,
    Openings,
    Puzzles,
    Review,
    Progress,
    Settings,
}

/// Requests from one page to open another.
pub enum Goto {
    Review(SavedGame, Vec<Option<Analysis>>),
    PlayFrom(Game, u32, u8),
    Theme(usize),
    Mistakes,
}

pub struct Shared {
    pub profile: Profile,
    /// Analysis for whichever page is showing.
    pub coach: Service,
    /// Opponent moves; separate so analysis never delays the bot.
    pub bot: Service,
    pub art: Art,
    pub sound: sound::Sound,
    pub goto: Option<Goto>,
    pub rng: u64,
}
impl Shared {
    pub fn random(&mut self) -> u64 {
        splitmix(&mut self.rng)
    }
}

pub struct App {
    page: Page,
    sh: Shared,
    play: play::Play,
    puzzle: puzzle::PuzzlePage,
    openings: openings::OpeningsPage,
    review: review::Review,
    #[cfg(feature = "devtools")]
    script: Option<script::Script>,
}

impl App {
    pub fn new(ctx: &egui::Context) -> App {
        theme::install(ctx);
        let wake = |ctx: &egui::Context| {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        };
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        let sh = Shared {
            profile: Profile::load(),
            coach: Service::new(32, wake(ctx)),
            bot: Service::new(4, wake(ctx)),
            art: Art::default(),
            sound: sound::Sound::new(),
            goto: None,
            rng: nanos ^ now(),
        };
        App {
            page: Page::Play,
            play: play::Play::new(&sh),
            puzzle: puzzle::PuzzlePage::new(&sh),
            openings: Default::default(),
            review: review::Review::default(),
            #[cfg(feature = "devtools")]
            script: script::Script::from_env(),
            sh,
        }
    }

    fn switch(&mut self, to: Page) {
        if to == self.page {
            return;
        }
        // The analysis engine serves one page at a time.
        self.sh.coach.cancel();
        self.play.forget_pending();
        self.puzzle.forget_pending();
        self.review.forget_pending();
        self.openings.forget_pending();
        self.page = to;
    }

    fn deliver(&mut self) {
        while let Some(r) = self.sh.coach.poll() {
            match (self.page, r) {
                (Page::Play, Reply::Analysis { tag, analysis }) => self.play.on_analysis(tag, analysis),
                (Page::Puzzles, Reply::Analysis { tag, analysis }) => self.puzzle.on_analysis(tag, analysis),
                (Page::Review, Reply::Analysis { tag, analysis }) => self.review.on_analysis(tag, analysis),
                (Page::Openings, Reply::Analysis { tag, analysis }) => self.openings.on_analysis(tag, analysis),
                (Page::Openings, Reply::Bot { tag, mv }) => self.openings.on_bot(tag, mv, &mut self.sh),
                _ => {}
            }
        }
    }

    fn follow(&mut self) {
        match self.sh.goto.take() {
            Some(Goto::Review(g, evals)) => {
                self.switch(Page::Review);
                self.review.open(g, evals);
            }
            Some(Goto::PlayFrom(g, bot, player)) => {
                self.switch(Page::Play);
                self.sh.bot.cancel();
                self.play.begin(g, bot, player, true);
            }
            Some(Goto::Theme(t)) => {
                self.switch(Page::Puzzles);
                self.puzzle.practise_theme(t);
            }
            Some(Goto::Mistakes) => {
                self.switch(Page::Puzzles);
                self.puzzle.practise_mistakes();
            }
            None => {}
        }
    }

    fn rail(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
            self.sh.art.piece(ui.painter(), r, WHITE, KNIGHT, Color32::WHITE);
            ui.label(head("Chess Practice", 16.0));
        });
        ui.add_space(14.0);
        let lessons = self.sh.profile.lessons.iter().filter(|l| l.solved < 2).count();
        for (p, label) in [
            (Page::Play, "Play"),
            (Page::Openings, "Openings"),
            (Page::Puzzles, "Puzzles"),
            (Page::Review, "Review games"),
            (Page::Progress, "Progress"),
            (Page::Settings, "Settings"),
        ] {
            let on = self.page == p;
            let text = RichText::new(label).font(if on { bold(16.0) } else { regular(16.0) });
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
            if on || r.hovered() || r.has_focus() {
                ui.painter().rect_filled(rect, 7, if on { CARD } else { PANEL });
            }
            if on {
                let mark = Rect::from_min_size(rect.min + vec2(0.0, 9.0), vec2(3.0, 24.0));
                ui.painter().rect_filled(mark, 2, GREEN);
            }
            ui.put(rect.shrink2(vec2(14.0, 0.0)), |ui: &mut Ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.label(text)).inner
            });
            if p == Page::Puzzles && lessons > 0 {
                ui.painter().text(rect.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, lessons, regular(13.0), MUTED);
            }
            note_button(&format!("nav {label}"), &r);
            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.switch(p);
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(4.0);
            ui.label(muted(format!("Puzzles {:.0}", self.sh.profile.puzzle_rating)));
            ui.label(muted(format!("Games {:.0}", self.sh.profile.rating)));
            ui.label(RichText::new("Your ratings").font(bold(13.0)).color(MUTED));
        });
    }

    fn progress(&mut self, ui: &mut Ui) {
        let sh = &mut self.sh;
        let pr = &sh.profile;
        let mut goto = None;
        page(ui, "Progress", |ui| {
            ui.columns(2, |c| {
                card(&mut c[0], CARD, |ui| {
                    ui.horizontal(|ui| {
                        stat(ui, "Game rating", &format!("{:.0}", pr.rating));
                        ui.add_space(20.0);
                        stat(ui, "Rated games", &pr.rated_games.to_string());
                    });
                    ui.label(muted(if pr.rated_games < 10 { "Settles after about 10 rated games." } else { "Changes only in rated games." }));
                });
                card(&mut c[1], CARD, |ui| {
                    ui.horizontal(|ui| {
                        stat(ui, "Puzzle rating", &format!("{:.0}", pr.puzzle_rating));
                        ui.add_space(20.0);
                        stat(ui, "Solved", &format!("{}/{}", pr.puzzles_solved, pr.puzzles_tried));
                        ui.add_space(20.0);
                        stat(ui, "Best streak", &pr.best_streak.to_string());
                    });
                    ui.label(muted(format!(
                        "Rush bests: {} in 3 min, {} in 5 min, {} survival",
                        pr.rush_best[0], pr.rush_best[1], pr.rush_best[2]
                    )));
                });
            });
            if pr.puzzle_history.len() > 1 {
                ui.add_space(6.0);
                ui.label(head("Puzzle rating over time", 17.0));
                history_chart(ui, &pr.puzzle_history);
            }
            let open = pr.lessons.iter().filter(|l| l.solved < 2).count();
            if open > 0 {
                ui.add_space(6.0);
                card(ui, CARD, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_min_height(34.0);
                        ui.label(format!("{open} position{} from your own games to work on", if open == 1 { "" } else { "s" }));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if btn(ui, "Practice my mistakes") {
                                goto = Some(Goto::Mistakes);
                            }
                        });
                    });
                });
            }

            ui.add_space(6.0);
            ui.label(head("Against the bots", 17.0));
            for b in &BOTS {
                let (mut w, mut d, mut l) = (0, 0, 0);
                for g in pr.games.iter().filter(|g| g.bot_elo == b.elo) {
                    match (g.result.as_str(), g.player) {
                        ("1-0", WHITE) | ("0-1", BLACK) => w += 1,
                        ("1/2-1/2", _) => d += 1,
                        _ => l += 1,
                    }
                }
                ui.horizontal(|ui| {
                    cell(ui, 110.0, format!("{}  {}", b.elo, b.name));
                    if w + d + l == 0 {
                        ui.label(muted("Not played yet"));
                    } else {
                        ui.label(RichText::new(format!("{w} won")).color(GREEN));
                        ui.label(muted(format!("{d} drawn")));
                        ui.label(RichText::new(format!("{l} lost")).color(RED));
                    }
                });
            }

            let mut themes: Vec<(usize, u32, u32)> = pr
                .theme_stats
                .iter()
                .enumerate()
                .filter(|(i, t)| *i < THEMES.len() && t.0 >= 3)
                .map(|(i, t)| (i, t.0, t.1))
                .collect();
            themes.sort_by(|a, b| (a.2 * b.1).cmp(&(b.2 * a.1)));
            if !themes.is_empty() {
                ui.add_space(6.0);
                ui.label(head("Themes, weakest first", 17.0));
                for (i, tried, solved) in themes {
                    ui.horizontal(|ui| {
                        cell(ui, 150.0, THEMES[i].1.into());
                        let f = solved as f32 / tried as f32;
                        let (r, _) = ui.allocate_exact_size(vec2(220.0, 8.0), Sense::hover());
                        ui.painter().rect_filled(r, 4, RAIL);
                        let mut done = r;
                        done.set_width(r.width() * f);
                        ui.painter().rect_filled(done, 4, GREEN);
                        ui.label(muted(format!("{:.0}%  ({solved} of {tried})", f * 100.0)));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Practice").clicked() {
                                goto = Some(Goto::Theme(i));
                            }
                        });
                    });
                }
            }
        });
        if goto.is_some() {
            sh.goto = goto;
        }
    }

    fn settings(&mut self, ui: &mut Ui) {
        let mut changed = false;
        let sh = &mut self.sh;
        page(ui, "Settings", |ui| {
            let s = &mut sh.profile.settings;
            ui.set_max_width(560.0);
            ui.label(head("Coach", 17.0));
            ui.label(muted("Stop the game and offer a rewind after"));
            let opts = [(StepIn::Mistakes, "Mistakes and blunders"), (StepIn::Blunders, "Blunders only"), (StepIn::Never, "Never")];
            changed |= segmented(ui, &mut s.step_in, &opts);
            changed |= check(ui, &mut s.warn_threats, "Warn me when my opponent threatens something");
            changed |= check(ui, &mut s.eval_bar, "Show who's winning next to the board");
            ui.add_space(12.0);
            ui.label(head("Board", 17.0));
            let boards: Vec<(usize, &str)> = BOARDS.iter().enumerate().map(|(i, b)| (i, b.0)).collect();
            changed |= segmented(ui, &mut s.board, &boards);
            let (r, _) = ui.allocate_exact_size(vec2(192.0, 96.0), Sense::hover());
            for i in 0..8usize {
                let (f, k) = (i % 4, i / 4);
                let q = Rect::from_min_size(r.min + vec2(f as f32, k as f32) * 48.0, vec2(48.0, 48.0));
                let b = BOARDS[s.board % BOARDS.len()];
                ui.painter().rect_filled(q, 0, if (f + k) % 2 == 0 { b.1 } else { b.2 });
                if let Some((c, pt)) = [(BLACK, KNIGHT), (BLACK, QUEEN), (WHITE, KING), (WHITE, ROOK)].get(i.wrapping_sub(2)) {
                    sh.art.piece(ui.painter(), q, *c, *pt, Color32::WHITE);
                }
            }
            changed |= check(ui, &mut s.show_legal, "Show where a piece can go");
            changed |= check(ui, &mut s.coordinates, "Show coordinates");
            changed |= check(ui, &mut s.sound, "Sounds");
            ui.add_space(12.0);
            ui.label(head("Keyboard", 17.0));
            ui.label("Left and right arrows step through moves. Up and down jump to the start or end. F flips the board. Right-drag draws an arrow.");
            ui.add_space(12.0);
            ui.label(head("Puzzles", 17.0));
            ui.label(muted("Puzzles come from the public-domain Lichess database."));
        });
        if changed {
            sh.profile.save();
        }
    }
}

fn history_chart(ui: &mut Ui, h: &[f32]) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 8, CARD);
    let plot = Rect::from_min_max(rect.min + vec2(48.0, 14.0), rect.max - vec2(14.0, 14.0));
    let (lo, hi) = h.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    let (lo, hi) = ((lo / 50.0).floor() * 50.0, (hi / 50.0).ceil() * 50.0);
    let hi = hi.max(lo + 50.0);
    let y = |v: f32| plot.bottom() - (v - lo) / (hi - lo) * plot.height();
    let x = |i: usize| plot.left() + plot.width() * i as f32 / (h.len() - 1) as f32;
    for v in [lo, (lo + hi) / 2.0, hi] {
        p.hline(plot.x_range(), y(v), Stroke::new(1.0, CARD_HOVER));
        p.text(pos2(plot.left() - 8.0, y(v)), Align2::RIGHT_CENTER, format!("{v:.0}"), regular(12.0), MUTED);
    }
    p.line(h.iter().enumerate().map(|(i, &v)| pos2(x(i), y(v))).collect(), Stroke::new(2.0, GREEN));
    if let Some(at) = resp.hover_pos() {
        let i = ((at.x - plot.left()) / plot.width() * (h.len() - 1) as f32).round().clamp(0.0, (h.len() - 1) as f32) as usize;
        p.circle_filled(pos2(x(i), y(h[i])), 4.0, GREEN);
        resp.on_hover_text(format!("{:.0}", h[i]));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.deliver();
        egui::Panel::left("rail")
            .exact_size(172.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(RAIL).inner_margin(Margin::same(12)))
            .show(ui, |ui| self.rail(ui));
        egui::CentralPanel::default().frame(Frame::new().fill(BG)).show(ui, |ui| match self.page {
            Page::Play => self.play.show(ui, &mut self.sh),
            Page::Openings => self.openings.show(ui, &mut self.sh),
            Page::Puzzles => self.puzzle.show(ui, &mut self.sh),
            Page::Review => self.review.show(ui, &mut self.sh),
            Page::Progress => {
                self.sh.art.prepare(ui.ctx(), 64.0);
                self.progress(ui)
            }
            Page::Settings => {
                self.sh.art.prepare(ui.ctx(), 64.0);
                self.settings(ui)
            }
        });
        if self.sh.goto.is_some() {
            self.follow();
            ui.ctx().request_repaint();
        }
        #[cfg(feature = "devtools")]
        script::Script::after_frame(self, ui.ctx());
    }

    #[cfg(feature = "devtools")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        script::Script::inject(self, ctx, raw);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.sh.coach.cancel();
        self.sh.bot.cancel();
        self.sh.profile.save();
    }
}
