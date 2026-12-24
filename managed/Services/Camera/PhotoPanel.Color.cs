using System;
using System.Numerics;
using CX.Alloy;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Camera;

/// <summary>The toolset's Color tab: the player builds a LUT from starting points, sliders, curves and another LUT, and sees it
/// on the game as they drag. The look, its maths, its keys and its files are Rust's (<c>cx_core::alloy::pass::grade</c>,
/// <c>cx_host::services::alloy::color_look</c>); this draws the table it publishes and sends one command per press or drag.
/// Until something is changed the tab follows the LUT the game draws, so the first drag goes on from what is on screen.</summary>
internal static unsafe partial class PhotoPanel
{
    private const int IdColorSlider = 5 << 24, IdCurvePoint = 6 << 24, IdCompare = 7 << 24, IdStrength = 8 << 24;
    private const int KindMask = 255 << 24;
    private const int CurvePoints = 8, CurveSteps = 97, Curves = 4;
    private const int PresetColumns = 3;

    private sealed class PhotoColorState
    {
        public readonly ScrollColumn Scroll = new() { BarWidthPx = 8f };

        // Rust's table, read once.
        public RustHost.ColorRow[] Rows = [];
        public string[] Labels = [], Tips = [], Groups = [], Tones = [], Bands = [], Presets = [], PresetTips = [], CurveNames = [];
        public uint[] BandRgb = [];

        // What the tab shows, read each drawn frame into these (no allocation).
        public float[] Vals = [];
        /// <summary>The shown curve's points, x dark to light and y what it becomes, and its line at even steps.</summary>
        public readonly Vector2[] Points = new Vector2[CurvePoints];
        public readonly float[] Line = new float[CurveSteps];
        public int PointCount;
        public uint Bits;

        public int Tone, Band, Curve, Point = -1;
        /// <summary>The starting LUT's and the open file's names, read when the look may have changed.</summary>
        public string Start = "", Open = "";
        public bool NamesStale = true;
        /// <summary>Where on the timeline the names were last read, while the look is its keys'.</summary>
        public double NamedAt;

        /// <summary>The cube normal play draws, as the tab last looked, and what the tab says of it.</summary>
        public LutCube? Followed;
        /// <summary>Where that cube came from, and the rule's strength over the player's.</summary>
        public string FollowedSource = "";
        public float FollowedShare;
        public bool Follows;
        /// <summary>Where the pointer last moved a curve's point to.</summary>
        public float DragX, DragY;
        public string AreaName = "", AreaLabel = "", AreaNote = "";
        public string[] Files = [];
        public bool[] Ours = [];
        /// <summary>"Use while playing" was pressed on a look with no file: the save that follows is also put to use.</summary>
        public bool UseOnSave;
    }

    /// <summary>The settings panel's way in: photo mode, on this tab.</summary>
    internal static void OpenColor()
    {
        PickTab(TabColor);
        RustHost.PhotoSetPanelHidden(false);
        if (PhotoModeService.Active) KnobPanelService.Close();
        else PhotoModeService.Toggle();
    }

    private static void EnterColor()
    {
        ReadColorTable();
        ReadColorFiles();
        S.Color.Follows = false;
        S.Color.NamesStale = true;
    }

    private static string[] ColorTexts(byte which, int n)
    {
        var t = new string[n];
        for (int i = 0; i < n; i++) t[i] = RustHost.ColorText(which, (uint)i);
        return t;
    }

    /// <summary>As many texts as table <paramref name="which"/> holds.</summary>
    private static string[] ColorTexts(byte which)
    {
        int n = 0;
        while (RustHost.cxrs_color_text(which, (uint)n, null, 0) != 0) n++;
        return ColorTexts(which, n);
    }

