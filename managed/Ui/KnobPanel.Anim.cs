using System;
using System.Diagnostics;
using CX.Framework;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

/// <summary>Mild, zero-alloc per-frame animations for <see cref="KnobPanel"/>: smooth wheel scroll glide, sliding
/// toggle pills with colour interpolation, gliding category/submenu accent bars, and a subtle fade+settle when
/// switching sections. All driven from <see cref="KnobPanel.Clock"/> so self-checks stay deterministic.</summary>
public sealed partial class KnobPanel
{
    private const float AnimMaxDt = 0.05f;
    private const float NavGlideRate = 24f;
    private const float ToggleGlideRate = 22f;
    private const float ContentFadeSec = 0.11f;
    private const float ContentSlideEm = 0.25f;

    private long _animLastTick;
    private float _animDt;
    private long _contentAnimStart;
    private float _contentAlpha = 1f, _contentSlideY;
    private float _catBarY = float.NaN, _subBarY = float.NaN;
    private float _alloyToggleT = -1f;

    /// <summary>Reset animation state on open/close so the first frame starts settled cleanly.</summary>
    private void ResetAnim()
    {
        _animLastTick = Clock();
        _animDt = 0f;
        _contentAnimStart = 0;
        _contentAlpha = 1f;
        _contentSlideY = 0f;
        _catBarY = float.NaN;
        _subBarY = float.NaN;
        _alloyToggleT = -1f;
        Cats.Smooth = false;
        SubCol.Smooth = false;
        List.Smooth = false;
        Cats.SnapSmooth();
        SubCol.SnapSmooth();
        List.SnapSmooth();
    }

    /// <summary>Start the subtle section-change fade + vertical settle on the row column.</summary>
    private void TriggerContentAnim() => _contentAnimStart = Clock();

    /// <summary>Advance all panel animations for the current frame. Zero-alloc: safe on the render thread.</summary>
    private void StepAnim()
    {
        long now = Clock();
        bool hasCat = (uint)Category < (uint)Categories.Length;
        float targetCat = hasCat ? CatTop(Category) : 0f;
        bool hasSub = SubFrac > 0f && (uint)Sub < (uint)_subs.Length;
        float targetSub = hasSub ? NavTop(SubCol, Sub) : 0f;
        bool hasDock = HasAlloyDock;
        bool alloyOn = hasDock && AlloyKnobSource() is { V: true };

        RustKpAnimStepOut step = RustHost.KpAnimStep(
            now, _animLastTick, Stopwatch.Frequency,
            UiMotion.SmoothScroll, _contentAnimStart, UiMotion.ScaleSec(ContentFadeSec), Em,
            UiMotion.ScaleRate(NavGlideRate), hasCat, targetCat, _catBarY,
            hasSub, targetSub, _subBarY,
            hasDock, alloyOn, _alloyToggleT, UiMotion.ScaleRate(ToggleGlideRate));

        _animLastTick = now;
        _animDt = step.Dt;
        bool smooth = step.SmoothActive != 0;
        Cats.Smooth = smooth;
        SubCol.Smooth = smooth;
        List.Smooth = smooth;
        Cats.TickSmooth(_animDt);
        SubCol.TickSmooth(_animDt);
        List.TickSmooth(_animDt);

        if (step.ContentDone != 0) _contentAnimStart = 0;
        _contentAlpha = step.ContentAlpha;
        _contentSlideY = step.ContentSlideY;
        _catBarY = step.CatBarY;
        _subBarY = step.SubBarY;
        _alloyToggleT = step.AlloyToggleT;
    }

    /// <summary>Advance one toggle row's thumb interpolation toward its live <see cref="Row.On"/> state. Zero-alloc.</summary>
    private float StepToggle(Row r)
    {
        float rate = UiMotion.ScaleRate(ToggleGlideRate);
        float next = RustHost.KpAnimToggleStep(r.AnimSeeded, r.AnimT, r.On, _animDt, rate);
        r.AnimT = next;
        r.AnimSeeded = true;
        return next;
    }

    /// <summary>Draw a solid rectangle linearly blended between two themed chrome colours. Zero-alloc.</summary>
    private static void FillLerp(VertexBatch b, float x0, float y0, float x1, float y1, ChromeCol a, ChromeCol c, float t, float alpha = 1f)
    {
        var ca = C(a); var cc = C(c);
        float r = ca.r + (cc.r - ca.r) * t;
        float g = ca.g + (cc.g - ca.g) * t;
        float bl = ca.b + (cc.b - ca.b) * t;
        float al = (ca.a + (cc.a - ca.a) * t) * alpha;
        b.Rect(x0, y0, x1, y1, r, g, bl, al);
    }

    /// <summary>Draw a 1 px frame linearly blended between two themed chrome colours. Zero-alloc.</summary>
    private static void OutlineLerp(VertexBatch b, float x0, float y0, float x1, float y1, ChromeCol a, ChromeCol c, float t, float alpha = 1f)
    {
        FillLerp(b, x0, y0, x1, y0 + 1f, a, c, t, alpha);
        FillLerp(b, x0, y1 - 1f, x1, y1, a, c, t, alpha);
        if (y1 - y0 > 2f)
        {
            FillLerp(b, x0, y0 + 1f, x0 + 1f, y1 - 1f, a, c, t, alpha);
            FillLerp(b, x1 - 1f, y0 + 1f, x1, y1 - 1f, a, c, t, alpha);
        }
    }
}
