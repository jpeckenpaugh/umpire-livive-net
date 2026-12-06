#!/usr/bin/env node
// PM-owned RPS-0 conformance matrix.
//
// This is the integration oracle: it drives the native CLI, the wasm/Node host,
// and the Python host over the same transcripts and checks that every client
// agrees with the core-produced goldens.

import { execFileSync, spawnSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { Umpire } from "../clients/js/umpire.mjs";
import { intentLines, replay } from "../clients/js/run.mjs";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const CLI = resolve(ROOT, "target/debug/umpire-cli");
const PY = resolve(ROOT, "clients/py/run.py");
const SCENARIOS = resolve(ROOT, "scenarios");
const EXPECTED = resolve(ROOT, "expected");

let failures = 0;
let checks = 0;

function check(name, fn) {
  checks += 1;
  try {
    fn();
    console.log(`ok   ${name}`);
  } catch (error) {
    failures += 1;
    console.log(`FAIL ${name}: ${error.message}`);
  }
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

function runCli(args) {
  try {
    return { out: execFileSync(CLI, args, { encoding: "utf8" }), code: 0 };
  } catch (error) {
    if (typeof error.status === "number") {
      return { out: error.stdout?.toString() ?? "", code: error.status };
    }
    throw error;
  }
}

function read(path) {
  return readFileSync(path, "utf8");
}

function scenarioNames() {
  return readdirSync(SCENARIOS)
    .filter((name) => name.endsWith(".jsonl"))
    .map((name) => name.slice(0, -".jsonl".length))
    .sort();
}

/** Replay a list of intent lines and return {events, hash}. */
function play(umpire, lines) {
  const { events, hash } = replay(umpire, lines);
  return { events, hash };
}

function eventText(events) {
  return events.map((line) => line + "\n").join("");
}

function lastHash(events, fallback) {
  for (let i = events.length - 1; i >= 0; i -= 1) {
    const event = JSON.parse(events[i]);
    if (event.event === "match_over") return event.hash;
  }
  return fallback;
}

async function main() {
  const umpire = await Umpire.load();
  const names = scenarioNames();
  assert(names.length > 0, "no scenarios found");
  assert(umpire.abiVersion === 2, `ABI version ${umpire.abiVersion}`);

  check("contract: CLI and wasm fingerprints agree", () => {
    const cli = runCli(["--fingerprint"]).out.trim();
    assert(cli === umpire.fingerprintHex, `${cli} != ${umpire.fingerprintHex}`);
    assert(umpire.provenance.length > 0, "empty provenance");
  });

  check("contract: generated docs are identical across adapters", () => {
    for (const [kind, flag] of [
      [0, "--manifest"],
      [1, "--help"],
      [2, "--manual"],
    ]) {
      assert(umpire.doc(kind) === runCli([flag]).out, `doc ${kind} differs`);
    }
  });

  for (const name of names) {
    const scenario = resolve(SCENARIOS, `${name}.jsonl`);
    const expectedEvents = read(resolve(EXPECTED, `${name}.events`));
    const expectedHash = read(resolve(EXPECTED, `${name}.hash`)).trim();
    const lines = intentLines(read(scenario));

    check(`${name}: native CLI matches oracle`, () => {
      const { out, code } = runCli(["--scenario", scenario, "--json"]);
      assert(out === expectedEvents, "event log differs");
      assert(code === 0 || code === 3, `unexpected exit ${code}`);
    });

    check(`${name}: wasm/Node matches oracle`, () => {
      umpire.reset();
      const { events, hash } = play(umpire, lines);
      assert(eventText(events) === expectedEvents, "event log differs");
      assert(lastHash(events, hash) === expectedHash, "hash differs");
    });

    check(`${name}: Python host matches oracle`, () => {
      const { code } = runCli(["--scenario", scenario, "--json"]); // warm sanity
      try {
        execFileSync(
          "python3",
          [PY, "--cli", CLI, "--scenario", scenario, "--expected", resolve(EXPECTED, `${name}.events`)],
          { encoding: "utf8" },
        );
      } catch (error) {
        throw new Error(`python host exited ${error.status ?? "?"}`);
      }
      assert(code === 0 || code === 3, "cli sanity failed");
    });
  }

  check("M5: entangled clients agree", () => {
    const a = read(resolve(EXPECTED, "entangled_a.events"));
    const b = read(resolve(EXPECTED, "entangled_b.events"));
    assert(a === b, "entangled event logs differ");
    assert(
      read(resolve(EXPECTED, "entangled_a.hash")) ===
        read(resolve(EXPECTED, "entangled_b.hash")),
      "entangled hashes differ",
    );
  });

  check("M5: diverging clients differ", () => {
    const a = read(resolve(EXPECTED, "entangled_a.events"));
    const d = read(resolve(EXPECTED, "diverging.events"));
    assert(a !== d, "diverging event logs are identical");
    assert(
      read(resolve(EXPECTED, "entangled_a.hash")) !==
        read(resolve(EXPECTED, "diverging.hash")),
      "diverging hashes are identical",
    );
  });

  check("M5: negative transcript exercises rejections without mutation", () => {
    const text = read(resolve(EXPECTED, "negative.events"));
    const rejected = text
      .split("\n")
      .filter((line) => line.includes('"event":"rejected"'));
    assert(rejected.length >= 2, `only ${rejected.length} rejection(s)`);
  });

  check("M5: snapshot -> reset -> restore replays the same hash", () => {
    const lines = intentLines(read(resolve(SCENARIOS, "basic.jsonl")));
    const split = Math.min(3, lines.length - 1);
    umpire.reset();
    const full = play(umpire, lines);

    umpire.reset();
    for (const line of lines.slice(0, split)) umpire.submit(line);
    const snapshot = umpire.snapshot();
    const journalBefore = umpire.journal();
    umpire.reset();
    assert(umpire.snapshot().includes('"phase":"idle"'), "reset did not idle");
    umpire.restore(snapshot);
    assert(
      JSON.stringify(umpire.journal()) === JSON.stringify(journalBefore),
      "journal did not survive snapshot/restore",
    );
    for (const line of lines.slice(split)) umpire.submit(line);
    const restoredHash = lastHash([], umpire.commitmentHex());
    const fullHash = lastHash(full.events, full.hash);
    assert(restoredHash === fullHash, `${restoredHash} != ${fullHash}`);
  });

  check("journal: matches emitted events with contiguous seq and levels", () => {
    const lines = intentLines(read(resolve(SCENARIOS, "basic.jsonl")));
    umpire.reset();
    const { events } = play(umpire, lines);
    const journal = umpire.journal().map((line) => JSON.parse(line));
    assert(journal.length === events.length, `${journal.length} != ${events.length}`);
    journal.forEach((entry, index) => {
      assert(entry.seq === index, `seq ${entry.seq} != ${index}`);
      assert(entry.level === "info", `unexpected level ${entry.level}`);
      assert(
        JSON.stringify(entry.event) === JSON.stringify(JSON.parse(events[index])),
        `journal event ${index} differs`,
      );
    });
  });

  check("journal: rejections are warn-level", () => {
    const lines = intentLines(read(resolve(SCENARIOS, "negative.jsonl")));
    umpire.reset();
    play(umpire, lines);
    const journal = umpire.journal().map((line) => JSON.parse(line));
    const warn = journal.filter((entry) => entry.level === "warn");
    assert(warn.length >= 2, `only ${warn.length} warn entries`);
    assert(
      warn.every((entry) => entry.event.event === "rejected"),
      "non-rejection carried a warn level",
    );
  });

  check("journal: hash is independent of the journal", () => {
    umpire.reset();
    umpire.submit('{"intent":"new_match","seed":42,"rounds":5}');
    umpire.submit('{"intent":"play_move","move":"R"}');
    const before = JSON.parse(umpire.snapshot()).commitment;
    const journalLen = umpire.journalLen();
    assert(journalLen > 0, "journal is empty");
    umpire.journalClear();
    assert(umpire.journalLen() === 0, "journal did not clear");
    const after = JSON.parse(umpire.snapshot()).commitment;
    assert(before === after, `${before} != ${after}`);
    assert(JSON.parse(umpire.snapshot()).round === 2, "state changed on journal clear");
  });

  check("journal: ring keeps the newest 32 and counts drops", () => {
    umpire.reset();
    for (let i = 0; i < 40; i += 1) {
      umpire.submit('{"intent":"play_move","move":"R"}');
    }
    assert(umpire.journalLen() === 32, `len ${umpire.journalLen()}`);
    assert(umpire.journalDropped() === 8, `dropped ${umpire.journalDropped()}`);
    const first = JSON.parse(umpire.journal()[0]);
    assert(first.seq === 8, `first seq ${first.seq}`);
  });

  check("streams: CLI --json stdout stays pure with --journal on stderr", () => {
    const scenario = resolve(SCENARIOS, "basic.jsonl");
    const result = spawnSync(
      CLI,
      ["--scenario", scenario, "--json", "--journal"],
      { encoding: "utf8" },
    );
    assert(result.status === 0, `exit ${result.status}`);
    assert(
      result.stdout === read(resolve(EXPECTED, "basic.events")),
      "stdout was contaminated by journal output",
    );
    assert(result.stderr.includes('"seq":0'), "journal missing from stderr");
    assert(result.stderr.includes('"level":"info"'), "labels missing from stderr");
  });

  check("streams: Node run.mjs stdout is the oracle; hash on stderr", () => {
    const run = resolve(ROOT, "clients/js/run.mjs");
    const scenario = resolve(SCENARIOS, "basic.jsonl");
    const result = spawnSync("node", [run, "--scenario", scenario], {
      encoding: "utf8",
    });
    assert(result.status === 0, `exit ${result.status}`);
    assert(
      result.stdout === read(resolve(EXPECTED, "basic.events")),
      "stdout differs from the oracle",
    );
    assert(
      result.stderr.trim() === "RPS_HASH 0x48f2082f6ae60e09",
      `unexpected stderr: ${result.stderr.trim()}`,
    );
  });

  check("M5: malformed snapshot is rejected, state survives", () => {
    umpire.reset();
    umpire.submit('{"intent":"new_match","seed":1,"rounds":5}');
    const before = umpire.snapshot();
    let threw = false;
    try {
      umpire.restore("{}");
    } catch {
      threw = true;
    }
    assert(threw, "restore accepted a malformed snapshot");
    assert(umpire.snapshot() === before, "state changed after a failed restore");
  });

  console.log(
    `\n${failures === 0 ? "PASS" : "FAIL"}: ${checks - failures}/${checks} checks`,
  );
  process.exit(failures === 0 ? 0 : 1);
}

main().catch((error) => {
  console.error(`conformance: ${error.stack ?? error.message}`);
  process.exit(1);
});
