using System;
using System.Numerics;

namespace CX.Alloy;

/// <summary>The bone-slot claim for database parts: a slot of <see cref="PoseTable"/>, which <c>feat.y</c> indexes, with
/// <c>SceneDb.PartBoneBase</c> carrying the slot number. The owner is <see cref="DbBoneOwner"/>, below zero, so
/// <c>FreeBoneSlot</c> and <c>PoseSkinned</c>'s orphan sweep both skip it: sticky while the part holds it, as the shadow
/// bake needs.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The owner marker a database bone slot carries.</summary>
    private const int DbBoneOwner = -2;

    /// <summary>Claim a bone slot for a database part, or -1 when the table cannot grow (the caller counts it
    /// and the part draws rigid, which is its rest pose). It cannot while a stage worker hangs, which may read the table
    /// whenever it goes on.</summary>
    internal static int DbAllocBone() => StagePool.Quiet ? PoseTable.Take(DbBoneOwner) : -1;

    /// <summary>Where slot <paramref name="slot"/>'s 64 matrices are solved, on the game thread at the end of the animate
    /// step. <c>PoseSkinned</c> puts them into the frame's pair after that.</summary>
    internal static ref BonePalette DbBoneStage(int slot) => ref PoseTable.Solve(slot)[0];

    /// <summary>The <paramref name="count"/> matrices at ABSOLUTE bone index <paramref name="at"/> where they are solved, empty
    /// when the table will not grow that far. A rigged dangly part's cell is one run inside a
    /// slot; a whole skin's base is its slot's bone 0.</summary>
    internal static Span<Matrix4x4> DbBoneCell(int at, int count)
    {
        if (at < 0 || count <= 0) return default;
        Span<BonePalette> slot = PoseTable.Solve(at / BoneCount);
        if (slot.IsEmpty) return default;
        Span<Matrix4x4> all = slot[0];
        int off = at % BoneCount;
        return all.Slice(off, Math.Min(count, BoneCount - off));
    }

    /// <summary>Make the <paramref name="count"/> bones at <paramref name="at"/> their own history. The first
    /// frame a part publishes into a slot already in use must not smear from whatever that cell last held.</summary>
    internal static void DbBoneSeedPrev(int at, int count)
    {
        int n = DbBoneCell(at, count).Length;
        if (n != 0) PoseTable.Seed(at / BoneCount, at % BoneCount, n);
    }

    /// <summary>Give a database bone slot back. Does what <c>FreeBoneSlot</c> does, which refuses a negative
    /// owner on purpose: such a slot is only ever released from here.</summary>
    internal static void DbFreeBone(int slot)
    {
        if (PoseTable.OwnerOf(slot) == DbBoneOwner) PoseTable.Give(slot);
    }
}
