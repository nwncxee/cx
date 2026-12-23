using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;

namespace CX.Services.Nameplate;

/// <summary>One plate's laid-out boxes, in the same screen-px space the caller draws in. Sizes come out of
/// <see cref="PlateLayout.Measure"/>: the glyph metrics handed in already carry <see cref="Metrics.Scale"/>
/// (the atlas is baked at the effective px), so only the chrome constants are scaled -- do NOT scale these
/// again. All coordinates are relative to the plate's top-left.</summary>
public readonly struct PlateMetrics
{
    public readonly float W, H, PortraitX, PortraitY, PortraitSize, NameX, NameY, BandX, BandY;
    /// <summary>Width of the text column (the widest of name, band and any override line). The span a centred
    /// line is centred in -- never the whole box, which would slide the text under the portrait.</summary>
    public readonly float TextW;
    /// <summary>Top of the override lines that sit ABOVE the name (prepend mode), and of the ones BELOW the
    /// band (append mode). Both are the text column's x (<see cref="NameX"/>).</summary>
    public readonly float PreY, PostY;

    public PlateMetrics(float w, float h, float portraitX, float portraitY, float portraitSize,
                        float nameX, float nameY, float bandX, float bandY, float textW,
                        float preY = 0f, float postY = 0f)
    {
        W = w; H = h; PortraitX = portraitX; PortraitY = portraitY; PortraitSize = portraitSize;
        NameX = nameX; NameY = nameY; BandX = bandX; BandY = bandY;
        TextW = textW;
        PreY = preY; PostY = postY;
    }
}

/// <summary>One speech card's boxes (<see cref="PlateLayout.MeasureCard"/>), relative to its top-left: the portrait
/// at the pad, top-aligned, and the text column right of it -- the name header at the pad, the body from
/// <see cref="BodyY"/>.</summary>
public readonly struct CardMetrics
{
    public readonly float W, H, PortraitW, PortraitH, ColX, BodyY;

    public CardMetrics(float w, float h, float portraitW, float portraitH, float colX, float bodyY)
    { W = w; H = h; PortraitW = portraitW; PortraitH = portraitH; ColX = colX; BodyY = bodyY; }
}

/// <summary>Which existing plate line an <c>ObjectTextBubbleOverride</c> segment continues:
/// <c>First</c> means it runs in FRONT of that line (prepend), <c>Last</c> means it runs off its end
/// (append). <c>None</c> = the plate has no such line and every segment stands on its own.</summary>
public enum PlateSplice { None, NameFirst, NameLast, BandFirst, BandLast }

/// <summary>One damage-level caption stripped of inline colour tokens, with optional per-char packed RGB
/// (<see cref="PlateLayout.BandUntagged"/> for untagged chars that take the default band colour).</summary>
public readonly record struct BandCaption(string Text, uint[]? Colours);

/// <summary>Pure layout + fade math for the overhead plate and bubble. No GL, no native reads, and no
/// allocation on the frame: every method here but one is called per entry per frame from the hot draw, and the
/// string/colour tables are static. The exception is <see cref="BreakName"/>, which runs COLD (once per name
/// resolve, on the hook thread) and is documented as such.</summary>
public static partial class PlateLayout
{
    /// <summary>The vanilla health bands, 0..5, the rows the engine's HP thresholds land in. A server can set a
    /// creature to any later <c>damagelevels.2da</c> row; those take their caption from that row alone.</summary>
    public const int BandCount = 6;

    /// <summary>
    /// Turn the engine's stored bubble anchor (<see cref="NameplateNative.AnchorRaw"/>) into the pixels a
    /// <c>Window</c> draws in: top-left origin, y down. Three terms -- undo the GUI-scale shrink about the camera
    /// rect's centre (only outside the engine's own 0.09 dead band), rebase and rescale
    /// onto the draw viewport, then flip y. A non-positive camera extent is "unknown": that axis passes through.
    /// </summary>
    public static void ToDrawSpace(float ex, float ey, float vpX, float vpY, float vpW, float vpH,
                                   float guiScale, float drawW, float drawH, out float x, out float y)
        => RustHost.PlateToDrawSpace(ex, ey, vpX, vpY, vpW, vpH, guiScale, drawW, drawH, out x, out y);

