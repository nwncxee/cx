#!/usr/bin/env bash
# reaches: rust/cx_host/src/services/* rust/cx_vk/src/* rust/cx_alloy/src/* tools/gates/*
# Mirrors statics.sh for Rust host services, the Vulkan backend (rust/cx_vk) and the Rust passes (rust/cx_alloy): mutable state belongs to one
# lifetime owner (`LazyGlobal<SpinMutex<...State>>`, `SpinMutex<...State>`, `...Hooks`, or `AreaSlot<T>`/`AreaOwned<T>`),
# not loose top-level `Atomic*` or `static mut` globals. `AtomicPtr` trampolines and `KnobRef` keys are free.
# The ratchet lets each file's count fall only; new files start at baseline 0.
# `python3 tools/gates/rust-statics.py -v` lists each counted static.
cd "$(dirname "$0")/../.." || exit 2
python3 tools/gates/rust-statics.py | bash tools/gates/ratchet.sh tools/gates/rust-statics.baseline "$@"
