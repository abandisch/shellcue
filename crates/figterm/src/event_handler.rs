use alacritty_terminal::event::{
    Event,
    EventListener,
};
use alacritty_terminal::term::ShellState;
use fig_proto::remote::Hostbound;
use fig_proto::remote_hooks::{
    hook_to_message,
    new_postexec_hook,
    new_preexec_hook,
    new_prompt_hook,
};
use flume::{
    Sender,
    TrySendError,
};
use tracing::{
    debug,
    error,
    warn,
};

use crate::{
    INSERT_ON_NEW_CMD,
    MainLoopEvent,
    shell_state_to_context,
};

pub struct EventHandler {
    socket_sender: Sender<Hostbound>,
    main_loop_sender: Sender<MainLoopEvent>,
    csi_u_enabled: bool,
}

impl EventHandler {
    pub fn new(socket_sender: Sender<Hostbound>, main_loop_sender: Sender<MainLoopEvent>) -> Self {
        Self {
            socket_sender,
            main_loop_sender,
            csi_u_enabled: fig_settings::settings::get_bool_or("shellcue-term.csi-u.enabled", false),
        }
    }

    /// Runs on the main loop, which is also the only receiver, so it must never wait for room.
    fn send_to_main_loop(&self, event: MainLoopEvent) {
        match self.main_loop_sender.try_send(event) {
            Ok(()) => {},
            Err(TrySendError::Full(_)) => warn!("Main loop queue full, event dropped"),
            Err(TrySendError::Disconnected(_)) => error!("Main loop queue closed"),
        }
    }
}

fn event_kind(event: &Event<'_>) -> &'static str {
    match event {
        Event::Prompt => "Prompt",
        Event::PreExec => "PreExec",
        Event::ShellChanged => "ShellChanged",
        Event::CommandInfo(_) => "CommandInfo",
    }
}

impl EventListener for EventHandler {
    fn send_event(&self, event: Event<'_>, shell_state: &ShellState) {
        debug!(event = event_kind(&event), "Handling event");
        match event {
            Event::Prompt => {
                let context = shell_state_to_context(shell_state);
                let hook = new_prompt_hook(Some(context));
                let message = hook_to_message(hook);

                let insert_on_new_cmd = INSERT_ON_NEW_CMD.lock().unwrap().take();

                if let Some(cwd) = &shell_state.local_context.current_working_directory {
                    if cwd.exists() {
                        std::env::set_current_dir(cwd).ok();
                    }
                }

                if let Some((text, bracketed, execute)) = insert_on_new_cmd {
                    self.send_to_main_loop(MainLoopEvent::Insert {
                        insert: text.into_bytes(),
                        unlock: false,
                        bracketed,
                        execute,
                    });
                }

                self.send_to_main_loop(MainLoopEvent::SetImmediateMode(false));

                if let Err(err) = self.socket_sender.send(message) {
                    error!(%err, "Sender error");
                }

                if self.csi_u_enabled {
                    self.send_to_main_loop(MainLoopEvent::SetCsiU);
                }
            },
            Event::PreExec => {
                let context = shell_state_to_context(shell_state);
                let hook = new_preexec_hook(Some(context));
                let message = hook_to_message(hook);

                self.send_to_main_loop(MainLoopEvent::UnlockInterception);
                self.send_to_main_loop(MainLoopEvent::SetImmediateMode(true));

                if let Err(err) = self.socket_sender.send(message) {
                    error!(%err, "Sender error");
                }

                if self.csi_u_enabled {
                    self.send_to_main_loop(MainLoopEvent::UnsetCsiU);
                }
            },
            Event::CommandInfo(command_info) => {
                let context = shell_state_to_context(shell_state);
                let hook = new_postexec_hook(context, command_info.command.clone(), command_info.exit_code);
                let message = hook_to_message(hook);
                if let Err(err) = self.socket_sender.send(message) {
                    error!(%err, "Sender error");
                }
            },
            Event::ShellChanged => {
                // let shell = &shell_state.local_context.shell;
                // configure_scope(|scope| {
                //     if let Some(shell) = shell {
                //         scope.set_tag("shell", shell);
                //     }
                // });
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_main_loop_queue_never_blocks_the_terminal() {
        let (socket_sender, _socket_receiver) = flume::unbounded();
        let (main_loop_sender, main_loop_receiver) = flume::bounded(1);
        let handler = EventHandler {
            socket_sender,
            main_loop_sender,
            csi_u_enabled: true,
        };
        let shell_state = ShellState::default();

        for _ in 0..64 {
            handler.send_event(Event::Prompt, &shell_state);
            handler.send_event(Event::PreExec, &shell_state);
        }

        assert_eq!(main_loop_receiver.len(), 1);
    }
}
