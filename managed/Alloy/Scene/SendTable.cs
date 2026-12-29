using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy;

/// <summary>The bridge to what a frame sends of its draw records and of their textures (Rust <c>cx_core::alloy::db::sends</c>).</summary>
internal static unsafe class SendTable
{
    /// <summary>Records that lie together.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Run
    {
        public int First, Count;
    }

    /// <summary>Which of the first <see cref="Count"/> records changed and what each samples.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Ask
    {
        /// <summary>In any order and as often as they come; what is no record is left out.</summary>
        public int* Marked;
        public TexHandles* Names;
        /// <summary>Which table of the device it is: a new one is empty.</summary>
        public long Table;
        /// <summary>Added to how often textures moved; for a check that moves them itself.</summary>
        public long Moved;
        public long Frame;
        public int Marks, Count;
        /// <summary>The texture that stands for a picture there is none of, for one that waits for room, and for another map.</summary>
        public uint White, Clear, None;
        public bool All, Device;
    }

    /// <summary>What goes, there until the next plan: runs of records and of textures, or everything when <see cref="Whole"/>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Sent
    {
        public Run* RecordRuns, TextureRuns;
        public uint* Places;
        public int RecordRunCount, TextureRunCount;
        /// <summary>Where those that stand for others are.</summary>
        public uint White, None;
        public bool Whole;

        public readonly Lent<Run> Records => new(RecordRuns, RecordRunCount);
        public readonly Lent<Run> Textures => new(TextureRuns, TextureRunCount);
    }

    [DllImport("cxrs")] private static extern IntPtr cxrs_sends_new(int* layout, int n);
    [DllImport("cxrs")] private static extern void cxrs_sends_plan(IntPtr t, Ask* ask, Sent* sent);
    [DllImport("cxrs")] private static extern void cxrs_sends_forget(IntPtr t);

    private static readonly IntPtr _table = Open();

    private static IntPtr Open()
    {
        Ask a; Sent s; Run r;
        ReadOnlySpan<int> layout =
        [
            sizeof(Ask), At(&a, &a.Marked), At(&a, &a.Names), At(&a, &a.Table), At(&a, &a.Moved), At(&a, &a.Frame), At(&a, &a.Marks), At(&a, &a.Count),
            At(&a, &a.White), At(&a, &a.Clear), At(&a, &a.None), At(&a, &a.All), At(&a, &a.Device),
            sizeof(Sent), At(&s, &s.RecordRuns), At(&s, &s.TextureRuns), At(&s, &s.Places), At(&s, &s.RecordRunCount), At(&s, &s.TextureRunCount),
            At(&s, &s.White), At(&s, &s.None), At(&s, &s.Whole),
            sizeof(Run), At(&r, &r.First), At(&r, &r.Count),
            sizeof(TexHandles),
        ];
        IntPtr all;
        fixed (int* at = layout) all = cxrs_sends_new(at, layout.Length);
        if (all == IntPtr.Zero) throw new InvalidOperationException("the sends' structs are not Rust's");
        return all;
    }

    internal static Sent Plan(in Ask ask)
    {
        Sent sent;
        fixed (Ask* a = &ask) cxrs_sends_plan(_table, a, &sent);
        return sent;
    }

    /// <summary>Nothing of what was planned is known any more.</summary>
    internal static void Forget() => cxrs_sends_forget(_table);
}
