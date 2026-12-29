#!/usr/bin/env python3
"""The Vulkan calls that submit to a queue or bind sparse memory on one, block on the GPU, acquire a swapchain image or present, refused in
rust/cx_vk outside the files that own the timelines.

Every graphics submit signals the timeline every lifetime waits on, the acquire semaphores are a ring one funnel
turns, and a present consumes what the frame's submit signalled; a second path for any of them hands out signals
nothing waits on. CX0004 keeps the C# shim to the exports that do them; this keeps Rust to the files behind those
exports. A line comment is not read, and a builder method of the same name counts as the call: the present's own
`wait_semaphores` list sits in a home anyway.
"""
import os
import re
import sys

ROOT = 'rust/cx_vk/src'

# sync.rs submits, binds and waits; latency.rs sleeps on its own timeline; present.rs acquires, presents and idles the
# device to remake a swapchain; pacer.rs waits for the frames present.rs hands it before it presents them;
# interlude.rs draws and presents on its own timeline while the game thread is busy, under the same queue lock.
HOMES = (
    'rust/cx_vk/src/device/sync.rs',
    'rust/cx_vk/src/device/latency.rs',
    'rust/cx_vk/src/device/present.rs',
    'rust/cx_vk/src/device/pacer.rs',
    'rust/cx_vk/src/device/interlude.rs',
)

# (file, call): why it may stay. Each must still be in the tree, so a moved call leaves no standing permission.
EXCEPTIONS = {
    ('rust/cx_vk/src/api.rs', 'device_wait_idle'):
        'fx_forget idles the device before it drops the FSR and DoF contexts; a self-check path, on the game thread',
}

CALL = re.compile(r'\b(queue_submit2?|queue_bind_sparse|queue_wait_idle|device_wait_idle|wait_semaphores|wait_for_fences'
                  r'|acquire_next_image2?|queue_present|latency_sleep)\b\s*\)?\s*\(')


def main():
    missing = [h for h in HOMES if not os.path.isfile(h)]
    if missing:
        sys.exit(f'!! rust-queue-sync: no {", ".join(missing)} -- the timelines moved; name their new home here')
    bad, used = [], set()
    for folder, _, names in os.walk(ROOT):
        for name in sorted(names):
            path = os.path.join(folder, name).replace(os.sep, '/')
            if not name.endswith('.rs') or path in HOMES:
                continue
            with open(path, encoding='utf-8', errors='replace') as f:
                for n, line in enumerate(f, 1):
                    for m in CALL.finditer(line.split('//', 1)[0]):
                        if (path, m.group(1)) in EXCEPTIONS:
                            used.add((path, m.group(1)))
                        else:
                            bad.append(f'{path}:{n}: {m.group(1)}')
    stale = sorted(set(EXCEPTIONS) - used)
    for line in bad:
        print(line, file=sys.stderr)
    for path, call in stale:
        print(f'{path}: {call} is excepted but no longer called there', file=sys.stderr)
    if bad:
        print('!! rust-queue-sync: a queue submit, wait, acquire or present outside device/{sync,latency,present,pacer,interlude}.rs '
              '(above); call the function those files export for it', file=sys.stderr)
    if stale:
        print('!! rust-queue-sync: an exception outlived its call (above); drop it from rust-queue-sync.py',
              file=sys.stderr)
    return 1 if bad or stale else 0


if __name__ == '__main__':
    sys.exit(main())
