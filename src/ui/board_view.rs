//! The chessboard: drawing, dragging, clicking, arrows, promotion picker.

use super::theme::*;
use chesscore::board::*;
use chesscore::coach::Grade;
use chesscore::profile::Settings;
use eframe::egui::*;
use std::time::{Duration, Instant};

const SLIDE: Duration = Duration::from_millis(140);

#[derive(Default)]
pub struct BoardView {
    selected: Option<u8>,
    dragging: bool,
    /// Pressing an already selected piece again puts it down on release.
    reselect: bool,
    promo: Option<(u8, u8)>,
    marks: Vec<(u8, u8)>,
    right_from: Option<u8>,
    slide: Option<(u8, u8, Instant)>,
    /// Last drawn square size and origin (used by the scripted UI test).
    pub rect: Option<Rect>,
    pub flipped: bool,
}

pub struct Scene<'a> {
    pub pos: &'a Position,
    pub last: Option<Move>,
    /// Which colour the player may move right now.
    pub movable: Option<u8>,
    pub arrows: Vec<(u8, u8, Color32)>,
    pub badge: Option<(u8, Grade)>,
    pub glow: Option<(u8, Color32)>,
    pub settings: &'a Settings,
    pub art: &'a Art,
}

impl BoardView {
    pub fn reset(&mut self) {
        self.selected = None;
        self.dragging = false;
        self.promo = None;
        self.marks.clear();
        self.right_from = None;
    }

    /// Slide the piece that now stands on `to` in from `from`.
    pub fn slide(&mut self, from: u8, to: u8) {
        self.reset();
        self.slide = Some((from, to, Instant::now()));
    }

    fn square_rect(&self, r: Rect, s: u8) -> Rect {
        let q = r.width() / 8.0;
        let (f, k) = if self.flipped { (7 - file_of(s), rank_of(s)) } else { (file_of(s), 7 - rank_of(s)) };
        Rect::from_min_size(r.min + vec2(f as f32 * q, k as f32 * q), vec2(q, q))
    }
    fn square_at(&self, r: Rect, p: Pos2) -> Option<u8> {
        if !r.contains(p) {
            return None;
        }
        let q = r.width() / 8.0;
        let f = (((p.x - r.min.x) / q) as u8).min(7);
        let k = (((p.y - r.min.y) / q) as u8).min(7);
        Some(if self.flipped { sq(7 - f, k) } else { sq(f, 7 - k) })
    }

