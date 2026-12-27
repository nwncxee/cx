using System;
using CX.Alloy.Mdl;
using CX.Graphics.Rhi;

namespace CX.Alloy.Db;

/// <summary>What the self-checks ask of the arena and a session does not.</summary>
public static unsafe partial class MeshArena
{
    /// <summary>Smaller per-section vertex ceiling for self-checks only, applied on the next <see cref="ResetForCheck"/>.</summary>
    internal static int? VertCapOverrideForCheck { get => _side.Verts; set { _side.Verts = value; Caps(); } }
    /// <summary>The same for the element store and for the range table.</summary>
    internal static int? IdxCapOverrideForCheck { get => _side.Indices; set { _side.Indices = value; Caps(); } }
    /// <inheritdoc cref="IdxCapOverrideForCheck"/>
    internal static int? RangeCapOverrideForCheck { get => _side.Ranges; set { _side.Ranges = value; Caps(); } }
    private static void Caps() => cxrs_arena_caps(_side.Verts ?? -1, _side.Indices ?? -1, _side.Ranges ?? -1);

    internal static int HeldPastEvictionForCheck => Now.HeldPastEviction;

    /// <summary>Meshes refused for <paramref name="why"/> since the reset.</summary>
    internal static int RefusedForCheck(Refusal why)
    {
        Sums s = Now;
        return s.Refused[(int)why];
    }

    /// <summary>The two hashes a mesh is found by.</summary>
    internal static ulong ContentKey(MeshDef mesh, SkinDef? skin, out ulong second)
    {
        ulong* c = stackalloc ulong[2];
        Load(mesh, skin, null, c);
        second = c[1];
        return c[0];
    }

    internal static (long Indices, long Verts) LiveUsageForCheck(Fmt f)
    {
        Sums s = Now;
        return (s.LiveIndices, s.LiveVerts[(int)f]);
    }

    /// <summary>From here a mesh's levels wait to be cut by hand, or, with false, are cut as in any self-check.</summary>
    internal static void LodByHandForCheck(bool on)
    {
        _side.ByHand = on;
        _side.Cutting = false;
        cxrs_arena_cut_with(&CutLevels, 0);
        cxrs_arena_clear_cuts();
    }

    /// <summary>From here a mesh's levels are cut on the arena's threads, as in a session. With false, none of those takes
    /// another job; they stay for as long as the process.</summary>
    internal static void LodOnThreadsForCheck(bool on)
    {
        LodByHandForCheck(false);
        _side.AsInSession = on;
    }

    /// <summary>Cuts the <paramref name="at"/>th waiting job on this thread; false when there is none.</summary>
    internal static bool CutLodForCheck(int at) => cxrs_arena_cut_one(at) != 0;

    /// <summary>Holders of <paramref name="range"/>: the dedup proof.</summary>
    internal static int RefsOf(int range)
    {
        Words w;
        return cxrs_arena_words(range, &w) != 0 ? w.Refs : 0;
    }

    /// <summary>Reset the arena to an empty session. The off-device suite's precondition, ENFORCED: it refuses
    /// (loudly) while anything is held, because this does run on a live client -- the self-check walk is part
    /// of boot -- and wiping an arena with live holders would hand them freed ranges.</summary>
    internal static bool ResetForCheck()
    {
        long held = cxrs_arena_reset();
        if (held > 0)
        {
            Log?.Info($"MeshArena: a check asked for a reset while {held} reference(s) are held -- REFUSED");
            return false;
        }
        _side.LogLeft = LogCap;
        return true;
    }

    /// <summary>The frame edge, driven off-device: frees land and give their places back, with no device.</summary>
    internal static void FrameEdgeForCheck() => DrainFrees(Drawing());

    /// <summary>The clock a session's arena reads off <paramref name="vk"/>: the submit something freed now must outlive, and,
    /// after a wait, the last one that has passed.</summary>
    internal static (long FreeStamp, long Finished) ClockForCheck(VkBackend vk)
    {
        Device on = DeviceOf(vk);
        return (on.FreeStamp, on.Finished);
    }

    /// <summary>Does a cached bucket draw <paramref name="range"/>, as <see cref="MarkStaticRange"/> says?</summary>
    internal static bool StaticForCheck(int range) => RowOf(range)->Hot.Static != 0;

    /// <summary>Pretend a format's section is on the device, for an off-device check of a caller whose gate
    /// is residency. No device is involved and nothing draws.</summary>
    internal static void FakeResidentForCheck(Fmt f) => cxrs_arena_fake_resident(f);

    /// <summary>Drive the arena's in-flight clock by hand: a place freed from now on is stamped
    /// <paramref name="now"/> and waits until the stamp is at or below <paramref name="done"/>. The
    /// off-device check's only way to hold a submit, since no device is there to count one.</summary>
    internal static void FlightForCheck(long now, long done) => cxrs_arena_flight(now, done);

    /// <summary>What the next pump would send of <paramref name="f"/>'s section: how many spans are pending
    /// and the first one's BYTE range. The upload seam, off the device.</summary>
    internal static (int Spans, long From, long To) PendingVertexBytesForCheck(Fmt f) => Unsent((int)f);
    /// <summary>The same of the shared element arena.</summary>
    internal static (int Spans, long From, long To) PendingIndexBytesForCheck() => Unsent(Formats);
    private static (int Spans, long From, long To) Unsent(int store)
    {
        long* at = stackalloc long[2];
        int n = cxrs_arena_unsent(store, at);
        return (n, at[0], at[1]);
    }

    /// <summary>Forget both mirrors' dirty spans, as the pump that sent them would.</summary>
    internal static void SentForCheck() => cxrs_arena_all_sent();

    /// <summary>Where <paramref name="range"/> sits, for the self-check's placement assertions.</summary>
    internal static (int Base, nint Off0, int Cnt0) PlaceForCheck(int range)
    {
        Words w;
        return cxrs_arena_words(range, &w) != 0 ? (w.Base, (nint)w.First0 * 2, w.Cnt0) : (-1, 0, 0);
    }

    /// <summary>Does <paramref name="mesh"/> still have a shortcut into the arena? The leak check.</summary>
    internal static bool MappedForCheck(MeshDef mesh) => Has(mesh);
}