    /// <summary>Linear step for a fade that takes <paramref name="animMs"/> to cross 0..1, from a monotonic
    /// delta. A <paramref name="dtMs"/> of zero or less -- two draws inside one tick, or a clock that ran
    /// backwards -- is no step at all; an interval of a millisecond or less snaps.</summary>
    public static float FadeStep(long dtMs, float animMs)
        => RustHost.PlateFadeStep(dtMs, animMs);

    /// <summary>Walk <paramref name="v"/> at most <paramref name="step"/> toward <paramref name="target"/>,
    /// never past it. The Dialog panel's shape (<c>DialogService.MoveToward</c>), reused verbatim.</summary>
    public static void MoveToward(ref float v, float target, float step)
        => v = RustHost.PlateMoveToward(v, target, step);

    /// <summary>Ease a pixel offset toward zero: the exponential residual the dialog body uses,
    /// <c>tau = max(20, animMs * 0.4)</c>, with a half-pixel snap so it lands instead of asymptoting. A
    /// non-positive <paramref name="dtMs"/> leaves it exactly where it was.</summary>
    public static void SettleOffset(ref float v, long dtMs, float animMs)
        => v = RustHost.PlateSettleOffset(v, dtMs, animMs);

    /// <summary>Top-left the caller should draw a (<paramref name="w"/>×<paramref name="h"/>) plate at, given the
    /// engine's projected screen anchor: centred horizontally, sitting directly above the anchor, clamped into
    /// the viewport the caller passes. A zero or negative extent means "unknown" and leaves that axis
    /// unclamped.</summary>
    public static void Place(float anchorX, float anchorY, float w, float h, float vpW, float vpH,
                             out float x, out float y)
        => RustHost.PlatePlace(anchorX, anchorY, w, h, vpW, vpH, out x, out y);

    /// <summary>Whether a bubble of this size still reaches the viewport from its anchor, before <see cref="Place"/>
    /// clamps it in: one whose speaker has just left the screen is still read, as the engine's own is.</summary>
    public static bool Reaches(float anchorX, float anchorY, float w, float h, float vpW, float vpH)
        => RustHost.PlateReachesViewport(anchorX, anchorY, w, h, vpW, vpH);

    /// <summary>Lay out portrait, name and health band into one plate box, with a single-line name. Kept as the
    /// one-line door so every caller that has no line count reads unchanged.</summary>
    public static PlateMetrics Measure(float nameW, float bandW, bool portrait, bool band, float lineH, float scale) =>
        Measure(nameW, 1, bandW, portrait, band, lineH, scale);

    /// <summary>As above for a name of <paramref name="nameLines"/> lines (<see cref="SplitLines"/>);
    /// <paramref name="nameW"/> is then the WIDEST line. <paramref name="bandW"/> and <paramref name="lineH"/> are
    /// measured glyph metrics used as given; <paramref name="scale"/> scales only the chrome. The portrait spans at
    /// most <see cref="PortraitMaxLines"/> name lines plus the band, vertically centred on the whole column.</summary>
    public static PlateMetrics Measure(float nameW, int nameLines, float bandW, bool portrait, bool band,
                                       float lineH, float scale) =>
        Measure(nameW, nameLines, bandW, portrait, band, lineH, scale, 0, 0, 0f);

    /// <summary>As above with the <c>ObjectTextBubbleOverride</c> bands folded in: <paramref name="preLines"/> above the
    /// name, <paramref name="postLines"/> below the band, <paramref name="extraW"/> the widest override line PLUS the
    /// line it extends. <paramref name="nameLines"/> is 0 only in replace mode.</summary>
    public static PlateMetrics Measure(float nameW, int nameLines, float bandW, bool portrait, bool band,
                                       float lineH, float scale, int preLines, int postLines, float extraW)
    {
        RustPlateMetrics m = RustHost.PlateMeasure(nameW, nameLines, bandW, portrait, band, lineH, scale, preLines, postLines, extraW);
        return new PlateMetrics(m.W, m.H, m.PortraitX, m.PortraitY, m.PortraitSize,
                                m.NameX, m.NameY, m.BandX, m.BandY, m.TextW, m.PreY, m.PostY);
    }

