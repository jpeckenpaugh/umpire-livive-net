#!/bin/sh
# Thin POSIX-sh host: build the native CLI if needed, then replay one scenario.
#
#   clients/sh/minimal.sh [scenario.jsonl] [extra umpire-cli args...]
#
# With no argument it runs scenarios/basic.jsonl. Output is canonical JSONL.
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH= cd -- "$here/../.." && pwd)

if [ "$#" -gt 0 ]; then
    scenario=$1
    shift
else
    scenario="$root/scenarios/basic.jsonl"
fi

bin="$root/target/debug/umpire-cli"
if [ ! -x "$bin" ]; then
    (cd "$root" && cargo build -p umpire-cli)
fi

exec "$bin" --scenario "$scenario" --json "$@"
