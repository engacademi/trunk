//! How many connections a transfer uses. More of them help on a fast line, with a distant server, and where bytes get lost.
//! Otherwise they only share the line, and whatever is on its way when that breaks has to be sent again. So it begins with a
//! few, tries more and fewer, and keeps what is best.
use crate::error::{Error, Result};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Condvar, Mutex,
    },
    time::{Duration, Instant},
};
use trunk_large::times::note;

const FIRST: usize = 4;
const MOST: usize = 16;
/// Time for new connections to get up to speed and to fill the buffers of the system, which take bytes that did not go anywhere
/// yet.
const SETTLE: Duration = Duration::from_millis(1000);
/// What says enough about a line: so many bytes, or what moves in so much time.
const ENOUGH: (u64, Duration) = (4_000_000, Duration::from_secs(8));
/// What more connections have to bring to be worth it.
const BETTER: f64 = 1.15;
/// How many seconds of sending may be lost when the line breaks.
const AT_RISK: f64 = 60.;
/// How often a connection without work looks whether another one gave something up.
const IDLE: Duration = Duration::from_millis(250);
/// For how many looks the best number is left alone. Twice as many each time that nothing better is found.
const REST: u32 = 10;

pub(super) struct Lanes<'a> {
    /// How many connections there may be now. Each has a number, and those from this one on wait.
    open: AtomicUsize,
    busy: AtomicUsize,
    failed: AtomicBool,
    most: usize,
    whole: u64,
    moved: &'a AtomicU64,
    done: Mutex<bool>,
    news: Condvar,
}

impl<'a> Lanes<'a> {
    /// For this many pieces of work. `whole` is what has to be sent again when a connection breaks, and `moved` counts the
    /// bytes that went over.
    pub fn new(work: usize, whole: u64, moved: &'a AtomicU64) -> Self {
        let most = work.clamp(1, MOST);
        Self {
            open: AtomicUsize::new(most.min(FIRST)),
            busy: AtomicUsize::new(0),
            failed: AtomicBool::new(false),
            most,
            whole,
            moved,
            done: Mutex::new(false),
            news: Condvar::new(),
        }
    }

    /// Whether this connection may take more work. False when there are more than is good, and when another one failed.
    pub fn goes_on(&self, lane: usize) -> bool {
        lane < self.open.load(Ordering::Relaxed) && !self.failed.load(Ordering::Relaxed)
    }

    /// Run `work` on every open lane until none of them finds anything left to do, or one fails. It gets the number of its lane,
    /// and returns true when it ended only because it may not go on.
    pub fn run(&self, work: &(dyn Fn(usize) -> Result<bool> + Sync)) -> Result<()> {
        let failure: Mutex<Option<Error>> = Mutex::new(None);
        let lane = |number: usize| loop {
            self.busy.fetch_add(1, Ordering::Relaxed);
            let result = work(number);
            let others = self.busy.fetch_sub(1, Ordering::Relaxed) - 1;
            match result {
                Ok(true) => {
                    let done = self.done.lock().unwrap();
                    let waits = |done: &mut bool| !*done && !self.goes_on(number);
                    if *self.news.wait_while(done, waits).unwrap() {
                        return;
                    }
                }
                Ok(false) if others > 0 => {
                    if self.is_done_after(IDLE) {
                        return;
                    }
                }
                Ok(false) => return self.finish(),
                Err(error) => {
                    failure.lock().unwrap().get_or_insert(error);
                    self.failed.store(true, Ordering::Relaxed);
                    return self.finish();
                }
            }
        };
        let lane = &lane;
        std::thread::scope(|scope| {
            let first = self.open.load(Ordering::Relaxed);
            for number in 1..first {
                scope.spawn(move || lane(number));
            }
            if self.most > 1 {
                scope.spawn(move || {
                    let mut lanes = first;
                    self.watch(&mut |more| {
                        for number in lanes..more {
                            scope.spawn(move || lane(number));
                        }
                        lanes = lanes.max(more);
                    });
                });
            }
            lane(0);
        });
        failure.into_inner().unwrap().map_or(Ok(()), Err)
    }