    /// <summary>Styled plate measure taking design-px <paramref name="padPx"/> and <paramref name="portraitGapPx"/>.</summary>
    public static PlateMetrics Measure(float nameW, int nameLines, float bandW, bool portrait, bool band,
                                       float lineH, float scale, int preLines, int postLines, float extraW,
                                       float padPx, float portraitGapPx)
    {
        RustPlateMetrics m = RustHost.PlateMeasureStyled(nameW, nameLines, bandW, portrait, band, lineH, scale,
                                                         preLines, postLines, extraW, padPx, portraitGapPx);
        return new PlateMetrics(m.W, m.H, m.PortraitX, m.PortraitY, m.PortraitSize,
                                m.NameX, m.NameY, m.BandX, m.BandY, m.TextW, m.PreY, m.PostY);
    }

    /// <summary>Lay out a speech card: portrait left, <paramref name="nameLines"/> of header, then the body. The portrait
    /// is <paramref name="portraitLines"/> text lines tall (0 = none) whatever the body, so a one-liner still shows a
    /// readable face; <paramref name="pad"/> arrives scaled, <paramref name="scale"/> scales the rest of the chrome.</summary>
    public static CardMetrics MeasureCard(float textW, float bodyH, int nameLines, int portraitLines, float lineH,
                                          float pad, float scale)
    {
        RustCardMetrics m = RustHost.PlateMeasureCard(textW, bodyH, nameLines, portraitLines, lineH, pad, scale);
        return new CardMetrics(m.W, m.H, m.PortraitW, m.PortraitH, m.ColX, m.BodyY);
    }

    /// <summary>Styled speech card measure taking design-px <paramref name="portraitGapPx"/> and <paramref name="nameGapPx"/>.</summary>
    public static CardMetrics MeasureCard(float textW, float bodyH, int nameLines, int portraitLines, float lineH,
                                          float pad, float scale, float portraitGapPx, float nameGapPx)
    {
        RustCardMetrics m = RustHost.PlateMeasureCardStyled(textW, bodyH, nameLines, portraitLines, lineH, pad, scale,
                                                            portraitGapPx, nameGapPx);
        return new CardMetrics(m.W, m.H, m.PortraitW, m.PortraitH, m.ColX, m.BodyY);
    }

    /// <summary>The speech card's parts from <c>nameplate.speaker</c>'s mask and what the
    /// speaker has. A plate <paramref name="stacked"/> under the bubble takes over the name, and the portrait when
    /// <paramref name="platePortrait"/>: each shows once. False = no card, the plain per-line boxes.</summary>
    public static bool CardParts(int speaker, bool stacked, bool platePortrait, bool hasName, bool hasPortrait,
                                 out bool name, out bool portrait)
    {
        RustCardPartsResult r = RustHost.PlateCardParts(speaker, stacked, platePortrait, hasName, hasPortrait);
        name = r.Name != 0;
        portrait = r.Portrait != 0;
        return r.IsCard != 0;
    }

    /// <summary>Runes of the <c>"[speaker]: "</c> prefix the engine glues onto a placeable's or door's chat line
    /// (object types 7/9/10, <c>HandleServerToPlayerChat</c>'s tail), or 0. A card with a name
    /// header skips it rather than naming the speaker twice. A prefix with nothing after it is not skipped -- that
    /// would draw an empty line. Pure, cold (once per line, on the drain).</summary>
    public static int SpeakerPrefixLen(System.Collections.Generic.IReadOnlyList<System.Text.Rune> r)
    {
        int n = r.Count;
        if (n < 5 || r[0].Value != '[') return 0;
        uint[]? heap = n > 256 ? new uint[n] : null;
        System.Span<uint> buf = heap != null ? heap : stackalloc uint[n];
        for (int i = 0; i < n; i++) buf[i] = (uint)r[i].Value;
        return RustHost.PlateSpeakerPrefixLen(buf);
    }

