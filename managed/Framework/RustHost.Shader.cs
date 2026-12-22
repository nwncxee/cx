using System;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>The shader text path in Rust (<c>cx_core::alloy::shader</c>): the embedded GLSL, include expansion and the
/// library swap. Every entry runs on any thread; the lookup <see cref="ShdContent"/> takes runs on the caller's.</summary>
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
}
