# UMPIRE RPS-0 — frozen seam (ABI v2)

Status: **interface frozen for RPS-0.** Changing anything here is an ABI break
and requires bumping `ABI_VERSION` and the manifest.

This file is the coordination contract between the workstreams. The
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
scripts/     conformance matrix PM
```

No external crates. `core` is `no_std` (std only for its own unit tests) and
`#![forbid(unsafe_code)]`.

## 2. Core public API

```rust
pub const ABI_VERSION: u32 = 2;
pub const MAX_EVENTS: usize = 16;
pub const JOURNAL_CAP: usize = 32;

pub struct State {              // Copy; pure game state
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
    pub fn apply(&mut self, intent: Intent) -> EventLog;
    pub fn snapshot(&self) -> State;
    pub fn restore(&mut self, snapshot: State);
    pub const fn hash(&self) -> u64;
}

pub enum Intent  { NewMatch { seed: u64, rounds: u8 }, PlayMove { mv: Move }, Reset }
pub enum Move    { Rock, Paper, Scissors }   // as_char / parse / beats
pub enum Outcome { Win, Loss, Draw }
pub enum Event   { MatchStarted, MoveAccepted, AiMoved, RoundResolved, MatchOver, Rejected }
pub enum RejectReason { InvalidMove, OutOfTurn, MatchOver, BadRounds, NoMatch }
pub enum Level   { Info, Warn, Diag }        // as_str -> "info" | "warn" | "diag"

impl Event {
    pub const fn level(self) -> Level;       // Rejected => Warn, else Info
    pub fn is_committed(self) -> bool;       // not Rejected/MatchOver
}

pub struct JournalEntry { pub seq: u32, pub event: Event } // Copy
pub struct EventJournal { /* ring, JOURNAL_CAP=32 */ }
impl EventJournal {
    pub const fn new() -> Self;
    pub fn push(&mut self, event: Event);    // assigns seq, overwrites oldest when full
    pub fn len(&self) -> usize;
    pub fn is_empty(&self) -> bool;
    pub fn dropped(&self) -> u32;
    pub fn next_seq(&self) -> u32;
    pub fn get(&self, index: usize) -> Option<JournalEntry>; // 0 = oldest retained
    pub fn iter(&self) -> impl Iterator<Item = JournalEntry> + '_;
    pub fn clear(&mut self);
    pub fn from_events(events: &[Event], next_seq: u32, dropped: u32) -> Option<Self>;
}

pub struct Authority { /* State + EventJournal */ }
impl Authority {
    pub const fn new() -> Self;
    pub fn apply(&mut self, intent: Intent) -> EventLog; // journals every emitted event
    pub fn state(&self) -> &State;
    pub fn journal(&self) -> &EventJournal;
    pub fn record(&mut self, event: Event);   // adapter-generated (e.g. parse failure)
    pub const fn from_parts(state: State, journal: EventJournal) -> Self;
    pub fn reset(&mut self);                 // idle + empty journal
}

pub fn ai_move(seed: u64, round: u8) -> Move;
pub fn contract_fingerprint() -> u64;
pub fn manifest() -> &'static str;
pub fn help() -> &'static str;
pub fn manual() -> &'static str;

pub fn write_event_json(buf: &mut [u8], event: Event) -> Option<usize>;
pub fn parse_event(line: &[u8]) -> Result<Event, ParseError>;
pub fn parse_intent(line: &[u8]) -> Result<Intent, ParseError>;
```

Rules for `apply` (State):

- `NewMatch` → `MatchStarted`; state becomes `Playing`, `round = 1`,
  `rounds = rounds` (reject `BadRounds` if `rounds == 0 || rounds > 9`).
  `commitment` re-initialised to FNV offset.
- `PlayMove` while `Idle` → `Rejected{NoMatch}`.
- `PlayMove` while `MatchOver` → `Rejected{MatchOver}`.
- `PlayMove` twice in one round → `Rejected{OutOfTurn}` (defensive; see §9).
- Valid move → `MoveAccepted`, `AiMoved`, `RoundResolved`, and `MatchOver`
  when the last round resolves.
- `Reset` → returns to `Idle` with `rounds = 5`; returns an empty log.

Rules for `Authority`:

- `Authority::apply` delegates to `State::apply` and appends **every** emitted
  event to the journal, including rejections. The journal is observer state and
  is never folded into the commitment.
- `Intent::Reset` clears both game state and journal (host convenience).
- `Authority::reset` is the same as applying `Reset`.

## 3. Canonical wire format (JSONL, fixed key order)

One JSON object per line. Whitespace is insignificant on input; output uses
exactly these key names and order.

Intents (`parse_intent`):

```json
{"intent":"new_match","seed":42,"rounds":5}
{"intent":"play_move","move":"R"}
{"intent":"reset"}
```

Events (`write_event_json` / `parse_event`):

