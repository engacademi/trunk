//! Trunk: version control for engineering designs and their simulation results.
//!
//! Open a [`Project`] for everything that happens on this computer. It needs no account and no network. Operations
//! return typed results, take a [`Task`] when they can take a while, and fail with an [`Error`] that has a
//! [`Kind`]. The command line and the desktop app are two faces of this library.
use std::{ffi::OsString, path::Path};

pub mod account;
mod api;
pub mod cli;
pub mod cloud;
mod delta;
pub mod doctor;
pub mod engine;
pub mod error;
pub mod formats;
pub mod git;
mod help;
pub mod history;
pub mod large;
mod legacy;
pub mod live;
pub mod merge;
mod pack;
mod place;
pub mod project;
pub mod projects;
pub mod screen;
pub mod session;
pub mod state;
pub mod sync;
pub mod task;
pub mod time;
mod transfer;
pub mod undo;
pub mod update;
mod upload;
pub mod working_files;
pub mod worktree;

pub use api::introduce;
pub use error::{Error, Kind, Result};
pub use project::Project;
pub use session::Session;
pub use task::{Cancel, Pace, Progress, Stage, Task};

/// Run one command as the command line would and return its words.
pub fn execute(
    cwd: &Path,
    args: &[OsString],
    session: Option<&Session>,
    task: &Task,
) -> Result<String> {
    cli::execute(cwd, args, session, task).map(|reply| reply.text)
}
