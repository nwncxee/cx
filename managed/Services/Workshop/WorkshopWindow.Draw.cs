using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics;
using CX.Ui;

namespace CX.Services.Workshop;

public sealed partial class WorkshopWindow
{
    private const string HintSearch = "Filter packages by name, uid, branch, tag...";
    private const string HintDragFooter = "Drag between panes or reorder Active · /mods · Visual changes apply live";
    private const string HintOff = "Enable Mod & Asset Manager in the Settings tab to mount packages.";
    private const string HintEmptyInactive = "All discovered packages in this tier & filter are active.";
    private const string HintEmptyActive = "No active packages matching filter.";
    private const string HintRename = "Enter saves custom display name · Clear & Enter restores default";
    private const string HintSettingsToolbar = "Settings save to cx.cfg automatically · Visual overrides & Dev controls apply live";
    private const string HintDevToolbar = "Watch, link external folders, and monitor live asset hot-reload events";
    private const string HintStatusToolbar = "Diagnostics & resolved mount paths — click any row to copy its path or detail";
    private const string HintSepName = "Section title...";
    private const string HintProfileName = "New profile name...";
    private const string PendingBadge = "Pending: Apply & Refresh";
    private const string WarnBang = "!";
    private const string DepBang = "!DEP";
    private const string CreateManifestLbl = "Create cx-mod.toml";

    private Skin? Art() => TextRig.ViewportW > 0 ? _chrome.ArmOnly(Log, "") : null;
    private Skin? RowArt() => TextRig.ViewportW > 0 ? _rowChrome.ArmOnly(Log, "") : null;
    private bool NativeArt => Theme.IsNative && _chrome.Raw.Armed;
    private static float BgAlpha => Math.Clamp(WorkshopKnobs.Opacity.V, 0.25f, 1f);

    private static void FlushRowArt(Skin rowArt, ScrollColumn col)
    {
        int cx = (int)MathF.Floor(col.X);
        int cy = (int)MathF.Floor(col.Y);
        int cw = Math.Max(0, (int)MathF.Ceiling(col.X + col.W) - cx);
        int ch = Math.Max(0, (int)MathF.Ceiling(col.Y + col.H) - cy);
        for (int p = 0; p < NativeChrome.Count; p++)
            rowArt.FlushClipped(p, cx, cy, cw, ch);
    }

    private static bool DrawArt(Skin? skin, int part, float x0, float y0, float x1, float y1, float alpha = 1f)
    {
        if (skin == null) return false;
        skin.Draw(part, x0, y0, x1, y1, NativeChrome.White(alpha));
        return true;
    }

    private static float DrawText(VertexBatch b, GlyphAtlas face, string s, float x, float baseY, Role role, float clipX, float alpha = 1f)
        => UiText.Draw(b, face, s, x, baseY, Theme.Rgb(role), clipX, alpha);

    private static (float r, float g, float b, float a) Rgba(Role role) => PanelChrome.C(Theme.Rgb(role));

    public void Emit(VertexBatch b)
    {
        if (!Open || Body == null || Small == null) return;
        Skin? skin = Art();
        Skin? rowArt = skin != null ? RowArt() : null;
        if (NativeArt != _lastEmitNative)
        {
            _lastEmitNative = NativeArt;
            SyncColumnLook();
            RebuildView();
        }
        SyncColumnLook();
        skin?.Begin();
        rowArt?.Begin();

        UiChrome.Frame(b, skin, X, Y, X + W, Y + H, BgAlpha, shadow: true);

        EmitBody(b, skin, rowArt);

        if (skin == null)
        {
            EmitOver(b, null);
            return;
        }
        skin.Flush();
        if (rowArt != null)
            FlushRowArt(rowArt, View == ManagerView.ModManager ? InspectorCol : FullCol);
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
        b.Clear();
        skin.Begin();
        EmitOver(b, skin);
        skin.Flush();
    }

    private void EmitOver(VertexBatch b, Skin? skin)
    {
        if (_dragging && !string.IsNullOrEmpty(_dragTitle) && Body != null && Small != null)
        {
            float gw = MathF.Min(18f * Em, MathF.Max(2f * Em, UiText.Measure(Small, _dragTitle) + 3.2f * Em));
            gw = MathF.Min(gw, MathF.Max(2f * Em, W - 8f));
            float gh = MathF.Min(2.0f * Em, MathF.Max(1.2f * Em, H - 8f));
            float maxGx = MathF.Max(X + 4f, X + W - gw - 4f);
            float maxGy = MathF.Max(Y + 4f, Y + H - gh - 4f);
            float gx0 = Math.Clamp(_lastMx + 12f, X + 4f, maxGx);
            float gy0 = Math.Clamp(_lastMy - 0.9f * Em, Y + 4f, maxGy);
            PanelChrome.DropShadow(b, gx0, gy0, gx0 + gw, gy0 + gh, 0.94f);
            if (!DrawArt(skin, NativeChrome.ButtonOn, gx0, gy0, gx0 + gw, gy0 + gh, 0.95f))
            {
                Fill(b, gx0, gy0, gx0 + gw, gy0 + gh, Role.Selected, 0.94f);
                Outline(b, gx0, gy0, gx0 + gw, gy0 + gh, _dropOnActive ? Role.Ok : Role.Warn);
                PanelChrome.Bevel(b, gx0, gy0, gx0 + gw, gy0 + gh, raised: true, 0.94f);
            }
            DrawText(b, Small, _dragTitle, gx0 + 0.6f * Em, gy0 + (gh - SmallLh) * 0.5f + Small.Ascent, Role.Hi, gx0 + gw - 0.4f * Em);
        }

        if (Small != null && ProfileDrop.Open)
            ProfileDrop.Draw(b, Small, Small.Ascent, Rgba(Role.ListBg), Rgba(Role.Selected), Theme.Rgb(Role.Tx), skin);

        if (Small != null && ConflictDrop.Open)
            ConflictDrop.Draw(b, Small, Small.Ascent, Rgba(Role.ListBg), Rgba(Role.Selected), Theme.Rgb(Role.Tx), skin);

        if (Small != null && Tip.Alpha > 0f && !string.IsNullOrEmpty(Tip.Text))
            Tip.Draw(b, Small, Small.Ascent, Rgba(Role.ListBg), Theme.Rgb(Role.Tx), VpW, VpH, skin);
    }

    private void EmitBody(VertexBatch b, Skin? skin, Skin? rowArt)
    {
        GlyphAtlas body = Body!;
        GlyphAtlas small = Small!;

        DrawHeader(b, skin, body, small);
        DrawToolbar(b, skin, small);

        if (!_snap.EnabledBoot || !WorkshopKnobs.UiEnabled())
            DrawDisabledBanner(b, small);

        if (View == ManagerView.ModManager)
            DrawModManagerBody(b, skin, rowArt, body, small);
        else if (View == ManagerView.DevHotReload)
            DrawDevTabBody(b, skin, rowArt, body, small);
        else if (View == ManagerView.Settings)
            DrawSettingsTabBody(b, skin, rowArt, body, small);
        else
            DrawFullViewBody(b, skin, rowArt, body, small);

        DrawFooter(b, skin, small);
    }

    private void DrawDisabledBanner(VertexBatch b, GlyphAtlas small)
    {
        float x0 = X + Pad, x1 = X + W - Pad;
        float y0 = ToolbarBottom() + 0.15f * Em, y1 = y0 + 1.55f * Em;
        Fill(b, x0, y0, x1, y1, Role.StripBg);
        Outline(b, x0, y0, x1, y1, Role.StripBorder);
        string msg = !_snap.EnabledBoot && WorkshopKnobs.UiEnabled()
            ? "Mod & Asset Manager enabled in Settings — restart client to mount packages."
            : _snap.EnabledBoot && !WorkshopKnobs.UiEnabled()
                ? "Mod & Asset Manager disabled in Settings — restart client to unload packages."
                : HintOff;
        DrawText(b, small, msg, x0 + 0.55f * Em, y0 + (y1 - y0 - SmallLh) * 0.5f + small.Ascent, Role.Warn, x1 - 0.5f * Em);
    }

    private void DrawHeader(VertexBatch b, Skin? skin, GlyphAtlas body, GlyphAtlas small)
    {
        float bgA = BgAlpha;
        if (!DrawArt(skin, NativeChrome.Header, X + 1f, Y + 1f, X + W - 1f, Y + HeaderH, bgA))
        {
            Fill(b, X + 1f, Y + 1f, X + W - 1f, Y + HeaderH, Role.HeaderBg, bgA);
            PanelChrome.Fill(b, X + 1f, Y + 1f, X + W - 1f, Y + 2f, 0xFFFFFFu, 0.09f * bgA);
            Fill(b, X + 1f, Y + HeaderH - 1f, X + W - 1f, Y + HeaderH, Role.Border, bgA);
        }

        CloseRect(out float cx0, out float cx1, out float cy0, out float cy1);
        if (!DrawArt(skin, NativeChrome.Close, cx0, cy0, cx1, cy1))
        {
            float cBase = Y + (HeaderH - BodyLh) * 0.5f + body.Ascent;
            DrawText(b, body, "×", cx0 + (CloseW - UiText.Measure(body, "×")) * 0.5f, cBase, _hoverClose ? Role.Hi : Role.Grip, cx1);
        }

        float tabsLeft = X + W - Pad;
        for (int i = 0; i < ViewNames.Length; i++)
        {
            ViewTabRect(i, out float tx0, out float tx1, out float ty0, out float ty1);
            if (i == 0) tabsLeft = tx0;
            bool selected = (int)View == i;
            bool hot = _hoverView == i;
            if (!DrawArt(skin, selected ? (hot ? NativeChrome.ButtonOnHot : NativeChrome.ButtonOn) : (hot ? NativeChrome.ButtonHot : NativeChrome.Button), tx0, ty0, tx1, ty1))
            {
                Fill(b, tx0, ty0, tx1, ty1, selected ? Role.Selected : hot ? Role.NavOn : Role.CatBg);
                Outline(b, tx0, ty0, tx1, ty1, selected ? Role.Accent2 : Role.Frame2);
                PanelChrome.Bevel(b, tx0, ty0, tx1, ty1, raised: true);
            }
            float tBase = ty0 + (ty1 - ty0 - SmallLh) * 0.5f + small.Ascent;
            DrawText(b, small, ViewTabLabel(i), tx0 + 0.55f * Em, tBase, selected ? Role.Hi : Role.Tx, tx1 - 0.25f * Em);
        }

        float titleClip = tabsLeft - 0.6f * Em;
        float hBase = Y + (HeaderH - BodyLh) * 0.5f + body.Ascent;
        float end = DrawText(b, body, "Mod & Asset Manager", X + Pad, hBase, Role.Hi, titleClip);
        if (end + Em < titleClip)
            DrawText(b, small, _summaryText, end + 0.75f * Em, Y + (HeaderH - SmallLh) * 0.5f + small.Ascent, Role.Tx2, titleClip);
    }

