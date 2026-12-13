using System;
using CX.Framework;
using CX.Graphics;
using CX.Ui;

namespace CX.Services.Workshop;

public sealed partial class WorkshopWindow
{
    private const string HintLinkPath = "Paste local mod/asset folder path to link directly...";
    private const string DevSecLinks = "LINKED EXTERNAL FOLDERS (DEV / OVERRIDE)";
    private const string DevSecEvents = "LIVE HOT-RELOAD FEED (WATCHED DEV ASSETS)";
    private const string DevEmptyLinks = "No linked external folders. Paste a path above and click Add Link.";
    private const string DevEmptyEvents = "No hot-reload events yet. Edit textures, models, walkmeshes, materials, or shaders in Dev folders to update live.";
    private const string DevPrioPkgsLbl = "Dev Prio: Pkgs Win";
    private const string DevPrioRootLbl = "Dev Prio: Root Wins";
    private const string DevReloadNowLbl = "Reload Dev Now";
    private const string DevLinkLabel = "Link Folder:";
    private const string DevPasteLbl = "Paste";
    private const string DevTierDevLbl = "Tier: Dev";
    private const string DevTierOvrLbl = "Tier: Override";
    private const string DevAddLinkLbl = "Add Link";
    private const string DevRemoveLbl = "Remove";

    private int _hoverDevBtn = -1;

    private void DevBarBounds(out float bx0, out float bx1, out float by0, out float by1)
    {
        bx0 = X + Pad;
        bx1 = X + W - Pad;
        by0 = BodyTop();
        by1 = by0 + DevControlBarH;
    }

    internal void DevControlBtnRect(int slot, out float x0, out float x1, out float y0, out float y1)
    {
        DevBarBounds(out float bx0, out float bx1, out float by0, out _);
        float row1Y = by0 + 0.35f * Em;
        float row2Y = by0 + 2.35f * Em;
        float btnH = 1.65f * Em;
        float gap = 0.45f * Em;

        switch (slot)
        {
            case 0: // Watchdog ON/OFF
                x0 = bx0 + 0.55f * Em;
                x1 = x0 + 8.6f * Em;
                y0 = row1Y;
                y1 = y0 + btnH;
                break;
            case 1: // Dev Tier ON/OFF
                DevControlBtnRect(0, out _, out float prev1, out _, out _);
                x0 = prev1 + gap;
                x1 = x0 + 8.6f * Em;
                y0 = row1Y;
                y1 = y0 + btnH;
                break;
            case 2: // Dev Priority mode
                DevControlBtnRect(1, out _, out float prev2, out _, out _);
                x0 = prev2 + gap;
                x1 = x0 + 11.2f * Em;
                y0 = row1Y;
                y1 = y0 + btnH;
                break;
            case 3: // Reload Dev Now
                DevControlBtnRect(2, out _, out float prev3, out _, out _);
                x0 = prev3 + gap;
                x1 = x0 + 8.8f * Em;
                y0 = row1Y;
                y1 = y0 + btnH;
                break;
            case 6: // Add Link (rightmost on Row 2)
                x1 = bx1 - 0.55f * Em;
                x0 = x1 - 5.6f * Em;
                y0 = row2Y;
                y1 = y0 + btnH;
                break;
            case 5: // Tier toggle
                DevControlBtnRect(6, out float addX0, out _, out _, out _);
                x1 = addX0 - gap;
                x0 = x1 - 8.2f * Em;
                y0 = row2Y;
                y1 = y0 + btnH;
                break;
            default: // case 4: Paste
                DevControlBtnRect(5, out float tierX0, out _, out _, out _);
                x1 = tierX0 - gap;
                x0 = x1 - 4.2f * Em;
                y0 = row2Y;
                y1 = y0 + btnH;
                break;
        }
    }

    internal void DevLinkInputRect(out float ix0, out float ix1, out float iy0, out float iy1)
    {
        DevBarBounds(out float bx0, out _, out _, out _);
        DevControlBtnRect(4, out float pasteX0, out _, out iy0, out iy1);
        float labelW = 6.2f * Em;
        ix0 = bx0 + 0.55f * Em + labelW;
        ix1 = MathF.Max(ix0 + 4f * Em, pasteX0 - 0.45f * Em);
    }

