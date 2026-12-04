using System;
using CX.Engine;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Workshop;

public sealed partial class WorkshopWindow
{
    private const uint SdlKeyEscape = 0x1B, SdlKeyReturn = 0x0D, SdlKeyBackspace = 0x08, SdlKeySpace = 0x20, SdlKeyF = 0x66, SdlKeyV = 0x76; // not-an-offset: SDL keycode
    private const uint SdlKeyDown = 0x40000051, SdlKeyUp = 0x40000052, SdlKeyKpEnter = 0x40000058; // not-an-offset: SDL keycode

    public bool Contains(float mx, float my)
        => Open && ((mx >= X && mx < X + W && my >= Y && my < Y + H) || ProfileDrop.Contains(mx, my) || ConflictDrop.Contains(mx, my));

    private static bool In(float mx, float my, float x0, float x1, float y0, float y1)
        => mx >= x0 && mx < x1 && my >= y0 && my < y1;

    private bool ResetArmedNow => _resetArmed && Clock() - _resetArmedAt < (long)(ConfirmSec * System.Diagnostics.Stopwatch.Frequency);
    private bool ClearPinsArmedNow => _clearPinsArmed && Clock() - _clearPinsArmedAt < (long)(ConfirmSec * System.Diagnostics.Stopwatch.Frequency);
    private bool ProfileDeleteArmedNow => _profileDeleteArmed && Clock() - _profileDeleteArmedAt < (long)(ConfirmSec * System.Diagnostics.Stopwatch.Frequency);
    private string ClearPinsBannerCaption() => ClearPinsArmedNow ? "Confirm Clear?" : "Reset All Pins";

    private bool CopiedShownNow(string tag)
        => _copiedTag == tag && Clock() - _copiedAt < (long)(CopiedSec * System.Diagnostics.Stopwatch.Frequency);

