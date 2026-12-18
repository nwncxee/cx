using System.Buffers.Binary;

namespace CX.Ui;

/// <summary>A variable TrueType font made static at one weight, for the engine's stb_truetype, which reads only a
/// font's default outlines: <c>gvar</c>'s deltas applied (untouched points interpolated, <c>avar</c> honoured), advances
/// from its phantom points, every other axis at its default. Cold: a pick of a weight, never a frame.</summary>
internal static unsafe class VarFont
{
    /// <summary>Tables the static font leaves out: the variations themselves, and caches and hinting the new outlines
    /// would make stale.</summary>
    private static readonly string[] Dropped = { "fvar", "gvar", "avar", "HVAR", "MVAR", "VVAR", "STAT", "cvar", "DSIG", "hdmx", "LTSH", "VDMX", "cvt ", "fpgm", "prep" };
    /// <summary>A glyph's four phantom points, after its outline points: left side, advance, top, bottom.</summary>
    private const int Phantoms = 4;
    /// <summary>F2DOT14's one: the normalised coordinate's unit.</summary>
    private const double F2Dot14 = 16384.0;

    /// <summary>The component flags the rewrite reads or sets.</summary>
    private const int ArgWords = 0x1, ArgsXy = 0x2, Scale = 0x8, More = 0x20, XyScale = 0x40, TwoByTwo = 0x80, Instructions = 0x100;   // not-an-offset: composite glyph flags
    /// <summary>gvar's tuple flags.</summary>
    private const int EmbeddedPeak = 0x8000, Intermediate = 0x4000, PrivatePoints = 0x2000, TupleIndexMask = 0x0FFF, SharedPoints = 0x8000, CountMask = 0x0FFF;   // not-an-offset: gvar tuple flags

    /// <summary>Safety ceilings on variable-font instancing so a hostile <c>fvar</c>/<c>gvar</c> cannot burn unbounded CPU.</summary>
    private const int MaxAxes = 64;
    private const int MaxTuplesPerGlyph = 4096;
    private const long MaxTupleAxisSteps = 8_000_000;
    /// <summary>Points read across every glyph, phantoms included: real fonts spend a couple of bytes a point, so an
    /// ordinary font holds far fewer, while glyphs sharing one outline through loca could otherwise read it 65,535 times.
    /// Each point holds about 33 bytes while instancing, so this keeps that to a few hundred MiB.</summary>
    internal const long MaxPoints = 8_000_000;
    /// <summary>Points visited across every gvar tuple, each tuple costing its glyph's point count: the heaviest local
    /// variable font needs under 200,000. Zero-size tuples that all re-read one block count in full.</summary>
    internal const long MaxTuplePointSteps = 32_000_000;

    /// <summary>The font at <paramref name="index"/> of <paramref name="font"/> at weight <paramref name="weight"/>, every
    /// other axis at its default, as a static font; null when it is not a variable TrueType font, or when making it would
    /// pass <see cref="MaxPoints"/>, <see cref="MaxTuplePointSteps"/> or <see cref="Sfnt.MaxFontBytes"/> of outlines.</summary>
    public static byte[]? Instance(byte[] font, int index, int weight) => Instance(font, index, weight, MaxPoints, MaxTuplePointSteps);

    /// <summary><see cref="Instance(byte[], int, int)"/> under the given budgets; the self-check passes small ones.</summary>
    internal static byte[]? Instance(byte[] font, int index, int weight, long maxPoints, long maxTuplePointSteps)
    {
        try
        {
            if (font == null || font.Length < 12 || font.Length > Sfnt.MaxFontBytes) return null;
            var f = new Reader(font, index);
            if (!f.Has("fvar") || !f.Has("gvar") || !f.Has("glyf") || !f.Has("loca") || !f.Has("hmtx")
                || !f.Has("head") || !f.Has("hhea") || !f.Has("maxp"))
                return null;
            double[] at = Normalize(f, weight);
            if (at.Length == 0 || at.Length > MaxAxes) return null;
            Glyph[] glyphs = Glyphs(f, maxPoints);
            ApplyVariations(f, glyphs, at, maxTuplePointSteps);
            return Write(f, glyphs);
        }
        catch (Exception) { return null; }
    }

