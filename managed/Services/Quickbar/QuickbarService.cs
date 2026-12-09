using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Services.Chat;
using CX.Services.Chat.Render;
using CX.Ui;

namespace CX.Services.Quickbar;

/// <summary>
/// Quickbar chrome: replaces <c>CPanelQuickBar::Reposition</c> to fix centring, suppress the buggy
/// <c>GUI_QBAR_ENDS</c> model and draw full-width background bars, emitting <see cref="RenderFrame"/>s that
/// <see cref="ChatService"/> draws alongside chat -- no second SwapBuffers hook. The replacement stands even with
/// <c>quickbar.enabled</c> off: the engine body attaches <c>GUI_QBAR_ENDS</c> past 800 px and never clears the flag.
/// </summary>
public sealed unsafe partial class QuickbarService : IExtenderService
{
    private static ExtenderLog? _log;

    private static readonly IntPtr _appMgr = Native.Sym(SymbolMap.AppManager);

    private static float _guiScale = 1f;
    /// <summary>The snapping values the chrome was last built for (the grid overlay draws them).</summary>
    private static bool _gridOn;
    private static int _gridPx;

    // Compass hide/show engine calls.
    private static bool _compassApplied = true;

    private static volatile RenderFrame[] _extraFrames = Array.Empty<RenderFrame>();
    private static VertexBatch? _bandBatch;
    /// <summary>Extra frames this service wants drawn (the band under chat).</summary>
    public static RenderFrame[] ExtraFrames => _extraFrames;

    /// <summary>A layout knob moved (the master, align, bars, hidden): the next in-game tick repositions the
    /// quickbar and rebuilds the chrome. Cold, the setter's thread; the tick is the one place engine pointers are walked.</summary>
    internal static void LayoutChanged() => RustHost.QuickbarMarkDirty();

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        UiCategory.Declare();   // the UI groups declare in panel order whether or not the hook arms
        SelfCheckGuard.Run("QuickbarService", log, () =>
        {
            QuickbarLayout.SelfCheck(log);
            QuickbarNative.SelfCheck(log);
            SelfCheck(log);
        });
        // Stand down as a UNIT: every knob here ends in one of these three symbols, so a build
        // that resolves none of them would offer rows whose every control silently does nothing.
        // Not OS-gated -- gated on the symbols, so the Windows anchors landing is all it takes to switch on.
        byte wired = RustHost.QuickbarInitReposition(hooks, (nuint)(delegate* unmanaged[Cdecl]<float>)&OnRustGameUiScale);
        if (wired != 3)
        {
            string missing = ((wired & 1) == 0 ? "CPanelQuickBar::Reposition " : "")
                           + ((wired & 2) == 0 ? "CGuiPanel::SetPositionScreen " : "");
            log.Always($"QuickbarService: standing down as a unit -- no anchor for {missing}" +
                       "(docs/windows-symbols.md); the quickbar rows answer instead of acting");
            QuickbarKnobs.G.Status = () => $"unavailable on this client: no anchor for {missing.Trim()}";
            QuickbarKnobs.G.PanelStatus = static () => "This version of the game gives CX no way to reach the quickbar, "
                                                     + "so these rows do nothing and the stock HUD is what you see.";
            return;
        }
        log.Info("QuickbarService: Reposition hook installed");
        InitCx(log, hooks);