    /// <summary>NAME lines a portrait may grow with (the band is always added on top). Past this a
    /// longer name grows the box downward and the portrait, capped, centres against the taller column.</summary>
    public const int PortraitMaxLines = 2;

    /// <summary>Top edge of the portrait: vertically centred against the content column, never above the pad.</summary>
    public static float PortraitTop(float pad, float contentH, float portraitSize)
        => RustHost.PlatePortraitTop(pad, contentH, portraitSize);

    /// <summary>Left edge of one text line inside a column of <paramref name="textW"/> starting at
    /// <paramref name="colX"/>: centred in the column, as vanilla centres every plate line.</summary>
    public static float LineX(float colX, float textW, float lineW)
        => RustHost.PlateLineX(colX, textW, lineW);

    /// <summary>
    /// Normalise every line break a builder can express in a name down to one LF: a real LF/CR/CRLF, the literal
    /// two-character <c>\n</c> (what a toolset name field can carry), and a run of <see cref="SpacesPerBreak"/>+
    /// spaces. Spaces beside a break are dropped, consecutive breaks collapse and the ends are trimmed. COLD, and
    /// an unchanged name allocates nothing. ponytail: plate names only -- bubbles wrap already and would double-break.
    /// </summary>
    public static string BreakName(string s) => BreakName(s, null, out _);

    /// <summary>As <see cref="BreakName(string)"/>, carrying a per-char colour array through the same rewrite so
    /// the two cannot drift out of alignment. <paramref name="colours"/> is indexed by char of
    /// <paramref name="s"/>, the returned array by char of the returned string. A whitespace char the rewrite
    /// INSERTS takes the colour of the char that follows it, keeping the index arithmetic honest.</summary>
    public static string BreakName(string s, uint[]? colours, out uint[]? outColours)
    {
        outColours = colours;
        if (!NeedsBreak(s)) return s;

        var sb = new System.Text.StringBuilder(s.Length);
        var cols = colours == null ? null : new System.Collections.Generic.List<uint>(s.Length);
        int spaces = 0;
        bool brk = false, any = false;
        for (int i = 0; i < s.Length; i++)
        {
            char c = s[i];
            if (c == '\n' || c == '\r')
            {
                if (c == '\r' && i + 1 < s.Length && s[i + 1] == '\n') i++;
                brk = true; spaces = 0; continue;
            }
            if (c == '\\' && i + 1 < s.Length && s[i + 1] == 'n')
            {
                i++; brk = true; spaces = 0; continue;
            }
            if (c == ' ') { spaces++; continue; }

            uint col = cols == null ? 0u : i < colours!.Length ? colours[i] : Plain;
            if (any)
            {
                if (brk || spaces >= SpacesPerBreak) { sb.Append('\n'); cols?.Add(col); }
                else for (int k = 0; k < spaces; k++) { sb.Append(' '); cols?.Add(col); }
            }
            spaces = 0; brk = false;
            sb.Append(c); cols?.Add(col); any = true;
        }
        outColours = cols?.ToArray();
        return sb.ToString();
    }

    /// <summary>A name longer than this many chars is long enough for <see cref="BreakTitles"/> to break.</summary>
    private const int TitleMinChars = 24;

    /// <summary>Put each bracketed part of a long name on its own line: the space in front of an opening
    /// <c>( [ {</c> becomes an LF. One char for one, so a per-char colour array still lines up. COLD, and an
    /// unchanged name allocates nothing.</summary>
    public static string BreakTitles(string s)
    {
        if (s.Length <= TitleMinChars) return s;
        char[]? buf = null;
        for (int i = 0; i + 1 < s.Length; i++)
        {
            if (s[i] != ' ' || s[i + 1] is not ('(' or '[' or '{')) continue;
            buf ??= s.ToCharArray();
            buf[i] = '\n';
        }
        return buf == null ? s : new string(buf);
    }

    /// <summary>The packed RGB that means "no colour tag covered this char" -- white, i.e. take whatever colour
    /// the caller was going to use anyway. An explicit <c>&lt;cÿÿÿ&gt;</c> therefore reads as untagged, and no
    /// sentinel fixes that: <see cref="ColorRunParser"/> hands back the default colour and an explicit white as the
    /// same run, so the distinction is gone before this sees it. The fix is teaching the parser tag DEPTH.</summary>
    public const uint Plain = 0xffffffu;  // not-an-offset: a colour

