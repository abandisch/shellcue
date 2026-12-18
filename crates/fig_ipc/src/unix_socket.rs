use std::fs::{
    Metadata,
    Permissions,
};
use std::os::unix::fs::{
    DirBuilderExt,
    FileTypeExt,
    MetadataExt,
    PermissionsExt,
};
use std::path::Path;
use std::time::Duration;

use tokio::net::{
    UnixListener,
    UnixStream,
};
use tracing::{
    error,
    trace,
};

use crate::{
    BufferedReader,
    ConnectError,
    check_peer,
};

fn refuse(path: &Path, reason: &'static str) -> ConnectError {
    error!(?path, reason, "Refusing socket path");
    ConnectError::UnsafeSocket {
        path: path.to_owned(),
        reason,
    }
}

fn current_uid() -> u32 {
    nix::unistd::geteuid().as_raw()
}

/// `metadata` must come from lstat, so a symlink is refused as not a directory.
fn check_dir_metadata(metadata: &Metadata, uid: u32) -> Result<(), &'static str> {
    if !metadata.file_type().is_dir() {
        return Err("not a directory");
    }
    if metadata.uid() != uid {
        return Err("directory owned by another user");
    }
    if metadata.mode() & 0o022 != 0 {
        return Err("directory writable by group or others");
    }
    Ok(())
}

/// `metadata` must come from lstat.
fn check_socket_metadata(metadata: &Metadata, uid: u32) -> Result<(), &'static str> {
    if !metadata.file_type().is_socket() {
        return Err("not a socket");
    }
    if metadata.uid() != uid {
        return Err("socket owned by another user");
    }
    Ok(())
}

/// Refuses a socket unless it and its directory belong to the current user and only they can change
/// the directory.
pub async fn validate_socket(socket: impl AsRef<Path>) -> Result<(), ConnectError> {
    let socket = socket.as_ref();
    let uid = current_uid();
    let dir = socket.parent().ok_or_else(|| refuse(socket, "no parent directory"))?;
    let dir_metadata = tokio::fs::symlink_metadata(dir).await?;
    check_dir_metadata(&dir_metadata, uid).map_err(|reason| refuse(dir, reason))?;
    let metadata = tokio::fs::symlink_metadata(socket).await?;
    check_socket_metadata(&metadata, uid).map_err(|reason| refuse(socket, reason))
}

/// Creates `dir` (0o700) and refuses it unless only the current user can change it.
pub fn prepare_socket_dir(dir: &Path) -> Result<(), ConnectError> {
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let uid = current_uid();
    let metadata = std::fs::symlink_metadata(dir)?;
    if metadata.file_type().is_dir() && metadata.uid() == uid && metadata.mode() & 0o077 != 0 {
        std::fs::set_permissions(dir, Permissions::from_mode(0o700))?;
    }
    let metadata = std::fs::symlink_metadata(dir)?;
    check_dir_metadata(&metadata, uid).map_err(|reason| refuse(dir, reason))
}

