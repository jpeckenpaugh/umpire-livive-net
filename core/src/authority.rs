//! Authority: pure game state plus the observer-only event journal.

use crate::journal::EventJournal;
use crate::state::{EventLog, Intent, State};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Authority {
    state: State,
    journal: EventJournal,
}

impl Authority {
    pub const fn new() -> Self {
        Self {
            state: State::new(),
            journal: EventJournal::new(),
        }
    }

    /// Apply one intent, journaling every emitted event in order. The journal
    /// never feeds back into the commitment.
    pub fn apply(&mut self, intent: Intent) -> EventLog {
        let log = self.state.apply(intent);
        for event in log.iter() {
            self.journal.push(event);
        }
        if matches!(intent, Intent::Reset) {
            self.journal.clear();
        }
        log
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn journal(&self) -> &EventJournal {
        &self.journal
    }

    /// Journal an adapter-generated event (for example a wire-level parse
    /// failure) without mutating game state. Use sparingly: the authority's own
    /// events are recorded by `apply`.
    pub fn record(&mut self, event: crate::state::Event) {
        self.journal.push(event);
    }

    /// Rebuild an authority from restored parts. Prefer `EventJournal::from_events`
    /// to validate the journal before calling this.
    pub const fn from_parts(state: State, journal: EventJournal) -> Self {
        Self { state, journal }
    }

    /// Return to idle: reset game state and clear the journal.
    pub fn reset(&mut self) {
        let _ = self.apply(Intent::Reset);
    }
}

impl Default for Authority {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::JournalEntry;
    use crate::state::{Event, Level, Move, Phase, RejectReason, State};
    use std::vec::Vec;

    const MOVES: [Move; 5] = [
        Move::Rock,
        Move::Paper,
        Move::Scissors,
        Move::Rock,
        Move::Paper,
    ];

    #[test]
    fn apply_journals_every_event_in_order() {
        let mut authority = Authority::new();

        let first = authority.apply(Intent::NewMatch {
            seed: 42,
            rounds: 5,
        });
        assert_eq!(
            authority.journal().get(0),
            Some(JournalEntry {
                seq: 0,
                event: first.get(0).unwrap()
            })
        );
        assert_eq!(authority.journal().len(), 1);

        let second = authority.apply(Intent::PlayMove { mv: Move::Rock });
        assert_eq!(authority.journal().len(), 4);
        for (offset, event) in second.iter().enumerate() {
            assert_eq!(
                authority.journal().get(1 + offset),
                Some(JournalEntry {
                    seq: 1 + offset as u32,
                    event,
                })
            );
        }
        assert_eq!(authority.journal().next_seq(), 4);
    }

    #[test]
    fn rejection_is_journaled_with_warn_level() {
        let mut authority = Authority::new();
        let log = authority.apply(Intent::PlayMove { mv: Move::Rock });

        assert_eq!(log.len(), 1);
        let entry = authority.journal().get(0).unwrap();
        assert_eq!(
            entry.event,
            Event::Rejected {
                reason: RejectReason::NoMatch
            }
        );
        assert_eq!(entry.event.level(), Level::Warn);
        assert_eq!(entry.seq, 0);
    }

    #[test]
    fn reset_intent_clears_state_and_journal() {
        let mut authority = Authority::new();
        authority.apply(Intent::NewMatch { seed: 7, rounds: 5 });
        authority.apply(Intent::PlayMove { mv: Move::Rock });
        assert!(!authority.journal().is_empty());

        let log = authority.apply(Intent::Reset);
        assert!(log.is_empty());
        assert_eq!(authority.state().phase, Phase::Idle);
        assert_eq!(authority.state().round, 0);
        assert!(authority.journal().is_empty());
        assert_eq!(authority.journal().dropped(), 0);
        assert_eq!(authority.journal().next_seq(), 0);
    }

    #[test]
    fn reset_method_matches_reset_intent() {
        let mut authority = Authority::new();
        authority.apply(Intent::NewMatch { seed: 7, rounds: 5 });
        authority.apply(Intent::PlayMove { mv: Move::Rock });

        authority.reset();
        let state = authority.state();
        assert_eq!(state.phase, Phase::Idle);
        assert_eq!(state.round, 0);
        assert_eq!(state.rounds, 5);
        assert_eq!((state.wins, state.losses, state.draws), (0, 0, 0));
        assert_eq!(state.moves_this_round, 0);
        assert_eq!(state.hash(), crate::hash::Fnv1a64::OFFSET_BASIS);
        assert!(authority.journal().is_empty());
        assert_eq!(authority.journal().next_seq(), 0);
    }

    #[test]
    fn authority_matches_bare_state_and_hash() {
        let mut authority = Authority::new();
        let mut bare = State::new();

        let intents = [
            Intent::NewMatch {
                seed: 42,
                rounds: 5,
            },
            Intent::PlayMove { mv: MOVES[0] },
            Intent::PlayMove { mv: MOVES[1] },
            Intent::PlayMove { mv: MOVES[2] },
            Intent::PlayMove { mv: MOVES[3] },
            Intent::PlayMove { mv: MOVES[4] },
        ];

        let mut total_events = 0;
        for intent in intents {
            let journaled = authority.apply(intent);
            let direct = bare.apply(intent);
            assert_eq!(journaled, direct);
            total_events += journaled.len();
        }

        assert_eq!(authority.state(), &bare);
        assert_eq!(authority.state().hash(), bare.hash());
        assert_eq!(authority.state().hash(), 0x48f2_082f_6ae6_0e09);
        assert_eq!(authority.state().phase, Phase::MatchOver);
        // 1 match_started + 5 * 3 round events + 1 match_over.
        assert_eq!(total_events, 17);
        assert_eq!(authority.journal().len(), 17);
        let seqs: Vec<u32> = authority.journal().iter().map(|entry| entry.seq).collect();
        assert_eq!(seqs, (0..17).collect::<Vec<u32>>());
    }

    #[test]
    fn journal_only_holds_the_most_recent_events() {
        let mut authority = Authority::new();
        // 40 consecutive no-match rejections: the ring keeps the last 32.
        for _ in 0..40 {
            authority.apply(Intent::PlayMove { mv: Move::Rock });
        }
        assert_eq!(authority.journal().len(), crate::journal::JOURNAL_CAP);
        assert_eq!(authority.journal().dropped(), 8);
        assert_eq!(authority.journal().get(0).unwrap().seq, 8);
    }

    #[test]
    fn record_and_from_parts_preserve_observer_history() {
        let mut authority = Authority::new();
        authority.apply(Intent::NewMatch { seed: 1, rounds: 5 });
        authority.record(Event::Rejected {
            reason: RejectReason::InvalidMove,
        });
        assert_eq!(authority.journal().len(), 2);

        let snapshot = Authority::from_parts(*authority.state(), *authority.journal());
        assert_eq!(snapshot.state(), authority.state());
        assert_eq!(snapshot.journal(), authority.journal());
        assert_eq!(
            snapshot.journal().get(1).unwrap().event.level(),
            Level::Warn
        );
    }
}
