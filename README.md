# UMPIRE

**Unified Model for Playable Intent, Replay, and Evaluation.**

A deterministic, contract-first Rock/Paper/Scissors authority in Rust `no_std`.
The rules own the game; clients only play.

**Status:** RPS-0 design/proposal. No implementation yet.

## Start here

- [docs/DESIGN.md](docs/DESIGN.md) — RPS-0 architecture, contract, events,
  deterministic AI, clients, tests, milestones.
- [docs/CONTEXT.md](docs/CONTEXT.md) — lineage, terms, design rules, and what
  not to inherit from the surrounding experiments.

## First proof

A five-round deterministic RPS match:

- seeded, coordinate-addressed AI;
- pure `no_std` core with fixed-capacity state/events;
- native, wasm/Node, browser, Python, and shell clients;
- generated manifest/help/manual/provenance;
- one golden intent transcript and event hash;
- entangled and diverging two-client checks.

## Relationship to LodaLiteWeb and lodolite

UMPIRE borrows the self-describing contract pattern from LodaLiteWeb and the
pure-FSM/observability discipline from lodolite. It does not embed either
project’s runtime. The authority is `umpire-core`; wasm/native builds and
browser clients are adapters.
