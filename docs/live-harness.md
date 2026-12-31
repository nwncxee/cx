# The live harness

`tools/live/run-live.sh` boots the real client with this worktree's CX, lands it in a playable area
with a character, soaks for N seconds, captures the logs and screenshots, shuts it down and prints
PASS or FAIL. It is for verifying that a change *works in the game* -- the thing `run-demo.sh`, which
runs the framework in a stub host with no GPU and no engine, cannot tell you.

    tools/live/run-live.sh                             # defaults: 20 s in The Dark Ranger's Treasure
    tools/live/run-live.sh --seconds 60 --out /tmp/x
    tools/live/run-live.sh --module Kingmaker --cfg 'alloy.enabled=0'
    tools/live/run-live.sh --keys 'key:Return;type:/alloy snap;key:Return' --cfg 'general.commands=1'
    tools/live/run-live.sh --ladder                    # the scripted ladder below (70 s)

Options: `--module NAME` `--seconds N` `--cfg 'key=value'` (repeatable) `--out DIR` `--keys SCRIPT`
`--char NAME` `--width W` `--height H` `--boot-timeout N` `--min-lit N` `--keep` `--beside-client` `--long-slot SECONDS` `--ladder` `--text-bubbles N` (the game's text bubble mode: 0 off, 1 text only, 2 full) `--camera-mode N` (0 chase, 1 top-down, 2 driving) `--fps N` (the game's own frame limiter, off by default).
`--beside-client` lets a run start when another game client (`nwmain-linux` or `nwmain.exe`) the harness did not launch is already running, such as a developer's own open game. Harness runs still queue on the machine-wide `live.lock`, and only the run's own tagged processes are ever signalled or cleaned up; because the two clients share the GPU, the run notes at start and in `summary.txt` that its timing and perf numbers are not comparable.
`--move-alias NAME` (repeatable) moves the run's folder for that `nwn.ini` alias (`NWSYNC`, `OVERRIDE`) to `$OUT/moved/` and points
the alias there, as a player who keeps it off the default drive does. `--stage DIR` runs another staged `cx-linux-x64/`, such as an
older build as the control for a fix.
`--first-run` writes no `cx.cfg`, so the run is a player who has just installed CX and the setup window comes up at the main menu; use it with
`--menu`. Every other run starts with `setup.stage=2`, the window answered. `--cfg setup.stage=1` brings it up for a new player whose
`cx.cfg` holds the run's other `--cfg` lines, `--cfg setup.stage=0` for one who had CX before the window existed. On opening and on
each page the window logs `SetupWindow: page=N scale=S window=x0,y0,x1,y1 use=... adjust=... skip=... card0=...` in screen pixels, for
`--keys` to press: `waitlog:SetupWindow. page=1:60000;click:<x>,<y>`.
`--stock` runs the client without CX, to check that what a server sends a CX client does no harm to one without it. It needs
OpenAL on the nix-ld path (`nixpkgs#openal.out`), which `cx-launch` otherwise brings, and grades no CX log line.
`--connect HOST:PORT` joins a running server instead of hosting a module. It needs a copy-on-write filesystem: the run gets
reflink copies of your `nwsync`, `hak`, `tlk` and `override`, and your originals stay untouched. It logs in with the copied `cdkey.ini`,
under the player name `CX Harness` when `settings.tml` has none. It is graded as `--menu` is, so `--keys` drives the login, and it refuses `--stock`.
A `--keys` step `waitlog:<regex>:<timeout ms>` blocks until a `cx.log` line after the last match matches, so a login with uneven timing waits on the client rather than a guess; a timeout stops the script. `perf-save.sh --connect HOST:PORT --login SCRIPT` measures on a server.
In a `--connect` run the start camera differs per login, so a fixed `scroll:` can land inside the character or do nothing. Frame a shot with several `hold:Left:700` turns and zoom notches, one shot each. Never send `key:Escape` to close chat: with chat already closed it opens the Options panel over every later shot.
Exit code 0 is PASS, 1 is FAIL, 2 is a setup problem (no build staged, no client, a client already
running without `--beside-client`, a stage built before `tools/live` or the runtime sources changed, a run longer than its turn). It works from any worktree: it runs the `cx-linux-x64/` staged next to it, so build first.

## NixOS outside the Steam runtime

NixOS runs the client through nix-ld. The harness needs five things a NixOS host may not have:

- `gamescope` from the host's own nixpkgs, not `nix/pins.lock`'s pin. Its Vulkan driver must match the host's
  glibc, or gamescope stops with "vulkan: failed to find physical device".
- `libGL.so.1` on the nix-ld library path, from libglvnd.
- `libvulkan.so.1` on the same path, from vulkan-loader.
- ICU on the same path. Without it the client dies before its first frame with "Couldn't find a valid ICU package".
- A `python3` with python-xlib, for keys and screenshots. The dev shell has one; a run without it stops at once (exit 2).

```sh
export PATH="$(nix build --no-link --print-out-paths nixpkgs#gamescope)/bin:$PATH"
export NIX_LD_LIBRARY_PATH="$(nix build --no-link --print-out-paths nixpkgs#libglvnd)/lib:$(nix build --no-link --print-out-paths nixpkgs#vulkan-loader)/lib:$(nix build --no-link --print-out-paths nixpkgs#icu.out)/lib:/run/opengl-driver/lib:$NIX_LD_LIBRARY_PATH"
tools/live/run-live.sh --nui
```

The caller's `LD_LIBRARY_PATH` reaches the client and never gamescope, so a run from a dev shell (whose libstdc++ comes
first on that path) still starts.

## Taking turns

Runs on one machine take turns on `live.lock`, whichever checkout they start from. A queued run waits up to 40 minutes. Once a
minute it says who holds the lock (pid, the folder it was started in, its output folder), for how long, for about how long in
all, and how many runs are queued. `CX_LIVE_LABEL` adds a name of your own to that line; without it, an agent's session id is used
when its tool sets one.

A turn is 5 minutes, counted from getting the lock. A run whose `--seconds` and `--keys` need more is refused before it queues
(exit 2), and one that runs over is cut (exit 2, no verdict). Split the work into several runs, or pass `--long-slot SECONDS` and
everyone else waits that long. `perf-save.sh` asks for the slot its `--soak` needs.

A small keeper process holds the lock (`tools/live/live-turn.sh`). When the run is gone, even killed with SIGKILL, the keeper stops
the client, removes the copied `cdkey.ini` and `nwnplayer.ini`, and frees the lock. INT and TERM end a run at once (exit 130
and 143).

`tools/live/run-proton-live.sh` and `run-proton.sh` pick Proton the same way (`tools/live/proton.sh`): `PROTON` when set,
else Steam's Proton Experimental, else the GE-Proton `nix/pins.lock` pins (the `win` shell's, or fetched with
`nix build` outside it). On NixOS they run it under `steam-run`
(`programs.steam`). Under GE-Proton in the headless harness, the client exits before CX loads: a run there writes no
`cx.log`, so a Windows live check needs Proton Experimental installed in Steam.

`tools/live/run-proton-live.sh` also needs freetype, libX11 and libXext on the same path, because Proton's wine loads them
through nix-ld. Without freetype, wine stops with "cannot find FreeType". Without libXext, the client never presents a frame.

```sh
export NIX_LD_LIBRARY_PATH="$(nix build --no-link --print-out-paths nixpkgs#freetype.out nixpkgs#libx11.out nixpkgs#libxext.out | sed 's|$|/lib|' | paste -sd:):$NIX_LD_LIBRARY_PATH"
tools/live/run-proton-live.sh --nui
```

`--ladder` and `--showcase NAME` host the same modules as `run-live.sh`, and their marks are in the run's `nwclientLog1.txt`.
Like `run-live.sh`, `run-proton-live.sh` queues on `live.lock`, refuses by default when `nwmain-linux` or `nwmain.exe` is already running, and accepts `--beside-client` (printing the same perf warning at start and in its summary), `--long-slot SECONDS` and `--stage DIR`.
Under Proton a shot can read back the frame from before the last one the client presented, so take the pair again before two
shots that match exactly count as evidence.

## How it works

