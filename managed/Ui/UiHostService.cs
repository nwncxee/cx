using System;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Ui;

/// <summary>The framework's frame owner (ADR 0004, amended by ADR 0014): delegates <c>SwapBuffers</c>,
/// <c>nk_sdl_render</c>, <c>Camera::RenderScene</c>, resize-at schedule, GUI scale sync, game-gate reads,
/// GL hand-back, and <c>EngineTtfGuard</c> to <c>UiHostRustService</c> / <c>EngineTtfGuardRustService</c>,
/// driving the <see cref="UiHost"/> window roll-call in z-order and the <see cref="FrameRegistry"/> phases.</summary>
public sealed unsafe class UiHostService : IExtenderService
{
    private static ExtenderLog? _log;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        UiCategory.Declare();
        SelfCheckGuard.Run("UiCategory.SelfCheck", log, () => UiCategory.SelfCheck(log));
        FrameRegistry.Global.Register(FramePhase.PostPresent, 70, PaletteShare.Tick, "Palettes.scan", log);
        FrameRegistry.Global.Register(FramePhase.PostPresent, 71, FontContent.Tick, "Fonts.content", log);
        FrameRegistry.Global.Register(FramePhase.PostPresent, 72, TypefaceTick, "Fonts.typeface", log);
        Capabilities.Register("palette", 1, static () => true);
        SelfCheckGuard.Run("UiHostService", log, () =>
        {
            UiHost.SelfCheck(log);
            WorldLayerApprovedExamples.SelfCheck(log);
            GuiFrameSelfCheck.SelfCheck(log);
            FrameZones.SelfCheck(log);
            ScrollColumn.SelfCheck(log);
            MultilineTextInput.SelfCheck(log);
            EngineModifiers.SelfCheck(log);
            Dropdown.SelfCheck(log);
            UiText.SelfCheck(log);
            ColorTokens.SelfCheck(log);
            Tooltip.SelfCheck(log);
            CascadeMenu.SelfCheck(log);
            CascadeMenu.ScaleSelfCheck(log);
            ContextMenu.SelfCheck(log);
            MenuGear.SelfCheck(log);
            UiDrawList.SelfCheck(log);
        });
        TextRig.BeginBatch();
        try
        {
            TextRig.Init(log);   // the one glyph atlas every window draws from (null under run-demo: stbtt absent)
            ApplyFont();         // ...baked at ui.font x GUI scale; declares the ui group
            ApplyTypeface();     // the persisted ui.typeface, a no-op at default
        }
        finally
        {
            if (!TextRig.EndBatch() && TextRig.BakedPx > 0f)
            {
                _appliedPx = TextRig.BakedPx;
                Metrics.Scale = _appliedPx / Metrics.DesignFontPx;
            }
        }
        EngineTtfGuard.Install(log, hooks);

        UiHostManagedCallbacks cbs = new()
        {
            OnSwapFrame = (nuint)(delegate* unmanaged<IntPtr, byte, byte, void>)&OnSwapFrame,
            OnNkFlush = (nuint)(delegate* unmanaged<float, byte, byte>)&OnNkFlush,
            OnWorldUnderGui = (nuint)(delegate* unmanaged<byte>)&OnWorldUnderGui,
        };
        _ = RustHost.UiHostInit(hooks, in cbs);
        NativePanelsBridge.Init(log, hooks);

