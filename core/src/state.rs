//! Authority state, intents, events, and the transactional `apply`.

use crate::wire::ParseError;

pub const MAX_EVENTS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Playing,
    MatchOver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Rock,
    Paper,
    Scissors,
}

impl Move {
    pub const fn as_char(self) -> char {
        match self {
            Move::Rock => 'R',
            Move::Paper => 'P',
            Move::Scissors => 'S',
        }
    }

    pub const fn parse(c: char) -> Option<Move> {
        match c {
            'R' | 'r' => Some(Move::Rock),
            'P' | 'p' => Some(Move::Paper),
            'S' | 's' => Some(Move::Scissors),
            _ => None,
        }
    }

    pub const fn beats(self, other: Move) -> bool {
        matches!(
            (self, other),
            (Move::Rock, Move::Scissors)
                | (Move::Scissors, Move::Paper)
                | (Move::Paper, Move::Rock)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Win,
    Loss,
    Draw,
}

impl Outcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Outcome::Win => "WIN",
            Outcome::Loss => "LOSS",
            Outcome::Draw => "DRAW",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectReason {
    InvalidMove,
    OutOfTurn,
    MatchOver,
    BadRounds,
    NoMatch,
}

impl RejectReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            RejectReason::InvalidMove => "invalid_move",
            RejectReason::OutOfTurn => "out_of_turn",
            RejectReason::MatchOver => "match_over",
            RejectReason::BadRounds => "bad_rounds",
            RejectReason::NoMatch => "no_match",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    NewMatch { seed: u64, rounds: u8 },
    PlayMove { mv: Move },
    Reset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    MatchStarted { seed: u64, rounds: u8 },
    MoveAccepted { round: u8, mv: Move },
    AiMoved { round: u8, mv: Move },
    RoundResolved {
        round: u8,
        outcome: Outcome,
        wins: u8,
        losses: u8,
        draws: u8,
    },
    MatchOver {
        wins: u8,
        losses: u8,
        draws: u8,
        hash: u64,
    },
    Rejected { reason: RejectReason },
}

impl Event {
    /// Canonical JSON encoding into `buf`. Returns bytes written.
    pub fn json(self, buf: &mut [u8]) -> Option<usize> {
        crate::wire::write_event_json(buf, self)
    }

    pub fn is_committed(self) -> bool {
        !matches!(
            self,
            Event::Rejected { .. } | Event::MatchOver { .. }
        )
    }
}

/// Fixed-capacity event batch returned by `apply`.
#[derive(Clone, Copy)]
pub struct EventLog {
    events: [Option<Event>; MAX_EVENTS],
    len: usize,
}

impl EventLog {
    pub const fn new() -> Self {
        Self {
            events: [None; MAX_EVENTS],
            len: 0,
        }
    }

    pub fn push(&mut self, event: Event) {
        if self.len < MAX_EVENTS {
            self.events[self.len] = Some(event);
            self.len += 1;
        }
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, index: usize) -> Option<Event> {
        if index < self.len {
            self.events[index]
        } else {
            None
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = Event> + '_ {
        self.events[..self.len].iter().filter_map(|e| *e)
    }
}

impl Default for EventLog {
    fn default() -> Self {
        Self::new()
    }
}

/// Authority state. `snapshot()` is a value copy; there are no references,
/// allocations, or hidden streams.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub phase: Phase,
    pub round: u8,
    pub rounds: u8,
    pub seed: u64,
    pub wins: u8,
    pub losses: u8,
    pub draws: u8,
    pub commitment: u64,
    pub moves_this_round: u8,
}

impl State {
    pub const fn new() -> Self {
        Self {
            phase: Phase::Idle,
            round: 0,
            rounds: 5,
            seed: 0,
            wins: 0,
            losses: 0,
            draws: 0,
            commitment: crate::hash::Fnv1a64::OFFSET_BASIS,
            moves_this_round: 0,
        }
    }

    pub fn snapshot(&self) -> Self {
        *self
    }

    pub fn restore(&mut self, snapshot: State) {
        *self = snapshot;
    }

    pub const fn hash(&self) -> u64 {
        self.commitment
    }

    /// Apply one intent, mutating state and returning the semantic events.
    ///
    /// Rejections leave state untouched and are not committed.
    pub fn apply(&mut self, intent: Intent) -> EventLog {
        let _ = intent;
        unimplemented!("crate::state::State::apply is implemented by the authority workstream")
    }
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

/// Convenience: parse a move token or reject as an invalid move.
pub fn parse_or_reject(buf: &[u8]) -> Result<Move, ParseError> {
    let text = core::str::from_utf8(buf).map_err(|_| ParseError::BadField)?;
    let mut chars = text.trim().chars();
    let first = chars.next().ok_or(ParseError::Empty)?;
    if chars.next().is_some() {
        return Err(ParseError::BadMove);
    }
    Move::parse(first).ok_or(ParseError::BadMove)
}
