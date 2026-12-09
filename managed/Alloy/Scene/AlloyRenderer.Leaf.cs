using CX.Engine;
using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Fork-owned: the look and plugin-map lanes each draw record carries, kept out of <c>AlloyRenderer.Db.cs</c>
/// so upstream merges meet one call.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The recipe's cx.look lanes (<see cref="DrawRecipe.LookX"/>, <see cref="DrawRecipe.LookY"/>) into leaf.xy, as
    /// cx_leaf.glsl reads them, on a lit scenery part only: a creature's or effect's part (emi.w -1,
    /// <see cref="DbWriteStable"/>) and an unlit one take none. True when a lane moved. Hot: two array reads.</summary>
    private static bool DbWriteLeaf(ref DrawRecordBlock r, int i)
    {
        int recipe = _oDbRecipe[i];
        bool scenery = _oLit[i] && r.EmiW >= 0f;
        uint xy = scenery ? DrawRecipe.LookX(recipe) : 0u, zw = scenery ? DrawRecipe.LookY(recipe) : 0u;
        float plug = DrawRecipe.PluginMapped(recipe) ? 1f : 0f;   // cx_plug_ai.glsl's `derived`: the slot mask has no exact bit left
        bool moved = BitConverter.SingleToUInt32Bits(r.Leaf.X) != xy || BitConverter.SingleToUInt32Bits(r.Leaf.Y) != zw || r.Leaf.Z != plug;
        r.Leaf.X = BitConverter.UInt32BitsToSingle(xy); r.Leaf.Y = BitConverter.UInt32BitsToSingle(zw); r.Leaf.Z = plug;
        return moved;
    }
}