    /// <summary>
    /// Strip the Aurora inline colour grammar out of a name and hand back the colour each surviving char was
    /// under, packed 0xRRGGBB. Null out-array means "every char was plain" -- the common name, which costs one
    /// <c>IndexOf</c> and allocates nothing. Without this the tags reach the glyph emit and draw as literal
    /// <c>&lt;c???&gt;</c> text. The grammar is not re-implemented: <see cref="ColorRunParser"/> is the one parser.
    /// </summary>
    public static string StripColours(string raw, out uint[]? colours)
    {
        colours = null;
        if (raw.Length == 0 || raw.IndexOf('<') < 0) return Native.EngineText(raw);

        ColorRun[] runs = ColorRunParser.Parse(raw);
        int len = 0;
        bool any = false;
        for (int i = 0; i < runs.Length; i++)
        {
            len += runs[i].Text.Length;
            if (Pack(runs[i]) != Plain) any = true;
        }
        if (len == 0) return "";

        var sb = new System.Text.StringBuilder(len);
        uint[]? cols = any ? new uint[len] : null;
        int n = 0;
        for (int i = 0; i < runs.Length; i++)
        {
            ColorRun run = runs[i];
            uint c = Pack(run);
            sb.Append(run.Text);
            if (cols != null) for (int k = 0; k < run.Text.Length; k++) cols[n + k] = c;
            n += run.Text.Length;
        }
        colours = cols;
        return sb.ToString();
    }

    private static uint Pack(in ColorRun r) =>
        ((uint)(r.R * 255f + 0.5f) << 16) | ((uint)(r.G * 255f + 0.5f) << 8) | (uint)(r.B * 255f + 0.5f);

    /// <summary>Consecutive spaces that stand in for a line break. Three, per the report: two is a normal
    /// wide gap, three is someone pushing text onto the next line.</summary>
    public const int SpacesPerBreak = 3;

    /// <summary>Whether <see cref="BreakName"/> would change anything -- the pre-scan that keeps the common
    /// name (no breaks, no padding, no stray edge space) allocation-free.</summary>
    private static bool NeedsBreak(string s)
    {
        if (s.Length == 0) return false;
        if (s[0] == ' ' || s[s.Length - 1] == ' ') return true;
        int spaces = 0;
        for (int i = 0; i < s.Length; i++)
        {
            char c = s[i];
            if (c == '\n' || c == '\r') return true;
            if (c == '\\' && i + 1 < s.Length && s[i + 1] == 'n') return true;
            if (c == ' ') { if (++spaces >= SpacesPerBreak) return true; }
            else spaces = 0;
        }
        return false;
    }

    /// <summary>Index the LF-separated lines of a <see cref="BreakName"/>ed string into caller-owned span arrays.
    /// Pure and allocation-free, so the frame can measure and emit each line without a substring. Past
    /// <paramref name="max"/> lines the remainder is dropped, the last kept line ending at its own break.</summary>
    /// <returns>the number of lines written; 0 for an empty string.</returns>
    public static int SplitLines(string s, int[] start, int[] len, int max)
        => RustHost.PlateSplitLines(s, start, len, max);

    /// <summary>Split an <c>ObjectTextBubbleOverride</c> payload into segments on a real LF / CR / CRLF and
    /// nothing else -- NOT <see cref="BreakName"/>, whose trim and collapse would corrupt a server-composed wire
    /// format. Empty segments are preserved (one states that nothing joins the plate's text), bar trailing ones.</summary>
    /// <param name="max">segment ceiling; a longer override keeps the first <paramref name="max"/>.</param>
    public static int SplitOverride(string s, int[] start, int[] len, int max)
        => RustHost.PlateSplitOverride(s, start, len, max);

    /// <summary>Whether a plate has anything to show: a name, a health band to colour, or the server's override
    /// text. A plate with none of them draws no box, the portrait included.</summary>
    public static bool HasContent(bool name, bool band, int overrideMode, int paraCount)
        => RustHost.PlateHasContent(name, band, overrideMode, paraCount);

