using System;
using System.Diagnostics;
using CX.Framework;

namespace CX.Ui;

/// <summary>
/// Fullscreen animated radial reveal when the player switches <c>ui.look</c> or <c>ui.palette</c>: defers the theme
/// commit by one frame so the active renderer (Vulkan <c>GuiPassVk</c> or vanilla GL <c>TextRig</c>) snapshots the
/// pre-change screen, commits the new theme, and sweeps an expanding circle with a soft accent-tinted frontier across
/// the viewport. Zero steady-state cost when idle; hot path is allocation-free.
/// </summary>
internal static class ThemeTransition
{
    /// <summary>Duration of one radial reveal sweep, in seconds.</summary>
    internal const float DurationSec = 0.45f;

    /// <summary>Pointer age within which a theme change radiates from the click/cursor instead of screen centre.</summary>
    private const float PointerFreshSec = 0.35f;

    /// <summary>Peak opacity of the accent-tinted frontier sheen along the expanding wave edge.</summary>
    private const float PeakGlow = 0.38f;

    private const float MinFeatherPx = 24f, MaxFeatherPx = 64f, FeatherFrac = 0.045f;

    /// <summary>One reveal frame's parameters, ready to push to Vulkan or OpenGL.</summary>
    internal readonly record struct Frame(
        float OriginX, float OriginY, float Radius, float Feather,
        float AccentR, float AccentG, float AccentB, float GlowAlpha);

    private sealed class TransitionState
    {
        public bool Live;
        public bool PendingCapture;
        public bool Revealing;
        public int SuppressDepth;
        public bool ServerHeld;
        public Action? OnCommit;
        public long StartTicks;
        public int SnapW, SnapH;
        public float OriginX, OriginY;
        public bool OriginFromPointer;
        public float AccentR, AccentG, AccentB;
        public float PointerX, PointerY;
        public long PointerTicks;
        public bool HasPointer;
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
    internal static bool IsLive => _s.Live;

    /// <summary>True when a theme change is waiting for the renderer to snapshot the current screen before committing.</summary>
    internal static bool NeedsCapture => _s.PendingCapture;

    /// <summary>True while a reveal wave is animating across the screen.</summary>
    internal static bool IsRevealing => _s.Revealing;

    /// <summary>Record that a real renderer is presenting frames on screen.</summary>
    internal static void MarkLive() => _s.Live = true;

    /// <summary>Record the latest pointer coordinates (top-left pixel space) so click-triggered switches radiate from the cursor.</summary>
    internal static void NotePointer(int x, int y)
    {
        TransitionState s = _s;
        s.PointerX = x;
        s.PointerY = y;
        s.PointerTicks = s.Clock();
        s.HasPointer = true;
    }

    /// <summary>Suppress transitions across a continuous edit (e.g. scrubbing a custom colour channel slider).</summary>
    internal static void BeginSuppress() => _s.SuppressDepth++;

    /// <summary>End a <see cref="BeginSuppress"/> scope.</summary>
    internal static void EndSuppress()
    {
        if (_s.SuppressDepth > 0) _s.SuppressDepth--;
    }

    /// <summary>Whether <see cref="Theme.Apply"/> should defer committing <paramref name="visualChanged"/> by one frame
    /// so the renderer can snapshot the screen first. Never while a server holds a theme knob
    /// (<paramref name="serverHeld"/>) nor on the apply that follows one, which is the hold's release: the sweep is
    /// for the player's own switch, and a server changing its hold must not lay a stale frame over the screen.</summary>
    internal static bool ShouldDefer(bool visualChanged, bool serverHeld = false)
    {
        TransitionState s = _s;
        bool policy = serverHeld || s.ServerHeld;
        s.ServerHeld = serverHeld;
        return visualChanged && !policy && s.Live && s.SuppressDepth == 0 && UiKnobs.Transition.V;
    }