    /// <summary>One glyph as read and varied: an outline's points (or a composite's component offsets) followed by the
    /// four phantoms, and the deltas the variations add to each.</summary>
    private sealed class Glyph
    {
        public int Contours;
        public int[] Ends = Array.Empty<int>();
        public double[] X = Array.Empty<double>(), Y = Array.Empty<double>();
        public double[] Dx = Array.Empty<double>(), Dy = Array.Empty<double>();
        public bool[] On = Array.Empty<bool>();
        /// <summary>A composite's component records, as read: flags, glyph, args, and the transform bytes after them.</summary>
        public List<(int Flags, int Glyph, int A1, int A2, byte[] Transform)>? Parts;
        public int XMin;
        public bool Empty => Contours == 0 && Parts == null;
        public int Points => Parts?.Count ?? X.Length - Phantoms;
    }

    /// <summary>Each axis's coordinate in the normalised -1..1 space: the weight axis at <paramref name="weight"/>
    /// clamped to it, every other at its default, mapped through <c>avar</c> when the font has one.</summary>
    private static double[] Normalize(Reader f, int weight)
    {
        int fvar = f.Table("fvar");
        int axes = fvar + f.U16(fvar + 4), count = f.U16(fvar + 8), size = f.U16(fvar + 10);
        var at = new double[count];
        for (int a = 0; a < count; a++)
        {
            int rec = axes + a * size;
            double min = f.S32(rec + 4) / 65536.0, def = f.S32(rec + 8) / 65536.0, max = f.S32(rec + 12) / 65536.0;
            double v = f.Tag(rec) == Sfnt.WeightAxis ? Math.Clamp(weight, min, max) : def;
            double n = v < def ? (def == min ? 0 : (v - def) / (def - min)) : (max == def ? 0 : (v - def) / (max - def));
            at[a] = Math.Round(n * F2Dot14) / F2Dot14;
        }
        if (!f.Has("avar")) return at;
        int p = f.Table("avar") + 8;
        for (int a = 0; a < Math.Min(count, f.U16(f.Table("avar") + 6)); a++)
        {
            int maps = f.U16(p);
            p += 2;
            double v = at[a];
            for (int i = 1; i < maps; i++)
            {
                double from0 = f.S16(p + (i - 1) * 4) / F2Dot14, to0 = f.S16(p + (i - 1) * 4 + 2) / F2Dot14;
                double from1 = f.S16(p + i * 4) / F2Dot14, to1 = f.S16(p + i * 4 + 2) / F2Dot14;
                if (v < from0 || v > from1) continue;
                at[a] = from1 == from0 ? to0 : to0 + (v - from0) * (to1 - to0) / (from1 - from0);
                break;
            }
            at[a] = Math.Round(at[a] * F2Dot14) / F2Dot14;
            p += maps * 4;
        }
        return at;
    }

    /// <summary>Every glyph's points and phantoms, from <c>glyf</c>, <c>loca</c> and <c>hmtx</c>.</summary>
    private static Glyph[] Glyphs(Reader f, long maxPoints)
    {
        long points = 0;
        int n = f.U16(f.Table("maxp") + 4), loca = f.Table("loca"), glyf = f.Table("glyf"), hmtx = f.Table("hmtx");
        bool longLoca = f.S16(f.Table("head") + 50) == 1;
        int metrics = f.U16(f.Table("hhea") + 34);
        int Loc(int g) => longLoca ? (int)f.U32(loca + g * 4) : f.U16(loca + g * 2) * 2;
        var all = new Glyph[n];
        for (int g = 0; g < n; g++)
        {
            var gl = all[g] = new Glyph();
            int adv = f.U16(hmtx + Math.Min(g, metrics - 1) * 4);
            int lsb = g < metrics ? f.S16(hmtx + g * 4 + 2) : f.S16(hmtx + metrics * 4 + (g - metrics) * 2);
            var xs = new List<double>(); var ys = new List<double>();
            if (Loc(g + 1) > Loc(g))
            {
                int at = glyf + Loc(g);
                gl.Contours = f.S16(at);
                gl.XMin = f.S16(at + 2);
                if (gl.Contours < 0) ReadComposite(f, at + 10, gl, xs, ys); else ReadSimple(f, at, gl, xs, ys);
            }
            double left = gl.XMin - lsb;
            xs.Add(left); ys.Add(0); xs.Add(left + adv); ys.Add(0); xs.Add(0); ys.Add(0); xs.Add(0); ys.Add(0);
            points += xs.Count;
            if (points > maxPoints) throw new ArgumentOutOfRangeException(nameof(maxPoints));
            gl.X = xs.ToArray(); gl.Y = ys.ToArray();
            gl.Dx = new double[gl.X.Length]; gl.Dy = new double[gl.X.Length];
        }
        return all;
    }

