using System;
using System.Diagnostics;
using CX.Framework;

namespace CX.Ui;

/// <summary>
/// Fullscreen animated radial reveal when the player switches <c>ui.look</c> or <c>ui.palette</c>: state transitions,
/// suppression, deferral, progress easing, feather clamping and radius bounds live in
/// <c>cx_core::ui_host_core::ThemeTransitionState</c>. Zero steady-state cost when idle; hot path is allocation-free.
/// </summary>
internal static class ThemeTransition
{
    /// <summary>Duration of one radial reveal sweep, in seconds.</summary>
    internal const float DurationSec = 0.45f;

    /// <summary>Peak opacity of the accent-tinted frontier sheen along the expanding wave edge.</summary>
    private const float PeakGlow = 0.38f;

    /// <summary>One reveal frame's parameters, ready to push to Vulkan or OpenGL.</summary>
    internal readonly record struct Frame(
        float OriginX, float OriginY, float Radius, float Feather,
        float AccentR, float AccentG, float AccentB, float GlowAlpha);

    private sealed class TransitionState
    {
        public RustThemeTransitionState Rust;
        public Action? OnCommit;
        public Func<long> Clock = Stopwatch.GetTimestamp;
    }

    private static TransitionState _s = new();

    /// <summary>Swap the timestamp source for deterministic self-checks.</summary>
    internal static Func<long> Clock
    {
        get => _s.Clock;
        set => _s.Clock = value ?? Stopwatch.GetTimestamp;
    }

    /// <summary>True once a live renderer has presented a frame (remains false in headless/stub self-checks).</summary>
    internal static bool IsLive => _s.Rust.Live != 0;

    /// <summary>True when a theme change is waiting for the renderer to snapshot the current screen before committing.</summary>
    internal static bool NeedsCapture => _s.Rust.PendingCapture != 0;

    /// <summary>True while a reveal wave is animating across the screen.</summary>
    internal static bool IsRevealing => _s.Rust.Revealing != 0;

    /// <summary>Record that a real renderer is presenting frames on screen.</summary>
    internal static void MarkLive() => _s.Rust.Live = 1;

    /// <summary>Record the latest pointer coordinates (top-left pixel space) so click-triggered switches radiate from the cursor.</summary>
    internal static void NotePointer(int x, int y)
    {
        TransitionState s = _s;
        RustHost.UiHostThemeNotePointer(ref s.Rust, x, y, s.Clock());
    }

    /// <summary>Suppress transitions across a continuous edit (e.g. scrubbing a custom colour channel slider).</summary>
    internal static void BeginSuppress() => RustHost.UiHostThemeBeginSuppress(ref _s.Rust);

    /// <summary>End a <see cref="BeginSuppress"/> scope.</summary>
    internal static void EndSuppress() => RustHost.UiHostThemeEndSuppress(ref _s.Rust);

    /// <summary>Whether <see cref="Theme.Apply"/> should defer committing <paramref name="visualChanged"/> by one frame
    /// so the renderer can snapshot the screen first.</summary>
    internal static bool ShouldDefer(bool visualChanged, bool serverHeld = false)
        => RustHost.UiHostThemeShouldDefer(ref _s.Rust, visualChanged, serverHeld, UiKnobs.Transition.V);

    /// <summary>Arm a one-frame-deferred screen capture and commit callback, coalescing rapid bursts into one sweep.</summary>
    internal static void Arm(uint accentRgba, Action onCommit)
    {
        TransitionState s = _s;
        s.OnCommit = onCommit;
        RustHost.UiHostThemeArm(ref s.Rust, accentRgba, s.Clock(), Stopwatch.Frequency);
    }

    /// <summary>Called by the renderer immediately after copying the pre-change screen into its snapshot image:
    /// commits the pending theme and starts the reveal sweep.</summary>
    internal static void CompleteCapture(int w, int h)
    {
        TransitionState s = _s;
        if (!RustHost.UiHostThemeCompleteCapture(ref s.Rust, w, h, s.Clock())) return;
        Action? commit = s.OnCommit;
        s.OnCommit = null;
        commit?.Invoke();
    }

    /// <summary>Sample the active reveal wave for a viewport of <paramref name="w"/> x <paramref name="h"/>.
    /// Returns false when idle, finished, or invalidated by a resize. Hot, zero-alloc.</summary>
    internal static bool TrySample(int w, int h, out Frame frame)
    {
        TransitionState s = _s;
        if (!RustHost.UiHostThemeTrySample(ref s.Rust, w, h, s.Clock(), Stopwatch.Frequency, out RustThemeTransitionFrame rf))
        {
            frame = default;
            return false;
        }
        frame = new Frame(rf.OriginX, rf.OriginY, rf.Radius, rf.Feather, rf.AccentR, rf.AccentG, rf.AccentB, rf.GlowAlpha);
        return true;
    }

