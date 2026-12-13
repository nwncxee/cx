using System;
using CX.Ui;

namespace CX.Services.Workshop;

public sealed partial class WorkshopWindow
{
    // ---- shared layout rects (draw and hit-test use identical coordinates) ----

    internal void CloseRect(out float x0, out float x1, out float y0, out float y1)
    {
        x1 = X + W - Pad + 0.15f * Em;
        x0 = x1 - CloseW;
        y0 = Y + (HeaderH - CloseW) * 0.5f;
        y1 = y0 + CloseW;
    }

    internal void ViewTabRect(int idx, out float x0, out float x1, out float y0, out float y1)
    {
        CloseRect(out float closeX0, out _, out _, out _);
        float right = closeX0 - 0.7f * Em;
        float mid = Y + HeaderH * 0.5f;
        y0 = mid - ViewTabH * 0.5f;
        y1 = mid + ViewTabH * 0.5f;

        float cursor = right;
        x0 = x1 = 0f;
        for (int i = ViewNames.Length - 1; i >= 0; i--)
        {
            float w = (Small != null ? UiText.Measure(Small, ViewTabLabel(i)) : 6f * Em) + 1.05f * Em;
            float rx1 = cursor;
            float rx0 = rx1 - w;
            if (i == idx)
            {
                x0 = rx0;
                x1 = rx1;
                return;
            }
            cursor = rx0 - 0.3f * Em;
        }
    }

    internal void TierSegmentRect(int idx, out float x0, out float x1, out float y0, out float y1)
    {
        float ty = Y + HeaderH;
        float mid = ty + ToolbarH * 0.5f;
        float h = 1.6f * Em;
        y0 = mid - h * 0.5f;
        y1 = mid + h * 0.5f;
        float w0 = (Small != null ? UiText.Measure(Small, "Override") : 4.2f * Em) + 0.9f * Em;
        float w1 = (Small != null ? UiText.Measure(Small, _devTierTabLabel) : 2.2f * Em) + 0.9f * Em;
        float left = X + Pad;
        if (idx == 0)
        {
            x0 = left;
            x1 = left + w0;
        }
        else
        {
            x0 = left + w0 + 1f;
            x1 = x0 + w1;
        }
    }

    internal void SearchBoxRect(out float x0, out float x1, out float y0, out float y1)
    {
        float ty = Y + HeaderH;
        float mid = ty + ToolbarH * 0.5f;
        float h = 1.6f * Em;
        y0 = mid - h * 0.5f;
        y1 = mid + h * 0.5f;

        if (View == ManagerView.ModManager)
        {
            TierSegmentRect(1, out _, out float devEnd, out _, out _);
            x0 = devEnd + 0.55f * Em;
            float maxW = MathF.Min(W * 0.31f, 19.5f * Em);
            PrioritySegmentRect(0, out float p0, out _, out _, out _);
            x1 = MathF.Max(x0, MathF.Min(x0 + MathF.Max(9f * Em, maxW), p0 - 0.6f * Em));
        }
        else if (View == ManagerView.AllOverlaps)
        {
            x0 = X + Pad;
            float maxW = MathF.Min(W * 0.21f, 13.5f * Em);
            x1 = MathF.Max(x0, MathF.Min(X + W - Pad, x0 + MathF.Max(7.5f * Em, maxW)));
        }
        else
        {
            x0 = X + Pad;
            float maxW = MathF.Min(W * 0.36f, 22f * Em);
            PrioritySegmentRect(0, out float p0, out _, out _, out _);
            x1 = MathF.Max(x0, MathF.Min(x0 + MathF.Max(10f * Em, maxW), p0 - 0.6f * Em));
        }
    }

    internal void SearchClearRect(out float x0, out float x1, out float y0, out float y1)
    {
        SearchBoxRect(out float sx0, out float sx1, out y0, out y1);
        x1 = sx1 - 0.2f * Em;
        x0 = MathF.Max(sx0, x1 - 1.3f * Em);
    }

