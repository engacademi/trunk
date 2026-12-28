//! Where the time goes, for measurements. Only the feature `times` counts it, which development builds of Trunk have,
//! and only when TRUNK_TIMES is set.
#[cfg(feature = "times")]
use std::{fmt, time::Duration};

/// What one step took, added up over all threads.
#[cfg(feature = "times")]
struct Spent {
    step: &'static str,
    /// From beginning to end, with all waiting.
    time: Duration,
    /// How long a processor worked for it. Without waiting, where the system tells the two apart.
    busy: Duration,
    times: u64,
}

#[cfg(feature = "times")]
impl fmt::Display for Spent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (time, busy) = (self.time.as_secs_f64(), self.busy.as_secs_f64());
        let Self { step, times, .. } = self;
        write!(f, "{step}: {time:.2} s, {busy:.2} s of work, {times} times")
    }
}

/// Do this, and add its time to that of the step.
#[inline]
pub fn timed<T>(step: &'static str, work: impl FnOnce() -> T) -> T {
    #[cfg(feature = "times")]
    return counted::timed(step, work);
    #[cfg(not(feature = "times"))]
    {
        let _ = step;
        work()
    }
}

/// Keep something else that a measurement wants to know.
#[inline]
pub fn note(text: impl FnOnce() -> String) {
    #[cfg(feature = "times")]
    counted::note(text);
    #[cfg(not(feature = "times"))]
    drop(text);
}

/// A line for each step since this was asked before, in the order in which each was done for the first time, and the notes.
/// Empty when nothing is counted.
pub fn lines() -> Vec<String> {
    #[cfg(feature = "times")]
    return counted::lines();
    #[cfg(not(feature = "times"))]
    Vec::new()
}

#[cfg(feature = "times")]
mod counted {
    use super::Spent;
    use std::{
        sync::{Mutex, OnceLock},
        time::{Duration, Instant},
    };

    static SPENT: Mutex<Vec<Spent>> = Mutex::new(Vec::new());
    static NOTES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    fn is_wanted() -> bool {
        static WANTED: OnceLock<bool> = OnceLock::new();
        *WANTED.get_or_init(|| std::env::var_os("TRUNK_TIMES").is_some())
    }

    /// How long a processor has worked in this thread so far.
    #[cfg(unix)]
    fn work_so_far() -> Duration {
        let time = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
        Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
    }
    #[cfg(not(unix))]
    fn work_so_far() -> Duration {
        static START: OnceLock<Instant> = OnceLock::new();
        START.get_or_init(Instant::now).elapsed()
    }

    pub fn timed<T>(step: &'static str, work: impl FnOnce() -> T) -> T {
        if !is_wanted() {
            return work();
        }
        let (start, before) = (Instant::now(), work_so_far());
        let done = work();
        let (time, busy) = (start.elapsed(), work_so_far().saturating_sub(before));
        let mut spent = SPENT.lock().unwrap();
        match spent.iter_mut().find(|other| other.step == step) {
            Some(sum) => {
                sum.time += time;
                sum.busy += busy;
                sum.times += 1;
            }
            None => spent.push(Spent {
                step,
                time,
                busy,
                times: 1,
            }),
        }
        done
    }

    pub fn note(text: impl FnOnce() -> String) {
        if is_wanted() {
            NOTES.lock().unwrap().push(text());
        }
    }

    pub fn lines() -> Vec<String> {
        let spent = std::mem::take(&mut *SPENT.lock().unwrap());
        let notes = std::mem::take(&mut *NOTES.lock().unwrap());
        let steps = spent.iter().map(|step| format!("time of {step}"));
        steps.chain(notes).collect()
    }
}