    private void DrawToolbar(VertexBatch b, Skin? skin, GlyphAtlas small)
    {
        float ty0 = Y + HeaderH;
        float ty1 = ToolbarBottom();
        if (skin == null)
            Fill(b, X + 1f, ty0, X + W - 1f, ty1, Role.SubBg, BgAlpha);
        Fill(b, X + 1f, ty1 - 1f, X + W - 1f, ty1, Role.ColBorder, BgAlpha);

        float rowBase = ty0 + (ToolbarH - SmallLh) * 0.5f + small.Ascent;
        if (View == ManagerView.Settings)
        {
            DrawText(b, small, HintSettingsToolbar, X + Pad, rowBase, Role.Tx2, X + W - Pad);
            return;
        }

        if (View == ManagerView.DevHotReload || View == ManagerView.StatusAndPaths)
        {
            float textRight = X + W - Pad;
            if (_snap.PendingApply)
            {
                float pw = UiText.Measure(small, PendingBadge) + 0.8f * Em;
                float px1 = X + W - Pad;
                float px0 = px1 - pw;
                if (px0 > X + Pad + 10f * Em)
                {
                    float py0 = ty0 + (ToolbarH - 1.6f * Em) * 0.5f;
                    float py1 = py0 + 1.6f * Em;
                    Fill(b, px0, py0, px1, py1, Role.StripBg);
                    Outline(b, px0, py0, px1, py1, Role.Warn);
                    DrawText(b, small, PendingBadge, px0 + 0.4f * Em, rowBase, Role.Warn, px1 - 0.25f * Em);
                    textRight = px0 - 0.6f * Em;
                }
            }
            string hint = View == ManagerView.DevHotReload ? HintDevToolbar : HintStatusToolbar;
            DrawText(b, small, hint, X + Pad, rowBase, Role.Tx2, textRight);
            return;
        }

        if (View == ManagerView.ModManager)
        {
            TierSegmentRect(0, out float o0, out float o1, out float oy0, out float oy1);
            TierSegmentRect(1, out float d0, out float d1, out float dy0, out float dy1);
            DrawButtonBox(b, skin, small, "Override", o0, oy0, o1, oy1, active: _activeTier == 0, hot: _hoverTierBtn == 0);
            DrawButtonBox(b, skin, small, _devTierTabLabel, d0, dy0, d1, dy1, active: _activeTier == 1, hot: _hoverTierBtn == 1, warnBorder: _snap.DevMasterOff && _hasAnyDevMods);
        }

        SearchBoxRect(out float sx0, out float sx1, out float sy0, out float sy1);
        if (sx1 - sx0 > 0.8f * Em)
        {
            if (!DrawArt(skin, NativeChrome.Edit, sx0, sy0, sx1, sy1))
            {
                Fill(b, sx0, sy0, sx1, sy1, Role.Input);
                PanelChrome.Bevel(b, sx0, sy0, sx1, sy1, raised: false);
            }
            Outline(b, sx0, sy0, sx1, sy1, _searchFocused ? Role.Accent2 : Role.Frame2);

            string searchQuery = ActiveSearch;
            float textLeft = sx0 + 0.45f * Em;
            float textClip = !string.IsNullOrEmpty(searchQuery) ? sx1 - 1.5f * Em : sx1 - 0.35f * Em;

            if (string.IsNullOrEmpty(searchQuery) && !_searchFocused)
            {
                DrawText(b, small, HintSearch, textLeft, rowBase, Role.Tx3, textClip);
            }
            else
            {
                int from = UiText.TailFrom(small, searchQuery, MathF.Max(Em, textClip - textLeft - 2f));
                float tend = UiText.DrawTyped(b, small, searchQuery, from, textLeft, rowBase, Theme.Rgb(Role.Tx), textClip);
                if (_searchFocused)
                    Fill(b, tend + 1f, sy0 + 0.22f * Em, tend + 2.5f, sy1 - 0.22f * Em, Role.Hi);
            }

            if (!string.IsNullOrEmpty(searchQuery))
            {
                SearchClearRect(out float clx0, out float clx1, out float _, out float _);
                DrawText(b, small, "×", clx0 + (clx1 - clx0 - UiText.Measure(small, "×")) * 0.5f, rowBase, Role.Tx2, clx1);
            }
        }
        float textBase = sy0 + (sy1 - sy0 - SmallLh) * 0.5f + small.Ascent;

        float badgeMinLeft = sx1;
        float badgeMaxRight = X + W - Pad;
        float badgeY0 = sy0, badgeY1 = sy1;
        if (View == ManagerView.AllOverlaps)
        {
            for (int f = 0; f < OverlapFilterLabels.Length; f++)
            {
                OverlapFilterRect(f, out float fx0, out float fx1, out float fy0, out float fy1);
                if (fx1 <= fx0 + 0.5f * Em) break;
                bool warnChip = (f == 3 && _snap.TwoDaConflicts > 0) || (f == 4 && _snap.StalePinCount > 0);
                DrawButtonBox(b, skin, small, OverlapFilterCaption(f), fx0, fy0, fx1, fy1, active: _overlapFilter == f, hot: _hoverOverlapFilter == f, warnBorder: warnChip);
                badgeMinLeft = fx1;
            }
        }
        else
        {
            PrioritySegmentRect(0, out float p0x0, out float p0x1, out float p0y0, out float p0y1);
            PrioritySegmentRect(1, out float p1x0, out float p1x1, out float p1y0, out float p1y1);
            bool p0Active = _activeTier == 1 ? _snap.DevPriorityMode != 1 : _snap.PriorityMode != 1;
            string lbl0 = _activeTier == 1 ? "Dev root wins" : "Local wins";
            string lbl1 = _activeTier == 1 ? "Dev pkgs win" : "Mods win";
            bool prioEditable = KnobEditable(_activeTier == 1 ? WorkshopKnobs.DevPriority : WorkshopKnobs.Priority);
            DrawButtonBox(b, skin, small, lbl0, p0x0, p0y0, p0x1, p0y1, active: p0Active, hot: prioEditable && _hoverPrioBtn == 0, alpha: prioEditable ? 1f : 0.45f);
            DrawButtonBox(b, skin, small, lbl1, p1x0, p1y0, p1x1, p1y1, active: !p0Active, hot: prioEditable && _hoverPrioBtn == 1, alpha: prioEditable ? 1f : 0.45f);
            badgeMaxRight = p0x0 - 0.5f * Em;
            badgeY0 = p0y0;
            badgeY1 = p0y1;
        }

        if (_snap.PendingApply && badgeMinLeft + 1.0f * Em < badgeMaxRight)
        {
            float pw = UiText.Measure(small, PendingBadge) + 0.8f * Em;
            float px1 = badgeMaxRight;
            float px0 = px1 - pw;
            if (px0 > badgeMinLeft + 0.4f * Em)
            {
                Fill(b, px0, badgeY0, px1, badgeY1, Role.StripBg);
                Outline(b, px0, badgeY0, px1, badgeY1, Role.Warn);
                DrawText(b, small, PendingBadge, px0 + 0.4f * Em, textBase, Role.Warn, px1 - 0.25f * Em);
            }
        }

        if (View == ManagerView.ModManager)
            DrawSubToolbar(b, skin, small);
    }

