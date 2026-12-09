using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>sdk/services/cx_water.h <c>CxWaterTick</c>: one surface integration's weather, as the water reads it.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct CxWaterTick
{
    public float Dt;
    public int Flags;
    public float Density, Snow, MeltSec;
    public int Frame;
}

/// <summary>sdk/services/cx_water.h <c>CxWaterService</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxWaterTable
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<CxWaterTick*, void> State;
    public delegate* unmanaged[Cdecl]<int, float, void> SetIce;
    public delegate* unmanaged[Cdecl]<float> Ice;
}

/// <summary>The <c>cx.water</c> service: the weather the area's standing water answers to, once per surface
/// integration (<see cref="Tick"/>), a point when the area's lying weather is cleared (<see cref="Reset"/>), and the
/// ice amount a plugin settles on, which CX only reports. The look itself is the plugin's, through cx.shader's
/// <c>ice</c> and <c>icepaint</c> slots.</summary>
internal sealed unsafe class WaterHost : IPluginHostService
{
    public string Name => "cx.water";
    public uint Version => 1;

    /// <summary>sdk/services/cx_water.h <c>CX_WATER_*</c> flag bits.</summary>
    internal const int FlagActive = 1, FlagRain = 2, FlagSnow = 4, FlagSettled = 8;

    private sealed class WaterHostState
    {
        public int Tick = -1, Reset = -1;
        public CxWaterTick Last;
        public float Ice;
        public CxWaterTable* Table;
    }

    private static readonly WaterHostState _s = new();

    /// <summary><c>cx.water.tick</c>: after each surface integration, ctx <see cref="CxWaterTick"/>.</summary>
    internal static int Tick => _s.Tick;
    /// <summary><c>cx.water.reset</c>: the area's lying weather was cleared (area change, weather reset), ctx null.</summary>
    internal static int Reset => _s.Reset;
    /// <summary>What a plugin last froze the water to, 0..1; for the weather stats line.</summary>
    internal static float Ice => _s.Ice;

    public void Prepare(HookService hooks, ExtenderLog log)
    {
        _s.Tick = HookPoints.DeclareHost("cx.water.tick");
        _s.Reset = HookPoints.DeclareHost("cx.water.reset");
    }

    public void* Table(string pluginId)
    {
        if (_s.Table != null) return _s.Table;
        var t = (CxWaterTable*)NativeMemory.AllocZeroed((nuint)sizeof(CxWaterTable));
        t->Version = Version;
        t->Size = (uint)sizeof(CxWaterTable);
        t->State = &HState;
        t->SetIce = &HSetIce;
        t->Ice = &HIce;
        _s.Table = t;
        return t;
    }

    /// <summary>Weather's seam, once per frame's integration: keeps the snapshot and fires the point. No allocation.</summary>
    internal static void Publish(float dt, int flags, float density, float snow, float meltSec, int frame)
    {
        _s.Last = new CxWaterTick { Dt = dt, Flags = flags, Density = density, Snow = snow, MeltSec = meltSec, Frame = frame };
        if (!HookPoints.Hooked(_s.Tick)) return;
        CxWaterTick ctx = _s.Last;
        HookPoints.Before(_s.Tick, &ctx);
        HookPoints.After(_s.Tick, &ctx);
    }

    /// <summary>Weather's seam when it clears the lying surface weather.</summary>
    internal static void Cleared()
    {
        _s.Ice = 0f;
        if (!HookPoints.Hooked(_s.Reset)) return;
        HookPoints.Before(_s.Reset, null);
        HookPoints.After(_s.Reset, null);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void HState(CxWaterTick* out_)
    {
        if (out_ != null) *out_ = _s.Last;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void HSetIce(int self, float amount) => _s.Ice = float.IsFinite(amount) ? Math.Clamp(amount, 0f, 1f) : 0f;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static float HIce() => _s.Ice;

    /// <summary>For the self-check: the snapshot and the amount back to nothing.</summary>
    internal static void ForgetSelfCheck()
    {
        _s.Last = default;
        _s.Ice = 0f;
    }
}
