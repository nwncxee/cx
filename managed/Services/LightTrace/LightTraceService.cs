using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Framework;

namespace CX.Services.LightTrace;

/// <summary>
/// The lighting trace, off by default: delegates hooking and log formatting of the day/night machine's 16 engine
/// leaves plus Alloy linear frame inputs to <c>LightTraceRustService</c> via <see cref="RustHost"/>.
/// </summary>
public sealed unsafe class LightTraceService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        LightTraceKnobs.Declare();
        SelfCheckGuard.Run("LightTraceLines.SelfCheck", log, () => LightTraceLines.SelfCheck(log));
        LightTraceKnobs.G.Status = Status;
        LightTraceKnobs.On.Changed = () => RustHost.LightTraceSetEnabled(LightTraceKnobs.On.V, logEdge: true);
        nint readAlloyCb = (nint)(delegate* unmanaged[Cdecl]<RustAlloySample*, void>)&ReadAlloy;
        _ = RustHost.LightTraceInit(hooks, LightTraceKnobs.On.V, readAlloyCb);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void ReadAlloy(RustAlloySample* o)
    {
        if (o == null) return;
        o->HasAreaPtr = FrameInputs.AreaPtr != IntPtr.Zero ? (byte)1 : (byte)0;
        o->HasAmbient = FrameInputs.HasAreaAmbient ? (byte)1 : (byte)0;
        o->HasDiffuse = FrameInputs.HasAreaDiffuse ? (byte)1 : (byte)0;
        o->HasSun = FrameInputs.HasSun ? (byte)1 : (byte)0;
        if (FrameInputs.HasAreaAmbient) { Vector3 v = FrameInputs.AreaAmbient; o->Amb0 = v.X; o->Amb1 = v.Y; o->Amb2 = v.Z; }
        if (FrameInputs.HasAreaDiffuse) { Vector3 v = FrameInputs.AreaDiffuse; o->Dif0 = v.X; o->Dif1 = v.Y; o->Dif2 = v.Z; }
        if (FrameInputs.HasSun) { Vector3 v = FrameInputs.SunDir; o->Sun0 = v.X; o->Sun1 = v.Y; o->Sun2 = v.Z; }
    }

    private static string Status()
    {
        RustHost.LightTraceStatus(out bool armed, out ulong lines, out string why);
        return !armed ? $"lighttrace: unavailable -- {why}"
             : LightTraceKnobs.On.V ? $"lighttrace: on, {lines} line(s) written; grep cx.log for {LightTraceLines.Tag}"
             : $"lighttrace: off ({lines} line(s) written this session)";
    }
}