    private void FlashCopied(string tag)
    {
        _copiedTag = tag;
        _copiedAt = Clock();
    }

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
        float w1 = (Small != null ? UiText.Measure(Small, "Dev") : 2.2f * Em) + 0.9f * Em;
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
            x1 = MathF.Min(x0 + MathF.Max(9f * Em, maxW), p0 - 0.6f * Em);
        }
        else if (View == ManagerView.AllOverlaps)
        {
            x0 = X + Pad;
            float maxW = MathF.Min(W * 0.21f, 13.5f * Em);
            x1 = x0 + MathF.Max(7.5f * Em, maxW);
        }
        else
        {
            x0 = X + Pad;
            float maxW = MathF.Min(W * 0.36f, 22f * Em);
            PrioritySegmentRect(0, out float p0, out _, out _, out _);
            x1 = MathF.Min(x0 + MathF.Max(10f * Em, maxW), p0 - 0.6f * Em);
        }
    }

    internal void SearchClearRect(out float x0, out float x1, out float y0, out float y1)
    {
        SearchBoxRect(out _, out float sx1, out y0, out y1);
        x1 = sx1 - 0.2f * Em;
        x0 = x1 - 1.3f * Em;
    }

    internal void OverlapFilterRect(int f, out float x0, out float x1, out float y0, out float y1)
    {
        SearchBoxRect(out _, out float sx1, out y0, out y1);
        float cursor = sx1 + 0.5f * Em;
        x0 = x1 = 0f;
        for (int i = 0; i < OverlapFilterLabels.Length; i++)
        {
            float w = (Small != null ? UiText.Measure(Small, OverlapFilterCaption(i)) : 4.2f * Em) + 0.85f * Em;
            if (i == f)
            {
                x0 = cursor;
                x1 = cursor + w;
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
        float w1 = 3.5f * Em;
        float w2 = 2.7f * Em;
        float w3 = 4.0f * Em;
        float w4 = 4.0f * Em;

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
        float w = (Small != null ? UiText.Measure(Small, _devMasterBtnLabel) : 6.2f * Em) + 0.9f * Em;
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
        x1 = MathF.Max(x0 + 4f * Em, col0X0 - 0.3f * Em);
    }

    private float RowContentRight(ScrollColumn col) => col.X + col.W - (col.Overflows ? col.Width : 0f) - 0.35f * Em;

    internal void PinBannerResetBtnRect(out float x0, out float x1, out float y0, out float y1)
    {
        float ny = FullCol.ToScreen(0.3f * Em);
        float right = RowContentRight(FullCol);
        x1 = right - 0.4f * Em;
        x0 = x1 - 8.2f * Em;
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
        pickX0 = pickX1 - pickW;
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
        pickX0 = pickX1 - pickW;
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

        if (slot < 5)
        {
            y0 = top;
            y1 = top + InspBtnH;
            float orderW = 2.35f * Em;
            float toggleW = MathF.Max(4.2f * Em, right - left - 4f * (orderW + gap));
            if (slot == 0) { x0 = left; x1 = left + toggleW; return; }
            float cx = left + toggleW + gap + (slot - 1) * (orderW + gap);
            x0 = cx;
            x1 = cx + orderW;
            return;
        }

        y0 = top + InspBtnH + 0.3f * Em;
        y1 = y0 + InspBtnH;
        float avail = right - left - 2f * gap;
        float w = MathF.Floor(avail / 3f);
        int idx = slot - 5;
        x0 = left + idx * (w + gap);
        x1 = idx == 2 ? right : x0 + w;
    }

    internal void InspRenameBoxRect(out float x0, out float x1, out float y0, out float y1)
    {
        float sy0 = InspectorCol.ToScreen(_inspRenameY);
        x0 = InspectorCol.X + 0.6f * Em;
        x1 = RowContentRight(InspectorCol) - 0.25f * Em;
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

    /// <summary>Footer button slots: 0=Fetch Steam Info, 1=Reset Order, 2=Copy Report, 3=Apply & Refresh.</summary>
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
            string lbl = FooterCaption(i);
            float w = (Small != null ? UiText.Measure(Small, lbl) : 6f * Em) + 1.15f * Em;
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

    private void CancelRename()
    {
        if (!_renaming) return;
        _renaming = false;
        _renameText = "";
        RebuildView();
    }

    // ---- mouse / pointer input ----

    public bool MouseDown(float mx, float my, int clicks = 1)
    {
        if (!Open) return false;
        _lastMx = mx;
        _lastMy = my;
        Tip.Cut();

        if (ProfileDrop.Open)
        {
            ProfileDrop.MouseDown(mx, my, out int picked);
            if (picked >= 0 && picked < ProfileDrop.Choices.Length)
            {
                string chosen = ProfileDrop.Choices[picked];
                if (!string.Equals(chosen, _snap.ActiveProfile, StringComparison.Ordinal))
                {
                    OnSelectProfile?.Invoke(chosen);
                    Relayout();
                }
            }
            _pressed = true;
            return true;
        }

        if (ConflictDrop.Open)
        {
            var ctx = ConflictDrop.Tag as ConflictDropContext;
            ConflictDrop.MouseDown(mx, my, out int picked);
            if (ctx != null && picked >= 0 && picked < ctx.Targets.Length)
            {
                string target = ctx.Targets[picked];
                if (string.IsNullOrEmpty(target))
                    OnClearFilePin?.Invoke(ctx.Tier, ctx.BucketLabel, ctx.Filename);
                else
                    OnSetFilePin?.Invoke(ctx.Tier, ctx.BucketLabel, ctx.Filename, target);
                Relayout();
            }
            _pressed = true;
            return true;
        }

        if (!Contains(mx, my))
        {
            Close();
            _pressed = true;
            return true;
        }
        _pressed = true;

        FooterButtonRect(1, out float rx0, out float rx1, out float ry0, out float ry1);
        if (!In(mx, my, rx0, rx1, ry0, ry1)) _resetArmed = false;

        if (View == ManagerView.ModManager)
        {
            ProfileBtnRect(2, out float pdx0, out float pdx1, out float pdy0, out float pdy1);
            if (!In(mx, my, pdx0, pdx1, pdy0, pdy1)) _profileDeleteArmed = false;
        }
        else
        {
            _profileDeleteArmed = false;
        }

        if (View == ManagerView.AllOverlaps && !string.IsNullOrEmpty(_pinBannerText))
        {
            PinBannerResetBtnRect(out float brx0, out float brx1, out float bry0, out float bry1);
            if (!In(mx, my, brx0, brx1, bry0, bry1)) _clearPinsArmed = false;
        }
        else
        {
            _clearPinsArmed = false;
        }

        CloseRect(out float cx0, out float cx1, out float cy0, out float cy1);
        if (In(mx, my, cx0, cx1, cy0, cy1)) { Close(); _pressed = true; return true; }

        for (int i = 0; i < ViewNames.Length; i++)
        {
            ViewTabRect(i, out float tx0, out float tx1, out float ty0, out float ty1);
            if (In(mx, my, tx0, tx1, ty0, ty1))
            {
                _searchFocused = false;
                _creatingProfile = false;
                _creatingSep = false;
                _linkPathFocused = false;
                _settingsPathFocused = false;
                SetView((ManagerView)i);
                return true;
            }
        }

        if (my < Y + HeaderH)
        {
            _searchFocused = false;
            CancelRename();
            _creatingProfile = false;
            _creatingSep = false;
            _linkPathFocused = false;
            _settingsPathFocused = false;
            _moving = true;
            _mgx = mx - X;
            _mgy = my - Y;
            return true;
        }

        if (my < ToolbarBottom())
        {
            CancelRename();
            _linkPathFocused = false;
            _settingsPathFocused = false;
            _creatingSep = false;
            if (View == ManagerView.Settings || View == ManagerView.DevHotReload || View == ManagerView.StatusAndPaths)
            {
                _searchFocused = false;
                _creatingProfile = false;
                _newProfileName = "";
                return true;
            }
            if (my < Y + HeaderH + ToolbarH)
            {
                _creatingProfile = false;
                _newProfileName = "";
                if (View == ManagerView.ModManager)
                {
                    for (int t = 0; t < 2; t++)
                    {
                        TierSegmentRect(t, out float tx0, out float tx1, out float ty0, out float ty1);
                        if (In(mx, my, tx0, tx1, ty0, ty1))
                        {
                            _searchFocused = false;
                            SetTier((byte)t);
                            return true;
                        }
                    }
                }

                SearchBoxRect(out float sx0, out float sx1, out float sy0, out float sy1);
                if (In(mx, my, sx0, sx1, sy0, sy1))
                {
                    if (!string.IsNullOrEmpty(_search))
                    {
                        SearchClearRect(out float clx0, out float clx1, out float cly0, out float cly1);
                        if (In(mx, my, clx0, clx1, cly0, cly1))
                        {
                            _search = "";
                            RebuildView();
                        }
                    }
                    _searchFocused = true;
                    return true;
                }
                _searchFocused = false;

                if (View == ManagerView.AllOverlaps)
                {
                    for (int f = 0; f < OverlapFilterLabels.Length; f++)
                    {
                        OverlapFilterRect(f, out float fx0, out float fx1, out float fy0, out float fy1);
                        if (In(mx, my, fx0, fx1, fy0, fy1))
                        {
                            _overlapFilter = (byte)f;
                            RebuildView();
                            return true;
                        }
                    }
                    return true;
                }

                Knob prioKnob = _activeTier == 1 ? WorkshopKnobs.DevPriority : WorkshopKnobs.Priority;
                for (int p = 0; p < 2; p++)
                {
                    PrioritySegmentRect(p, out float px0, out float px1, out float py0, out float py1);
                    if (In(mx, my, px0, px1, py0, py1))
                    {
                        if (!KnobEditable(prioKnob)) return true;
                        if (_activeTier == 1)
                        {
                            if (_snap.DevPriorityMode != p)
                            {
                                OnSetDevPriority?.Invoke(p);
                                Relayout();
                            }
                        }
                        else if (_snap.PriorityMode != p)
                        {
                            OnSetPriority?.Invoke(p);
                            Relayout();
                        }
                        return true;
                    }
                }
                return true;
            }

            // SubToolbar Row 2 (ModManager only)
            _searchFocused = false;
            return HandleSubToolbarDown(mx, my);
        }

        if (my < BodyTop())
        {
            ClearTextFocus();
            return true;
        }

        _searchFocused = false;
        _creatingProfile = false;
        _newProfileName = "";
        _linkPathFocused = false;
        _settingsPathFocused = false;

        if (my >= BodyBottom())
        {
            CancelRename();
            _creatingSep = false;
            for (int i = 0; i < FooterLabels.Length; i++)
            {
                FooterButtonRect(i, out float fx0, out float fx1, out float fy0, out float fy1);
                if (In(mx, my, fx0, fx1, fy0, fy1))
                {
                    HandleFooterButton(i);
                    return true;
                }
            }
            return true;
        }

        if (View == ManagerView.ModManager)
        {
            if (InactiveCol.MouseDown(mx, my) || ActiveCol.MouseDown(mx, my) || InspectorCol.MouseDown(mx, my))
                return true;
            return HandleModManagerDown(mx, my, clicks);
        }

        _creatingSep = false;
        if (View == ManagerView.DevHotReload)
        {
            HandleDevTabDown(mx, my);
            return true;
        }

        if (View == ManagerView.Settings)
        {
            HandleSettingsTabDown(mx, my);
            return true;
        }

        if (FullCol.MouseDown(mx, my)) return true;
        HandleFullViewDown(mx, my, clicks);
        return true;
    }

    private bool HandleSubToolbarDown(float mx, float my)
    {
        for (int slot = 0; slot < 5; slot++)
        {
            ProfileBtnRect(slot, out float x0, out float x1, out float y0, out float y1);
            if (!In(mx, my, x0, x1, y0, y1)) continue;
            switch (slot)
            {
                case 0:
                    if (_creatingProfile) return true;
                    string[] choices = _snap.Profiles.Length > 0 ? _snap.Profiles : DefaultProfileChoices;
                    int cur = Array.IndexOf(choices, _snap.ActiveProfile);
                    if (cur < 0) cur = 0;
                    float dropW = x1 - x0;
                    if (Small != null)
                    {
                        for (int i = 0; i < choices.Length; i++)
                            dropW = MathF.Max(dropW, UiText.Measure(Small, choices[i]) + 1.8f * Em);
                    }
                    dropW = Math.Clamp(dropW, x1 - x0, MathF.Max(x1 - x0, MathF.Min(18f * Em, X + W - Pad - x0)));
                    ProfileDrop.OpenAt(choices, cur, null, x0, y0, y1, dropW, 1.55f * Em, VpH - Pad);
                    return true;
                case 1:
                    if (_creatingProfile)
                    {
                        string name = _newProfileName.Trim();
                        if (string.IsNullOrEmpty(name))
                        {
                            HudToast.Push("Profile Name Required", "Enter a profile name first", ToastKind.Warn);
                            return true;
                        }
                        if (OnCreateProfile?.Invoke(name, true) ?? false)
                        {
                            _creatingProfile = false;
                            _newProfileName = "";
                            Relayout();
                        }
                    }
                    else
                    {
                        ProfileDrop.Close();
                        _creatingProfile = true;
                        _newProfileName = "";
                        _renaming = false;
                    }
                    return true;
                case 2:
                    _creatingProfile = false;
                    _newProfileName = "";
                    if (_snap.Profiles.Length > 1 && _snap.ActiveProfile != "default")
                    {
                        if (ProfileDeleteArmedNow)
                        {
                            _profileDeleteArmed = false;
                            OnDeleteProfile?.Invoke(_snap.ActiveProfile);
                            Relayout();
                        }
                        else
                        {
                            _profileDeleteArmed = true;
                            _profileDeleteArmedAt = Clock();
                        }
                    }
                    return true;
                case 3:
                    _creatingProfile = false;
                    _newProfileName = "";
                    string code = OnExportProfile?.Invoke() ?? "";
                    if (!string.IsNullOrEmpty(code))
                    {
                        OnCopyText?.Invoke(code);
                        FlashCopied("profile_export");
                    }
                    return true;
                case 4:
                    _creatingProfile = false;
                    _newProfileName = "";
                    string clip = (OnReadClipboard?.Invoke() ?? "").Trim();
                    if (!string.IsNullOrEmpty(clip) && (OnImportProfile?.Invoke(clip) ?? false))
                    {
                        FlashCopied("profile_import");
                        Relayout();
                    }
                    return true;
            }
        }

        _creatingProfile = false;
        _newProfileName = "";
        for (int f = 0; f < SourceFilterLabels.Length; f++)
        {
            SourceFilterRect(f, out float fx0, out float fx1, out float fy0, out float fy1);
            if (fx1 > fx0 + 0.5f * Em && In(mx, my, fx0, fx1, fy0, fy1))
            {
                _sourceFilter = (byte)f;
                RebuildView();
                return true;
            }
        }

        AutoSortBtnRect(out float as0, out float as1, out float asy0, out float asy1);
        if (In(mx, my, as0, as1, asy0, asy1))
        {
            OnAutoSortTier?.Invoke(_activeTier);
            Relayout();
            return true;
        }

        DevMasterBtnRect(out float dm0, out float dm1, out float dmy0, out float dmy1);
        if (In(mx, my, dm0, dm1, dmy0, dmy1))
        {
            OnSetDevMasterOff?.Invoke(!_snap.DevMasterOff);
            Relayout();
            return true;
        }

        return true;
    }

    private bool HandleModManagerDown(float mx, float my, int clicks)
    {
        if (_creatingSep)
        {
            SepCreateInputRect(out float six0, out float six1, out float siy0, out float siy1);
            if (In(mx, my, six0, six1, siy0, siy1)) return true;
            for (int c = 0; c < SepAccentRgb.Length; c++)
            {
                SepCreateColorRect(c, out float cx0, out float cx1, out float cy0, out float cy1);
                if (In(mx, my, cx0, cx1, cy0, cy1)) { _newSepColor = (byte)c; return true; }
            }
            SepCreateCommitRect(out float ad0, out float ad1, out float ady0, out float ady1);
            if (In(mx, my, ad0, ad1, ady0, ady1)) { CommitAddSeparator(); return true; }
            SepCreateCancelRect(out float cn0, out float cn1, out float cny0, out float cny1);
            if (In(mx, my, cn0, cn1, cny0, cny1)) { _creatingSep = false; _newSepName = ""; return true; }
            _creatingSep = false;
            _newSepName = "";
            PaneBounds(1, out float ax0Hdr, out float ax1Hdr);
            float bodyY = BodyTop();
            if (mx >= ax0Hdr && mx < ax1Hdr && my >= bodyY && my < bodyY + PaneHeadH)
                return true;
        }

        PaneAddSepRect(out float spx0, out float spx1, out float spy0, out float spy1);
        if (In(mx, my, spx0, spx1, spy0, spy1))
        {
            CancelRename();
            _creatingSep = true;
            _newSepName = "";
            _newSepColor = 0;
            _searchFocused = false;
            _creatingProfile = false;
            return true;
        }

        PaneToggleAllRect(false, out float ix0, out float ix1, out float iy0, out float iy1);
        if (In(mx, my, ix0, ix1, iy0, iy1))
        {
            OnSetTierAllEnabled?.Invoke(_activeTier, true);
            Relayout();
            return true;
        }
        PaneToggleAllRect(true, out float ax0, out float ax1, out float ay0, out float ay1);
        if (In(mx, my, ax0, ax1, ay0, ay1))
        {
            OnSetTierAllEnabled?.Invoke(_activeTier, false);
            Relayout();
            return true;
        }

        int inIdx = RowIndexAt(InactiveCol, _inactiveRows.Count, mx, my);
        if (inIdx >= 0)
        {
            ModRowVm row = _inactiveRows[inIdx];
            if (row.Source != 2)
            {
                InlineInactiveAddRect(inIdx, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1))
                {
                    SelectMod(row.Uid, scrollIntoView: false);
                    OnToggleModUid?.Invoke(_activeTier, row.Uid, true);
                    Relayout();
                    return true;
                }
                if (clicks >= 2)
                {
                    SelectMod(row.Uid, scrollIntoView: false);
                    OnToggleModUid?.Invoke(_activeTier, row.Uid, true);
                    Relayout();
                    return true;
                }
                _pressModUid = row.Uid;
                _pressFromActive = false;
                _pressX = mx;
                _pressY = my;
            }
            SelectMod(row.Uid, scrollIntoView: false);
            return true;
        }

        int actIdx = RowIndexAt(ActiveCol, _activeRows.Count, mx, my);
        if (actIdx >= 0)
        {
            ModRowVm row = _activeRows[actIdx];
            for (int b = 0; b < 3; b++)
            {
                InlineActiveBtnRect(actIdx, b, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1))
                {
                    SelectMod(row.Uid, scrollIntoView: false);
                    if (b == 0 && row.RawActiveSlot > 0)
                    {
                        int target = ComputeVisualStepSlot(row.Uid, -1);
                        if (target >= 0) OnActivateModUidAt?.Invoke(_activeTier, row.Uid, target);
                    }
                    else if (b == 1 && row.RawActiveSlot + 1 < _unfilteredActiveCount)
                    {
                        int target = ComputeVisualStepSlot(row.Uid, 1);
                        if (target >= 0) OnActivateModUidAt?.Invoke(_activeTier, row.Uid, target);
                    }
                    else if (b == 2)
                    {
                        if (row.IsSeparator) OnRemoveSeparator?.Invoke(_activeTier, row.Uid);
                        else OnToggleModUid?.Invoke(_activeTier, row.Uid, false);
                    }
                    Relayout();
                    return true;
                }
            }
            if (clicks >= 2)
            {
                SelectMod(row.Uid, scrollIntoView: false);
                if (row.IsSeparator)
                    OnSetSeparatorCollapsed?.Invoke(_activeTier, row.Uid, !row.SepCollapsed);
                else
                    OnToggleModUid?.Invoke(_activeTier, row.Uid, false);
                Relayout();
                return true;
            }
            _pressModUid = row.Uid;
            _pressFromActive = true;
            _pressX = mx;
            _pressY = my;
            SelectMod(row.Uid, scrollIntoView: false);
            return true;
        }

        if (_inspector.Exists)
        {
            for (int i = 0; i < 8; i++)
            {
                InspButtonRect(i, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1))
                {
                    HandleInspectorButton(i);
                    return true;
                }
            }

            if (_renaming)
            {
                InspRenameBoxRect(out float rx0, out float rx1, out float ry0, out float ry1);
                if (InspectorCol.Contains(mx, my) && !InspectorCol.OverBar(mx, my) && In(mx, my, rx0, rx1, ry0, ry1))
                    return true;
                CancelRename();
                return true;
            }

            if (_inspector.IsSeparator && InspectorCol.Contains(mx, my) && !InspectorCol.OverBar(mx, my))
            {
                for (int c = 0; c < SepAccentRgb.Length; c++)
                {
                    InspSepSwatchRect(c, out float swx0, out float swx1, out float swy0, out float swy1);
                    if (In(mx, my, swx0, swx1, swy0, swy1))
                    {
                        OnSetSeparatorColor?.Invoke(_inspector.Tier, _inspector.Uid, (byte)c);
                        Relayout();
                        return true;
                    }
                }
            }

            if (InspectorCol.Contains(mx, my) && !InspectorCol.OverBar(mx, my) && _inspector.Overlaps.Length > 0)
            {
                float rel = InspectorCol.ToContent(my) - _inspectorOverlapsY0;
                int oIdx = rel >= 0f ? (int)MathF.Floor(rel / _inspectorOverlapsRowH) : -1;
                if (oIdx >= 0 && oIdx < _inspector.Overlaps.Length)
                {
                    InspectorOverlapVm ov = _inspector.Overlaps[oIdx];
                    if (!string.IsNullOrEmpty(ov.Filename))
                    {
                        InspOverlapControlsRect(oIdx, ov.IsPinned, out float pickX0, out float pickX1, out float rstX0, out float rstX1, out float cy0, out float cy1);
                        if (ov.IsPinned && In(mx, my, rstX0, rstX1, cy0, cy1))
                        {
                            OnClearFilePin?.Invoke(ov.Tier, ov.BucketLabel, ov.Filename);
                            Relayout();
                            return true;
                        }
                        if (In(mx, my, pickX0, pickX1, cy0, cy1))
                        {
                            OpenConflictDropdown(
                                ov.Tier, ov.BucketLabel, ov.Filename,
                                ov.IsPinned, ov.PinnedTarget, ov.LocalParticipates,
                                ov.CandidateUids, ov.WinnerUid, ov.WinnerIsLocal,
                                pickX0, cy0, cy1, pickX1 - pickX0);
                            return true;
                        }
                    }
                    string jumpUid = ov.JumpUid;
                    if (!string.IsNullOrEmpty(jumpUid))
                        SelectMod(jumpUid, scrollIntoView: true);
                }
                return true;
            }
        }

        return true;
    }

    private void HandleFullViewDown(float mx, float my, int clicks)
    {
        if (!FullCol.Contains(mx, my) || FullCol.OverBar(mx, my)) return;
        if (View == ManagerView.AllOverlaps)
        {
            if (!string.IsNullOrEmpty(_pinBannerText))
            {
                PinBannerResetBtnRect(out float brx0, out float brx1, out float bry0, out float bry1);
                if (In(mx, my, brx0, brx1, bry0, bry1))
                {
                    if (ClearPinsArmedNow)
                    {
                        _clearPinsArmed = false;
                        OnClearAllFilePins?.Invoke();
                        Relayout();
                    }
                    else
                    {
                        _clearPinsArmed = true;
                        _clearPinsArmedAt = Clock();
                    }
                    return;
                }
            }
            float cy = FullCol.ToContent(my) - OverlapListY0Offset();
            int idx = cy >= 0f ? (int)MathF.Floor(cy / OverlapRowH) : -1;
            if (idx >= 0 && idx < _overlapRows.Count)
            {
                OverlapRowVm row = _overlapRows[idx];
                OverlapControlsRect(idx, row.IsPinned, out float pickX0, out float pickX1, out float rstX0, out float rstX1, out float cy0, out float cy1);
                if (row.IsPinned && In(mx, my, rstX0, rstX1, cy0, cy1))
                {
                    OnClearFilePin?.Invoke(row.Tier, row.BucketLabel, row.Filename);
                    Relayout();
                    return;
                }
                if (In(mx, my, pickX0, pickX1, cy0, cy1))
                {
                    OpenConflictDropdown(
                        row.Tier, row.BucketLabel, row.Filename,
                        row.IsPinned, row.PinnedTarget, row.LocalParticipates,
                        row.CandidateUids, row.WinnerUid, row.WinnerIsLocal,
                        pickX0, cy0, cy1, pickX1 - pickX0);
                    return;
                }
                if (!row.IsUnmatchedPin && !row.WinnerIsLocal && !string.IsNullOrEmpty(row.WinnerUid))
                {
                    if (clicks >= 2)
                    {
                        if (!string.IsNullOrEmpty(_search))
                        {
                            WorkshopModEntry? targetMod = null;
                            foreach (WorkshopModEntry m in _snap.Mods)
                            {
                                if (m.Uid == row.WinnerUid) { targetMod = m; break; }
                            }
                            if (targetMod != null && !MatchesSearch(targetMod, _search))
                                _search = "";
                        }
                        if (row.Tier != _activeTier)
                            SetTier(row.Tier);
                        SetView(ManagerView.ModManager);
                        SelectMod(row.WinnerUid, scrollIntoView: true);
                    }
                    else
                    {
                        if (row.Tier != _activeTier)
                            SetTier(row.Tier);
                        SelectMod(row.WinnerUid, scrollIntoView: false);
                    }
                }
            }
        }
        else if (View == ManagerView.StatusAndPaths)
        {
            float rowH = 2.6f * Em;
            float relY = FullCol.ToContent(my) - 0.3f * Em;
            int rawIdx = relY >= 0f ? (int)MathF.Floor(relY / rowH) : -1;
            if (rawIdx >= 0 && rawIdx < _statusRows.Count)
            {
                StatusRowVm row = _statusRows[rawIdx];
                if (!string.IsNullOrEmpty(row.CopyPayload))
                {
                    OnCopyText?.Invoke(row.CopyPayload);
                    FlashCopied(row.CopyKey);
                }
            }
        }
    }

    private void OpenConflictDropdown(
        byte tier,
        string bucket,
        string filename,
        bool isPinned,
        string pinnedTarget,
        bool localParticipates,
        string[] candidateUids,
        string fallbackWinnerUid,
        bool fallbackWinnerLocal,
        float anchorX,
        float anchorTop,
        float anchorBottom,
        float minW)
    {
        var labels = new System.Collections.Generic.List<string>(8) { "Auto (load order)" };
        var targets = new System.Collections.Generic.List<string>(8) { "" };
        var seen = new System.Collections.Generic.HashSet<string>(StringComparer.Ordinal);

        string localLabel = tier == 1 ? "development/ (local root)" : "override/ (local root)";
        if (localParticipates || fallbackWinnerLocal)
        {
            if (seen.Add(WorkshopConflictEntry.LocalPinTarget))
            {
                labels.Add(localLabel);
                targets.Add(WorkshopConflictEntry.LocalPinTarget);
            }
        }

        void AddCandidateUid(string uid)
        {
            if (string.IsNullOrEmpty(uid) || !seen.Add(uid)) return;
            labels.Add(FindModTitle(uid));
            targets.Add(uid);
        }

        if (candidateUids.Length > 0)
        {
            foreach (string uid in candidateUids)
                AddCandidateUid(uid);
        }
        else
        {
            if (!fallbackWinnerLocal) AddCandidateUid(fallbackWinnerUid);
            foreach (WorkshopConflictEntry c in _snap.Conflicts)
            {
                if (c.Tier != tier || c.BucketLabel != bucket || !string.Equals(c.Filename, filename, StringComparison.OrdinalIgnoreCase))
                    continue;
                if (!c.WinnerIsLocal) AddCandidateUid(c.WinnerUid);
                foreach (string suid in c.ShadowedUids)
                    AddCandidateUid(suid);
                break;
            }
        }

        if (isPinned && !string.IsNullOrEmpty(pinnedTarget) && !seen.Contains(pinnedTarget))
        {
            string missingLbl = string.Equals(pinnedTarget, WorkshopConflictEntry.LocalPinTarget, StringComparison.Ordinal)
                ? $"{localLabel} (missing/inactive)"
                : $"{FindModTitle(pinnedTarget)} (missing/inactive)";
            labels.Add(missingLbl);
            targets.Add(pinnedTarget);
        }

        int selectedIdx = 0;
        if (isPinned && !string.IsNullOrEmpty(pinnedTarget))
        {
            for (int i = 1; i < targets.Count; i++)
            {
                if (string.Equals(targets[i], pinnedTarget, StringComparison.Ordinal))
                {
                    selectedIdx = i;
                    break;
                }
            }
        }

        float dropW = minW;
        if (Small != null)
        {
            foreach (string lbl in labels)
                dropW = MathF.Max(dropW, UiText.Measure(Small, lbl) + 1.8f * Em);
        }
        dropW = MathF.Min(dropW, MathF.Max(minW, MathF.Min(W - 2f * Pad, 26f * Em)));
        float dropX = MathF.Min(anchorX, MathF.Max(X + Pad, X + W - Pad - dropW));

        ProfileDrop.Close();
        ConflictDrop.OpenAt(
            labels.ToArray(),
            selectedIdx,
            new ConflictDropContext { Tier = tier, BucketLabel = bucket, Filename = filename, Targets = targets.ToArray() },
            dropX,
            anchorTop,
            anchorBottom,
            dropW,
            1.55f * Em,
            VpH - Pad);
    }

    private void CommitAddSeparator()
    {
        string title = _newSepName.Trim();
        byte color = _newSepColor;
        _creatingSep = false;
        _newSepName = "";
        OnAddSeparator?.Invoke(_activeTier, string.IsNullOrEmpty(title) ? "Section" : title, color);
        Relayout();
    }

    private void MoveInspectorOrderSlot(byte tier, string uid, int slot)
    {
        if (!_inspector.Enabled || _inspector.RawActiveSlot < 0) return;
        int target = slot switch
        {
            1 => _inspector.RawActiveSlot > 0 ? 0 : -1,
            2 => _inspector.RawActiveSlot > 0 ? ComputeVisualStepSlot(uid, -1) : -1,
            3 => _inspector.RawActiveSlot + 1 < _inspector.RawActiveTotal ? ComputeVisualStepSlot(uid, 1) : -1,
            4 => _inspector.RawActiveSlot + 1 < _inspector.RawActiveTotal ? Math.Max(0, _inspector.RawActiveTotal - 1) : -1,
            _ => -1,
        };
        if (target < 0) return;
        OnActivateModUidAt?.Invoke(tier, uid, target);
        Relayout();
        ScrollToActiveMod(uid);
    }

    private void BeginInspectorRename()
    {
        _renaming = !_renaming;
        if (_renaming)
        {
            _renameText = _inspector.DisplayTitle;
            InspectorCol.Offset = 0f;
        }
        RebuildView();
    }

    private void HandleInspectorButton(int slot)
    {
        if (!_inspector.Exists) return;
        string uid = _inspector.Uid;
        byte tier = _inspector.Tier;
        if (slot >= 1 && slot <= 4)
        {
            MoveInspectorOrderSlot(tier, uid, slot);
            return;
        }
        if (_inspector.IsSeparator)
        {
            switch (slot)
            {
                case 0:
                    OnSetSeparatorCollapsed?.Invoke(tier, uid, !_inspector.SepCollapsed);
                    Relayout();
                    break;
                case 5:
                    BeginInspectorRename();
                    break;
                case 6:
                    if (_inspector.SectionModCount > 0)
                    {
                        OnDisableModsBatch?.Invoke(tier, _inspector.SectionModUids);
                        Relayout();
                    }
                    break;
                case 7:
                    OnRemoveSeparator?.Invoke(tier, uid);
                    Relayout();
                    break;
            }
            return;
        }
        switch (slot)
        {
            case 0:
                if (_inspector.Source != 2)
                {
                    OnToggleModUid?.Invoke(tier, uid, !_inspector.Enabled);
                    Relayout();
                }
                break;
            case 5:
                BeginInspectorRename();
                break;
            case 6:
                if (_inspector.SteamId > 0)
                {
                    OnCopyText?.Invoke(_inspector.UrlText);
                    FlashCopied("url");
                }
                else if (_inspector.CanCreateManifest && (OnCreateManifest?.Invoke(uid) ?? false))
                {
                    FlashCopied("manifest");
                    Relayout();
                }
                break;
            case 7:
                if (!string.IsNullOrEmpty(_inspector.PathText))
                {
                    OnCopyText?.Invoke(_inspector.PathText);
                    FlashCopied("path");
                }
                break;
        }
    }

    private void HandleFooterButton(int slot)
    {
        switch (slot)
        {
            case 0:
                if (!_lastFetchInFlight)
                {
                    OnFetchMetadata?.Invoke();
                    Relayout();
                }
                break;
            case 1:
                if (!ResetArmedNow)
                {
                    _resetArmed = true;
                    _resetArmedAt = Clock();
                }
                else
                {
                    _resetArmed = false;
                    OnResetTierOrder?.Invoke(_activeTier);
                    Relayout();
                }
                break;
            case 2:
                OnCopyText?.Invoke(ReportProvider?.Invoke() ?? "");
                FlashCopied("report");
                break;
            case 3:
                OnRefresh?.Invoke();
                Relayout();
                break;
        }
    }

    public bool MouseMove(float mx, float my)
    {
        _lastMx = mx;
        _lastMy = my;
        if (!Open) return false;

        if (ProfileDrop.Open)
        {
            ProfileDrop.MouseMove(mx, my);
            return true;
        }
        if (ConflictDrop.Open)
        {
            ConflictDrop.MouseMove(mx, my);
            return true;
        }

        if (_moving)
        {
            X = Window.ClampAxis(mx - _mgx, W, VpW);
            Y = Window.ClampAxis(my - _mgy, H, VpH);
            Place();
            return true;
        }

        if (InactiveCol.MouseMove(mx, my) || ActiveCol.MouseMove(mx, my) || InspectorCol.MouseMove(mx, my) || FullCol.MouseMove(mx, my))
            return true;

        if (!string.IsNullOrEmpty(_pressModUid) && !_dragging)
        {
            float dx = mx - _pressX, dy = my - _pressY;
            if (dx * dx + dy * dy >= DragSlop * DragSlop)
            {
                _dragging = true;
                _dragModUid = _pressModUid;
                _dragFromActive = _pressFromActive;
                _dragIsSeparator = FindIsSeparator(_dragModUid);
                _dragTitle = FindModTitle(_dragModUid);
                Tip.Cut();
            }
        }

        if (_dragging)
        {
            UpdateDragTarget(mx, my);
            return true;
        }

        UpdateHover(mx, my);
        return Contains(mx, my);
    }

    private void UpdateDragTarget(float mx, float my)
    {
        _dropOnActive = ActiveCol.Contains(mx, my);
        _dropOnInactive = InactiveCol.Contains(mx, my);
        if (_dropOnActive)
        {
            float edge = 1.4f * Em;
            if (my < ActiveCol.Y + edge) ActiveCol.ScrollBy(-0.55f * Em);
            else if (my > ActiveCol.Y + ActiveCol.H - edge) ActiveCol.ScrollBy(0.55f * Em);

            float cy = ActiveCol.ToContent(my) - 0.2f * Em;
            int slot = (int)MathF.Round(cy / RowH);
            _dropVisualSlot = Math.Clamp(slot, 0, _activeRows.Count);
        }
    }

    public bool MouseUp()
    {
        bool dropUp = ProfileDrop.MouseUp() | ConflictDrop.MouseUp();
        bool consumed = _pressed || dropUp;
        _pressed = false;
        _moving = false;
        InactiveCol.MouseUp();
        ActiveCol.MouseUp();
        InspectorCol.MouseUp();
        FullCol.MouseUp();

        if (_dragging)
        {
            string dragUid = _dragModUid;
            bool fromActive = _dragFromActive;
            bool dropActive = _dropOnActive;
            bool dropInactive = _dropOnInactive;
            bool dragIsSep = _dragIsSeparator;
            int visualSlot = _dropVisualSlot;

            _dragging = false;
            _dragModUid = "";
            _dragIsSeparator = false;
            _pressModUid = "";
            _dropOnActive = false;
            _dropOnInactive = false;

            if (dropActive)
            {
                int srcVisIdx = fromActive ? FindActiveRowIndex(dragUid) : -1;
                if (srcVisIdx >= 0 && (visualSlot == srcVisIdx || visualSlot == srcVisIdx + 1))
                    return true;
                int rawSlot = ResolveUnfilteredActiveSlot(visualSlot);
                int targetSlot = ComputePostRemovalTargetSlot(dragUid, fromActive, rawSlot);
                if (targetSlot >= 0)
                {
                    OnActivateModUidAt?.Invoke(_activeTier, dragUid, targetSlot);
                    _selectedUid = dragUid;
                    Relayout();
                }
            }
            else if (dropInactive && fromActive && !dragIsSep)
            {
                OnToggleModUid?.Invoke(_activeTier, dragUid, false);
                _selectedUid = dragUid;
                Relayout();
            }
            return true;
        }

        _pressModUid = "";
        return consumed;
    }

    private int ResolveUnfilteredActiveSlot(int visualSlot)
    {
        if (_activeRows.Count == 0) return _unfilteredActiveCount;
        if (visualSlot <= 0) return _activeRows[0].RawActiveSlot;
        if (visualSlot >= _activeRows.Count)
        {
            ModRowVm last = _activeRows[^1];
            return last.IsSeparator && last.SepCollapsed
                ? last.RawActiveSlot + 1 + last.SectionModCount
                : last.RawActiveSlot + 1;
        }
        return _activeRows[visualSlot].RawActiveSlot;
    }

    private int ComputePostRemovalTargetSlot(string dragUid, bool fromActive, int rawSlot)
    {
        if (!fromActive) return Math.Clamp(rawSlot, 0, _unfilteredActiveCount);
        if (!_activeIndexByUid.TryGetValue(dragUid, out int srcIdx)) return -1;
        if (rawSlot == srcIdx || rawSlot == srcIdx + 1) return -1;
        int adjusted = rawSlot > srcIdx ? rawSlot - 1 : rawSlot;
        return Math.Clamp(adjusted, 0, Math.Max(0, _unfilteredActiveCount - 1));
    }

    public bool MouseWheel(int dy)
    {
        if (!Open) return false;
        if (ProfileDrop.Open) { ProfileDrop.MouseWheel(dy); return true; }
        if (ConflictDrop.Open) { ConflictDrop.MouseWheel(dy); return true; }
        float step = WheelEm * Em;
        if (View == ManagerView.ModManager)
        {
            if (InactiveCol.Contains(_lastMx, _lastMy)) { InactiveCol.MouseWheel(dy, step); Tip.Cut(); UpdateHover(_lastMx, _lastMy); return true; }
            if (ActiveCol.Contains(_lastMx, _lastMy)) { ActiveCol.MouseWheel(dy, step); Tip.Cut(); UpdateHover(_lastMx, _lastMy); return true; }
            if (InspectorCol.Contains(_lastMx, _lastMy)) { InspectorCol.MouseWheel(dy, step); Tip.Cut(); UpdateHover(_lastMx, _lastMy); return true; }
        }
        else if (FullCol.Contains(_lastMx, _lastMy))
        {
            FullCol.MouseWheel(dy, step);
            Tip.Cut();
            UpdateHover(_lastMx, _lastMy);
            return true;
        }
        return Contains(_lastMx, _lastMy);
    }

    public bool KeyDown(uint sdlKey, int sdlMods = 0)
    {
        if (!Open) return false;
        if (ProfileDrop.Open)
        {
            if (sdlKey == SdlKeyEscape) ProfileDrop.Close();
            return true;
        }
        if (ConflictDrop.Open)
        {
            if (sdlKey == SdlKeyEscape) ConflictDrop.Close();
            return true;
        }
        if (_dragging)
        {
            if (sdlKey == SdlKeyEscape) CancelDrag();
            return true;
        }
        bool alt = (sdlMods & SdlKeymod.LAlt) != 0;
        bool ctrl = (sdlMods & SdlKeymod.Ctrl) != 0;

        if (_creatingProfile)
        {
            if (ctrl && sdlKey == SdlKeyV)
            {
                string clip = SanitizeSingleLinePaste(OnReadClipboard?.Invoke(), 48);
                if (!string.IsNullOrEmpty(clip))
                    _newProfileName = AppendSingleLine(_newProfileName, clip, 48);
                return true;
            }
            switch (sdlKey)
            {
                case SdlKeyEscape:
                    _creatingProfile = false;
                    _newProfileName = "";
                    return true;
                case SdlKeyReturn:
                case SdlKeyKpEnter:
                    string name = _newProfileName.Trim();
                    if (string.IsNullOrEmpty(name))
                    {
                        HudToast.Push("Profile Name Required", "Enter a profile name first", ToastKind.Warn);
                        return true;
                    }
                    if (OnCreateProfile?.Invoke(name, true) ?? false)
                    {
                        _creatingProfile = false;
                        _newProfileName = "";
                        Relayout();
                    }
                    return true;
                case SdlKeyBackspace:
                    _newProfileName = TrimLastRune(_newProfileName);
                    return true;
            }
            return true;
        }

        if (_creatingSep)
        {
            if (ctrl && sdlKey == SdlKeyV)
            {
                string clip = SanitizeSingleLinePaste(OnReadClipboard?.Invoke(), 48);
                if (!string.IsNullOrEmpty(clip))
                    _newSepName = AppendSingleLine(_newSepName, clip, 48);
                return true;
            }
            switch (sdlKey)
            {
                case SdlKeyEscape:
                    _creatingSep = false;
                    _newSepName = "";
                    return true;
                case SdlKeyReturn:
                case SdlKeyKpEnter:
                    CommitAddSeparator();
                    return true;
                case SdlKeyBackspace:
                    _newSepName = TrimLastRune(_newSepName);
                    return true;
            }
            return true;
        }

        if (_settingsPathFocused)
        {
            if (SettingsRowDisabled(10, out _))
            {
                _settingsPathFocused = false;
                return true;
            }
            if (ctrl && sdlKey == SdlKeyV)
            {
                string clip = SanitizeSingleLinePaste(OnReadClipboard?.Invoke(), 1024);
                if (!string.IsNullOrEmpty(clip))
                    _settingsPathInput = clip;
                return true;
            }
            switch (sdlKey)
            {
                case SdlKeyEscape:
                    _settingsPathFocused = false;
                    return true;
                case SdlKeyReturn:
                case SdlKeyKpEnter:
                    CommitSettingsPath();
                    return true;
                case SdlKeyBackspace:
                    _settingsPathInput = TrimLastRune(_settingsPathInput);
                    return true;
            }
            return true;
        }

        if (_linkPathFocused)
        {
            if (ctrl && sdlKey == SdlKeyV)
            {
                string clip = SanitizeSingleLinePaste(OnReadClipboard?.Invoke(), 1024);
                if (!string.IsNullOrEmpty(clip))
                    _linkPathText = clip;
                return true;
            }
            switch (sdlKey)
            {
                case SdlKeyEscape:
                    _linkPathFocused = false;
                    return true;
                case SdlKeyReturn:
                case SdlKeyKpEnter:
                    CommitAddLink();
                    return true;
                case SdlKeyBackspace:
                    _linkPathText = TrimLastRune(_linkPathText);
                    return true;
            }
            return true;
        }

        if (_renaming)
        {
            if (ctrl && sdlKey == SdlKeyV)
            {
                string clip = SanitizeSingleLinePaste(OnReadClipboard?.Invoke(), 120);
                if (!string.IsNullOrEmpty(clip))
                    _renameText = AppendSingleLine(_renameText, clip, 120);
                return true;
            }
            switch (sdlKey)
            {
                case SdlKeyEscape:
                    _renaming = false;
                    _renameText = "";
                    Relayout();
                    return true;
                case SdlKeyReturn:
                case SdlKeyKpEnter:
                    if (!string.IsNullOrEmpty(_selectedUid))
                        OnSetTitleUid?.Invoke(_selectedUid, _renameText);
                    _renaming = false;
                    _renameText = "";
                    Relayout();
                    return true;
                case SdlKeyBackspace:
                    _renameText = TrimLastRune(_renameText);
                    return true;
            }
            return true;
        }

        if (_searchFocused)
        {
            if (ctrl && sdlKey == SdlKeyV)
            {
                string clip = SanitizeSingleLinePaste(OnReadClipboard?.Invoke(), 64);
                if (!string.IsNullOrEmpty(clip))
                {
                    _search = AppendSingleLine(_search, clip, 64);
                    RebuildView();
                }
                return true;
            }
            switch (sdlKey)
            {
                case SdlKeyEscape:
                case SdlKeyReturn:
                case SdlKeyKpEnter:
                    _searchFocused = false;
                    return true;
                case SdlKeyBackspace:
                    if (_search.Length > 0)
                    {
                        _search = TrimLastRune(_search);
                        RebuildView();
                    }
                    return true;
            }
            if (sdlKey != SdlKeyUp && sdlKey != SdlKeyDown)
                return true;
        }

        if (ctrl && sdlKey == SdlKeyF && (View == ManagerView.ModManager || View == ManagerView.AllOverlaps))
        {
            _searchFocused = true;
            return true;
        }

        switch (sdlKey)
        {
            case SdlKeyEscape:
                if (View != ManagerView.ModManager) { SetView(ManagerView.ModManager); return true; }
                Close();
                return false;

            case SdlKeyUp:
            case SdlKeyDown:
                if (View == ManagerView.ModManager)
                {
                    int delta = sdlKey == SdlKeyUp ? -1 : 1;
                    if (alt)
                        MoveSelectedActiveBy(delta);
                    else
                        StepSelection(delta);
                }
                else
                {
                    FullCol.ScrollBy((sdlKey == SdlKeyUp ? -1 : 1) * 2.6f * Em);
                }
                return true;

            case SdlKeySpace:
            case SdlKeyReturn:
            case SdlKeyKpEnter:
                if (View == ManagerView.ModManager && _inspector.Exists && _inspector.Source != 2)
                {
                    if (_inspector.IsSeparator)
                        OnSetSeparatorCollapsed?.Invoke(_inspector.Tier, _inspector.Uid, !_inspector.SepCollapsed);
                    else
                        OnToggleModUid?.Invoke(_inspector.Tier, _inspector.Uid, !_inspector.Enabled);
                    Relayout();
                }
                return true;
        }

        return true;
    }

    public void TextInput(string s)
    {
        if (!Open || ProfileDrop.Open || ConflictDrop.Open || string.IsNullOrEmpty(s)) return;
        if (_creatingProfile)
        {
            _newProfileName = AppendSingleLine(_newProfileName, s, 48);
            return;
        }
        if (_creatingSep)
        {
            _newSepName = AppendSingleLine(_newSepName, s, 48);
            return;
        }
        if (_settingsPathFocused)
        {
            if (SettingsRowDisabled(10, out _))
            {
                _settingsPathFocused = false;
                return;
            }
            _settingsPathInput = AppendSingleLine(_settingsPathInput, s, 1024);
            return;
        }
        if (_linkPathFocused)
        {
            _linkPathText = AppendSingleLine(_linkPathText, s, 1024);
            return;
        }
        if (_renaming)
        {
            _renameText = AppendSingleLine(_renameText, s, 120);
            return;
        }
        if (_searchFocused)
        {
            string next = AppendSingleLine(_search, s, 64);
            if (!string.Equals(next, _search, StringComparison.Ordinal))
            {
                _search = next;
                RebuildView();
            }
        }
    }

    private void SelectMod(string uid, bool scrollIntoView)
    {
        if (_selectedUid == uid)
        {
            if (scrollIntoView) ScrollToMod(uid);
            return;
        }
        _selectedUid = uid;
        _renaming = false;
        InspectorCol.Offset = 0f;
        RebuildView();
        if (scrollIntoView) ScrollToMod(uid);
    }

    private void ScrollToMod(string uid)
    {
        if (_activeIndexByUid.ContainsKey(uid))
            ScrollToActiveMod(uid);
        else
            ScrollToInactiveMod(uid);
    }

    private void ScrollToActiveMod(string uid)
    {
        for (int i = 0; i < _activeRows.Count; i++)
        {
            if (_activeRows[i].Uid != uid) continue;
            EnsureVisible(ActiveCol, 0.2f * Em + i * RowH, RowH);
            return;
        }
    }

    private void ScrollToInactiveMod(string uid)
    {
        for (int i = 0; i < _inactiveRows.Count; i++)
        {
            if (_inactiveRows[i].Uid != uid) continue;
            EnsureVisible(InactiveCol, 0.2f * Em + i * RowH, RowH);
            return;
        }
    }

    private static void EnsureVisible(ScrollColumn col, float top, float rowH)
    {
        if (top < col.Offset) col.Offset = top;
        else if (top + rowH > col.Offset + col.H) col.Offset = top + rowH - col.H;
        col.Clamp();
    }

    private int FindActiveRowIndex(string uid)
    {
        for (int i = 0; i < _activeRows.Count; i++)
            if (_activeRows[i].Uid == uid) return i;
        return -1;
    }

    private int FindInactiveRowIndex(string uid)
    {
        for (int i = 0; i < _inactiveRows.Count; i++)
            if (_inactiveRows[i].Uid == uid) return i;
        return -1;
    }

    private int ComputeVisualStepSlot(string uid, int delta)
    {
        if (!_activeIndexByUid.TryGetValue(uid, out int rawSlot)) return -1;
        int maxPost = Math.Max(0, _unfilteredActiveCount - 1);
        int visIdx = FindActiveRowIndex(uid);
        int targetVis = visIdx >= 0 ? visIdx + delta : -1;
        if (visIdx >= 0 && targetVis >= 0 && targetVis < _activeRows.Count)
        {
            ModRowVm neighbor = _activeRows[targetVis];
            int preRemovalSlot = delta < 0
                ? neighbor.RawActiveSlot
                : neighbor.IsSeparator && neighbor.SepCollapsed
                    ? neighbor.RawActiveSlot + 1 + neighbor.SectionModCount
                    : neighbor.RawActiveSlot + 1;
            int computed = ComputePostRemovalTargetSlot(uid, true, preRemovalSlot);
            if (computed >= 0) return computed;
        }
        return Math.Clamp(rawSlot + delta, 0, maxPost);
    }

    private void StepSelection(int delta)
    {
        if (_activeRows.Count == 0 && _inactiveRows.Count == 0) return;
        int actIdx = FindActiveRowIndex(_selectedUid);
        if (actIdx >= 0)
        {
            int next = Math.Clamp(actIdx + delta, 0, _activeRows.Count - 1);
            SelectMod(_activeRows[next].Uid, scrollIntoView: true);
            return;
        }
        int inIdx = FindInactiveRowIndex(_selectedUid);
        if (inIdx >= 0)
        {
            int next = Math.Clamp(inIdx + delta, 0, _inactiveRows.Count - 1);
            SelectMod(_inactiveRows[next].Uid, scrollIntoView: true);
            return;
        }
        string fallback = _activeRows.Count > 0 ? _activeRows[0].Uid : _inactiveRows[0].Uid;
        SelectMod(fallback, scrollIntoView: true);
    }

    private void MoveSelectedActiveBy(int delta)
    {
        if (!_inspector.Exists || !_inspector.Enabled || _inspector.RawActiveSlot < 0) return;
        int target = ComputeVisualStepSlot(_inspector.Uid, delta);
        if (target < 0 || target == _inspector.RawActiveSlot) return;
        OnActivateModUidAt?.Invoke(_inspector.Tier, _inspector.Uid, target);
        Relayout();
        ScrollToActiveMod(_inspector.Uid);
    }

    private string FindModTitle(string uid)
    {
        foreach (WorkshopModEntry m in _snap.Mods)
            if (m.Uid == uid) return m.DisplayTitle;
        return uid;
    }

    private bool FindIsSeparator(string uid)
    {
        foreach (WorkshopModEntry m in _snap.Mods)
            if (m.Uid == uid) return m.IsSeparator;
        return false;
    }

    private void UpdateHover(float mx, float my)
    {
        CloseRect(out float cx0, out float cx1, out float cy0, out float cy1);
        _hoverClose = In(mx, my, cx0, cx1, cy0, cy1);

        _hoverView = -1;
        for (int i = 0; i < ViewNames.Length; i++)
        {
            ViewTabRect(i, out float tx0, out float tx1, out float ty0, out float ty1);
            if (In(mx, my, tx0, tx1, ty0, ty1)) { _hoverView = i; break; }
        }

        _hoverFooterBtn = -1;
        for (int i = 0; i < FooterLabels.Length; i++)
        {
            FooterButtonRect(i, out float fx0, out float fx1, out float fy0, out float fy1);
            if (In(mx, my, fx0, fx1, fy0, fy1)) { _hoverFooterBtn = i; break; }
        }

        _hoverInspBtn = -1;
        _hoverOverlapIdx = -1;
        _hoverInspOvResetIdx = -1;
        _hoverInspOvPickerIdx = -1;
        _hoverFullOverlapIdx = -1;
        _hoverOverlapResetIdx = -1;
        _hoverOverlapPickerIdx = -1;
        _hoverPinBannerReset = false;
        _hoverModUid = "";
        _hoverModActive = false;
        _hoverInlineBtn = -1;
        _hoverDevBtn = -1;
        _hoverDevLinkRemove = -1;
        _hoverAddSepBtn = false;
        _hoverSepColor = -1;
        _hoverInspSepColor = -1;
        _hoverSettingsBtn = -1;
        _hoverTierBtn = -1;
        _hoverPrioBtn = -1;
        _hoverOverlapFilter = -1;
        _hoverProfileBtn = -1;
        _hoverSourceFilter = -1;
        _hoverToggleAll = -1;
        _hoverSepCreateBtn = -1;
        _hoverAutoSort = false;
        _hoverDevMaster = false;

        if (!_dragging)
        {
            if (View == ManagerView.ModManager)
            {
                for (int t = 0; t < 2; t++)
                {
                    TierSegmentRect(t, out float tx0, out float tx1, out float ty0, out float ty1);
                    if (In(mx, my, tx0, tx1, ty0, ty1)) { _hoverTierBtn = t; break; }
                }
                if (KnobEditable(_activeTier == 1 ? WorkshopKnobs.DevPriority : WorkshopKnobs.Priority))
                {
                    for (int p = 0; p < 2; p++)
                    {
                        PrioritySegmentRect(p, out float px0, out float px1, out float py0, out float py1);
                        if (In(mx, my, px0, px1, py0, py1)) { _hoverPrioBtn = p; break; }
                    }
                }
                for (int s = 0; s < 5; s++)
                {
                    if (s == 0 && _creatingProfile) continue;
                    ProfileBtnRect(s, out float bx0, out float bx1, out float by0, out float by1);
                    if (In(mx, my, bx0, bx1, by0, by1)) { _hoverProfileBtn = s; break; }
                }
                for (int f = 0; f < SourceFilterLabels.Length; f++)
                {
                    SourceFilterRect(f, out float fx0, out float fx1, out float fy0, out float fy1);
                    if (fx1 > fx0 + 0.5f * Em && In(mx, my, fx0, fx1, fy0, fy1)) { _hoverSourceFilter = f; break; }
                }
                AutoSortBtnRect(out float as0, out float as1, out float asy0, out float asy1);
                _hoverAutoSort = In(mx, my, as0, as1, asy0, asy1);
                DevMasterBtnRect(out float dm0, out float dm1, out float dmy0, out float dmy1);
                _hoverDevMaster = In(mx, my, dm0, dm1, dmy0, dmy1);
            }
            else if (View == ManagerView.AllOverlaps)
            {
                for (int f = 0; f < OverlapFilterLabels.Length; f++)
                {
                    OverlapFilterRect(f, out float fx0, out float fx1, out float fy0, out float fy1);
                    if (In(mx, my, fx0, fx1, fy0, fy1)) { _hoverOverlapFilter = f; break; }
                }
            }
        }

        if (View == ManagerView.DevHotReload)
        {
            UpdateDevHover(mx, my);
            Tip.Leave();
            return;
        }

        if (View == ManagerView.Settings)
        {
            UpdateSettingsHover(mx, my);
            Tip.Leave();
            return;
        }

        if (View == ManagerView.AllOverlaps)
        {
            if (FullCol.Contains(mx, my) && !FullCol.OverBar(mx, my))
            {
                if (!string.IsNullOrEmpty(_pinBannerText))
                {
                    PinBannerResetBtnRect(out float brx0, out float brx1, out float bry0, out float bry1);
                    _hoverPinBannerReset = In(mx, my, brx0, brx1, bry0, bry1);
                }
                if (!_hoverPinBannerReset)
                {
                    float cy = FullCol.ToContent(my) - OverlapListY0Offset();
                    int idx = cy >= 0f ? (int)MathF.Floor(cy / OverlapRowH) : -1;
                    if (idx >= 0 && idx < _overlapRows.Count)
                    {
                        _hoverFullOverlapIdx = idx;
                        OverlapRowVm r = _overlapRows[idx];
                        OverlapControlsRect(idx, r.IsPinned, out float pickX0, out float pickX1, out float rstX0, out float rstX1, out float ovy0, out float ovy1);
                        if (r.IsPinned && In(mx, my, rstX0, rstX1, ovy0, ovy1))
                            _hoverOverlapResetIdx = idx;
                        else if (In(mx, my, pickX0, pickX1, ovy0, ovy1))
                            _hoverOverlapPickerIdx = idx;
                    }
                }
            }
            Tip.Leave();
            return;
        }

        if (View != ManagerView.ModManager)
        {
            Tip.Leave();
            return;
        }

        PaneToggleAllRect(false, out float ix0, out float ix1, out float iy0, out float iy1);
        if (In(mx, my, ix0, ix1, iy0, iy1)) _hoverToggleAll = 0;

        if (_creatingSep)
        {
            SepCreateCommitRect(out float ad0, out float ad1, out float ady0, out float ady1);
            SepCreateCancelRect(out float cn0, out float cn1, out float cny0, out float cny1);
            if (In(mx, my, ad0, ad1, ady0, ady1)) _hoverSepCreateBtn = 0;
            else if (In(mx, my, cn0, cn1, cny0, cny1)) _hoverSepCreateBtn = 1;
            for (int c = 0; c < SepAccentRgb.Length; c++)
            {
                SepCreateColorRect(c, out float scx0, out float scx1, out float scy0, out float scy1);
                if (In(mx, my, scx0, scx1, scy0, scy1)) { _hoverSepColor = c; break; }
            }
        }
        else
        {
            PaneAddSepRect(out float spx0, out float spx1, out float spy0, out float spy1);
            _hoverAddSepBtn = In(mx, my, spx0, spx1, spy0, spy1);
            PaneToggleAllRect(true, out float ax0, out float ax1, out float ay0, out float ay1);
            if (In(mx, my, ax0, ax1, ay0, ay1)) _hoverToggleAll = 1;
        }

        if (_inspector.Exists)
        {
            for (int i = 0; i < 8; i++)
            {
                InspButtonRect(i, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1)) { _hoverInspBtn = i; break; }
            }
            if (_inspector.IsSeparator && InspectorCol.Contains(mx, my) && !InspectorCol.OverBar(mx, my))
            {
                for (int c = 0; c < SepAccentRgb.Length; c++)
                {
                    InspSepSwatchRect(c, out float swx0, out float swx1, out float swy0, out float swy1);
                    if (In(mx, my, swx0, swx1, swy0, swy1)) { _hoverInspSepColor = c; break; }
                }
            }
            if (InspectorCol.Contains(mx, my) && !InspectorCol.OverBar(mx, my) && _inspector.Overlaps.Length > 0)
            {
                float rel = InspectorCol.ToContent(my) - _inspectorOverlapsY0;
                int oIdx = rel >= 0f ? (int)MathF.Floor(rel / _inspectorOverlapsRowH) : -1;
                if (oIdx >= 0 && oIdx < _inspector.Overlaps.Length)
                {
                    _hoverOverlapIdx = oIdx;
                    InspectorOverlapVm ov = _inspector.Overlaps[oIdx];
                    if (!string.IsNullOrEmpty(ov.Filename))
                    {
                        InspOverlapControlsRect(oIdx, ov.IsPinned, out float pickX0, out float pickX1, out float rstX0, out float rstX1, out float ipy0, out float ipy1);
                        if (ov.IsPinned && In(mx, my, rstX0, rstX1, ipy0, ipy1))
                            _hoverInspOvResetIdx = oIdx;
                        else if (In(mx, my, pickX0, pickX1, ipy0, ipy1))
                            _hoverInspOvPickerIdx = oIdx;
                    }
                }
            }
        }

        int inIdx = RowIndexAt(InactiveCol, _inactiveRows.Count, mx, my);
        if (inIdx >= 0)
        {
            ModRowVm r = _inactiveRows[inIdx];
            _hoverModUid = r.Uid;
            _hoverModActive = false;
            if (r.Source != 2)
            {
                InlineInactiveAddRect(inIdx, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1)) _hoverInlineBtn = 0;
            }
            if (r.HasWarning && !string.IsNullOrEmpty(r.WarningTip))
            {
                float top = InactiveCol.ToScreen(0.2f * Em + inIdx * RowH);
                Tip.Hover(r, r.WarningTip, InactiveCol.X + Em, top, top + RowH);
                return;
            }
        }

        int actIdx = RowIndexAt(ActiveCol, _activeRows.Count, mx, my);
        if (actIdx >= 0)
        {
            ModRowVm r = _activeRows[actIdx];
            _hoverModUid = r.Uid;
            _hoverModActive = true;
            for (int b = 0; b < 3; b++)
            {
                InlineActiveBtnRect(actIdx, b, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1)) { _hoverInlineBtn = b; break; }
            }
            if (r.HasWarning && !string.IsNullOrEmpty(r.WarningTip))
            {
                float top = ActiveCol.ToScreen(0.2f * Em + actIdx * RowH);
                Tip.Hover(r, r.WarningTip, ActiveCol.X + Em, top, top + RowH);
                return;
            }
        }

        Tip.Leave();
    }
}
