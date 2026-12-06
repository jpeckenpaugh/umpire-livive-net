# UMPIRE RPS-0 browser host

A minimal browser client for the wasm authority. It loads `./umpire.wasm` and
maps keys:

- `R` rock, `P` paper, `S` scissors
- `Q` reset the authority to idle
- **New match** starts a five-round match with the seed in the input box
- **Journal** toggles the dedicated journal panel
- **Snapshot** writes the current snapshot (state + journal) below the panel

The main `<pre>` shows **canonical event JSON only** — the same lines the CLI
writes to stdout. Introspection lives beside it: after every submit, reset, and
snapshot the page calls `umpire_journal()` and repaints `#journal-panel`, one row
per retained entry with its `seq`, `level`, and nested event. `warn` rows
(rejections) get a distinct style, and the header reports retained/dropped
counts from `umpire_journal_len()` / `umpire_journal_dropped()`. **Clear**
empties the ring with `umpire_journal_clear()` without touching the game or its
hash.

## stdout / stderr convention

The authority's contract is transport-independent:

- **stdout** is always the pure canonical event stream (the oracle).
- the `RPS_HASH` trailer and `--journal` wrapper lines go to **stderr**.

The browser applies the same split visually: events on the main screen, journal
in the side panel. Scripted clients can therefore compare stdout byte-for-byte
against `expected/*.events` while still collecting the journal separately.

The rules live in `umpire-core`. This client only submits intents and paints
the events it receives.

## Build and serve

From the repository root:

```sh
cargo build -p umpire-wasm --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/umpire_wasm.wasm web/
python3 -m http.server 8000 --directory web
```

Then open <http://localhost:8000/>.

`web/umpire.wasm` is a build artifact and is intentionally not committed. If
the page reports a fetch failure, the copy step above was skipped.

## Notes

- The page must be served over HTTP; `file://` cannot fetch the wasm module.
- `WebAssembly.instantiate` is used directly (no streaming/MIME dependency), so
  a plain `python3 -m http.server` is sufficient.
- The same hash appears on stderr here and in:

  ```sh
  node clients/js/run.mjs --scenario scenarios/basic.jsonl
  cargo run -p umpire-cli -- --scenario scenarios/basic.jsonl --json
  ```
