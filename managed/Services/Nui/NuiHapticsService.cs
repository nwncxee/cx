using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Engine;
using CX.Framework;
using CX.Services.NuiItems;
using CX.Ui;

namespace CX.Services.Nui;

/// <summary>
/// Tactile feedback and visual grounding for server NUI windows:
/// (1) classic open/close and button-click sounds (<c>nui.sounds</c>, gated by <c>ui.sounds</c>),
/// (2) exterior-only drop shadows behind framed NUI windows (<c>nui.shadows</c>, skipping borderless HUD overlays), and
/// (3) immediate sunken press wash + release confirmation pulse on clicked NUI widgets (<c>nui.pressfeedback</c>) so clicks
/// feel responsive before the server round-trip lands. Works on both Alloy (Vulkan) and Stock OpenGL, Linux and Windows.
/// </summary>
internal static unsafe class NuiHapticsService
{
    /// <summary>Runs on <c>nk_sdl_render</c> after <see cref="GuiPass"/> (40) and before <see cref="UiHostService"/> (20)
    /// and <see cref="NuiFlush"/> (1), while Nuklear's window list and command queue are still live on both Alloy and Stock GL.</summary>
    private const int NkPriority = 25;

    /// <summary><c>NK_WINDOW_HIDDEN | NK_WINDOW_CLOSED</c>, matching <c>cx_core::nui_hit::WIN_OUT_OF_PLAY</c>.</summary>
    private const uint WinOutOfPlay = 0x4400;   // not-an-offset: nk_window_flags
    /// <summary><c>NK_WINDOW_MINIMIZED</c>: collapsed to its title bar while <c>win.Bounds</c> retains the uncollapsed height.</summary>
    private const uint WinMinimized = 0x10000;  // not-an-offset: nk_window_flags NK_WINDOW_MINIMIZED
    private const int MaxWalk = 256;
    private const int MaxTracked = 64;
    private const int WarmupFrames = 3;
    private const float MinPressDim = 8f, MaxPressW = 420f, MaxPressH = 160f;
    private const float ReleasePulseSec = 0.09f;

    /// <summary>Top of <see cref="UiLayer.BelowNui"/> (well inside <c>LAYER_BIAS / 4</c>), so NUI drop shadows paint over
    /// below-NUI CX windows and right underneath NUI itself.</summary>
    private const int ShadowBelowNuiZ = 0x10_0000;   // not-an-offset: BelowNui z-order constant

    internal struct FramedRect
    {
        public float X, Y, W, H, Alpha;
    }

    private sealed unsafe class HapticsState
    {
        public NkSdlRenderFn* NkSlot;
        public IntPtr* CtxSlot;
        public readonly FramedRect[] Framed = new FramedRect[MaxTracked];
        public int FramedCount;
        public readonly nint[] ShadowWins = new nint[MaxWalk];
        public readonly FramedRect[] ShadowBox = new FramedRect[MaxWalk];
        public readonly bool[] ShadowMin = new bool[MaxWalk];
        public readonly RustNuiShadow[] ShadowAnswers = new RustNuiShadow[MaxWalk];
        public readonly RustNuiLoadingRect[] LoadingRects = new RustNuiLoadingRect[16];
        public int LoadingCount;
        public readonly ulong[] PrevOpen = new ulong[MaxTracked];
        public int PrevOpenCount;
        public readonly ulong[] CurrOpen = new ulong[MaxTracked];
        public int CurrOpenCount;
        public int InGameWarmup;
        public bool Pressed, Inside;
        public float PressX, PressY, PressW, PressH;
        public float PulseX, PulseY, PulseW, PulseH, PulseDurSec;
        public long PulseStart;
        public VertexBatch? ShadowBatch, PressBatch;
        public Window? ShadowWin, PressWin;
        public bool Armed;
        public Func<long> Clock = Stopwatch.GetTimestamp;

        public void ResetTransient()
        {
            FramedCount = 0;
            LoadingCount = 0;
            PrevOpenCount = 0;
            CurrOpenCount = 0;
            InGameWarmup = 0;
            Pressed = false;
            Inside = false;
            PulseDurSec = 0f;
            Clock = Stopwatch.GetTimestamp;
        }
    }

    private static readonly HapticsState _s = new();

