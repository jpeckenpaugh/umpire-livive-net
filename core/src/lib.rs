//! UMPIRE RPS-0 authority.
//!
//! The rules own the game; clients only play. This crate is the single
//! authority for a deterministic five-round Rock/Paper/Scissors match. It has
//! no I/O, no wall clock, and no ambient randomness.
//!
//! Wire format (canonical JSONL) lives in [`wire`]; see `docs/ABI.md`.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

pub mod ai;
pub mod authority;
pub mod contract;
pub mod hash;
pub mod journal;
pub mod state;
pub mod wire;

pub use ai::ai_move;
pub use authority::Authority;
pub use contract::{contract_fingerprint, help, manifest, manual, ABI_VERSION};
pub use hash::Fnv1a64;
pub use journal::{EventJournal, JournalEntry, JOURNAL_CAP};
pub use state::{
    Event, EventLog, Intent, Level, Move, Outcome, Phase, RejectReason, State, MAX_EVENTS,
};
pub use wire::{parse_event, parse_intent, write_event_json, write_journal_line, ParseError};
