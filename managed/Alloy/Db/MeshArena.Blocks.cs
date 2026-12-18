using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Graphics;

namespace CX.Alloy.Db;

/// <summary>Where a mesh LANDS: one VMA virtual block per vertex format and one over the shared element
/// arena, each a TLSF free list over element counts and nothing more -- no device, no memory, pure CPU
/// bookkeeping, kept by the Rust toolchain (`cxrs_vk_tc_vblock_*`). A freed range's place goes back to its
/// block once the submits that could draw it have passed, and the next mesh that fits takes it, so a range
/// placed once never moves.</summary>
public static unsafe partial class MeshArena
{
    /// <summary>One store's virtual block, as the toolchain hands it out; <see cref="Null"/> until first use or
    /// after a refusal.</summary>
    internal readonly record struct ArenaBlock(nint Handle)
    {
        internal static ArenaBlock Null => default;
        internal bool IsNull => Handle == 0;
    }

    /// <summary>One placement in an <see cref="ArenaBlock"/>, VMA's own handle; <see cref="Null"/> holds no
    /// elements.</summary>
    internal readonly record struct ArenaPlace(ulong Handle)
    {
        internal static ArenaPlace Null => default;
        internal bool IsNull => Handle == 0;
    }

    // A block takes one thread at a time; every caller below runs under _gate.
    [DllImport("cxrs")]
    private static extern nint cxrs_vk_tc_vblock_create(ulong size);
    [DllImport("cxrs")]
    private static extern byte cxrs_vk_tc_vblock_alloc(nint block, ulong size, ulong align, byte minMemory,
                                                        ulong* handle, ulong* offset);
    [DllImport("cxrs")]
    private static extern void cxrs_vk_tc_vblock_free(nint block, ulong handle);
    [DllImport("cxrs")]
    private static extern ulong cxrs_vk_tc_vblock_used(nint block);
    [DllImport("cxrs")]
    private static extern void cxrs_vk_tc_vblock_destroy(nint block);

    /// <summary>Best fit (VMA's `STRATEGY_MIN_MEMORY`): a mesh lands in the SMALLEST free gap that holds it, so a
    /// freed range's place goes to a mesh of its size instead of the untouched tail being spent on it.</summary>
    private const byte Fit = 1;

    /// <summary><paramref name="store"/>'s TLSF block over its places, made on FIRST USE -- by then the
    /// staged VMA library is loadable and there is a log for a refusal to be named on. The ONE refusal site:
    /// the arena is where all of Alloy's world geometry lands, so a store VMA will not place anything in is
    /// an <see cref="AlloyGate.Fail"/> -- named on screen and in the log -- not an empty world.</summary>
    private static ArenaBlock Blocked<T>(Store<T> store) where T : unmanaged
    {
        if (!store.Block.IsNull || store.BlockRefused) return store.Block;
        // the load is idempotent; a null block is VMA unloaded or refusing
        if (VulkanToolchain.Load(VulkanToolchain.VmaLibrary))
        {
            nint b = cxrs_vk_tc_vblock_create((ulong)store.Cap);
            if (b != 0) return store.Block = new ArenaBlock(b);
        }
        store.BlockRefused = true;
        _log?.Always("MeshArena: VMA gave a store no virtual block -- the arena can place NO geometry");
        AlloyGate.Fail("the mesh arena has no VMA virtual block, so no world geometry can be placed");
        return ArenaBlock.Null;
    }

    /// <summary>Place <paramref name="n"/> elements in <paramref name="store"/>, best fit, alignment 1 (the
    /// unit IS a vertex or an index). False = no block, or they do not fit; either is the caller's counted
    /// refusal.</summary>
    private static bool Place<T>(Store<T> store, int n, out ArenaPlace at, out int first) where T : unmanaged
    {
        at = ArenaPlace.Null; first = 0;
        ArenaBlock block = Blocked(store);
        if (block.IsNull || n <= 0) return false;
        ulong handle, off;
        if (cxrs_vk_tc_vblock_alloc(block.Handle, (ulong)n, 1, Fit, &handle, &off) == 0) return false;
        at = new ArenaPlace(handle); first = (int)off;
        return true;
    }

