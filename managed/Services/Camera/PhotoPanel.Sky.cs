using System;
using System.Globalization;
using System.IO;
using CX.Alloy;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Camera;

/// <summary>The toolset's Sky tab: the look, the scene (the hour, or the sun, moon and stars by hand), the weather, the sky's
/// events, and every field a look sets, in sections drawn from the schema's generated table (<c>cxrs_photo_ui_row</c>), so a new
/// field shows up with no change here. A search and "Changed" cut the lot down to the rows asked for.</summary>
internal static unsafe partial class PhotoPanel
{
    private const int SecScene = 0, SecMoon = 1, SecWeather = 2, SecEvents = 3, SecLens = 4, SecPath = 5, SecView = 6, SecRecord = 7,
                      SecFocus = 8, SecFrame = 9, SecPresets = 10, SecColor = 11, SecCurves = 16, SecStrength = 17, SecCount = 18;

    /// <summary>The Sky tab above its scrolled rows: the look, then the search and "Changed". Where the rows start.</summary>
    private static float SkyTop(VertexBatch b, GlyphAtlas text, GlyphAtlas small, float x0, float cy, float x1)
    {
        (S.ViewTop, S.ViewBottom) = (cy, cy + 3f * S.RowH);
        cy = LookRow(b, text, small, x0, cy, x1);
        float y1 = cy + S.RowH, w = MathF.Round(UiText.Measure(small, "Changed") + 1.6f * S.Pad), cx0 = x1 - w;
        WordBox(b, small, TypeSearch, S.Type.Search, x0, cy, cx0 - S.Gap, "Find a setting");
        if (TextButton(b, UiChrome.FlatOnly, small, "Changed", cx0, cy, x1, y1, S.OnlyChanged, scrolled: false)) S.OnlyChanged = !S.OnlyChanged;
        if (Hot(cx0, cy, x1, y1)) Hover("photo:onlychanged", "Show only what you changed.", cx0, cy, y1);
        return y1 + S.Gap * 0.5f;
    }

    private static void SkyContent(VertexBatch b, GlyphAtlas small, float x0, float vy0, float x1, float vy1)
    {
        float top = BeginColumn(b, S.Scroll, x0, vy0, x1, vy1, out float cx1), cy = top;
        if (S.OnlyChanged || S.Type.Search.Length > 0) cy = Found(b, small, x0, cy, cx1);
        else
        {
            bool free = RustHost.cxrs_photo_place() != 0;
            if (Section(b, small, "Scene", ref S.Open[SecScene], SceneChanged(SceneHour, SceneStars) - SceneChanged(ScenePhase, ScenePhase), x0, ref cy, cx1))
            {
                cy = PlaceRow(b, small, x0, cy, cx1);
                if (!free) cy = SceneSlider(b, small, SceneHour, x0, cy, cx1);
                else
                    for (int slot = SceneSunAz; slot <= SceneStars; slot++)
                        if (slot != ScenePhase) cy = SceneSlider(b, small, slot, x0, cy, cx1);
            }
            if (Section(b, small, "Selune", ref S.Open[SecMoon], SceneChanged(ScenePhase, ScenePhase), x0, ref cy, cx1))
            {
                cy = MoonRow(b, small, x0, cy, cx1);
                cy = SceneSlider(b, small, ScenePhase, x0, cy, cx1);
                cy = HintRow(b, small, x0, cy, cx1);
            }
            if (Section(b, small, "Weather", ref S.Open[SecWeather], SceneChanged(SceneCover, SceneSlots - 1), x0, ref cy, cx1))
            {
                cy = SceneSlider(b, small, SceneCover, x0, cy, cx1);
                cy = SceneSlider(b, small, SceneStorm, x0, cy, cx1);
                cy = TintRow(b, small, x0, cy, cx1);
                for (int c = 0; c < 3; c++) cy = SceneSlider(b, small, SceneTintR + c, x0, cy, cx1, indent: true);
            }
            if (Section(b, small, "Events", ref S.Open[SecEvents], 0, x0, ref cy, cx1)) cy = EventRow(b, small, x0, cy, cx1);
            for (int g = 0; g < S.GroupTitles.Length; g++)
            {
                int changed = 0;
                for (int i = S.GroupStart[g]; i < S.GroupEnd[g]; i++)
                    if (RowTouched(i)) changed++;
                if (!Section(b, small, S.GroupTitles[g], ref S.GroupOpen[g], changed, x0, ref cy, cx1)) continue;
                for (int i = S.GroupStart[g]; i < S.GroupEnd[g]; i++) cy = FieldRows(b, small, i, x0, cy, cx1);
            }
        }
        EndColumn(b, S.Scroll, top, cy);
    }