    private static void ReadSimple(Reader f, int at, Glyph gl, List<double> xs, List<double> ys)
    {
        IntPtr g;
        nuint pts;
        fixed (byte* bp = f.Bytes)
            g = VarFontNative.cxrs_glyf_simple_new(bp, (nuint)f.Bytes.Length, (nuint)at, gl.Contours, out pts);
        if (g == IntPtr.Zero) throw new ArgumentOutOfRangeException(nameof(at));
        try
        {
            int* ends = VarFontNative.cxrs_glyf_simple_ends(g);
            int* rx = VarFontNative.cxrs_glyf_simple_xs(g);
            int* ry = VarFontNative.cxrs_glyf_simple_ys(g);
            byte* on = VarFontNative.cxrs_glyf_simple_on(g);
            gl.Ends = new int[gl.Contours];
            for (int i = 0; i < gl.Contours; i++) gl.Ends[i] = ends[i];
            int count = (int)pts;
            gl.On = new bool[count];
            for (int i = 0; i < count; i++)
            {
                xs.Add(rx[i]);
                ys.Add(ry[i]);
                gl.On[i] = on[i] != 0;
            }
        }
        finally
        {
            VarFontNative.cxrs_glyf_simple_free(g);
        }
    }

    private static void ReadComposite(Reader f, int p, Glyph gl, List<double> xs, List<double> ys)
    {
        IntPtr v;
        nuint count;
        fixed (byte* bp = f.Bytes)
            v = VarFontNative.cxrs_glyf_composite_new(bp, (nuint)f.Bytes.Length, (nuint)p, out count);
        if (v == IntPtr.Zero) throw new ArgumentOutOfRangeException(nameof(p));
        try
        {
            VarFontNative.CompositePart* parts = VarFontNative.cxrs_glyf_composite_ptr(v);
            int n = (int)count;
            gl.Parts = new(n);
            for (int i = 0; i < n; i++)
            {
                VarFontNative.CompositePart c = parts[i];
                gl.Parts.Add((c.Flags, c.Glyph, c.A1, c.A2, f.Slice(c.TransformOff, c.TransformLen)));
                xs.Add((c.Flags & ArgsXy) != 0 ? c.A1 : 0);
                ys.Add((c.Flags & ArgsXy) != 0 ? c.A2 : 0);
            }
        }
        finally
        {
            VarFontNative.cxrs_glyf_composite_free(v);
        }
    }

