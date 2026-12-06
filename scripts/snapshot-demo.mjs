#!/usr/bin/env node
// Snapshot -> reset -> restore round-trip demo.
//
// Plays part of `scenarios/basic.jsonl`, snapshots (game state + journal),
// resets, restores, finishes the match, and checks the hash and journal match
// an uninterrupted run. Invoked by `make snapshot`.

import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { Umpire } from "../clients/js/umpire.mjs";
import { intentLines, replay } from "../clients/js/run.mjs";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SCENARIO = resolve(ROOT, "scenarios/basic.jsonl");
const EXPECTED_HASH = readFileSync(resolve(ROOT, "expected/basic.hash"), "utf8").trim();

const lines = intentLines(readFileSync(SCENARIO, "utf8"));
const split = Math.min(3, lines.length - 1);

const full = await Umpire.load();
const uninterrupted = replay(full, lines);

const resumed = await Umpire.load();
for (const line of lines.slice(0, split)) resumed.submit(line);

const snapshot = resumed.snapshot();
const journalBefore = resumed.journal();
resumed.reset();
if (!resumed.snapshot().includes('"phase":"idle"')) {
  throw new Error("reset did not return the authority to idle");
}
resumed.restore(snapshot);
if (JSON.stringify(resumed.journal()) !== JSON.stringify(journalBefore)) {
  throw new Error("journal did not survive snapshot/restore");
}
for (const line of lines.slice(split)) resumed.submit(line);

const resumedHash = JSON.parse(resumed.snapshot()).commitment;
if (resumedHash !== uninterrupted.hash || resumedHash !== EXPECTED_HASH) {
  throw new Error(
    `hash mismatch: resumed ${resumedHash}, full ${uninterrupted.hash}, expected ${EXPECTED_HASH}`,
  );
}

console.log(`snapshot bytes : ${snapshot.length}`);
console.log(`journal        : ${journalBefore.length} entries restored intact`);
console.log(`full hash      : ${uninterrupted.hash}`);
console.log(`resumed hash   : ${resumedHash}`);
console.log("round-trip     : OK");
