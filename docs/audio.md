# Audio (CX-57)

The engine keeps deciding **what** plays; CX owns what its audio **does**. No audio file is touched:
stock and module `.wav`/`.bmu`/2DA stay byte-identical, and a player without CX hears what they always did.
Research behind every engine claim here: the research on CX-135. Packaging and licensing:
ADR [0027](adr/0027-audio-runtime-ships-beside-the-extender.md).

## The path

```
engine (main thread)                         CX
CExoSoundInternal::PlaySourceOn3DVoice  ──►  SoundService.OnPlay3D: near/far/variance/group/position -> the core's begin3d
   alBufferData  ──────────────────────────► shim: PCM captured (mono float, gated loudness, content key)
   alSourcePlay  ──────────────────────────► shim: a voice slot; the AL source is muted (gain 0) and pitched
                                              like the voice, and keeps playing so every state/offset query the
                                              engine makes is OpenAL's own answer
CExoSoundSourceInternal::SetPosition  ────►  move_src (the stored vector: the engine forwards z negated)
alSourcef(AL_GAIN) / Stop / Pause / Delete ► shims keep the slot in step
alListenerfv  ─────────────────────────────► the listener
                                             │
OpenAL mixer thread ── bus callback: copies from a ring, nothing else (no lock, no Steam Audio)
"CX sound render" ── keeps the ring two OpenAL mix passes ahead, sized from ALC_REFRESH, raised as far as the OS lets it,
   not waiting on the lock after its first frame (cx_host's sound_core, nothing allocated):
   per voice: resample + pitch -> gain (engine gain, category, loudness, duck, duplicates, drift) -> shelf/drift
   filters -> Steam Audio direct effect (distance curve, air, occlusion, transmission) -> HRTF or panning;
   reflections (per-source IR into the mixer, or a send to the listener-centred room IR); pathing where occluded
   -> one ambisonic decode for the reflected field -> bus compressor -> one AL_SOFT_callback_buffer source
"CX sound sim" thread ── Steam Audio simulator: occlusion/transmission every tick, reflections every 250 ms
                          (only while something plays), pathing every 500 ms, against the scene below; every trace
                          starts 1 m above the sound's position, which the engine puts at its object's feet, and
                          ends at the player character's ears, not at the engine's listener
"CX sound bake" thread ─ probes on a 4 m floor grid + path bake, per area, in the background
render thread (frame) ── SoundScene: Alloy's static tiles + Static placeables -> the Steam Audio scene, once the
                          area's static set has held still for a second
```

The mixer is Rust: `rust/cx_host/src/services/world/sound_core/` (render, simulation, bus, shims) over the pure
pieces in `rust/cx_core/src/services/sound_mix.rs`. Steam Audio and OpenAL are not linked: their entry points are
resolved at run time from the libraries shipped beside the extender, so a missing one stands sound down instead of
the whole extender.

An area change swaps that scene, and the IRs the render convolves are the **simulator's own memory**
(`iplSourceGetOutputs`), which `iplSimulatorCommit` reallocates. So every commit -- the scene swap and the probe
swap -- goes through the handoff in `refl_quiesce`/`refl_thaw`: the freeze and the cleared IR params are published
under the same lock the render snapshots its slots with, the swap then waits out the frame that may already be
inside `iplReflectionEffectApply`, and the reflection effects and the mixer are reset before reflections resume.
Without it the render went on convolving the released IRs until the new area published new ones -- the
intermittent libphonon SIGSEGV on area transitions (CX-57, 2026-10-06). It is not a renderer bug: the area
edge sends its empty scene whoever drew the frame.

After its first frame the render does not wait on the lock the engine's threads share. A frame that finds it taken
replays its last snapshot until the lock is free. A blob's last release only queues the free, and the sim thread does
the free with the lock let go. The `[sound]` line counts it: `held` is a frame that replayed, `late` is a frame started
with under one mix pass left in the ring, `low` is the fewest milliseconds a callback left behind, and `thread` is what
the OS granted.