    private void DrawSubToolbar(VertexBatch b, Skin? skin, GlyphAtlas small)
    {
        float ySplit = Y + HeaderH + ToolbarH;
        Fill(b, X + 1f, ySplit, X + W - 1f, ySplit + 1f, Role.ColBorder, 0.5f);

        // Profile controls on left: Profile switcher (or new-profile input), +New, Del, Export, Import
        ProfileBtnRect(0, out float pb0, out float pb1, out float py0, out float py1);
        if (_creatingProfile)
        {
            if (!DrawArt(skin, NativeChrome.Edit, pb0, py0, pb1, py1))
            {
                Fill(b, pb0, py0, pb1, py1, Role.Input);
                PanelChrome.Bevel(b, pb0, py0, pb1, py1, raised: false);
            }
            Outline(b, pb0, py0, pb1, py1, Role.Accent2);
            float tBase = py0 + (py1 - py0 - SmallLh) * 0.5f + small.Ascent;
            float tLeft = pb0 + 0.35f * Em;
            float tClip = pb1 - 0.3f * Em;
            if (string.IsNullOrEmpty(_newProfileName))
            {
                DrawText(b, small, HintProfileName, tLeft, tBase, Role.Tx3, tClip);
                Fill(b, tLeft, py0 + 0.2f * Em, tLeft + 1.5f, py1 - 0.2f * Em, Role.Hi);
            }
            else
            {
                int from = UiText.TailFrom(small, _newProfileName, MathF.Max(Em, pb1 - pb0 - 0.8f * Em));
                float tend = UiText.DrawTyped(b, small, _newProfileName, from, tLeft, tBase, Theme.Rgb(Role.Hi), tClip);
                Fill(b, tend + 1f, py0 + 0.2f * Em, tend + 2.5f, py1 - 0.2f * Em, Role.Hi);
            }
        }
        else
        {
            bool dart = DrawArt(skin, NativeChrome.Edit, pb0, py0, pb1, py1);
            float pBase = py0 + (py1 - py0 - SmallLh) * 0.5f + small.Ascent;
            Dropdown.DrawBox(
                b,
                small,
                pb0,
                py0,
                pb1,
                py1,
                pBase,
                _profileBtnLabel,
                dart ? PanelChrome.C(Theme.Rgb(Role.Input), 0f) : Rgba(Role.Input),
                Theme.Rgb(ProfileDrop.Open || _hoverProfileBtn == 0 ? Role.Hi : Role.Tx));
            if (!dart) Outline(b, pb0, py0, pb1, py1, ProfileDrop.Open || _hoverProfileBtn == 0 ? Role.Accent2 : Role.Frame2);
        }

        ProfileBtnRect(1, out float nb0, out float nb1, out _, out _);
        DrawButtonBox(b, skin, small, _creatingProfile ? "Save" : "+New", nb0, py0, nb1, py1, active: _creatingProfile, hot: _hoverProfileBtn == 1);

        bool canDel = _snap.Profiles.Length > 1 && _snap.ActiveProfile != "default";
        bool armedDel = canDel && ProfileDeleteArmedNow;
        ProfileBtnRect(2, out float db0, out float db1, out _, out _);
        DrawButtonBox(b, skin, small, armedDel ? "Sure?" : "Del", db0, py0, db1, py1, active: false, hot: canDel && _hoverProfileBtn == 2, alpha: canDel ? 1f : 0.4f, warnBorder: armedDel);

        ProfileBtnRect(3, out float eb0, out float eb1, out _, out _);
        DrawButtonBox(b, skin, small, CopiedShownNow("profile_export") ? "Copied" : "Export", eb0, py0, eb1, py1, active: false, hot: _hoverProfileBtn == 3);

        ProfileBtnRect(4, out float ib0, out float ib1, out _, out _);
        DrawButtonBox(b, skin, small, CopiedShownNow("profile_import") ? "Loaded" : "Import", ib0, py0, ib1, py1, active: false, hot: _hoverProfileBtn == 4);

        // Source filter chips
        for (int f = 0; f < SourceFilterLabels.Length; f++)
        {
            SourceFilterRect(f, out float fx0, out float fx1, out float fy0, out float fy1);
            if (fx1 <= fx0 + 0.5f * Em) break;
            DrawButtonBox(b, skin, small, SourceFilterLabels[f], fx0, fy0, fx1, fy1, active: _sourceFilter == f, hot: _hoverSourceFilter == f);
        }

        // Right-aligned Auto-Sort & All Dev Off safety toggle
        AutoSortBtnRect(out float as0, out float as1, out float asy0, out float asy1);
        DrawButtonBox(b, skin, small, "Auto-Sort", as0, asy0, as1, asy1, active: false, hot: _hoverAutoSort);

        DevMasterBtnRect(out float dm0, out float dm1, out float dmy0, out float dmy1);
        DrawButtonBox(b, skin, small, _devMasterBtnLabel, dm0, dmy0, dm1, dmy1, active: !_snap.DevMasterOff, hot: _hoverDevMaster, warnBorder: _snap.DevMasterOff);
    }

    private void DrawModManagerBody(VertexBatch b, Skin? skin, Skin? rowArt, GlyphAtlas body, GlyphAtlas small)
    {
        float bodyY = BodyTop();
        float bodyBottom = BodyBottom();

        float bgA = BgAlpha;
        for (int p = 0; p < 3; p++)
        {
            PaneBounds(p, out float px0, out float px1);
            if (skin == null)
            {
                Fill(b, px0, bodyY, px1, bodyBottom, p == 2 ? Role.PanelBg : Role.ListBg, bgA);
                PanelChrome.Bevel(b, px0, bodyY, px1, bodyBottom, raised: false, bgA);
            }
            Role borderRole = _dragging && ((p == 1 && _dropOnActive) || (p == 0 && _dropOnInactive && _dragFromActive && !_dragIsSeparator))
                ? (p == 1 ? Role.Ok : Role.Warn)
                : Role.ColBorder;
            Outline(b, px0, bodyY, px1, bodyBottom, borderRole);
            Fill(b, px0 + 1f, bodyY + PaneHeadH - 1f, px1 - 1f, bodyY + PaneHeadH, Role.ColBorder);
        }

        PaneBounds(0, out float ix0, out float _);
        PaneBounds(1, out float ax0, out float _);
        PaneBounds(2, out float rx0, out float rx1);
        float headBase = bodyY + (PaneHeadH - SmallLh) * 0.5f + small.Ascent;

        PaneToggleAllRect(false, out float ebx0, out float ebx1, out float eby0, out float eby1);
        DrawText(b, small, _inactiveHeader, ix0 + 0.5f * Em, headBase, Role.Tx2, ebx0 - 0.3f * Em);
        DrawButtonBox(b, skin, small, "Enable All", ebx0, eby0, ebx1, eby1, active: false, hot: _hoverToggleAll == 0);

        if (_creatingSep)
        {
            SepCreateInputRect(out float six0, out float six1, out float siy0, out float siy1);
            if (six1 - six0 > 0.8f * Em)
            {
                if (!DrawArt(skin, NativeChrome.Edit, six0, siy0, six1, siy1))
                {
                    Fill(b, six0, siy0, six1, siy1, Role.Input);
                    PanelChrome.Bevel(b, six0, siy0, six1, siy1, raised: false);
                }
                Outline(b, six0, siy0, six1, siy1, Role.Accent2);
                float tLeft = six0 + 0.35f * Em;
                float tBase = siy0 + (siy1 - siy0 - SmallLh) * 0.5f + small.Ascent;
                float tClip = six1 - 0.25f * Em;
                if (string.IsNullOrEmpty(_newSepName))
                {
                    Fill(b, tLeft, siy0 + 0.2f * Em, tLeft + 1.5f, siy1 - 0.2f * Em, Role.Hi);
                    DrawText(b, small, HintSepName, tLeft + 3f, tBase, Role.Tx3, tClip);
                }
                else
                {
                    int from = UiText.TailFrom(small, _newSepName, MathF.Max(Em, tClip - tLeft - 2f));
                    float tend = UiText.DrawTyped(b, small, _newSepName, from, tLeft, tBase, Theme.Rgb(Role.Hi), tClip);
                    Fill(b, tend + 1f, siy0 + 0.2f * Em, tend + 2.5f, siy1 - 0.2f * Em, Role.Hi);
                }
            }

            for (int c = 0; c < SepAccentRgb.Length; c++)
            {
                SepCreateColorRect(c, out float cx0, out float cx1, out float cy0, out float cy1);
                PanelChrome.Fill(b, cx0, cy0, cx1, cy1, SepAccentRgb[c], _newSepColor == c ? 1f : 0.72f);
                if (_newSepColor == c || _hoverSepColor == c)
                    Outline(b, cx0, cy0, cx1, cy1, _newSepColor == c ? Role.Hi : Role.Accent2);
            }

            SepCreateCommitRect(out float ad0, out float ad1, out float ady0, out float ady1);
            DrawButtonBox(b, skin, small, "Add", ad0, ady0, ad1, ady1, active: true, hot: _hoverSepCreateBtn == 0);
            SepCreateCancelRect(out float cn0, out float cn1, out float cny0, out float cny1);
            DrawButtonBox(b, skin, small, "×", cn0, cny0, cn1, cny1, active: false, hot: _hoverSepCreateBtn == 1);
        }
        else
        {
            PaneAddSepRect(out float spx0, out float spx1, out float spy0, out float spy1);
            PaneToggleAllRect(true, out float dbx0, out float dbx1, out float dby0, out float dby1);
            DrawText(b, small, _activeHeader, ax0 + 0.5f * Em, headBase, _activeTier == 1 && _snap.DevMasterOff ? Role.Warn : Role.Hi, spx0 - 0.3f * Em);
            DrawButtonBox(b, skin, small, "+ Sep", spx0, spy0, spx1, spy1, active: false, hot: _hoverAddSepBtn);
            DrawButtonBox(b, skin, small, "Disable All", dbx0, dby0, dbx1, dby1, active: false, hot: _hoverToggleAll == 1);
        }

        DrawText(b, small, "Package Inspector & Overlaps", rx0 + 0.55f * Em, headBase, Role.Hi, rx1 - 0.4f * Em);

        DrawModList(b, skin, body, small, InactiveCol, _inactiveRows, activeList: false, HintEmptyInactive);
        DrawModList(b, skin, body, small, ActiveCol, _activeRows, activeList: true, HintEmptyActive);
        DrawInspector(b, skin, rowArt, body, small, rx0, rx1);
    }

