#!/usr/bin/env bash
# reaches: rust/cx_vk/src/* tools/gates/*
# The Rust half of CX0004: vkQueueSubmit2, a wait on a timeline or the device, an acquire and a present are called
# only in rust/cx_vk/src/device/{sync,latency,present,pacer,interlude}.rs, the files that own the timelines and the acquire ring.
# The call list, the homes and the named exceptions are in rust-queue-sync.py.
cd "$(dirname "$0")/../.." || exit 2
python3 -I tools/gates/rust-queue-sync.py
