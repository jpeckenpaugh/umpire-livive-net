//! Canonical JSONL wire format and the tiny hand-rolled parser.
//!
//! The wire format is intentionally small and fixed-schema. It is not a
//! general JSON implementation.
//!
//! Parser policy (RPS-0):
//!
//! - Object keys may appear in any order, but each key may appear at most
//!   once. Unknown keys are rejected as [`ParseError::BadField`].
//! - `new_match` requires `seed`; `rounds` defaults to 5 (the manual's stated
//!   default) and must be in `1..=9` or it is [`ParseError::BadRounds`].
//! - `play_move` requires `move`; `reset` accepts no keys at all.
//! - The only tolerated whitespace is JSON-style space, tab, CR, and LF; a
//!   trailing newline is therefore accepted implicitly.

use crate::journal::JournalEntry;
use crate::state::{Event, Intent, Move, Outcome, RejectReason};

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

/// Fixed-slice writer used by the canonical JSON encoder.
struct SliceWriter<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> SliceWriter<'a> {
    const fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, len: 0 }
    }
}

impl core::fmt::Write for SliceWriter<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let bytes = s.as_bytes();
        let end = self.len.checked_add(bytes.len()).ok_or(core::fmt::Error)?;
        if end > self.buf.len() {
            return Err(core::fmt::Error);
        }
        self.buf[self.len..end].copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }
}

/// Write the canonical JSON encoding of one event. Returns bytes written.
///
/// No trailing newline is emitted; callers add LF when framing JSONL.
pub fn write_event_json(buf: &mut [u8], event: Event) -> Option<usize> {
    use core::fmt::Write as _;

    let mut writer = SliceWriter::new(buf);
    let result = match event {
        Event::MatchStarted { seed, rounds } => write!(
            writer,
            "{{\"event\":\"match_started\",\"seed\":{},\"rounds\":{}}}",
            seed, rounds
        ),
        Event::MoveAccepted { round, mv } => write!(
            writer,
            "{{\"event\":\"move_accepted\",\"round\":{},\"move\":\"{}\"}}",
            round,
            mv.as_char()
        ),
        Event::AiMoved { round, mv } => write!(
            writer,
            "{{\"event\":\"ai_moved\",\"round\":{},\"move\":\"{}\"}}",
            round,
            mv.as_char()
        ),
        Event::RoundResolved {
            round,
            outcome,
            wins,
            losses,
            draws,
        } => write!(
            writer,
            "{{\"event\":\"round_resolved\",\"round\":{},\"result\":\"{}\",\
             \"wins\":{},\"losses\":{},\"draws\":{}}}",
            round,
            outcome.as_str(),
            wins,
            losses,
            draws
        ),
        Event::MatchOver {
            wins,
            losses,
            draws,
            hash,
        } => write!(
            writer,
            "{{\"event\":\"match_over\",\"wins\":{},\"losses\":{},\"draws\":{},\
             \"hash\":\"0x{:016x}\"}}",
            wins, losses, draws, hash
        ),
        Event::Rejected { reason } => write!(
            writer,
            "{{\"event\":\"rejected\",\"reason\":\"{}\"}}",
            reason.as_str()
        ),
    };

    match result {
        Ok(()) => Some(writer.len),
        Err(_) => None,
    }
}

/// Write one journal wrapper line:
/// `{"seq":N,"level":"info|warn|diag","event":<canonical event object>}`.
///
/// No trailing newline is emitted; callers add LF when framing JSONL.
pub fn write_journal_line(buf: &mut [u8], entry: JournalEntry) -> Option<usize> {
    use core::fmt::Write as _;

    // Render the nested event first so a short output buffer cannot leave a
    // half-written wrapper that depends on the event's length.
    let mut event_buf = [0u8; 256];
    let event_len = write_event_json(&mut event_buf, entry.event)?;
    let event_text = core::str::from_utf8(&event_buf[..event_len]).ok()?;

    let mut writer = SliceWriter::new(buf);
    let result = (|| -> core::fmt::Result {
        write!(
            writer,
            "{{\"seq\":{},\"level\":\"{}\",\"event\":",
            entry.seq,
            entry.event.level().as_str()
        )?;
        writer.write_str(event_text)?;
        writer.write_str("}")
    })();

    match result {
        Ok(()) => Some(writer.len),
        Err(_) => None,
    }
}

