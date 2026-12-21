use std::fs::{
    self,
    File,
    OpenOptions,
    Permissions,
};
use std::io::{
    self,
    ErrorKind,
    Write,
};
use std::os::unix::fs::{
    OpenOptionsExt,
    PermissionsExt,
};
use std::path::{
    Path,
    PathBuf,
};
use std::sync::atomic::{
    AtomicU32,
    Ordering,
};

/// Permissions of the file that [`replace_file`] leaves behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileMode {
    /// Always this mode.
    Exactly(u32),
    /// The replaced file's mode, or this one when there was no file.
    KeepOr(u32),
}

static TEMP_COUNTER: AtomicU32 = AtomicU32::new(0);

/// Replaces the file at `path` with `contents` through a new file in the same directory and a
/// rename, so readers and crashes see either the old file or the new one, never a partial one.
///
/// A symlink at `path` stays a symlink: the file it points to is the one replaced. On any error
/// the temporary file is removed and the original is left untouched.
pub fn replace_file(path: &Path, contents: &[u8], mode: FileMode) -> io::Result<()> {
    let target = resolve_target(path)?;
    let existing_mode = match fs::metadata(&target) {
        Ok(metadata) if !metadata.is_file() => {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                format!("{} is not a regular file", path.display()),
            ));
        },
        Ok(metadata) => Some(metadata.permissions().mode() & 0o777),
        Err(err) if err.kind() == ErrorKind::NotFound => None,
        Err(err) => return Err(err),
    };
    let mode = match mode {
        FileMode::Exactly(mode) => mode,
        FileMode::KeepOr(default) => existing_mode.unwrap_or(default),
    };

    let (temp_path, file) = create_temp_file(&target, &mut || TEMP_COUNTER.fetch_add(1, Ordering::Relaxed))?;
    let result = fill_and_rename(file, &temp_path, &target, contents, mode);
    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}

fn fill_and_rename(mut file: File, temp_path: &Path, target: &Path, contents: &[u8], mode: u32) -> io::Result<()> {
    file.set_permissions(Permissions::from_mode(mode))?;
    file.write_all(contents)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temp_path, target)
}

/// The real file behind `path`; a dangling symlink is refused rather than replaced.
fn resolve_target(path: &Path) -> io::Result<PathBuf> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => match fs::canonicalize(path) {
            Err(err) if err.kind() == ErrorKind::NotFound => Err(io::Error::new(
                ErrorKind::NotFound,
                format!("{} is a symlink to a file that does not exist", path.display()),
            )),
            result => result,
        },
        Ok(_) => Ok(path.to_path_buf()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(path.to_path_buf()),
        Err(err) => Err(err),
    }
}

