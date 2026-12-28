//! Progress and cancellation for work that can take a while.
use crate::{
    api::Line,
    error::{Error, Kind, Result},
};
use serde::Serialize;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Packing revisions, counted in objects.
    Packing,
    /// Counted in bytes.
    Sending,
    /// Counted in bytes.
    Receiving,
    /// Checking and storing what arrived, counted in objects.
    Checking,
    /// Updating the working copy, counted in files.
    Writing,
    /// Putting large files into boxes for the next revision, counted in bytes.
    Saving,
    /// Putting large files together from what is on this computer, counted in bytes.
    Joining,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Progress {
    Step {
        stage: Stage,
        done: u64,
        total: u64,
    },
    /// The service is busy or out of reach, and the work goes on after a pause.
    Waiting {
        reason: String,
        seconds: u64,
    },
    /// Something the person should know that does not stop the work.
    Note(String),
}

type Report = dyn Fn(&Progress) + Send + Sync;

/// How fast a stage goes and how long it still takes. Both come from its last seconds, because a quick start would hide for
/// long that the line became slow.
#[derive(Clone, Debug, Default)]
pub struct Pace {
    stage: Option<Stage>,
    seen: VecDeque<(Instant, u64)>,
}

impl Pace {
    const SECONDS: Duration = Duration::from_secs(10);

    /// Call this for every step. Returns how much is done in a second, and the time left once that can be told.
    pub fn saw(&mut self, stage: Stage, done: u64, total: u64) -> (u64, Option<Duration>) {
        self.saw_at(Instant::now(), stage, done, total)
    }

    fn saw_at(
        &mut self,
        now: Instant,
        stage: Stage,
        done: u64,
        total: u64,
    ) -> (u64, Option<Duration>) {
        if self.stage != Some(stage) {
            (self.stage, self.seen) = (Some(stage), VecDeque::new());
        }
        let since = |at: &(Instant, u64)| now.saturating_duration_since(at.0);
        if (self.seen.back()).is_none_or(|last| since(last) >= Self::SECONDS / 40) {
            self.seen.push_back((now, done));
        }
        while self
            .seen
            .get(1)
            .is_some_and(|at| since(at) >= Self::SECONDS)
        {
            self.seen.pop_front();
        }
        let first = self.seen[0];
        let time = since(&first).as_secs_f64();
        // Bytes that have to be sent again are taken back, so a stage can also be less far than before.
        let speed = done.saturating_sub(first.1) as f64 / time.max(0.1);
        let left = total.saturating_sub(done) as f64 / speed;
        let known = time >= 2. && left.is_finite();
        let left = known.then(|| Duration::from_secs(left as u64));
        (speed as u64, left)
    }
}

/// Passed to every operation that can take a while. Clones share the same report and the same cancellation.
#[derive(Clone, Default)]
pub struct Task {
    report: Option<Arc<Report>>,
    cancel: Cancel,
    patience: Option<Duration>,
}

/// Stops the task it came from. A transfer that is waiting for the network stops at once.
#[derive(Clone, Default)]
pub struct Cancel(Arc<CancelState>);

#[derive(Default)]
struct CancelState {
    stopped: AtomicBool,
    lines: Mutex<Vec<Arc<Line>>>,
}

impl Cancel {
    pub fn cancel(&self) {
        self.0.stopped.store(true, Ordering::Release);
        let lines = std::mem::take(&mut *self.0.lines.lock().unwrap());
        lines.iter().for_each(|line| line.cut());
    }
}

impl Task {
    pub fn new(report: impl Fn(&Progress) + Send + Sync + 'static) -> Self {
        Self {
            report: Some(Arc::new(report)),
            ..Self::default()
        }
    }
    /// How long to keep trying while the service cannot be reached. Two minutes, unless this says otherwise.
    pub fn patient(self, patience: Duration) -> Self {
        Self {
            patience: Some(patience),
            ..self
        }
    }
    pub(crate) fn patience(&self) -> Option<Duration> {
        self.patience
    }
    /// No reports. It can still be cancelled.
    pub fn quiet() -> Self {
        Self::default()
    }
    pub fn cancel_handle(&self) -> Cancel {
        self.cancel.clone()
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancel.0.stopped.load(Ordering::Acquire)
    }

    pub(crate) fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            return Err(Error::new(Kind::Cancelled, "Stopped. Nothing was changed."));
        }
        Ok(())
    }
    pub(crate) fn step(&self, stage: Stage, done: u64, total: u64) {
        self.tell(&Progress::Step { stage, done, total });
    }
    pub(crate) fn note(&self, words: impl Into<String>) {
        self.tell(&Progress::Note(words.into()));
    }
    pub(crate) fn tell(&self, progress: &Progress) {
        if let Some(report) = &self.report {
            report(progress);
        }
    }
    /// This task for a part of the work: its steps count on from `before`, towards `total`.
    pub(crate) fn part(&self, before: u64, total: u64) -> Self {
        let whole = self.clone();
        let count = move |progress: &Progress| match progress {
            Progress::Step { stage, done, .. } => whole.step(*stage, before + done, total),
            other => whole.tell(other),
        };
        Self {
            report: Some(Arc::new(count)),
            ..self.clone()
        }
    }
    /// Let `cancel` interrupt this connection while it waits for the network.
    pub(crate) fn uses(&self, line: &Arc<Line>) {
        let mut lines = self.cancel.0.lines.lock().unwrap();
        if !lines.iter().any(|known| Arc::ptr_eq(known, line)) {
            lines.push(line.clone());
        }
        drop(lines);
        if self.is_cancelled() {
            self.cancel.cancel();
        }
    }
    /// New connections for this task alone.
    pub(crate) fn connect(&self, base: &Url) -> ureq::Agent {
        let line = Arc::new(Line::new(base));
        self.uses(&line);
        line.agent()
    }
    pub(crate) fn sleep(&self, time: Duration) -> Result<()> {
        let until = Instant::now() + time;
        loop {
            self.check()?;
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            std::thread::sleep(left.min(Duration::from_millis(100)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pace_is_that_of_the_last_seconds() {
        let (mut pace, start) = (Pace::default(), Instant::now());
        let mut saw = |second: u64, stage, done| {
            pace.saw_at(start + Duration::from_secs(second), stage, done, 1000)
        };
        assert_eq!(saw(0, Stage::Sending, 0), (0, None));
        assert_eq!(saw(1, Stage::Sending, 50), (50, None), "too early to tell");
        let left = |seconds| Some(Duration::from_secs(seconds));
        assert_eq!(saw(4, Stage::Sending, 200), (50, left(16)));
        for second in 5..=14 {
            saw(second, Stage::Sending, 200 + 10 * (second - 4));
        }
        assert_eq!(
            saw(15, Stage::Sending, 310),
            (10, left(69)),
            "it got slower"
        );
        assert_eq!(saw(26, Stage::Sending, 310), (0, None), "it stands still");
        assert_eq!(
            saw(27, Stage::Sending, 250),
            (0, None),
            "a part is sent again"
        );
        assert_eq!(saw(28, Stage::Receiving, 90), (0, None), "another stage");
    }
}
