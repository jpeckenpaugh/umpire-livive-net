//! Canonical JSONL wire format and the tiny hand-rolled parser.
//!
//! The wire format is intentionally small and fixed-schema. It is not a
//! general JSON implementation.

use crate::state::{Event, Intent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    Empty,
    UnknownIntent,
    BadField,
    BadMove,
    BadRounds,
    Overflow,
}

impl ParseError {
    pub const fn as_str(self) -> &'static str {
        match self {
            ParseError::Empty => "empty",
            ParseError::UnknownIntent => "unknown_intent",
            ParseError::BadField => "bad_field",
            ParseError::BadMove => "bad_move",
            ParseError::BadRounds => "bad_rounds",
            ParseError::Overflow => "overflow",
        }
    }
}

/// Write the canonical JSON encoding of one event. Returns bytes written.
pub fn write_event_json(buf: &mut [u8], event: Event) -> Option<usize> {
    let _ = (buf, event);
    unimplemented!("crate::wire::write_event_json is implemented by the authority workstream")
}

/// Parse one JSONL intent line (trailing newline optional).
pub fn parse_intent(line: &[u8]) -> Result<Intent, ParseError> {
    let _ = line;
    unimplemented!("crate::wire::parse_intent is implemented by the authority workstream")
}