    internal void OverlapFilterRect(int f, out float x0, out float x1, out float y0, out float y1)
    {
        SearchBoxRect(out _, out float sx1, out y0, out y1);
        float maxRight = X + W - Pad;
        float cursor = sx1 + 0.5f * Em;
        x0 = x1 = 0f;
        for (int i = 0; i < OverlapFilterLabels.Length; i++)
        {
            float w = (Small != null ? UiText.Measure(Small, OverlapFilterCaption(i)) : 4.2f * Em) + 0.85f * Em;
            if (cursor + 0.5f * Em >= maxRight)
            {
                if (i == f) return;
                cursor = maxRight;
                continue;
            }
            float clippedEnd = MathF.Min(cursor + w, maxRight);
            if (i == f)
            {
                x0 = cursor;
                x1 = clippedEnd;
                return;
            }
            cursor += w + 0.25f * Em;
        }
    }

    internal void PrioritySegmentRect(int optIdx, out float x0, out float x1, out float y0, out float y1)
    {
        float ty = Y + HeaderH;
        float mid = ty + ToolbarH * 0.5f;
        float h = 1.6f * Em;
        y0 = mid - h * 0.5f;
        y1 = mid + h * 0.5f;
        string l0 = _activeTier == 1 ? "Dev root wins" : "Local wins";
        string l1 = _activeTier == 1 ? "Dev pkgs win" : "Mods win";
        float w0 = (Small != null ? UiText.Measure(Small, l0) : 5.5f * Em) + 0.95f * Em;
        float w1 = (Small != null ? UiText.Measure(Small, l1) : 6.0f * Em) + 0.95f * Em;
        float right = X + W - Pad;
        if (optIdx == 1) { x1 = right; x0 = x1 - w1; }
        else { x1 = right - w1 - 1f; x0 = x1 - w0; }
    }

    internal void ProfileBtnRect(int slot, out float x0, out float x1, out float y0, out float y1)
    {
        float ty = Y + HeaderH + ToolbarH;
        float mid = ty + SubToolbarH * 0.5f;
        float h = 1.48f * Em;
        y0 = mid - h * 0.5f;
        y1 = mid + h * 0.5f;

        float cursor = X + Pad;
        float gap = 0.25f * Em;
        float w0 = Math.Clamp((Small != null ? UiText.Measure(Small, _profileBtnLabel) : 8f * Em) + 2.0f * Em, 8.2f * Em, 12.2f * Em);
        float w1 = Small != null ? MathF.Max(3.5f * Em, MathF.Max(UiText.Measure(Small, "+New"), UiText.Measure(Small, "Save")) + 0.85f * Em) : 3.5f * Em;
        float w2 = Small != null ? MathF.Max(3.2f * Em, MathF.Max(UiText.Measure(Small, "Del"), UiText.Measure(Small, "Sure?")) + 0.85f * Em) : 3.2f * Em;
        float w3 = Small != null ? MathF.Max(4.0f * Em, MathF.Max(UiText.Measure(Small, "Export"), UiText.Measure(Small, "Copied")) + 0.85f * Em) : 4.0f * Em;
        float w4 = Small != null ? MathF.Max(4.0f * Em, MathF.Max(UiText.Measure(Small, "Import"), UiText.Measure(Small, "Loaded")) + 0.85f * Em) : 4.0f * Em;

        x0 = cursor;
        switch (slot)
        {
            case 0: x1 = x0 + w0; return;
            case 1: x0 += w0 + gap; x1 = x0 + w1; return;
            case 2: x0 += w0 + gap + w1 + gap; x1 = x0 + w2; return;
            case 3: x0 += w0 + gap + w1 + gap + w2 + gap; x1 = x0 + w3; return;
            default: x0 += w0 + gap + w1 + gap + w2 + gap + w3 + gap; x1 = x0 + w4; return;
        }
    }

    internal void DevMasterBtnRect(out float x0, out float x1, out float y0, out float y1)
    {
        float ty = Y + HeaderH + ToolbarH;
        float mid = ty + SubToolbarH * 0.5f;
        float h = 1.48f * Em;
        y0 = mid - h * 0.5f;
        y1 = mid + h * 0.5f;
        float w = (Small != null ? MathF.Max(UiText.Measure(Small, "Dev Tier: ON"), UiText.Measure(Small, "Dev Tier: OFF")) : 6.8f * Em) + 0.9f * Em;
        x1 = X + W - Pad;
        x0 = x1 - w;
    }

