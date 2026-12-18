//! Which program is at the other end of a unix socket.

use std::path::{
    Path,
    PathBuf,
};
use std::sync::OnceLock;
use std::sync::atomic::{
    AtomicBool,
    Ordering,
};

use fig_util::macos::{
    BUNDLE_CONTENTS_HELPERS_PATH,
    BUNDLE_CONTENTS_MACOS_PATH,
};
use fig_util::process_info::{
    Pid,
    PidExt,
};
use fig_util::{
    APP_BUNDLE_NAME,
    APP_PROCESS_NAME,
    CLI_BINARY_NAME,
    PTY_BINARY_NAME,
};
use tokio::net::UnixStream;
use tracing::{
    debug,
    warn,
};

use crate::ConnectError;

/// The installed names, then the names `cargo` builds them under.
const PROGRAM_NAMES: [&str; 6] = [
    APP_PROCESS_NAME,
    CLI_BINARY_NAME,
    PTY_BINARY_NAME,
    "fig_desktop",
    "q_cli",
    "figterm",
];

/// The input method helper, inside the app bundle's helpers.
const INPUT_METHOD_PROGRAM: &str = "ShellCueInputMethod.app/Contents/MacOS/fig_input_method";

/// The programs of the app bundle holding `own_exe`, else ShellCue's programs beside it.
fn trusted_programs(own_exe: &Path) -> Vec<PathBuf> {
    let bundle = own_exe
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == APP_BUNDLE_NAME));
    if let Some(bundle) = bundle {
        let programs = bundle.join(BUNDLE_CONTENTS_MACOS_PATH);
        let mut trusted: Vec<PathBuf> = [APP_PROCESS_NAME, CLI_BINARY_NAME, PTY_BINARY_NAME]
            .iter()
            .map(|name| programs.join(name))
            .collect();
        trusted.push(bundle.join(BUNDLE_CONTENTS_HELPERS_PATH).join(INPUT_METHOD_PROGRAM));
        return trusted;
    }
    own_exe
        .parent()
        .map(|dir| PROGRAM_NAMES.iter().map(|name| dir.join(name)).collect())
        .unwrap_or_default()
}

fn is_trusted(peer_exe: &Path, own_exe: &Path) -> bool {
    peer_exe == own_exe || trusted_programs(own_exe).iter().any(|program| program == peer_exe)
}

/// Linux names a replaced program `<path> (deleted)`: an upgrade must not cut off running terminals.
#[cfg(target_os = "linux")]
fn installed_path(exe: PathBuf) -> PathBuf {
    match exe.to_str().and_then(|path| path.strip_suffix(" (deleted)")) {
        Some(path) => PathBuf::from(path),
        None => exe,
    }
}

/// This program's path, canonical when it can be, also after an upgrade replaced it.
fn resolve_own_exe(exe: PathBuf) -> PathBuf {
    #[cfg(target_os = "linux")]
    let exe = installed_path(exe);
    exe.canonicalize().unwrap_or(exe)
}

fn own_exe() -> Option<&'static Path> {
    static OWN_EXE: OnceLock<Option<PathBuf>> = OnceLock::new();
    OWN_EXE
        .get_or_init(|| std::env::current_exe().ok().map(resolve_own_exe))
        .as_deref()
}

fn untrusted(reason: String) -> ConnectError {
    static REFUSED_BEFORE: AtomicBool = AtomicBool::new(false);
    if REFUSED_BEFORE.swap(true, Ordering::Relaxed) {
        debug!(%reason, "Refusing the program at the other end of a socket");
    } else {
        warn!(%reason, "Refusing the program at the other end of a socket");
    }
    ConnectError::UntrustedPeer(reason)
}

/// The peer's program path, if it can still be read.
fn peer_program(pid: i32) -> Option<PathBuf> {
    let exe = Pid::from(pid).exe()?;
    #[cfg(target_os = "linux")]
    let exe = installed_path(exe);
    Some(exe)
}