    private void DrawModList(
        VertexBatch b,
        Skin? skin,
        GlyphAtlas body,
        GlyphAtlas small,
        ScrollColumn col,
        List<ModRowVm> rows,
        bool activeList,
        string emptyText)
    {
        float contentRight = RowContentRight(col);
        b.ClipX(col.X + 1f, col.X + col.W - (col.Overflows ? col.Width : 0f));
        b.ClipY(col.Y, col.Y + col.H);

            if (rows.Count == 0)
            {
                string msg = !_snap.EnabledBoot && activeList ? HintOff : emptyText;
                DrawText(b, small, msg, col.X + 0.7f * Em, col.Y + 1.0f * Em + small.Ascent, Role.Tx3, contentRight);
            }
            else
            {
            for (int i = 0; i < rows.Count; i++)
            {
                ModRowVm r = rows[i];
                float top = col.ToScreen(0.2f * Em + i * RowH);
                float bot = top + RowH - 2f;
                if (bot <= col.Y || top >= col.Y + col.H) continue;

                bool selected = r.Uid == _selectedUid;
                bool hovered = r.Uid == _hoverModUid && _hoverModActive == activeList && !_dragging;
                bool isDraggedSrc = _dragging && r.Uid == _dragModUid;
                bool isOrphan = r.Source == 2;
                float alpha = isDraggedSrc ? 0.35f : isOrphan ? 0.58f : 1f;

                if (r.IsSeparator)
                {
                    uint sepRgb = SepAccentRgb[r.SepColor % SepAccentRgb.Length];
                    PanelChrome.Fill(b, col.X + 2f, top + 2f, contentRight, bot - 2f, sepRgb, (selected ? 0.30f : hovered ? 0.24f : 0.16f) * alpha);
                    PanelChrome.Fill(b, col.X + 2f, top + 2f, col.X + 5.5f, bot - 2f, sepRgb, 0.95f * alpha);
                    PanelChrome.Fill(b, col.X + 5.5f, bot - 2f, contentRight, bot - 1f, sepRgb, 0.65f * alpha);
                    if (selected)
                        PanelChrome.Outline(b, col.X + 2f, top + 2f, contentRight, bot - 2f, sepRgb, alpha);

                    float sxCursor = col.X + 0.65f * Em;
                    float gx = sxCursor, gw = 0.65f * Em, gyMid = top + RowH * 0.5f;
                    Role gripRole = hovered || selected ? Role.Hi : Role.Grip;
                    for (int g = -1; g <= 1; g++)
                        Fill(b, gx, gyMid + g * 3.5f - 0.5f, gx + gw, gyMid + g * 3.5f + 0.5f, gripRole, alpha);
                    sxCursor += gw + 0.45f * Em;

                    string chev = r.SepCollapsed ? "▸" : "▾";
                    float sepBase = top + (RowH - BodyLh) * 0.5f + body.Ascent;
                    float chevEnd = DrawText(b, body, chev, sxCursor, sepBase, Role.Hi, sxCursor + 1.4f * Em, alpha);
                    sxCursor = chevEnd + 0.4f * Em;

                    float sepRight = contentRight - 0.25f * Em;
                    if ((hovered || selected) && !_dragging)
                    {
                        DrawMiniButton(b, small, "^", i, 0, out float bx0, _hoverModUid == r.Uid && _hoverInlineBtn == 0, r.CanStepUp);
                        DrawMiniButton(b, small, "v", i, 1, out _, _hoverModUid == r.Uid && _hoverInlineBtn == 1, r.CanStepDn);
                        DrawMiniButton(b, small, "×", i, 2, out _, _hoverModUid == r.Uid && _hoverInlineBtn == 2, true);
                        sepRight = bx0 - 0.35f * Em;
                    }
                    if (!string.IsNullOrEmpty(r.SectionCountLabel))
                    {
                        float cw = UiText.Measure(small, r.SectionCountLabel) + 0.55f * Em;
                        float cx0 = sepRight - cw;
                        float cy0 = top + (RowH - SmallLh - 0.22f * Em) * 0.5f;
                        float cy1 = cy0 + SmallLh + 0.22f * Em;
                        Fill(b, cx0, cy0, sepRight, cy1, Role.HeaderBg, 0.85f * alpha);
                        PanelChrome.Outline(b, cx0, cy0, sepRight, cy1, sepRgb, 0.7f * alpha);
                        DrawText(b, small, r.SectionCountLabel, cx0 + 0.28f * Em, cy0 + 0.1f * Em + small.Ascent, Role.Tx, sepRight, alpha);
                        sepRight = cx0 - 0.4f * Em;
                    }
                    DrawText(b, body, r.Title, sxCursor, sepBase, Role.Hi, MathF.Max(sxCursor + Em, sepRight), alpha);
                    continue;
                }

                if (selected)
                {
                    Fill(b, col.X + 2f, top, contentRight, bot, Role.Selected, 0.85f * alpha);
                    Outline(b, col.X + 2f, top, contentRight, bot, Role.Accent2, alpha);
                }
                else if (hovered)
                {
                    Fill(b, col.X + 2f, top, contentRight, bot, Role.NavOn, 0.75f * alpha);
                }
                else if ((i & 1) == 1)
                {
                    Fill(b, col.X + 2f, top, contentRight, bot, Role.HeaderBg, 0.25f * alpha);
                }

                if (activeList && r.ConflictRelation != 0)
                {
                    Role stripeRole = r.ConflictRelation == 1 ? Role.Ok : Role.Warn;
                    Fill(b, col.X + 2f, top + 1f, col.X + 5f, bot - 1f, stripeRole, alpha);
                }

                Fill(b, col.X + 0.4f * Em, bot, contentRight, bot + 1f, Role.ColBorder, 0.45f);

                float xCursor = col.X + 0.55f * Em;

                if (activeList)
                {
                    float gx = xCursor, gw = 0.65f * Em, gyMid = top + RowH * 0.5f;
                    Role gripRole = hovered || selected ? Role.Hi : Role.Grip;
                    for (int g = -1; g <= 1; g++)
                        Fill(b, gx, gyMid + g * 3.5f - 0.5f, gx + gw, gyMid + g * 3.5f + 0.5f, gripRole, alpha);
                    xCursor += gw + 0.4f * Em;

                    float rankW = UiText.Measure(small, r.RankLabel) + 0.55f * Em;
                    float ry0 = top + 0.35f * Em, ry1 = ry0 + SmallLh + 0.2f * Em;
                    Fill(b, xCursor, ry0, xCursor + rankW, ry1, selected ? Role.Accent : Role.CatBg, alpha);
                    DrawText(b, small, r.RankLabel, xCursor + 0.28f * Em, ry0 + 0.1f * Em + small.Ascent, selected ? Role.Hi : Role.Tx2, xCursor + rankW, alpha);
                    xCursor += rankW + 0.35f * Em;
                }

                if (!string.IsNullOrEmpty(r.SourceBadge))
                {
                    float sw = UiText.Measure(small, r.SourceBadge) + 0.5f * Em;
                    float sy0 = top + 0.35f * Em, sy1 = sy0 + SmallLh + 0.18f * Em;
                    Role sRole = r.Tier == 1 ? Role.Accent2 : Role.Tx2;
                    Fill(b, xCursor, sy0, xCursor + sw, sy1, Role.HeaderBg, alpha);
                    Outline(b, xCursor, sy0, xCursor + sw, sy1, sRole, alpha);
                    DrawText(b, small, r.SourceBadge, xCursor + 0.25f * Em, sy0 + 0.08f * Em + small.Ascent, sRole, xCursor + sw, alpha);
                    xCursor += sw + 0.35f * Em;
                }

                float rightEdge = contentRight - 0.25f * Em;
                if (!isOrphan && (hovered || selected) && !_dragging)
                {
                    if (activeList)
                    {
                        DrawMiniButton(b, small, "^", i, 0, out float bx0, _hoverModUid == r.Uid && _hoverInlineBtn == 0, r.CanStepUp);
                        DrawMiniButton(b, small, "v", i, 1, out _, _hoverModUid == r.Uid && _hoverInlineBtn == 1, r.CanStepDn);
                        DrawMiniButton(b, small, "-", i, 2, out _, _hoverModUid == r.Uid && _hoverInlineBtn == 2, true);
                        rightEdge = bx0 - 0.35f * Em;
                    }
                    else
                    {
                        InlineInactiveAddRect(i, out float ax0, out float ax1, out float ay0, out float ay1);
                        bool hotBtn = _hoverModUid == r.Uid && _hoverInlineBtn == 0;
                        Fill(b, ax0, ay0, ax1, ay1, hotBtn ? Role.Accent : Role.NavOn);
                        Outline(b, ax0, ay0, ax1, ay1, hotBtn ? Role.Hi : Role.Accent2);
                        PanelChrome.Bevel(b, ax0, ay0, ax1, ay1, raised: true);
                        float pw = UiText.Measure(small, "+");
                        DrawText(b, small, "+", ax0 + (ax1 - ax0 - pw) * 0.5f, ay0 + (ay1 - ay0 - SmallLh) * 0.5f + small.Ascent, Role.Hi, ax1);
                        rightEdge = ax0 - 0.35f * Em;
                    }
                }

                if (r.HasDepIssue)
                {
                    float dw = UiText.Measure(small, DepBang) + 0.5f * Em, dh = SmallLh + 0.15f * Em;
                    float dx0 = rightEdge - dw, dy0 = top + 0.35f * Em;
                    Fill(b, dx0, dy0, rightEdge, dy0 + dh, Role.StripBg, alpha);
                    Outline(b, dx0, dy0, rightEdge, dy0 + dh, Role.Warn, alpha);
                    DrawText(b, small, DepBang, dx0 + 0.25f * Em, dy0 + 0.08f * Em + small.Ascent, Role.Warn, rightEdge, alpha);
                    rightEdge = dx0 - 0.3f * Em;
                }
                else if (r.HasWarning)
                {
                    float bw = 1.15f * Em, bh = SmallLh + 0.15f * Em;
                    float bx0 = rightEdge - bw, by0 = top + 0.35f * Em;
                    Fill(b, bx0, by0, rightEdge, by0 + bh, Role.StripBg, alpha);
                    Outline(b, bx0, by0, rightEdge, by0 + bh, Role.Warn, alpha);
                    float iw = UiText.Measure(small, WarnBang);
                    DrawText(b, small, WarnBang, bx0 + (bw - iw) * 0.5f, by0 + 0.08f * Em + small.Ascent, Role.Warn, rightEdge, alpha);
                    rightEdge = bx0 - 0.3f * Em;
                }

                if (!string.IsNullOrEmpty(r.ConflictTag))
                {
                    float cw = UiText.Measure(small, r.ConflictTag) + 0.6f * Em;
                    float cx0 = rightEdge - cw, cy0 = top + 0.35f * Em, cy1 = cy0 + SmallLh + 0.15f * Em;
                    Role cRole = r.ConflictRelation == 1 ? Role.Ok : Role.Warn;
                    Fill(b, cx0, cy0, rightEdge, cy1, Role.HeaderBg, alpha);
                    Outline(b, cx0, cy0, rightEdge, cy1, cRole, alpha);
                    DrawText(b, small, r.ConflictTag, cx0 + 0.3f * Em, cy0 + 0.08f * Em + small.Ascent, cRole, rightEdge, alpha);
                    rightEdge = cx0 - 0.3f * Em;
                }
                else if (!string.IsNullOrEmpty(r.OverlapBadge))
                {
                    float ow = UiText.Measure(small, r.OverlapBadge) + 0.5f * Em;
                    float ox0 = rightEdge - ow, oy0 = top + 0.35f * Em, oy1 = oy0 + SmallLh + 0.15f * Em;
                    Fill(b, ox0, oy0, rightEdge, oy1, Role.CatBg, alpha);
                    DrawText(b, small, r.OverlapBadge, ox0 + 0.25f * Em, oy0 + 0.08f * Em + small.Ascent, r.Has2daConflict ? Role.Warn : Role.Accent2, rightEdge, alpha);
                    rightEdge = ox0 - 0.3f * Em;
                }

                float minTitleReserve = 5.5f * Em;
                if (!string.IsNullOrEmpty(r.PinBadge) && rightEdge - xCursor - minTitleReserve > 2.2f * Em)
                {
                    float pw = MathF.Min(UiText.Measure(small, r.PinBadge) + 0.5f * Em, rightEdge - xCursor - minTitleReserve);
                    float px0 = rightEdge - pw, py0 = top + 0.35f * Em, py1 = py0 + SmallLh + 0.15f * Em;
                    Role pRole = r.HasPinWins ? Role.Accent2 : Role.Warn;
                    Fill(b, px0, py0, rightEdge, py1, Role.HeaderBg, alpha);
                    Outline(b, px0, py0, rightEdge, py1, pRole, alpha);
                    DrawText(b, small, r.PinBadge, px0 + 0.25f * Em, py0 + 0.08f * Em + small.Ascent, pRole, rightEdge - 0.2f * Em, alpha);
                    rightEdge = px0 - 0.3f * Em;
                }

                if (!string.IsNullOrEmpty(r.GitBadge) && rightEdge - xCursor - minTitleReserve > 2.2f * Em)
                {
                    float gw = MathF.Min(UiText.Measure(small, r.GitBadge) + 0.5f * Em, rightEdge - xCursor - minTitleReserve);
                    float gx0 = rightEdge - gw, gy0 = top + 0.35f * Em, gy1 = gy0 + SmallLh + 0.15f * Em;
                    Fill(b, gx0, gy0, rightEdge, gy1, Role.HeaderBg, alpha);
                    DrawText(b, small, r.GitBadge, gx0 + 0.25f * Em, gy0 + 0.08f * Em + small.Ascent, Role.Ok, rightEdge - 0.2f * Em, alpha);
                    rightEdge = gx0 - 0.3f * Em;
                }

                float titleBase = top + 0.35f * Em + body.Ascent;
                float subBase = top + 0.4f * Em + BodyLh + small.Ascent;
                Role titleRole = isOrphan ? Role.Tx3 : selected ? Role.Hi : Role.Tx;
                DrawText(b, body, r.Title, xCursor, titleBase, titleRole, MathF.Max(xCursor + Em, rightEdge), alpha);
                DrawText(b, small, r.SubLine, xCursor, subBase, Role.Tx2, contentRight - 0.3f * Em, alpha);
            }

        }

        if (_dragging && activeList && _dropOnActive)
        {
            float iy = col.ToScreen(0.2f * Em + _dropVisualSlot * RowH) - 1f;
            if (iy >= col.Y - 2f && iy <= col.Y + col.H + 2f)
            {
                Fill(b, col.X + 4f, iy - 1f, contentRight, iy + 2f, Role.Accent2);
                Fill(b, col.X + 2f, iy - 3f, col.X + 7f, iy + 4f, Role.Hi);
            }
        }

        b.ClearClip();
        col.Draw(b, Rgba(Role.Accent), skin);
    }

