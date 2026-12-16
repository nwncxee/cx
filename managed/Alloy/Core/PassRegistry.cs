using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// One Alloy pass's lifecycle, as the seven slots every pass was hand-writing. A null slot means the pass
/// genuinely does not have that concern, which is visible here rather than a gap nobody notices. Delegates
/// rather than an interface with instances: the passes are static classes holding static GL state, and their
/// frame entry points are called from <c>[UnmanagedCallersOnly]</c> handlers, which cannot capture a receiver.
/// </summary>
public sealed class PassLifecycle
{
    /// <summary>The pass, as it names itself in the log. Also the lookup key for <see cref="PassRegistry.Find"/>.</summary>
    public required string Name { get; init; }

    /// <summary>Take the log and read the boot knobs. Runs once, at Initialize, before any check.</summary>
    public Action<ExtenderLog>? Attach { get; init; }

    /// <summary>Install this pass's own engine hooks. Separate from <see cref="Attach"/> because it runs
    /// LATER, after the Alloy pass has resolved its engine symbols: a pass that hooks the engine on a client
    /// where the Alloy renderer cannot arm at all would be suppressing draws nothing replaces.</summary>
    public Action<ExtenderLog, HookService>? Install { get; init; }

    /// <summary>Off-device assertions over the pass's own contracts. Advisory by convention: a pass whose
    /// check must GATE arming asserts it itself and returns before registering.</summary>
    public Action<ExtenderLog>? SelfCheck { get; init; }

    /// <summary>Context loss or disarm: drop every device name. A name means nothing once the device is gone,
    /// so this forgets rather than deletes.</summary>
    public Action? ContextLost { get; init; }

    /// <summary>The world went away underneath the pass -- part table wiped, module unloaded, area changed.
    /// Every registered pass MUST declare how it handles this edge: a reset delegate, <see cref="AreaScoped"/>
    /// when all per-area state lives in <see cref="AreaSlot{T}"/>, or <see cref="NoRevoke"/> with a reason for
    /// content-keyed / stateless registrations. Making this <c>required</c> turns silent omission into a build error.</summary>
    public required Action Revoke { get; init; }

    /// <summary>Shared zero-alloc sentinel for registrations that need no manual revoke callback.</summary>
    internal static readonly Action NoOp = static () => { };

    /// <summary>All per-area state for this pass lives in <see cref="AreaSlot{T}"/>, so advancing
    /// <see cref="AreaClock"/> resets it automatically.</summary>
    internal static Action AreaScoped => NoOp;

    /// <summary>Explicit opt-out for content-keyed or stateless registrations that capture nothing from the area.</summary>
    internal static Action NoRevoke(string reason)
    {
        _ = reason;
        return NoOp;
    }

    /// <summary>One clause of the period report, given the frame count of the period.</summary>
    public Func<int, string>? Stats { get; init; }
}

/// <summary>
/// The Alloy passes' roll-call. Registration order is <see cref="FrameGraph"/>'s, declared once in
/// <see cref="RenderPasses"/>; same shape and zero-alloc rule as <see cref="FrameRegistry"/> -- registration
/// builds a list, <see cref="Seal"/> flattens it to an array at init, and every walk is a plain indexed loop.
/// None of the walks is per-frame; the array is what keeps <see cref="Forget"/> honest when a pass is added.
/// </summary>
internal sealed class PassRegistry
{
    /// <summary>The live registry. Passes register onto this one.</summary>
    internal static readonly PassRegistry Global = new();

    private readonly List<PassLifecycle> _pending = new();
    private PassLifecycle[] _sealed = Array.Empty<PassLifecycle>();
    private bool _isSealed;

    internal bool Sealed => _isSealed;
    internal int Count => _isSealed ? _sealed.Length : _pending.Count;

    /// <summary>Join the roll-call. Refused (and logged) once sealed: a late join would be silently absent
    /// from the context-loss walk, which is exactly the class of bug this registry exists to end.</summary>
    internal bool Register(PassLifecycle pass, ExtenderLog? log = null)
    {
        if (!RustHost.P19TailsPassRegistryCanRegister(_isSealed, _pending.Count, 256))
        {
            log?.Info(_isSealed
                ? $"PassRegistry: '{pass.Name}' registered after Seal -- refused"
                : $"PassRegistry: '{pass.Name}' refused -- registry full ({_pending.Count})");
            return false;
        }
        _pending.Add(pass);
        return true;
    }

    /// <summary>Flatten to the array the walks use. Once, at init.</summary>
    internal void Seal()
    {
        _sealed = _pending.ToArray();
        _isSealed = true;
    }

    internal void Attach(ExtenderLog log)
    { for (int i = 0; i < _sealed.Length; i++) _sealed[i].Attach?.Invoke(log); }

