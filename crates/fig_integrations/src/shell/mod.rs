use std::io::ErrorKind;
use std::path::{
    Path,
    PathBuf,
};

use async_trait::async_trait;
use cfg_if::cfg_if;
use clap::ValueEnum;
use fig_os_shim::Env;
use fig_util::atomic_file::{
    FileMode,
    replace_file,
};
use fig_util::{
    CLI_BINARY_NAME,
    PRODUCT_NAME,
    PTY_BINARY_NAME,
    Shell,
    directories,
};
use regex::Regex;
use serde::{
    Deserialize,
    Serialize,
};

use crate::error::{
    ErrorExt,
    Result,
};
use crate::{
    Error,
    FileIntegration,
    Integration,
    backup_file,
};

#[derive(Debug, Copy, Clone, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum When {
    Pre,
    Post,
}

impl When {
    pub fn all() -> [When; 2] {
        [Self::Pre, Self::Post]
    }
}

impl std::fmt::Display for When {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            When::Pre => write!(f, "pre"),
            When::Post => write!(f, "post"),
        }
    }
}

fn integration_file_name(dotfile_name: &str, when: &When, shell: &Shell) -> String {
    format!(
        "{}.{when}.{shell}",
        Regex::new(r"^\.").unwrap().replace_all(dotfile_name, ""),
    )
}

pub trait ShellExt {
    fn get_shell_integrations(&self, env: &Env) -> Result<Vec<Box<dyn ShellIntegration>>>;
    /// Script integrations are installed into the `shell` directory under the data directory
    fn get_script_integrations(&self) -> Result<Vec<ShellScriptShellIntegration>>;
    fn get_fig_integration_source(&self, when: &When) -> String;
    /// Read-only: whether any dotfile of this shell sources a block, whatever the scripts hold.
    fn has_dotfile_block(&self, env: &Env) -> Result<bool>;
}

fn dotfile_integrations(shell: Shell, env: &Env) -> Result<Vec<DotfileShellIntegration>> {
    let config_dir = shell.get_config_directory(env)?;
    Ok(match shell {
        Shell::Zsh => vec![".zshrc", ".zprofile"]
            .into_iter()
            .map(|filename| DotfileShellIntegration {
                pre: true,
                post: true,
                shell,
                dotfile_directory: config_dir.clone(),
                dotfile_name: filename,
            })
            .collect(),
    })
}

impl ShellExt for Shell {
    fn get_script_integrations(&self) -> Result<Vec<ShellScriptShellIntegration>> {
        let mut integrations = vec![];

        for file in match self {
            Shell::Zsh => [".zshrc", ".zprofile"].iter(),
        } {
            for when in &When::all() {
                let path = directories::fig_data_dir()?
                    .join("shell")
                    .join(integration_file_name(file, when, self));

                integrations.push(ShellScriptShellIntegration {
                    shell: *self,
                    when: *when,
                    path,
                });
            }
        }

        Ok(integrations)
    }

    fn get_shell_integrations(&self, env: &Env) -> Result<Vec<Box<dyn ShellIntegration>>> {
        Ok(dotfile_integrations(*self, env)?
            .into_iter()
            .map(|integration| Box::new(integration) as Box<dyn ShellIntegration>)
            .collect())
    }

    fn has_dotfile_block(&self, env: &Env) -> Result<bool> {
        for integration in dotfile_integrations(*self, env)? {
            if integration.has_block()? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn get_fig_integration_source(&self, when: &When) -> String {
        let script = match (self, when) {
            (Shell::Zsh, When::Pre) => include_str!("scripts/pre.sh"),
            (Shell::Zsh, When::Post) => include_str!("scripts/post.zsh"),
        };

        script
            .replace("{{CLI_BINARY_NAME}}", CLI_BINARY_NAME)
            .replace("{{PTY_BINARY_NAME}}", PTY_BINARY_NAME)
    }
}

pub trait ShellIntegration: Send + Sync + Integration + ShellIntegrationClone {
    // The unique name of the integration file
    fn file_name(&self) -> &str;
    fn get_shell(&self) -> Shell;
    fn path(&self) -> PathBuf;
}

impl std::fmt::Display for dyn ShellIntegration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.get_shell(), self.path().display())
    }
}