    internal void AutoSortBtnRect(out float x0, out float x1, out float y0, out float y1)
    {
        DevMasterBtnRect(out float dmX0, out _, out y0, out y1);
        float w = (Small != null ? UiText.Measure(Small, "Auto-Sort") : 4.8f * Em) + 0.9f * Em;
        x1 = dmX0 - 0.35f * Em;
        x0 = x1 - w;
    }

    internal void SourceFilterRect(int f, out float x0, out float x1, out float y0, out float y1)
    {
        ProfileBtnRect(4, out _, out float profEnd, out y0, out y1);
        AutoSortBtnRect(out float as0, out _, out _, out _);
        float maxChipRight = as0 - 0.45f * Em;
        float cursor = profEnd + 0.65f * Em;
        x0 = x1 = 0f;
        for (int i = 0; i < SourceFilterLabels.Length; i++)
        {
            float w = (Small != null ? UiText.Measure(Small, SourceFilterLabels[i]) : 2.3f * Em) + 0.65f * Em;
            if (cursor + 0.5f * Em >= maxChipRight)
            {
                if (i == f) return;
                cursor = maxChipRight;
                continue;
            }
            float clippedEnd = MathF.Min(cursor + w, maxChipRight);
            if (i == f)
            {
                x0 = cursor;
                x1 = clippedEnd;
                return;
            }
            cursor += w + 0.22f * Em;
        }
    }

    internal void PaneToggleAllRect(bool activePane, out float x0, out float x1, out float y0, out float y1)
    {
        PaneBounds(activePane ? 1 : 0, out _, out float px1);
        float bodyY = BodyTop();
        float h = 1.4f * Em;
        y0 = bodyY + (PaneHeadH - h) * 0.5f;
        y1 = y0 + h;
        string lbl = activePane ? "Disable All" : "Enable All";
        float w = (Small != null ? UiText.Measure(Small, lbl) : 5f * Em) + 0.9f * Em;
        x1 = px1 - 0.45f * Em;
        x0 = x1 - w;
    }

    internal void PaneAddSepRect(out float x0, out float x1, out float y0, out float y1)
    {
        PaneToggleAllRect(true, out float disX0, out _, out y0, out y1);
        float w = (Small != null ? UiText.Measure(Small, "+ Sep") : 3.2f * Em) + 0.8f * Em;
        x1 = disX0 - 0.3f * Em;
        x0 = x1 - w;
    }

    internal void SepCreateCancelRect(out float x0, out float x1, out float y0, out float y1)
    {
        PaneBounds(1, out _, out float ax1);
        float h = 1.4f * Em;
        y0 = BodyTop() + (PaneHeadH - h) * 0.5f;
        y1 = y0 + h;
        x1 = ax1 - 0.35f * Em;
        x0 = x1 - h;
    }

    internal void SepCreateCommitRect(out float x0, out float x1, out float y0, out float y1)
    {
        SepCreateCancelRect(out float cancelX0, out _, out y0, out y1);
        x1 = cancelX0 - 0.25f * Em;
        x0 = x1 - 2.65f * Em;
    }

    internal void SepCreateColorRect(int colorIdx, out float x0, out float x1, out float y0, out float y1)
    {
        SepCreateCommitRect(out float commitX0, out _, out y0, out y1);
        float sz = 1.05f * Em;
        float gap = 0.16f * Em;
        float midY = (y0 + y1) * 0.5f;
        y0 = midY - sz * 0.5f;
        y1 = y0 + sz;
        int count = SepAccentRgb.Length;
        float startX = commitX0 - 0.3f * Em - (count * sz + (count - 1) * gap);
        x0 = startX + colorIdx * (sz + gap);
        x1 = x0 + sz;
    }

    internal void SepCreateInputRect(out float x0, out float x1, out float y0, out float y1)
    {
        PaneBounds(1, out float ax0, out _);
        SepCreateColorRect(0, out float col0X0, out _, out _, out _);
        float h = 1.4f * Em;
        y0 = BodyTop() + (PaneHeadH - h) * 0.5f;
        y1 = y0 + h;
        x0 = ax0 + 0.4f * Em;
        x1 = MathF.Max(x0, col0X0 - 0.3f * Em);
    }