    /// <summary>Adds every tuple's deltas, scaled by how far <paramref name="at"/> sits inside its region, to each glyph.</summary>
    private static void ApplyVariations(Reader f, Glyph[] glyphs, double[] at, long maxTuplePointSteps)
    {
        int gvar = f.Table("gvar");
        int axes = f.U16(gvar + 4), sharedAt = gvar + (int)f.U32(gvar + 8);
        if (axes <= 0 || axes > MaxAxes || axes != at.Length) throw new ArgumentOutOfRangeException(nameof(at));
        int count = Math.Min(f.U16(gvar + 12), glyphs.Length);
        bool longOffsets = (f.U16(gvar + 14) & 1) != 0;
        int data = gvar + (int)f.U32(gvar + 16);
        int Off(int g) => longOffsets ? (int)f.U32(gvar + 20 + g * 4) : f.U16(gvar + 20 + g * 2) * 2;
        var peak = new double[axes];
        var start = new double[axes];
        var end = new double[axes];
        long budget = 0, steps = 0;
        for (int g = 0; g < count; g++)
        {
            int from = Off(g), to = Off(g + 1);
            if (to <= from) continue;
            Glyph gl = glyphs[g];
            int gv = data + from;
            int header = f.U16(gv);
            int tuples = header & CountMask;
            if (tuples > MaxTuplesPerGlyph) throw new ArgumentOutOfRangeException(nameof(tuples));
            budget += (long)tuples * axes;
            if (budget > MaxTupleAxisSteps) throw new ArgumentOutOfRangeException(nameof(tuples));
            steps += (long)tuples * gl.X.Length;
            if (steps > maxTuplePointSteps) throw new ArgumentOutOfRangeException(nameof(maxTuplePointSteps));
            int serial = gv + f.U16(gv + 2);
            int[]? sharedPoints = null;
            if ((header & SharedPoints) != 0) sharedPoints = f.Points(ref serial);
            int h = gv + 4;
            for (int t = 0; t < tuples; t++)
            {
                int size = f.U16(h), index = f.U16(h + 2);
                h += 4;
                if ((index & EmbeddedPeak) != 0) { for (int a = 0; a < axes; a++) peak[a] = f.S16(h + a * 2) / F2Dot14; h += axes * 2; }
                else for (int a = 0; a < axes; a++) peak[a] = f.S16(sharedAt + ((index & TupleIndexMask) * axes + a) * 2) / F2Dot14;
                bool inter = (index & Intermediate) != 0;
                if (inter)
                {
                    for (int a = 0; a < axes; a++) { start[a] = f.S16(h + a * 2) / F2Dot14; end[a] = f.S16(h + (axes + a) * 2) / F2Dot14; }
                    h += axes * 4;
                }
                double scalar = Scalar(at, peak, inter ? start : null, inter ? end : null);
                int next = serial + size;
                if (scalar != 0)
                {
                    int p = serial;
                    int[]? points = (index & PrivatePoints) != 0 ? f.Points(ref p) : sharedPoints;
                    int n = points?.Length ?? gl.X.Length;
                    double[] dx = f.Deltas(ref p, n), dy = f.Deltas(ref p, n);
                    Apply(gl, points, dx, dy, scalar);
                }
                serial = next;
            }
        }
    }

    /// <summary>How much of a tuple applies at <paramref name="at"/>: 1 at its peak, falling to 0 at its region's edges.</summary>
    private static double Scalar(double[] at, double[] peak, double[]? start, double[]? end)
    {
        double s = 1;
        for (int a = 0; a < at.Length; a++)
        {
            double p = peak[a], c = at[a];
            if (p == 0 || c == p) continue;
            double lo = start?[a] ?? Math.Min(0, p), hi = end?[a] ?? Math.Max(0, p);
            if (c <= lo || c >= hi) return 0;
            s *= c < p ? (c - lo) / (p - lo) : (hi - c) / (hi - p);
        }
        return s;
    }

    /// <summary>Adds one tuple's deltas; a tuple naming only some points of a simple glyph moves the rest of each contour
    /// by interpolating between its moved neighbours, as the font format defines.</summary>
    private static void Apply(Glyph gl, int[]? points, double[] dx, double[] dy, double scalar)
    {
        int n = gl.X.Length;
        if (points == null)
        {
            for (int i = 0; i < n && i < dx.Length; i++) { gl.Dx[i] += dx[i] * scalar; gl.Dy[i] += dy[i] * scalar; }
            return;
        }
        var tx = new double[n]; var ty = new double[n]; var touched = new bool[n];
        for (int k = 0; k < points.Length; k++)
        {
            int i = points[k];
            if (i < 0 || i >= n) continue;
            tx[i] = dx[k]; ty[i] = dy[k]; touched[i] = true;
        }
        if (gl.Parts == null && gl.Contours > 0)
            for (int c = 0, first = 0; c < gl.Contours; first = gl.Ends[c] + 1, c++)
            {
                int last = gl.Ends[c];
                if (first < 0 || last < first || last >= n) throw new ArgumentOutOfRangeException(nameof(gl));
                Interpolate(gl.X, tx, touched, first, last);
                Interpolate(gl.Y, ty, touched, first, last);
            }
        for (int i = 0; i < n; i++) { gl.Dx[i] += tx[i] * scalar; gl.Dy[i] += ty[i] * scalar; }
    }