pub trait ShellIntegrationClone {
    fn clone_box(&self) -> Box<dyn ShellIntegration>;
}

impl<T> ShellIntegrationClone for T
where
    T: 'static + ShellIntegration + Clone,
{
    fn clone_box(&self) -> Box<dyn ShellIntegration> {
        Box::new(self.clone())
    }
}

// We can now implement Clone manually by forwarding to clone_box.
impl Clone for Box<dyn ShellIntegration> {
    fn clone(&self) -> Box<dyn ShellIntegration> {
        self.clone_box()
    }
}

#[derive(Debug, Clone)]
pub struct ShellScriptShellIntegration {
    pub shell: Shell,
    pub when: When,
    pub path: PathBuf,
}

fn get_prefix(s: &str) -> &str {
    match s.find('.') {
        Some(i) => &s[..i],
        None => s,
    }
}

impl ShellScriptShellIntegration {
    fn get_file_integration(&self) -> FileIntegration {
        FileIntegration {
            path: self.path.clone(),
            contents: self.get_contents(),
            #[cfg(unix)]
            mode: None,
        }
    }

    fn get_name(&self) -> Option<&str> {
        self.path.file_name().and_then(|s| s.to_str())
    }

    #[allow(clippy::needless_return)]
    fn get_contents(&self) -> String {
        let Self { shell, when, path } = self;
        let rcfile = match path.file_name().and_then(|x| x.to_str()) {
            Some(name) => format!(" --rcfile {}", get_prefix(name)),
            None => "".into(),
        };
        cfg_if!(
            if #[cfg(target_os = "macos")] {
                return match self.shell {
                    // Check if ~/.local/bin/{CLI_BINARY_NAME} is executable before eval
                    Shell::Zsh => format!("[ -x ~/.local/bin/{CLI_BINARY_NAME} ] && eval \"$(~/.local/bin/{CLI_BINARY_NAME} init {shell} {when}{rcfile})\""),
                }
            } else {
                let add_to_path_line = match self.shell {
                    Shell::Zsh => indoc::indoc! {r#"
                        _SHELLCUE_LOCAL_BIN="$HOME/.local/bin"
                        [[ ":$PATH:" != *":$_SHELLCUE_LOCAL_BIN:"* ]] && PATH="${PATH:+"$PATH:"}$_SHELLCUE_LOCAL_BIN"
                        unset _SHELLCUE_LOCAL_BIN
                    "#},
                };

                let source_line = match self.shell {
                    Shell::Zsh => format!("command -v {CLI_BINARY_NAME} >/dev/null 2>&1 && eval \"$({CLI_BINARY_NAME} init {shell} {when}{rcfile})\""),
                };

                return format!("{add_to_path_line}\n{source_line}\n");
            }
        );
    }
}

#[async_trait]
impl Integration for ShellScriptShellIntegration {
    async fn is_installed(&self) -> Result<()> {
        self.get_file_integration().is_installed().await
    }

    async fn install(&self) -> Result<()> {
        self.get_file_integration().install().await
    }

    async fn uninstall(&self) -> Result<()> {
        self.get_file_integration().uninstall().await
    }

    fn describe(&self) -> String {
        format!("{} {}", self.shell, self.when)
    }

    async fn migrate(&self) -> Result<()> {
        self.get_file_integration().install().await
    }
}

impl ShellIntegration for ShellScriptShellIntegration {
    fn file_name(&self) -> &str {
        self.get_name().unwrap_or("unknown_script")
    }

    fn get_shell(&self) -> Shell {
        self.shell
    }

    fn path(&self) -> PathBuf {
        self.path.clone()
    }
}