**Nothing reaches the desktop.** The client runs inside `gamescope --backend headless`, which starts
its own nested Xwayland on a free display number and composites to nowhere. The GPU is the real one, and
what Alloy needs from it is **Vulkan 1.3** — `vulkaninfo` inside the nested display is the check, not
`glxinfo`, since Alloy stands down and the game runs vanilla on a host whose Vulkan probe refuses. The engine
still wants its GL libraries loadable either way, because it goes on running GL-shaped code against CX's
stubs. gamescope chooses the display number itself, so the harness reads it back out of gamescope's
log (`Starting Xwayland on :N`) -- there is no flag to pin it. Sound reaches nothing either.
`tools/live/isolate.sh` sets `ALSOFT_DRIVERS=null`, so OpenAL Soft mixes every frame and plays none of it, and points
PulseAudio, PipeWire and SDL audio at sockets that don't exist. The Proton run also disables wine's audio drivers.
It also exports `DISABLE_GAMESCOPE_WSI=1`: gamescope's machine-wide Vulkan WSI layer refuses a headless swapchain,
which stands Alloy down and leaves the run grading the engine's own renderer.

**Nothing outlives the run.** Every process the run starts carries `CX_LIVE_RUN=<tag>` in its environment, so the
harness finds its own processes even after they leave the launch tree, as `wineserver` does. A run FAILs when one of
them connects to the desktop's sound server (`sound server` in the summary, read with `pw-dump`) or is still alive
after shutdown (`leftovers`). Both runners kill every tagged process on exit, Ctrl-C included.

**Nothing of the user's is touched.** `$OUT/home` is a throwaway HOME and
`$OUT/home/.local/share/Neverwinter Nights` a throwaway user directory, passed to the client as
`-userdirectory`. `HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME` and `XDG_CONFIG_HOME` all point inside it,
which matters because CX resolves `cx.cfg` two different ways: boot settings through
`Native.DefaultUserDirectory` (the XDG path, before the engine exists) and everything after through
the engine's own resolved user directory. Pointing both at the same throwaway directory is what makes
the two agree -- see the `run-demo-reads-real-cfg` lesson, where only one of them was isolated and the
headless run silently bound the user's real knob values. `cx.log` follows the user directory's `logs/` (or `--move-alias LOGS`). The copied files are
`cdkey.ini`, `nwnplayer.ini`, `settings.tml` and `nwn.ini`; `nwn.ini` is nothing but absolute `Alias`
paths, so every one of them is rewritten to the throwaway directory, which is what keeps the engine's
`saves/`, `cache/`, `logs/` and `crashreport/` inside `$OUT`.

**It gets into the game with no clicking.** `+TestNewModule "<module>"` makes the client host the
module in-process (it logs `Server mode: Module Loaded`), join itself as Player 1, and take the
character sitting in `LOCALVAULT` -- so the harness drops exactly one stock pregenerated `.bic`
(`data/lcv/fighter.bic` by default, `--char` picks another) into the throwaway local vault and the
character select has nothing to ask about. A second character, or a broken one, puts a panel in front
of the harness: a `.bic` the engine rejects shows up as
`QuarantineInvalidCharacter: *** FAULT ***: Broken GFF` and the run then sits at the main menu
forever. The working directory must be `bin/linux-x86` or the client prints "Could not divine nwn base
data directory" and exits; `cx-launch` is used in its Steam shape (the command is its argument)
because its manual mode only forwards leading-dash options and `+TestNewModule` is not one.

**Shutdown.** In game the engine ignores `SDL_QUIT`, both from the window-manager close box and from
SDL's own `SIGTERM` handler, so the clean exit goes through the UI with synthetic XTEST input:
Escape, the entry below the Options panel's centre, the "Quit Neverwinter Nights?" prompt's Yes, then
the main menu's Exit and its prompt. Which of those steps does the work varies between runs, so the
sequence walks the whole path and the clicks that land on nothing cost a few idle seconds. If the UI
path fails the harness escalates `WM_DELETE_WINDOW` -> `SIGTERM` -> `SIGKILL`; the summary names
whichever ended the process. The engine only catches SIGSEGV, SIGABRT and SIGFPE
(`CrashReporter_Linux`), so a SIGKILL cannot be confused with a crash -- and crashes are counted
*before* shutdown starts, for the same reason. A report the engine writes during shutdown gets its own `shutdown crash` line in the summary, not graded: read that line, never the raw `crashreport/` folder, as the verdict.

## What a PASS means

Every clause is graded and named in the FAIL list, so a failure says which one:

| clause | evidence |
| --- | --- |
| frames presented | `UiHostService: first frame presented -- hook is LIVE` in `cx.log` |
| module loaded | `LoadModule): Loading Module:` in the engine's stdout |
| reached an area | the client's `SendPlayerToServerArea_AreaLoaded` actually leaving: the shadow bake's `hold released` / `passed through`, or the area edge when nothing holds the send (`holding the AreaLoaded send` is the START of the loading wait, not its end) |
| no hang | `cx.log` kept growing -- 60 s of silence from a live process is the freeze signature |
| no crash | no `*.nwcrash.txt` in the throwaway `crashreport/` before shutdown |
| screenshots | at least one PNG captured off the client's own window |
| self-checks | no `SelfCheck ... FAIL` and no `init threw` in `cx.log` |

`$OUT/cx.log` joins every part of the session's rolled log, oldest first, and the checks above read it. `$OUT` keeps `summary.txt`, `cx.log`, `engine-stdout.log`, `nwengineLog.txt`, `nwclientLog1.txt`,
`gamescope.log`, `xtool.log`, any crash report, and `shots/`. The summary also carries boot-to-area
time, the last reported Alloy part count, the client's peak RSS (`VmHWM`) and how it was shut down.

Two screenshots are taken, halfway through the soak and at its end. Judge the frame on
`02-settled.png`: `AreaLoaded` fires before the module's loading-screen overlay has faded and before
texture streaming has caught up, so `01-early.png` often still has the overlay on it. A longer
`--seconds` buys a cleaner pair.

## The ladder (`--ladder`)

Standing in one area proves the client boots. It does not prove the game *runs*: CX-120's higher
rungs need the PC to move, a conversation to open, combat to resolve and an area transition to load.
None of that is clickable from a headless harness, so the ladder makes the game do it to itself.

    tools/live/run-live.sh --ladder                     # == --module cxladder, 70 s soak

`--ladder` builds a module whose own OnClientEnter script schedules the whole session off
`DelayCommand` and marks each rung in the engine's log. The rungs, with their timings (the named
constants at the top of `tools/live/ladder/cxladder.nss` -- change them there, nowhere else):

| t | rung | marker |
| --- | --- | --- |
| 0 s | the PC joins | `CXLADDER: enter <name> in <area>` |
| 4 s | `ActionMoveToLocation` ~5.6 m across the inn floor | `CXLADDER: walk`, then `walked N.Nm` |
| 9 s | a `nw_innkeeper` is created in front of the PC and opens the module's own 2-node `.dlg` | `CXLADDER: talk` |
| 16 s | the talker is destroyed (which drops the dialogue UI), three hostile `nw_goblina` spawn, `ActionAttack` | `CXLADDER: combat`, then `combat-result N/3 down` |
| 30 s | `JumpToLocation` to the second area's stock respawn waypoint -- a real transition with a loading screen | `CXLADDER: area2 <area>` |
| 43 s | a plain NUI window opens at (400, 260), 300x200, for the window-layer shots | `CXLADDER: nui` |
| `--nui-close N` | that window is closed N s in, so `07n-nui*.png` catch a fade out; without the flag it stays open | `CXLADDER: nui-close` |
| 45 s | `JumpToLocation` back to where the PC joined -- the second transition | `CXLADDER: area1` |
| 48 s | the ladder is finished | `CXLADDER: done in <area>` |

Each of `enter walk talk combat area2 area1 done` is a graded clause: a missing one is a FAIL line
naming the rung, and a rung that detects its own failure (a blueprint or waypoint that is not there)
writes `CXLADDER: <rung>-FAILED: ...` and fails the run with its reason. The two audit lines are
graded too -- a `walked` under 1 m and a `combat-result 0/3` both fail, because a rung that ran is not
a rung that did anything. The ladder's areas fill a sliver of the recipe table, so a frame line saying
`RECIPES SPILLED`, `models evicted for recipes`, `RECIPES EVICTED IN USE` or `RECIPES RETIRED TWICE` fails
the run too: a boot self-check's counts leaked into the session, or the table broke. The grade reads those keys
from the `dbfeed: recipe fault keys:` line the client logs at boot, and a frame line with no such line fails. `$OUT/ladder-markers.txt` holds every marker the run saw and the summary
repeats them.

**Where the markers land.** `WriteTimestampedLogEntry` is a server-side call, but `+TestNewModule`
hosts the module inside the client's own process -- so there is one log and it is the client's:
`<userdir>/logs/nwclientLog1.txt`, timestamped by the engine, copied into `$OUT`. (The client formats
`LOGS:%sLog%01d` with both `nwclient` and `nwserver`, so the harness greps every log in the throwaway
`logs/` plus the engine's stdout; a build that routed the server half to `nwserverLog1.txt` would
still grade.)

