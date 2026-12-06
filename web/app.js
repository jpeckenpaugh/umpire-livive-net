// UMPIRE RPS-0 browser host.
//
// Loads `./umpire.wasm` and maps R/P/S/Q to intents. All rules, event encoding,
// and hashing live in the wasm authority; this file only paints the results.

const screen = document.getElementById("screen");
const status = document.getElementById("status");
const seedInput = document.getElementById("seed");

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
  push(`> ${intentLine}`);
  for (const eventLine of text.slice(0, -1).split("\n")) {
    push(`${levelLabel(eventLine)} ${eventLine}`);
  }
}

/** Derive the journal level label for one canonical event line. */
function levelLabel(eventLine) {
  try {
    return JSON.parse(eventLine).event === "rejected" ? "[warn]" : "[info]";
  } catch {
    return "[info]";
  }
}

function doc(kind) {
  const code = umpire.umpire_doc(kind);
  if (code < 0) throw new Error(`doc(${kind}) failed with code ${code}`);
  return outText(code);
}

function fingerprintHex() {
  const lo = BigInt(umpire.umpire_fingerprint_lo() >>> 0);
  const hi = BigInt(umpire.umpire_fingerprint_hi() >>> 0);
  return "0x" + ((hi << 32n) | lo).toString(16).padStart(16, "0");
}

function newMatch() {
  const seed = seedInput.value.trim() || "42";
  submit(`{"intent":"new_match","seed":${seed},"rounds":5}`);
  setStatus(`match started (seed ${seed})`);
}

function play(move) {
  submit(`{"intent":"play_move","move":"${move}"}`);
  setStatus(`played ${move}`);
}

function reset() {
  umpire.umpire_reset();
  push("--- reset ---");
  setStatus("authority reset to idle");
}

function showSnapshot() {
  const code = umpire.umpire_snapshot();
  if (code < 0) throw new Error(`snapshot failed with code ${code}`);
  push(`# snapshot ${outText(code)}`);
  setStatus("snapshot written to transcript");
}

function showJournal() {
  const code = umpire.umpire_journal();
  if (code < 0) throw new Error(`journal failed with code ${code}`);
  const text = outText(code);
  push("# journal");
  if (text.length === 0) {
    push("(empty)");
  } else {
    for (const line of text.slice(0, -1).split("\n")) {
      push(line);
    }
  }
  setStatus(
    `journal: ${umpire.umpire_journal_len()} retained, ` +
      `${umpire.umpire_journal_dropped()} dropped`,
  );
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
    guard(showJournal);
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

  push(`# umpire.wasm ABI ${umpire.umpire_abi_version()}`);
  push(`# fingerprint ${fingerprintHex()}`);
  push(`# provenance ${provenance}`);
  push("");
  push(doc(0).trimEnd());
  push("");
  push("# press R/P/S to play, Q to reset, or start a new match above");

  setStatus("ready");
  bind();
  newMatch();
}

boot().catch((err) => {
  setStatus(err.message, true);
  push(`# boot failed: ${err.message}`);
  push("# build: cargo build -p umpire-wasm --release --target wasm32-unknown-unknown");
  push("# copy: cp target/wasm32-unknown-unknown/release/umpire_wasm.wasm web/");
});