```json
{"event":"match_started","seed":42,"rounds":5}
{"event":"move_accepted","round":1,"move":"R"}
{"event":"ai_moved","round":1,"move":"P"}
{"event":"round_resolved","round":1,"result":"LOSS","wins":0,"losses":1,"draws":0}
{"event":"match_over","wins":1,"losses":3,"draws":1,"hash":"0x0123456789abcdef"}
{"event":"rejected","reason":"invalid_move"}
```

- `result` is `WIN` / `LOSS` / `DRAW`.
- `reason` is `invalid_move`, `out_of_turn`, `match_over`, `bad_rounds`,
  `no_match`.
- `hash` is lowercase hex, `0x` + 16 digits, zero-padded.
- Parser policy matches intents: keys may appear in any order, each at most
  once; unknown keys are rejected.

Journal line (introspection; used by `--journal` and `umpire_journal`):

```json
{"seq":0,"level":"info","event":{"event":"match_started","seed":42,"rounds":5}}
{"seq":5,"level":"warn","event":{"event":"rejected","reason":"no_match"}}
```

The nested `event` object is exactly the canonical event JSON above.

## 4. Commitment / hash

```text
commitment = FNV-1a 64 over (canonical JSON of each committed event + "\n")
committed  = every event except `rejected` and `match_over`
```

`match_over.hash` is the commitment **before** the `match_over` line itself.
`State::hash()` returns the same value. The journal is **not** hashed; adding
or clearing journal entries never changes a match hash. This makes a match's
hash depend only on the seed and the accepted moves, not on transport or
introspection.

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
| `umpire_reset() -> ()` | reset authority (game + journal) |
| `umpire_doc(kind: u32) -> i32` | 0 manifest, 1 help, 2 manual; returns bytes |
| `umpire_snapshot() -> i32` | write snapshot JSON v2 to output; returns bytes |
| `umpire_restore(len: u32) -> i32` | restore snapshot from input; 0 ok, negative error |
| `umpire_journal() -> i32` | write retained journal lines to output; returns bytes |
| `umpire_journal_len() -> u32` | retained journal entries |
| `umpire_journal_dropped() -> u32` | entries overwritten by the ring |
| `umpire_journal_clear() -> ()` | clear journal only (game state untouched) |
| `umpire_provenance() -> *const u8` | build provenance string pointer |
| `umpire_provenance_len() -> u32` | build provenance byte length |

`umpire_submit` output is the event JSONL for that intent (zero or more lines,
newline-terminated). Parse errors produce a `rejected` event line at the
adapter boundary, never a panic.

Negative codes: `-1` invalid input, `-2` unknown doc kind, `-3` bad snapshot,
`-4` output overflow.

### Snapshot v2

```json
{"phase":"playing","round":2,"rounds":5,"seed":42,"wins":1,"losses":0,
 "draws":0,"commitment":"0x0123456789abcdef","moves_this_round":0,
 "journal":{"next_seq":5,"dropped":0,"entries":[
   {"event":"match_started","seed":42,"rounds":5},
   {"event":"move_accepted","round":1,"move":"R"},
   {"event":"ai_moved","round":1,"move":"P"},
   {"event":"round_resolved","round":1,"result":"WIN","wins":1,"losses":0,"draws":0}
 ]}}
```

- `entries` are oldest → newest and may be at most 32.
- `seq` is reconstructed as `next_seq - entries.len() + i`.
- Restore validates `entries.len() <= 32` and `next_seq >= entries.len()`.
- A failed restore leaves the authority untouched.
- v1 snapshots (without `journal`) restore with an empty journal.

## 7. Canonical human output (native CLI)

`umpire-cli --seed 42 --moves R,P,S` prints:

```text
RPS_BEGIN 42 5 0x<fingerprint>
ROUND 1 YOU R AI P RESULT LOSS SCORE 0-1-0
...
RPS_END W 1 L 3 D 1 HASH 0x<hash>
```

`--json` writes only canonical event JSONL to **stdout** (the oracle).
`--journal` writes journal wrapper lines to **stderr**, so a JSONL consumer can
pipe stdout without stripping introspection lines; `--level <info|warn|diag>`
filters them. Node `run.mjs` mirrors this: canonical events on stdout, the
`RPS_HASH` trailer and optional journal on stderr. Hosts that render a
transcript (browser) put the journal in a separate panel. `--fingerprint`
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
| core journal tests (seq, ring, labels, hash-excluded) | A |
| native CLI golden hash | B |
| wasm/Node same hash as native | C |
| browser same hash as native | C |
| Python and shell clients same hash | B/C |
| journal matches emitted events, survives snapshot/restore | PM |
| entangled agree / diverging differ / negative rejected | PM |

Run the whole matrix with `./scripts/conformance.sh` (28 checks: fingerprint,
generated docs, per-scenario native/wasm/Python parity, entangled/diverging,
rejections, snapshot replay, journal parity/labels/hash-independence/ring, and
pure stdout streams).

Note: `OutOfTurn` is a defensive invariant. Rounds resolve atomically, so a
second `play_move` through the wire is simply the next round's move; the path
is only reachable via a latched/restored state and is covered by a core test.
