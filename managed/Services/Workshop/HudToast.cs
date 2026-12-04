using System;
using System.Diagnostics;
using CX.Ui;

namespace CX.Services.Workshop;

internal enum ToastKind : byte
{
    Info = 0,
    Success = 1,
    Warn = 2,
    Error = 3,
}

/// <summary>
/// Non-blocking HUD toast stack anchored at bottom-right of the viewport, stacking upward.
/// Thread-safe <see cref="Push"/> (with 1.5 s burst coalescing) and zero-allocation <see cref="Emit"/>.
/// </summary>
internal static class HudToast
{
    internal const int MaxVisible = 4;
    private const double CoalesceSec = 1.5;
    private const double DefaultShortSec = 4.0;
    private const double DefaultLongSec = 5.5;
    private const float SlideInSec = 0.18f;
    private const float FadeOutSec = 0.45f;
    private const uint ErrorRgb = 0xEB4D47u; // not-an-offset: 24-bit RGB color

    private struct ToastSlot
    {
        public bool Active;
        public string Title;
        public string Detail;
        public string CountBadge;
        public ToastKind Kind;
        public long CreatedAt;
        public long LastPushedAt;
        public long ExpiresAt;
        public int Count;
        public float DisplayY;
        public bool HasDisplayY;
    }

    private sealed class ToastState
    {
        public readonly object Gate = new();
        public readonly ToastSlot[] Slots = new ToastSlot[MaxVisible];
        public readonly ToastSlot[] RenderCopy = new ToastSlot[MaxVisible];
        public int Count;
        public int RenderCount;
        public long LastRenderTick;
        public volatile bool HasActive;
        public Func<long> Clock = Stopwatch.GetTimestamp;
    }

    private static readonly ToastState _s = new();

    /// <summary>Clock source (Stopwatch ticks), swappable for deterministic SelfChecks.</summary>
    internal static Func<long> Clock
    {
        get => _s.Clock;
        set => _s.Clock = value;
    }

    internal static bool HasActive => _s.HasActive;

    internal static int ActiveCount
    {
        get
        {
            long now = Clock();
            lock (_s.Gate)
            {
                PruneExpiredLocked(now);
                return _s.Count;
            }
        }
    }

    internal static void Clear()
    {
        lock (_s.Gate)
        {
            for (int i = 0; i < MaxVisible; i++) _s.Slots[i] = default;
            _s.Count = 0;
            _s.RenderCount = 0;
            _s.LastRenderTick = 0;
            _s.HasActive = false;
        }
    }

    internal static void Push(string title, string detail = "", ToastKind kind = ToastKind.Info, double durationSec = 0)
    {
        if (string.IsNullOrEmpty(title)) return;
        string cleanDetail = detail ?? "";
        double sec = durationSec > 0 ? durationSec : (kind is ToastKind.Warn or ToastKind.Error ? DefaultLongSec : DefaultShortSec);
        long now = Clock();
        long freq = Stopwatch.Frequency;
        long coalesceTicks = (long)(CoalesceSec * freq);
        long durationTicks = (long)(sec * freq);
        long expiresAt = now + Math.Max(durationTicks, 1L);

        lock (_s.Gate)
        {
            PruneExpiredLocked(now);

            for (int i = 0; i < _s.Count; i++)
            {
                ref ToastSlot slot = ref _s.Slots[i];
                if (slot.Kind == kind
                    && string.Equals(slot.Title, title, StringComparison.Ordinal)
                    && string.Equals(slot.Detail, cleanDetail, StringComparison.Ordinal)
                    && now - slot.LastPushedAt <= coalesceTicks)
                {
                    slot.Count++;
                    slot.CountBadge = "x" + slot.Count.ToString();
                    slot.LastPushedAt = now;
                    slot.ExpiresAt = expiresAt;
                    _s.HasActive = true;
                    return;
                }
            }

            if (_s.Count >= MaxVisible)
            {
                for (int i = 1; i < MaxVisible; i++)
                    _s.Slots[i - 1] = _s.Slots[i];
                _s.Count = MaxVisible - 1;
            }

            _s.Slots[_s.Count++] = new ToastSlot
            {
                Active = true,
                Title = title,
                Detail = cleanDetail,
                CountBadge = "",
                Kind = kind,
                CreatedAt = now,
                LastPushedAt = now,
                ExpiresAt = expiresAt,
                Count = 1,
            };
            _s.HasActive = true;
        }
    }

    private static void PruneExpiredLocked(long now)
    {
        int write = 0;
        for (int i = 0; i < _s.Count; i++)
        {
            if (_s.Slots[i].ExpiresAt > now)
            {
                if (write != i) _s.Slots[write] = _s.Slots[i];
                write++;
            }
        }
        for (int i = write; i < _s.Count; i++) _s.Slots[i] = default;
        _s.Count = write;
        _s.HasActive = write > 0;
    }

