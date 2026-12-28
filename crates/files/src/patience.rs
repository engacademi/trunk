//! How long designs may keep a computer busy that never come to an end.
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

/// What such designs may cost together before the others have to be quick. An ordinary one takes milliseconds.
const IN_ALL: Duration = Duration::from_secs(180);
const QUICK: Duration = Duration::from_secs(2);
/// The desktop app runs for days. After this time without another one all is forgotten.
const FORGOTTEN: Duration = Duration::from_secs(600);

/// Every converter gives up after its time. Without this a project with a thousand such designs, which somebody can push
/// on purpose, would hold a clone for hours.
pub struct Patience(Mutex<Option<(Instant, Duration)>>);

pub static PATIENCE: Patience = Patience(Mutex::new(None));

impl Patience {
    /// The time for the next design, where `usual` is what one gets by itself.
    pub fn allows(&self, usual: Duration, now: Instant) -> Duration {
        match *self.0.lock().unwrap_or_else(|broken| broken.into_inner()) {
            Some((last, lost)) if lost >= IN_ALL && now.duration_since(last) < FORGOTTEN => {
                usual.min(QUICK)
            }
            _ => usual,
        }
    }

    /// A design was given up after this time.
    pub fn lost(&self, time: Duration, now: Instant) {
        let mut kept = self.0.lock().unwrap_or_else(|broken| broken.into_inner());
        let before = match *kept {
            Some((last, lost)) if now.duration_since(last) < FORGOTTEN => lost,
            _ => Duration::ZERO,
        };
        *kept = Some((now, before + time));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_full_of_endless_designs_has_an_end() {
        let (ours, usual) = (Patience(Mutex::new(None)), Duration::from_secs(60));
        let (mut now, mut whole) = (Instant::now(), Duration::ZERO);
        for _ in 0..1000 {
            let time = ours.allows(usual, now);
            (now, whole) = (now + time, whole + time);
            ours.lost(time, now);
        }
        assert_eq!(whole, Duration::from_secs(3 * 60 + 997 * 2));
        // Later, or in another project, everything has its time again.
        assert_eq!(ours.allows(usual, now + FORGOTTEN), usual);
        ours.lost(usual, now + FORGOTTEN);
        assert_eq!(ours.allows(usual, now + FORGOTTEN), usual);
    }
}
