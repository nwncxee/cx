#!/usr/bin/env bash
# reaches: rust/* tools/gates/*
# Refuses Rust #[cfg(test)] modules where two or more #[test] functions call reset_for_test()
# (directly or via a local test helper) without holding a shared test mutex (e.g. TEST_LOCK: SpinMutex<()>).
# Parallel `cargo test` runs those tests concurrently against the same global state and causes CI flakes.
cd "$(dirname "$0")/../.." || exit 2
python3 tools/gates/rust-test-locks.py