/// zsh integration where we modify a dotfile with pre/post hooks that reference script
/// files.
#[derive(Debug, Clone)]
pub struct DotfileShellIntegration {
    pub shell: Shell,
    pub pre: bool,
    pub post: bool,
    pub dotfile_directory: PathBuf,
    pub dotfile_name: &'static str,
}

impl DotfileShellIntegration {
    fn dotfile_path(&self) -> PathBuf {
        self.dotfile_directory.join(self.dotfile_name)
    }

    fn script_integration(&self, when: When) -> Result<ShellScriptShellIntegration> {
        let integration_file_name = format!(
            "{}.{}.{}",
            Regex::new(r"^\.").unwrap().replace_all(self.dotfile_name, ""),
            when,
            self.shell
        );
        Ok(ShellScriptShellIntegration {
            shell: self.shell,
            when,
            path: directories::fig_data_dir()?.join("shell").join(integration_file_name),
        })
    }

    #[allow(clippy::unused_self)]
    fn description(&self, when: When) -> String {
        match when {
            When::Pre => format!("# {PRODUCT_NAME} pre block. Keep at the top of this file."),
            When::Post => format!("# {PRODUCT_NAME} post block. Keep at the bottom of this file."),
        }
    }

    fn source_text(&self, when: When) -> Result<String> {
        let home = directories::home_dir()?;
        let integration_path = self.script_integration(when)?.path;
        let path = format!("\"${{HOME}}/{}\"", integration_path.strip_prefix(home)?.display());

        Ok(format!("[[ -f {path} ]] && builtin source {path}"))
    }

    fn source_regex(&self, when: When, constrain_position: bool) -> Result<Regex> {
        let regex = format!(
            r#"{}(?:{}\n)?{}\n{{0,2}}{}"#,
            if constrain_position && when == When::Pre {
                "^"
            } else {
                ""
            },
            regex::escape(&self.description(when)),
            regex::escape(&self.source_text(when)?),
            if constrain_position && when == When::Post {
                "$"
            } else {
                ""
            },
        );
        Ok(Regex::new(&regex)?)
    }