    private float RowContentRight(ScrollColumn col) => col.X + col.W - (col.Overflows ? col.Width : 0f) - 0.35f * Em;

    internal void PinBannerResetBtnRect(out float x0, out float x1, out float y0, out float y1)
    {
        float ny = FullCol.ToScreen(0.3f * Em);
        float right = RowContentRight(FullCol);
        x1 = right - 0.4f * Em;
        x0 = MathF.Max(FullCol.X + 4f, x1 - 8.2f * Em);
        y0 = ny + 0.25f * Em;
        y1 = ny + OverlapBannerH - 4f - 0.25f * Em;
    }

    internal void OverlapControlsRect(int idx, bool hasReset, out float pickX0, out float pickX1, out float rstX0, out float rstX1, out float y0, out float y1)
    {
        float sy = FullCol.ToScreen(OverlapListY0Offset() + idx * OverlapRowH);
        float right = RowContentRight(FullCol);
        y0 = sy + 0.55f * Em;
        y1 = sy + OverlapRowH - 0.55f * Em;
        if (hasReset)
        {
            rstX1 = right - 0.35f * Em;
            rstX0 = rstX1 - 3.6f * Em;
            pickX1 = rstX0 - 0.35f * Em;
        }
        else
        {
            rstX0 = rstX1 = 0f;
            pickX1 = right - 0.35f * Em;
        }
        float pickW = MathF.Min(13.5f * Em, MathF.Max(8.5f * Em, FullCol.W * 0.22f));
        pickX0 = MathF.Max(FullCol.X + 2f, pickX1 - pickW);
    }

    internal void InspOverlapControlsRect(int idx, bool hasReset, out float pickX0, out float pickX1, out float rstX0, out float rstX1, out float y0, out float y1)
    {
        float sy = InspectorCol.ToScreen(_inspectorOverlapsY0 + idx * _inspectorOverlapsRowH);
        float right = RowContentRight(InspectorCol);
        y0 = sy + 0.14f * Em;
        y1 = y0 + SmallLh + 0.24f * Em;
        if (hasReset)
        {
            rstX1 = right - 0.2f * Em;
            rstX0 = rstX1 - 1.35f * Em;
            pickX1 = rstX0 - 0.25f * Em;
        }
        else
        {
            rstX0 = rstX1 = 0f;
            pickX1 = right - 0.2f * Em;
        }
        float pickW = MathF.Min(6.8f * Em, MathF.Max(4.2f * Em, InspectorCol.W * 0.26f));
        pickX0 = MathF.Max(InspectorCol.X + 2f, pickX1 - pickW);
    }

    internal void InlineInactiveAddRect(int visIdx, out float x0, out float x1, out float y0, out float y1)
    {
        float top = InactiveCol.ToScreen(0.2f * Em + visIdx * RowH);
        float sz = 1.45f * Em;
        float right = RowContentRight(InactiveCol);
        x1 = right;
        x0 = x1 - sz;
        y0 = top + (RowH - sz) * 0.5f;
        y1 = y0 + sz;
    }

    internal void InlineActiveBtnRect(int visIdx, int btnIdx, out float x0, out float x1, out float y0, out float y1)
    {
        // btnIdx: 0 = Up (^), 1 = Down (v), 2 = Remove (-)
        float top = ActiveCol.ToScreen(0.2f * Em + visIdx * RowH);
        float sz = 1.35f * Em;
        float gap = 0.2f * Em;
        float right = RowContentRight(ActiveCol);
        float shift = (2 - btnIdx) * (sz + gap);
        x1 = right - shift;
        x0 = x1 - sz;
        y0 = top + (RowH - sz) * 0.5f;
        y1 = y0 + sz;
    }

