using System;
using CX.Alloy;
using CX.Engine;
using CX.Framework;

namespace CX.Ui;

/// <summary>The ONE loading screen is the engine's own <c>CGuiAreaLoadscreen</c> -- whatever layout, art and bar
/// position the module or server gives it -- drawn by Alloy through the GUI pass, from the area click to the
/// first world frame. A cover that stays longer shows its art as CX kept it (<see cref="GuiPassVk.ShowLoadPicture"/>).
/// Bar state, clamping and hooking live in <c>LoadBarRustService</c> / <c>cx_core::load_bar</c>.</summary>
internal static class LoadScreen
{
    /// <summary>What the lines and the bar stand on, <c>cx_core::ui::host::LOAD_ON_*</c>: CX's own backdrop, the engine's load screen
    /// while it shows its art, which has a bar, or that art as it was kept, without the bar.</summary>
    internal enum Backdrop : byte { Own, Game, Kept }

    /// <summary>The share of the bar the engine's own load phase owns; the bake hold fills the rest.</summary>
    internal const float EngineShare = 0.65f;
    private static uint CaptionRgb => Theme.Rgb(Role.Hi);
    private static uint SkipRgb => Theme.Rgb(Role.Tx2);
    private static uint BgRgb => Theme.Rgb(Role.PanelBg);   // opaque: a load screen covers the whole framebuffer

    private static readonly VertexBatch _fg = new(0f, 0f);
    private static string _caption = "";
    private static float _skipX0, _skipX1, _skipY0, _skipY1;
    private static float _bakedW, _bakedH, _bakedShown, _bakedScale;
    private static int _bakedEpoch = -1, _bakedTheme = -1;
    private static string? _bakedCaption;
    private static bool _bakedSkip;
    private static Backdrop _bakedOn;

    /// <summary>The live load screen's status bar, or zero when no load screen is up.</summary>
    internal static IntPtr Bar() => RustHost.LoadBarLiveBar();

    /// <summary>An engine load screen is on screen.</summary>
    internal static bool PanelUp => Bar() != IntPtr.Zero;

    /// <summary>The engine's load screen waits for the player to be in the area; once they are, it fades out.</summary>
    internal static bool Waiting
    {
        get
        {
            CClientExoAppInternal app = UiHostService.LiveInternal();
            if (app.IsNull) return false;
            CGuiAreaLoadscreen panel = app.Loadscreen;
            return !panel.IsNull && panel.WaitingForPlayer != 0;
        }
    }

    internal static float EngineStatus(IntPtr bar, float percent, bool holdCanFollow)
        => RustHost.LoadBarEngineStatus(bar, percent, holdCanFollow);

    internal static void BakeStep(float fraction, string caption, bool skipOpen)
    {
        _caption = caption;
        _ = RustHost.LoadBarBakeStep(fraction, skipOpen);
    }

    internal static void End()
    {
        RustHost.LoadBarEnd();
        _caption = "";
        _bakedCaption = null;
    }

    /// <summary>The skip line's hit box; false whenever no skip is offered. The hold's cover lifts on a click anywhere, so this is the layout's own check only.</summary>
    internal static bool HitSkip(float x, float y)
    {
        RustHost.LoadBarState(out _, out bool skipOpen, out _);
        return RustHost.LoadBarHitSkip(x, y, skipOpen, _skipX0, _skipX1, _skipY0, _skipY1);
    }

    /// <summary>The cover's share of the screen, at the present. With <paramref name="engineArt"/> the engine's
    /// own load screen is still showing its art and this adds the caption to it; without, this is the whole
    /// screen: that art as it was kept, or an opaque backdrop where none was, with the bar and the caption.</summary>
    internal static void Draw(bool engineArt, ExtenderLog? log)
    {
        float w = TextRig.ViewportW, h = TextRig.ViewportH;
        GlyphAtlas? atlas = TextRig.Atlas;
        if (w <= 0f || h <= 0f || atlas == null) return;
        RustHost.LoadBarState(out bool bake, out bool skipOpen, out float shown);
        if (!bake) return;
        Rebake(atlas, w, h, engineArt ? Backdrop.Game : GuiPassVk.ShowLoadPicture(log) ? Backdrop.Kept : Backdrop.Own, skipOpen, shown);
        TextRig.DrawBatch(_fg.AsSpan(), _fg.VertexCount);
    }

    /// <summary>Two centred lines on the kept art, or on CX's backdrop: what a blocking shader compile puts up when no engine load
    /// screen is on screen.</summary>
    internal static void Notice(string caption, string sub, ExtenderLog? log)
    {
        float w = TextRig.ViewportW, h = TextRig.ViewportH;
        GlyphAtlas? atlas = TextRig.Atlas;
        if (w <= 0f || h <= 0f || atlas == null) return;
        Backdrop on = GuiPassVk.ShowLoadPicture(log) ? Backdrop.Kept : Backdrop.Own;
        RustLoadScreenLayout lay = RustHost.UiHostLoadScreenLayout(w, h, Metrics.Scale, atlas.LineHeight, atlas.Ascent, 0f, (byte)on, true);
        _fg.Reset(atlas.SolidU, atlas.SolidV);
        if (on == Backdrop.Own) PanelChrome.Fill(_fg, 0f, 0f, w, h, BgRgb);
        _fg.Outline = lay.Outline;
        UiText.Draw(_fg, atlas, caption, (w - UiText.Measure(atlas, caption)) * 0.5f, lay.CaptionY, CaptionRgb, w);
        UiText.Draw(_fg, atlas, sub, (w - UiText.Measure(atlas, sub)) * 0.5f, lay.SkipY, SkipRgb, w);
        TextRig.DrawBatch(_fg.AsSpan(), _fg.VertexCount);
        _bakedCaption = null;
    }