    /// Matches exactly the bytes install adds: a post block ending the file takes the one `\n`
    /// install put before it; a post block elsewhere takes a blank line before it, never a line end.
    fn removal_regex(&self, when: When) -> Result<regex::bytes::Regex> {
        let block = format!(
            r#"(?:{}\n)?{}\n?"#,
            regex::escape(&self.description(when)),
            regex::escape(&self.source_text(when)?),
        );
        let regex = match when {
            When::Pre => block,
            When::Post => format!(r#"(?:\n?{block}\z|(?m:^\n)?{block})"#),
        };
        Ok(regex::bytes::Regex::new(&regex)?)
    }

    fn remove_from_text(&self, text: &[u8], when: When) -> Result<Vec<u8>> {
        Ok(self.removal_regex(when)?.replace_all(text, &b""[..]).into_owned())
    }

    fn matches_text(&self, text: &str, when: When) -> Result<()> {
        let dotfile = self.dotfile_path();
        if !self.source_regex(when, false)?.is_match(text) {
            let message = format!("{} does not source {} integration", dotfile.display(), when);
            return Err(Error::NotInstalled(message.into()));
        }
        if !self.source_regex(when, true)?.is_match(text) {
            let position = match when {
                When::Pre => "first",
                When::Post => "last",
            };
            let message = format!(
                "{} does not source {} integration {}",
                dotfile.display(),
                when,
                position
            );
            return Err(Error::ImproperInstallation(message.into()));
        }
        Ok(())
    }

    fn read_dotfile_bytes(&self) -> Result<Vec<u8>> {
        let dotfile = self.dotfile_path();
        match std::fs::read(&dotfile).with_path(&dotfile) {
            Ok(contents) => Ok(contents),
            Err(Error::Io(err)) if err.kind() == ErrorKind::NotFound => Err(Error::FileDoesNotExist(dotfile.into())),
            Err(err) => Err(err),
        }
    }

    /// Lossy is enough for detection: the blocks are ASCII, so no replaced byte can be part of one.
    fn read_dotfile(&self) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.read_dotfile_bytes()?).into_owned())
    }

    /// The ignore marker is not a block, so a dotfile carrying only the marker has none.
    fn has_block(&self) -> Result<bool> {
        let contents = match self.read_dotfile() {
            Ok(contents) => contents,
            Err(Error::FileDoesNotExist(_)) => return Ok(false),
            Err(err) => return Err(err),
        };
        let filtered_contents = strip_comments(&contents);
        for (wanted, when) in [(self.pre, When::Pre), (self.post, When::Post)] {
            if !wanted {
                continue;
            }
            match self.matches_text(filtered_contents.trim(), when) {
                Ok(()) | Err(Error::ImproperInstallation(_)) => return Ok(true),
                Err(Error::NotInstalled(_)) => {},
                Err(err) => return Err(err),
            }
        }
        Ok(false)
    }

    async fn install_inner(&self) -> Result<()> {
        if self.pre {
            self.script_integration(When::Pre)?.install().await?;
        }
        if self.post {
            self.script_integration(When::Post)?.install().await?;
        }
        self.write_blocks(&fig_util::directories::utc_backup_dir()?)
    }

    /// The dotfile's bytes, empty when it does not exist.
    fn read_dotfile_or_empty(&self) -> Result<Vec<u8>> {
        match self.read_dotfile_bytes() {
            Err(Error::FileDoesNotExist(_)) => Ok(Vec::new()),
            result => result,
        }
    }

    fn without_blocks(&self, text: &[u8]) -> Result<Vec<u8>> {
        let mut contents = text.to_vec();
        if self.pre {
            contents = self.remove_from_text(&contents, When::Pre)?;
        }
        if self.post {
            contents = self.remove_from_text(&contents, When::Post)?;
        }
        Ok(contents)
    }

    /// Leaves the dotfile with one pre block first and one post block last.
    fn write_blocks(&self, backup_dir: &Path) -> Result<()> {
        let original_contents = self.read_dotfile_or_empty()?;
        let mut contents = self.without_blocks(&original_contents)?;

        if self.pre {
            let (shebang, post_shebang) = split_shebang(&contents);
            let block = format!("{}\n{}\n", self.description(When::Pre), self.source_text(When::Pre)?);
            contents = [shebang, block.as_bytes(), post_shebang].concat();
        }

        if self.post {
            let block = format!("\n{}\n{}\n", self.description(When::Post), self.source_text(When::Post)?);
            contents.extend_from_slice(block.as_bytes());
        }

        self.replace_dotfile(&original_contents, &contents, backup_dir)
    }

    fn remove_blocks(&self, backup_dir: &Path) -> Result<()> {
        let original_contents = self.read_dotfile_or_empty()?;
        let contents = self.without_blocks(&original_contents)?;
        self.replace_dotfile(&original_contents, &contents, backup_dir)
    }

    /// Unchanged content is never written; changed content is backed up first.
    fn replace_dotfile(&self, original_contents: &[u8], contents: &[u8], backup_dir: &Path) -> Result<()> {
        if contents == original_contents {
            return Ok(());
        }
        let dotfile = self.dotfile_path();
        backup_file(&dotfile, Some(backup_dir))?;
        replace_file(&dotfile, contents, FileMode::KeepOr(0o644)).with_path(&dotfile)
    }
}

#[async_trait]
impl Integration for DotfileShellIntegration {
    fn describe(&self) -> String {
        format!(
            "{}{}{} into {}",
            self.shell,
            if self.pre { " pre" } else { "" },
            if self.post { " post" } else { "" },
            self.dotfile_name,
        )
    }

    async fn install(&self) -> Result<()> {
        if self.is_installed().await.is_ok() {
            return Ok(());
        }
        self.install_inner().await?;
        Ok(())
    }

    async fn uninstall(&self) -> Result<()> {
        self.remove_blocks(&fig_util::directories::utc_backup_dir()?)?;

        if self.pre {
            self.script_integration(When::Pre)?.uninstall().await?;
        }

        if self.post {
            self.script_integration(When::Post)?.uninstall().await?;
        }

        Ok(())
    }

