pub mod error;
pub mod keybindings;
pub mod settings;
pub mod sqlite;
pub mod state;

use std::fs::{
    self,
    File,
};
use std::io::{
    ErrorKind,
    Read,
    Write,
};
use std::path::{
    Path,
    PathBuf,
};

pub use error::{
    Error,
    Result,
};
use fd_lock::RwLock as FileRwLock;
use fig_util::atomic_file::{
    FileMode,
    replace_file,
};
use fig_util::directories;
use parking_lot::{
    MappedRwLockReadGuard,
    MappedRwLockWriteGuard,
    RwLock,
    RwLockReadGuard,
    RwLockWriteGuard,
};
use serde_json::Value;
pub use settings::{
    Settings,
    SettingsProvider,
};
pub use state::{
    State,
    StateProvider,
};
use thiserror::Error;
use tracing::error;

pub type Map = serde_json::Map<String, Value>;

static SETTINGS_FILE_LOCK: RwLock<()> = RwLock::new(());

static SETTINGS_DATA: RwLock<Option<Map>> = RwLock::new(None);

#[derive(Debug, Clone)]
pub enum Backend {
    Global,
    Memory(Map),
}

pub enum ReadGuard<'a, T> {
    Global(RwLockReadGuard<'a, Option<T>>),
    Memory(&'a T),
}

impl<'a, T> ReadGuard<'a, T> {
    pub fn map<U, F: FnOnce(&T) -> &U>(self, f: F) -> MappedReadGuard<'a, U> {
        match self {
            ReadGuard::Global(guard) => {
                MappedReadGuard::Global(RwLockReadGuard::<'a, Option<T>>::map(guard, |data: &Option<T>| {
                    f(data.as_ref().expect("global backend is not used"))
                }))
            },
            ReadGuard::Memory(data) => MappedReadGuard::Memory(f(data)),
        }
    }

    pub fn try_map<U, F: FnOnce(&T) -> Option<&U>>(self, f: F) -> Option<MappedReadGuard<'a, U>> {
        match self {
            ReadGuard::Global(guard) => RwLockReadGuard::<'a, Option<T>>::try_map(guard, |data: &Option<T>| {
                f(data.as_ref().expect("global backend is not used"))
            })
            .ok()
            .map(MappedReadGuard::Global),
            ReadGuard::Memory(data) => f(data).map(MappedReadGuard::Memory),
        }
    }
}

impl<T> std::ops::Deref for ReadGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        match self {
            ReadGuard::Global(guard) => guard.as_ref().expect("global backend is not used"),
            ReadGuard::Memory(data) => data,
        }
    }
}

pub enum MappedReadGuard<'a, T> {
    Global(MappedRwLockReadGuard<'a, T>),
    Memory(&'a T),
}

impl<T> std::ops::Deref for MappedReadGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        match self {
            MappedReadGuard::Global(guard) => guard,
            MappedReadGuard::Memory(data) => data,
        }
    }
}

pub enum WriteGuard<'a, T> {
    Global(RwLockWriteGuard<'a, Option<T>>),
    Memory(&'a mut T),
}

impl<'a, T> WriteGuard<'a, T> {
    pub fn map<U, F: FnOnce(&mut T) -> &mut U>(self, f: F) -> MappedWriteGuard<'a, U> {
        match self {
            WriteGuard::Global(guard) => {
                MappedWriteGuard::Global(RwLockWriteGuard::<'a, Option<T>>::map(guard, |data: &mut Option<T>| {
                    f(data.as_mut().expect("global backend is not used"))
                }))
            },
            WriteGuard::Memory(data) => MappedWriteGuard::Memory(f(data)),
        }
    }

    pub fn try_map<U, F: FnOnce(&mut T) -> Option<&mut U>>(self, f: F) -> Option<MappedWriteGuard<'a, U>> {
        match self {
            WriteGuard::Global(guard) => RwLockWriteGuard::<'a, Option<T>>::try_map(guard, |data: &mut Option<T>| {
                f(data.as_mut().expect("global backend is not used"))
            })
            .ok()
            .map(MappedWriteGuard::Global),
            WriteGuard::Memory(data) => f(data).map(MappedWriteGuard::Memory),
        }
    }
}