    private static void Rebake(GlyphAtlas atlas, float w, float h, Backdrop on, bool skipOpen, float shown)
    {
        if (_bakedW == w && _bakedH == h && _bakedShown == shown && _bakedScale == Metrics.Scale && _bakedOn == on
            && ReferenceEquals(_bakedCaption, _caption) && _bakedSkip == skipOpen && _bakedEpoch == TextRig.AtlasEpoch
            && _bakedTheme == Theme.Epoch)
            return;
        _bakedW = w; _bakedH = h; _bakedShown = shown; _bakedScale = Metrics.Scale; _bakedOn = on;
        _bakedCaption = _caption; _bakedSkip = skipOpen; _bakedEpoch = TextRig.AtlasEpoch; _bakedTheme = Theme.Epoch;

        _fg.Reset(atlas.SolidU, atlas.SolidV);
        const string skip = "Press any key to continue";
        float sw = skipOpen ? UiText.Measure(atlas, skip) : 0f;
        RustLoadScreenLayout lay = RustHost.UiHostLoadScreenLayout(
            w, h, Metrics.Scale, atlas.LineHeight, atlas.Ascent, sw, (byte)on, skipOpen);
        if (on == Backdrop.Own) PanelChrome.Fill(_fg, 0f, 0f, w, h, BgRgb);
        if (on != Backdrop.Game)
        {
            PanelChrome.Fill(_fg, lay.BarX0, lay.BarY0, lay.BarX0 + lay.BarW, lay.BarY0 + lay.BarH, Theme.Rgb(Role.Track));
            PanelChrome.Fill(_fg, lay.BarX0, lay.BarY0, lay.BarX0 + lay.BarW * shown, lay.BarY0 + lay.BarH, Theme.Rgb(Role.Accent));
        }
        _fg.Outline = lay.Outline;
        UiText.Draw(_fg, atlas, _caption, (w - UiText.Measure(atlas, _caption)) * 0.5f, lay.CaptionY, CaptionRgb, w);
        if (skipOpen)
        {
            UiText.Draw(_fg, atlas, skip, (w - sw) * 0.5f, lay.SkipY, SkipRgb, w);
            _skipX0 = lay.SkipX0; _skipX1 = lay.SkipX1; _skipY0 = lay.SkipY0; _skipY1 = lay.SkipY1;
        }
    }

    internal static float Combine(float engine01, float bake01, bool engineRan, bool bakePhase)
        => RustHost.LoadBarCombine(engine01, bake01, engineRan, bakePhase);

    internal static float Advance(float shown, float target) => RustHost.LoadBarAdvance(shown, target);

    /// <summary>Headless: the combined mapping and the monotonic latch.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "LoadScreen.SelfCheck");
        check.Expect(EngineShare is > 0f and < 1f, "the engine's share of the bar must leave room for the bake phase");
        check.Expect(Combine(0f, 0f, false, false) == 0f, "an untouched load starts the bar at zero");
        check.Expect(Combine(1f, 0f, true, false) == EngineShare, "the engine phase ends exactly at its share");
        check.Expect(Combine(1f, 0f, true, true) == EngineShare, "the handover into the bake phase does not move the bar");
        check.Expect(Combine(0.5f, 1f, true, true) == 1f, "a finished bake fills the bar whatever the engine term says");
        check.Expect(Combine(0f, 0.5f, false, true) == 0.5f, "a bake with no engine phase behind it owns the whole bar");
        check.Expect(Combine(2f, -1f, true, true) == EngineShare, "out-of-range sources are clamped, not wrapped");
        check.Expect(Advance(0.4f, 0.2f) == 0.4f, "the bar never walks backwards");
        check.Expect(Advance(0.4f, 0.6f) == 0.6f, "...but it does follow forwards");
        float prev = 0f;
        for (int i = 0; i <= 10; i++) prev = Advance(prev, Combine(i / 10f, 0f, true, false));
        for (int i = 0; i <= 10; i++)
        {
            float next = Advance(prev, Combine(1f, i / 10f, true, true));
            check.Expect(next >= prev, "the engine -> bake walk is monotonic at every step");
            prev = next;
        }
        check.Expect(prev == 1f, "the walk ends full");
        check.Expect(EngineStatus(IntPtr.Zero, 42f, true) == 42f, "a bar that is not the load screen's is never touched");
        check.Expect(RustHost.LoadPictureAbiMatches, "the kept loading picture's state is Rust's size");
        log.Info(check.Ok ? "LoadScreen.SelfCheck: passed" : "LoadScreen.SelfCheck: FAILED");
    }
}
