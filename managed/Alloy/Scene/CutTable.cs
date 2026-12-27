using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy;

/// <summary><b>Where the draws of a pass are cut into batches</b>: Rust's (<c>cx_core::alloy::db::cut</c>), one call behind the
/// stage.</summary>
internal static unsafe class CutTable
{
    /// <summary>What a draw is to the batches: it joins the one before it, or opens one that spans every texture (<see cref="Merged"/>)
    /// or one that is drawn with its own (<see cref="Bound"/>). One the stage had <see cref="LeftOut"/> is not drawn.</summary>
    internal enum Opens : byte { None = 0, Merged = 1, Bound = 2, LeftOut = 3 }

    /// <summary>Ranks that are drawn behind one another.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Stretch
    {
        public int From, To;
        /// <summary>Answered: the ranks of it that are drawn, and the batches they open.</summary>
        public int Staged, Batches;
        /// <summary>Batches that are cut for their culling alone.</summary>
        public long CullCuts;
        /// <summary>How often each term cut one (<c>CutTerms</c>), where the class stayed as it was.</summary>
        public Terms By;
        /// <summary>Something else is drawn before it, so its first draw opens a batch and no term is to blame.</summary>
        public bool Fresh;
    }

    /// <summary>The solid of one class as they are drawn: the still, then the rest.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Bucket { public Stretch Still, Rest; }

    [InlineArray(AlloyRenderer.Counters.CutTermCount)] internal struct Terms { private long _first; }

    /// <summary>What C# has for the cut: lists by rank and columns by slot. All of it is pinned.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Pass
    {
        public byte* Verdict;
        public int* Slot;
        /// <summary>What the stage wrote beside each row: most draws are cut on that alone.</summary>
        public ulong* Word;
        public BatchRow* Row;
        /// <summary>Written for every rank of the stretches, and by nobody else: what is drawn goes by this and not by the verdict, over
        /// which a worker that hung may yet write.</summary>
        public Opens* Opens;
        public bool* Coverage;
        /// <summary><see cref="AlloyRenderer.MapSlots"/> textures to a slot.</summary>
        public int* Maps;
        /// <summary>A bit for each slot whose water the fluid draws, null for none.</summary>
        public ulong* Fluid;
        public Stretch* Stretches;
        public int StretchCount, Ranks, Slots, FluidWords;
        /// <summary>The unlit sample by handle, as the lit do.</summary>
        public bool ByHandle;
    }

    [DllImport("cxrs")] private static extern void cxrs_cut_pass(Pass* pass);
    [DllImport("cxrs"), SuppressGCTransition] private static extern ulong cxrs_cut_word(BatchRow* row);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_cut_laid_out(int* layout, int n);

    private static readonly bool _laidOut = LaidOut();

    private static bool LaidOut()
    {
        Pass p; Stretch s;
        ReadOnlySpan<int> layout =
        [
            sizeof(Stretch), At(&s, &s.From), At(&s, &s.To), At(&s, &s.Staged), At(&s, &s.Batches), At(&s, &s.CullCuts), At(&s, &s.By), At(&s, &s.Fresh),
            sizeof(Pass), At(&p, &p.Verdict), At(&p, &p.Slot), At(&p, &p.Word), At(&p, &p.Row), At(&p, &p.Opens), At(&p, &p.Coverage), At(&p, &p.Maps), At(&p, &p.Fluid),
            At(&p, &p.Stretches), At(&p, &p.StretchCount), At(&p, &p.Ranks), At(&p, &p.Slots), At(&p, &p.FluidWords), At(&p, &p.ByHandle),
            sizeof(BatchRow), sizeof(int) * AlloyRenderer.MapSlots,
        ];
        fixed (int* at = layout)
            if (cxrs_cut_laid_out(at, layout.Length) == 0) throw new InvalidOperationException("the cut's structs are not Rust's");
        return true;
    }

    /// <summary>What the stage would write beside <paramref name="row"/>, for a check that makes its own.</summary>
    internal static ulong WordOf(BatchRow row) => cxrs_cut_word(&row);

    /// <summary>Cuts a pass's stretches, in the order they are drawn in.</summary>
    internal static void Cut(ref Pass pass, Span<Stretch> stretches)
    {
        if (!_laidOut) return;
        fixed (Stretch* at = stretches) fixed (Pass* p = &pass)
        {
            p->Stretches = at; p->StretchCount = stretches.Length;
            cxrs_cut_pass(p);
        }
    }
}
