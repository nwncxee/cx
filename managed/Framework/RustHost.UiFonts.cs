using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustCoverageSubrect
{
    public int Ox, Oy, Cw, Ch;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustPackPlanResult
{
    public int Side, SolidX, SolidY;
    public int PackerSide, PackerPad, PackerX, PackerY, PackerRowH;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSfntMetrics
{
    public int Weight, Width, VarMin, VarMax;
    public byte Italic, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustNameRecordSpan
{
    public nuint Off, Len;
    public byte Encoding, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustFcMatchParsed
{
    public byte Ok, _p0, _p1, _p2;
    public nuint PathStart, PathEnd;
    public int Index;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustFaceKeyParsed
{
    public byte Ok, Italic, _p0, _p1;
    public nuint FamilyLen;
    public int Weight;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustColorTokenMatch
{
    public byte Len, Open, _p0, _p1;
    public uint Rgb;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustScissorRect
{
    public int X, Y, W, H;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustWrapBreak
{
    public nuint End, Next;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustEllipsisPlan
{
    public nuint PrefixLen;
    public byte Truncated, _p0, _p1, _p2;
}

public static unsafe partial class RustHost
{
    internal const byte UiFontFaceKeyBuiltIn = 0;
    internal const byte UiFontFaceKeyPlain = 1;
    internal const byte UiFontFaceKeyFamilyFace = 2;

    internal const byte UiFontNameEncNone = 0;
    internal const byte UiFontNameEncUtf16Be = 1;
    internal const byte UiFontNameEncLatin1 = 2;

    // ---- Font Registry / Catalog / Content ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uifonts_clamp_weight(int weight, int lo, int hi);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uifonts_normalize_style(int style);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uifonts_normalize_width_class(int width);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_effective_weight_style(
        int uiW, int uiS, int elemW, int elemS, int* outW, int* outS);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_needs_synthetic_slant(byte runSlant, byte faceIsItalic);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_classify_face_key(
        byte isDefault, byte builtinDefault, byte isDeclaredOrEntry, byte inCatalog);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_is_family_selectable(
        byte isDefault, byte builtinDefault, byte isDeclaredOrEntry, byte inCatalog);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_resolve_content_precedence(
        byte hasServer, byte hasGame, byte hasInstalled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_source_accepted_in_content(byte source);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uifonts_nearest_weight(int* have, int count, int want);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_pick_builtin_face(int weight, byte italic);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uifonts_pick_catalog_face(
        int* weights, byte* italics, int* varMins, int* varMaxs,
        int count, int wantWeight, byte wantItalic, int* outWeight);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_uifonts_content_edge_key(long contentEdge, byte inModule);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_sfnt_parse_os2_fvar(
        byte* os2, nuint os2Len, byte* fvar, nuint fvarLen, RustSfntMetrics* outMetrics);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_sfnt_find_name_record(
        byte* nameTable, nuint nameLen, ushort nameId, RustNameRecordSpan* outSpan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_parse_fc_match(
        byte* s, nuint len, RustFcMatchParsed* outParsed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_parse_face_key(
        byte* s, nuint len, RustFaceKeyParsed* outParsed);

    // ---- Glyph Atlas / AtlasSheet ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uifonts_atlas_total_bytes(int side);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_glyph_rect_in_sheet(int x, int y, int w, int h, int side);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_clamp_coverage_subrect(
        int bx0, int by0, int bw, int bh, int cx0, int cy0, int cx1, int cy1, RustCoverageSubrect* outRect);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uifonts_pack_boxes_grow(
        int* ws, int* hs, int count, int startSide, int* outXs, int* outYs, RustPackPlanResult* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_atlas_dirty_band_union(
        int curY0, int curY1, int addY0, int addY1, int side, int* outY0, int* outY1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uifonts_advance_atlas_epoch(int epoch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_sdf_budget_step(
        long curWork, int x0, int y0, int x1, int y1, uint glyphPoints, long budget, long* outWork);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_uifonts_build_mip_level(
        byte* src, nuint srcLen, nuint srcSide, byte* dst, nuint dstLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_uifonts_interleave_rg8_rows(
        byte* pixels, nuint pixelsLen, byte* field, nuint fieldLen,
        byte* rg8, nuint rg8Len, nuint side, nuint y0, nuint y1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uifonts_glyph_dense_slot(int cp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uifonts_glyph_sparse_lookup(int* cps, int count, int cp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_glyph_uv_rect(
        int x, int y, int w, int h, int side,
        float* outU0, float* outV0, float* outU1, float* outV1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_solid_block_uv(
        int sx, int sy, int side, float* outSu, float* outSv);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_uifonts_snap_coord(float v, byte snap);

    // ---- TextStyle & TextRig ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uifonts_clamp_font_ladder_px(int size, int uiFont);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_style_follows_ui(
        int size, byte isDefaultTypeface, int weight, int style);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uifonts_clamp_outline_level(int level);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_uifonts_face_px_scaled(int fontPx, int uiFontPx, float guiScale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_set_font_clamp_check(float px, float bakedPx, float* outClamped);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_uifonts_halo_radius_px(int level, float facePx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_uifonts_fill_halo_offsets(float px, float* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_uifonts_fill_c_resref(byte* src, nuint srcLen, byte* dst, nuint dstLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uifonts_prefer_medium_portrait(byte* name, nuint cap, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_replay_cmd_valid(
        int first, int count, int vertFloats, byte kind, int rowsAt, int rowCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_replay_scissor_rect(
        int cx, int cy, int cw, int ch, int viewH, RustScissorRect* outRect);

    // ---- UiText / Color Tokens / Wrap / Ellipsis ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_color_token_at_utf16(
        ushort* units, nuint len, nuint i, ushort* cpTable, RustColorTokenMatch* outMatch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_uifonts_color_pen_apply(
        uint* stack, nuint cap, nuint* depth, uint baseRgb, byte tokLen, byte tokOpen, uint tokRgb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_uifonts_utf16_prev_boundary(ushort* units, nuint len, nuint i);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_uifonts_utf16_snap_boundary(ushort* units, nuint len, nuint idx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_uifonts_lookup_glyph_advance(
        int cp, float* denseAdv, byte* denseOk, nuint denseLen,
        int* sparseCp, float* sparseAdv, nuint sparseLen, float spaceAdv);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_uifonts_measure_colored_utf16(
        ushort* units, nuint len, float spacing, ushort* cpTable,
        float* denseAdv, byte* denseOk, nuint denseLen,
        int* sparseCp, float* sparseAdv, nuint sparseLen, float spaceAdv);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_uifonts_measure_typed_utf16(
        ushort* units, nuint len,
        float* denseAdv, byte* denseOk, nuint denseLen,
        int* sparseCp, float* sparseAdv, nuint sparseLen, float spaceAdv);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_uifonts_tail_from_utf16(
        ushort* units, nuint len, float width,
        float* denseAdv, byte* denseOk, nuint denseLen,
        int* sparseCp, float* sparseAdv, nuint sparseLen, float spaceAdv);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_uifonts_scroll_to_caret_utf16(
        ushort* units, nuint len, int caret, int scroll, float width,
        float* denseAdv, byte* denseOk, nuint denseLen,
        int* sparseCp, float* sparseAdv, nuint sparseLen, float spaceAdv);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_uifonts_index_at_utf16(
        ushort* units, nuint len, int from, float offsetX,
        float* denseAdv, byte* denseOk, nuint denseLen,
        int* sparseCp, float* sparseAdv, nuint sparseLen, float spaceAdv);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_next_wrap_break(
        uint* advances, byte* isSpace, nuint len, nuint start, uint maxW, RustWrapBreak* outBreak);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uifonts_ellipsis_prefix_len(
        uint* advances, nuint len, uint maxW, uint ellipsisW, RustEllipsisPlan* outPlan);

    // -----------------------------------------------------------------------
    // Managed Wrappers
    // -----------------------------------------------------------------------

    internal static int UiFontClampWeight(int weight, int lo, int hi)
        => cxrs_uifonts_clamp_weight(weight, lo, hi);

    internal static int UiFontNormalizeStyle(int style)
        => cxrs_uifonts_normalize_style(style);

    internal static int UiFontNormalizeWidthClass(int width)
        => cxrs_uifonts_normalize_width_class(width);

    internal static (int Weight, int Style) UiFontEffectiveWeightStyle(int uiW, int uiS, int elemW, int elemS)
    {
        int w = 0, s = 0;
        cxrs_uifonts_effective_weight_style(uiW, uiS, elemW, elemS, &w, &s);
        return (w, s);
    }

    internal static bool UiFontNeedsSyntheticSlant(bool runSlant, bool faceIsItalic)
        => cxrs_uifonts_needs_synthetic_slant(runSlant ? (byte)1 : (byte)0, faceIsItalic ? (byte)1 : (byte)0) != 0;

    internal static byte UiFontClassifyFaceKey(bool isDefault, bool builtinDefault, bool isDeclaredOrEntry, bool inCatalog)
        => cxrs_uifonts_classify_face_key(
            isDefault ? (byte)1 : (byte)0,
            builtinDefault ? (byte)1 : (byte)0,
            isDeclaredOrEntry ? (byte)1 : (byte)0,
            inCatalog ? (byte)1 : (byte)0);

    internal static bool UiFontIsFamilySelectable(bool isDefault, bool builtinDefault, bool isDeclaredOrEntry, bool inCatalog)
        => cxrs_uifonts_is_family_selectable(
            isDefault ? (byte)1 : (byte)0,
            builtinDefault ? (byte)1 : (byte)0,
            isDeclaredOrEntry ? (byte)1 : (byte)0,
            inCatalog ? (byte)1 : (byte)0) != 0;

    internal static byte UiFontResolveContentPrecedence(bool hasServer, bool hasGame, bool hasInstalled)
        => cxrs_uifonts_resolve_content_precedence(
            hasServer ? (byte)1 : (byte)0,
            hasGame ? (byte)1 : (byte)0,
            hasInstalled ? (byte)1 : (byte)0);

    internal static bool UiFontSourceAcceptedInContent(byte source)
        => cxrs_uifonts_source_accepted_in_content(source) != 0;

    internal static int UiFontNearestWeight(ReadOnlySpan<int> have, int want)
    {
        if (have.Length == 0) return want;
        fixed (int* p = have)
            return cxrs_uifonts_nearest_weight(p, have.Length, want);
    }

    internal static byte UiFontPickBuiltInFace(int weight, bool italic)
        => cxrs_uifonts_pick_builtin_face(weight, italic ? (byte)1 : (byte)0);

    internal static int UiFontPickCatalogFace(
        ReadOnlySpan<int> weights, ReadOnlySpan<byte> italics,
        ReadOnlySpan<int> varMins, ReadOnlySpan<int> varMaxs,
        int wantWeight, bool wantItalic, out int resolvedWeight)
    {
        int n = weights.Length;
        resolvedWeight = wantWeight;
        if (n == 0 || italics.Length != n || varMins.Length != n || varMaxs.Length != n) return -1;
        int w = wantWeight;
        fixed (int* pw = weights)
        fixed (byte* pi = italics)
        fixed (int* pmin = varMins)
        fixed (int* pmax = varMaxs)
        {
            int idx = cxrs_uifonts_pick_catalog_face(pw, pi, pmin, pmax, n, wantWeight, wantItalic ? (byte)1 : (byte)0, &w);
            resolvedWeight = w;
            return idx;
        }
    }

    internal static long UiFontContentEdgeKey(long contentEdge, bool inModule)
        => cxrs_uifonts_content_edge_key(contentEdge, inModule ? (byte)1 : (byte)0);

    internal static RustSfntMetrics UiFontSfntParseOs2Fvar(ReadOnlySpan<byte> os2, ReadOnlySpan<byte> fvar)
    {
        RustSfntMetrics m = default;
        fixed (byte* po = os2)
        fixed (byte* pf = fvar)
            cxrs_uifonts_sfnt_parse_os2_fvar(po, (nuint)os2.Length, pf, (nuint)fvar.Length, &m);
        return m;
    }

    internal static RustNameRecordSpan UiFontSfntFindNameRecord(ReadOnlySpan<byte> nameTable, ushort nameId)
    {
        RustNameRecordSpan span = default;
        fixed (byte* pn = nameTable)
            cxrs_uifonts_sfnt_find_name_record(pn, (nuint)nameTable.Length, nameId, &span);
        return span;
    }

    internal static bool UiFontParseFcMatch(ReadOnlySpan<byte> utf8, out int pathStart, out int pathEnd, out int index)
    {
        RustFcMatchParsed parsed = default;
        fixed (byte* p = utf8)
        {
            if (cxrs_uifonts_parse_fc_match(p, (nuint)utf8.Length, &parsed) == 0)
            {
                pathStart = pathEnd = index = 0;
                return false;
            }
        }
        pathStart = (int)parsed.PathStart;
        pathEnd = (int)parsed.PathEnd;
        index = parsed.Index;
        return true;
    }

    internal static bool UiFontParseFaceKey(ReadOnlySpan<byte> utf8, out int familyLen, out int weight, out bool italic)
    {
        RustFaceKeyParsed parsed = default;
        fixed (byte* p = utf8)
        {
            if (cxrs_uifonts_parse_face_key(p, (nuint)utf8.Length, &parsed) == 0)
            {
                familyLen = weight = 0;
                italic = false;
                return false;
            }
        }
        familyLen = (int)parsed.FamilyLen;
        weight = parsed.Weight;
        italic = parsed.Italic != 0;
        return true;
    }

    internal static int UiAtlasTotalBytes(int side) => cxrs_uifonts_atlas_total_bytes(side);

    internal static bool UiAtlasRectInSheet(int x, int y, int w, int h, int side)
        => cxrs_uifonts_glyph_rect_in_sheet(x, y, w, h, side) != 0;

    internal static RustCoverageSubrect UiAtlasClampCoverageSubrect(
        int bx0, int by0, int bw, int bh, int cx0, int cy0, int cx1, int cy1)
    {
        RustCoverageSubrect r = default;
        cxrs_uifonts_clamp_coverage_subrect(bx0, by0, bw, bh, cx0, cy0, cx1, cy1, &r);
        return r;
    }

    internal static int UiAtlasPackBoxesGrow(
        ReadOnlySpan<int> ws, ReadOnlySpan<int> hs, int startSide,
        Span<int> outXs, Span<int> outYs, out RustPackPlanResult plan)
    {
        plan = default;
        int n = ws.Length;
        if (hs.Length != n || outXs.Length != n || outYs.Length != n) return 0;
        RustPackPlanResult p = default;
        fixed (int* pw = ws)
        fixed (int* ph = hs)
        fixed (int* px = outXs)
        fixed (int* py = outYs)
        {
            int side = cxrs_uifonts_pack_boxes_grow(pw, ph, n, startSide, px, py, &p);
            plan = p;
            return side;
        }
    }

    internal static bool UiAtlasDirtyBandUnion(int curY0, int curY1, int addY0, int addY1, int side, out int y0, out int y1)
    {
        int ly0 = curY0, ly1 = curY1;
        byte ok = cxrs_uifonts_atlas_dirty_band_union(curY0, curY1, addY0, addY1, side, &ly0, &ly1);
        y0 = ly0;
        y1 = ly1;
        return ok != 0;
    }

    internal static int UiAtlasAdvanceEpoch(int epoch) => cxrs_uifonts_advance_atlas_epoch(epoch);

    internal static bool UiAtlasSdfBudgetStep(
        long curWork, int x0, int y0, int x1, int y1, uint glyphPoints, long budget, out long nextWork)
    {
        long w = curWork;
        byte ok = cxrs_uifonts_sdf_budget_step(curWork, x0, y0, x1, y1, glyphPoints, budget, &w);
        nextWork = w;
        return ok != 0;
    }

    internal static int UiAtlasBuildMipLevel(ReadOnlySpan<byte> src, int srcSide, Span<byte> dst)
    {
        if (srcSide < 2) return 0;
        fixed (byte* ps = src)
        fixed (byte* pd = dst)
            return (int)cxrs_uifonts_build_mip_level(ps, (nuint)src.Length, (nuint)srcSide, pd, (nuint)dst.Length);
    }

    internal static int UiAtlasInterleaveRg8Rows(
        ReadOnlySpan<byte> pixels, ReadOnlySpan<byte> field, Span<byte> rg8, int side, int y0, int y1)
    {
        if (side <= 0 || y1 <= y0) return 0;
        int cy0 = y0 < 0 ? 0 : y0;
        int cy1 = y1 > side ? side : y1;
        if (cy1 <= cy0) return 0;
        fixed (byte* pp = pixels)
        fixed (byte* pf = field)
        fixed (byte* pr = rg8)
            return (int)cxrs_uifonts_interleave_rg8_rows(
                pp, (nuint)pixels.Length, pf, (nuint)field.Length,
                pr, (nuint)rg8.Length, (nuint)side, (nuint)cy0, (nuint)cy1);
    }

    internal static int UiGlyphDenseSlot(int cp) => cxrs_uifonts_glyph_dense_slot(cp);

    internal static int UiGlyphSparseLookup(ReadOnlySpan<int> cps, int cp)
    {
        if (cps.Length == 0) return -1;
        fixed (int* p = cps)
            return cxrs_uifonts_glyph_sparse_lookup(p, cps.Length, cp);
    }

    internal static (float U0, float V0, float U1, float V1) UiGlyphUvRect(int x, int y, int w, int h, int side)
    {
        float u0 = 0f, v0 = 0f, u1 = 0f, v1 = 0f;
        cxrs_uifonts_glyph_uv_rect(x, y, w, h, side, &u0, &v0, &u1, &v1);
        return (u0, v0, u1, v1);
    }

    internal static (float Su, float Sv) UiSolidBlockUv(int sx, int sy, int side)
    {
        float su = 0f, sv = 0f;
        cxrs_uifonts_solid_block_uv(sx, sy, side, &su, &sv);
        return (su, sv);
    }

    internal static float UiSnapCoord(float v, bool snap)
        => cxrs_uifonts_snap_coord(v, snap ? (byte)1 : (byte)0);

    internal static int UiTextStyleClampLadderPx(int size, int uiFont)
        => cxrs_uifonts_clamp_font_ladder_px(size, uiFont);

    internal static bool UiTextStyleFollowsUi(int size, bool isDefaultTypeface, int weight, int style)
        => cxrs_uifonts_style_follows_ui(size, isDefaultTypeface ? (byte)1 : (byte)0, weight, style) != 0;

    internal static int UiTextStyleClampOutline(int level)
        => cxrs_uifonts_clamp_outline_level(level);

    internal static float UiTextFacePxScaled(int fontPx, int uiFontPx, float guiScale)
        => cxrs_uifonts_face_px_scaled(fontPx, uiFontPx, guiScale);

    internal static bool UiTextSetFontClampCheck(float px, float bakedPx, out float clamped)
    {
        float c = px;
        byte needs = cxrs_uifonts_set_font_clamp_check(px, bakedPx, &c);
        clamped = c;
        return needs != 0;
    }

    internal static float UiTextHaloRadiusPx(int level, float facePx)
        => cxrs_uifonts_halo_radius_px(level, facePx);

    internal static int UiTextFillHaloOffsets(float px, Span<float> buf)
    {
        if (buf.Length == 0) return 0;
        fixed (float* p = buf)
            return (int)cxrs_uifonts_fill_halo_offsets(px, p, (nuint)buf.Length);
    }

    internal static int UiTextFillCResref(string resref, Span<byte> dest)
    {
        if (dest.Length < 17) return 0;
        Span<byte> raw = stackalloc byte[16];
        int n = resref.Length < 16 ? resref.Length : 16;
        for (int i = 0; i < n; i++) raw[i] = (byte)resref[i];
        fixed (byte* ps = raw)
        fixed (byte* pd = dest)
            return (int)cxrs_uifonts_fill_c_resref(ps, (nuint)n, pd, (nuint)dest.Length);
    }

    internal static int UiTextPreferMediumPortrait(Span<byte> name, int len)
    {
        if (len < 0 || name.Length == 0) return -1;
        fixed (byte* p = name)
            return cxrs_uifonts_prefer_medium_portrait(p, (nuint)name.Length, (nuint)len);
    }

    internal static bool UiTextReplayCmdValid(int first, int count, int vertFloats, byte kind, int rowsAt, int rowCount)
        => cxrs_uifonts_replay_cmd_valid(first, count, vertFloats, kind, rowsAt, rowCount) != 0;

    internal static RustScissorRect UiTextReplayScissorRect(int cx, int cy, int cw, int ch, int viewH)
    {
        RustScissorRect r = default;
        cxrs_uifonts_replay_scissor_rect(cx, cy, cw, ch, viewH, &r);
        return r;
    }

    internal static void UiTextFillCodepageTable(Span<ushort> cpTable)
    {
        int n = cpTable.Length < 128 ? cpTable.Length : 128;
        for (int x = 0; x < n; x++)
            cpTable[x] = (ushort)Native.Codepoint((byte)(0x80 + x));
    }

    private static void FillCodepageTable(ushort* cpTable)
    {
        for (int x = 0; x < 128; x++)
            cpTable[x] = (ushort)Native.Codepoint((byte)(0x80 + x));
    }

    internal static int UiTextColorTokenAt(ReadOnlySpan<char> s, int i, ReadOnlySpan<ushort> cpTable, out bool open, out uint rgb)
    {
        if (cpTable.Length < 128)
        {
            open = false;
            rgb = 0;
            return 0;
        }
        RustColorTokenMatch m = default;
        fixed (char* p = s)
        fixed (ushort* cp = cpTable)
        {
            byte len = cxrs_uifonts_color_token_at_utf16((ushort*)p, (nuint)s.Length, (nuint)(i < 0 ? 0 : i), cp, &m);
            open = m.Open != 0;
            rgb = m.Rgb;
            return len;
        }
    }

    internal static int UiTextColorTokenAt(ReadOnlySpan<char> s, int i, out bool open, out uint rgb)
    {
        ushort* cp = stackalloc ushort[128];
        FillCodepageTable(cp);
        RustColorTokenMatch m = default;
        fixed (char* p = s)
        {
            byte len = cxrs_uifonts_color_token_at_utf16((ushort*)p, (nuint)s.Length, (nuint)(i < 0 ? 0 : i), cp, &m);
            open = m.Open != 0;
            rgb = m.Rgb;
            return len;
        }
    }

    internal static uint UiTextColorPenApply(Span<uint> stack, ref int depth, uint baseRgb, int tokLen, bool tokOpen, uint tokRgb)
    {
        nuint d = depth < 0 ? 0 : (nuint)depth;
        fixed (uint* p = stack)
        {
            uint rgb = cxrs_uifonts_color_pen_apply(p, (nuint)stack.Length, &d, baseRgb, (byte)tokLen, tokOpen ? (byte)1 : (byte)0, tokRgb);
            depth = (int)d;
            return rgb;
        }
    }

    internal static float UiGlyphLookupAdvance(
        int cp, ReadOnlySpan<float> denseAdv, ReadOnlySpan<byte> denseOk,
        ReadOnlySpan<int> sparseCp, ReadOnlySpan<float> sparseAdv, float spaceAdv)
    {
        fixed (float* pda = denseAdv)
        fixed (byte* pdo = denseOk)
        fixed (int* psc = sparseCp)
        fixed (float* psa = sparseAdv)
            return cxrs_uifonts_lookup_glyph_advance(
                cp, pda, pdo, (nuint)denseAdv.Length, psc, psa, (nuint)sparseCp.Length, spaceAdv);
    }

    internal static float UiTextMeasureColored(
        ReadOnlySpan<char> s, float spacing,
        ReadOnlySpan<float> denseAdv, ReadOnlySpan<byte> denseOk,
        ReadOnlySpan<int> sparseCp, ReadOnlySpan<float> sparseAdv, float spaceAdv)
    {
        if (s.Length == 0) return 0f;
        ushort* cp = stackalloc ushort[128];
        FillCodepageTable(cp);
        fixed (char* ps = s)
        fixed (float* pda = denseAdv)
        fixed (byte* pdo = denseOk)
        fixed (int* psc = sparseCp)
        fixed (float* psa = sparseAdv)
            return cxrs_uifonts_measure_colored_utf16(
                (ushort*)ps, (nuint)s.Length, spacing, cp,
                pda, pdo, (nuint)denseAdv.Length, psc, psa, (nuint)sparseCp.Length, spaceAdv);
    }

    internal static float UiTextMeasureTyped(
        ReadOnlySpan<char> s,
        ReadOnlySpan<float> denseAdv, ReadOnlySpan<byte> denseOk,
        ReadOnlySpan<int> sparseCp, ReadOnlySpan<float> sparseAdv, float spaceAdv)
    {
        if (s.Length == 0) return 0f;
        fixed (char* ps = s)
        fixed (float* pda = denseAdv)
        fixed (byte* pdo = denseOk)
        fixed (int* psc = sparseCp)
        fixed (float* psa = sparseAdv)
            return cxrs_uifonts_measure_typed_utf16(
                (ushort*)ps, (nuint)s.Length,
                pda, pdo, (nuint)denseAdv.Length, psc, psa, (nuint)sparseCp.Length, spaceAdv);
    }

    internal static int UiTextTailFrom(
        ReadOnlySpan<char> s, float width,
        ReadOnlySpan<float> denseAdv, ReadOnlySpan<byte> denseOk,
        ReadOnlySpan<int> sparseCp, ReadOnlySpan<float> sparseAdv, float spaceAdv)
    {
        if (s.Length == 0) return 0;
        fixed (char* ps = s)
        fixed (float* pda = denseAdv)
        fixed (byte* pdo = denseOk)
        fixed (int* psc = sparseCp)
        fixed (float* psa = sparseAdv)
            return (int)cxrs_uifonts_tail_from_utf16(
                (ushort*)ps, (nuint)s.Length, width,
                pda, pdo, (nuint)denseAdv.Length, psc, psa, (nuint)sparseCp.Length, spaceAdv);
    }

    internal static int UiTextScrollToCaret(
        ReadOnlySpan<char> s, int caret, int scroll, float width,
        ReadOnlySpan<float> denseAdv, ReadOnlySpan<byte> denseOk,
        ReadOnlySpan<int> sparseCp, ReadOnlySpan<float> sparseAdv, float spaceAdv)
    {
        if (s.Length == 0) return 0;
        fixed (char* ps = s)
        fixed (float* pda = denseAdv)
        fixed (byte* pdo = denseOk)
        fixed (int* psc = sparseCp)
        fixed (float* psa = sparseAdv)
            return (int)cxrs_uifonts_scroll_to_caret_utf16(
                (ushort*)ps, (nuint)s.Length, caret, scroll, width,
                pda, pdo, (nuint)denseAdv.Length, psc, psa, (nuint)sparseCp.Length, spaceAdv);
    }

    internal static int UiTextIndexAt(
        ReadOnlySpan<char> s, int from, float offsetX,
        ReadOnlySpan<float> denseAdv, ReadOnlySpan<byte> denseOk,
        ReadOnlySpan<int> sparseCp, ReadOnlySpan<float> sparseAdv, float spaceAdv)
    {
        if (s.Length == 0) return 0;
        fixed (char* ps = s)
        fixed (float* pda = denseAdv)
        fixed (byte* pdo = denseOk)
        fixed (int* psc = sparseCp)
        fixed (float* psa = sparseAdv)
            return (int)cxrs_uifonts_index_at_utf16(
                (ushort*)ps, (nuint)s.Length, from, offsetX,
                pda, pdo, (nuint)denseAdv.Length, psc, psa, (nuint)sparseCp.Length, spaceAdv);
    }

    internal static RustWrapBreak UiTextNextWrapBreak(ReadOnlySpan<uint> advances, ReadOnlySpan<byte> isSpace, int start, uint maxW)
    {
        RustWrapBreak r = default;
        if (advances.Length != isSpace.Length) return r;
        fixed (uint* pa = advances)
        fixed (byte* ps = isSpace)
            cxrs_uifonts_next_wrap_break(pa, ps, (nuint)advances.Length, (nuint)(start < 0 ? 0 : start), maxW, &r);
        return r;
    }

    internal static RustEllipsisPlan UiTextEllipsisPrefixLen(ReadOnlySpan<uint> advances, uint maxW, uint ellipsisW)
    {
        RustEllipsisPlan r = default;
        fixed (uint* pa = advances)
            cxrs_uifonts_ellipsis_prefix_len(pa, (nuint)advances.Length, maxW, ellipsisW, &r);
        return r;
    }
}
