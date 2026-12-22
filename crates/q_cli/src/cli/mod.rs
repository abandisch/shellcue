//! CLI functionality

mod completion;
mod debug;
pub(crate) mod diagnostics;
mod doctor;
mod hook;
mod init;
mod installation;
mod integrations;
pub mod internal;
mod settings;
mod theme;
mod uninstall;

use std::io::{
    Write as _,
    stdout,
};
use std::process::ExitCode;

use anstream::{
    eprintln,
    println,
};
use clap::{
    ArgAction,
    CommandFactory,
    Parser,
    Subcommand,
    ValueEnum,
};
use crossterm::style::Stylize;
use eyre::{
    Result,
    bail,
};
use fig_log::{
    LogArgs,
    initialize_logging,
};
use fig_util::{
    CLI_BINARY_NAME,
    PRODUCT_NAME,
    directories,
    system_info,
};
use serde::Serialize;
use tracing::{
    Level,
    debug,
};

use self::integrations::IntegrationsSubcommands;
use crate::util::desktop::{
    LaunchArgs,
    desktop_app_running,
    launch_fig_desktop,
};
use crate::util::CliContext;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    /// Outputs the results as markdown
    #[default]
    Plain,
    /// Outputs the results as JSON
    Json,
    /// Outputs the results as pretty print JSON
    JsonPretty,
}