A finished sound runs no effect over silence. Its HRTF, path and per-source IR tails read out through Steam Audio's
`GetTail` calls, and under the room reverb the voice frees its slot once the HRTF tail is done. The room's echo outlives
the last voice: the simulator stops tracing, and the render runs the room effect over silence for the length of its tail.

**Room (smooth)** (`sound.reverb` 4) lets the simulation choose the parameters and a designed reverb make the sound.
A ray-traced IR convolved directly is sparse and rings metallic with one material an area; here a second,
parametric simulator (one listener-centred source, no IR) only estimates how long the space rings in three bands
every 250 ms, `cx_core`'s `sound_reverb` clamps that to what sounds good (0.2-3.5 s, highs never outlasting
mids) and the main thread glides OpenAL's EAX reverb on the bus's auxiliary slot -- the one Area preset uses --
toward it over 0.75 s: full density and diffusion, a 20 ms pre-delay, the late level falling with the square root
of the decay, and fading out as the space opens up. The render convolves nothing in this mode. The main simulator
cannot give the decay times itself: the mode that would (hybrid) cuts the tail off the IRs Room and Every sound play.

**Two listeners.** The engine's listener (`CClientExoAppInternal::UpdateSoundEngine`, the same on both OSes) stands
1.8 m above the character's feet and then a sixth of the way from there to the camera: 1.7 m off with the camera 10 m
out, 3.3 m at 20. Vanilla has no walls to trace, so there it only shifts distance and direction. Traced against the
area, that point is inside the wall or above the ceiling of a tunnel for part of a camera's orbit, and sounds were
heard through masonry by where the camera hung. So the simulation -- occlusion, transmission, the room's echo, pathing
-- listens from the character's ears (`sim_ear`, the position sent once a frame), and the render keeps the engine's
listener for direction and distance. With no character in the world the simulation uses the engine's listener too.

Under Room and Every sound the room send is taken after occlusion (a sound behind a wall excites the room at 0.3
of its level, not all of it) and delayed 20 ms, and `sound.reverblevel` defaults to -6 dB.

The core learns the listener from the engine's `alListenerfv` calls, which the engine skips while the value is
unchanged; when the bus opens it reads back the listener OpenAL already has, so hooks that land after the engine's
sound init do not leave it facing north (camera south = left and right swapped) until the camera next turns.

"Reverb length" shortens the simulated tail and leaves the convolution's cost that of the 2 s IR, 0.08 ms per frame on a
Ryzen 5 5600G. `MAX_DURATION` in `rust/cx_core/src/services/sound_mix.rs` says why.