    private void DrawMiniButton(VertexBatch b, GlyphAtlas small, string glyph, int visIdx, int btnIdx, out float x0, bool hot, bool enabled)
    {
        InlineActiveBtnRect(visIdx, btnIdx, out x0, out float x1, out float y0, out float y1);
        float a = enabled ? 1f : 0.35f;
        Fill(b, x0, y0, x1, y1, hot && enabled ? (btnIdx == 2 ? Role.Warn : Role.Accent) : Role.CatBg, a);
        Outline(b, x0, y0, x1, y1, hot && enabled ? Role.Hi : Role.Frame2, a);
        PanelChrome.Bevel(b, x0, y0, x1, y1, raised: true, a);
        float gw = UiText.Measure(small, glyph);
        DrawText(b, small, glyph, x0 + (x1 - x0 - gw) * 0.5f, y0 + (y1 - y0 - SmallLh) * 0.5f + small.Ascent, enabled ? Role.Hi : Role.Tx3, x1, a);
    }

    private void DrawInspector(VertexBatch b, Skin? skin, Skin? rowArt, GlyphAtlas body, GlyphAtlas small, float rx0, float rx1)
    {
        if (_inspector.Exists)
        {
            bool canMove = _inspector.Enabled && _inspector.Source != 2 && _inspector.RawActiveSlot >= 0;
            bool canTop = canMove && _inspector.RawActiveSlot > 0;
            bool canUp = canMove && _inspector.CanStepUp;
            bool canDn = canMove && _inspector.CanStepDn;
            bool canBot = canMove && CanStepDown(_inspector.RawActiveSlot, _inspector.IsSeparator, _inspector.SepCollapsed, _inspector.SectionModCount);

            for (int i = 0; i < 8; i++)
            {
                InspButtonRect(i, out float bx0, out float bx1, out float by0, out float by1);
                string lbl;
                bool enabled;
                bool warnBorder = false;
                if (_inspector.IsSeparator)
                {
                    lbl = i switch
                    {
                        0 => _inspector.SepCollapsed ? "Expand" : "Collapse",
                        1 or 2 or 3 or 4 => InspOrderLabels[i - 1],
                        5 => _renaming ? "Cancel" : "Rename",
                        6 => _inspector.SectionModCount > 0 ? "Disable Mods" : "Empty",
                        _ => "Delete Sep",
                    };
                    enabled = i switch
                    {
                        1 => canTop,
                        2 => canUp,
                        3 => canDn,
                        4 => canBot,
                        6 => _inspector.SectionModCount > 0,
                        _ => true,
                    };
                    warnBorder = i == 7;
                }
                else
                {
                    lbl = i switch
                    {
                        0 => _inspector.Source == 2 ? "Orphan" : _inspector.Enabled ? "Deactivate" : "Activate",
                        1 or 2 or 3 or 4 => InspOrderLabels[i - 1],
                        5 => _renaming ? "Cancel" : InspUtilLabels[0],
                        6 => _inspector.SteamId > 0
                            ? (CopiedShownNow("url") ? "Copied" : InspUtilLabels[1])
                            : _inspector.CanCreateManifest
                                ? (CopiedShownNow("manifest") ? "Created" : CreateManifestLbl)
                                : (_inspector.IsArchive ? "Archive" : "Manifest OK"),
                        _ => CopiedShownNow("path") ? "Copied" : InspUtilLabels[2],
                    };
                    enabled = i switch
                    {
                        0 => _inspector.Source != 2,
                        1 => canTop,
                        2 => canUp,
                        3 => canDn,
                        4 => canBot,
                        6 => _inspector.SteamId > 0 || _inspector.CanCreateManifest,
                        7 => !string.IsNullOrEmpty(_inspector.PathText),
                        _ => true,
                    };
                }
                bool active = (i == 0 && (_inspector.IsSeparator ? !_inspector.SepCollapsed : _inspector.Enabled)) || (i == 5 && _renaming);
                DrawButtonBox(b, skin, small, lbl, bx0, by0, bx1, by1, active, _hoverInspBtn == i && enabled, enabled ? 1f : 0.42f, warnBorder);
            }
            float sepY = InspectorCol.Y - 1f;
            Fill(b, rx0 + 1f, sepY, rx1 - 1f, sepY + 1f, Role.ColBorder);
        }

        float xPad = InspectorCol.X + 0.6f * Em;
        float right = RowContentRight(InspectorCol);
        b.ClipX(InspectorCol.X + 1f, InspectorCol.X + InspectorCol.W - (InspectorCol.Overflows ? InspectorCol.Width : 0f));
        b.ClipY(InspectorCol.Y, InspectorCol.Y + InspectorCol.H);

        float colTop = InspectorCol.Y, colBot = InspectorCol.Y + InspectorCol.H;
        float cy = _inspectorTextY0;
        for (int i = 0; i < _inspector.TitleLines.Length; i++)
        {
            float sy = InspectorCol.ToScreen(cy);
            if (sy + BodyLh > colTop && sy < colBot)
                DrawText(b, body, _inspector.TitleLines[i], xPad, sy + body.Ascent, Role.Hi, right);
            cy += BodyLh;
        }

        if (_inspector.Exists)
        {
            float badgeY0 = InspectorCol.ToScreen(_inspBadgesY);
            if (badgeY0 + SmallLh + 0.2f * Em > colTop && badgeY0 < colBot)
            {
                float bx = xPad;
                Role statusRole = _inspector.Mounted ? Role.Ok : _inspector.Enabled || _inspector.Source == 2 ? Role.Warn : Role.Tx2;
                Role titleSrcRole = _inspector.TitleSource >= 3 ? Role.Accent2 : Role.Tx2;
                bx = DrawBadge(b, small, _inspector.StatusBadge, bx, badgeY0, statusRole, right);
                if (bx < right - 2f * Em) bx = DrawBadge(b, small, _inspector.KindBadge, bx + 0.35f * Em, badgeY0, _inspector.Tier == 1 ? Role.Accent2 : Role.Tx2, right);
                if (bx < right - 2f * Em) bx = DrawBadge(b, small, _inspector.SourceBadge, bx + 0.35f * Em, badgeY0, titleSrcRole, right);
                if (!string.IsNullOrEmpty(_inspector.GitBranch) && bx < right - 2f * Em)
                    bx = DrawBadge(b, small, _inspector.GitBranch, bx + 0.35f * Em, badgeY0, Role.Ok, right);
                if (bx + 2.0f * Em < right)
                    DrawText(b, small, _inspector.IdLine, bx + 0.35f * Em, badgeY0 + 0.08f * Em + small.Ascent, Role.Tx3, right);
            }

            if (_renaming)
            {
                InspRenameBoxRect(out float erx0, out float erx1, out float ery0, out float ery1);
                if (ery1 > colTop && ery0 < colBot)
                {
                    if (!DrawArt(rowArt, NativeChrome.Edit, erx0, ery0, erx1, ery1))
                    {
                        Fill(b, erx0, ery0, erx1, ery1, Role.Input);
                        PanelChrome.Bevel(b, erx0, ery0, erx1, ery1, raised: false);
                    }
                    Outline(b, erx0, ery0, erx1, ery1, Role.Accent2);
                    float tBase = ery0 + (ery1 - ery0 - SmallLh) * 0.5f + small.Ascent;
                    float tLeft = erx0 + 0.4f * Em;
                    int from = UiText.TailFrom(small, _renameText, MathF.Max(Em, erx1 - erx0 - 0.8f * Em));
                    float tend = UiText.DrawTyped(b, small, _renameText, from, tLeft, tBase, Theme.Rgb(Role.Hi), erx1 - 0.35f * Em);
                    Fill(b, tend + 1f, ery0 + 0.22f * Em, tend + 2.5f, ery1 - 0.22f * Em, Role.Hi);
                }
                float hintY = InspectorCol.ToScreen(_inspRenameHintY);
                if (hintY + SmallLh > colTop && hintY < colBot)
                    DrawText(b, small, HintRename, xPad, hintY + small.Ascent, Role.Tx3, right);
            }

            if (_inspector.IsSeparator)
            {
                float colLblY = InspectorCol.ToScreen(_inspSepColorY);
                if (colLblY + 2.5f * Em > colTop && colLblY < colBot)
                {
                    DrawText(b, small, "SECTION COLOR", xPad, colLblY + small.Ascent, Role.Tx3, right);
                    for (int c = 0; c < SepAccentRgb.Length; c++)
                    {
                        InspSepSwatchRect(c, out float swx0, out float swx1, out float swy0, out float swy1);
                        PanelChrome.Fill(b, swx0, swy0, swx1, swy1, SepAccentRgb[c], _inspector.SepColor == c ? 1f : 0.72f);
                        if (_inspector.SepColor == c || _hoverInspSepColor == c)
                            Outline(b, swx0, swy0, swx1, swy1, _inspector.SepColor == c ? Role.Hi : Role.Accent2);
                    }
                }

                float dHeadY = InspectorCol.ToScreen(_inspDescHeadY);
                if (dHeadY + SmallLh > colTop && dHeadY < colBot)
                    DrawText(b, small, "ABOUT SEPARATORS", xPad, dHeadY + small.Ascent, Role.Tx3, right);
                for (int i = 0; i < _inspector.DescLines.Length; i++)
                {
                    float ly = InspectorCol.ToScreen(_inspDescBodyY + i * SmallLh);
                    if (ly + SmallLh > colTop && ly < colBot)
                        DrawText(b, small, _inspector.DescLines[i], xPad, ly + small.Ascent, Role.Tx, right);
                }

                float oHeadY = InspectorCol.ToScreen(_inspOverlapsHeadY);
                if (oHeadY + SmallLh > colTop && oHeadY < colBot)
                    DrawText(b, small, "MODS IN SECTION (CLICK TO JUMP)", xPad, oHeadY + small.Ascent, Role.Tx3, right);
                if (_inspector.Overlaps.Length == 0)
                {
                    float eY = InspectorCol.ToScreen(_inspectorOverlapsY0);
                    if (eY + SmallLh > colTop && eY < colBot)
                        DrawText(b, small, "No active mods under this separator yet.", xPad, eY + small.Ascent, Role.Tx2, right);
                }
                else
                {
                    for (int i = 0; i < _inspector.Overlaps.Length; i++)
                    {
                        InspectorOverlapVm ov = _inspector.Overlaps[i];
                        float sy = InspectorCol.ToScreen(_inspectorOverlapsY0 + i * _inspectorOverlapsRowH);
                        if (sy + _inspectorOverlapsRowH <= colTop || sy >= colBot) continue;
                        bool hotOv = i == _hoverOverlapIdx && !string.IsNullOrEmpty(ov.JumpUid);
                        if (hotOv) Fill(b, xPad, sy, right, sy + _inspectorOverlapsRowH - 2f, Role.NavOn);
                        else if ((i & 1) == 1) Fill(b, xPad, sy, right, sy + _inspectorOverlapsRowH - 2f, Role.HeaderBg, 0.25f);
                        DrawText(b, small, ov.Label, xPad + 0.3f * Em, sy + 0.2f * Em + small.Ascent, Role.Hi, right);
                        DrawText(b, small, ov.Detail, xPad + 0.3f * Em, sy + 0.2f * Em + SmallLh + small.Ascent, Role.Tx2, right);
                    }
                }
            }
            else
            {
                float valX = xPad + 5.8f * Em;
                float metaStep = SmallLh + 0.32f * Em;
                for (int i = 0; i < _inspector.MetaRows.Length; i++)
                {
                    float sy = InspectorCol.ToScreen(_inspMetaY + i * metaStep);
                    if (sy + metaStep <= colTop || sy >= colBot) continue;
                    (string k, string v) = _inspector.MetaRows[i];
                    DrawText(b, small, k, xPad, sy + small.Ascent, Role.Tx3, valX - 0.3f * Em);
                    DrawText(b, small, v, valX, sy + small.Ascent, Role.Tx, right);
                }

                if (_inspector.DepIssueLines.Length > 0)
                {
                    float dy0 = InspectorCol.ToScreen(_inspDepY);
                    if (dy0 + _inspector.DepIssueLines.Length * SmallLh + 0.7f * Em > colTop && dy0 < colBot)
                    {
                        Fill(b, xPad, dy0, right, dy0 + _inspDepH, Role.StripBg);
                        Outline(b, xPad, dy0, right, dy0 + _inspDepH, Role.Warn);
                        for (int i = 0; i < _inspector.DepIssueLines.Length; i++)
                            DrawText(b, small, _inspector.DepIssueLines[i], xPad + 0.45f * Em, dy0 + 0.35f * Em + i * SmallLh + small.Ascent, Role.Warn, right - 0.4f * Em);
                    }
                }

                if (_inspector.WarningLines.Length > 0)
                {
                    float wy0 = InspectorCol.ToScreen(_inspWarnY);
                    if (wy0 + _inspWarnH > colTop && wy0 < colBot)
                    {
                        Fill(b, xPad, wy0, right, wy0 + _inspWarnH, Role.StripBg);
                        Outline(b, xPad, wy0, right, wy0 + _inspWarnH, Role.StripBorder);
                        for (int i = 0; i < _inspector.WarningLines.Length; i++)
                            DrawText(b, small, _inspector.WarningLines[i], xPad + 0.45f * Em, wy0 + 0.35f * Em + i * SmallLh + small.Ascent, Role.Warn, right - 0.4f * Em);
                    }
                }

                float dHeadY = InspectorCol.ToScreen(_inspDescHeadY);
                if (dHeadY + SmallLh > colTop && dHeadY < colBot)
                    DrawText(b, small, "DESCRIPTION / MANIFEST", xPad, dHeadY + small.Ascent, Role.Tx3, right);
                for (int i = 0; i < _inspector.DescLines.Length; i++)
                {
                    float ly = InspectorCol.ToScreen(_inspDescBodyY + i * SmallLh);
                    if (ly + SmallLh > colTop && ly < colBot)
                        DrawText(b, small, _inspector.DescLines[i], xPad, ly + small.Ascent, Role.Tx, right);
                }

                float oHeadY = InspectorCol.ToScreen(_inspOverlapsHeadY);
                if (oHeadY + SmallLh > colTop && oHeadY < colBot)
                    DrawText(b, small, "FILE OVERLAPS (CLICK MOD TO JUMP · PIN OVERRIDE)", xPad, oHeadY + small.Ascent, Role.Tx3, right);
                if (!string.IsNullOrEmpty(_inspOverlapTruncText))
                {
                    float trY = InspectorCol.ToScreen(_inspOverlapsHeadY + SmallLh + 0.25f * Em);
                    if (trY + SmallLh > colTop && trY < colBot)
                        DrawText(b, small, _inspOverlapTruncText, xPad, trY + small.Ascent, Role.Warn, right);
                }
                float ovY = _inspectorOverlapsY0;
                if (_inspector.Overlaps.Length == 0)
                {
                    float eY = InspectorCol.ToScreen(ovY);
                    if (eY + SmallLh > colTop && eY < colBot)
                        DrawText(b, small, _inspOverlapNoneText, xPad, eY + small.Ascent, Role.Tx2, right);
                }
                else
                {
                    for (int i = 0; i < _inspector.Overlaps.Length; i++)
                    {
                        InspectorOverlapVm ov = _inspector.Overlaps[i];
                        float sy = InspectorCol.ToScreen(ovY + i * _inspectorOverlapsRowH);
                        if (sy + _inspectorOverlapsRowH <= colTop || sy >= colBot) continue;
                        bool hasCtrl = !string.IsNullOrEmpty(ov.Filename);
                        bool hotCtrl = hasCtrl && (_hoverInspOvPickerIdx == i || _hoverInspOvResetIdx == i);
                        bool hotOv = i == _hoverOverlapIdx && !hotCtrl && !string.IsNullOrEmpty(ov.JumpUid);
                        float pickX0 = 0f, pickX1 = 0f, rstX0 = 0f, rstX1 = 0f, cy0 = 0f, cy1 = 0f;
                        if (hasCtrl)
                            InspOverlapControlsRect(i, ov.IsPinned, out pickX0, out pickX1, out rstX0, out rstX1, out cy0, out cy1);
                        float fillRight = rowArt != null && hasCtrl ? MathF.Max(xPad, pickX0 - 0.35f * Em) : right;
                        if (hotOv) Fill(b, xPad, sy, fillRight, sy + _inspectorOverlapsRowH - 2f, Role.NavOn);
                        else if ((i & 1) == 1) Fill(b, xPad, sy, fillRight, sy + _inspectorOverlapsRowH - 2f, Role.HeaderBg, 0.25f);

                        float labelRight = right;
                        if (hasCtrl)
                        {
                            labelRight = pickX0 - 0.3f * Em;
                            Role pickBorder = ov.IsPinned ? (ov.PinStale ? Role.Warn : Role.Accent2) : Role.Frame2;
                            Role pickBg = _hoverInspOvPickerIdx == i ? Role.NavOn : Role.Input;
                            Role pickTextRole = ov.IsPinned ? (ov.PinStale ? Role.Warn : Role.Hi) : Role.Tx2;
                            float pickBase = cy0 + (cy1 - cy0 - SmallLh) * 0.5f + small.Ascent;
                            Dropdown.DrawBox(b, small, pickX0, cy0, pickX1, cy1, pickBase, ov.PickerText, Rgba(pickBg), Theme.Rgb(pickTextRole));
                            Outline(b, pickX0, cy0, pickX1, cy1, pickBorder);
                            if (ov.IsPinned)
                                DrawButtonBox(b, rowArt, small, "×", rstX0, cy0, rstX1, cy1, active: false, hot: _hoverInspOvResetIdx == i, warnBorder: ov.PinStale);
                        }

                        DrawText(b, small, ov.Label, xPad + 0.3f * Em, sy + 0.2f * Em + small.Ascent, ov.Is2da ? Role.Warn : Role.Tx, labelRight);
                        Role detailRole = ov.IsPinned && !ov.PinStale
                            ? (ov.ModWins ? Role.Accent2 : Role.Warn)
                            : (ov.ModWins ? Role.Ok : Role.Warn);
                        DrawText(b, small, ov.Detail, xPad + 0.3f * Em, sy + 0.2f * Em + SmallLh + small.Ascent, detailRole, labelRight);
                    }
                }
            }
        }
        else
        {
            for (int i = 0; i < _inspector.DescLines.Length; i++)
            {
                float ly = InspectorCol.ToScreen(cy);
                if (ly + SmallLh > colTop && ly < colBot)
                    DrawText(b, small, _inspector.DescLines[i], xPad, ly + small.Ascent, Role.Tx2, right);
                cy += SmallLh;
            }
        }

        b.ClearClip();
        InspectorCol.Draw(b, Rgba(Role.Accent), skin);
    }

