//! Files of several gigabytes: Git keeps a card of 130 bytes, and the contents are pieces in boxes.
//!
//! This is the format of `docs/trunk/LARGE_FILES.md` in the website's repository, without anything that knows Git or
//! the network. Cards, boxes and plans may come from another person: every number in them is checked before it is
//! used. Nothing here holds a file in memory.
pub mod boxes;
mod card;
pub mod cut;
pub mod fill;
mod id;
pub mod join;
mod plan;
pub mod times;

pub use card::Card;
pub use id::{Hasher, Id};
pub use plan::{Piece, Plan};

use std::{fmt, io, path::Path};
use times::timed;

/// A file of this many bytes or more is large.
pub const LARGE: u64 = 8 * 1024 * 1024;
/// The most that a piece, or a plan, has when it is unpacked.
pub const PIECE: usize = 4 * 1024 * 1024;
/// The most that a box has, with everything around its pieces.
pub const BOX: usize = 32 * 1024 * 1024;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    /// The bytes are not what they claim to be.
    Damaged,
    /// A later version of Trunk wrote this.
    Newer,
    /// The contents are encrypted, and nothing here has the key.
    Encrypted,
    /// Whoever watches the progress wanted it to stop.
    Stopped,
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(f),
            Self::Damaged => f.write_str("These contents are damaged."),
            Self::Newer => f.write_str("Update Trunk to open this file."),
            Self::Encrypted => f.write_str(
                "These contents are encrypted, and this copy of Trunk does not have the key.",
            ),
            Self::Stopped => f.write_str("Stopped."),
        }
    }
}

impl std::error::Error for Error {}

/// Called with the number of bytes that were done since the last call. The work stops when it returns false.
pub type Report<'a> = &'a (dyn Fn(u64) -> bool + Sync);

/// How many bytes this person can still write on the disk that has `folder`. None when the system does not say.
pub fn room(folder: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        let disk = rustix::fs::statvfs(folder).ok()?;
        Some(disk.f_bavail.saturating_mul(disk.f_frsize))
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let folder: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        let mut room = 0;
        // SAFETY: the name ends with a zero, and the number is where the system writes it.
        let known = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                folder.as_ptr(),
                &mut room,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        (known != 0).then_some(room)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = folder;
        None
    }
}

/// Compresses and unpacks pieces. Each thread has one, because the tables behind it are worth keeping.
pub struct Press {
    small: zstd::bulk::Compressor<'static>,
    /// Where `small` writes. A good part of it is thrown away, because the contents do not get shorter.
    room: Vec<u8>,
    whole: zstd::bulk::Decompressor<'static>,
}

impl Press {
    /// At level 1 the files of engineers become about as small as at level 3, and sooner.
    const LEVEL: i32 = 1;

    pub fn new() -> io::Result<Self> {
        Ok(Self {
            small: zstd::bulk::Compressor::new(Self::LEVEL)?,
            room: Vec::new(),
            whole: zstd::bulk::Decompressor::new()?,
        })
    }

    /// The form in which a box keeps these contents. None when they do not get shorter and stay as they are.
    pub fn pack(&mut self, contents: &[u8]) -> io::Result<Option<Vec<u8>>> {
        self.room.clear();
        self.room
            .reserve(zstd::zstd_safe::compress_bound(contents.len()));
        let (small, room) = (&mut self.small, &mut self.room);
        let length = timed("compress", || small.compress_to_buffer(contents, room))?;
        Ok((length < contents.len()).then(|| self.room[..length].to_vec()))
    }

    /// The contents that a box keeps in this form. `length` is what a plan says of them, and no more is ever unpacked.
    pub fn unpack(&mut self, stored: &[u8], length: usize) -> Result<Vec<u8>> {
        if length > PIECE || stored.len() > length {
            return Err(Error::Damaged);
        }
        if stored.len() == length {
            return Ok(stored.to_vec());
        }
        let contents = timed("unpack", || self.whole.decompress(stored, length));
        let contents = contents.map_err(|_| Error::Damaged)?;
        if contents.len() != length {
            return Err(Error::Damaged);
        }
        Ok(contents)
    }
}
