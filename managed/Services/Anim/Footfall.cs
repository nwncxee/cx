using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>
/// Footsteps on contact for a walk that has none of its own, backed by Rust (`cx_host::services::anim_bridge`).
/// </summary>
internal static unsafe class Footfall
{
    private const float MinGap = 0.12f;

    internal static int Steps
    {
        get => RustHost.AnimFootfallSteps();
        set => RustHost.AnimFootfallSetSteps(value);
    }

    internal static void Install(ExtenderLog log, HookService hooks)
    {
        _ = log;
        RustHost.AnimSetCallbacks(
            0,
            (nuint)(delegate* unmanaged[Cdecl]<nint, byte>)&WeatherFootstepCb,
            0, 0);
        _ = RustHost.AnimFootfallInit(hooks);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte WeatherFootstepCb(nint creature) => CX.Alloy.Weather.Footstep(creature) ? (byte)1 : (byte)0;

    internal static void Step(ref PoseService.Slot s, IntPtr creature, bool snap, float dt)
    {
        bool stepping = RustHost.AnimFootfallArmed() && AnimKnobs.Footsteps.V && s.Loco && s.Unvoiced && !snap && creature != IntPtr.Zero
                        && CX.Alloy.Weather.Shown(new CNWCObject(creature));
        if (!stepping) { s.SinceStep = MinGap; return; }
        if (!Due(ref s.SinceStep, s.Touchdown, dt)) return;
        RustHost.AnimFootfallPlay(creature);
    }

    internal static bool Due(ref float since, bool touched, float dt) => RustHost.AnimFootfallDue(ref since, touched, dt);

    internal static bool SelfCheck()
    {
        float since = MinGap, dt = 1f / 60f;
        int n = 0;
        for (int i = 0; i < 600; i++)
            if (Due(ref since, i % 30 == 0 || i % 30 == 2, dt)) n++;
        return n == 20;
    }
}