    private static bool RowTouched(int i) => S.Rows[i].Field < S.Touched.Length && S.Touched[S.Rows[i].Field] != 0;

    private static int SceneChanged(int from, int to)
    {
        int n = 0;
        for (int slot = from; slot <= to; slot++)
            if (S.SceneTouched[slot] != 0) n++;
        return n;
    }

    /// <summary>The rows the search and "Changed" leave, each under its section's name.</summary>
    private static float Found(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        float start = cy;
        bool free = RustHost.cxrs_photo_place() != 0, titled = false;
        for (int slot = 0; slot < SceneSlots; slot++)
        {
            bool placed = slot == SceneHour ? !free : slot is < ScenePhase or SceneStars ? free : true;
            if (!placed || !Asked(S.SceneLabels[slot], S.SceneTips[slot], "Scene", S.SceneTouched[slot] != 0)) continue;
            if (!titled) cy = Title(b, small, "Scene", x0, cy, x1);
            titled = true;
            cy = SceneSlider(b, small, slot, x0, cy, x1);
        }
        for (int g = 0; g < S.GroupTitles.Length; g++)
        {
            titled = false;
            for (int i = S.GroupStart[g]; i < S.GroupEnd[g]; i++)
            {
                if (!Asked(S.Labels[i], S.Tips[i], S.GroupTitles[g], RowTouched(i))) continue;
                if (!titled) cy = Title(b, small, S.GroupTitles[g], x0, cy, x1);
                titled = true;
                cy = FieldRows(b, small, i, x0, cy, x1);
            }
        }
        if (cy > start) return cy;
        string none = S.Type.Search.Length == 0 ? "Nothing changed yet." : S.OnlyChanged ? "You changed nothing by that name." : "Nothing here goes by that name.";
        UiText.Draw(b, small, none, x0, Baseline(small, cy, S.RowH), Tx3, x1);
        return cy + S.RowH;
    }

    /// <summary>Whether the search and "Changed" ask for a row, by its name, its tooltip (which has the 2DA column's name) or its
    /// section.</summary>
    private static bool Asked(string label, string tip, string section, bool touched)
    {
        string find = S.Type.Search.Text;
        return (touched || !S.OnlyChanged)
               && (find.Length == 0 || label.Contains(find, StringComparison.OrdinalIgnoreCase) || tip.Contains(find, StringComparison.OrdinalIgnoreCase)
                   || section.Contains(find, StringComparison.OrdinalIgnoreCase));
    }

    private static float Title(VertexBatch b, GlyphAtlas small, string title, float x0, float cy, float x1)
    {
        if (Visible(cy, cy + S.RowH)) UiText.Draw(b, small, title, x0, Baseline(small, cy, S.RowH), Accent2, x1);
        return cy + S.RowH;
    }

    private static float LookRow(VertexBatch b, GlyphAtlas text, GlyphAtlas small, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1 + S.Gap * 0.5f;
        float labelW = (x1 - x0) * 0.3f;
        UiText.Draw(b, small, "Look", x0, Baseline(small, cy, S.RowH), Tx2, x0 + labelW);
        float bw = S.RowH, ax0 = x0 + labelW, ax1 = x1;
        int n = S.LookIds.Length;
        if (Arrow(b, small, "<", ax0, cy, ax0 + bw, y1)) PickLook(S.LookIdx <= -1 ? n - 1 : S.LookIdx - 1);
        if (Arrow(b, small, ">", ax1 - bw, cy, ax1, y1)) PickLook(S.LookIdx >= n - 1 ? -1 : S.LookIdx + 1);
        string name = S.LookIdx < 0 ? "Server's sky" : S.LookIds[S.LookIdx];
        float nw = UiText.Measure(text, name), mid = (ax0 + bw + ax1 - bw) * 0.5f;
        UiText.Draw(b, text, name, MathF.Round(MathF.Max(ax0 + bw + S.Gap, mid - nw * 0.5f)), Baseline(text, cy, S.RowH), Hi, ax1 - bw);
        if (HotIn(ax0 + bw, cy, ax1 - bw, y1))
        {
            string tip = S.LookIdx < 0 ? "The sky the server sends; your edits draw over it." : S.LookTips[S.LookIdx];
            Hover(tip, tip, ax0 + bw, cy, y1);
        }
        return y1 + S.Gap * 0.5f;
    }

