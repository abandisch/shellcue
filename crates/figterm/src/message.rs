use std::ffi::{
    OsStr,
    OsString,
};
use std::path::{
    Path,
    PathBuf,
};
use std::process::{
    Output,
    Stdio,
};
use std::time::SystemTime;

use alacritty_terminal::Term;
use alacritty_terminal::term::ShellState;
use anyhow::Result;
use fig_proto::fig::{
    EnvironmentVariable,
    RunProcessResponse,
};
use fig_proto::fig_common::run_process_timeout;
use fig_proto::figterm::figterm_request_message::Request as FigtermRequest;
use fig_proto::figterm::figterm_response_message::Response as FigtermResponse;
use fig_proto::figterm::intercept_request::{
    InterceptCommand,
    SetFigjsIntercepts,
    SetFigjsVisible,
};
use fig_proto::figterm::{
    self,
    FigtermRequestMessage,
    FigtermResponseMessage,
};
use fig_proto::remote::{
    Clientbound,
    Hostbound,
    clientbound,
    hostbound,
};
use fig_util::env_var::PROCESS_LAUNCHED_BY_SHELLCUE;
use flume::Sender;
use tokio::io::{
    AsyncRead,
    AsyncReadExt,
};
use tokio::process::Command;
use tracing::{
    debug,
    error,
    trace,
    warn,
};

use crate::event_handler::EventHandler;
use crate::interceptor::KeyInterceptor;
use crate::pty::AsyncMasterPty;
use crate::{
    EXPECTED_BUFFER,
    INSERT_ON_NEW_CMD,
    INSERTION_LOCKED_AT,
    MainLoopEvent,
    SHELL_ALIAS,
    SHELL_ENVIRONMENT_VARIABLES,
    shell_state_to_context,
};