    /// <summary>Emit visible toast cards into <paramref name="b"/> at bottom-right of <paramref name="vpW"/>x<paramref name="vpH"/>, stacking upward. Zero allocations.</summary>
    internal static void Emit(VertexBatch b, GlyphAtlas body, GlyphAtlas small, float vpW, float vpH, float scale)
    {
        if (vpW <= 0f || vpH <= 0f) return;
        float sc = scale < 1f ? 1f : scale;
        long now = Clock();
        long freq = Stopwatch.Frequency;
        float em = body.LineHeight > 0f ? body.LineHeight : 18f * sc;
        float margin = MathF.Round(18f * sc);
        float cardW = MathF.Round(Math.Clamp(vpW * 0.28f, 260f * sc, MathF.Min(420f * sc, vpW * 0.36f)));
        float padX = 0.65f * em;
        float padY = 0.48f * em;
        float gap = 0.55f * em;
        float stripeW = MathF.Round(3.5f * sc);
        float progH = MathF.Max(2f, MathF.Round(2.5f * sc));
        float smallLh = small.LineHeight > 0f ? small.LineHeight : em * 0.8f;

        int n;
        lock (_s.Gate)
        {
            PruneExpiredLocked(now);
            n = _s.Count;
            if (n == 0)
            {
                _s.LastRenderTick = now;
                _s.RenderCount = 0;
                return;
            }

            float dt = _s.LastRenderTick == 0 ? 0.016f : Math.Clamp((now - _s.LastRenderTick) / (float)freq, 0f, 0.1f);
            _s.LastRenderTick = now;
            float smooth = 1f - MathF.Exp(-14f * dt);

            float bottomCursor = vpH - margin;
            int renderIdx = 0;
            for (int i = n - 1; i >= 0; i--)
            {
                ref ToastSlot slot = ref _s.Slots[i];
                bool hasDetail = !string.IsNullOrEmpty(slot.Detail);
                float cardH = MathF.Round(padY * 2f + em + (hasDetail ? smallLh + 0.2f * em : 0f) + progH);
                float targetY = bottomCursor - cardH;
                if (!slot.HasDisplayY)
                {
                    slot.DisplayY = targetY;
                    slot.HasDisplayY = true;
                }
                else
                {
                    slot.DisplayY += (targetY - slot.DisplayY) * smooth;
                }

                _s.RenderCopy[renderIdx++] = slot;
                bottomCursor = targetY - gap;
            }
            _s.RenderCount = renderIdx;
        }

        float targetRight = vpW - margin;
        for (int i = 0; i < _s.RenderCount; i++)
        {
            ref readonly ToastSlot slot = ref _s.RenderCopy[i];
            double ageSec = Math.Max(0.0, (now - slot.CreatedAt) / (double)freq);
            double remainSec = Math.Max(0.0, (slot.ExpiresAt - now) / (double)freq);
            double totalSec = Math.Max(0.1, (slot.ExpiresAt - slot.CreatedAt) / (double)freq);

            float slideT = SlideInSec > 0f ? Math.Clamp((float)(ageSec / SlideInSec), 0f, 1f) : 1f;
            float inv = 1f - slideT;
            float eased = 1f - inv * inv * inv;
            float fadeOut = FadeOutSec > 0f ? Math.Clamp((float)(remainSec / FadeOutSec), 0f, 1f) : 1f;
            float alpha = eased * fadeOut;
            if (alpha <= 0.01f) continue;

            bool hasDetail = !string.IsNullOrEmpty(slot.Detail);
            float cardH = MathF.Round(padY * 2f + em + (hasDetail ? smallLh + 0.2f * em : 0f) + progH);
            float slideOffset = (1f - eased) * (cardW + margin);

            float x1 = targetRight + slideOffset;
            float x0 = x1 - cardW;
            float y0 = MathF.Round(slot.DisplayY);
            float y1 = y0 + cardH;
            if (y0 < margin) continue;

            uint accentRgb = AccentFor(slot.Kind);
            PanelChrome.Fill(b, x0, y0, x1, y1, PanelChrome.PanelBg, 0.92f * alpha);
            PanelChrome.Fill(b, x0, y0, x0 + stripeW, y1, accentRgb, 0.95f * alpha);
            PanelChrome.Outline(b, x0, y0, x1, y1, PanelChrome.Border, 0.85f * alpha);

            float progress = Math.Clamp((float)(remainSec / totalSec), 0f, 1f);
            float barRight = x0 + stripeW + (cardW - stripeW) * progress;
            PanelChrome.Fill(b, x0 + stripeW, y1 - progH, x1 - 1f, y1 - 1f, PanelChrome.HeaderBg, 0.55f * alpha);
            if (barRight > x0 + stripeW)
                PanelChrome.Fill(b, x0 + stripeW, y1 - progH, barRight, y1 - 1f, accentRgb, 0.85f * alpha);

            float textLeft = x0 + stripeW + padX;
            float textRight = x1 - padX;
            float titleClip = textRight;

            if (slot.Count > 1 && !string.IsNullOrEmpty(slot.CountBadge))
            {
                float badgePad = 0.35f * em;
                float bw = UiText.Measure(small, slot.CountBadge) + badgePad * 2f;
                float bx1 = textRight;
                float bx0 = bx1 - bw;
                float by0 = y0 + padY;
                float by1 = by0 + smallLh + 0.14f * em;
                PanelChrome.Fill(b, bx0, by0, bx1, by1, PanelChrome.CatBg, 0.95f * alpha);
                PanelChrome.Outline(b, bx0, by0, bx1, by1, accentRgb, 0.9f * alpha);
                UiText.Draw(b, small, slot.CountBadge, bx0 + badgePad, by0 + 0.06f * em + small.Ascent, PanelChrome.Hi, bx1, alpha);
                titleClip = bx0 - 0.35f * em;
            }

            float titleBase = y0 + padY + body.Ascent;
            UiText.Draw(b, body, slot.Title, textLeft, titleBase, PanelChrome.Hi, titleClip, alpha);

            if (hasDetail)
            {
                float detailBase = y0 + padY + em + 0.16f * em + small.Ascent;
                UiText.Draw(b, small, slot.Detail, textLeft, detailBase, PanelChrome.Tx2, textRight, alpha);
            }
        }
    }

    private static uint AccentFor(ToastKind kind) => kind switch
    {
        ToastKind.Success => PanelChrome.Ok,
        ToastKind.Warn => PanelChrome.Warn,
        ToastKind.Error => ErrorRgb,
        _ => PanelChrome.Accent2,
    };
}