    internal void Install(ExtenderLog log, HookService hooks)
    { for (int i = 0; i < _sealed.Length; i++) _sealed[i].Install?.Invoke(log, hooks); }

    /// <summary>Run every registered pass's own check. Named apart from <see cref="SelfCheck"/> below,
    /// which is the REGISTRY's check rather than the passes'.</summary>
    internal void RunSelfChecks(ExtenderLog log)
    {
        if (!SelfCheckGuard.Enabled) return;
        for (int i = 0; i < _sealed.Length; i++)
            if (_sealed[i].SelfCheck is { } check) SelfCheckGuard.Isolate($"PassRegistry.{_sealed[i].Name}", log, () => check(log));
    }

    /// <summary>Every registered pass drops its device names. The whole reason the registry exists: a pass
    /// that forgets to stand down on context loss keeps stale ids and draws through them.</summary>
    internal void ContextLost()
    { for (int i = 0; i < _sealed.Length; i++) _sealed[i].ContextLost?.Invoke(); }

    /// <summary>...and the world edge. Advances <see cref="AreaClock"/> so every <see cref="AreaSlot{T}"/> resets
    /// automatically, then runs any explicit <see cref="PassLifecycle.Revoke"/> callbacks.</summary>
    internal void Revoke()
    {
        if (ReferenceEquals(this, Global)) AreaClock.Advance();
        for (int i = 0; i < _sealed.Length; i++)
            if (!ReferenceEquals(_sealed[i].Revoke, PassLifecycle.NoOp))
                _sealed[i].Revoke.Invoke();
    }

    /// <summary>The period report's pass clauses, comma-joined. Cold -- once per report -- so the string
    /// building here is deliberate and never on a frame.</summary>
    internal string Stats(int frames)
    {
        System.Text.StringBuilder? sb = null;
        string first = "";
        for (int i = 0; i < _sealed.Length; i++)
        {
            string? s = _sealed[i].Stats?.Invoke(frames);
            if (string.IsNullOrEmpty(s)) continue;
            if (sb != null) { sb.Append(", ").Append(s); }
            else if (first.Length == 0) { first = s; }
            else { sb = new System.Text.StringBuilder(first).Append(", ").Append(s); }
        }
        return sb != null ? sb.ToString() : first;
    }

    /// <summary>The pass registered under <paramref name="name"/>, or null.</summary>
    internal PassLifecycle? Find(string name)
    {
        var a = _isSealed ? _sealed : (IReadOnlyList<PassLifecycle>)_pending;
        for (int i = 0; i < a.Count; i++)
            if (string.Equals(a[i].Name, name, StringComparison.OrdinalIgnoreCase)) return a[i];
        return null;
    }

    /// <summary>The registry's own contract: the walks skip null slots, refuse late joins, and reach every
    /// registered pass -- the last being the acceptance criterion the ticket states and nothing on-device
    /// can prove.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        var r = new PassRegistry();
        int forgot = 0;
        int revoked = 0;
        r.Register(new PassLifecycle { Name = "alpha", ContextLost = () => forgot++, Revoke = () => revoked++,
                                       Stats = f => $"alpha {f}" });
        r.Register(new PassLifecycle { Name = "beta", Revoke = PassLifecycle.NoRevoke("self-check no-op") });
        r.Register(new PassLifecycle { Name = "gamma", ContextLost = () => forgot++, Revoke = PassLifecycle.AreaScoped, Stats = _ => "" });

        check.Expect(!r.Sealed && r.Count == 3, "registration counts before seal");
        check.Expect(r.Find("BETA") != null, "lookup is case-insensitive");
        check.Expect(r.Find("delta") == null, "an unregistered name finds nothing");

        r.Seal();
        ulong epochBefore = AreaClock.Epoch;
        r.ContextLost();
        check.Expect(forgot == 2, $"context loss reaches every pass that has one (saw {forgot})");
        r.Revoke();
        check.Expect(revoked == 1 && AreaClock.Epoch == epochBefore,
            $"the world edge is a SEPARATE walk, skips NoOp sentinels, and a local registry does not bump global AreaClock (saw {revoked})");
        check.Expect(r.Stats(7) == "alpha 7", "stats joins the non-empty clauses only");
        r.Attach(log); r.RunSelfChecks(log);   // all-null optional slots: a no-op, not a null deref

        check.Expect(!r.Register(new PassLifecycle { Name = "late", Revoke = PassLifecycle.NoRevoke("late") }), "a post-Seal registration is refused");
        check.Expect(r.Find("late") == null, "and the refused pass is not in the walk");

        log.Info(check.Ok ? $"PassRegistry.SelfCheck: passed" : "PassRegistry.SelfCheck: FAILED");
    }
}
