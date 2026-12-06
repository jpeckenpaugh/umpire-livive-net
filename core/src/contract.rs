//! The contract: ABI version, declared shape, and generated documents.
//!
//! `MANIFEST` is the canonical, line-oriented declaration. The contract
//! fingerprint hashes exactly this text, so it identifies shape, not build.
//! `help` and `manual` are projections of the same declared shape.

use crate::hash::fnv1a64;

pub const ABI_VERSION: u32 = 1;

/// Canonical declared shape. Keep this append-only within an ABI version.
pub const MANIFEST: &str = "\
abi umpire-rps 1
authority umpire-core
moves R P S
actions new_match(seed:u64,rounds:u8) play_move(move:R|P|S) reset
states idle playing match_over
events match_started move_accepted ai_moved round_resolved match_over rejected
rejections invalid_move out_of_turn match_over bad_rounds no_match
ai splitmix64(seed^round^purpose_rps_ai)%3
score wins losses draws
commitment fnv1a64(json_event+LF; skips rejected and match_over)
buffers in=4096 out=8192
";

/// Stable fingerprint of the declared shape.
pub fn contract_fingerprint() -> u64 {
    fnv1a64(MANIFEST.as_bytes())
}

/// The manifest, as text.
pub fn manifest() -> &'static str {
    MANIFEST
}

/// Short usage.
pub fn help() -> &'static str {
    "\
umpire-cli --seed <u64> [--rounds <u8>] [--moves R,P,S] [--json]
  Play a deterministic five-round Rock/Paper/Scissors match.
  Intents (JSONL): {\"intent\":\"new_match\",\"seed\":42,\"rounds\":5},
                   {\"intent\":\"play_move\",\"move\":\"R\"},
                   {\"intent\":\"reset\"}
  Players: umpire-cli, umpire.wasm (Node/browser), clients/py, clients/sh.
"
}

/// Manual: rules, actions, events, policy, provenance, replay.
pub fn manual() -> &'static str {
    "\
UMPIRE RPS-0 manual
===================

The rules own the game; clients only play. umpire-core is the single
authority for a five-round Rock/Paper/Scissors match.

Moves: R (rock) beats S; S (scissors) beats P; P (paper) beats R; equal draws.

Intents
  new_match(seed:u64, rounds:u8)  start a match; rounds defaults to 5
  play_move(move:R|P|S)           play one move for the current round
  reset                           return to idle

Events (canonical JSONL)
  match_started
  move_accepted
  ai_moved
  round_resolved
  match_over
  rejected

AI: ai = splitmix64(seed ^ round ^ PURPOSE_RPS_AI) % 3, with
PURPOSE_RPS_AI = 0x5250535f41495f31. Same seed and round always give the
same move; there is no draw order and no ambient randomness.

Commitment: FNV-1a 64 over each canonical JSON event line plus a newline,
excluding `rejected` (no mutation) and `match_over` (which carries it).
The match_over hash therefore commits to the events that produced it.

Replay: (ABI version, contract fingerprint, seed, rounds, intent transcript)
reproduces the event log and hash exactly.

Provenance: the contract fingerprint covers declared shape only. Build
identity (source commit, rustc, target, profile) is recorded by build.rs.
"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_is_stable() {
        assert_eq!(contract_fingerprint(), fnv1a64(MANIFEST.as_bytes()));
        assert_ne!(contract_fingerprint(), 0);
    }

    #[test]
    fn documents_mention_the_actions() {
        for doc in [manifest(), help(), manual()] {
            assert!(doc.contains("play_move"));
        }
    }
}