    async fn is_installed(&self) -> Result<()> {
        let contents = self.read_dotfile()?;
        // Check for existence of ignore flag
        if Regex::new(r"(?mi)^\s*#\s*shellcue ignore\s?.*$")
            .unwrap()
            .is_match(&contents)
        {
            return Ok(());
        }
        let filtered_contents = strip_comments(&contents);
        let filtered_contents = filtered_contents.trim();

        if self.pre {
            self.matches_text(filtered_contents, When::Pre)?;
            self.script_integration(When::Pre)?.is_installed().await?;
        }

        if self.post {
            self.matches_text(filtered_contents, When::Post)?;
            self.script_integration(When::Post)?.is_installed().await?;
        }

        Ok(())
    }
}

impl ShellIntegration for DotfileShellIntegration {
    fn get_shell(&self) -> Shell {
        self.shell
    }

    fn path(&self) -> PathBuf {
        self.dotfile_path()
    }

    fn file_name(&self) -> &str {
        self.dotfile_name
    }
}

/// Removes comments and empty lines.
fn strip_comments(contents: &str) -> String {
    Regex::new(r"(?m)^\s*(#.*)?\n")
        .unwrap()
        .replace_all(contents, "")
        .into()
}

/// Splits the line containing the shebang (if any) with the rest of the string.
/// If the shebang exists, the newline is included. Otherwise, an empty slice is returned.
fn split_shebang(contents: &[u8]) -> (&[u8], &[u8]) {
    if contents.starts_with(b"#!") {
        match contents.iter().position(|&byte| byte == b'\n') {
            Some(i) => (&contents[..i + 1], &contents[i + 1..]),
            None => (&contents[..0], contents),
        }
    } else {
        (&contents[..0], contents)
    }
}

#[cfg(test)]
mod test {
    #[cfg(target_os = "linux")]
    use std::io::Write;
    #[cfg(target_os = "linux")]
    use std::process::{
        Command,
        Stdio,
    };

    #[cfg(target_os = "linux")]
    use fig_util::build::SKIP_SHELLCHECK_TESTS;

    use super::*;