        // A framework Window so the frame host runs the per-frame tick whether or not the chatbox is up. The
        // chrome itself still draws through ChatService's frame list; the tick is the viewport/scale edges, the
        // snapping knobs and the compass.
        _window = new Window(0, 0, 0, 0)
        {
            Focusable = false,
            DrawContent = () => { if (GameGate.InGame) Tick(Metrics.GameUiScale); else Sleep(); },
        };
    }

    private static Window? _window;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static float OnRustGameUiScale() => Metrics.GameUiScale;

    internal static float EffectiveScale(float guiScale)
        => RustHost.QuickbarEffectiveScale(guiScale);

    internal static int AlignedGuiX(int vpW, float guiScale, bool enabled, QbarAlign align)
        => RustHost.QuickbarAlignedGuiX(vpW, guiScale, enabled, (int)align);

    internal static (float X, float Y, float W, float H) ScreenRect(int vpW, int vpH, float guiScale, bool enabled, QbarAlign align)
        => RustHost.QuickbarScreenRect(vpW, vpH, guiScale, enabled, (int)align);

    /// <summary>The in-game frame tick (this window's content-draw): refresh viewport, apply the snapping knobs,
    /// the compass, and -- when a knob or the viewport moved -- reposition the quickbar and rebuild the chrome.</summary>
    private static void Tick(float guiScale)
    {
        RustHost.QuickbarRefreshViewport(out int vpW, out int vpH);

        if (System.Math.Abs(guiScale - _guiScale) > 0.001f) { _guiScale = guiScale; RustHost.QuickbarMarkDirty(); }

        ApplyCompass();

        bool gridOn = GridShown; int gridPx = UiKnobs.GridPx.V;
        if (gridOn != _gridOn || gridPx != _gridPx) { _gridOn = gridOn; _gridPx = gridPx; RustHost.QuickbarMarkDirty(); }
        if (UiKnobs.Snap.V && gridPx > 0)
        {
            Chat.Core.ChatWindow.SnapPx = gridPx;
            Chat.Core.ChatWindow.SnapCX = vpW / 2f;
            Chat.Core.ChatWindow.SnapCY = vpH / 2f;
        }
        else
        {
            Chat.Core.ChatWindow.SnapPx = 0;
        }

        if (UiKnobs.EdgeSnap.V && vpW > 0)
        {
            Chat.Core.ChatWindow.EdgeThresh = Chat.Core.ChatWindow.EdgeMagnet;
            Chat.Core.ChatWindow.EdgeVpW = vpW;
            Chat.Core.ChatWindow.EdgeVpH = vpH;
        }
        else
        {
            Chat.Core.ChatWindow.EdgeThresh = 0;
        }

        if (RustHost.QuickbarTakeDirty()) { RepositionQuickbar(); RebuildChrome(); ChatService.RequestRebuild(); }
    }

    private sealed class GridPlacingState
    {
        public readonly List<Func<bool>> Sources = new();
    }

    private static readonly GridPlacingState _placing = new();

    /// <summary>Register a zero-alloc placement-state predicate (e.g. Map, Minimap, Spellbook, Quickcast) so the
    /// alignment grid draws whenever that window is being moved or resized.</summary>
    internal static void RegisterPlacingSource(Func<bool> placing)
    {
        if (placing != null && !_placing.Sources.Contains(placing))
            _placing.Sources.Add(placing);
    }

    private static bool AnyExtraPlacing()
    {
        List<Func<bool>> list = _placing.Sources;
        for (int i = 0; i < list.Count; i++)
            if (list[i]()) return true;
        return false;
    }

    /// <summary>True when the snap grid draws over the screen.</summary>
    internal static bool GridShown => UiKnobs.Snap.V && UiKnobs.GridPx.V > 0
        && (Chat.ChatService.AnyWindowPlacing() || Dialog.DialogService.Placing
            || Inventory.InventoryService.Placing || Map.MapService.Placing
            || Spellbook.SpellbookService.Placing || Placing || AnyExtraPlacing());

    /// <summary>Go dormant off-module.</summary>
    private static void Sleep()
    {
        _compassApplied = true;
        _extraFrames = Array.Empty<RenderFrame>();
        Chat.Core.ChatWindow.SnapPx = 0;
        Chat.Core.ChatWindow.EdgeThresh = 0;
        QuickbarNative.ClearSpellCache();
    }

    /// <summary>The quickbar rect for window snapping: the CX bar's, or the stock button bar at the active GUI scale.
    /// False when hidden or the viewport isn't known yet.</summary>
    public static bool SnapRectOut(out (float X, float Y, float W, float H) r)
    {
        if (CxActive) return CxRect(out r);
        RustHost.QuickbarViewport(out int vpW, out int vpH);
        if ((QuickbarKnobs.Enabled.V && QuickbarKnobs.Hidden.V) || vpW <= 0 || vpH <= 0) { r = default; return false; }
        r = ScreenRect(vpW, vpH, Metrics.GameUiScale, QuickbarKnobs.Enabled.V, QuickbarKnobs.Alignment);
        return true;
    }

    /// <summary>Apply compass visibility to the engine. Edge-triggered: only calls Hide/Show when the
    /// state changes (not every frame). Under an off master the row is inert: the stock compass shows.</summary>
    private static void ApplyCompass()
    {
        bool want = QuickbarKnobs.Compass.V || !QuickbarKnobs.Enabled.V;
        if (want == _compassApplied) return;
        CGuiInGame gui = LiveGuiInGame();
        if (gui.IsNull) return;
        _compassApplied = want;
        if (!want && EngineFn.HideCompass != null) gui.HideCompass();
        else if (want && EngineFn.ShowCompass != null) gui.ShowCompass();
    }

    /// <summary>Rebuild the chrome vertex batch: full-width band (if bars on and quickbar visible) and the
    /// snapping grid overlay.</summary>
    private static void RebuildChrome()
    {
        GlyphAtlas? atlas = TextRig.Atlas;
        RustHost.QuickbarViewport(out int vpW, out int vpH);
        if (atlas == null || vpW <= 0 || vpH <= 0)
        {
            _extraFrames = Array.Empty<RenderFrame>();
            return;
        }

        VertexBatch b = _bandBatch ??= new VertexBatch(0, 0);
        b.Reset(atlas.SolidU, atlas.SolidV);

        if (QuickbarKnobs.Enabled.V && QuickbarKnobs.Bars.V && !QuickbarKnobs.Hidden.V && !CxActive)
        {
            var (qX, qY, qW, _) = ScreenRect(vpW, vpH, Metrics.GameUiScale, true, QuickbarKnobs.Alignment);

            const float barR = 0f, barG = 0f, barB = 0f, barA = 0.55f;
            if (qX > 0f)
                b.Rect(0f, qY, qX, (float)vpH, barR, barG, barB, barA);
            if (qX + qW < vpW)
                b.Rect(qX + qW, qY, (float)vpW, (float)vpH, barR, barG, barB, barA);
        }

        if (_gridOn && _gridPx > 0)
        {
            int gp = _gridPx;
            float cx = vpW / 2f, cy = vpH / 2f;
            for (float lx = cx % gp; lx < vpW; lx += gp)
            {
                bool ctr = System.Math.Abs(lx - cx) < 1f;
                b.Rect(lx, 0, lx + 1, vpH, ctr ? 0.8f : 0f, 0f, 0f, ctr ? 0.4f : 0.3f);
            }
            for (float ly = cy % gp; ly < vpH; ly += gp)
            {
                bool ctr = System.Math.Abs(ly - cy) < 1f;
                b.Rect(0, ly, vpW, ly + 1, ctr ? 0.8f : 0f, 0f, 0f, ctr ? 0.4f : 0.3f);
            }
        }

        int vc = b.VertexCount;
        _extraFrames = vc > 0
            ? new[] { new RenderFrame { Verts = b.ToArray(), Count = vc, BodyStart = vc, BodyEnd = vc } }
            : Array.Empty<RenderFrame>();
    }

    private static void RepositionQuickbar()
        => RustHost.QuickbarRepositionLive(Metrics.GameUiScale);

    /// <summary>Walk to CGuiInGame* (the in-game GUI container). Used for quickbar + compass.</summary>
    private static CGuiInGame LiveGuiInGame()
    {
        if (_appMgr == IntPtr.Zero) return default;
        IntPtr mgr = *(IntPtr*)_appMgr;
        if (mgr == IntPtr.Zero) return default;
        IntPtr app = *(IntPtr*)mgr;
        if (app == IntPtr.Zero) return default;
        CClientExoAppInternal intern = new CClientExoApp(app).Internal;
        if (intern.IsNull) return default;
        return intern.InGameGui;
    }

    private static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "QuickbarService.SelfCheck");
        static bool Near((float X, float Y, float W, float H) a, (float X, float Y, float W, float H) b) =>
            System.MathF.Abs(a.X - b.X) < 0.01f && System.MathF.Abs(a.Y - b.Y) < 0.01f
            && System.MathF.Abs(a.W - b.W) < 0.01f && System.MathF.Abs(a.H - b.H) < 0.01f;
        // Scale 1.0 (and within 0.09 epsilon): unscaled 800x36 at bottom edges.
        var c1 = ScreenRect(1920, 1080, 1.05f, true, QbarAlign.Center);
        check.Expect(EffectiveScale(1.05f) == 1f && c1 == (560f, 1044f, 800f, 36f), $"within 0.09 epsilon stays 1x ({c1})");
        check.Expect(AlignedGuiX(1920, 1f, true, QbarAlign.Left) == 0 && AlignedGuiX(1920, 1f, true, QbarAlign.Right) == 1120, "1x L/R alignment");
        // Scale 2.0 on 1920x1080: camera x-offset = 480; Left sits at screen x=0 (gui=480), Right ends at 1920 (gui=640).
        check.Expect(AlignedGuiX(1920, 2f, true, QbarAlign.Left) == 480 && ScreenRect(1920, 1080, 2f, true, QbarAlign.Left) == (0f, 1008f, 1600f, 72f), "2x Left lands flush at screen x=0");
        check.Expect(AlignedGuiX(1920, 2f, true, QbarAlign.Right) == 640 && ScreenRect(1920, 1080, 2f, true, QbarAlign.Right) == (320f, 1008f, 1600f, 72f), "2x Right ends flush at screen x=1920");
        check.Expect(AlignedGuiX(1920, 2f, true, QbarAlign.Center) == 560 && ScreenRect(1920, 1080, 2f, true, QbarAlign.Center) == (160f, 1008f, 1600f, 72f), "2x Center is 1600x72 centered");
        // Scale 3.0 on 3840x2160: camera x-offset = 1280; L/C/R all exact.
        var l3 = ScreenRect(3840, 2160, 3f, true, QbarAlign.Left);
        var c3 = ScreenRect(3840, 2160, 3f, true, QbarAlign.Center);
        var r3 = ScreenRect(3840, 2160, 3f, true, QbarAlign.Right);
        check.Expect(Near(l3, (0f, 2052f, 2400f, 108f)) && Near(c3, (720f, 2052f, 2400f, 108f)) && Near(r3, (1440f, 2052f, 2400f, 108f)), $"3x 4K L/C/R ({l3}, {c3}, {r3})");
        if (check.Ok) log.Info("QuickbarService.SelfCheck: passed");
    }
}