    fn finish(&self) {
        *self.done.lock().unwrap() = true;
        self.news.notify_all();
    }

    fn watch(&self, start: &mut dyn FnMut(usize)) {
        let mut choice = Choice::new(self.most, self.whole);
        let mut seen = Vec::new();
        while let Some(rate) = self.look() {
            let open = self.open.load(Ordering::Relaxed);
            let busy = self.busy.load(Ordering::Relaxed);
            // Nothing moves while the line is broken.
            if rate == 0. || busy == 0 {
                continue;
            }
            // With less to do than lanes, more of them would bring nothing.
            let lanes = busy.min(open);
            let next = choice.next(lanes, rate, busy >= open);
            seen.push((lanes, (rate / 1e6).round()));
            if next != lanes {
                let _done = self.done.lock().unwrap();
                self.open.store(next, Ordering::Relaxed);
                self.news.notify_all();
                start(next);
            }
        }
        note(|| format!("connections and MB/s: {seen:?}"));
    }

    /// How many bytes move in a second. None when everything is done.
    fn look(&self) -> Option<f64> {
        if self.is_done_after(SETTLE) {
            return None;
        }
        let (before, since) = (self.moved.load(Ordering::Relaxed), Instant::now());
        loop {
            if self.is_done_after(SETTLE) {
                return None;
            }
            let bytes = self.moved.load(Ordering::Relaxed) - before;
            let time = since.elapsed();
            if bytes >= ENOUGH.0 || time >= ENOUGH.1 {
                return Some(bytes as f64 / time.as_secs_f64());
            }
        }
    }

    fn is_done_after(&self, time: Duration) -> bool {
        let done = self.done.lock().unwrap();
        *self
            .news
            .wait_timeout_while(done, time, |done| !*done)
            .unwrap()
            .0
    }
}

/// Finds the best number from what each one brings. It knows neither clocks nor threads.
struct Choice {
    most: usize,
    whole: u64,
    /// The number that is tried, and the one from before with its speed.
    tries: Option<(usize, usize, f64)>,
    /// How fast the best number was.
    known: f64,
    /// Fewer made it slower, so it is not the line that limits it.
    upwards: bool,
    rest: u32,
    next_rest: u32,
}

impl Choice {
    fn new(most: usize, whole: u64) -> Self {
        Self {
            most,
            whole,
            tries: None,
            known: 0.,
            upwards: false,
            rest: 0,
            next_rest: REST,
        }
    }