    internal static void Init(ExtenderLog log, HookService hooks)
    {
        NuiOverlay.Init();
        NuiWindowKeys.Init();
        _ = (NuiKnobs.Enabled, NuiKnobs.NuiSounds, NuiKnobs.WindowShadows, NuiKnobs.PressFeedback, NuiKnobs.Loader, NuiKnobs.WindowOpacity);
        if (_s.ShadowWin == null)
        {
            _s.ShadowWin = new Window(0, 0, 0, 0)
            {
                Layer = UiLayer.BelowNui,
                Focusable = false,
                CapturesPointer = false,
                AboveScreenFade = true,
                HitTestOverride = static (_, _) => false,
                DrawContent = DrawShadows,
            };
            _s.ShadowWin.Z = ShadowBelowNuiZ;

            _s.PressWin = new Window(0, 0, 0, 0)
            {
                Layer = UiLayer.AboveNui,
                Focusable = false,
                CapturesPointer = false,
                AboveScreenFade = true,
                HitTestOverride = static (_, _) => false,
                DrawContent = DrawAboveNui,
            };
            UiHost.SendToBack(_s.PressWin);
        }

        if (!SymbolMap.Require(log, "NuiHaptics", SymbolMap.NkSdlRender, SymbolMap.Nuklear)) return;
        if (!EngineLayout.Require(log, "NuiHaptics", "NkContext")) return;
        _s.CtxSlot = (IntPtr*)Native.Sym(SymbolMap.Nuklear);
        _s.NkSlot = hooks.ChainNkSdlRender(&OnNk, NkPriority);
        _s.Armed = _s.NkSlot != null;
        if (_s.Armed)
            log.Info("NuiHaptics: armed -- server window sounds, grounded shadows, and instant click feedback active");
        else
            log.Always("NuiHaptics: nk_sdl_render did not chain -- server window shadows and open/close sounds stay off");
    }

    /// <summary>Hot, zero-alloc capture of live Nuklear windows right before <see cref="UiHostService"/> / <see cref="NuiFlush"/>.</summary>
    [UnmanagedCallersOnly]
    private static void OnNk(float dt)
    {
        CaptureLive();
        (*_s.NkSlot)(dt);
    }

    private static void CaptureLive()
    {
        _s.FramedCount = 0;
        _s.LoadingCount = 0;
        if (!NuiKnobs.Enabled.V || _s.CtxSlot == null)
        {
            ResetOpenTracking();
            return;
        }
        IntPtr ctx = *_s.CtxSlot;
        if (ctx == IntPtr.Zero || LoadScreen.PanelUp || MovieService.OnScreen)
        {
            ResetOpenTracking();
            Cancel();
            return;
        }
        // Snapshot Stage 2 loading rects here at NkPriority=25 (before NuiFlush calls nk_clear and advances ctx.seq).
        _s.LoadingCount = (GameGate.InGame && NuiKnobs.Loader.V)
            ? RustHost.NuiHydrationRects(_s.LoadingRects)
            : 0;
        SnapshotContext(ctx, trackSounds: GameGate.InGame);
    }

    private static void ResetOpenTracking()
    {
        _s.PrevOpenCount = 0;
        _s.CurrOpenCount = 0;
        _s.InGameWarmup = 0;
    }

    /// <summary>Walk <paramref name="ctx"/>'s live window list, recording framed windows for drop shadows and diffing
    /// <c>JsonWindow::*</c> ids for open/close sounds. Hot, allocation-free once window styles are seen.</summary>
    internal static void SnapshotContext(IntPtr ctx, bool trackSounds)
    {
        _s.FramedCount = 0;
        _s.CurrOpenCount = 0;
        var c = new NkContext(ctx);
        byte* mem = (byte*)c.MemPtr;
        ulong allocated = c.MemAllocated;
        uint seq = c.Seq;
        bool wantShadows = NuiKnobs.WindowShadows.V && mem != null;
        int asked = 0;

        int walked = 0;
        for (IntPtr w = c.WindowBegin; w != IntPtr.Zero && walked < MaxWalk; w = new NkWindow(w).Next, walked++)
        {
            var win = new NkWindow(w);
            if (win.Seq != seq || (win.Flags & WinOutOfPlay) != 0 || win.BufBegin >= win.BufEnd) continue;

            ulong hash;
            bool isServerNui;
            fixed (byte* n = win.Name)
            {
                hash = RustHost.NuiWindowHash(n);
                isServerNui = IsJsonWindowName(n);
            }

            if (trackSounds && isServerNui && _s.CurrOpenCount < MaxTracked && !ContainsHash(_s.CurrOpen, _s.CurrOpenCount, hash))
                _s.CurrOpen[_s.CurrOpenCount++] = hash;

            if (wantShadows)
            {
                float bx = win.Bounds[0], by = win.Bounds[1], bw = win.Bounds[2], bh = win.Bounds[3];
                bool minimized = (win.Flags & WinMinimized) != 0;
                if (minimized || ShadowBounds(bx, by, bw, bh))
                {
                    _s.ShadowWins[asked] = w;
                    _s.ShadowBox[asked] = new FramedRect { X = bx, Y = by, W = bw, H = bh };
                    _s.ShadowMin[asked++] = minimized;
                }
            }
        }

        // every candidate's chrome and alpha in one call, then the framed ones in walk order as before
        RustHost.NuiWindowShadows(mem, allocated, _s.ShadowWins, _s.ShadowAnswers, asked, CX.Alloy.GuiPass.Capturing);
        for (int i = 0; i < asked && _s.FramedCount < MaxTracked; i++)
        {
            ref readonly RustNuiShadow a = ref _s.ShadowAnswers[i];
            if (a.Found == 0) continue;
            FramedRect r = _s.ShadowBox[i];
            if (_s.ShadowMin[i]) r.H = a.Bottom - r.Y;
            if (ShadowBounds(r.X, r.Y, r.W, r.H) && a.Alpha > 0.05f)
                _s.Framed[_s.FramedCount++] = r with { Alpha = a.Alpha };
        }

        DiffOpenClose(trackSounds);
    }

