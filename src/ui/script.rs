//! Drives the real interface from a text file, for testing (devtools builds only).
//! Set CHESS_SCRIPT to a file with one command per line:
//!   click <button label>     press a labelled button
//!   move e2e4                click-click a move on the board
//!   drag e2e4                drag a piece
//!   tap e4                   click one square
//!   size 1000 680            resize the window
//!   solve                    play the expected puzzle move
//!   wrong                    play a move that is not the answer
//!   key Left|Right|F|End     press a key
//!   wait <ms>
//!   until <label> <ms>       wait until a button is on screen
//!   shot <file.png>          save a screenshot
//!   quit

use super::theme::BUTTONS;
use super::{App, Page};
use chesscore::board::*;
use eframe::egui::{self, *};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Script {
    lines: VecDeque<String>,
    events: VecDeque<Vec<Event>>,
    resume: Instant,
    shooting: Arc<AtomicBool>,
    deadline: Option<Instant>,
}

impl Script {
    pub fn from_env() -> Option<Script> {
        let text = std::fs::read_to_string(std::env::var("CHESS_SCRIPT").ok()?).ok()?;
        Some(Script {
            lines: text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty() && !l.starts_with('#')).collect(),
            events: VecDeque::new(),
            resume: Instant::now() + Duration::from_millis(500),
            shooting: Default::default(),
            deadline: None,
        })
    }

    fn click(&mut self, p: Pos2) {
        self.press(p, p);
    }
    fn press(&mut self, a: Pos2, b: Pos2) {
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.events.push_back(vec![Event::PointerMoved(a)]);
        self.events.push_back(vec![button(a, true)]);
        if a != b {
            self.events.push_back(vec![Event::PointerMoved(a.lerp(b, 0.5))]);
            self.events.push_back(vec![Event::PointerMoved(b)]);
        }
        self.events.push_back(vec![button(b, false)]);
    }

    pub fn inject(app: &mut App, ctx: &egui::Context, raw: &mut RawInput) {
        let Some(s) = &mut app.script else { return };
        // Ignore the real mouse so a test run is repeatable.
        raw.events.retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. } | Event::PointerGone));

        if let Some(e) = s.events.pop_front() {
            raw.events.extend(e);
        }
        ctx.request_repaint();
    }

    pub fn after_frame(app: &mut App, ctx: &egui::Context) {
        let answer = match app.page {
            Page::Puzzles => app.puzzle.answer(),
            Page::Openings => app.openings.answer(),
            _ => None,
        };
        let wrong = if app.page == Page::Openings { app.openings.wrong_answer() } else { app.puzzle.wrong_answer() };
        let (rect, flipped) = match app.page {
            Page::Play => app.play.view_rect(),
            Page::Puzzles => app.puzzle.view_rect(),
            Page::Openings => app.openings.view_rect(),
            _ => app.review.view_rect(),
        };
        let Some(s) = &mut app.script else { return };
        let now = Instant::now();
        if !s.events.is_empty() || now < s.resume || s.shooting.load(Ordering::SeqCst) {
            return;
        }
        let Some(line) = s.lines.front().cloned() else { return };
        let (cmd, arg) = line.split_once(' ').unwrap_or((&line, ""));
        let at = |sq: u8| {
            let r = rect.unwrap();
            let q = r.width() / 8.0;
            let (f, k) = if flipped { (7 - file_of(sq), rank_of(sq)) } else { (file_of(sq), 7 - rank_of(sq)) };
            r.min + vec2((f as f32 + 0.5) * q, (k as f32 + 0.5) * q)
        };
        // Labels linger after their button is gone, so clear them every frame.
        let find = |l: &str| BUTTONS.with_borrow(|b| b.get(l).copied());
        s.resume = now + Duration::from_millis(120);
        match cmd {
            "click" => match find(arg) {
                Some(r) => s.click(r.center()),
                None => println!("SCRIPT: no button '{arg}' on screen"),
            },
            "move" | "drag" => {
                let (a, b) = (at(parse_sq(&arg[..2]).unwrap()), at(parse_sq(&arg[2..4]).unwrap()));
                if cmd == "drag" {
                    s.press(a, b);
                } else {
                    s.click(a);
                    s.click(b);
                }
            }
            "solve" => match answer {
                Some(m) => {
                    s.click(at(m.from()));
                    s.click(at(m.to()));
                    if m.promo().is_some() {
                        let i = [QUEEN, KNIGHT, ROOK, BISHOP].iter().position(|p| Some(*p) == m.promo()).unwrap() as i8;
                        let step = if rank_of(m.to()) == 7 { -8 } else { 8 };
                        s.click(at((m.to() as i8 + step * i) as u8));
                    }
                }
                None => println!("SCRIPT: nothing to solve"),
            },
            "wrong" => {
                let m = wrong.unwrap();
                s.click(at(m.from()));
                s.click(at(m.to()));
            }
            "key" => {
                let key = Key::from_name(arg).expect("key name");
                for pressed in [true, false] {
                    s.events.push_back(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }]);
                }
            }
            "tap" => s.click(at(parse_sq(arg).unwrap())),
            "size" => {
                let (w, h) = arg.split_once(' ').unwrap();
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(w.parse().unwrap(), h.parse().unwrap())));
            }
            "wait" => s.resume = now + Duration::from_millis(arg.parse().unwrap()),
            "until" => {
                let (label, ms) = arg.rsplit_once(' ').unwrap();
                let end = *s.deadline.get_or_insert(now + Duration::from_millis(ms.parse().unwrap()));
                if find(label).is_none() && now < end {
                    BUTTONS.with_borrow_mut(|b| b.clear());
                    s.resume = now;
                    return;
                }
                if find(label).is_none() {
                    println!("SCRIPT: gave up waiting for '{label}'");
                }
                s.deadline = None;
            }
            "shot" => {
                let (path, busy) = (arg.to_string(), s.shooting.clone());
                busy.store(true, Ordering::SeqCst);
                ctx.request_screenshot(move |img| {
                    save_png(&path, &img);
                    busy.store(false, Ordering::SeqCst);
                });
            }
            "quit" => ctx.send_viewport_cmd(ViewportCommand::Close),
            _ => println!("SCRIPT: unknown command {line}"),
        }
        s.lines.pop_front();
        BUTTONS.with_borrow_mut(|b| b.clear());
    }
}

fn save_png(path: &str, img: &ColorImage) {
    let [w, h] = img.resolution();
    let mut map = resvg::tiny_skia::Pixmap::new(w as u32, h as u32).unwrap();
    map.data_mut().copy_from_slice(img.as_raw());
    map.save_png(path).unwrap();
    println!("SCRIPT: saved {path}");
}
