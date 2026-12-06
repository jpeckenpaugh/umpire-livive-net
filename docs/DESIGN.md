# UMPIRE — RPS-0 design

**UMPIRE** — *Unified Model for Playable Intent, Replay, and Evaluation*.
**Status:** RPS-0 implemented. The design below is the shipped shape; see
`docs/ABI.md` for the frozen interface and `README.md` for commands.
**Scope:** a deterministic five-round Rock/Paper/Scissors authority, its contract,
manual, provenance, and thin clients.

## One-line frame

The rules own the game; clients only play.

UMPIRE is a contained Rust `no_std` state machine that is the single authority
for rules, scoring, AI, replay, and canonical events. Native, wasm, browser,
Python, and shell clients submit intents and render events; they do not
reimplement the game.

## What RPS-0 proves

1. A pure `no_std` core can own the rules, AI, score, snapshots, and replay.
2. One authority can serve native Rust, wasm/Node, browser, Python, and shell
   clients.
3. A pinned seed plus an intent transcript produces a stable event log and hash.
4. The contract, manifest, manual, and provenance are generated from the same
   declarations used for dispatch.
5. Entangled clients (same seed/inputs) agree; diverging clients (distinct
   streams) have distinct commitments.
6. Invalid intents, out-of-turn moves, and fingerprint/ABI mismatches fail
   explicitly.

## Architecture

```text
umpire-core (no_std)
  Authority { State, EventJournal }
  Intent, Event, CONTRACT, Level
  apply, snapshot, restore, hash, journal
  seeded AI PRF; no I/O, no wall clock

umpire-cli (native host)
  text + JSONL; journal + level filters; golden scenarios

umpire-wasm (no_std ABI adapter)
  exports, static buffers, manifest/help/manual/report
  journal exports, snapshot v2, build.rs provenance

umpire.wasm
  compiled core + adapter

web/ + clients/{js,py,sh}
  load the authority, submit intents, render events
  no rules
```

## Repository shape (shipped)

```text
Cargo.toml                 workspace
core/                      umpire-core authority + journal
cli/                       umpire-cli native host
wasm/                      umpire-wasm ABI adapter
web/                       minimal browser client
clients/
  sh/minimal.sh
  js/umpire.mjs, run.mjs, test.mjs
  py/run.py
scenarios/                 intent transcripts
expected/                  oracle events + hashes
scripts/                   conformance matrix
Makefile                   common commands (`make help`)
docs/                      DESIGN, ABI, JOURNAL, CONTEXT
```

## Rules and state

- Five rounds; score by wins/losses/draws.
- Moves: `R`, `P`, `S`.
- Outcome: rock beats scissors, scissors beats paper, paper beats rock.
- Invalid move or out-of-turn intent: `Rejected`, state unchanged.
- After five rounds: `MatchOver`.

```text
State {
  phase, round, rounds, seed,
  score { wins, losses, draws },
  moves_this_round,
  commitment
}

Authority {
  state: State,
  journal: EventJournal<32>
}

JournalEntry { seq, event }        level() -> Info | Warn | Diag
Intent {
  new_match { seed, rounds? },
  play_move { move },
  reset
}

Event {
  MatchStarted,
  MoveAccepted,
  AiMoved,
  RoundResolved,
  MatchOver,
  Rejected
}
```

Use fixed-capacity buffers (`EventLog<16>`, `EventJournal<32>`) so the core
stays `no_std` without `alloc`. If that becomes awkward, `no_std + alloc` is the
fallback; the fixed version keeps the wasm adapter simple.

## Journal (introspection)

The authority keeps an ordered ring of the events it emitted (32 entries,
oldest → newest) with a monotonic `seq` and a derived level: `info` for normal
events, `warn` for `rejected`, `diag` reserved for adapters. It journals
boundary parse failures too. The journal is observer state and is **never
folded into the commitment**, so it cannot change a score or hash. It is
persisted in snapshot v2 and cleared by `reset`. Hosts render it; the authority
never owns text, ANSI, or wall-clock presentation. See
[`JOURNAL.md`](JOURNAL.md).

## Deterministic AI

Default mode: seeded, coordinate-addressed.

```text
ai = splitmix64(seed ^ round ^ PURPOSE_RPS_AI) % 3
```

- `seed` is part of the run manifest.
- `round` is the coordinate; no “next random” draw-order dependence.
- Same seed + same round ⇒ same AI move across all clients.
- Use fixed-width wrapping arithmetic so native and wasm agree.
- No `rand()`, `Date.now()`, `Math.random()`, or `/dev/urandom`.

A history-derived mode (counter the previous player move) is a useful second
test mode, but not the default.

## Contract, manual, provenance

`core/contract.rs` declares:

- ABI version and contract fingerprint;
- actions and argument domains (`seed: u64`, `rounds: u8`, `move: R|P|S`);
- states, events, AI derivation, round/score policy;
- seed/entropy policy and replay coordinates;
- buffer names/capacities.

Generated artifacts:

```text
manifest.txt   line-oriented contract projection
help.txt       short usage
manual.txt     rules, actions, args, events, policy, provenance, replay
report.md      scenario report
```

The contract fingerprint hashes the declared shape, not volatile build data.
`build.rs` records source commit/tree, rustc/cargo, target, profile, options,
and `build_id`.

Signing is explicitly out of scope for RPS-0; do it after the ABI/contract is
stable.

## Clients

- **Native CLI:** `umpire-cli --seed 42 --moves R,P,S`; JSONL mode for tools.
- **JS/Node:** load wasm, read manifest, apply intent ids, print events/hash.
- **Browser:** load wasm, paint a `<pre>` screen, map R/P/S/Q keys.
- **Python:** subprocess JSONL for RPS-0; wasmtime later.
- **Shell:** thin JSONL wrapper around the CLI.
- **Rust:** use `umpire-core` directly.

The host owns presentation, transport, and runtime selection. It never owns
rules.

## Canonical output

```text
RPS_BEGIN 42 5 <contract_fingerprint>
ROUND 1 YOU R AI P RESULT LOSS SCORE 0-1
...
RPS_END W 1 L 3 D 1 HASH 0x...
```

Conformance compares the canonical event log and hash. Text is a separate
adapter-level golden test.

## Test matrix

| Test | Expected |
|---|---|
| Core unit tests | rules, score, AI, invalid moves, snapshot/restore |
| Native CLI golden | exact event hash |
| Wasm/Node same scenario | same event hash |
| Browser same scenario | same event hash + text |
| Python/shell clients | same event hash |
| Entangled pair: same seed/moves | identical events/hashes |
| Diverging pair: distinct seed/stream | distinct commitments; AI may differ |
| Invalid/out-of-turn/duplicate | explicit `Rejected`, no mutation |
| Contract/ABI mismatch | reject before playing |
| Replay from snapshots | same suffix hash |
| Negative control | changed move/seed detected at expected round |

## Milestones

1. **M0** — core + contract; rules/AI/score unit tests.
2. **M1** — native CLI + golden scenario.
3. **M2** — wasm adapter + Node client; same hash as native.
4. **M3** — generated manifest/help/manual; provenance and fingerprint.
5. **M4** — browser, Python, shell clients; same hash.
6. **M5** — two-client entangled/diverging + negative tests.

## Non-goals for RPS-0

- Signed sandbox/witness.
- ARM guest/Linux integration or cross-toolchain.
- 9P, storage, side-cars, remote broker.
- Animation/timers (RPS-0 is input/event only).
- Anticheat/remote authority.
- Performance claims.

Those are later trust/environment layers. RPS-0 is the authority/adapter/
conformance proof.
