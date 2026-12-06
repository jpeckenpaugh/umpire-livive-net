# UMPIRE — context and lineage

This note records why UMPIRE exists and which ideas it borrows—and refuses—from
the surrounding experiments.

## Lineage

| Source | Borrowed | Rejected / deferred |
|---|---|---|
| **arm-js / frontier map** | authority vs adapter, output oracle, replay vs diverging, Start + ticks, manifest | ARM emulation, 9P, timers, browser FS |
| **LodaLiteWeb** | self-describing contract, generated manifest/help/manual/report, provenance, host discovers shape | signing theater, runtime code generation, production authority in a sandbox |
| **lodolite** | pure FSM, two-phase/transactional step, observability, virtual cycles, no wall clock in state | NPU dataflow, host wall-clock benchmarks as a correctness oracle |
| **tiny-rs** | Tier-0 model organism, differential oracle, pinned greedy/sampling | assuming small = deterministic |
| **Python→Rust output parity** | PTY/pyte capture, layered diffs, pinned time/random, golden transcripts | TUI-specific capture as the only oracle |
| **LLM determinism probe** | R0–R4 levels, run manifest, seed/stream key, bisect layers | treating temperature/seed as compute determinism |

## Terms

- **Authority** — the only component allowed to mutate game state; here,
  `umpire-core`.
- **Intent** — a requested action with declared arguments.
- **Event** — the semantic result of applying an intent.
- **Replay** — same manifest + seed + intent transcript + ticks ⇒ same events.
- **Entangled** — clients sharing a stream key; expected to agree.
- **Diverging** — clients with distinct stream keys; expected to be independent.
- **Seed / stream key** — an RNG stream identifier, not an ambient entropy
  source.
- **Contract fingerprint** — hash of the declared shape, excluding volatile
  build data.
- **Build ID** — identity of the actual artifact/build.
- **Journal** — bounded, ordered, observer-only record of emitted events with
  `seq` and a derived level; never part of the commitment.
- **Level** — `info` (normal event), `warn` (`rejected`), `diag` (reserved for
  adapter-generated notes).
- **Adapter/client** — a host that submits intents and renders events; it owns
  presentation, not rules.

## Design rules

1. The rules own the game; clients only play.
2. The machine announces its shape; hosts discover it.
3. Action IDs and argument domains are stable and declared.
4. Randomness is seeded and coordinate-addressed; no ambient RNG.
5. No wall clock inside the authority; presentation time is an adapter concern.
6. Canonical events and hashes are the conformance oracle; text is secondary.
7. Contract/help/manual/report are generated from the same contract.
8. Provenance distinguishes contract shape from build identity.
9. Replay uses ABI + contract fingerprint + intent ids + arguments + seed.
10. A host that hardcodes rules has stopped being a host.
11. Introspection is observer-only: the journal never mutates game state, never
    affects the commitment, and never becomes the oracle.

## First proof: RPS-0

A five-round deterministic Rock/Paper/Scissors match:

- seeded AI: `splitmix64(seed ^ round ^ purpose) % 3`;
- fixed-state, fixed-capacity `no_std` core;
- native CLI, wasm/Node, browser, Python, shell clients;
- one golden intent transcript + event hash;
- entangled and diverging two-client checks.

See [DESIGN.md](DESIGN.md) for the concrete plan.

## What not to inherit

- Signature without reproducible builds and host verification.
- Calling the same core an “independent witness.”
- Letting a sandbox become the production authority.
- Runtime-generated client code that is never executed.
- `no_std`, a seed, or temperature 0 as a determinism guarantee.
- Wall-clock `setTimeout`/`Date.now()` as guest/game time.
- A self-generated manual as the only oracle.
