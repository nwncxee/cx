"""A click holds its button long enough for a GUI button to register the press.

xtool's click and rclick sent the press and the release in one burst, so a NUI button under the
pointer never saw itself held and did not fire; btn and down/up already hold for 50 ms. Run offline:
python3 tools/live/xtool_test.py (no X server, no python-xlib: both are stubbed here).
"""
import os
import sys
import types

events = []


def _module(name, **attrs):
    mod = types.ModuleType(name)
    mod.__dict__.update(attrs)
    sys.modules[name] = mod
    return mod


X = _module("Xlib.X", MotionNotify=6, ButtonPress=4, ButtonRelease=5, KeyPress=2, KeyRelease=3,
            RevertToParent=2, CurrentTime=0, IsViewable=2)
xtest = _module("Xlib.ext.xtest", fake_input=lambda dpy, kind, detail=0, **kw: events.append((kind, detail)))
_module("Xlib", X=X, display=_module("Xlib.display"), XK=_module("Xlib.XK"))
_module("Xlib.ext", xtest=xtest)
_module("Xlib.protocol", event=_module("Xlib.protocol.event"))

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import xtool  # noqa: E402

xtool.time.sleep = lambda s: events.append(("sleep", s))


class Display:
    def screen(self):
        tree = types.SimpleNamespace(children=[])
        return types.SimpleNamespace(root=types.SimpleNamespace(query_tree=lambda: tree))

    def sync(self):
        events.append(("sync",))


def held_for(step, button):
    """Seconds slept between the button's press reaching the server and its release, or None with no sync between."""
    events.clear()
    xtool.cmd_keys(Display(), step)
    press = events.index((X.ButtonPress, button))
    release = events.index((X.ButtonRelease, button))
    between = events[press + 1:release]
    if ("sync",) not in between:
        return None
    return sum(e[1] for e in between[between.index(("sync",)):] if e[0] == "sleep")


fail = 0
for step, button in (("click:10,20", 1), ("rclick:10,20", 3), ("btn:1", 1)):
    held = held_for(step, button)
    ok = held is not None and held >= 0.05
    fail |= not ok
    print(("ok   " if ok else "FAIL ") + f"{step} holds button {button} " +
          (f"{held * 1000:.0f} ms" if held is not None else "with no sync after the press") +
          ("" if ok else ", wanted at least 50 ms after the press is synced"))
sys.exit(fail)