    /// <summary>Whether the plate's damage-level line carries visible content and should reserve a row: true when
    /// <paramref name="showBand"/> is set and either the damage caption is non-empty or a visible override segment
    /// splices onto the band line (<see cref="PlateSplice.BandFirst"/> or <see cref="PlateSplice.BandLast"/>).</summary>
    public static bool BandLineVisible(bool showBand, bool hasBandText, PlateSplice target, bool spliceHasText)
        => RustHost.PlateBandLineVisible(showBand, hasBandText, (byte)target, spliceHasText);

    /// <summary>The mode-to-placement half of the <c>ObjectTextBubbleOverride</c> rule: which segment continues
    /// an existing line and which stand alone.</summary>
    public static PlateSplice PlaceOverride(int mode, int paraCount, int nameLines, bool band,
                                            out bool showName, out bool showBand, out int spliceIdx,
                                            out int preFrom, out int preTo, out int postFrom, out int postTo)
    {
        RustOverridePlacement p = RustHost.PlatePlaceOverride(mode, paraCount, nameLines, band);
        showName = p.ShowName != 0;
        showBand = p.ShowBand != 0;
        spliceIdx = p.SpliceIdx;
        preFrom = p.PreFrom;
        preTo = p.PreTo;
        postFrom = p.PostFrom;
        postTo = p.PostTo;
        return (PlateSplice)p.Splice;
    }

    /// <summary>1.0 nearer than <c>maxDist - fadeDist</c>, linear to 0.0 at <paramref name="maxDist"/>.
    /// <paramref name="maxDist"/> &lt;= 0 means unlimited. 0 =&gt; cull.</summary>
    public static float DistanceFade(float dist, float maxDist, float fadeDist)
        => RustHost.PlateDistanceFade(dist, maxDist, fadeDist);

    /// <summary>Hold at 1 for <paramref name="holdSec"/> then linear to 0 over <paramref name="fadeSec"/>
    /// (the <c>ChatAnim.FadeAlpha</c> shape, on a monotonic ms clock).</summary>
    public static float BubbleAlpha(long nowMs, long postedMs, float holdSec, float fadeSec)
        => RustHost.PlateBubbleAlpha(nowMs, postedMs, holdSec, fadeSec);

    /// <summary>Where a speech-bubble tail hangs off the bottom of its box.</summary>
    public static void TailPoints(float anchorX, float boxX, float boxW, float tailW, float inset,
                                  out float baseL, out float baseR, out float tipX)
        => RustHost.PlateTailPoints(anchorX, boxX, boxW, tailW, inset, out baseL, out baseR, out tipX);

    /// <summary>Our replacement for the engine's <c>BumpAllBubbles</c>, which text-bubble mode 0 disables.</summary>
    public static void Separate(float[] x, float[] y, float[] w, float[] h, int count, float gap, float vpH)
        => Separate(x, y, w, h, null, count, gap, vpH);

    /// <summary>The ordered form of <see cref="Separate(float[], float[], float[], float[], int, float, float)"/>.</summary>
    public static void Separate(float[] x, float[] y, float[] w, float[] h, int[]? order, int count,
                                float gap, float vpH)
        => RustHost.PlateSeparate(x, y, w, h, order, count, gap, vpH);

    /// <summary>Whether a box takes part in <see cref="Separate"/>.</summary>
    public static bool TakesPart(bool fadingOut, bool bubble, bool apart)
        => RustHost.PlateTakesPart(fadingOut, bubble, apart);

    /// <summary>Where plate <paramref name="span"/>'s portraits end in the frame's portrait queue.</summary>
    public static int PortraitEnd(int[] plateOf, int count, int from, int span)
        => RustHost.PlatePortraitEnd(plateOf, count, from, span);

    /// <summary>Fill <paramref name="order"/> with the included box indices, newest <paramref name="postedMs"/>
    /// first, breaking ties on ascending object id.</summary>
    public static int OrderByRecency(int[] order, long[] postedMs, uint[] ids, bool[] include, int count)
        => RustHost.PlateOrderByRecency(order, postedMs, ids, include, count);