    internal void DevLinkRowRemoveRect(int linkIdx, out float x0, out float x1, out float y0, out float y1)
    {
        float rowH = 2.6f * Em;
        float sy = FullCol.ToScreen(0.3f * Em + (1 + linkIdx) * rowH);
        float right = RowContentRight(FullCol);
        x1 = right - 0.35f * Em;
        x0 = MathF.Max(FullCol.X + 4f * Em, x1 - 5.0f * Em);
        y0 = sy + 0.42f * Em;
        y1 = sy + rowH - 0.52f * Em;
    }

    private void DrawDevTabBody(VertexBatch b, Skin? skin, Skin? rowArt, GlyphAtlas body, GlyphAtlas small)
    {
        DevBarBounds(out float bx0, out float bx1, out float by0, out float by1);
        float bgA = BgAlpha;
        if (skin == null)
        {
            Fill(b, bx0, by0, bx1, by1, Role.PanelBg, bgA);
            PanelChrome.Bevel(b, bx0, by0, bx1, by1, raised: false, bgA);
        }
        Outline(b, bx0, by0, bx1, by1, Role.ColBorder);

        // Row 1: Watchdog toggle, All Dev Off, Dev Priority, Force Reload, file count
        bool watchEditable = KnobEditable(WorkshopKnobs.DevWatch);
        bool devPrioEditable = KnobEditable(WorkshopKnobs.DevPriority);
        bool reloadEditable = _snap.EnabledBoot && WorkshopKnobs.UiEnabled();
        DevControlBtnRect(0, out float b0x0, out float b0x1, out float b0y0, out float b0y1);
        DrawButtonBox(b, skin, small, _devWatchBtnLabel, b0x0, b0y0, b0x1, b0y1, active: _snap.HotReloadEnabled, hot: watchEditable && _hoverDevBtn == 0, alpha: watchEditable ? 1f : 0.45f);

        DevControlBtnRect(1, out float b1x0, out float b1x1, out float b1y0, out float b1y1);
        DrawButtonBox(b, skin, small, _devMasterBtnLabel, b1x0, b1y0, b1x1, b1y1, active: !_snap.DevMasterOff, hot: _hoverDevBtn == 1, warnBorder: _snap.DevMasterOff);

        DevControlBtnRect(2, out float b2x0, out float b2x1, out float b2y0, out float b2y1);
        string devPrioLbl = _snap.DevPriorityMode == 1 ? DevPrioPkgsLbl : DevPrioRootLbl;
        DrawButtonBox(b, skin, small, devPrioLbl, b2x0, b2y0, b2x1, b2y1, active: _snap.DevPriorityMode == 1, hot: devPrioEditable && _hoverDevBtn == 2, alpha: devPrioEditable ? 1f : 0.45f);

        DevControlBtnRect(3, out float b3x0, out float b3x1, out float b3y0, out float b3y1);
        DrawButtonBox(b, skin, small, DevReloadNowLbl, b3x0, b3y0, b3x1, b3y1, active: false, hot: reloadEditable && _hoverDevBtn == 3, alpha: reloadEditable ? 1f : 0.45f);

        float countX = b3x1 + 0.8f * Em;
        float countBase = b0y0 + (b0y1 - b0y0 - SmallLh) * 0.5f + small.Ascent;
        if (countX + 2f * Em < bx1 - 0.5f * Em)
            DrawText(b, small, _devWatchCountText, countX, countBase, Role.Tx2, bx1 - 0.5f * Em);

        // Row 2: Link external folder bar
        DevLinkInputRect(out float ix0, out float ix1, out float iy0, out float iy1);
        float lblBase = iy0 + (iy1 - iy0 - SmallLh) * 0.5f + small.Ascent;
        DrawText(b, small, DevLinkLabel, bx0 + 0.55f * Em, lblBase, Role.Hi, ix0 - 0.2f * Em);

        if (!DrawArt(skin, NativeChrome.Edit, ix0, iy0, ix1, iy1))
        {
            Fill(b, ix0, iy0, ix1, iy1, Role.Input);
            PanelChrome.Bevel(b, ix0, iy0, ix1, iy1, raised: false);
        }
        Outline(b, ix0, iy0, ix1, iy1, _linkPathFocused ? Role.Accent2 : Role.Frame2);

        float textLeft = ix0 + 0.45f * Em;
        float textClip = ix1 - 0.35f * Em;
        if (string.IsNullOrEmpty(_linkPathText) && !_linkPathFocused)
        {
            DrawText(b, small, HintLinkPath, textLeft, lblBase, Role.Tx3, textClip);
        }
        else
        {
            int from = UiText.TailFrom(small, _linkPathText, MathF.Max(Em, textClip - textLeft - 2f));
            float tend = UiText.DrawTyped(b, small, _linkPathText, from, textLeft, lblBase, Theme.Rgb(Role.Tx), textClip);
            if (_linkPathFocused)
                Fill(b, tend + 1f, iy0 + 0.22f * Em, tend + 2.5f, iy1 - 0.22f * Em, Role.Hi);
        }

        DevControlBtnRect(4, out float b4x0, out float b4x1, out float b4y0, out float b4y1);
        DrawButtonBox(b, skin, small, DevPasteLbl, b4x0, b4y0, b4x1, b4y1, active: false, hot: _hoverDevBtn == 4);

        DevControlBtnRect(5, out float b5x0, out float b5x1, out float b5y0, out float b5y1);
        DrawButtonBox(b, skin, small, _linkTier == 1 ? DevTierDevLbl : DevTierOvrLbl, b5x0, b5y0, b5x1, b5y1, active: _linkTier == 1, hot: _hoverDevBtn == 5);

        DevControlBtnRect(6, out float b6x0, out float b6x1, out float b6y0, out float b6y1);
        bool canAdd = !string.IsNullOrWhiteSpace(_linkPathText);
        DrawButtonBox(b, skin, small, DevAddLinkLbl, b6x0, b6y0, b6x1, b6y1, active: canAdd, hot: _hoverDevBtn == 6 && canAdd, alpha: canAdd ? 1f : 0.45f);

        // Scrollable list below control bar: Linked Folders + Live Hot-Reload Event Feed
        if (skin == null)
        {
            Fill(b, FullCol.X, FullCol.Y, FullCol.X + FullCol.W, FullCol.Y + FullCol.H, Role.ListBg, bgA);
            PanelChrome.Bevel(b, FullCol.X, FullCol.Y, FullCol.X + FullCol.W, FullCol.Y + FullCol.H, raised: false, bgA);
        }
        Outline(b, FullCol.X, FullCol.Y, FullCol.X + FullCol.W, FullCol.Y + FullCol.H, Role.ColBorder);

        float left = FullCol.X + 0.65f * Em;
        float right = RowContentRight(FullCol);
        float rowH = 2.6f * Em;
        b.ClipX(FullCol.X + 1f, FullCol.X + FullCol.W - (FullCol.Overflows ? FullCol.Width : 0f));
        b.ClipY(FullCol.Y, FullCol.Y + FullCol.H);

        float yOff = 0.3f * Em;

        // Section 1: Linked External Folders
        {
            float sy = FullCol.ToScreen(yOff);
            if (sy + rowH > FullCol.Y && sy < FullCol.Y + FullCol.H)
            {
                Fill(b, left, sy + rowH - 0.5f * Em, right, sy + rowH - 0.5f * Em + 1f, Role.ColBorder);
                DrawText(b, small, DevSecLinks, left, sy + 0.9f * Em + small.Ascent, Role.Accent2, right);
            }
            yOff += rowH;
        }

        if (_devLinkRows.Count == 0)
        {
            float sy = FullCol.ToScreen(yOff);
            if (sy + rowH > FullCol.Y && sy < FullCol.Y + FullCol.H)
                DrawText(b, small, DevEmptyLinks, left, sy + 0.7f * Em + small.Ascent, Role.Tx2, right);
            yOff += rowH;
        }
        else
        {
            for (int i = 0; i < _devLinkRows.Count; i++)
            {
                DevLinkVm r = _devLinkRows[i];
                float sy = FullCol.ToScreen(yOff);
                if (sy + rowH > FullCol.Y && sy < FullCol.Y + FullCol.H)
                {
                    DevLinkRowRemoveRect(i, out float rx0, out float rx1, out float ry0, out float ry1);
                    float fillRight = rowArt != null ? MathF.Max(FullCol.X + 2f, rx0 - 0.35f * Em) : right;
                    if ((i & 1) == 1) Fill(b, FullCol.X + 2f, sy, fillRight, sy + rowH - 2f, Role.HeaderBg, 0.25f);
                    float rowClip = rx0 - 0.5f * Em;
                    float badgeEnd = DrawBadge(b, small, r.TierLabel, left, sy + 0.22f * Em, r.Tier == 1 ? Role.Ok : Role.Accent2, rowClip);
                    DrawText(b, body, r.Title, badgeEnd + 0.45f * Em, sy + 0.22f * Em + body.Ascent, Role.Hi, rowClip);
                    DrawText(b, small, r.Path, left, sy + 0.25f * Em + BodyLh + small.Ascent, Role.Tx2, rowClip);
                    DrawButtonBox(b, rowArt, small, DevRemoveLbl, rx0, ry0, rx1, ry1, active: false, hot: _hoverDevLinkRemove == i, warnBorder: _hoverDevLinkRemove == i);
                }
                yOff += rowH;
            }
        }

        // Section 2: Live Hot-Reload Event Feed
        {
            float sy = FullCol.ToScreen(yOff);
            if (sy + rowH > FullCol.Y && sy < FullCol.Y + FullCol.H)
            {
                Fill(b, left, sy + rowH - 0.5f * Em, right, sy + rowH - 0.5f * Em + 1f, Role.ColBorder);
                DrawText(b, small, DevSecEvents, left, sy + 0.9f * Em + small.Ascent, Role.Accent2, right);
            }
            yOff += rowH;
        }

        if (_devEventRows.Count == 0)
        {
            float sy = FullCol.ToScreen(yOff);
            if (sy + rowH > FullCol.Y && sy < FullCol.Y + FullCol.H)
                DrawText(b, small, DevEmptyEvents, left, sy + 0.7f * Em + small.Ascent, Role.Tx2, right);
        }
        else
        {
            for (int i = 0; i < _devEventRows.Count; i++)
            {
                DevEventVm ev = _devEventRows[i];
                float sy = FullCol.ToScreen(yOff);
                if (sy + rowH > FullCol.Y && sy < FullCol.Y + FullCol.H)
                {
                    if ((i & 1) == 1) Fill(b, FullCol.X + 2f, sy, right, sy + rowH - 2f, Role.HeaderBg, 0.25f);
                    Role hdrRole = ev.Action == "remove" ? Role.Warn : Role.Ok;
                    DrawText(b, body, ev.Header, left, sy + 0.25f * Em + body.Ascent, hdrRole, right);
                    DrawText(b, small, ev.Detail, left, sy + 0.25f * Em + BodyLh + small.Ascent, Role.Tx2, right);
                }
                yOff += rowH;
            }
        }

        b.ClearClip();
        FullCol.Draw(b, Rgba(Role.Accent), skin);
    }