impl OutputFormat {
    pub fn print<T, TFn, J, JFn>(&self, text_fn: TFn, json_fn: JFn)
    where
        T: std::fmt::Display,
        TFn: FnOnce() -> T,
        J: Serialize,
        JFn: FnOnce() -> J,
    {
        match self {
            OutputFormat::Plain => println!("{}", text_fn()),
            OutputFormat::Json => println!("{}", serde_json::to_string(&json_fn()).unwrap()),
            OutputFormat::JsonPretty => println!("{}", serde_json::to_string_pretty(&json_fn()).unwrap()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Processes {
    /// Desktop Process
    App,
}

/// ShellCue: terminal autocomplete
#[deny(missing_docs)]
#[derive(Debug, PartialEq, Subcommand)]
pub enum CliRootCommands {
    /// Hook commands
    #[command(subcommand, hide = true)]
    Hook(hook::HookSubcommand),
    /// Debug the app
    #[command(subcommand)]
    Debug(debug::DebugSubcommand),
    /// Customize appearance & behavior
    #[command(alias("setting"))]
    Settings(settings::SettingsArgs),
    /// Setup cli components
    #[command(alias("install"))]
    Setup(internal::InstallArgs),
    /// Uninstall ShellCue
    #[command(hide = true)]
    Uninstall {
        /// Force uninstall
        #[arg(long, short = 'y')]
        no_confirm: bool,
    },
    /// Show the installed version and where to find new releases
    #[command(alias("upgrade"))]
    Update,
    /// Run diagnostic tests
    #[command(alias("diagnostics"))]
    Diagnostic(diagnostics::DiagnosticArgs),
    /// Generate the dotfiles for the given shell
    Init(init::InitArgs),
    /// Get or set theme
    Theme(theme::ThemeArgs),
    /// Fix and diagnose common issues
    Doctor(doctor::DoctorArgs),
    /// Generate CLI completion spec
    #[command(hide = true)]
    Completion,
    /// Internal subcommands
    #[command(subcommand, hide = true)]
    Internal(internal::InternalSubcommand),
    /// Launch the desktop app
    Launch,
    /// Quit the desktop app
    Quit,
    /// Restart the desktop app
    Restart {
        /// The process to restart
        #[arg(value_enum, default_value_t = Processes::App, hide = true)]
        process: Processes,
    },
    /// Manage system integrations
    #[command(subcommand, alias("integration"))]
    Integrations(IntegrationsSubcommands),
    /// Version
    #[command(hide = true)]
    Version,
}

const HELP_TEXT: &str = color_print::cstr! {"

<magenta,em>shellcue</magenta,em> (ShellCue)

<magenta,em>Popular Subcommands</magenta,em>       <black!><em>Usage:</em> shellcue [subcommand]</black!>
╭────────────────────────────────────────────────────╮
│ <em>doctor</em>       <black!>Debug installation issues</black!>             │ 
│ <em>settings</em>     <black!>Customize appearance & behavior</black!>       │
│ <em>quit</em>         <black!>Quit the app</black!>                          │
╰────────────────────────────────────────────────────╯

<black!>To see all subcommands, use:</black!>
 <black!>❯</black!> shellcue --help-all
ㅤ
"};

const RELEASES_URL: &str = "https://github.com/abandisch/shellcue/releases";

#[derive(Debug, Parser, PartialEq, Default)]
#[command(version, about = "ShellCue: terminal autocomplete", name = CLI_BINARY_NAME, help_template = HELP_TEXT)]
pub struct Cli {
    #[command(subcommand)]
    pub subcommand: Option<CliRootCommands>,
    /// Increase logging verbosity
    #[arg(long, short = 'v', action = ArgAction::Count, global = true)]
    pub verbose: u8,
    /// Print help for all subcommands
    #[arg(long)]
    help_all: bool,
}

impl Cli {
    pub async fn execute(self) -> Result<ExitCode> {
        // The build runs this: no logger, settings or other side effects, and nothing but the spec on stdout.
        if matches!(self.subcommand, Some(CliRootCommands::Completion)) {
            return completion::execute();
        }

        // Initialize our logger and keep around the guard so logging can perform as expected.
        let _log_guard = initialize_logging(LogArgs {
            log_level: match self.verbose > 0 {
                true => Some(
                    match self.verbose {
                        1 => Level::WARN,
                        2 => Level::INFO,
                        3 => Level::DEBUG,
                        _ => Level::TRACE,
                    }
                    .to_string(),
                ),
                false => None,
            },
            log_to_stdout: fig_os_shim::Env::new().shellcue_log_stdout() || self.verbose > 0,
            log_file_path: match fig_log::get_log_level_max() >= Level::DEBUG {
                true => Some("cli.log".to_owned()),
                false => None,
            }
            .map(|name| directories::logs_dir().expect("home dir must be set").join(name)),
            delete_old_log_file: false,
        });

        debug!(command =? std::env::args().collect::<Vec<_>>(), "Command ran");

        if self.help_all {
            return self.print_help_all();
        }

        let cli_context = CliContext::new();

        match self.subcommand {
            Some(subcommand) => match subcommand {
                CliRootCommands::Setup(args) => {
                    let no_confirm = args.no_confirm;
                    let force = args.force;
                    let global = args.global;
                    installation::install_cli(args.into(), no_confirm, force, global).await
                },
                CliRootCommands::Uninstall { no_confirm } => uninstall::uninstall_command(no_confirm).await,
                CliRootCommands::Update => {
                    println!("This is {PRODUCT_NAME} {}.", env!("CARGO_PKG_VERSION"));
                    println!("{PRODUCT_NAME} does not check for, download or install updates itself.");
                    println!("To update, find a newer release at {RELEASES_URL} and run its install command.");
                    Ok(ExitCode::SUCCESS)
                },
                CliRootCommands::Diagnostic(args) => args.execute().await,
                CliRootCommands::Init(args) => args.execute().await,
                CliRootCommands::Doctor(args) => args.execute().await,
                CliRootCommands::Hook(hook_subcommand) => hook_subcommand.execute().await,
                CliRootCommands::Theme(theme_args) => theme_args.execute().await,
                CliRootCommands::Settings(settings_args) => settings_args.execute(&cli_context).await,
                CliRootCommands::Debug(debug_subcommand) => debug_subcommand.execute().await,
                CliRootCommands::Completion => completion::execute(),
                CliRootCommands::Internal(internal_subcommand) => internal_subcommand.execute().await,
                CliRootCommands::Launch => launch_app(),
                CliRootCommands::Quit => crate::util::quit_fig(true).await,
                CliRootCommands::Restart { .. } => {
                    crate::util::restart_fig().await?;
                    Ok(ExitCode::SUCCESS)
                },
                CliRootCommands::Integrations(subcommand) => subcommand.execute().await,
                CliRootCommands::Version => Self::print_version(),
            },
            // Root command
            None => {
                Cli::command().print_help()?;
                Ok(ExitCode::SUCCESS)
            },
        }
    }

    #[allow(clippy::unused_self)]
    fn print_help_all(&self) -> Result<ExitCode> {
        let mut cmd = Self::command().help_template("{all-args}");
        eprintln!();
        eprintln!(
            "{}\n    {CLI_BINARY_NAME} [OPTIONS] [SUBCOMMAND]\n",
            "USAGE:".bold().underlined(),
        );
        cmd.print_long_help()?;
        Ok(ExitCode::SUCCESS)
    }

    fn print_version() -> Result<ExitCode> {
        let _ = writeln!(stdout(), "{}", Self::command().render_version());
        Ok(ExitCode::SUCCESS)
    }
}

fn launch_app() -> Result<ExitCode> {
    if system_info::is_remote() {
        bail!("Launching the app is not supported over SSH");
    }

    if desktop_app_running() {
        println!("{PRODUCT_NAME} is already running");
        return Ok(ExitCode::SUCCESS);
    }

    launch_fig_desktop(LaunchArgs {
        wait_for_socket: true,
        verbose: true,
    })?;

    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn debug_assert() {
        Cli::command().debug_assert();
    }

    macro_rules! assert_parse {
        (
            [ $($args:expr),+ ],
            $subcommand:expr
        ) => {
            assert_eq!(
                Cli::parse_from([CLI_BINARY_NAME, $($args),*]),
                Cli {
                    subcommand: Some($subcommand),
                    ..Default::default()
                }
            );
        };
    }

    /// Test flag parsing for the top level [Cli]
    #[test]
    fn test_flags() {
        assert_eq!(Cli::parse_from([CLI_BINARY_NAME, "-v"]), Cli {
            subcommand: None,
            verbose: 1,
            help_all: false,
        });

        assert_eq!(Cli::parse_from([CLI_BINARY_NAME, "-vvv"]), Cli {
            subcommand: None,
            verbose: 3,
            help_all: false,
        });

        assert_eq!(Cli::parse_from([CLI_BINARY_NAME, "--help-all"]), Cli {
            subcommand: None,
            verbose: 0,
            help_all: true,
        });
    }

    /// This test validates that the restart command maintains the same CLI facing definition
    ///
    /// If this changes, you must also change how it is called from within fig_install
    /// and (possibly) other locations as well
    #[test]
    fn test_restart() {
        assert_parse!(["restart", "app"], CliRootCommands::Restart {
            process: Processes::App
        });
    }

    /// This test validates that the internal input method installation command maintains the same
    /// CLI facing definition
    ///
    /// If this changes, you must also change how it is called from within
    /// fig_integrations::input_method
    #[cfg(target_os = "macos")]
    #[test]
    fn test_input_method_installation() {
        use internal::InternalSubcommand;
        assert_parse!(
            [
                "_",
                "attempt-to-finish-input-method-installation",
                "/path/to/bundle.app"
            ],
            CliRootCommands::Internal(InternalSubcommand::AttemptToFinishInputMethodInstallation {
                bundle_path: Some(std::path::PathBuf::from("/path/to/bundle.app"))
            })
        );
    }

    #[test]
    fn test_removed_ai_commands() {
        let removed: &[&[&str]] = &[
            &[CLI_BINARY_NAME, "chat"],
            &[CLI_BINARY_NAME, "translate"],
            &[CLI_BINARY_NAME, "inline", "status"],
            &[CLI_BINARY_NAME, "mcp"],
            &[CLI_BINARY_NAME, "agent"],
            &[CLI_BINARY_NAME, "_", "inline-shell-completion", "--buffer", "x"],
        ];
        for args in removed {
            assert!(Cli::try_parse_from(*args).is_err(), "{args:?} should not parse");
        }

        assert_eq!(Cli::try_parse_from([CLI_BINARY_NAME]).unwrap().subcommand, None);
    }

    #[test]
    fn test_removed_telemetry_command() {
        assert!(Cli::try_parse_from([CLI_BINARY_NAME, "telemetry", "status"]).is_err());
    }

    #[test]
    fn test_removed_auth_commands() {
        let removed: &[&[&str]] = &[
            &[CLI_BINARY_NAME, "login"],
            &[CLI_BINARY_NAME, "logout"],
            &[CLI_BINARY_NAME, "whoami"],
            &[CLI_BINARY_NAME, "profile"],
            &[CLI_BINARY_NAME, "user", "whoami"],
            &[CLI_BINARY_NAME, "debug", "refresh-auth-token"],
        ];
        for args in removed {
            assert!(Cli::try_parse_from(*args).is_err(), "{args:?} should not parse");
        }
    }

    #[test]
    fn removed_dashboard_and_devtools_commands_are_rejected() {
        assert!(Cli::try_parse_from([CLI_BINARY_NAME, "dashboard"]).is_err());
        assert!(Cli::try_parse_from([CLI_BINARY_NAME, "debug", "devtools", "dashboard"]).is_err());
        assert!(Cli::try_parse_from([CLI_BINARY_NAME, "debug", "devtools", "autocomplete"]).is_err());
    }

    #[test]
    fn removed_ssh_mux_and_ide_commands_are_rejected() {
        let removed: &[&[&str]] = &[
            &[CLI_BINARY_NAME, "_", "multiplexer", "--websocket"],
            &[CLI_BINARY_NAME, "_", "mux"],
            &[CLI_BINARY_NAME, "_", "generate-ssh"],
            &[CLI_BINARY_NAME, "_", "ssh-local-command", "host", "uuid"],
            &[CLI_BINARY_NAME, "_", "prompt-ssh", "host"],
            &[CLI_BINARY_NAME, "_", "uninstall", "--ssh"],
            &[CLI_BINARY_NAME, "integrations", "install", "ssh"],
            &[CLI_BINARY_NAME, "integrations", "install", "vscode"],
            &[CLI_BINARY_NAME, "integrations", "install", "intellij-plugin"],
            &[CLI_BINARY_NAME, "hook", "ssh", "1", "tty", "control-path", "host"],
            &[CLI_BINARY_NAME, "debug", "list-intellij-variants"],
        ];
        for args in removed {
            assert!(Cli::try_parse_from(*args).is_err(), "{args:?} should not parse");
        }
        assert!(Cli::try_parse_from([CLI_BINARY_NAME, "integrations", "install", "dotfiles"]).is_ok());
    }

    #[test]
    fn removed_tmp_and_ipc_commands_are_rejected() {
        let removed: &[&[&str]] = &[
            &[CLI_BINARY_NAME, "debug", "sample"],
            &[CLI_BINARY_NAME, "_", "callback", "handler"],
            &[CLI_BINARY_NAME, "_", "callback", "handler", "/tmp/file", "0"],
            &[CLI_BINARY_NAME, "_", "ipc", "--app", "--json", "{}"],
            &[CLI_BINARY_NAME, "_", "ipc", "--figterm", "id", "--json", "{}", "--recv"],
        ];
        for args in removed {
            assert!(Cli::try_parse_from(*args).is_err(), "{args:?} should not parse");
        }
        assert!(Cli::try_parse_from([CLI_BINARY_NAME, "debug", "prompt-accessibility"]).is_ok());
    }

    #[test]
    fn removed_shells_are_rejected() {
        let removed: &[&[&str]] = &[
            &[CLI_BINARY_NAME, "init", "bash", "pre"],
            &[CLI_BINARY_NAME, "init", "fish", "pre"],
            &[CLI_BINARY_NAME, "init", "nu", "pre"],
            &[CLI_BINARY_NAME, "completion", "bash"],
            &[CLI_BINARY_NAME, "completion", "fish"],
        ];
        for args in removed {
            assert!(Cli::try_parse_from(*args).is_err(), "{args:?} should not parse");
        }
        assert!(Cli::try_parse_from([CLI_BINARY_NAME, "init", "zsh", "pre"]).is_ok());
        assert_parse!(["completion"], CliRootCommands::Completion);
        assert!(Cli::try_parse_from([CLI_BINARY_NAME, "completion", "zsh"]).is_err());
        assert!(Cli::try_parse_from([CLI_BINARY_NAME, "completion", "fig"]).is_err());
    }

    #[test]
    fn stream_from_socket_is_rejected() {
        assert!(Cli::try_parse_from([CLI_BINARY_NAME, "_", "stream-from-socket"]).is_err());
        assert!(Cli::try_parse_from([CLI_BINARY_NAME, "_", "sockets-dir"]).is_ok());
    }

    #[test]
    fn test_setup() {
        let setup = |dotfiles, input_method, no_confirm| {
            CliRootCommands::Setup(internal::InstallArgs {
                dotfiles,
                input_method,
                no_confirm,
                force: false,
                global: false,
            })
        };
        assert_parse!(["setup"], setup(false, false, false));
        assert_parse!(["setup", "--no-confirm"], setup(false, false, true));
        assert_parse!(["setup", "--dotfiles"], setup(true, false, false));
        assert_parse!(["setup", "--input-method"], setup(false, true, false));
        assert_parse!(["install"], setup(false, false, false));
    }

    #[test]
    fn test_doctor() {
        assert_parse!(
            ["doctor"],
            CliRootCommands::Doctor(doctor::DoctorArgs {
                all: false,
                strict: false,
            })
        );
        assert_parse!(
            ["doctor", "--all"],
            CliRootCommands::Doctor(doctor::DoctorArgs {
                all: true,
                strict: false,
            })
        );
        assert_parse!(
            ["doctor", "--strict"],
            CliRootCommands::Doctor(doctor::DoctorArgs {
                all: false,
                strict: true,
            })
        );
        assert_parse!(
            ["doctor", "-a", "-s"],
            CliRootCommands::Doctor(doctor::DoctorArgs {
                all: true,
                strict: true,
            })
        );
    }
}