    /// <summary>The largest origin offset or extent a window is given a shadow at; past it the bounds are no layout.</summary>
    private const float MaxShadowExtent = 16384f;

    /// <summary>Are a window's bounds ones to draw a shadow round: finite, at least 16 px a side, within <see cref="MaxShadowExtent"/>?</summary>
    private static bool ShadowBounds(float x, float y, float w, float h)
        => MathF.Abs(x) <= MaxShadowExtent && MathF.Abs(y) <= MaxShadowExtent
        && w >= 16f && w <= MaxShadowExtent && h >= 16f && h <= MaxShadowExtent;

    private static void DiffOpenClose(bool trackSounds)
    {
        if (!trackSounds)
        {
            ResetOpenTracking();
            return;
        }
        if (_s.InGameWarmup < WarmupFrames)
        {
            _s.InGameWarmup++;
            CopyCurrToPrev();
            return;
        }

        bool anyOpened = false;
        for (int i = 0; i < _s.CurrOpenCount; i++)
        {
            if (!ContainsHash(_s.PrevOpen, _s.PrevOpenCount, _s.CurrOpen[i]))
            {
                anyOpened = true;
                break;
            }
        }

        bool anyClosed = false;
        if (!anyOpened)
        {
            for (int i = 0; i < _s.PrevOpenCount; i++)
            {
                if (!ContainsHash(_s.CurrOpen, _s.CurrOpenCount, _s.PrevOpen[i]))
                {
                    anyClosed = true;
                    break;
                }
            }
        }

        CopyCurrToPrev();

        if (NuiKnobs.NuiSounds.V)
        {
            if (anyOpened) UiSound.PlayOpen();
            else if (anyClosed) UiSound.PlayClose();
        }
    }

    private static void CopyCurrToPrev()
    {
        _s.PrevOpenCount = _s.CurrOpenCount;
        for (int i = 0; i < _s.CurrOpenCount; i++) _s.PrevOpen[i] = _s.CurrOpen[i];
    }

    private static bool ContainsHash(ulong[] arr, int count, ulong h)
    {
        for (int i = 0; i < count; i++)
            if (arr[i] == h) return true;
        return false;
    }

    private static bool IsJsonWindowName(byte* name)
    {
        ReadOnlySpan<byte> prefix = "JsonWindow::"u8;
        for (int i = 0; i < prefix.Length; i++)
            if (name[i] != prefix[i]) return false;
        return name[prefix.Length] != 0;
    }

    // ---- Instant click feedback & button click sounds ----

    /// <summary>Called on left mouse press over NUI from <see cref="UiInputService.RoutePress"/>.</summary>
    internal static void OnPress(int mx, int my)
    {
        if (!NuiKnobs.Enabled.V || NuiModelView.AnyDragging()) return;
        if (!NuiHitTest.TryGet(out NuiHit hit) || !NuiOverlay.PressAllowed(in hit)) return;
        OnPressHit(in hit, mx, my);
    }