    private void HandleDevTabDown(float mx, float my)
    {
        DevLinkInputRect(out float ix0, out float ix1, out float iy0, out float iy1);
        if (In(mx, my, ix0, ix1, iy0, iy1))
        {
            ClearTextFocus();
            _linkPathFocused = true;
            return;
        }

        _linkPathFocused = false;

        for (int s = 0; s < 7; s++)
        {
            DevControlBtnRect(s, out float x0, out float x1, out float y0, out float y1);
            if (!In(mx, my, x0, x1, y0, y1)) continue;
            switch (s)
            {
                case 0:
                    if (!KnobEditable(WorkshopKnobs.DevWatch)) return;
                    UiSound.PlayCheck();
                    OnSetHotReload?.Invoke(!_snap.HotReloadEnabled);
                    Relayout();
                    return;
                case 1:
                    UiSound.PlayCheck();
                    OnSetDevMasterOff?.Invoke(!_snap.DevMasterOff);
                    Relayout();
                    return;
                case 2:
                    if (!KnobEditable(WorkshopKnobs.DevPriority)) return;
                    UiSound.PlayButton();
                    OnSetDevPriority?.Invoke(_snap.DevPriorityMode == 1 ? 0 : 1);
                    Relayout();
                    return;
                case 3:
                    if (!(_snap.EnabledBoot && WorkshopKnobs.UiEnabled())) return;
                    UiSound.PlayButton();
                    OnForceDevReload?.Invoke();
                    Relayout();
                    return;
                case 4:
                    UiSound.PlayButton();
                    string clip = SanitizeSingleLinePaste(OnReadClipboard?.Invoke(), 1024);
                    if (!string.IsNullOrEmpty(clip))
                    {
                        _linkPathText = clip;
                        _linkPathFocused = true;
                    }
                    return;
                case 5:
                    UiSound.PlayButton();
                    _linkTier = _linkTier == 1 ? (byte)0 : (byte)1;
                    return;
                case 6:
                    UiSound.PlayButton();
                    CommitAddLink();
                    return;
            }
        }

        if (FullCol.MouseDown(mx, my))
            return;

        if (FullCol.Contains(mx, my))
        {
            for (int i = 0; i < _devLinkRows.Count; i++)
            {
                DevLinkRowRemoveRect(i, out float rx0, out float rx1, out float ry0, out float ry1);
                if (In(mx, my, rx0, rx1, ry0, ry1))
                {
                    UiSound.PlayButton();
                    OnRemoveLink?.Invoke(_devLinkRows[i].Uid);
                    Relayout();
                    return;
                }
            }
        }
    }