    /// <summary>Give one placement back: its elements are the next fitting mesh's.</summary>
    private static void Unplace(ArenaBlock block, ref ArenaPlace at)
    {
        if (!block.IsNull && !at.IsNull) cxrs_vk_tc_vblock_free(block.Handle, at.Handle);
        at = ArenaPlace.Null;
    }

    /// <summary>Elements the live placements in <paramref name="block"/> occupy -- VMA's own sum over them,
    /// not a counter kept beside it.</summary>
    private static long Occupied(ArenaBlock block) => block.IsNull ? 0 : (long)cxrs_vk_tc_vblock_used(block.Handle);

    /// <summary>Hand every block back to VMA, placements and all: the arena's tear-down edge
    /// (<see cref="ResetForCheck"/>), which makes a fresh one for each store straight after.</summary>
    private static void DestroyBlocks()
    {
        foreach (Section s in _sect)
        {
            if (!s.Block.IsNull) cxrs_vk_tc_vblock_destroy(s.Block.Handle);
            s.Block = ArenaBlock.Null;
        }
        if (!_idx.Block.IsNull) cxrs_vk_tc_vblock_destroy(_idx.Block.Handle);
        _idx.Block = ArenaBlock.Null;
    }

    /// <summary>The element spans of one store the next pump must send, half-open. Coalescing and nearest
    /// span extension run in <c>cxrs</c>: more bytes than needed, never fewer. Allocates nothing.</summary>
    private sealed class Spans
    {
        private const int Cap = 32;

        [InlineArray(Cap)]
        private struct Int32x32 { private int _e0; }

        [StructLayout(LayoutKind.Sequential)]
        private struct NativeSpans
        {
            public Int32x32 From;
            public Int32x32 To;
            public uint N;
        }

        [DllImport("cxrs")]
        private static extern void cxrs_spans_add(NativeSpans* s, int from, int to);
        [DllImport("cxrs")]
        private static extern void cxrs_spans_all(NativeSpans* s, int high);
        [DllImport("cxrs")]
        private static extern void cxrs_spans_clear(NativeSpans* s);
        [DllImport("cxrs")]
        private static extern void cxrs_spans_keep(NativeSpans* s, int dst, int src);
        [DllImport("cxrs")]
        private static extern void cxrs_spans_cut(NativeSpans* s, int kept);

        private NativeSpans _s;

        internal int Count => (int)_s.N;

        /// <summary>Span <paramref name="i"/>, as the half-open element range <c>[From, To)</c>.</summary>
        internal (int From, int To) At(int i) => (_s.From[i], _s.To[i]);

        internal void Add(int from, int to) { fixed (NativeSpans* p = &_s) cxrs_spans_add(p, from, to); }

        /// <summary>Everything up to <paramref name="high"/> is dirty: a new device buffer, or a lost context.</summary>
        internal void All(int high) { fixed (NativeSpans* p = &_s) cxrs_spans_all(p, high); }

        internal void Clear() { fixed (NativeSpans* p = &_s) cxrs_spans_clear(p); }

        /// <summary>A pump's walk: span <paramref name="from"/> stays dirty as span <paramref name="to"/>, which
        /// is never past it, so a refused upload is sent again by the next pump.</summary>
        internal void Keep(int to, int from) { fixed (NativeSpans* p = &_s) cxrs_spans_keep(p, to, from); }

        /// <summary>The walk is over: only the first <paramref name="kept"/> spans are still dirty.</summary>
        internal void Cut(int kept) { fixed (NativeSpans* p = &_s) cxrs_spans_cut(p, kept); }
    }
}
