using System;
using System.Diagnostics;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Workshop;

public sealed partial class WorkshopWindow
{
    private enum SettingsItemKind : byte
    {
        Section = 0,
        Toggle = 1,
        Prio = 2,
        DevPrio = 3,
        ToggleWithTest = 4,
        PathEditor = 5,
        Reset = 6,
    }

    private readonly record struct SettingsRowDef(int Id, SettingsItemKind Kind, string Title, string Subtitle);

    private const string HintSettingsPath = "Auto-discover (or paste Steam root / steamapps / 704450 path)...";

    private readonly string[][] _settingsSubLines = new string[SettingsRows.Length][];
    private readonly float[] _settingsRowHeights = new float[SettingsRows.Length];
    private int _settingsDisabledMask;

    private static readonly SettingsRowDef[] SettingsRows =
    {
        new(0, SettingsItemKind.Section, "CORE MOD MANAGER", ""),
        new(1, SettingsItemKind.Toggle, "Enable CX Mod & Asset Manager",
            "Mounts Steam Workshop, override/, mods/, development/, and linked folders. Changes take effect on restart."),
        new(2, SettingsItemKind.Toggle, "Scan nested asset subfolders",
            "Indexes files inside nested subfolders of mod packages and git repos (ignores .git)."),
        new(3, SettingsItemKind.Prio, "Workshop/Mods vs local override",
            "Controls whether loose files in local override/ or Override packages win overlapping files."),
        new(4, SettingsItemKind.DevPrio, "Dev packages vs development/ root",
            "Controls whether loose files in development/ or managed Dev packages win conflicts."),
        new(5, SettingsItemKind.Section, "DEVELOPMENT & HOT-RELOAD", ""),
        new(6, SettingsItemKind.Toggle, "Live hot-reload in development/ & linked Dev folders",
            "Automatically detects edited textures, materials, shaders (.shd), models, fonts, and 2DAs in Dev packages."),
        new(7, SettingsItemKind.ToggleWithTest, "Show HUD toast on asset hot-reload",
            "Shows a brief HUD notice whenever Development assets are hot-reloaded."),
        new(8, SettingsItemKind.Section, "STEAM WORKSHOP & PATHS", ""),
        new(9, SettingsItemKind.Toggle, "Fetch Steam Workshop names",
            "Fetches mod titles and descriptions from the Steam Workshop web API for Workshop items not yet cached in cx-mods.cfg."),
        new(10, SettingsItemKind.PathEditor, "Custom Steam Workshop folder",
            "Optional path to a Steam root, steamapps folder, or workshop content/704450 folder. Leave blank for automatic discovery."),
        new(11, SettingsItemKind.Section, "MAINTENANCE", ""),
        new(12, SettingsItemKind.Reset, "Reset Mod Settings to Defaults",
            "Restores user & advanced workshop.* settings in cx.cfg to their defaults (click twice to confirm)."),
    };

    internal static int SettingsRowCount => SettingsRows.Length;

    internal static Knob? SettingsKnob(int rowIdx) => rowIdx switch
    {
        1 => WorkshopKnobs.Enabled,
        2 => WorkshopKnobs.Recursive,
        3 => WorkshopKnobs.Priority,
        4 => WorkshopKnobs.DevPriority,
        6 => WorkshopKnobs.DevWatch,
        7 => WorkshopKnobs.DevReloadToast,
        9 => WorkshopKnobs.Metadata,
        10 => WorkshopKnobs.Path,
        _ => null,
    };

    private static string SettingsRowTitle(int rowIdx)
        => SettingsKnob(rowIdx)?.Label ?? SettingsRows[rowIdx].Title;

    private static string SettingsRowHelp(int rowIdx)
    {
        Knob? k = SettingsKnob(rowIdx);
        return k != null && !string.IsNullOrEmpty(k.Help) ? k.Help : SettingsRows[rowIdx].Subtitle;
    }

    private static bool KnobEditable(Knob k) => !k.Enforced && !k.Disabled && WorkshopKnobs.UiEnabled();

