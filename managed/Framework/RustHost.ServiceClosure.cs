using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>Owned Rust byte buffer returned by Phase 15 Slice 6 FFI entry points.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustP15ByteBuf
{
    public byte* Ptr;
    public nuint Len;
    public nuint Cap;
}

/// <summary>Managed callback table passed to <see cref="RustHost.StockTooltipInit"/>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustStockTooltipCallbacks
{
    public nuint QueryFlags;
    public nuint ShowCx;
    public nuint CutCx;
    public nuint LeaveCx;
}

/// <summary>Float-precision tile tone returned by <c>cxrs_sc_tone_compute</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustTileToneF32
{
    public float R;
    public float G;
    public float B;
    public float Luma;
    public byte Known;
    private byte _p0, _p1, _p2;
}

/// <summary>Float-precision dual-contrast cone palette returned by <c>cxrs_sc_tone_adaptive_cone</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAdaptiveConeF32
{
    public float FillR;
    public float FillG;
    public float FillB;
    public float InnerAlpha;
    public float OuterAlpha;
    public float ContrastR;
    public float ContrastG;
    public float ContrastB;
    public float BackAlpha;
    public float RayInnerAlpha;
    public float RayOuterAlpha;
    public byte DarkMode;
    private byte _p0, _p1, _p2;
}

/// <summary>Streaming-bar state layout matching <c>cx_core::service_closure_core::StreamingBarF32</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustStreamingBarF32
{
    public int Peak;
    public float Busy;
    public float Idle;
    public byte Visible;
    private byte _p0, _p1, _p2;
}

/// <summary>Parsed trusted release key decoded by Rust <c>cx_host::services::update</c>.</summary>
internal readonly record struct RustParsedSigner(string Name, byte[] PublicKey, byte[] WireBlob);

public static unsafe partial class RustHost
{
    // ---- Shared buffer free + cxsig thunks ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_sc_buf_free(byte* ptr, nuint len, nuint cap);

    [DllImport("cxsig", CallingConvention = CallingConvention.Cdecl)]
    private static extern void crypto_sha512(byte* hash, byte* message, nuint size);

    [DllImport("cxsig", CallingConvention = CallingConvention.Cdecl)]
    private static extern int crypto_ed25519_check(byte* signature, byte* publicKey, byte* message, nuint size);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void ScSha512Thunk(byte* hash, byte* msg, nuint len) => crypto_sha512(hash, msg, len);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int ScEd25519CheckThunk(byte* sig, byte* pk, byte* msg, nuint len)
        => crypto_ed25519_check(sig, pk, msg, len);

    private static byte[] TakeP15Bytes(RustP15ByteBuf buf)
    {
        try
        {
            if (buf.Ptr == null || buf.Len == 0) return [];
            var dst = new byte[(int)buf.Len];
            new ReadOnlySpan<byte>(buf.Ptr, (int)buf.Len).CopyTo(dst);
            return dst;
        }
        finally
        {
            cxrs_sc_buf_free(buf.Ptr, buf.Len, buf.Cap);
        }
    }

    private static string TakeP15String(RustP15ByteBuf buf)
    {
        try
        {
            if (buf.Ptr == null || buf.Len == 0) return "";
            return Encoding.UTF8.GetString(buf.Ptr, (int)buf.Len);
        }
        finally
        {
            cxrs_sc_buf_free(buf.Ptr, buf.Len, buf.Cap);
        }
    }

    // ---- 1. StockTooltip ----

    internal const byte StockTipFlagCardSuppresses = 1 << 0;
    internal const byte StockTipFlagStockTipsOn = 1 << 1;
    internal const byte StockTipFlagInGame = 1 << 2;
    internal const byte StockTipFlagLoadPanelUp = 1 << 3;
    internal const byte StockTipFlagHasAtlas = 1 << 4;