    private static void ReadColorTable()
    {
        PhotoColorState c = S.Color;
        if (c.Rows.Length > 0) return;
        int n = (int)RustHost.cxrs_color_count();
        var rows = new RustHost.ColorRow[n];
        fixed (RustHost.ColorRow* p = rows)
            for (int i = 0; i < n; i++) RustHost.cxrs_color_row((uint)i, &p[i]);
        c.Labels = ColorTexts(RustHost.ColorTextLabel, n);
        c.Tips = ColorTexts(RustHost.ColorTextTip, n);
        c.Groups = ColorTexts(RustHost.ColorTextGroup);
        c.Tones = ColorTexts(RustHost.ColorTextTone);
        c.Bands = ColorTexts(RustHost.ColorTextBand);
        c.Presets = ColorTexts(RustHost.ColorTextPreset);
        c.PresetTips = ColorTexts(RustHost.ColorTextPresetTip);
        c.CurveNames = ColorTexts(RustHost.ColorTextCurve);
        c.BandRgb = new uint[c.Bands.Length];
        for (int i = 0; i < c.BandRgb.Length; i++) c.BandRgb[i] = RustHost.cxrs_color_swatch(RustHost.ColorHues, (uint)i, 0f);
        c.Vals = new float[n];
        c.Rows = rows;
    }

    /// <summary>Why the Color tab cannot draw here, or null when it can.</summary>
    private static string? ColorBlocked()
    {
        if (!Renderer.On) return "Color grading needs the Alloy renderer (alloy.enabled).";
        if (!LutPass.Works) return "Color grading is off this session; see cx.log.";
        if (Lut.Enabled.Enforced && !Lut.Enabled.V) return "The server keeps color grading off.";
        return HeldByServer() ? "The server picks the colors here: yours can't show." : null;
    }

    /// <summary>The server's policy names this area's LUT, or every area's. A module's own table does not: photo mode shows the
    /// player's look over it.</summary>
    private static bool HeldByServer() => LutPass.InPlay.Source.StartsWith("policy", StringComparison.Ordinal);

    private static void SwitchGrading(bool on)
    {
        if (Lut.Enabled.Enforced) Say("The server decides that here.");
        else Lut.Enabled.Set(on);
    }

    // ---- each frame ----

    /// <summary>Each frame photo mode is on: what the LUT pass draws, and the look brought to the LUT in play while the player
    /// has changed nothing.</summary>
    private static void TickColor()
    {
        PhotoColorState c = S.Color;
        if (!Lut.Enabled.V || !LutPass.Works || HeldByServer())
        {
            LutPass.ShowLook(LutPass.LookShown.Off);
            return;
        }
        bool owned = (RustHost.cxrs_color_state() & RustHost.ColorStateOwned) != 0;
        LutPass.ShowLook(S.Drag == IdCompare ? LutPass.LookShown.Plain : owned ? LutPass.LookShown.Look : LutPass.LookShown.Off);
        if (S.Tab != TabColor || c.Rows.Length == 0) return;

        LutPass.LutTarget play = LutPass.InPlay;
        // the rule's own strength, over the player's that the look is drawn at
        float mine = Lut.Strength.V, share = mine > 0f ? Math.Clamp(play.Strength / mine, 0f, 1f) : 1f;
        if (c.Follows && ReferenceEquals(play.Cube, c.Followed) && play.Source == c.FollowedSource
            && (owned || S.Drag != 0 || share == c.FollowedShare)) return;
        (c.Followed, c.FollowedSource, c.FollowedShare, c.Follows) = (play.Cube, play.Source, share, true);
        NoteArea(play);
        if (!owned) Follow(play, share);
    }

    private static void Follow(LutPass.LutTarget play, float share)
    {
        Changed();
        if (play.Cube is { } cube && LutPass.ReadAsset(cube.ResRef, out bool tga) is { } raw
            && OpenLook(cube.ResRef, raw, tga, share, sure: true, follow: true) == RustHost.ColorDone) return;
        RustHost.cxrs_color_do(RustHost.ColorFollowNone, 0);
    }

