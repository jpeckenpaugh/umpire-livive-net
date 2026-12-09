<p align="center">
  <a href="https://www.livive.net/">
    <img src="docs/assets/livive-banner.png" alt="Livive — interactive portfolio of games, AI/ML, vision, language, and dev tools" width="100%">
  </a>
</p>

# umpire-livive-net

**UMPIRE** — *Unified Model for Playable Intent, Replay, and Evaluation.* A
deterministic, contract-first Rock/Paper/Scissors authority in Rust `no_std`.
The rules own the game; native, wasm, browser, Python, and shell clients only
play.

[![CI](https://github.com/jpeckenpaugh/umpire-livive-net/actions/workflows/ci.yml/badge.svg)](https://github.com/jpeckenpaugh/umpire-livive-net/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](#license)

## What it is

- **One pure authority.** `umpire-core` owns rules, scoring, seeded AI,
  snapshots, replay, and canonical events. It has no I/O, wall clock, or ambient
  randomness — clients submit `Intent` JSON and render `Event` JSON.
- **Deterministic by construction.** A seed plus an intent transcript produces
  byte-identical event JSONL and the same FNV-1a commitment on every host. The
  `basic` scenario ends at `0x48f2082f6ae60e09`.
- **Contract-first ABI.** ABI v2, the manifest, help, and manual are generated
  from the same declarations used for dispatch; the contract fingerprint covers
  declared shape, while build provenance stays separate.
- **`no_std`, fixed-capacity.** No allocator, no dependencies; `EventLog<16>` and
  a 32-entry `EventJournal` keep the core portable and the wasm adapter simple.
- **Observable without a TTY.** The journal records every event — including
  rejections — with monotonic `seq` and `info`/`warn` levels, survives snapshot
  v2 restore, and is never folded into the match hash.
- **Verified end to end.** 44 core tests, 1 CLI golden, 6 journal/stream tests,
  plus a **28/28** conformance matrix spanning native, wasm/Node, browser,
  Python, shell, replay, snapshots, and entangled/diverging clients.

## Quick start

Everything runs through the `Makefile`; `make help` lists the targets.

```sh
make check                    # fmt check + tests + 28-check conformance
make play SEED=42 MOVES=R,P,S,R,P
make node SCENARIO=basic      # wasm/Node host
make python SCENARIO=basic    # Python host
make serve                    # build wasm and serve web/ on PORT=8000
```

Browse the local browser host at <http://localhost:8000/> after `make serve`.
`make events SCENARIO=basic` prints canonical JSONL; `make journal
SCENARIO=negative LEVEL=warn` prints introspection to stderr.

## Documentation

| Doc | Contents |
| --- | --- |
| [ABI](docs/ABI.md) | frozen ABI v2, wire format, wasm exports, snapshots |
| [Journal](docs/JOURNAL.md) | levels, ring semantics, examples, snapshot behavior |
| [Design](docs/DESIGN.md) | architecture, rules, contract, test matrix, milestones |
| [Context](docs/CONTEXT.md) | lineage, terms, design rules, and what not to inherit |

## Project layout

```text
core/       umpire-core: no_std authority, rules, AI, score, journal, hash
cli/        umpire-cli: native text and JSONL host
wasm/       umpire-wasm: no_std ABI adapter over static buffers
web/        browser host: loads umpire.wasm, R/P/S/Q keys, journal panel
clients/    Node, Python, and shell hosts
scenarios/  intent transcripts (JSONL)
expected/   golden event logs and hashes
scripts/    conformance matrix and snapshot demo
docs/       ABI, journal, design, context, and assets
Makefile    common commands (`make help`)
```

## License

MIT — see [LICENSE](LICENSE).

-----

[![Mapped by AI-Atlas](https://getaiatlas.com/api/badge/jpeckenpaugh/umpire-livive-net)](https://getaiatlas.com/projects/jpeckenpaugh/umpire-livive-net)