    private float DrawBadge(VertexBatch b, GlyphAtlas small, string text, float x0, float y0, Role role, float maxRight)
    {
        float padX = 0.42f * Em;
        float avail = maxRight - x0;
        if (avail < 1.8f * Em) return x0;
        float w = MathF.Min(UiText.Measure(small, text) + 2f * padX, avail);
        float h = SmallLh + 0.18f * Em;
        Fill(b, x0, y0, x0 + w, y0 + h, Role.CatBg);
        Outline(b, x0, y0, x0 + w, y0 + h, role);
        DrawText(b, small, text, x0 + padX, y0 + 0.09f * Em + small.Ascent, role, x0 + w - padX);
        return x0 + w;
    }

    private void DrawFullViewBody(VertexBatch b, Skin? skin, Skin? rowArt, GlyphAtlas body, GlyphAtlas small)
    {
        if (skin == null)
        {
            Fill(b, FullCol.X, FullCol.Y, FullCol.X + FullCol.W, FullCol.Y + FullCol.H, Role.ListBg, BgAlpha);
            PanelChrome.Bevel(b, FullCol.X, FullCol.Y, FullCol.X + FullCol.W, FullCol.Y + FullCol.H, raised: false, BgAlpha);
        }
        Outline(b, FullCol.X, FullCol.Y, FullCol.X + FullCol.W, FullCol.Y + FullCol.H, Role.ColBorder);

        float left = FullCol.X + 0.65f * Em;
        float right = RowContentRight(FullCol);
        float rowH = 2.6f * Em;
        b.ClipX(FullCol.X + 1f, FullCol.X + FullCol.W - (FullCol.Overflows ? FullCol.Width : 0f));
        b.ClipY(FullCol.Y, FullCol.Y + FullCol.H);

        if (View == ManagerView.AllOverlaps)
        {
            float yOff = 0.3f * Em;
            float bannerH = OverlapBannerH;
            if (!string.IsNullOrEmpty(_pinBannerText))
            {
                float ny = FullCol.ToScreen(yOff);
                if (ny + bannerH > FullCol.Y && ny < FullCol.Y + FullCol.H)
                {
                    Role bRole = _snap.StalePinCount > 0 ? Role.Warn : Role.Accent2;
                    PinBannerResetBtnRect(out float rx0, out float rx1, out float ry0, out float ry1);
                    float bannerFillRight = rowArt != null ? MathF.Max(FullCol.X + 4f, rx0 - 0.35f * Em) : right;
                    Fill(b, FullCol.X + 4f, ny, bannerFillRight, ny + bannerH - 4f, Role.StripBg);
                    Outline(b, FullCol.X + 4f, ny, right, ny + bannerH - 4f, bRole);
                    DrawText(b, small, _pinBannerText, left + 0.3f * Em, ny + (bannerH - 4f - SmallLh) * 0.5f + small.Ascent, bRole, rx0 - 0.5f * Em);
                    DrawButtonBox(b, rowArt, small, ClearPinsBannerCaption(), rx0, ry0, rx1, ry1, active: false, hot: _hoverPinBannerReset, warnBorder: ClearPinsArmedNow);
                }
                yOff += bannerH;
            }
            if (!string.IsNullOrEmpty(_twoDaNoticeText))
            {
                float ny = FullCol.ToScreen(yOff);
                if (ny + bannerH > FullCol.Y && ny < FullCol.Y + FullCol.H)
                {
                    Fill(b, FullCol.X + 4f, ny, right, ny + bannerH - 4f, Role.StripBg);
                    Outline(b, FullCol.X + 4f, ny, right, ny + bannerH - 4f, Role.Warn);
                    DrawText(b, small, _twoDaNoticeText, left + 0.3f * Em, ny + (bannerH - 4f - SmallLh) * 0.5f + small.Ascent, Role.Warn, right - 0.3f * Em);
                }
                yOff += bannerH;
            }
            if (!string.IsNullOrEmpty(_conflictTruncBannerText))
            {
                float ny = FullCol.ToScreen(yOff);
                if (ny + bannerH > FullCol.Y && ny < FullCol.Y + FullCol.H)
                {
                    Fill(b, FullCol.X + 4f, ny, right, ny + bannerH - 4f, Role.StripBg);
                    Outline(b, FullCol.X + 4f, ny, right, ny + bannerH - 4f, Role.Warn);
                    DrawText(b, small, _conflictTruncBannerText, left + 0.3f * Em, ny + (bannerH - 4f - SmallLh) * 0.5f + small.Ascent, Role.Warn, right - 0.3f * Em);
                }
                yOff += bannerH;
            }
            if (_overlapRows.Count == 0)
            {
                DrawText(b, body, "No overlapping files or pins match the current filter.", left, FullCol.ToScreen(yOff) + 0.6f * Em + body.Ascent, Role.Tx2, right);
            }
            else
            {
                float ovRowH = OverlapRowH;
                for (int i = 0; i < _overlapRows.Count; i++)
                {
                    OverlapRowVm r = _overlapRows[i];
                    float sy = FullCol.ToScreen(yOff + i * ovRowH);
                    if (sy + ovRowH <= FullCol.Y || sy >= FullCol.Y + FullCol.H) continue;
                    OverlapControlsRect(i, r.IsPinned, out float pickX0, out float pickX1, out float rstX0, out float rstX1, out float cy0, out float cy1);
                    float rowFillRight = rowArt != null ? MathF.Max(FullCol.X + 2f, pickX0 - 0.35f * Em) : right;
                    bool sel = !r.IsUnmatchedPin && !r.WinnerIsLocal && r.WinnerUid == _selectedUid;
                    bool hot = i == _hoverFullOverlapIdx;
                    if (sel) Fill(b, FullCol.X + 2f, sy, rowFillRight, sy + ovRowH - 2f, Role.Selected, 0.55f);
                    else if (hot) Fill(b, FullCol.X + 2f, sy, rowFillRight, sy + ovRowH - 2f, Role.NavOn, 0.35f);
                    else if ((i & 1) == 1) Fill(b, FullCol.X + 2f, sy, rowFillRight, sy + ovRowH - 2f, Role.HeaderBg, 0.25f);

                    if (r.IsPinned)
                        Fill(b, FullCol.X + 2f, sy, FullCol.X + 5f, sy + ovRowH - 2f, r.PinStale ? Role.Warn : Role.Accent2);
                    else if (r.Is2da)
                        Fill(b, FullCol.X + 2f, sy, FullCol.X + 5f, sy + ovRowH - 2f, Role.Warn);

                    float textClip = pickX0 - 0.6f * Em;
                    float xCur = left + 0.25f * Em;
                    if (!string.IsNullOrEmpty(r.StatusPill))
                    {
                        Role pillRole = r.IsPinned
                            ? (r.PinStale ? Role.Warn : r.IsUnmatchedPin ? Role.Tx2 : Role.Accent2)
                            : Role.Warn;
                        float pillW = UiText.Measure(small, r.StatusPill) + 0.55f * Em;
                        float py0 = sy + 0.28f * Em;
                        float py1 = py0 + SmallLh + 0.16f * Em;
                        Fill(b, xCur, py0, xCur + pillW, py1, Role.CatBg);
                        Outline(b, xCur, py0, xCur + pillW, py1, pillRole);
                        DrawText(b, small, r.StatusPill, xCur + 0.27f * Em, py0 + 0.08f * Em + small.Ascent, pillRole, xCur + pillW);
                        xCur += pillW + 0.4f * Em;
                    }

                    DrawText(b, body, r.Title, xCur, sy + 0.28f * Em + body.Ascent, r.Is2da ? Role.Warn : Role.Hi, textClip);
                    Role detailRole = r.IsPinned ? (r.PinStale ? Role.Warn : Role.Tx) : Role.Tx2;
                    DrawText(b, small, r.Detail, left + 0.25f * Em, sy + 0.35f * Em + BodyLh + small.Ascent, detailRole, textClip);

                    Role pickBorder = r.IsPinned ? (r.PinStale ? Role.Warn : Role.Accent2) : Role.Frame2;
                    Role pickBg = _hoverOverlapPickerIdx == i ? Role.NavOn : Role.Input;
                    Role pickTextRole = r.IsPinned ? (r.PinStale ? Role.Warn : Role.Hi) : Role.Tx;
                    float pickBase = cy0 + (cy1 - cy0 - SmallLh) * 0.5f + small.Ascent;
                    Dropdown.DrawBox(b, small, pickX0, cy0, pickX1, cy1, pickBase, r.PickerText, Rgba(pickBg), Theme.Rgb(pickTextRole));
                    Outline(b, pickX0, cy0, pickX1, cy1, pickBorder);

                    if (r.IsPinned)
                        DrawButtonBox(b, rowArt, small, "Reset", rstX0, cy0, rstX1, cy1, active: false, hot: _hoverOverlapResetIdx == i, warnBorder: r.PinStale);
                }
            }
        }
        else
        {
            for (int i = 0; i < _statusRows.Count; i++)
            {
                StatusRowVm r = _statusRows[i];
                float sy = FullCol.ToScreen(0.3f * Em + i * rowH);
                if (sy + rowH <= FullCol.Y || sy >= FullCol.Y + FullCol.H) continue;
                if (r.IsSection)
                {
                    Fill(b, left, sy + rowH - 0.5f * Em, right, sy + rowH - 0.5f * Em + 1f, Role.ColBorder);
                    DrawText(b, small, r.Title, left, sy + 0.9f * Em + small.Ascent, Role.Accent2, right);
                }
                else
                {
                    if ((i & 1) == 1) Fill(b, FullCol.X + 2f, sy, right, sy + rowH - 2f, Role.HeaderBg, 0.25f);
                    DrawText(b, body, r.Title, left, sy + 0.25f * Em + body.Ascent, r.IsWarn ? Role.Warn : Role.Tx, right);
                    if (!string.IsNullOrEmpty(r.Detail))
                    {
                        bool copied = !string.IsNullOrEmpty(r.CopyKey) && CopiedShownNow(r.CopyKey);
                        DrawText(b, small, copied ? "Copied" : r.Detail, left, sy + 0.25f * Em + BodyLh + small.Ascent, copied ? Role.Ok : Role.Tx2, right);
                    }
                }
            }
        }

        b.ClearClip();
        FullCol.Draw(b, Rgba(Role.Accent), skin);
    }