    #[cfg(target_os = "linux")]
    fn run_shellcheck(source: String) {
        if SKIP_SHELLCHECK_TESTS {
            return;
        }

        let shell_arg = "--shell=bash";
        let mut child = Command::new("shellcheck")
            .args([shell_arg, "--color=always", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        let mut stdin = child.stdin.take().unwrap();
        std::thread::spawn(move || {
            stdin.write_all(source.as_bytes()).unwrap();
        });

        let output = child.wait_with_output().unwrap();
        if !output.status.success() {
            let stdout = String::from_utf8(output.stdout).unwrap();
            let stderr = String::from_utf8(output.stderr).unwrap();

            if !stdout.is_empty() {
                println!("{stdout}");
            }

            if !stderr.is_empty() {
                eprintln!("{stderr}");
            }

            if stdout.contains("error") {
                panic!();
            }
        }
    }

    #[test]
    fn test_split_shebang() {
        let shebang = "#!/usr/bin/env sh";
        let contents = "echo hello world";
        let with_shebang = format!("{}\n{}", shebang, contents);
        let with_shebang_no_lf = format!("{}{}", shebang, contents);
        let without_shebang = contents;
        assert_eq!(
            (format!("{shebang}\n").as_bytes(), contents.as_bytes()),
            split_shebang(with_shebang.as_bytes()),
            "split with shebang and linefeed"
        );
        assert_eq!(
            (&b""[..], format!("{shebang}{contents}").as_bytes()),
            split_shebang(with_shebang_no_lf.as_bytes()),
            "split with shebang and no linefeed"
        );
        assert_eq!(
            (&b""[..], contents.as_bytes()),
            split_shebang(without_shebang.as_bytes()),
            "split with no shebang"
        );
    }

    // Only the path matters: these tests never read or write the dotfile.
    fn zshrc_integration() -> DotfileShellIntegration {
        DotfileShellIntegration {
            shell: Shell::Zsh,
            pre: true,
            post: true,
            dotfile_directory: PathBuf::from("/nonexistent"),
            dotfile_name: ".zshrc",
        }
    }

    fn block(integration: &DotfileShellIntegration, when: When) -> String {
        let source = integration.source_text(when).unwrap();
        format!("{}\n{source}\n", integration.description(when))
    }

    #[test]
    fn remove_from_text_strips_pre_block() {
        let integration = zshrc_integration();
        let text = format!("echo before\n{}echo after\n", block(&integration, When::Pre));
        let removed = integration.remove_from_text(text.as_bytes(), When::Pre).unwrap();
        assert_eq!(removed, b"echo before\necho after\n");
    }

    #[test]
    fn remove_from_text_strips_post_block() {
        let integration = zshrc_integration();
        let text = format!("echo before\n{}echo after\n", block(&integration, When::Post));
        let removed = integration.remove_from_text(text.as_bytes(), When::Post).unwrap();
        assert_eq!(removed, b"echo before\necho after\n");
    }

    #[test]
    fn matches_text_accepts_blocks_in_place() {
        let integration = zshrc_integration();
        let text = format!(
            "{}echo user\n{}",
            block(&integration, When::Pre),
            block(&integration, When::Post)
        );
        assert!(matches!(integration.matches_text(&text, When::Pre), Ok(())));
        assert!(matches!(integration.matches_text(&text, When::Post), Ok(())));
    }

    #[test]
    fn matches_text_reports_missing_block() {
        let integration = zshrc_integration();
        let text = "echo user\n";
        let pre = integration.matches_text(text, When::Pre);
        let post = integration.matches_text(text, When::Post);
        assert!(matches!(pre, Err(Error::NotInstalled(_))));
        assert!(matches!(post, Err(Error::NotInstalled(_))));
    }

    #[test]
    fn matches_text_reports_misplaced_pre_block() {
        let integration = zshrc_integration();
        let text = format!("echo user\n{}", block(&integration, When::Pre));
        let result = integration.matches_text(&text, When::Pre);
        assert!(matches!(result, Err(Error::ImproperInstallation(_))));
    }

    #[test]
    fn codewhisperer_block_is_not_recognised() {
        let integration = zshrc_integration();
        let current_source = integration.source_text(When::Pre).unwrap();
        let current_dir = format!("/{}/", fig_util::DATA_DIR_NAME);
        let old_source = current_source.replace(&current_dir, "/codewhisperer/");
        assert_ne!(old_source, current_source);
        let old_marker = "# CodeWhisperer pre block. Keep at the top of this file.";
        let text = format!("{old_marker}\n{old_source}\necho user\n");
        let result = integration.matches_text(&text, When::Pre);
        assert!(matches!(result, Err(Error::NotInstalled(_))));
        assert_eq!(integration.remove_from_text(text.as_bytes(), When::Pre).unwrap(), text.as_bytes());
    }

    struct DotfileFixture {
        _tempdir: tempfile::TempDir,
        integration: DotfileShellIntegration,
        backup_dir: PathBuf,
    }

    // Everything lives under a fresh temp dir; the script files are never touched.
    fn dotfile_fixture() -> DotfileFixture {
        use std::os::unix::fs::PermissionsExt;
        let tempdir = tempfile::tempdir().unwrap();
        let home = tempdir.path().join("home");
        std::fs::create_dir(&home).unwrap();
        std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o700)).unwrap();
        DotfileFixture {
            integration: DotfileShellIntegration {
                dotfile_directory: home,
                ..zshrc_integration()
            },
            backup_dir: tempdir.path().join("backups"),
            _tempdir: tempdir,
        }
    }