**The PC is made immortal, and the character is not the one in the vault.** The first passing run
ended on the "You Are Dead" panel: the goblins got through the PC while it was back in the inn, so the
settled screenshot was a death prompt instead of a frame. The in-game character is *not* the
`fighter.bic` the harness drops into the local vault -- `+TestNewModule` joins with one of its own
("Aluvian Darkstar"), and it is nowhere near the vault character's 15 levels. `cxladder.nss` calls
`SetImmortal` on it at arm time: the fight still happens and the hits still land, the test character
just cannot lose. If it dies anyway the ladder says so (`done-FAILED: the PC died`) and the run fails.

**The ladder arms on the area, not on the login.** `OnClientEnter` fires while the PC is still between
areas: `GetArea(oPC)` is `OBJECT_INVALID` there, so a location built from it is nowhere, and the
engine runs no delayed command during the load and then fires every expired one at once. The first
version of this ladder scheduled straight off `OnClientEnter` and logged a `walked 0.0m`, a talker
that would not spawn, and three rungs in the same second. `cxladder.nss` now polls every half second
until the PC has an area and starts its clock there. That is also why `walked N.Nm` is graded and not
just `walk`: a rung that ran is not a rung that did anything.

The ladder also drives the pointer: `xtool.py keys` grew a `move:x,y` step (motion with no button, so
the engine runs its cursor hit-check -- the hover half of a pick) and a `shot:<path>` step, which is
what times a capture against a rung instead of against the soak's halves. The run keeps
`03-walk` `04-talk` `05-talk2` `06-combat` `07-area2` `08-area1` alongside the usual
`01-early`/`02-settled`.

**Beamdog's content is not in this repo and must not be.** The module is *derived at run time* from
the installed game: `tools/live/ladder/build-ladder.sh` unpacks the stock
`data/mod/The Dark Ranger's Treasure.mod` with `nwn_erf`, compiles `cxladder.nss` against the game's
own `nwscript.nss`, converts `cxladder.dlg.json` with `nwn_gff`, repoints `module.ifo`'s
`Mod_OnClientEntr`, and repacks the lot as `cxladder.mod` into the *throwaway* user directory's
`modules/`. Committed are only the `.nss`, the `.dlg.json` and the script. The stock module supplies
the two areas (the Inn of the Lance interior the harness already uses, and The Dark Ranger's Ruins
for the transition) and the walkable ground the coordinates are taken from; the creatures
(`nw_innkeeper`, `nw_goblina`) are standard blueprints out of the base game data. It needs
`nwn_erf`, `nwn_gff` and `nwn_script_comp` (neverwinter.nim) on `PATH`.

`--seconds` below 60 is raised to 60, because the ladder's last rung is at t+48 and a shorter soak
would grade rungs the run never reached.

**The revisit grade.** `tools/live/revisit.py` splits `cx.log` into area visits at TexStream's `[load]`
lines. A run fails when the return to the first area draws more than 1.5 times the first visit's median
GPU time per frame, or when it logged no `[vkgpu]` line. `--cfg 'alloy.vramcap=<MiB>'` shrinks the card,
so the session overflows device memory on any GPU.

Measured 2026-11-22 on an RTX 3070 (8438 MiB, two device-local heaps), stock ladder, at commit `cdf09578`:

| `alloy.vramcap` | Peak use / budget, MiB | Area 2, ms | First visit, ms | Return, ms | Revisit |
| --- | --- | --- | --- | --- | --- |
| 0 | 2759 / 6864 | 2.2 | 2.53 | 1.71 | PASS |
| 2560 | 2355 / 2560 | 2.2 | 2.54 | 1.72 | PASS |
| 2048 | 2052 / 2048 | 2.2 | 2.55 | 1.71 | PASS |
| 1536 | 1610 / 1536 | 5.3 | 3.76 | 1.99 | PASS |
| 1024 | 1176 / 1024 | 6.0 | 4.39 | 2.55 | PASS |
| 512 | 645 / 512 | 6.0 | 4.38 | 2.54 | PASS |

Overflow starts at 2048 MiB, but no cap makes the revisit fail. The first visit runs the walk, talk,
combat and spell rungs, and the return is the idle `done` phase. Uncapped, the return costs 30% less,
which hides the overflow. A cap still shows the damage against the uncapped run: at 1024 MiB the
return settles at 1.5 times the uncapped return.

## Cards

`--nui` opens the fixed NUI window with ids on its elements. `tools/live/ladder/cards.policy` is a file of `card.<key>=`
policy lines for it: two cards for `img` that use every block, a card for every row of the list (`cell`) and one for
row 2 (`cell#2`). Feed it in with `nui.cardfile`, and point at it with the pointer or with `nui.cardforce`:

    tools/live/run-live.sh --nui --cfg 'nui.cardfile=<path to cards.policy>' --cfg 'nui.cardforce=img' \
        --keys 'sleep:6000;shot:<dir>/cards.png'
    tools/live/run-live.sh --nui --cfg 'nui.cardfile=<path to cards.policy>' --cfg 'nui.hitdebug=1' \
        --keys 'sleep:8000;move:100,100;sleep:300;move:190,559;sleep:1500;shot:<dir>/row2.png'

`nui.cardforce=img` shows the `img` cards as if the pointer rested on an element with that id, so the shot needs no
pointer. The second run uses the real pointer: row 2 of the list shows its own card, and any other row shows the shared one.
`nui.cardfile` is read again after the login, which clears a server's policy.

For the late-data rules, `tools/live/ladder/cards-standin.policy` is a stand-in for the `cell` family and
`tools/live/ladder/cards-late.policy` holds the real `cell#2`. `--cfg 'nui.cardlatefile=<path to cards-late.policy>' --cfg 'nui.cardlatesec=<seconds>'` applies the second
file that many seconds after the first, as a slow server would. Point at row 2 before and after it lands and shoot both.

`--ui-scale 1.5` sets the client's UI scale (and lifts its resolution cap) for any run, so a NUI rectangle can be read at another scale.
The fixed window's list scrolls in whole rows: after the wheel the pointer's row glides for a moment, and a hit logged during the
glide carries the row under the still pointer, not a rectangle that has moved.

## NUI render keys

`--cfg 'nui.policyprobe=nui.cxladder_nui.opacity=0.5;nui.cxladder_nui.background=0'` sets the server's `nui.<id>.*` keys without
a server (`docs/ui-policy-contract.md`); the ladder's window id is `cxladder_nui`. `07n-nui*.png` show the result. For a fade in,
set `fadein` to 30000 and the three shots land inside it. For a fade out, add `fadeout=5000` and run with `--nui-close 45`.
With `--cfg alloy.enabled=0` the window draws as stock.

## GPU time per pass (`perf-save.sh --passtime`)

`tools/live/perf-save.sh --saves DIR --passtime` builds `VK_LAYER_CX_passtime` (`tools/gpu-passtime/`, after its self-check),
loads it into the client and prints GPU milliseconds per debug label over the last 1000 presents: median, p90, mean and
max, as a tree. This is the standard measurement for GPU work; compare two runs that both used it.

The one quicksave the harness carries is the Waterdeep docks, so a class that area has none of reads 0.000 ms there.
`perf-save.sh --showcase NAME` measures a scenario's own scene instead of a save: it hosts
`tools/live/showcase/NAME.{nss,policy}`, whose script puts the PC where it wants and settles the scene, then soaks
and reports the same way. `perf-grass` is that scene for the grass class -- the module's first outdoor area, which
the stock content lays on a tileset that declares grass, at noon under clear weather with the camera snapped.

The layer writes a timestamp at every label begin and end on live frames and reads them back when the client re-records
that command buffer, so nothing is replayed and nothing stalls. A label's time is end minus begin, so siblings split
their parent; `(gaps)` is the parent's time no child label claims, and a large one means a pass is missing a label.
The top-level `vulkan frame` agrees with the client's own `[vkgpu]` line. The layer adds about 3% GPU time.

Other tools, for what they are good at:

- RenderDoc captures and shows a frame well, but its per-event durations come from a serialized replay that splits
  every multi-draw-indirect command into single draws, so the shadow bake, prepass and G-buffer read many times too slow.
- Nsight Systems from the distribution traces live frames, but drops the label name from most instances of half the
  passes and misreports nested labels. The Nix build discards every GPU timestamp on this kind of machine.

## Pipeline prewarm (`tools/live/prewarm_approved_examples.sh`)

