using System;
using CX.Framework;

namespace CX.Services.Inventory;

/// <summary>Snapshot of the engine fields that <c>CPanelInventory::SetCharacterData</c> reads to format
/// the AC and max-weight labels.</summary>
internal readonly record struct InventoryLabelKey(
    uint CreatureId,
    bool HasStats,
    short ArmorClass,
    byte Strength,
    bool Expertise,
    bool ImprovedExpertise);

/// <summary>Tracks whether the cached AC and max-weight labels are stale relative to the creature's live
/// stats and combat modes or an explicit refresh request.</summary>
internal sealed class InventoryLabelState
{
    private RustInvLabelState _s = new() { Stale = 1 };

    /// <summary>True when the cached labels need re-reading from <c>SetCharacterData</c>.</summary>
    public bool Stale => _s.Stale != 0;

    private static RustInvLabelKey ToRust(in InventoryLabelKey key) => new()
    {
        CreatureId = key.CreatureId,
        HasStats = key.HasStats ? (byte)1 : (byte)0,
        Strength = key.Strength,
        ArmorClass = key.ArmorClass,
        Expertise = key.Expertise ? (byte)1 : (byte)0,
        ImprovedExpertise = key.ImprovedExpertise ? (byte)1 : (byte)0,
    };

    /// <summary>Observe the current label inputs. Returns true when an input changed since the last observation
    /// or sync; leaves <see cref="Stale"/> intact when unchanged so an explicit <see cref="Invalidate"/> is kept.</summary>
    public bool Observe(in InventoryLabelKey key)
    {
        RustInvLabelKey rk = ToRust(in key);
        return RustHost.InvLabelObserve(ref _s, in rk);
    }

    /// <summary>Mark the cached labels stale (e.g. on an explicit refresh or forced update).</summary>
    public void Invalidate() => RustHost.InvLabelInvalidate(ref _s);

    /// <summary>Record that the labels were just read for <paramref name="key"/>.</summary>
    public void Synced(in InventoryLabelKey key)
    {
        RustInvLabelKey rk = ToRust(in key);
        RustHost.InvLabelSynced(ref _s, in rk);
    }

    /// <summary>Forget the last observed inputs (e.g. on module unload or relog).</summary>
    public void Reset() => RustHost.InvLabelReset(ref _s);

    /// <summary>Off-device: verify AC, combat mode, Strength, creature, refresh invalidation, reset, and
    /// zero-allocation observation against hand-written <see cref="InventoryLabelKey"/> fixtures.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "InventoryLabelState.SelfCheck");
        var state = new InventoryLabelState();
        var baseKey = new InventoryLabelKey(CreatureId: 0x100u, HasStats: true, ArmorClass: 18, Strength: 14, Expertise: false, ImprovedExpertise: false);

        check.Expect(state.Stale, "starts stale before first sync");
        state.Synced(in baseKey);
        check.Expect(!state.Stale && !state.Observe(in baseKey) && !state.Stale,
                     "after Synced, re-observing the same key returns false and stays clean");

        var acUp = baseKey with { ArmorClass = 22 };
        check.Expect(state.Observe(in acUp) && state.Stale, "AC increase marks labels stale");
        state.Synced(in acUp);
        var acDown = acUp with { ArmorClass = 16 };
        check.Expect(state.Observe(in acDown) && state.Stale, "AC decrease marks labels stale");
        state.Synced(in baseKey);

        var expOn = baseKey with { Expertise = true };
        bool expChanged = state.Observe(in expOn) && state.Stale;
        state.Synced(in expOn);
        var impOn = expOn with { Expertise = false, ImprovedExpertise = true };
        bool impChanged = state.Observe(in impOn) && state.Stale;
        state.Synced(in impOn);
        bool modeOff = state.Observe(in baseKey) && state.Stale;
        state.Synced(in baseKey);
        check.Expect(expChanged && impChanged && modeOff,
                     $"Expertise/Improved Expertise changes mark labels stale with unchanged base AC ({expChanged}, {impChanged}, {modeOff})");

        var strUp = baseKey with { Strength = 18 };
        check.Expect(state.Observe(in strUp) && state.Stale, "Strength change marks labels stale with unchanged AC");
        state.Synced(in baseKey);

        var otherCreature = baseKey with { CreatureId = 0x200u };
        bool creChanged = state.Observe(in otherCreature) && state.Stale;
        state.Synced(in otherCreature);
        var noStats = otherCreature with { HasStats = false };
        state.Synced(in noStats);
        bool statsAppeared = state.Observe(in otherCreature) && state.Stale;
        state.Synced(in baseKey);
        check.Expect(creChanged && statsAppeared, $"creature change and stats appearing mark labels stale ({creChanged}, {statsAppeared})");

        state.Invalidate();
        bool unchangedWhileInvalidated = !state.Observe(in baseKey) && state.Stale;
        state.Synced(in baseKey);
        check.Expect(unchangedWhileInvalidated && !state.Stale,
                     $"Invalidate stays stale across unchanged Observe until Synced ({unchangedWhileInvalidated}, {!state.Stale})");

        state.Reset();
        check.Expect(state.Stale && state.Observe(in baseKey) && state.Stale, "Reset marks stale and re-observes base key as changed");
        state.Synced(in baseKey);

        state.Observe(in baseKey);
        long before = GC.GetAllocatedBytesForCurrentThread();
        for (int i = 0; i < 100; i++) state.Observe(in baseKey);
        long alloc = GC.GetAllocatedBytesForCurrentThread() - before;
        check.Expect(alloc == 0, $"100 unchanged Observe calls allocate nothing ({alloc} B)");

        log.Info(check.Ok ? "InventoryLabelState.SelfCheck: passed" : "InventoryLabelState.SelfCheck: FAILED");
    }
}
