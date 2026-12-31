#!/usr/bin/env bash
# reaches: rust/* tools/gates/*
# Refuses a hook chain slot (an AtomicPtr that read_slot reads) given a cell whose function address was never exposed:
# undefined behaviour that runs fine natively, so only Miri, in CI, would say so.
cd "$(dirname "$0")/../.." || exit 2
python3 tools/gates/rust-slot-cells.py --self-test && python3 tools/gates/rust-slot-cells.py
