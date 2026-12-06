# UMPIRE RPS-0 — frozen seam (ABI v1)

Status: **interface frozen for RPS-0.** Changing anything here is an ABI break
and requires bumping `ABI_VERSION` and the manifest.

This file is the coordination contract between the three workstreams. The
implementation of everything below lives in `core/`; adapters must import it
rather than duplicating rules or formatting.

## 1. Layout and ownership

```text
core/        authority          workstream A
cli/         native host        workstream B
scenarios/   intent transcripts workstream B
expected/    golden oracles     workstream B
clients/sh/  shell host         workstream B
wasm/        wasm adapter       workstream C
web/         browser host       workstream C
clients/js/  Node host          workstream C
clients/py/  Python host        workstream C
```

No external crates. `core` is `no_std` (std only for its own unit tests) and
`#![forbid(unsafe_code)]`.

## 2. Core public API

```rust
pub const ABI_VERSION: u32 = 1;
pub const MAX_EVENTS: usize = 16;

pub struct State {              // Copy; all fields public
    pub phase: Phase,           // Idle | Playing | MatchOver
    pub round: u8,              // 1-based; 0 while idle
    pub rounds: u8,             // default 5
    pub seed: u64,
    pub wins: u8,
    pub losses: u8,
    pub draws: u8,
    pub commitment: u64,        // running hash (see §4)
    pub moves_this_round: u8,   // 0 until the player moves
}

impl State {
    pub const fn new() -> Self;
    pub fn apply(&mut self, intent: Intent) -> EventLog; // transactional
    pub fn snapshot(&self) -> State;
    pub fn restore(&mut self, snapshot: State);
    pub const fn hash(&self) -> u64;
}

pub enum Intent  { NewMatch { seed: u64, rounds: u8 }, PlayMove { mv: Move }, Reset }
pub enum Move    { Rock, Paper, Scissors }   // as_char / parse / beats
pub enum Outcome { Win, Loss, Draw }
pub enum Event   { MatchStarted, MoveAccepted, AiMoved, RoundResolved, MatchOver, Rejected }
pub enum RejectReason { InvalidMove, OutOfTurn, MatchOver, BadRounds, NoMatch }

pub struct EventLog<16> { /* new, push, len, is_empty, get, iter */ }

pub fn ai_move(seed: u64, round: u8) -> Move;
pub fn contract_fingerprint() -> u64;
pub fn manifest() -> &'static str;
pub fn help() -> &'static str;
pub fn manual() -> &'static str;

pub fn write_event_json(buf: &mut [u8], event: Event) -> Option<usize>;
pub fn parse_intent(line: &[u8]) -> Result<Intent, ParseError>;
```

Rules for `apply`:

- `NewMatch` → `MatchStarted`; state becomes `Playing`, `round = 1`,
  `rounds = rounds` (reject `BadRounds` if `rounds == 0 || rounds > 9`).
  `commitment` re-initialised to FNV offset.
- `PlayMove` while `Idle` → `Rejected{NoMatch}`.
- `PlayMove` while `MatchOver` → `Rejected{MatchOver}`.
- `PlayMove` twice in one round → `Rejected{OutOfTurn}`.
- Any move besides R/P/S cannot be constructed by `Move`; a wire-level bad
  token is `Rejected{InvalidMove}`.
- Valid move → `MoveAccepted`, `AiMoved`, `RoundResolved`, and `MatchOver`
  when the last round resolves.
- `Reset` → returns to `Idle` with `rounds = 5`; returns an empty log. Reset is
  a host convenience, not a game event.
- Rejections never mutate state and are never committed.

## 3. Canonical wire format (JSONL, fixed key order)

One JSON object per line. Whitespace is insignificant on input; output uses
exactly these key names and order.

Intents (`parse_intent`):

```json
{"intent":"new_match","seed":42,"rounds":5}
{"intent":"play_move","move":"R"}
{"intent":"reset"}
```

Events (`write_event_json`):

