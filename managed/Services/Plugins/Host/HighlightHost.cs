using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>sdk/services/cx_highlight.h <c>CxHighlightService</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxHighlightTable
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<int> Count;
    public delegate* unmanaged[Cdecl]<int, CxHighlightInfo*, int> Get;
    public delegate* unmanaged[Cdecl]<int, float*, int, int> Outline;
    public delegate* unmanaged[Cdecl]<int, float, float, float, float, float, int> Submit;
    public delegate* unmanaged[Cdecl]<float*, int, float, float, float, float, float, int> SubmitOutline;
    public delegate* unmanaged[Cdecl]<int> Staged;
}

/// <summary>sdk/services/cx_highlight.h <c>CxHighlightTrigger</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct CxHighlightInfo
{
    public uint Flags;
    public int Points;
    public float R, G, B, A;
    public float Height;
    public float MinX, MinY, MinZ, MaxX, MaxY, MaxZ;
}

/// <summary>The <c>cx.highlight</c> service: the area's trigger prisms as <see cref="DbTriggers"/> copied them, and the
/// outlines <see cref="TriggerHighlight"/> tints over the frame. Its point, <c>cx.highlight.frame</c>, wraps the
/// frame's choice of outlines; with nothing on it CX lights what the stock client lights.</summary>
internal sealed unsafe class HighlightHost : IPluginHostService
{
    public string Name => "cx.highlight";
    public uint Version => 1;

    /// <summary>cx_highlight.h <c>CX_HIGHLIGHT_*</c>.</summary>
    internal const uint FlagLit = 0x1, FlagHalf = 0x2, FlagWorld = 0x4, FlagTransition = 0x8, FlagGeneric = 0x10;  // not-an-offset: plugin ABI flag bits
    internal const string FramePoint = "cx.highlight.frame";

    /// <summary>cx_highlight.h <c>CxHighlightFrameCtx</c>.</summary>
    internal struct FrameCtx
    {
        public int Triggers;
    }

    private sealed class HighlightHostState
    {
        public int Frame = -1;
        public CxHighlightTable* Table;
    }

    private static readonly HighlightHostState _s = new();

    /// <summary>The frame point's id, -1 until prepared.</summary>
    internal static int Frame => _s.Frame;

    public void Prepare(HookService hooks, ExtenderLog log) => _s.Frame = HookPoints.DeclareHost(FramePoint);

    public void* Table(string pluginId)
    {
        if (_s.Table != null) return _s.Table;
        var t = (CxHighlightTable*)NativeMemory.AllocZeroed((nuint)sizeof(CxHighlightTable));
        t->Version = Version;
        t->Size = (uint)sizeof(CxHighlightTable);
        t->Count = &HCount;
        t->Get = &HGet;
        t->Outline = &HOutline;
        t->Submit = &HSubmit;
        t->SubmitOutline = &HSubmitOutline;
        t->Staged = &HStaged;
        _s.Table = t;
        return t;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HCount() => DbTriggers.Count;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HGet(int index, CxHighlightInfo* o)
    {
        if ((uint)index >= (uint)DbTriggers.Count || o == null) return -1;
        DbTriggers.Entry e = DbTriggers.At(index);
        bool world = SceneDb.Scenes.Valid(e.Scene) && SceneDb.SceneIsWorld[e.Scene.Index];
        uint f = (e.Highlighted ? FlagLit : 0) | (e.Half ? FlagHalf : 0) | (world ? FlagWorld : 0);
        // the engine object is read only for a bucketed world prism, the ones a plugin can light
        sbyte kind = TriggerHighlight.InBucket(e) && world ? TriggerHighlight.Transition(e) : e.Transition;
        f |= kind > 0 ? FlagTransition : kind < 0 ? FlagGeneric : 0;
        *o = new CxHighlightInfo
        {
            Flags = f, Points = e.Outline.Length, R = e.Colour.X, G = e.Colour.Y, B = e.Colour.Z, A = e.Colour.W, Height = e.Height,
            MinX = e.Min.X, MinY = e.Min.Y, MinZ = e.Min.Z, MaxX = e.Max.X, MaxY = e.Max.Y, MaxZ = e.Max.Z,
        };
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HOutline(int index, float* xyz, int cap)
    {
        if ((uint)index >= (uint)DbTriggers.Count) return -1;
        Vector3[] pts = DbTriggers.At(index).Outline;
        int n = xyz == null ? 0 : Math.Min(cap, pts.Length);
        var o = (Vector3*)xyz;   // the C side's x, y, z triples are Vector3's own layout
        for (int i = 0; i < n; i++) o[i] = pts[i];
        return pts.Length;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HSubmit(int index, float r, float g, float b, float a, float height)
    {
        if (!TriggerHighlight.Open || (uint)index >= (uint)DbTriggers.Count) return -1;
        return TriggerHighlight.Stage(DbTriggers.At(index).Outline, new Vector4(r, g, b, a), height);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HSubmitOutline(float* xyz, int count, float r, float g, float b, float a, float height)
    {
        if (!TriggerHighlight.Open || xyz == null || count < 0) return -1;
        return TriggerHighlight.Stage((Vector3*)xyz, count, new Vector4(r, g, b, a), height);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HStaged() => TriggerHighlight.Staged;
}
