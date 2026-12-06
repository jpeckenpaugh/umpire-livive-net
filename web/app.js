// UMPIRE RPS-0 browser host.
//
// Loads `./umpire.wasm` and maps R/P/S/Q to intents. All rules, event encoding,
// and hashing live in the wasm authority; this file only paints the results.
//
// Stream convention (mirrors the CLI): the main screen shows canonical event
// JSON only. The journal — `seq`/`level`/`event` wrapper lines — lives in a
// dedicated panel fed by `umpire_journal()` after every authority change.

const screen = document.getElementById("screen");
const status = document.getElementById("status");
const seedInput = document.getElementById("seed");
const journalPanel = document.getElementById("journal-panel");
const journalList = document.getElementById("journal-list");
const journalMeta = document.getElementById("journal-meta");
const snapshotOut = document.getElementById("snapshot-out");

const decoder = new TextDecoder("utf-8", { fatal: true });
const encoder = new TextEncoder();
const MAX_LINES = 400;

let umpire = null;
let lines = [];

function setStatus(text, isError = false) {
  status.textContent = text;
  status.classList.toggle("error", isError);
}

function paint() {
  const start = Math.max(0, lines.length - MAX_LINES);
  screen.textContent = lines.slice(start).join("\n");
  screen.scrollTop = screen.scrollHeight;
}

/** Append canonical event lines to the main screen only. */
function push(line) {
  lines.push(line);
  paint();
}

function inView() {
  return new Uint8Array(
    umpire.memory.buffer,
    umpire.umpire_in_ptr(),
    umpire.umpire_in_cap(),
  );
}

function outText(len) {
  return decoder.decode(
    new Uint8Array(umpire.memory.buffer, umpire.umpire_out_ptr(), len),
  );
}

function submit(intentLine) {
  const bytes = encoder.encode(intentLine);
  const input = inView();
  if (bytes.length > input.length) {
    throw new RangeError(`intent is ${bytes.length} bytes; capacity ${input.length}`);
  }
  input.set(bytes, 0);
  const code = umpire.umpire_submit(bytes.length);
  if (code < 0) throw new Error(`submit failed with code ${code}`);
  const text = outText(code);
  if (!text.endsWith("\n")) {
    throw new Error("authority output was not newline-terminated");
  }
  for (const eventLine of text.slice(0, -1).split("\n")) {
    push(eventLine);
  }
  refreshJournal();
}

function journalLines() {
  const code = umpire.umpire_journal();
  if (code < 0) throw new Error(`journal failed with code ${code}`);
  const text = outText(code);
  if (text.length === 0) return [];
  return text.slice(0, -1).split("\n");
}

/** Repaint the journal panel from the authority's retained ring. */
function refreshJournal() {
  const retained = umpire.umpire_journal_len();
  const dropped = umpire.umpire_journal_dropped();
  journalMeta.textContent = `${retained} retained · ${dropped} dropped`;

  let entries;
  try {
    entries = journalLines().map((line) => JSON.parse(line));
  } catch (err) {
    journalList.textContent = `journal is not JSONL: ${err.message}`;
    return;
  }

  journalList.replaceChildren();
  if (entries.length === 0) {
    const empty = document.createElement("li");
    empty.id = "journal-empty";
    empty.textContent = "(empty)";
    journalList.append(empty);
    return;
  }

  for (const entry of entries) {
    const row = document.createElement("li");
    row.className = entry.level;

    const seq = document.createElement("span");
    seq.className = "seq";
    seq.textContent = String(entry.seq);

    const level = document.createElement("span");
    level.className = "level";
    level.textContent = entry.level;

    const event = document.createElement("span");
    event.className = "event";
    event.textContent = JSON.stringify(entry.event);

    row.append(seq, level, event);
    journalList.append(row);
  }
  journalList.scrollTop = journalList.scrollHeight;
}

function fingerprintHex() {
  const lo = BigInt(umpire.umpire_fingerprint_lo() >>> 0);
  const hi = BigInt(umpire.umpire_fingerprint_hi() >>> 0);
  return "0x" + ((hi << 32n) | lo).toString(16).padStart(16, "0");
}

function newMatch() {
  const seed = seedInput.value.trim() || "42";
  lines = [];
  paint();
  submit(`{"intent":"new_match","seed":${seed},"rounds":5}`);
  setStatus(`match started (seed ${seed})`);
}

function play(move) {
  submit(`{"intent":"play_move","move":"${move}"}`);
  setStatus(`played ${move}`);
}

function reset() {
  umpire.umpire_reset();
  // A reset emits no events; start a clean canonical screen.
  lines = [];
  paint();
  refreshJournal();
  setStatus("authority reset to idle");
}

function showSnapshot() {
  const code = umpire.umpire_snapshot();
  if (code < 0) throw new Error(`snapshot failed with code ${code}`);
  snapshotOut.textContent = outText(code);
  snapshotOut.hidden = false;
  refreshJournal();
  setStatus("snapshot written to the journal panel");
}

function toggleJournal() {
  journalPanel.hidden = !journalPanel.hidden;
  if (!journalPanel.hidden) refreshJournal();
  setStatus(journalPanel.hidden ? "journal hidden" : "journal shown");
}

function clearJournal() {
  umpire.umpire_journal_clear();
  refreshJournal();
  setStatus("journal cleared (game state untouched)");
}

function bind() {
  document.getElementById("new-match").addEventListener("click", () => {
    guard(newMatch);
  });
  document.getElementById("reset").addEventListener("click", () => {
    guard(reset);
  });
  document.getElementById("snapshot").addEventListener("click", () => {
    guard(showSnapshot);
  });
  document.getElementById("journal").addEventListener("click", () => {
    guard(toggleJournal);
  });
  document.getElementById("journal-clear").addEventListener("click", () => {
    guard(clearJournal);
  });

  window.addEventListener("keydown", (event) => {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const target = event.target;
    if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
      return;
    }
    const key = event.key.toLowerCase();
    if (key === "r") guard(() => play("R"));
    else if (key === "p") guard(() => play("P"));
    else if (key === "s") guard(() => play("S"));
    else if (key === "q") guard(reset);
    else return;
    event.preventDefault();
  });
}

function guard(fn) {
  try {
    fn();
  } catch (err) {
    setStatus(err.message, true);
  }
}

async function boot() {
  const response = await fetch("./umpire.wasm");
  if (!response.ok) {
    throw new Error(`failed to fetch umpire.wasm: HTTP ${response.status}`);
  }
  const bytes = await response.arrayBuffer();
  const { instance } = await WebAssembly.instantiate(bytes, {});
  umpire = instance.exports;

  if (umpire.umpire_abi_version() !== 2) {
    throw new Error(`ABI version ${umpire.umpire_abi_version()}, expected 2`);
  }

  let provenance = "";
  try {
    const ptr = umpire.umpire_provenance();
    const len = umpire.umpire_provenance_len();
    provenance = decoder.decode(new Uint8Array(umpire.memory.buffer, ptr, len));
  } catch {
    provenance = "(no provenance export)";
  }

  document.title = `UMPIRE RPS-0 · ABI ${umpire.umpire_abi_version()}`;
  document.body.dataset.provenance = provenance;
  setStatus(
    `ready — ABI ${umpire.umpire_abi_version()} · fingerprint ${fingerprintHex()}`,
  );
  bind();
  newMatch();
}

boot().catch((err) => {
  setStatus(
    `${err.message} — build with cargo build -p umpire-wasm --release ` +
      `--target wasm32-unknown-unknown and copy the wasm into web/`,
    true,
  );
  console.error(err);
});