The approved examples for the loading hold's pipeline prewarm. It copies the docks quicksave (`saves/000000 -
quicksave` in the user directory, `savenfo.txt` naming Waterdeep) or takes `--saves DIR`, loads it through
`perf-save.sh`, whose throwaway home starts with an empty shader and pipeline cache, and reads the
`[vkpipe] after the loading screen` line. PASS means no material pipeline was built on the frame in the first 10 s
past the hold. The line also names the other pipelines the frame still built, and
`tools/live/hold_builds_all_approved_examples.sh` (run it with `bash`) passes only when it counts none of either
kind.

`tools/live/hold_prewarm_approved_examples.sh` (run it with `bash`) reads the `[vkpipe] by feature` line written
beside it: grass, particles, the environment probe and CX's windows, each counted under the hold and on the frame
in the 10 s after. Its first example passes when each of the four was built and none on the frame; its second runs
with `grass.enabled=false` and passes when no grass pipeline was built at all. `--only 1|2` runs one.
`tools/live/hold_prewarm_regression.sh` reads the same line for two checks: at least one CX window pipeline is built
under the hold, and with `particles.enabled=false` no particle pipeline is built at all.
`tools/live/hold_length_regression.sh --before LOG [--before LOG ...] [--rounds N]` checks that the median hold
over N docks runs (3 by default) lifts no later than the median of the `LOG`s, docks runs' `cx.log` on the build
before. The hold varies by seconds from run to run, so give it more than one of each. It runs with `ui.loadwait=0`, so
that the bake alone keeps the screen up; a `LOG` from a build that has the setting needs the same.

With `ui.loadwait` above 0 the screen also stays for textures and shaders missing near the player, and `cx.log` says so:
`LoadWait: missing near the player on the area's first frame: N textures, M draws whose shader is not built`, then
`LoadWait: over after X s (why)` with what is still missing. An area that misses nothing has the one line
`LoadWait: nothing near the player is missing on the area's first frame`. The ladder and the showcases run with it at 0, unless
`--cfg` says otherwise: their keys start when the screen goes, on a script's clock that starts when the area loads.

## Inventory key (`tools/live/inventory_key_*.sh`)

Both run the client with `inventory.enabled=1` in the harness's own area, press the inventory key twice and read
`cx.log`. Each press must open the CX window and then close it, once each, with no `[inv] stock panel shown` line.
`inventory_key_approved_examples.sh` is the Windows client under `run-proton-live.sh`, the approved examples IK1 and
IK2. `inventory_key_regression.sh` is the Linux client, and it also needs both presses to log `[inv] key`, the
`ToggleDisplay` hook both OSes take. Each takes `--out DIR`.

`dlgstore` is a store that opens on a conversation, which must end it as the stock client does. The first merchant's own line
opens the store, so the store arrives between the line and its replies. The second merchant's store opens 8 s into the
conversation. `showcase-markers.txt` must have `busy=0` and `aborted` for both, and `busy=1` for the second before its store
opens (`busy=1` is a merchant still held by a conversation). Its keys save `1-line.png` (a store and no conversation),
`2-replies.png` (the conversation) and `3-store.png` (a store and no conversation). Run it with
`--seconds 45 --cfg chat.enabled=0`, and with `--stock` or `--cfg dialog.enabled=0` for the stock panel.

`inventory_store_*.sh` run the showcase `invstore`, which opens a stock general store on the player 25 s after login,
with no backdrop. `inventory_store_approved_examples.sh` presses the key at 15 s first, and the CX window must stay
open through the store (IK3). `inventory_store_regression.sh` presses nothing, and the store must open the CX window
and not the stock panel (IK4). Both run through `inventory_store_run` in `inventory_key_run.sh`, and both need the store's call to reach the hook (its `[inv] stock show call` line).

`inventory_portrait_regression.sh` runs the showcase `invportrait`, which gives the player one healing potion and a hurt
henchman, and drags the potion from the CX window onto the henchman's portrait on the party bar. The server must
report the potion gone and the henchman healed.

`inventory_gold_regression.sh` runs the showcase `invgold`, which gives the player gold and has them open an empty chest.
The keys carry 120 gold from the gold prompt and click it onto the chest's grid; the server must report it out of the
purse and in the chest.

`inventory_search_regression.sh` runs the showcase `invsearch`, a chest of seven pages with one named item on the last,
and types that name in the search box. The server must send every page; `found.png` shows the item scrolled into view, and
`cleared.png` the box after a click on its clear button.

`inventory_group_regression.sh` runs the showcase `invgroup`, a chest of ten items of several sizes and an empty magic
bag. The keys move the chest's page into the closed bag, out of it into the chest, to the backpack's second and third
pages, and back, and last drag a box with Alt from one item in the chest and those in it to the backpack. The server must answer
every move, refuse none, and count the items in the chest, the bag or the backpack each time. NWScript cannot read an item's cell, so the layout is in the screenshots.

`inventory_sort_regression.sh` runs the showcase `invsort`, a backpack of items of several sizes with holes between them.
The keys sort all pages twice, lock one item, drag it onto another page and have it put back. The second sort must send
nothing, one place must be saved, the item must come back in one move, and the server must refuse none and lose none. The order is
in the screenshots.

`inventory_lock_regression.sh` runs the showcase `invlock`: a sword, an armor, a helmet and a potion, which the keys sort and
lock. The script drops the sword and picks it up, takes items away and gives like ones, and then does that with the sword six times
in a row. Each gained item must go back to its place in one move, and the sword no more than three times in all. Then a store opens, and
the locked sword must stay through a drag onto the store, a quick sell and the Sell of its menu, and sell once Alt+click has
unlocked it. So must the potion. `ghosts.png` shows the four empty places.

`inventory_order_regression.sh` runs the showcase `invorder`, a backpack with part stacks of the same items, two pairs that only
look the same, and one item worth more than the rest. The keys pick Value, Bottom right and Merge stacks in the Sort menu and sort all
pages twice. The server must end up with the stacks put together, asked for one pair it keeps apart just once; the dearest item must
go to the corner, and the second sort must send nothing.

`inventory_item_groups_regression.sh` runs the showcase `invgroups`, a backpack with three items that have "Mending" in their names,
one of them colored in the middle of the word. The keys make a group of that word in **Edit item groups**, turn page III on for it
and sort all pages twice. Those three items must go to page III and no other, and the second sort must send nothing.

## Deferred walk A/B (`tools/live/deferred_walk_*.sh`)

The deferred lights walk's live examples, each against main 65203c28. `--base DIR` is a checkout of that commit
with its `cx-linux-x64/` built (`git worktree add --detach DIR 65203c28`, then `build.sh` there), and
`--saves DIR` holds the docks quicksave alone. `deferred_walk_ab.sh` runs `perf-save.sh` from the base and from
this checkout in turn, `--rounds` times (3 by default), and takes each run's GPU time per frame from the
`[vkgpu]` lines of its `cx.log`. It refuses a run that oversubscribed VRAM.

- `deferred_walk_approved_examples.sh`: the lit quay, the save's own view. PASS when the paired difference
  shows this build cheaper by more than two standard errors.
- `deferred_walk_horizon.sh`: facing the horizon. PASS when this build is no slower than two standard errors
  plus 0.05 ms.

A round takes about eight minutes. Rain varies from run to run, which is why the rounds alternate.

## Vulkan validation (`tools/vk/validate.sh`)

    nix develop -f shell.nix -c ./build.sh  # build in nix
    tools/vk/validate.sh --out DIR     # run OUTSIDE it

Runs the GPU goldens (`run-demo.sh`) twice under `VK_LAYER_KHRONOS_validation` and exits non-zero on any
message. Pass A is core plus synchronization validation -- the commands CX records: a missing barrier, a wait
nothing signals, a layout nobody transitioned. Pass B is core plus GPU-assisted validation, which instruments
the shaders and checks what they read: a bindless index past the end of the descriptor array, a descriptor
whose image was destroyed, an out-of-bounds buffer read. That second class is the one NVIDIA reads quietly and
AMD takes the device down for, so it is worth an instrumented run on NVIDIA hardware.

Run it outside the Nix dev shell. Inside, the stub host finds no ICD and every golden SKIPs, which the script
refuses to call a pass -- it counts the `GpuGolden` lines and fails if any stood down.

The goldens alone, without the layer, are `run-demo.sh` outside the Nix dev shell with the pinned ICU and Vulkan
loader on `ICU_LIB`, which `run-demo.sh` puts on the library path; a host with neither aborts on ICU or skips
every golden:

    ICU_LIB="$(nix build --no-link --print-out-paths -f . pkgs.icu.out)/lib:$(nix build --no-link --print-out-paths -f . pkgs.vulkan-loader)/lib" ./run-demo.sh

