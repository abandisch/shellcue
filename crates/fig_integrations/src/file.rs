use std::io::ErrorKind;
use std::path::PathBuf;

use async_trait::async_trait;
use fig_util::atomic_file::{
    FileMode,
    replace_file,
};
use tokio::fs;
use tracing::debug;

use crate::Integration;
use crate::error::{
    Error,
    ErrorExt,
    Result,
};

#[derive(Debug, Clone)]
pub struct FileIntegration {
    pub path: PathBuf,
    pub contents: String,
    #[cfg(unix)]
    pub mode: Option<u32>,
}

#[async_trait]
impl Integration for FileIntegration {
    fn describe(&self) -> String {
        format!("File Integration @ {}", self.path.to_string_lossy())
    }

    async fn is_installed(&self) -> Result<()> {
        // Check for parent folder permissions issues
        #[cfg(unix)]
        {
            use nix::unistd::{
                AccessFlags,
                access,
            };

            let mut path = self.path.as_path();
            let mut res = Ok(());
            loop {
                if let Some(parent) = path.parent() {
                    match access(parent, AccessFlags::R_OK | AccessFlags::W_OK | AccessFlags::X_OK) {
                        Ok(_) => {
                            break;
                        },
                        Err(err) => {
                            res = Err(Error::PermissionDenied {
                                path: parent.into(),
                                inner: err.into(),
                            });
                            path = parent;
                        },
                    }
                }
            }
            res?;
        }

        let current_contents = match fs::read_to_string(&self.path).await.with_path(&self.path) {
            Ok(contents) => contents,
            Err(Error::Io(err)) if err.kind() == ErrorKind::NotFound => {
                return Err(Error::FileDoesNotExist(self.path.clone().into()));
            },
            Err(err) => return Err(err),
        };
        if current_contents.ne(&self.contents) {
            let message = format!("{} should contain:\n{}", self.path.display(), self.contents);
            return Err(Error::ImproperInstallation(message.into()));
        }
        Ok(())
    }

    async fn install(&self) -> Result<()> {
        if self.is_installed().await.is_ok() {
            return Ok(());
        }

        let parent_dir = self
            .path
            .parent()
            .ok_or_else(|| Error::Custom("Could not get integration file directory".into()))?;

        if !parent_dir.is_dir() {
            fs::create_dir_all(&parent_dir).await.with_path(parent_dir)?;
        }

        let mode = match self.mode {
            Some(mode) => FileMode::Exactly(mode),
            None => FileMode::KeepOr(0o644),
        };

        debug!(path =? self.path, "Writing file integrations");
        replace_file(&self.path, self.contents.as_bytes(), mode).with_path(&self.path)?;

        Ok(())
    }

    async fn uninstall(&self) -> Result<()> {
        match fs::remove_file(&self.path).await.with_path(&self.path) {
            Ok(_) => Ok(()),
            Err(Error::Io(err)) if err.kind() == ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_integration() {
        let tempdir = tempfile::tempdir().unwrap();
        let integration = FileIntegration {
            path: tempdir.path().join("integration.txt"),
            contents: "test".into(),
            // weird mode for testing
            #[cfg(unix)]
            mode: None,
        };

        assert_eq!(
            format!("File Integration @ {}/integration.txt", tempdir.path().display()),
            integration.describe()
        );

        // ensure no integration is marked as not installed
        assert!(matches!(
            integration.is_installed().await,
            Err(Error::FileDoesNotExist(_))
        ));

        // ensure the integration can be installed
        integration.install().await.unwrap();
        assert!(integration.is_installed().await.is_ok());

        // ensure the integration can be installed while already installed
        integration.install().await.unwrap();
        assert!(integration.is_installed().await.is_ok());

        // ensure the integration can be uninstalled
        integration.uninstall().await.unwrap();
        assert!(matches!(
            integration.is_installed().await,
            Err(Error::FileDoesNotExist(_))
        ));

        // write bad data to integration file
        fs::write(&integration.path, "bad data").await.unwrap();
        assert!(matches!(
            integration.is_installed().await,
            Err(Error::ImproperInstallation(_))
        ));

        // fix integration file
        integration.install().await.unwrap();
        assert!(integration.is_installed().await.is_ok());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn install_replaces_file_and_sets_mode() {
        use std::os::unix::fs::{
            MetadataExt,
            PermissionsExt,
        };

        let tempdir = tempfile::tempdir().unwrap();
        let path = tempdir.path().join("integration.txt");
        std::fs::write(&path, "stale").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        let inode = std::fs::metadata(&path).unwrap().ino();

        let kept = FileIntegration {
            path: path.clone(),
            contents: "fresh".into(),
            mode: None,
        };
        kept.install().await.unwrap();
        let metadata = std::fs::metadata(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "fresh");
        assert_eq!(metadata.permissions().mode() & 0o777, 0o640);
        assert_ne!(metadata.ino(), inode, "replaced by rename, not truncated in place");

        let exact = FileIntegration {
            path: tempdir.path().join("exact.txt"),
            contents: "x".into(),
            mode: Some(0o600),
        };
        exact.install().await.unwrap();
        let mode = std::fs::metadata(&exact.path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(std::fs::read_dir(tempdir.path()).unwrap().count(), 2, "no temp file left");
    }
}