Everything 2D the engine plays -- interface, music, ambience streams, dialog, movies -- stays OpenAL's,
except a **placed non-Positional loop** (group 2, `Looping_AreaWide_Ambients`): the engine never range-culls a
2D source, so such a loop plays area-wide at one volume. `sound.placeloops` renders it at its object with the
builder's min/max distances instead (the anti-scry case in the CX-57 comments). It is **off by default**: area-wide rain is commonly exactly such a
loop on purpose (non-positional, volume 127, the toolset's default 1/10 m), and on it faded out 10 m from the
object -- nothing in the data tells the two apart. 2D voices in `prioritygroups.2da` row 9 (`GUI` -- button clicks,
NUI cues, CX UI sounds, and inventory item pickup/drop) still play through OpenAL, with their `AL_GAIN` scaled
by `sound.ui` (0 to mute, 1 stock, up to 1.5x).

Rain soaks up echoes: while the engine's weather is a rain row, the reverb (room, per-sound and area preset alike)
drops by `sound.rainreverb` (-9 dB) scaled by the rain's density, so it follows the 6 s ramps. The density is
Alloy's `Weather` hook, which is installed wherever Alloy can arm; without it the reverb stays dry-weather.

Footsteps on contact (`anim.footsteps`, `managed/Services/Anim/Footfall.cs`): the engine keys walk/run
footsteps to the model's `snd_Footstep` animation events, and a clip that carries them keeps them. A walk or run
clip with none, on a body the stride warp (`anim.stride`, Alloy only) plants, calls the engine's own `PlayFootstep`
on each frame a foot lands by the clip's own contacts; two steps closer than 0.12 s are one. The player's own footsteps
(`prioritygroups.2da` row 17, `Player_Footsteps`) take half the HRTF spatial blend and half the room send: straight
below the ears, full HRTF coloured them and placed them "somewhere else", and the cave tail swamped them.

## Music and ambience crossfade

The engine has one stream per channel (`CNWCAmbientSound`, `CNWCArea+0x2d8`: music `+0x188`, ambient bed
`+0x190`) and starts a new track only once the old one has faded out, so every change was fade-out, silence,
fade-in. `CExoStreamingSoundSource::FadeAndStop` (name-exported on both OSes, main thread) is every track change's
fade-out. `SoundStreams` swaps the playing Internal into a spare handle CX owns, where it finishes the fade, and
hands the engine's handle the spare's idle Internal: the engine's own retry then starts the new track at once, over a
fade-in CX arms with `StartFade`. The engine keys every stream list by the Internal, so the swap is two pointer
writes; a finished spare is `Reset` to free the file it holds. The low-sound "truncated" mode (one stream for both)
is left alone.

### Over an area change

An area change used to be silence: `CNWCArea::UnloadArea` (Linux @0x709fc0, Windows rva 0x7e7770) mutes the engine
over 500 ms, cuts every sound object off with no fade, and starts to fade the two streams out -- and
`CExoSoundInternal::Render` stops every stream that is fading out once the mute is done, so a spare died there too. Under
the same knob, `sound.crossfade`, what the left area played now goes on through the load at its own gain and gives way when
the new area is heard. The rules are `cx_core`'s `sound_carry`, the hooks `sound/carry.rs` beside `sound.rs`.

- **When.** Only what the engine stops inside `CNWCMessage::HandleServerToPlayerArea`'s minor 1, which unloads one area and
  loads the next. A server switch, the main menu and the exit unload an area from elsewhere and sound as they did. The new
  area is heard from `CNWCArea::StartSounds`, the only caller of `CExoSound::SetEnvironment`.
- **Streams.** The playing Internal goes to the spare with no fade armed, which the mute leaves playing. If the new area
  starts the same file, the engine's handle gets that Internal back, so the bed or the track never restarts; else it fades
  out over 1.5 s.
- **Area-wide loops** (a sound object with no position: groups 2 and 19, looping). Before the engine stops its source, CX
  starts one of its own on the same buffer at the same sample, and keeps the buffer from being deleted. If the new area
  plays the same resref, the engine's source is set to the carried one's sample and the carried one gives only the gain the
  engine's still lacks; else it fades out over 1.5 s. Servers that place their rain as such a loop are why this exists.
- **The gain is CX's.** The engine's mute reaches every stream through `alSourcef`, where the shim answers with the
  carried gain. A carried sound with no gain left (volume at 0) is not carried.
- **Not carried:** positional loops, one-shots, the truncated mode, and an area-wide loop while `sound.placeloops` puts it
  at its object. A load with no area at its end, or longer than 60 s, lets everything go.

`cx.log` says how many sounds a change carried, and which of them the new area plays too.

## The pinned OpenAL

OpenAL Soft 1.25.2 on both OSes (`tools/deps.json`). Linux: `cx-launch` preloads `libopenal.so.1`, which
satisfies the client's `NEEDED`. Windows: `version.dll`'s attach redirects `nwmain.exe`'s `OpenAL32.dll`
imports to `cx_openal.dll` (`native/bootstrap_win.c`). `SoundService` checks the engine really is bound to it
and says so on screen if not (CX-45). The first bus logs the device:
`sound: OpenAL device '...', AL_VERSION '1.1 ALSOFT 1.25.2', ...` -- the step-1 acceptance line.

The engine's `alcCreateContext(dev, NULL)` gets CX's attributes instead (HRTF per `sound.output`, the output
limiter); `sound.master` is the listener gain the engine never sets (and `sound.mutebg` drops it to `0` while
the game window is unfocused or minimized, restoring `sound.master` on return); `sound.resampler` picks OpenAL's
resampler for what it still plays.

## Exit

Quitting is the one moment the engine tears its audio down while threads are still inside it.
`CClientExoAppInternal::StopServices` deletes `g_pExoSound`; that destructor runs
`CExoSoundInternal::ShutDown` (name-exported on both OSes), which frees every voice and then calls
`alcDestroyContext`. `main` then returns rather than calling `exit`, so the `atexit` phase comes afterwards --
and nothing in that path stops `g_ExoSoundStreamThread`, a **detached** thread that loops `AsyncUpdate` every
10 ms. Its stop flag is written only by its own `atexit` destructor, which then frees the mutex, the condvar and
the very stream list the thread is walking, without joining it. In between, every `AsyncUpdate` makes AL calls
with no current context, and the engine's crash reporter drains its log ring without its mutex while that thread
floods it -- a wedged `nwmain` at quit.

So CX hooks `ShutDown` and, before calling the original, does three things. It deletes any area-wide loop it still carries
over an area change, and its two crossfade spares leave the
engine's stream lists (`CExoStreamingSoundSourceInternal::Stop`, which removes an Internal from both the stream
thread's list and the sound's; `Reset` would instead build a fresh Internal off the object being destroyed).
The stream thread's stop flag (`EngineLayout.StreamThreadStop`: +0x70 on Linux, +0x18 on Windows -- the class is
laid out per OS) is set to 1, and the main thread sleeps 20 ms, two of that thread's cycles, which is all a
detached thread with no join handle offers. And CX's own audio latches off through the core's `shutdown`: it cancels a
running path bake, wakes the render thread and waits, bounded, for the render, sim and bake threads to leave the
core. Past that latch every entry point of the core is a no-op, so nothing of CX's is inside Steam Audio or OpenAL
while the process finalizes. One line records it, whatever the log level:
`sound: engine sound teardown -- AL live=..., stream-thread stop flag=..., CX spares parked=.../...`.

