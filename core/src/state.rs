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

/// Journal severity label. `Diag` is not produced by the authority; it is
/// reserved for adapter-level diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Diag,
}

impl Level {
    pub const fn as_str(self) -> &'static str {
        match self {
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Diag => "diag",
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
    MatchStarted {
        seed: u64,
        rounds: u8,
    },
    MoveAccepted {
        round: u8,
        mv: Move,
    },
    AiMoved {
        round: u8,
        mv: Move,
    },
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
    Rejected {
        reason: RejectReason,
    },
}

impl Event {
    /// Canonical JSON encoding into `buf`. Returns bytes written.
    pub fn json(self, buf: &mut [u8]) -> Option<usize> {
        crate::wire::write_event_json(buf, self)
    }

    pub fn is_committed(self) -> bool {
        !matches!(self, Event::Rejected { .. } | Event::MatchOver { .. })
    }

    /// Journal severity. Rejections are warnings; everything else is info.
    pub const fn level(self) -> Level {
        match self {
            Event::Rejected { .. } => Level::Warn,
            _ => Level::Info,
        }
    }
}

/// Fixed-capacity event batch returned by `apply`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
        let mut log = EventLog::new();

        match intent {
            Intent::NewMatch { seed, rounds } => {
                // Re-initialising from any phase is allowed, but only for a
                // playable round count. Reject before touching any field.
                if rounds == 0 || rounds > 9 {
                    log.push(Event::Rejected {
                        reason: RejectReason::BadRounds,
                    });
                    return log;
                }

                self.phase = Phase::Playing;
                self.round = 1;
                self.rounds = rounds;
                self.seed = seed;
                self.wins = 0;
                self.losses = 0;
                self.draws = 0;
                self.moves_this_round = 0;
                self.commitment = crate::hash::Fnv1a64::OFFSET_BASIS;
                self.commit(&mut log, Event::MatchStarted { seed, rounds });
            }
            Intent::PlayMove { mv } => {
                match self.phase {
                    Phase::Idle => {
                        log.push(Event::Rejected {
                            reason: RejectReason::NoMatch,
                        });
                        return log;
                    }
                    Phase::MatchOver => {
                        log.push(Event::Rejected {
                            reason: RejectReason::MatchOver,
                        });
                        return log;
                    }
                    Phase::Playing => {}
                }

                // One player move per round. A second move is out of turn and
                // must not disturb state (including the commitment).
                if self.moves_this_round != 0 {
                    log.push(Event::Rejected {
                        reason: RejectReason::OutOfTurn,
                    });
                    return log;
                }

                let round = self.round;
                let ai = crate::ai::ai_move(self.seed, round);
                let outcome = outcome_for(mv, ai);

                match outcome {
                    Outcome::Win => self.wins += 1,
                    Outcome::Loss => self.losses += 1,
                    Outcome::Draw => self.draws += 1,
                }
                self.moves_this_round = 1;

                self.commit(&mut log, Event::MoveAccepted { round, mv });
                self.commit(&mut log, Event::AiMoved { round, mv: ai });
                self.commit(
                    &mut log,
                    Event::RoundResolved {
                        round,
                        outcome,
                        wins: self.wins,
                        losses: self.losses,
                        draws: self.draws,
                    },
                );

                if round >= self.rounds {
                    // `match_over.hash` is the commitment *before* this line.
                    let hash = self.commitment;
                    self.phase = Phase::MatchOver;
                    log.push(Event::MatchOver {
                        wins: self.wins,
                        losses: self.losses,
                        draws: self.draws,
                        hash,
                    });
                } else {
                    self.round = round + 1;
                    self.moves_this_round = 0;
                }
            }
            Intent::Reset => {
                // Host convenience, not a game event: no log and no commitment.
                // The seed is left as configured; `NewMatch` always sets it.
                self.phase = Phase::Idle;
                self.round = 0;
                self.rounds = 5;
                self.wins = 0;
                self.losses = 0;
                self.draws = 0;
                self.moves_this_round = 0;
                self.commitment = crate::hash::Fnv1a64::OFFSET_BASIS;
            }
        }