    /// <summary>Arm a one-frame-deferred screen capture and commit callback, coalescing rapid bursts (e.g. pasting a
    /// custom palette) into one sweep.</summary>
    internal static void Arm(uint accentRgba, Action onCommit)
    {
        TransitionState s = _s;
        s.AccentR = ((accentRgba >> 24) & 0xFFu) / 255f;
        s.AccentG = ((accentRgba >> 16) & 0xFFu) / 255f;
        s.AccentB = ((accentRgba >> 8) & 0xFFu) / 255f;
        s.OnCommit = onCommit;
        long now = s.Clock();
        float ptrAge = s.HasPointer ? (now - s.PointerTicks) / (float)Stopwatch.Frequency : float.MaxValue;
        s.OriginFromPointer = s.HasPointer && ptrAge >= 0f && ptrAge <= PointerFreshSec;
        if (s.OriginFromPointer)
        {
            s.OriginX = s.PointerX;
            s.OriginY = s.PointerY;
        }
        s.PendingCapture = true;
    }

    /// <summary>Called by the renderer immediately after copying the pre-change screen into its snapshot image:
    /// commits the pending theme and starts the reveal sweep.</summary>
    internal static void CompleteCapture(int w, int h)
    {
        TransitionState s = _s;
        if (!s.PendingCapture) return;
        s.PendingCapture = false;
        Action? commit = s.OnCommit;
        s.OnCommit = null;
        commit?.Invoke();
        if (w <= 0 || h <= 0) { s.Revealing = false; return; }
        s.SnapW = w;
        s.SnapH = h;
        if (!s.OriginFromPointer)
        {
            s.OriginX = w * 0.5f;
            s.OriginY = h * 0.5f;
        }
        else
        {
            s.OriginX = Math.Clamp(s.OriginX, 0f, w);
            s.OriginY = Math.Clamp(s.OriginY, 0f, h);
        }
        s.StartTicks = s.Clock();
        s.Revealing = true;
    }

    /// <summary>Sample the active reveal wave for a viewport of <paramref name="w"/> x <paramref name="h"/>.
    /// Returns false when idle, finished, or invalidated by a resize. Hot, zero-alloc.</summary>
    internal static bool TrySample(int w, int h, out Frame frame)
    {
        TransitionState s = _s;
        if (!s.Revealing || w <= 0 || h <= 0 || w != s.SnapW || h != s.SnapH)
        {
            if (s.Revealing) s.Revealing = false;
            frame = default;
            return false;
        }
        float elapsed = (s.Clock() - s.StartTicks) / (float)Stopwatch.Frequency;
        if (elapsed >= DurationSec)
        {
            s.Revealing = false;
            frame = default;
            return false;
        }
        float u = elapsed <= 0f ? 0f : elapsed / DurationSec;
        float inv = 1f - u;
        float ease = 1f - inv * inv * inv;
        float feather = Math.Clamp(MathF.Min(w, h) * FeatherFrac, MinFeatherPx, MaxFeatherPx);
        float dx = MathF.Max(s.OriginX, w - s.OriginX);
        float dy = MathF.Max(s.OriginY, h - s.OriginY);
        float maxR = MathF.Sqrt(dx * dx + dy * dy);
        // Start at -feather so the whole screen shows snapImg at u=0; end past maxR + feather so it clears completely.
        float radius = -feather + ease * (maxR + 2f * feather);
        float fadeIn = u < 0.08f ? u / 0.08f : 1f;
        float fadeOut = u > 0.72f ? MathF.Max(0f, (1f - u) / 0.28f) : 1f;
        float glow = PeakGlow * fadeIn * fadeOut;
        frame = new Frame(s.OriginX, s.OriginY, radius, feather, s.AccentR, s.AccentG, s.AccentB, glow);
        return true;
    }

    /// <summary>Cancel any active reveal and commit any pending theme immediately (context loss, resize, slider scrub, or knob turned off).</summary>
    internal static void Cancel()
    {
        TransitionState s = _s;
        s.Revealing = false;
        if (!s.PendingCapture) return;
        s.PendingCapture = false;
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
