using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustTellDecision
{
    public int Action;
    public int WindowIndex;
    public int TabIndex;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustStoreRingState
{
    public nuint Next;
    public nuint Size;
    public long Written;
    public nuint TellCount;
    public int Version;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustColorRunSpan
{
    public uint Start;
    public uint Len;
    public uint Rgb;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustParsedCommand
{
    public int Channel;
    public byte HasTarget;
    public byte TargetByPlayer;
    public byte TargetByServer;
    public uint TargetStart;
    public uint TargetLen;
    public uint RestStart;
    public uint RestLen;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSnippetSpan
{
    public uint AbbrStart;
    public uint AbbrLen;
    public uint ExpStart;
    public uint ExpLen;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCompletionToken
{
    public byte Found;
    public byte IsTellQuote;
    public int Start;
    public int End;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustLineSpan
{
    public int Start;
    public int End;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustVoicePanelSnapshot
{
    public float X, Y, W, H, Alpha, LineH, KeyW, TextW, Scroll, TitleH, BandTop, RowsTop, RowsLeft;
    public float ChatX, ChatY, ChatW, ChatH;
    public int Hover;
    public byte Dragging, Resizing, Open, Hidden, Floating;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustVoicePressResult
{
    public byte Handled;
    public int SelectRow;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustVoiceReleaseResult
{
    public byte Handled;
    public byte EmitResized;
    public byte EmitPlaced;
    public float ResizedW;
    public float PlacedX;
    public float PlacedY;
    public float PlacedBottom;
}

public static unsafe partial class RustHost
{
    // ---- Unmanaged byte-slice string helpers (keep raw Span<byte> inside Framework/) ----

    internal static string ReadLatin1Bytes(byte* ptr, nuint len)
        => ptr == null || len == 0 ? "" : Encoding.Latin1.GetString(new ReadOnlySpan<byte>(ptr, (int)len));

    internal static string ReadAsciiBytes(byte* ptr, nuint len)
        => ptr == null || len == 0 ? "" : Encoding.ASCII.GetString(new ReadOnlySpan<byte>(ptr, (int)len));

    // ---- Chat & VoiceMenu host hooks ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_init(nint hooks, nint frames, byte on, nuint ingestCb, nuint openCb, nuint openTellCb, nuint openSetFocusCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_active();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_follow(byte wanted, byte atMainMenu);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_init_tap(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_set_log_ingest_cb(nuint cb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_chat_server_minor();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_voice_menu_init(nint hooks, nint frames, nuint openedCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_voice_menu_reset();

    internal static bool ChatInit(HookService hooks, bool on, nuint ingestCb, nuint openCb, nuint openTellCb, nuint openSetFocusCb)
        => cxrs_chat_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, on ? (byte)1 : (byte)0,
                          ingestCb, openCb, openTellCb, openSetFocusCb) != 0;

    /// <summary>Whether the CX chatbox is the chat now; off, its hooks hand every call to the engine.</summary>
    internal static bool ChatActive() => cxrs_chat_active() != 0;

    /// <summary>Follow <c>chat.enabled</c>, which only the main menu lets through; true when the chat changed hands.</summary>
    internal static bool ChatFollow(bool wanted, bool atMainMenu)
        => cxrs_chat_follow(wanted ? (byte)1 : (byte)0, atMainMenu ? (byte)1 : (byte)0) != 0;

    internal static bool ChatInitTap(HookService hooks)
        => cxrs_chat_init_tap(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static void ChatSetLogIngestCb(nuint cb)
        => cxrs_chat_set_log_ingest_cb(cb);

    internal static int ChatServerMinor() => cxrs_chat_server_minor();

    internal static bool VoiceMenuInit(HookService hooks, nuint openedCb)
        => cxrs_voice_menu_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, openedCb) != 0;

    internal static void VoiceMenuReset() => cxrs_voice_menu_reset();

    // ---- InboundChannel + SpeechNotify + TypingSignal + TellRouter + TellTarget ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_chat_filed_channel(uint flag, int minor);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_should_notify(uint channel, uint playerId, byte hasLocal, uint localId, byte background);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_truncate_notify_u16(char* src, nuint srcLen, char* dst, nuint dstCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_typing_focused();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_typing_focus();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_typing_unfocus();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_typing_reset();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_chat_typing_mode_of(int channelTag);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_route_tell(int mode, int focusedIndex, int windowCount, int firstTellsHere, int existingWin, int existingTab, RustTellDecision* outDecision);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_tell_tab_unread(byte incomingTell, byte isActive, byte tellTab, byte matches, byte shownOnActive);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_chat_tell_target_kind(byte hasTyped, byte hasPin);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_tell_sent(char* recip, nuint recipLen, char* wire, nuint wireLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_tell_take_echo(char* raw, nuint rawLen, char* dst, nuint dstCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_tell_peek_echo(char* raw, nuint rawLen, char* dst, nuint dstCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_tell_clear();

    internal static uint ChatFiledChannel(uint flag, int minor) => cxrs_chat_filed_channel(flag, minor);

    internal static bool ChatShouldNotify(uint channel, uint playerId, uint? localId, bool background)
        => cxrs_chat_should_notify(channel, playerId, localId.HasValue ? (byte)1 : (byte)0, localId ?? 0u, background ? (byte)1 : (byte)0) != 0;

    internal static string ChatTruncateNotify(string s)
    {
        if (s.Length == 0) return "";
        Span<char> buf = stackalloc char[200];
        fixed (char* src = s)
        fixed (char* dst = buf)
        {
            nuint n = cxrs_chat_truncate_notify_u16(src, (nuint)s.Length, dst, (nuint)buf.Length);
            return n == 0 ? "" : new string(buf[..(int)n]);
        }
    }

    internal static bool ChatTypingFocused() => cxrs_chat_typing_focused() != 0;
    internal static bool ChatTypingFocus() => cxrs_chat_typing_focus() != 0;
    internal static bool ChatTypingUnfocus() => cxrs_chat_typing_unfocus() != 0;
    internal static void ChatTypingReset() => cxrs_chat_typing_reset();
    internal static int ChatTypingModeOf(int channelTag) => cxrs_chat_typing_mode_of(channelTag);

    internal static RustTellDecision ChatRouteTell(int mode, int focusedIndex, int windowCount, int firstTellsHere, int existingWin, int existingTab)
    {
        RustTellDecision d = default;
        cxrs_chat_route_tell(mode, focusedIndex, windowCount, firstTellsHere, existingWin, existingTab, &d);
        return d;
    }

    internal static bool ChatTellTabUnread(bool incomingTell, bool isActive, bool tellTab, bool matches, bool shownOnActive)
        => cxrs_chat_tell_tab_unread(incomingTell ? (byte)1 : (byte)0, isActive ? (byte)1 : (byte)0, tellTab ? (byte)1 : (byte)0,
                                     matches ? (byte)1 : (byte)0, shownOnActive ? (byte)1 : (byte)0) != 0;

    internal static int ChatTellTargetKind(bool hasTyped, bool hasPin)
        => cxrs_chat_tell_target_kind(hasTyped ? (byte)1 : (byte)0, hasPin ? (byte)1 : (byte)0);

    internal static void ChatTellSent(string recipient, string wire)
    {
        fixed (char* rp = recipient)
        fixed (char* wp = wire)
            cxrs_chat_tell_sent(rp, (nuint)recipient.Length, wp, (nuint)wire.Length);
    }

    internal static string ChatTellTakeEcho(string raw)
    {
        Span<char> buf = stackalloc char[512];
        fixed (char* sp = raw)
        fixed (char* dp = buf)
        {
            nuint n = cxrs_chat_tell_take_echo(sp, (nuint)raw.Length, dp, (nuint)buf.Length);
            return n == 0 ? "" : new string(buf[..(int)n]);
        }
    }

    internal static string ChatTellPeekEcho(string raw)
    {
        Span<char> buf = stackalloc char[512];
        fixed (char* sp = raw)
        fixed (char* dp = buf)
        {
            nuint n = cxrs_chat_tell_peek_echo(sp, (nuint)raw.Length, dp, (nuint)buf.Length);
            return n == 0 ? "" : new string(buf[..(int)n]);
        }
    }

    internal static void ChatTellClear() => cxrs_chat_tell_clear();

    // ---- ChatStore ring & merge-walk helpers ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_store_advance_ring(RustStoreRingState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_chat_store_add_tell(RustStoreRingState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_store_clear(RustStoreRingState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_store_ring_slot_back(nuint next, nuint seen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_chat_store_choose_source(nint tIdx, long tellMark, nuint seen, nuint size, long written);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_store_line_matches(uint channelMask, uint lineChannel, byte hasPid, uint filterPid, uint linePid, byte hasPin, byte hasRecip, byte recipMatches, byte hasSender, byte senderMatches);

    internal static int ChatStoreAdvanceRing(ref RustStoreRingState state)
    {
        fixed (RustStoreRingState* p = &state) return (int)cxrs_chat_store_advance_ring(p);
    }

    internal static long ChatStoreAddTell(ref RustStoreRingState state)
    {
        fixed (RustStoreRingState* p = &state) return cxrs_chat_store_add_tell(p);
    }

    internal static void ChatStoreClear(ref RustStoreRingState state)
    {
        fixed (RustStoreRingState* p = &state) cxrs_chat_store_clear(p);
    }

    internal static int ChatStoreRingSlotBack(int next, int seen)
        => (int)cxrs_chat_store_ring_slot_back((nuint)next, (nuint)seen);

    internal static int ChatStoreChooseSource(int tIdx, long tellMark, int seen, int size, long written)
        => cxrs_chat_store_choose_source(tIdx, tellMark, (nuint)seen, (nuint)size, written);

    internal static bool ChatStoreLineMatches(uint channelMask, uint lineChannel, bool hasPid, uint filterPid, uint linePid, bool hasPin, bool hasRecip, bool recipMatches, bool hasSender, bool senderMatches)
        => cxrs_chat_store_line_matches(channelMask, lineChannel, hasPid ? (byte)1 : (byte)0, filterPid, linePid, hasPin ? (byte)1 : (byte)0, hasRecip ? (byte)1 : (byte)0, recipMatches ? (byte)1 : (byte)0, hasSender ? (byte)1 : (byte)0, senderMatches ? (byte)1 : (byte)0) != 0;

    // ---- ColorRunParser + ChatAnim + ChatCommands + InputMarkup + Snippets ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_parse_color_runs_u16(char* src, nuint srcLen, ushort* cpTable, RustColorRunSpan* outSpans, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_chat_anim_residual();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_anim_set_residual(float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_anim_add_residual(float px);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_chat_anim_tick(long nowMs, float tauMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_anim_reset(float residual);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_chat_anim_fade_alpha(long nowTicks, long tsTicks, long lastScrollTicks, byte enabled, double holdSec, double fadeSec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_parse_command_u16(char* src, nuint srcLen, RustParsedCommand* outCmd);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_parse_console_u16(char* src, nuint srcLen, uint* outStart, uint* outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_run_console_utf8(byte* cmd, nuint cmdLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_console_allowed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_classify_markup_u16(char* src, nuint srcLen, byte* outCls, nuint outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_parse_snippet_u16(char* src, nuint srcLen, RustSnippetSpan* outSpan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_lookup_snippet_u16(char* token, nuint tokenLen, char* packedSlots, nuint packedLen, uint* slotOffsets, uint* slotLens, nuint slotCount, nuint* outSlotIdx, RustSnippetSpan* outSpan);

    internal static RustColorRunSpan[] ChatParseColorRuns(string s, ReadOnlySpan<ushort> cpTable)
    {
        if (s.Length == 0) return Array.Empty<RustColorRunSpan>();
        Span<RustColorRunSpan> small = stackalloc RustColorRunSpan[16];
        fixed (char* sp = s)
        fixed (ushort* cp = cpTable)
        fixed (RustColorRunSpan* dp = small)
        {
            nuint need = cxrs_chat_parse_color_runs_u16(sp, (nuint)s.Length, cpTable.Length == 128 ? cp : null, dp, (nuint)small.Length);
            if (need == 0) return Array.Empty<RustColorRunSpan>();
            var arr = new RustColorRunSpan[(int)need];
            if ((int)need <= small.Length)
            {
                small[..(int)need].CopyTo(arr);
                return arr;
            }
            fixed (RustColorRunSpan* ap = arr)
                cxrs_chat_parse_color_runs_u16(sp, (nuint)s.Length, cpTable.Length == 128 ? cp : null, ap, need);
            return arr;
        }
    }

    internal static float ChatAnimResidual { get => cxrs_chat_anim_residual(); set => cxrs_chat_anim_set_residual(value); }
    internal static void ChatAnimAddResidual(float px) => cxrs_chat_anim_add_residual(px);
    internal static float ChatAnimTick(long nowMs, float tauMs) => cxrs_chat_anim_tick(nowMs, tauMs);
    internal static void ChatAnimReset(float residual) => cxrs_chat_anim_reset(residual);
    internal static float ChatAnimFadeAlpha(long nowTicks, long tsTicks, long lastScrollTicks, bool enabled, double holdSec, double fadeSec)
        => cxrs_chat_anim_fade_alpha(nowTicks, tsTicks, lastScrollTicks, enabled ? (byte)1 : (byte)0, holdSec, fadeSec);

    internal static RustParsedCommand ChatParseCommand(string s)
    {
        RustParsedCommand cmd = default;
        fixed (char* sp = s)
            cxrs_chat_parse_command_u16(sp, (nuint)s.Length, &cmd);
        return cmd;
    }

    internal static bool ChatParseConsole(string s, out int cmdStart, out int cmdLen)
    {
        uint start = 0, len = 0;
        fixed (char* sp = s)
        {
            byte hit = cxrs_chat_parse_console_u16(sp, (nuint)s.Length, &start, &len);
            cmdStart = (int)start;
            cmdLen = (int)len;
            return hit != 0;
        }
    }

    /// <summary>Whether vanilla's <c>/d</c> would run its console command here: a game master, or debug mode.</summary>
    internal static bool ChatConsoleAllowed() => cxrs_chat_console_allowed() != 0;

    internal static bool ChatRunConsole(string cmd)
    {
        byte[] utf8 = cmd.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(cmd);
        fixed (byte* p = utf8)
            return cxrs_chat_run_console_utf8(p, (nuint)utf8.Length) != 0;
    }

    internal static void ChatClassifyMarkup(string text, Span<byte> cls)
    {
        if (text.Length == 0 || cls.Length == 0) return;
        fixed (char* sp = text)
        fixed (byte* dp = cls)
            cxrs_chat_classify_markup_u16(sp, (nuint)text.Length, dp, (nuint)cls.Length);
    }

    internal static bool ChatParseSnippet(string slot, out RustSnippetSpan span)
    {
        RustSnippetSpan tmp = default;
        fixed (char* sp = slot)
        {
            byte ok = cxrs_chat_parse_snippet_u16(sp, (nuint)slot.Length, &tmp);
            span = tmp;
            return ok != 0;
        }
    }

    private static void PackStrings(IReadOnlyList<string> list, out char[] packed, out uint[] offsets, out uint[] lens)
    {
        int count = list.Count;
        offsets = new uint[count];
        lens = new uint[count];
        int total = 0;
        for (int i = 0; i < count; i++)
        {
            string s = list[i] ?? "";
            offsets[i] = (uint)total;
            lens[i] = (uint)s.Length;
            total += s.Length;
        }
        packed = total == 0 ? Array.Empty<char>() : new char[total];
        for (int i = 0; i < count; i++)
        {
            string s = list[i] ?? "";
            if (s.Length > 0) s.CopyTo(0, packed, (int)offsets[i], s.Length);
        }
    }

    internal static bool ChatLookupSnippet(string token, IReadOnlyList<string> slots, out int slotIdx, out RustSnippetSpan span)
    {
        slotIdx = -1;
        span = default;
        if (token.Length == 0 || slots.Count == 0) return false;
        PackStrings(slots, out char[] packed, out uint[] offsets, out uint[] lens);
        nuint outIdx = 0;
        RustSnippetSpan outSpan = default;
        fixed (char* tp = token)
        fixed (char* pp = packed)
        fixed (uint* op = offsets)
        fixed (uint* lp = lens)
        {
            if (cxrs_chat_lookup_snippet_u16(tp, (nuint)token.Length, pp, (nuint)packed.Length, op, lp, (nuint)slots.Count, &outIdx, &outSpan) == 0)
                return false;
        }
        slotIdx = (int)outIdx;
        span = outSpan;
        return true;
    }

    // ---- NameCompleter + TextWrapper ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_completer_step_index(nuint idx, nuint len, byte back);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_completer_token_u16(char* src, nuint srcLen, int caret, RustCompletionToken* outTok);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_completer_clean_u16(char* src, nuint srcLen, char* dst, nuint dstCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_completer_match_u16(char* prefix, nuint prefixLen, char* packedCands, nuint packedLen, uint* candOffsets, uint* candLens, nuint candCount, char* outU16, nuint outU16Cap, uint* outLens, nuint outLensCap, nuint* outTotalU16);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_wrap_runes(uint* codepoints, float* advances, nuint count, float maxWidth, RustLineSpan* outSpans, nuint outCap);

    internal static int ChatCompleterStepIndex(int idx, int len, bool back)
        => (int)cxrs_chat_completer_step_index((nuint)idx, (nuint)len, back ? (byte)1 : (byte)0);

    internal static RustCompletionToken ChatCompleterToken(string text, int caret)
    {
        RustCompletionToken tok = default;
        fixed (char* sp = text)
            cxrs_chat_completer_token_u16(sp, (nuint)text.Length, caret, &tok);
        return tok;
    }

    internal static string ChatCompleterClean(string name)
    {
        if (name.Length == 0) return "";
        char[] buf = new char[name.Length];
        fixed (char* sp = name)
        fixed (char* dp = buf)
        {
            nuint n = cxrs_chat_completer_clean_u16(sp, (nuint)name.Length, dp, (nuint)buf.Length);
            return n == 0 ? "" : new string(buf, 0, (int)n);
        }
    }

    internal static string[] ChatCompleterMatch(string prefix, IReadOnlyList<string> candidates)
    {
        if (candidates.Count == 0) return Array.Empty<string>();
        PackStrings(candidates, out char[] packed, out uint[] offsets, out uint[] lens);
        nuint totalU16 = 0;
        nuint count;
        fixed (char* pfp = prefix)
        fixed (char* pp = packed)
        fixed (uint* op = offsets)
        fixed (uint* lp = lens)
        {
            count = cxrs_chat_completer_match_u16(pfp, (nuint)prefix.Length, pp, (nuint)packed.Length, op, lp, (nuint)candidates.Count, null, 0, null, 0, &totalU16);
            if (count == 0) return Array.Empty<string>();
            char[] outBuf = totalU16 == 0 ? Array.Empty<char>() : new char[(int)totalU16];
            uint[] outLens = new uint[(int)count];
            fixed (char* obp = outBuf)
            fixed (uint* olp = outLens)
                cxrs_chat_completer_match_u16(pfp, (nuint)prefix.Length, pp, (nuint)packed.Length, op, lp, (nuint)candidates.Count, obp, totalU16, olp, count, &totalU16);
            var res = new string[(int)count];
            int pos = 0;
            for (int i = 0; i < res.Length; i++)
            {
                int l = (int)outLens[i];
                res[i] = l == 0 ? "" : new string(outBuf, pos, l);
                pos += l;
            }
            return res;
        }
    }

    internal static RustLineSpan[] ChatWrapRunes(ReadOnlySpan<uint> codepoints, ReadOnlySpan<float> advances, float maxWidth)
    {
        int count = Math.Min(codepoints.Length, advances.Length);
        Span<RustLineSpan> small = stackalloc RustLineSpan[16];
        fixed (uint* cp = codepoints)
        fixed (float* ap = advances)
        fixed (RustLineSpan* dp = small)
        {
            nuint need = cxrs_chat_wrap_runes(cp, ap, (nuint)count, maxWidth, dp, (nuint)small.Length);
            var arr = new RustLineSpan[(int)need];
            if ((int)need <= small.Length)
            {
                small[..(int)need].CopyTo(arr);
                return arr;
            }
            fixed (RustLineSpan* op = arr)
                cxrs_chat_wrap_runes(cp, ap, (nuint)count, maxWidth, op, need);
            return arr;
        }
    }

    // ---- EditBuffer opaque handle ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_chat_edit_new();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_free(nint h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_chat_filter_new(int kind, char* pattern, nuint patternLen, int* status, byte* err, nuint errCap, nuint* errLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_filter_free(nint h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_filter_matches(nint h, char* text, nuint textLen, uint channel, byte withName);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_filter_names_speaker(uint channel);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_chat_edit_cursor(nint h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_chat_edit_length(nint h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_edit_text(nint h, char* dst, nuint cap);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_edit_has_selection(nint h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_edit_selection(nint h, int* outStart, int* outEnd);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_edit_selected_text(nint h, char* dst, nuint cap);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_edit_history_count(nint h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_edit_history_item(nint h, nuint idx, char* dst, nuint cap);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_insert(nint h, char* s, nuint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_type(nint h, char* s, nuint len, byte pairs);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_backspace(nint h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_delete(nint h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_delete_word_left(nint h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_delete_word_right(nint h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_move_left(nint h, byte extend);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_move_right(nint h, byte extend);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_move_word_left(nint h, byte extend);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_move_word_right(nint h, byte extend);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_set_caret(nint h, int pos, byte extend);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_select_word_at(nint h, int idx);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_select_all(nint h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_home(nint h, byte extend);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_end(nint h, byte extend);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_replace_range(nint h, int start, int end, char* with, nuint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_edit_expand_range(nint h, int* outStart, int* outEnd);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_edit_commit_expand(nint h, int start, char* exp, nuint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_edit_undo(nint h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_edit_redo(nint h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_history_prev(nint h, byte prefixSearch);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_history_next(nint h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_load_history(nint h, char* packed, nuint packedLen, uint* offsets, uint* lens, nuint count);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_chat_edit_submit(nint h, char* dst, nuint cap);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_load(nint h, char* s, nuint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_edit_clear(nint h);

    internal static nint ChatEditNew() => cxrs_chat_edit_new();
    internal static void ChatEditFree(nint h) => cxrs_chat_edit_free(h);

    /// <summary>Compile a chat tab filter into a handle <see cref="ChatFilterFree"/> releases. <paramref name="kind"/> is
    /// Rust's <c>FilterKind</c>: 0 a <c>regex</c> crate regular expression, 1 / 2 / 3 a plain text the message starts
    /// with / contains / ends with. Zero when it does not compile, with <paramref name="error"/> saying why.</summary>
    internal static nint ChatFilterNew(int kind, string pattern, out string error)
    {
        const int ErrCap = 160; // not-an-offset: byte count of the reason buffer
        byte* err = stackalloc byte[ErrCap];
        int status; nuint errLen;
        nint h;
        fixed (char* p = pattern) h = cxrs_chat_filter_new(kind, p, (nuint)pattern.Length, &status, err, ErrCap, &errLen);
        error = status switch
        {
            0 => "",
            1 => Encoding.ASCII.GetString(err, (int)errLen),
            2 => "too long or too complex",
            3 => "not valid text",
            _ => "not a kind of filter",
        };
        return h;
    }

    internal static void ChatFilterFree(nint h) => cxrs_chat_filter_free(h);

    /// <summary>Whether a line on <paramref name="channel"/> opens with its speaker's name, so a filter there can be
    /// told to read the name too.</summary>
    internal static bool ChatFilterNamesSpeaker(uint channel) => cxrs_chat_filter_names_speaker(channel) != 0;

    /// <summary>Whether the compiled filter passes the line <paramref name="text"/> that arrived on <paramref name="channel"/>:
    /// Rust reads its message, which on a speech channel is what follows the speaker's name, or with
    /// <paramref name="withName"/> the whole line. No managed allocation.</summary>
    internal static bool ChatFilterMatches(nint h, string text, uint channel, bool withName)
    {
        fixed (char* t = text) return cxrs_chat_filter_matches(h, t, (nuint)text.Length, channel, withName ? (byte)1 : (byte)0) != 0;
    }
    internal static int ChatEditCursor(nint h) => cxrs_chat_edit_cursor(h);
    internal static int ChatEditLength(nint h) => cxrs_chat_edit_length(h);

    internal static string ChatEditText(nint h)
    {
        int len = cxrs_chat_edit_length(h);
        if (len <= 0) return "";
        char[] buf = new char[len];
        fixed (char* p = buf)
        {
            nuint got = cxrs_chat_edit_text(h, p, (nuint)len);
            return new string(buf, 0, Math.Min(len, (int)got));
        }
    }

    internal static bool ChatEditHasSelection(nint h) => cxrs_chat_edit_has_selection(h) != 0;

    internal static (int start, int end)? ChatEditSelection(nint h)
    {
        int a = 0, b = 0;
        return cxrs_chat_edit_selection(h, &a, &b) != 0 ? (a, b) : null;
    }

    internal static string ChatEditSelectedText(nint h)
    {
        nuint need = cxrs_chat_edit_selected_text(h, null, 0);
        if (need == 0) return "";
        char[] buf = new char[(int)need];
        fixed (char* p = buf)
        {
            nuint got = cxrs_chat_edit_selected_text(h, p, need);
            return new string(buf, 0, Math.Min((int)need, (int)got));
        }
    }

    internal static string[] ChatEditHistory(nint h)
    {
        int count = (int)cxrs_chat_edit_history_count(h);
        if (count == 0) return Array.Empty<string>();
        var res = new string[count];
        for (int i = 0; i < count; i++)
        {
            nuint need = cxrs_chat_edit_history_item(h, (nuint)i, null, 0);
            if (need == 0) { res[i] = ""; continue; }
            char[] buf = new char[(int)need];
            fixed (char* p = buf)
            {
                nuint got = cxrs_chat_edit_history_item(h, (nuint)i, p, need);
                res[i] = new string(buf, 0, Math.Min((int)need, (int)got));
            }
        }
        return res;
    }

    internal static void ChatEditInsert(nint h, string s)
    {
        if (string.IsNullOrEmpty(s)) return;
        fixed (char* p = s) cxrs_chat_edit_insert(h, p, (nuint)s.Length);
    }

    internal static void ChatEditType(nint h, string s, bool pairs)
    {
        if (string.IsNullOrEmpty(s)) return;
        fixed (char* p = s) cxrs_chat_edit_type(h, p, (nuint)s.Length, pairs ? (byte)1 : (byte)0);
    }

    internal static void ChatEditBackspace(nint h) => cxrs_chat_edit_backspace(h);
    internal static void ChatEditDelete(nint h) => cxrs_chat_edit_delete(h);
    internal static void ChatEditDeleteWordLeft(nint h) => cxrs_chat_edit_delete_word_left(h);
    internal static void ChatEditDeleteWordRight(nint h) => cxrs_chat_edit_delete_word_right(h);
    internal static void ChatEditMoveLeft(nint h, bool extend) => cxrs_chat_edit_move_left(h, extend ? (byte)1 : (byte)0);
    internal static void ChatEditMoveRight(nint h, bool extend) => cxrs_chat_edit_move_right(h, extend ? (byte)1 : (byte)0);
    internal static void ChatEditMoveWordLeft(nint h, bool extend) => cxrs_chat_edit_move_word_left(h, extend ? (byte)1 : (byte)0);
    internal static void ChatEditMoveWordRight(nint h, bool extend) => cxrs_chat_edit_move_word_right(h, extend ? (byte)1 : (byte)0);
    internal static void ChatEditSetCaret(nint h, int pos, bool extend) => cxrs_chat_edit_set_caret(h, pos, extend ? (byte)1 : (byte)0);
    internal static void ChatEditSelectWordAt(nint h, int idx) => cxrs_chat_edit_select_word_at(h, idx);
    internal static void ChatEditSelectAll(nint h) => cxrs_chat_edit_select_all(h);
    internal static void ChatEditHome(nint h, bool extend) => cxrs_chat_edit_home(h, extend ? (byte)1 : (byte)0);
    internal static void ChatEditEnd(nint h, bool extend) => cxrs_chat_edit_end(h, extend ? (byte)1 : (byte)0);

    internal static void ChatEditReplaceRange(nint h, int start, int end, string with)
    {
        string s = with ?? "";
        fixed (char* p = s) cxrs_chat_edit_replace_range(h, start, end, p, (nuint)s.Length);
    }

    internal static bool ChatEditExpandRange(nint h, out int start, out int end)
    {
        int a = 0, b = 0;
        byte ok = cxrs_chat_edit_expand_range(h, &a, &b);
        start = a;
        end = b;
        return ok != 0;
    }

    internal static bool ChatEditCommitExpand(nint h, int start, string exp)
    {
        string s = exp ?? "";
        fixed (char* p = s) return cxrs_chat_edit_commit_expand(h, start, p, (nuint)s.Length) != 0;
    }

    internal static bool ChatEditUndo(nint h) => cxrs_chat_edit_undo(h) != 0;
    internal static bool ChatEditRedo(nint h) => cxrs_chat_edit_redo(h) != 0;
    internal static void ChatEditHistoryPrev(nint h, bool prefixSearch) => cxrs_chat_edit_history_prev(h, prefixSearch ? (byte)1 : (byte)0);
    internal static void ChatEditHistoryNext(nint h) => cxrs_chat_edit_history_next(h);

    internal static void ChatEditLoadHistory(nint h, IEnumerable<string> lines)
    {
        var list = lines is IReadOnlyList<string> r ? r : new List<string>(lines);
        if (list.Count == 0)
        {
            cxrs_chat_edit_load_history(h, null, 0, null, null, 0);
            return;
        }
        PackStrings(list, out char[] packed, out uint[] offsets, out uint[] lens);
        fixed (char* pp = packed)
        fixed (uint* op = offsets)
        fixed (uint* lp = lens)
            cxrs_chat_edit_load_history(h, pp, (nuint)packed.Length, op, lp, (nuint)list.Count);
    }

    internal static string ChatEditSubmit(nint h)
    {
        int len = cxrs_chat_edit_length(h);
        if (len <= 0)
        {
            cxrs_chat_edit_submit(h, null, 0);
            return "";
        }
        char[] buf = new char[len];
        fixed (char* p = buf)
        {
            nuint got = cxrs_chat_edit_submit(h, p, (nuint)len);
            return new string(buf, 0, Math.Min(len, (int)got));
        }
    }

    internal static void ChatEditLoad(nint h, string text)
    {
        string s = text ?? "";
        fixed (char* p = s) cxrs_chat_edit_load(h, p, (nuint)s.Length);
    }

    internal static void ChatEditClear(nint h) => cxrs_chat_edit_clear(h);

    // ---- VoicePanel opaque handle ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_voice_panel_new();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_voice_panel_free(nint h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_voice_panel_set_flags(nint h, byte open, byte hidden, byte floating);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_voice_panel_show(nint h, nuint entryCount);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_voice_panel_cancel_grab(nint h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_voice_panel_step(nint h, long nowMs);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_voice_panel_layout(nint h, float lineH, float keyW, float textW, float titleW, float chatX, float chatY, float chatW, float chatH, byte hasSpot, float spotX, float spotY, float spotBottom, float userW, byte growUp, float vpW, float vpH);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_voice_panel_hit(nint h, float x, float y);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_voice_panel_row_at(nint h, float y);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_voice_panel_press(nint h, float x, float y, RustVoicePressResult* outRes);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_voice_panel_motion(nint h, float x, float y);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_voice_panel_wheel(nint h, int dy);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_voice_panel_release(nint h, float x, float y, RustVoiceReleaseResult* outRes);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_voice_panel_snapshot(nint h, RustVoicePanelSnapshot* outSnap);

    internal static nint VoicePanelNew() => cxrs_voice_panel_new();
    internal static void VoicePanelFree(nint h) => cxrs_voice_panel_free(h);
    internal static void VoicePanelSetFlags(nint h, bool open, bool hidden, bool floating)
        => cxrs_voice_panel_set_flags(h, open ? (byte)1 : (byte)0, hidden ? (byte)1 : (byte)0, floating ? (byte)1 : (byte)0);
    internal static void VoicePanelShow(nint h, int entryCount) => cxrs_voice_panel_show(h, (nuint)Math.Max(0, entryCount));
    internal static void VoicePanelCancelGrab(nint h) => cxrs_voice_panel_cancel_grab(h);
    internal static void VoicePanelStep(nint h, long nowMs) => cxrs_voice_panel_step(h, nowMs);

    internal static void VoicePanelLayout(nint h, float lineH, float keyW, float textW, float titleW,
        float chatX, float chatY, float chatW, float chatH, bool hasSpot, float spotX, float spotY, float spotBottom,
        float userW, bool growUp, float vpW, float vpH)
        => cxrs_voice_panel_layout(h, lineH, keyW, textW, titleW, chatX, chatY, chatW, chatH,
            hasSpot ? (byte)1 : (byte)0, spotX, spotY, spotBottom, userW, growUp ? (byte)1 : (byte)0, vpW, vpH);

    internal static bool VoicePanelHit(nint h, float x, float y) => cxrs_voice_panel_hit(h, x, y) != 0;
    internal static int VoicePanelRowAt(nint h, float y) => cxrs_voice_panel_row_at(h, y);

    internal static RustVoicePressResult VoicePanelPress(nint h, float x, float y)
    {
        RustVoicePressResult r = default;
        cxrs_voice_panel_press(h, x, y, &r);
        return r;
    }

    internal static bool VoicePanelMotion(nint h, float x, float y) => cxrs_voice_panel_motion(h, x, y) != 0;
    internal static bool VoicePanelWheel(nint h, int dy) => cxrs_voice_panel_wheel(h, dy) != 0;

    internal static RustVoiceReleaseResult VoicePanelRelease(nint h, float x, float y)
    {
        RustVoiceReleaseResult r = default;
        cxrs_voice_panel_release(h, x, y, &r);
        return r;
    }

    internal static RustVoicePanelSnapshot VoicePanelSnapshot(nint h)
    {
        RustVoicePanelSnapshot s = default;
        cxrs_voice_panel_snapshot(h, &s);
        return s;
    }
}
