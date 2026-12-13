using System;

namespace CX.Framework;

/// <summary>The one reader of per-thread GC allocations. Self-checks call <see cref="Start"/> before a measured loop
/// to drain any in-flight background Gen 2 GC and empty this thread's SOH allocation context; without that flush, a
/// concurrent BGC finishing its mark phase mid-loop voids the active allocation quantum without refunding its unused
/// tail (up to 8 KiB) and reports spurious positive deltas for a zero-alloc loop (dotnet/runtime#134724).</summary>
public readonly struct AllocMark
{
    private readonly long _before;

    private AllocMark(long before) => _before = before;

    /// <summary>Flush the thread's SOH allocation context with a blocking Gen 0 collection, then record the current
    /// thread's allocated-byte baseline.</summary>
    public static AllocMark Start()
    {
        GC.Collect(0, GCCollectionMode.Forced, blocking: true);
        return new(RawBytes());
    }

    /// <summary>Bytes allocated on the calling thread since this mark was started. Allocates nothing itself.</summary>
    public long Delta() => RawBytes() - _before;

    /// <summary>Raw per-thread allocation counter without forcing a GC, for live telemetry or coarse multi-MiB
    /// ceilings where an 8 KiB background-GC quantum tail is noise.</summary>
    public static long TelemetryBytes() => RawBytes();

    private static long RawBytes()
    {
#pragma warning disable RS0030 // AllocMark is the one reader of per-thread GC allocations
        return GC.GetAllocatedBytesForCurrentThread();
#pragma warning restore RS0030
    }
}
