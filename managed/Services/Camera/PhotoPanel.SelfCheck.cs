using System;
using System.Collections.Generic;
using System.IO;
using CX.Alloy;
using CX.Framework;

namespace CX.Services.Camera;

internal static unsafe partial class PhotoPanel
{
    /// <summary>Off-device proof of the toolset: the generated table the Sky tab draws reads whole and in the shape
    /// the drawing assumes (every row a field the block holds, its row and component fitting a slider's id, ranged, the sections contiguous, each feature's amount
    /// first, the global section last), the scene's ranges, the rect at 1280x720 and at 4K with UI scale, nothing
    /// taking the pointer while photo mode is off, and where "Copy as 2DA row" falls back to.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "PhotoPanel.SelfCheck");
        uint n = RustHost.cxrs_photo_ui_count(), fields = RustHost.cxrs_photo_field_count();
        check.Expect(n > 0 && fields >= n && n < 1u << (24 - ElementBits), $"the Sky tab's table has rows ({n}) over the schema's fields ({fields}), few enough for a slider's id");

        bool rowsOk = true, ranged = true, contiguous = true, amountFirst = true, named = true;
        string badRow = "";
        uint lastGroup = uint.MaxValue;
        var seen = new HashSet<uint>();
        var fieldsSeen = new HashSet<uint>();
        bool first = false;
        string lastTitle = "";
        for (uint i = 0; i < n; i++)
        {
            RustHost.PhotoUiRow r;
            if (RustHost.cxrs_photo_ui_row(i, &r) == 0) { rowsOk = false; badRow = $"row {i} unread"; break; }
            bool shape = r.Kind switch
            {
                0 or 1 => r.Width == 1,
                2 => r.Width == 3,
                3 => r.Width is >= 2 and <= 4,
                4 => r.Width is >= 2 and < 1 << ElementBits,
                _ => false,
            };
            if (r.Field >= fields || !shape || r.Offset + r.Width > SkyEngine.BlockFloats || !fieldsSeen.Add(r.Field))
            {
                rowsOk = false;
                badRow = $"row {i}: field {r.Field} kind {r.Kind} width {r.Width} offset {r.Offset}";
            }
            if (!(r.Hi > r.Lo)) ranged = false;
            if (r.Group != lastGroup)
            {
                contiguous &= seen.Add(r.Group);
                lastGroup = r.Group;
                first = true;
                lastTitle = RustHost.PhotoUiText(i, 2);
            }
            else first = false;
            // a section of several features (the planets): each amount leads the rows that carry its name
            if (r.Kind == 0 && !first && !(i + 1 < n && RustHost.PhotoUiText(i + 1, 0).StartsWith(RustHost.PhotoUiText(i, 0) + "_", StringComparison.Ordinal)))
                amountFirst = false;
            if (RustHost.PhotoUiText(i, 0).Length == 0) named = false;
        }
        check.Expect(rowsOk, $"every row is a schema field the block holds, once, shaped as its kind draws it {badRow}");
        check.Expect(ranged, "every row has a range for its slider");
        check.Expect(contiguous, "each section's rows sit together");
        check.Expect(amountFirst, "a feature's amount is its section's first row, or leads the rows named after it");
        check.Expect(named, "every row has a name");
        check.Expect(lastTitle == "Advanced", $"the global section draws last, as Advanced ({lastTitle})");
        RustHost.PhotoUiRow past;
        check.Expect(RustHost.cxrs_photo_ui_row(n, &past) == 0 && RustHost.PhotoUiText(n, 0).Length == 0,
                     "a row past the table is refused");

        // half of an even 0..20 track is 10; tapered it is a quarter, 5; both ends stay the range's
        check.Expect(ValueAt(150f, 0f, 20f, 100f, 200f, false) == 10f && ValueAt(150f, 0f, 20f, 100f, 200f, true) == 5f
                     && ValueAt(0f, 0f, 20f, 100f, 200f, true) == 0f && ValueAt(900f, 0f, 20f, 100f, 200f, true) == 20f,
                     "a tapered row's slider spreads the low end of its range and keeps its ends");
        check.Expect(0.0044f.ToString(ValueFormat(0.0044f), System.Globalization.CultureInfo.InvariantCulture) == "0.0044"
                     && 1.2f.ToString(ValueFormat(1.2f), System.Globalization.CultureInfo.InvariantCulture) == "1.2",
                     "a small value shows the digits a drag moves");

        bool scene = true;
        float* r3 = stackalloc float[3];
        for (uint slot = 0; slot < SceneSlots; slot++)
            scene &= RustHost.cxrs_photo_scene_range(slot, r3) != 0 && r3[0] < r3[1] && r3[2] >= r3[0] && r3[2] <= r3[1];
        check.Expect(scene && RustHost.cxrs_photo_scene_range(SceneSlots, r3) == 0,
                     "every scene slot has a range holding its default, and none past them");

        bool hints = RustHost.PhotoMoonHintText(0).Length == 0 && RustHost.PhotoMoonHintText(HintCodes).Length == 0;
        for (byte code = 1; code < HintCodes; code++) hints &= RustHost.PhotoMoonHintText(code).StartsWith("Selune is on", StringComparison.Ordinal);
        check.Expect(hints, "every Moon hint code below HintCodes has its line, and 0 and past them none");