    private static void PickLook(int idx)
    {
        string id = idx < 0 ? "" : S.LookIds[idx];
        if (RustHost.PhotoSetBase(id)) S.LookIdx = idx;
        else Say("That look is not in the loaded file.");
    }

    private static float PlaceRow(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1 + S.Gap * 0.5f;
        bool place = RustHost.cxrs_photo_place() != 0;
        float mid = MathF.Round((x0 + x1) * 0.5f);
        if (TextButton(b, UiChrome.FlatOnly, small, "By hour", x0, cy, mid - S.Gap * 0.5f, y1, !place, scrolled: true))
            RustHost.cxrs_photo_set_place(0);
        if (TextButton(b, UiChrome.FlatOnly, small, "Free placement", mid + S.Gap * 0.5f, cy, x1, y1, place, scrolled: true))
            RustHost.cxrs_photo_set_place(1);
        if (HotIn(x0, cy, x1, y1))
            Hover("photo:place", "By hour places the sun, Selune and the stars as the clock would; free placement puts each " +
                  "where you want it.", x0, cy, y1);
        return y1 + S.Gap * 0.5f;
    }

    /// <summary>The one-shot events: the storm's lightning (a strike of its choosing, a bolt, a sheet, and Hold, which
    /// freezes the strike at its brightest), then a comet.</summary>
    private static float EventRow(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (Visible(cy, y1))
        {
            float q = (x1 - x0 - 3f * S.Gap) / 4f;
            float e1 = MathF.Round(x0 + q), e2 = MathF.Round(x0 + 2f * q + S.Gap), e3 = MathF.Round(x0 + 3f * q + 2f * S.Gap);
            bool hold = RustHost.cxrs_photo_hold() != 0;
            if (TextButton(b, UiChrome.FlatOnly, small, "Strike", x0, cy, e1, y1, false, scrolled: true)) Event(EventFlash);
            if (TextButton(b, UiChrome.FlatOnly, small, "Bolt", e1 + S.Gap, cy, e2, y1, false, scrolled: true)) Event(EventBolt);
            if (TextButton(b, UiChrome.FlatOnly, small, "Sheet", e2 + S.Gap, cy, e3, y1, false, scrolled: true)) Event(EventSheet);
            if (TextButton(b, UiChrome.FlatOnly, small, "Hold", e3 + S.Gap, cy, x1, y1, hold, scrolled: true)) Event(EventHold);
            if (HotIn(x0, cy, x1, y1))
                Hover("photo:lightning", "Lightning from the storm, in the clouds in view (heat lightning on the horizon " +
                      "with no cloud). Strike: the storm's choice. Bolt: to the ground. Sheet: inside the deck. Hold: the " +
                      "strike stays at its brightest, and the storm waits, until Hold again.", x0, cy, y1);
        }
        cy = y1 + S.Gap * 0.5f;
        y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1 + S.Gap * 0.5f;
        if (TextButton(b, UiChrome.FlatOnly, small, "Comet", x0, cy, x1, y1, false, scrolled: true)) Event(EventComet);
        if (HotIn(x0, cy, x1, y1))
            Hover("photo:events", "Comet: a comet crosses the sky.", x0, cy, y1);
        return y1 + S.Gap * 0.5f;
    }