    private static int ComputeSettingsDisabledMask()
    {
        int mask = 0;
        for (int i = 0; i < SettingsRows.Length; i++)
            if (SettingsRowDisabled(i, out _)) mask |= 1 << i;
        return mask;
    }

    private static bool SettingsRowDisabled(int rowIdx, out string? reason)
    {
        Knob? k = SettingsKnob(rowIdx);
        if (k == null) { reason = null; return false; }
        if (k.Enforced) { reason = "Held by server"; return true; }
        if (k.Disabled) { reason = "Unavailable"; return true; }
        if (rowIdx != 1 && !WorkshopKnobs.UiEnabled()) { reason = "Inactive while CX Mod & Asset Manager is off"; return true; }
        reason = null;
        return false;
    }

    private bool SettingsResetArmedNow
        => _settingsResetArmed && Clock() - _settingsResetArmedAt < (long)(ConfirmSec * Stopwatch.Frequency);

    private float SettingsRowHeight(SettingsItemKind kind) => kind switch
    {
        SettingsItemKind.Section => 2.15f * Em,
        SettingsItemKind.PathEditor => 5.05f * Em,
        _ => 3.25f * Em,
    };

    private float SettingsControlLeftX(int rowIdx, float right)
    {
        SettingsRowDef row = SettingsRows[rowIdx];
        float btnRight = right - 0.3f * Em;
        switch (row.Kind)
        {
            case SettingsItemKind.Toggle:
            {
                float x0 = btnRight - 4.6f * Em;
                Knob? k = SettingsKnob(rowIdx);
                if (k != null && k.Effect == Effect.Restart)
                {
                    float rw = (Small != null ? UiText.Measure(Small, "Restart required") : 7.5f * Em) + 0.6f * Em;
                    x0 -= rw + 0.4f * Em;
                }
                return x0;
            }
            case SettingsItemKind.ToggleWithTest:
            {
                float togX0 = btnRight - 4.6f * Em;
                float testW = (Small != null ? UiText.Measure(Small, "Test Toast") : 5.2f * Em) + 1.0f * Em;
                return togX0 - 0.45f * Em - testW;
            }
            case SettingsItemKind.Prio:
            case SettingsItemKind.DevPrio:
            {
                string l0 = rowIdx == 4 ? "Dev root wins" : "Local wins";
                string l1 = rowIdx == 4 ? "Dev pkgs win" : "Mods win";
                float w0 = (Small != null ? UiText.Measure(Small, l0) : 5.5f * Em) + 1.0f * Em;
                float w1 = (Small != null ? UiText.Measure(Small, l1) : 6.0f * Em) + 1.0f * Em;
                return btnRight - w1 - 1f - w0;
            }
            case SettingsItemKind.Reset:
                return btnRight - SettingsResetButtonWidth();
            default:
                return btnRight;
        }
    }

    private float SettingsResetButtonWidth()
    {
        float w = Small != null
            ? MathF.Max(UiText.Measure(Small, "Reset Defaults"), UiText.Measure(Small, "Confirm Reset?"))
            : 8.5f * Em;
        return w + 1.1f * Em;
    }

    private void RebuildSettingsTab()
    {
        if (View != ManagerView.Settings) return;
        _settingsDisabledMask = ComputeSettingsDisabledMask();
        float right = RowContentRight(FullCol);
        float left = FullCol.X + 0.65f * Em;
        float h = 0.4f * Em;
        for (int i = 0; i < SettingsRows.Length; i++)
        {
            SettingsRowDef row = SettingsRows[i];
            if (row.Kind == SettingsItemKind.Section)
            {
                _settingsSubLines[i] = Array.Empty<string>();
                _settingsRowHeights[i] = SettingsRowHeight(row.Kind);
            }
            else
            {
                float maxSubW = row.Kind == SettingsItemKind.PathEditor
                    ? MathF.Max(8f * Em, right - left - 0.8f * Em)
                    : MathF.Max(8f * Em, SettingsControlLeftX(i, right) - 0.6f * Em - left);
                string[] lines = WordWrap(Small, SettingsRowHelp(i), maxSubW);
                _settingsSubLines[i] = lines;
                float extra = SettingsRowDisabled(i, out _) ? SmallLh + 0.15f * Em : 0f;
                float baseH = row.Kind == SettingsItemKind.PathEditor
                    ? 0.55f * Em + BodyLh + lines.Length * SmallLh + extra + 2.35f * Em
                    : 0.55f * Em + BodyLh + lines.Length * SmallLh + extra + 0.45f * Em;
                _settingsRowHeights[i] = MathF.Max(SettingsRowHeight(row.Kind), baseH);
            }
            h += _settingsRowHeights[i];
        }
        FullCol.ContentH = h + 0.6f * Em;
        FullCol.Clamp();
    }