    internal const byte StockTipDrawCut = 0;
    internal const byte StockTipDrawLeave = 1;
    internal const byte StockTipDrawSkip = 2;
    internal const byte StockTipDrawPaint = 3;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_stock_tooltip_init(nint hooks, nint frames, RustStockTooltipCallbacks cbs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_stock_tooltip_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_stock_tooltip_decide_draw(
        byte cardSuppresses, byte stocktipsOn, byte inGame, byte loadPanelUp,
        byte hasAtlas, byte hovering, byte uiOrNuiCovered, byte alphaPositive);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_stock_tooltip_trim_bound(
        byte* ptr, nuint len, nuint* outLo, nuint* outHi);

    internal static bool StockTooltipInit(HookService hooks, in RustStockTooltipCallbacks cbs)
        => cxrs_sc_stock_tooltip_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, cbs) != 0;

    internal static bool StockTooltipArmed() => cxrs_sc_stock_tooltip_armed() != 0;

    internal static byte StockTooltipDecideDraw(
        bool cardSuppresses, bool stocktipsOn, bool inGame, bool loadPanelUp,
        bool hasAtlas, bool hovering, bool uiOrNuiCovered, bool alphaPositive)
        => cxrs_sc_stock_tooltip_decide_draw(
            cardSuppresses ? (byte)1 : (byte)0,
            stocktipsOn ? (byte)1 : (byte)0,
            inGame ? (byte)1 : (byte)0,
            loadPanelUp ? (byte)1 : (byte)0,
            hasAtlas ? (byte)1 : (byte)0,
            hovering ? (byte)1 : (byte)0,
            uiOrNuiCovered ? (byte)1 : (byte)0,
            alphaPositive ? (byte)1 : (byte)0);

    internal static string StockTooltipTrimAndBound(string text)
    {
        if (string.IsNullOrEmpty(text)) return "";
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        nuint lo = 0, hi = 0;
        fixed (byte* p = bytes)
        {
            if (cxrs_sc_stock_tooltip_trim_bound(p, (nuint)bytes.Length, &lo, &hi) == 0)
                return "";
        }
        int start = (int)lo;
        int len = (int)(hi - lo);
        return Encoding.UTF8.GetString(bytes, start, len);
    }

