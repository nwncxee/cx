using System.Runtime.InteropServices;

namespace CX.Alloy.Db;

/// <summary>What one period's texture budget is worked out from: <c>alloy.texcache</c> in MiB (-1 auto), the
/// device-local heap's budget as the device reports it (0 when it answers no memory query), and the bytes Alloy
/// holds that are not textures.</summary>
internal readonly record struct TexBudgetInputs(int TexCacheMib, long HeapBudgetBytes, long OtherBytes);

/// <summary>The one texture budget the world and owned texture caches both read, worked out at each period's
/// start from that period's inputs. Rust keeps the period and does its arithmetic (<c>cx_core::graphics::tex_budget</c>);
/// this reads it in place. Game thread.</summary>
internal static unsafe class TexBudget
{
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_tex_budget_select_heap(long vmaBudgetBytes, long heapSizeBytes);
    [DllImport("cxrs")] private static extern Period* cxrs_tex_budget_view();
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_tex_budget_begin(int texCacheMib, long heapBudgetBytes, long otherBytes);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_tex_budget_count_evicted();
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_tex_budget_note_over(long bytes);

    [StructLayout(LayoutKind.Sequential)]
    private struct Period
    {
        public long HeapBudgetBytes, OtherBytes, Bytes, OverBytes;
        public int TexCacheMib, ModelsEvicted;
    }

    private static readonly Period* _now = cxrs_tex_budget_view();

    /// <summary>The inputs the current period's budget was worked out from.</summary>
    internal static TexBudgetInputs Inputs => new(_now->TexCacheMib, _now->HeapBudgetBytes, _now->OtherBytes);

    /// <summary>The current period's budget in bytes, for the world and owned texture caches together: <c>alloy.texcache</c>
    /// when set, else nine tenths of the heap's budget less what is not textures (never below 0), else 1 GiB.</summary>
    internal static long Bytes => _now->Bytes;

    /// <summary>The models evicted to keep inside the current period's budget.</summary>
    internal static int ModelsEvicted => _now->ModelsEvicted;

    /// <summary>The bytes the textures in use ran past the budget at the last eviction, 0 when they fit.</summary>
    internal static long OverBytes => _now->OverBytes;

    /// <summary>A period's inputs from the device's figures: <paramref name="vmaBudgetBytes"/> is the allocator's
    /// budget for the device-local heaps (the driver's own figure with <c>VK_EXT_memory_budget</c>, the allocator's
    /// estimate without) and <paramref name="heapSizeBytes"/> their size, which stands in only when it gave none.</summary>
    internal static TexBudgetInputs InputsFrom(int texCacheMib, long vmaBudgetBytes, long heapSizeBytes, long otherBytes)
        => new(texCacheMib, cxrs_tex_budget_select_heap(vmaBudgetBytes, heapSizeBytes), otherBytes);

    /// <summary>Start a period: its budget is worked out from <paramref name="inputs"/>, and its count of
    /// evicted models starts at zero.</summary>
    internal static void BeginPeriod(in TexBudgetInputs inputs)
        => cxrs_tex_budget_begin(inputs.TexCacheMib, inputs.HeapBudgetBytes, inputs.OtherBytes);

    /// <summary>Count one model evicted for the current period's budget.</summary>
    internal static void CountEvicted() => cxrs_tex_budget_count_evicted();

    /// <summary>Record how far the textures in use ran past the budget at an eviction.</summary>
    internal static void NoteOver(long bytes) => cxrs_tex_budget_note_over(bytes);
}