    /// <summary>One axis of one contour: each untouched point takes the delta its two touched neighbours imply.</summary>
    internal static void Interpolate(double[] pos, double[] d, bool[] touched, int first, int last)
    {
        var ref_ = new List<int>();
        for (int i = first; i <= last; i++) if (touched[i]) ref_.Add(i);
        if (ref_.Count == 0 || ref_.Count == last - first + 1) return;
        for (int r = 0; r < ref_.Count; r++)
        {
            int a = ref_[r], b = ref_[(r + 1) % ref_.Count];
            for (int i = a + 1; ; i++)
            {
                if (i > last) i = first;
                if (i == b) break;
                double ca = pos[a], cb = pos[b], c = pos[i];
                if (ca == cb) d[i] = d[a] == d[b] ? d[a] : 0;
                else
                {
                    (double loC, double loD, double hiC, double hiD) = ca < cb ? (ca, d[a], cb, d[b]) : (cb, d[b], ca, d[a]);
                    d[i] = c <= loC ? loD : c >= hiC ? hiD : loD + (c - loC) * (hiD - loD) / (hiC - loC);
                }
            }
        }
    }

    /// <summary>The static font: the original's tables less <see cref="Dropped"/>, with new <c>glyf</c>, <c>loca</c>
    /// (long), <c>hmtx</c> (a metric per glyph), and <c>head</c> and <c>hhea</c> patched to match.</summary>
    private static byte[] Write(Reader f, Glyph[] glyphs)
    {
        var glyf = new MemoryStream();
        var loca = new byte[(glyphs.Length + 1) * 4];
        var hmtx = new byte[glyphs.Length * 4];
        var boxes = new (int X0, int Y0, int X1, int Y1)?[glyphs.Length];
        int maxAdv = 0;
        for (int g = 0; g < glyphs.Length; g++)
        {
            BinaryPrimitives.WriteUInt32BigEndian(loca.AsSpan(g * 4), (uint)glyf.Length);
            Glyph gl = glyphs[g];
            int n = gl.X.Length;
            double left = gl.X[n - Phantoms] + gl.Dx[n - Phantoms], right = gl.X[n - Phantoms + 1] + gl.Dx[n - Phantoms + 1];
            int adv = Math.Max(0, Round(right - left));
            (int X0, int Y0, int X1, int Y1)? box = gl.Empty ? null : Box(glyphs, g, boxes, 0);
            if (!gl.Empty) WriteGlyph(glyf, gl, box!.Value);
            if (glyf.Length > Sfnt.MaxFontBytes) throw new ArgumentOutOfRangeException(nameof(glyphs));
            while (glyf.Length % 4 != 0) glyf.WriteByte(0);
            BinaryPrimitives.WriteUInt16BigEndian(hmtx.AsSpan(g * 4), (ushort)adv);
            BinaryPrimitives.WriteInt16BigEndian(hmtx.AsSpan(g * 4 + 2), (short)(box is { } b ? Round(b.X0 - left) : 0));
            maxAdv = Math.Max(maxAdv, adv);
        }
        BinaryPrimitives.WriteUInt32BigEndian(loca.AsSpan(glyphs.Length * 4), (uint)glyf.Length);

        var tables = new SortedDictionary<string, byte[]>(StringComparer.Ordinal);
        foreach ((string tag, int off, int len) in f.All())
            if (Array.IndexOf(Dropped, tag) < 0) tables[tag] = f.Slice(off, len);
        tables["glyf"] = glyf.ToArray();
        tables["loca"] = loca;
        tables["hmtx"] = hmtx;
        byte[] head = tables["head"], hhea = tables["hhea"];
        BinaryPrimitives.WriteUInt32BigEndian(head.AsSpan(8), 0);
        BinaryPrimitives.WriteInt16BigEndian(head.AsSpan(50), 1);
        BinaryPrimitives.WriteUInt16BigEndian(hhea.AsSpan(10), (ushort)maxAdv);
        BinaryPrimitives.WriteUInt16BigEndian(hhea.AsSpan(34), (ushort)glyphs.Length);
        return Pack(tables);
    }

