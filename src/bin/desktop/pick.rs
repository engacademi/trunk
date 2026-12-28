//! The system's own windows for choosing files and folders. They stay open as long as a person wants, so the window
//! behind them goes on and the answer comes later.
use super::background::Load;
use eframe::egui;
use rfd::{AsyncFileDialog, FileHandle};
use std::{
    future::Future,
    path::PathBuf,
    pin::pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread::{self, Thread},
    time::{Duration, Instant},
};

/// A window of the system that is open now.
pub struct Picked {
    answer: Load<Option<PathBuf>>,
    since: Instant,
}

pub enum Choice {
    Path(PathBuf),
    /// The person closed the window.
    Nothing,
    /// This system has no such window. A Linux without a desktop portal and without zenity is one.
    NoWindow,
}

/// Nobody closes a window this fast, so it was never there.
const BLINK: Duration = Duration::from_millis(300);

impl Picked {
    /// The choice, once it is made.
    pub fn take(&mut self) -> Option<Choice> {
        Some(match self.answer.take()? {
            Ok(Some(path)) => Choice::Path(path),
            _ if cfg!(target_os = "linux") && self.since.elapsed() < BLINK => Choice::NoWindow,
            _ => Choice::Nothing,
        })
    }
}

pub const NO_WINDOW: &str = "This system has no window for choosing files. Install xdg-desktop-portal or zenity. You can also drop a folder on this window.";

pub fn folder(ctx: &egui::Context, title: &str) -> Picked {
    later(ctx, AsyncFileDialog::new().set_title(title).pick_folder())
}

/// Where to save a file, with a name to begin with.
pub fn new_file(ctx: &egui::Context, name: &str) -> Picked {
    later(ctx, AsyncFileDialog::new().set_file_name(name).save_file())
}

fn later(
    ctx: &egui::Context,
    answer: impl Future<Output = Option<FileHandle>> + Send + 'static,
) -> Picked {
    let mut picked = Load::default();
    picked.start(ctx, move || wait(answer).map(|file| file.path().to_owned()));
    Picked {
        answer: picked,
        since: Instant::now(),
    }
}

struct Unpark(Thread);
impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn wait<T>(answer: impl Future<Output = T>) -> T {
    let mut answer = pin!(answer);
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        match answer.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_from_another_thread_ends_the_wait() {
        struct Later(Option<thread::JoinHandle<()>>, Arc<std::sync::Mutex<bool>>);
        impl Future for Later {
            type Output = &'static str;
            fn poll(
                mut self: std::pin::Pin<&mut Self>,
                context: &mut Context,
            ) -> Poll<Self::Output> {
                if *self.1.lock().unwrap() {
                    return Poll::Ready("chosen");
                }
                let (waker, done) = (context.waker().clone(), self.1.clone());
                self.0 = Some(thread::spawn(move || {
                    thread::sleep(Duration::from_millis(30));
                    *done.lock().unwrap() = true;
                    waker.wake();
                }));
                Poll::Pending
            }
        }
        assert_eq!(wait(Later(None, Arc::default())), "chosen");
    }
}