impl<T> std::ops::Deref for WriteGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        match self {
            WriteGuard::Global(guard) => guard.as_ref().expect("global backend is not used"),
            WriteGuard::Memory(data) => data,
        }
    }
}

impl<T> std::ops::DerefMut for WriteGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            WriteGuard::Global(guard) => guard.as_mut().expect("global backend is not used"),
            WriteGuard::Memory(data) => data,
        }
    }
}

pub enum MappedWriteGuard<'a, T> {
    Global(MappedRwLockWriteGuard<'a, T>),
    Memory(&'a mut T),
}

impl<T> std::ops::Deref for MappedWriteGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        match self {
            MappedWriteGuard::Global(guard) => guard,
            MappedWriteGuard::Memory(data) => data,
        }
    }
}

impl<T> std::ops::DerefMut for MappedWriteGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            MappedWriteGuard::Global(guard) => guard,
            MappedWriteGuard::Memory(data) => data,
        }
    }
}

pub trait JsonStore: Sized {
    /// Path to the file
    fn path() -> Result<PathBuf>;

    /// In mem lock on the file
    fn file_lock() -> &'static RwLock<()>;

    /// [RwLock] on the data, [None] if not using the global backend
    fn data_lock() -> &'static RwLock<Option<Map>>;

    fn new_from_backend(backend: Backend) -> Self;

    fn map(&self) -> ReadGuard<'_, Map>;

    fn map_mut(&mut self) -> WriteGuard<'_, Map>;

    fn load() -> Result<Self> {
        let is_global = Self::data_lock().read().as_ref().is_some();
        if is_global {
            Ok(Self::new_from_backend(Backend::Global))
        } else {
            Ok(Self::new_from_backend(Backend::Memory(Self::load_from_file()?)))
        }
    }

    fn load_from_file() -> Result<Map> {
        let path = Self::path()?;
        let _lock_guard = Self::file_lock().write();
        load_map(&path)
    }

    /// Loads data from file into global backend
    fn load_into_global() -> Result<()> {
        match Self::load_from_file() {
            Ok(json) => {
                *Self::data_lock().write() = Some(json);
                Ok(())
            },
            Err(err) => {
                // Defaults in memory only: saves refuse while the file is unparsable.
                *Self::data_lock().write() = Some(Map::new());
                error!(%err, "Failed to load json file into global backend, using defaults");
                Err(err)
            },
        }
    }

    fn save_to_file(&self) -> Result<()> {
        let path = Self::path()?;
        let _lock_guard = Self::file_lock().write();
        save_map(&path, &self.map())
    }

    /// Applies `change` to the file's current content and saves it. The global map is never
    /// saved as is: it may hold defaults or content older than a hand edit of the file.
    fn update_file(change: impl FnOnce(&mut Map)) -> Result<()> {
        let path = Self::path()?;
        let _lock_guard = Self::file_lock().write();
        let mut map = load_map(&path)?;
        change(&mut map);
        save_map(&path, &map)?;
        if let Some(global) = Self::data_lock().write().as_mut() {
            *global = map;
        }
        Ok(())
    }

    fn set(&mut self, key: impl Into<String>, value: impl Into<serde_json::Value>) {
        self.map_mut().insert(key.into(), value.into());
    }

    fn get(&self, key: impl AsRef<str>) -> Option<MappedReadGuard<'_, Value>> {
        self.map().try_map(|data| data.get(key.as_ref()))
    }

    fn remove(&mut self, key: impl AsRef<str>) -> Option<Value> {
        self.map_mut().remove(key.as_ref())
    }

    fn get_mut(&mut self, key: impl Into<String>) -> Option<MappedWriteGuard<'_, Value>> {
        self.map_mut().try_map(|data| data.get_mut(&key.into()))
    }

    fn get_bool(&self, key: impl AsRef<str>) -> Option<bool> {
        self.get(key).and_then(|value| value.as_bool())
    }

    fn get_bool_or(&self, key: impl AsRef<str>, default: bool) -> bool {
        self.get_bool(key).unwrap_or(default)
    }

    fn get_string(&self, key: impl AsRef<str>) -> Option<String> {
        self.get(key).and_then(|value| value.as_str().map(|s| s.into()))
    }

    fn get_string_or(&self, key: impl AsRef<str>, default: String) -> String {
        self.get_string(key).unwrap_or(default)
    }

    fn get_int(&self, key: impl AsRef<str>) -> Option<i64> {
        self.get(key).and_then(|value| value.as_i64())
    }

    fn get_int_or(&self, key: impl AsRef<str>, default: i64) -> i64 {
        self.get_int(key).unwrap_or(default)
    }
}