    fn write_mode(path: &Path, contents: &[u8], mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, contents).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn remove_blocks_leaves_unchanged_file_alone() {
        use std::os::unix::fs::MetadataExt;
        let fixture = dotfile_fixture();
        let path = fixture.integration.dotfile_path();
        let text = b"echo user   \n\n\n  \t\n";
        write_mode(&path, text, 0o644);
        let before = std::fs::metadata(&path).unwrap();

        fixture.integration.remove_blocks(&fixture.backup_dir).unwrap();

        let after = std::fs::metadata(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), text);
        assert_eq!(after.ino(), before.ino(), "file was not replaced");
        assert_eq!(after.mtime_nsec(), before.mtime_nsec());
        assert!(!fixture.backup_dir.exists(), "nothing changed, so no backup");
    }

    #[test]
    fn remove_blocks_changes_only_the_blocks_and_backs_up() {
        let fixture = dotfile_fixture();
        let integration = &fixture.integration;
        let path = integration.dotfile_path();
        let user = b"#!/bin/zsh\n\n  echo user  \n\n\t\n\xff\xfe raw\n\n";
        write_mode(&path, user, 0o640);
        integration.write_blocks(&fixture.backup_dir).unwrap();
        let installed = std::fs::read(&path).unwrap();
        assert_ne!(installed, user);
        assert!(installed.starts_with(b"#!/bin/zsh\n"));
        assert_eq!(std::fs::read(fixture.backup_dir.join(".zshrc")).unwrap(), user);
        std::fs::remove_dir_all(&fixture.backup_dir).unwrap();

        integration.remove_blocks(&fixture.backup_dir).unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), user, "byte-for-byte round trip");
        assert_eq!(std::fs::read(fixture.backup_dir.join(".zshrc")).unwrap(), installed);
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o640);
        }
    }

    #[test]
    fn write_blocks_is_idempotent_and_detected() {
        let fixture = dotfile_fixture();
        let integration = &fixture.integration;
        let path = integration.dotfile_path();
        integration.write_blocks(&fixture.backup_dir).unwrap();
        let once = std::fs::read(&path).unwrap();
        integration.write_blocks(&fixture.backup_dir).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), once);
        let text = String::from_utf8(once).unwrap();
        assert!(matches!(integration.matches_text(&text, When::Pre), Ok(())));
        assert!(matches!(integration.matches_text(&text, When::Post), Ok(())));
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o644);
        }

        integration.remove_blocks(&fixture.backup_dir).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"");
    }

    #[test]
    fn install_then_uninstall_is_byte_identical() {
        let cases: [&[u8]; 8] = [
            b"",
            b"x",
            b"x\n",
            b"x\n\n",
            b"x\r\ny",
            b"x\r\ny\r\n",
            b"x\r\n\r\n",
            b"#!/bin/zsh\nx",
        ];
        for (pre, post) in [(true, true), (true, false), (false, true)] {
            for user in cases {
                let fixture = dotfile_fixture();
                let integration = DotfileShellIntegration {
                    pre,
                    post,
                    ..fixture.integration.clone()
                };
                let path = integration.dotfile_path();
                write_mode(&path, user, 0o644);

                integration.write_blocks(&fixture.backup_dir).unwrap();
                let installed = std::fs::read(&path).unwrap();
                assert_ne!(installed, user, "{pre} {post} {user:?}");
                integration.write_blocks(&fixture.backup_dir).unwrap();
                assert_eq!(std::fs::read(&path).unwrap(), installed, "second install, {pre} {post} {user:?}");

                integration.remove_blocks(&fixture.backup_dir).unwrap();
                assert_eq!(std::fs::read(&path).unwrap(), user, "{pre} {post} {user:?}");
            }
        }
    }

    #[test]
    fn remove_from_text_keeps_line_end_before_inner_post_block() {
        let integration = zshrc_integration();
        let post = block(&integration, When::Post);
        for (text, expected) in [
            (format!("x\n{post}y\n"), "x\ny\n"),
            (format!("x\n\n{post}y\n"), "x\ny\n"),
            (format!("x\n{post}"), "x"),
            (format!("x\n\n{post}"), "x\n"),
        ] {
            let removed = integration.remove_from_text(text.as_bytes(), When::Post).unwrap();
            assert_eq!(removed, expected.as_bytes(), "{text:?}");
        }
    }

    #[test]
    fn write_and_remove_blocks_follow_symlinked_dotfile() {
        let fixture = dotfile_fixture();
        let integration = &fixture.integration;
        let dotfiles = fixture._tempdir.path().join("dotfiles");
        std::fs::create_dir(&dotfiles).unwrap();
        let real = dotfiles.join("zshrc");
        write_mode(&real, b"echo user\n", 0o600);
        let link = integration.dotfile_path();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        integration.write_blocks(&fixture.backup_dir).unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_link(&link).unwrap(), real);
        assert_ne!(std::fs::read(&real).unwrap(), b"echo user\n");

        integration.remove_blocks(&fixture.backup_dir).unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(&real).unwrap(), b"echo user\n");
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn non_utf8_dotfile_is_detected_and_preserved() {
        let fixture = dotfile_fixture();
        let integration = &fixture.integration;
        let path = integration.dotfile_path();
        let user = b"echo \xc3\x28 user\n";
        write_mode(&path, user, 0o644);
        assert!(!integration.has_block().unwrap());

        integration.write_blocks(&fixture.backup_dir).unwrap();
        assert!(integration.has_block().unwrap());

        integration.remove_blocks(&fixture.backup_dir).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), user);
    }

    #[tokio::test]
    async fn ignore_marker_opts_out() {
        let tempdir = tempfile::tempdir().unwrap();
        let integration = DotfileShellIntegration {
            dotfile_directory: tempdir.path().to_path_buf(),
            ..zshrc_integration()
        };
        for (text, ignored) in [
            ("# shellcue ignore\n", true),
            ("#shellcue ignore\n", true),
            ("# fig ignore\n", false),
            ("echo user\n", false),
        ] {
            std::fs::write(integration.dotfile_path(), text).unwrap();
            assert_eq!(integration.is_installed().await.is_ok(), ignored, "{text:?}");
        }
    }

    // `has_block` never reads the script files, so their content or absence cannot change these.
    #[test]
    fn has_block_reads_only_the_dotfile() {
        let tempdir = tempfile::tempdir().unwrap();
        let integration = DotfileShellIntegration {
            dotfile_directory: tempdir.path().to_path_buf(),
            ..zshrc_integration()
        };
        assert!(!integration.has_block().unwrap(), "missing dotfile");
        let pre = block(&integration, When::Pre);
        let post = block(&integration, When::Post);
        for (text, expected) in [
            (format!("{pre}echo user\n{post}"), true),
            (format!("{pre}echo user\n"), true),
            (format!("echo user\n{post}"), true),
            (format!("echo user\n{pre}"), true),
            ("echo user\n".to_string(), false),
            ("# shellcue ignore\n".to_string(), false),
            ("# shellcue ignore\necho user\n".to_string(), false),
            (format!("# shellcue ignore\n{pre}echo user\n"), true),
        ] {
            std::fs::write(integration.dotfile_path(), &text).unwrap();
            assert_eq!(integration.has_block().unwrap(), expected, "{text:?}");
        }
    }

    #[cfg(target_os = "linux")]
    fn all_dotfile_shell_integrations() -> Vec<ShellScriptShellIntegration> {
        Shell::all()
            .iter()
            .flat_map(|shell| shell.get_script_integrations().unwrap())
            .collect()
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn dotfile_shell_integrations_snapshot() {
        for integration in all_dotfile_shell_integrations() {
            let integration_name = format!(
                "{} {}",
                integration.describe(),
                integration.path.file_name().unwrap().to_str().unwrap()
            )
            .replace(' ', "_");
            insta::assert_snapshot!(integration_name, integration.get_contents());
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn dotfile_shell_integrations_shellcheck() {
        for integration in all_dotfile_shell_integrations() {
            run_shellcheck(integration.get_contents());
        }
    }
}