    private void DrawFooter(VertexBatch b, Skin? skin, GlyphAtlas small)
    {
        float fy0 = BodyBottom();
        float fy1 = Y + H;
        float bgA = BgAlpha;
        if (skin == null)
        {
            Fill(b, X + 1f, fy0, X + W - 1f, fy1 - 1f, Role.HeaderBg, bgA);
            PanelChrome.Fill(b, X + 1f, fy0 + 1f, X + W - 1f, fy0 + 2f, 0xFFFFFFu, 0.05f * bgA);
        }
        Fill(b, X + 1f, fy0, X + W - 1f, fy0 + 1f, Role.Border, bgA);

        float buttonsLeft = X + W - Pad;
        for (int i = 0; i < FooterLabels.Length; i++)
        {
            FooterButtonRect(i, out float bx0, out float bx1, out float by0, out float by1);
            if (i == 0) buttonsLeft = bx0;
            bool armedReset = i == 1 && ResetArmedNow;
            bool highlightRefresh = i == 3 && _snap.PendingApply;
            bool enabled = !(i == 0 && _lastFetchInFlight);
            string lbl = FooterCaption(i);
            DrawButtonBox(b, skin, small, lbl, bx0, by0, bx1, by1, active: highlightRefresh, hot: _hoverFooterBtn == i && enabled, alpha: enabled ? 1f : 0.45f, warnBorder: armedReset);
        }

        string hint = !string.IsNullOrEmpty(_lastFetchText) ? _lastFetchText : HintDragFooter;
        DrawText(b, small, hint, X + Pad, fy0 + (FooterH - SmallLh) * 0.5f + small.Ascent, Role.Tx2, buttonsLeft - 0.8f * Em);
    }