        foreach ((int vw, int vh, float s) in new[] { (1280, 720, 1f), (1280, 720, 1.5f), (1920, 1080, 1f), (3840, 2160, 2f) })
        {
            float rowH = 26f * s;
            Rect(vw, vh, s, rowH, WidthDefault, HeightDefault, full: true, 0, out float x, out float y, out float w, out float h);
            bool fits = x >= 0f && y >= 0f && x + w <= vw && y + h <= vh && w >= 300f * MathF.Min(s, 1.4f) && h >= rowH * 12f;
            bool docked = vw - (x + w) < 40f * s && vh - (y + h) < 40f * s;
            check.Expect(fits && docked, $"the toolset fits bottom-right at {vw}x{vh} scale {s} ({x},{y} {w}x{h})");
            Rect(vw, vh, s, rowH, WidthDefault, HeightDefault, full: false, 6, out _, out float cy, out _, out float ch);
            check.Expect(ch < h && cy + ch <= vh, $"switched off, the toolset is its header and a line at {vw}x{vh} scale {s}");
        }

        check.Expect(!RustHost.FreeCamActive && !Shown() && !HitTest(1200f, 600f),
                     "with photo mode off the toolset is not shown and takes no pointer");
        string cfgDir = Path.GetDirectoryName(EngineLink.ConfigPath("cx.cfg")) ?? "";
        check.Expect(Path.GetFileName(ExportPath) == ExportFile && Path.GetDirectoryName(ExportPath) == cfgDir,
                     $"Copy as 2DA row falls back to the CX user folder ({ExportPath})");
        check.Expect(Humanize("SKY_NIGHT_ELEV") == "Sky night elev" && Humanize("") == "", "schema names read as labels");
        check.Expect(Humanize("MOON_TINT") == "Selune tint" && Humanize("SKY_MOON_COLOR") == "Sky Selune color"
                     && Humanize("MOONDISC") == "Selune disc", "the moon's fields go by her name");
        check.Expect(Humanize("HCATHA") == "H'Catha" && Humanize("MOON2_COL") == "Selune 2 col"
                     && Humanize("COLORSPRAY_PLACE") == "Color Spray place", "a body's fields start with its name");

        bool names = true;
        foreach (string bad in new[] { "", "../x", "a/b", "nul", new string('x', 41) })
            names &= RustHost.PhotoSavedDo(SavedSave, bad, sure: true, out string why) == 0 && why.Length > 0;
        check.Expect(names, "a name that cannot be a file's saves nothing and says why");
        check.Expect(!OnKey(KeyEscape, 0) && !InTypingBox(0f, 0f), "with nothing typed the toolset takes no key");

        CheckTyping(check);

        CheckStrip(check);
        CheckColor(check);

        log.Info(check.Ok ? "PhotoPanel.SelfCheck: passed" : "PhotoPanel.SelfCheck: FAILED");
    }

    /// <summary>The value boxes: what is typed is read by Rust's rules, one id's kind never runs into another's, and Tab finds the
    /// next value and the one before.</summary>
    private static void CheckTyping(Checker check)
    {
        check.Expect(RustHost.UiTypedNumber("12,5", 0, 20, out double v) == 1 && v == 12.5 && RustHost.UiTypedNumber("99", 0, 24, out v) == 2 && v == 24
                     && RustHost.UiTypedNumber("18:30", 0, 24, out v) == 1 && v == 18.5 && RustHost.UiTypedNumber("x", 0, 1, out _) == 0,
                     "a typed value takes a comma and a clock's hour, stops at its range, and a word is no number");
        int[] kinds = [IdFieldSlider, IdSceneSlider, IdTrack, IdKey, IdColorSlider, IdCurvePoint, IdCompare, IdStrength, IdCurveHandle, IdLens, IdPicture,
                       IdFilmKnob, IdStrip, IdSize];
        var seen = new HashSet<int>();
        bool apart = true;
        foreach (int kind in kinds) apart &= (kind & ~KindMask) == 0 && seen.Add(kind);
        check.Expect(apart, "every kind of drag and value has an id of its own");

        PhotoTypingState t = S.Type;
        int Tabbed(int from, int way)
        {
            (t.From, t.Move, t.Found, t.Prev, t.Want) = (from, way, false, 0, 0);
            (S.ViewTop, S.ViewBottom, S.RowH) = (0f, 100f, 10f);
            for (int id = 1; id <= 3; id++) Pass(id, id * 10f);
            int got = t.Want;
            (t.Move, t.Want) = (0, 0);
            return got;
        }
        check.Expect(Tabbed(1, 1) == 2 && Tabbed(2, 1) == 3 && Tabbed(3, 1) == 0 && Tabbed(3, -1) == 2 && Tabbed(1, -1) == 0,
                     "Tab goes to the next value and Shift+Tab to the one before, and at the ends nowhere");
        bool ordered = S.Order.Length == Tabs && S.TabNames.Length == Tabs && S.TabTips.Length == Tabs;
        for (int tab = 0; tab < Tabs; tab++) ordered &= Array.IndexOf(S.Order, tab) >= 0;
        check.Expect(ordered, "every tab is drawn once, with its name and its tooltip");
    }
}
