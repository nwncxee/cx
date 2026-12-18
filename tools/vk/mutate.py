#!/usr/bin/env python3
"""Replaces one whole line of a file with another, or removes it, for tools/vk/mutants.sh.

Usage: mutate.py [--after <anchor line>] <file> <old line> [<new line>]

The old line must be in the file exactly once, counting its indentation and ignoring its line ending: a mutant that
lands in two places, or in none because the code moved, is a control that checks nothing, so it exits 1 and says so
rather than editing. With no new line the old one is removed.

--after names a line that must itself be in the file exactly once (a function's signature, say); the old line is
then looked for only between it and the next line that starts in column 0 with a closing brace, and must be there
exactly once. That picks one of two functions that end the same way without naming a line number.
"""
import sys


def main(path, old, new, anchor):
    lines = open(path, encoding='utf-8').read().splitlines(keepends=True)
    bare = [l.rstrip('\r\n') for l in lines]
    lo, hi = 0, len(bare)
    if anchor is not None:
        marks = [i for i, l in enumerate(bare) if l == anchor]
        if len(marks) != 1:
            print(f'!! {path} holds the anchor line {len(marks)} time(s), not once', file=sys.stderr)
            return 1
        lo = marks[0] + 1
        hi = next((i for i in range(lo, len(bare)) if bare[i].startswith('}')), len(bare))
    at = [i for i in range(lo, hi) if bare[i] == old]
    if len(at) != 1:
        where = 'that line' if anchor is None else 'that line under its anchor'
        print(f'!! {path} holds {where} {len(at)} time(s), not once', file=sys.stderr)
        return 1
    i = at[0]
    end = lines[i][len(bare[i]):]
    lines[i:i + 1] = [] if new is None else [new + end]
    open(path, 'w', encoding='utf-8').write(''.join(lines))
    return 0


args = sys.argv[1:]
after = None
if len(args) >= 2 and args[0] == '--after':
    after, args = args[1], args[2:]
if len(args) not in (2, 3):
    print(__doc__, file=sys.stderr)
    sys.exit(2)
sys.exit(main(args[0], args[1], args[2] if len(args) == 3 else None, after))
