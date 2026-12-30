using System.Collections.Concurrent;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Engine;
using CX.Framework;

namespace CX.Ui;

/// <summary>A face to bake: TTF bytes, or a packed bitmap font's (keyed by their path), at a pixel height, and <paramref name="Index"/>, the font's
/// place in a collection. <paramref name="IconsOnly"/> bakes only the <c>icon</c> rows -- a sprite face at 100+ px,
/// where a full text face would eat the whole sheet; such a face is its own icon source and takes no part in the fills.
/// <paramref name="Fill"/> bakes only what the faces before it at its height send it: the icon rows and the letters their
/// own fonts lack.</summary>
public readonly record struct FaceRequest(string Typeface, byte[] Font, float Px, bool IconsOnly = false, int Index = 0, bool Fill = false);

/// <summary>
/// The one shared glyph sheet every face lives in, two planes over one layout: the coverage bitmap text at its baked
/// size reads, and a signed distance field per glyph that magnified text reads, so it stays sharp. Baked cold with the
/// client's stb_truetype exports: every glyph's field is made, shelf-packed into one square, and both planes filled; on overflow the side doubles and packing retries up to <see cref="MaxSide"/>. A sheet
/// is immutable once baked -- a new face set is a new sheet, swapped in whole by <c>TextRig</c>.
/// </summary>
public sealed unsafe partial class AtlasSheet
{
    /// <summary>ponytail: opaque stbtt_fontinfo is ~180B; over-allocate. Ceiling: bind the real struct.</summary>
    private const int FontInfoBytes = 1024;
    /// <summary>Mip levels the sheet carries (0..2), the stated cap: animated text minifies from its
    /// peak face by at most ~4x, and each extra level costs another doubling of <see cref="Pad"/>.</summary>
    public const int MipLevels = 3;
    /// <summary>Inter-glyph gutter, in level-0 texels. With an unaligned 2x2 box filter, at level L a glyph's edge
    /// block straddles up to 2^L-1 texels into the gutter and bilinear reaches another 2^L, so pad >= 2^(L+1):
    /// 8 for the deepest level (2). Level 0 alone needed only 1.</summary>
    public const int Pad = 1 << MipLevels;
    /// <summary>Side of the solid-white block chrome rects sample. Bilinear at the block centre is 1.0 with
    /// 1.5 texels of margin, so vertex rounding cannot pull in a transparent neighbour.</summary>
    private const int SolidSide = 4;
    /// <summary>Bitmap side ceiling: GL 3.3 guarantees 1024 and every target driver gives 16384; 8192 accommodates
    /// high native UI scales (up to 3x) with distance fields. Above it a bake is a refusal, not a partial sheet.</summary>
    public const int MaxSide = 8192;
    /// <summary>The distance field: <see cref="SdfEdge"/> on the outline, falling to 0 at <see cref="SdfPad"/> texels
    /// outside it -- padding each glyph's box carries, inside the <see cref="Pad"/> gutter.</summary>
    public const int SdfEdge = 128, SdfPad = 2;

    /// <summary>Level 0 of the coverage plane, of the distance-field plane, and their interleaved RG8 bytes.</summary>
    public byte[] Pixels = Array.Empty<byte>(), Field = Array.Empty<byte>(), Rg8 = Array.Empty<byte>();
    public int Side;
    /// <summary>Levels 1..<see cref="MipLevels"/>-1 of each plane, box-filtered on the CPU (no glGenerateMipmap: it
    /// respecifies the texture, the AMD/Mesa mip trap). <c>Mips[0]</c> is level 1.</summary>
    public byte[][] Mips = Array.Empty<byte[]>(), FieldMips = Array.Empty<byte[]>();
    /// <summary>Bytes of every level of both planes: 2 × side² × (1 + 1/4 + 1/16).</summary>
    public int Bytes => RustHost.UiAtlasTotalBytes(Side);
    private readonly ConcurrentDictionary<(string, float), GlyphAtlas> _faces = new();

    private sealed record DirtyPatch(int Seq, int Y0, int Y1, DirtyPatch? Prev);

    private Shelf _shelf;
    private (int lo, int hi, string name, bool icon)[] _ranges = Array.Empty<(int, int, string, bool)>();
    private (string Name, byte[]? Font) _icon;
    private FaceRequest _defaultReq;
    private ExtenderLog? _log;
    private readonly object _mipLock = new();
    private DirtyPatch? _patches;
    private int _patchSeq;
    private int _mipsPatchSeq = -1;

    /// <summary>Monotonically incremented on each incremental shelf-append that updates existing texels in place.</summary>
    public int PatchSeq => System.Threading.Volatile.Read(ref _patchSeq);

    /// <summary>The face the first request baked -- what <c>TextRig.Atlas</c> hands a caller that asks for nothing.</summary>
    public GlyphAtlas Default = null!;

    public bool TryFace(string typeface, float px, out GlyphAtlas face) => _faces.TryGetValue((typeface, px), out face!);
    public int FaceCount => _faces.Count;

    /// <summary>Union row range <c>[y0, y1)</c> modified by incremental appends past <paramref name="sinceSeq"/>;
    /// false when no append since that sequence altered any texel rows.</summary>
    public bool DirtyBandSince(int sinceSeq, out int y0, out int y1)
    {
        y0 = 0; y1 = 0;
        for (DirtyPatch? p = System.Threading.Volatile.Read(ref _patches); p != null && p.Seq > sinceSeq; p = p.Prev)
            RustHost.UiAtlasDirtyBandUnion(y0, y1, p.Y0, p.Y1, Side, out y0, out y1);
        return y1 > y0;
    }

    /// <summary>Build or refresh CPU mip levels lazily when GL fallback uploads a sheet baked without CPU mips or
    /// updated by incremental shelf-appends.</summary>
    internal void EnsureMips(int forPatchSeq)
    {
        lock (_mipLock)
        {
            if (Side <= 0 || (Mips.Length > 0 && _mipsPatchSeq == forPatchSeq)) return;
            Mips = BuildMips(Pixels, Side);
            FieldMips = BuildMips(Field, Side);
            _mipsPatchSeq = forPatchSeq;
        }
    }