    /// <summary>What the tab says when normal play draws another LUT than the player's here.</summary>
    private static void NoteArea(LutPass.LutTarget play)
    {
        bool table = play.Source.StartsWith("cx_lut.2da", StringComparison.Ordinal);
        S.Color.AreaName = play.Cube?.ResRef ?? "";
        S.Color.AreaLabel = "In play: " + S.Color.AreaName;
        S.Color.AreaNote = !table ? ""
            : play.Cube != null ? "This area has its own LUT, " + play.Cube.ResRef + ", which play uses instead of yours."
            : "This area is set to no LUT: yours shows only in photo mode.";
    }

    private static void RefreshColor()
    {
        PhotoColorState c = S.Color;
        if (c.Rows.Length == 0) EnterColor();
        c.Bits = RustHost.cxrs_color_state();
        fixed (float* v = c.Vals) RustHost.cxrs_color_view(v, (nuint)c.Vals.Length);
        fixed (Vector2* p = c.Points)
        fixed (float* l = c.Line)
            c.PointCount = (int)RustHost.cxrs_color_curve((uint)c.Curve, &p->X, 2 * (nuint)c.Points.Length, l, (nuint)c.Line.Length);
        if (c.Point >= c.PointCount) c.Point = -1;
        // the track's keys bring their own starting LUTs; while it plays the name waits
        bool keyed = (c.Bits & RustHost.ColorStateKeyed) != 0;
        if (keyed && S.Strip.V.State != AnimPlaying && S.Strip.V.Head != c.NamedAt)
        {
            c.NamedAt = S.Strip.V.Head;
            Changed();
        }
        if (!c.NamesStale) return;
        c.NamesStale = false;
        c.Start = RustHost.ColorText(RustHost.ColorTextStart);
        c.Open = RustHost.ColorText(RustHost.ColorTextOpen);
    }

    /// <summary>The look changed: what is read only then is read again.</summary>
    private static void Changed() => S.Color.NamesStale = true;

    /// <summary>A drag moved the look: the first move makes it no file's, and the names then stay until the drag ends.</summary>
    private static void Moved()
    {
        if (S.Color.Open.Length > 0) Changed();
    }

    private static bool ColorDo(byte cmd, uint arg = 0)
    {
        Changed();
        return RustHost.cxrs_color_do(cmd, arg) != 0;
    }

    /// <summary>A drag ended: the next one is its own to undo, and a strength is kept.</summary>
    private static void ColorLetGo()
    {
        if ((S.Drag & KindMask) is IdColorSlider or IdCurvePoint)
        {
            RustHost.cxrs_color_settle();
            Changed();
        }
        // the player's own, not the server's if it took the setting over mid-drag
        else if (S.Drag == IdStrength) Lut.Strength.Set(Lut.Strength.Own);
    }

    // ---- the scrolled column ----

    private static void ColorContent(VertexBatch b, GlyphAtlas small, float x0, float vy0, float x1, float vy1)
    {
        PhotoColorState c = S.Color;
        float top = BeginColumn(b, c.Scroll, x0, vy0, x1, vy1, out float cx1), cy = top;
        bool keyed = (c.Bits & RustHost.ColorStateKeyed) != 0;
        if (c.AreaNote.Length > 0 && !keyed) cy = NoteRow(b, small, c.AreaNote, x0, cy, cx1);
        if (Section(b, small, "Starting points", ref S.Open[SecPresets], 0, x0, ref cy, cx1)) cy = PresetRows(b, small, x0, cy, cx1);
        cy = ColorGroup(b, small, RustHost.ColorLight, 0, x0, cy, cx1);
        cy = ColorGroup(b, small, RustHost.ColorColor, 0, x0, cy, cx1);
        cy = ColorGroup(b, small, RustHost.ColorTones, c.Tone, x0, cy, cx1);
        int bent = 0;
        for (int i = 0; i < Curves; i++)
            if ((c.Bits & RustHost.ColorStateCurve << i) != 0) bent++;
        if (Section(b, small, "Curves", ref S.Open[SecCurves], bent, x0, ref cy, cx1)) cy = CurveRows(b, small, x0, cy, cx1);
        cy = ColorGroup(b, small, RustHost.ColorHues, c.Band, x0, cy, cx1);
        cy = ColorGroup(b, small, RustHost.ColorBase, 0, x0, cy, cx1);
        if (Section(b, small, "Strength", ref S.Open[SecStrength], Lut.Strength.V != Lut.Strength.Default ? 1 : 0, x0, ref cy, cx1)) cy = StrengthRow(b, small, x0, cy, cx1);
        EndColumn(b, c.Scroll, top, cy);
    }

