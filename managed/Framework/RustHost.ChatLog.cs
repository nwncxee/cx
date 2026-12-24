using System;
using System.Buffers;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustChatLogStamp
{
    public int Year;
    public byte Month;        // 1..=12
    public byte Day;          // 1..=31
    public byte Weekday;      // 0=Sun..=6=Sat
    public byte Hour;         // 0..=23
    public byte Minute;       // 0..=59
    public byte Second;       // 0..=59
    public short TzOffsetMin; // signed minutes from UTC

    internal static RustChatLogStamp Now() => FromDateTimeOffset(DateTimeOffset.Now);

    internal static RustChatLogStamp FromDateTimeOffset(DateTimeOffset dt) => new()
    {
        Year = dt.Year,
        Month = (byte)dt.Month,
        Day = (byte)dt.Day,
        Weekday = (byte)dt.DayOfWeek,
        Hour = (byte)dt.Hour,
        Minute = (byte)dt.Minute,
        Second = (byte)dt.Second,
        TzOffsetMin = (short)Math.Clamp((int)dt.Offset.TotalMinutes, short.MinValue, short.MaxValue),
    };
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustChatLogConfig
{
    public byte Enabled;      // 0/1
    public byte Layout;       // 0=server, 1=server_char, 2=flat
    public byte Split;        // 0=session, 1=daily, 2=daily for all characters
    public byte Combat;       // 0/1
    public byte Areas;        // 0/1
    public uint MaxMb;        // 0=unlimited, 1..=512 (default 512)
    public uint KeepDays;     // 0=forever
    public uint MaxTotalMb;   // 0=unlimited
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustChatLogCopyResult
{
    public uint Copied;
    public uint AlreadyThere;
    public uint Failed;
}

/// <summary>What the player's own logs folder is good for, as Rust's <c>CUSTOM_DIR_*</c>.</summary>
internal enum ChatLogDirState : byte { Unset = 0, Ready = 1, NotAbsolute = 2, Unavailable = 3 }

[StructLayout(LayoutKind.Sequential)]
internal struct RustChatLogSessionInfo
{
    public ulong Id;          // 0 = Live Session, >0 = archived
    public byte IsLive;
    public byte IsLegacyOnly;
    public uint LineCount;
    public ulong SizeBytes;
    public long MtimeSec;
    public uint SearchHits;
    public uint LabelOff, LabelLen;
    public uint ServerOff, ServerLen;
    public uint CharOff, CharLen;
    public uint PathOff, PathLen;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustChatLogViewRow
{
    public uint LineIndex;    // u32::MAX = hunk divider
    public uint Channel;      // CX channel bitmask (0x8000_0000 = Area marker)
    public byte Flags;        // bit0=is_match, bit1=is_context, bit2=is_divider, bit3=is_area
    public byte Hour, Minute, Second;
    public uint TextOff, TextLen;
    public uint SpeakerOff, SpeakerLen;
    public uint PortraitOff, PortraitLen;
    public uint HlStart, HlLen;
}

internal static class ChatLogFlags
{
    internal const uint AreaChannel = 0x8000_0000u; // not-an-offset: synthetic chat channel bit
    internal const byte IsMatch = 1 << 0;
    internal const byte IsContext = 1 << 1;
    internal const byte IsDivider = 1 << 2;
    internal const byte IsArea = 1 << 3;
    internal const uint DividerLineIndex = uint.MaxValue;
}

internal sealed class ChatLogSessionEntry
{
    public ulong Id;
    public bool IsLive;
    public bool IsLegacyOnly;
    public uint LineCount;
    public ulong SizeBytes;
    public long MtimeSec;
    public uint SearchHits;
    public string Label = "";
    public string Server = "";
    public string Character = "";
    public string Path = "";
    public string SubLabel = "";
    public string SearchHitsText = "";
}

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chatlog_configure(
        byte* logsDir, nuint logsDirLen, byte* customDir, nuint customDirLen, RustChatLogConfig* cfg);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chatlog_custom_dir_state();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chatlog_current_logs_dir(byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chatlog_copy_existing(RustChatLogCopyResult* outResult);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chatlog_session_begin(byte* server, nuint serverLen, byte* ch, nuint chLen, RustChatLogStamp* stamp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chatlog_session_identity(byte* server, nuint serverLen, byte* ch, nuint chLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chatlog_session_end(RustChatLogStamp* stamp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chatlog_push_line(
        uint channel, byte* rawUtf8, nuint rawLen,
        byte* speaker, nuint speakerLen,
        byte* tellRecip, nuint tellRecipLen,
        byte isSelf,
        byte* portrait, nuint portraitLen,
        RustChatLogStamp* stamp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chatlog_push_area(byte* areaUtf8, nuint areaLen, RustChatLogStamp* stamp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_chatlog_flush_tick(byte forceAll);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_chatlog_scan_sessions();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chatlog_sessions_snapshot(
        RustChatLogSessionInfo* outInfos, nuint cap,
        byte* outStr, nuint strCap, nuint* outStrNeed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_chatlog_open_session(ulong sessionId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chatlog_speakers_snapshot(
        uint* outOffs, uint* outLens, nuint cap,
        byte* outStr, nuint strCap, nuint* outStrNeed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_chatlog_set_query(
        byte* query, nuint queryLen, uint channelMask, byte includeArea,
        byte* speaker, nuint speakerLen, byte caseSensitive, byte isRegex,
        byte filterMode, byte contextLines, byte allSessions,
        byte* errBuf, nuint errCap, nuint* outErrLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_chatlog_run_search_step();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chatlog_view_meta(
        uint* outRowCount, uint* outMatchCount,
        ulong* outLiveGen, ulong* outSearchGen, byte* outSearchBusy);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_chatlog_view_rows(
        uint start, uint count, RustChatLogViewRow* outRows,
        byte* outStr, nuint strCap, nuint* outStrNeed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_chatlog_match_row_index(uint matchOrdinal);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chatlog_format_copy(
        uint startRow, uint endRow, byte legacyFmt, byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chatlog_export_snippet(
        uint startRow, uint endRow, byte legacyFmt,
        RustChatLogStamp* stamp, byte* outPath, nuint pathCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chatlog_reset_for_test();

    private static string SliceUtf8(byte[] buf, uint off, uint len)
    {
        if (len == 0 || off >= buf.Length) return "";
        int n = (int)Math.Min(len, (uint)(buf.Length - (int)off));
        return Encoding.UTF8.GetString(buf, (int)off, n);
    }

    private static byte[] EncodeUtf8(string? s)
        => string.IsNullOrEmpty(s) ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(s);

    internal static void ChatLogConfigure(string logsDir, string customDir, in RustChatLogConfig cfg)
    {
        byte[] dir = EncodeUtf8(logsDir);
        byte[] custom = EncodeUtf8(customDir);
        RustChatLogConfig local = cfg;
        fixed (byte* dp = dir)
        fixed (byte* cp = custom)
            cxrs_chatlog_configure(dp, (nuint)dir.Length, cp, (nuint)custom.Length, &local);
    }

    /// <summary>Whether the player's own logs folder is usable. Touches the disk.</summary>
    internal static ChatLogDirState ChatLogCustomDirState() => (ChatLogDirState)cxrs_chatlog_custom_dir_state();

    /// <summary>The logs folder in use now: the player's own while it can be written to, else the game's.
    /// Touches the disk.</summary>
    internal static string ChatLogCurrentLogsDir()
    {
        byte[] buf = new byte[4096];
        nuint got;
        fixed (byte* bp = buf)
            got = cxrs_chatlog_current_logs_dir(bp, (nuint)buf.Length);
        return got > (nuint)buf.Length ? "" : Encoding.UTF8.GetString(buf, 0, (int)got);
    }

    /// <summary>Copy the game's chat logs into the player's own folder; false when there is no usable one to copy
    /// to. Slow: never on the main thread.</summary>
    internal static bool ChatLogCopyExisting(out RustChatLogCopyResult result)
    {
        RustChatLogCopyResult r = default;
        bool ok = cxrs_chatlog_copy_existing(&r) != 0;
        result = r;
        return ok;
    }

    internal static void ChatLogSessionBegin(string server, string character, in RustChatLogStamp stamp)
    {
        byte[] sb = EncodeUtf8(server);
        byte[] cb = EncodeUtf8(character);
        RustChatLogStamp local = stamp;
        fixed (byte* sp = sb)
        fixed (byte* cp = cb)
            cxrs_chatlog_session_begin(sp, (nuint)sb.Length, cp, (nuint)cb.Length, &local);
    }

    internal static void ChatLogSessionIdentity(string server, string character)
    {
        byte[] sb = EncodeUtf8(server);
        byte[] cb = EncodeUtf8(character);
        fixed (byte* sp = sb)
        fixed (byte* cp = cb)
            cxrs_chatlog_session_identity(sp, (nuint)sb.Length, cp, (nuint)cb.Length);
    }

    internal static void ChatLogSessionEnd(in RustChatLogStamp stamp)
    {
        RustChatLogStamp local = stamp;
        cxrs_chatlog_session_end(&local);
    }

    internal static void ChatLogPushLine(uint channel, string raw, string speaker, string tellRecip, bool isSelf, in RustChatLogStamp stamp)
        => ChatLogPushLine(channel, raw, speaker, tellRecip, isSelf, "", in stamp);

    internal static void ChatLogPushLine(uint channel, string raw, string speaker, string tellRecip, bool isSelf, string portrait, in RustChatLogStamp stamp)
    {
        int rawMax = Encoding.UTF8.GetMaxByteCount(raw.Length);
        int spkMax = Encoding.UTF8.GetMaxByteCount(speaker.Length);
        int recMax = Encoding.UTF8.GetMaxByteCount(tellRecip.Length);
        int poMax = Encoding.UTF8.GetMaxByteCount(portrait.Length);

        byte[]? rawRent = rawMax > 512 ? ArrayPool<byte>.Shared.Rent(rawMax) : null;
        byte[]? spkRent = spkMax > 128 ? ArrayPool<byte>.Shared.Rent(spkMax) : null;
        byte[]? recRent = recMax > 128 ? ArrayPool<byte>.Shared.Rent(recMax) : null;
        byte[]? poRent = poMax > 64 ? ArrayPool<byte>.Shared.Rent(poMax) : null;
        try
        {
            Span<byte> rawBuf = rawRent ?? stackalloc byte[512];
            Span<byte> spkBuf = spkRent ?? stackalloc byte[128];
            Span<byte> recBuf = recRent ?? stackalloc byte[128];
            Span<byte> poBuf = poRent ?? stackalloc byte[64];
            int rn = raw.Length > 0 ? Encoding.UTF8.GetBytes(raw, rawBuf) : 0;
            int sn = speaker.Length > 0 ? Encoding.UTF8.GetBytes(speaker, spkBuf) : 0;
            int tn = tellRecip.Length > 0 ? Encoding.UTF8.GetBytes(tellRecip, recBuf) : 0;
            int pn = portrait.Length > 0 ? Encoding.UTF8.GetBytes(portrait, poBuf) : 0;
            RustChatLogStamp local = stamp;
            fixed (byte* rp = rawBuf)
            fixed (byte* sp = spkBuf)
            fixed (byte* tp = recBuf)
            fixed (byte* pp = poBuf)
                cxrs_chatlog_push_line(channel, rp, (nuint)rn, sp, (nuint)sn, tp, (nuint)tn, isSelf ? (byte)1 : (byte)0, pp, (nuint)pn, &local);
        }
        finally
        {
            if (rawRent != null) ArrayPool<byte>.Shared.Return(rawRent);
            if (spkRent != null) ArrayPool<byte>.Shared.Return(spkRent);
            if (recRent != null) ArrayPool<byte>.Shared.Return(recRent);
            if (poRent != null) ArrayPool<byte>.Shared.Return(poRent);
        }
    }

    internal static void ChatLogPushArea(string areaName, in RustChatLogStamp stamp)
    {
        byte[] ab = EncodeUtf8(areaName);
        RustChatLogStamp local = stamp;
        fixed (byte* ap = ab)
            cxrs_chatlog_push_area(ap, (nuint)ab.Length, &local);
    }

    internal static uint ChatLogFlushTick(bool forceAll) => cxrs_chatlog_flush_tick(forceAll ? (byte)1 : (byte)0);

    internal static ulong ChatLogScanSessions() => cxrs_chatlog_scan_sessions();

    internal static List<ChatLogSessionEntry> ChatLogSessionsSnapshot()
    {
        var result = new List<ChatLogSessionEntry>();
        nuint needStr = 0;
        nuint total = cxrs_chatlog_sessions_snapshot(null, 0, null, 0, &needStr);
        if (total == 0) return result;

        var infos = new RustChatLogSessionInfo[(int)total];
        var strBuf = new byte[(int)Math.Max(needStr, 1u)];
        for (int attempt = 0; attempt < 2; attempt++)
        {
            nuint nextNeed = 0;
            nuint got;
            fixed (RustChatLogSessionInfo* ip = infos)
            fixed (byte* sp = strBuf)
                got = cxrs_chatlog_sessions_snapshot(ip, (nuint)infos.Length, sp, (nuint)strBuf.Length, &nextNeed);

            if (got <= (nuint)infos.Length && nextNeed <= (nuint)strBuf.Length)
            {
                int n = (int)got;
                result.Capacity = n;
                for (int i = 0; i < n; i++)
                {
                    ref readonly RustChatLogSessionInfo info = ref infos[i];
                    result.Add(new ChatLogSessionEntry
                    {
                        Id = info.Id,
                        IsLive = info.IsLive != 0,
                        IsLegacyOnly = info.IsLegacyOnly != 0,
                        LineCount = info.LineCount,
                        SizeBytes = info.SizeBytes,
                        MtimeSec = info.MtimeSec,
                        SearchHits = info.SearchHits,
                        Label = SliceUtf8(strBuf, info.LabelOff, info.LabelLen),
                        Server = SliceUtf8(strBuf, info.ServerOff, info.ServerLen),
                        Character = SliceUtf8(strBuf, info.CharOff, info.CharLen),
                        Path = SliceUtf8(strBuf, info.PathOff, info.PathLen),
                    });
                }
                return result;
            }
            if ((int)got > infos.Length) infos = new RustChatLogSessionInfo[(int)got];
            if ((int)nextNeed > strBuf.Length) strBuf = new byte[(int)nextNeed];
        }
        return result;
    }

    internal static ulong ChatLogOpenSession(ulong sessionId) => cxrs_chatlog_open_session(sessionId);

    internal static List<string> ChatLogSpeakersSnapshot()
    {
        var result = new List<string>();
        nuint needStr = 0;
        nuint total = cxrs_chatlog_speakers_snapshot(null, null, 0, null, 0, &needStr);
        if (total == 0) return result;

        var offs = new uint[(int)total];
        var lens = new uint[(int)total];
        var strBuf = new byte[(int)Math.Max(needStr, 1u)];
        for (int attempt = 0; attempt < 2; attempt++)
        {
            nuint nextNeed = 0;
            nuint got;
            fixed (uint* op = offs)
            fixed (uint* lp = lens)
            fixed (byte* sp = strBuf)
                got = cxrs_chatlog_speakers_snapshot(op, lp, (nuint)offs.Length, sp, (nuint)strBuf.Length, &nextNeed);

            if (got <= (nuint)offs.Length && nextNeed <= (nuint)strBuf.Length)
            {
                int n = (int)got;
                result.Capacity = n;
                for (int i = 0; i < n; i++)
                    result.Add(SliceUtf8(strBuf, offs[i], lens[i]));
                return result;
            }
            if ((int)got > offs.Length) { offs = new uint[(int)got]; lens = new uint[(int)got]; }
            if ((int)nextNeed > strBuf.Length) strBuf = new byte[(int)nextNeed];
        }
        return result;
    }

    internal static ulong ChatLogSetQuery(
        string query, uint channelMask, bool includeArea, string speaker,
        bool caseSensitive, bool isRegex, bool filterMode, byte contextLines, bool allSessions,
        out string error)
    {
        byte[] qb = EncodeUtf8(query);
        byte[] sb = EncodeUtf8(speaker);
        Span<byte> errBuf = stackalloc byte[512];
        nuint errLen = 0;
        ulong gen;
        fixed (byte* qp = qb)
        fixed (byte* sp = sb)
        fixed (byte* ep = errBuf)
            gen = cxrs_chatlog_set_query(
                qp, (nuint)qb.Length, channelMask, includeArea ? (byte)1 : (byte)0,
                sp, (nuint)sb.Length, caseSensitive ? (byte)1 : (byte)0, isRegex ? (byte)1 : (byte)0,
                filterMode ? (byte)1 : (byte)0, contextLines, allSessions ? (byte)1 : (byte)0,
                ep, (nuint)errBuf.Length, &errLen);

        int n = (int)Math.Min(errLen, (nuint)errBuf.Length);
        error = n > 0 ? Encoding.UTF8.GetString(errBuf[..n]) : "";
        return gen;
    }

    internal static ulong ChatLogRunSearchStep() => cxrs_chatlog_run_search_step();

    internal static void ChatLogViewMeta(
        out uint rowCount, out uint matchCount,
        out ulong liveGen, out ulong searchGen, out bool searchBusy)
    {
        uint rc = 0, mc = 0;
        ulong lg = 0, sg = 0;
        byte busy = 0;
        cxrs_chatlog_view_meta(&rc, &mc, &lg, &sg, &busy);
        rowCount = rc;
        matchCount = mc;
        liveGen = lg;
        searchGen = sg;
        searchBusy = busy != 0;
    }

    internal static int ChatLogViewRowsRaw(
        uint start, uint count, RustChatLogViewRow[] outRows, ref byte[] outStr)
    {
        if (count == 0 || outRows.Length == 0) return 0;
        uint cap = (uint)Math.Min(count, (uint)outRows.Length);
        nuint need = 0;
        uint got;
        fixed (RustChatLogViewRow* rp = outRows)
        fixed (byte* sp = outStr)
            got = cxrs_chatlog_view_rows(start, cap, rp, sp, (nuint)outStr.Length, &need);

        if (need > (nuint)outStr.Length)
        {
            int newCap = (int)Math.Min(Math.Max(need, (nuint)(outStr.Length * 2)), (nuint)(8 * 1024 * 1024));
            if (newCap > outStr.Length)
            {
                outStr = new byte[newCap];
                fixed (RustChatLogViewRow* rp = outRows)
                fixed (byte* sp = outStr)
                    got = cxrs_chatlog_view_rows(start, cap, rp, sp, (nuint)outStr.Length, &need);
            }
        }
        return (int)Math.Min(got, cap);
    }

    internal static int ChatLogMatchRowIndex(uint matchOrdinal) => cxrs_chatlog_match_row_index(matchOrdinal);

    internal static string ChatLogFormatCopy(uint startRow, uint endRow, bool legacyFmt)
    {
        nuint need = cxrs_chatlog_format_copy(startRow, endRow, legacyFmt ? (byte)1 : (byte)0, null, 0);
        if (need == 0) return "";
        var buf = new byte[(int)need];
        nuint got;
        fixed (byte* bp = buf)
            got = cxrs_chatlog_format_copy(startRow, endRow, legacyFmt ? (byte)1 : (byte)0, bp, (nuint)buf.Length);
        int n = (int)Math.Min(got, (nuint)buf.Length);
        return n == 0 ? "" : Encoding.UTF8.GetString(buf, 0, n);
    }

    internal static string ChatLogExportSnippet(uint startRow, uint endRow, bool legacyFmt, in RustChatLogStamp stamp)
    {
        Span<byte> pathBuf = stackalloc byte[1024];
        RustChatLogStamp local = stamp;
        nuint got;
        fixed (byte* pp = pathBuf)
            got = cxrs_chatlog_export_snippet(startRow, endRow, legacyFmt ? (byte)1 : (byte)0, &local, pp, (nuint)pathBuf.Length);
        int n = (int)Math.Min(got, (nuint)pathBuf.Length);
        return n == 0 ? "" : Encoding.UTF8.GetString(pathBuf[..n]);
    }

    internal static void ChatLogResetForTest() => cxrs_chatlog_reset_for_test();

    /// <summary>Resolve a roster player's account name by <paramref name="playerId"/> using typed views inside
    /// <c>Framework/</c> so callers in services stay free of raw pointer arithmetic and span-from-pointer calls.</summary>
    internal static string ReadRosterPlayerName(uint playerId)
    {
        IntPtr app = PlayerIdentity.App();
        if (app == IntPtr.Zero) return "";
        CX.Engine.CClientExoAppInternal intern = new CX.Engine.CClientExoApp(app).Internal;
        if (intern.IsNull) return "";
        IntPtr listBase = intern.Players;
        int count = intern.PlayerCount;
        if (listBase == IntPtr.Zero || count <= 0 || count > PlayerIdentity.MaxPlayers) return "";
        var players = new ReadOnlySpan<IntPtr>((void*)listBase, count);
        for (int i = 0; i < count; i++)
        {
            var player = new CX.Engine.CNWCPlayer(players[i]);
            if (player.IsNull || player.PlayerId != playerId) continue;
            IntPtr buf = player.PlayerName;
            uint len = player.PlayerNameLen;
            if (buf == IntPtr.Zero || len == 0 || len > 128) return "";
            return ReadLatin1Bytes((byte*)buf, len);
        }
        return "";
    }
}