/// `peer_exe` is `None` when the path cannot be read: an exited or unreaped client looks like this.
fn judge(
    (peer_uid, own_uid): (u32, u32),
    peer_exe: Option<&Path>,
    pid: i32,
    own_exe: Option<&Path>,
    allow_unreadable: bool,
    extra_trusted: &[&str],
) -> Result<(), String> {
    if peer_uid != own_uid {
        return Err(format!("run by user {peer_uid}"));
    }
    match peer_exe {
        Some(peer_exe) if extra_trusted.iter().any(|program| peer_exe == Path::new(program)) => Ok(()),
        Some(peer_exe) => match own_exe {
            Some(own_exe) if is_trusted(peer_exe, own_exe) => Ok(()),
            _ => Err(format!("process {pid} runs {}", peer_exe.display())),
        },
        None if allow_unreadable => Ok(()),
        None => Err(format!("no program path for process {pid}")),
    }
}

fn check(stream: &UnixStream, allow_unreadable: bool, extra_trusted: &[&str]) -> Result<(), ConnectError> {
    let cred = stream.peer_cred()?;
    let uids = (cred.uid(), nix::unistd::geteuid().as_raw());
    let pid = cred.pid().ok_or_else(|| untrusted("no process id".to_owned()))?;
    if uids.0 == uids.1 && u32::try_from(pid).is_ok_and(|pid| pid == std::process::id()) {
        return Ok(());
    }
    judge(
        uids,
        peer_program(pid).as_deref(),
        pid,
        own_exe(),
        allow_unreadable,
        extra_trusted,
    )
    .map_err(untrusted)
}

/// ShellCue's GNOME Shell extension runs inside GNOME Shell and sends focused-window data itself.
#[cfg(target_os = "linux")]
const DESKTOP_SOCKET_EXTRA_PROGRAMS: &[&str] = &["/usr/bin/gnome-shell"];
#[cfg(not(target_os = "linux"))]
const DESKTOP_SOCKET_EXTRA_PROGRAMS: &[&str] = &[];

/// Refuses the other end of `stream` unless it is this process or a ShellCue program of the
/// current user.
pub fn check_peer(stream: &UnixStream) -> Result<(), ConnectError> {
    check(stream, false, &[])
}

/// Like [`check_peer`], but also lets in a process of the current user whose program path cannot
/// be read, as with hooks and one-shot commands that have exited by the time they are accepted.
/// Only for sockets whose owner-only permissions and message allow-list are the protection.
pub fn check_peer_or_unreadable(stream: &UnixStream) -> Result<(), ConnectError> {
    check(stream, true, &[])
}

