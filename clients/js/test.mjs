#!/usr/bin/env node
// UMPIRE RPS-0 Node self-check.
//
// Spawns `run.mjs --scenario scenarios/basic.jsonl --journal` and checks the
// stream split: stdout must be the pure canonical event stream (byte-identical
// to the native oracle), while `RPS_HASH` and the journal wrapper lines live on
// stderr. Workstream B owns the oracle files; while they are absent this check
// skips cleanly and exits 0.

import { spawnSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "../..");
const RUN = resolve(HERE, "run.mjs");
const SCENARIO = resolve(ROOT, "scenarios/basic.jsonl");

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

function fail(message) {
  process.stderr.write(`test.mjs: ${message}\n`);
}

async function main() {
  const expectedEventsPath = resolve(ROOT, "expected/basic.events");
  const expectedHashPath = resolve(ROOT, "expected/basic.hash");

  const scenario = await readOrNull(SCENARIO);
  const expectedEvents = await readOrNull(expectedEventsPath);
  const expectedHash = await readOrNull(expectedHashPath);

  if (!scenario || !expectedEvents || !expectedHash) {
    const missing = [
      !scenario && SCENARIO,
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

  const completed = spawnSync(
    process.execPath,
    [RUN, "--scenario", SCENARIO, "--journal"],
    { encoding: null },
  );
  if (completed.error) {
    fail(`failed to spawn run.mjs: ${completed.error.message}`);
    return 1;
  }
  if (completed.status !== 0) {
    fail(`run.mjs exited with status ${completed.status}`);
    if (completed.stderr && completed.stderr.length) {
      process.stderr.write(completed.stderr);
    }
    return 1;
  }

  const stdout = completed.stdout ?? Buffer.alloc(0);
  const stderr = (completed.stderr ?? Buffer.alloc(0)).toString("utf8");

  let failures = 0;

  // 1. stdout is exactly the oracle: canonical events, no RPS_HASH, no journal.
  if (!stdout.equals(expectedEvents)) {
    failures += 1;
    fail("stdout event stream differs from expected/basic.events");
    const diff = firstDifference(stdout, expectedEvents);
    if (diff) {
      const show = (value) =>
        value === undefined ? "<eof>" : JSON.stringify(String.fromCharCode(value));
      fail(
        `  first difference at byte ${diff.offset}: ` +
          `actual=${show(diff.actual)} expected=${show(diff.expected)}`,
      );
    }
  }
  if (stdout.includes('"seq":')) {
    failures += 1;
    fail("stdout contains journal wrapper lines");
  }
  if (stdout.includes("RPS_HASH")) {
    failures += 1;
    fail("stdout contains the RPS_HASH trailer");
  }

  // 2. stderr: one RPS_HASH line plus the journal wrapper lines.
  const stderrLines = stderr.split(/\r?\n/).filter((line) => line.length > 0);
  const hashLines = stderrLines.filter((line) => line.startsWith("RPS_HASH "));
  const journalLines = stderrLines.filter((line) => line.startsWith('{"seq":'));

  if (hashLines.length !== 1) {
    failures += 1;
    fail(`expected exactly one RPS_HASH line on stderr, found ${hashLines.length}`);
  }
  const wantedHash = expectedHash.toString("utf8").trim();
  const reportedHash = hashLines.length === 1 ? hashLines[0].slice("RPS_HASH ".length) : null;
  if (reportedHash !== wantedHash) {
    failures += 1;
    fail(`stderr RPS_HASH ${reportedHash}, expected ${wantedHash}`);
  }
  if (hashLines.length === 1 && stderrLines[stderrLines.length - 1] !== hashLines[0]) {
    failures += 1;
    fail("RPS_HASH trailer is not the last stderr line");
  }

  // 3. Journal lines agree with the emitted events, in order, and carry
  //    `seq` / `level`. Its final match_over hash matches the oracle.
  const emitted = stdout
    .toString("utf8")
    .split(/\r?\n/)
    .filter((line) => line.length > 0);

  let journalEntries = [];
  try {
    journalEntries = journalLines.map((line) => JSON.parse(line));
  } catch (err) {
    failures += 1;
    fail(`journal on stderr is not JSONL: ${err.message}`);
  }
  if (journalLines.length === 0) {
    failures += 1;
    fail("stderr carried no journal wrapper lines");
  }

  if (journalEntries.length !== emitted.length) {
    failures += 1;
    fail(
      `journal has ${journalEntries.length} entries, expected ${emitted.length}`,
    );
  } else {
    for (let i = 0; i < emitted.length; i += 1) {
      const entry = journalEntries[i];
      if (typeof entry.seq !== "number") {
        failures += 1;
        fail(`journal entry ${i} has no numeric seq`);
        break;
      }
      const expectedLevel =
        JSON.parse(emitted[i]).event === "rejected" ? "warn" : "info";
      if (entry.level !== expectedLevel) {
        failures += 1;
        fail(
          `journal entry ${i} level ${JSON.stringify(entry.level)}, ` +
            `expected ${JSON.stringify(expectedLevel)}`,
        );
        break;
      }
      const journaled = JSON.stringify(entry.event);
      if (journaled !== emitted[i]) {
        failures += 1;
        fail(
          `journal entry ${i} differs from emitted event\n` +
            `  journal=${journaled}\n  emitted=${emitted[i]}`,
        );
        break;
      }
    }
  }

  const lastEntry = journalEntries[journalEntries.length - 1];
  const journalHash =
    lastEntry && lastEntry.event && lastEntry.event.event === "match_over"
      ? lastEntry.event.hash
      : null;
  if (journalHash !== wantedHash) {
    failures += 1;
    fail(`journal match_over hash ${journalHash}, expected ${wantedHash}`);
  }

  if (failures > 0) {
    fail(`FAIL (${failures} check(s))`);
    return 1;
  }

  process.stdout.write(
    `test.mjs: OK — stdout ${emitted.length} events match oracle; ` +
      `stderr hash ${wantedHash}, journal ${journalEntries.length} entries\n`,
  );
  return 0;
}

main()
  .then((code) => process.exit(code))
  .catch((err) => {
    process.stderr.write(`test.mjs: ${err.stack || err.message}\n`);
    process.exit(1);
  });
