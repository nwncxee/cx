#!/usr/bin/env bash
# reaches: managed/* tools/gates/*
# Refuses unguarded self-check calls inside an IExtenderService's Initialize/Init* methods.
# Every self-check invoked at service init must go through SelfCheckGuard.Run (skipped in real player
# launches unless CX_SELFCHECK=1, isolated by a config snapshot) or SelfCheckGuard.Isolate (for boot
# safety contract gates), or be registered via [SelfCheckSuite].
cd "$(dirname "$0")/../.." || exit 2
python3 tools/gates/selfcheck-isolation.py