    private static float NoteRow(VertexBatch b, GlyphAtlas small, string note, float x0, float cy, float x1)
    {
        float y1 = cy + StatusH();
        if (Visible(cy, y1)) TwoLines(b, small, note, x0, cy, x1, Warn);
        return y1;
    }

    /// <summary>The height of <see cref="TwoLines"/>.</summary>
    private static float StatusH() => MathF.Round(S.RowH * 1.4f);

    /// <summary>A sentence on one line, or broken at a space onto two.</summary>
    private static void TwoLines(VertexBatch b, GlyphAtlas small, string s, float x0, float cy, float x1, ChromeCol col)
    {
        float h = StatusH() * 0.5f;
        int cut = s.Length;
        while (cut > 0 && UiText.Measure(small, s.AsSpan(0, cut)) > x1 - x0) cut = s.LastIndexOf(' ', cut - 1);
        if (cut <= 0 || cut == s.Length)
        {
            UiText.Draw(b, small, s, x0, Baseline(small, cy, 2f * h), col, x1);
            return;
        }
        UiText.DrawTyped(b, small, s.AsSpan(0, cut), x0, Baseline(small, cy, h), col, x1);
        UiText.DrawTyped(b, small, s.AsSpan(cut + 1), x0, Baseline(small, cy + h, h), col, x1);
    }

    /// <summary>Column <paramref name="i"/> of <paramref name="n"/> even ones across the row.</summary>
    private static (float X0, float X1) Cell(int i, int n, float x0, float x1)
    {
        float w = (x1 - x0 - (n - 1) * S.Gap) / n;
        return (MathF.Round(x0 + i * (w + S.Gap)), MathF.Round(x0 + i * (w + S.Gap) + w));
    }

    private static float PresetRows(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        PhotoColorState c = S.Color;
        for (int i = 0; i < c.Presets.Length; i += PresetColumns)
        {
            float y1 = cy + S.RowH;
            if (Visible(cy, y1))
                for (int k = i; k < Math.Min(i + PresetColumns, c.Presets.Length); k++)
                {
                    (float a, float e) = Cell(k - i, PresetColumns, x0, x1);
                    if (TextButton(b, UiChrome.FlatOnly, small, c.Presets[k], a, cy, e, y1, false, scrolled: true)
                        && ColorDo(RustHost.ColorPreset, (uint)k))
                        Say(c.Presets[k] + ". Go on from here, or press Undo.");
                    if (HotIn(a, cy, e, y1)) Hover(c.PresetTips[k], c.PresetTips[k], a, cy, y1);
                }
            cy = y1 + S.Gap * 0.5f;
        }
        return cy;
    }