    internal void SettingsRowBounds(int rowIdx, out float y0, out float y1)
    {
        float y = 0.4f * Em;
        for (int i = 0; i < rowIdx; i++)
        {
            float hi = _settingsRowHeights[i] > 0f ? _settingsRowHeights[i] : SettingsRowHeight(SettingsRows[i].Kind);
            y += hi;
        }
        y0 = FullCol.ToScreen(y);
        float hr = _settingsRowHeights[rowIdx] > 0f ? _settingsRowHeights[rowIdx] : SettingsRowHeight(SettingsRows[rowIdx].Kind);
        y1 = y0 + hr;
    }

    internal void SettingsRowToggleRect(int rowIdx, out float x0, out float x1, out float y0, out float y1)
    {
        SettingsRowBounds(rowIdx, out float ry0, out float ry1);
        float right = RowContentRight(FullCol) - 0.3f * Em;
        float h = 1.65f * Em;
        float w = 4.6f * Em;
        x1 = right;
        x0 = x1 - w;
        y0 = ry0 + (ry1 - ry0 - h) * 0.5f;
        y1 = y0 + h;
    }

    internal void SettingsTestToastRect(out float x0, out float x1, out float y0, out float y1)
    {
        SettingsRowToggleRect(7, out float togX0, out _, out y0, out y1);
        float w = (Small != null ? UiText.Measure(Small, "Test Toast") : 5.2f * Em) + 1.0f * Em;
        x1 = togX0 - 0.45f * Em;
        x0 = x1 - w;
    }

    internal void SettingsPrioBtnRect(int rowIdx, int optIdx, out float x0, out float x1, out float y0, out float y1)
    {
        SettingsRowBounds(rowIdx, out float ry0, out float ry1);
        float right = RowContentRight(FullCol) - 0.3f * Em;
        float h = 1.65f * Em;
        y0 = ry0 + (ry1 - ry0 - h) * 0.5f;
        y1 = y0 + h;
        string l0 = rowIdx == 4 ? "Dev root wins" : "Local wins";
        string l1 = rowIdx == 4 ? "Dev pkgs win" : "Mods win";
        float w0 = (Small != null ? UiText.Measure(Small, l0) : 5.5f * Em) + 1.0f * Em;
        float w1 = (Small != null ? UiText.Measure(Small, l1) : 6.0f * Em) + 1.0f * Em;
        if (optIdx == 1) { x1 = right; x0 = x1 - w1; }
        else { x1 = right - w1 - 1f; x0 = x1 - w0; }
    }

    internal void SettingsPathBtnRect(int slot, out float x0, out float x1, out float y0, out float y1)
    {
        SettingsRowBounds(10, out _, out float ry1);
        float right = RowContentRight(FullCol) - 0.3f * Em;
        float h = 1.6f * Em;
        y1 = ry1 - 0.45f * Em;
        y0 = y1 - h;
        float gap = 0.35f * Em;
        float wClear = 4.2f * Em;
        float wApply = 4.4f * Em;
        float wPaste = 4.2f * Em;
        switch (slot)
        {
            case 2: x1 = right; x0 = x1 - wClear; break;
            case 1: x1 = right - wClear - gap; x0 = x1 - wApply; break;
            default: x1 = right - wClear - gap - wApply - gap; x0 = x1 - wPaste; break;
        }
    }

