using System;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The event path: <c>AnimateEvents</c> @0x497f30's window and the three lifecycle names, raised at
/// the object's own callback list through <c>Gob::DoEvent</c> @0x49d760 exactly as the engine does -- footsteps,
/// hit sounds, weapon swaps, detonation and the blur all ride on it.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>Raise <paramref name="name"/> at the object's callbacks: its Explosion emitters' (Alloy's, so a
    /// facade is not needed), then the ENGINE's list on the facade, through seam-obj's <c>Gob::DoEvent</c> entry
    /// and its <c>UpdateScenes</c> propagation. With no facade the engine's list is missing, counted on
    /// <c>[dbanim]</c>.</summary>
    private static void EventFire(DbId obj, byte* name, nint data)
    {
        if (!SceneDb.Objects.Valid(obj) || name == null) return;
        // A handler may play an animation, whose eviction announces a `done` to the same handler, which plays
        // another... The engine has that shape too and answers it with a stack overflow; a named refusal is
        // the better answer, and 16 is far past anything content does on purpose.
        if (!RustHost.P18DbAnimEventDepthOk(_eventDepth))
        {
            _events.Storms++;
            if (!_events.StormSaid)
            {
                _events.StormSaid = true;
                _log?.Always($"DbAnim: an animation event handler re-entered the event path {MaxEventDepth} "
                           + "deep (a handler that plays an animation whose own events it hears) -- the chain "
                           + "is REFUSED here rather than overflowing the stack. Counted on [dbanim].");
            }
            return;
        }
        int i = obj.Index;
        _eventDepth++;
        try
        {
            EmitterSim.DetonateEvent(obj, name);
            if ((SceneDb.ObjFlags[i] & ObjFlag.Creature) != 0 && Seam.CallbackList.NameIs((nint)name, HitEventName))
            {
                System.Numerics.Matrix4x4 w = SceneDb.ObjWorld[i];
                WorldImpulses.WeaponSwing(w.Translation, new System.Numerics.Vector2(w.M21, w.M22));
            }
            // THE one list: the game registers through Gob::RegisterCallBack, seam-obj's slot 11, which keeps
            // the engine's own CExoArrayList<CallBack*> at the shell's +0x460. An event delivered to a list of
            // ours would reach nobody.
            nint shell = SceneDb.ObjFacade[i];
            if (shell == 0)
            {
                _events.NoFacade++;
                if (!_events.NoFacadeSaid)
                {
                    _events.NoFacadeSaid = true;
                    _log?.Always($"DbAnim: \"{Str(name)}\" was raised at object {i} (\"{SceneDb.ObjModel[i]?.Name ?? "-"}\"), "
                               + "which the game holds no facade for: it carries no callback list, so the event reaches "
                               + "nobody -- as vanilla's own empty list does for an object the game never asked for (a "
                               + "tile the scene database spawned, a grafted piece). Said once; counted on [dbanim], "
                               + "where a CREATURE or a placeable in that count is the real thing to chase -- its "
                               + "footsteps, hit sounds and weapon swaps ride this path.");
                }
                return;
            }
            _events.Fired++;
            CX.Alloy.Seam.ObjectSlots.FireEvent(shell, (nint)name, data);
        }
        finally { _eventDepth--; }
    }

    /// <summary>How deep a handler may re-enter the event path.</summary>
    private const int MaxEventDepth = 16;
    private const string HitEventName = "hit";
    private static int _eventDepth;

    /// <summary>The event path's period numbers and its said-once flags. <c>Fired</c> is events RAISED at a
    /// callback list, not deliveries: the list's own dispatch refuses a retired shell, and an empty list is
    /// the ordinary case.</summary>
    private sealed class EventPathState
    {
        internal int Fired, Starts, Loops, Dones, NoFacade, Storms;
        internal bool StormSaid, NoFacadeSaid;
    }
    private static EventPathState _events = new();

    /// <summary>One native event name as a managed string, for a log line only (the client's text codepage is
    /// single-byte).</summary>
    private static string Str(byte* name)
    {
        int n = 0;
        while (n < NameMax && name[n] != 0) n++;
        return System.Text.Encoding.Latin1.GetString(name, n);
    }

    // ================= the animation's own events =================

    /// <summary><paramref name="obj"/> hears what an animation did: that it begins, starts over or ends, or which of its events
    /// <c>AnimateEvents</c> @0x497f30 came by -- those in this step's window, HALF-OPEN at the low end, a looping wrap's TAIL and then its head, in
    /// the animation's own array order rather than by time. Every advanced run fires, whatever its blend weight.</summary>
    private static void Hears(DbId obj, int which, int clip)
    {
        if (which < EventKey) Lifecycle(obj, which, clip);
        else if (Names(clip) is { } names) EventFire(obj, names.Event(which - EventKey), 0);
    }

    // ================= the three lifecycle events =================

    private const int StartPrefix = 0, LoopPrefix = 1, DonePrefix = 2;

    /// <summary>One lifecycle event: <c>"start"</c>, <c>"loop"</c> or <c>"done"</c> followed by the animation's
    /// name, as the engine's <c>sprintf</c> builds it. The three names are built once per animation and kept
    /// with it, because this is per RUN per frame on every animating creature.</summary>
    private static void Lifecycle(DbId obj, int which, int clip)
    {
        if (ClipAt(clip) == null || !SceneDb.Objects.Valid(obj)) return;
        switch (which)
        {
            case StartPrefix: _events.Starts++; break;
            case LoopPrefix: _events.Loops++; break;
            default: _events.Dones++; break;
        }
        if (Names(clip) is { } names) EventFire(obj, names.Life(which), 0);
    }

    /// <summary>The native, NUL-terminated names the animation of one row needs, its three lifecycle names and one per keyed event, and the
    /// opaque non-null <c>void*</c> that <c>Gob::GetAnimation</c> returns for it. Said on its first event, so that no frame allocates.
    /// <para>The memory is the row's and is never given back, for the game may hold on to a token, and a handler to the name it was called with,
    /// for as long as it likes. When the row goes to another animation, which is when nobody plays the one it had and thousands were let go
    /// since, the next is written over it. So there is as much as there are rows, however many animations a session plays.</para></summary>
    private sealed class AnimNames
    {
        /// <summary>Whose names they are, or nobody's until they are said again.</summary>
        internal AnimDef? Of;
        private byte* _names;
        private int _room;

        /// <summary>The engine's <c>Animation</c> is 0xe8 bytes; the token is sized past it, and zero, so that a reader that treats it as one
        /// stays inside the block.</summary>
        internal readonly nint Token = (nint)NativeMemory.AllocZeroed(TokenSize);
        private const int TokenSize = 0x100;   // not-an-offset: a size, past the engine Animation's 0xe8

        internal void Say(AnimDef anim)
        {
            int n = LifeNames + anim.Events.Length;
            if (n > _room)
            {
                // (what it had stays, by the rule above; twice as much each time, so that it is never more than what is in use)
                _room = Math.Max(n, _room * 2);
                _names = (byte*)NativeMemory.AllocZeroed((nuint)_room, NameMax);
            }
            Put(StartPrefix, "start" + anim.Name); Put(LoopPrefix, "loop" + anim.Name); Put(DonePrefix, "done" + anim.Name);
            for (int i = LifeNames; i < n; i++) Put(i, anim.Events[i - LifeNames].Name ?? "");
            Of = anim;
        }

        /// <summary>The engine's own bound: a lifecycle name is built in a 0x40-byte <c>sprintf</c> buffer and
        /// an event name is a 0x20-byte inline array, so neither can be longer than the engine would deliver.
        /// Single-byte, which is what the client's text codepage is (<c>Encoding::FromUTF8</c>).</summary>
        private void Put(int at, string s)
        {
            byte* p = _names + at * NameMax;
            for (int i = 0; i < NameMax - 1; i++) p[i] = i < s.Length ? (byte)s[i] : (byte)0;
        }

        internal byte* Life(int which) => _names + which * NameMax;
        internal byte* Event(int i) => _names + (LifeNames + i) * NameMax;
    }

    private const int LifeNames = 3;

    /// <summary>The names of the animation that <paramref name="clip"/> is the row of, or nothing when it is none's.</summary>
    private static AnimNames? Names(int clip)
    {
        if (ClipAt(clip) is not { } anim) return null;
        AnimNames names = _clips.Names[clip] ??= new AnimNames();
        if (!ReferenceEquals(names.Of, anim)) names.Say(anim);
        return names;
    }

    /// <summary>The event path's period numbers.</summary>
    internal static string EventPeriod()
    {
        EventPathState e = _events;
        return $"{e.Fired} event(s) raised at a callback list, {e.Starts} start, {e.Loops} loop, {e.Dones} done"
             + (e.NoFacade == 0 ? "" : $", {e.NoFacade} raised at an object with NO FACADE (no listener)")
             + (e.Storms == 0 ? "" : $", {e.Storms} event chain(s) REFUSED past depth {MaxEventDepth}");
    }
}