/// [`check_peer_or_unreadable`] for the desktop app's socket, which on Linux also lets in GNOME
/// Shell run by the current user.
pub fn check_desktop_peer(stream: &UnixStream) -> Result<(), ConnectError> {
    check(stream, true, DESKTOP_SOCKET_EXTRA_PROGRAMS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusts_shellcue_programs_beside_its_own() {
        let own = Path::new("/usr/bin/shellcue-desktop");
        for peer in ["/usr/bin/shellcue", "/usr/bin/shellcue-term", "/usr/bin/shellcue-desktop"] {
            assert!(is_trusted(Path::new(peer), own), "{peer}");
        }
        for peer in [
            "/usr/bin/bash",
            "/tmp/shellcue-term",
            "/usr/bin/x/shellcue",
            "/usr/shellcue",
            "/home/user/.local/bin/shellcue",
        ] {
            assert!(!is_trusted(Path::new(peer), own), "{peer}");
        }
    }

    #[test]
    fn trusts_cargo_names_in_a_build_directory() {
        let own = Path::new("/src/target/debug/figterm");
        assert!(is_trusted(Path::new("/src/target/debug/fig_desktop"), own));
        assert!(is_trusted(Path::new("/src/target/debug/q_cli"), own));
        assert!(!is_trusted(Path::new("/src/target/debug/build-script-build"), own));
        assert!(!is_trusted(Path::new("/src/target/release/fig_desktop"), own));
    }

    #[test]
    fn trusts_only_its_own_bundle() {
        let bundle = Path::new("/Applications/ShellCue.app");
        let input_method = bundle.join("Contents/Helpers/ShellCueInputMethod.app/Contents/MacOS/fig_input_method");
        let term = bundle.join("Contents/MacOS/shellcue-term");
        let desktop = bundle.join("Contents/MacOS/shellcue-desktop");
        assert!(is_trusted(&desktop, &term));
        assert!(is_trusted(&bundle.join("Contents/MacOS/shellcue"), &term));
        assert!(is_trusted(&input_method, &desktop));
        assert!(is_trusted(&desktop, &input_method));
        for peer in [
            "/Applications/ShellCue.app/Contents/MacOS/q_cli",
            "/Applications/ShellCue.app/Contents/Resources/shellcue",
            "/Applications/Other.app/Contents/MacOS/shellcue",
            "/Users/u/ShellCue.app/Contents/MacOS/shellcue",
        ] {
            assert!(!is_trusted(Path::new(peer), &term), "{peer}");
        }
    }

    #[test]
    fn trusts_its_own_program() {
        let own = Path::new("/somewhere/fig_ipc-0123");
        assert!(is_trusted(own, own));
        assert!(!is_trusted(Path::new("/somewhere/fig_ipc-4567"), own));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_replaced_program_keeps_its_path() {
        assert_eq!(
            installed_path("/usr/bin/shellcue-term (deleted)".into()),
            PathBuf::from("/usr/bin/shellcue-term")
        );
        assert_eq!(installed_path("/usr/bin/bash".into()), PathBuf::from("/usr/bin/bash"));
    }

    #[test]
    fn lets_in_an_unreadable_peer_only_when_lenient() {
        let own = Path::new("/usr/bin/shellcue-desktop");
        let trusted = Some(Path::new("/usr/bin/shellcue"));
        let other = Some(Path::new("/usr/bin/bash"));
        let same_uid = (501, 501);
        let other_uid = (502, 501);
        for lenient in [false, true] {
            assert!(judge(same_uid, trusted, 7, Some(own), lenient, &[]).is_ok());
            assert!(judge(same_uid, other, 7, Some(own), lenient, &[]).is_err());
            assert!(judge(same_uid, trusted, 7, None, lenient, &[]).is_err());
            assert!(judge(other_uid, trusted, 7, Some(own), lenient, &[]).is_err());
            assert!(judge(other_uid, None, 7, Some(own), lenient, &[]).is_err());
        }
        assert!(judge(same_uid, None, 7, Some(own), true, &[]).is_ok());
        assert!(judge(same_uid, None, 7, Some(own), false, &[]).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_the_desktop_socket_lets_in_gnome_shell() {
        let own = Some(Path::new("/usr/bin/shellcue-desktop"));
        let gnome_shell = Some(Path::new("/usr/bin/gnome-shell"));
        let other = Some(Path::new("/usr/bin/python3"));
        let same_uid = (1000, 1000);
        let none: &[&str] = &[];
        let strict = (false, none);
        let terminal = (true, none);
        let desktop = (true, DESKTOP_SOCKET_EXTRA_PROGRAMS);

        assert!(judge(same_uid, gnome_shell, 7, own, desktop.0, desktop.1).is_ok());
        assert!(judge((1001, 1000), gnome_shell, 7, own, desktop.0, desktop.1).is_err());
        for (lenient, extra) in [strict, terminal] {
            assert!(judge(same_uid, gnome_shell, 7, own, lenient, extra).is_err());
        }
        for (lenient, extra) in [strict, terminal, desktop] {
            assert!(judge(same_uid, other, 7, own, lenient, extra).is_err());
        }
    }

    #[test]
    fn own_path_falls_back_when_it_cannot_be_resolved() {
        let missing = PathBuf::from("/nonexistent-shellcue-dir/shellcue-term");
        assert_eq!(resolve_own_exe(missing.clone()), missing);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn own_path_survives_an_upgrade() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("shellcue-term");
        std::fs::write(&exe, b"").unwrap();
        let replaced = PathBuf::from(format!("{} (deleted)", exe.display()));
        assert_eq!(resolve_own_exe(replaced), exe.canonicalize().unwrap());
        assert_eq!(
            resolve_own_exe("/nonexistent-shellcue-dir/shellcue-term (deleted)".into()),
            PathBuf::from("/nonexistent-shellcue-dir/shellcue-term")
        );
    }

    #[tokio::test]
    async fn accepts_this_process() {
        let (left, right) = UnixStream::pair().unwrap();
        assert!(check_peer(&left).is_ok());
        assert!(check_peer(&right).is_ok());
    }
}