    /// <summary>Glyph <paramref name="g"/>'s new bounding box; a composite's from its parts', each moved by its offset.</summary>
    private static (int X0, int Y0, int X1, int Y1)? Box(Glyph[] glyphs, int g, (int, int, int, int)?[] memo, int depth)
    {
        if (memo[g] is { } m) return m;
        Glyph gl = glyphs[g];
        if (gl.Empty || depth > 8) return null;
        double x0 = double.MaxValue, y0 = double.MaxValue, x1 = double.MinValue, y1 = double.MinValue;
        if (gl.Parts == null)
            for (int i = 0; i < gl.Points; i++)
            {
                int x = Round(gl.X[i] + gl.Dx[i]), y = Round(gl.Y[i] + gl.Dy[i]);
                x0 = Math.Min(x0, x); y0 = Math.Min(y0, y); x1 = Math.Max(x1, x); y1 = Math.Max(y1, y);
            }
        else
            for (int k = 0; k < gl.Parts.Count; k++)
            {
                if (gl.Parts[k].Glyph >= glyphs.Length || Box(glyphs, gl.Parts[k].Glyph, memo, depth + 1) is not var (a0, b0, a1, b1)) continue;
                int dx = Round(gl.X[k] + gl.Dx[k]), dy = Round(gl.Y[k] + gl.Dy[k]);
                x0 = Math.Min(x0, a0 + dx); y0 = Math.Min(y0, b0 + dy); x1 = Math.Max(x1, a1 + dx); y1 = Math.Max(y1, b1 + dy);
            }
        if (x0 > x1) return null;
        var box = ((int)x0, (int)y0, (int)x1, (int)y1);
        memo[g] = box;
        return box;
    }

    /// <summary>One glyph's record: a simple glyph's points as plain words with no hinting, or a composite's parts with
    /// word offsets.</summary>
    private static void WriteGlyph(MemoryStream o, Glyph gl, (int X0, int Y0, int X1, int Y1) box)
    {
        void W16(int v) { o.WriteByte((byte)(v >> 8)); o.WriteByte((byte)v); }
        W16(gl.Contours); W16(box.X0); W16(box.Y0); W16(box.X1); W16(box.Y1);
        if (gl.Parts != null)
        {
            for (int k = 0; k < gl.Parts.Count; k++)
            {
                (int flags, int glyph, int a1, int a2, byte[] t) = gl.Parts[k];
                bool xy = (flags & ArgsXy) != 0;
                W16((flags | ArgWords) & ~Instructions);
                W16(glyph);
                W16(xy ? Round(gl.X[k] + gl.Dx[k]) : a1);
                W16(xy ? Round(gl.Y[k] + gl.Dy[k]) : a2);
                o.Write(t);
            }
            return;
        }
        foreach (int e in gl.Ends) W16(e);
        W16(0);
        int count = gl.Points;
        for (int i = 0; i < count; i++) o.WriteByte((byte)(gl.On[i] ? 1 : 0));
        int prev = 0;
        for (int i = 0; i < count; i++) { int x = Round(gl.X[i] + gl.Dx[i]); W16(x - prev); prev = x; }
        prev = 0;
        for (int i = 0; i < count; i++) { int y = Round(gl.Y[i] + gl.Dy[i]); W16(y - prev); prev = y; }
    }

    /// <summary>The font file: an sfnt header, the table records sorted by tag, and each table padded to four bytes.</summary>
    private static byte[] Pack(SortedDictionary<string, byte[]> tables)
    {
        int n = tables.Count;
        if (VarFontNative.cxrs_sfnt_header_params((ushort)n, out var hp) == 0)
            throw new ArgumentOutOfRangeException(nameof(tables));
        int at = 12 + n * 16;
        int total = at + tables.Values.Sum(t => (t.Length + 3) & ~3);
        var o = new byte[total];
        BinaryPrimitives.WriteUInt32BigEndian(o, 0x00010000);   // not-an-offset: the TrueType sfnt version
        BinaryPrimitives.WriteUInt16BigEndian(o.AsSpan(4), hp.NumTables);
        BinaryPrimitives.WriteUInt16BigEndian(o.AsSpan(6), hp.SearchRange);
        BinaryPrimitives.WriteUInt16BigEndian(o.AsSpan(8), hp.EntrySelector);
        BinaryPrimitives.WriteUInt16BigEndian(o.AsSpan(10), hp.RangeShift);
        int rec = 12;
        foreach ((string tag, byte[] t) in tables)
        {
            for (int c = 0; c < 4; c++) o[rec + c] = (byte)tag[c];
            t.CopyTo(o, at);
            uint sum;
            fixed (byte* tp = t)
                sum = VarFontNative.cxrs_sfnt_checksum(tp, (nuint)t.Length);
            BinaryPrimitives.WriteUInt32BigEndian(o.AsSpan(rec + 4), sum);
            BinaryPrimitives.WriteUInt32BigEndian(o.AsSpan(rec + 8), (uint)at);
            BinaryPrimitives.WriteUInt32BigEndian(o.AsSpan(rec + 12), (uint)t.Length);
            rec += 16;
            at += (t.Length + 3) & ~3;
        }
        return o;
    }