    // ---- 2. MapPolicy, MapTileTone, MapModel & MapService ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_map_should_show_minimap(
        byte ready, byte enabled, byte minimapOn, byte inGame, byte hudToggledOff);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_map_should_interact_minimap(
        byte show, byte modalUp, byte editorOpen, byte ctxOpen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_map_should_show_tip(
        byte surfaceVisible, byte modalUp, byte editorOpen, byte ctxOpen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_map_should_show_full(byte open, byte enabled, byte inGame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_map_is_unavailable(
        byte snapValid, byte hasTileData, byte globalDisabled, byte areaDisabled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_map_marker_id_valid(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_map_can_insert_marker(byte existing, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_map_can_insert_overlay(byte existing, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_sc_map_ping_evict_count(nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_sc_map_clamp_ping_ms(int ms);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_sc_map_sanitize_resref(byte* ptr, nuint len, byte* outPtr, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_map_parse_shape(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_map_parse_hex_color(byte* ptr, nuint len, byte* outRgba4);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_map_parse_clock_hms(byte* ptr, nuint len, uint* outSec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_map_infer_server_clock(
        double baseSec, double anchorMono, double timescale, double nowMono, int* outHour, int* outMinute);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_sc_map_disabled_new();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_sc_map_disabled_free(nint ptr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_sc_map_disabled_clear(nint ptr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_sc_map_disabled_sync_gui(nint ptr, nint guiPtr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_sc_map_disabled_set(nint ptr, nint guiPtr, uint target, byte disabled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_map_disabled_is(nint ptr, uint areaId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_tone_compute(byte* px, nuint pxLen, int w, int h, int bpp, RustTileToneF32* outTone);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_tone_adaptive_cone(
        float r, float g, float b, float luma, byte darkMode, RustAdaptiveConeF32* outCone);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_sc_tone_luma(float r, float g, float b);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_tone_dark_mode_step(byte prevDark, byte initialized, ushort lumaMilli);

    internal static bool MapShouldShowMinimap(bool ready, bool enabled, bool minimapOn, bool inGame, bool hudToggledOff)
        => cxrs_sc_map_should_show_minimap(
            ready ? (byte)1 : (byte)0,
            enabled ? (byte)1 : (byte)0,
            minimapOn ? (byte)1 : (byte)0,
            inGame ? (byte)1 : (byte)0,
            hudToggledOff ? (byte)1 : (byte)0) != 0;

    internal static bool MapShouldInteractMinimap(bool show, bool modalUp, bool editorOpen, bool ctxOpen)
        => cxrs_sc_map_should_interact_minimap(
            show ? (byte)1 : (byte)0,
            modalUp ? (byte)1 : (byte)0,
            editorOpen ? (byte)1 : (byte)0,
            ctxOpen ? (byte)1 : (byte)0) != 0;

    internal static bool MapShouldShowTip(bool surfaceVisible, bool modalUp, bool editorOpen, bool ctxOpen)
        => cxrs_sc_map_should_show_tip(
            surfaceVisible ? (byte)1 : (byte)0,
            modalUp ? (byte)1 : (byte)0,
            editorOpen ? (byte)1 : (byte)0,
            ctxOpen ? (byte)1 : (byte)0) != 0;

    internal static bool MapShouldShowFull(bool open, bool enabled, bool inGame)
        => cxrs_sc_map_should_show_full(
            open ? (byte)1 : (byte)0,
            enabled ? (byte)1 : (byte)0,
            inGame ? (byte)1 : (byte)0) != 0;

    internal static bool MapIsUnavailable(bool snapValid, bool hasTileData, bool disabled)
        => cxrs_sc_map_is_unavailable(
            snapValid ? (byte)1 : (byte)0,
            hasTileData ? (byte)1 : (byte)0,
            disabled ? (byte)1 : (byte)0,
            0) != 0;

    internal static bool MapMarkerIdValid(string? id)
    {
        if (string.IsNullOrEmpty(id)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(id);
        fixed (byte* p = bytes)
            return cxrs_sc_map_marker_id_valid(p, (nuint)bytes.Length) != 0;
    }

    internal static bool MapCanInsertMarker(bool existing, int count)
        => cxrs_sc_map_can_insert_marker(existing ? (byte)1 : (byte)0, (nuint)Math.Max(0, count)) != 0;

    internal static bool MapCanInsertOverlay(bool existing, int count)
        => cxrs_sc_map_can_insert_overlay(existing ? (byte)1 : (byte)0, (nuint)Math.Max(0, count)) != 0;

    internal static int MapPingEvictCount(int count)
        => (int)cxrs_sc_map_ping_evict_count((nuint)Math.Max(0, count));

    internal static float MapClampPingDurationSec(float durSec)
    {
        if (!float.IsFinite(durSec)) return 4.0f;
        int ms = (int)MathF.Round(Math.Clamp(durSec, 0f, 60f) * 1000f);
        return cxrs_sc_map_clamp_ping_ms(ms) * 0.001f;
    }

    internal static string MapSanitizeResRef(string raw)
    {
        if (string.IsNullOrEmpty(raw)) return "";
        byte[] bytes = Encoding.UTF8.GetBytes(raw);
        byte* dst = stackalloc byte[16];
        fixed (byte* p = bytes)
        {
            nuint n = cxrs_sc_map_sanitize_resref(p, (nuint)bytes.Length, dst, 16);
            return n == 0 ? "" : Encoding.ASCII.GetString(dst, (int)n);
        }
    }

    internal static byte MapParseShape(string? s)
    {
        if (string.IsNullOrEmpty(s)) return 0;
        byte[] bytes = Encoding.UTF8.GetBytes(s);
        fixed (byte* p = bytes)
            return cxrs_sc_map_parse_shape(p, (nuint)bytes.Length);
    }

    internal static bool MapTryParseHexColor(string? s, out (float R, float G, float B, float A) rgba)
    {
        rgba = (1f, 1f, 1f, 1f);
        if (string.IsNullOrEmpty(s)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(s);
        byte* out4 = stackalloc byte[4];
        fixed (byte* p = bytes)
        {
            if (cxrs_sc_map_parse_hex_color(p, (nuint)bytes.Length, out4) == 0)
                return false;
        }
        rgba = (out4[0] / 255f, out4[1] / 255f, out4[2] / 255f, out4[3] / 255f);
        return true;
    }

    internal static bool MapTryParseClockHms(string? s, out double secondsOfDay)
    {
        secondsOfDay = 0.0;
        if (string.IsNullOrEmpty(s)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(s);
        uint sec = 0;
        fixed (byte* p = bytes)
        {
            if (cxrs_sc_map_parse_clock_hms(p, (nuint)bytes.Length, &sec) == 0)
                return false;
        }
        secondsOfDay = sec;
        return true;
    }

    internal static void MapInferServerClock(
        double baseSec, double anchorMono, double timescale, double nowMono, out int hour, out int minute)
    {
        int h = 0, m = 0;
        cxrs_sc_map_infer_server_clock(baseSec, anchorMono, timescale, nowMono, &h, &m);
        hour = h;
        minute = m;
    }

    internal static nint MapDisabledNew() => cxrs_sc_map_disabled_new();
    internal static void MapDisabledFree(nint ptr) => cxrs_sc_map_disabled_free(ptr);
    internal static void MapDisabledClear(nint ptr) => cxrs_sc_map_disabled_clear(ptr);
    internal static void MapDisabledSyncGui(nint ptr, nint guiPtr) => cxrs_sc_map_disabled_sync_gui(ptr, guiPtr);
    internal static void MapDisabledSet(nint ptr, nint guiPtr, uint target, bool disabled)
        => cxrs_sc_map_disabled_set(ptr, guiPtr, target, disabled ? (byte)1 : (byte)0);
    internal static bool MapDisabledIs(nint ptr, uint areaId) => cxrs_sc_map_disabled_is(ptr, areaId) != 0;

    internal static RustTileToneF32 ToneCompute(ReadOnlySpan<byte> px, int w, int h, int bpp)
    {
        RustTileToneF32 res = default;
        fixed (byte* p = px)
            cxrs_sc_tone_compute(p, (nuint)px.Length, w, h, bpp, &res);
        return res;
    }

    internal static RustAdaptiveConeF32 ToneAdaptiveCone(float r, float g, float b, float luma, bool darkMode)
    {
        RustAdaptiveConeF32 res = default;
        cxrs_sc_tone_adaptive_cone(r, g, b, luma, darkMode ? (byte)1 : (byte)0, &res);
        return res;
    }

    internal static float ToneLuma(float r, float g, float b) => cxrs_sc_tone_luma(r, g, b);

    internal static bool ToneDarkModeStep(bool prevDark, bool initialized, float luma)
    {
        int milli = (int)MathF.Round(Math.Clamp(luma, 0f, 1f) * 1000f);
        return cxrs_sc_tone_dark_mode_step(
            prevDark ? (byte)1 : (byte)0,
            initialized ? (byte)1 : (byte)0,
            (ushort)Math.Clamp(milli, 0, 1000)) != 0;
    }

    // ---- 3. UpdateService, UpdateManifest, UpdateNotice & SshSig ----

    internal const byte UpdateHttpFail = 0;
    internal const byte UpdateHttpRedirect = 1;
    internal const byte UpdateHttpAccept = 2;

    internal const byte UpdateConsentAsk = 0;
    internal const byte UpdateConsentYes = 1;
    internal const byte UpdateConsentNo = 2;

    internal const byte UpdateGateAskBadge = 1;
    internal const byte UpdateGateClear = 2;
    internal const byte UpdateGatePublishSilent = 3;
    internal const byte UpdateGatePublishBadge = 4;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_update_init(nint hooks, nint frames, byte isWindows);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_update_os_channel(byte isWindows);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_update_tls_allowed(byte isLinux, byte anyLibssl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_update_http_redirect(ushort status, byte hop, byte targetIsHttps, byte hasLocation);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_update_payload_size_ok(nuint currentLen, nuint chunkLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_update_notice_gate(
        byte consent, byte sigVerified, byte manifestValid, byte isNewer, byte beyondMuted, byte beyondSeen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_update_beyond_mark(
        byte* verPtr, nuint verLen, byte* markPtr, nuint markLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_sc_update_parse_signers(
        byte* textPtr, nuint textLen, RustP15ByteBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_update_verify_sig(
        byte* msgPtr, nuint msgLen, byte* armPtr, nuint armLen, byte* nsPtr, nuint nsLen,
        byte* keysPackedPtr, nuint keysPackedLen, nuint sha512Fn, nuint ed25519Fn,
        RustP15ByteBuf* outSigner, RustP15ByteBuf* outDiag);

    internal static bool UpdateServiceInit(HookService hooks, bool isWindows)
        => cxrs_sc_update_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, isWindows ? (byte)1 : (byte)0) != 0;

    internal static string UpdateOsChannelName(bool isWindows)
        => cxrs_sc_update_os_channel(isWindows ? (byte)1 : (byte)0) == 1 ? "windows" : "linux";

    internal static bool UpdateTlsSourceAllowed(bool isLinux, bool anyLibssl)
        => cxrs_sc_update_tls_allowed(isLinux ? (byte)1 : (byte)0, anyLibssl ? (byte)1 : (byte)0) != 0;

    internal static byte UpdateHttpRedirectDecision(int status, int hop, bool targetIsHttps, bool hasLocation)
        => cxrs_sc_update_http_redirect(
            (ushort)Math.Clamp(status, 0, ushort.MaxValue),
            (byte)Math.Clamp(hop, 0, byte.MaxValue),
            targetIsHttps ? (byte)1 : (byte)0,
            hasLocation ? (byte)1 : (byte)0);

    internal static bool UpdatePayloadSizeOk(long currentLen, int chunkLen)
        => currentLen >= 0 && chunkLen >= 0
           && cxrs_sc_update_payload_size_ok((nuint)currentLen, (nuint)chunkLen) != 0;

    internal static byte UpdateNoticeGate(
        byte consent, bool sigVerified, bool manifestValid, bool isNewer, bool beyondMuted, bool beyondSeen)
        => cxrs_sc_update_notice_gate(
            consent,
            sigVerified ? (byte)1 : (byte)0,
            manifestValid ? (byte)1 : (byte)0,
            isNewer ? (byte)1 : (byte)0,
            beyondMuted ? (byte)1 : (byte)0,
            beyondSeen ? (byte)1 : (byte)0);

    internal static bool UpdateVersionBeyondMark(string version, string mark)
    {
        byte[] vb = Encoding.UTF8.GetBytes(version ?? "");
        byte[] mb = Encoding.UTF8.GetBytes(mark ?? "");
        fixed (byte* vp = vb)
        fixed (byte* mp = mb)
            return cxrs_sc_update_beyond_mark(vp, (nuint)vb.Length, mp, (nuint)mb.Length) != 0;
    }

    internal static RustParsedSigner[] UpdateParseSigners(string text)
    {
        if (string.IsNullOrEmpty(text)) return [];
        byte[] tb = Encoding.UTF8.GetBytes(text);
        RustP15ByteBuf buf = default;
        fixed (byte* p = tb)
            cxrs_sc_update_parse_signers(p, (nuint)tb.Length, &buf);
        byte[] packed = TakeP15Bytes(buf);
        if (packed.Length < 4) return [];
        int count = (int)BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(0, 4));
        var list = new List<RustParsedSigner>(count);
        int pos = 4;
        for (int i = 0; i < count && pos + 4 <= packed.Length; i++)
        {
            int nlen = (int)BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos, 4));
            pos += 4;
            if (nlen < 0 || pos + nlen + 32 + 4 > packed.Length) break;
            string name = Encoding.UTF8.GetString(packed, pos, nlen);
            pos += nlen;
            byte[] pk = new byte[32];
            Buffer.BlockCopy(packed, pos, pk, 0, 32);
            pos += 32;
            int blen = (int)BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos, 4));
            pos += 4;
            if (blen < 0 || pos + blen > packed.Length) break;
            byte[] blob = new byte[blen];
            Buffer.BlockCopy(packed, pos, blob, 0, blen);
            pos += blen;
            list.Add(new RustParsedSigner(name, pk, blob));
        }
        return [.. list];
    }

    internal static byte UpdateVerifySig(
        ReadOnlySpan<byte> message, string armored, ReadOnlySpan<byte> nsBytes,
        ReadOnlySpan<(string Name, byte[] PublicKey)> keys,
        out string signer, out string diag)
    {
        byte[] armBytes = Encoding.UTF8.GetBytes(armored ?? "");
        int packedCap = 4;
        for (int i = 0; i < keys.Length; i++)
            packedCap += 4 + Encoding.UTF8.GetByteCount(keys[i].Name) + 32;
        byte[] packed = new byte[packedCap];
        BinaryPrimitives.WriteUInt32LittleEndian(packed.AsSpan(0, 4), (uint)keys.Length);
        int pos = 4;
        for (int i = 0; i < keys.Length; i++)
        {
            byte[] nb = Encoding.UTF8.GetBytes(keys[i].Name);
            BinaryPrimitives.WriteUInt32LittleEndian(packed.AsSpan(pos, 4), (uint)nb.Length);
            pos += 4;
            Buffer.BlockCopy(nb, 0, packed, pos, nb.Length);
            pos += nb.Length;
            if (keys[i].PublicKey.Length >= 32)
                Buffer.BlockCopy(keys[i].PublicKey, 0, packed, pos, 32);
            pos += 32;
        }

        delegate* unmanaged[Cdecl]<byte*, byte*, nuint, void> shaFn = &ScSha512Thunk;
        delegate* unmanaged[Cdecl]<byte*, byte*, byte*, nuint, int> edFn = &ScEd25519CheckThunk;
        RustP15ByteBuf outSigner = default, outDiag = default;
        byte err;
        fixed (byte* mp = message)
        fixed (byte* ap = armBytes)
        fixed (byte* np = nsBytes)
        fixed (byte* kp = packed)
        {
            err = cxrs_sc_update_verify_sig(
                mp, (nuint)message.Length,
                ap, (nuint)armBytes.Length,
                np, (nuint)nsBytes.Length,
                kp, (nuint)pos,
                (nuint)shaFn, (nuint)edFn,
                &outSigner, &outDiag);
        }
        bool diagTaken = false;
        try
        {
            signer = TakeP15String(outSigner);
            diagTaken = true;
            diag = TakeP15String(outDiag);
            return err;
        }
        finally
        {
            if (!diagTaken)
                cxrs_sc_buf_free(outDiag.Ptr, outDiag.Len, outDiag.Cap);
        }
    }

    // ---- 4. SpellbookModel, SpellbookStore & SpellbookService ----

    internal const byte QbDropReject = 0;
    internal const byte QbDropDirect = 1;
    internal const byte QbDropPickSub = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_spell_spontaneous_uses(
        byte baseLevel, byte meta, byte ownedMask, byte allowedMask,
        sbyte* costs6, byte* minAbility10, byte* perDay10);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_spell_uses_fallback(
        byte meta, byte directUses, uint spellId, uint masterId, byte masterUses);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_spell_best_subspell_relevance(
        byte targetKind, ushort parentTargetType, byte parentHostile,
        ushort* subTargetTypes, byte* subHostiles, nuint subLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_spell_route_qb_drop(int slot, byte hasSubspells);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_sc_spell_safe_key(
        byte* raw, nuint len, nuint maxLen, byte* outPtr, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_spell_is_hex8(byte* raw, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_sc_spell_fnv1a_utf16(ushort* chars, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_sc_spell_decode_exclusions(
        byte* raw, nuint len, uint* outIds, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_sc_spell_encode_exclusions(
        uint* ids, nuint len, RustP15ByteBuf* outBuf);

    internal static byte SpellSpontaneousUses(
        byte baseLevel, byte meta, byte ownedMask, byte allowedMask,
        ReadOnlySpan<sbyte> metaCosts7, ReadOnlySpan<bool> minAbilityMet, ReadOnlySpan<byte> perDayLeft)
    {
        if (metaCosts7.Length < 7 || minAbilityMet.Length < 10 || perDayLeft.Length < 10) return 0;
        sbyte* costs = stackalloc sbyte[6];
        for (int i = 0; i < 6; i++) costs[i] = metaCosts7[i + 1];
        byte* met = stackalloc byte[10];
        for (int i = 0; i < 10; i++) met[i] = minAbilityMet[i] ? (byte)1 : (byte)0;
        fixed (byte* pd = perDayLeft)
            return cxrs_sc_spell_spontaneous_uses(baseLevel, meta, ownedMask, allowedMask, costs, met, pd);
    }

    internal static byte SpellUsesWithMasterFallback(
        byte meta, byte directUses, uint spellId, uint masterId, byte masterUses)
        => cxrs_sc_spell_uses_fallback(meta, directUses, spellId, masterId, masterUses);

    internal static byte SpellBestSubspellRelevance(
        byte targetKind, ushort parentTargetType, bool parentHostile,
        ReadOnlySpan<ushort> subTargetTypes, ReadOnlySpan<byte> subHostiles)
    {
        int n = Math.Min(subTargetTypes.Length, subHostiles.Length);
        fixed (ushort* tp = subTargetTypes)
        fixed (byte* hp = subHostiles)
            return cxrs_sc_spell_best_subspell_relevance(
                targetKind, parentTargetType, parentHostile ? (byte)1 : (byte)0, tp, hp, (nuint)n);
    }

    internal static byte SpellRouteQuickbarDrop(int slot, bool hasSubspells)
        => cxrs_sc_spell_route_qb_drop(slot, hasSubspells ? (byte)1 : (byte)0);

    internal static string SpellSafeKey(string? raw, int maxLen = 48)
    {
        if (string.IsNullOrWhiteSpace(raw)) return "default";
        byte[] bytes = Encoding.UTF8.GetBytes(raw);
        int cap = Math.Max(7, Math.Min(maxLen, 128));
        byte* dst = stackalloc byte[cap];
        fixed (byte* p = bytes)
        {
            nuint n = cxrs_sc_spell_safe_key(p, (nuint)bytes.Length, (nuint)maxLen, dst, (nuint)cap);
            return n == 0 ? "default" : Encoding.ASCII.GetString(dst, (int)n);
        }
    }

    internal static bool SpellIsHex8(ReadOnlySpan<char> span)
    {
        if (span.Length != 8) return false;
        byte* b = stackalloc byte[8];
        for (int i = 0; i < 8; i++)
        {
            char c = span[i];
            if (c > 0x7F) return false;
            b[i] = (byte)c;
        }
        return cxrs_sc_spell_is_hex8(b, 8) != 0;
    }

    internal static uint SpellFnv1aUtf16(string s)
    {
        if (string.IsNullOrEmpty(s)) return 2166136261u;
        fixed (char* cp = s)
            return cxrs_sc_spell_fnv1a_utf16((ushort*)cp, (nuint)s.Length);
    }

    internal static int SpellDecodeExclusions(string raw, Span<uint> dst)
    {
        if (string.IsNullOrEmpty(raw) || dst.IsEmpty) return 0;
        byte[] bytes = Encoding.UTF8.GetBytes(raw);
        fixed (byte* bp = bytes)
        fixed (uint* dp = dst)
            return (int)cxrs_sc_spell_decode_exclusions(bp, (nuint)bytes.Length, dp, (nuint)dst.Length);
    }

    internal static string SpellEncodeExclusions(ReadOnlySpan<uint> ids)
    {
        if (ids.IsEmpty) return "";
        RustP15ByteBuf buf = default;
        fixed (uint* p = ids)
            cxrs_sc_spell_encode_exclusions(p, (nuint)ids.Length, &buf);
        return TakeP15String(buf);
    }

    // ---- 5. FpsOverlay, StreamingBar, HeldImage & NuiItems ----

    internal const byte NuiPressIgnore = 0;
    internal const byte NuiPressDeferDrag = 1;
    internal const byte NuiPressEmitPick = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_sc_fps_reset();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_fps_tick(
        long nowTicks, long freq, float* outFps, float* outAvgMs, float* outMaxMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_sc_fps_clamp_scale_milli(int milli);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_sc_bar_step_f32(RustStreamingBarF32* st, float dt, int pending);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_sc_bar_fill_f32(int peak, int pending);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_sc_held_parse_cursor(byte* raw, nuint len, byte* outRefused);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_held_holds_cursor(byte active, int cursorId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_held_should_probe(
        byte probeDone, long drawn, long seenDrawn, long nowMs, long bornMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_nui_items_init(nint hooks, nint frames, byte menuArmed, byte dragArmed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sc_nui_items_route_press(
        byte ready, int picksCount, byte nuiEnabled, byte heldEnabled, byte dragOwns, byte hasPick);

    internal static void FpsOverlayReset() => cxrs_sc_fps_reset();

    internal static bool FpsOverlayTick(long nowTicks, long freq, out float fps, out float avgMs, out float maxMs)
    {
        float lf = 0f, la = 0f, lm = 0f;
        byte emitted = cxrs_sc_fps_tick(nowTicks, freq, &lf, &la, &lm);
        fps = lf;
        avgMs = la;
        maxMs = lm;
        return emitted != 0;
    }

    internal static float FpsClampScale(float scale)
    {
        int milli = float.IsFinite(scale) ? (int)MathF.Round(scale * 1000f) : 1000;
        return cxrs_sc_fps_clamp_scale_milli(milli) * 0.001f;
    }

    internal static float StreamingBarStep(ref RustStreamingBarF32 st, float dt, int pending)
    {
        fixed (RustStreamingBarF32* p = &st)
            return cxrs_sc_bar_step_f32(p, dt, pending);
    }

    internal static float StreamingBarFill(int peak, int pending) => cxrs_sc_bar_fill_f32(peak, pending);

    internal static int HeldParseCursor(string raw, out bool refused)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(raw ?? "");
        byte r = 0;
        int id;
        fixed (byte* p = bytes)
            id = cxrs_sc_held_parse_cursor(p, (nuint)bytes.Length, &r);
        refused = r != 0;
        return id;
    }

    internal static bool HeldHoldsCursor(bool active, int cursorId)
        => cxrs_sc_held_holds_cursor(active ? (byte)1 : (byte)0, cursorId) != 0;

    internal static bool HeldShouldProbe(bool probeDone, long drawn, long seenDrawn, long nowMs, long bornMs)
        => cxrs_sc_held_should_probe(probeDone ? (byte)1 : (byte)0, drawn, seenDrawn, nowMs, bornMs) != 0;

    internal static bool NuiItemsInit(HookService hooks, bool menuArmed, bool dragArmed)
        => cxrs_sc_nui_items_init(
            hooks.RustHandle,
            FrameRegistry.Global.RustHandle,
            menuArmed ? (byte)1 : (byte)0,
            dragArmed ? (byte)1 : (byte)0) != 0;

    internal static byte NuiItemsRoutePress(
        bool ready, int picksCount, bool nuiEnabled, bool heldEnabled, bool dragOwns, bool hasPick)
        => cxrs_sc_nui_items_route_press(
            ready ? (byte)1 : (byte)0,
            picksCount,
            nuiEnabled ? (byte)1 : (byte)0,
            heldEnabled ? (byte)1 : (byte)0,
            dragOwns ? (byte)1 : (byte)0,
            hasPick ? (byte)1 : (byte)0);
}