    /// <summary>Selune's switches: the Moon on and off, her Tears on and off, and Shuffle for another scatter of
    /// Tears. Shown by the hour and by hand alike; each shows what draws now, the server's or the default when
    /// untouched.</summary>
    private static float MoonRow(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1 + S.Gap * 0.5f;
        float third = (x1 - x0 - 2f * S.Gap) / 3f;
        float a1 = MathF.Round(x0 + third), b0 = a1 + S.Gap, b1 = MathF.Round(b0 + third), c0 = b1 + S.Gap;
        bool moon = RustHost.cxrs_photo_moon() != 0, tears = RustHost.cxrs_photo_tears() != 0;
        if (TextButton(b, UiChrome.FlatOnly, small, moon ? "Selune on" : "Selune off", x0, cy, a1, y1, moon, scrolled: true))
            RustHost.cxrs_photo_set_moon(moon ? (byte)0 : (byte)1);
        if (TextButton(b, UiChrome.FlatOnly, small, tears ? "Tears on" : "Tears off", b0, cy, b1, y1, tears, scrolled: true))
            RustHost.cxrs_photo_set_tears(tears ? (byte)0 : (byte)1);
        if (TextButton(b, UiChrome.FlatOnly, small, "Shuffle", c0, cy, x1, y1, false, scrolled: true))
            RustHost.cxrs_photo_shuffle_tears();
        if (HotIn(x0, cy, x1, y1))
            Hover("photo:moon", "Selune: the moon, at the phase below. Tears: the shards that trail her, shown by night " +
                  "while she is up. Shuffle: the Tears scattered anew.", x0, cy, y1);
        return y1 + S.Gap * 0.5f;
    }

    /// <summary>One line under the Moon row saying why Selune, switched on, does not show; no row when she shows.</summary>
    private static float HintRow(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        if (S.Hint == 0 || S.Hints[S.Hint] is not { } line) return cy;
        float y1 = cy + S.RowH;
        if (Visible(cy, y1)) UiText.Draw(b, small, line, x0, Baseline(small, cy, S.RowH), Warn, x1);
        return y1;
    }

    private static void Event(byte kind)
    {
        if (RustHost.cxrs_photo_event(kind) == 0) Say("The sky did not take that event: is the CX sky drawing?");
    }

    /// <summary>The tint's label row: its swatch and a reset for all three channels.</summary>
    private static float TintRow(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1;
        bool touched = S.SceneTouched[SceneTintR] != 0 || S.SceneTouched[SceneTintR + 1] != 0 || S.SceneTouched[SceneTintR + 2] != 0;
        Label(b, small, "Cloud tint", "photo:tint", "The clouds' colour, multiplied in; 1 1 1 is untinted.", touched, x0, cy, x1);
        float rb = ResetW(), sw1 = x1 - rb - S.Gap, sw0 = sw1 - MathF.Round(36f * S.Sc);
        Swatch(b, S.Scene[SceneTintR] * 0.5f, S.Scene[SceneTintR + 1] * 0.5f, S.Scene[SceneTintR + 2] * 0.5f, sw0, cy + 4f * S.Sc, sw1, y1 - 4f * S.Sc);
        if (touched && ResetButton(b, small, x1 - rb, cy, x1, y1))
            RustHost.cxrs_photo_reset_scene(SceneTintR); // the three go together
        return y1;
    }

    private static float SceneSlider(VertexBatch b, GlyphAtlas small, int slot, float x0, float cy, float x1, bool indent = false)
    {
        float y1 = cy + S.RowH;
        Pass(IdSceneSlider | slot, cy);
        if (!Visible(cy, y1)) return y1;
        bool touched = S.SceneTouched[slot] != 0;
        float lx = indent ? x0 + 2f * S.Gap : x0;
        Label(b, small, S.SceneLabels[slot], S.SceneTips[slot], S.SceneTips[slot], touched, lx, cy, x1);
        Slider(b, small, IdSceneSlider | slot, S.Scene[slot], S.SceneLo[slot], S.SceneHi[slot], x0, cy, x1);
        if (touched && ResetButton(b, small, x1 - ResetW(), cy, x1, y1)) RustHost.cxrs_photo_reset_scene((uint)slot);
        return y1;
    }