    /// <summary>Absorb a change in a box's separation push into its slide residual.</summary>
    public static void AbsorbPush(ref float yOff, ref float lastPush, float push)
    {
        yOff += lastPush - push;
        lastPush = push;
    }

    /// <summary>Health-band colour, 0..1. Out-of-range indices clamp to the nearest band.</summary>
    public static (float r, float g, float b) BandColor(int band)
        => RustHost.PlateBandColor(band);

    /// <summary>Sentinel colour meaning a band-caption char carried no <c>&lt;cRGB&gt;</c> tag and should use
    /// <see cref="BandColor"/>. Distinct from explicit white (<c>0x00ffffff</c>).</summary>
    public const uint BandUntagged = 0x01000000u;  // not-an-offset: a colour sentinel

    /// <summary>Strip inline <c>&lt;cRGB&gt;</c> colour tokens from a trimmed band caption into visible text and
    /// per-char RGB colours (null when every char is untagged). Cold: runs once per TLK / 2da refresh.</summary>
    public static BandCaption StripBandColours(string raw)
    {
        string trimmed = raw.Trim();
        if (trimmed.Length == 0 || trimmed.IndexOf('<') < 0) return new BandCaption(trimmed, null);
        System.Span<uint> stack = stackalloc uint[ColorTokens.MaxDepth];
        var pen = new ColorTokens.Pen(stack, BandUntagged);
        var sb = new System.Text.StringBuilder(trimmed.Length);
        uint[] buf = new uint[trimmed.Length];
        int n = 0;
        bool anyTagged = false;
        for (int i = 0; i < trimmed.Length;)
        {
            int tok = pen.Step(trimmed, i);
            if (tok > 0) { i += tok; continue; }
            sb.Append(trimmed[i]);
            uint rgb = pen.Rgb;
            buf[n++] = rgb;
            if (rgb != BandUntagged) anyTagged = true;
            i++;
        }
        if (n == 0) return new BandCaption("", null);
        uint[]? colours = null;
        if (anyTagged) { colours = new uint[n]; System.Array.Copy(buf, colours, n); }
        return new BandCaption(sb.ToString(), colours);
    }

    /// <summary>One stripped, coloured caption per table row from what the client's table resolved to. Cold.</summary>
    public static BandCaption[] BandCaptionEntries(string?[] resolved)
    {
        var entries = new BandCaption[resolved.Length];
        for (int i = 0; i < resolved.Length; i++)
            entries[i] = resolved[i] == null ? new BandCaption("", null) : StripBandColours(resolved[i]!);
        return entries;
    }

    /// <summary>The stripped caption and optional per-char colours of damage level <paramref name="band"/>; negative
    /// reads row 0, past the last row returns empty. Hot path, allocates nothing.</summary>
    public static BandCaption BandEntry(BandCaption[] captions, int band)
    {
        int i = band < 0 ? 0 : band;
        return i < captions.Length ? captions[i] : new BandCaption("", null);
    }

    /// <summary>One caption per table row from what the client's table resolved to, trimmed: a null entry (the cell
    /// did not parse) or a blank one is <c>""</c>, no caption. Cold: allocates the array once per resolve.</summary>
    public static string[] BandCaptions(string?[] resolved)
    {
        var captions = new string[resolved.Length];
        for (int i = 0; i < resolved.Length; i++)
            captions[i] = resolved[i] == null ? "" : StripBandColours(resolved[i]!).Text;
        return captions;
    }

    /// <summary>The caption of damage level <paramref name="band"/>, the table row the engine reads too: a negative
    /// level reads row 0, one past the last row has none. A cached string, never built (hot path); may be empty.</summary>
    public static string BandText(string[] captions, int band)
    {
        int i = band < 0 ? 0 : band;
        return i < captions.Length ? captions[i] : "";
    }

    /// <summary>Name colour by reaction byte (<c>CNWCCreature + 0x3a8</c>): 1 friend green, 2 enemy red,
    /// anything else neutral blue. 0..1.</summary>
    public static (float r, float g, float b) ReactionColor(byte reaction)
        => RustHost.PlateReactionColor(reaction);
}
