using System;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy;

namespace CX.Framework;

/// <summary>What a native stage runs, made off the game's thread as one set (<c>cx_alloy::programs::stage_set</c>): its passes,
/// or the program of its sky, is asked for, polled until all of it is made and then taken. The game's thread, every call.</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_prog_set_passes(RustShdText passes, RustShdText images, uint flags, uint cpus);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_prog_set_sky(RustProgPairNames* args, RustShdText images, uint flags, uint cpus);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_prog_set_poll(nint dev, ulong set, byte all);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_set_take_pass(ulong set, uint at, RustProgStagePassOut* outMade);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_set_take_sky(ulong set, RustProgSkyOut* outSky);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_prog_set_drop(nint dev, ulong set);

    /// <summary>Asks for <paramref name="passes"/>, a line each: the pass's file, a space and its name in the log.
    /// <paramref name="images"/> are those the stage declares, as <see cref="ProgStageUnits"/> takes them. The set, the caller's to
    /// drop (<see cref="ProgSetDrop"/>); nothing is read before the first <see cref="ProgSetPoll"/>.</summary>
    internal static ulong ProgSetPasses(string passes, string images, bool scalarBlocks)
    {
        byte[] p = Encoding.UTF8.GetBytes(passes), i = Encoding.UTF8.GetBytes(images);
        fixed (byte* pp = p) fixed (byte* ip = i)
            return cxrs_prog_set_passes(Lend(pp, p), Lend(ip, i), scalarBlocks ? ProgScalarBlocks : 0, (uint)Environment.ProcessorCount);
    }

    /// <summary>Asks for the program of sky pair <paramref name="names"/>, as <see cref="ProgSetPasses"/> does for a stage's
    /// passes.</summary>
    internal static ulong ProgSetSky(in PairNames names, string images, bool scalarBlocks)
    {
        byte[] v = Encoding.UTF8.GetBytes(names.Vs), f = Encoding.UTF8.GetBytes(names.Fs), i = Encoding.UTF8.GetBytes(images);
        fixed (byte* vp = v) fixed (byte* fp = f) fixed (byte* ip = i)
        {
            var args = new RustProgPairNames { Vs = Lend(vp, v), Fs = Lend(fp, f), Flags = PairFlags(in names) };
            return cxrs_prog_set_sky(&args, Lend(ip, i), scalarBlocks ? ProgScalarBlocks : 0, (uint)Environment.ProcessorCount);
        }
    }

    /// <summary>Takes <paramref name="set"/> as far on as it goes now, reading one text or, <paramref name="all"/>, every one.
    /// <see cref="ContentPoll.Unasked"/> is a set that went with its device; a refusal has been said.</summary>
    internal static ContentPoll ProgSetPoll(nint dev, ulong set, bool all)
    {
        uint at = cxrs_prog_set_poll(dev, set, all ? (byte)1 : (byte)0);
        ShdRethrow();
        return (ContentPoll)at;
    }

    /// <summary>Pass <paramref name="at"/> of a set that is ready, as <see cref="ProgLoadStagePass"/> builds one; null for one that
    /// is not in it.</summary>
    internal static ProgLoaded? ProgSetTakePass(nint dev, ulong set, int at, out (int X, int Y, int Z) group)
    {
        RustProgStagePassOut o = default;
        bool taken = cxrs_prog_set_take_pass(set, (uint)at, &o) != 0;
        group = (o.Group[0], o.Group[1], o.Group[2]);
        ProgLoaded p = TakeLoaded(dev, 0, in o.Made);
        return taken ? p : null;
    }

    /// <summary>The program of a sky's set that is ready, as <see cref="SkyBuild"/> builds it; null when it is not in it.</summary>
    internal static (ProgGot Got, ContentStage.Param[] Params)? ProgSetTakeSky(nint dev, ulong set)
    {
        RustProgSkyOut o = default;
        bool taken = cxrs_prog_set_take_sky(set, &o) != 0;
        byte[] lanes = TakeP16GlslBytes(o.Params);
        ProgGot got = TakeGot(dev, in o.Got);
        int pos = 0;
        return taken ? (got, ReadParams(lanes, ref pos)) : null;
    }

    /// <summary>Drops a set with what was made of it and not taken.</summary>
    internal static void ProgSetDrop(nint dev, ulong set) => cxrs_prog_set_drop(dev, set);
}