    /// <summary>Pure state transition for a left press landing on <paramref name="hit"/>; callable off-device.</summary>
    internal static bool OnPressHit(in NuiHit hit, float mx, float my)
    {
        if (!NuiKnobs.Enabled.V || !IsPressTarget(in hit, mx, my)) return false;
        _s.Pressed = true;
        _s.Inside = true;
        _s.PressX = hit.X;
        _s.PressY = hit.Y;
        _s.PressW = hit.W;
        _s.PressH = hit.H;
        _s.PulseDurSec = 0f;
        if (NuiKnobs.NuiSounds.V) UiSound.PlayButton();
        return true;
    }

    internal static bool IsPressTarget(in NuiHit hit, float mx, float my)
    {
        if (hit.Element == IntPtr.Zero || hit.TokenLen <= 0) return false;
        if (!hit.Contains(mx, my)) return false;
        float scale = MathF.Max(1f, Metrics.GameUiScale);
        return hit.W >= MinPressDim && hit.H >= MinPressDim
            && hit.W <= MaxPressW * scale && hit.H <= MaxPressH * scale;
    }

    internal static void OnMotion(int mx, int my)
    {
        if (!_s.Pressed) return;
        if (ItemDragService.Dragging) { Cancel(); return; }
        _s.Inside = mx >= _s.PressX && mx < _s.PressX + _s.PressW
                 && my >= _s.PressY && my < _s.PressY + _s.PressH;
    }

    internal static void OnRelease(int mx, int my)
    {
        if (!_s.Pressed) return;
        bool commit = _s.Inside
                   && mx >= _s.PressX && mx < _s.PressX + _s.PressW
                   && my >= _s.PressY && my < _s.PressY + _s.PressH;
        _s.Pressed = false;
        _s.Inside = false;
        if (commit && NuiKnobs.Enabled.V && NuiKnobs.PressFeedback.V)
        {
            float dur = UiMotion.ScaleSec(ReleasePulseSec);
            if (dur > 0f)
            {
                _s.PulseX = _s.PressX;
                _s.PulseY = _s.PressY;
                _s.PulseW = _s.PressW;
                _s.PulseH = _s.PressH;
                _s.PulseStart = _s.Clock();
                _s.PulseDurSec = dur;
            }
        }
    }

    internal static void Cancel()
    {
        _s.Pressed = false;
        _s.Inside = false;
        _s.PulseDurSec = 0f;
    }

    // ---- Draw callbacks (BelowNui shadows, AboveNui press feedback) ----

