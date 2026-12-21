use std::sync::PoisonError;

use fig_util::directories;
use thiserror::Error;

// A cloneable error
#[derive(Debug, Clone, thiserror::Error)]
#[error("Failed to open database: {}", .0)]
pub struct DbOpenError(pub(crate) String);

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    IoError(#[from] std::io::Error),
    #[error(transparent)]
    JsonError(#[from] serde_json::Error),
    #[error(transparent)]
    FigUtilError(#[from] fig_util::Error),
    #[error(
        "{} cannot be read as settings: it must be a JSON object (problem at line {}, column {}). It is left unchanged and nothing is saved to it until it is fixed: fix it by hand, or run `{} doctor`, which keeps a copy next to it named with `.broken-<date and time>` added and starts an empty one",
        .path.display(),
        .line,
        .column,
        fig_util::CLI_BINARY_NAME
    )]
    SettingsFileInvalid {
        path: std::path::PathBuf,
        line: usize,
        column: usize,
    },
    #[error(transparent)]
    DirectoryError(#[from] directories::DirectoryError),
    #[error("memory backend is not used")]
    MemoryBackendNotUsed,
    #[error(transparent)]
    Rusqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    R2d2(#[from] r2d2::Error),
    #[error(transparent)]
    DbOpenError(#[from] DbOpenError),
    #[error("{}", .0)]
    PoisonError(String),
}

impl<T> From<PoisonError<T>> for Error {
    fn from(value: PoisonError<T>) -> Self {
        Self::PoisonError(value.to_string())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use super::*;

    fn all_errors() -> Vec<Error> {
        vec![
            std::io::Error::new(std::io::ErrorKind::InvalidData, "oops").into(),
            serde_json::from_str::<()>("oops").unwrap_err().into(),
            fig_util::Error::UnsupportedPlatform.into(),
            Error::SettingsFileInvalid {
                path: "/settings.json".into(),
                line: 1,
                column: 2,
            },
            directories::DirectoryError::NoHomeDirectory.into(),
            Error::MemoryBackendNotUsed,
            rusqlite::Error::SqliteSingleThreadedMode.into(),
            // r2d2::Error
            DbOpenError("oops".into()).into(),
            PoisonError::<()>::new(()).into(),
        ]
    }

    #[test]
    fn test_error_display_debug() {
        for error in all_errors() {
            eprintln!("{}", error);
            eprintln!("{:?}", error);
        }
    }
}
