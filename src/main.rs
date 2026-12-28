use std::{
    env,
    ffi::OsString,
    io::{stderr, IsTerminal, Write},
    process::ExitCode,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use trunk::{cli, large::size, screen, Error, Pace, Progress, Stage, Task};

fn main() -> ExitCode {
    let mut args: Vec<OsString> = env::args_os().skip(1).collect();
    let json = cli::wants_json(&mut args);
    let screen = Arc::new(Mutex::new(Screen::new()));
    let task = {
        let screen = screen.clone();
        Task::new(move |progress| screen.lock().unwrap().show(progress))
    };
    let folder = working_folder(&mut args);
    let result = folder.and_then(|cwd| Ok((cli::execute(&cwd, &args, None, &task)?, cwd)));
    screen.lock().unwrap().clear();
    for line in trunk_large::times::lines() {
        eprintln!("{line}"); // only in development builds, and only with TRUNK_TIMES
    }
    // A closed pipe, as in `trunk log | head`, is not a failure of the command.
    let mut out = std::io::stdout();
    match result {
        Ok((reply, cwd)) => {
            if json {
                writeln!(out, "{}", screen::json(&reply.json)).ok();
            } else {
                write!(out, "{}", screen::show(&args, &reply.text)).ok();
            }
            out.flush().ok();
            let watched =
                !json && out.is_terminal() && stderr().is_terminal() && env::var_os("CI").is_none();
            cli::afterwards(&cwd, &args, &reply, watched, &task);
            screen.lock().unwrap().clear();
            ExitCode::from(reply.code)
        }
        Err(error) => {
            if json {
                let error = serde_json::json!({ "error": error });
                writeln!(out, "{}", screen::json(&error)).ok();
            }
            eprintln!("{}", screen::complain(error.message()));
            ExitCode::from(error.kind().exit_code())
        }
    }
}

fn working_folder(args: &mut Vec<OsString>) -> Result<std::path::PathBuf, Error> {
    if args.first().is_some_and(|arg| arg == "-C") {
        if args.len() < 2 {
            return Err(Error::usage("-C needs the folder to work in."));
        }
        let folder = args.remove(1);
        args.remove(0);
        return Ok(folder.into());
    }
    env::current_dir().map_err(|e| format!("The current folder cannot be opened: {e}.").into())
}

/// Progress on standard error: one line that rewrites itself on a terminal, now and then a plain line in a log.
struct Screen {
    terminal: bool,
    started: Instant,
    shown: Option<Instant>,
    pace: Pace,
    dirty: bool,
}

impl Screen {
    fn new() -> Self {
        Self {
            terminal: stderr().is_terminal(),
            started: Instant::now(),
            shown: None,
            pace: Pace::default(),
            dirty: false,
        }
    }

    fn clear(&mut self) {
        if std::mem::take(&mut self.dirty) {
            eprint!("\r\x1b[K");
        }
    }

    fn show(&mut self, progress: &Progress) {
        match progress {
            Progress::Step { stage, done, total } => {
                let pace = self.pace.saw(*stage, *done, *total);
                let pause = Duration::from_millis(if self.terminal { 100 } else { 10_000 });
                let since = self.shown.unwrap_or(self.started);
                // Nothing for quick work, and never more often than somebody can read.
                if since.elapsed() < pause || self.started.elapsed() < Duration::from_millis(400) {
                    return;
                }
                self.shown = Some(Instant::now());
                let line = describe(*stage, *done, *total, pace);
                if self.terminal {
                    eprint!("\r{line}\x1b[K");
                    stderr().flush().ok();
                    self.dirty = true;
                } else {
                    eprintln!("{line}");
                }
            }
            Progress::Waiting { reason, seconds } => {
                self.clear();
                let reason = screen::harmless(reason);
                eprintln!("{reason} Trying again in {seconds} s.");
            }
            Progress::Note(words) => {
                self.clear();
                eprintln!("{}", screen::harmless(words));
            }
            _ => {}
        }
    }
}

fn describe(stage: Stage, done: u64, total: u64, (speed, left): (u64, Option<Duration>)) -> String {
    let left = left.map_or(String::new(), |left| match left.as_secs() {
        0..5 => ", a few seconds left".into(),
        seconds @ 5..60 => format!(", {} s left", seconds.next_multiple_of(5)),
        seconds @ 60..3600 => format!(", {} min left", seconds.div_ceil(60)),
        seconds => format!(", {} h {} min left", seconds / 3600, seconds % 3600 / 60),
    });
    let bytes = || format!("{} of {}, {}/s{left}", size(done), size(total), size(speed));
    match stage {
        Stage::Packing => format!("Preparing {done} of {total} objects"),
        Stage::Sending => format!("Sending {}", bytes()),
        Stage::Receiving => format!("Receiving {}", bytes()),
        Stage::Checking => format!("Checking {done} of {total} parts"),
        Stage::Writing => format!("Writing {done} of {total} files"),
        Stage::Saving => format!("Saving {}", bytes()),
        Stage::Joining => format!("Putting files together, {}", bytes()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transfer_says_how_far_it_is_how_fast_and_how_long_it_takes() {
        let left = |seconds| (30_200_000, Some(Duration::from_secs(seconds)));
        let words = |pace| describe(Stage::Sending, 120_400_000, 5_000_000_000, pace);
        assert_eq!(
            words(left(161)),
            "Sending 120.4 MB of 5.0 GB, 30.2 MB/s, 3 min left"
        );
        assert_eq!(words((812, None)), "Sending 120.4 MB of 5.0 GB, 812 B/s");
        for (seconds, expected) in [
            (3, "a few seconds left"),
            (41, "45 s left"),
            (60, "1 min left"),
            (7500, "2 h 5 min left"),
        ] {
            assert!(words(left(seconds)).ends_with(expected), "{seconds}");
        }
    }
}
