//! Runs the engine on a background thread so the window never freezes.
//! The thread sleeps whenever there is nothing to compute.

use crate::board::*;
use crate::bots::{self, Params};
use crate::search::*;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

pub enum Job {
    /// `tag` comes back with the answer so the caller can match it up.
    Analyse { tag: u64, pos: Position, past: Vec<u64>, limits: Limits, multipv: usize },
    Bot { tag: u64, pos: Position, past: Vec<u64>, params: Params, ply: usize, seed: u64 },
}

pub enum Reply {
    Analysis { tag: u64, analysis: Analysis },
    Bot { tag: u64, mv: Option<Move> },
}

pub struct Service {
    tx: Sender<(u64, Job)>,
    rx: Receiver<(u64, Reply)>,
    epoch: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
}

impl Service {
    /// `wake` is called from the engine thread whenever an answer is ready.
    pub fn new(tt_mb: usize, wake: impl Fn() + Send + 'static) -> Service {
        let (tx, jobs) = channel::<(u64, Job)>();
        let (out, rx) = channel();
        let epoch = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (ep, st) = (epoch.clone(), stop.clone());
        std::thread::Builder::new()
            .name("engine".into())
            .stack_size(8 << 20)
            .spawn(move || {
                let mut engine = Searcher::new(tt_mb);
                engine.stop = st.clone();
                while let Ok((e, job)) = jobs.recv() {
                    // `cancel` bumps the epoch before raising the flag, so after
                    // lowering the flag this check cannot miss a cancellation.
                    st.store(false, Ordering::SeqCst);
                    if e != ep.load(Ordering::SeqCst) {
                        continue;
                    }
                    let reply = match job {
                        Job::Analyse { tag, pos, past, limits, multipv } => {
                            Reply::Analysis { tag, analysis: engine.search(&pos, &past, limits, multipv) }
                        }
                        Job::Bot { tag, pos, past, params, ply, mut seed } => {
                            Reply::Bot { tag, mv: bots::choose(&mut engine, &params, &pos, &past, ply, &mut seed) }
                        }
                    };
                    if e == ep.load(Ordering::SeqCst) {
                        if out.send((e, reply)).is_err() {
                            break;
                        }
                        wake();
                    }
                }
            })
            .expect("start engine thread");
        Service { tx, rx, epoch, stop }
    }

    pub fn submit(&self, job: Job) {
        let _ = self.tx.send((self.epoch.load(Ordering::SeqCst), job));
    }

    /// Drop all queued work and abandon the current search.
    pub fn cancel(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Next finished answer, ignoring anything cancelled since.
    pub fn poll(&self) -> Option<Reply> {
        while let Ok((e, r)) = self.rx.try_recv() {
            if e == self.epoch.load(Ordering::SeqCst) {
                return Some(r);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn cancel_is_quick_and_drops_stale_answers() {
        let s = Service::new(4, || {});
        let job = |tag, limits| Job::Analyse { tag, pos: Position::start(), past: vec![], limits, multipv: 1 };
        for round in 0..50 {
            s.submit(job(1, Limits::time(60_000)));
            if round % 2 == 0 {
                std::thread::sleep(Duration::from_millis(3));
            }
            s.cancel();
        }
        s.submit(job(2, Limits::depth(3)));
        let t = Instant::now();
        loop {
            match s.poll() {
                Some(Reply::Analysis { tag, analysis }) => {
                    assert_eq!(tag, 2);
                    assert_eq!(analysis.depth, 3);
                    break;
                }
                Some(_) => panic!(),
                None => assert!(t.elapsed() < Duration::from_secs(5), "engine stuck"),
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
