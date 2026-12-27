using CX.Alloy.Db;
using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The ownership slot table's plumbing: the stable slot allocator the database seat and release use,
/// the world edge's GL-side teardown, and what the draw order is built from. Cold: each runs on an edge.</summary>
public sealed unsafe partial class AlloyRenderer
{
    private static void RevokeAll(string why)
    {
        // above the empty-table guard, because the ownership count says what ALLOY took and nothing
        // about what the passes captured -- and for beams, particles and grass this walk is the only
        // teardown there is. See docs/owned-resource-lifetimes.md.
        Issue.WipeHandles();
        // above the guard for the same reason the registry walk is. The registry's Revoke deletes the
        // owned buffer copies, and the VAOs built over them are only invalidated here -- an enrollment that
        // took nothing (_ownCount == 0) with slots left from an earlier one would otherwise keep binding a
        // VAO whose buffers were just freed, permanently, with the map empty so no upload can re-copy them.
        PassRegistry.Global.Revoke();
        // The slot space belongs to the FEED: every slot is joined to a live part through SceneDb.PartSlot and is
        // released when the game destroys the part, never here. The device-side teardown above is all a revoke is.
        if (_ownCount > 0) _dbRevokeAll++;
    }

    /// <summary>Chunk size for persistent per-draw SSBO capacity growth so incremental arrivals do not trigger
    /// a whole-buffer reallocation and upload on every single slot increment.</summary>
    internal const int RecOwnCapChunk = 4096;

    /// <summary>Grow the persistent per-draw SSBO ownership capacity in <see cref="RecOwnCapChunk"/>-slot chunks
    /// (clamped to <see cref="MaxOwned"/>).</summary>
    internal static int NextRecordOwnCap(int ownCount, int currentCap)
        => RustHost.P19SceneNextRecordOwnCap(ownCount, currentCap);

    /// <summary>A still slot changed class, wash, lighting or came or went: its sorted key is not kept.</summary>
    private static void InvalidateStaticOrder() => OrderTable.StillKeys++;

    /// <summary>The columns the draw order is built from.</summary>
    private static OrderTable.Slots OrderSlots() => new()
    {
        Held = StageTable.Place(_oTri), Cls = StageTable.Place(_oCls), Wash = StageTable.Place(_oWash), TwoSided = StageTable.Place(_oNoCull),
        Lit = StageTable.Place(_oLit), Texture = StageTable.Place(_oTexKey), Feat = (Vector4*)StageTable.Place(_oFeat),
        Bone = StageTable.Place(_oBone), Bounds = StageTable.Place(_oBox),
    };

    /// <summary>Mask bit of map slot <paramref name="s"/>: its index, except for the AO slot -- see
    /// <see cref="AoBit"/> for why that one is out of line.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int SlotBit(int s) => s == AoSlot ? AoBit : 1 << s;


}
