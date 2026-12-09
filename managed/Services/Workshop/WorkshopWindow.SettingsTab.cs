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
        Stepper = 7,
    }

    private readonly record struct SettingsRowDef(int Id, SettingsItemKind Kind, string Title, string Subtitle);

    private enum SettingsRowTone : byte
    {
        Normal = 0,
        Grey = 1,
        Red = 2,
    }

    private const int RowSecCore = 0;
    private const int RowEnabled = 1;
    private const int RowRecursive = 2;
    private const int RowPriority = 3;
    private const int RowDevPriority = 4;
    private const int RowSecDev = 5;
    private const int RowDevWatch = 6;
    private const int RowDevReloadToast = 7;
    private const int RowSecSteam = 8;
    private const int RowMetadata = 9;
    private const int RowPath = 10;
    private const int RowSecAppearance = 11;
    private const int RowScale = 12;
    private const int RowOpacity = 13;
    private const int RowSecMaint = 14;
    private const int RowReset = 15;

    private const uint ErrorRgb = 0xEB4D47u; // not-an-offset: 24-bit RGB color
    private const string HintSettingsPath = "Auto-discover (or paste Steam root / steamapps / 704450 path)...";

    private readonly string[][] _settingsSubLines = new string[SettingsRows.Length][];
    private readonly string[][] _settingsNoteLines = new string[SettingsRows.Length][];
    private readonly float[] _settingsRowHeights = new float[SettingsRows.Length];
    private ulong _settingsStateSig;
    private float _cachedScaleVal = float.NaN;
    private string _cachedScaleStr = "1.00x";
    private float _cachedOpacityVal = float.NaN;
    private string _cachedOpacityStr = "97%";

    private static readonly SettingsRowDef[] SettingsRows =
    {
        new(RowSecCore, SettingsItemKind.Section, "CORE MOD MANAGER", ""),
        new(RowEnabled, SettingsItemKind.Toggle, "Enable CX Mod & Asset Manager",
            "Mounts Steam Workshop, override/, mods/, development/, and linked folders. Changes take effect on restart."),
        new(RowRecursive, SettingsItemKind.Toggle, "Scan nested asset subfolders",
            "Indexes files inside nested subfolders of mod packages and git repos (ignores .git)."),
        new(RowPriority, SettingsItemKind.Prio, "Workshop/Mods vs local override",
            "Controls whether loose files in local override/ or Override packages win overlapping files."),
        new(RowDevPriority, SettingsItemKind.DevPrio, "Dev packages vs development/ root",
            "Controls whether loose files in development/ or managed Dev packages win conflicts."),
        new(RowSecDev, SettingsItemKind.Section, "DEVELOPMENT & HOT-RELOAD", ""),
        new(RowDevWatch, SettingsItemKind.Toggle, "Live hot-reload in development/ & linked Dev folders",
            "Automatically detects edited textures, materials, shaders (.shd), models, fonts, and 2DAs in Dev packages."),
        new(RowDevReloadToast, SettingsItemKind.ToggleWithTest, "Show HUD toast on asset hot-reload",
            "Shows a brief HUD notice whenever Development assets are hot-reloaded."),
        new(RowSecSteam, SettingsItemKind.Section, "STEAM WORKSHOP & PATHS", ""),
        new(RowMetadata, SettingsItemKind.Toggle, "Fetch Steam Workshop names",
            "Fetches mod titles and descriptions from the Steam Workshop web API for Workshop items not yet cached in cx-mods.cfg."),
        new(RowPath, SettingsItemKind.PathEditor, "Custom Steam Workshop folder",
            "Optional path to a Steam root, steamapps folder, or workshop content/704450 folder. Leave blank for automatic discovery."),
        new(RowSecAppearance, SettingsItemKind.Section, "WINDOW APPEARANCE", ""),
        new(RowScale, SettingsItemKind.Stepper, "Window scale",
            "Scales the Mod & Asset Manager window relative to the game's UI scale."),
        new(RowOpacity, SettingsItemKind.Stepper, "Background opacity",
            "Background opacity of the Mod & Asset Manager window."),
        new(RowSecMaint, SettingsItemKind.Section, "MAINTENANCE", ""),
        new(RowReset, SettingsItemKind.Reset, "Reset Mod Settings to Defaults",
            "Restores user & advanced workshop.* settings in cx.cfg to their defaults (click twice to confirm)."),
    };

    internal static int SettingsRowCount => SettingsRows.Length;

    internal static Knob? SettingsKnob(int rowIdx) => rowIdx switch
    {
        RowEnabled => WorkshopKnobs.Enabled,
        RowRecursive => WorkshopKnobs.Recursive,
        RowPriority => WorkshopKnobs.Priority,
        RowDevPriority => WorkshopKnobs.DevPriority,
        RowDevWatch => WorkshopKnobs.DevWatch,
        RowDevReloadToast => WorkshopKnobs.DevReloadToast,
        RowMetadata => WorkshopKnobs.Metadata,
        RowPath => WorkshopKnobs.Path,
        RowScale => WorkshopKnobs.Scale,
        RowOpacity => WorkshopKnobs.Opacity,
        _ => null,
    };

    private static (string L0, string L1) SettingsPrioLabels(SettingsItemKind kind)
    {
        Knob<int> k = kind == SettingsItemKind.DevPrio ? WorkshopKnobs.DevPriority : WorkshopKnobs.Priority;
        string d0 = kind == SettingsItemKind.DevPrio ? "Below development/ root" : "Below local override";
        string d1 = kind == SettingsItemKind.DevPrio ? "Above development/ root" : "Above local override (stock)";
        string l0 = k.Choices.Length > 0 && !string.IsNullOrEmpty(k.Choices[0]) ? k.Choices[0] : d0;
        string l1 = k.Choices.Length > 1 && !string.IsNullOrEmpty(k.Choices[1]) ? k.Choices[1] : d1;
        return (l0, l1);
    }

    private static string SettingsRowTitle(int rowIdx)
        => SettingsKnob(rowIdx)?.Label ?? SettingsRows[rowIdx].Title;

    private static string SettingsRowHelp(int rowIdx)
    {
        Knob? k = SettingsKnob(rowIdx);
        return k != null && !string.IsNullOrEmpty(k.Help) ? k.Help : SettingsRows[rowIdx].Subtitle;
    }

    private bool KnobEditable(Knob k)
        => !k.Enforced
        && !k.Disabled
        && !(ReferenceEquals(k, WorkshopKnobs.Metadata) && !WorkshopSteamApi.HttpsAvailable)
        && (ReferenceEquals(k, WorkshopKnobs.Enabled)
            || ReferenceEquals(k, WorkshopKnobs.Scale)
            || ReferenceEquals(k, WorkshopKnobs.Opacity)
            || (WorkshopKnobs.UiEnabled() && (_snap.EnabledBoot || k.Effect != Effect.Live)));

    private string KnobDisabledReason(Knob k)
    {
        if (k.Enforced) return "Held by server";
        if (k.Disabled) return "Unavailable";
        if (ReferenceEquals(k, WorkshopKnobs.Metadata) && !WorkshopSteamApi.HttpsAvailable)
            return "Unavailable on this device: no system OpenSSL (libssl.so.3 / libssl.so.1.1)";
        if (!ReferenceEquals(k, WorkshopKnobs.Enabled))
        {
            if (!WorkshopKnobs.UiEnabled()) return "Inactive while CX Mod & Asset Manager is off";
            if (!_snap.EnabledBoot && k.Effect == Effect.Live)
                return "Restart client after enabling Mod & Asset Manager to apply live changes";
        }
        return "";
    }

    private bool SettingsRowState(int rowIdx, out SettingsRowTone tone, out string? note)
    {
        Knob? k = SettingsKnob(rowIdx);
        if (k == null)
        {
            tone = SettingsRowTone.Normal;
            note = null;
            return false;
        }
        if (!KnobEditable(k))
        {
            tone = ReferenceEquals(k, WorkshopKnobs.Metadata) && !k.Enforced && !k.Disabled && !WorkshopSteamApi.HttpsAvailable
                ? SettingsRowTone.Red
                : SettingsRowTone.Grey;
            note = KnobDisabledReason(k);
            return true;
        }
        if (rowIdx == RowDevWatch && !CX.Alloy.Renderer.On)
        {
            tone = SettingsRowTone.Normal;
            note = "Alloy renderer off: textures, fonts & 2DAs reload live (shaders/materials/models need Alloy)";
            return false;
        }
        tone = SettingsRowTone.Normal;
        note = null;
        return false;
    }

    internal bool SettingsRowStatusForCheck(int rowIdx, out byte tone, out bool editable, out string? note)
    {
        bool locked = SettingsRowState(rowIdx, out SettingsRowTone t, out note);
        tone = (byte)t;
        editable = !locked;
        return locked;
    }

    private ulong ComputeSettingsStateSig()
    {
        ulong sig = 0;
        for (int i = 0; i < SettingsRows.Length; i++)
        {
            _ = SettingsRowState(i, out SettingsRowTone tone, out string? note);
            ulong bits = (ulong)tone | (!string.IsNullOrEmpty(note) ? 4UL : 0UL);
            sig |= bits << (i * 3);
        }
        return sig;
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
                (string l0, string l1) = SettingsPrioLabels(row.Kind);
                float w0 = (Small != null ? UiText.Measure(Small, l0) : 9.5f * Em) + 1.0f * Em;
                float w1 = (Small != null ? UiText.Measure(Small, l1) : 10.5f * Em) + 1.0f * Em;
                return btnRight - w1 - 1f - w0;
            }
            case SettingsItemKind.Stepper:
                return btnRight - 10.6f * Em;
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
        _settingsStateSig = ComputeSettingsStateSig();
        // Reserve FullCol.Width unconditionally before wrapping: ContentH is assigned at the end of this method.
        float right = FullCol.X + FullCol.W - FullCol.Width - 0.35f * Em;
        float left = FullCol.X + 0.65f * Em;
        float h = 0.4f * Em;
        for (int i = 0; i < SettingsRows.Length; i++)
        {
            SettingsRowDef row = SettingsRows[i];
            if (row.Kind == SettingsItemKind.Section)
            {
                _settingsSubLines[i] = Array.Empty<string>();
                _settingsNoteLines[i] = Array.Empty<string>();
                _settingsRowHeights[i] = SettingsRowHeight(row.Kind);
            }
            else
            {
                float maxSubW = row.Kind == SettingsItemKind.PathEditor
                    ? MathF.Max(8f * Em, right - left - 0.8f * Em)
                    : MathF.Max(8f * Em, SettingsControlLeftX(i, right) - 0.6f * Em - left);
                string[] lines = WordWrap(Small, SettingsRowHelp(i), maxSubW);
                _settingsSubLines[i] = lines;
                _ = SettingsRowState(i, out _, out string? note);
                float maxNoteW = MathF.Max(8f * Em, right - left - 0.8f * Em);
                string[] noteLines = !string.IsNullOrEmpty(note) ? WordWrap(Small, note, maxNoteW) : Array.Empty<string>();
                _settingsNoteLines[i] = noteLines;
                float extra = noteLines.Length > 0 ? noteLines.Length * SmallLh + 0.15f * Em : 0f;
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

    internal void SettingsDotRect(int rowIdx, out float x0, out float x1, out float y0, out float y1)
    {
        SettingsRowBounds(rowIdx, out float sy0, out _);
        float ascent = Body != null ? Body.Ascent : Em * 0.8f;
        float cy = sy0 + 0.38f * Em + ascent * 0.55f;
        x0 = FullCol.X + 0.04f * Em;
        x1 = FullCol.X + 0.60f * Em;
        y0 = cy - 0.38f * Em;
        y1 = cy + 0.38f * Em;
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
        SettingsRowToggleRect(RowDevReloadToast, out float togX0, out _, out y0, out y1);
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
        (string l0, string l1) = SettingsPrioLabels(SettingsRows[rowIdx].Kind);
        float w0 = (Small != null ? UiText.Measure(Small, l0) : 9.5f * Em) + 1.0f * Em;
        float w1 = (Small != null ? UiText.Measure(Small, l1) : 10.5f * Em) + 1.0f * Em;
        if (optIdx == 1) { x1 = right; x0 = x1 - w1; }
        else { x1 = right - w1 - 1f; x0 = x1 - w0; }
    }

    internal void SettingsPathBtnRect(int slot, out float x0, out float x1, out float y0, out float y1)
    {
        SettingsRowBounds(RowPath, out _, out float ry1);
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

    internal void SettingsStepperRects(int rowIdx, out float decX0, out float decX1, out float barX0, out float barX1,
                                       out float incX0, out float incX1, out float y0, out float y1)
    {
        SettingsRowBounds(rowIdx, out float ry0, out float ry1);
        float right = RowContentRight(FullCol) - 0.3f * Em;
        float h = 1.65f * Em;
        float btnW = 2.0f * Em;
        float gap = 0.25f * Em;
        y0 = ry0 + (ry1 - ry0 - h) * 0.5f;
        y1 = y0 + h;
        incX1 = right;
        incX0 = incX1 - btnW;
        barX1 = incX0 - gap;
        barX0 = barX1 - 6.1f * Em;
        decX1 = barX0 - gap;
        decX0 = decX1 - btnW;
    }

    private string SettingsStepperLabel(int rowIdx)
    {
        if (rowIdx == RowScale)
        {
            float v = WorkshopKnobs.Scale.V;
            if (v != _cachedScaleVal)
            {
                _cachedScaleVal = v;
                _cachedScaleStr = v.ToString("0.00", System.Globalization.CultureInfo.InvariantCulture) + "x";
            }
            return _cachedScaleStr;
        }
        float op = WorkshopKnobs.Opacity.V;
        if (op != _cachedOpacityVal)
        {
            _cachedOpacityVal = op;
            _cachedOpacityStr = ((int)(op * 100f + 0.5f)).ToString(System.Globalization.CultureInfo.InvariantCulture) + "%";
        }
        return _cachedOpacityStr;
    }

    internal void SettingsResetRect(out float x0, out float x1, out float y0, out float y1)
    {
        SettingsRowBounds(RowReset, out float ry0, out float ry1);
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
        if (ComputeSettingsStateSig() != _settingsStateSig)
            RebuildSettingsTab();

        if (skin == null)
        {
            Fill(b, FullCol.X, FullCol.Y, FullCol.X + FullCol.W, FullCol.Y + FullCol.H, Role.ListBg, BgAlpha);
            PanelChrome.Bevel(b, FullCol.X, FullCol.Y, FullCol.X + FullCol.W, FullCol.Y + FullCol.H, raised: false, BgAlpha);
        }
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
            bool disabled = SettingsRowState(i, out SettingsRowTone tone, out string? note);
            float alpha = disabled ? (tone == SettingsRowTone.Red ? 0.55f : 0.45f) : 1f;

            if (k != null && !k.IsDefault)
            {
                SettingsDotRect(i, out float dx0, out float dx1, out float dy0, out float dy1);
                if (!disabled && _hoverSettingsBtn == 200 + i)
                {
                    Fill(b, dx0, dy0, dx1, dy1, Role.NavOn, alpha);
                    Outline(b, dx0, dy0, dx1, dy1, Role.Accent2, alpha);
                    float gw = UiText.Measure(small, KnobPanel.ResetGlyph);
                    DrawText(b, small, KnobPanel.ResetGlyph, (dx0 + dx1 - gw) * 0.5f, (dy0 + dy1 - SmallLh) * 0.5f + small.Ascent, Role.Hi, dx1, alpha);
                }
                else
                {
                    float dotS = 0.28f * Em;
                    float cx = (dx0 + dx1) * 0.5f;
                    float cy = (dy0 + dy1) * 0.5f;
                    Fill(b, cx - dotS * 0.5f, cy - dotS * 0.5f, cx + dotS * 0.5f, cy + dotS * 0.5f, Role.Accent2, alpha);
                }
            }

            float titleClip = right - 12f * Em;
            float subClip = right - 0.3f * Em;
            if (row.Kind == SettingsItemKind.Toggle || row.Kind == SettingsItemKind.ToggleWithTest)
            {
                bool val = i switch
                {
                    RowEnabled => WorkshopKnobs.UiEnabled(),
                    RowRecursive => WorkshopKnobs.Recursive.V,
                    RowDevWatch => WorkshopKnobs.DevWatch.V,
                    RowDevReloadToast => WorkshopKnobs.DevReloadToast.V,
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
                if (tone == SettingsRowTone.Red)
                    PanelChrome.Outline(b, bx0, by0, bx1, by1, ErrorRgb, 0.95f);
            }
            else if (row.Kind == SettingsItemKind.Prio || row.Kind == SettingsItemKind.DevPrio)
            {
                int mode = row.Kind == SettingsItemKind.DevPrio ? WorkshopKnobs.DevPriority.V : WorkshopKnobs.Priority.V;
                SettingsPrioBtnRect(i, 0, out float p0x0, out float p0x1, out float p0y0, out float p0y1);
                SettingsPrioBtnRect(i, 1, out float p1x0, out float p1x1, out float p1y0, out float p1y1);
                (string l0, string l1) = SettingsPrioLabels(row.Kind);
                DrawButtonBox(b, rowArt, small, l0, p0x0, p0y0, p0x1, p0y1, active: mode != 1, hot: !disabled && _hoverSettingsBtn == i * 10, alpha: alpha);
                DrawButtonBox(b, rowArt, small, l1, p1x0, p1y0, p1x1, p1y1, active: mode == 1, hot: !disabled && _hoverSettingsBtn == i * 10 + 1, alpha: alpha);
                titleClip = subClip = p0x0 - 0.6f * Em;
            }
            else if (row.Kind == SettingsItemKind.PathEditor)
            {
                SettingsPathInputRect(out float ix0, out float ix1, out float iy0, out float iy1);
                if (!DrawArt(rowArt, NativeChrome.Edit, ix0, iy0, ix1, iy1, alpha))
                {
                    Fill(b, ix0, iy0, ix1, iy1, Role.Input, alpha);
                    PanelChrome.Bevel(b, ix0, iy0, ix1, iy1, raised: false, alpha);
                }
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
            else if (row.Kind == SettingsItemKind.Stepper && k is Knob<float> kf)
            {
                SettingsStepperRects(i, out float dx0, out float dx1, out float bx0, out float bx1, out float ix0, out float ix1, out float by0, out float by1);
                DrawButtonBox(b, rowArt, small, "-", dx0, by0, dx1, by1, active: false, hot: !disabled && _hoverSettingsBtn == i * 10, alpha: alpha);
                DrawButtonBox(b, rowArt, small, "+", ix0, by0, ix1, by1, active: false, hot: !disabled && _hoverSettingsBtn == i * 10 + 2, alpha: alpha);
                if (!DrawArt(rowArt, NativeChrome.Edit, bx0, by0, bx1, by1, alpha))
                {
                    Fill(b, bx0, by0, bx1, by1, Role.Input, alpha);
                    PanelChrome.Bevel(b, bx0, by0, bx1, by1, raised: false, alpha);
                }
                float frac = kf.Max > kf.Min ? Math.Clamp((kf.V - kf.Min) / (kf.Max - kf.Min), 0f, 1f) : 0f;
                float fillRight = bx0 + 2f + MathF.Max(0f, bx1 - bx0 - 4f) * frac;
                if (fillRight > bx0 + 2f)
                    Fill(b, bx0 + 2f, by0 + 2f, fillRight, by1 - 2f, Role.Accent, 0.45f * alpha);
                Outline(b, bx0, by0, bx1, by1, !disabled && _hoverSettingsBtn == i * 10 + 1 ? Role.Accent2 : Role.Frame2, alpha);
                string lbl = SettingsStepperLabel(i);
                float lw = UiText.Measure(small, lbl);
                DrawText(b, small, lbl, bx0 + (bx1 - bx0 - lw) * 0.5f, by0 + (by1 - by0 - SmallLh) * 0.5f + small.Ascent, Role.Hi, bx1 - 2f, alpha);
                titleClip = subClip = dx0 - 0.6f * Em;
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
            string[]? noteLines = _settingsNoteLines[i];
            if (noteLines != null && noteLines.Length > 0)
            {
                float noteRight = right - 0.3f * Em;
                for (int n = 0; n < noteLines.Length; n++)
                {
                    if (tone == SettingsRowTone.Red)
                        UiText.Draw(b, small, noteLines[n], left, curSubY + small.Ascent, ErrorRgb, noteRight, 0.95f);
                    else if (tone == SettingsRowTone.Grey)
                        DrawText(b, small, noteLines[n], left, curSubY + small.Ascent, Role.Warn, noteRight, 0.85f);
                    else
                        DrawText(b, small, noteLines[n], left, curSubY + small.Ascent, Role.Tx2, noteRight, 0.9f);
                    curSubY += SmallLh;
                }
            }
            else if (!string.IsNullOrEmpty(note))
            {
                float noteRight = right - 0.3f * Em;
                if (tone == SettingsRowTone.Red)
                    UiText.Draw(b, small, note, left, curSubY + small.Ascent, ErrorRgb, noteRight, 0.95f);
                else if (tone == SettingsRowTone.Grey)
                    DrawText(b, small, note, left, curSubY + small.Ascent, Role.Warn, noteRight, 0.85f);
                else
                    DrawText(b, small, note, left, curSubY + small.Ascent, Role.Tx2, noteRight, 0.9f);
            }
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
            if (SettingsRowState(RowPath, out _, out _))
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
            Knob? k = SettingsKnob(i);
            if (k == null || k.IsDefault) continue;
            SettingsDotRect(i, out float dx0, out float dx1, out float dy0, out float dy1);
            if (!In(mx, my, dx0, dx1, dy0, dy1)) continue;
            if (SettingsRowState(i, out _, out _)) return;
            UiSound.PlayButton();
            k.Reset();
            if (i == RowPath) _settingsPathInput = WorkshopKnobs.UiPath();
            Relayout();
            return;
        }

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
                        if (SettingsRowState(i, out _, out _)) return;
                        UiSound.PlayButton();
                        OnTestToast?.Invoke();
                        return;
                    }
                }
                SettingsRowToggleRect(i, out float bx0, out float bx1, out float by0, out float by1);
                if (In(mx, my, bx0, bx1, by0, by1))
                {
                    if (SettingsRowState(i, out _, out _)) return;
                    UiSound.PlayCheck();
                    switch (i)
                    {
                        case RowEnabled: WorkshopKnobs.Enabled.Set(!WorkshopKnobs.UiEnabled()); break;
                        case RowRecursive: WorkshopKnobs.Recursive.Set(!WorkshopKnobs.Recursive.V); break;
                        case RowDevWatch: WorkshopKnobs.DevWatch.Set(!WorkshopKnobs.DevWatch.V); break;
                        case RowDevReloadToast: WorkshopKnobs.DevReloadToast.Set(!WorkshopKnobs.DevReloadToast.V); break;
                        case RowMetadata: WorkshopKnobs.Metadata.Set(!WorkshopKnobs.Metadata.V); break;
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
                    if (SettingsRowState(i, out _, out _)) return;
                    UiSound.PlayButton();
                    if (row.Kind == SettingsItemKind.Prio) WorkshopKnobs.Priority.Set(s);
                    else WorkshopKnobs.DevPriority.Set(s);
                    Relayout();
                    return;
                }
            }
            else if (row.Kind == SettingsItemKind.Stepper && SettingsKnob(i) is Knob<float> kf)
            {
                SettingsStepperRects(i, out float dx0, out float dx1, out float bx0, out float bx1, out float incX0, out float incX1, out float by0, out float by1);
                if (In(mx, my, dx0, dx1, by0, by1))
                {
                    if (SettingsRowState(i, out _, out _)) return;
                    UiSound.PlayButton();
                    float step = kf.Step > 0f ? kf.Step : 0.05f;
                    float next = MathF.Round((kf.V - step) / step) * step;
                    kf.Set(Math.Clamp(next, kf.Min, kf.Max));
                    Relayout();
                    return;
                }
                if (In(mx, my, incX0, incX1, by0, by1))
                {
                    if (SettingsRowState(i, out _, out _)) return;
                    UiSound.PlayButton();
                    float step = kf.Step > 0f ? kf.Step : 0.05f;
                    float next = MathF.Round((kf.V + step) / step) * step;
                    kf.Set(Math.Clamp(next, kf.Min, kf.Max));
                    Relayout();
                    return;
                }
                if (In(mx, my, bx0, bx1, by0, by1))
                {
                    if (SettingsRowState(i, out _, out _)) return;
                    UiSound.PlayButton();
                    float t = bx1 > bx0 ? Math.Clamp((mx - bx0) / (bx1 - bx0), 0f, 1f) : 0f;
                    float step = kf.Step > 0f ? kf.Step : 0.05f;
                    float raw = kf.Min + t * (kf.Max - kf.Min);
                    float next = MathF.Round(raw / step) * step;
                    kf.Set(Math.Clamp(next, kf.Min, kf.Max));
                    Relayout();
                    return;
                }
            }
        }

        for (int s = 0; s < 3; s++)
        {
            SettingsPathBtnRect(s, out float bx0, out float bx1, out float by0, out float by1);
            if (!In(mx, my, bx0, bx1, by0, by1)) continue;
            if (SettingsRowState(RowPath, out _, out _)) return;
            UiSound.PlayButton();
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
            UiSound.PlayButton();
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
        if (SettingsRowState(RowPath, out _, out _))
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
            bool disabled = SettingsRowState(i, out _, out string? reason);
            Knob? k = SettingsKnob(i);
            if (!disabled && k != null && !k.IsDefault)
            {
                SettingsDotRect(i, out float dx0, out float dx1, out float dy0, out float dy1);
                if (In(mx, my, dx0, dx1, dy0, dy1))
                {
                    _hoverSettingsBtn = 200 + i;
                    Tip.Hover(k, ReferenceEquals(Tip.Key, k) ? Tip.Text : KnobPanel.ResetTip(k), dx0, dy0, dy1);
                    return;
                }
            }
            object tipKey = (object?)k ?? row.Title;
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
            else if (row.Kind == SettingsItemKind.Stepper)
            {
                SettingsStepperRects(i, out float dx0, out float dx1, out float bx0, out float bx1, out float incX0, out float incX1, out float by0, out float by1);
                if (In(mx, my, dx0, dx1, by0, by1))
                {
                    if (disabled && !string.IsNullOrEmpty(reason)) Tip.Hover(tipKey, reason, dx0, by0, by1);
                    else { _hoverSettingsBtn = i * 10; Tip.Leave(); }
                    return;
                }
                if (In(mx, my, bx0, bx1, by0, by1))
                {
                    if (disabled && !string.IsNullOrEmpty(reason)) Tip.Hover(tipKey, reason, bx0, by0, by1);
                    else { _hoverSettingsBtn = i * 10 + 1; Tip.Leave(); }
                    return;
                }
                if (In(mx, my, incX0, incX1, by0, by1))
                {
                    if (disabled && !string.IsNullOrEmpty(reason)) Tip.Hover(tipKey, reason, incX0, by0, by1);
                    else { _hoverSettingsBtn = i * 10 + 2; Tip.Leave(); }
                    return;
                }
            }
        }

        bool pathDisabled = SettingsRowState(RowPath, out _, out string? pathReason);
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