The layer is on no default loader path. It comes from the repository's own pinned nixpkgs
(`nix build -f . pkgs.vulkan-validation-layers`), so its version moves with `nix/pins.lock` and
nothing else; `CX_VK_LAYER_DIR` points at another `explicit_layer.d`. `DISABLE_GAMESCOPE_WSI=1` is set because
gamescope's WSI layer injects extensions into our device and logs errors that are not ours.

`run-demo.sh` sends the host's stdout to `/dev/null`, so the layer's default stdout action would lose every
message and "0 findings" would prove nothing. The settings therefore go in a `vk_layer_settings.txt`
(`VK_LAYER_SETTINGS_PATH`) with `debug_action = VK_DBG_LAYER_ACTION_LOG_MSG` and a `log_filename` per pass.
Three things keep a silent log honest:

- **Every key is checked against the layer's own manifest** before the run. The GPU-AV key names have changed
  across layer versions -- `gpuav_reserve_binding_slot` is gone, for one -- and a misspelt key is simply
  ignored, which reads exactly like a clean run.
- **The log must hold the layer's `Khronos Validation Layer Active` notice.** That is why both passes report at
  `info` as well as `error,warn`: the notice is the proof the settings file was read at all.
- **That notice's `Current Enables` line must name the pass's feature** --
  `..._SYNCHRONIZATION_VALIDATION_EXT` for A, `..._GPU_ASSISTED_EXT` for B.

Findings are every error and warning except the four ids the layer uses to talk about itself (loaded, core and
GPU-AV together are slow, device features and limits forced on for the instrumentation); `tools/vk/report.py`
holds that list and prints a count per id with the first 20 distinct.

GPU-AV needs a descriptor set of its own. CX's pipeline layout uses sets 0 and 1 (`VulkanToolchain.BindlessSet`),
so one is always free; there is nothing to reserve. It also forces on `bufferDeviceAddress`, `shaderInt64` and
the memory model, and raises `maxUpdateAfterBindDescriptorsInAllPools`, so pass B is not a measurement of
anything -- never read a frame time out of it.

**What the goldens do not cover:** area-load churn, where descriptors are minted and freed in bulk. For that,
the same settings go on a live run, which is manual -- `perf-save.sh` passes the environment through:

    DISABLE_GAMESCOPE_WSI=1 VK_ADD_LAYER_PATH=<explicit_layer.d> \
      VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation \
      VK_LAYER_SETTINGS_PATH=DIR/pass-b/vk_layer_settings.txt \
      tools/live/perf-save.sh --saves <copy of a quicksave> ...

Edit that file's `log_filename` to a path of your own first, and count only messages after `VkBackend: LIVE`.

### Proving the passes still see a fault (`tools/vk/mutants.sh`)

"Fails on any message" is worth nothing on its own: a layer that never loaded fails nothing either. So the
passes have positive controls, one line changed at a time, built, run, and put back:

    tools/vk/mutants.sh --list                   # the five, and which pass each belongs to
    tools/vk/mutants.sh --out DIR [--only NAME]  # outside the Nix dev shell, from a clean tree

Four are synchronization validation's, each a piece of the transfer queue: the acquire of a released image at
the graphics head, the graphics submit's wait on the transfer timeline, the order between repeat fills of one
buffer, and the release barrier. The fifth is GPU-assisted validation's -- the bounds guard the translator
puts on a bindless index -- and the golden that samples an index past the table is what then reads out of
bounds.

A mutant counts as caught only on a message id the unmutated tree does not leave, which the sweep works out
from a baseline run of its own. A mutant that no longer applies to the file (the code moved under it) is a
failure, not a pass: a control nothing can trip hides the thing it was meant to prove. For the same reason the
sweep refuses a baseline whose log does not hold the layer's own `Khronos Validation Layer Active` notice --
compared against an empty id set every mutant reads as caught -- and an `--only` naming no mutant, which would
otherwise run nothing and exit 0. What it compares is id sets, so a mutant whose only effect is more of an id a
dirty baseline already holds reads NOT CAUGHT; run it on a baseline that validates clean.

A sweep cut short puts its mutant back on the way out, so Ctrl-C does not leave a mutated file for the next
build to stage.

