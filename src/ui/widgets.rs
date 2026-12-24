//! Pieces of interface shared by the Play, Puzzles and Review pages.

use super::board_view::BoardView;
use super::theme::*;
use super::Shared;
use chesscore::board::*;
use chesscore::coach::{self, Grade, Report};
use chesscore::game::Game;
use eframe::egui::*;
use std::time::{Duration, Instant};

pub struct Area {
    pub board: Rect,
    pub bar: Rect,
    pub top: Rect,
    pub bottom: Rect,
    pub panel: Rect,
}

/// Work out where the board, its name strips and the side panel go.
pub fn split(ui: &Ui, with_bar: bool) -> Area {
    let full = ui.max_rect();
    let panel = Rect::from_min_max(pos2(full.right() - PANEL_W, full.top()), full.max);
    let left = Rect::from_min_max(full.min, pos2(panel.left(), full.bottom())).shrink2(vec2(18.0, 12.0));
    let strip = 36.0;
    let bar_w = if with_bar { 30.0 } else { 0.0 };
    let side = (left.height() - 2.0 * strip).min(left.width() - bar_w).max(160.0);
    let side = (side / 8.0).floor() * 8.0;
    let x = left.left() + ((left.width() - side - bar_w) / 2.0).max(0.0).floor();
    let y = left.top() + ((left.height() - side) / 2.0).floor();
    let board = Rect::from_min_size(pos2(x + bar_w, y), vec2(side, side));
    Area {
        board,
        bar: Rect::from_min_max(pos2(x, y), pos2(x + 22.0, y + side)),
        top: Rect::from_min_size(board.min - vec2(0.0, strip), vec2(side, strip)),
        bottom: Rect::from_min_size(board.left_bottom(), vec2(side, strip)),
        panel,
    }
}

pub fn panel(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui)) {
    ui.painter().rect_filled(rect, 0, PANEL);
    let inner = rect.shrink2(vec2(16.0, 14.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        ui.set_clip_rect(rect);
        add(ui);
    });
}

/// Player name, plus the pieces they have captured and their material lead.
pub fn name_strip(ui: &Ui, rect: Rect, name: &str, pos: &Position, color: u8, sh: &Shared) {
    let p = ui.painter();
    let r = p.text(rect.left_center(), Align2::LEFT_CENTER, name, bold(15.0), TEXT);
    let mut x = r.right() + 12.0;
    const START: [u32; 5] = [8, 2, 2, 2, 1];
    const VALUE: [i32; 5] = [1, 3, 3, 5, 9];
    let mut lead = 0;
    for t in 0..5usize {
        let theirs = pos.of(color ^ 1, t as u8).count_ones();
        lead += VALUE[t] * (pos.of(color, t as u8).count_ones() as i32 - theirs as i32);
        for _ in theirs..START[t] {
            sh.art.piece(p, Rect::from_center_size(pos2(x + 7.0, rect.center().y), vec2(20.0, 20.0)), color ^ 1, t as u8, Color32::WHITE);
            x += 9.0;
        }
        if theirs < START[t] {
            x += 7.0;
        }
    }
    if lead > 0 {
        p.text(pos2(x + 4.0, rect.center().y), Align2::LEFT_CENTER, format!("+{lead}"), regular(13.0), MUTED);
    }
}

pub fn nav_keys(ui: &Ui, cursor: usize, len: usize) -> Option<usize> {
    if ui.ctx().egui_wants_keyboard_input() {
        return None;
    }
    ui.input(|i| {
        if i.key_pressed(Key::ArrowLeft) {
            Some(cursor.saturating_sub(1))
        } else if i.key_pressed(Key::ArrowRight) {
            Some((cursor + 1).min(len))
        } else if i.key_pressed(Key::Home) || i.key_pressed(Key::ArrowUp) {
            Some(0)
        } else if i.key_pressed(Key::End) || i.key_pressed(Key::ArrowDown) {
            Some(len)
        } else {
            None
        }
    })
}

/// Start / back / forward / end buttons.
pub fn nav_row(ui: &mut Ui, cursor: usize, len: usize) -> Option<usize> {
    let (b, f) = (cursor > 0, cursor < len);
    match btn_row(ui, &[("⏮", b), ("◀", b), ("▶", f), ("⏭", f)])? {
        0 => Some(0),
        1 => Some(cursor - 1),
        2 => Some(cursor + 1),
        _ => Some(len),
    }
}

