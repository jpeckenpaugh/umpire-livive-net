#!/usr/bin/env node
// UMPIRE RPS-0 Node host. Replays a JSONL intent transcript through the wasm
// authority and prints the canonical event JSONL on stdout.
//
// stdout is always the pure canonical event stream (the oracle). The
// `RPS_HASH` trailer and optional `--journal` wrapper lines go to stderr, so a
// JSONL consumer can pipe stdout without stripping introspection lines.
//
// Rules live in `umpire-core`. This file only frames input and output.

import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";

import { Umpire, DEFAULT_WASM } from "./umpire.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "../..");
export const DEFAULT_SCENARIO = resolve(ROOT, "scenarios/basic.jsonl");

function usage() {
  return [
    "usage: node clients/js/run.mjs [--wasm <path>] [--scenario <file.jsonl>] [--journal]",
    `  --wasm      default ${DEFAULT_WASM}`,
    `  --scenario  default ${DEFAULT_SCENARIO}`,
    "  --journal   also print the retained journal wrapper lines to stderr",
  ].join("\n");
}

function parseArgs(argv) {
  const opts = { wasm: DEFAULT_WASM, scenario: DEFAULT_SCENARIO, journal: false };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    switch (arg) {
      case "--wasm":
        opts.wasm = argv[++i];
        break;
      case "--scenario":
        opts.scenario = argv[++i];
        break;
      case "--journal":
        opts.journal = true;
        break;
      case "-h":
      case "--help":
        process.stdout.write(usage() + "\n");
        process.exit(0);
        break;
      default:
        throw new Error(`unknown argument: ${arg}\n${usage()}`);
    }
  }
  if (!opts.wasm || !opts.scenario) {
    throw new Error(`missing argument value\n${usage()}`);
  }
  return opts;
}

/** Split a scenario file into intent lines, ignoring blanks and `#` comments. */
export function intentLines(source) {
  return source
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0 && !line.startsWith("#"));
}

/**
 * Replay intents through an already-loaded authority.
 * Returns the concatenated canonical event lines and the final hash.
 */
export function replay(umpire, lines) {
  const events = [];
  let matchHash = null;

  for (const line of lines) {
    for (const eventLine of umpire.submit(line)) {
      events.push(eventLine);
      try {
        const event = JSON.parse(eventLine);
        if (event.event === "match_over" && typeof event.hash === "string") {
          matchHash = event.hash;
        }
      } catch {
        // The authority's output is canonical; if it is not JSON, surface it
        // verbatim rather than pretending to understand it.
      }
    }
  }

  const hash = matchHash ?? umpire.commitmentHex();
  return { events, hash };
}

export async function runFile({ wasm = DEFAULT_WASM, scenario = DEFAULT_SCENARIO } = {}) {
  const umpire = await Umpire.load(wasm);
  const source = await readFile(scenario, "utf8");
  const result = replay(umpire, intentLines(source));
  return { ...result, journal: umpire.journal() };
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const { events, hash, journal } = await runFile(opts);
  // stdout: canonical events only, byte-identical to the oracle.
  const out = events.map((line) => line + "\n").join("");
  process.stdout.write(out);

  // stderr: optional journal (oldest -> newest), then the hash trailer.
  if (opts.journal) {
    process.stderr.write(journal.map((line) => line + "\n").join(""));
  }
  process.stderr.write(`RPS_HASH ${hash}\n`);
}

const invokedDirectly =
  process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (invokedDirectly) {
  main().catch((err) => {
    process.stderr.write(`run.mjs: ${err.message}\n`);
    process.exit(1);
  });
}