The five sites are in `rust/cx_vk` (the acquire in `execute/update.rs`, the wait in `device/sync.rs`, the order and
the release in `resources/transfer.rs`) and `rust/cx_core` (the translator's guard). The sweep has not been run on
them yet: the results below were measured on the same five faults when that code was C#, and stand as what a
sweep is expected to show until one confirms or corrects them.

What that sweep measured on an RTX 3070 under layer 1.4.341: sync validation catches the dropped acquire, the
dropped timeline wait and the dropped release barrier, and for the acquire and the release it is the only
thing that does -- `run-demo.sh` passes on both. Two do not trip their pass. The missing order between repeat
fills of one buffer leaves the layer silent and the transfer golden still reads the later fill, so nothing
holds that order on this hardware. The bindless-guard mutant is caught by the translator's own tests (`cx_core::graphics::vk::glsl`), which read the
emitted text before any GPU work, so GPU-assisted validation still has no control of its own: that wants a
mutant which leaves the translated text alone and reads past the table at runtime.

So the sweep is expected to exit non-zero, on those two. It is the record of which faults each pass sees, not
a check to make green by weakening a mutant.

Seven builds and seven passes -- the baseline, which runs both, one per mutant, and the restore build -- so set
`CX_BUILD_WRAP` to the box's build-slot limiter and `CX_GPU_LOCK` to a lock file when anything else on the
machine shares the card or the memory. One more trap: `run-demo.sh` reads the
machine's real `cx.cfg`, so a `KnobFile.SelfCheck` failure in a sweep log is someone else editing settings
on the box, not the mutant.

## Limits

- **One client at a time.** Both `run-live.sh` and `run-proton-live.sh` refuse to start by default if `nwmain-linux` or `nwmain.exe` is already running. Two
  clients on one GPU make every timing number meaningless, and the box is shared with build agents. Pass `--beside-client` to opt in beside an open client the harness did not launch (harness runs still queue on `live.lock`, and the run's output and summary mark it as not comparable for perf).
- **Everything it grades on is a CX log line.** A change that breaks CX logging reads as a FAIL
  regardless of what it drew.
- **It cannot tell you the picture is right.** It proves the client reached an area, kept presenting
  and did not fall over. Whether the frame looks correct is a human (or an image-diff) judgement on
  the screenshots; `/alloy snap` via `--keys` writes the frame's scene colour as one `vkscene.pfm`, which
  `tools/snap/snap_stats.py` reads, with each live native stage's images beside it.
- **The screenshots are the client's X window, not Alloy's own readback.** They are what the
  compositor would show, which is what you want for "does it look right", but they carry the UI too.
- **No frame-rate number.** `presents logged` is whatever CX's own reporting period last printed, not
  a measured FPS. Use `/alloy bench` for that.
- **The UI quit path is pixel coordinates** at the harness's fixed window size, against a UI whose
  scale comes from the copied `settings.tml`. A user whose UI scale is unusual gets the SIGKILL path
  instead; nothing else changes.
- **Module choice is not free.** A module that needs haks, NWSync or a server (a persistent world's own
  module) will not come up this way. Stock modules under `data/mod/` do.
- **Without `--connect` it is a single-player local-server session.** Anything that only happens against a real server --
  packet handling, server-driven NUI, area transitions on a hop -- is not covered. The ladder's two
  transitions are local `JumpToLocation`s between areas of one hosted module, not a server hop.
- **The ladder's shot times are open-loop.** They are sleeps measured from "reached an area", which is
  a second or two after the PC's login that the module's own clock starts from, so a capture lands
  inside its rung's window rather than on a known frame. The markers are the evidence; the pictures
  are the sanity check.

## Held image

`--cfg 'nui.heldprobe=iit_belt'` with `--ladder` sends the client a `held.image` line at the first NUI draw 50 s after
boot, which is the rung's NUI window. The ladder moves the pointer over that window first, so `07n-nui*.png` shows the
image under it. Run it with and without `--cfg 'alloy.enabled=0'`.

The hold follows the NUI window the pointer was over as it began, and ends when that window closes. `--nui` opens a second,
smaller window (`cxnui2`) that outlives the first, which closes 60 s after it opens (`CXNUI: close cxnui`). Move the pointer over
the first window and probe the hold:

    tools/live/run-live.sh --nui --seconds 60 --cfg 'nui.heldprobe=iit_belt' \
        --keys 'sleep:3000;move:100,100;sleep:300;move:110,110;sleep:20000;shot:<dir>/held.png;sleep:25000;shot:<dir>/closed.png'

The probe fires about 16 s into the soak and the first window closes at about 33 s, so move the pointer in the first seconds.

`cx.log` then has `HeldImage: holding Resref iit_belt` and `NuiHitTest: following JsonWindow::cxnui` at the probe, and
`NuiHitTest: the followed window is gone` and `HeldImage: released` as the first window closes. `closed.png` shows the second window
and no icon.

## NUI debug knobs

These knobs are `ChatOnly` and exist for building and testing. None is advertised, and none changes what a server sees.

| knob | what it does |
|---|---|
| `nui.cardfile` | a file of `card.<key>=` policy lines read as if a server had sent them; read again after a login |
| `nui.cardlatefile`, `nui.cardlatesec` | a second file of policy lines, and the seconds after the card file that it is applied |
| `nui.cardforce` | shows one key's cards as if the pointer rested on an element with that id |
| `nui.heldprobe` | holds this image at the first NUI draw 50 s after boot, as `held.image` would |
| `nui.policyprobe` | `key=value;key=value` window render properties, read under whatever a server sends |

`tools/live/ladder/cards-look.policy` is a card for `img` whose image and icon row are an `@look:`; run it with
`nui.cardfile=<path to cards-look.policy>` and `nui.cardforce=img`.

## Showcases (`--showcase <name>`)

A showcase is a module script plus the server policy it needs, for pictures and snippets rather than grading. Each is three
files in `tools/live/showcase/`: `<name>.nss` (defines `Show(object oPC)`; its `OnClientEnter` comes from the include),
`<name>.policy` (policy lines, fed in like `nui.cardfile`) and an optional `<name>.keys` (the default `--keys`; `@SHOTS@` is
the run's shots folder). A showcase's keys start 1 s after the area loads, so their waits line up with the script's
`DelayCommand`s; `--seconds` only adds soak after them. `inc_show.nss` is the shared half: arming on the PC's first area, `ShowRegister`/`ShowOpen` (one window
at a time, so the model view's one-doll limit holds), `ShowSpawn` (a passive stock creature, its id logged) and `ShowMorph` (the
PC takes a creature's appearance). A themed window is a new `<name>.nss` that builds its own window JSON and calls
`ShowRegister`, plus its `.policy`; the window function is the part a wiki page quotes. The build is `build-ladder.sh` with a
script path as its third argument, so there is no second builder.

    tools/live/run-live.sh --showcase creatures --out <dir>

The run takes about three minutes and writes the shots to `<dir>/shots`. A `@key@` in a `.policy` is the id of the creature
`ShowSpawn` logged for that key (`CXSHOW: id key hex`); a poller fills it in and `nui.cardlatefile` applies it `--showcase-late N`
seconds after login (default 40, so open that window later than that). The run fails when the script logs a `-FAILED` step or
a key's creature never appears. `--min-lit` defaults to 0 here, since a window covers the scene.

Every showcase opens a full-screen dark backdrop window first (`ShowBackdrop` in `inc_show.nss`), so run them with `--cfg chat.enabled=0`.
`inc_theme.nss` holds the drawing helpers the themed ones share (a draw list behind the widgets, slots with ids, dolls, labels).
`chrome` (a stock titled window with its own draw list under `nui.<id>.background=0`), `diablo`, `solasta`, `pathfinder`, `swtor`, `cyberpunk`, `masseffect`, `dragonage` and `bg3` are eight looks built from the same keys:
a window, `cardstyle`, cards and `model.*` dolls, with stock textures only. Each `.keys` takes `window.png` and `card.png`.

`nuicx` builds a doll, a card and a themed window from `"cx"` members in the window JSON with an empty `.policy` file. Its doll turns with `NuiSetBind` at +6 s and +18 s, and `nuicx_nui.nss` logs the `refused` events on the element `cx` as `CXSHOW: nui-event` lines.

`nuiheld` is a server that holds things, in stock NWScript with an empty `.policy`: a drag, a click and a pick the server never confirms. Its keys log the pointer's shape as `cursor <tag>:` lines in `xtool.log`, so the held cursor reads differently from the arrow before and after.

`nuigrid` is a character creator's parts in one stock window: 24 still views of the player's head (`model.<key>.still=1`), two dice that drag onto a slot, a button that captures a key and a text field whose one long line wraps. Its first row turns to eight other heads 30 s after the area and back 1.5 s later, so `g-page1-again.png` must match the first row of `a-page1.png`. The heads the stock game lacks draw as bare necks. Its keys drag a die that carries a stock icon, drag one that carries a PNG (`c2-drag-png.png`: a cream die with a red mark, upright, under the pointer) and drop it with Escape, capture five chords and type at the end of the text; run it with `--cfg nui.hitdebug=1` and the events are in `cx.log`.

`light-engine`, `light-warm`, `light-cold` and `light-torch` are one doll under the engine's light and three server light recipes (the wiki's Light section); each opens a single 300x420 window.

`examine` opens the examine windows from the server: a sword at 4 s after the area, a second one at 8 s, a creature at 24 s, a chest at 28 s (with a portrait that is white under its transparent part, and must show black there), the first sword again at 32 s, and at 42.5 s the second sword with the item panel disabled, which must still open. The swords lie on the ground, since the client fills an item panel only for an item it was sent. Its keys save `1-one-item.png` to `6-over-disable.png` and close the windows with Escape. Run it with `--seconds 55`, and with `--cfg examine.enabled=0` for the game's own panels (one at a time, so the spare Escapes open Options and spoil the sixth shot; pass `--keys` of your own for that one).

`camjerk` is the camera-jerk capture: in the middle of the module's first outdoor area the PC shoots three goblins with a longbow,
closes on them with a spear and casts at them, with nothing but its own gear, the goblins, their corpses, the arrows and the spell
between it and the camera. Its keys then middle-drag the camera three times with a left click halfway through each drag
(`bdown:2`, `rel:dx,dy,n,ms`, `btn:1`, `bup:2`: buttons and relative motion where the pointer already is). Run it as
`--showcase camjerk --camera-mode 0 --cfg chase.offsetx=1.5` (camera mode 0 is chase) and read the `[camera]` lines: `engine pull-ins` counts the engine's own camera
pull-ins, and `yaw jumps` counts frames that turned the camera more than 30 degrees.

`camheight` is the camera-height capture: in the same place the PC turns from a human into a dwarf, a half-orc, a wolf and a
minotaur, eight seconds each, then into a human scaled to 1.6 and to 0.5 by its visual transform. Its keys save one shot of each
(`1-human.png` to `7-human-0.5.png`), and the head must stand at the same height on the screen in all of them. Run it as
`--showcase camheight --camera-mode 0 --seconds 75 --cfg chat.enabled=0 --cfg chase.offsetfit=1 --cfg chase.offsetx=0.5
--cfg chase.offsety=-0.25`, with Alloy on and with `--cfg alloy.enabled=0`: the two measure the body by different code, and the `offset fit` at the end of the
`[camera]` lines must agree. Without `--cfg chase.offsetfit=1` the heads stand at different heights.

`airdust` is the floor dust and night mist capture. Its policy holds `air.enabled=1`. The PC jumps to the module's first crypt, dungeon or cave area (tileset `tdc01`, `tde01` or `tdm01`; the default module's is a crypt) at noon. The camera looks across the floor, then down at it, and the PC walks 8 m. Then the PC jumps to the module's first outdoor area at 23:00. Its keys save `1-across.png` through `7-night.png`. A City Interior area such as the default module's starting inn takes no air look, so the dust never shows there. Run it with `--cfg chat.enabled=0`.

`airsky` is the meadow's sky view: its pollen by day and the open sky over it. Its policy holds `air.enabled=1` and `air.place=meadow`, so the module's first outdoor area takes the meadow look whatever its tileset. The PC jumps there at noon; the camera looks across the ground and then up as far as the camera pitches, and at 23:00 it takes the same two views. Its keys save `1-day-across.png` through `4-night-up.png`. Run it with `--cfg chat.enabled=0`.

`skyengine` is the CX sky engine over a stock skybox. The PC jumps to the middle of the module's first rural outdoor area (tileset `ttr01`), else the first outdoor one that is not forest (`ttf01`, whose canopy hides the sky), else the first outdoor one, facing south-west; in a forest it stands at the middle of the west edge instead, where the stock module's only outdoor area, Deadman's Marsh, gives onto a treeless pit, and is made invisible so the up views see past it; the area gets `SetSkyBox`. The camera then takes `airsky`'s views at noon and at 23:00, and the `meadow` mark names the area and its tileset. The policy holds `sky.driver=server`, `sky.clock={"hour":15}`, `sky.scene={"cover":0.6,"storm":0.2}` and `sky.look=avernus`, CX's hell sky from its own `cx_skylooks.2da`: red air, low torn smoke-dark clouds with an orange glow in their cores, red light from below and veins of fire through them (`CLOUD_GLOW`, `CLOUD_UNDERLIGHT`, `VEINS`), and glowing embers drifting up in front of them (`MOTES`), so the engine's dome and its passes build and draw one of CX's looks and the lit-cloud path at three in the afternoon, the sun a dull red glow lowering in the west on the built-in arc, under broken cloud from the scene line (the module's clock does not move it). A sky with no cloud means the scene line or the default cloud layer broke; a sun high in the south means the built-in arc or the clock line did; white clouds under a blue sky mean `sky.look` was refused (the client's `/policy` report names why), CX's looks did not reach the engine, or the lit-cloud fields no longer reach the shader. `cx.log` has one `SkyEngine: looks 10 look(s) from CX's cx_skylooks.2da, 0 refused` line. Run it with `--cfg alloy.gpudebug=1` under the validation layer to have the driver name a binding the engine's programs leave unbound.

`skyopen` is the CX sky engine under a skybox model that is a wall alone, open at the top, as the skyboxes many servers ship are. `skyopen.py` makes the model, which stands in for all four hours of the stock clear sky, and a flat area under it; the policy holds a lightly clouded sky at three in the afternoon. The camera looks across the ground (`1-across.png`) and then up past the wall's rim, 37 degrees up (`2-up.png`). Both must show sky and clouds to every edge of the picture. A flat patch of one colour with a straight-sided rim, overhead in the second shot, means the engine is drawn over the area's model again instead of over the view. Run it as `--showcase skyopen --cfg chat.enabled=0`.

`spills` is the spilled fluids of `cx_fluids.2da`: `spills.res` packs `tools/live/showcase/spills.2da` into the module, naming the models of four stock placeables. In the module's first crypt, dungeon or cave area, whose floor is stone, a barrel pours wine and a keg oil in front of the PC, a bloodstain's blood is thrown forward, and a chest pours three liters of water that the script throws to the left at 5 m/s through `CxFluidLiters` and `CxFluidImpact`. Then the wine's object is destroyed. No barrel, keg, stain or chest may show in any shot, the drops must be seen in the air, and the wine must still lie there in `12-gone.png`. Run it with `--cfg chat.enabled=0`, and with `--cfg water.spills=0` as the control: the four models show.

`skylooks` is `skyengine` with the module's own looks: `skylooks.res` packs `tools/live/showcase/skylooks.2da` into the module as `cx_skylooks.2da`, holding CX's rows, a look of its own (`violetplane`, the old Avernus cloud fire turned blue-violet under violet air; its name is not one of CX's looks) and a row the client must refuse (`brokenplane`, `STARS` 2). The policy is `skyengine`'s with `sky.look=violetplane`. `cx.log` must say `SkyEngine: looks 8 look(s) from the module's cx_skylooks.2da, 1 refused` and then the refusal, naming row 7 (`brokenplane`) and column `STARS`; the shots show violet air and blue-violet clouds. White clouds under a blue sky mean the module's file was not read, so `sky.look=violetplane` was refused (it is not one of CX's looks; `/policy` names why); red ones mean the colour columns of the file's row did not reach the engine.

`legs` puts a human, a dwarf, a gnome and a halfling through the same keys (runs, sidesteps, diagonals, and every pair of directions swapped as fast as eight times a second), each into a `/anim record` of its own in the run's `logs/`. The chat line `body <appearance row> <gender>` picks any other body. Run it as `--showcase legs --camera-mode 2 --fps 60 --cfg general.commands=1`.

`selune` is the engine's own moon and Tears of Selune with nothing sent about either: the policy is only `sky.driver=server` and `sky.clock={"hour":3}`, no look and no `sky.moon` or `sky.tears` line. At 3 the built-in moon stands 41 degrees up at azimuth 249, west-south-west. The PC stands where `skyengine` puts it, hidden, facing her (NWN facing 201), with the module's clock at 3 for the ground's light; the camera looks across the ground (`1-night-across.png`) and then up at her at pitch 131 (`2-moon.png`, and `3-moon-later.png` three seconds on, the Tears glittering in place). Both up shots must show a full moon with the Tears around her. No moon means the default phase or the built-in path broke; a moon with no Tears means the Tears' default or the `TEARS` field did; a dark disc means her light no longer follows her phase. Run it as `--showcase selune --cfg chat.enabled=0`.

`storm` is the CX storm inside the CX sky engine. The PC stands where `skyengine` puts it, hidden, facing south-west, and the module sends its sky over `cx_policy` as a server would (`Sky()` in the script): the policy starts a heavy storm at two in the afternoon (`sky.scene={"cover":0.95,"storm":1}`, the default look), and the script then sends a `sky.flash` bolt and a sheet with the camera across the ground (`01-day-across.png`, the bursts `02-day-bolt-0.png` to `-5` and `03-day-sheet-*`), a bolt with the camera up (`04-day-up.png`, `05-day-up-bolt-*`), the same at 23:00 (`06` to `10`), the `stormplane` and `avernus` looks each with a strike (`11` to `14`), and last a clear sky whose strike is heat lightning low on the horizon (`15-clear.png`, `16-clear-heat-*`). Each burst is six shots about a tenth of a second apart from just before the strike; the storm also strikes on its own, since a storm the server sets brings lightning. A burst with no light in the clouds means the strike request or its light in the volume broke; a bright flat dome means the old flash came back; a light that stays where the strike was after it fades is ghosting. The shots' timing is loose, so record the run (`--record`) to see every frame of a stroke. Run it as `--showcase storm --showcase-late 600 --cfg chat.enabled=0` (the late file would send the policy again at 40 seconds and undo the night).

`photomode` is photo mode's toolset, its Sky tab and then its Color tab, driven with the mouse and the keyboard the way a player would. The PC stands where `skyengine` puts it, at noon, hidden, with the camera looking across the ground under open sky; the policy is empty, so the server sends no sky and everything the CX sky shows is the player's own local lines. Its keys enter photo mode with a toggle key, which needs no chat, so run it as `--showcase photomode --seconds 165 --cfg chat.enabled=0 --cfg photo.togglekey=F9`. The keys press F9 (`1-panel.png`: the toolset on its Camera tab) and Sky (`2-sky-off.png`: the small panel, CX sky off, since the server draws none), and click the CX sky switch; the wait after it is long because a fresh profile builds the sky engine's shaders then (`3-sky-on.png`: the full panel, or still the small one if the build took longer). They right-drag the camera up past the marsh fog, press Free placement and type the sun's height, Tab, the moon's bearing, Tab and her height: -60, 235 and 23 (`4-moon.png`: the three numbers in their boxes, and a full moon with her Tears). Then Shuffle (`5-shuffle.png`), Tears (`6-tears-off.png`: the moon alone), the phase typed as `0,25` with a comma (`7-phase.png`: 0.25, a half moon) and Selune (`8-moon-off.png`: stars only). They press Selune again and By hour, step the look forward twice (`9-look.png`: avernus, whose `TEARS` is 0, so its Tears switch reads off), type the hour as `6:30` (`10-hour.png`: 6.5, the row marked changed), press Tears (`11-look-tears-on.png`), scroll down eight notches and press Comet (`12-comet.png`). They type `haze` in the search (`13-search.png`: only rows about haze, under their sections), nudge the first value up twice with the arrow key and press Changed (`14-changed.png`: only the row that was changed), press Copy as 2DA row (`15-copied.png`: the status line; `cx.log` has a `PhotoMode: copied the sky row to the clipboard` line with the row), press Tab (`16-hidden.png`: no panel), press Tab and Escape to leave (`17-left.png`: the area's own sky and the HUD back), and press F9 again (`18-back.png`: the same look, hour and field as before leaving). Last they press Color and Golden hour (`19-color.png`: a warmer picture, sliders marked changed), open Curves and drag the middle of the curve up (`20-curve.png`: brighter), hold Compare (`21-compare.png`: as before the look, the HUD the same), press Use while playing, type a name and press Enter (`22-used.png`: `cx_zoo` in the list, In use), and leave with Escape (`23-playing.png`: the look on the world and not on the HUD). `cx.log` then has `PhotoMode: looks: Saved cx_zoo.`. The clicks are pixel positions at the harness's 1280x720 and UI scale 1; `cx.log`'s `PhotoPanel: at x,y size WxH, row R` lines give the panel's rect and row height to re-aim them by if the layout changes. For a server that draws the sky itself, run the same first keys with `--showcase selune`: the CX sky switch must start on.

