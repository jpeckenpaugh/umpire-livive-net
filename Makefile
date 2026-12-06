# UMPIRE RPS-0 — common commands.
#
# Override variables on the command line, e.g.:
#   make play SEED=7 MOVES=S,S,P,R,R
#   make journal SCENARIO=negative LEVEL=warn
#   make node SCENARIO=diverging

SHELL   := /bin/sh
SEED    ?= 42
ROUNDS  ?= 5
MOVES   ?= R,P,S,R,P
SCENARIO?= basic
LEVEL   ?= warn
PORT    ?= 8000

CLI  := target/debug/umpire-cli
WASM := target/wasm32-unknown-unknown/release/umpire_wasm.wasm

.PHONY: help all check test fmt fmt-check build conformance play events \
        journal node python wasm serve snapshot clean

help:
	@printf '%s\n' \
	  'UMPIRE RPS-0 targets:' \
	  '  make check          fmt check + cargo test + conformance' \
	  '  make test           cargo test (core, CLI golden, journal)' \
	  '  make conformance    full matrix (builds wasm; 28 checks)' \
	  '  make play           human-readable match (SEED, ROUNDS, MOVES)' \
	  '  make events         canonical JSONL for SCENARIO' \
	  '  make journal        journal to stderr for SCENARIO (LEVEL filter)' \
	  '  make node           replay SCENARIO through wasm/Node' \
	  '  make python         replay SCENARIO through the Python host' \
	  '  make wasm           build umpire.wasm' \
	  '  make serve          build + serve web/ on PORT' \
	  '  make snapshot       snapshot -> reset -> restore round-trip demo' \
	  '  make fmt            format Rust sources' \
	  '  make clean          remove build artifacts'

all: check

check: fmt-check test conformance

fmt:
	cargo fmt --all

fmt-check:
	cargo fmt --all -- --check

test:
	cargo test

build:
	cargo build -p umpire-cli

conformance:
	./scripts/conformance.sh

play: build
	$(CLI) --seed $(SEED) --rounds $(ROUNDS) --moves $(MOVES)

events: build
	$(CLI) --scenario scenarios/$(SCENARIO).jsonl --json

journal: build
	@$(CLI) --scenario scenarios/$(SCENARIO).jsonl --journal --level $(LEVEL) >/dev/null; \
	  status=$$?; [ $$status -eq 0 ] || [ $$status -eq 3 ]

node: wasm
	node clients/js/run.mjs --scenario scenarios/$(SCENARIO).jsonl

python: build
	python3 clients/py/run.py --scenario scenarios/$(SCENARIO).jsonl \
		--expected expected/$(SCENARIO).events

wasm:
	cargo build -p umpire-wasm --release --target wasm32-unknown-unknown

serve: wasm
	cp $(WASM) web/umpire.wasm
	@printf 'serving web/ on http://localhost:%s/\n' "$(PORT)"
	python3 -m http.server $(PORT) --directory web

snapshot: wasm
	node scripts/snapshot-demo.mjs

clean:
	cargo clean
	rm -f web/umpire.wasm
