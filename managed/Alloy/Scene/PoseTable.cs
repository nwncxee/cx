using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy;

/// <summary><b>The pose palettes</b>: a slot of 64 matrices per posed part, or per page of small ones, this frame's beside the last
/// one's. They are Rust's (<c>cx_core::alloy::db::poses</c>) and are read in place; the game thread solves a pose straight into
/// <see cref="Solve"/>, and one <see cref="Pose"/> a pass puts what moved into the pair and marks the lanes to send.
/// <para>The game thread makes every call. A route or stage worker reads the pair while that thread waits for it.</para></summary>
internal static unsafe class PoseTable
{
    /// <summary>Lanes of slots: a bit per slot that has any, and which.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal readonly struct Marks
    {
        public readonly ulong* Slots, Lanes;
        /// <summary>The lanes marked in <paramref name="slot"/>, which there is room for.</summary>
        internal ulong this[int slot] => Slots == null ? 0 : Lanes[slot];
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct View
    {
        public BonePalette* Now, Before, Solved;
        public ulong* Changed;
        public int* Owner;
        public Marks Moved, MovedBefore, Anew, Owed;
        public int Slots, Solvable, Top;
    }

    /// <summary>How a pose pass runs: the first of a frame turns the pair over, another one of the same frame does not; a check's own
    /// lets what is owed reach the last frame's half instead.</summary>
    internal enum Turn { Over, Again, Still }

    /// <summary>The owner of a free slot.</summary>
    internal const int Nobody = -1;

    [DllImport("cxrs")] private static extern IntPtr cxrs_poses_new(View** view, int* layout, int n);
    [DllImport("cxrs")] private static extern void cxrs_poses_empty(IntPtr t);
    [DllImport("cxrs")] private static extern int cxrs_poses_take(IntPtr t, int owner);
    [DllImport("cxrs")] private static extern void cxrs_poses_give(IntPtr t, int slot);
    [DllImport("cxrs")] private static extern byte cxrs_poses_solvable(IntPtr t, int slots);
    [DllImport("cxrs")] private static extern void cxrs_poses_seed(IntPtr t, int slot, int at, int n);
    [DllImport("cxrs")] private static extern void cxrs_poses_pose(IntPtr t, int turn);
    [DllImport("cxrs")] private static extern void cxrs_poses_sent(IntPtr t);

    private static readonly IntPtr _table = Open(out _view);
    private static readonly View* _view;
    internal static IntPtr Handle => _table;

    private static IntPtr Open(out View* view)
    {
        View v; Marks m;
        ReadOnlySpan<int> layout =
        [
            sizeof(View), At(&v, &v.Now), At(&v, &v.Before), At(&v, &v.Solved), At(&v, &v.Changed), At(&v, &v.Owner), At(&v, &v.Moved),
            At(&v, &v.MovedBefore), At(&v, &v.Anew), At(&v, &v.Owed), At(&v, &v.Slots), At(&v, &v.Solvable), At(&v, &v.Top),
            sizeof(Marks), At(&m, &m.Slots), At(&m, &m.Lanes),
            sizeof(BonePalette),
        ];
        View* at;
        IntPtr t;
        fixed (int* l = layout) t = cxrs_poses_new(&at, l, layout.Length);
        if (t == IntPtr.Zero) throw new InvalidOperationException("the pose table's structs are not Rust's");
        view = at;
        return t;
    }

    /// <summary>Slots there is room for, and one past the highest that is somebody's.</summary>
    internal static int Slots => _view->Slots;
    internal static int Top => _view->Top;

    /// <summary>Where the palettes of this frame and of the last are until the table grows.</summary>
    internal static BonePalette* NowAt => _view->Now;
    internal static BonePalette* BeforeAt => _view->Before;

    /// <summary>This frame's palettes, and the last frame's.</summary>
    internal static Span<BonePalette> Now => new(_view->Now, _view->Slots);
    internal static Span<BonePalette> Before => new(_view->Before, _view->Slots);

    /// <summary>Lanes to send into this frame's block: those that moved, and those that moved the frame before.</summary>
    internal static Marks Moved => _view->Moved;
    internal static Marks MovedBefore => _view->MovedBefore;
    /// <summary>Lanes whose last pose was set anew, to send into the last frame's block.</summary>
    internal static Marks Anew => _view->Anew;
    /// <summary>Lanes the half that is written next has yet to get.</summary>
    internal static Marks Owed => _view->Owed;

    /// <summary>Whose <paramref name="slot"/> is, <see cref="Nobody"/> for a free one and one there is no room for.</summary>
    internal static int OwnerOf(int slot) => (uint)slot < (uint)_view->Slots ? _view->Owner[slot] : Nobody;

    /// <summary>A slot for <paramref name="owner"/>, the lowest free one, or -1 when there is no memory for another. It is its
    /// owner's until <see cref="Give"/>, and keeps the lanes the last one left.</summary>
    internal static int Take(int owner) => cxrs_poses_take(_table, owner);

    internal static void Give(int slot) => cxrs_poses_give(_table, slot);

    /// <summary>Where the pose of <paramref name="slot"/> is solved, which the next <see cref="Pose"/> looks at. Empty when there is
    /// no room for that slot. It moves when a slot is taken.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static Span<BonePalette> Solve(int slot)
    {
        if ((uint)slot >= (uint)_view->Solvable && (slot < 0 || slot == int.MaxValue || cxrs_poses_solvable(_table, slot + 1) == 0)) return default;
        _view->Changed[slot >> 6] |= 1UL << (slot & 63);
        return new(_view->Solved + slot, 1);
    }

    /// <summary>The <paramref name="n"/> matrices from bone <paramref name="at"/> of <paramref name="slot"/> on have no past but what is
    /// solved there now.</summary>
    internal static void Seed(int slot, int at, int n) => cxrs_poses_seed(_table, slot, at, n);

    /// <summary>Puts every pose solved since the last pass into the pair.</summary>
    internal static void Pose(Turn turn) => cxrs_poses_pose(_table, (int)turn);

    /// <summary>All that is marked was sent.</summary>
    internal static void Sent() => cxrs_poses_sent(_table);

    /// <summary>For a check: no slot is anybody's and there is room for none, as a session begins.</summary>
    internal static void EmptyForCheck() => cxrs_poses_empty(_table);
}