    /// Draw the board in `rect`; returns a legal move if the player made one.
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, sc: &Scene) -> Option<Move> {
        self.rect = Some(rect);
        let q = rect.width() / 8.0;
        let resp = ui.interact(rect, ui.scope_id().with("board"), Sense::click_and_drag());
        let p = ui.painter_at(rect.expand(q * 0.3));
        let (_, light, dark) = BOARDS[sc.settings.board % BOARDS.len()];
        let legal: Vec<Move> = match sc.movable {
            Some(c) if c == sc.pos.stm => sc.pos.legal_moves().to_vec(),
            _ => Vec::new(),
        };
        if legal.is_empty() {
            self.selected = None;
            self.promo = None;
        }

        let result = self.input(ui, rect, &resp, sc, &legal);

        // Squares.
        for s in 0..64u8 {
            let r = self.square_rect(rect, s);
            let is_light = (file_of(s) + rank_of(s)) % 2 == 1;
            p.rect_filled(r, 0, if is_light { light } else { dark });
            if sc.last.is_some_and(|m| m.from() == s || m.to() == s) {
                p.rect_filled(r, 0, Color32::from_rgba_unmultiplied(0xf7, 0xe2, 0x3c, 105));
            }
            if self.selected == Some(s) {
                p.rect_filled(r, 0, Color32::from_rgba_unmultiplied(0xf7, 0xe2, 0x3c, 140));
            }
            if let Some((g, c)) = sc.glow {
                if g == s {
                    p.rect_filled(r, 0, c.gamma_multiply(0.55));
                }
            }
            if self.marks.contains(&(s, s)) {
                p.rect_filled(r, 0, Color32::from_rgba_unmultiplied(0xe5, 0x53, 0x42, 150));
            }
            if sc.settings.coordinates {
                let ink = if is_light { dark } else { light };
                let left = if self.flipped { 7 } else { 0 };
                let bottom = if self.flipped { 7 } else { 0 };
                let font = bold((q * 0.17).clamp(10.0, 16.0));
                if file_of(s) == left {
                    let t = (b'1' + rank_of(s)) as char;
                    p.text(r.min + vec2(q * 0.05, q * 0.02), Align2::LEFT_TOP, t, font.clone(), ink);
                }
                if rank_of(s) == bottom {
                    let t = (b'a' + file_of(s)) as char;
                    p.text(r.max - vec2(q * 0.05, q * 0.02), Align2::RIGHT_BOTTOM, t, font, ink);
                }
            }
        }
        // King in check.
        if sc.pos.in_check() {
            let c = self.square_rect(rect, sc.pos.king(sc.pos.stm)).center();
            for i in 0..6 {
                p.circle_filled(c, q * (0.52 - i as f32 * 0.05), Color32::from_rgba_unmultiplied(230, 40, 30, 42));
            }
        }
        // Where the selected piece can go.
        if let (Some(s), true) = (self.selected, sc.settings.show_legal) {
            let dot = Color32::from_black_alpha(52);
            for m in legal.iter().filter(|m| m.from() == s) {
                let c = self.square_rect(rect, m.to()).center();
                if m.is_capture() {
                    p.circle_stroke(c, q * 0.43, Stroke::new(q * 0.075, dot));
                } else {
                    p.circle_filled(c, q * 0.15, dot);
                }
            }
        }

        // Pieces.
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let slide = self.slide.and_then(|(a, b, t0)| {
            let t = t0.elapsed().as_secs_f32() / SLIDE.as_secs_f32();
            (t < 1.0).then_some((a, b, 1.0 - (1.0 - t).powi(3)))
        });
        if slide.is_some() {
            ui.ctx().request_repaint();
        } else {
            self.slide = None;
        }
        let mut on_top = None;
        for s in Bits(sc.pos.occ()) {
            let (c, pt) = sc.pos.piece_on(s).unwrap();
            let mut r = self.square_rect(rect, s);
            if self.dragging && self.selected == Some(s) {
                sc.art.piece(&p, r, c, pt, Color32::from_white_alpha(70));
                if let Some(at) = pointer {
                    on_top = Some((Rect::from_center_size(at, vec2(q, q) * 1.1), c, pt));
                }
                continue;
            }
            if let Some((a, b, t)) = slide {
                if b == s {
                    r = r.translate((self.square_rect(rect, a).min - r.min) * (1.0 - t));
                    on_top = Some((r, c, pt));
                    continue;
                }
            }
            sc.art.piece(&p, r, c, pt, Color32::WHITE);
        }

        for &(a, b, c) in &sc.arrows {
            self.arrow(&p, rect, a, b, c);
        }
        for &(a, b) in &self.marks {
            if a != b {
                self.arrow(&p, rect, a, b, AMBER);
            }
        }
        if let Some((s, g)) = sc.badge {
            let r = self.square_rect(rect, s);
            // Keep the badge inside the board on the outer files and ranks.
            let c = pos2((r.right() - q * 0.06).min(rect.right() - q * 0.12), (r.top() + q * 0.06).max(rect.top() + q * 0.12));
            badge(&p, c, q * 0.2, g);
        }
        if let Some((r, c, pt)) = on_top {
            sc.art.piece(&ui.painter_at(rect.expand(q)), r, c, pt, Color32::WHITE);
        }
        if let Some((from, to)) = self.promo {
            self.draw_promo(&p, rect, from, to, sc);
        }
        if resp.hovered() && !legal.is_empty() {
            let over = pointer.and_then(|x| self.square_at(rect, x));
            if self.dragging {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            } else if over.is_some_and(|s| legal.iter().any(|m| m.from() == s)) {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }
        }
        result
    }

    fn input(&mut self, ui: &Ui, rect: Rect, resp: &Response, sc: &Scene, legal: &[Move]) -> Option<Move> {
        let (pos, pressed, released, rpress, rrelease) = ui.input(|i| {
            let p = &i.pointer;
            (
                p.interact_pos(),
                p.primary_pressed(),
                p.primary_released(),
                p.button_pressed(PointerButton::Secondary),
                p.button_released(PointerButton::Secondary),
            )
        });
        let over = pos.and_then(|p| self.square_at(rect, p));
        let mut played = None;

        if pressed && resp.contains_pointer() {
            self.marks.clear();
            let s = over?;
            if let Some((from, to)) = self.promo {
                let pick = self.promo_squares(to).iter().position(|&x| x == s);
                self.promo = None;
                self.selected = None;
                let want = [QUEEN, KNIGHT, ROOK, BISHOP];
                return pick.and_then(|i| {
                    legal.iter().copied().find(|m| m.from() == from && m.to() == to && m.promo() == Some(want[i]))
                });
            }
            let mine = sc.pos.piece_on(s).is_some_and(|(c, _)| sc.movable == Some(c));
            if mine && !legal.is_empty() {
                self.reselect = self.selected == Some(s);
                self.selected = Some(s);
                self.dragging = true;
            } else if let Some(from) = self.selected.take() {
                played = self.attempt(from, s, legal);
            }
        }
        if released && self.dragging {
            self.dragging = false;
            if let (Some(from), Some(to)) = (self.selected, over) {
                if from == to {
                    if self.reselect {
                        self.selected = None;
                    }
                } else if legal.iter().any(|m| m.from() == from && m.to() == to) {
                    self.selected = None;
                    played = self.attempt(from, to, legal);
                }
            }
        }
        // Right-drag draws arrows, right-click marks squares.
        if rpress && resp.contains_pointer() {
            self.right_from = over;
        }
        if rrelease {
            if let (Some(a), Some(b)) = (self.right_from.take(), over) {
                match self.marks.iter().position(|&m| m == (a, b)) {
                    Some(i) => {
                        self.marks.remove(i);
                    }
                    None => self.marks.push((a, b)),
                }
            }
        }
        played
    }

    fn attempt(&mut self, from: u8, to: u8, legal: &[Move]) -> Option<Move> {
        let mut hits = legal.iter().filter(|m| m.from() == from && m.to() == to);
        let first = *hits.next()?;
        if first.promo().is_some() {
            self.promo = Some((from, to));
            return None;
        }
        Some(first)
    }

    /// Queen, knight, rook, bishop stacked from the promotion square inwards.
    fn promo_squares(&self, to: u8) -> [u8; 4] {
        let step: i8 = if rank_of(to) == 7 { -8 } else { 8 };
        std::array::from_fn(|i| (to as i8 + step * i as i8) as u8)
    }

    fn draw_promo(&self, p: &Painter, rect: Rect, from: u8, to: u8, sc: &Scene) {
        p.rect_filled(rect, 0, Color32::from_black_alpha(120));
        let color = sc.pos.piece_on(from).map_or(WHITE, |x| x.0);
        for (s, pt) in self.promo_squares(to).into_iter().zip([QUEEN, KNIGHT, ROOK, BISHOP]) {
            let r = self.square_rect(rect, s);
            p.rect_filled(r, 0, Color32::from_gray(0xe8));
            p.rect_stroke(r, 0, Stroke::new(1.0, Color32::from_gray(0xb0)), StrokeKind::Inside);
            sc.art.piece(p, r, color, pt, Color32::WHITE);
        }
    }

    fn arrow(&self, p: &Painter, rect: Rect, a: u8, b: u8, color: Color32) {
        let q = rect.width() / 8.0;
        let (a, b) = (self.square_rect(rect, a).center(), self.square_rect(rect, b).center());
        let dir = (b - a).normalized();
        let side = vec2(-dir.y, dir.x);
        let (w, head_w, head_l) = (q * 0.085, q * 0.24, q * 0.38);
        let start = a + dir * q * 0.32;
        let neck = b - dir * head_l;
        let c = color.gamma_multiply(0.82);
        p.add(Shape::convex_polygon(
            vec![start + side * w, neck + side * w, neck - side * w, start - side * w],
            c,
            Stroke::NONE,
        ));
        p.add(Shape::convex_polygon(vec![neck + side * head_w, b, neck - side * head_w], c, Stroke::NONE));
    }
}