/// Parse one JSONL intent line (trailing newline optional).
pub fn parse_intent(line: &[u8]) -> Result<Intent, ParseError> {
    let mut parser = Parser::new(line);

    parser.skip_ws();
    if parser.eof() {
        return Err(ParseError::Empty);
    }
    parser.expect(b'{')?;

    let mut intent: Option<&[u8]> = None;
    let mut seed: Option<u64> = None;
    let mut rounds: Option<u64> = None;
    let mut mv: Option<&[u8]> = None;

    parser.skip_ws();
    if parser.peek() == Some(b'}') {
        parser.bump();
    } else {
        loop {
            parser.skip_ws();
            let key = parser.string()?;
            parser.skip_ws();
            parser.expect(b':')?;
            parser.skip_ws();

            match key {
                b"intent" => {
                    if intent.is_some() {
                        return Err(ParseError::BadField);
                    }
                    intent = Some(parser.string()?);
                }
                b"seed" => {
                    if seed.is_some() {
                        return Err(ParseError::BadField);
                    }
                    seed = Some(parser.number()?);
                }
                b"rounds" => {
                    if rounds.is_some() {
                        return Err(ParseError::BadField);
                    }
                    rounds = Some(parser.number()?);
                }
                b"move" => {
                    if mv.is_some() {
                        return Err(ParseError::BadField);
                    }
                    mv = Some(parser.string()?);
                }
                _ => return Err(ParseError::BadField),
            }

            parser.skip_ws();
            match parser.peek() {
                Some(b',') => parser.bump(),
                Some(b'}') => {
                    parser.bump();
                    break;
                }
                _ => return Err(ParseError::BadField),
            }
        }
    }

    parser.skip_ws();
    if !parser.eof() {
        return Err(ParseError::BadField);
    }

    let intent = intent.ok_or(ParseError::BadField)?;

    match intent {
        b"new_match" => {
            if mv.is_some() {
                return Err(ParseError::BadField);
            }
            let seed = seed.ok_or(ParseError::BadField)?;
            let rounds = rounds.unwrap_or(5);
            if rounds == 0 || rounds > 9 {
                return Err(ParseError::BadRounds);
            }
            Ok(Intent::NewMatch {
                seed,
                rounds: rounds as u8,
            })
        }
        b"play_move" => {
            if seed.is_some() || rounds.is_some() {
                return Err(ParseError::BadField);
            }
            let token = mv.ok_or(ParseError::BadField)?;
            let mv = parse_move_token(token)?;
            Ok(Intent::PlayMove { mv })
        }
        b"reset" => {
            if seed.is_some() || rounds.is_some() || mv.is_some() {
                return Err(ParseError::BadField);
            }
            Ok(Intent::Reset)
        }
        _ => Err(ParseError::UnknownIntent),
    }
}