## Knobs

`/settings` -> Audio -> Sound, or `/knobs`. Every row is one declaration in
`managed/Services/Sound/SoundKnobs.cs`. Master off: every sound plays as in the stock game (live -- voices CX
owned are handed back to OpenAL at the engine's gain), and the feature stops rather than only going quiet --
no Steam Audio work on either thread, the acoustic scene torn down and its gather stood down, sent again when
the toggle comes back (ADR 0025). The threads themselves stay parked: the render keeps the ring filled with
silence.

## Verified, and not

Headless (cargo tests in `cx_core`'s `sound_mix`/`sound_presets` and `cx_host`'s `sound_core`, the latter on
counting stand-ins for Steam Audio): the distance curves, the engine's variance draw,
the NWN -> Steam Audio axes and the listener frame, the resampler, the shelf, capture and loudness, the EnvAudio
join by label, the designed reverb's mapping and glide, the listener seed, the simulation's listener at the character, the render's tails and ring accounting, the scene-swap handoff with the render, the area-stamped
pathing bake, and the exit latch (once it is set the entry points that would change state do nothing, and the
same calls land once it is cleared). `SoundCore.SelfCheck` adds, managed, the reverb mode an authored
`EnvAudio` picks.

Native harness (Steam Audio + the pinned OpenAL rendering to OpenAL Soft's wave backend, a 20 x 20 x 6 m room
with a wall, broadband noise at 3-8 m, 2026-09-27): HRTF gives 12 dB interaural difference at 90 degrees and is
symmetric left/right; panning is hard left/right; the source behind the wall drops from -26 dB (distance only)
to silence with occlusion alone and -51 dB with generic-material transmission; pathing adds ~4 dB around the
wall; the room reverb dominates behind the wall. Render cost 0.3 ms per 10.7 ms frame for one voice, reflection
simulation ~3 ms per run. The funchook path over the pinned OpenAL's exports was driven the way `nwmain` drives
it: the engine's source muted, its volume changes intercepted, a 2D source passing through untouched.

## Open

- Room (smooth), the post-occlusion send, the pre-delay and the -6 dB default are unheard in-game: the numbers in
  `sound_reverb` are a starting point to tune by ear, and Room stays the default until that is done.
- The left/right swap was a user report without a capture; the listener seed closes the one path found that
  produces an exact swap, unconfirmed as that user's cause.

- Ducking follows combat, positional speech (prioritygroups' chat rows) and the area music's set volume. Creature
  VO is a one-shot, not a stream: the engine builds every stream as Type 0, so there is no dialog stream to watch.
- The ambient bed's fade-in may be cut short: `PlayAmbientSound(1)` sets the stream's volume just before it plays
  (unverified whether that cancels the armed fade). Its fade-out always overlaps.
- The two reserved 2D voices stay reserved: releasing them patches `GetFree2DVoice`'s bound, and raising the
  budget (`sound.voices2d`) buys more for nothing (research C4).
- The builder's soundscape wins: an area whose `EnvAudio` is set (any row but 0) plays that `soundeax.2da` preset
  under Room and Every sound too, in place of Steam Audio's simulated echoes -- a carpeted 1x1 room must not ring
  like the marble hall its one generic material simulates. Occlusion, transmission and pathing stay simulated;
  the preset is one wet send on the mixed bus, so it loses the simulation's per-voice distance-scaled send and the
  player's halved footstep send. A hook that lands after the area's `StartSounds` (Windows' late init) misses the
  row until the next area.
- An area whose `EnvAudio` is row 0 (GENERIC) keeps the simulation, and Area preset gives it the interior/exterior
  fallback: an area that never set the field reads 0 too, so a builder cannot pick GENERIC on purpose.
- One acoustic material per area, from its ARE flags as the engine's own `GetIsAreaNatural`/`GetIsAreaAboveGround`
  read them: natural and enclosed = **cave rock** (absorption 0.03/0.06/0.15, scattering 0.7 -- 0.05 in the highs rang metallic; the tail 2x, bounces
  3x), artificial underground = **masonry** (phonon.h's brick; 1.5x, 2x), anything else **generic**. The scene
  log line names it. ponytail: per-surface materials want a texture or `surfacemat.2da` walkmesh join.
- The reverb tail lasts only as far as the rays' bounces carry it (harness, a closed 20 x 20 x 6 m box, 2026-09-27):
  4 bounces cut generic off by 400 ms and cave rock by 700 ms, so every space sounded like a small room. At the
  16-bounce default: generic rings ~0.7 s, masonry ~1.5 s, cave rock to the 2 s IR cap; reflection simulation
  4.8 / 8.2 / 12.6 ms per run (every 250 ms, sim thread).
- The pathing bake is per area, in the background, not cached on disk.
- `soundeax.2da` is joined in its stock row order; a module that overrides it is not read (the engine never
  loads the table).
- Steam Audio's default ray tracer; Embree is the upgrade if reflection simulation measures slow.
- Cost, as first measured live (2026-09-27, a 438k-triangle area): per-source reflections for 8 voices overran the
  audio thread (12-14 ms per 10.7 ms frame) and the unbounded pathing bake held gigabytes without finishing. Now:
  reverb defaults to the one room IR, per-source reflections cover the 4 nearest voices, pathing is opt-in with a
  1500-probe budget and one bake per area, triangles under 0.25 m² are dropped, and only 5 reflection-capable
  simulator sources exist (each carries ~12 MB of IR buffers; one per voice was 790 MB).