/// Clickable score sheet; returns the position index to jump to.
pub fn move_list(ui: &mut Ui, g: &Game, reports: &[Option<Report>], cursor: usize, height: f32) -> Option<usize> {
    let mut hit = None;
    let height = height.max(60.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(rect, 8, RAIL);
    if g.is_empty() {
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Moves appear here", regular(13.5), MUTED);
        return None;
    }
    let last_seen = ui.scope_id().with("moves-cursor");
    let now_at = (cursor, g.len());
    let moved = ui.data(|d| d.get_temp::<(usize, usize)>(last_seen)) != Some(now_at);
    if moved {
        ui.data_mut(|d| d.insert_temp(last_seen, now_at));
    }
    let inner = rect.shrink2(vec2(6.0, 6.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        ScrollArea::vertical().id_salt("moves").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
            let row_h = 27.0;
            let w = ui.available_width();
            let first = g.positions[0].fullmove as usize;
            for row in 0..g.len().div_ceil(2) {
                let (r, _) = ui.allocate_exact_size(vec2(w, row_h), Sense::hover());
                if !ui.is_rect_visible(r) && !moved {
                    continue;
                }
                let p = ui.painter().clone();
                p.text(r.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, format!("{}.", first + row), regular(13.0), MUTED);
                for k in 0..2 {
                    let i = row * 2 + k;
                    if i >= g.len() {
                        break;
                    }
                    let cw = (w - 44.0) / 2.0;
                    let c = Rect::from_min_size(pos2(r.left() + 44.0 + k as f32 * cw, r.top()), vec2(cw - 4.0, row_h));
                    let resp = ui.interact(c, ui.scope_id().with(("mv", i)), Sense::click());
                    let on = cursor == i + 1;
                    if on || resp.hovered() {
                        p.rect_filled(c, 5, if on { CARD_HOVER } else { CARD });
                    }
                    let mut x = c.left() + 8.0;
                    if let Some(rep) = reports.get(i).and_then(|r| r.as_ref()) {
                        if !matches!(rep.grade, Grade::Forced) {
                            badge(&p, pos2(x + 7.0, c.center().y), 8.0, rep.grade);
                        }
                        x += 22.0;
                    }
                    p.text(pos2(x, c.center().y), Align2::LEFT_CENTER, g.san(i), if on { bold(14.5) } else { regular(14.5) }, TEXT);
                    if on && moved {
                        ui.scroll_to_rect(c, None);
                    }
                    if resp.clicked() {
                        hit = Some(i + 1);
                    }
                }
            }
        });
    });
    hit
}

pub fn grade_title(ui: &mut Ui, san: &str, g: Grade) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
        badge(ui.painter(), r.center(), 12.0, g);
        ui.label(RichText::new(san).font(bold(18.0)));
        ui.label(RichText::new(g.label()).font(bold(16.0)).color(grade_color(g)));
    });
}

/// Full verdict on a move, including the better option.
pub fn report_card(ui: &mut Ui, san: &str, r: &Report) {
    card(ui, CARD, |ui| {
        ui.horizontal(|ui| {
            grade_title(ui, san, r.grade);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(coach::format_score(r.white_score)).font(bold(15.0)).color(MUTED));
            });
        });
        ui.label(&r.text);
        if !r.better.is_empty() {
            ui.label(RichText::new(&r.better).color(GREEN));
        }
    });
}

pub fn speech(ui: &mut Ui, grade: Option<Grade>, text: &str) {
    card(ui, CARD, |ui| {
        if let Some(g) = grade {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                badge(ui.painter(), r.center(), 9.5, g);
                ui.label(RichText::new(g.label()).font(bold(15.0)).color(grade_color(g)));
            });
        }
        ui.label(text);
    });
}

pub fn note_card(ui: &mut Ui, color: Color32, text: &str) {
    let r = Frame::new().fill(color.gamma_multiply(0.16)).corner_radius(8).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).color(color.lerp_to_gamma(Color32::WHITE, 0.45)));
    });
    let _ = r;
}

/// Plays a line of moves on the board, one at a time.
pub struct Demo {
    positions: Vec<Position>,
    before: Option<Move>,
    line: Vec<Move>,
    shown: usize,
    next: Instant,
    pub title: &'static str,
}

impl Demo {
    pub fn new(base: Position, before: Option<Move>, line: Vec<Move>, title: &'static str) -> Demo {
        let mut positions = vec![base];
        let mut ok = Vec::new();
        for m in line {
            let p = positions.last().unwrap();
            if !p.legal_moves().contains(&m) {
                break;
            }
            let q = p.make(m);
            positions.push(q);
            ok.push(m);
        }
        Demo { positions, before, line: ok, shown: 0, next: Instant::now() + Duration::from_millis(600), title }
    }
    pub fn tick(&mut self, ui: &Ui, view: &mut BoardView) {
        if self.shown >= self.line.len() {
            return;
        }
        let now = Instant::now();
        if now >= self.next {
            let m = self.line[self.shown];
            view.slide(m.from(), m.to());
            self.shown += 1;
            self.next = now + Duration::from_millis(1100);
        }
        ui.ctx().request_repaint_after(self.next.saturating_duration_since(now));
    }
    pub fn current(&self) -> (Position, Option<Move>) {
        let last = if self.shown == 0 { self.before } else { Some(self.line[self.shown - 1]) };
        (self.positions[self.shown], last)
    }
}

/// Returns true when the user wants to stop watching.
pub fn demo_card(ui: &mut Ui, d: &Demo) -> bool {
    card(ui, CARD, |ui| {
        ui.label(head(d.title, 16.0));
        ui.label(coach::line_text(&d.positions[0], &d.line, 8));
        btn(ui, "Done watching")
    })
}

/// (white, black) accuracy from the verdicts available.
pub fn accuracies(reports: &[Option<Report>]) -> Option<(f64, f64)> {
    let side = |c: usize| {
        let v: Vec<f64> = reports
            .iter()
            .enumerate()
            .filter(|(i, _)| i % 2 == c)
            .filter_map(|(_, r)| r.as_ref())
            .map(|r| coach::move_accuracy(r.win_best, r.win_played))
            .collect();
        coach::game_accuracy(&v)
    };
    Some((side(0)?, side(1)?))
}
