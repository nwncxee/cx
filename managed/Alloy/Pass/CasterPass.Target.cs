using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Alloy.Db;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The depth targets and their programs: creation and resize of the sun, cube and layered arrays, the
/// layered queue's flush, and the teardown every context loss runs.</summary>
public sealed unsafe partial class CasterPass
{
    /// <summary>The frame's queued stale views: every stale view is queued and one layered flush per target
    /// array bakes them together. 1024 covers the ceiling population (4 + 4 cascades and 64 x 6 x 2 cube
    /// faces); past it a view is refused, which stands its map down for the frame.</summary>
    private const int MaxBakeViews = 1024;
    /// <summary>Commands the layered buffer may hold per rotation slot (x20 B). Past it the flush chunks its
    /// views -- only a blanket-invalidate frame in a huge area ever needs more than one chunk.</summary>
    private const int MaxLayerCmds = 512 * 1024;
    /// <summary>One target's stale layers, handed to <see cref="VkClearLayers"/> (which sorts them in place), so the
    /// per-target flush allocates nothing.</summary>
    private static readonly int[] _clrLayer = new int[MaxBakeViews];
    /// <summary>One chunk's staged view table.</summary>
    private static readonly CasterViewRec[] _viewStage = new CasterViewRec[MaxBakeViews];
    private static long _layerFlushFails;

    private static void Release(string why)
    {
        // Retiring the slots is what makes this IDEMPOTENT: a lost render device disables its service
        // permanently, so Lifecycle calls Release every frame thereafter, and a guard on the caster count
        // alone would re-log forever.
        _count.Textures = 0; _count.TexturesCut = 0;
        // #241/#302: the recorded faces describe a world that just went away, and the previous-frame slot
        // list names ownership slots the next enrollment is free to hand to different parts. Both have to go,
        // or the first frame in the new area finds every view fresh -- shadows frozen from the old module.
        CoverRelease();
        SkyRelease();
        // ...and the log is once per RELEASE, not once per frame: a lost render device disables its service
        // permanently, so Lifecycle calls this every frame thereafter and an unguarded line would fill the log.
        bool any = CasterTable.Now.Before > 0 || _liveCount > 0 || CascadeCount > 0 || CubeCount > 0;
        CasterTable.Release();
        CasterBakes.Happened(CasterBakes.Edge.Release);   // the maps describe a world that just went away; stop the receiver sampling them
        if (any) _log?.Info($"CasterPass: caster set released ({why})");
    }
}