    /// <summary>One generated row: a slider for a number, a label with a swatch and a slider per channel for a
    /// colour, a label and a slider per component for a vector.</summary>
    private static float FieldRows(VertexBatch b, GlyphAtlas small, int i, float x0, float cy, float x1)
    {
        RustHost.PhotoUiRow r = S.Rows[i];
        bool touched = r.Field < S.Touched.Length && S.Touched[r.Field] != 0;
        int width = (int)r.Width;
        if (width == 1)
        {
            float y1 = cy + S.RowH;
            Pass(IdFieldSlider | (i << ElementBits), cy);
            if (Visible(cy, y1))
            {
                Label(b, small, S.Labels[i], S.Tips[i], S.Tips[i], touched, x0, cy, x1, strong: r.Kind == KindAmount);
                Slider(b, small, IdFieldSlider | (i << ElementBits), S.Vals[r.Offset], r.Lo, r.Hi, x0, cy, x1, r.Tapered != 0);
                if (touched && ResetButton(b, small, x1 - ResetW(), cy, x1, y1)) RustHost.cxrs_photo_reset(r.Field);
            }
            return y1;
        }
        float hy1 = cy + S.RowH;
        if (Visible(cy, hy1))
        {
            Label(b, small, S.Labels[i], S.Tips[i], S.Tips[i], touched, x0, cy, x1);
            float rb = ResetW();
            if (r.Kind == KindColour)
            {
                float sw1 = x1 - rb - S.Gap, sw0 = sw1 - MathF.Round(36f * S.Sc);
                Swatch(b, S.Vals[r.Offset], S.Vals[r.Offset + 1], S.Vals[r.Offset + 2], sw0, cy + 4f * S.Sc, sw1, hy1 - 4f * S.Sc);
            }
            if (touched && ResetButton(b, small, x1 - rb, cy, x1, hy1)) RustHost.cxrs_photo_reset(r.Field);
        }
        cy = hy1;
        string[] comps = r.Kind == KindColour ? S.Rgb : r.Kind == KindVector ? S.Xyzw : Indices(width);
        for (int c = 0; c < width; c++)
        {
            float y1 = cy + S.RowH;
            Pass(IdFieldSlider | (i << ElementBits) | c, cy);
            if (Visible(cy, y1))
            {
                Label(b, small, comps[c], S.Tips[i], S.Tips[i], false, x0 + 2f * S.Gap, cy, x1);
                Slider(b, small, IdFieldSlider | (i << ElementBits) | c, S.Vals[r.Offset + c], r.Lo, r.Hi, x0, cy, x1, r.Tapered != 0);
            }
            cy = y1;
        }
        return cy;
    }

    private static string[] Indices(int n)
    {
        if (S.Index.Length < n)
        {
            var idx = new string[n];
            for (int i = 0; i < n; i++) idx[i] = (i + 1).ToString(CultureInfo.InvariantCulture);
            S.Index = idx;
        }
        return S.Index;
    }

    // ---- the footer ----

    private static void SkyFooter(VertexBatch b, Skin? skin, GlyphAtlas small, float x0, float cy, float x1)
    {
        (float a, float e) = Cell(0, 2, x0, x1);
        float y1 = cy + S.RowH;
        if (PlainButton(b, skin, small, "Reset all", a, cy, e, y1, false, enabled: S.Changed > 0 || SceneChanged(0, SceneSlots - 1) > 0))
        {
            RustHost.cxrs_photo_reset_all();
            Say("Back to the look.");
        }
        if (Hot(a, cy, e, y1)) Hover("photo:resetall", "Every field and the scene back to the look you picked.", a, cy, y1);
        (a, e) = Cell(1, 2, x0, x1);
        if (TextButton(b, skin, small, "Copy as 2DA row", a, cy, e, y1, false, scrolled: false)) CopyRow();
        if (Hot(a, cy, e, y1))
            Hover("photo:copy", "A cx_skylooks.2da header and one row of every column off its default, the look's and yours, to " +
                  "paste into the server's file.", a, cy, y1);
    }

    /// <summary>"Copy as 2DA row": the clipboard, else cx.log and <see cref="ExportPath"/>, saying where.</summary>
    private static void CopyRow()
    {
        string text = RustHost.PhotoExport();
        if (text.Length == 0)
        {
            Say("Nothing to copy: change a field first.");
            return;
        }
        if (SelectableText.Copy(text))
        {
            S.Log?.Info("PhotoMode: copied the sky row to the clipboard:\n" + text);
            Say("Copied: a cx_skylooks.2da header and row.");
            return;
        }
        string path = ExportPath;
        S.Log?.Info("PhotoMode: no clipboard; the sky row is here and in " + path + ":\n" + text);
        try
        {
            File.WriteAllText(path, text);
            Say("No clipboard: saved to " + path);
            Notice.Show(S.Log, "[camera] the sky row is in " + path + " (and cx.log)");
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            S.Log?.Info("PhotoMode: writing " + path + " failed: " + e.Message);
            Say("No clipboard and the file failed: the row is in cx.log.");
        }
    }
}
