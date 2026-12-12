using System;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Marks a value-type struct whose entire contents belong to the current area and reset to <c>default</c>
/// at every area edge. Must only be stored inside <see cref="AreaSlot{T}"/> (enforced by CX0014), and must contain
/// value-type fields only so zero-initialization is a complete, allocation-free reset.</summary>
[AttributeUsage(AttributeTargets.Struct)]
internal sealed class AreaStateAttribute : Attribute;

/// <summary>Marks a lifetime-owner <c>...State</c> class whose resources belong to the Vulkan device.</summary>
[AttributeUsage(AttributeTargets.Class)]
internal sealed class DeviceStateAttribute : Attribute;

/// <summary>Marks a lifetime-owner <c>...State</c> class whose data outlives individual areas for the session.</summary>
[AttributeUsage(AttributeTargets.Class)]
internal sealed class SessionStateAttribute : Attribute;

/// <summary>Marks a lifetime-owner <c>...State</c> class keyed on content (resrefs, hashes) that survives area edges by design.</summary>
[AttributeUsage(AttributeTargets.Class)]
internal sealed class ContentCacheStateAttribute : Attribute;

/// <summary>Monotonic area epoch advanced on every world/area revoke (<see cref="PassRegistry.Revoke"/>).
/// Every <see cref="AreaSlot{T}"/> compares against this epoch on access, so stale per-area state can never be
/// observed in a new area even if a pass has no manual reset hook.</summary>
internal static class AreaClock
{
    private sealed class ClockState
    {
        public ulong Epoch = 1;
    }

    private static readonly ClockState _state = new();

    /// <summary>Current area epoch (always non-zero).</summary>
    internal static ulong Epoch => _state.Epoch;

    /// <summary>Advance to a fresh area epoch, invalidating every <see cref="AreaSlot{T}"/> in O(1).</summary>
    internal static void Advance() => _state.Epoch++;
}

/// <summary>Epoch-guarded container for per-area value-type state. On the first access after
/// <see cref="AreaClock.Advance"/>, <see cref="Current"/> zeroes the payload to <c>default</c> before returning it,
/// making forgotten reset callbacks and forgotten field clears structurally impossible.</summary>
internal sealed class AreaSlot<T> where T : struct
{
    private ulong _epoch;
    private T _value;

    /// <summary>True when this slot has already been touched in the current area epoch.</summary>
    public bool IsCurrent => _epoch == AreaClock.Epoch;

    /// <summary>Mutable reference to the current area's state, automatically zeroed on any new area epoch.</summary>
    public ref T Current
    {
        get
        {
            ulong now = AreaClock.Epoch;
            if (_epoch != now)
            {
                _epoch = now;
                _value = default;
            }
            return ref _value;
        }
    }

    /// <summary>Explicitly clear this slot (for mid-area cuts, device teardown, or self-checks) without advancing
    /// the global area epoch.</summary>
    public void Reset()
    {
        _epoch = 0;
        _value = default;
    }
}

/// <summary>Off-device self-check for <see cref="AreaClock"/> and <see cref="AreaSlot{T}"/>.</summary>
internal static class AreaSlotSelfCheck
{
    [AreaState]
    private struct ProbeArea
    {
        public bool Ready;
        public int Count;
    }

    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void Run(ExtenderLog log)
    {
        var check = new Checker(log, "AreaSlot.SelfCheck");
        var slot = new AreaSlot<ProbeArea>();
        ulong e0 = AreaClock.Epoch;

        check.Expect(e0 > 0 && !slot.IsCurrent, "fresh AreaSlot starts uninitialized ahead of first access");
        ref ProbeArea a0 = ref slot.Current;
        check.Expect(!a0.Ready && a0.Count == 0 && slot.IsCurrent, "first access yields zeroed default in current epoch");
        a0.Ready = true;
        a0.Count = 7;

        ref ProbeArea a1 = ref slot.Current;
        check.Expect(a1.Ready && a1.Count == 7, "subsequent accesses in the same epoch keep mutated state");

        slot.Reset();
        check.Expect(!slot.IsCurrent && !slot.Current.Ready && slot.Current.Count == 0 && AreaClock.Epoch == e0,
            "Reset clears one slot without advancing the global AreaClock");

        slot.Current.Ready = true;
        slot.Current.Count = 42;
        AreaClock.Advance();
        check.Expect(AreaClock.Epoch == e0 + 1 && !slot.IsCurrent,
            "AreaClock.Advance invalidates live AreaSlots in O(1)");
        ref ProbeArea a2 = ref slot.Current;
        check.Expect(!a2.Ready && a2.Count == 0 && slot.IsCurrent,
            "first access in new epoch returns fresh zeroed state with zero leaked fields");

        log.Info(check.Ok ? "AreaSlot.SelfCheck: passed" : "AreaSlot.SelfCheck: FAILED");
    }
}