    private static void DrawShadows()
    {
        if (!NuiKnobs.Enabled.V || !NuiKnobs.WindowShadows.V || _s.FramedCount == 0) return;
        GlyphAtlas? atlas = TextRig.Atlas;
        if (atlas == null || !TextRig.Ready) return;
        VertexBatch b = _s.ShadowBatch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        b.Reset(atlas.SolidU, atlas.SolidV);
        EmitShadows(b, TextRig.ViewportW, TextRig.ViewportH);
        if (b.VertexCount > 0) TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    internal static void EmitShadows(VertexBatch b, float vpW, float vpH)
    {
        for (int i = 0; i < _s.FramedCount; i++)
        {
            ref readonly FramedRect r = ref _s.Framed[i];
            float x0 = MathF.Round(r.X), y0 = MathF.Round(r.Y);
            float x1 = MathF.Round(r.X + r.W), y1 = MathF.Round(r.Y + r.H);
            PanelChrome.DropShadowClamped(b, x0, y0, x1, y1, vpW, vpH, r.Alpha);
        }
    }

    private static void DrawAboveNui()
    {
        if (!NuiKnobs.Enabled.V || !GameGate.InGame || LoadScreen.PanelUp || MovieService.OnScreen) return;
        NuiOverlay.Draw();
        NuiWindowKeys.Draw();
        bool drawPress = NuiKnobs.PressFeedback.V && ((_s.Pressed && _s.Inside) || _s.PulseDurSec > 0f);
        int loadingCount = NuiKnobs.Loader.V ? _s.LoadingCount : 0;
        if (!drawPress && loadingCount == 0) return;

        GlyphAtlas? atlas = TextRig.Atlas;
        if (atlas == null || !TextRig.Ready) return;
        VertexBatch b = _s.PressBatch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        b.Reset(atlas.SolidU, atlas.SolidV);
        if (loadingCount > 0)
            EmitLoadingOverlays(b, _s.LoadingRects.AsSpan(0, loadingCount), MathF.Max(1f, Metrics.GameUiScale), UiMotion.Enabled);
        if (drawPress)
            EmitPressFeedback(b, _s.Clock());
        if (b.VertexCount > 0) TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    internal static void EmitLoadingOverlays(VertexBatch b, ReadOnlySpan<RustNuiLoadingRect> rects, float scale, bool animate)
    {
        Span<RustNuiOverlayFill> fills = stackalloc RustNuiOverlayFill[48];
        ChromeCol col = PanelChrome.Tx;
        for (int i = 0; i < rects.Length; i++)
        {
            int n = RustHost.NuiHydrationPlan(in rects[i], scale, animate, fills);
            for (int j = 0; j < n; j++)
            {
                ref readonly RustNuiOverlayFill f = ref fills[j];
                PanelChrome.Fill(b, f.X0, f.Y0, f.X1, f.Y1, col, f.Alpha);
            }
        }
    }

    internal static void EmitPressFeedback(VertexBatch b, long now)
    {
        if (_s.Pressed && _s.Inside)
        {
            float x0 = MathF.Round(_s.PressX), y0 = MathF.Round(_s.PressY);
            float x1 = MathF.Round(_s.PressX + _s.PressW), y1 = MathF.Round(_s.PressY + _s.PressH);
            PanelChrome.Fill(b, x0, y0, x1, y1, 0x000000, 0.22f);
            PanelChrome.Bevel(b, x0, y0, x1, y1, raised: false, a: 0.9f);
            return;
        }
        if (_s.PulseDurSec > 0f)
        {
            float elapsed = (now - _s.PulseStart) / (float)Stopwatch.Frequency;
            if (elapsed >= _s.PulseDurSec || elapsed < 0f)
            {
                _s.PulseDurSec = 0f;
                return;
            }
            float a = 1f - elapsed / _s.PulseDurSec;
            float x0 = MathF.Round(_s.PulseX), y0 = MathF.Round(_s.PulseY);
            float x1 = MathF.Round(_s.PulseX + _s.PulseW), y1 = MathF.Round(_s.PulseY + _s.PulseH);
            PanelChrome.Outline(b, x0, y0, x1, y1, PanelChrome.Accent2, 0.65f * a);
            if (x1 - x0 > 2f && y1 - y0 > 2f)
                PanelChrome.Fill(b, x0 + 1f, y0 + 1f, x1 - 1f, y1 - 1f, PanelChrome.Accent2, 0.12f * a);
        }
    }

    /// <summary>Off-device: verifies framed vs borderless shadow capture, open/close sound edge detection + warmup
    /// suppression, button press/drag-off/release/cancel haptics, and knob gating.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "NuiHapticsService.SelfCheck");
        NuiOverlay.SelfCheck(log);
        NuiWindowKeys.SelfCheck(log);
        check.Expect(RustHost.NuiShadowAbiOk(), "the drop-shadow answer's layout matches cx_host's");
        _s.ResetTransient();
        bool prevEnabled = NuiKnobs.Enabled.V;
        bool prevSounds = NuiKnobs.NuiSounds.V;
        bool prevUiSounds = UiKnobs.Sounds.V;
        bool prevShadows = NuiKnobs.WindowShadows.V;
        bool prevPress = NuiKnobs.PressFeedback.V;
        string prevMotion = UiKnobs.MotionKnob.V;
        Action<string>? prevSink = UiSound.Sink;
        Func<long> prevSoundClock = UiSound.Clock;
        long fakeNow = 10 * Stopwatch.Frequency;
        string? lastSound = null;
        int soundCount = 0;

        try
        {
            _s.Clock = () => fakeNow;
            UiSound.Clock = () => fakeNow;
            UiSound.Sink = s => { lastSound = s; soundCount++; };
            NuiKnobs.Enabled.SetTransient(true);
            NuiKnobs.NuiSounds.SetTransient(true);
            UiKnobs.Sounds.SetTransient(true);
            NuiKnobs.WindowShadows.SetTransient(true);
            NuiKnobs.PressFeedback.SetTransient(true);
            UiKnobs.MotionKnob.SetTransient(UiMotion.Full);

            // 1. Framed vs borderless window capture + open/close sound warmup and edge detection.
            const int CmdSlot = 80;
            byte[] q = new byte[8 * CmdSlot];
            using var scratch = new NuiScratch();
            IntPtr ctxBuf = scratch.Block(0x8000);   // not-an-offset: synthetic self-check NkContext buffer
            IntPtr w1Buf = scratch.Block(0x400);     // not-an-offset: synthetic self-check NkWindow buffer
            IntPtr w2Buf = scratch.Block(0x400);     // not-an-offset: synthetic self-check NkWindow buffer
            fixed (byte* mem = q)
            {
                // Window 1 (framed JsonWindow::shop): header fill (cmd 0) -> content scissor (cmd 1) -> widget text (cmd 2)
                WriteCmd(q, 0, 5, 1);
                WriteCmd(q, 1, 1, 2);
                WriteCmd(q, 2, 16, 3);
                // Window 2 (borderless JsonWindow::hud): starts immediately at scissor (cmd 3) -> server fill (cmd 4)
                WriteCmd(q, 3, 1, 4);
                WriteCmd(q, 4, 5, 5);

                var ctx = new NkContext(ctxBuf);
                ctx.MemPtr = (IntPtr)mem;
                ctx.MemAllocated = (ulong)q.Length;
                ctx.Seq = 1;
                ctx.WindowBegin = w1Buf;

                var w1 = new NkWindow(w1Buf);
                w1.Seq = 1; w1.Flags = 0; w1.BufBegin = 0; w1.BufEnd = 3 * CmdSlot;
                w1.Bounds[0] = 50; w1.Bounds[1] = 60; w1.Bounds[2] = 240; w1.Bounds[3] = 180;
                "JsonWindow::shop"u8.CopyTo(w1.Name);
                w1.Next = w2Buf;

                var w2 = new NkWindow(w2Buf);
                w2.Seq = 1; w2.Flags = 0; w2.BufBegin = 3 * CmdSlot; w2.BufEnd = 5 * CmdSlot;
                w2.Bounds[0] = 300; w2.Bounds[1] = 10; w2.Bounds[2] = 200; w2.Bounds[3] = 60;
                "JsonWindow::hud"u8.CopyTo(w2.Name);
                w2.Next = IntPtr.Zero;

                // Warmup frames suppress open sounds for pre-existing HUD windows.
                for (int f = 0; f < WarmupFrames; f++)
                    SnapshotContext(ctxBuf, trackSounds: true);
                check.Expect(soundCount == 0, "warmup frames do not emit open sounds for initial HUD windows");
                check.Expect(_s.FramedCount == 1 && _s.Framed[0].X == 50f && _s.Framed[0].W == 240f,
                    "only the framed window is captured for shadows; the borderless HUD overlay is skipped");

                var batch = new VertexBatch(0f, 0f);
                EmitShadows(batch, 1280f, 720f);
                check.Expect(batch.VertexCount == 18, $"framed window emits 3 exterior shadow quads (18 verts, got {batch.VertexCount})");

                // Closing w2 (hud) after warmup emits gui_close once.
                w1.Next = IntPtr.Zero;
                SnapshotContext(ctxBuf, trackSounds: true);
                check.Expect(soundCount == 1 && lastSound == UiSound.Close, "closing a JsonWindow emits gui_close");

                // Re-opening w2 emits gui_open once.
                fakeNow += Stopwatch.Frequency;
                w1.Next = w2Buf;
                SnapshotContext(ctxBuf, trackSounds: true);
                check.Expect(soundCount == 2 && lastSound == UiSound.Open, "opening a JsonWindow emits gui_open");

                // Steady frame emits nothing.
                SnapshotContext(ctxBuf, trackSounds: true);
                check.Expect(soundCount == 2, "steady open windows emit no extra sounds");

                // A window shut and reopened on consecutive frames plays one sound, not one a frame.
                fakeNow += Stopwatch.Frequency;
                w1.Next = IntPtr.Zero;
                SnapshotContext(ctxBuf, trackSounds: true);
                w1.Next = w2Buf;
                SnapshotContext(ctxBuf, trackSounds: true);
                w1.Next = IntPtr.Zero;
                SnapshotContext(ctxBuf, trackSounds: true);
                w1.Next = w2Buf;
                SnapshotContext(ctxBuf, trackSounds: true);
                check.Expect(soundCount == 3 && lastSound == UiSound.Close, $"per-frame open/close plays one sound (got {soundCount - 2})");
                fakeNow += Stopwatch.Frequency;

                // Bounds that are no layout (infinite, or far past any screen) get no shadow.
                w1.Bounds[2] = float.PositiveInfinity;
                SnapshotContext(ctxBuf, trackSounds: true);
                check.Expect(_s.FramedCount == 0, "an infinite window width is given no shadow");
                w1.Bounds[2] = 240; w1.Bounds[0] = 1e9f;
                SnapshotContext(ctxBuf, trackSounds: true);
                check.Expect(_s.FramedCount == 0, "a window origin far off any screen is given no shadow");
                w1.Bounds[0] = 50;

                // Disabling nui.sounds silences open/close sounds.
                NuiKnobs.NuiSounds.SetTransient(false);
                w1.Next = IntPtr.Zero;
                SnapshotContext(ctxBuf, trackSounds: true);
                check.Expect(soundCount == 3, "nui.sounds=false silences window close sound");
                NuiKnobs.NuiSounds.SetTransient(true);

                // Collapsed (NK_WINDOW_MINIMIZED) window shrinks its shadow to the drawn title bar height
                // instead of retaining the uncollapsed win.Bounds height, and does not emit open/close sounds.
                var queue = new NkQueue(mem);
                var hdrFill = new NkCommandRectFilled(queue.Begin(w1).Ptr);
                hdrFill.X = 50; hdrFill.Y = 60; hdrFill.W = 240; hdrFill.H = 26;
                w1.Flags = WinMinimized;
                SnapshotContext(ctxBuf, trackSounds: true);
                check.Expect(_s.FramedCount == 1 && _s.Framed[0].X == 50f && _s.Framed[0].Y == 60f
                    && _s.Framed[0].W == 240f && _s.Framed[0].H == 26f,
                    $"collapsed framed window shadows only its title bar (got count={_s.FramedCount}, h={(_s.FramedCount > 0 ? _s.Framed[0].H : -1f)})");
                check.Expect(soundCount == 3, "collapsing a window does not emit open/close sounds");

                // Collapsed 9-slice image header uses the bottommost slice before the first scissor.
                WriteCmd(q, 5, 17, 6);
                WriteCmd(q, 6, 17, 7);
                WriteCmd(q, 7, 1, 8);
                w1.BufBegin = 5 * CmdSlot; w1.BufEnd = 8 * CmdSlot;
                NkCommand img0Cmd = queue.Begin(w1);
                var img0 = new NkCommandImage(img0Cmd.Ptr);
                img0.X = 50; img0.Y = 60; img0.W = 240; img0.H = 8;
                var img1 = new NkCommandImage(queue.After(img0Cmd).Ptr);
                img1.X = 50; img1.Y = 68; img1.W = 240; img1.H = 20;
                SnapshotContext(ctxBuf, trackSounds: true);
                check.Expect(_s.FramedCount == 1 && _s.Framed[0].H == 28f,
                    $"collapsed 9-slice header shadows to bottommost image slice (got count={_s.FramedCount}, h={(_s.FramedCount > 0 ? _s.Framed[0].H : -1f)})");

                // Collapsed window with no header rect/image before the clip gets no shadow rather than full bounds.
                WriteCmd(q, 5, 16, 6);
                WriteCmd(q, 6, 1, 7);
                w1.BufBegin = 5 * CmdSlot; w1.BufEnd = 7 * CmdSlot;
                SnapshotContext(ctxBuf, trackSounds: true);
                check.Expect(_s.FramedCount == 0, "collapsed window without header rect/image emits no full-height shadow");

                // Uncollapsing restores the full window shadow without emitting a reopen sound.
                w1.BufBegin = 0; w1.BufEnd = 3 * CmdSlot;
                w1.Flags = 0;
                SnapshotContext(ctxBuf, trackSounds: true);
                check.Expect(_s.FramedCount == 1 && _s.Framed[0].H == 180f && soundCount == 3,
                    $"uncollapsing restores full window shadow height (got count={_s.FramedCount}, h={(_s.FramedCount > 0 ? _s.Framed[0].H : -1f)})");
            }

            // 2. Press feedback state machine & sound gating.
            NuiHit btn = default;
            btn.Element = (IntPtr)0x1234;   // not-an-offset: synthetic element handle
            btn.X = 100; btn.Y = 120; btn.W = 80; btn.H = 26;
            "btn_ok"u8.CopyTo(btn.TokenBuffer());
            btn.TokenLen = 6;

            NuiHit huge = btn;
            huge.W = 600; huge.H = 400;
            check.Expect(!OnPressHit(in huge, 150, 150), "oversized container panel is ignored as a button press target");

            NuiHit unnamed = btn;
            unnamed.TokenLen = 0;
            check.Expect(!OnPressHit(in unnamed, 120, 130), "unnamed layout element without JSON id is ignored");

            int beforeClick = soundCount;
            check.Expect(OnPressHit(in btn, 120, 130) && _s.Pressed && _s.Inside, "pressing a named button arms sunken feedback");
            check.Expect(soundCount == beforeClick + 1 && lastSound == UiSound.Button, "pressing a NUI button emits gui_button");

            var pb = new VertexBatch(0f, 0f);
            EmitPressFeedback(pb, fakeNow);
            check.Expect(pb.VertexCount == 30, $"pressed state emits dark wash + 4 bevel edges (30 verts, got {pb.VertexCount})");

            // Dragging pointer off cancels visible press wash without clearing Pressed until release.
            OnMotion(400, 400);
            check.Expect(_s.Pressed && !_s.Inside, "moving off button sets Inside=false");
            pb.Reset(0f, 0f);
            EmitPressFeedback(pb, fakeNow);
            check.Expect(pb.VertexCount == 0, "moving off button hides press wash");

            // Releasing off-button produces no confirmation pulse.
            OnRelease(400, 400);
            check.Expect(!_s.Pressed && _s.PulseDurSec == 0f, "releasing outside button triggers no confirmation pulse");

            // Pressing and releasing inside starts confirmation pulse that fades out cleanly.
            OnPressHit(in btn, 120, 130);
            OnRelease(120, 130);
            check.Expect(!_s.Pressed && _s.PulseDurSec > 0f, "releasing inside button starts confirmation pulse");
            pb.Reset(0f, 0f);
            EmitPressFeedback(pb, fakeNow + Stopwatch.Frequency / 40);
            check.Expect(pb.VertexCount > 0, "confirmation pulse emits outline + tint during fade window");
            pb.Reset(0f, 0f);
            EmitPressFeedback(pb, fakeNow + Stopwatch.Frequency);
            check.Expect(pb.VertexCount == 0 && _s.PulseDurSec == 0f, "confirmation pulse expires cleanly");

            // ui.motion=off disables release pulse while keeping synchronous sunken press wash.
            UiKnobs.MotionKnob.SetTransient(UiMotion.Off);
            OnPressHit(in btn, 120, 130);
            OnRelease(120, 130);
            check.Expect(_s.PulseDurSec == 0f, "ui.motion=off skips post-release fade pulse");

            // 3. Stage 2 loading overlay emission (normal framed window + compact dot fallback + invalid rect).
            Span<RustNuiLoadingRect> loadRects = stackalloc RustNuiLoadingRect[2];
            loadRects[0] = new RustNuiLoadingRect { X = 100f, Y = 80f, W = 420f, H = 260f, ElapsedMs = 300 };
            loadRects[1] = new RustNuiLoadingRect { X = 20f, Y = 20f, W = 64f, H = 36f, ElapsedMs = 240 };
            pb.Reset(0f, 0f);
            EmitLoadingOverlays(pb, loadRects, 1f, animate: true);
            check.Expect(pb.VertexCount >= 42, $"loading overlay emits placeholder bars + compact dots (got {pb.VertexCount} verts)");

            Span<RustNuiLoadingRect> tinyRect = stackalloc RustNuiLoadingRect[1];
            tinyRect[0] = new RustNuiLoadingRect { X = 0f, Y = 0f, W = 8f, H = 8f, ElapsedMs = 300 };
            pb.Reset(0f, 0f);
            EmitLoadingOverlays(pb, tinyRect, 1f, animate: true);
            check.Expect(pb.VertexCount == 0, "tiny invalid loading rect emits no placeholder geometry");
        }
        finally
        {
            UiSound.Sink = prevSink;
            UiSound.Clock = prevSoundClock;
            NuiKnobs.Enabled.SetTransient(prevEnabled);
            NuiKnobs.NuiSounds.SetTransient(prevSounds);
            UiKnobs.Sounds.SetTransient(prevUiSounds);
            NuiKnobs.WindowShadows.SetTransient(prevShadows);
            NuiKnobs.PressFeedback.SetTransient(prevPress);
            UiKnobs.MotionKnob.SetTransient(prevMotion);
            _s.ResetTransient();
        }
        log.Info(check.Ok ? "NuiHapticsService.SelfCheck: passed" : "NuiHapticsService.SelfCheck: FAILED");
    }

    private static void WriteCmd(byte[] q, int i, int type, int nextIndex)
    {
        const int CmdSlot = 80;
        BitConverter.TryWriteBytes(q.AsSpan(i * CmdSlot), type);
        BitConverter.TryWriteBytes(q.AsSpan(i * CmdSlot + 8), (ulong)(nextIndex * CmdSlot));
    }
}
