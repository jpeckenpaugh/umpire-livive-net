# UMPIRE journal — introspection without a TTY

RPS-0 keeps a bounded **event journal** beside the pure game state. It is the
authority's memory of what it emitted, not a terminal. Text, ANSI, cursors, and
timing stay in hosts.

## Shape

```rust
pub const JOURNAL_CAP: usize = 32;

pub enum Level { Info, Warn, Diag }   // "info" | "warn" | "diag"

pub struct JournalEntry { pub seq: u32, pub event: Event }

impl Event { pub const fn level(self) -> Level; } // rejected => warn, else info
```

- **Ordered**: one ring, oldest → newest. `seq` is monotonic per authority
  instance (reset clears it).
- **Ring**: when full, the oldest entry is overwritten and `dropped`
  increments. A five-round match is 17 events, so 32 holds a match plus room for
  rejections.
- **Observer-only**: the journal is never folded into `commitment`. Clearing it
  cannot change a score or hash. The match oracle stays canonical events + hash.
- **Snapshot-persisted** (v2): `reset` clears it; `snapshot`/`restore` carry it.
- **Labels are derived**, not stored free-form: `Event::level()` maps
  `rejected` → `warn` and everything else → `info`. `diag` is reserved for
  adapter-generated entries (for example a boundary parse failure) and is never
  produced by the authority itself.

Wire-level parse failures are journaled through `Authority::record(...)` so the
history shows *why* an intent was refused, even though no game event occurred.

## Wire form

One wrapper object per line, oldest → newest:

```json
{"seq":0,"level":"info","event":{"event":"match_started","seed":42,"rounds":5}}
{"seq":1,"level":"info","event":{"event":"move_accepted","round":1,"move":"R"}}
{"seq":2,"level":"warn","event":{"event":"rejected","reason":"invalid_move"}}
```

The nested `event` object is byte-identical to the canonical event JSON used by
the oracle.

## CLI

`--journal` writes to **stderr**; stdout stays the canonical event stream.
`--level` filters the journal. Or use `make journal SCENARIO=negative LEVEL=warn`.

```sh
# Events on stdout, journal on stderr
./target/debug/umpire-cli --scenario scenarios/basic.jsonl --journal

# Only warnings, saved separately while stdout remains the oracle
./target/debug/umpire-cli --scenario scenarios/negative.jsonl --journal --level warn \
    2> journal.txt
```

```text
REJECT match_over
{"seq":0,"level":"warn","event":{"event":"rejected","reason":"no_match"}}
{"seq":2,"level":"warn","event":{"event":"rejected","reason":"invalid_move"}}
{"seq":19,"level":"warn","event":{"event":"rejected","reason":"match_over"}}
```

`--level info|warn|diag` filters `--journal`; it is inert without it.

## Node / wasm

```js
import { Umpire } from "./clients/js/umpire.mjs";

const u = await Umpire.load();
u.submit('{"intent":"new_match","seed":42,"rounds":5}');
u.submit('{"intent":"play_move","move":"X"}');

for (const line of u.journal()) console.log(line);
// {"seq":0,"level":"info","event":{"event":"match_started",...}}
// {"seq":1,"level":"warn","event":{"event":"rejected","reason":"invalid_move"}}

console.log(u.journalLen(), u.journalDropped());
```

`node clients/js/run.mjs --scenario <file> --journal` does the same for a whole
transcript: canonical events go to stdout, the `RPS_HASH` trailer and journal
wrapper lines go to stderr. The browser's journal panel and **Journal** button
show the same lines and color events by level.

## Snapshot v2

```json
{"phase":"playing","round":2,"rounds":5,"seed":42,"wins":0,"losses":1,
 "draws":0,"commitment":"0x405a760942cff9ac","moves_this_round":0,
 "journal":{"next_seq":4,"dropped":0,"entries":[
   {"event":"match_started","seed":42,"rounds":5},
   {"event":"move_accepted","round":1,"move":"R"},
   {"event":"ai_moved","round":1,"move":"P"},
   {"event":"round_resolved","round":1,"result":"LOSS","wins":0,"losses":1,"draws":0}
 ]}}
```

- `entries` are oldest → newest, at most 32.
- `seq` is reconstructed as `next_seq - entries.len() + i`.
- `next_seq >= entries.len()` is required; a failed restore leaves the authority
  untouched.
- A v1 snapshot (no `journal` key) restores with an empty journal.

## What this is not

- Not a TTY: no cursor, erase, wrapping, or flow control in the authority.
- Not a hash input: journal growth and clearing are hash-invisible.
- Not a rule source: clients still render events; they must not scrape text to
  reconstruct state.

If a host wants a terminal view, it renders `EventJournal::iter()` (or the
wrapper lines) with its own formatter. That keeps presentation in the adapter
and the authority purely semantic.
