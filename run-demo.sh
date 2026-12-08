#!/usr/bin/env sh
# Proves the extender loads and runs C# inside a foreign process -- using a linked-here stub host so no
# game/X11/GL is needed to see it work. The stub carries the client's build-id because #457's rot gate
# refuses an unknown host before discovery; a copy of sh is then run as the rot case.
set -e
cd "$(dirname "$0")"
B="$PWD/cx-linux-x64"
# cx_managed.so opens libicu by name, as the release build does; the game's runtime carries it, a bare host
# may not, and the dev shell names one (ICU_LIB).
LIBS="$B${ICU_LIB:+:$ICU_LIB}"

# A build and a boot take the machine from whoever is measuring or playing there, a session in another checkout included.
if pgrep -x nwmain-linux >/dev/null; then
  echo "run-demo: a client is running (pgrep nwmain-linux) -- refusing to start beside it" >&2
  exit 3
fi

# Same reason as run-proton.sh: this runs the STAGED artifacts, so without a build it happily
# smoke-tests the previous edit. ~20s when nothing changed; CX_NO_BUILD=1 to run what is staged.
[ -n "$CX_NO_BUILD" ] || ./build.sh
[ -f "$B/libcx.so" ] || { echo "run ./build.sh first"; exit 1; }
# ExtenderLog writes to the logs folder of the client's user directory, which is where a real SESSION's log
# lives too -- a headless run there would push the last game session's log along its parts. Give the demo its
# own HOME and XDG_DATA_HOME so the two can never collide: the settings file and the logs folder sit in the
# client's user directory under it, and a player's cx.cfg moves the defaults the SelfCheck suites assert.
DEMO_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/cx-demo.XXXXXX")"
chmod 700 "$DEMO_ROOT"
trap 'rm -rf "$DEMO_ROOT"' EXIT
DEMOHOME="$DEMO_ROOT/demo"
mkdir -p "$DEMOHOME"
# The logs folder of the user directory under a demo home: no engine reads nwn.ini here, so no alias moves it.
logs_of() { printf '%s' "$1/.local/share/Neverwinter Nights/logs"; }
LOG="$(logs_of "$DEMOHOME")/cx.log"

# #457: rot stands the WHOLE extender down, before discovery, keyed on the host's .note.gnu.build-id.
# /usr/bin/env is by definition a wrong build, so a demo that ran in it would prove the refusal and nothing
# else -- and every SelfCheck suite lives inside a service's Initialize. So the demo links a do-nothing host
# carrying a known build's id (tools/stub-host.sh) and runs in that.
# Named nwmain-*: the bootstrap loads into nothing else (the Steam runtime preloads its helpers too).
STUB="$DEMOHOME/nwmain-demo"
bash tools/stub-host.sh "$STUB" || exit 1

# Prepare all four isolated stub-host homes up front, then boot them in parallel: each home has its own
# HOME/XDG_DATA_HOME so the four processes share nothing mutable, cutting wall time ~3x.

# 1. Clean demo home: runs every SelfCheck suite in the staged NativeAOT image.
rm -rf "$DEMOHOME/.local"

# 2. Rot case (#457): a copy of sh is an unknown host build-id, so the extender must stand down whole.
# (sh, not env: a multi-call coreutils dispatches on argv[0] and refuses the name nwmain-rot; #633 needs it.)
ROTHOME="$DEMO_ROOT/rot"
rm -rf "$ROTHOME"; mkdir -p "$ROTHOME"
cp "$(readlink -f "$(command -v sh)")" "$ROTHOME/nwmain-rot"
ROTLOG="$(logs_of "$ROTHOME")/cx.log"

# 3. Old general.logs=0: the launch must still write cx.log and rotate the last launch into cx.1.log.
OFFHOME="$DEMO_ROOT/logs-off"
rm -rf "$OFFHOME"; mkdir -p "$OFFHOME/.local/share/Neverwinter Nights"
echo "general.logs=0" > "$OFFHOME/.local/share/Neverwinter Nights/cx.cfg"
OFFLOGS="$(logs_of "$OFFHOME")"
mkdir -p "$OFFLOGS"
echo "the last launch" > "$OFFLOGS/cx.log"