`photofilm` is photo mode's timeline: the camera's path, the picture and the color over a shot. The PC stands at noon in the area `skyengine` picks, visible, with a commoner a few metres ahead and the camera behind it. The keys rest the pointer on the PC (`0-hover.png`: the glow and the name), press F9 with the pointer still there (`1-photo.png`: neither), press K at three places while flying between them, press the second key's marker, press Curve and drag the curve's second handle up (`2-curve.png`: the curve over the strip, passing the shaded part). On the Picture tab they type a Blur of 2 and Black bars of `0,8` (`3-typing.png`: the text still in its box). On the Color tab they type the playhead to 0 and add a key, type it to 8 and press Swamp, and type it to 4 (`4-color.png`: two color keys, the sliders halfway between them). They fly off a camera key (`5-path.png`: the path and its points in the world, the bars under the toolset, Replace key lit), press Stop, Tab and P (`6-play-0.png` to `-2`: the camera on its path, blurred away from the focus, the color turning, the bars, and no toolset or pointer). They save the scene as `film one`, clear the color track (`7-cleared.png`: no color keys, the sliders at zero) and load the scene (`8-loaded.png`: both color keys back, the first one selected). Last they stand on the first camera key and fly away (`9-flown-off.png`: Replace key lit), press R (`10-replaced.png`: the key is here now) and Ctrl+Z (`11-undone.png`: the camera back where the key was). Run it as `--showcase photofilm --seconds 95 --cfg chat.enabled=0 --cfg photo.togglekey=F9`. `cx.log` has a `PhotoMode: saved scenes:` line for the save and the load. The clicks are pixel positions as `photomode`'s are; the `PhotoStrip:` line in `cx.log` names the strip's.