    internal void SettingsPathInputRect(out float x0, out float x1, out float y0, out float y1)
    {
        SettingsPathBtnRect(0, out float pasteX0, out _, out y0, out y1);
        x0 = FullCol.X + 0.65f * Em;
        x1 = MathF.Max(x0, pasteX0 - 0.45f * Em);
    }

    internal void SettingsResetRect(out float x0, out float x1, out float y0, out float y1)
    {
        SettingsRowBounds(12, out float ry0, out float ry1);
        float right = RowContentRight(FullCol) - 0.3f * Em;
        float w = SettingsResetButtonWidth();
        float h = 1.65f * Em;
        x1 = right;
        x0 = x1 - w;
        y0 = ry0 + (ry1 - ry0 - h) * 0.5f;
        y1 = y0 + h;
    }

    private void DrawSettingsTabBody(VertexBatch b, Skin? skin, Skin? rowArt, GlyphAtlas body, GlyphAtlas small)
    {
        if (ComputeSettingsDisabledMask() != _settingsDisabledMask)
            RebuildSettingsTab();

        if (skin == null)
            Fill(b, FullCol.X, FullCol.Y, FullCol.X + FullCol.W, FullCol.Y + FullCol.H, Role.ListBg);
        Outline(b, FullCol.X, FullCol.Y, FullCol.X + FullCol.W, FullCol.Y + FullCol.H, Role.ColBorder);

        float left = FullCol.X + 0.65f * Em;
        float right = RowContentRight(FullCol);
        b.ClipX(FullCol.X + 1f, FullCol.X + FullCol.W - (FullCol.Overflows ? FullCol.Width : 0f));
        b.ClipY(FullCol.Y, FullCol.Y + FullCol.H);

        for (int i = 0; i < SettingsRows.Length; i++)
        {
            SettingsRowDef row = SettingsRows[i];
            SettingsRowBounds(i, out float sy0, out float sy1);
            if (sy1 <= FullCol.Y || sy0 >= FullCol.Y + FullCol.H) continue;

            if (row.Kind == SettingsItemKind.Section)
            {
                Fill(b, left, sy1 - 0.45f * Em, right, sy1 - 0.45f * Em + 1f, Role.ColBorder);
                DrawText(b, small, row.Title, left, sy0 + 0.68f * Em + small.Ascent, Role.Accent2, right);
                continue;
            }

            if (skin == null && (i & 1) == 0)
                Fill(b, FullCol.X + 2f, sy0, right, sy1 - 2f, Role.HeaderBg, 0.22f);

            Knob? k = SettingsKnob(i);
            bool disabled = SettingsRowDisabled(i, out string? disabledReason);
            float alpha = disabled ? 0.45f : 1f;

            if (k != null && !k.IsDefault)
            {
                float dotX = FullCol.X + 0.22f * Em;
                float dotY = sy0 + 0.38f * Em + body.Ascent * 0.55f;
                float dotS = 0.28f * Em;
                Fill(b, dotX, dotY - dotS * 0.5f, dotX + dotS, dotY + dotS * 0.5f, Role.Accent2, alpha);
            }

            float titleClip = right - 12f * Em;
            float subClip = right - 0.3f * Em;
            if (row.Kind == SettingsItemKind.Toggle || row.Kind == SettingsItemKind.ToggleWithTest)
            {
                bool val = i switch
                {
                    1 => WorkshopKnobs.UiEnabled(),
                    2 => WorkshopKnobs.Recursive.V,
                    6 => WorkshopKnobs.DevWatch.V,
                    7 => WorkshopKnobs.DevReloadToast.V,
                    _ => WorkshopKnobs.Metadata.V,
                };
                SettingsRowToggleRect(i, out float bx0, out float bx1, out float by0, out float by1);
                float btnLeft = bx0;
                if (row.Kind == SettingsItemKind.ToggleWithTest)
                {
                    SettingsTestToastRect(out float tx0, out float tx1, out float ty0, out float ty1);
                    DrawButtonBox(b, rowArt, small, "Test Toast", tx0, ty0, tx1, ty1, active: false, hot: !disabled && _hoverSettingsBtn == i * 10 + 1, alpha: alpha);
                    btnLeft = tx0;
                }
                if (k != null && k.Effect == Effect.Restart)
                {
                    bool pending = k.BootMoved;
                    string badgeText = pending ? "Restart required" : "Restart";
                    float rw = UiText.Measure(small, badgeText) + 0.6f * Em;
                    float rx1 = btnLeft - 0.4f * Em;
                    float rx0 = rx1 - rw;
                    Fill(b, rx0, by0, rx1, by1, pending ? Role.StripBg : Role.CatBg, alpha);
                    Outline(b, rx0, by0, rx1, by1, pending ? Role.Warn : Role.ColBorder, alpha);
                    DrawText(b, small, badgeText, rx0 + 0.3f * Em, by0 + (by1 - by0 - SmallLh) * 0.5f + small.Ascent, pending ? Role.Warn : Role.Tx3, rx1, alpha);
                    btnLeft = rx0;
                }
                titleClip = subClip = btnLeft - 0.6f * Em;
                DrawButtonBox(b, rowArt, small, val ? "ON" : "OFF", bx0, by0, bx1, by1, active: val, hot: !disabled && _hoverSettingsBtn == i * 10, alpha: alpha);
            }
            else if (row.Kind == SettingsItemKind.Prio || row.Kind == SettingsItemKind.DevPrio)
            {
                int mode = row.Kind == SettingsItemKind.DevPrio ? WorkshopKnobs.DevPriority.V : WorkshopKnobs.Priority.V;
                SettingsPrioBtnRect(i, 0, out float p0x0, out float p0x1, out float p0y0, out float p0y1);
                SettingsPrioBtnRect(i, 1, out float p1x0, out float p1x1, out float p1y0, out float p1y1);
                string l0 = row.Kind == SettingsItemKind.DevPrio ? "Dev root wins" : "Local wins";
                string l1 = row.Kind == SettingsItemKind.DevPrio ? "Dev pkgs win" : "Mods win";
                DrawButtonBox(b, rowArt, small, l0, p0x0, p0y0, p0x1, p0y1, active: mode != 1, hot: !disabled && _hoverSettingsBtn == i * 10, alpha: alpha);
                DrawButtonBox(b, rowArt, small, l1, p1x0, p1y0, p1x1, p1y1, active: mode == 1, hot: !disabled && _hoverSettingsBtn == i * 10 + 1, alpha: alpha);
                titleClip = subClip = p0x0 - 0.6f * Em;
            }
            else if (row.Kind == SettingsItemKind.PathEditor)
            {
                SettingsPathInputRect(out float ix0, out float ix1, out float iy0, out float iy1);
                if (!DrawArt(rowArt, NativeChrome.Edit, ix0, iy0, ix1, iy1, alpha))
                    Fill(b, ix0, iy0, ix1, iy1, Role.Input, alpha);
                Outline(b, ix0, iy0, ix1, iy1, !disabled && _settingsPathFocused ? Role.Accent2 : Role.Frame2, alpha);

                float tBase = iy0 + (iy1 - iy0 - SmallLh) * 0.5f + small.Ascent;
                float tLeft = ix0 + 0.45f * Em;
                float tClip = ix1 - 0.35f * Em;
                if (string.IsNullOrEmpty(_settingsPathInput) && (!_settingsPathFocused || disabled))
                {
                    DrawText(b, small, HintSettingsPath, tLeft, tBase, Role.Tx3, tClip, alpha);
                }
                else
                {
                    int from = UiText.TailFrom(small, _settingsPathInput, MathF.Max(Em, tClip - tLeft - 2f));
                    float tend = UiText.DrawTyped(b, small, _settingsPathInput, from, tLeft, tBase, Theme.Rgb(Role.Tx), tClip, alpha);
                    if (_settingsPathFocused && !disabled)
                        Fill(b, tend + 1f, iy0 + 0.22f * Em, tend + 2.5f, iy1 - 0.22f * Em, Role.Hi);
                }

                SettingsPathBtnRect(0, out float b0x0, out float b0x1, out float b0y0, out float b0y1);
                SettingsPathBtnRect(1, out float b1x0, out float b1x1, out float b1y0, out float b1y1);
                SettingsPathBtnRect(2, out float b2x0, out float b2x1, out float b2y0, out float b2y1);
                DrawButtonBox(b, rowArt, small, "Paste", b0x0, b0y0, b0x1, b0y1, active: false, hot: !disabled && _hoverSettingsBtn == 100, alpha: alpha);
                bool modified = !_settingsPathInput.AsSpan().Trim().Equals(WorkshopKnobs.UiPath().AsSpan(), StringComparison.Ordinal);
                DrawButtonBox(b, rowArt, small, "Apply", b1x0, b1y0, b1x1, b1y1, active: modified, hot: !disabled && _hoverSettingsBtn == 101, alpha: alpha);
                DrawButtonBox(b, rowArt, small, "Clear", b2x0, b2y0, b2x1, b2y1, active: false, hot: !disabled && _hoverSettingsBtn == 102, alpha: alpha);
                bool pendingPath = k != null ? k.BootMoved : WorkshopKnobs.UiPathPending();
                string badgeText = pendingPath ? "Restart required" : "Restart";
                float rw = UiText.Measure(small, badgeText) + 0.6f * Em;
                float rx1 = right - 0.3f * Em;
                float rx0 = rx1 - rw;
                float ry0 = sy0 + 0.32f * Em;
                float ry1 = ry0 + SmallLh + 0.25f * Em;
                Fill(b, rx0, ry0, rx1, ry1, pendingPath ? Role.StripBg : Role.CatBg, alpha);
                Outline(b, rx0, ry0, rx1, ry1, pendingPath ? Role.Warn : Role.ColBorder, alpha);
                DrawText(b, small, badgeText, rx0 + 0.3f * Em, ry0 + 0.1f * Em + small.Ascent, pendingPath ? Role.Warn : Role.Tx3, rx1, alpha);
                titleClip = rx0 - 0.5f * Em;
                subClip = right - 0.3f * Em;
            }
            else if (row.Kind == SettingsItemKind.Reset)
            {
                SettingsResetRect(out float rx0, out float rx1, out float ry0, out float ry1);
                bool armed = SettingsResetArmedNow;
                DrawButtonBox(b, rowArt, small, armed ? "Confirm Reset?" : "Reset Defaults", rx0, ry0, rx1, ry1,
                    active: false, hot: _hoverSettingsBtn == 120, warnBorder: armed);
                titleClip = subClip = rx0 - 0.6f * Em;
            }

            float titleY = sy0 + 0.38f * Em + body.Ascent;
            DrawText(b, body, SettingsRowTitle(i), left, titleY, k != null && !k.IsDefault ? Role.Accent2 : Role.Hi, titleClip, alpha);
            string[]? subLines = _settingsSubLines[i];
            float curSubY = sy0 + 0.42f * Em + BodyLh;
            if (subLines != null && subLines.Length > 0)
            {
                for (int l = 0; l < subLines.Length; l++)
                {
                    DrawText(b, small, subLines[l], left, curSubY + small.Ascent, Role.Tx2, subClip, alpha);
                    curSubY += SmallLh;
                }
            }
            else
            {
                DrawText(b, small, SettingsRowHelp(i), left, curSubY + small.Ascent, Role.Tx2, subClip, alpha);
                curSubY += SmallLh;
            }
            if (disabled && !string.IsNullOrEmpty(disabledReason))
                DrawText(b, small, disabledReason, left, curSubY + small.Ascent, Role.Warn, subClip, 0.85f);
        }

        b.ClearClip();
        FullCol.Draw(b, Rgba(Role.Accent), skin);
    }

