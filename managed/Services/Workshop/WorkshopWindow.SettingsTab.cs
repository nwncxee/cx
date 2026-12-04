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

    private static readonly SettingsRowDef[] SettingsRows =
    {
        new(0, SettingsItemKind.Section, "CORE MOD MANAGER", ""),
        new(1, SettingsItemKind.Toggle, "Enable CX Mod & Asset Manager",
            "Mounts Workshop, override/, mods/, development/, and linked folders. Changes take effect on restart."),
        new(2, SettingsItemKind.Toggle, "Scan Nested Asset Subfolders",
            "Recursively indexes assets inside nested subfolders of mod packages and git repos (ignores .git)."),
        new(3, SettingsItemKind.Prio, "Override Tier Precedence",
            "Controls whether loose files in override/ or managed Override packages win overlapping files."),
        new(4, SettingsItemKind.DevPrio, "Development Tier Precedence",
            "Controls whether loose files in development/ or managed Dev packages win conflicts."),
        new(5, SettingsItemKind.Section, "DEVELOPMENT & HOT-RELOAD", ""),
        new(6, SettingsItemKind.Toggle, "Watch Dev Folders for Live Reload",
            "Disabled by default. Enable while actively iterating on shaders (.shd), textures, materials, or models."),
        new(7, SettingsItemKind.ToggleWithTest, "Show HUD Toasts",
            "Displays non-blocking bottom-right HUD notifications for live reloads, shader errors, and mod actions."),
        new(8, SettingsItemKind.Section, "STEAM WORKSHOP & PATHS", ""),
        new(9, SettingsItemKind.Toggle, "Fetch Steam Workshop Names",
            "Downloads titles and descriptions from the Steam Workshop API for unnamed packages."),
        new(10, SettingsItemKind.PathEditor, "Custom Steam Workshop Folder",
            "Optional custom path to Steam, steamapps, or workshop/content/704450. Leave blank for auto-discovery."),
        new(11, SettingsItemKind.Section, "MAINTENANCE", ""),
        new(12, SettingsItemKind.Reset, "Reset Mod Settings to Defaults",
            "Restores all workshop.* settings in cx.cfg to their defaults (click twice to confirm)."),
    };

    private bool SettingsResetArmedNow
        => _settingsResetArmed && Clock() - _settingsResetArmedAt < (long)(ConfirmSec * Stopwatch.Frequency);

    private float SettingsRowHeight(SettingsItemKind kind) => kind switch
    {
        SettingsItemKind.Section => 2.15f * Em,
        SettingsItemKind.PathEditor => 5.05f * Em,
        _ => 3.25f * Em,
    };

    private void RebuildSettingsTab()
    {
        if (View != ManagerView.Settings) return;
        float h = 0.4f * Em;
        for (int i = 0; i < SettingsRows.Length; i++)
            h += SettingsRowHeight(SettingsRows[i].Kind);
        FullCol.ContentH = h + 0.6f * Em;
        FullCol.Clamp();
    }

    internal void SettingsRowBounds(int rowIdx, out float y0, out float y1)
    {
        float y = 0.4f * Em;
        for (int i = 0; i < rowIdx; i++)
            y += SettingsRowHeight(SettingsRows[i].Kind);
        y0 = FullCol.ToScreen(y);
        y1 = y0 + SettingsRowHeight(SettingsRows[rowIdx].Kind);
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
        x1 = MathF.Max(x0 + 8f * Em, pasteX0 - 0.45f * Em);
    }

    internal void SettingsResetRect(out float x0, out float x1, out float y0, out float y1)
    {
        SettingsRowBounds(12, out float ry0, out float ry1);
        float right = RowContentRight(FullCol) - 0.3f * Em;
        string lbl = SettingsResetArmedNow ? "Confirm Reset?" : "Reset Defaults";
        float w = (Small != null ? UiText.Measure(Small, lbl) : 7.5f * Em) + 1.1f * Em;
        float h = 1.65f * Em;
        x1 = right;
        x0 = x1 - w;
        y0 = ry0 + (ry1 - ry0 - h) * 0.5f;
        y1 = y0 + h;
    }

    private void DrawSettingsTabBody(VertexBatch b, Skin? skin, GlyphAtlas body, GlyphAtlas small)
    {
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

            if ((i & 1) == 0)
                Fill(b, FullCol.X + 2f, sy0, right, sy1 - 2f, Role.HeaderBg, 0.22f);

            float textClip = right - 12f * Em;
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
                    DrawButtonBox(b, skin, small, "Test Toast", tx0, ty0, tx1, ty1, active: false, hot: _hoverSettingsBtn == i * 10 + 1);
                    btnLeft = tx0;
                }
                if (i == 1 && WorkshopKnobs.UiEnabledPending())
                {
                    float rw = UiText.Measure(small, "Restart") + 0.6f * Em;
                    float rx1 = btnLeft - 0.4f * Em;
                    float rx0 = rx1 - rw;
                    Fill(b, rx0, by0, rx1, by1, Role.StripBg);
                    Outline(b, rx0, by0, rx1, by1, Role.Warn);
                    DrawText(b, small, "Restart", rx0 + 0.3f * Em, by0 + (by1 - by0 - SmallLh) * 0.5f + small.Ascent, Role.Warn, rx1);
                    btnLeft = rx0;
                }
                textClip = btnLeft - 0.6f * Em;
                DrawButtonBox(b, skin, small, val ? "ON" : "OFF", bx0, by0, bx1, by1, active: val, hot: _hoverSettingsBtn == i * 10);
            }
            else if (row.Kind == SettingsItemKind.Prio || row.Kind == SettingsItemKind.DevPrio)
            {
                int mode = row.Kind == SettingsItemKind.DevPrio ? WorkshopKnobs.DevPriority.V : WorkshopKnobs.Priority.V;
                SettingsPrioBtnRect(i, 0, out float p0x0, out float p0x1, out float p0y0, out float p0y1);
                SettingsPrioBtnRect(i, 1, out float p1x0, out float p1x1, out float p1y0, out float p1y1);
                string l0 = row.Kind == SettingsItemKind.DevPrio ? "Dev root wins" : "Local wins";
                string l1 = row.Kind == SettingsItemKind.DevPrio ? "Dev pkgs win" : "Mods win";
                DrawButtonBox(b, skin, small, l0, p0x0, p0y0, p0x1, p0y1, active: mode != 1, hot: _hoverSettingsBtn == i * 10);
                DrawButtonBox(b, skin, small, l1, p1x0, p1y0, p1x1, p1y1, active: mode == 1, hot: _hoverSettingsBtn == i * 10 + 1);
                textClip = p0x0 - 0.6f * Em;
            }
            else if (row.Kind == SettingsItemKind.PathEditor)
            {
                SettingsPathInputRect(out float ix0, out float ix1, out float iy0, out float iy1);
                if (!DrawArt(skin, NativeChrome.Edit, ix0, iy0, ix1, iy1))
                    Fill(b, ix0, iy0, ix1, iy1, Role.Input);
                Outline(b, ix0, iy0, ix1, iy1, _settingsPathFocused ? Role.Accent2 : Role.Frame2);

                float tBase = iy0 + (iy1 - iy0 - SmallLh) * 0.5f + small.Ascent;
                float tLeft = ix0 + 0.45f * Em;
                float tClip = ix1 - 0.35f * Em;
                if (string.IsNullOrEmpty(_settingsPathInput) && !_settingsPathFocused)
                {
                    DrawText(b, small, HintSettingsPath, tLeft, tBase, Role.Tx3, tClip);
                }
                else
                {
                    int from = UiText.TailFrom(small, _settingsPathInput, MathF.Max(Em, tClip - tLeft - 2f));
                    float tend = UiText.DrawTyped(b, small, _settingsPathInput, from, tLeft, tBase, Theme.Rgb(Role.Tx), tClip);
                    if (_settingsPathFocused)
                        Fill(b, tend + 1f, iy0 + 0.22f * Em, tend + 2.5f, iy1 - 0.22f * Em, Role.Hi);
                }

                SettingsPathBtnRect(0, out float b0x0, out float b0x1, out float b0y0, out float b0y1);
                SettingsPathBtnRect(1, out float b1x0, out float b1x1, out float b1y0, out float b1y1);
                SettingsPathBtnRect(2, out float b2x0, out float b2x1, out float b2y0, out float b2y1);
                DrawButtonBox(b, skin, small, "Paste", b0x0, b0y0, b0x1, b0y1, active: false, hot: _hoverSettingsBtn == 100);
                bool modified = !string.Equals(_settingsPathInput.Trim(), WorkshopKnobs.UiPath(), StringComparison.Ordinal);
                DrawButtonBox(b, skin, small, "Apply", b1x0, b1y0, b1x1, b1y1, active: modified, hot: _hoverSettingsBtn == 101);
                DrawButtonBox(b, skin, small, "Clear", b2x0, b2y0, b2x1, b2y1, active: false, hot: _hoverSettingsBtn == 102);
                textClip = right - 0.3f * Em;
                if (WorkshopKnobs.UiPathPending())
                {
                    float rw = UiText.Measure(small, "Restart required") + 0.6f * Em;
                    float rx1 = right - 0.3f * Em;
                    float rx0 = rx1 - rw;
                    float ry0 = sy0 + 0.32f * Em;
                    float ry1 = ry0 + SmallLh + 0.25f * Em;
                    Fill(b, rx0, ry0, rx1, ry1, Role.StripBg);
                    Outline(b, rx0, ry0, rx1, ry1, Role.Warn);
                    DrawText(b, small, "Restart required", rx0 + 0.3f * Em, ry0 + 0.1f * Em + small.Ascent, Role.Warn, rx1);
                    textClip = rx0 - 0.5f * Em;
                }
            }
            else if (row.Kind == SettingsItemKind.Reset)
            {
                SettingsResetRect(out float rx0, out float rx1, out float ry0, out float ry1);
                bool armed = SettingsResetArmedNow;
                DrawButtonBox(b, skin, small, armed ? "Confirm Reset?" : "Reset Defaults", rx0, ry0, rx1, ry1,
                    active: false, hot: _hoverSettingsBtn == 120, warnBorder: armed);
                textClip = rx0 - 0.6f * Em;
            }

            float titleY = sy0 + 0.38f * Em + body.Ascent;
            float subY = sy0 + 0.42f * Em + BodyLh + small.Ascent;
            DrawText(b, body, row.Title, left, titleY, Role.Hi, textClip);
            DrawText(b, small, row.Subtitle, left, subY, Role.Tx2, textClip);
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
            _settingsPathFocused = true;
            _searchFocused = false;
            _renaming = false;
            _creatingProfile = false;
            _creatingSep = false;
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
                        OnTestToast?.Invoke();
                        return;
                    }
                }
                SettingsRowToggleRect(i, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1))
                {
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
            switch (s)
            {
                case 0:
                    string clip = (OnReadClipboard?.Invoke() ?? "").Trim();
                    if (!string.IsNullOrEmpty(clip))
                    {
                        _settingsPathInput = clip.Length > 260 ? clip.Substring(0, 260) : clip;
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
                WorkshopKnobs.G.Reset();
                _settingsPathInput = WorkshopKnobs.UiPath();
                HudToast.Push("Mod Settings Reset", "Restored workshop.* knobs to defaults", ToastKind.Info);
                Relayout();
            }
        }
    }

    private void CommitSettingsPath()
    {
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
        if (View != ManagerView.Settings || _dragging || !FullCol.Contains(mx, my)) return;

        for (int i = 0; i < SettingsRows.Length; i++)
        {
            SettingsRowDef row = SettingsRows[i];
            if (row.Kind == SettingsItemKind.Toggle || row.Kind == SettingsItemKind.ToggleWithTest)
            {
                if (row.Kind == SettingsItemKind.ToggleWithTest)
                {
                    SettingsTestToastRect(out float tx0, out float tx1, out float ty0, out float ty1);
                    if (In(mx, my, tx0, tx1, ty0, ty1)) { _hoverSettingsBtn = i * 10 + 1; return; }
                }
                SettingsRowToggleRect(i, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1)) { _hoverSettingsBtn = i * 10; return; }
            }
            else if (row.Kind == SettingsItemKind.Prio || row.Kind == SettingsItemKind.DevPrio)
            {
                for (int s = 0; s < 2; s++)
                {
                    SettingsPrioBtnRect(i, s, out float px0, out float px1, out float py0, out float py1);
                    if (In(mx, my, px0, px1, py0, py1)) { _hoverSettingsBtn = i * 10 + s; return; }
                }
            }
        }

        for (int s = 0; s < 3; s++)
        {
            SettingsPathBtnRect(s, out float bx0, out float bx1, out float by0, out float by1);
            if (In(mx, my, bx0, bx1, by0, by1)) { _hoverSettingsBtn = 100 + s; return; }
        }

        SettingsResetRect(out float rsx0, out float rsx1, out float rsy0, out float rsy1);
        if (In(mx, my, rsx0, rsx1, rsy0, rsy1))
            _hoverSettingsBtn = 120;
    }
}