# 4. Populated cx.cfg: every self-check passes under SelfCheckGuard and cx.cfg survives unchanged.
CFGHOME="$DEMO_ROOT/cfg"
rm -rf "$CFGHOME"; mkdir -p "$CFGHOME/.local/share/Neverwinter Nights"
CFGFILE="$CFGHOME/.local/share/Neverwinter Nights/cx.cfg"
cat > "$CFGFILE" <<'EOF'
# player settings
actioncam.migrated=1
chat.w0.h=300
chat.w0.t0.label=All
chat.w0.t0.mask=ffffffff
chat.w0.w=520
chat.w0.x=60
chat.w0.y=40
chat.w1.h=280
chat.w1.t0.label=Party
chat.w1.t0.mask=00000040
chat.w1.w=400
chat.w1.x=600
chat.w1.y=40
chase.zoom=12
custom.unknown=keep_verbatim
dialog.maxheight=420
dialog.placed=1
dialog.w=640
dialog.x=150
dialog.y=200
interact.key=G
interact.lootkey=H
radial.p0=custom_pin
EOF
cp "$CFGFILE" "$CFGHOME/cx.cfg.before"
CFGLOG="$(logs_of "$CFGHOME")/cx.log"

echo ">> launching the demo hosts with the extender preloaded (4 cases in parallel)..."
HOME="$DEMOHOME" XDG_DATA_HOME="$DEMOHOME/.local/share" CX_MANAGED="$B/cx_managed.so" LD_LIBRARY_PATH="$LIBS" LD_PRELOAD="$B/libcx.so" "$STUB" >/dev/null &
pid_demo=$!
HOME="$ROTHOME" XDG_DATA_HOME="$ROTHOME/.local/share" CX_MANAGED="$B/cx_managed.so" LD_LIBRARY_PATH="$LIBS" LD_PRELOAD="$B/libcx.so" "$ROTHOME/nwmain-rot" -c true >/dev/null &
pid_rot=$!
HOME="$OFFHOME" XDG_DATA_HOME="$OFFHOME/.local/share" CX_MANAGED="$B/cx_managed.so" LD_LIBRARY_PATH="$LIBS" LD_PRELOAD="$B/libcx.so" "$STUB" >/dev/null &
pid_off=$!
HOME="$CFGHOME" XDG_DATA_HOME="$CFGHOME/.local/share" CX_MANAGED="$B/cx_managed.so" LD_LIBRARY_PATH="$LIBS" LD_PRELOAD="$B/libcx.so" "$STUB" >/dev/null &
pid_cfg=$!

wait "$pid_demo"
wait "$pid_rot"
wait "$pid_off"
wait "$pid_cfg"

mkdir -p "$PWD/build/demo"
SAVED_LOG="$PWD/build/demo/cx.log"
cp "$LOG" "$SAVED_LOG"

echo
echo ">> $SAVED_LOG (written from C#):"
cat "$SAVED_LOG"

# The verdict, shared with the fast self-check run (tools/selfcheck/run.sh) so the two end on the same lines.
sh tools/selfcheck/verdict.sh "$SAVED_LOG" || exit 1

echo
echo ">> rot case ($ROTLOG):"
grep 'host:' "$ROTLOG" || true
if ! grep -q 'standing down WHOLE' "$ROTLOG"; then
  echo ">> FAIL: rot gate did not stand the extender down in a foreign host"; exit 1
fi
if ! grep -q '0 service(s) discovered, 0 hook(s) installed' "$ROTLOG"; then
  echo ">> FAIL: the rot line did not report zero services and zero hooks"; exit 1
fi
echo ">> rot: extender stood down whole, nothing discovered."

echo
if [ "$(cat "$OFFLOGS/cx.1.log" 2>/dev/null)" != "the last launch" ] || grep -q 'the last launch' "$OFFLOGS/cx.log" || ! grep -q 'KnobFile.SelfCheck: passed' "$OFFLOGS/cx.log"; then
  echo ">> FAIL: with an old general.logs=0, a launch did not write cx.log and rotate the last one into cx.1.log ($OFFLOGS)"; exit 1
fi
echo ">> old general.logs=0: the launch wrote cx.log and rotated the last one."

if ! diff -u "$CFGHOME/cx.cfg.before" "$CFGFILE"; then
  echo ">> FAIL: self-checks modified cx.cfg on disk ($CFGFILE)"; exit 1
fi
if ! sh tools/selfcheck/verdict.sh "$CFGLOG" >/dev/null; then
  echo ">> FAIL: self-checks failed or leaked configuration with a populated cx.cfg ($CFGLOG):"
  sh tools/selfcheck/verdict.sh "$CFGLOG" || true
  exit 1
fi
echo ">> populated cx.cfg: self-checks passed and user config survived unchanged."

echo
echo "Attach to the real client with the launcher:"
echo "  NWN_BIN=/path/to/bin/linux-x86/nwmain-linux $B/cx-launch"
