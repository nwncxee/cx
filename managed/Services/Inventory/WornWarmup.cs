using CX.Framework;

namespace CX.Services.Inventory;

/// <summary>What <see cref="WornWarmup.Step"/> tells the service to do on the current frame.</summary>
internal enum WarmupAction { None, Start, Finish, Cancel, CancelAndClose }

/// <summary>One-shot silent <c>GuiInventory_Status(1)</c> warm-up after entering a module so the server streams worn
/// slots before the player opens a container (the server skips equipped slots while any container is open). Pure state
/// machine so the self-check can drive every transition without a live server.</summary>
internal sealed class WornWarmup
{
    private enum Phase { Idle, InFlight, Done }

    private Phase _phase;
    private long _startedAt;

    /// <summary>Sequence counters captured when the warm-up request went out.</summary>
    public int EquipSeqAt, BagSeqAt;

    /// <summary>Module unloaded or server transition: warm up again on the next entry.</summary>
    public void Reset() { _phase = Phase.Idle; _startedAt = 0; }

    /// <summary>The player opened the inventory while a warm-up was in flight: yield ownership without sending close.</summary>
    public void Abort() { if (_phase == Phase.InFlight) _phase = Phase.Idle; }

    /// <summary>Advance one frame and return the action to run.</summary>
    public WarmupAction Step(bool canStart, bool inGame, bool invOpen, bool containerOpen, bool wornSent,
                             bool arrived, long now, long timeoutTicks)
    {
        if (wornSent)
        {
            bool wasInFlight = _phase == Phase.InFlight;
            _phase = Phase.Done;
            return wasInFlight && inGame && !invOpen && !containerOpen ? WarmupAction.CancelAndClose : WarmupAction.None;
        }
        if (_phase == Phase.Done) return WarmupAction.None;
        if (_phase == Phase.Idle)
        {
            if (!canStart || !inGame || invOpen || containerOpen) return WarmupAction.None;
            _phase = Phase.InFlight;
            _startedAt = now;
            return WarmupAction.Start;
        }
        if (invOpen || containerOpen || !inGame)
        {
            _phase = Phase.Idle;
            return WarmupAction.Cancel;
        }
        if (!canStart)
        {
            _phase = Phase.Idle;
            return WarmupAction.CancelAndClose;
        }
        if (arrived || now - _startedAt >= timeoutTicks)
        {
            _phase = Phase.Done;
            return WarmupAction.Finish;
        }
        return WarmupAction.None;
    }

    /// <summary>Off-device state transitions. Oracle: the expected <see cref="WarmupAction"/> values written here.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "WornWarmup.SelfCheck");
        const long timeout = 1000;

        // Fresh login -> Start -> arrives -> Finish -> stays Done until Reset
        var w = new WornWarmup();
        check.Expect(w.Step(true, true, false, false, false, false, 100, timeout) == WarmupAction.Start,
            "fresh login in game starts one silent worn-slot request");
        check.Expect(w.Step(true, true, false, false, false, false, 500, timeout) == WarmupAction.None,
            "waiting before arrival or timeout emits nothing");
        check.Expect(w.Step(true, true, false, false, false, true, 600, timeout) == WarmupAction.Finish,
            "arrival finishes the warm-up and closes the silent status");
        check.Expect(w.Step(true, true, false, false, true, false, 700, timeout) == WarmupAction.None,
            "once done it never sends again in the same module");

        // Naked character with empty bag finishes on timeout
        w.Reset();
        check.Expect(w.Step(true, true, false, false, false, false, 100, timeout) == WarmupAction.Start,
            "after Reset (module/server transition) warm-up starts again");
        check.Expect(w.Step(true, true, false, false, false, false, 1100, timeout) == WarmupAction.Finish,
            "quiet timeout finishes warm-up for a character with nothing to stream");

        // Container opens mid-warmup: must NEVER send Status(false) (which would close the container)
        w.Reset();
        check.Expect(w.Step(true, true, false, false, false, false, 100, timeout) == WarmupAction.Start, "starts before chest opens");
        check.Expect(w.Step(false, true, false, true, false, false, 200, timeout) == WarmupAction.Cancel,
            "a container opening mid-warmup cancels without closing status");
        check.Expect(w.Step(true, true, false, false, false, false, 300, timeout) == WarmupAction.Start,
            "after the container closes without worn slots, warm-up tries again");

        // Player opens inventory mid-warmup via Abort: yields cleanly
        w.Abort();
        check.Expect(w.Step(true, true, true, false, false, false, 400, timeout) == WarmupAction.None,
            "Abort yields ownership to an opened inventory without closing");

        // Master toggled off mid-warmup while still in game: cleanly closes the silent status
        w.Reset();
        check.Expect(w.Step(true, true, false, false, false, false, 100, timeout) == WarmupAction.Start, "starts with master on");
        check.Expect(w.Step(false, true, false, false, false, false, 200, timeout) == WarmupAction.CancelAndClose,
            "master turning off mid-warmup closes the silent status");

        log.Info(check.Ok ? "WornWarmup.SelfCheck: passed" : "WornWarmup.SelfCheck: FAILED");
    }
}