    /// <summary>Row-shelf packer over a <see cref="Side"/>² square, backed by the Verus-verified Rust packer
    /// proving in-bounds and padded-disjoint placement.</summary>
    internal struct Shelf
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct NativePacker { public int Side, Pad, X, Y, RowH; }
        [StructLayout(LayoutKind.Sequential)]
        private struct NativePlace { public byte Ok, Pad0, Pad1, Pad2; public int X, Y; }

        [DllImport("cxrs")] private static extern byte cxrs_shelf_init(int side, int pad, out NativePacker p);
        [DllImport("cxrs")] private static extern byte cxrs_shelf_try_place(ref NativePacker p, int w, int h, out NativePlace r);

        private NativePacker _p;
        public Shelf(int side) { cxrs_shelf_init(side, Pad, out _p); }
        internal Shelf(int side, int pad, int x, int y, int rowH) { _p = new NativePacker { Side = side, Pad = pad, X = x, Y = y, RowH = rowH }; }
        public bool TryPlace(int w, int h, out int x, out int y)
        {
            byte ok = cxrs_shelf_try_place(ref _p, w, h, out var r);
            x = r.X; y = r.Y;
            return ok != 0;
        }
    }


    /// <summary>Codepoints in <see cref="TextRig.Ranges"/> that legitimately have an empty outline.</summary>
    internal static bool IsBlankCodepoint(int cp) => cp is 0x0020 or 0x00A0 or 0x00AD;

    /// <summary>Fills a codepoint the typeface has no visible glyph for (index 0 or empty outline) from the default
    /// typeface's face at the same px -- same sheet, so the copied UVs stay valid -- never as a .notdef box, and
    /// logs the gap per range. When the default itself has no visible glyph (or has not yet been filled), falls back
    /// to the icon font's twin when distinct, else stays an advance-only blank. Icon rows always route there.</summary>
    private static void FillMissing(IReadOnlyList<FaceRequest> reqs, GlyphAtlas[] faces,
                                    List<(int Face, int Cp, int Range, float Advance)> missing,
                                    Dictionary<float, int> defaultByPx, Dictionary<float, int> iconByPx,
                                    (int lo, int hi, string name, bool icon)[] ranges, ExtenderLog log)
    {
        if (missing.Count == 0) return;
        var perFace = new int[reqs.Count, ranges.Length];
        foreach ((int f, int cp, int ri, float adv) in missing)
        {
            int d = (ranges[ri].icon ? iconByPx : defaultByPx)[reqs[f].Px];
            if (!ranges[ri].icon || d == f) perFace[f, ri]++;
            if (d != f && faces[d].TryGet(cp, out Glyph g) && g.W > 0) faces[f].Store(cp, g);
            else if (!ranges[ri].icon && iconByPx[reqs[f].Px] is int ic && ic != f && faces[ic].TryGet(cp, out Glyph gi) && gi.W > 0)
                faces[f].Store(cp, gi);
            else faces[f].Store(cp, new Glyph { Advance = adv });
        }
        for (int f = 0; f < reqs.Count; f++)
        {
            var sb = new System.Text.StringBuilder();
            for (int ri = 0; ri < ranges.Length; ri++)
                if (perFace[f, ri] > 0) sb.Append(sb.Length == 0 ? "" : ", ").Append($"{ranges[ri].name} {perFace[f, ri]}/{ranges[ri].hi - ranges[ri].lo + 1}");
            if (sb.Length > 0)
                log.Info($"AtlasSheet: face {reqs[f].Typeface} @ {reqs[f].Px}px missed {sb}" +
                         (defaultByPx[reqs[f].Px] != f ? $" (filled from {reqs[0].Typeface})"
                          : iconByPx[reqs[f].Px] != f ? $" (filled from {reqs[iconByPx[reqs[f].Px]].Typeface})" : " (default face: left blank)"));
        }
    }

    /// <summary>One measured glyph awaiting placement: its face, codepoint, box, and (after packing) its texel origin. A
    /// bitmap font's holds its own <see cref="Texels"/>; its black layer, or the game's outline, is the box after it (<see cref="Under"/>).</summary>
    private struct Box { public int Face, Cp, W, H, X0, Y0, X, Y, Cx0, Cy0, Cx1, Cy1; public float Advance, Scale; public IntPtr Field; public byte[]? Texels; public bool Under; }

    /// <summary>Pack boxes into a square, doubling the side on overflow. Returns the side that fit, or 0 past the ceiling.
    /// The solid block is always the first placement.</summary>
    private static int Pack(Span<Box> boxes, int side, out int solidX, out int solidY)
        => Pack(boxes, side, out solidX, out solidY, out _);

    /// <summary>Pack boxes into a square, doubling the side on overflow, and return the live shelf cursor after placement.</summary>
    private static int Pack(Span<Box> boxes, int side, out int solidX, out int solidY, out Shelf placed)
    {
        int n = boxes.Length;
        int[] ws = n > 0 ? new int[n] : Array.Empty<int>();
        int[] hs = n > 0 ? new int[n] : Array.Empty<int>();
        int[] xs = n > 0 ? new int[n] : Array.Empty<int>();
        int[] ys = n > 0 ? new int[n] : Array.Empty<int>();
        for (int i = 0; i < n; i++) { ws[i] = boxes[i].W; hs[i] = boxes[i].H; }
        int fitted = RustHost.UiAtlasPackBoxesGrow(ws, hs, side, xs, ys, out RustPackPlanResult plan);
        if (fitted <= 0)
        {
            solidX = solidY = 0;
            placed = default;
            return 0;
        }
        for (int i = 0; i < n; i++) { boxes[i].X = xs[i]; boxes[i].Y = ys[i]; }
        solidX = plan.SolidX;
        solidY = plan.SolidY;
        placed = new Shelf(plan.PackerSide, plan.PackerPad, plan.PackerX, plan.PackerY, plan.PackerRowH);
        return fitted;
    }

    private static bool StbttReady => EngineFn.StbttInitFont != null && EngineFn.StbttScaleForPixelHeight != null
        && EngineFn.StbttGetCodepointSDF != null && EngineFn.StbttFreeSDF != null
        && EngineFn.StbttMakeCodepointBitmap != null && EngineFn.StbttGetCodepointBitmapBox != null;

    /// <summary>Interleave rows <c>[y0, y1)</c> of <paramref name="pixels"/> and <paramref name="field"/> into <paramref name="rg8"/>.</summary>
    private static void SyncRg8Rows(byte[] pixels, byte[] field, byte[] rg8, int side, int y0, int y1)
        => RustHost.UiAtlasInterleaveRg8Rows(pixels, field, rg8, side, y0, y1);

    /// <summary>Maximum font pixel height and maximum padded glyph SDF dimension accepted by <see cref="MeasureFaces"/>;
    /// keeps <c>w * h</c> well below 32-bit overflow inside the engine's <c>stbtt_GetGlyphSDF</c>.</summary>
    private const float MaxFontPx = 512f;
    private const int MaxGlyphDim = 1024;
    /// <summary>A face's distance-field budget, in padded box pixels × outline points summed over the glyphs it bakes:
    /// stb_truetype visits every point for every pixel, a few ns each. It is <see cref="SdfWorkPerPx2"/> per square px of
    /// the face's height plus <see cref="SdfWorkFloor"/> for the padding small faces are mostly made of. The heaviest
    /// real font measured, the game's own, needs about 32,500 per square px; a face past the budget is refused whole.</summary>
    private const long SdfWorkPerPx2 = 131_072, SdfWorkFloor = 1L << 27;

    [DllImport("cxrs")] private static extern uint cxrs_sfnt_glyph_points(byte* b, nuint len, int index, uint glyph);

    /// <summary>Accumulate glyph <paramref name="glyph"/>'s SDF pixel-point work and verify it stays within <paramref name="budget"/>.</summary>
    private static bool CheckSdfBudget(byte* fi, byte* font, in FaceRequest r, int cp, int glyph, float scale,
                                       ref long sdfWork, long budget)
    {
        int x0 = 0, y0 = 0, x1 = 0, y1 = 0;
        EngineFn.StbttGetCodepointBitmapBox(fi, cp, scale, scale, &x0, &y0, &x1, &y1);
        long bw = (long)x1 - x0, bh = (long)y1 - y0;
        uint pts = bw > 0 && bh > 0 && bw + 2L * SdfPad <= MaxGlyphDim && bh + 2L * SdfPad <= MaxGlyphDim
            ? cxrs_sfnt_glyph_points(font, (nuint)r.Font.Length, r.Index, (uint)glyph)
            : 0u;
        return RustHost.UiAtlasSdfBudgetStep(sdfWork, x0, y0, x1, y1, pts, budget, out sdfWork);
    }

    /// <summary>The codepoints the faces measured so far at <paramref name="px"/> could not draw themselves.</summary>
    private static HashSet<int> SentTo(float px, IReadOnlyList<FaceRequest> reqs, List<(int Face, int Cp, int Range, float Advance)> missing)
    {
        var sent = new HashSet<int>();
        foreach ((int f, int cp, _, _) in missing) if (reqs[f].Px == px) sent.Add(cp);
        return sent;
    }

    private static bool IsEmpty(byte* fi, int cp, float scale)
    {
        int x0 = 0, y0 = 0, x1 = 0, y1 = 0;
        EngineFn.StbttGetCodepointBitmapBox(fi, cp, scale, scale, &x0, &y0, &x1, &y1);
        return x1 <= x0 || y1 <= y0;
    }

    /// <summary>Measure glyphs for each request in <paramref name="reqs"/> using native <c>stbtt_fontinfo</c> buffers.</summary>
    private static bool MeasureFaces(IReadOnlyList<FaceRequest> reqs, (int lo, int hi, string name, bool icon)[] ranges,
                                     string iconTypeface, ExtenderLog? log, IntPtr[] infos, IntPtr[] fonts,
                                     GlyphAtlas[] faces, List<Box> boxes, List<(int Face, int Cp, int Range, float Advance)> missing)
    {
        var work = new List<(int Face, int Cp, int Range, float Scale, float Advance)>(reqs.Count * 256);
        for (int f = 0; f < reqs.Count; f++)
        {
            FaceRequest r = reqs[f];
            if (RustHost.BitmapFontIs(r.Font))
            {
                if (!MeasureBitmap(r, f, ranges, log, faces, boxes, missing)) return false;
                continue;
            }
            string? refusal = !float.IsFinite(r.Px) || r.Px <= 0f || r.Px > MaxFontPx ? $"its size is not within {MaxFontPx} px"
                            : Sfnt.RefusalForStb(r.Font, r.Index);
            if (refusal != null)
            {
                log?.Always($"AtlasSheet: refused invalid font '{r.Typeface}' (index {r.Index}, {r.Font.Length} bytes, {r.Px} px): {refusal}");
                return false;
            }
            byte* fi = (byte*)(infos[f] = Marshal.AllocHGlobal(FontInfoBytes));
            NativeMemory.Clear(fi, (nuint)FontInfoBytes);   // InitFont fills what it uses; zero the rest to be version-proof
            byte* fn = (byte*)(fonts[f] = Marshal.AllocHGlobal(r.Font.Length));   // stbtt keeps a pointer into this
            Marshal.Copy(r.Font, 0, fonts[f], r.Font.Length);
            // Start stb where the check above read the font: in a collection that is not offset 0, even for its first font.
            int offset = Sfnt.Offset(r.Font, r.Index);
            if (EngineFn.StbttInitFont(fi, fn, offset) == 0)
            {
                log?.Info($"AtlasSheet: stbtt_InitFont failed for {r.Typeface} (font {r.Index} of its file)");
                return false;
            }
            float scale = EngineFn.StbttScaleForPixelHeight(fi, r.Px);
            if (!float.IsFinite(scale) || scale <= 0f)
            {
                log?.Always($"AtlasSheet: refused non-positive scale for '{r.Typeface}'");
                return false;
            }

            var face = faces[f] = new GlyphAtlas();
            int asc = 0, desc = 0, gap = 0;
            if (EngineFn.StbttGetFontVMetrics != null) EngineFn.StbttGetFontVMetrics(fi, &asc, &desc, &gap);
            face.Ascent = asc * scale;
            face.LineHeight = (asc - desc + gap) * scale;
            int adv = 0, lsb = 0;
            if (EngineFn.StbttGetCodepointHMetrics != null) { EngineFn.StbttGetCodepointHMetrics(fi, ' ', &adv, &lsb); face.SpaceAdvance = adv * scale; }
            if (FontRegistry.LookOf(r.Typeface) is GameText look) face.UseGameLook(look, r.Px);

            bool isIconSrc = r.IconsOnly || r.Fill || r.Typeface == iconTypeface;
            HashSet<int>? sent = r.Fill ? SentTo(r.Px, reqs, missing) : null;
            long sdfWork = 0, sdfBudget = SdfWorkPerPx2 * (long)(r.Px * r.Px) + SdfWorkFloor;
            for (int ri = 0; ri < ranges.Length; ri++)
                for (int cp = ranges[ri].lo; cp <= ranges[ri].hi; cp++)
                {
                    if (r.IconsOnly && !ranges[ri].icon || sent != null && !sent.Contains(cp)) continue;
                    int ax = 0, al = 0;
                    if (EngineFn.StbttGetCodepointHMetrics != null) EngineFn.StbttGetCodepointHMetrics(fi, cp, &ax, &al);
                    float advance = ax * scale;
                    if (ranges[ri].icon && !isIconSrc) { missing.Add((f, cp, ri, advance)); continue; }   // routed, not measured
                    int glyph = EngineFn.StbttFindGlyphIndex != null ? EngineFn.StbttFindGlyphIndex(fi, cp) : -1;
                    if (glyph == 0)
                    {
                        if (r.IconsOnly) { face.Store(cp, new Glyph { Advance = advance }); continue; }   // no fill source: blank
                        missing.Add((f, cp, ri, advance)); continue;
                    }
                    // An empty outline falls back like an unmapped glyph; known here, so a fill face after this one bakes it.
                    if (!r.IconsOnly && !IsBlankCodepoint(cp) && IsEmpty(fi, cp, scale)) { missing.Add((f, cp, ri, advance)); continue; }
                    if (glyph > 0 && !CheckSdfBudget(fi, fn, r, cp, glyph, scale, ref sdfWork, sdfBudget))
                    {
                        log?.Always($"AtlasSheet: refused font '{r.Typeface}' at {r.Px} px -- its glyphs' distance fields pass the bake budget ({sdfBudget} pixel-points)");
                        return false;
                    }
                    work.Add((f, cp, ri, scale, advance));
                }
        }
        int total = work.Count;
        if (total == 0) return true;
        var results = new Box[total];
        int workers = total < 64 ? 1 : Math.Clamp(Environment.ProcessorCount, 1, 8);
        void RunSlice(int idx)
        {
            var item = work[idx];
            byte* fi = (byte*)infos[item.Face];
            int cx0 = 0, cy0 = 0, cx1 = 0, cy1 = 0;
            EngineFn.StbttGetCodepointBitmapBox(fi, item.Cp, item.Scale, item.Scale, &cx0, &cy0, &cx1, &cy1);
            long boxW = (long)cx1 - cx0;
            long boxH = (long)cy1 - cy0;
            // Load-bearing: the font check passes a blank single-point glyph on the strength of this return, since the
            // engine's stb_truetype reads past its buffer shaping one (sfnt_local_stb_refusal).
            if (boxW <= 0 || boxH <= 0) return;
            if (boxW + 2L * SdfPad > MaxGlyphDim || boxH + 2L * SdfPad > MaxGlyphDim) { results[idx].W = -1; return; }
            int gw = 0, gh = 0, x0 = 0, y0 = 0;
            byte* field = EngineFn.StbttGetCodepointSDF(fi, item.Scale, item.Cp, SdfPad, SdfEdge, SdfEdge / (float)SdfPad, &gw, &gh, &x0, &y0);
            if (field == null) return;
            if (gw <= 0 || gh <= 0 || gw > MaxGlyphDim || gh > MaxGlyphDim)
            {
                EngineFn.StbttFreeSDF(field, null);
                if (gw > MaxGlyphDim || gh > MaxGlyphDim) results[idx].W = -1;
                return;
            }
            results[idx] = new Box
            {
                Face = item.Face, Cp = item.Cp, W = gw, H = gh, X0 = x0, Y0 = y0,
                Cx0 = cx0, Cy0 = cy0, Cx1 = cx1, Cy1 = cy1,
                Advance = item.Advance, Scale = item.Scale, Field = (IntPtr)field,
            };
        }
        if (workers == 1)
        {
            for (int i = 0; i < total; i++) RunSlice(i);
        }
        else
        {
            int next = -1;
            var threads = new Thread[workers];
            for (int w = 0; w < workers; w++)
            {
                threads[w] = new Thread(() =>
                {
                    while (true)
                    {
                        int idx = Interlocked.Increment(ref next);
                        if (idx >= total) break;
                        RunSlice(idx);
                    }
                })
                { Name = $"cx-sdf-{w}", IsBackground = true };
                threads[w].Start();
            }
            for (int w = 0; w < workers; w++) threads[w].Join();
        }
        for (int i = 0; i < total; i++)
        {
            Box b = results[i];
            if (b.Field != IntPtr.Zero)
            {
                boxes.Add(b);
                if (faces[b.Face].Look != null) boxes.Add(b with { Field = IntPtr.Zero, Under = true });
                continue;
            }
            var item = work[i];
            // A non-blank codepoint whose glyph outline is empty (zero contours) falls back like an unmapped glyph.
            if (b.W == 0 && !reqs[item.Face].IconsOnly && !IsBlankCodepoint(item.Cp))
                missing.Add((item.Face, item.Cp, item.Range, item.Advance));
            else
                faces[item.Face].Store(item.Cp, new Glyph { Advance = item.Advance });
        }
        return true;
    }

    /// <summary>Copy placed SDF + coverage boxes into <paramref name="pixels"/> / <paramref name="field"/> and record glyph UVs.</summary>
    private static void RasterizeBoxes(Span<Box> bs, IntPtr[] infos, byte[] pixels, byte[] field, int side, GlyphAtlas[] faces,
                                       out int dirtyY0, out int dirtyY1)
    {
        dirtyY0 = 0; dirtyY1 = 0;
        for (int i = 0; i < bs.Length; i++)
        {
            ref Box b = ref bs[i];
            if (b.Texels != null)
            {
                PlaceBitmap(b, pixels, field, side, faces[b.Face]);
                RustHost.UiAtlasDirtyBandUnion(dirtyY0, dirtyY1, b.Y, b.Y + b.H, side, out dirtyY0, out dirtyY1);
                continue;
            }
            if (b.Under)   // the letter before it filled this box
            {
                RustHost.UiAtlasDirtyBandUnion(dirtyY0, dirtyY1, b.Y, b.Y + b.H, side, out dirtyY0, out dirtyY1);
                continue;
            }
            Native.CopyRows(b.Field, b.W, b.H, field, side, b.X, b.Y);
            // the coverage box sits inside the field's padded one; clamped so a box stb rounds differently cannot spill
            RustCoverageSubrect sub = RustHost.UiAtlasClampCoverageSubrect(b.X0, b.Y0, b.W, b.H, b.Cx0, b.Cy0, b.Cx1, b.Cy1);
            if (sub.Cw > 0 && sub.Ch > 0)
            {
                int pixAt = (b.Y + sub.Oy) * side + b.X + sub.Ox;
                fixed (byte* px = pixels.AsSpan(pixAt))
                    EngineFn.StbttMakeCodepointBitmap((byte*)infos[b.Face], px, sub.Cw, sub.Ch, side, b.Scale, b.Scale, b.Cp);
            }
            RustHost.UiAtlasDirtyBandUnion(dirtyY0, dirtyY1, b.Y, b.Y + b.H, side, out dirtyY0, out dirtyY1);
            (float u0, float v0, float u1, float v1) = RustHost.UiGlyphUvRect(b.X, b.Y, b.W, b.H, side);
            var g = new Glyph
            {
                U0 = u0, V0 = v0,
                U1 = u1, V1 = v1,
                W = b.W, H = b.H, XOff = b.X0, YOff = b.Y0, Advance = b.Advance,
            };
            if (faces[b.Face].Look is GameText look && i + 1 < bs.Length && bs[i + 1].Under)
            {
                ref Box under = ref bs[i + 1];
                if (RustHost.GameTextFilter(pixels, side, b.X, b.Y, under.X, under.Y, b.W, b.H, look.Contrast, look.Outline))
                    (g.UnderU, g.UnderV) = ((under.X - b.X) / (float)side, (under.Y - b.Y) / (float)side);
            }
            faces[b.Face].Store(b.Cp, g);
        }
    }

    /// <summary>
    /// Bake every request (first = default) over the given codepoint ranges into one sheet, starting at
    /// <paramref name="startSide"/>. Rows flagged <c>icon</c> come from <paramref name="icon"/> for EVERY face;
    /// when the default typeface IS that font (the same byte array) its twins are the source. Cold. Null -- the
    /// caller keeps its old sheet -- if stbtt isn't linked in (headless), a font fails to init, or the side overflows.
    /// </summary>
    public static AtlasSheet? Bake(IReadOnlyList<FaceRequest> reqs, (int lo, int hi, string name, bool icon)[] ranges,
        (string Name, byte[]? Font) icon, int startSide, ExtenderLog log, bool buildMips = true)
    {
        if (!StbttReady && !(reqs.All(r => RustHost.BitmapFontIs(r.Font)) && icon.Font == null))
        {
            log.Info("AtlasSheet: stbtt exports unresolved (headless?); skipping bake");
            return null;
        }
        if (reqs.Count == 0) return null;
        long t0 = System.Diagnostics.Stopwatch.GetTimestamp();
        var list = reqs.DistinctBy(r => (r.Typeface, r.Px)).ToList();   // SetFont may land the default on an extra face's size
        // Every extra face gets a default-typeface twin at its px, the source of its coverage fills.
        var defaultByPx = new Dictionary<float, int>();
        for (int i = 0; i < list.Count; i++) if (!list[i].IconsOnly && list[i].Typeface == list[0].Typeface) defaultByPx[list[i].Px] = i;
        for (int i = 0; i < list.Count; i++)
            if (!list[i].IconsOnly && !defaultByPx.ContainsKey(list[i].Px)) { defaultByPx[list[i].Px] = list.Count; list.Add(list[0] with { Px = list[i].Px }); }
        // the icon rows' source face per px -- the default's twins when the default is the icon font, else an icon-font
        // face asked for at that px, or a fill twin, last in the list so every face that sends it glyphs is measured first.
        Dictionary<float, int> iconByPx = defaultByPx;
        if (icon.Font != null && !ReferenceEquals(icon.Font, list[0].Font))
        {
            iconByPx = new Dictionary<float, int>();
            for (int i = 0; i < list.Count; i++) if (list[i].Typeface == icon.Name) iconByPx[list[i].Px] = i;
            foreach (float px in defaultByPx.Keys)
                if (!iconByPx.ContainsKey(px)) { iconByPx[px] = list.Count; list.Add(new FaceRequest(icon.Name + FillSuffix, icon.Font, px, Fill: true)); }
        }
        reqs = list;
        string iconTypeface = icon.Font != null && !ReferenceEquals(icon.Font, list[0].Font) ? icon.Name : list[0].Typeface;
        var missing = new List<(int Face, int Cp, int Range, float Advance)>();

        var sheet = new AtlasSheet { _ranges = ranges, _icon = icon, _defaultReq = list[0], _log = log };
        var faces = new GlyphAtlas[reqs.Count];
        var boxes = new List<Box>(reqs.Count * 512);
        var infos = new IntPtr[reqs.Count];
        var fonts = new IntPtr[reqs.Count];
        try
        {
            if (!MeasureFaces(reqs, ranges, iconTypeface, log, infos, fonts, faces, boxes, missing)) return null;

            Span<Box> bs = CollectionsMarshal.AsSpan(boxes);
            int side = Pack(bs, startSide, out int sx, out int sy, out Shelf placed);
            if (side == 0)
            {
                log.Info($"AtlasSheet: REFUSED -- {reqs.Count} face(s) / {boxes.Count} glyphs do not fit {MaxSide}²; previous atlas kept");
                return null;
            }
            sheet.Side = side;
            sheet._shelf = placed;
            sheet.Pixels = new byte[side * side];
            sheet.Field = new byte[side * side];
            sheet.Rg8 = new byte[side * side * 2];
            for (int y = 0; y < SolidSide; y++) for (int x = 0; x < SolidSide; x++) sheet.Pixels[(sy + y) * side + sx + x] = sheet.Field[(sy + y) * side + sx + x] = 255;
            (float su, float sv) = RustHost.UiSolidBlockUv(sx, sy, side);

            RasterizeBoxes(bs, infos, sheet.Pixels, sheet.Field, side, faces, out _, out _);
            SyncRg8Rows(sheet.Pixels, sheet.Field, sheet.Rg8, side, 0, side);

            if (buildMips)
            {
                sheet.Mips = BuildMips(sheet.Pixels, side);
                sheet.FieldMips = BuildMips(sheet.Field, side);
                sheet._mipsPatchSeq = 0;
            }
            FillMissing(reqs, faces, missing, defaultByPx, iconByPx, ranges, log);

            for (int f = 0; f < reqs.Count; f++)
            {
                faces[f].SolidU = su; faces[f].SolidV = sv;
                sheet._faces[(reqs[f].Typeface, reqs[f].Px)] = faces[f];
                log.Info($"AtlasSheet: face {reqs[f].Typeface} @ {reqs[f].Px}px: {faces[f].Count} glyphs (lineH={faces[f].LineHeight:F1})");
            }
            sheet.Default = faces[0];
            log.Info($"AtlasSheet: {reqs.Count} face(s) packed into {side}² as distance fields "
                   + $"(edge {SdfEdge}, {SdfPad} texel reach) in {System.Diagnostics.Stopwatch.GetElapsedTime(t0).TotalMilliseconds:F0} ms");
            return sheet;
        }
        finally
        {
            foreach (Box b in boxes) if (b.Field != IntPtr.Zero) EngineFn.StbttFreeSDF((byte*)b.Field, null);
            foreach (IntPtr p in infos) if (p != IntPtr.Zero) Marshal.FreeHGlobal(p);
            foreach (IntPtr p in fonts) if (p != IntPtr.Zero) Marshal.FreeHGlobal(p);
        }
    }

    /// <summary>What a fill twin's name ends in, so no ask for the icon font itself is answered with a face of a few glyphs.</summary>
    private const string FillSuffix = "|fill";

    /// <summary>Try to pack and rasterize ONLY <paramref name="req"/> (plus missing default/icon twins at the same px)
    /// into the remaining space of this sheet's live shelf cursor. Returns true without altering <c>Default</c> or
    /// existing glyph UVs when all new glyphs fit, leaving <paramref name="dirtyY0"/>..<paramref name="dirtyY1"/> set to
    /// the updated row band; returns false untouched on overflow so the caller can fall back to a full re-bake.</summary>
    public bool TryAppendFace(FaceRequest req, out int dirtyY0, out int dirtyY1)
    {
        dirtyY0 = dirtyY1 = 0;
        if (_faces.ContainsKey((req.Typeface, req.Px))) return true;
        if (!StbttReady || _ranges.Length == 0 || Side <= 0 || Default == null || Rg8.Length != Side * Side * 2) return false;
        long t0 = System.Diagnostics.Stopwatch.GetTimestamp();
        var added = new List<FaceRequest> { req };
        if (!req.IconsOnly && _defaultReq.Typeface.Length > 0 && req.Typeface != _defaultReq.Typeface
            && !_faces.ContainsKey((_defaultReq.Typeface, req.Px)))
            added.Add(_defaultReq with { Px = req.Px });
        bool customIcon = _icon.Font != null && !ReferenceEquals(_icon.Font, _defaultReq.Font);
        bool ownIcons = req.Typeface == _icon.Name || _faces.ContainsKey((_icon.Name, req.Px));
        string iconTypeface = !customIcon ? _defaultReq.Typeface : ownIcons ? _icon.Name : _icon.Name + FillSuffix;
        if (!req.IconsOnly && customIcon && !ownIcons && !_faces.ContainsKey((iconTypeface, req.Px)))
            added.Add(new FaceRequest(iconTypeface, _icon.Font!, req.Px, Fill: true));

        var missing = new List<(int Face, int Cp, int Range, float Advance)>();
        var faces = new GlyphAtlas[added.Count];
        var boxes = new List<Box>(added.Count * 256);
        var infos = new IntPtr[added.Count];
        var fonts = new IntPtr[added.Count];
        try
        {
            if (!MeasureFaces(added, _ranges, iconTypeface, _log, infos, fonts, faces, boxes, missing)) return false;

            Shelf probe = _shelf;
            Span<Box> bs = CollectionsMarshal.AsSpan(boxes);
            for (int i = 0; i < bs.Length; i++)
                if (!probe.TryPlace(bs[i].W, bs[i].H, out bs[i].X, out bs[i].Y)) return false;

            _shelf = probe;
            if (bs.Length > 0)
            {
                RasterizeBoxes(bs, infos, Pixels, Field, Side, faces, out int y0, out int y1);
                if (y1 > y0)
                {
                    dirtyY0 = Math.Max(0, y0);
                    dirtyY1 = Math.Min(Side, y1);
                    SyncRg8Rows(Pixels, Field, Rg8, Side, dirtyY0, dirtyY1);
                    int nextSeq = RustHost.UiAtlasAdvanceEpoch(_patchSeq);
                    System.Threading.Volatile.Write(ref _patches, new DirtyPatch(nextSeq, dirtyY0, dirtyY1, _patches));
                    System.Threading.Volatile.Write(ref _patchSeq, nextSeq);
                }
            }

            foreach ((int f, int cp, int ri, float adv) in missing)
            {
                float px = added[f].Px;
                string target = _ranges[ri].icon ? iconTypeface : _defaultReq.Typeface;
                if (target == added[f].Typeface && !_ranges[ri].icon && customIcon) target = iconTypeface;
                GlyphAtlas? src = target != added[f].Typeface ? ResolveFace(target, px, added, faces, _faces) : null;
                if (src != null && src.TryGet(cp, out Glyph g) && g.W > 0) faces[f].Store(cp, g);
                else if (customIcon && !_ranges[ri].icon && iconTypeface != target
                         && ResolveFace(iconTypeface, px, added, faces, _faces) is { } iconSrc
                         && iconSrc.TryGet(cp, out Glyph gi) && gi.W > 0)
                    faces[f].Store(cp, gi);
                else faces[f].Store(cp, new Glyph { Advance = adv });
            }

            float su = Default.SolidU, sv = Default.SolidV;
            for (int f = 0; f < added.Count; f++)
            {
                faces[f].SolidU = su; faces[f].SolidV = sv;
                _faces[(added[f].Typeface, added[f].Px)] = faces[f];
                _log?.Info($"AtlasSheet: appended face {added[f].Typeface} @ {added[f].Px}px: {faces[f].Count} glyphs (rows {dirtyY0}..{dirtyY1} of {Side}² in {System.Diagnostics.Stopwatch.GetElapsedTime(t0).TotalMilliseconds:F0} ms)");
            }
            return true;
        }
        finally
        {
            foreach (Box b in boxes) if (b.Field != IntPtr.Zero) EngineFn.StbttFreeSDF((byte*)b.Field, null);
            foreach (IntPtr p in infos) if (p != IntPtr.Zero) Marshal.FreeHGlobal(p);
            foreach (IntPtr p in fonts) if (p != IntPtr.Zero) Marshal.FreeHGlobal(p);
        }
    }

    private static GlyphAtlas? ResolveFace(string typeface, float px, List<FaceRequest> added, GlyphAtlas[] newFaces,
                                           ConcurrentDictionary<(string, float), GlyphAtlas> existing)
    {
        for (int i = 0; i < added.Count; i++) if (added[i].Typeface == typeface && added[i].Px == px) return newFaces[i];
        return existing.TryGetValue((typeface, px), out GlyphAtlas? found) ? found : null;
    }

    /// <summary>2x2 box filter, level by level, down to <see cref="MipLevels"/>-1. Pure: the self-check drives it.</summary>
    internal static byte[][] BuildMips(byte[] level0, int side)
    {
        var mips = new byte[MipLevels - 1][];
        byte[] src = level0; int s = side;
        for (int l = 0; l < mips.Length; l++)
        {
            int d = s >> 1;
            var dst = new byte[d * d];
            RustHost.UiAtlasBuildMipLevel(src, s, dst);
            mips[l] = dst; src = dst; s = d;
        }
        return mips;
    }

    /// <summary>Test-only: register a face without a native bake.</summary>
    internal void AddTestFace(string typeface, float px, GlyphAtlas face)
    {
        _faces[(typeface, px)] = face;
        Default ??= face;
    }

    /// <summary>pack-and-grow (a box set that overflows 64² fits 128², one past the ceiling is refused,
    /// the solid block is placed first) and the face lookup, with no GL context and no stbtt.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        var boxes = new Box[100];
        for (int i = 0; i < boxes.Length; i++) { boxes[i].W = 10; boxes[i].H = 10; }
        int side = Pack(boxes, 64, out int sx, out int sy);
        check.Expect(side == 256, $"grow: expected 256, got {side}");
        check.Expect(sx == 0 && sy == 0, "solid block is the first placement");
        check.Expect(boxes[0].X == SolidSide + Pad && boxes[0].Y == 0, "first glyph sits right of the solid block");
        var seen = new HashSet<(int, int)>();
        foreach (Box b in boxes) check.Expect(seen.Add((b.X, b.Y)) && b.X + b.W <= side && b.Y + b.H <= side, "placements unique and in bounds");

        // the gutter's side cost on a realistic set (one 18px face is ~600 glyph boxes), and the box filter.
        var dense = new Box[600];
        for (int i = 0; i < dense.Length; i++) { dense[i].W = 12; dense[i].H = 14; }
        int padded = Pack(dense, 64, out _, out _);
        int unpadded = (int)System.Math.Ceiling(System.Math.Sqrt(600 * 13 * 15));
        log.Info($"AtlasSheet.SelfCheck: 600 12x14 boxes pack into {padded}² at Pad={Pad} (~{unpadded}² of area at a 1px gutter)");
        check.Expect(padded > 0, "padded pack fits under the ceiling");
        var lv0 = new byte[8 * 8];
        for (int i = 0; i < 4; i++) for (int j = 0; j < 4; j++) lv0[i * 8 + j] = 255;   // top-left 4x4 solid
        byte[][] mips = BuildMips(lv0, 8);
        check.Expect(mips.Length == MipLevels - 1 && mips[0].Length == 16 && mips[1].Length == 4, "level sizes 4² and 2²");
        check.Expect(mips[0][0] == 255 && mips[0][1] == 255 && mips[0][2] == 0 && mips[0][4] == 255 && mips[0][5] == 255, "level 1 keeps the solid 2x2 and zero elsewhere");
        check.Expect(mips[1][0] == 255 && mips[1][1] == 0 && mips[1][3] == 0, "level 2 is one solid texel");
        lv0[1] = 0; lv0[8] = 0; lv0[9] = 0;
        check.Expect(BuildMips(lv0, 8)[0][0] == 64, "box filter averages with rounding (255/4 -> 64)");

        var big = new Box[1]; big[0].W = big[0].H = MaxSide + 1;
        check.Expect(Pack(big, 64, out _, out _) == 0, "past the ceiling is a refusal");

        var sheet = new AtlasSheet();
        var a = new GlyphAtlas { LineHeight = 18 }; var b2 = new GlyphAtlas { LineHeight = 14 };
        sheet.AddTestFace("ui.ttf", 18f, a); sheet.AddTestFace("ui.ttf", 14f, b2);
        check.Expect(sheet.Default == a, "first face is the default");
        check.Expect(sheet.TryFace("ui.ttf", 14f, out GlyphAtlas f) && f == b2, "face lookup by (typeface, px)");
        check.Expect(!sheet.TryFace("ui.ttf", 20f, out _), "unbaked face misses");

        // icon rows fill from the icon font's face, text rows from the default's; a routed icon is no coverage gap.
        var rq = new[] { new FaceRequest("arial", new byte[1], 18f), new FaceRequest("embedded", new byte[1], 18f), new FaceRequest("extra", new byte[1], 18f) };
        var fc = new[] { new GlyphAtlas(), new GlyphAtlas(), new GlyphAtlas() };
        fc[0].Store('a', new Glyph { W = 3, Advance = 3 });
        fc[1].Store(0x2699, new Glyph { W = 5, Advance = 7 });
        var rg = new[] { (0x0061, 0x0061, "a", false), (0x2699, 0x2699, "gear", true) };
        var miss = new List<(int, int, int, float)> { (0, 0x2699, 1, 1f), (2, 0x2699, 1, 1f), (2, 'a', 0, 1f) };
        FillMissing(rq, fc, miss, new() { [18f] = 0 }, new() { [18f] = 1 }, rg, log);
        check.Expect(fc[0].TryGet(0x2699, out Glyph g0) && g0.W == 5 && g0.Advance == 7, "the default face takes its gear from the icon font");
        check.Expect(fc[2].TryGet(0x2699, out Glyph g2) && g2.W == 5, "an extra face takes its gear from the icon font too");
        check.Expect(fc[2].TryGet('a', out Glyph ga) && ga.W == 3, "a text gap still fills from the default face");

        // When both an extra face and its default twin miss the same visible codepoint, the extra face must still
        // fall back to the embedded icon font regardless of face order or a blank default entry.
        var rq2 = new[] { new FaceRequest("custom", new byte[1], 30f), new FaceRequest("default", new byte[1], 30f), new FaceRequest("embedded", new byte[1], 30f) };
        var fc2 = new[] { new GlyphAtlas(), new GlyphAtlas(), new GlyphAtlas() };
        fc2[1].Store(0x0416, new Glyph { Advance = 8 });   // blank default entry (W == 0) must not shadow embedded
        fc2[2].Store(0x0414, new Glyph { W = 6, Advance = 9 });
        fc2[2].Store(0x0416, new Glyph { W = 7, Advance = 10 });
        var rg2 = new[] { (0x0400, 0x04FF, "Cyrillic", false) };
        var miss2 = new List<(int, int, int, float)> { (0, 0x0414, 0, 1f), (1, 0x0414, 0, 1f), (0, 0x0416, 0, 1f) };
        FillMissing(rq2, fc2, miss2, new() { [30f] = 1 }, new() { [30f] = 2 }, rg2, log);
        check.Expect(fc2[0].TryGet(0x0414, out Glyph gx0) && gx0.W == 6 && gx0.Advance == 9,
                     "extra face before its default twin fills shared gap from embedded");
        check.Expect(fc2[1].TryGet(0x0414, out Glyph gx1) && gx1.W == 6,
                     "default twin also fills from embedded");
        check.Expect(fc2[0].TryGet(0x0416, out Glyph gx2) && gx2.W == 7,
                     "extra face skips a zero-width default entry and fills from embedded");

        // A fill twin bakes what the faces at its own height lack, from either face and once each, and nothing of another height's.
        var rq3 = new[] { new FaceRequest("default", new byte[1], 30f), new FaceRequest("custom", new byte[1], 30f), new FaceRequest("default", new byte[1], 18f) };
        var miss3 = new List<(int, int, int, float)> { (0, 0x2699, 0, 1f), (1, 0x2699, 0, 1f), (1, 0x0414, 0, 1f), (2, 0x0416, 0, 1f) };
        check.Expect(SentTo(30f, rq3, miss3).SetEquals(new[] { 0x2699, 0x0414 }), "a fill twin bakes only what the faces at its height send it");

        check.Expect(IsBlankCodepoint(0x0020) && IsBlankCodepoint(0x00A0) && IsBlankCodepoint(0x00AD)
                  && !IsBlankCodepoint(0x00D7) && !IsBlankCodepoint('x') && !IsBlankCodepoint(0x2014),
                     "IsBlankCodepoint marks only whitespace/soft-hyphen as legitimately empty");

        // Close button × (U+00D7) must be an icon row so custom fonts cannot hide flat close buttons,
        // and Latin-1 ranges around it must remain contiguous and non-overlapping.
        bool closeIsIcon = false, d6IsText = false, d8IsText = false, rangesOrdered = true;
        int prevHi = -1;
        foreach (var r in TextRig.Ranges)
        {
            if (r.lo > r.hi || r.lo <= prevHi) rangesOrdered = false;
            prevHi = r.hi;
            if (r.lo <= 0x00D7 && 0x00D7 <= r.hi) closeIsIcon = r.icon;
            if (r.lo <= 0x00D6 && 0x00D6 <= r.hi) d6IsText = !r.icon;
            if (r.lo <= 0x00D8 && 0x00D8 <= r.hi) d8IsText = !r.icon;
        }
        check.Expect(rangesOrdered && closeIsIcon && d6IsText && d8IsText,
                     "TextRig.Ranges routes U+00D7 (×) as an icon row between non-overlapping Latin-1 text ranges");

        log.Info(check.Ok ? "AtlasSheet.SelfCheck OK" : "AtlasSheet.SelfCheck FAILED");
    }
}