/// Parse one canonical event line (trailing newline optional).
///
/// Symmetric to [`write_event_json`]: keys may appear in any order, each at
/// most once, and unknown keys are rejected. An unknown `event` token is
/// reported as [`ParseError::UnknownIntent`] (there is no separate event
/// variant), other malformed tokens as [`ParseError::BadField`] or
/// [`ParseError::BadMove`].
pub fn parse_event(line: &[u8]) -> Result<Event, ParseError> {
    let mut parser = Parser::new(line);

    parser.skip_ws();
    if parser.eof() {
        return Err(ParseError::Empty);
    }
    parser.expect(b'{')?;

    let mut event: Option<&[u8]> = None;
    let mut seed: Option<u64> = None;
    let mut rounds: Option<u64> = None;
    let mut round: Option<u64> = None;
    let mut wins: Option<u64> = None;
    let mut losses: Option<u64> = None;
    let mut draws: Option<u64> = None;
    let mut mv: Option<&[u8]> = None;
    let mut result: Option<&[u8]> = None;
    let mut reason: Option<&[u8]> = None;
    let mut hash: Option<&[u8]> = None;

    parser.skip_ws();
    if parser.peek() == Some(b'}') {
        parser.bump();
    } else {
        loop {
            parser.skip_ws();
            let key = parser.string()?;
            parser.skip_ws();
            parser.expect(b':')?;
            parser.skip_ws();

            match key {
                b"event" => {
                    set_once(&mut event, parser.string()?)?;
                }
                b"seed" => {
                    set_once(&mut seed, parser.number()?)?;
                }
                b"rounds" => {
                    set_once(&mut rounds, parser.number()?)?;
                }
                b"round" => {
                    set_once(&mut round, parser.number()?)?;
                }
                b"wins" => {
                    set_once(&mut wins, parser.number()?)?;
                }
                b"losses" => {
                    set_once(&mut losses, parser.number()?)?;
                }
                b"draws" => {
                    set_once(&mut draws, parser.number()?)?;
                }
                b"move" => {
                    set_once(&mut mv, parser.string()?)?;
                }
                b"result" => {
                    set_once(&mut result, parser.string()?)?;
                }
                b"reason" => {
                    set_once(&mut reason, parser.string()?)?;
                }
                b"hash" => {
                    set_once(&mut hash, parser.string()?)?;
                }
                _ => return Err(ParseError::BadField),
            }

            parser.skip_ws();
            match parser.peek() {
                Some(b',') => parser.bump(),
                Some(b'}') => {
                    parser.bump();
                    break;
                }
                _ => return Err(ParseError::BadField),
            }
        }
    }

    parser.skip_ws();
    if !parser.eof() {
        return Err(ParseError::BadField);
    }

    let event = event.ok_or(ParseError::BadField)?;

    match event {
        b"match_started" => {
            if round.is_some()
                || wins.is_some()
                || losses.is_some()
                || draws.is_some()
                || mv.is_some()
                || result.is_some()
                || reason.is_some()
                || hash.is_some()
            {
                return Err(ParseError::BadField);
            }
            Ok(Event::MatchStarted {
                seed: seed.ok_or(ParseError::BadField)?,
                rounds: required_u8(rounds)?,
            })
        }
        b"move_accepted" => {
            if seed.is_some()
                || rounds.is_some()
                || wins.is_some()
                || losses.is_some()
                || draws.is_some()
                || result.is_some()
                || reason.is_some()
                || hash.is_some()
            {
                return Err(ParseError::BadField);
            }
            Ok(Event::MoveAccepted {
                round: required_u8(round)?,
                mv: parse_move_token(mv.ok_or(ParseError::BadField)?)?,
            })
        }
        b"ai_moved" => {
            if seed.is_some()
                || rounds.is_some()
                || wins.is_some()
                || losses.is_some()
                || draws.is_some()
                || result.is_some()
                || reason.is_some()
                || hash.is_some()
            {
                return Err(ParseError::BadField);
            }
            Ok(Event::AiMoved {
                round: required_u8(round)?,
                mv: parse_move_token(mv.ok_or(ParseError::BadField)?)?,
            })
        }
        b"round_resolved" => {
            if seed.is_some() || rounds.is_some() || reason.is_some() || hash.is_some() {
                return Err(ParseError::BadField);
            }
            let outcome = match result.ok_or(ParseError::BadField)? {
                b"WIN" => Outcome::Win,
                b"LOSS" => Outcome::Loss,
                b"DRAW" => Outcome::Draw,
                _ => return Err(ParseError::BadField),
            };
            Ok(Event::RoundResolved {
                round: required_u8(round)?,
                outcome,
                wins: required_u8(wins)?,
                losses: required_u8(losses)?,
                draws: required_u8(draws)?,
            })
        }
        b"match_over" => {
            if seed.is_some()
                || rounds.is_some()
                || round.is_some()
                || mv.is_some()
                || result.is_some()
                || reason.is_some()
            {
                return Err(ParseError::BadField);
            }
            Ok(Event::MatchOver {
                wins: required_u8(wins)?,
                losses: required_u8(losses)?,
                draws: required_u8(draws)?,
                hash: parse_hash(hash.ok_or(ParseError::BadField)?)?,
            })
        }
        b"rejected" => {
            if seed.is_some()
                || rounds.is_some()
                || round.is_some()
                || wins.is_some()
                || losses.is_some()
                || draws.is_some()
                || mv.is_some()
                || result.is_some()
                || hash.is_some()
            {
                return Err(ParseError::BadField);
            }
            let reason = match reason.ok_or(ParseError::BadField)? {
                b"invalid_move" => RejectReason::InvalidMove,
                b"out_of_turn" => RejectReason::OutOfTurn,
                b"match_over" => RejectReason::MatchOver,
                b"bad_rounds" => RejectReason::BadRounds,
                b"no_match" => RejectReason::NoMatch,
                _ => return Err(ParseError::BadField),
            };
            Ok(Event::Rejected { reason })
        }
        _ => Err(ParseError::UnknownIntent),
    }
}