```json
{"event":"match_started","seed":42,"rounds":5}
{"event":"move_accepted","round":1,"move":"R"}
{"event":"ai_moved","round":1,"move":"P"}
{"event":"round_resolved","round":1,"result":"LOSS","wins":0,"losses":1,"draws":0}
{"event":"match_over","wins":1,"losses":3,"draws":1,"hash":"0x0123456789abcdef"}
{"event":"rejected","reason":"invalid_move"}
```

- `result` is `WIN` / `LOSS` / `DRAW`.
- `reason` is one of `invalid_move`, `out_of_turn`, `match_over`,
  `bad_rounds`, `no_match`.
- `hash` is lowercase hex, `0x` + 16 digits, zero-padded.

## 4. Commitment / hash

```text
commitment = FNV-1a 64 over (canonical JSON of each committed event + "\n")
committed  = every event except `rejected` and `match_over`
```

`match_over.hash` is the commitment **before** the `match_over` line itself.
`State::hash()` returns the same value. This makes a match's hash depend only
on the seed and the accepted moves, not on transport.

## 5. Contract fingerprint

`contract_fingerprint()` = FNV-1a 64 of `MANIFEST`'s exact bytes. The manifest
contains declared shape only (no commit, rustc, target, or profile). Build
identity belongs in generated provenance.

## 6. Wasm ABI (`umpire.wasm`)

All buffers are static; no allocator, no imports. Pointers are wasm32 offsets.

| Export | Meaning |
|---|---|
| `umpire_abi_version() -> u32` | `ABI_VERSION` |
| `umpire_fingerprint_lo()/hi() -> u32` | 64-bit fingerprint split |
| `umpire_in_ptr() -> *mut u8` | input buffer |
| `umpire_in_cap() -> u32` | input capacity (4096) |
| `umpire_out_ptr() -> *const u8` | output buffer |
| `umpire_out_len() -> u32` | bytes currently in output |
| `umpire_submit(len: u32) -> i32` | apply one intent line; returns output bytes or negative error |
| `umpire_reset() -> ()` | reset authority |
| `umpire_doc(kind: u32) -> i32` | 0 manifest, 1 help, 2 manual; returns bytes |
| `umpire_snapshot() -> i32` | write snapshot JSON to output; returns bytes |
| `umpire_restore(len: u32) -> i32` | restore snapshot from input; 0 ok, negative error |
| `umpire_provenance() -> *const u8` | build provenance string pointer |
| `umpire_provenance_len() -> u32` | build provenance byte length |

`umpire_submit` output is the event JSONL for that intent (zero or more lines,
newline-terminated). Parse errors produce a `rejected` event line at the
adapter boundary, never a panic.

Negative codes: `-1` invalid input, `-2` unknown doc kind, `-3` bad snapshot,
`-4` output overflow.

## 7. Canonical human output (native CLI)

`umpire-cli --seed 42 --moves R,P,S` prints:

```text
RPS_BEGIN 42 5 0x<fingerprint>
ROUND 1 YOU R AI P RESULT LOSS SCORE 0-1-0
...
RPS_END W 1 L 3 D 1 HASH 0x<hash>
```

`--json` prints only the canonical event JSONL (the oracle). `--fingerprint`
prints the contract fingerprint. Human text is secondary and never used for
conformance.

## 8. Golden scenarios

`scenarios/*.jsonl` are intent transcripts executed by every host. `expected/`
holds the oracle for each: `<name>.events` (canonical JSONL) and `<name>.hash`
(`0x…`, one line). The native core produces the oracle; every other client must
match it byte for byte.

Required scenarios: `basic`, `entangled_a`, `entangled_b` (same seed/moves as
`a`), `diverging` (distinct seed), `negative` (invalid/out-of-turn/duplicate).

## 9. Conformance matrix

| Check | Owner |
|---|---|
| core unit tests (rules, score, AI, replay, snapshot) | A |
| native CLI golden hash | B |
| wasm/Node same hash as native | C |
| browser same hash as native | C |
| Python and shell clients same hash | B/C |
| entangled agree / diverging differ / negative rejected | PM |

Run the whole matrix with `./scripts/conformance.sh` (22 checks: fingerprint,
generated docs, per-scenario native/wasm/Python parity, entangled/diverging,
rejections, snapshot replay, malformed snapshot).
