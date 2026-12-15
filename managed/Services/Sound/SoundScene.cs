using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Sound;

/// <summary>Managed geometry-gather bridge for Steam Audio's acoustic scene (<c>cx_host::services::sound</c>
/// owns the area tracking, settle timer, and re-send gate).</summary>
internal static unsafe class SoundScene
{
    private const float MinTriArea = 0.25f;
    private static readonly string[] MaterialNames = { "generic", "masonry", "cave rock" };

    /// <summary>ARE Flags bits, as the engine's own script commands read them (<c>GetIsAreaAboveGround</c> =
    /// !bit 1, <c>GetIsAreaNatural</c> = bit 2, <c>GetIsAreaInterior</c> = <c>flags &amp; 3</c>).</summary>
    internal const uint FlagInterior = 1, FlagUnderground = 2, FlagNatural = 4;

    /// <summary>The cave rock material index, the one the air reads a cave by.</summary>
    internal const int CaveRock = 2;

    private sealed class SoundSceneState
    {
        public ExtenderLog? Log;
        public readonly List<float> Verts = new();
        public readonly List<int> Tris = new();
        public readonly AlloyRenderer.AcousticScratch Scratch = new();
    }

    private static readonly SoundSceneState _s = new();

    internal static void Attach(ExtenderLog log) => _s.Log = log;

    internal static nint StaticSlotCountPtr => (nint)(delegate* unmanaged[Cdecl]<int>)&StaticSlotCountCb;
    internal static nint GatherAndSendScenePtr => (nint)(delegate* unmanaged[Cdecl]<byte, int, int, void>)&GatherAndSendCb;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static int StaticSlotCountCb() => AlloyRenderer.StaticSlotCount();

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void GatherAndSendCb(byte first, int mat, int slots)
    {
        _s.Verts.Clear();
        _s.Tris.Clear();
        long t0 = Stopwatch.GetTimestamp();
        int count = AlloyRenderer.GatherStatic(_s.Verts, _s.Tris, MinTriArea, _s.Scratch);
        fixed (float* pv = CollectionsMarshal.AsSpan(_s.Verts))
        fixed (int* pt = CollectionsMarshal.AsSpan(_s.Tris))
            SoundCore.cxa_scene(pv, _s.Verts.Count / 3, pt, count, first != 0 ? 1 : 0, mat);
        double elapsedMs = (Stopwatch.GetTimestamp() - t0) * 1000.0 / Stopwatch.Frequency;
        string matName = (uint)mat < (uint)MaterialNames.Length ? MaterialNames[mat] : MaterialNames[0];
        _s.Log?.Info($"sound: acoustic scene {(first != 0 ? "sent" : "re-sent")} -- {count} triangles over {MinTriArea} m², "
                  + $"{_s.Verts.Count / 3} vertices from {slots} static slots, {matName}, gathered in {elapsedMs:F1} ms, source vertices {_s.Scratch.SourceVertices}");
        _s.Verts.Clear();
        _s.Tris.Clear();
    }

    /// <summary>The area's acoustic material (`Generic=0`, `Masonry=1`, `Cave=2`).</summary>
    internal static int Material(CNWCArea area) => RustHost.SoundAreaMaterial(area.Ptr);

    /// <summary>Do ARE flags <paramref name="f"/> name an indoor area, as <c>GetIsAreaInterior</c> reads them: interior or underground.</summary>
    internal static bool Indoor(uint f) => (f & (FlagInterior | FlagUnderground)) != 0;

    /// <summary>The area's acoustic material (`Generic=0`, `Masonry=1`, `Cave=2`) for ARE flags <paramref name="f"/>.</summary>
    internal static int Material(uint f) => RustHost.SoundAreaMaterialFlags(f);
}