    private void CommitAddLink()
    {
        string trimmed = _linkPathText.Trim();
        if (string.IsNullOrEmpty(trimmed)) return;
        bool ok = OnAddLink?.Invoke(_linkTier, trimmed) ?? false;
        if (ok)
        {
            _linkPathText = "";
            _linkPathFocused = false;
        }
        Relayout();
    }

    private void UpdateDevHover(float mx, float my)
    {
        _hoverDevBtn = -1;
        _hoverDevLinkRemove = -1;
        if (View != ManagerView.DevHotReload || _dragging)
        {
            Tip.Leave();
            return;
        }

        for (int s = 0; s < 7; s++)
        {
            DevControlBtnRect(s, out float x0, out float x1, out float y0, out float y1);
            if (!In(mx, my, x0, x1, y0, y1)) continue;
            if (s == 0 && !KnobEditable(WorkshopKnobs.DevWatch))
            {
                Tip.Hover(WorkshopKnobs.DevWatch, KnobDisabledReason(WorkshopKnobs.DevWatch), x0, y0, y1);
                return;
            }
            if (s == 1)
            {
                _hoverDevBtn = 1;
                Tip.Hover("dev:master", _devMasterTip, x0, y0, y1);
                return;
            }
            if (s == 2 && !KnobEditable(WorkshopKnobs.DevPriority))
            {
                Tip.Hover(WorkshopKnobs.DevPriority, KnobDisabledReason(WorkshopKnobs.DevPriority), x0, y0, y1);
                return;
            }
            if (s == 3 && !(_snap.EnabledBoot && WorkshopKnobs.UiEnabled()))
            {
                Tip.Hover(DevReloadNowLbl, !WorkshopKnobs.UiEnabled()
                    ? "Inactive while CX Mod & Asset Manager is off"
                    : "Restart client after enabling Mod & Asset Manager to reload live", x0, y0, y1);
                return;
            }
            _hoverDevBtn = s;
            break;
        }

        if (FullCol.Contains(mx, my))
        {
            for (int i = 0; i < _devLinkRows.Count; i++)
            {
                DevLinkRowRemoveRect(i, out float rx0, out float rx1, out float ry0, out float ry1);
                if (In(mx, my, rx0, rx1, ry0, ry1)) { _hoverDevLinkRemove = i; break; }
            }
        }
        Tip.Leave();
    }
}
