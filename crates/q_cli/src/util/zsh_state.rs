//! What `setup` and `doctor` say on Linux when zsh is missing or is not the login shell.

use std::path::{
    Path,
    PathBuf,
};

use fig_util::{
    PRODUCT_NAME,
    Shell,
};

const INSTALL_ZSH: &str = "sudo apt install zsh";
const MAKE_ZSH_LOGIN_SHELL: &str = "chsh -s /usr/bin/zsh";
pub const ZSH_RELOGIN: &str = "Log out and log in again so new terminals start zsh.";

/// The default is the state with nothing to say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZshState {
    pub zsh_missing: bool,
    /// From the password database; `None` when it cannot be read.
    pub login_shell: Option<PathBuf>,
}

/// Follows [`Shell::try_find_shell`], so `doctor` agrees with the rest of ShellCue.
pub fn is_zsh(path: &Path) -> bool {
    Shell::try_find_shell(path) == Some(Shell::Zsh)
}

/// Matched whole (an exe path has no login `-`); same list as the installer's `zsh_state`.
const OTHER_SHELLS: [&str; 12] = [
    "sh", "bash", "dash", "fish", "ksh", "mksh", "tcsh", "csh", "nu", "pwsh", "xonsh", "elvish",
];

/// The name of a known shell other than zsh; `None` for any other program, such as sudo or nologin.
fn other_shell(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    (!is_zsh(path) && OTHER_SHELLS.contains(&name)).then(|| name.to_owned())
}

impl ZshState {
    /// The login shell's name, only when it is a known shell other than zsh.
    fn other_login_shell(&self) -> Option<String> {
        self.login_shell.as_deref().and_then(other_shell)
    }

    pub fn relogin_needed(&self) -> bool {
        self.other_login_shell().is_some()
    }

    /// Why completions cannot appear yet, or `None`.
    pub fn problem(&self) -> Option<String> {
        match (self.zsh_missing, self.other_login_shell()) {
            (false, None) => None,
            (true, None) => Some("zsh is not installed.".to_owned()),
            (true, Some(shell)) => Some(format!("zsh is not installed, and your login shell is {shell}.")),
            (false, Some(shell)) => Some(format!("Your login shell is {shell}, so new terminals start {shell}.")),
        }
    }

    /// What to run, in order; the log-out and log-in of [`Self::relogin_needed`] comes after these.
    pub fn commands(&self) -> Vec<String> {
        let mut commands = Vec::new();
        if self.zsh_missing {
            commands.push(format!("Install zsh: `{INSTALL_ZSH}`"));
        }
        if self.relogin_needed() {
            commands.push(format!("Make zsh your login shell: `{MAKE_ZSH_LOGIN_SHELL}`"));
        }
        commands
    }

    fn numbered_steps(&self) -> Vec<String> {
        let mut steps = self.commands();
        if self.relogin_needed() {
            steps.push(ZSH_RELOGIN.to_owned());
        }
        std::iter::once(format!("{PRODUCT_NAME} works in zsh only. Next steps:"))
            .chain(steps.iter().enumerate().map(|(i, step)| format!("{}. {step}", i + 1)))
            .collect()
    }
}

/// What the `doctor` shell check reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellCheck {
    Fine,
    Error { reason: String, info: Vec<String> },
    Warning(String),
}

/// `current_shell` is `doctor`'s parent, maybe sudo or an editor; `None` when it cannot be read.
pub fn shell_check(zsh: &ZshState, current_shell: Option<&Path>) -> ShellCheck {
    if zsh.zsh_missing {
        return ShellCheck::Error {
            reason: zsh.problem().unwrap_or_default(),
            info: zsh.numbered_steps(),
        };
    }
    if let Some(current) = current_shell.and_then(other_shell) {
        let info = if zsh.relogin_needed() {
            zsh.numbered_steps()
        } else {
            vec![format!("{PRODUCT_NAME} works in zsh only. Run `zsh` to start zsh in this terminal.")]
        };
        return ShellCheck::Error {
            reason: format!("Current shell is {current}, not zsh."),
            info,
        };
    }
    match zsh.problem() {
        Some(problem) => ShellCheck::Warning(format!(
            "{problem} {PRODUCT_NAME} works in zsh only. To make zsh your login shell, run \
             `{MAKE_ZSH_LOGIN_SHELL}`, then log out and log in again."
        )),
        None => ShellCheck::Fine,
    }
}

