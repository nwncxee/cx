#!/usr/bin/env bash
# reaches: managed/*.cs tools/gates/*
# A C# struct whose size is written down -- pinned by a self-check (Unsafe.SizeOf<T>() == N, sizeof(T) == N) or
# stated in its doc comment ("(N bytes)") -- must be that size. mirror-sizes.py lays the struct out from its
# fields and refuses a number that disagrees, so a field added to an FFI mirror fails here, in a couple of seconds,
# rather than when the self-check suites boot. `python3 tools/gates/mirror-sizes.py -v` lists each struct read.
cd "$(dirname "$0")/../.." || exit 2
python3 tools/gates/mirror-sizes.py --self-test >/dev/null || { echo "mirror-sizes: its own self-test failed" >&2; exit 2; }
exec python3 tools/gates/mirror-sizes.py "$@"
