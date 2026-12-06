// UMPIRE RPS-0 Node host adapter.
//
// Loads the wasm authority and exposes thin submit/doc/snapshot/restore calls.
// It never reimplements game rules: intents go in, canonical event JSONL comes
// out, and nothing here interprets events.

import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";

const HERE = dirname(fileURLToPath(import.meta.url));
export const DEFAULT_WASM = resolve(
  HERE,
  "../../target/wasm32-unknown-unknown/release/umpire_wasm.wasm",
);

const decoder = new TextDecoder("utf-8", { fatal: true });
const encoder = new TextEncoder();

export class Umpire {
  #exports;
  #memory;

  constructor(exports) {
    this.#exports = exports;
    this.#memory = exports.memory;
    if (!this.#memory) {
      throw new Error("umpire.wasm: missing exported memory");
    }
    if (exports.umpire_abi_version() !== 2) {
      throw new Error(
        `umpire.wasm: ABI version ${exports.umpire_abi_version()}, expected 2`,
      );
    }
  }

  static async load(path = DEFAULT_WASM) {
    const bytes = await readFile(path);
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return new Umpire(instance.exports);
  }

  get abiVersion() {
    return this.#exports.umpire_abi_version();
  }

  get version() {
    return this.abiVersion;
  }

  get fingerprint() {
    const lo = BigInt(this.#exports.umpire_fingerprint_lo() >>> 0);
    const hi = BigInt(this.#exports.umpire_fingerprint_hi() >>> 0);
    return (hi << 32n) | lo;
  }

  get fingerprintHex() {
    return "0x" + this.fingerprint.toString(16).padStart(16, "0");
  }

  get provenance() {
    const ptr = this.#exports.umpire_provenance();
    const len = this.#exports.umpire_provenance_len();
    return decoder.decode(new Uint8Array(this.#memory.buffer, ptr, len));
  }

  #inView() {
    return new Uint8Array(
      this.#memory.buffer,
      this.#exports.umpire_in_ptr(),
      this.#exports.umpire_in_cap(),
    );
  }

  #outBytes(len) {
    return new Uint8Array(this.#memory.buffer, this.#exports.umpire_out_ptr(), len);
  }

  #check(code, what) {
    if (code < 0) {
      throw new Error(`umpire.wasm: ${what} failed with code ${code}`);
    }
    return code;
  }

  /** Submit one intent line. Returns canonical event lines (without newlines). */
  submit(intentLine) {
    const bytes = encoder.encode(intentLine);
    const input = this.#inView();
    if (bytes.length > input.length) {
      throw new RangeError(
        `intent is ${bytes.length} bytes; input capacity is ${input.length}`,
      );
    }
    input.set(bytes, 0);
    const code = this.#check(
      this.#exports.umpire_submit(bytes.length),
      "submit",
    );
    const text = decoder.decode(this.#outBytes(code));
    if (text.length === 0) return [];
    if (!text.endsWith("\n")) {
      throw new Error("umpire.wasm: submit output was not newline-terminated");
    }
    return text.slice(0, -1).split("\n");
  }

  /** kind: 0 manifest, 1 help, 2 manual. */
  doc(kind) {
    const code = this.#check(this.#exports.umpire_doc(kind), `doc(${kind})`);
    return decoder.decode(this.#outBytes(code));
  }

  reset() {
    this.#exports.umpire_reset();
  }

  /** Canonical snapshot JSON (single line, no trailing newline). */
  snapshot() {
    const code = this.#check(this.#exports.umpire_snapshot(), "snapshot");
    return decoder.decode(this.#outBytes(code));
  }

  /** Restore a snapshot JSON string. Throws on a malformed snapshot. */
  restore(snapshotJson) {
    const bytes = encoder.encode(snapshotJson);
    const input = this.#inView();
    if (bytes.length > input.length) {
      throw new RangeError(
        `snapshot is ${bytes.length} bytes; input capacity is ${input.length}`,
      );
    }
    input.set(bytes, 0);
    const code = this.#exports.umpire_restore(bytes.length);
    if (code !== 0) {
      throw new Error(`umpire.wasm: restore failed with code ${code}`);
    }
  }

  /** Retained journal wrapper lines (oldest → newest, without newlines). */
  journal() {
    const code = this.#check(this.#exports.umpire_journal(), "journal");
    const text = decoder.decode(this.#outBytes(code));
    if (text.length === 0) return [];
    if (!text.endsWith("\n")) {
      throw new Error("umpire.wasm: journal output was not newline-terminated");
    }
    return text.slice(0, -1).split("\n");
  }

  /** Number of retained journal entries. */
  journalLen() {
    return this.#exports.umpire_journal_len();
  }

  /** Entries overwritten by the journal ring. */
  journalDropped() {
    return this.#exports.umpire_journal_dropped();
  }

  /** Clear the journal without touching game state. */
  journalClear() {
    this.#exports.umpire_journal_clear();
  }

  /** Current running commitment as a 0x-padded hex string. */
  commitmentHex() {
    return "0x" + BigInt(JSON.parse(this.snapshot()).commitment).toString(16).padStart(16, "0");
  }
}

export default Umpire;