    private void DrawButtonBox(
        VertexBatch b,
        Skin? skin,
        GlyphAtlas face,
        string label,
        float x0,
        float y0,
        float x1,
        float y1,
        bool active,
        bool hot,
        float alpha = 1f,
        bool warnBorder = false)
    {
        int part = active ? (hot ? NativeChrome.ButtonOnHot : NativeChrome.ButtonOn) : (hot ? NativeChrome.ButtonHot : NativeChrome.Button);
        if (!DrawArt(skin, part, x0, y0, x1, y1, alpha))
        {
            Fill(b, x0, y0, x1, y1, active ? Role.Accent : hot ? Role.Selected : Role.NavOn, alpha);
            Outline(b, x0, y0, x1, y1, warnBorder ? Role.Warn : active || hot ? Role.Accent2 : Role.Frame2, alpha);
            PanelChrome.Bevel(b, x0, y0, x1, y1, raised: true, alpha);
        }
        else if (warnBorder)
        {
            Outline(b, x0, y0, x1, y1, Role.Warn, alpha);
        }
        float lw = UiText.Measure(face, label);
        float lx = x0 + MathF.Max(0.22f * Em, (x1 - x0 - lw) * 0.5f);
        float lBase = y0 + (y1 - y0 - face.LineHeight) * 0.5f + face.Ascent;
        DrawText(b, face, label, lx, lBase, warnBorder ? Role.Warn : active ? Role.Hi : Role.Tx, x1 - 0.15f * Em, alpha);
    }

    private static void Fill(VertexBatch b, float x0, float y0, float x1, float y1, Role role, float a = 1f)
        => PanelChrome.Fill(b, x0, y0, x1, y1, Theme.Rgb(role), a);

    private static void Outline(VertexBatch b, float x0, float y0, float x1, float y1, Role role, float a = 1f)
        => PanelChrome.Outline(b, x0, y0, x1, y1, Theme.Rgb(role), a);
}
