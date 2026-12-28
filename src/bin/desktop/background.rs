//! Work that must not hold up the window: questions whose newest answer counts, and one operation at a time.
use eframe::egui;
use std::{
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};
use trunk::{Cancel, Error, Progress, Stage, Task};

/// Something that is being read. Starting again forgets the question before.
pub struct Load<T>(Option<mpsc::Receiver<T>>);

impl<T> Default for Load<T> {
    fn default() -> Self {
        Self(None)
    }
}

/// The thread that should have answered is gone, which only a fault in Trunk can cause.
const LOST: &str = "This stopped before it was finished. Try again.";

impl<T: Send + 'static> Load<T> {
    pub fn start(&mut self, ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) {
        let (send, receive) = mpsc::channel();
        self.0 = Some(receive);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // Also wakes the window when the work panics.
            let _wake = Wake(ctx);
            send.send(work()).ok();
        });
    }
    pub fn running(&self) -> bool {
        self.0.is_some()
    }
    /// The answer, once.
    pub fn take(&mut self) -> Option<Result<T, Error>> {
        let answer = match self.0.as_ref()?.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err(LOST.into()),
            Ok(value) => Ok(value),
        };
        self.0 = None;
        Some(answer)
    }
}

impl<T: Send + 'static> Load<Result<T, Error>> {
    pub fn answer(&mut self) -> Option<Result<T, Error>> {
        self.take().map(|answer| answer.and_then(|inner| inner))
    }
}

struct Wake(egui::Context);
impl Drop for Wake {
    fn drop(&mut self) {
        self.0.request_repaint();
    }
}

/// A short break of the network is waited out, and somebody who wants to stop can.
pub const PATIENT: Duration = Duration::from_secs(120);
/// For somebody who knows that they are offline, and for a page that says so and has a button to try again.
pub const BRIEF: Duration = Duration::from_secs(4);

/// An operation that changes something, with what it is doing now.
pub struct Operation<T> {
    title: String,
    answer: Load<Result<T, Error>>,
    progress: Arc<Mutex<Option<Progress>>>,
    notes: Arc<Mutex<Vec<String>>>,
    cancel: Cancel,
}

impl<T: Send + 'static> Operation<T> {
    /// `patience` is how long to keep trying while nobody answers.
    pub fn start(
        ctx: &egui::Context,
        title: impl Into<String>,
        patience: Duration,
        work: impl FnOnce(&Task) -> Result<T, Error> + Send + 'static,
    ) -> Self {
        let progress = Arc::new(Mutex::new(None));
        let notes = Arc::new(Mutex::new(Vec::new()));
        let task = {
            let (progress, notes, ctx) = (progress.clone(), notes.clone(), ctx.clone());
            Task::new(move |now| {
                match now {
                    Progress::Note(words) => notes.lock().unwrap().push(words.clone()),
                    now => *progress.lock().unwrap() = Some(now.clone()),
                }
                ctx.request_repaint_after(Duration::from_millis(40));
            })
            .patient(patience)
        };
        let cancel = task.cancel_handle();
        let mut answer = Load::default();
        answer.start(ctx, move || work(&task));
        Self {
            title: title.into(),
            answer,
            progress,
            notes,
            cancel,
        }
    }
    pub fn answer(&mut self) -> Option<Result<T, Error>> {
        self.answer.answer()
    }
    pub fn cancel(&self) {
        self.cancel.cancel();
    }
    /// What the work wanted the person to know.
    pub fn notes(&self) -> Vec<String> {
        std::mem::take(&mut self.notes.lock().unwrap())
    }
    /// What is happening, and how far it is when that is known.
    pub fn now(&self) -> (String, Option<f32>) {
        match &*self.progress.lock().unwrap() {
            Some(Progress::Step { stage, done, total }) => {
                let part = (*total > 0).then(|| (*done as f64 / *total as f64).min(1.) as f32);
                let bytes = |verb: &str| {
                    if *total > 0 {
                        format!(
                            "{verb} {} of {}",
                            super::words::size(*done),
                            super::words::size(*total)
                        )
                    } else {
                        format!("{verb} {}", super::words::size(*done))
                    }
                };
                let words = match stage {
                    Stage::Sending => bytes("Sending"),
                    Stage::Receiving => bytes("Receiving"),
                    Stage::Packing => "Preparing".into(),
                    Stage::Checking => "Checking".into(),
                    Stage::Writing => format!("Writing files, {done} of {total}"),
                    Stage::Saving => bytes("Saving"),
                    Stage::Joining => bytes("Putting files together,"),
                };
                (words, part)
            }
            Some(Progress::Waiting { .. }) => ("No answer yet, trying again".into(), None),
            _ => (self.title.clone(), None),
        }
    }
}

impl<T> Drop for Operation<T> {
    fn drop(&mut self) {
        // Cancelling closes connections, which would be a pity after the work is done.
        if self.answer.0.is_some() {
            self.cancel.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait<T: Send + 'static>(load: &mut Load<T>) -> Result<T, Error> {
        for _ in 0..200 {
            if let Some(answer) = load.take() {
                return answer;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no answer")
    }

    #[test]
    fn the_newest_question_wins_and_a_fault_is_an_answer() {
        let ctx = egui::Context::default();
        let mut load = Load::default();
        load.start(&ctx, || {
            std::thread::sleep(Duration::from_millis(30));
            1
        });
        load.start(&ctx, || 2);
        assert_eq!(wait(&mut load).unwrap(), 2);
        assert!(!load.running());
        load.start(&ctx, || panic!("on purpose"));
        assert_eq!(wait(&mut load).unwrap_err().message(), LOST);
    }
}
