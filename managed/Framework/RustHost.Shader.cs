using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>One UTF-8 text handed to Rust (<c>Text</c>, <c>cx_ffi/src/alloy/shader.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustShdText
{
    public byte* Ptr;
    public nuint Len;
}

/// <summary>An overridable pair handed to Rust (<c>PairIn</c>, <c>cx_ffi/src/alloy/shader.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustShdPairIn
{
    public RustShdText VsRef, Vs, FsRef, Fs, What;
    public byte Quiet, Check;
}

/// <summary>A stage handed to Rust to finish (<c>FinishIn</c>, <c>cx_ffi/src/alloy/shader.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustShdFinishIn
{
    public RustShdText Src, What;
    public byte Quiet, FromContent, Host, Tokens;
}

/// <summary>A content region Rust hands over for translation (<c>RegionIn</c>, <c>cx_alloy/src/programs/source.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustShdRegionIn
{
    public RustShdText Vs, Fs, What, Ahead, Seen;
    public byte Sky, Fragment, Quiet;
}

/// <summary>The sizes a stage's tokens stand for (<c>Sizes</c>, <c>cx_core/src/alloy/shader/tokens.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustShdSizes
{
    public int ClusterCap, SortCap, DynSpheres, Cubes, Group, Aa, PostMask, PostQuality;
}

/// <summary>The shader text path in Rust: the embedded GLSL, include expansion, the library swap and which override wins
/// (<c>cx_core::alloy::shader</c>), over the resource chain <see cref="ShdSetSource"/> reads. What reads that chain --
/// <see cref="ShdOverride"/>, <see cref="ShdSwap"/>, <see cref="ShdLib"/>, <see cref="ShdPair"/> -- is the game thread's:
/// Rust answers another one with the embedded text. The rest runs on any thread, and the lookup
/// <see cref="ShdContent"/> takes runs on the caller's.</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_embedded(byte* name, nuint len, byte expand, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_shd_names(RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_expand(byte* src, nuint srcLen, byte* name, nuint nameLen, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_content(byte* src, nuint len, delegate* unmanaged[Cdecl]<nint, byte*, nuint, void*, void> ask,
                                                nint ctx, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_reply(void* reply, byte* text, nuint len);

    /// <summary>One <see cref="ShdContent"/> call's lookup, and what it threw: an exception cannot cross the Rust frames
    /// between, so it waits here and is rethrown on the far side.</summary>
    private sealed class ShdAsk(Func<string, string?> lookup)
    {
        public readonly Func<string, string?> Lookup = lookup;
        public ExceptionDispatchInfo? Thrown;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void ShdAskThunk(nint ctx, byte* name, nuint len, void* reply)
    {
        var ask = (ShdAsk)GCHandle.FromIntPtr(ctx).Target!;
        if (ask.Thrown != null) return;
        try
        {
            if (ask.Lookup(Encoding.UTF8.GetString(name, (int)len)) is not { } text) return;
            byte[] b = Encoding.UTF8.GetBytes(text);
            fixed (byte* p = b) cxrs_shd_reply(reply, p, (nuint)b.Length);
        }
        catch (Exception e) { ask.Thrown = ExceptionDispatchInfo.Capture(e); }
    }

    /// <summary>Embedded file <paramref name="name"/> (<c>cx_ownlit_fs.glsl</c>), its includes spliced when
    /// <paramref name="expand"/>; null for a name no file has, which <paramref name="expand"/> logs.</summary>
    internal static string? ShdEmbedded(string name, bool expand)
    {
        byte[] n = Encoding.UTF8.GetBytes(name);
        RustP16GlslBuf buf = default;
        bool found;
        fixed (byte* p = n) found = cxrs_shd_embedded(p, (nuint)n.Length, expand ? (byte)1 : (byte)0, &buf) != 0;
        string text = TakeP16GlslString(buf);
        return found ? text : null;
    }

    /// <summary>Every embedded file's name, in ordinal order.</summary>
    internal static string[] ShdNames()
    {
        RustP16GlslBuf buf = default;
        cxrs_shd_names(&buf);
        return TakeP16GlslString(buf).Split('\n', StringSplitOptions.RemoveEmptyEntries);
    }

    /// <summary><paramref name="src"/>, a content override's text, with its includes spliced; null, logged, past the budget.</summary>
    internal static string? ShdExpand(string src, string name)
    {
        byte[] s = Encoding.UTF8.GetBytes(src), n = Encoding.UTF8.GetBytes(name);
        RustP16GlslBuf buf = default;
        bool ok;
        fixed (byte* sp = s) fixed (byte* np = n) ok = cxrs_shd_expand(sp, (nuint)s.Length, np, (nuint)n.Length, &buf) != 0;
        string text = TakeP16GlslString(buf);
        return ok ? text : null;
    }

    /// <summary><paramref name="src"/> with every bracketed library <paramref name="lookup"/> answers for swapped in; null
    /// when it stands as it is: nothing supplied, or, logged, the swaps ran past the budget.</summary>
    internal static string? ShdContent(string src, Func<string, string?> lookup)
    {
        byte[] s = Encoding.UTF8.GetBytes(src);
        var ask = new ShdAsk(lookup);
        GCHandle h = GCHandle.Alloc(ask);
        RustP16GlslBuf buf = default;
        bool swapped;
        try
        {
            fixed (byte* p = s) swapped = cxrs_shd_content(p, (nuint)s.Length, &ShdAskThunk, GCHandle.ToIntPtr(h), &buf) != 0;
        }
        finally { h.Free(); }
        string text = TakeP16GlslString(buf);
        ask.Thrown?.Throw();
        return swapped ? text : null;
    }

    // ---- the resource chain ----

    /// <summary>What a <see cref="ShdReader"/> is asked for: <c>KIND_*</c>, <c>cx_alloy/src/programs/source.rs</c>.</summary>
    internal const uint ShdKindState = 0, ShdKindShd = 1, ShdKindLook = 2, ShdKindFresh = 3, ShdKindEngine = 4, ShdKindWinner = 5;

    /// <summary>What a <see cref="ShdReader"/> says beside its bytes: <c>SAYS_*</c>, <c>cx_alloy/src/programs/source.rs</c>.</summary>
    internal const uint ShdSaysKeep = 1, ShdSaysRetry = 2, ShdSaysModules = 4, ShdSaysUp = 8, ShdSaysBridge = 0x10, ShdSaysHost = 0x20,   // not-an-offset: answer bits
                        ShdSaysOnDisk = 0x80, ShdSaysNoEngine = 0x100, ShdSaysContent = 0x200;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_stub(byte set);

    /// <summary>Override regions keep their stub: a content copy spliced into one made a program fail to compile, so every
    /// program built for the rest of this module draws Alloy's own in its place. Set by the world programs' ladder in
    /// Rust, cleared with the module's programs. Any thread.</summary>
    internal static bool ShdStub
    {
        get => cxrs_shd_stub(byte.MaxValue) != 0;
        set => cxrs_shd_stub(value ? (byte)1 : (byte)0);
    }

    /// <summary>Reads the resource chain for Rust: the bytes behind <paramref name="name"/>, null for none, the content edge
    /// now current, and the <c>ShdSays*</c> bits. Runs on the game thread, inside a call that thread made.</summary>
    internal delegate uint ShdReader(uint kind, string name, bool quiet, out byte[]? bytes, out long edge);

    /// <summary>Translates a content region for Rust; null when the stage is refused. Runs as <see cref="ShdReader"/> does.</summary>
    internal delegate string? ShdTranslator(bool sky, bool fragment, string vs, string fs, string what, List<string> seen, string ahead, bool quiet);

    /// <summary>The reader, and what it threw during the call now running: it waits here until that call is back.</summary>
    private sealed class ShdSourceState
    {
        public ShdReader? Read;
        public ShdTranslator? Translate;
        public ExceptionDispatchInfo? Thrown;
    }

    private static readonly ShdSourceState _shdSource = new();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_set_source(delegate* unmanaged[Cdecl]<uint, byte*, nuint, byte, void*, long*, uint> read,
                                                   delegate* unmanaged[Cdecl]<RustShdRegionIn*, void*, void> region);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_sizes(RustShdSizes* sizes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_tokens(byte* src, nuint len, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_finish(RustShdFinishIn* args, RustP16GlslBuf* outText, byte* content);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_chain_text(byte* name, nuint len, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_content_stage(byte* name, nuint len, byte* what, nuint whatLen, byte quiet, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_main_text(byte* stock, nuint stockLen, byte* name, nuint nameLen, byte* env, nuint envLen, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_target_adapter(byte* text, nuint textLen, byte hasStandard, byte* standard, nuint standardLen,
                                                       RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_shd_game_thread();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_shd_edge();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_override(byte* name, nuint len, byte quiet, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_swap(byte* src, nuint len, byte quiet, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_lib(byte* src, nuint srcLen, byte* what, nuint whatLen, byte quiet, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_pair(RustShdPairIn* args, RustP16GlslBuf* outVs, RustP16GlslBuf* outFs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_blocks_safe(byte* embedded, nuint embeddedLen, byte* src, nuint srcLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_pass_safe(byte* src, nuint len);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static uint ShdReadThunk(uint kind, byte* name, nuint len, byte quiet, void* reply, long* edge)
    {
        *edge = 0;
        ShdSourceState s = _shdSource;
        // a failed read is not an absent resource, so nothing is kept of it
        if (s.Read == null || s.Thrown != null) return ShdSaysRetry;
        try
        {
            uint says = s.Read(kind, Encoding.UTF8.GetString(name, (int)len), quiet != 0, out byte[]? bytes, out *edge);
            if (bytes != null)
                fixed (byte* p = bytes) cxrs_shd_reply(reply, p, (nuint)bytes.Length);
            return says;
        }
        catch (Exception e)
        {
            s.Thrown = ExceptionDispatchInfo.Capture(e);
            return ShdSaysRetry;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void ShdRegionThunk(RustShdRegionIn* r, void* reply)
    {
        ShdSourceState s = _shdSource;
        if (s.Translate == null || s.Thrown != null) return;
        static string Get(RustShdText t) => Encoding.UTF8.GetString(t.Ptr, (int)t.Len);
        try
        {
            var seen = new List<string>(Get(r->Seen).Split('\n', StringSplitOptions.RemoveEmptyEntries));
            if (s.Translate(r->Sky != 0, r->Fragment != 0, Get(r->Vs), Get(r->Fs), Get(r->What), seen, Get(r->Ahead), r->Quiet != 0) is not { } body) return;
            byte[] b = Encoding.UTF8.GetBytes(body);
            fixed (byte* p = b) cxrs_shd_reply(reply, p, (nuint)b.Length);
        }
        catch (Exception e) { s.Thrown = ExceptionDispatchInfo.Capture(e); }
    }

    /// <summary>Rethrows what the reader or the translator threw during the native call just back.</summary>
    private static void ShdRethrow()
    {
        ExceptionDispatchInfo? thrown = _shdSource.Thrown;
        if (thrown == null) return;
        _shdSource.Thrown = null;
        thrown.Throw();
    }

    /// <summary>Hands Rust the reader of the resource chain and the translator of content regions, once a process, before
    /// anything asks for an override.</summary>
    internal static void ShdSetSource(ShdReader read, ShdTranslator translate)
    {
        _shdSource.Read = read;
        _shdSource.Translate = translate;
        cxrs_shd_set_source(&ShdReadThunk, &ShdRegionThunk);
    }

    /// <summary>The sizes a stage's tokens stand for from here on.</summary>
    internal static void ShdSetSizes(RustShdSizes sizes) => cxrs_shd_sizes(&sizes);

    /// <summary><paramref name="src"/> with its sizing tokens expanded.</summary>
    internal static string ShdTokens(string src)
    {
        byte[] s = Encoding.UTF8.GetBytes(src);
        RustP16GlslBuf buf = default;
        bool changed;
        fixed (byte* p = s) changed = cxrs_shd_tokens(p, (nuint)s.Length, &buf) != 0;
        string text = TakeP16GlslString(buf);
        return changed ? text : src;
    }

    /// <summary><paramref name="src"/> with its vanilla regions spliced and, when <paramref name="tokens"/>, its sizing tokens
    /// expanded; null when it stands. <paramref name="content"/>: a spliced file is a server's or a player's.</summary>
    internal static string? ShdFinish(string src, string what, bool quiet, bool fromContent, bool host, bool tokens, out bool content)
    {
        byte[] s = Encoding.UTF8.GetBytes(src), w = Encoding.UTF8.GetBytes(what);
        RustP16GlslBuf buf = default;
        byte fromServer = 0;
        bool changed;
        fixed (byte* sp = s) fixed (byte* wp = w)
        {
            var args = new RustShdFinishIn
            {
                Src = new() { Ptr = sp, Len = (nuint)s.Length }, What = new() { Ptr = wp, Len = (nuint)w.Length },
                Quiet = quiet ? (byte)1 : (byte)0, FromContent = fromContent ? (byte)1 : (byte)0, Host = host ? (byte)1 : (byte)0,
                Tokens = tokens ? (byte)1 : (byte)0,
            };
            changed = cxrs_shd_finish(&args, &buf, &fromServer) != 0;
        }
        content = fromServer != 0;
        string text = TakeP16GlslString(buf);
        ShdRethrow();
        return changed ? text : null;
    }

    /// <summary>The chain's text for <c>&lt;resref&gt;.shd</c>, for a reader outside the splice; null when the bridge is off
    /// or nothing answers.</summary>
    internal static string? ShdChainText(string resref)
    {
        byte[] n = Encoding.UTF8.GetBytes(resref);
        RustP16GlslBuf buf = default;
        bool found;
        fixed (byte* p = n) found = cxrs_shd_chain_text(p, (nuint)n.Length, &buf) != 0;
        string text = TakeP16GlslString(buf);
        ShdRethrow();
        return found ? text : null;
    }

    /// <summary>A content stage's whole text, every include it names resolved and nothing substituted.</summary>
    internal static string? ShdContentStage(string resref, string what, bool quiet)
    {
        byte[] n = Encoding.UTF8.GetBytes(resref), w = Encoding.UTF8.GetBytes(what);
        RustP16GlslBuf buf = default;
        bool found;
        fixed (byte* np = n) fixed (byte* wp = w)
            found = cxrs_shd_content_stage(np, (nuint)n.Length, wp, (nuint)w.Length, quiet ? (byte)1 : (byte)0, &buf) != 0;
        string text = TakeP16GlslString(buf);
        ShdRethrow();
        return found ? text : null;
    }

    /// <summary>Content stage <paramref name="stock"/> rewritten to run whole as a function of the stage whose text ahead of
    /// it is <paramref name="env"/>; null, logged, for one with no <c>main()</c>.</summary>
    internal static string? ShdMainText(string stock, string resref, string env)
    {
        byte[] s = Encoding.UTF8.GetBytes(stock), n = Encoding.UTF8.GetBytes(resref), e = Encoding.UTF8.GetBytes(env);
        RustP16GlslBuf buf = default;
        bool ok;
        fixed (byte* sp = s) fixed (byte* np = n) fixed (byte* ep = e)
            ok = cxrs_shd_main_text(sp, (nuint)s.Length, np, (nuint)n.Length, ep, (nuint)e.Length, &buf) != 0;
        string text = TakeP16GlslString(buf);
        ShdRethrow();
        return ok ? text : null;
    }

    /// <summary>The adapter between a content <c>inc_target.shd</c> and the entry points the lit stages call, chosen by
    /// <paramref name="standard"/>, the winning <c>inc_standard.shd</c>; null when the text does not define that one.</summary>
    internal static string? ShdTargetAdapter(string text, string? standard)
    {
        byte[] t = Encoding.UTF8.GetBytes(text), s = Encoding.UTF8.GetBytes(standard ?? "");
        RustP16GlslBuf buf = default;
        bool found;
        fixed (byte* tp = t) fixed (byte* sp = s)
            found = cxrs_shd_target_adapter(tp, (nuint)t.Length, standard != null ? (byte)1 : (byte)0, sp, (nuint)s.Length, &buf) != 0;
        string adapter = TakeP16GlslString(buf);
        return found ? adapter : null;
    }

    /// <summary>The calling thread is the game's, and the only one whose shader text reads the chain from here on. Not said
    /// when the extender starts: on Windows that is a thread of its own.</summary>
    internal static void ShdGameThread() => cxrs_shd_game_thread();

    /// <summary>A module or content edge, or a shader reload: the overrides kept are dropped.</summary>
    internal static void ShdEdge() => cxrs_shd_edge();

    /// <summary>The text of <c>&lt;resref&gt;.shd</c>, its includes spliced; null when the chain has no text for it.</summary>
    internal static string? ShdOverride(string resref, bool quiet)
    {
        byte[] n = Encoding.UTF8.GetBytes(resref);
        RustP16GlslBuf buf = default;
        bool found;
        fixed (byte* p = n) found = cxrs_shd_override(p, (nuint)n.Length, quiet ? (byte)1 : (byte)0, &buf) != 0;
        string text = TakeP16GlslString(buf);
        ShdRethrow();
        return found ? text : null;
    }

    /// <summary><paramref name="src"/> with every bracketed library the chain holds swapped in; null when it stands.</summary>
    internal static string? ShdSwap(string src, bool quiet)
    {
        byte[] s = Encoding.UTF8.GetBytes(src);
        RustP16GlslBuf buf = default;
        bool swapped;
        fixed (byte* p = s) swapped = cxrs_shd_swap(p, (nuint)s.Length, quiet ? (byte)1 : (byte)0, &buf) != 0;
        string text = TakeP16GlslString(buf);
        ShdRethrow();
        return swapped ? text : null;
    }

    /// <summary><see cref="ShdSwap"/>, refused when it leaves the stage reading a uniform block's terms loose.</summary>
    internal static string? ShdLib(string src, string what, bool quiet)
    {
        byte[] s = Encoding.UTF8.GetBytes(src), w = Encoding.UTF8.GetBytes(what);
        RustP16GlslBuf buf = default;
        bool swapped;
        fixed (byte* sp = s) fixed (byte* wp = w)
            swapped = cxrs_shd_lib(sp, (nuint)s.Length, wp, (nuint)w.Length, quiet ? (byte)1 : (byte)0, &buf) != 0;
        string text = TakeP16GlslString(buf);
        ShdRethrow();
        return swapped ? text : null;
    }

    /// <summary>An overridable pair once the chain has had its say; a null text is the embedded one, and
    /// <c>Staged</c> says a stage override won either stage. <paramref name="check"/>: go back to the embedded pair when an
    /// override reads a uniform block's terms loose.</summary>
    internal static (string? Vs, string? Fs, bool Staged) ShdPair(string vsRef, string vs, string fsRef, string fs, string what,
                                                                  bool quiet, bool check)
    {
        byte[] vr = Encoding.UTF8.GetBytes(vsRef), v = Encoding.UTF8.GetBytes(vs), fr = Encoding.UTF8.GetBytes(fsRef),
               f = Encoding.UTF8.GetBytes(fs), w = Encoding.UTF8.GetBytes(what);
        RustP16GlslBuf outVs = default, outFs = default;
        int won;
        fixed (byte* vrp = vr) fixed (byte* vp = v) fixed (byte* frp = fr) fixed (byte* fp = f) fixed (byte* wp = w)
        {
            var args = new RustShdPairIn
            {
                VsRef = new() { Ptr = vrp, Len = (nuint)vr.Length }, Vs = new() { Ptr = vp, Len = (nuint)v.Length },
                FsRef = new() { Ptr = frp, Len = (nuint)fr.Length }, Fs = new() { Ptr = fp, Len = (nuint)f.Length },
                What = new() { Ptr = wp, Len = (nuint)w.Length }, Quiet = quiet ? (byte)1 : (byte)0, Check = check ? (byte)1 : (byte)0,
            };
            won = cxrs_shd_pair(&args, &outVs, &outFs);
        }
        string wonVs = TakeP16GlslString(outVs), wonFs = TakeP16GlslString(outFs);
        ShdRethrow();
        return ((won & 1) != 0 ? wonVs : null, (won & 2) != 0 ? wonFs : null, (won & 4) != 0);
    }

    /// <summary>Every Alloy uniform block <paramref name="src"/> reads is the one the extender fills: it declares the
    /// library's body, or names no member of it. <paramref name="embedded"/> is the shipped text it stands in for, and says
    /// which blocks the stage reads. An override that kept a member as a loose uniform links cleanly and reads zeros.</summary>
    internal static bool ShdBlocksSafe(string embedded, string src)
    {
        byte[] e = Encoding.UTF8.GetBytes(embedded), s = Encoding.UTF8.GetBytes(src);
        fixed (byte* ep = e) fixed (byte* sp = s) return cxrs_shd_blocks_safe(ep, (nuint)e.Length, sp, (nuint)s.Length) != 0;
    }

    /// <summary><see cref="ShdBlocksSafe"/> for the <c>CxPass</c> block alone.</summary>
    internal static bool ShdPassSafe(string src)
    {
        byte[] s = Encoding.UTF8.GetBytes(src);
        fixed (byte* p = s) return cxrs_shd_pass_safe(p, (nuint)s.Length) != 0;
    }
}