fn set_once<T>(slot: &mut Option<T>, value: T) -> Result<(), ParseError> {
    if slot.is_some() {
        return Err(ParseError::BadField);
    }
    *slot = Some(value);
    Ok(())
}

fn required_u8(value: Option<u64>) -> Result<u8, ParseError> {
    match value {
        None => Err(ParseError::BadField),
        Some(value) if value <= u64::from(u8::MAX) => Ok(value as u8),
        Some(_) => Err(ParseError::Overflow),
    }
}

fn parse_move_token(token: &[u8]) -> Result<Move, ParseError> {
    if token.len() != 1 {
        return Err(ParseError::BadMove);
    }
    Move::parse(token[0] as char).ok_or(ParseError::BadMove)
}

fn parse_hash(token: &[u8]) -> Result<u64, ParseError> {
    if token.len() != 18 || &token[..2] != b"0x" {
        return Err(ParseError::BadField);
    }

    let mut value: u64 = 0;
    for &byte in &token[2..] {
        let digit = match byte {
            b'0'..=b'9' => u64::from(byte - b'0'),
            b'a'..=b'f' => u64::from(byte - b'a') + 10,
            _ => return Err(ParseError::BadField),
        };
        value = (value << 4) | digit;
    }
    Ok(value)
}

/// Cursor over one input line.
struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) {
        self.pos += 1;
    }

    fn skip_ws(&mut self) {
        while let Some(byte) = self.peek() {
            if matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
                self.bump();
            } else {
                break;
            }
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), ParseError> {
        if self.peek() == Some(byte) {
            self.bump();
            Ok(())
        } else {
            Err(ParseError::BadField)
        }
    }

    /// Parse a JSON string. Escapes are not used by this schema and are
    /// rejected rather than decoded.
    fn string(&mut self) -> Result<&'a [u8], ParseError> {
        self.expect(b'"')?;
        let start = self.pos;
        while let Some(byte) = self.peek() {
            match byte {
                b'"' => {
                    let value = &self.bytes[start..self.pos];
                    self.bump();
                    return Ok(value);
                }
                b'\\' => return Err(ParseError::BadField),
                0x00..=0x1f => return Err(ParseError::BadField),
                _ => self.bump(),
            }
        }
        Err(ParseError::BadField)
    }

    /// Parse an unsigned decimal integer. Negative values, non-digits, and
    /// values that do not fit in `u64` are rejected.
    fn number(&mut self) -> Result<u64, ParseError> {
        let mut value: u64 = 0;
        let mut digits = 0usize;

        while let Some(byte) = self.peek() {
            if !byte.is_ascii_digit() {
                break;
            }
            let digit = u64::from(byte - b'0');
            value = value
                .checked_mul(10)
                .and_then(|v| v.checked_add(digit))
                .ok_or(ParseError::Overflow)?;
            digits += 1;
            self.bump();
        }

        if digits == 0 {
            return Err(ParseError::BadField);
        }

        // Reject malformed numeric tails such as `1x`, `1.0`, or `1e3` here so
        // they surface as bad fields rather than as a confusing delimiter error.
        if let Some(byte) = self.peek() {
            if byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.' {
                return Err(ParseError::BadField);
            }
        }

        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Outcome, RejectReason, State};
    use std::string::{String, ToString};
    use std::vec::Vec;

    fn json(event: Event) -> String {
        let mut buf = [0u8; 256];
        let len = write_event_json(&mut buf, event).expect("event fits");
        core::str::from_utf8(&buf[..len]).expect("utf8").to_string()
    }

    fn events(log: crate::state::EventLog) -> Vec<Event> {
        log.iter().collect()
    }

    #[test]
    fn canonical_event_json_matches_abi_examples() {
        assert_eq!(
            json(Event::MatchStarted {
                seed: 42,
                rounds: 5
            }),
            r#"{"event":"match_started","seed":42,"rounds":5}"#
        );
        assert_eq!(
            json(Event::MoveAccepted {
                round: 1,
                mv: crate::state::Move::Rock
            }),
            r#"{"event":"move_accepted","round":1,"move":"R"}"#
        );
        assert_eq!(
            json(Event::AiMoved {
                round: 1,
                mv: crate::state::Move::Paper
            }),
            r#"{"event":"ai_moved","round":1,"move":"P"}"#
        );
        assert_eq!(
            json(Event::RoundResolved {
                round: 1,
                outcome: Outcome::Loss,
                wins: 0,
                losses: 1,
                draws: 0
            }),
            r#"{"event":"round_resolved","round":1,"result":"LOSS","wins":0,"losses":1,"draws":0}"#
        );
        assert_eq!(
            json(Event::MatchOver {
                wins: 1,
                losses: 3,
                draws: 1,
                hash: 0x0123_4567_89ab_cdef
            }),
            r#"{"event":"match_over","wins":1,"losses":3,"draws":1,"hash":"0x0123456789abcdef"}"#
        );
        assert_eq!(
            json(Event::Rejected {
                reason: RejectReason::InvalidMove
            }),
            r#"{"event":"rejected","reason":"invalid_move"}"#
        );
    }

    #[test]
    fn hash_is_lowercase_zero_padded_hex() {
        assert_eq!(
            json(Event::MatchOver {
                wins: 0,
                losses: 0,
                draws: 0,
                hash: 1
            }),
            r#"{"event":"match_over","wins":0,"losses":0,"draws":0,"hash":"0x0000000000000001"}"#
        );
    }

    #[test]
    fn short_buffer_returns_none() {
        let mut buf = [0u8; 4];
        assert_eq!(
            write_event_json(
                &mut buf,
                Event::Rejected {
                    reason: RejectReason::NoMatch
                }
            ),
            None
        );
    }

    #[test]
    fn parses_canonical_intents() {
        assert_eq!(
            parse_intent(br#"{"intent":"new_match","seed":42,"rounds":5}"#),
            Ok(Intent::NewMatch {
                seed: 42,
                rounds: 5
            })
        );
        assert_eq!(
            parse_intent(br#"{"intent":"play_move","move":"R"}"#),
            Ok(Intent::PlayMove {
                mv: crate::state::Move::Rock
            })
        );
        assert_eq!(parse_intent(br#"{"intent":"reset"}"#), Ok(Intent::Reset));
    }

    #[test]
    fn parser_tolerates_whitespace_key_order_and_trailing_newline() {
        assert_eq!(
            parse_intent(
                b" \t{ \"rounds\" : 5 ,\n \"intent\" : \"new_match\" , \"seed\" : 42 }\r\n"
            ),
            Ok(Intent::NewMatch {
                seed: 42,
                rounds: 5
            })
        );
        assert_eq!(
            parse_intent(b"{\"move\":\"S\",\"intent\":\"play_move\"}\n"),
            Ok(Intent::PlayMove {
                mv: crate::state::Move::Scissors
            })
        );
        assert_eq!(parse_intent(b"{\"intent\":\"reset\"}\n"), Ok(Intent::Reset));
    }

    #[test]
    fn rounds_default_to_five_when_omitted() {
        assert_eq!(
            parse_intent(br#"{"intent":"new_match","seed":7}"#),
            Ok(Intent::NewMatch { seed: 7, rounds: 5 })
        );
    }

    #[test]
    fn parse_errors_are_specific() {
        assert_eq!(parse_intent(b""), Err(ParseError::Empty));
        assert_eq!(parse_intent(b"  \n\t"), Err(ParseError::Empty));

        assert_eq!(
            parse_intent(br#"{"intent":"bogus"}"#),
            Err(ParseError::UnknownIntent)
        );

        assert_eq!(
            parse_intent(br#"{"intent":"reset","seed":1}"#),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_intent(br#"{"intent":"new_match","seed":1,"rounds":5,"extra":0}"#),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_intent(br#"{"intent":"new_match","seed":1,"rounds":5,"rounds":5}"#),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_intent(br#"{"intent":"play_move"}"#),
            Err(ParseError::BadField)
        );
        assert_eq!(parse_intent(b"not json"), Err(ParseError::BadField));
        assert_eq!(
            parse_intent(br#"{"intent":"new_match","seed":1"#),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_intent(br#"{"intent":"new_match","seed":-1}"#),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_intent(br#"{"intent":"new_match","seed":1.0}"#),
            Err(ParseError::BadField)
        );

        assert_eq!(
            parse_intent(br#"{"intent":"play_move","move":"X"}"#),
            Err(ParseError::BadMove)
        );
        assert_eq!(
            parse_intent(br#"{"intent":"play_move","move":"RR"}"#),
            Err(ParseError::BadMove)
        );
        assert_eq!(
            parse_intent(br#"{"intent":"play_move","move":""}"#),
            Err(ParseError::BadMove)
        );

        assert_eq!(
            parse_intent(br#"{"intent":"new_match","seed":1,"rounds":0}"#),
            Err(ParseError::BadRounds)
        );
        assert_eq!(
            parse_intent(br#"{"intent":"new_match","seed":1,"rounds":10}"#),
            Err(ParseError::BadRounds)
        );
        assert_eq!(
            parse_intent(br#"{"intent":"new_match","seed":1,"rounds":256}"#),
            Err(ParseError::BadRounds)
        );

        assert_eq!(
            parse_intent(br#"{"intent":"new_match","seed":18446744073709551616,"rounds":5}"#),
            Err(ParseError::Overflow)
        );
        assert_eq!(
            parse_intent(br#"{"intent":"new_match","seed":1,"rounds":999999999999999999999999}"#),
            Err(ParseError::Overflow)
        );
    }

    fn journal_json(entry: JournalEntry) -> String {
        let mut buf = [0u8; 256];
        let len = write_journal_line(&mut buf, entry).expect("line fits");
        core::str::from_utf8(&buf[..len]).expect("utf8").to_string()
    }

    fn all_events() -> Vec<Event> {
        vec![
            Event::MatchStarted {
                seed: 42,
                rounds: 5,
            },
            Event::MoveAccepted {
                round: 1,
                mv: crate::state::Move::Rock,
            },
            Event::AiMoved {
                round: 1,
                mv: crate::state::Move::Paper,
            },
            Event::RoundResolved {
                round: 1,
                outcome: Outcome::Loss,
                wins: 0,
                losses: 1,
                draws: 0,
            },
            Event::MatchOver {
                wins: 1,
                losses: 3,
                draws: 1,
                hash: 0x0123_4567_89ab_cdef,
            },
            Event::Rejected {
                reason: RejectReason::InvalidMove,
            },
        ]
    }

    #[test]
    fn parse_event_round_trips_every_variant() {
        let mut buf = [0u8; 256];
        for event in all_events() {
            let len = write_event_json(&mut buf, event).unwrap();
            assert_eq!(parse_event(&buf[..len]), Ok(event));
        }
    }

    #[test]
    fn parse_event_tolerates_whitespace_and_key_order() {
        assert_eq!(
            parse_event(
                b" \t{ \"rounds\" : 5 ,\n \"event\" : \"match_started\" , \"seed\" : 42 }\r\n"
            ),
            Ok(Event::MatchStarted {
                seed: 42,
                rounds: 5
            })
        );
        assert_eq!(
            parse_event(b"{\"hash\":\"0x0000000000000001\",\"draws\":0,\"losses\":0,\"wins\":0,\"event\":\"match_over\"}\n"),
            Ok(Event::MatchOver {
                wins: 0,
                losses: 0,
                draws: 0,
                hash: 1
            })
        );
        assert_eq!(
            parse_event(b"{\"reason\":\"no_match\",\"event\":\"rejected\"}"),
            Ok(Event::Rejected {
                reason: RejectReason::NoMatch
            })
        );
    }

    #[test]
    fn parse_event_rejects_bad_lines() {
        assert_eq!(parse_event(b""), Err(ParseError::Empty));
        assert_eq!(parse_event(b"  \n"), Err(ParseError::Empty));
        assert_eq!(
            parse_event(br#"{"event":"bogus"}"#),
            Err(ParseError::UnknownIntent)
        );
        assert_eq!(
            parse_event(br#"{"event":"match_started","seed":1,"rounds":5,"extra":1}"#),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_event(br#"{"event":"match_started","seed":1,"rounds":5,"rounds":5}"#),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_event(br#"{"event":"match_started","seed":1}"#),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_event(br#"{"event":"move_accepted","round":1}"#),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_event(br#"{"event":"move_accepted","round":1,"move":"X"}"#),
            Err(ParseError::BadMove)
        );
        assert_eq!(
            parse_event(br#"{"event":"move_accepted","round":1,"move":"R","seed":1}"#),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_event(
                br#"{"event":"round_resolved","round":1,"result":"WIN","wins":1,"losses":0}"#
            ),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_event(br#"{"event":"round_resolved","round":1,"result":"win","wins":1,"losses":0,"draws":0}"#),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_event(br#"{"event":"rejected","reason":"nope"}"#),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_event(br#"{"event":"match_over","wins":1,"losses":0,"draws":0,"hash":"0x1"}"#),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_event(br#"{"event":"match_over","wins":1,"losses":0,"draws":0,"hash":"0x0123456789ABCDEF"}"#),
            Err(ParseError::BadField)
        );
        assert_eq!(
            parse_event(br#"{"event":"match_started","seed":1,"rounds":256}"#),
            Err(ParseError::Overflow)
        );
        assert_eq!(
            parse_event(br#"{"event":"move_accepted","round":256,"move":"R"}"#),
            Err(ParseError::Overflow)
        );
        assert_eq!(parse_event(b"not json"), Err(ParseError::BadField));
        assert_eq!(
            parse_event(br#"{"event":"rejected","reason":"no_match"} trailing"#),
            Err(ParseError::BadField)
        );
    }

    #[test]
    fn journal_line_wraps_canonical_events() {
        assert_eq!(
            journal_json(JournalEntry {
                seq: 0,
                event: Event::MatchStarted {
                    seed: 42,
                    rounds: 5
                }
            }),
            r#"{"seq":0,"level":"info","event":{"event":"match_started","seed":42,"rounds":5}}"#
        );
        assert_eq!(
            journal_json(JournalEntry {
                seq: 5,
                event: Event::Rejected {
                    reason: RejectReason::NoMatch
                }
            }),
            r#"{"seq":5,"level":"warn","event":{"event":"rejected","reason":"no_match"}}"#
        );
        assert_eq!(
            journal_json(JournalEntry {
                seq: u32::MAX,
                event: Event::MatchOver {
                    wins: 1,
                    losses: 3,
                    draws: 1,
                    hash: 0x0123_4567_89ab_cdef
                }
            }),
            r#"{"seq":4294967295,"level":"info","event":{"event":"match_over","wins":1,"losses":3,"draws":1,"hash":"0x0123456789abcdef"}}"#
        );
    }

    #[test]
    fn journal_line_short_buffer_returns_none() {
        let mut buf = [0u8; 8];
        assert_eq!(
            write_journal_line(
                &mut buf,
                JournalEntry {
                    seq: 0,
                    event: Event::Rejected {
                        reason: RejectReason::NoMatch
                    }
                }
            ),
            None
        );
    }

    #[test]
    fn wire_round_trip_through_apply() {
        let mut state = State::new();

        let intent = parse_intent(br#"{"intent":"new_match","seed":42,"rounds":5}"#).unwrap();
        let log = events(state.apply(intent));
        assert_eq!(
            log.iter().map(|&e| json(e)).collect::<Vec<_>>(),
            vec![r#"{"event":"match_started","seed":42,"rounds":5}"#.to_string()]
        );

        let intent = parse_intent(br#"{"move":"R","intent":"play_move"}"#).unwrap();
        let log = events(state.apply(intent));
        let rendered: Vec<String> = log.iter().map(|&e| json(e)).collect();
        assert_eq!(rendered.len(), 3);
        assert!(rendered[0].starts_with(r#"{"event":"move_accepted","round":1,"move":"R"}"#));
        assert!(rendered[1].starts_with(r#"{"event":"ai_moved","round":1,"move":""#));
        assert!(rendered[2].starts_with(r#"{"event":"round_resolved","round":1,"result":""#));

        let intent = parse_intent(b"{\"intent\":\"reset\"}\n").unwrap();
        assert!(state.apply(intent).is_empty());
        assert_eq!(state.phase, crate::state::Phase::Idle);
    }
}