/// Vertical bar showing who is winning. `score` is centipawns for White.
pub fn eval_bar(ui: &Ui, rect: Rect, score: Option<i32>, flipped: bool) {
    let p = ui.painter();
    let white = chesscore::coach::win_pct(score.unwrap_or(0)) as f32 / 100.0;
    let white = ui.ctx().animate_value_with_time(ui.scope_id().with("evalbar"), white, 0.35);
    let split = if flipped { rect.top() + rect.height() * white } else { rect.bottom() - rect.height() * white };
    let (dark, light) = (Color32::from_rgb(0x1a, 0x19, 0x18), Color32::from_rgb(0xf3, 0xf1, 0xec));
    let (top, bottom) = if flipped { (light, dark) } else { (dark, light) };
    p.rect_filled(rect, 3, bottom);
    p.rect_filled(Rect::from_min_max(rect.min, pos2(rect.right(), split)), 3, top);
    if let Some(s) = score {
        let text = chesscore::coach::format_score(s).trim_start_matches(['+', '-']).to_string();
        let at_bottom = (s >= 0) != flipped;
        let (at, al) = if at_bottom {
            (rect.center_bottom() - vec2(0.0, 5.0), Align2::CENTER_BOTTOM)
        } else {
            (rect.center_top() + vec2(0.0, 5.0), Align2::CENTER_TOP)
        };
        p.text(at, al, text, bold(11.5), if s >= 0 { dark } else { light });
    }
}