`glass` is an area of its own that shows every glass parameter (`CxTransmission` and the lines beside it) side by side in front of a wall of colour bars, with a stock transparent pane as the control: plain and stained panes, frosting, index of refraction, thickness, an environment map and a ripple, panes in a row, and one of each other kind (masked, lit from behind, backed, solid, cut, one named by a `cx_materials.2da` row, and one whose `texture13` is blue over a red `texture0`). Its keys save `1-panes.png` to `8-kinds.png` at noon and `9-night.png` by torchlight. `glass.py` beside the script makes the area (with `flat_area.py`, which `effects.py` shares), its models and its materials; the table `ROWS` in it is what to edit to try others. The builder runs `<name>.py <unpacked module>` for any showcase that has one. Run it as `--showcase glass --cfg chat.enabled=0`, and with `--cfg glass.enabled=0` or `--stock` for the look without glass.

`effects` is particle effect materials (`CxEffect`) on emitters of its own, in a flat area that `effects.py` makes with its models and materials; `EXHIBITS` in it is what to edit to try others. From left to right: a ball of gas that bursts, gas that burns, smoke with a stock flame behind it (which the smoke must hide), and the same flames with everything on, with nothing but the switch, and with no material as the control. Its keys save `1-night.png`, `2-night.png` and `3-day.png` of the row, then `4-close.png` and `5-close.png` of the smoke. Run it as `--showcase effects --cfg chat.enabled=0`, and with `--stock` to see what a player without CX gets: ordinary flames and smoke, not white squares.

`rain` is the fixed rain capture: the PC jumps to the module's first outdoor area, heavy rain at noon there, a snap to one camera angle, then a slow scripted
pan. Its keys save `still.png` and six frames 250 ms apart during the pan (`pan0.png` to `pan5.png`), so two builds
compare frame for frame. Run it once with `--cfg post.scale=1` (FSR) and once with `--cfg post.scale=1.5` (TAA), with
`--cfg chat.enabled=0`.

`screenfade` is everything that darkens the screen, one at a time: the PC stands mid-area in the module's first outdoor
area at noon and takes the darkness duration visual (a negative light), a cutscene fade to black, blindness, the blind
duration visual and a darkness area of effect. Blindness and the area of effect set the engine's blackout, which outlives
them, so they come last. Its keys save `0-plain.png`, one shot per effect and `6-after.png`. Run it with
`--cfg chat.enabled=0`, once as is and once with `--cfg alloy.enabled=0`, and compare each shot's brightness.

`cutscene` is chat bubbles through `SetCutsceneMode`: a stock creature facing the PC speaks before, during and after a cutscene, then a
second cutscene allows left-clicking. The pointer rests on the creature from before the first one, and in
the second it leaves and comes back, since stock does not bring a name back after speech while the pointer stays. Its keys save `1-before.png`, `1b-hover.png` (its name),
`2-cutscene.png` (no HUD, and the bubble over the creature), `2b-no-name.png` (still hovered, no name), `3-after.png` and `4-clicks.png` (the name, in
the second cutscene). Run it with `--cfg chat.enabled=0`, with `--cfg nameplate.enabled=0` for the engine's own bubbles, and with `--text-bubbles 0`
(the game's "Text bubble mode: Off") for no bubble in any shot.

`closebutton` opens two closable windows of one size side by side, the second under `nui.<id>.background=0`, presses where
each close button sits, and logs `CXSHOW: show_close open` or `gone` every 2 s. A NUI button needs `down`, a pause and `up`:
`click` releases in the same frame and NUI ignores it.

`creatures` shows eight dolls, one window at a time: a hell hound, an ogre, a beholder, a troll and a red dragon by appearance row
(`app:`), a spawned elf mercenary by object id, a model by name and an item. The hound, the ogre and the troll play named animations. `charcreate` is a character creation screen: the doll fills the window behind a column of buttons, and `charcreate_nui.nss` beside it is the NUI event handler, compiled into the module by `build-ladder.sh` and set with `SetEventScript`. `helm` shows
the player's doll while a helmet is equipped, dropped and equipped again, with a shot between each step. `hostile` opens eight model views that name what the client has no row or file for (an effect row past `visualeffects.2da`, a base item the client lacks, an item whose model files are
missing, a cloak and a helmet with numbers no table holds, an appearance row past `appearance.2da`, an object id no creature has, an animation the model lacks) beside a plain player and a valid sword; the run
passes when none of them crashes the client and the last two still draw. Run it with `--cfg chat.enabled=0`.

`vfxxform` is a `vfx=all` doll beside the world view: it throws the backdrop away, so one shot holds both the globe the engine draws around
the player and the globe the doll wears. The server applies that effect three times over, each with another scale and translation and each
taking the old one away first, so the shots say whether the doll copies an effect's transform and whether it notices one being edited. Run it
with `--cfg chat.enabled=0`.

`vfxcopies` is the same view with the player wearing one row twice: a small globe at the feet, then a large raised one applied in a later
update, the only way the engine sends a second copy of a row. `b-two-copies.png` says whether the doll wears both. Run it with
`--cfg chat.enabled=0`.

The character the client joins as depends on the renderer: with Alloy on it is the vault character (`fighter`, a human), with `alloy.enabled=0` it is the one `+TestNewModule` brings (Aluvian Darkstar, an elf). A picture
that compares the two renderers passes `--char aluviandarkstar` to the Alloy run, so both show the same person.

`perf-teardown` opens four dolls and closes them together at 20 s; run it with `--cfg general.frametimes=1 --seconds 40` and read the
`NuiModelDoll: slot N taken down in X ms` lines and the `[frametimes]` window that holds them.

## Model view

`--nui` also shows the player as a doll, a `NuiDrawListImage` of `@model:me`, and puts a sword, an off-hand dagger, a helmet and a
cloak on the player a second after the window opens. The harness PC is a wizard and cannot equip a shield, so `model-wear.policy`
previews one instead. The dagger comes off at 10 s, the sword at 13 s and the hair changes at 16 s, and two permanent visual effects and a temporary one go on at 20 s
(`CXNUI:` markers). The window closes after 60 s. The doll's settings are policy lines in a file, fed in like the cards:

    tools/live/run-live.sh --nui --seconds 5 --cfg 'nui.cardfile=<path to model.policy>' \
        --keys 'sleep:4000;shot:<dir>/armed.png;sleep:12000;shot:<dir>/stripped.png'

`model.policy` is the doll alone, `model-wear.policy` an item to preview (apply it late with `nui.cardlatefile=<path>` and `nui.cardlatesec=<seconds>`),
`model-vfx.policy` the two permanent effects the window puts on the player at 20 s (the temporary one stays off the doll), `model-vfx-all.policy` the same doll with `vfx=all`, which wears all three once they land (`NuiModelVfx: mirroring` lines),
`model-standin.policy` and `model-standin-crop.policy` a stand-in with no target, with and without `standinrect`. `NuiModelGear:`
lines in `cx.log` say each hand being filled and emptied.