        log
    }

    /// Append `event` to the log and, when it is committed, fold its canonical
    /// JSON plus a newline into `self.commitment`.
    fn commit(&mut self, log: &mut EventLog, event: Event) {
        if event.is_committed() {
            // The longest canonical event is well under 256 bytes; a fixed
            // buffer keeps this allocation-free and `no_std`.
            let mut buf = [0u8; 256];
            if let Some(len) = crate::wire::write_event_json(&mut buf, event) {
                self.commitment = fold_bytes(self.commitment, &buf[..len]);
                self.commitment = fold_bytes(self.commitment, b"\n");
            } else {
                debug_assert!(false, "canonical event did not fit in 256 bytes");
            }
        }
        log.push(event);
    }
}

/// Outcome of `player` against `ai`.
fn outcome_for(player: Move, ai: Move) -> Outcome {
    if player.beats(ai) {
        Outcome::Win
    } else if ai.beats(player) {
        Outcome::Loss
    } else {
        Outcome::Draw
    }
}

/// Continue an FNV-1a 64 running state over `bytes`.
fn fold_bytes(state: u64, bytes: &[u8]) -> u64 {
    let mut hash = state;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(crate::hash::Fnv1a64::PRIME);
    }
    hash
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::Fnv1a64;
    use crate::wire::write_event_json;
    use std::vec::Vec;

    const MOVES: [Move; 5] = [
        Move::Rock,
        Move::Paper,
        Move::Scissors,
        Move::Rock,
        Move::Paper,
    ];

    fn run_match(seed: u64, moves: &[Move]) -> (State, Vec<EventLog>) {
        let mut state = State::new();
        let mut logs = Vec::with_capacity(moves.len() + 1);
        logs.push(state.apply(Intent::NewMatch {
            seed,
            rounds: moves.len() as u8,
        }));
        for &mv in moves {
            logs.push(state.apply(Intent::PlayMove { mv }));
        }
        (state, logs)
    }

    fn flatten(logs: &[EventLog]) -> Vec<Event> {
        logs.iter().flat_map(|log| log.iter()).collect()
    }

    /// Recompute the commitment independently from the emitted event stream.
    fn recompute_commitment(events: &[Event]) -> u64 {
        let mut hash = Fnv1a64::new();
        let mut buf = [0u8; 256];
        for &event in events {
            if !event.is_committed() {
                continue;
            }
            let len = write_event_json(&mut buf, event).expect("event fits");
            hash.write(&buf[..len]);
            hash.write(b"\n");
        }
        hash.finish()
    }

    #[test]
    fn full_match_is_deterministic() {
        let (a, logs_a) = run_match(42, &MOVES);
        let (b, logs_b) = run_match(42, &MOVES);

        assert_eq!(logs_a, logs_b);
        assert_eq!(flatten(&logs_a), flatten(&logs_b));
        assert_eq!(a.hash(), b.hash());
        assert_eq!(a.phase, Phase::MatchOver);
        assert_eq!(a.round, 5);
        assert_eq!(a.moves_this_round, 1);
        assert_eq!(a.wins + a.losses + a.draws, 5);
        // 1 match_started + 5 rounds * 3 events + 1 match_over.
        assert_eq!(flatten(&logs_a).len(), 17);
    }

    #[test]
    fn basic_scenario_hash_is_stable() {
        // Regression: the ABI v2 journal must not move the legacy hash.
        let (state, _) = run_match(42, &MOVES);
        assert_eq!(state.hash(), 0x48f2_082f_6ae6_0e09);
    }

    #[test]
    fn commitment_matches_independent_rehash() {
        let (state, logs) = run_match(42, &MOVES);
        let events = flatten(&logs);
        let expected = recompute_commitment(&events);
        assert_eq!(state.hash(), expected);

        let match_over = *events.last().unwrap();
        match match_over {
            Event::MatchOver { hash, .. } => assert_eq!(hash, expected),
            other => panic!("expected match_over, got {other:?}"),
        }
    }

    #[test]
    fn rejection_paths_leave_state_byte_identical() {
        // No match.
        let mut state = State::new();
        let before = state;
        let log = state.apply(Intent::PlayMove { mv: Move::Rock });
        assert_eq!(state, before);
        assert_eq!(
            log.get(0),
            Some(Event::Rejected {
                reason: RejectReason::NoMatch
            })
        );
        assert_eq!(log.len(), 1);

        // Bad rounds, from idle and from a live match.
        for rounds in [0u8, 10] {
            let before = state;
            let log = state.apply(Intent::NewMatch { seed: 1, rounds });
            assert_eq!(state, before);
            assert_eq!(
                log.get(0),
                Some(Event::Rejected {
                    reason: RejectReason::BadRounds
                })
            );
            assert_eq!(log.len(), 1);
        }

        state.apply(Intent::NewMatch { seed: 5, rounds: 5 });

        for rounds in [0u8, 10] {
            let before = state;
            let log = state.apply(Intent::NewMatch { seed: 1, rounds });
            assert_eq!(state, before);
            assert_eq!(
                log.get(0),
                Some(Event::Rejected {
                    reason: RejectReason::BadRounds
                })
            );
        }

        // Second move in a round. `apply` resolves a round atomically, so this
        // condition is only observable through a restored/manual state with the
        // public latch set; it must still reject transactionally.
        let mut latched = State::new();
        latched.phase = Phase::Playing;
        latched.round = 2;
        latched.rounds = 5;
        latched.seed = 5;
        latched.moves_this_round = 1;
        let before = latched;
        let log = latched.apply(Intent::PlayMove { mv: Move::Paper });
        assert_eq!(latched, before);
        assert_eq!(
            log.get(0),
            Some(Event::Rejected {
                reason: RejectReason::OutOfTurn
            })
        );
        assert_eq!(log.len(), 1);

        // Move after the match is over.
        for _ in 0..5 {
            state.apply(Intent::PlayMove { mv: Move::Rock });
        }
        assert_eq!(state.phase, Phase::MatchOver);
        let before = state;
        let log = state.apply(Intent::PlayMove { mv: Move::Paper });
        assert_eq!(state, before);
        assert_eq!(
            log.get(0),
            Some(Event::Rejected {
                reason: RejectReason::MatchOver
            })
        );
        assert_eq!(log.len(), 1);
    }

    #[test]
    fn event_levels_are_info_except_rejections() {
        assert_eq!(Level::Info.as_str(), "info");
        assert_eq!(Level::Warn.as_str(), "warn");
        assert_eq!(Level::Diag.as_str(), "diag");

        assert_eq!(
            Event::Rejected {
                reason: RejectReason::NoMatch
            }
            .level(),
            Level::Warn
        );
        for event in [
            Event::MatchStarted { seed: 1, rounds: 5 },
            Event::MoveAccepted {
                round: 1,
                mv: Move::Rock,
            },
            Event::AiMoved {
                round: 1,
                mv: Move::Paper,
            },
            Event::RoundResolved {
                round: 1,
                outcome: Outcome::Draw,
                wins: 0,
                losses: 0,
                draws: 1,
            },
            Event::MatchOver {
                wins: 0,
                losses: 0,
                draws: 1,
                hash: 0,
            },
        ] {
            assert_eq!(event.level(), Level::Info);
        }
    }

    #[test]
    fn outcome_table_is_complete() {
        use Move::{Paper, Rock, Scissors};

        assert_eq!(outcome_for(Rock, Scissors), Outcome::Win);
        assert_eq!(outcome_for(Scissors, Paper), Outcome::Win);
        assert_eq!(outcome_for(Paper, Rock), Outcome::Win);

        assert_eq!(outcome_for(Rock, Paper), Outcome::Loss);
        assert_eq!(outcome_for(Paper, Scissors), Outcome::Loss);
        assert_eq!(outcome_for(Scissors, Rock), Outcome::Loss);

        for mv in [Rock, Paper, Scissors] {
            assert_eq!(outcome_for(mv, mv), Outcome::Draw);
        }
    }

    #[test]
    fn score_and_events_track_each_round() {
        let mut state = State::new();
        let start = state.apply(Intent::NewMatch {
            seed: 123,
            rounds: 5,
        });
        assert_eq!(
            start.get(0),
            Some(Event::MatchStarted {
                seed: 123,
                rounds: 5
            })
        );

        let mut wins = 0u8;
        let mut losses = 0u8;
        let mut draws = 0u8;

        for (index, &player) in MOVES.iter().enumerate() {
            let round = index as u8 + 1;
            let ai = crate::ai::ai_move(123, round);
            let outcome = outcome_for(player, ai);
            match outcome {
                Outcome::Win => wins += 1,
                Outcome::Loss => losses += 1,
                Outcome::Draw => draws += 1,
            }

            let log = state.apply(Intent::PlayMove { mv: player });
            assert_eq!(log.get(0), Some(Event::MoveAccepted { round, mv: player }));
            assert_eq!(log.get(1), Some(Event::AiMoved { round, mv: ai }));
            assert_eq!(
                log.get(2),
                Some(Event::RoundResolved {
                    round,
                    outcome,
                    wins,
                    losses,
                    draws,
                })
            );
            assert_eq!(
                (state.wins, state.losses, state.draws),
                (wins, losses, draws)
            );
        }
    }

    #[test]
    fn match_over_hash_is_commitment_before_match_over() {
        let mut state = State::new();
        state.apply(Intent::NewMatch { seed: 7, rounds: 5 });

        for round in 1..=5u8 {
            let log = state.apply(Intent::PlayMove { mv: Move::Paper });
            if round < 5 {
                assert_eq!(state.phase, Phase::Playing);
                assert_eq!(state.round, round + 1);
                assert_eq!(state.moves_this_round, 0);
                assert_eq!(log.len(), 3);
            } else {
                assert_eq!(state.phase, Phase::MatchOver);
                assert_eq!(state.round, 5);
                assert_eq!(log.len(), 4);
                match log.get(3) {
                    Some(Event::MatchOver { hash, .. }) => {
                        assert_eq!(hash, state.hash());
                        assert_eq!(hash, state.commitment);
                        assert_ne!(hash, Fnv1a64::OFFSET_BASIS);
                    }
                    other => panic!("expected match_over, got {other:?}"),
                }
            }
        }
    }

    #[test]
    fn snapshot_restore_continues_same_suffix() {
        let mut state = State::new();
        state.apply(Intent::NewMatch {
            seed: 99,
            rounds: 5,
        });
        state.apply(Intent::PlayMove { mv: Move::Rock });
        state.apply(Intent::PlayMove { mv: Move::Paper });

        let snapshot = state.snapshot();
        let mut restored = State::new();
        restored.restore(snapshot);
        assert_eq!(restored, snapshot);

        let suffix = [Move::Scissors, Move::Rock, Move::Paper];
        let mut original_events = Vec::new();
        for mv in suffix {
            original_events.extend(state.apply(Intent::PlayMove { mv }).iter());
        }
        let mut restored_events = Vec::new();
        for mv in suffix {
            restored_events.extend(restored.apply(Intent::PlayMove { mv }).iter());
        }

        assert_eq!(original_events, restored_events);
        assert_eq!(state, restored);
        assert_eq!(state.hash(), restored.hash());
        assert_eq!(state.phase, Phase::MatchOver);
    }

    #[test]
    fn new_match_reinitialises_from_any_phase() {
        let mut state = State::new();
        state.apply(Intent::NewMatch { seed: 1, rounds: 3 });
        state.apply(Intent::PlayMove { mv: Move::Rock });
        state.apply(Intent::PlayMove { mv: Move::Paper });

        let log = state.apply(Intent::NewMatch { seed: 2, rounds: 2 });
        assert_eq!(log.get(0), Some(Event::MatchStarted { seed: 2, rounds: 2 }));
        assert_eq!(state.phase, Phase::Playing);
        assert_eq!(state.round, 1);
        assert_eq!(state.rounds, 2);
        assert_eq!(state.seed, 2);
        assert_eq!((state.wins, state.losses, state.draws), (0, 0, 0));
        assert_eq!(state.moves_this_round, 0);
        assert_ne!(state.commitment, Fnv1a64::OFFSET_BASIS);
    }

    #[test]
    fn reset_returns_to_idle_without_events() {
        let mut state = State::new();
        state.apply(Intent::NewMatch {
            seed: 123,
            rounds: 3,
        });
        state.apply(Intent::PlayMove { mv: Move::Rock });

        let log = state.apply(Intent::Reset);
        assert!(log.is_empty());
        assert_eq!(state.phase, Phase::Idle);
        assert_eq!(state.round, 0);
        assert_eq!(state.rounds, 5);
        assert_eq!((state.wins, state.losses, state.draws), (0, 0, 0));
        assert_eq!(state.moves_this_round, 0);
        assert_eq!(state.commitment, Fnv1a64::OFFSET_BASIS);
    }
}