    /// <summary>A section of Rust's table: its title, the picker of a part when it has parts, and the part's sliders.</summary>
    private static float ColorGroup(VertexBatch b, GlyphAtlas small, uint group, int sub, float x0, float cy, float x1)
    {
        PhotoColorState c = S.Color;
        int changed = 0;
        for (int i = 0; i < c.Rows.Length; i++)
            if (c.Rows[i].Group == group && c.Vals[i] != c.Rows[i].Def) changed++;
        if (!Section(b, small, c.Groups[group], ref S.Open[SecColor + group], changed, x0, ref cy, x1)) return cy;
        if (group == RustHost.ColorTones) cy = ToneRow(b, small, x0, cy, x1);
        else if (group == RustHost.ColorHues) cy = BandRow(b, small, x0, cy, x1);
        else if (group == RustHost.ColorBase)
        {
            cy = StartRow(b, small, x0, cy, x1);
            if (c.Start.Length == 0) return cy;
        }
        return ColorSliders(b, small, group, sub, x0, cy, x1);
    }

    private static float ColorSliders(VertexBatch b, GlyphAtlas small, uint group, int sub, float x0, float cy, float x1)
    {
        PhotoColorState c = S.Color;
        for (int i = 0; i < c.Rows.Length; i++)
        {
            ref readonly RustHost.ColorRow r = ref c.Rows[i];
            if (r.Group != group || r.Sub != (uint)sub) continue;
            float y1 = cy + S.RowH;
            Pass(IdColorSlider | i, cy);
            if (Visible(cy, y1))
            {
                bool touched = c.Vals[i] != r.Def;
                Label(b, small, c.Labels[i], c.Tips[i], c.Tips[i], touched, x0, cy, x1);
                Slider(b, small, IdColorSlider | i, c.Vals[i], r.Lo, r.Hi, x0, cy, x1, step: 1f, centered: r.Lo == -r.Hi);
                if (touched && ResetButton(b, small, x1 - ResetW(), cy, x1, y1, "Back to where it starts."))
                {
                    RustHost.cxrs_color_reset((uint)i);
                    Changed();
                }
            }
            cy = y1;
        }
        return cy;
    }

    /// <summary>Whether part <paramref name="sub"/> of a section has a slider off its neutral value.</summary>
    private static bool PartTouched(uint group, int sub)
    {
        PhotoColorState c = S.Color;
        for (int i = 0; i < c.Rows.Length; i++)
            if (c.Rows[i].Group == group && c.Rows[i].Sub == (uint)sub && c.Vals[i] != c.Rows[i].Def) return true;
        return false;
    }

    /// <summary>The mark over a part's button when it was changed.</summary>
    private static void PartMark(VertexBatch b, float x0, float cy, float x1)
        => Fill(b, x0 + 3f * S.Sc, cy + 2f * S.Sc, x1 - 3f * S.Sc, cy + 4f * S.Sc, Accent);

    private static float ToneRow(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        PhotoColorState c = S.Color;
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1 + S.Gap * 0.5f;
        for (int i = 0; i < c.Tones.Length; i++)
        {
            (float a, float e) = Cell(i, c.Tones.Length, x0, x1);
            if (TextButton(b, UiChrome.FlatOnly, small, c.Tones[i], a, cy, e, y1, c.Tone == i, scrolled: true)) c.Tone = i;
            if (PartTouched(RustHost.ColorTones, i)) PartMark(b, a, cy, e);
        }
        if (HotIn(x0, cy, x1, y1))
            Hover("photo:tones", "Push the dark, the middle and the bright parts of the picture toward a color each.", x0, cy, y1);
        return y1 + S.Gap * 0.5f;
    }

    private static float BandRow(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        PhotoColorState c = S.Color;
        float y1 = cy + S.RowH;
        if (Visible(cy, y1))
            for (int i = 0; i < c.Bands.Length; i++)
            {
                (float a, float e) = Cell(i, c.Bands.Length, x0, x1);
                uint rgb = c.BandRgb[i];
                bool hot = HotIn(a, cy, e, y1), shown = c.Band == i;
                Swatch(b, (rgb >> 16) / 255f, (rgb >> 8 & 255) / 255f, (rgb & 255) / 255f, a, cy + 3f * S.Sc, e, y1 - 3f * S.Sc);
                if (shown || hot) Outline(b, a - 2f, cy + 3f * S.Sc - 2f, e + 2f, y1 - 3f * S.Sc + 2f, shown ? Hi : Tx2);
                if (PartTouched(RustHost.ColorHues, i)) PartMark(b, a, y1 - 6f * S.Sc, e);
                if (hot) Hover(c.Bands[i], c.Bands[i], a, cy, y1);
                if (ClickedIn(a, cy, e, y1)) c.Band = i;
            }
        cy = y1;
        y1 = cy + S.RowH;
        if (Visible(cy, y1)) UiText.Draw(b, small, c.Bands[c.Band], x0, Baseline(small, cy, S.RowH), Tx, x1);
        return y1;
    }

