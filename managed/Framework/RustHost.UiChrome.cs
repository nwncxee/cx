using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustInlineTokenParse
{
    public uint Len;
    public uint Rgb;
    public byte Open;
    public byte NeedsMap;
    private byte _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustParsedPaletteLine
{
    public byte Kind;
    private byte _p0, _p1, _p2;
    public int RoleIdx;
    public uint Rgba;
    public uint KeyStart;
    public uint KeyEnd;
    public uint ValStart;
    public uint ValEnd;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustNineSliceBorders
{
    public int L, T, R, B, InnerW, InnerH;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustShadowBoundsI32
{
    public int Lead, Rx1, By1;
    public byte HasRight, HasBottom, HasCorner;
    private byte _pad;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSkinQuad
{
    public float X0, Y0, X1, Y1, U0, V0, U1, V1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustChromeFillRect
{
    public float X0, Y0, X1, Y1;
    public uint Rgb;
    public float Alpha;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustShadowStrip
{
    public float X0, Y0, X1, Y1, TlA, TrA, BrA, BlA;
}

/// <summary>
/// Managed-to-Rust bridge for Phase 15 Slice 4 (`rust/cx_ffi/src/ui_chrome_p15.rs`):
/// Theme, PaletteText, PaletteShare, ColorTokens, Skin/Nine-Slice, NativeChrome, PanelChrome, and UiChrome.
/// </summary>
public static unsafe partial class RustHost
{
    // ---- Palette line parse kinds matching ui_chrome_core::PAL_LINE_* ----
    internal const byte PalLineEmpty = 0;
    internal const byte PalLineName = 1;
    internal const byte PalLineBase = 2;
    internal const byte PalLineRole = 3;
    internal const byte PalLineErrNoEq = 4;
    internal const byte PalLineErrBadRole = 5;
    internal const byte PalLineErrBadHex = 6;

    // ---- Color packing, alpha scaling, and hex ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_uichrome_pack_rgba(byte r, byte g, byte b, byte a);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_uichrome_unpack_rgba(uint c, byte* outR, byte* outG, byte* outB, byte* outA);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_scale_alpha(byte a, byte ra);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_uichrome_apply_role_alpha(uint roleRgba, byte a);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_alpha_to_byte(float alpha);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_alpha_visible(float alpha);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_rgba_to_floats(uint rgba, float* outRgba);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_rgb_to_floats(uint rgb, float* outRgb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_parse_hex(byte* ptr, int len, uint* outRgba);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uichrome_format_hex(uint rgba, byte* outBuf, int cap);

    // ---- ColorTokens (UTF-16) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uichrome_raw_inline_token_len(ushort* ptr, int len, int idx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_parse_inline_token(
        ushort* ptr, int len, int idx, byte hasCp, int* cpTable, RustInlineTokenParse* outParse);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_step_pen_stack(
        uint* stack, int cap, int* depthIo, byte open, uint rgb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_uichrome_pen_current_rgb(uint* stack, int cap, int depth, uint baseRgb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_decode_engine_text_needs(ushort* raw, int len, ushort* cpMap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_decode_engine_text(ushort* raw, int len, ushort* cpMap, ushort* outBuf);

    // ---- Palette, PaletteText, PaletteShare, Theme ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_valid_palette_id(byte* ptr, int len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_valid_resref_len(int len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uichrome_strip_palette_prefix(byte* ptr, int len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_uichrome_palette_scan_key(long contentEdge, byte inModule);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_is_server_content_kind(int kind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uichrome_parse_role_name(byte* ptr, int len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uichrome_parse_at_role_name(byte* ptr, int len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_parse_palette_line(byte* ptr, int len, RustParsedPaletteLine* outLine);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uichrome_format_palette_role_line(int roleIdx, uint rgba, byte* outBuf, int cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uichrome_clamp_label_len(int len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_apply_palette_slot(uint* palette, int len, int roleIdx, uint rgba);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uichrome_builtin_preset_index(byte* ptr, int len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_build_builtin_palette(int presetIdx, uint* outRgba, int len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_build_native_palette(uint* outRgba, int len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_uichrome_nui_role_rgba(int roleIdx, byte a);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_same_visual_palettes(
        byte nativeA, uint* a, int lenA, byte nativeB, uint* b, int lenB);

    // ---- Skin, Nine-Slice, NativeChrome, PanelChrome, UiChrome ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_clamp_nine_slice(
        int rectW, int rectH, int l, int t, int r, int b, RustNineSliceBorders* outBorders);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_skin_crop_in_bounds(
        int texW, int texH, int srcX, int srcY, int srcW, int srcH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_uichrome_skin_border_scale(float borderScale, float gameUiScale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_uichrome_skin_aspect(
        int texW, int texH, int srcX, int srcY, int srcW, int srcH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uichrome_nine_slice_plan(
        float x0, float y0, float x1, float y1, int tw, int th, int l, int t, int r, int bt,
        float scale, RustSkinQuad* outQuads, int cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_skin_cut_uvs(
        float texW, float texH, int srcX, int srcY, int srcW, int srcH, float* outUvs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_uichrome_native_bar_width(float scale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_uichrome_native_white_tint(float alpha);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_uichrome_native_scrollbar_thumb_tint(byte hot, float alpha);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_native_thumb_rect(
        float x0, float y0, float x1, float y1, float top, float view, float total, float* outRect);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uichrome_native_scrollbar_arrow(float y0, float y1, float w, float py);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_uichrome_press_offset(byte pressed, float scale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_uichrome_close_inset(float x0, float y0, float x1, float y1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uichrome_native_button_part(byte active, byte hot, byte pressed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_uichrome_flat_button_roles(
        byte active, byte hot, byte danger, byte pressed, byte* outBg, byte* outBd);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_uichrome_flat_tab_roles(
        byte active, byte hot, byte pressed, byte* outBg, byte* outBd);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_flat_scrollbar_thumb(
        float y0, float y1, float top, float view, float total, float* outTy0, float* outTy1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uichrome_bevel_plan(
        float x0, float y0, float x1, float y1, byte raised, float alpha, RustChromeFillRect* outRects, int cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_uichrome_drop_shadow_plan(
        float x0, float y0, float x1, float y1, float clampRight, float clampBottom,
        float alpha, float spread, float metricsScale, RustShadowStrip* outStrips, int cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_uichrome_drop_shadow_bounds_i32(
        int x0, int y0, int x1, int y1, int spread, int clampR, int clampB, RustShadowBoundsI32* outBounds);

    // ---- Safe managed wrappers ----

    internal static uint UiChromePackRgba(byte r, byte g, byte b, byte a) => cxrs_uichrome_pack_rgba(r, g, b, a);

    internal static void UiChromeUnpackRgba(uint c, out byte r, out byte g, out byte b, out byte a)
    {
        byte lr = 0, lg = 0, lb = 0, la = 0;
        cxrs_uichrome_unpack_rgba(c, &lr, &lg, &lb, &la);
        r = lr; g = lg; b = lb; a = la;
    }

    internal static byte UiChromeScaleAlpha(byte a, byte ra) => cxrs_uichrome_scale_alpha(a, ra);

    internal static uint UiChromeApplyRoleAlpha(uint roleRgba, byte a) => cxrs_uichrome_apply_role_alpha(roleRgba, a);

    internal static byte UiChromeAlphaToByte(float alpha) => cxrs_uichrome_alpha_to_byte(alpha);

    internal static bool UiChromeAlphaVisible(float alpha) => cxrs_uichrome_alpha_visible(alpha) != 0;

    internal static (float R, float G, float B, float A) UiChromeRgbaToFloats(uint rgba)
    {
        float* f = stackalloc float[4];
        cxrs_uichrome_rgba_to_floats(rgba, f);
        return (f[0], f[1], f[2], f[3]);
    }

    internal static (float R, float G, float B) UiChromeRgbToFloats(uint rgb)
    {
        float* f = stackalloc float[3];
        cxrs_uichrome_rgb_to_floats(rgb, f);
        return (f[0], f[1], f[2]);
    }

    internal static bool UiChromeParseHex(ReadOnlySpan<byte> utf8, out uint rgba)
    {
        uint val = 0;
        if (utf8.IsEmpty) { rgba = 0; return false; }
        fixed (byte* p = utf8)
        {
            byte ok = cxrs_uichrome_parse_hex(p, utf8.Length, &val);
            rgba = val;
            return ok != 0;
        }
    }

    internal static int UiChromeFormatHex(uint rgba, Span<byte> outBuf)
    {
        if (outBuf.Length < 9) return 0;
        fixed (byte* p = outBuf)
            return cxrs_uichrome_format_hex(rgba, p, outBuf.Length);
    }

    internal static int UiChromeRawInlineTokenLen(ReadOnlySpan<char> s, int idx)
    {
        if (s.IsEmpty || idx < 0 || idx >= s.Length) return 0;
        fixed (char* p = s)
            return cxrs_uichrome_raw_inline_token_len((ushort*)p, s.Length, idx);
    }

    internal static RustInlineTokenParse UiChromeParseInlineToken(
        ReadOnlySpan<char> s, int idx, bool hasCp, ReadOnlySpan<int> cpTable)
    {
        RustInlineTokenParse res = default;
        if (s.IsEmpty || idx < 0 || idx >= s.Length) return res;
        fixed (char* p = s)
        {
            if (hasCp && cpTable.Length >= 128)
            {
                fixed (int* cp = cpTable)
                    cxrs_uichrome_parse_inline_token((ushort*)p, s.Length, idx, 1, cp, &res);
            }
            else
            {
                cxrs_uichrome_parse_inline_token((ushort*)p, s.Length, idx, 0, null, &res);
            }
        }
        return res;
    }

    internal static void UiChromeStepPenStack(Span<uint> stack, ref int depth, bool open, uint rgb)
    {
        int d = depth;
        if (stack.IsEmpty)
        {
            cxrs_uichrome_step_pen_stack(null, 0, &d, open ? (byte)1 : (byte)0, rgb);
        }
        else
        {
            fixed (uint* p = stack)
                cxrs_uichrome_step_pen_stack(p, stack.Length, &d, open ? (byte)1 : (byte)0, rgb);
        }
        depth = d;
    }

    internal static uint UiChromePenCurrentRgb(ReadOnlySpan<uint> stack, int depth, uint baseRgb)
    {
        if (stack.IsEmpty || depth <= 0) return baseRgb;
        fixed (uint* p = stack)
            return cxrs_uichrome_pen_current_rgb(p, stack.Length, depth, baseRgb);
    }

    internal static bool UiChromeDecodeEngineTextNeeds(string raw, ReadOnlySpan<ushort> cpMap)
    {
        if (string.IsNullOrEmpty(raw) || cpMap.Length < 128) return false;
        fixed (char* rp = raw)
        fixed (ushort* mp = cpMap)
            return cxrs_uichrome_decode_engine_text_needs((ushort*)rp, raw.Length, mp) != 0;
    }

    internal static bool UiChromeDecodeEngineText(string raw, ReadOnlySpan<ushort> cpMap, Span<char> dst)
    {
        if (string.IsNullOrEmpty(raw) || cpMap.Length < 128 || dst.Length < raw.Length) return false;
        fixed (char* rp = raw)
        fixed (ushort* mp = cpMap)
        fixed (char* dp = dst)
            return cxrs_uichrome_decode_engine_text((ushort*)rp, raw.Length, mp, (ushort*)dp) != 0;
    }

    internal static bool UiChromeValidPaletteId(ReadOnlySpan<char> id)
    {
        if (id.Length is 0 or > 10) return false;
        byte* buf = stackalloc byte[10];
        for (int i = 0; i < id.Length; i++)
        {
            char c = id[i];
            if (c > 0x7F) return false;
            buf[i] = (byte)c;
        }
        return cxrs_uichrome_valid_palette_id(buf, id.Length) != 0;
    }

    internal static bool UiChromeValidResrefLen(int len) => cxrs_uichrome_valid_resref_len(len) != 0;

    internal static int UiChromeStripPalettePrefix(ReadOnlySpan<char> resref)
    {
        if (resref.Length is <= 6 or > 16) return -1;
        byte* buf = stackalloc byte[16];
        for (int i = 0; i < resref.Length; i++)
        {
            char c = resref[i];
            if (c > 0x7F) return -1;
            buf[i] = (byte)c;
        }
        return cxrs_uichrome_strip_palette_prefix(buf, resref.Length);
    }

    internal static long UiChromePaletteScanKey(long contentEdge, bool inModule)
        => cxrs_uichrome_palette_scan_key(contentEdge, inModule ? (byte)1 : (byte)0);

    internal static bool UiChromeIsServerContentKind(int kind) => cxrs_uichrome_is_server_content_kind(kind) != 0;

    internal static int UiChromeParseAtRoleName(ReadOnlySpan<char> s)
    {
        if (s.Length is < 2 or > 32) return -1;
        byte* buf = stackalloc byte[32];
        for (int i = 0; i < s.Length; i++)
        {
            char c = s[i];
            if (c > 0x7F) return -1;
            buf[i] = (byte)c;
        }
        return cxrs_uichrome_parse_at_role_name(buf, s.Length);
    }

    internal static int UiChromeParseRoleName(ReadOnlySpan<char> s)
    {
        if (s.Length is 0 or > 32) return -1;
        byte* buf = stackalloc byte[32];
        for (int i = 0; i < s.Length; i++)
        {
            char c = s[i];
            if (c > 0x7F) return -1;
            buf[i] = (byte)c;
        }
        return cxrs_uichrome_parse_role_name(buf, s.Length);
    }

    internal static RustParsedPaletteLine UiChromeParsePaletteLine(ReadOnlySpan<byte> utf8)
    {
        RustParsedPaletteLine res = default;
        if (utf8.IsEmpty)
        {
            cxrs_uichrome_parse_palette_line(null, 0, &res);
            return res;
        }
        fixed (byte* p = utf8)
            cxrs_uichrome_parse_palette_line(p, utf8.Length, &res);
        return res;
    }

    internal static string UiChromeFormatPaletteRoleLine(int roleIdx, uint rgba)
    {
        byte* buf = stackalloc byte[32];
        int n = cxrs_uichrome_format_palette_role_line(roleIdx, rgba, buf, 32);
        return n > 0 ? Encoding.ASCII.GetString(buf, n) : "";
    }

    internal static int UiChromeClampLabelLen(int len) => cxrs_uichrome_clamp_label_len(len);

    internal static bool UiChromeApplyPaletteSlot(Span<uint> palette, int roleIdx, uint rgba)
    {
        if (palette.IsEmpty) return false;
        fixed (uint* p = palette)
            return cxrs_uichrome_apply_palette_slot(p, palette.Length, roleIdx, rgba) != 0;
    }

    internal static int UiChromeBuiltinPresetIndex(ReadOnlySpan<char> id)
    {
        if (id.Length is 0 or > 16) return -1;
        byte* buf = stackalloc byte[16];
        for (int i = 0; i < id.Length; i++)
        {
            char c = id[i];
            if (c > 0x7F) return -1;
            buf[i] = (byte)c;
        }
        return cxrs_uichrome_builtin_preset_index(buf, id.Length);
    }

    internal static uint[] UiChromeBuildBuiltinPalette(int presetIdx, int roleCount)
    {
        var arr = new uint[roleCount];
        fixed (uint* p = arr)
            _ = cxrs_uichrome_build_builtin_palette(presetIdx, p, arr.Length);
        return arr;
    }

    internal static uint[] UiChromeBuildNativePalette(int roleCount)
    {
        var arr = new uint[roleCount];
        fixed (uint* p = arr)
            _ = cxrs_uichrome_build_native_palette(p, arr.Length);
        return arr;
    }

    internal static uint UiChromeNuiRoleRgba(int roleIdx, byte a) => cxrs_uichrome_nui_role_rgba(roleIdx, a);

    internal static bool UiChromeSameVisualPalettes(bool nativeA, ReadOnlySpan<uint> a, bool nativeB, ReadOnlySpan<uint> b)
    {
        if (a.Length != b.Length) return false;
        if (a.IsEmpty) return nativeA == nativeB;
        fixed (uint* pa = a)
        fixed (uint* pb = b)
            return cxrs_uichrome_same_visual_palettes(
                nativeA ? (byte)1 : (byte)0, pa, a.Length,
                nativeB ? (byte)1 : (byte)0, pb, b.Length) != 0;
    }

    internal static RustNineSliceBorders UiChromeClampNineSlice(int rectW, int rectH, int l, int t, int r, int b)
    {
        RustNineSliceBorders res = default;
        cxrs_uichrome_clamp_nine_slice(rectW, rectH, l, t, r, b, &res);
        return res;
    }

    internal static bool UiChromeSkinCropInBounds(int texW, int texH, int srcX, int srcY, int srcW, int srcH)
        => cxrs_uichrome_skin_crop_in_bounds(texW, texH, srcX, srcY, srcW, srcH) != 0;

    internal static float UiChromeSkinBorderScale(float borderScale, float gameUiScale)
        => cxrs_uichrome_skin_border_scale(borderScale, gameUiScale);

    internal static float UiChromeSkinAspect(int texW, int texH, int srcX, int srcY, int srcW, int srcH)
        => cxrs_uichrome_skin_aspect(texW, texH, srcX, srcY, srcW, srcH);

    internal static int UiChromeNineSlicePlan(
        float x0, float y0, float x1, float y1, int tw, int th, int l, int t, int r, int bt,
        float scale, Span<RustSkinQuad> outQuads)
    {
        if (outQuads.Length < 9) return 0;
        fixed (RustSkinQuad* p = outQuads)
            return cxrs_uichrome_nine_slice_plan(x0, y0, x1, y1, tw, th, l, t, r, bt, scale, p, outQuads.Length);
    }

    internal static void UiChromeSkinCutUvs(
        float texW, float texH, int srcX, int srcY, int srcW, int srcH,
        out float u0, out float u1, out float vTop, out float vSpan)
    {
        float* uv = stackalloc float[4];
        cxrs_uichrome_skin_cut_uvs(texW, texH, srcX, srcY, srcW, srcH, uv);
        u0 = uv[0]; u1 = uv[1]; vTop = uv[2]; vSpan = uv[3];
    }

    internal static float UiChromeNativeBarWidth(float scale) => cxrs_uichrome_native_bar_width(scale);

    internal static uint UiChromeNativeWhiteTint(float alpha) => cxrs_uichrome_native_white_tint(alpha);

    internal static uint UiChromeNativeScrollbarThumbTint(bool hot, float alpha)
        => cxrs_uichrome_native_scrollbar_thumb_tint(hot ? (byte)1 : (byte)0, alpha);

    internal static bool UiChromeNativeThumbRect(
        float x0, float y0, float x1, float y1, float top, float view, float total,
        out float tx0, out float ty0, out float tx1, out float ty1)
    {
        float* r = stackalloc float[4];
        byte ok = cxrs_uichrome_native_thumb_rect(x0, y0, x1, y1, top, view, total, r);
        tx0 = r[0]; ty0 = r[1]; tx1 = r[2]; ty1 = r[3];
        return ok != 0;
    }

    internal static int UiChromeNativeScrollbarArrow(float y0, float y1, float w, float py)
        => cxrs_uichrome_native_scrollbar_arrow(y0, y1, w, py);

    internal static float UiChromePressOffset(bool pressed, float scale)
        => cxrs_uichrome_press_offset(pressed ? (byte)1 : (byte)0, scale);

    internal static float UiChromeCloseInset(float x0, float y0, float x1, float y1)
        => cxrs_uichrome_close_inset(x0, y0, x1, y1);

    internal static int UiChromeNativeButtonPart(bool active, bool hot, bool pressed)
        => cxrs_uichrome_native_button_part(
            active ? (byte)1 : (byte)0,
            hot ? (byte)1 : (byte)0,
            pressed ? (byte)1 : (byte)0);

    internal static void UiChromeFlatButtonRoles(bool active, bool hot, bool danger, bool pressed, out byte bgRole, out byte bdRole)
    {
        byte bg = 0, bd = 0;
        cxrs_uichrome_flat_button_roles(
            active ? (byte)1 : (byte)0,
            hot ? (byte)1 : (byte)0,
            danger ? (byte)1 : (byte)0,
            pressed ? (byte)1 : (byte)0,
            &bg, &bd);
        bgRole = bg; bdRole = bd;
    }

    internal static void UiChromeFlatTabRoles(bool active, bool hot, bool pressed, out byte bgRole, out byte bdRole)
    {
        byte bg = 0, bd = 0;
        cxrs_uichrome_flat_tab_roles(
            active ? (byte)1 : (byte)0,
            hot ? (byte)1 : (byte)0,
            pressed ? (byte)1 : (byte)0,
            &bg, &bd);
        bgRole = bg; bdRole = bd;
    }

    internal static bool UiChromeFlatScrollbarThumb(
        float y0, float y1, float top, float view, float total, out float ty0, out float ty1)
    {
        float a = 0f, b = 0f;
        byte ok = cxrs_uichrome_flat_scrollbar_thumb(y0, y1, top, view, total, &a, &b);
        ty0 = a; ty1 = b;
        return ok != 0;
    }

    internal static int UiChromeBevelPlan(
        float x0, float y0, float x1, float y1, bool raised, float alpha, Span<RustChromeFillRect> outRects)
    {
        if (outRects.Length < 4) return 0;
        fixed (RustChromeFillRect* p = outRects)
            return cxrs_uichrome_bevel_plan(x0, y0, x1, y1, raised ? (byte)1 : (byte)0, alpha, p, outRects.Length);
    }

    internal static int UiChromeDropShadowPlan(
        float x0, float y0, float x1, float y1, float clampRight, float clampBottom,
        float alpha, float spread, float metricsScale, Span<RustShadowStrip> outStrips)
    {
        if (outStrips.Length < 3) return 0;
        fixed (RustShadowStrip* p = outStrips)
            return cxrs_uichrome_drop_shadow_plan(
                x0, y0, x1, y1, clampRight, clampBottom, alpha, spread, metricsScale, p, outStrips.Length);
    }

    internal static RustShadowBoundsI32 UiChromeDropShadowBoundsI32(
        int x0, int y0, int x1, int y1, int spread, int clampR, int clampB)
    {
        RustShadowBoundsI32 res = default;
        cxrs_uichrome_drop_shadow_bounds_i32(x0, y0, x1, y1, spread, clampR, clampB, &res);
        return res;
    }
}
