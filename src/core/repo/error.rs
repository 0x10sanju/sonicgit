use std::{fmt, io, path::PathBuf};

/// Errors that can occur while locating or accessing a repository.
#[derive(Debug)]
pub enum RepoError {
    /// The specified path is not inside a Git repository.
    NotARepository(PathBuf),

    /// A Gitfile exists but contains invalid or unusable repository information.
    InvalidGitFile { path: PathBuf, reason: String },

    /// An underlying filesystem or input/output operation failed.
    Io(io::Error),
}

impl fmt::Display for RepoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RepoError::NotARepository(_) => {
                f.write_str(
                    "not a git repository (or any of the parent directories): .git",
                )
            }
            RepoError::InvalidGitFile { path, reason } => {
                write!(f, "invalid gitfile {}: {reason}", path.display())
            }
            RepoError::Io(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for RepoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            RepoError::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for RepoError {
    fn from(err: io::Error) -> Self {
        RepoError::Io(err)
    }
}