    private void HandleSettingsTabDown(float mx, float my)
    {
        if (FullCol.MouseDown(mx, my)) return;

        SettingsResetRect(out float rsx0, out float rsx1, out float rsy0, out float rsy1);
        if (!In(mx, my, rsx0, rsx1, rsy0, rsy1))
            _settingsResetArmed = false;

        if (!FullCol.Contains(mx, my))
        {
            _settingsPathFocused = false;
            return;
        }

        SettingsPathInputRect(out float ix0, out float ix1, out float iy0, out float iy1);
        if (In(mx, my, ix0, ix1, iy0, iy1))
        {
            if (SettingsRowDisabled(10, out _))
            {
                _settingsPathFocused = false;
                return;
            }
            ClearTextFocus();
            _settingsPathFocused = true;
            return;
        }
        _settingsPathFocused = false;

        for (int i = 0; i < SettingsRows.Length; i++)
        {
            SettingsRowDef row = SettingsRows[i];
            if (row.Kind == SettingsItemKind.Toggle || row.Kind == SettingsItemKind.ToggleWithTest)
            {
                if (row.Kind == SettingsItemKind.ToggleWithTest)
                {
                    SettingsTestToastRect(out float tx0, out float tx1, out float ty0, out float ty1);
                    if (In(mx, my, tx0, tx1, ty0, ty1))
                    {
                        if (SettingsRowDisabled(i, out _)) return;
                        OnTestToast?.Invoke();
                        return;
                    }
                }
                SettingsRowToggleRect(i, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1))
                {
                    if (SettingsRowDisabled(i, out _)) return;
                    switch (i)
                    {
                        case 1: WorkshopKnobs.Enabled.Set(!WorkshopKnobs.UiEnabled()); break;
                        case 2: WorkshopKnobs.Recursive.Set(!WorkshopKnobs.Recursive.V); break;
                        case 6: WorkshopKnobs.DevWatch.Set(!WorkshopKnobs.DevWatch.V); break;
                        case 7: WorkshopKnobs.DevReloadToast.Set(!WorkshopKnobs.DevReloadToast.V); break;
                        case 9: WorkshopKnobs.Metadata.Set(!WorkshopKnobs.Metadata.V); break;
                    }
                    Relayout();
                    return;
                }
            }
            else if (row.Kind == SettingsItemKind.Prio || row.Kind == SettingsItemKind.DevPrio)
            {
                for (int s = 0; s < 2; s++)
                {
                    SettingsPrioBtnRect(i, s, out float px0, out float px1, out float py0, out float py1);
                    if (!In(mx, my, px0, px1, py0, py1)) continue;
                    if (SettingsRowDisabled(i, out _)) return;
                    if (row.Kind == SettingsItemKind.Prio) WorkshopKnobs.Priority.Set(s);
                    else WorkshopKnobs.DevPriority.Set(s);
                    Relayout();
                    return;
                }
            }
        }

