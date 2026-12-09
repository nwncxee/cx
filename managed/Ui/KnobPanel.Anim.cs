using System;
using System.Diagnostics;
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
        if (_animLastTick == 0 || now <= _animLastTick) _animDt = 0f;
        else _animDt = Math.Clamp((float)(now - _animLastTick) / Stopwatch.Frequency, 0f, AnimMaxDt);
        _animLastTick = now;

        bool smooth = _animDt > 0f && UiMotion.SmoothScroll;
        Cats.Smooth = smooth;
        SubCol.Smooth = smooth;
        List.Smooth = smooth;
        Cats.TickSmooth(_animDt);
        SubCol.TickSmooth(_animDt);
        List.TickSmooth(_animDt);

        float fadeSec = UiMotion.ScaleSec(ContentFadeSec);
        if (_contentAnimStart != 0 && now > _contentAnimStart && fadeSec > 0f)
        {
            float u = Math.Clamp((float)(now - _contentAnimStart) / (fadeSec * Stopwatch.Frequency), 0f, 1f);
            float ease = 1f - (1f - u) * (1f - u) * (1f - u);
            _contentAlpha = 0.35f + 0.65f * ease;
            _contentSlideY = (1f - ease) * ContentSlideEm * Em;
            if (u >= 1f) { _contentAnimStart = 0; _contentAlpha = 1f; _contentSlideY = 0f; }
        }
        else
        {
            _contentAnimStart = 0;
            _contentAlpha = 1f;
            _contentSlideY = 0f;
        }

        float navRate = UiMotion.ScaleRate(NavGlideRate);
        float navK = _animDt > 0f && navRate > 0f ? 1f - MathF.Exp(-navRate * _animDt) : 1f;
        if ((uint)Category < (uint)Categories.Length)
        {
            float targetCat = CatTop(Category);
            if (float.IsNaN(_catBarY) || _animDt <= 0f || navRate <= 0f || MathF.Abs(targetCat - _catBarY) < 0.5f) _catBarY = targetCat;
            else _catBarY += (targetCat - _catBarY) * navK;
        }
        if (SubFrac > 0f && (uint)Sub < (uint)_subs.Length)
        {
            float targetSub = NavTop(SubCol, Sub);
            if (float.IsNaN(_subBarY) || _animDt <= 0f || navRate <= 0f || MathF.Abs(targetSub - _subBarY) < 0.5f) _subBarY = targetSub;
            else _subBarY += (targetSub - _subBarY) * navK;
        }
        else _subBarY = float.NaN;

        if (HasAlloyDock)
        {
            bool on = AlloyKnobSource() is { V: true };
            float targetAlloy = on ? 1f : 0f;
            float toggleRate = UiMotion.ScaleRate(ToggleGlideRate);
            if (_alloyToggleT < 0f || _animDt <= 0f || toggleRate <= 0f) _alloyToggleT = targetAlloy;
            else
            {
                _alloyToggleT += (targetAlloy - _alloyToggleT) * (1f - MathF.Exp(-toggleRate * _animDt));
                if (MathF.Abs(targetAlloy - _alloyToggleT) < 0.01f) _alloyToggleT = targetAlloy;
            }
        }
    }

    /// <summary>Advance one toggle row's thumb interpolation toward its live <see cref="Row.On"/> state. Zero-alloc.</summary>
    private float StepToggle(Row r)
    {
        float target = r.On ? 1f : 0f;
        if (!r.AnimSeeded) { r.AnimT = target; r.AnimSeeded = true; return target; }
        float rate = UiMotion.ScaleRate(ToggleGlideRate);
        if (_animDt <= 0f || rate <= 0f) { r.AnimT = target; return target; }
        r.AnimT += (target - r.AnimT) * (1f - MathF.Exp(-rate * _animDt));
        if (MathF.Abs(target - r.AnimT) < 0.01f) r.AnimT = target;
        return r.AnimT;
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
