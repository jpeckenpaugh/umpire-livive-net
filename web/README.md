# UMPIRE RPS-0 browser host

A minimal browser client for the wasm authority. It loads `./umpire.wasm`,
paints canonical event JSONL into a `<pre>`, and maps keys:

- `R` rock, `P` paper, `S` scissors
- `Q` reset the authority to idle
- **New match** starts a five-round match with the seed in the input box
- **Journal** dumps the retained `seq`/`level`/`event` history
- **Snapshot** writes the current snapshot (state + journal) to the transcript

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
- The same hash should appear here and in:

  ```sh
  node clients/js/run.mjs --scenario scenarios/basic.jsonl
  cargo run -p umpire-cli -- --scenario scenarios/basic.jsonl --json
  ```
