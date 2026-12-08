use std::fmt;
use std::path::Path;

use serde::Serialize;

pub type Result<T> = std::result::Result<T, Error>;

/// Expected failures. The window turns `code` into words; `detail` is the part
/// only the failure knows, like a file name or a mod.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Error {
    pub code: Code,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    Io,
    FileInUse,
    NotAServer,
    NotAnInstance,
    NoJava,
    Offline,
    Modrinth,
    BadDownload,
    NoCompatibleVersion,
    BadLink,
    ServerRunning,
    BadConfig,
    Stale,
    Cancelled,
    /// Its settings appear only after it has started once.
    NotStarted,
    Unsupported,
    FolderNotEmpty,
    /// A first start that never got ready.
    FirstStart,
    Install,
    /// The app could not look for, download or install a new version of itself.
    Update,
}

impl Error {
    pub fn new(code: Code, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }

    /// Wrap an IO failure, telling a locked file apart from the rest because
    /// that one the user can fix by stopping the server.
    pub fn io(path: &Path, e: &std::io::Error) -> Self {
        // ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION.
        let locked = cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33));
        let name = path
            .file_name()
            .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into());

        if locked {
            Self::new(Code::FileInUse, name)
        } else {
            Self::new(Code::Io, format!("{name}: {e}"))
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.detail)
    }
}

impl std::error::Error for Error {}

/// Attach the path an IO operation was about.
pub trait At<T> {
    fn at(self, path: &Path) -> Result<T>;
}

impl<T> At<T> for std::io::Result<T> {
    fn at(self, path: &Path) -> Result<T> {
        self.map_err(|e| Error::io(path, &e))
    }
}