    private static float StartRow(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1;
        bool any = S.Color.Start.Length > 0;
        float dx0 = x1 - MathF.Round(UiText.Measure(small, "Take out") + 2f * S.Pad);
        UiText.Draw(b, small, any ? S.Color.Start : "None. Open a LUT under Looks to build on it.", x0, Baseline(small, cy, S.RowH),
                    any ? Hi : Tx3, any ? dx0 - S.Gap : x1);
        if (any && TextButton(b, UiChrome.FlatOnly, small, "Take out", dx0, cy, x1, y1, false, scrolled: true)) ColorDo(RustHost.ColorDropStart);
        if (HotIn(x0, cy, x1, y1))
            Hover("photo:start", "The LUT this look is built on. Your sliders and curves work on top of what it does.", x0, cy, y1);
        return y1;
    }

    /// <summary><c>lut.strength</c>: how strongly any LUT is mixed in, this one too, here and while playing.</summary>
    private static float StrengthRow(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (!Lut.Strength.Enforced) Pass(IdStrength, cy);
        if (!Visible(cy, y1)) return y1;
        Knob<float> k = Lut.Strength;
        const string Tip = "How strongly the finished look is mixed in, here and while you play. It is the LUT strength setting, not part of the look.";
        Label(b, small, "LUT strength", Tip, Tip, k.V != k.Default, x0, cy, x1);
        if (k.Enforced)
        {
            UiText.Draw(b, small, "set by the server", x0 + LabelW(x0, x1), Baseline(small, cy, S.RowH), Tx3, x1);
            return y1;
        }
        // kept once the drag ends (ColorLetGo)
        Slider(b, small, IdStrength, k.V * 100f, 0f, 100f, x0, cy, x1, step: 1f);
        if (k.V != k.Default && S.Drag != IdStrength && ResetButton(b, small, x1 - ResetW(), cy, x1, y1, "Back to full strength.")) k.Set(k.Default);
        return y1;
    }

    // ---- the curves ----

    private static float CurveRows(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        PhotoColorState c = S.Color;
        float y1 = cy + S.RowH;
        if (Visible(cy, y1))
        {
            for (int i = 0; i < c.CurveNames.Length; i++)
            {
                (float a, float e) = Cell(i, c.CurveNames.Length, x0, x1);
                if (TextButton(b, UiChrome.FlatOnly, small, c.CurveNames[i], a, cy, e, y1, c.Curve == i, scrolled: true))
                    (c.Curve, c.Point) = (i, -1);
                if ((c.Bits & RustHost.ColorStateCurve << i) != 0) PartMark(b, a, cy, e);
            }
            if (HotIn(x0, cy, x1, y1))
                Hover("photo:curves", "All curves every color at once; Red, Green and Blue curve one each, after it.", x0, cy, y1);
        }
        cy = y1 + S.Gap;
        float h = MathF.Round(S.RowH * 6f);
        y1 = cy + h;
        if (Visible(cy, y1)) CurvePlot(b, x0, cy, x1, y1);
        cy = y1 + S.Gap * 0.5f;
        y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1;
        (float r0, float r1) = Cell(0, 2, x0, x1);
        (float s0, float s1) = Cell(1, 2, x0, x1);
        bool inner = c.Point > 0 && c.Point < c.PointCount - 1;
        if (TextButton(b, UiChrome.FlatOnly, small, "Remove point", r0, cy, r1, y1, false, scrolled: true))
        {
            if (inner && RustHost.cxrs_color_curve_remove((uint)c.Curve, (uint)c.Point) != 0)
            {
                c.Point = -1;
                Changed();
            }
            else Say("Press a point between the two ends first.");
        }
        if (TextButton(b, UiChrome.FlatOnly, small, "Straighten", s0, cy, s1, y1, false, scrolled: true))
        {
            ColorDo(RustHost.ColorCurveReset, (uint)c.Curve);
            c.Point = -1;
        }
        return y1;
    }

