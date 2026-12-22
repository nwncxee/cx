#!/usr/bin/env bash
# reaches: build.sh build-win.sh build-win-native.sh packaging/*.sh tools/*.sh tools/deps.json tools/gates/*
# A build script that reads a file under build/deps/, itself or through a script it runs, must fetch it with
# tools/deps.py. PR CI restores build/deps from a cache and a release does not, so a missing fetch first fails on a tag.
cd "$(dirname "$0")/../.." || exit 2
python3 tools/gates/deps-fetched.py --self-test >/dev/null || { echo "deps-fetched: its own self-test failed" >&2; exit 2; }
exec python3 tools/gates/deps-fetched.py "$@"