/// An empty or blank file counts as `{}`; anything else must parse. The error holds no content.
fn parse_map(path: &Path, bytes: &[u8]) -> Result<Map> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Map::new());
    }
    serde_json::from_slice::<Map>(bytes).map_err(|err| Error::SettingsFileInvalid {
        path: path.to_path_buf(),
        line: err.line(),
        column: err.column(),
    })
}

fn create_parent_dir(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)?;
        }
    }
    Ok(())
}

/// Reads the map at `path`, creating the file as `{}` with mode 0600 when there is none.
fn load_map(path: &Path) -> Result<Map> {
    create_parent_dir(path)?;

    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(path) {
        Ok(file) => {
            let mut file = FileRwLock::new(file);
            file.write()?.write_all(b"{}")?;
            return Ok(Map::new());
        },
        Err(err) if err.kind() == ErrorKind::AlreadyExists => {},
        Err(err) => return Err(err.into()),
    }

    let mut file = FileRwLock::new(File::open(path)?);
    let mut read = file.write()?;
    let mut bytes = Vec::new();
    read.read_to_end(&mut bytes)?;
    parse_map(path, &bytes)
}

/// Never replaces a file that does not parse: it may hold settings the user can still recover.
fn save_map(path: &Path, map: &Map) -> Result<()> {
    create_parent_dir(path)?;
    match fs::read(path) {
        Ok(bytes) => {
            parse_map(path, &bytes)?;
        },
        Err(err) if err.kind() == ErrorKind::NotFound => {},
        Err(err) => return Err(err.into()),
    }
    let json = serde_json::to_vec_pretty(map)?;
    replace_file(path, &json, FileMode::Exactly(0o600))?;
    Ok(())
}

/// When the file at `path` does not parse, copies it to `<name>.broken-<timestamp>` beside it
/// (never over an existing file) and replaces it with `{}`, mode 0600. Returns the copy's path,
/// or `None` when the file parses and was left alone.
pub fn reset_unparsable_file(path: &Path, timestamp: &str) -> Result<Option<PathBuf>> {
    let bytes = fs::read(path)?;
    if parse_map(path, &bytes).is_ok() {
        return Ok(None);
    }

    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".broken-{timestamp}"));
    let broken_path = path.with_file_name(name);

    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut broken = options.open(&broken_path)?;
    broken.write_all(&bytes)?;
    broken.sync_all()?;

    replace_file(path, b"{}", FileMode::Exactly(0o600))?;
    Ok(Some(broken_path))
}

pub struct OldSettings {
    pub(crate) inner: Backend,
}

impl JsonStore for OldSettings {
    fn path() -> Result<PathBuf> {
        Ok(directories::settings_path()?)
    }

    fn file_lock() -> &'static RwLock<()> {
        &SETTINGS_FILE_LOCK
    }

    fn data_lock() -> &'static RwLock<Option<Map>> {
        &SETTINGS_DATA
    }

    fn new_from_backend(backend: Backend) -> Self {
        match backend {
            Backend::Global => Self { inner: Backend::Global },
            Backend::Memory(map) => Self {
                inner: Backend::Memory(map),
            },
        }
    }

    fn map(&self) -> ReadGuard<'_, Map> {
        match &self.inner {
            Backend::Global => ReadGuard::Global(Self::data_lock().read()),
            Backend::Memory(map) => ReadGuard::Memory(map),
        }
    }

    fn map_mut(&mut self) -> WriteGuard<'_, Map> {
        match &mut self.inner {
            Backend::Global => WriteGuard::Global(Self::data_lock().write()),
            Backend::Memory(map) => WriteGuard::Memory(map),
        }
    }
}

// #[cfg(test)]
// mod test {
//     use std::path::Path;

//     use super::*;

//     fn test_store_type(path: &Path, store: JsonType) {
//         let mut local_json = LocalJson::load_file(store).unwrap();
//         assert_eq!(fs::read_to_string(path).unwrap(), "");
//         assert_eq!(local_json.inner, serde_json::Map::new());
//         local_json.save().unwrap();
//         assert_eq!(fs::read_to_string(path).unwrap(), "{}");