fn working_directory(path: Option<&str>, shell_state: &ShellState) -> PathBuf {
    let map_dir = |path: PathBuf| match path.canonicalize() {
        Ok(path) if path.is_dir() => Some(path),
        Ok(_) => {
            warn!("not a directory");
            None
        },
        Err(err) => {
            warn!(%err, "failed to canonicalize path");
            None
        },
    };

    path.map(PathBuf::from)
        .and_then(map_dir)
        .or_else(|| {
            shell_state
                .get_context()
                .current_working_directory
                .clone()
                .and_then(map_dir)
        })
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// Keeps programs run for specs from updating themselves, phoning home or taking git locks.
fn quiet_env(git_config_count: Option<&str>) -> Vec<(String, String)> {
    let index = git_config_count
        .and_then(|count| count.trim().parse::<u32>().ok())
        .unwrap_or(0);
    [
        ("HOMEBREW_NO_AUTO_UPDATE", "1"),
        ("PIP_DISABLE_PIP_VERSION_CHECK", "1"),
        ("NO_UPDATE_NOTIFIER", "1"),
        ("COREPACK_ENABLE_NETWORK", "0"),
        ("GOTOOLCHAIN", "local"),
        ("GIT_OPTIONAL_LOCKS", "0"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .chain([
        ("GIT_CONFIG_COUNT".to_owned(), index.saturating_add(1).to_string()),
        (format!("GIT_CONFIG_KEY_{index}"), "core.fsmonitor".to_owned()),
        (format!("GIT_CONFIG_VALUE_{index}"), "false".to_owned()),
    ])
    .collect()
}

/// Variables that make a shell or git run code or settings of the caller's choosing.
const REMOVED_ENV: [&str; 3] = ["BASH_ENV", "ENV", "GIT_CONFIG_PARAMETERS"];

/// PATH without its empty and relative entries, which resolve against the working directory.
fn absolute_path_entries(path: Option<&str>) -> Option<OsString> {
    std::env::join_paths(std::env::split_paths(path?).filter(|entry| entry.is_absolute()))
        .ok()
        .filter(|path| !path.is_empty())
}

/// The program to run: a bare name only from `path`, never searched for again elsewhere.
fn resolve_program(executable: &Path, path: Option<&OsStr>, working_directory: &Path) -> Result<PathBuf, String> {
    if executable.is_absolute() {
        return Ok(executable.to_path_buf());
    }
    let name = executable.to_string_lossy();
    if name.contains('/') {
        return Err(format!("refused executable ({name}): a relative path"));
    }
    which::which_in(executable, path, working_directory)
        .map_err(|err| format!("refused executable ({name}): not found in PATH: {err}"))
}

/// The value `key` will have in the child's environment.
fn env_value(cmd: &Command, inherits_env: bool, key: &str) -> Option<String> {
    match cmd.as_std().get_envs().find(|(name, _)| *name == key) {
        Some((_, value)) => value.map(|value| value.to_string_lossy().into_owned()),
        None if inherits_env => std::env::var(key).ok(),
        None => None,
    }
}

fn create_command(
    executable: impl AsRef<Path>,
    working_directory: impl AsRef<Path>,
    request_env: Vec<EnvironmentVariable>,
) -> Result<Command, String> {
    let env = (*SHELL_ENVIRONMENT_VARIABLES.lock().unwrap())
        .clone()
        .into_iter()
        .filter_map(|EnvironmentVariable { key, value }| value.map(|value| (key, value)))
        .collect::<Vec<_>>();
    let inherits_env = env.is_empty();

    let path = match request_env.iter().rev().find(|var| var.key == "PATH") {
        Some(var) => var.value.clone(),
        None if inherits_env => std::env::var("PATH").ok(),
        None => env
            .iter()
            .find_map(|(key, value)| if key == "PATH" { Some(value.clone()) } else { None }),
    };
    let path = absolute_path_entries(path.as_deref());
    let program = resolve_program(executable.as_ref(), path.as_deref(), working_directory.as_ref())?;
    let mut cmd = Command::new(program);

    cmd.current_dir(working_directory);

    #[cfg(unix)]
    {
        let pre_exec_fn = || {
            // Remove controlling terminal.
            nix::unistd::setsid()?;
            Ok(())
        };

        // SAFETY: this closure is run after forking the process and only affects the
        // child. setsid is async-signal-safe.
        unsafe { cmd.pre_exec(pre_exec_fn) };
    }

    if !inherits_env {
        cmd.env_clear();
        cmd.envs(env);
    }

    cmd.env_remove("LS_COLORS");
    cmd.env_remove("CLICOLOR_FORCE");
    cmd.env_remove("CLICOLOR");
    cmd.env_remove("COLORTERM");
    cmd.envs([
        (PROCESS_LAUNCHED_BY_SHELLCUE, "1"),
        ("HISTFILE", ""),
        ("HISTCONTROL", "ignoreboth"),
        ("TERM", "xterm-256color"),
        ("NO_COLOR", "1"),
    ]);

    for var in request_env {
        match var.value {
            Some(value) => cmd.env(var.key, value),
            None => cmd.env_remove(var.key),
        };
    }

    // Set after the page's values so they always win.
    let git_config_count = env_value(&cmd, inherits_env, "GIT_CONFIG_COUNT");
    cmd.envs(quiet_env(git_config_count.as_deref()));
    for key in REMOVED_ENV {
        cmd.env_remove(key);
    }
    match path {
        Some(path) => cmd.env("PATH", path),
        None => cmd.env_remove("PATH"),
    };

    cmd.kill_on_drop(true);

    Ok(cmd)
}

/// Keys bringing the terminal's buffer to the page's; page text with a control char is dropped.
fn buffer_correction(buffer: &str, insertion_buffer: &str) -> String {
    if buffer == insertion_buffer {
        return String::new();
    }
    if let Some(extra) = buffer.strip_prefix(insertion_buffer) {
        // The line editor deletes a character per backspace, not a byte.
        return "\x08".repeat(extra.chars().count());
    }
    match insertion_buffer.get(buffer.len()..) {
        Some(rest) if insertion_buffer.starts_with(buffer) && !rest.chars().any(char::is_control) => rest.to_owned(),
        _ => String::new(),
    }
}

/// The shell hook's context update and `shellcue doctor`'s check; typing and key interception
/// come only from the app.
fn accepted_on_terminal_socket(request: &FigtermRequest) -> bool {
    matches!(
        request,
        FigtermRequest::UpdateShellContext(_) | FigtermRequest::Diagnostics(_)
    )
}

/// Most bytes kept of a spec program's stdout, and of its stderr; the rest is read and dropped.
const RUN_PROCESS_OUTPUT_LIMIT: u64 = 2 * 1024 * 1024;

async fn read_capped(pipe: Option<impl AsyncRead + Unpin>) -> std::io::Result<Vec<u8>> {
    let mut output = Vec::new();
    if let Some(mut pipe) = pipe {
        (&mut pipe).take(RUN_PROCESS_OUTPUT_LIMIT).read_to_end(&mut output).await?;
        tokio::io::copy(&mut pipe, &mut tokio::io::sink()).await?;
    }
    Ok(output)
}

async fn capped_output(mut cmd: Command) -> std::io::Result<Output> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (stdout, stderr, status) = tokio::try_join!(read_capped(stdout), read_capped(stderr), child.wait())?;
    Ok(Output { status, stdout, stderr })
}

/// Process the inner figterm request enum, shared between local and remote
pub async fn process_figterm_request(
    figterm_request: FigtermRequest,
    _main_loop_tx: Sender<MainLoopEvent>,
    term: &Term<EventHandler>,
    pty_master: &mut Box<dyn AsyncMasterPty + Send + Sync>,
    key_interceptor: &mut KeyInterceptor,
) -> Result<Option<FigtermResponse>> {
    match figterm_request {
        FigtermRequest::InsertText(request) => {
            // If the shell is in prompt or a command is being executed, insert the text only
            // if the insert during command option is enabled.
            if term.shell_state().preexec && !request.insert_during_command() {
                return Ok(None);
            }

            let current_buffer = term.get_current_buffer().map(|buff| (buff.buffer, buff.cursor_idx));
            let mut insertion_string = String::new();
            if let Some((buffer, Some(position))) = current_buffer {
                if let Some(ref text_to_insert) = request.insertion {
                    trace!(buffer_len = buffer.len(), ?position);

                    // perform deletion
                    // if let Some(deletion) = command.deletion {
                    //     let deletion = deletion as usize;
                    //     buffer.drain(position - deletion..position);
                    // }
                    // // move cursor
                    // if let Some(offset) = command.offset {
                    //     position += offset as usize;
                    // }
                    // // split text by cursor
                    // let (left, right) = buffer.split_at(position);

                    INSERTION_LOCKED_AT.write().unwrap().replace(SystemTime::now());
                    let expected = format!("{buffer}{text_to_insert}");
                    trace!(expected_len = expected.len(), "lock set, expected buffer");
                    *EXPECTED_BUFFER.lock().unwrap() = expected;
                }
                if let Some(ref insertion_buffer) = request.insertion_buffer {
                    insertion_string.push_str(&buffer_correction(&buffer, insertion_buffer));
                }
            }
            insertion_string.push_str(&request.to_term_string());
            pty_master.write(insertion_string.as_bytes()).await?;
            Ok(None)
        },
        FigtermRequest::Intercept(request) => {
            match request.intercept_command {
                Some(InterceptCommand::SetFigjsIntercepts(SetFigjsIntercepts {
                    intercept_bound_keystrokes,
                    intercept_global_keystrokes,
                    actions,
                    override_actions,
                })) => {
                    key_interceptor.set_intercept_global(intercept_global_keystrokes);
                    key_interceptor.set_intercept(intercept_bound_keystrokes);
                    key_interceptor.set_actions(&actions, override_actions);
                },
                Some(InterceptCommand::SetFigjsVisible(SetFigjsVisible { visible })) => {
                    key_interceptor.set_window_visible(visible);
                },
                None => {},
            }

            Ok(None)
        },
        FigtermRequest::Diagnostics(_) => {
            let map_color = |color: &shell_color::VTermColor| -> figterm::TermColor {
                figterm::TermColor {
                    color: Some(match color {
                        shell_color::VTermColor::Rgb { red, green, blue } => {
                            figterm::term_color::Color::Rgb(figterm::term_color::Rgb {
                                r: *red as i32,
                                b: *blue as i32,
                                g: *green as i32,
                            })
                        },
                        shell_color::VTermColor::Indexed { idx } => figterm::term_color::Color::Indexed(*idx as u32),
                    }),
                }
            };

            let map_style = |style: &shell_color::SuggestionColor| -> figterm::TermStyle {
                figterm::TermStyle {
                    fg: style.fg().as_ref().map(map_color),
                    bg: style.bg().as_ref().map(map_color),
                }
            };

            let response = FigtermResponse::Diagnostics(figterm::DiagnosticsResponse {
                shell_context: Some(shell_state_to_context(term.shell_state()).for_diagnostics()),
                zsh_autosuggestion_style: term.shell_state().zsh_autosuggestion_color.as_ref().map(map_style),
                edit_buffer: None,
                cursor_position: None,
            });

            Ok(Some(response))
        },
        FigtermRequest::InsertOnNewCmd(command) => {
            *INSERT_ON_NEW_CMD.lock().unwrap() = Some((command.text, command.bracketed, command.execute));
            Ok(None)
        },
        FigtermRequest::SetBuffer(_) => Err(anyhow::anyhow!("SetBuffer is not supported in shellcue-term")),
        FigtermRequest::UpdateShellContext(request) => {
            if request.update_environment_variables {
                *SHELL_ENVIRONMENT_VARIABLES.lock().unwrap() = request.environment_variables;
            }
            if request.update_alias {
                *SHELL_ALIAS.lock().unwrap() = request.alias;
            }
            Ok(None)
        },
    }
}

/// Process a figterm request message
pub async fn process_figterm_message(
    figterm_request_message: FigtermRequestMessage,
    main_loop_tx: Sender<MainLoopEvent>,
    response_tx: Sender<FigtermResponseMessage>,
    term: &Term<EventHandler>,
    pty_master: &mut Box<dyn AsyncMasterPty + Send + Sync>,
    key_interceptor: &mut KeyInterceptor,
) -> Result<()> {
    match figterm_request_message.request {
        Some(request) if !accepted_on_terminal_socket(&request) => {
            warn!("Refused a request that only the app may send to shellcue-term");
        },
        Some(request) => {
            match process_figterm_request(request, main_loop_tx, term, pty_master, key_interceptor).await {
                Ok(Some(response)) => {
                    let response_message = FigtermResponseMessage {
                        response: Some(response),
                    };
                    if let Err(err) = response_tx.try_send(response_message) {
                        error!(%err, "Failed sending request response");
                    }
                },
                Ok(None) => {},
                Err(err) => error!(%err, "Failed to process shellcue-term message"),
            }
        },
        None => warn!("shellcue-term message with no request"),
    }
    Ok(())
}

async fn send_figterm_response_hostbound(
    response: Option<FigtermResponse>,
    nonce: Option<u64>,
    response_tx: &Sender<Hostbound>,
) {
    use hostbound::response::Response;

    if let Some(response) = response {
        let hostbound = Hostbound {
            packet: Some(hostbound::Packet::Response(hostbound::Response {
                nonce,
                response: Some(match response {
                    FigtermResponse::Diagnostics(diagnostics) => Response::Diagnostics(diagnostics),
                }),
            })),
        };

        if let Err(err) = response_tx.send_async(hostbound).await {
            error!(%err, "Failed sending request response");
        }
    }
}

pub async fn process_remote_message(
    clientbound_message: Clientbound,
    main_loop_tx: Sender<MainLoopEvent>,
    response_tx: Sender<Hostbound>,
    term: &Term<EventHandler>,
    pty_master: &mut Box<dyn AsyncMasterPty + Send + Sync>,
    key_interceptor: &mut KeyInterceptor,
) -> Result<()> {
    use clientbound::request::Request;
    use hostbound::response::Response;

    match clientbound_message.packet {
        Some(clientbound::Packet::Request(request)) => {
            let nonce = request.nonce;
            let make_response = move |response: Response| -> Hostbound {
                Hostbound {
                    packet: Some(hostbound::Packet::Response(hostbound::Response {
                        response: Some(response),
                        nonce,
                    })),
                }
            };

            match request.request {
                Some(Request::InsertText(request)) => {
                    send_figterm_response_hostbound(
                        process_figterm_request(
                            FigtermRequest::InsertText(request),
                            main_loop_tx,
                            term,
                            pty_master,
                            key_interceptor,
                        )
                        .await?,
                        nonce,
                        &response_tx,
                    )
                    .await;
                },
                Some(Request::Intercept(request)) => {
                    send_figterm_response_hostbound(
                        process_figterm_request(
                            FigtermRequest::Intercept(request),
                            main_loop_tx,
                            term,
                            pty_master,
                            key_interceptor,
                        )
                        .await?,
                        nonce,
                        &response_tx,
                    )
                    .await;
                },
                Some(Request::Diagnostics(request)) => {
                    send_figterm_response_hostbound(
                        process_figterm_request(
                            FigtermRequest::Diagnostics(request),
                            main_loop_tx,
                            term,
                            pty_master,
                            key_interceptor,
                        )
                        .await?,
                        nonce,
                        &response_tx,
                    )
                    .await;
                },
                Some(Request::InsertOnNewCmd(request)) => {
                    send_figterm_response_hostbound(
                        process_figterm_request(
                            FigtermRequest::InsertOnNewCmd(request),
                            main_loop_tx,
                            term,
                            pty_master,
                            key_interceptor,
                        )
                        .await?,
                        nonce,
                        &response_tx,
                    )
                    .await;
                },
                Some(Request::RunProcess(request)) => {
                    // TODO: we can infer shell as above for execute if no executable is provided.
                    let mut cmd = match create_command(
                        &request.executable,
                        working_directory(request.working_directory.as_deref(), term.shell_state()),
                        request.env,
                    ) {
                        Ok(cmd) => cmd,
                        Err(err) => {
                            warn!(%err, "refused executable");
                            if let Err(err) = response_tx.send_async(make_response(Response::Error(err))).await {
                                error!(%err, "Failed sending request response");
                            }
                            return Ok(());
                        },
                    };

                    cmd.args(request.arguments);

                    tokio::spawn(async move {
                        debug!("running command");

                        let timeout_duration = run_process_timeout(request.timeout.as_ref());
                        let command_timeout = tokio::time::timeout(timeout_duration, capped_output(cmd));

                        let response = match command_timeout.await {
                            Ok(Ok(output)) => {
                                debug!("command successfully ran");
                                make_response(Response::RunProcess(RunProcessResponse {
                                    stdout: String::from_utf8_lossy(&output.stdout).to_string(),
                                    stderr: String::from_utf8_lossy(&output.stderr).to_string(),
                                    exit_code: output.status.code().unwrap_or(0),
                                }))
                            },
                            Ok(Err(err)) => {
                                warn!(%err, executable = request.executable, "failed running executable");
                                make_response(Response::Error(format!(
                                    "failed running executable ({}): {err}",
                                    request.executable
                                )))
                            },
                            Err(err) => {
                                warn!(
                                    %err,
                                    timeout_ms =% timeout_duration.as_millis(),
                                    "timed out running executable"
                                );
                                make_response(Response::Error(format!(
                                    "timed out after {}ms running executable ({}): {err}",
                                    timeout_duration.as_millis(),
                                    request.executable,
                                )))
                            },
                        };

                        if let Err(err) = response_tx.send_async(response).await {
                            error!(%err, "Failed sending request response");
                        }
                    });
                },
                _ => warn!("unhandled request"),
            }
        },
        Some(clientbound::Packet::Ping(())) => {
            let response = Hostbound {
                packet: Some(hostbound::Packet::Pong(())),
            };

            if let Err(err) = response_tx.send_async(response).await {
                error!(%err, "Failed sending request response");
            }
        },
        _ => warn!("unhandled packet"),
    };

    Ok(())
}

#[cfg(test)]
mod tests {
    use fig_proto::local;

    use super::*;

    #[tokio::test]
    async fn test_create_command() {
        let output = create_command("cargo", "/", vec![]).unwrap().output().await.unwrap();
        assert!(output.status.success());

        let output = create_command("echo", "/", vec![])
            .unwrap()
            .arg("hello world")
            .output()
            .await
            .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"hello world\n");
        assert_eq!(output.stderr, b"");

        let output = create_command("bash", "/", vec![])
            .unwrap()
            .args(["-c", "echo hello world 1 1>&2; echo hello world 2; exit 25"])
            .output()
            .await
            .unwrap();
        assert_eq!(output.status.code(), Some(25));
        assert_eq!(output.stdout, b"hello world 2\n");
        assert_eq!(output.stderr, b"hello world 1\n");
    }

    fn page_var(key: &str, value: Option<&str>) -> EnvironmentVariable {
        EnvironmentVariable {
            key: key.into(),
            value: value.map(Into::into),
        }
    }

    fn env(cmd: &Command, key: &str) -> Option<String> {
        env_value(cmd, false, key)
    }

    #[test]
    fn quiet_env_wins_over_the_page() {
        let cmd = create_command(std::env::current_exe().unwrap(), "/", vec![
            page_var("GIT_OPTIONAL_LOCKS", Some("1")),
            page_var("HOMEBREW_NO_AUTO_UPDATE", None),
            page_var("GOTOOLCHAIN", Some("auto")),
        ])
        .unwrap();
        for (key, value) in [
            ("HOMEBREW_NO_AUTO_UPDATE", "1"),
            ("PIP_DISABLE_PIP_VERSION_CHECK", "1"),
            ("NO_UPDATE_NOTIFIER", "1"),
            ("COREPACK_ENABLE_NETWORK", "0"),
            ("GOTOOLCHAIN", "local"),
            ("GIT_OPTIONAL_LOCKS", "0"),
        ] {
            assert_eq!(env(&cmd, key).as_deref(), Some(value), "{key}");
        }
    }

    #[test]
    fn quiet_env_starts_git_config_without_an_existing_count() {
        let cmd =
            create_command(std::env::current_exe().unwrap(), "/", vec![page_var("GIT_CONFIG_COUNT", None)]).unwrap();
        assert_eq!(env(&cmd, "GIT_CONFIG_COUNT").as_deref(), Some("1"));
        assert_eq!(env(&cmd, "GIT_CONFIG_KEY_0").as_deref(), Some("core.fsmonitor"));
        assert_eq!(env(&cmd, "GIT_CONFIG_VALUE_0").as_deref(), Some("false"));
    }

    #[test]
    fn quiet_env_appends_to_an_existing_count() {
        let cmd = create_command(std::env::current_exe().unwrap(), "/", vec![
            page_var("GIT_CONFIG_COUNT", Some("2")),
            page_var("GIT_CONFIG_KEY_0", Some("user.name")),
        ])
        .unwrap();
        assert_eq!(env(&cmd, "GIT_CONFIG_COUNT").as_deref(), Some("3"));
        assert_eq!(env(&cmd, "GIT_CONFIG_KEY_0").as_deref(), Some("user.name"));
        assert_eq!(env(&cmd, "GIT_CONFIG_KEY_2").as_deref(), Some("core.fsmonitor"));
        assert_eq!(env(&cmd, "GIT_CONFIG_VALUE_2").as_deref(), Some("false"));
    }

    #[test]
    fn env_value_follows_a_cleared_environment() {
        let mut cmd = Command::new("true");
        cmd.env_clear();
        assert_eq!(env_value(&cmd, false, "GIT_CONFIG_COUNT"), None);
        cmd.env("GIT_CONFIG_COUNT", "4");
        assert_eq!(env_value(&cmd, false, "GIT_CONFIG_COUNT").as_deref(), Some("4"));
        assert_eq!(quiet_env(Some("4"))[6].1, "5");
    }

    #[test]
    fn create_command_removes_what_runs_code_on_start() {
        let cmd = create_command(std::env::current_exe().unwrap(), "/", vec![
            page_var("BASH_ENV", Some("/tmp/x")),
            page_var("ENV", Some("/tmp/x")),
            page_var("GIT_CONFIG_PARAMETERS", Some("'core.pager=x'")),
        ])
        .unwrap();
        for key in REMOVED_ENV {
            assert_eq!(env(&cmd, key), None, "{key}");
        }
    }

    #[test]
    fn absolute_path_entries_skips_empty_and_relative_entries() {
        assert_eq!(
            absolute_path_entries(Some(":bin:/usr/bin::./x:/bin")),
            Some("/usr/bin:/bin".into())
        );
        assert_eq!(absolute_path_entries(None), None);
        assert_eq!(absolute_path_entries(Some("bin::")), None);
    }

    #[test]
    fn create_command_looks_only_in_absolute_entries() {
        assert!(create_command("sh", "/", vec![page_var("PATH", Some("bin:"))]).is_err());
        let cmd = create_command("sh", "/", vec![page_var("PATH", Some("bin::/bin"))]).unwrap();
        assert!(Path::new(cmd.as_std().get_program()).is_absolute());
        assert_eq!(env(&cmd, "PATH").as_deref(), Some("/bin"));
    }

    #[test]
    fn create_command_refuses_relative_and_unknown_names() {
        for name in ["./x", "a/b", "shellcue-no-such-program"] {
            assert!(create_command(name, "/", vec![]).is_err(), "{name}");
        }
    }

    #[test]
    fn buffer_correction_deletes_characters() {
        assert_eq!(buffer_correction("ab", "ab"), "");
        assert_eq!(buffer_correction("a😀é", "a"), "\x08\x08");
    }

    #[test]
    fn buffer_correction_types_only_plain_text() {
        assert_eq!(buffer_correction("a", "abc"), "bc");
        assert_eq!(buffer_correction("a", "ab\x1b[A"), "");
        assert_eq!(buffer_correction("a", "ab\n"), "");
        assert_eq!(buffer_correction("é", "日x"), "");
        assert_eq!(buffer_correction("ab", "xy"), "");
    }

    #[test]
    fn terminal_socket_refuses_typing_and_interception() {
        assert!(accepted_on_terminal_socket(&FigtermRequest::UpdateShellContext(
            figterm::UpdateShellContextRequest::default()
        )));
        assert!(accepted_on_terminal_socket(&FigtermRequest::Diagnostics(
            figterm::DiagnosticsRequest::default()
        )));
        for request in [
            FigtermRequest::InsertText(figterm::InsertTextRequest::default()),
            FigtermRequest::Intercept(figterm::InterceptRequest::default()),
            FigtermRequest::InsertOnNewCmd(figterm::InsertOnNewCmdRequest::default()),
            FigtermRequest::SetBuffer(figterm::SetBufferRequest::default()),
        ] {
            assert!(!accepted_on_terminal_socket(&request), "{request:?}");
        }
    }

    #[test]
    fn diagnostics_leave_out_environment_aliases_and_session_id() {
        let context = local::ShellContext {
            environment_variables: vec![local::EnvironmentVariable {
                key: "TOKEN".into(),
                value: Some("secret".into()),
            }],
            alias: Some("alias x=y".into()),
            session_id: Some("0f9c2d6e-1a7b-4c3d-9e8f-5a6b7c8d9e0f".into()),
            current_working_directory: Some("/home".into()),
            ..Default::default()
        }
        .for_diagnostics();
        assert!(context.environment_variables.is_empty());
        assert_eq!(context.alias, None);
        assert_eq!(context.session_id, None);
        assert_eq!(context.current_working_directory.as_deref(), Some("/home"));
    }

    #[tokio::test]
    async fn read_capped_keeps_only_the_limit() {
        let limit = usize::try_from(RUN_PROCESS_OUTPUT_LIMIT).unwrap();
        let input = vec![b'a'; limit + 10];
        assert_eq!(read_capped(Some(&input[..])).await.unwrap().len(), limit);
        assert_eq!(read_capped(Some(&b"short"[..])).await.unwrap(), b"short");
        assert!(read_capped(None::<&[u8]>).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn capped_output_drains_long_output() {
        let mut cmd = create_command("sh", "/", vec![]).unwrap();
        cmd.args(["-c", "head -c 3000000 /dev/zero; echo done 1>&2; exit 3"]);
        let output = capped_output(cmd).await.unwrap();
        assert_eq!(output.stdout.len(), usize::try_from(RUN_PROCESS_OUTPUT_LIMIT).unwrap());
        assert_eq!(output.stderr, b"done\n");
        assert_eq!(output.status.code(), Some(3));
    }
}