        // the gear's window. Its rect is the sprite's; it hits only while the main menu or the in-game Options
        // panel is up, so in play and on the loading screen it is inert for the cursor pick, the click routing and
        // the yield exemption.
        _gearWindow = new Window(0, 0, 0, 0)
        {
            Focusable = false,
            AboveScreenFade = true,
            DrawContent = DrawGear,
            OnMouseButton = OnGearButton,
            OnMouseMotion = OnGearMotion,
            HitTestOverride = (px, py) => GearSurface && _gear.Contains(px, py),
        };
        log.Info("UiHostService: settings gear registered (main menu + in-game Options; opens the settings panel)");
    }

    // ---- the main-menu gear ----
    private static readonly MenuGear _gear = new();
    private static Window? _gearWindow;
    private static VertexBatch? _gearBatch;
    private static float _gearFacePx, _gearAskedPx;
    private static int _gearEpoch = -1;
    private static GlyphAtlas? _gearFace;
    private static volatile bool _gearPending;
    private static long _gearLast;
    private static (int w, int h, float px) _gearAnchor;

    private const byte GearActPassThrough = 0;
    private const byte GearActOpenPanel = 2;
    private const byte GearActResumeOptions = 3;

    /// <summary>Where the gear lives: the main menu or the in-game Options panel (its follow-up) -- the two
    /// surfaces the settings panel has a door on.</summary>
    private static bool GearSurface => RustHost.UiHostGearSurface;

    /// <summary>True when the bottom-left settings gear is visible in the viewport.</summary>
    internal static bool GearVisible => RustHost.UiHostGearVisible(_gear.W, _gear.H);

    /// <summary>Screen-space bounds of the bottom-left settings gear.</summary>
    internal static (float X, float Y, float W, float H) GearRect => (_gear.X, _gear.Y, _gear.W, _gear.H);

    /// <summary>A press on the gear opens the panel (cold, input thread). Over the in-game Options panel its release then
    /// resumes the game, since some settings (the quickbar's hotkey editor) only work unpaused -- on the release, so the
    /// engine never sees half a click. Anything else over the gear is swallowed.</summary>
    private static bool OnGearButton(bool down, int button, int x, int y)
    {
        byte act = RustHost.UiHostGearButtonAction(
            GearSurface, _gear.Contains(x, y), down, button, GameGate.OptionsOpen, KnobPanelService.IsOpen);
        if (act == GearActPassThrough) return false;
        if (act == GearActOpenPanel)
        {
            _log?.Info($"UiHostService: gear pressed ({(GameGate.AtMainMenu ? "main menu" : "Options panel")}) -- opening the settings panel");
            KnobPanelService.Open(GearAttention.Menu.BadgeShown(GameGate.AtMainMenu) ? GearAttention.Menu.Target : null);
        }
        else if (act == GearActResumeOptions)
        {
            ResumeFromOptions();
        }
        return true;
    }

    /// <summary>Close the in-game Options panel the way its Resume button does via <c>UiHostRustService</c>.</summary>
    internal static void ResumeFromOptions() => _ = RustHost.UiHostResumeFromOptions();

    /// <summary>Hover tracking only; motion is never consumed, so the engine's menu keeps its own pointer state.</summary>
    private static bool OnGearMotion(int x, int y)
    {
        _gear.Hovered = GearSurface && _gear.Contains(x, y);
        return false;
    }

    /// <summary>The gear's draw (render thread, on the menu and under the in-game Options panel only).</summary>
    private static void DrawGear()
    {
        long now = System.Diagnostics.Stopwatch.GetTimestamp();
        float dt = _gearLast == 0 ? 0f : (now - _gearLast) / (float)System.Diagnostics.Stopwatch.Frequency;
        _gearLast = now;
        if (!GearSurface) { _gear.Hovered = false; _gear.Bright = 0f; _gear.Spin = 0f; return; }
        if (_log == null || !(NullGl.Active || Gl.Init(_log)) || !TextRig.Ready) return;
        float px = MenuGear.FaceFor(Metrics.GameUiScale);
        int epoch = TextRig.AtlasEpoch;
        if (_gearEpoch != epoch)
        {
            _gearEpoch = epoch;
            _gearFace = null;
            _gearAskedPx = 0f;
        }
        if (_gearFace == null || px != _gearFacePx)
        {
            GlyphAtlas? baked = TextRig.BakedIconFace(px);
            if (baked != null)
            {
                _gearFace = baked;
                _gearFacePx = px;
            }
            else if (!_gearPending && px != _gearAskedPx)
            {
                _gearPending = true;
                _gearAskedPx = px;
                ThreadPool.QueueUserWorkItem(static p =>
                {
                    try { TextRig.IconFace(p); }
                    finally { _gearPending = false; }
                }, px, preferLocal: false);
            }
        }
        if (_gearFace == null || !_gearFace.TryGet(MenuGear.Codepoint, out Glyph g) || g.W <= 0) return;
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        _gear.Layout(vw, vh, Metrics.GameUiScale, g);
        if (_gearWindow != null) { _gearWindow.X = _gear.X; _gearWindow.Y = _gear.Y; _gearWindow.W = _gear.W; _gearWindow.H = _gear.H; }
        if (_gearAnchor != (vw, vh, px))
        {
            _gearAnchor = (vw, vh, px);
            _log.Info($"[menugear] anchor: viewport {vw}x{vh}, GUI scale {Metrics.GameUiScale:F2}, face {px}px -> "
                    + $"gear {_gear.W}x{_gear.H}px at ({_gear.X},{_gear.Y}), inset {MenuGear.InsetPx * Metrics.GameUiScale}px from the lower-left; "
                    + "the PNL_MAINMENU column's pixel origin (MapGuiSceneToScreen) is the owed live check");
        }
        _gear.Tick(dt);
        Skin? tipSkin = _gearTipSkin.Begin(_log);
        VertexBatch b = _gearBatch ??= new VertexBatch(_gearFace.SolidU, _gearFace.SolidV);
        b.Reset(_gearFace.SolidU, _gearFace.SolidV);
        _gear.Emit(b, g);
        EmitBadge(b, tipSkin);
        tipSkin?.Flush();
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    private static readonly Tooltip _gearTip = new();
    private static readonly ThemedSkin _gearTipSkin = new();

    /// <summary>The gear's badge and its tooltip, at the main menu while <see cref="GearAttention.Menu"/> has a reason. Hot, zero-alloc.</summary>
    private static void EmitBadge(VertexBatch b, Skin? skin)
    {
        GearAttention a = GearAttention.Menu;
        GlyphAtlas? text = TextRig.Atlas;
        if (!a.BadgeShown(GameGate.AtMainMenu) || text == null || _gearFace == null) { _gearTip.Cut(); return; }
        if (_gearFace.TryGet(MenuGear.DiscCodepoint, out Glyph disc) && text.TryGet('!', out Glyph mark)) _gear.EmitBadge(b, disc, mark);
        if (_gear.Hovered && a.Tip is { } tip) _gearTip.Hover(tip, tip, _gear.X, _gear.Y, _gear.Y + _gear.H);
        else _gearTip.Leave();
        _gearTip.DrawThemed(b, text, skin, TextRig.ViewportW, TextRig.ViewportH);
    }

    private static bool _announced;

    /// <summary>Managed frame-present body invoked by <c>UiHostRustService</c>'s <c>SwapBuffers</c> hook. Hot, zero-alloc.</summary>
    [UnmanagedCallersOnly]
    private static void OnSwapFrame(IntPtr window, byte nkHooked, byte underDrawn)
    {
        if (!_announced)
        {
            _announced = true;
            _log?.Info("UiHostService: first frame presented -- hook is LIVE");
            if (_log != null) UserFolders.Settle(_log);
            CX.Services.CrashReport.Expose();
            int pin = General.Pin.Boot;
            if (pin >= 0) _log?.Info($"UiHostService: main thread pin={pin} -> {(Affinity.PinThis(pin) ? "pinned" : "REFUSED")} (was on cpu {Affinity.CurrentCpu})");
        }
        RustHost.UiHostResizeTick(window, General.ResizeAt.Boot);
        if (CX.Graphics.CacheFile.ReportSettled(System.Diagnostics.Stopwatch.GetTimestamp()) is { } damaged) _log?.Always(damaged);
        CX.Graphics.VulkanToolchain.AfterFrame();
        CX.Graphics.SdlWindow.Note(window);
        FrameRegistry.Global.Run(FramePhase.Start);
        if (nkHooked == 0 && !CX.Alloy.Renderer.On)
            DrawWindows(underDrawn != 0 ? UiLayer.BelowNui : UiLayer.UnderGui);
        FrameRegistry.Global.Run(FramePhase.PrePresent);
        if (!CX.Alloy.Renderer.On) TextRig.RunThemeTransitionGl();
        if (!CX.Alloy.Renderer.On || RustHost.UiHostHandBackOwed) HandBack();
        long tSwap = FrameZones.Now;
        if (!CX.Alloy.ScreenOwner.Present(window)) RustHost.UiHostCallSwapOrig(window);
        FrameZones.Add(FrameZones.Zone.Present, tSwap);
        FrameStats();
        FrameRegistry.Global.Run(FramePhase.PostPresent);
    }

    /// <summary>Alloy-off nuklear flush callback invoked by <c>UiHostRustService</c>'s <c>nk_sdl_render</c> chain.</summary>
    [UnmanagedCallersOnly]
    private static byte OnNkFlush(float aa, byte underDrawn)
    {
        if (CX.Alloy.Renderer.On) return 0;
        NkFrame.Flush(new NkSink(aa), underDrawn != 0);
        return 1;
    }

    /// <summary>Alloy-off world-view under-GUI callback invoked by <c>UiHostRustService</c>'s <c>Camera::RenderScene</c> chain.</summary>
    [UnmanagedCallersOnly]
    private static byte OnWorldUnderGui()
    {
        if (CX.Alloy.Renderer.On) return 0;
        DrawWindows(UiLayer.UnderGui, UiLayer.UnderGui);
        return 1;
    }

    /// <summary>The Alloy-off frame's steps on the engine's context: CX's layers drawn at once, NUI the chain's rest.</summary>
    private readonly struct NkSink(float aa) : INkFrameSink
    {
        public void Windows(UiLayer from, UiLayer to) => DrawWindows(from, to);
        public void Nui() => RustHost.UiHostCallNkNext(aa);
    }

    /// <summary>Each layer's recorded windows, by <see cref="UiLayer"/>: what Alloy's GUI pass replays on either
    /// side of NUI's layers, or the engine-context draw below replays at once.</summary>
    private static readonly UiDrawList[] _layers = Array.ConvertAll(UiHost.Layers, _ => new UiDrawList());

    /// <summary>Layer <paramref name="layer"/>'s windows as last recorded.</summary>
    internal static UiDrawList Windows(UiLayer layer) => _layers[(int)layer];

    /// <summary>Refresh <see cref="GameGate"/> ahead of DB-mode view draws so GUI scenes on a module-leave edge
    /// see the current frame's <see cref="GameGate.InModule"/> immediately instead of the previous frame's.</summary>
    internal static void RefreshGateForDbFrame() => RefreshGate();

    /// <summary>Record CX's own 2D windows for the frame Alloy draws, every layer, issuing nothing: Alloy's GUI pass
    /// replays them into its own frame. Game thread.</summary>
    internal static void RecordWindowsForDbFrame()
    {
        long tEdge = FrameZones.Now, ui0 = FrameZones.Ticks(FrameZones.Zone.Ui);
        foreach (UiLayer layer in UiHost.Layers) Record(layer, layer == UiLayer.UnderGui);
        FrameZones.Add(FrameZones.Zone.UiEdge, tEdge, FrameZones.Ticks(FrameZones.Zone.Ui) - ui0);
    }

    /// <summary>The engine-context draw with Alloy off: record layers <paramref name="from"/> to <paramref name="to"/>,
    /// replaying each at once, then hand the GL state back.</summary>
    private static void DrawWindows(UiLayer from, UiLayer to = UiLayer.Popup)
    {
        long tEdge = FrameZones.Now, ui0 = FrameZones.Ticks(FrameZones.Zone.Ui);
        for (UiLayer layer = from; layer <= to; layer++)
        {
            Record(layer, layer == from);
            TextRig.Replay(_layers[(int)layer]);
        }
        HandBack();
        FrameZones.Add(FrameZones.Zone.UiEdge, tEdge, FrameZones.Ticks(FrameZones.Zone.Ui) - ui0);
    }

    /// <summary>Record one layer's z-order roll-call into its list. <paramref name="head"/> first refreshes the session
    /// gate, the UI scale and the viewport, once a frame.</summary>
    private static void Record(UiLayer layer, bool head)
    {
        if (head)
        {
            RefreshGate();
            SyncUiScale();
            float want = WantFontPx();
            if (want != _appliedPx && want != _fontSync.AttemptedPx)
            {
                float prevApplied = _appliedPx, prevScale = Metrics.Scale;
                TextRig.BeginBatch();
                try { ApplyFont(); }
                finally
                {
                    if (!TextRig.EndBatch())
                    {
                        _appliedPx = TextRig.BakedPx > 0f ? TextRig.BakedPx : prevApplied;
                        Metrics.Scale = _appliedPx > 0f ? _appliedPx / Metrics.DesignFontPx : prevScale;
                    }
                }
            }
            TextRig.SampleViewport();     // every draw below reads the pair
        }
        long tUi = FrameZones.Now;
        UiDrawList l = _layers[(int)layer];
        l.Reset(TextRig.ViewportW, TextRig.ViewportH);
        if (!CX.Alloy.MovieService.OnScreen && !LoadScreen.PanelUp)
        {
            if (head) WindowSnap.Sync();  // the snap knobs at this frame's viewport, before any window places itself
            TextRig.Record(l);
            try { UiHost.DrawFrame(layer); }
            finally { TextRig.Record(null); }
        }
        FrameZones.Add(FrameZones.Zone.Ui, tUi);
    }

    /// <summary>The hand-back resync after raw GL in the ENGINE's context, owned by <c>UiHostRustService</c>.</summary>
    internal static void HandBack() => RustHost.UiHostHandBack();

    /// <summary>Raw GL just ran in the ENGINE context: the present's <see cref="HandBack"/> is owed, even with Alloy on.</summary>
    internal static void Owe() => RustHost.UiHostOweHandBack();

    private static long _fsLast, _fsSum, _fsMax;
    private static int _fsN, _fsOver7, _fsOver17;
    /// <summary>GC counts and bytes at the last period line: a gen0 count near the hitch count is a per-frame allocator.</summary>
    private static int _gc0, _gc1, _gc2;
    private static long _alloc;

    /// <summary>Present-to-present frame stats, logged once per ~900 frames or 10 s.</summary>
    private static void FrameStats()
    {
        long now = System.Diagnostics.Stopwatch.GetTimestamp();
        MemorySettle.Frame(now, _log, CX.Alloy.AlloyRenderer.DropLoadCaches, canCompact: CX.Alloy.LightmapBake.Held || !GameGate.InModule);
        if (_fsLast != 0 && GameGate.InModule)
        {
            long dt = now - _fsLast;
            FrameZones.EndFrame(dt);
            CX.Services.Perf.FrameProbe.Frame(dt);
            _fsSum += dt; _fsN++;
            if (dt > _fsMax) _fsMax = dt;
            float ms = dt * 1000f / System.Diagnostics.Stopwatch.Frequency;
            if (ms > 6.9f) _fsOver7++;
            if (ms > 16.7f) _fsOver17++;
            bool period = _fsN >= 900 || _fsSum >= 10 * System.Diagnostics.Stopwatch.Frequency;
            if (period)
            {
                float avg = _fsSum * 1000f / System.Diagnostics.Stopwatch.Frequency / _fsN;
                float max = _fsMax * 1000f / System.Diagnostics.Stopwatch.Frequency;
                int gc0 = GC.CollectionCount(0), gc1 = GC.CollectionCount(1), gc2 = GC.CollectionCount(2);
                long alloc = GC.GetTotalAllocatedBytes();
                _log?.Info(string.Create(CultureInfo.InvariantCulture, $"UiHostService: [frame] avg {avg:F2}ms ({1000f / avg:F0}fps) max {max:F1}ms, >6.9ms {_fsOver7}/{_fsN}, >16.7ms {_fsOver17}/{_fsN}"
                         + $", gc {gc0 - _gc0}/{gc1 - _gc1}/{gc2 - _gc2} on {(alloc - _alloc) >> 10}KiB allocated") + FrameZones.BoxLine() + CX.Alloy.AlloyRenderer.FrameVram() + FrameZones.ThreadsLine());
                _gc0 = gc0; _gc1 = gc1; _gc2 = gc2; _alloc = alloc;
                string zones = FrameZones.Period(CX.Services.Camera.CameraService.AreaCreatures());
                _log?.Info(zones);
                _fsSum = 0; _fsN = 0; _fsMax = 0; _fsOver7 = 0; _fsOver17 = 0;
            }
        }
        else FrameZones.Discard();
        _fsLast = now;
    }

    /// <summary>Recompute <see cref="GameGate"/> in <c>UiHostRustService</c> and clear server policy on module leave.</summary>
    private static void RefreshGate()
    {
        if (RustHost.UiHostRefreshGate()) ServerPolicy.Clear();
        NativePanelsBridge.SyncRuntime(GameGate.InModule, GameGate.InGame, CX.Alloy.Renderer.On);
    }

    /// <summary>The live <c>CClientExoAppInternal</c>, walked in <c>UiHostRustService</c>, or null.</summary>
    internal static CClientExoAppInternal LiveInternal() => new(RustHost.UiHostLiveInternal());

    /// <summary>Effective glyph px the atlas is baked at: <c>ui.font × GUI scale</c>, or 0 before the first apply.</summary>
    private static float _appliedPx;
    private sealed class FontSyncState { public float AttemptedPx; }
    private static readonly FontSyncState _fontSync = new();

    private static float WantFontPx()
        => RustHost.UiHostWantFontPx(UiKnobs.Font.V, Metrics.GameUiScale, TextRig.MinFontPx, TextRig.AtlasMaxPx);

    /// <summary>Bake the shared atlas at <c>ui.font × GUI scale</c> and publish <see cref="Metrics.Scale"/> from it.</summary>
    private static void ApplyFont()
    {
        float px = WantFontPx();
        if (px == _appliedPx || px == _fontSync.AttemptedPx) return;
        _fontSync.AttemptedPx = px;
        float prevScale = Metrics.Scale;
        Metrics.Scale = px / Metrics.DesignFontPx;
        if (TextRig.SetFont(px)) { _appliedPx = px; return; }
        Metrics.Scale = prevScale;
        _log?.Always($"UiHostService: atlas bake refused at {px:0.#}px -- keeping {prevScale * Metrics.DesignFontPx:0.#}px");
    }

    /// <summary><c>ui.typeface</c>'s set: rebind <c>default</c> and re-bake (cold).</summary>
    internal static void ApplyTypeface() => TextRig.SetTypeface(FontRegistry.UiFace());

    private static volatile bool _typefaceAsked;

    /// <summary>A UI font row moved: <see cref="ApplyTypeface"/> on the next frame.</summary>
    internal static void AskTypeface() => _typefaceAsked = true;

    private static void TypefaceTick()
    {
        if (!_typefaceAsked) return;
        _typefaceAsked = false;
        ApplyTypeface();
    }

    /// <summary>Sync the engine's live GUI scale via <c>UiHostRustService</c> into <see cref="Metrics.GameUiScale"/>.</summary>
    private static void SyncUiScale() => Metrics.GameUiScale = RustHost.UiHostSyncGuiScale(Metrics.GameUiScale);
}