/// Exclusive creation: an existing name, symlink or not, is skipped and never opened.
fn create_temp_file(target: &Path, next_number: &mut impl FnMut() -> u32) -> io::Result<(PathBuf, File)> {
    let dir = match target.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let name = target
        .file_name()
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, format!("{} has no file name", target.display())))?
        .to_string_lossy();
    let name = name.trim_start_matches('.');
    let pid = std::process::id();
    for _ in 0..100 {
        let n = next_number();
        let temp_path = dir.join(format!(".{name}.shellcue-{pid}-{n}.tmp"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp_path)
        {
            Ok(file) => return Ok((temp_path, file)),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {},
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        ErrorKind::AlreadyExists,
        format!("could not create a temporary file next to {}", target.display()),
    ))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::MetadataExt;

    use super::*;

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("fig_util-atomic-{}", uuid::Uuid::new_v4().simple()));
            fs::create_dir(&dir).unwrap();
            fs::set_permissions(&dir, Permissions::from_mode(0o700)).unwrap();
            Self(dir)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_with_mode(path: &Path, contents: &[u8], mode: u32) {
        fs::write(path, contents).unwrap();
        fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
    }

    fn mode_of(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn replaces_content_and_keeps_mode() {
        let dir = TestDir::new();
        let path = dir.0.join(".zshrc");
        write_with_mode(&path, b"old", 0o640);
        let inode = fs::metadata(&path).unwrap().ino();

        replace_file(&path, b"new \xff bytes", FileMode::KeepOr(0o644)).unwrap();

        assert_eq!(fs::read(&path).unwrap(), b"new \xff bytes");
        assert_eq!(mode_of(&path), 0o640);
        assert_ne!(fs::metadata(&path).unwrap().ino(), inode, "replaced by rename");
        assert_eq!(entries(&dir.0), vec![".zshrc".to_string()], "no temp file left");
    }

    #[test]
    fn new_file_gets_default_mode() {
        let dir = TestDir::new();
        let path = dir.0.join(".zprofile");
        replace_file(&path, b"x", FileMode::KeepOr(0o644)).unwrap();
        assert_eq!(mode_of(&path), 0o644);

        let path = dir.0.join("settings.json");
        replace_file(&path, b"{}", FileMode::Exactly(0o600)).unwrap();
        assert_eq!(mode_of(&path), 0o600);
    }

    #[test]
    fn exact_mode_overrides_existing_mode() {
        let dir = TestDir::new();
        let path = dir.0.join("settings.json");
        write_with_mode(&path, b"{}", 0o644);
        replace_file(&path, b"{\"a\":1}", FileMode::Exactly(0o600)).unwrap();
        assert_eq!(mode_of(&path), 0o600);
    }

    #[test]
    fn symlink_stays_a_symlink() {
        let dir = TestDir::new();
        let dotfiles = dir.0.join("dotfiles");
        fs::create_dir(&dotfiles).unwrap();
        let real = dotfiles.join("zshrc");
        write_with_mode(&real, b"old", 0o600);
        let link = dir.0.join(".zshrc");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        replace_file(&link, b"new", FileMode::KeepOr(0o644)).unwrap();

        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_link(&link).unwrap(), real);
        assert_eq!(fs::read(&real).unwrap(), b"new");
        assert_eq!(mode_of(&real), 0o600);
        assert_eq!(entries(&dir.0), vec![".zshrc".to_string(), "dotfiles".to_string()]);
        assert_eq!(entries(&dotfiles), vec!["zshrc".to_string()]);
    }

    #[test]
    fn dangling_symlink_is_refused() {
        let dir = TestDir::new();
        let link = dir.0.join(".zshrc");
        std::os::unix::fs::symlink(dir.0.join("missing"), &link).unwrap();
        assert!(replace_file(&link, b"new", FileMode::KeepOr(0o644)).is_err());
        assert!(!dir.0.join("missing").exists());
    }

    #[test]
    fn existing_temp_names_are_not_followed() {
        let dir = TestDir::new();
        let path = dir.0.join(".zshrc");
        write_with_mode(&path, b"old", 0o644);
        let victim = dir.0.join("victim");
        write_with_mode(&victim, b"untouched", 0o600);
        let pid = std::process::id();
        let temp_name = |n: u32| dir.0.join(format!(".zshrc.shellcue-{pid}-{n}.tmp"));
        let missing = |n: u32| dir.0.join(format!("missing-{n}"));
        std::os::unix::fs::symlink(&victim, temp_name(0)).unwrap();
        for n in 1..4 {
            std::os::unix::fs::symlink(missing(n), temp_name(n)).unwrap();
        }

        let mut counter = 0;
        let mut next_number = || {
            counter += 1;
            counter - 1
        };
        let (temp_path, mut file) = create_temp_file(&path, &mut next_number).unwrap();
        file.write_all(b"new").unwrap();
        drop(file);

        assert_eq!(temp_path, temp_name(4));
        assert!(!fs::symlink_metadata(&temp_path).unwrap().file_type().is_symlink());
        assert_eq!(fs::read(&temp_path).unwrap(), b"new");
        assert_eq!(fs::read(&victim).unwrap(), b"untouched");
        for n in 1..4 {
            assert!(fs::symlink_metadata(missing(n)).is_err(), "link target {n} was created");
        }
        assert_eq!(fs::read(&path).unwrap(), b"old");
    }

    #[test]
    fn non_regular_target_is_refused() {
        let dir = TestDir::new();
        let target = dir.0.join("folder");
        fs::create_dir(&target).unwrap();
        let link = dir.0.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        for path in [&target, &link] {
            let err = replace_file(path, b"new", FileMode::Exactly(0o600)).unwrap_err();
            assert_eq!(err.kind(), ErrorKind::InvalidInput, "{err}");
            assert!(err.to_string().contains(&path.display().to_string()), "{err}");
        }
        assert!(fs::metadata(&target).unwrap().is_dir());
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(entries(&dir.0), vec!["folder".to_string(), "link".to_string()]);
        assert!(entries(&target).is_empty());
    }

    #[test]
    fn failure_leaves_original_untouched() {
        let dir = TestDir::new();
        let path = dir.0.join("target");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("inside"), b"keep").unwrap();

        assert!(replace_file(&path, b"new", FileMode::KeepOr(0o644)).is_err());

        assert_eq!(fs::read(path.join("inside")).unwrap(), b"keep");
        assert_eq!(entries(&dir.0), vec!["target".to_string()], "temp file removed");
    }
}
