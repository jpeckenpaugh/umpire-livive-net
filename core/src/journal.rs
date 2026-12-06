//! Fixed-capacity event journal (introspection ring).
//!
//! The journal is observer state: entries are never folded into the match
//! commitment, so adding, overwriting, or clearing them cannot change a hash.

use crate::state::Event;

pub const JOURNAL_CAP: usize = 32;

/// One retained journal entry: its emission sequence number and event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JournalEntry {
    pub seq: u32,
    pub event: Event,
}

/// Ring buffer of the most recent events, oldest retained first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventJournal {
    entries: [Option<JournalEntry>; JOURNAL_CAP],
    start: usize,
    len: usize,
    next_seq: u32,
    dropped: u32,
}

impl EventJournal {
    pub const fn new() -> Self {
        Self {
            entries: [None; JOURNAL_CAP],
            start: 0,
            len: 0,
            next_seq: 0,
            dropped: 0,
        }
    }

    /// Append one event, assigning it the current sequence number. When the
    /// ring is full the oldest retained entry is overwritten and counted as
    /// dropped.
    pub fn push(&mut self, event: Event) {
        let entry = JournalEntry {
            seq: self.next_seq,
            event,
        };

        if self.len == JOURNAL_CAP {
            // Overwrite the oldest slot and advance the ring origin.
            self.entries[self.start] = Some(entry);
            self.start = (self.start + 1) % JOURNAL_CAP;
            self.dropped = self.dropped.wrapping_add(1);
        } else {
            let index = (self.start + self.len) % JOURNAL_CAP;
            self.entries[index] = Some(entry);
            self.len += 1;
        }

        self.next_seq = self.next_seq.wrapping_add(1);
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub const fn dropped(&self) -> u32 {
        self.dropped
    }

    pub const fn next_seq(&self) -> u32 {
        self.next_seq
    }

    /// Entry by retained position: `0` is the oldest entry still in the ring.
    pub fn get(&self, index: usize) -> Option<JournalEntry> {
        if index >= self.len {
            return None;
        }
        self.entries[(self.start + index) % JOURNAL_CAP]
    }

    /// Retained entries, oldest to newest.
    pub fn iter(&self) -> impl Iterator<Item = JournalEntry> + '_ {
        (0..self.len).filter_map(move |index| self.get(index))
    }

    /// Drop every retained entry and reset the sequence counters.
    pub fn clear(&mut self) {
        self.entries = [None; JOURNAL_CAP];
        self.start = 0;
        self.len = 0;
        self.next_seq = 0;
        self.dropped = 0;
    }

    /// Rebuild a journal from oldest-to-newest events, as used by snapshot
    /// restore. Sequence numbers are reconstructed as
    /// `next_seq - events.len() + i`.
    pub fn from_events(events: &[Event], next_seq: u32, dropped: u32) -> Option<Self> {
        let len = events.len();
        if len > JOURNAL_CAP {
            return None;
        }
        let len_u32 = len as u32;
        if next_seq < len_u32 {
            return None;
        }

        let base = next_seq - len_u32;
        let mut entries = [None; JOURNAL_CAP];
        for (index, &event) in events.iter().enumerate() {
            entries[index] = Some(JournalEntry {
                seq: base + index as u32,
                event,
            });
        }

        Some(Self {
            entries,
            start: 0,
            len,
            next_seq,
            dropped,
        })
    }
}

impl Default for EventJournal {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Move, RejectReason};
    use std::vec::Vec;

    fn event(index: u8) -> Event {
        Event::MoveAccepted {
            round: index % 9 + 1,
            mv: Move::Rock,
        }
    }

    #[test]
    fn push_assigns_sequence_numbers_in_order() {
        let mut journal = EventJournal::new();
        assert!(journal.is_empty());
        assert_eq!(journal.len(), 0);
        assert_eq!(journal.next_seq(), 0);
        assert_eq!(journal.get(0), None);

        journal.push(event(0));
        journal.push(event(1));
        journal.push(event(2));

        assert_eq!(journal.len(), 3);
        assert!(!journal.is_empty());
        assert_eq!(journal.next_seq(), 3);
        assert_eq!(journal.dropped(), 0);
        for index in 0..3 {
            let entry = journal.get(index).unwrap();
            assert_eq!(entry.seq, index as u32);
            assert_eq!(entry.event, event(index as u8));
        }
        assert_eq!(journal.get(3), None);
    }

    #[test]
    fn ring_overwrites_oldest_and_counts_dropped() {
        let mut journal = EventJournal::new();
        for index in 0..40u8 {
            journal.push(event(index));
        }

        assert_eq!(journal.len(), JOURNAL_CAP);
        assert_eq!(journal.dropped(), 8);
        assert_eq!(journal.next_seq(), 40);
        assert_eq!(journal.get(0).unwrap().seq, 8);
        assert_eq!(journal.get(0).unwrap().event, event(8));
        assert_eq!(journal.get(31).unwrap().seq, 39);
        assert_eq!(journal.get(31).unwrap().event, event(39));
        assert_eq!(journal.get(32), None);

        let seqs: Vec<u32> = journal.iter().map(|entry| entry.seq).collect();
        assert_eq!(seqs, (8..40).collect::<Vec<u32>>());
    }

    #[test]
    fn clear_resets_entries_and_counters() {
        let mut journal = EventJournal::new();
        for index in 0..40u8 {
            journal.push(event(index));
        }
        journal.clear();

        assert!(journal.is_empty());
        assert_eq!(journal.len(), 0);
        assert_eq!(journal.dropped(), 0);
        assert_eq!(journal.next_seq(), 0);
        assert_eq!(journal.get(0), None);
        assert_eq!(journal.iter().count(), 0);

        journal.push(Event::Rejected {
            reason: RejectReason::NoMatch,
        });
        assert_eq!(journal.get(0).unwrap().seq, 0);
    }

    #[test]
    fn from_events_round_trips_sequence_numbers() {
        let events: Vec<Event> = (0..5u8).map(event).collect();
        let journal = EventJournal::from_events(&events, 10, 2).unwrap();

        assert_eq!(journal.len(), 5);
        assert_eq!(journal.next_seq(), 10);
        assert_eq!(journal.dropped(), 2);
        for (index, &expected) in events.iter().enumerate() {
            let entry = journal.get(index).unwrap();
            assert_eq!(entry.seq, 5 + index as u32);
            assert_eq!(entry.event, expected);
        }
        assert_eq!(journal.get(5), None);

        let seqs: Vec<u32> = journal.iter().map(|entry| entry.seq).collect();
        assert_eq!(seqs, vec![5, 6, 7, 8, 9]);
    }

    #[test]
    fn from_events_validates_bounds() {
        let too_many = vec![event(0); JOURNAL_CAP + 1];
        assert_eq!(EventJournal::from_events(&too_many, 33, 0), None);

        let events: Vec<Event> = (0..5u8).map(event).collect();
        assert_eq!(EventJournal::from_events(&events, 4, 0), None);
        assert!(EventJournal::from_events(&events, 5, 0).is_some());
        assert!(EventJournal::from_events(&[], 0, 0).is_some());
    }
}
