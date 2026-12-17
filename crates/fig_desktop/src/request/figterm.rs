use fig_proto::fig::InsertTextRequest;
use fig_remote_ipc::figterm::{
    FigtermCommand,
    FigtermState,
};
use uuid::Uuid;

use super::{
    RequestResult,
    RequestResultImpl,
};

const REFUSED_CONTROL: &str = "InsertTextRequest text holds a control character that is not allowed";

/// The page sends no control characters but backspace, cursor left or right, and one newline or
/// carriage return at the very end.
fn check_insertion(text: &str) -> Result<(), &'static str> {
    let body = text.strip_suffix(['\n', '\r']).unwrap_or(text);
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        match c {
            '\x08' => {},
            '\x1b' => {
                if !matches!((chars.next(), chars.next()), (Some('['), Some('C' | 'D'))) {
                    return Err(REFUSED_CONTROL);
                }
            },
            c if c.is_control() => return Err(REFUSED_CONTROL),
            _ => {},
        }
    }
    Ok(())
}

pub async fn insert_text(request: InsertTextRequest, state: &FigtermState) -> RequestResult {
    let figterm_command = match request.r#type {
        Some(some) => match some {
            fig_proto::fig::insert_text_request::Type::Text(text) => {
                check_insertion(&text)?;
                FigtermCommand::InsertText {
                    insertion: Some(text),
                    deletion: None,
                    immediate: None,
                    offset: None,
                    insertion_buffer: None,
                    insert_during_command: None,
                }
            },
            fig_proto::fig::insert_text_request::Type::Update(update) => {
                if let Some(insertion) = &update.insertion {
                    check_insertion(insertion)?;
                }
                FigtermCommand::InsertText {
                    insertion: update.insertion,
                    deletion: update.deletion,
                    immediate: update.immediate,
                    offset: update.offset,
                    insertion_buffer: update.insertion_buffer,
                    insert_during_command: None,
                }
            },
        },
        None => return RequestResult::error("InsertTextRequest expects a request type"),
    };

    let uuid_str = request.terminal_session_id.ok_or("terminal_session_id is required")?;
    let uuid = Uuid::parse_str(&uuid_str).map_err(|err| format!("terminal_session_id is not a valid UUID: {err}"))?;

    match state.with(&uuid, |session| session.sender.clone()) {
        Some(sender) => {
            sender
                .send(figterm_command)
                .map_err(|err| format!("Failed sending command to shellcue-term session: {err}"))?;
            RequestResult::success()
        },
        None => RequestResult::error("No shellcue-term sessions"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_what_the_page_sends() {
        for text in [
            "",
            "plain text",
            "'a;b'",
            "\x08\x08\x08value",
            "-s \"\"\x1b[D",
            "move\x1b[C\x1b[C",
            "run it\n",
            "run it\r",
            "\n",
            "café 日本語",
        ] {
            assert_eq!(check_insertion(text), Ok(()), "{text:?}");
        }
    }

    #[test]
    fn refuses_other_control_characters() {
        for text in [
            "a\rb",
            "a\nb",
            "two\n\n",
            "\r\n",
            "tab\t",
            "\x1b",
            "\x1b[",
            "\x1b[A",
            "\x1b]0;title\x07",
            "\x1bOD",
            "del\x7f",
            "nul\0",
            "csi\u{9b}C",
            "bell\x07",
        ] {
            assert_eq!(check_insertion(text), Err(REFUSED_CONTROL), "{text:?}");
        }
    }

    #[tokio::test]
    async fn refuses_before_reaching_a_session() {
        let request = InsertTextRequest {
            r#type: Some(fig_proto::fig::insert_text_request::Type::Text("a\rb".into())),
            terminal_session_id: None,
        };
        let result = insert_text(request, &FigtermState::new()).await;
        assert_eq!(result.unwrap_err().to_string(), REFUSED_CONTROL);
    }

    #[tokio::test]
    async fn refuses_an_update_before_reaching_a_session() {
        let update = fig_proto::fig::TextUpdate {
            insertion: Some("a\rb".into()),
            ..Default::default()
        };
        let request = InsertTextRequest {
            r#type: Some(fig_proto::fig::insert_text_request::Type::Update(update)),
            terminal_session_id: None,
        };
        let result = insert_text(request, &FigtermState::new()).await;
        assert_eq!(result.unwrap_err().to_string(), REFUSED_CONTROL);
    }
}
