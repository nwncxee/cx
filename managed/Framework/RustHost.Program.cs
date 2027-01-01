using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy;
using CX.Graphics.Rhi;

namespace CX.Framework;

/// <summary>The programs the world passes draw through, numbered as Rust's table is
/// (<c>cx_core::alloy::shader::program</c>). Those past <see cref="SkyDome"/> are optional, each built at its own pass's
/// first frame, and a refusal stands that pass down rather than failing the frame.</summary>
internal enum ProgId
{
    Fullbright, Lit, LitDeferred, LitBlended, LitOitFoliage, Depth, DepthKey, DepthFeat, FullbrightGlow, LitGlow, SkyDome, LitDeferredNoSun, LitDeferredNoSoft, Decal, Water, WaterFluid, FluidObs, SpillFloor, GroundColour, HighlightMask, GlowOcclude, Motion, Grass,
    GrassBlade, GrassBladeFar, GrassDepth, GrassBladeDepth, GrassMotion, GrassBladeMotion, Glass,
}

/// <summary>The effects' programs, numbered on from <see cref="ProgId"/>. <see cref="ContentLit"/> is no program: the lit
/// pair ahead of its splice, which a content pair is made from.</summary>
internal enum ProgEffect
{
    Halos = ProgId.Glass + 1, HighlightGlow, Beams, Particles, ParticleMotion, ParticleEffect, Rain, Snow, RainMesh, SnowMesh, Splashes, RainMotion,
    StormSky, StormBolts, AirParticles, AirRibbons, AirDustUp, FluidSplash, FluidUnderwater, SpillMotion, ContentLit,
    CasterDepth, CasterMasked, LightmapBake, IdView, SnowSheet, SnowSheetDepth,
}

/// <summary>How a request for a program went (<c>ProgGot</c>, <c>cx_ffi/src/alloy/program.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustProgGot
{
    public ulong Handle;
    public RustP16GlslBuf Lost;
    public uint Says;
}

/// <summary>What a program declares (<c>ProgDeclaresOut</c>, <c>cx_ffi/src/alloy/program.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustProgDeclaresOut
{
    public RustP16GlslBuf Label, Declared;
    public fixed uint Shaders[5];
    public uint Writes;
    public int BlockBytes;
}

/// <summary>How a request for a program went: its handle in Rust, 0 when refused (said there); whether there is a program at
/// all, which the self-checks' seam takes with no device to hold it; whether it is of the shipped stages; the name each lost
/// override is counted under.</summary>
internal readonly record struct ProgGot(ulong Handle, bool Made, bool Embedded, string[] Lost);

/// <summary>What a program in Rust declares: its modules (vertex, fragment, task, mesh, geometry; 0 for none), its images and
/// blocks, its loose block's size, and the optional attachments it writes
/// (<c>RustHost.ProgWrites*</c>).</summary>
internal sealed class ProgView
{
    public string Label = "";
    public VkProgramText Declares = new();
    public int BlockBytes;
    /// <summary>The block as Rust fills it, for a program a check holds instead of a device; else 0, and the table's
    /// (<c>cxrs_alloy_loose_of</c>).</summary>
    public ulong Loose;
    public readonly uint[] Shaders = new uint[5];
    public uint Writes;
}

/// <summary>The program table in Rust (<c>cx_core::alloy::shader::program</c>): what each program is made of, its text as
/// Vulkan GLSL, and the binding tables. <see cref="ProgText"/> is the game thread's unless it asks for the
/// shipped text; the rest runs on any.</summary>
public static unsafe partial class RustHost
{
    /// <summary>The one form a program is built in: every attachment its fragment stage writes (<c>Variant::PLAIN</c>).</summary>
    internal const uint ProgPlain = 0xff;   // not-an-offset: a form number

    private const uint ProgTextEmbedded = 1, ProgTextQuiet = 2, ProgTextFellBack = 2;

    /// <summary>The tables <see cref="ProgUnits"/> answers for.</summary>
    internal const uint ProgUnitsWorld = 0, ProgUnitsGrass = 1, ProgUnitsSky = 2, ProgUnitsPost = 4;

    /// <summary>How <see cref="ProgGet"/> asks: the shipped stages alone; no going back to them when an override does not
    /// build. How <see cref="ProgBuild"/> translates: GL's window depth kept; the wash's pull; the fragment stage exact.</summary>
    internal const uint ProgGetEmbedded = 2, ProgGetNoFallback = 4, ProgGetGlDepth = 8, ProgGetPull = 16, ProgGetExact = 32;   // not-an-offset: flags

    private const uint ProgGotMade = 1, ProgGotEmbedded = 2;

