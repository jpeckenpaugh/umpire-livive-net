#!/usr/bin/env node
// UMPIRE RPS-0 Node self-check.
//
// Runs `scenarios/basic.jsonl` through the wasm adapter and compares the
// canonical event stream to the native oracle in `expected/`. Workstream B owns
// those files; while they are absent this check skips cleanly and exits 0.

import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";

import { Umpire, DEFAULT_WASM } from "./umpire.mjs";
import { DEFAULT_SCENARIO, intentLines, replay } from "./run.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "../..");

function firstDifference(actual, expected) {
  const limit = Math.min(actual.length, expected.length);
  for (let i = 0; i < limit; i += 1) {
    if (actual[i] !== expected[i]) {
      return { offset: i, actual: actual[i], expected: expected[i] };
    }
  }
  if (actual.length !== expected.length) {
    return { offset: limit, actual: actual[limit], expected: expected[limit] };
  }
  return null;
}

async function readOrNull(path) {
  try {
    return await readFile(path);
  } catch (err) {
    if (err.code === "ENOENT") return null;
    throw err;
  }
}

async function main() {
  const scenarioPath = DEFAULT_SCENARIO;
  const expectedEventsPath = resolve(ROOT, "expected/basic.events");
  const expectedHashPath = resolve(ROOT, "expected/basic.hash");

  const scenario = await readOrNull(scenarioPath);
  const expectedEvents = await readOrNull(expectedEventsPath);
  const expectedHash = await readOrNull(expectedHashPath);

  if (!scenario || !expectedEvents || !expectedHash) {
    const missing = [
      !scenario && scenarioPath,
      !expectedEvents && expectedEventsPath,
      !expectedHash && expectedHashPath,
    ].filter(Boolean);
    process.stdout.write(
      `test.mjs: SKIP — oracle files not present yet (owned by workstream B):\n` +
        missing.map((path) => `  - ${path}\n`).join("") +
        `test.mjs: wasm loads and replays; nothing to compare.\n`,
    );
    return 0;
  }

  const umpire = await Umpire.load(DEFAULT_WASM);
  const { events, hash } = replay(umpire, intentLines(scenario.toString("utf8")));

  const actualEvents = Buffer.from(events.map((line) => line + "\n").join(""), "utf8");
  const expectedEventsText = Buffer.from(expectedEvents);

  let failures = 0;

  if (!actualEvents.equals(expectedEventsText)) {
    failures += 1;
    const diff = firstDifference(actualEvents, expectedEventsText);
    process.stderr.write("test.mjs: event stream differs from expected/basic.events\n");
    if (diff) {
      process.stderr.write(
        `  first difference at byte ${diff.offset}: ` +
          `actual=${JSON.stringify(String.fromCharCode(diff.actual ?? 0))} ` +
          `expected=${JSON.stringify(String.fromCharCode(diff.expected ?? 0))}\n`,
      );
    }
  }

  const wantedHash = expectedHash.toString("utf8").trim();
  if (hash !== wantedHash) {
    failures += 1;
    process.stderr.write(
      `test.mjs: hash mismatch: actual ${hash}, expected ${wantedHash}\n`,
    );
  }

  // The journal must hold the same events, in the same order, as the emitted
  // event stream. Its final event is `match_over`, whose hash must agree with
  // the oracle hash line.
  const journalLines = umpire.journal();
  let journalEvents;
  try {
    journalEvents = journalLines.map((line) => JSON.parse(line).event);
  } catch (err) {
    failures += 1;
    process.stderr.write(`test.mjs: journal is not JSONL: ${err.message}\n`);
    journalEvents = [];
  }

  if (journalEvents.length !== events.length) {
    failures += 1;
    process.stderr.write(
      `test.mjs: journal has ${journalEvents.length} entries, expected ${events.length}\n`,
    );
  } else {
    for (let i = 0; i < events.length; i += 1) {
      const emitted = JSON.stringify(JSON.parse(events[i]));
      const journaled = JSON.stringify(journalEvents[i]);
      if (emitted !== journaled) {
        failures += 1;
        process.stderr.write(
          `test.mjs: journal entry ${i} differs from emitted event\n` +
            `  journal=${journaled}\n  emitted=${emitted}\n`,
        );
        break;
      }
    }
  }

  const journalHashEvent = journalEvents[journalEvents.length - 1];
  const journalHash =
    journalHashEvent && journalHashEvent.event === "match_over"
      ? journalHashEvent.hash
      : null;
  if (journalHash !== wantedHash) {
    failures += 1;
    process.stderr.write(
      `test.mjs: journal match_over hash ${journalHash}, expected ${wantedHash}\n`,
    );
  }

  if (failures > 0) {
    process.stderr.write(`test.mjs: FAIL (${failures} check(s))\n`);
    return 1;
  }

  process.stdout.write(
    `test.mjs: OK — ${events.length} events, hash ${hash}, journal ${journalLines.length} entries\n`,
  );
  return 0;
}

main()
  .then((code) => process.exit(code))
  .catch((err) => {
    process.stderr.write(`test.mjs: ${err.stack || err.message}\n`);
    process.exit(1);
  });
