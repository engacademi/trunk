//! What went wrong, in words for a person and in a kind for a program.
use serde::Serialize;
use std::{fmt, io};

/// Stable categories. Exit codes and the desktop's reactions depend on these, never on the words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Kind {
    Failed,
    /// The command was written wrong.
    Usage,
    /// Nobody is signed in, or the session has ended.
    SignIn,
    /// The account's role in the project does not allow this.
    Forbidden,
    /// The project, branch or revision does not exist, or this account cannot see it.
    NotFound,
    /// A merge conflict or local changes need a person.
    Conflict,
    /// The project moved since this copy last looked.
    Stale,
    Offline,
    /// The service, or another Trunk command, is busy.
    Busy,
    /// Only the installed Git can do this, and there is none.
    NeedsGit,
    Cancelled,
}

impl Kind {
    pub fn exit_code(self) -> u8 {
        match self {
            Self::Usage => 2,
            Self::SignIn => 3,
            Self::Conflict | Self::Stale => 4,
            Self::Offline | Self::Busy => 5,
            _ => 1,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Error {
    kind: Kind,
    message: String,
    /// The service's own code, such as `protected_branch`.
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    /// The files that need a person, for a conflict.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<String>,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            code: None,
            files: Vec::new(),
        }
    }
    pub fn usage(message: impl Into<String>) -> Self {
        Self::new(Kind::Usage, message)
    }
    pub fn conflict(message: impl Into<String>, files: Vec<String>) -> Self {
        Self {
            files,
            ..Self::new(Kind::Conflict, message)
        }
    }
    pub(crate) fn with_code(self, code: &str) -> Self {
        Self {
            code: Some(code.to_owned()),
            ..self
        }
    }
    pub(crate) fn with_message(self, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            ..self
        }
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn message(&self) -> &str {
        &self.message
    }
    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }
    pub(crate) fn is_full_disk(&self) -> bool {
        self.message == DISK_FULL
    }
    pub fn files(&self) -> &[String] {
        &self.files
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Error {}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Self::new(Kind::Failed, message)
    }
}
impl From<&str> for Error {
    fn from(message: &str) -> Self {
        Self::new(Kind::Failed, message)
    }
}
impl From<Error> for String {
    fn from(error: Error) -> Self {
        error.message
    }
}

const DISK_FULL: &str = "This disk is full. Free some space and try again.";

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => DISK_FULL.into(),
            io::ErrorKind::ReadOnlyFilesystem => {
                "This folder is on a read-only disk. Copy the project somewhere you can write."
                    .into()
            }
            // The indexer of libgit2 is written to like a file, and gives its own errors.
            _ => match error.downcast::<git2::Error>() {
                Ok(error) => error.into(),
                Err(error) => error.to_string().into(),
            },
        }
    }
}

impl From<git2::Error> for Error {
    fn from(error: git2::Error) -> Self {
        let message = error.message();
        if error.code() == git2::ErrorCode::Owner {
            return "This folder belongs to another user of this computer. If you trust its contents, run git config --global --add safe.directory with its path.".into();
        }
        if error.code() == git2::ErrorCode::Locked {
            return Self::new(Kind::Busy, "Another program is changing this project. Try again when it finishes. If none is running, delete the .lock file it left in the .git folder.");
        }
        // libgit2 reports the operating system's words after its own.
        for (words, plain) in [
            ("No space left on device", DISK_FULL),
            ("There is not enough space on the disk", DISK_FULL),
            ("Disk quota exceeded", DISK_FULL),
            (
                "Read-only file system",
                "This folder is on a read-only disk. Copy the project somewhere you can write.",
            ),
        ] {
            if message.contains(words) {
                return plain.into();
            }
        }
        let mut message = message.to_owned();
        if let Some(first) = message.get(..1).map(str::to_uppercase) {
            message.replace_range(..1, &first);
        }
        if !message.ends_with('.') {
            message.push('.');
        }
        message.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_are_the_documented_ones() {
        for (kind, code) in [
            (Kind::Failed, 1),
            (Kind::Forbidden, 1),
            (Kind::NotFound, 1),
            (Kind::NeedsGit, 1),
            (Kind::Cancelled, 1),
            (Kind::Usage, 2),
            (Kind::SignIn, 3),
            (Kind::Conflict, 4),
            (Kind::Stale, 4),
            (Kind::Offline, 5),
            (Kind::Busy, 5),
        ] {
            assert_eq!(kind.exit_code(), code, "{kind:?}");
        }
    }

    #[test]
    fn a_full_disk_reads_the_same_from_either_source() {
        let system = Error::from(io::Error::from(io::ErrorKind::StorageFull));
        let library = Error::from(git2::Error::from_str(
            "failed to write chunk: No space left on device",
        ));
        assert_eq!(system.message(), DISK_FULL);
        assert_eq!(library.message(), DISK_FULL);
    }
}