    /// <summary><see cref="ProgView.Writes"/>: the reflection record, the reactive mask, the deferred foliage's layers.</summary>
    internal const uint ProgWritesReflection = 1, ProgWritesReactive = 2, ProgWritesFoliage = 4;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_prog_get(nint dev, uint id, uint variant, uint flags, ulong held, RustProgGot* outGot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_prog_next(nint dev, ulong handle, uint flags, RustProgGot* outGot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_prog_build(nint dev, RustShdText* texts, byte* units, nuint unitsLen, uint flags, RustProgGot* outGot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_free(nint dev, ulong handle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_prog_cut(nint dev, ulong handle, uint on, uint flags, RustProgPollOut* outPoll);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_declares(nint dev, ulong handle, RustProgDeclaresOut* outDeclares);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_prog_text(uint id, uint variant, uint flags, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_translate(uint id, uint variant, byte scalarBlocks, RustShdText* texts, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_prog_units(uint table, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_prog_warm(nint dev, uint cpus, uint flags);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_warming();

    private const uint ProgWarmEarly = 2, ProgWarmBloomPacked = 4, ProgWarmWorldOnly = 8;

    /// <summary>Has every program of <paramref name="dev"/> compiled ahead of its first draw: <paramref name="early"/>, the shipped
    /// texts on a thread, once a device; else all as the resource chain has them, by the time this returns.
    /// <paramref name="bloomPacked"/>: the bloom's levels are packed. The device's thread, and the only one whose shader text
    /// reads the chain from the first call on.</summary>
    internal static void ProgWarm(nint dev, bool early, bool bloomPacked, bool scalarBlocks)
    {
        uint flags = (scalarBlocks ? ProgScalarBlocks : 0) | (early ? ProgWarmEarly : 0) | (bloomPacked ? ProgWarmBloomPacked : 0);
        cxrs_prog_warm(dev, (uint)Environment.ProcessorCount, flags);
        ShdRethrow();
    }

    /// <summary>Has a thread compile the world's programs as the resource chain has them now, for their loads to find once
    /// <see cref="ProgWarming"/> is over.</summary>
    internal static void ProgWarmWorld(nint dev, bool scalarBlocks)
    {
        cxrs_prog_warm(dev, (uint)Environment.ProcessorCount, ProgWarmWorldOnly | (scalarBlocks ? ProgScalarBlocks : 0));
        ShdRethrow();
    }

    /// <summary>The thread is still at what <see cref="ProgWarmWorld"/> asked for.</summary>
    internal static bool ProgWarming => cxrs_prog_warming() != 0;

    /// <summary>Builds program <paramref name="id"/> on <paramref name="dev"/> as <paramref name="flags"/> ask
    /// (<c>ProgGet*</c>). <paramref name="held"/>, a program this one may stand in for, is answered itself while its text is still
    /// the one asked for, and else stays the caller's. The game's thread, as every call here that takes a device.</summary>
    internal static ProgGot ProgGet(nint dev, uint id, uint flags, ulong held, bool scalarBlocks)
    {
        RustProgGot g = default;
        cxrs_prog_get(dev, id, ProgPlain, flags | (scalarBlocks ? ProgScalarBlocks : 0), held, &g);
        return TakeGot(dev, in g, held);
    }

    /// <summary>The program after <paramref name="handle"/>, one whose pipeline the device refused and which this frees.</summary>
    internal static ProgGot ProgNext(nint dev, ulong handle, bool scalarBlocks)
    {
        RustProgGot g = default;
        cxrs_prog_next(dev, handle, scalarBlocks ? ProgScalarBlocks : 0, &g);
        return TakeGot(dev, in g);
    }

    /// <summary>Builds a pair whose text the caller has, translated as <paramref name="flags"/> say.</summary>
    internal static ProgGot ProgBuild(nint dev, string label, string vs, string fs, IReadOnlyDictionary<string, uint> units, uint flags, bool scalarBlocks)
    {
        byte[] l = Encoding.UTF8.GetBytes(label), v = Encoding.UTF8.GetBytes(vs), f = Encoding.UTF8.GetBytes(fs), u = PackUnits(units);
        RustProgGot g = default;
        fixed (byte* lp = l) fixed (byte* vp = v) fixed (byte* fp = f) fixed (byte* up = u)
        {
            RustShdText* texts = stackalloc RustShdText[3] { Lend(lp, l), Lend(vp, v), Lend(fp, f) };
            cxrs_prog_build(dev, texts, up, (nuint)u.Length, flags | (scalarBlocks ? ProgScalarBlocks : 0), &g);
        }
        return TakeGot(dev, in g);
    }

    /// <summary><paramref name="held"/> is the caller's own program, which an answer may name.</summary>
    private static ProgGot TakeGot(nint dev, in RustProgGot g, ulong held = 0)
    {
        string lost = TakeP16GlslString(g.Lost);
        if (_shdThrown != null && g.Handle != 0 && g.Handle != held) cxrs_prog_free(dev, g.Handle);
        ShdRethrow();
        return new ProgGot(g.Handle, (g.Says & ProgGotMade) != 0, (g.Says & ProgGotEmbedded) != 0, lost.Split('\n', StringSplitOptions.RemoveEmptyEntries));
    }

    /// <summary>How far program <paramref name="whole"/> cut for frames of surfaces <paramref name="on"/> is: a worker compiles it from the
    /// first ask on. Ready, <paramref name="handle"/> is it, given once and the caller's to free with <see cref="ProgFree"/>;
    /// unasked, there is no such cut.</summary>
    internal static ContentPoll ProgCut(nint dev, ulong whole, Surfaces on, bool scalarBlocks, out ulong handle, out string why)
    {
        RustProgPollOut o = default;
        uint at = cxrs_prog_cut(dev, whole, (uint)on, scalarBlocks ? ProgScalarBlocks : 0, &o);
        handle = o.Handle;
        why = TakeP16GlslString(o.Why);
        return (ContentPoll)at;
    }

    /// <summary>Frees a program and its modules; the pipelines made of them are their makers'.</summary>
    internal static void ProgFree(nint dev, ulong handle) => cxrs_prog_free(dev, handle);

    /// <summary>What a program declares; null for one that is not held on <paramref name="dev"/>.</summary>
    internal static ProgView? ProgDeclares(nint dev, ulong handle)
    {
        RustProgDeclaresOut o = default;
        if (cxrs_prog_declares(dev, handle, &o) == 0) return null;
        var v = new ProgView
        {
            Label = TakeP16GlslString(o.Label), Declares = UnpackProgram(TakeP16GlslBytes(o.Declared)), Writes = o.Writes,
            BlockBytes = o.BlockBytes,
        };
        for (int i = 0; i < v.Shaders.Length; i++) v.Shaders[i] = o.Shaders[i];
        return v;
    }

    /// <summary>Program <paramref name="id"/>'s stages as GL would compile them, a mesh program's in its task and mesh
    /// fields; the error says why there are none. <paramref name="fellBack"/>: an override broke the program's own contract
    /// and the shipped stages stand in.</summary>
    internal static VkProgramText ProgText(uint id, bool embedded, bool quiet, out bool fellBack)
    {
        RustP16GlslBuf buf = default;
        uint says = cxrs_prog_text(id, ProgPlain, (embedded ? ProgTextEmbedded : 0) | (quiet ? ProgTextQuiet : 0), &buf);
        byte[] packed = TakeP16GlslBytes(buf);
        ShdRethrow();
        fellBack = (says & ProgTextFellBack) != 0;
        return UnpackProgram(packed);
    }

    /// <summary>The stages <see cref="ProgText"/> gave for program <paramref name="id"/> as Vulkan GLSL; <paramref name="vs"/>
    /// is the mesh stage of one with a <paramref name="task"/> stage.</summary>
    internal static VkProgramText ProgTranslate(uint id, string task, string vs, string fs, bool scalarBlocks)
    {
        byte[] t = Encoding.UTF8.GetBytes(task), v = Encoding.UTF8.GetBytes(vs), f = Encoding.UTF8.GetBytes(fs);
        RustP16GlslBuf buf = default;
        fixed (byte* tp = t) fixed (byte* vp = v) fixed (byte* fp = f)
        {
            RustShdText* texts = stackalloc RustShdText[3] { Lend(tp, t), Lend(vp, v), Lend(fp, f) };
            cxrs_prog_translate(id, ProgPlain, scalarBlocks ? (byte)1 : (byte)0, texts, &buf);
        }
        return UnpackProgram(TakeP16GlslBytes(buf));
    }

    /// <summary>Binding table <paramref name="table"/> (<c>ProgUnits*</c>): the binding of every sampler a stage declares
    /// without one.</summary>
    internal static Dictionary<string, uint> ProgUnits(uint table)
    {
        RustP16GlslBuf buf = default;
        cxrs_prog_units(table, &buf);
        return ReadUnits(TakeP16GlslBytes(buf));
    }

    /// <summary>A binding table as Rust packs one, the reverse of <see cref="PackUnits"/>.</summary>
    private static Dictionary<string, uint> ReadUnits(byte[] packed)
    {
        int pos = 0, count = (int)ReadPackU32(packed, ref pos);
        var units = new Dictionary<string, uint>(count, StringComparer.Ordinal);
        for (int i = 0; i < count; i++)
        {
            string name = ReadPackStr(packed, ref pos);
            units[name] = ReadPackU32(packed, ref pos);
        }
        return units;
    }

    private static RustShdText Lend(byte* p, byte[] b) => new() { Ptr = p, Len = (nuint)b.Length };
}