        for (int s = 0; s < 3; s++)
        {
            SettingsPathBtnRect(s, out float bx0, out float bx1, out float by0, out float by1);
            if (!In(mx, my, bx0, bx1, by0, by1)) continue;
            if (SettingsRowDisabled(10, out _)) return;
            switch (s)
            {
                case 0:
                    string clip = SanitizeSingleLinePaste(OnReadClipboard?.Invoke(), 1024);
                    if (!string.IsNullOrEmpty(clip))
                    {
                        _settingsPathInput = clip;
                        _settingsPathFocused = true;
                    }
                    return;
                case 1:
                    CommitSettingsPath();
                    return;
                case 2:
                    _settingsPathInput = "";
                    _settingsPathFocused = false;
                    WorkshopKnobs.Path.Set("");
                    HudToast.Push("Workshop Path Cleared", "Auto-discovery restored (takes effect next launch)", ToastKind.Info);
                    Relayout();
                    return;
            }
        }

        if (In(mx, my, rsx0, rsx1, rsy0, rsy1))
        {
            if (!SettingsResetArmedNow)
            {
                _settingsResetArmed = true;
                _settingsResetArmedAt = Clock();
            }
            else
            {
                _settingsResetArmed = false;
                WorkshopKnobs.G.ResetRows();
                _settingsPathInput = WorkshopKnobs.UiPath();
                HudToast.Push("Mod Settings Reset", "Restored workshop.* knobs to defaults", ToastKind.Info);
                Relayout();
            }
        }
    }

    private void CommitSettingsPath()
    {
        if (SettingsRowDisabled(10, out _))
        {
            _settingsPathFocused = false;
            return;
        }
        string trimmed = _settingsPathInput.Trim();
        _settingsPathInput = trimmed;
        _settingsPathFocused = false;
        WorkshopKnobs.Path.Set(trimmed);
        HudToast.Push(
            string.IsNullOrEmpty(trimmed) ? "Workshop Path Cleared" : "Workshop Path Saved",
            string.IsNullOrEmpty(trimmed) ? "Auto-discovery restored (takes effect next launch)" : "Custom path saved (restart to apply)",
            ToastKind.Info);
        Relayout();
    }

    private void UpdateSettingsHover(float mx, float my)
    {
        _hoverSettingsBtn = -1;
        if (View != ManagerView.Settings || _dragging || !FullCol.Contains(mx, my))
        {
            Tip.Leave();
            return;
        }

        for (int i = 0; i < SettingsRows.Length; i++)
        {
            SettingsRowDef row = SettingsRows[i];
            bool disabled = SettingsRowDisabled(i, out string? reason);
            object tipKey = (object?)SettingsKnob(i) ?? row.Title;
            if (row.Kind == SettingsItemKind.Toggle || row.Kind == SettingsItemKind.ToggleWithTest)
            {
                if (row.Kind == SettingsItemKind.ToggleWithTest)
                {
                    SettingsTestToastRect(out float tx0, out float tx1, out float ty0, out float ty1);
                    if (In(mx, my, tx0, tx1, ty0, ty1))
                    {
                        if (disabled && !string.IsNullOrEmpty(reason)) Tip.Hover(tipKey, reason, tx0, ty0, ty1);
                        else { _hoverSettingsBtn = i * 10 + 1; Tip.Leave(); }
                        return;
                    }
                }
                SettingsRowToggleRect(i, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1))
                {
                    if (disabled && !string.IsNullOrEmpty(reason)) Tip.Hover(tipKey, reason, bx0, by0, by1);
                    else { _hoverSettingsBtn = i * 10; Tip.Leave(); }
                    return;
                }
            }
            else if (row.Kind == SettingsItemKind.Prio || row.Kind == SettingsItemKind.DevPrio)
            {
                for (int s = 0; s < 2; s++)
                {
                    SettingsPrioBtnRect(i, s, out float px0, out float px1, out float py0, out float py1);
                    if (In(mx, my, px0, px1, py0, py1))
                    {
                        if (disabled && !string.IsNullOrEmpty(reason)) Tip.Hover(tipKey, reason, px0, py0, py1);
                        else { _hoverSettingsBtn = i * 10 + s; Tip.Leave(); }
                        return;
                    }
                }
            }
        }

        bool pathDisabled = SettingsRowDisabled(10, out string? pathReason);
        SettingsPathInputRect(out float ix0, out float ix1, out float iy0, out float iy1);
        if (pathDisabled && In(mx, my, ix0, ix1, iy0, iy1) && !string.IsNullOrEmpty(pathReason))
        {
            Tip.Hover(WorkshopKnobs.Path, pathReason, ix0, iy0, iy1);
            return;
        }
        for (int s = 0; s < 3; s++)
        {
            SettingsPathBtnRect(s, out float bx0, out float bx1, out float by0, out float by1);
            if (In(mx, my, bx0, bx1, by0, by1))
            {
                if (pathDisabled && !string.IsNullOrEmpty(pathReason)) Tip.Hover(WorkshopKnobs.Path, pathReason, bx0, by0, by1);
                else { _hoverSettingsBtn = 100 + s; Tip.Leave(); }
                return;
            }
        }

        SettingsResetRect(out float rsx0, out float rsx1, out float rsy0, out float rsy1);
        if (In(mx, my, rsx0, rsx1, rsy0, rsy1))
            _hoverSettingsBtn = 120;
        Tip.Leave();
    }
}
