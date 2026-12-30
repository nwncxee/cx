using System.Runtime.InteropServices;
using System.Text;
using CX.Graphics.Rhi;
using CX.Alloy;

namespace CX.Framework;

/// <summary>A pair's halves by the names they run under (<c>PairNames</c>, <c>cx_ffi/src/alloy/content_pairs.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustProgPairNames
{
    public RustShdText Vs, Fs;
    public uint Flags, Feat;
}

/// <summary>What a pair is (<c>ReadOut</c>, <c>cx_ffi/src/alloy/content_pairs.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustProgPairOut
{
    public ulong Pair;
    public RustP16GlslBuf Vertex, Fragment;
    public uint Says;
}

/// <summary>One program of a pair (<c>PollIn</c>, <c>cx_ffi/src/alloy/content_pairs.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustProgPollIn
{
    public ulong Pair;
    public RustShdText Images;
    public uint Variant, Flags;
}

/// <summary>What a poll found (<c>PollOut</c>, <c>cx_ffi/src/alloy/content_pairs.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustProgPollOut
{
    public ulong Handle;
    public RustP16GlslBuf Why;
}

/// <summary>How a sky was built (<c>SkyOut</c>, <c>cx_ffi/src/alloy/content_pairs.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustProgSkyOut
{
    public RustProgGot Got;
    public RustP16GlslBuf Params;
}

/// <summary>A hosted pair: the name each half runs under, and whether that is its native stage. <c>Cover</c> is the sky
/// engine's: its fragment half over the whole view instead of over a dome's mesh.</summary>
internal readonly record struct PairNames(string Vs, string Fs, bool NativeVs = false, bool NativeFs = false, bool Cover = false);

/// <summary>A content pair read into the lit stages: <see cref="Handle"/> names it in Rust until <see cref="RustHost.ContentDrop"/>.
/// A half that adds nothing to its stock counterpart has no translation; <see cref="Deferred"/> says the lit stage in use can
/// fill the G-buffer.</summary>
internal sealed record ContentPair(ulong Handle, ContentStage.Result? Vertex, ContentStage.Result? Fragment, bool Deferred);

/// <summary>How far one of a pair's programs has come (<c>POLL_*</c>, <c>cx_ffi/src/alloy/content_pairs.rs</c>);
/// <see cref="RefusedUnits"/>: the images of its native halves cannot be bound. <see cref="Later"/>, of a set
/// (<see cref="RustHost.ProgSetPoll"/>) and of a sky's pipelines: as <see cref="Waiting"/>, but the device refused what is missing and
/// tries it again later, so no loading picture waits for it.</summary>
internal enum ContentPoll : uint { Unasked, Waiting, Ready, Refused, RefusedUnits, Later }