/// Says nothing about a look-up that fails.
#[cfg(target_os = "linux")]
pub fn current() -> ZshState {
    use nix::unistd::{
        Uid,
        User,
    };

    ZshState {
        zsh_missing: !super::is_executable_in_path("zsh"),
        login_shell: User::from_uid(Uid::current()).ok().flatten().map(|user| user.shell),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(zsh_missing: bool, login_shell: Option<&str>) -> ZshState {
        ZshState {
            zsh_missing,
            login_shell: login_shell.map(PathBuf::from),
        }
    }

    #[test]
    fn is_zsh_paths() {
        for path in ["/usr/bin/zsh", "/bin/zsh", "/usr/bin/zsh-static", "/bin/rzsh", "/usr/local/bin/zsh5", "zsh"] {
            assert!(is_zsh(Path::new(path)), "{path}");
        }
        for path in ["/usr/bin/bash", "/bin/bash", "/usr/bin/fish", "/bin/sh", "/bin/dash", "", "/"] {
            assert!(!is_zsh(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn unknown_or_odd_login_shell_says_nothing() {
        for login_shell in [None, Some(""), Some("/"), Some("/usr/bin/zsh"), Some("/bin/rzsh")] {
            let zsh = state(false, login_shell);
            assert_eq!(zsh.problem(), None, "{login_shell:?}");
            assert!(zsh.commands().is_empty(), "{login_shell:?}");
            assert!(!zsh.relogin_needed(), "{login_shell:?}");
        }
        assert_eq!(ZshState::default(), state(false, None));
    }

    #[test]
    fn problem_texts() {
        assert_eq!(state(true, None).problem().as_deref(), Some("zsh is not installed."));
        assert_eq!(
            state(true, Some("/usr/bin/zsh")).problem().as_deref(),
            Some("zsh is not installed.")
        );
        assert_eq!(
            state(true, Some("/usr/bin/bash")).problem().as_deref(),
            Some("zsh is not installed, and your login shell is bash.")
        );
        assert_eq!(
            state(false, Some("/usr/bin/fish")).problem().as_deref(),
            Some("Your login shell is fish, so new terminals start fish.")
        );
    }

    #[test]
    fn commands_in_order() {
        assert_eq!(state(true, None).commands(), vec!["Install zsh: `sudo apt install zsh`"]);
        assert_eq!(
            state(true, Some("/bin/bash")).commands(),
            vec![
                "Install zsh: `sudo apt install zsh`",
                "Make zsh your login shell: `chsh -s /usr/bin/zsh`"
            ]
        );
        assert_eq!(
            state(false, Some("/bin/bash")).commands(),
            vec!["Make zsh your login shell: `chsh -s /usr/bin/zsh`"]
        );
    }

    #[test]
    fn shell_check_zsh_missing_comes_first() {
        for current in [None, Some("/usr/bin/bash"), Some("/usr/bin/zsh")] {
            assert_eq!(
                shell_check(&state(true, Some("/usr/bin/bash")), current.map(Path::new)),
                ShellCheck::Error {
                    reason: "zsh is not installed, and your login shell is bash.".into(),
                    info: vec![
                        "ShellCue works in zsh only. Next steps:".into(),
                        "1. Install zsh: `sudo apt install zsh`".into(),
                        "2. Make zsh your login shell: `chsh -s /usr/bin/zsh`".into(),
                        "3. Log out and log in again so new terminals start zsh.".into(),
                    ],
                },
                "{current:?}"
            );
            assert_eq!(
                shell_check(&state(true, None), current.map(Path::new)),
                ShellCheck::Error {
                    reason: "zsh is not installed.".into(),
                    info: vec![
                        "ShellCue works in zsh only. Next steps:".into(),
                        "1. Install zsh: `sudo apt install zsh`".into(),
                    ],
                },
                "{current:?}"
            );
        }
    }

    #[test]
    fn shell_check_current_shell_not_zsh() {
        assert_eq!(
            shell_check(&state(false, Some("/usr/bin/bash")), Some(Path::new("/usr/bin/bash"))),
            ShellCheck::Error {
                reason: "Current shell is bash, not zsh.".into(),
                info: vec![
                    "ShellCue works in zsh only. Next steps:".into(),
                    "1. Make zsh your login shell: `chsh -s /usr/bin/zsh`".into(),
                    "2. Log out and log in again so new terminals start zsh.".into(),
                ],
            }
        );
        for login_shell in [Some("/usr/bin/zsh"), None] {
            assert_eq!(
                shell_check(&state(false, login_shell), Some(Path::new("/usr/bin/fish"))),
                ShellCheck::Error {
                    reason: "Current shell is fish, not zsh.".into(),
                    info: vec!["ShellCue works in zsh only. Run `zsh` to start zsh in this terminal.".into()],
                },
                "{login_shell:?}"
            );
        }
    }

    #[test]
    fn shell_check_login_shell_not_zsh() {
        for current in [Some("/usr/bin/zsh"), None] {
            assert_eq!(
                shell_check(&state(false, Some("/usr/bin/bash")), current.map(Path::new)),
                ShellCheck::Warning(
                    "Your login shell is bash, so new terminals start bash. ShellCue works in zsh only. \
                     To make zsh your login shell, run `chsh -s /usr/bin/zsh`, then log out and log in again."
                        .into()
                ),
                "{current:?}"
            );
        }
    }

    #[test]
    fn shell_check_fine() {
        for login_shell in [Some("/usr/bin/zsh"), Some("/bin/zsh"), None] {
            for current in [Some("/usr/bin/zsh"), Some("/bin/zsh-static"), None] {
                assert_eq!(
                    shell_check(&state(false, login_shell), current.map(Path::new)),
                    ShellCheck::Fine,
                    "{login_shell:?} {current:?}"
                );
            }
        }
    }

    #[test]
    fn other_shells_pinned() {
        assert_eq!(OTHER_SHELLS, [
            "sh", "bash", "dash", "fish", "ksh", "mksh", "tcsh", "csh", "nu", "pwsh", "xonsh", "elvish"
        ]);
        for name in OTHER_SHELLS {
            for path in [format!("/usr/bin/{name}"), format!("/bin/{name}")] {
                assert_eq!(
                    state(false, Some(path.as_str())).problem(),
                    Some(format!("Your login shell is {name}, so new terminals start {name}.")),
                    "{path}"
                );
                assert_eq!(
                    shell_check(&state(false, Some("/usr/bin/zsh")), Some(Path::new(&path))),
                    ShellCheck::Error {
                        reason: format!("Current shell is {name}, not zsh."),
                        info: vec!["ShellCue works in zsh only. Run `zsh` to start zsh in this terminal.".into()],
                    },
                    "{path}"
                );
            }
        }
        for path in [
            "/usr/bin/sudo",
            "/usr/bin/make",
            "/usr/bin/node",
            "/usr/bin/nvim",
            "/usr/sbin/nologin",
            "/bin/false",
            "/bin/sync",
            "-bash",
            "/usr/bin/bash5",
            "/usr/bin/zsh",
            "",
        ] {
            let zsh = state(false, Some(path));
            assert_eq!(zsh.problem(), None, "{path}");
            assert!(zsh.commands().is_empty(), "{path}");
            assert!(!zsh.relogin_needed(), "{path}");
            assert_eq!(
                shell_check(&state(false, Some("/usr/bin/zsh")), Some(Path::new(path))),
                ShellCheck::Fine,
                "{path}"
            );
        }
    }

    #[test]
    fn unlisted_login_shell_says_nothing_about_it() {
        for login_shell in ["/usr/sbin/nologin", "/bin/false", "/bin/sync"] {
            let zsh = state(true, Some(login_shell));
            assert_eq!(zsh.problem().as_deref(), Some("zsh is not installed."), "{login_shell}");
            assert_eq!(zsh.commands(), vec!["Install zsh: `sudo apt install zsh`"], "{login_shell}");
            assert!(!zsh.relogin_needed(), "{login_shell}");
        }
    }

    #[test]
    fn shell_check_parent_not_a_shell_falls_through() {
        for current in ["/usr/bin/sudo", "/usr/bin/make", "/usr/bin/node", "/usr/bin/nvim"] {
            for login_shell in [Some("/usr/bin/zsh"), Some("/usr/sbin/nologin"), None] {
                assert_eq!(
                    shell_check(&state(false, login_shell), Some(Path::new(current))),
                    ShellCheck::Fine,
                    "{current} {login_shell:?}"
                );
            }
            assert_eq!(
                shell_check(&state(false, Some("/usr/bin/bash")), Some(Path::new(current))),
                ShellCheck::Warning(
                    "Your login shell is bash, so new terminals start bash. ShellCue works in zsh only. \
                     To make zsh your login shell, run `chsh -s /usr/bin/zsh`, then log out and log in again."
                        .into()
                ),
                "{current}"
            );
        }
    }
}
