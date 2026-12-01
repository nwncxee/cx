using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Where in the frame present a participant runs. The host walks the phases in this order, with the
/// window roll-call and the present itself between them (see <c>CX.Ui.UiHostService.OnSwap</c>).</summary>
public enum FramePhase
{
    /// <summary>Before the session gate is recomputed: the frame's mode latch and its edge work.</summary>
    Start,
    /// <summary>After the window roll-call, before the present.</summary>
    PrePresent,
    /// <summary>After the present: end-of-frame lifecycle ticks.</summary>
    PostPresent,
}

/// <summary>
/// The 3-phase frame roll-call backed by the verified Rust host frame planner, flattening managed
/// delegates at <see cref="Seal"/> so native and managed participants run with zero per-frame allocation.
/// </summary>
public sealed unsafe class FrameRegistry
{
    /// <summary>The live registry the frame host walks. Services register onto this one.</summary>
    public static readonly FrameRegistry Global = new();

    private nint _rust = RustHost.FrameCreate();
    internal nint RustHandle => _rust;
    private readonly List<Action> _managed = new();
    private Action[] _managedArr = Array.Empty<Action>();

    [ThreadStatic]
    private static Action[]? _activeCallbacks;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void DispatchManaged(nuint slot) => _activeCallbacks![(int)slot]();

    ~FrameRegistry()
    {
        if (_rust != 0)
        {
            RustHost.FrameDestroy(_rust);
            _rust = 0;
        }
    }

    /// <summary>True once <see cref="Seal"/> has run and the walk is live.</summary>
    public bool Sealed => _rust != 0 && RustHost.FrameIsSealed(_rust);

    /// <summary>Join the frame. <paramref name="priority"/> orders the phase, low first; ties keep registration
    /// order. Returns false (and logs) if already sealed.</summary>
    public bool Register(FramePhase phase, int priority, Action run, string name, ExtenderLog? log = null)
    {
        if (Sealed)
        {
            log?.Info($"FrameRegistry: '{name}' registered after Seal -- refused (the frame is already live)");
            return false;
        }
        nuint slot = (nuint)_managed.Count;
        if (!RustHost.FrameRegisterManaged(_rust, (nuint)phase, priority, slot, name))
            return false;
        _managed.Add(run);
        return true;
    }

    /// <summary>Register a native unmanaged participant onto the frame scheduler.</summary>
    internal bool RegisterNative(FramePhase phase, int priority, nint fnPtr, nuint ctx, string name, ExtenderLog? log = null)
    {
        if (Sealed)
        {
            log?.Info($"FrameRegistry: '{name}' registered after Seal -- refused (the frame is already live)");
            return false;
        }
        return RustHost.FrameRegisterNative(_rust, (nuint)phase, priority, fnPtr, ctx, name);
    }

    /// <summary>Flatten registrations to immutable sealed buffers so subsequent walks allocate nothing.</summary>
    public void Seal()
    {
        if (Sealed) return;
        _managedArr = _managed.ToArray();
        RustHost.FrameSeal(_rust);
    }

    /// <summary>Run a phase with zero per-frame allocation across native and managed entries.</summary>
    public void Run(FramePhase phase)
    {
        if (_rust == 0) return;
        Action[]? prev = _activeCallbacks;
        _activeCallbacks = _managedArr;
        try
        {
            RustHost.FrameRun(_rust, (nuint)phase, (nint)(delegate* unmanaged[Cdecl]<nuint, void>)&DispatchManaged);
        }
        finally
        {
            _activeCallbacks = prev;
        }
    }

    /// <summary>The registered participants of a phase, in walk order. For diagnostics and <see cref="SelfCheck"/>.</summary>
    public IReadOnlyList<string> Names(FramePhase phase)
        => _rust == 0 ? Array.Empty<string>() : RustHost.FrameOrderedNames(_rust, (nuint)phase);

    /// <summary>Walk order under priority and ties, the post-seal refusal, and zero-alloc sealed walk.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        var r = new FrameRegistry();
        var order = new List<string>();
        r.Register(FramePhase.PostPresent, 20, () => order.Add("c"), "c");
        r.Register(FramePhase.PostPresent, 0, () => order.Add("a"), "a");
        r.Register(FramePhase.PostPresent, 10, () => order.Add("b"), "b");
        r.Register(FramePhase.PostPresent, 10, () => order.Add("b2"), "b2");
        r.Register(FramePhase.Start, 0, () => order.Add("start"), "start");
        r.Register(FramePhase.PrePresent, 0, () => order.Add("pre"), "pre");

        check.Expect(!r.Sealed, "a fresh registry is not sealed");
        check.Expect(string.Join(",", r.Names(FramePhase.PostPresent)) == "a,b,b2,c", "priority orders the phase, ties keep registration order");

        r.Seal();
        check.Expect(r.Sealed, "Seal latches");
        r.Run(FramePhase.Start); r.Run(FramePhase.PrePresent); r.Run(FramePhase.PostPresent);
        check.Expect(string.Join(",", order) == "start,pre,a,b,b2,c", "the walk runs each phase in order");

        check.Expect(!r.Register(FramePhase.Start, 0, () => { }, "late"), "a post-Seal registration is refused");
        order.Clear();
        r.Run(FramePhase.Start);
        check.Expect(string.Join(",", order) == "start", "and the refused participant never runs");

        var empty = new FrameRegistry();
        empty.Run(FramePhase.Start);

        var quiet = new FrameRegistry();
        for (int i = 0; i < 4; i++) quiet.Register(FramePhase.PrePresent, i, Nop, "nop");
        quiet.Seal();
        quiet.Run(FramePhase.PrePresent);
        long before = GC.GetAllocatedBytesForCurrentThread();
        for (int i = 0; i < 100; i++) quiet.Run(FramePhase.PrePresent);
        long delta = GC.GetAllocatedBytesForCurrentThread() - before;
        check.Expect(delta == 0, $"the sealed walk allocates nothing (100 walks allocated {delta} bytes)");

        log.Info(check.Ok ? "FrameRegistry.SelfCheck: passed" : "FrameRegistry.SelfCheck: FAILED");
    }

    private static void Nop() { }
}
