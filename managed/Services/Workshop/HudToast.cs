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
        public long Id;
        public string Title;
        public string Detail;
        public string CountBadge;
        public ToastKind Kind;
        public long CreatedAt;
        public long LastPushedAt;
        public long ExpiresAt;
        public long DurationTicks;
        public int Count;
        public float DisplayY;
        public bool HasDisplayY;
    }

    private struct DrawnHit
    {
        public float X0, Y0, X1, Y1;
        public long Id;
    }

    private sealed class ToastState
    {
        public readonly object Gate = new();
        public readonly ToastSlot[] Slots = new ToastSlot[MaxVisible];
        public readonly ToastSlot[] RenderCopy = new ToastSlot[MaxVisible];
        public readonly DrawnHit[] Hits = new DrawnHit[MaxVisible];
        public int Count;
        public int RenderCount;
        public int HitCount;
        public long NextId;
        public long HoverId;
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
            for (int i = 0; i < MaxVisible; i++)
            {
                _s.Slots[i] = default;
                _s.Hits[i] = default;
            }
            _s.Count = 0;
            _s.RenderCount = 0;
            _s.HitCount = 0;
            _s.HoverId = 0;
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
        long durationTicks = Math.Max((long)(sec * freq), 1L);
        long expiresAt = now + durationTicks;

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
                    slot.DurationTicks = durationTicks;
                    slot.ExpiresAt = expiresAt;
                    _s.HasActive = true;
                    return;
                }
            }

            if (_s.Count >= MaxVisible)
            {
                for (int i = 1; i < MaxVisible; i++)
                    _s.Slots[i - 1] = _s.Slots[i];
                _s.Slots[MaxVisible - 1] = default;
                _s.Count = MaxVisible - 1;
                PruneHitsLocked();
            }

            _s.Slots[_s.Count++] = new ToastSlot
            {
                Id = ++_s.NextId,
                Title = title,
                Detail = cleanDetail,
                CountBadge = "",
                Kind = kind,
                CreatedAt = now,
                LastPushedAt = now,
                ExpiresAt = expiresAt,
                DurationTicks = durationTicks,
                Count = 1,
            };
            _s.HasActive = true;
        }
    }

    internal static bool Contains(float mx, float my)
    {
        if (!_s.HasActive) return false;
        long now = Clock();
        lock (_s.Gate)
        {
            PruneExpiredLocked(now);
            return HitIndexLocked(mx, my) >= 0;
        }
    }

    internal static bool HoverAt(float mx, float my)
    {
        long now = Clock();
        lock (_s.Gate)
        {
            PruneExpiredLocked(now);
            if (!_s.HasActive)
            {
                _s.HoverId = 0;
                return false;
            }
            int hit = HitIndexLocked(mx, my);
            long id = hit >= 0 ? _s.Hits[hit].Id : 0;
            _s.HoverId = id;
            return id != 0;
        }
    }

    internal static bool DismissAt(float mx, float my)
    {
        if (!_s.HasActive) return false;
        long now = Clock();
        lock (_s.Gate)
        {
            PruneExpiredLocked(now);
            int hit = HitIndexLocked(mx, my);
            if (hit < 0) return false;
            long id = _s.Hits[hit].Id;

            int write = 0;
            bool removed = false;
            for (int i = 0; i < _s.Count; i++)
            {
                if (_s.Slots[i].Id != id)
                {
                    if (write != i) _s.Slots[write] = _s.Slots[i];
                    write++;
                }
                else
                {
                    removed = true;
                }
            }
            for (int i = write; i < _s.Count; i++) _s.Slots[i] = default;
            _s.Count = write;
            _s.HasActive = write > 0;

            PruneHitsLocked();
            return removed;
        }
    }

    private static int HitIndexLocked(float mx, float my)
    {
        for (int i = 0; i < _s.HitCount; i++)
        {
            ref readonly DrawnHit h = ref _s.Hits[i];
            if (mx >= h.X0 && mx < h.X1 && my >= h.Y0 && my < h.Y1)
                return i;
        }
        return -1;
    }

    private static void PruneExpiredLocked(long now)
    {
        int prev = _s.Count;
        int write = 0;
        for (int i = 0; i < prev; i++)
        {
            if (_s.Slots[i].ExpiresAt > now)
            {
                if (write != i) _s.Slots[write] = _s.Slots[i];
                write++;
            }
        }
        for (int i = write; i < prev; i++) _s.Slots[i] = default;
        _s.Count = write;
        _s.HasActive = write > 0;
        if (write != prev) PruneHitsLocked();
    }

    private static void PruneHitsLocked()
    {
        if (_s.Count == 0)
        {
            for (int i = 0; i < _s.HitCount; i++) _s.Hits[i] = default;
            _s.HitCount = 0;
            _s.HoverId = 0;
            return;
        }

        int write = 0;
        for (int i = 0; i < _s.HitCount; i++)
        {
            long id = _s.Hits[i].Id;
            if (HasLiveSlotLocked(id))
            {
                if (write != i) _s.Hits[write] = _s.Hits[i];
                write++;
            }
        }
        for (int i = write; i < _s.HitCount; i++) _s.Hits[i] = default;
        _s.HitCount = write;
        if (_s.HoverId != 0 && !HasLiveSlotLocked(_s.HoverId))
            _s.HoverId = 0;
    }

    private static bool HasLiveSlotLocked(long id)
    {
        for (int i = 0; i < _s.Count; i++)
            if (_s.Slots[i].Id == id) return true;
        return false;
    }

    /// <summary>Emit visible toast cards into <paramref name="b"/> at bottom-right of <paramref name="vpW"/>x<paramref name="vpH"/>, stacking upward. Zero allocations.</summary>
    internal static void Emit(VertexBatch b, GlyphAtlas body, GlyphAtlas small, float vpW, float vpH, float scale, Skin? skin = UiChrome.FlatOnly)
    {
        if (vpW <= 0f || vpH <= 0f) return;
        float sc = scale < 1f ? 1f : scale;
        long now = Clock();
        long freq = Stopwatch.Frequency;
        float slideSec = UiMotion.ScaleSec(SlideInSec);
        float fadeSec = UiMotion.ScaleSec(FadeOutSec);
        float em = body.LineHeight > 0f ? body.LineHeight : 18f * sc;
        float margin = MathF.Round(18f * sc);
        float maxW = MathF.Max(1f, MathF.Min(420f * sc, MathF.Min(vpW * 0.36f, vpW - 2f * margin)));
        float minW = MathF.Min(260f * sc, maxW);
        float cardW = MathF.Round(Math.Clamp(vpW * 0.28f, minW, maxW));
        float padX = 0.65f * em;
        float padY = 0.48f * em;
        float gap = 0.55f * em;
        float stripeW = MathF.Round(3.5f * sc);
        float progH = MathF.Max(2f, MathF.Round(2.5f * sc));
        float smallLh = small.LineHeight > 0f ? small.LineHeight : em * 0.8f;

        int n;
        int renderCount;
        long hoverId;
        float targetRight = vpW - margin;
        lock (_s.Gate)
        {
            PruneExpiredLocked(now);
            n = _s.Count;
            if (n == 0)
            {
                _s.LastRenderTick = now;
                System.Threading.Volatile.Write(ref _s.RenderCount, 0);
                _s.HitCount = 0;
                _s.HoverId = 0;
                return;
            }

            float dt = _s.LastRenderTick == 0 ? 0.016f : Math.Clamp((now - _s.LastRenderTick) / (float)freq, 0f, 0.1f);
            _s.LastRenderTick = now;
            float smoothRate = UiMotion.ScaleRate(14f);
            float smooth = smoothRate <= 0f ? 1f : 1f - MathF.Exp(-smoothRate * dt);

            float bottomCursor = vpH - margin;
            int renderIdx = 0;
            int hitIdx = 0;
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

                double ageSec = Math.Max(0.0, (now - slot.CreatedAt) / (double)freq);
                double remainSec = Math.Max(0.0, (slot.ExpiresAt - now) / (double)freq);
                float slideT = slideSec > 0f ? Math.Clamp((float)(ageSec / slideSec), 0f, 1f) : 1f;
                float inv = 1f - slideT;
                float eased = 1f - inv * inv * inv;
                float fadeOut = fadeSec > 0f ? Math.Clamp((float)(remainSec / fadeSec), 0f, 1f) : 1f;
                float alpha = eased * fadeOut;
                float hy0 = MathF.Round(slot.DisplayY);
                if (alpha > 0.01f && hy0 >= margin)
                {
                    float slideOffset = (1f - eased) * (cardW + margin);
                    float hx1 = targetRight + slideOffset;
                    _s.Hits[hitIdx++] = new DrawnHit { X0 = hx1 - cardW, Y0 = hy0, X1 = hx1, Y1 = hy0 + cardH, Id = slot.Id };
                }

                _s.RenderCopy[renderIdx++] = slot;
                bottomCursor = targetY - gap;
            }
            System.Threading.Volatile.Write(ref _s.RenderCount, renderIdx);
            renderCount = renderIdx;
            _s.HitCount = hitIdx;
            hoverId = _s.HoverId;
        }

        for (int i = 0; i < renderCount; i++)
        {
            if (System.Threading.Volatile.Read(ref _s.RenderCount) == 0) break;
            ref readonly ToastSlot slot = ref _s.RenderCopy[i];
            double ageSec = Math.Max(0.0, (now - slot.CreatedAt) / (double)freq);
            double remainSec = Math.Max(0.0, (slot.ExpiresAt - now) / (double)freq);
            double totalSec = Math.Max(0.1, slot.DurationTicks / (double)freq);

            float slideT = slideSec > 0f ? Math.Clamp((float)(ageSec / slideSec), 0f, 1f) : 1f;
            float inv = 1f - slideT;
            float eased = 1f - inv * inv * inv;
            float fadeOut = fadeSec > 0f ? Math.Clamp((float)(remainSec / fadeSec), 0f, 1f) : 1f;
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

            bool hovered = slot.Id != 0 && slot.Id == hoverId;
            uint accentRgb = AccentFor(slot.Kind);
            UiChrome.Frame(b, skin, x0, y0, x1, y1, 0.92f * alpha, shadow: true);
            PanelChrome.Fill(b, x0 + 1f, y0 + 1f, x0 + stripeW, y1 - 1f, accentRgb, 0.95f * alpha);
            if (hovered)
                PanelChrome.Outline(b, x0, y0, x1, y1, accentRgb, 0.95f * alpha);

            float progress = Math.Clamp((float)(remainSec / totalSec), 0f, 1f);
            float barRight = x0 + stripeW + (cardW - stripeW) * progress;
            PanelChrome.Fill(b, x0 + stripeW, y1 - progH, x1 - 1f, y1 - 1f, PanelChrome.HeaderBg, 0.55f * alpha);
            if (barRight > x0 + stripeW)
                PanelChrome.Fill(b, x0 + stripeW, y1 - progH, barRight, y1 - 1f, accentRgb, 0.85f * alpha);

            float textLeft = x0 + stripeW + padX;
            float textRight = x1 - padX;
            float titleClip = textRight;

            if (hovered)
            {
                float closeW = UiText.Measure(small, "×");
                float cx = MathF.Max(textLeft, textRight - closeW);
                UiText.Draw(b, small, "×", cx, y0 + padY + small.Ascent, PanelChrome.Hi, textRight, alpha);
                titleClip = MathF.Max(textLeft, cx - 0.35f * em);
            }

            if (slot.Count > 1 && !string.IsNullOrEmpty(slot.CountBadge))
            {
                float badgePad = 0.35f * em;
                float bw = UiText.Measure(small, slot.CountBadge) + badgePad * 2f;
                float bx1 = titleClip;
                float bx0 = MathF.Max(textLeft, bx1 - bw);
                if (bx1 - bx0 > badgePad * 2f)
                {
                    float by0 = y0 + padY;
                    float by1 = by0 + smallLh + 0.14f * em;
                    PanelChrome.Fill(b, bx0, by0, bx1, by1, PanelChrome.CatBg, 0.95f * alpha);
                    PanelChrome.Outline(b, bx0, by0, bx1, by1, accentRgb, 0.9f * alpha);
                    UiText.Draw(b, small, slot.CountBadge, bx0 + badgePad, by0 + 0.06f * em + small.Ascent, PanelChrome.Hi, bx1, alpha);
                    titleClip = MathF.Max(textLeft, bx0 - 0.35f * em);
                }
            }

            float titleBase = y0 + padY + body.Ascent;
            if (titleClip > textLeft + 1f)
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