    /// <summary>Inspector button slots: 0=Toggle, 1=Top, 2=Up, 3=Dn, 4=Bot, 5=Rename, 6=CopyURL/CreateManifest, 7=CopyPath.</summary>
    internal void InspButtonRect(int slot, out float x0, out float x1, out float y0, out float y1)
    {
        PaneBounds(2, out float px0, out float px1);
        float top = BodyTop() + PaneHeadH + 0.2f * Em;
        float left = px0 + 0.55f * Em;
        float right = px1 - 0.55f * Em;
        float gap = 0.3f * Em;
        float totalW = MathF.Max(0f, right - left);

        if (slot < 5)
        {
            y0 = top;
            y1 = top + InspBtnH;
            float maxOrderW = MathF.Max(1.3f * Em, (totalW - 4.2f * Em) * 0.25f - gap);
            float orderW = MathF.Min(2.35f * Em, maxOrderW);
            float toggleW = MathF.Max(0f, totalW - 4f * (orderW + gap));
            if (slot == 0) { x0 = left; x1 = left + toggleW; return; }
            float cx = left + toggleW + gap + (slot - 1) * (orderW + gap);
            x0 = cx;
            x1 = MathF.Min(right, cx + orderW);
            return;
        }

        y0 = top + InspBtnH + 0.3f * Em;
        y1 = y0 + InspBtnH;
        float avail = MathF.Max(0f, totalW - 2f * gap);
        float w = MathF.Floor(avail / 3f);
        int idx = slot - 5;
        x0 = left + idx * (w + gap);
        x1 = idx == 2 ? MathF.Max(x0, right) : x0 + w;
    }

    internal void InspRenameBoxRect(out float x0, out float x1, out float y0, out float y1)
    {
        float sy0 = InspectorCol.ToScreen(_inspRenameY);
        x0 = InspectorCol.X + 0.6f * Em;
        x1 = MathF.Max(x0, RowContentRight(InspectorCol) - 0.25f * Em);
        y0 = sy0;
        y1 = sy0 + 1.65f * Em;
    }

    internal void InspSepSwatchRect(int colorIdx, out float x0, out float x1, out float y0, out float y1)
    {
        float sy0 = InspectorCol.ToScreen(_inspSepColorY + SmallLh + 0.3f * Em);
        float sz = 1.45f * Em;
        float gap = 0.42f * Em;
        x0 = InspectorCol.X + 0.6f * Em + colorIdx * (sz + gap);
        x1 = x0 + sz;
        y0 = sy0;
        y1 = sy0 + sz;
    }

    /// <summary>Footer button slots: 0=Fetch Steam Info, 1=Reset Order, 2=Copy Report, 3=Apply &amp; Refresh.</summary>
    internal void FooterButtonRect(int slot, out float x0, out float x1, out float y0, out float y1)
    {
        float fy = Y + H - FooterH;
        float mid = fy + FooterH * 0.5f;
        y0 = mid - FooterBtnH * 0.5f;
        y1 = mid + FooterBtnH * 0.5f;
        float gap = 0.45f * Em;
        float right = X + W - Pad;
        float cursor = right;
        x0 = x1 = 0f;
        for (int i = FooterLabels.Length - 1; i >= 0; i--)
        {
            float w = FooterButtonWidth(i);
            float rx1 = cursor;
            float rx0 = rx1 - w;
            if (i == slot)
            {
                x0 = rx0;
                x1 = rx1;
                return;
            }
            cursor = rx0 - gap;
        }
    }

    private float FooterButtonWidth(int slot)
    {
        if (Small == null) return 7.5f * Em;
        float w = UiText.Measure(Small, FooterLabels[slot]);
        string alt = slot switch
        {
            0 => "Fetching...",
            1 => "Confirm Reset?",
            2 => "Copied",
            _ => "Apply & Refresh *",
        };
        w = MathF.Max(w, UiText.Measure(Small, alt));
        return w + 1.15f * Em;
    }

    private string FooterCaption(int slot) => slot switch
    {
        0 => _lastFetchInFlight ? "Fetching..." : FooterLabels[0],
        1 => ResetArmedNow ? "Confirm Reset?" : FooterLabels[1],
        2 => CopiedShownNow("report") ? "Copied" : FooterLabels[2],
        _ => _snap.PendingApply ? "Apply & Refresh *" : FooterLabels[3],
    };

    private int RowIndexAt(ScrollColumn col, int count, float mx, float my)
    {
        if (!col.Contains(mx, my) || col.OverBar(mx, my)) return -1;
        float relY = col.ToContent(my) - 0.2f * Em;
        int idx = relY >= 0f ? (int)MathF.Floor(relY / RowH) : -1;
        return idx >= 0 && idx < count ? idx : -1;
    }
}