    /// So many lanes move so many bytes in a second. `more` of them would find something to do. Returns how many there should be
    /// from now on.
    fn next(&mut self, lanes: usize, rate: f64, more: bool) -> usize {
        let tried = self.tries.take().filter(|(tried, ..)| *tried == lanes);
        if let Some((_, other, was)) = tried {
            let fewer = lanes < other;
            let good = match fewer {
                true => rate * BETTER >= was,
                false => rate >= was * BETTER,
            };
            self.known = if good { rate } else { was };
            self.upwards = if good { self.upwards } else { fewer };
            if fewer == good {
                (self.rest, self.next_rest) = (self.next_rest, self.next_rest * 2);
            }
            if !good {
                return other;
            }
        } else if rate > self.known * 2. || rate < self.known / 2. {
            // It is another line now.
            (self.upwards, self.rest, self.next_rest) = (false, 0, REST);
        }
        if self.rest > 0 {
            self.rest -= 1;
            return lanes;
        }
        let safe = ((rate * AT_RISK / self.whole as f64) as usize).max(1);
        let next = match () {
            _ if lanes > safe && !self.upwards => safe,
            _ if more => (lanes * 2).min(self.most),
            _ => lanes,
        };
        if next != lanes {
            self.tries = Some((next, lanes, rate));
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trunk_large::BOX;

    /// Where the number ends up on a line of so many MB/s of which one connection gets at most so many.
    fn after(choice: &mut Choice, mut lanes: usize, line: f64, each: f64) -> usize {
        for _ in 0..40 {
            lanes = choice.next(lanes, line.min(lanes as f64 * each) * 1e6, true);
        }
        // Now and then another number is tried. It is the usual one that counts.
        let mut seen = [0; MOST + 1];
        for _ in 0..40 {
            lanes = choice.next(lanes, line.min(lanes as f64 * each) * 1e6, true);
            seen[lanes] += 1;
        }
        (0..=MOST).max_by_key(|&n| seen[n]).unwrap()
    }

    #[test]
    fn it_finds_as_many_as_the_line_is_good_for() {
        for (line, each, expected) in [
            (1000., 5., 16), // a distant server
            (20., 100., 4),  // four fill the line already
            (1., 100., 1),   // a slow line, where four boxes at once would take two minutes
            (0.05, 100., 1),
            (3., 100., 4),
            (10., 0.3, 16), // bytes get lost on the way, which slows each connection and not the line
        ] {
            let mut choice = Choice::new(MOST, BOX as u64);
            assert_eq!(
                after(&mut choice, FIRST, line, each),
                expected,
                "{line} MB/s"
            );
        }
        // What was received is not received again, so nothing is at risk there.
        let mut choice = Choice::new(MOST, 0);
        assert_eq!(after(&mut choice, FIRST, 1., 100.), 4);
    }

    #[test]
    fn it_follows_a_line_that_changes() {
        let mut choice = Choice::new(MOST, BOX as u64);
        assert_eq!(after(&mut choice, FIRST, 1000., 5.), 16);
        assert_eq!(after(&mut choice, 16, 0.5, 5.), 1);
        assert_eq!(after(&mut choice, 1, 1000., 5.), 16);
    }

    #[test]
    fn the_last_boxes_go_one_after_the_other_over_a_slow_line() {
        let mut choice = Choice::new(MOST, BOX as u64);
        assert_eq!(choice.next(3, 1e6, false), 1);
        assert_eq!(Choice::new(MOST, BOX as u64).next(3, 100e6, false), 3);

        // Three boxes, which all begin at once. The line is slow until one of them has it for itself.
        let (moved, on_the_line) = (AtomicU64::new(0), AtomicUsize::new(0));
        let waiting = Mutex::new(vec![BOX as u64; 3]);
        let take = || waiting.lock().unwrap().pop();
        let arrived = AtomicUsize::new(0);
        let lanes = Lanes::new(3, BOX as u64, &moved);
        let start = Instant::now();
        let work = |lane| {
            while let Some(size) = take() {
                on_the_line.fetch_add(1, Ordering::Relaxed);
                let mut sent = 0;
                while sent < size && lanes.goes_on(lane) {
                    std::thread::sleep(Duration::from_millis(10));
                    let share = match on_the_line.load(Ordering::Relaxed) as u64 {
                        1 => size / 10,
                        others => 10_000 / others,
                    };
                    sent += share;
                    moved.fetch_add(share, Ordering::Relaxed);
                }
                on_the_line.fetch_sub(1, Ordering::Relaxed);
                if sent < size {
                    waiting.lock().unwrap().push(size);
                    return Ok(true);
                }
                arrived.fetch_add(1, Ordering::Relaxed);
            }
            Ok(false)
        };
        lanes.run(&work).unwrap();
        assert_eq!(arrived.load(Ordering::Relaxed), 3);
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn all_work_is_done_and_a_failure_ends_it() {
        let (moved, next, done) = (AtomicU64::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
        let lanes = Lanes::new(100, 0, &moved);
        let work = |lane| {
            while next.fetch_add(1, Ordering::Relaxed) < 100 {
                done.fetch_add(1, Ordering::Relaxed);
                if !lanes.goes_on(lane) {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        lanes.run(&work).unwrap();
        assert_eq!(done.load(Ordering::Relaxed), 100);
        let lanes = Lanes::new(100, 0, &moved);
        let failed = lanes.run(&|lane| {
            if lane == 2 {
                return Err("That one.".into());
            }
            while lanes.goes_on(lane) {
                std::thread::yield_now();
            }
            Ok(true)
        });
        assert_eq!(failed.unwrap_err().message(), "That one.");
    }
}