//         local_json.set("a", 123);
//         local_json.set("b", "hello");
//         local_json.set("c", false);
//         local_json.save().unwrap();
//         assert_eq!(
//             fs::read_to_string(path).unwrap(),
//             "{\n  \"a\": 123,\n  \"b\": \"hello\",\n  \"c\": false\n}"
//         );

//         local_json.remove("a").unwrap();
//         local_json.save().unwrap();
//         assert_eq!(
//             fs::read_to_string(path).unwrap(),
//             "{\n  \"b\": \"hello\",\n  \"c\": false\n}"
//         );
//         assert_eq!(local_json.get("b").unwrap(), "hello");

//         fs::write(path, "invalid json").unwrap();
//         assert!(matches!(
//             LocalJson::load_file(store).unwrap_err(),
//             Error::SettingsNotObject
//         ));
//     }

//     #[fig_test::test]
//     fn test_settings_raw() {
//         let path = tempfile::tempdir().unwrap().into_path().join("local.json");
//         std::env::set_var("FIG_DIRECTORIES_SETTINGS_PATH", &path);
//         test_store_type(&path, JsonType::Settings);
//     }

//     #[fig_test::test]
//     fn test_state_raw() {
//         let path = tempfile::tempdir().unwrap().into_path().join("local.json");
//         std::env::set_var("FIG_DIRECTORIES_STATE_PATH", &path);
//         test_store_type(&path, JsonType::State);
//     }
// }

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    const BROKEN: &[u8] = b"{\n  \"secret-key\": \"secret-value\",,\n}\n";

    fn temp_settings() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let path = dir.path().join("settings.json");
        (dir, path)
    }

    fn write_broken(path: &Path) {
        fs::write(path, BROKEN).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
    }

    fn mode_of(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn invalid_json_is_never_overwritten() {
        let (dir, path) = temp_settings();
        write_broken(&path);

        let err = load_map(&path).unwrap_err();
        assert!(matches!(err, Error::SettingsFileInvalid { line: 2, .. }), "{err:?}");
        assert_eq!(fs::read(&path).unwrap(), BROKEN);

        let err = save_map(&path, &Map::new()).unwrap_err();
        assert!(matches!(err, Error::SettingsFileInvalid { .. }), "{err:?}");
        assert_eq!(fs::read(&path).unwrap(), BROKEN);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "no temp file left");
    }

    #[test]
    fn invalid_json_error_holds_no_content() {
        let (_dir, path) = temp_settings();
        write_broken(&path);
        let err = load_map(&path).unwrap_err();
        let text = format!("{err} {err:?}");
        assert!(text.contains(&path.display().to_string()), "{text}");
        assert!(!text.contains("secret"), "{text}");

        fs::write(&path, b"\"secret-value\"").unwrap();
        let err = load_map(&path).unwrap_err();
        let text = format!("{err} {err:?}");
        assert!(!text.contains("secret"), "{text}");
    }

    #[test]
    fn json_that_is_not_an_object_is_refused() {
        let (_dir, path) = temp_settings();
        let contents: [&[u8]; 2] = [b"[]", b"42"];
        for content in contents {
            fs::write(&path, content).unwrap();
            let err = load_map(&path).unwrap_err();
            assert!(matches!(err, Error::SettingsFileInvalid { line: 1, .. }), "{err:?}");
            let text = err.to_string();
            assert!(text.contains("must be a JSON object"), "{text}");
            assert!(text.contains("doctor"), "{text}");
            assert_eq!(fs::read(&path).unwrap(), content);
        }
    }

    static TEST_PATH: parking_lot::Mutex<Option<PathBuf>> = parking_lot::Mutex::new(None);
    static TEST_FILE_LOCK: RwLock<()> = RwLock::new(());
    static TEST_DATA: RwLock<Option<Map>> = RwLock::new(None);

    struct TestStore(Backend);

    impl JsonStore for TestStore {
        fn path() -> Result<PathBuf> {
            Ok(TEST_PATH.lock().clone().expect("test path is set"))
        }

        fn file_lock() -> &'static RwLock<()> {
            &TEST_FILE_LOCK
        }

        fn data_lock() -> &'static RwLock<Option<Map>> {
            &TEST_DATA
        }

        fn new_from_backend(backend: Backend) -> Self {
            Self(backend)
        }

        fn map(&self) -> ReadGuard<'_, Map> {
            match &self.0 {
                Backend::Global => ReadGuard::Global(Self::data_lock().read()),
                Backend::Memory(map) => ReadGuard::Memory(map),
            }
        }

        fn map_mut(&mut self) -> WriteGuard<'_, Map> {
            match &mut self.0 {
                Backend::Global => WriteGuard::Global(Self::data_lock().write()),
                Backend::Memory(map) => WriteGuard::Memory(map),
            }
        }
    }

    #[test]
    fn save_after_hand_repair_keeps_the_repaired_content() {
        let (_dir, path) = temp_settings();
        *TEST_PATH.lock() = Some(path.clone());
        write_broken(&path);
        assert!(TestStore::load_into_global().is_err());
        assert!(TestStore::update_file(|map| map.clear()).is_err());
        assert_eq!(fs::read(&path).unwrap(), BROKEN);

        fs::write(&path, b"{\"a\": 1, \"b\": 2}").unwrap();
        TestStore::update_file(|map| {
            map.insert("c".into(), Value::from(3));
        })
        .unwrap();

        let expected: Map = serde_json::from_str("{\"a\": 1, \"b\": 2, \"c\": 3}").unwrap();
        assert_eq!(load_map(&path).unwrap(), expected);
        assert_eq!(*TestStore::load().unwrap().map(), expected);

        fs::write(&path, b"{\"d\": 4}").unwrap();
        TestStore::update_file(|map| {
            map.remove("missing");
        })
        .unwrap();
        assert_eq!(load_map(&path).unwrap(), serde_json::from_str::<Map>("{\"d\": 4}").unwrap());
    }

    #[test]
    fn missing_file_is_created_with_mode_0600() {
        let (_dir, path) = temp_settings();
        assert_eq!(load_map(&path).unwrap(), Map::new());
        assert_eq!(fs::read(&path).unwrap(), b"{}");
        assert_eq!(mode_of(&path), 0o600);
    }

    #[test]
    fn save_replaces_valid_file_with_mode_0600() {
        let (dir, path) = temp_settings();
        fs::write(&path, b"{\"a\": 1}").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        let mut map = load_map(&path).unwrap();
        map.insert("b".into(), Value::Bool(true));

        save_map(&path, &map).unwrap();

        assert_eq!(load_map(&path).unwrap(), map);
        assert_eq!(mode_of(&path), 0o600);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "no temp file left");
    }

    #[test]
    fn blank_file_counts_as_empty() {
        let (_dir, path) = temp_settings();
        fs::write(&path, b" \n").unwrap();
        assert_eq!(load_map(&path).unwrap(), Map::new());
        save_map(&path, &Map::new()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"{}");
    }

    #[test]
    fn reset_keeps_broken_copy() {
        let (dir, path) = temp_settings();
        write_broken(&path);

        let broken = reset_unparsable_file(&path, "2026-01-02T03-04-05Z").unwrap().unwrap();

        assert_eq!(broken, dir.path().join("settings.json.broken-2026-01-02T03-04-05Z"));
        assert_eq!(fs::read(&broken).unwrap(), BROKEN);
        assert_eq!(mode_of(&broken), 0o600);
        assert_eq!(fs::read(&path).unwrap(), b"{}");
        assert_eq!(mode_of(&path), 0o600);
    }

    #[test]
    fn reset_never_overwrites_and_skips_valid_files() {
        let (dir, path) = temp_settings();
        write_broken(&path);
        let taken = dir.path().join("settings.json.broken-T");
        fs::write(&taken, b"earlier copy").unwrap();

        assert!(reset_unparsable_file(&path, "T").is_err());
        assert_eq!(fs::read(&taken).unwrap(), b"earlier copy");
        assert_eq!(fs::read(&path).unwrap(), BROKEN);

        fs::write(&path, b"{\"a\": 1}").unwrap();
        assert_eq!(reset_unparsable_file(&path, "U").unwrap(), None);
        assert_eq!(fs::read(&path).unwrap(), b"{\"a\": 1}");
    }
}