    /// <summary>Cancel any active reveal and commit any pending theme immediately.</summary>
    internal static void Cancel()
    {
        TransitionState s = _s;
        if (!RustHost.UiHostThemeCancel(ref s.Rust)) return;
        Action? commit = s.OnCommit;
        s.OnCommit = null;
        commit?.Invoke();
    }

    /// <summary>Reset live/renderer state (context loss or self-check cleanup).</summary>
    internal static void Reset()
    {
        Cancel();
        _s = new TransitionState();
    }

    /// <summary>Off-device state-machine check. Oracles: hand-worked cubic ease-out bounds, corner-distance math,
    /// coalescing of rapid updates, suppression during slider drags, and viewport-resize cancellation.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ThemeTransition.SelfCheck");
        TransitionState saved = _s;
        try
        {
            _s = new TransitionState();
            long now = 10 * Stopwatch.Frequency;
            Clock = () => now;

            check.Expect(!ShouldDefer(true), "headless/pre-live apply never defers");
            MarkLive();

            bool savedKnob = UiKnobs.Transition.V;
            try
            {
                UiKnobs.Transition.V = false;
                check.Expect(!ShouldDefer(true), "transition knob off never defers");
                UiKnobs.Transition.V = true;
                check.Expect(ShouldDefer(true) && !ShouldDefer(false), "live + knob on defers only on visual change");

                BeginSuppress();
                check.Expect(!ShouldDefer(true), "suppressed edit (slider drag) does not defer");
                EndSuppress();
                check.Expect(ShouldDefer(true), "ending suppression restores deferral");
                check.Expect(!ShouldDefer(true, serverHeld: true), "a change under a server hold does not defer");
                check.Expect(!ShouldDefer(true), "the apply releasing a server hold does not defer");
                check.Expect(ShouldDefer(true), "the player's next own switch defers again");

                // Pointer-originated switch: radiates from cursor within PointerFreshSec.
                NotePointer(100, 200);
                now += Stopwatch.Frequency / 10; // +0.1s
                int commits = 0;
                Arm(0x4a78b4ffu, () => commits++);
                // Second rapid Arm before capture coalesces into one commit.
                Arm(0xff8040ffu, () => commits += 10);
                check.Expect(NeedsCapture && commits == 0, "armed transition waits for capture before committing");

                CompleteCapture(1000, 500);
                check.Expect(!NeedsCapture && IsRevealing && commits == 10, "CompleteCapture commits once and starts reveal");

                check.Expect(TrySample(1000, 500, out Frame f0), "u=0 samples cleanly");
                check.Expect(f0.OriginX == 100f && f0.OriginY == 200f, "fresh pointer becomes reveal origin");
                check.Expect(MathF.Abs(f0.Radius + f0.Feather) < 1e-3f && f0.GlowAlpha == 0f, "u=0 starts fully covered at -feather with 0 glow");
                check.Expect(MathF.Abs(f0.AccentR - 1f) < 1e-3f && MathF.Abs(f0.AccentG - 128f / 255f) < 1e-3f, "coalesced accent colour wins");

                // Midpoint u = 0.5 -> ease = 1 - 0.5^3 = 0.875.
                now += (long)(Stopwatch.Frequency * (DurationSec * 0.5f));
                check.Expect(TrySample(1000, 500, out Frame fMid), "u=0.5 samples cleanly");
                float wantMaxR = MathF.Sqrt(900f * 900f + 300f * 300f);
                float wantR = -fMid.Feather + 0.875f * (wantMaxR + 2f * fMid.Feather);
                check.Expect(MathF.Abs(fMid.Radius - wantR) < 0.5f && MathF.Abs(fMid.GlowAlpha - PeakGlow) < 1e-3f,
                             "u=0.5 follows cubic ease-out and full frontier glow");

                // Viewport resize cancels cleanly.
                check.Expect(!TrySample(800, 500, out _) && !IsRevealing, "viewport resize cancels active reveal");

                // Stale pointer falls back to screen centre.
                now += Stopwatch.Frequency * 2;
                Arm(0x335785ffu, () => commits++);
                CompleteCapture(1000, 500);
                check.Expect(TrySample(1000, 500, out Frame fCenter) && fCenter.OriginX == 500f && fCenter.OriginY == 250f,
                             "stale pointer falls back to viewport centre");

                // Past duration finishes cleanly.
                now += (long)(Stopwatch.Frequency * (DurationSec + 0.05f));
                check.Expect(!TrySample(1000, 500, out _) && !IsRevealing, "reveal finishes cleanly past DurationSec");
            }
            finally { UiKnobs.Transition.V = savedKnob; }
        }
        finally { _s = saved; }
        log.Info(check.Ok ? "ThemeTransition.SelfCheck: passed" : "ThemeTransition.SelfCheck: FAILED");
    }
}
