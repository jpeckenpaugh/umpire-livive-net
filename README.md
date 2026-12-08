[![Livive](docs/assets/livive-banner.png)](https://www.livive.net/)

# UMPIRE

**Unified Model for Playable Intent, Replay, and Evaluation.**

A deterministic, contract-first Rock/Paper/Scissors authority in Rust `no_std`.
The rules own the game; clients only play.

**Status:** RPS-0 implemented (M0–M5), ABI v2 with an event journal. One
`no_std` core, five clients, one hash.

## Quick start

Everything runs through the `Makefile`; `make help` lists the targets.

```sh
make check                    # fmt check + tests + 28-check conformance
make play                     # human-readable match (SEED/MOVES)
make events SCENARIO=basic    # canonical JSONL oracle
make journal SCENARIO=negative LEVEL=warn   # introspection (stderr)
make node SCENARIO=basic      # wasm/Node host
make python SCENARIO=basic    # Python host
make snapshot                 # snapshot -> reset -> restore round-trip
make serve                    # build wasm and serve web/ on PORT
```

Expected for `basic`: hash `0x48f2082f6ae60e09`.

## Validation (current)

- `cargo test` — 44 core tests, 1 CLI golden, 6 journal/stream tests.
- `./scripts/conformance.sh` — **28/28** checks across native, wasm/Node, Python,
  replay, entangled/diverging, negative transcripts, snapshots, streams, and the
  journal.

## Architecture

```text
core/        umpire-core   no_std authority: rules, AI, score, replay, hash
cli/         umpire-cli    native text/JSONL host
wasm/        umpire-wasm   no_std ABI adapter over static buffers
web/         browser host  loads umpire.wasm, <pre> screen, R/P/S/Q keys
clients/js/  Node host     loads umpire.wasm
clients/py/  Python host   subprocess JSONL over the native CLI
clients/sh/  shell host    thin CLI wrapper
scenarios/   intent transcripts (JSONL)
expected/    oracle events + hash produced by the core
scripts/     conformance matrix
Makefile     common commands (`make help`)
```

The authority has no I/O, no wall clock, and no ambient randomness. Clients
submit `Intent` JSON and render canonical `Event` JSON; they never reimplement
rules. The contract fingerprint identifies declared shape; build provenance is
separate. See [`docs/ABI.md`](docs/ABI.md) for the frozen interface.

## Journal (introspection without a TTY)

`umpire-core` keeps a bounded, ordered **event journal** (32 entries) beside the
pure game state. It records every emitted event, including rejections, with a
monotonic `seq` and a derived level (`info` for normal events, `warn` for
`rejected`; `diag` is reserved for adapters). The journal is observer state: it
is **never folded into the match hash**, and clearing it cannot change a score
or commitment. It is persisted in snapshot v2 so replay and forensics survive
`reset`/`restore`.

Text rendering stays in hosts. A terminal-style view is just a renderer over
journal entries, not a buffer inside the authority. See
[`docs/JOURNAL.md`](docs/JOURNAL.md) for examples.

## First proof

A five-round deterministic RPS match:

- seeded, coordinate-addressed AI: `splitmix64(seed ^ round ^ purpose) % 3`;
- pure `no_std` core with fixed-capacity state/events;
- native, wasm/Node, browser, Python, and shell clients;
- generated manifest/help/manual and build provenance;
- golden intent transcripts and event hashes;
- entangled (agree) and diverging (differ) two-client checks;
- snapshot → reset → restore replays the same hash.

## Relationship to LodaLiteWeb and lodolite

UMPIRE borrows the self-describing contract pattern from LodaLiteWeb and the
pure-FSM/observability discipline from lodolite. It does not embed either
project’s runtime. The authority is `umpire-core`; wasm/native builds and
browser clients are adapters.

## Start here

- [docs/ABI.md](docs/ABI.md) — frozen RPS-0 interface, wire format, exports.
- [docs/JOURNAL.md](docs/JOURNAL.md) — journal, levels, snapshots, examples.
- [docs/DESIGN.md](docs/DESIGN.md) — architecture, contract, events, tests,
  milestones.
- [docs/CONTEXT.md](docs/CONTEXT.md) — lineage, terms, design rules, and what
  not to inherit.

-----

[![Mapped by AI-Atlas](https://getaiatlas.com/api/badge/jpeckenpaugh/umpire-livive-net)](https://getaiatlas.com/projects/jpeckenpaugh/umpire-livive-net)