    /// <summary>The curve in its square: dark to light across, what each becomes up. A press on a point takes it, elsewhere
    /// makes one, and a drag moves it. Everything in it is a rect, which the scrolled column's clip cuts.</summary>
    private static void CurvePlot(VertexBatch b, float x0, float y0, float x1, float y1)
    {
        PhotoColorState c = S.Color;
        float w = x1 - x0, h = y1 - y0, r = MathF.Round(4f * S.Sc), t = MathF.Max(1f, S.Sc);
        Fill(b, x0, y0, x1, y1, Input);
        for (int i = 1; i < 4; i++)
        {
            float gx = MathF.Round(x0 + w * i / 4f), gy = MathF.Round(y0 + h * i / 4f);
            Fill(b, gx, y0, gx + 1f, y1, Tx3, 0.25f);
            Fill(b, x0, gy, x1, gy + 1f, Tx3, 0.25f);
        }
        Outline(b, x0, y0, x1, y1, PanelChrome.Frame);
        ChromeCol col = c.Curve switch { 1 => ChromeCol.Opaque(0xE06060), 2 => ChromeCol.Opaque(0x60C060), 3 => ChromeCol.Opaque(0x7090F0), _ => Hi };
        for (int i = 0; i + 1 < CurveSteps; i++)
        {
            float a = y1 - c.Line[i] * h, e = y1 - c.Line[i + 1] * h;
            Fill(b, x0 + w * i / (CurveSteps - 1), MathF.Min(a, e) - t, x0 + w * (i + 1) / (CurveSteps - 1), MathF.Max(a, e) + t, col);
        }
        for (int i = 0; i < c.PointCount; i++)
        {
            float px = x0 + c.Points[i].X * w, py = y1 - c.Points[i].Y * h;
            Fill(b, px - r, py - r, px + r, py + r, i == c.Point ? Accent : col);
            Outline(b, px - r, py - r, px + r, py + r, PanelBg);
        }
        if (HotIn(x0, y0, x1, y1))
            Hover("photo:curve", "From dark, left, to bright, right: up brightens, down darkens. Press to add a point, and drag any of them.", x0, y0, y1);

        // the ends sit on the edge: their halves outside it take the press too
        if (ClickedIn(x0 - r, y0 - r, x1 + r, y1 + r))
        {
            c.Point = CurveHit(S.PressX, S.PressY, x0, y1, w, h, 2.5f * r);
            if (c.Point < 0) c.Point = RustHost.cxrs_color_curve_add((uint)c.Curve, (S.PressX - x0) / w, (y1 - S.PressY) / h);
            if (c.Point >= 0) S.Drag = IdCurvePoint | c.Point;
            else if (c.PointCount == CurvePoints) Say("A curve has eight points at most.");
            (c.DragX, c.DragY) = (S.Mx, S.My);
            Changed();
            return;
        }
        if ((S.Drag & KindMask) != IdCurvePoint || (c.DragX == S.Mx && c.DragY == S.My)) return;
        (c.DragX, c.DragY) = (S.Mx, S.My);
        RustHost.cxrs_color_curve_move((uint)c.Curve, (uint)(S.Drag & ~KindMask), (S.Mx - x0) / w, (y1 - S.My) / h);
        Moved();
    }