/// Binds a socket only the current user can reach, replacing a stale one.
pub fn bind_socket(path: &Path) -> Result<UnixListener, ConnectError> {
    let dir = path.parent().ok_or_else(|| refuse(path, "no parent directory"))?;
    prepare_socket_dir(dir)?;
    std::fs::remove_file(path).ok();
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// Connects to a unix socket served by a ShellCue program of the current user
pub async fn socket_connect(socket_path: impl AsRef<Path>) -> Result<UnixStream, ConnectError> {
    let socket_path = socket_path.as_ref();

    validate_socket(socket_path).await?;

    let stream = match UnixStream::connect(socket_path).await {
        Ok(stream) => stream,
        Err(err) => {
            error!(%err, ?socket_path, "Failed to connect");
            return Err(err.into());
        },
    };

    check_peer(&stream)?;

    trace!(?socket_path, "Connected");

    Ok(stream)
}

/// Connects to a unix socket with a timeout
pub async fn socket_connect_timeout(socket: impl AsRef<Path>, timeout: Duration) -> Result<UnixStream, ConnectError> {
    let socket = socket.as_ref();
    match tokio::time::timeout(timeout, socket_connect(&socket)).await {
        Ok(Ok(conn)) => Ok(conn),
        Ok(Err(err)) => Err(err),
        Err(_) => {
            error!(?socket, ?timeout, "Timeout while connecting");
            Err(ConnectError::Timeout)
        },
    }
}

pub type BufferedUnixStream = BufferedReader<UnixStream>;

impl BufferedUnixStream {
    /// Connect to a unix socket
    pub async fn connect(socket: impl AsRef<Path>) -> Result<Self, ConnectError> {
        Ok(Self::new(socket_connect(socket).await?))
    }

    /// Connect to a unix socket with a timeout
    pub async fn connect_timeout(socket: impl AsRef<Path>, timeout: Duration) -> Result<Self, ConnectError> {
        Ok(Self::new(socket_connect_timeout(socket, timeout).await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(path: &Path) -> u32 {
        std::fs::symlink_metadata(path).unwrap().mode() & 0o777
    }

    #[tokio::test]
    async fn test_validate_socket() {
        let dir = tempfile::tempdir().unwrap();
        let socket_path = dir.path().join("sockets").join("socket.sock");

        let listener = bind_socket(&socket_path).unwrap();
        assert_eq!(mode(socket_path.parent().unwrap()), 0o700);
        assert_eq!(mode(&socket_path), 0o600);

        let socket_thread = tokio::spawn(async move {
            listener.accept().await.unwrap();
        });

        let _stream = socket_connect(&socket_path).await.expect("Failed to validate socket");

        socket_thread.abort();
    }

    #[tokio::test]
    async fn refuses_a_directory_others_can_write() {
        let dir = tempfile::tempdir().unwrap();
        let socket_path = dir.path().join("socket.sock");
        let _listener = UnixListener::bind(&socket_path).unwrap();

        for writable in [0o720, 0o702, 0o777] {
            std::fs::set_permissions(dir.path(), Permissions::from_mode(writable)).unwrap();
            assert!(validate_socket(&socket_path).await.is_err(), "{writable:o}");
        }
        std::fs::set_permissions(dir.path(), Permissions::from_mode(0o755)).unwrap();
        assert!(validate_socket(&socket_path).await.is_ok());
    }

    #[tokio::test]
    async fn refuses_a_symlinked_directory_and_a_non_socket() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        let socket_path = real.join("socket.sock");
        let _listener = bind_socket(&socket_path).unwrap();
        assert!(validate_socket(&socket_path).await.is_ok());

        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(validate_socket(link.join("socket.sock")).await.is_err());
        assert!(prepare_socket_dir(&link).is_err());

        let file = real.join("file.sock");
        std::fs::write(&file, "").unwrap();
        assert!(validate_socket(&file).await.is_err());
    }

    #[test]
    fn checks_the_owner() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), Permissions::from_mode(0o700)).unwrap();
        let metadata = std::fs::symlink_metadata(dir.path()).unwrap();
        assert!(check_dir_metadata(&metadata, current_uid()).is_ok());
        assert!(check_dir_metadata(&metadata, current_uid().wrapping_add(1)).is_err());
    }

    #[tokio::test]
    async fn checks_the_socket_owner() {
        let dir = tempfile::tempdir().unwrap();
        let socket_path = dir.path().join("socket.sock");
        let _listener = UnixListener::bind(&socket_path).unwrap();
        let metadata = std::fs::symlink_metadata(&socket_path).unwrap();
        assert!(check_socket_metadata(&metadata, current_uid()).is_ok());
        assert!(check_socket_metadata(&metadata, current_uid().wrapping_add(1)).is_err());
    }

    #[test]
    fn prepare_socket_dir_tightens_an_own_directory() {
        let dir = tempfile::tempdir().unwrap();
        let sockets = dir.path().join("a").join("b");
        prepare_socket_dir(&sockets).unwrap();
        assert_eq!(mode(&sockets), 0o700);

        std::fs::set_permissions(&sockets, Permissions::from_mode(0o777)).unwrap();
        prepare_socket_dir(&sockets).unwrap();
        assert_eq!(mode(&sockets), 0o700);
    }
}