/// <summary>A server's hosted stages in Rust (<c>cx_alloy::programs::content</c>): a content pair is read into a handle, its
/// programs compiled off the game's thread and polled for; a sky pair is built where it is asked for, or as a set
/// (<see cref="ProgSetSky"/>). The game's thread, every call.</summary>
public static unsafe partial class RustHost
{
    private const uint PairNativeVs = 1, PairNativeFs = 2, PairNoHost = 4, PairCover = 8;   // not-an-offset: flags
    private const uint PairReads = 1, PairPlain = 2, PairDeferred = 4, PairPollPeek = 2;   // not-an-offset: answers and flags

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_prog_content_read(RustProgPairNames* args, RustProgPairOut* outPair);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_prog_content_drop(ulong pair);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_prog_content_clear();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_prog_content_poll(nint dev, RustProgPollIn* args, RustProgPollOut* outPoll);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_content_text(RustProgPollIn* args, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_sky(nint dev, RustProgPairNames* args, RustShdText images, uint flags, RustProgSkyOut* outSky);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_sky_text(RustProgPairNames* args, RustShdText images, uint flags, RustP16GlslBuf* outText);

    private static uint PairFlags(in PairNames n) => (n.NativeVs ? PairNativeVs : 0) | (n.NativeFs ? PairNativeFs : 0) | (n.Cover ? PairCover : 0);

    /// <summary>Reads content pair <paramref name="names"/>, which the log calls <paramref name="feat"/>, from the resource chain
    /// into the lit stages. Null with no <paramref name="refused"/>: both halves add nothing to the stock pair.
    /// <paramref name="host"/> false, a self-check's alone, leaves its regions at their stubs.</summary>
    internal static ContentPair? ContentRead(int feat, in PairNames names, out string? refused, bool host = true)
    {
        byte[] v = Encoding.UTF8.GetBytes(names.Vs), f = Encoding.UTF8.GetBytes(names.Fs);
        RustProgPairOut o = default;
        uint read;
        fixed (byte* vp = v) fixed (byte* fp = f)
        {
            var args = new RustProgPairNames { Vs = Lend(vp, v), Fs = Lend(fp, f), Flags = PairFlags(in names) | (host ? 0 : PairNoHost), Feat = (uint)feat };
            read = cxrs_prog_content_read(&args, &o);
        }
        byte[] vertex = TakeP16GlslBytes(o.Vertex), fragment = TakeP16GlslBytes(o.Fragment);
        if (_shdThrown != null && o.Pair != 0) cxrs_prog_content_drop(o.Pair);
        ShdRethrow();
        refused = read is PairReads or PairPlain ? null : Encoding.UTF8.GetString(vertex);
        if (read != PairReads) return null;
        return new ContentPair(o.Pair, (o.Says & 1) != 0 ? ReadHalf(vertex) : null, (o.Says & 2) != 0 ? ReadHalf(fragment) : null, (o.Says & PairDeferred) != 0);
    }

    /// <summary>Drops a pair with all that was compiled of it; the programs made are their holder's.</summary>
    internal static void ContentDrop(ulong pair) => cxrs_prog_content_drop(pair);

    /// <summary>Drops all that was compiled of every pair, and what is on its way.</summary>
    internal static void ContentClear() => cxrs_prog_content_clear();

    /// <summary>Asks for a pair's <paramref name="v"/> program, which a worker then compiles; <paramref name="images"/> are
    /// those its native halves declare. Ready with a device, <paramref name="handle"/> is the program, the caller's to free with
    /// <see cref="ProgFree"/>; with <paramref name="dev"/> 0 none is made. <paramref name="peek"/> queues nothing.</summary>
    internal static ContentPoll ContentAsk(nint dev, ulong pair, ContentVariant v, string images, bool scalarBlocks, bool peek, out ulong handle, out string why)
    {
        byte[] i = Encoding.UTF8.GetBytes(images);
        RustProgPollOut o = default;
        uint at;
        fixed (byte* ip = i)
        {
            var args = new RustProgPollIn { Pair = pair, Images = Lend(ip, i), Variant = (uint)v, Flags = (scalarBlocks ? ProgScalarBlocks : 0) | (peek ? PairPollPeek : 0) };
            at = cxrs_prog_content_poll(dev, &args, &o);
        }
        handle = o.Handle;
        why = TakeP16GlslString(o.Why);
        return (ContentPoll)at;
    }

    /// <summary>The Vulkan text <see cref="ContentAsk"/> has compiled, for the self-checks.</summary>
    internal static VkProgramText ContentText(ulong pair, ContentVariant v, string images, bool scalarBlocks)
    {
        byte[] i = Encoding.UTF8.GetBytes(images);
        RustP16GlslBuf buf = default;
        byte found;
        fixed (byte* ip = i)
        {
            var args = new RustProgPollIn { Pair = pair, Images = Lend(ip, i), Variant = (uint)v, Flags = scalarBlocks ? ProgScalarBlocks : 0 };
            found = cxrs_prog_content_text(&args, &buf);
        }
        return found != 0 ? UnpackProgram(TakeP16GlslBytes(buf)) : new VkProgramText { Error = "no such pair" };
    }

    /// <summary>Whether sky pair <paramref name="names"/>, an empty half the stock one, can be compiled here; said when a half is
    /// not in the resource chain.</summary>
    internal static bool SkyThere(in PairNames names)
    {
        byte[] v = Encoding.UTF8.GetBytes(names.Vs), f = Encoding.UTF8.GetBytes(names.Fs);
        byte there;
        fixed (byte* vp = v) fixed (byte* fp = f)
        {
            var args = new RustProgPairNames { Vs = Lend(vp, v), Fs = Lend(fp, f), Flags = PairFlags(in names) };
            there = cxrs_prog_sky(0, &args, default, 0, null);
        }
        ShdRethrow();
        return there != 0;
    }

    /// <summary>Builds sky pair <paramref name="names"/>, <paramref name="images"/> those its native halves declare, with the
    /// <c>.mtr</c> parameters its uniforms carry; null as <see cref="SkyThere"/>. A refusal is said.</summary>
    internal static (ProgGot Got, ContentStage.Param[] Params)? SkyBuild(nint dev, in PairNames names, string images, bool scalarBlocks)
    {
        byte[] v = Encoding.UTF8.GetBytes(names.Vs), f = Encoding.UTF8.GetBytes(names.Fs), i = Encoding.UTF8.GetBytes(images);
        RustProgSkyOut o = default;
        byte there;
        fixed (byte* vp = v) fixed (byte* fp = f) fixed (byte* ip = i)
        {
            var args = new RustProgPairNames { Vs = Lend(vp, v), Fs = Lend(fp, f), Flags = PairFlags(in names) };
            there = cxrs_prog_sky(dev, &args, Lend(ip, i), scalarBlocks ? ProgScalarBlocks : 0, &o);
        }
        byte[] lanes = TakeP16GlslBytes(o.Params);
        ProgGot got = TakeGot(dev, in o.Got);
        int pos = 0;
        return there == 0 ? null : (got, ReadParams(lanes, ref pos));
    }

    /// <summary>The Vulkan text <see cref="SkyBuild"/> compiles, for the self-checks; null as <see cref="SkyThere"/>.</summary>
    internal static VkProgramText? SkyText(in PairNames names, string images, bool scalarBlocks)
    {
        byte[] v = Encoding.UTF8.GetBytes(names.Vs), f = Encoding.UTF8.GetBytes(names.Fs), i = Encoding.UTF8.GetBytes(images);
        RustP16GlslBuf buf = default;
        byte there;
        fixed (byte* vp = v) fixed (byte* fp = f) fixed (byte* ip = i)
        {
            var args = new RustProgPairNames { Vs = Lend(vp, v), Fs = Lend(fp, f), Flags = PairFlags(in names) };
            there = cxrs_prog_sky_text(&args, Lend(ip, i), scalarBlocks ? ProgScalarBlocks : 0, &buf);
        }
        byte[] packed = TakeP16GlslBytes(buf);
        ShdRethrow();
        return there != 0 ? UnpackProgram(packed) : null;
    }
}