    /// <summary>Rounds half up, as fontTools' <c>otRound</c> does, so a coordinate lands where its instancer puts it.</summary>
    private static int Round(double v) => (int)Math.Floor(v + 0.5);

    /// <summary>Big-endian reads over one font's tables, by tag, at absolute offsets into the file.</summary>
    internal sealed class Reader
    {
        private readonly byte[] _b;
        private readonly Dictionary<string, (int Off, int Len)> _tables = new(StringComparer.Ordinal);

        /// <summary>Reads <paramref name="b"/> with no tables, for the packed-data decoders alone.</summary>
        public Reader(byte[] b) => _b = b;

        /// <summary>Reads font <paramref name="index"/> of <paramref name="b"/> through its table directory.</summary>
        public Reader(byte[] b, int index)
        {
            _b = b;
            _tables = Sfnt.Tables(b, index);
        }

        public byte[] Bytes => _b;
        public bool Has(string tag) => _tables.ContainsKey(tag);
        public int Table(string tag) => _tables[tag].Off;
        public IEnumerable<(string Tag, int Off, int Len)> All() => _tables.Select(t => (t.Key, t.Value.Off, t.Value.Len));
        public string Tag(int at) => System.Text.Encoding.ASCII.GetString(_b, at, 4);
        public byte B(int at) => _b[at];
        public int U16(int at) => BinaryPrimitives.ReadUInt16BigEndian(_b.AsSpan(at));
        public int S16(int at) => BinaryPrimitives.ReadInt16BigEndian(_b.AsSpan(at));
        public uint U32(int at) => BinaryPrimitives.ReadUInt32BigEndian(_b.AsSpan(at));
        public int S32(int at) => BinaryPrimitives.ReadInt32BigEndian(_b.AsSpan(at));
        public byte[] Slice(int at, int len) => _b.AsSpan(at, len).ToArray();

        /// <summary>gvar's packed point numbers at <paramref name="p"/>; null means every point.</summary>
        public int[]? Points(ref int p)
        {
            if (p < 0) throw new ArgumentOutOfRangeException(nameof(p));
            IntPtr v;
            nuint nextP, count;
            byte isAll;
            fixed (byte* bp = _b)
                v = VarFontNative.cxrs_gvar_points_new(bp, (nuint)_b.Length, (nuint)p, out nextP, out isAll, out count);
            if (v == IntPtr.Zero) throw new ArgumentOutOfRangeException(nameof(p));
            try
            {
                p = (int)nextP;
                if (isAll != 0) return null;
                int n = (int)count;
                var pts = new int[n];
                int* src = VarFontNative.cxrs_i32_vec_ptr(v);
                for (int i = 0; i < n; i++) pts[i] = src[i];
                return pts;
            }
            finally
            {
                VarFontNative.cxrs_i32_vec_free(v);
            }
        }

        /// <summary>gvar's packed deltas at <paramref name="p"/>: <paramref name="n"/> of them.</summary>
        public double[] Deltas(ref int p, int n)
        {
            if (p < 0 || n < 0) throw new ArgumentOutOfRangeException(nameof(p));
            IntPtr v;
            nuint nextP;
            fixed (byte* bp = _b)
                v = VarFontNative.cxrs_gvar_deltas_new(bp, (nuint)_b.Length, (nuint)p, (nuint)n, out nextP);
            if (v == IntPtr.Zero) throw new ArgumentOutOfRangeException(nameof(p));
            try
            {
                p = (int)nextP;
                var d = new double[n];
                int* src = VarFontNative.cxrs_i32_vec_ptr(v);
                for (int i = 0; i < n; i++) d[i] = src[i];
                return d;
            }
            finally
            {
                VarFontNative.cxrs_i32_vec_free(v);
            }
        }

    }
}
