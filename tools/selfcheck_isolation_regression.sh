#!/usr/bin/env bash
# Regression test for tools/gates/selfcheck-isolation.sh: proves an unguarded self-check call inside an
# IExtenderService.Initialize is refused, while calls wrapped in SelfCheckGuard.Run or SelfCheckGuard.Isolate pass.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d "${TMPDIR:-/tmp}/cx-selfcheck-isolation.XXXXXX")
trap 'rm -rf "$tmp"' EXIT

cat > "$tmp/Clean.cs" <<'CS'
public sealed class CleanService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        SelfCheckGuard.Run("Clean", log, () => Foo.SelfCheck(log));
        if (!SelfCheckGuard.Isolate("Gate", log, () => BarSelfCheck.Run(log))) return;
    }
}
CS
python3 tools/gates/selfcheck-isolation.py --root "$tmp" || { echo "!! clean service was refused" >&2; exit 1; }

cat > "$tmp/BadDirect.cs" <<'CS'
public sealed class BadDirectService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        Foo.SelfCheck(log);
    }
}
CS
if python3 tools/gates/selfcheck-isolation.py --root "$tmp" >/dev/null 2>&1; then
  echo "!! unguarded Foo.SelfCheck(log) in Initialize was not refused" >&2
  exit 1
fi
rm -f "$tmp/BadDirect.cs"

cat > "$tmp/BadHelper.cs" <<'CS'
public sealed class BadHelperService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks) => InitSub(log);
    private static void InitSub(ExtenderLog log)
    {
        VoiceMenuRegressions.SelfCheck(log);
    }
}
CS
if python3 tools/gates/selfcheck-isolation.py --root "$tmp" >/dev/null 2>&1; then
  echo "!! unguarded regression check in Init* helper was not refused" >&2
  exit 1
fi

echo ">> selfcheck-isolation gate regression: passed"