    /// <summary>The point nearest (<paramref name="mx"/>, <paramref name="my"/>) and within <paramref name="reach"/> of it, or -1.</summary>
    private static int CurveHit(float mx, float my, float x0, float y1, float w, float h, float reach)
    {
        int best = -1;
        float near = reach * reach;
        for (int i = 0; i < S.Color.PointCount; i++)
        {
            float dx = x0 + S.Color.Points[i].X * w - mx, dy = y1 - S.Color.Points[i].Y * h - my;
            if (dx * dx + dy * dy > near) continue;
            near = dx * dx + dy * dy;
            best = i;
        }
        return best;
    }

    // ---- the footer ----

    /// <summary>The saved look the tab shows, unchanged, is the one the player's setting names.</summary>
    private static bool InUse() => S.Color.Open.Length > 0 && string.Equals(S.Color.Open, Lut.Name.V, StringComparison.OrdinalIgnoreCase);

    /// <summary>What the status line says of the look while nothing else is said.</summary>
    private static string ColorLine()
    {
        PhotoColorState c = S.Color;
        return (c.Bits & RustHost.ColorStateKeyed) != 0 ? "The look is the timeline's: it goes from key to key."
            : (c.Bits & RustHost.ColorStateOwned) == 0
                ? c.AreaName.Length > 0 ? "Showing the LUT in play. Change anything to make it yours." : "Pick a starting point, or move a slider."
            : (c.Bits & RustHost.ColorStateUnfiled) != 0 ? "Not saved yet: Looks keeps it." : c.Open.Length > 0 ? "Saved." : "";
    }

    private static void ColorFooter(VertexBatch b, Skin? skin, GlyphAtlas small, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        (float a, float e) = Cell(0, 2, x0, x1);
        if (TextButton(b, skin, small, "Compare", a, cy, e, y1, S.Drag == IdCompare, scrolled: false)) S.Drag = IdCompare;
        if (Hot(a, cy, e, y1)) Hover("photo:compare", "Hold the button down to see the game without any color grading.", a, cy, y1);
        (a, e) = Cell(1, 2, x0, x1);
        if (TextButton(b, skin, small, "Start over", a, cy, e, y1, false, scrolled: false) && ColorDo(RustHost.ColorStartOver))
            Say("Everything back to neutral. Undo brings it back.");
        if (Hot(a, cy, e, y1)) Hover("photo:startover", "Every slider and curve back to neutral, with no starting LUT.", a, cy, y1);

        cy = y1 + S.Gap;
        y1 = cy + S.RowH;
        bool used = InUse();
        if (TextButton(b, skin, small, used ? "Used while playing" : "Use while playing", x0, cy, x1, y1, used, scrolled: false)) Use(used);
        if (Hot(x0, cy, x1, y1))
            Hover(used ? "photo:unuse" : "photo:use", used ? "This look is your LUT outside photo mode too. Press to stop using it."
                : "Make this look your LUT outside photo mode too. It has to be saved first.", x0, cy, y1);
    }

    private static void Use(bool used)
    {
        if (used)
        {
            Lut.Name.Set("");
            Say("Your look is no longer used while playing.");
        }
        else if (S.Color.Open.Length > 0) UseLook(S.Color.Open);
        else
        {
            ShowSaved(S.ColorSaved, true);
            StartTyping(TypeName, S.ColorSaved.Name);
            S.Color.UseOnSave = true;
            Say("Give it a name and press Save; then it is used.");
        }
    }

    private static void UseLook(string name)
    {
        Lut.Name.Set(name);
        S.Log?.Info("PhotoMode: lut.name = " + name + " from the Color tab");
        Say(LutPass.Shadowed(name) ? "The game finds another " + name + " first and uses that: save yours under another name."
            : S.Color.AreaNote.Length > 0 ? name + " is used while playing, except in areas with a LUT of their own, as here."
            : name + " is used while playing.");
    }
}
