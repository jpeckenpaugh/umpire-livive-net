# Scenario / expected contract

`scenarios/*.jsonl` are intent transcripts: one canonical intent JSON object
per line, blank lines ignored. Each is replayed through `umpire-core` (via a
host) to produce an event log.

For every `scenarios/<name>.jsonl`:

- `expected/<name>.events` is the exact canonical event JSONL printed by
  `umpire-cli --scenario <path> --json` (byte-for-byte oracle).
- `expected/<name>.hash` is one line, `0x` + 16 lowercase hex digits: the
  `match_over` hash, or the final `State::hash()` if no match completes.

`entangled_a` and `entangled_b` are byte-identical transcripts and must yield
identical events/hashes; `diverging` uses a different seed and must differ.
`negative` covers `no_match`, `invalid_move`, and `match_over` rejections.

`umpire-cli --scenario <path> --journal` additionally prints the retained
journal (oldest first) as `{"seq":N,"level":"info|warn|diag","event":{...}}`
wrapper lines after the normal output. `--level <info|warn|diag>` filters those
lines to a single level (case-insensitive; an unknown level is a usage error).
The journal is observer-only: it is never folded into the commitment, so
adding or clearing journal entries never changes an event hash.

Generate with:

```sh
./target/debug/umpire-cli --scenario scenarios/basic.jsonl --json \
    > expected/basic.events
```
