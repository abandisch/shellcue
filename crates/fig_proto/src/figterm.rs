pub use crate::proto::figterm::*;

/// Most cursor moves or deletions one insertion may ask for, as large as a tty line buffer.
pub const MAX_CURSOR_STEPS: u64 = 4096;

impl InsertTextRequest {
    pub fn to_term_string(&self) -> String {
        let mut out = String::new();

        let max_offset = MAX_CURSOR_STEPS as i64;
        let offset = self.offset.unwrap_or(0).clamp(-max_offset, max_offset);
        let moves = offset.unsigned_abs() as usize;
        match offset.signum() {
            1 => out.extend(std::iter::repeat_n("\x1b[C", moves)),
            -1 => out.extend(std::iter::repeat_n("\x1b[D", moves)),
            _ => {},
        }

        let deletion = self.deletion.unwrap_or(0).min(MAX_CURSOR_STEPS);
        out.extend(std::iter::repeat_n('\x08', deletion as usize));

        if let Some(insertion) = &self.insertion {
            out.push_str(insertion);
        }

        if self.immediate == Some(true) {
            out.push('\r');
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_term_string() {
        assert_eq!(
            InsertTextRequest {
                deletion: Some(3),
                insertion: Some("hello".to_string()),
                offset: Some(2),
                ..Default::default()
            }
            .to_term_string(),
            "\u{1b}[C\u{1b}[C\u{08}\u{08}\u{08}hello"
        );
    }

    #[test]
    fn to_term_string_clamps_deletion() {
        let request = InsertTextRequest {
            deletion: Some(u64::MAX),
            ..Default::default()
        };
        assert_eq!(request.to_term_string(), "\u{08}".repeat(MAX_CURSOR_STEPS as usize));
    }

    #[test]
    fn to_term_string_clamps_offset() {
        let steps = MAX_CURSOR_STEPS as usize;
        let left = InsertTextRequest {
            offset: Some(i64::MIN),
            ..Default::default()
        };
        assert_eq!(left.to_term_string(), "\u{1b}[D".repeat(steps));
        let right = InsertTextRequest {
            offset: Some(i64::MAX),
            ..Default::default()
        };
        assert_eq!(right.to_term_string(), "\u{1b}[C".repeat(steps));
    }
}
