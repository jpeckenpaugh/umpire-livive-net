#!/usr/bin/env python3
"""UMPIRE RPS-0 Python host.

RPS-0 is a subprocess adapter over the native CLI (stdlib only; no wasmtime).
It replays a scenario with `umpire-cli --scenario <file> --json`, forwards the
canonical event JSONL, and optionally compares it byte-for-byte against an
oracle file.

Rules live in the Rust authority. This script never interprets game state.
"""

import argparse
import json
import subprocess
import sys
from pathlib import Path

DEFAULT_CLI = "target/debug/umpire-cli"


def parse_args(argv):
    parser = argparse.ArgumentParser(
        prog="run.py",
        description="Replay an UMPIRE RPS-0 scenario through the native CLI.",
    )
    parser.add_argument(
        "--cli",
        default=DEFAULT_CLI,
        help=f"path to umpire-cli (default: {DEFAULT_CLI})",
    )
    parser.add_argument(
        "--scenario",
        help="JSONL intent transcript",
    )
    parser.add_argument(
        "--expected",
        help="oracle event file to compare byte-for-byte (e.g. expected/basic.events)",
    )
    parser.add_argument(
        "--manifest",
        action="store_true",
        help="pass --manifest through to the CLI",
    )
    parser.add_argument(
        "--journal",
        action="store_true",
        help="pass --journal through to the CLI (print journal wrapper lines)",
    )
    parser.add_argument(
        "--level",
        choices=("info", "warn", "diag"),
        help="pass --level through to the CLI (filters --journal output)",
    )
    args = parser.parse_args(argv)

    if not args.scenario and not args.manifest:
        parser.error("--scenario is required unless --manifest is given")
    if args.expected and not args.scenario:
        parser.error("--expected requires --scenario")
    return args


def build_command(args):
    cmd = [args.cli]
    if args.scenario:
        cmd.extend(["--scenario", args.scenario, "--json"])
    if args.manifest:
        cmd.append("--manifest")
    if args.journal:
        cmd.append("--journal")
    if args.level:
        cmd.extend(["--level", args.level])
    return cmd


def split_events(output):
    """Return the event JSONL prefix of `output`.

    With --journal the CLI appends wrapper lines (`{"seq":...}`) after the
    canonical event stream. Oracle comparison only covers the event prefix so
    `--expected` keeps working alongside `--journal`.
    """
    marker = b'{"seq":'
    if not output.startswith(marker):
        index = output.find(b"\n" + marker)
        if index >= 0:
            return output[: index + 1]
    else:
        return b""
    return output


def extract_hash(data):
    """Return the match_over hash from canonical JSONL, or None."""
    for line in data.splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        if event.get("event") == "match_over":
            value = event.get("hash")
            if isinstance(value, str):
                return value
    return None


def first_difference(actual, expected):
    limit = min(len(actual), len(expected))
    for index in range(limit):
        if actual[index] != expected[index]:
            return index
    if len(actual) != len(expected):
        return limit
    return None


def main(argv=None):
    args = parse_args(sys.argv[1:] if argv is None else argv)
    cmd = build_command(args)

    try:
        completed = subprocess.run(cmd, capture_output=True, check=False)
    except FileNotFoundError:
        sys.stderr.write(
            f"run.py: CLI not found at {args.cli!r}.\n"
            f"run.py: build it with `cargo build -p umpire-cli` or pass --cli.\n"
        )
        return 2
    except OSError as exc:
        sys.stderr.write(f"run.py: failed to run {cmd[0]!r}: {exc}\n")
        return 2

    sys.stdout.buffer.write(completed.stdout)
    sys.stdout.buffer.flush()

    if completed.stderr:
        sys.stderr.buffer.write(completed.stderr)
        sys.stderr.buffer.flush()

    # The CLI exits 3 when a transcript contained a rejected intent. That is a
    # successful, canonical run (the `rejected` events are in the output), not a
    # transport failure. Anything else is a real error.
    rejected_run = completed.returncode == 3
    if completed.returncode not in (0, 3):
        sys.stderr.write(f"run.py: CLI exited with status {completed.returncode}\n")
        return completed.returncode
    if rejected_run:
        sys.stderr.write("run.py: note: CLI reported rejected intent(s) (status 3)\n")

    output = completed.stdout
    event_output = split_events(output) if args.journal else output
    actual_hash = extract_hash(event_output)

    if output and not output.endswith(b"\n"):
        sys.stderr.write("run.py: warning: CLI output does not end with a newline\n")

    if args.expected:
        expected_path = Path(args.expected)
        try:
            expected = expected_path.read_bytes()
        except OSError as exc:
            sys.stderr.write(f"run.py: cannot read expected file {expected_path}: {exc}\n")
            return 2

        if event_output != expected:
            offset = first_difference(event_output, expected)
            sys.stderr.write(
                f"run.py: event stream differs from {expected_path} "
                f"(first difference at byte {offset})\n"
            )
            return 1

        hash_path = expected_path.with_suffix(".hash")
        if hash_path.exists():
            wanted_hash = hash_path.read_text(encoding="utf-8").strip()
            if actual_hash is None:
                sys.stderr.write(
                    f"run.py: {hash_path} exists but the run produced no match_over line; "
                    "hash not compared\n"
                )
            elif actual_hash != wanted_hash:
                sys.stderr.write(
                    f"run.py: hash mismatch: actual {actual_hash}, expected {wanted_hash}\n"
                )
                return 1

        suffix = f", hash {actual_hash}" if actual_hash else ""
        sys.stderr.write(f"run.py: OK — matches {expected_path}{suffix}\n")
        # A matching oracle is a conformance success even when the CLI used
        # status 3 to flag that the transcript contained rejections.
        return 0

    return 3 if rejected_run else 0


if __name__ == "__main__":
    sys.exit(main())
