using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>The program table in Rust (<c>cx_core::alloy::shader::program</c>): what each program is made of, its text as
/// Vulkan GLSL, the binding tables and the text edits. <see cref="ProgText"/> is the game thread's unless it asks for the
/// shipped text; the rest runs on any.</summary>
public static unsafe partial class RustHost
{
    /// <summary>The one form a program is built in: every attachment its fragment stage writes (<c>Variant::PLAIN</c>).</summary>
    internal const uint ProgPlain = 0xff;   // not-an-offset: a form number

    private const uint ProgTextEmbedded = 1, ProgTextQuiet = 2, ProgTextFellBack = 2;

    /// <summary>The tables <see cref="ProgUnits"/> answers for.</summary>
    internal const uint ProgUnitsWorld = 0, ProgUnitsGrass = 1, ProgUnitsSky = 2, ProgUnitsPost = 4;

    /// <summary>What <see cref="ProgEdit"/> does to a fragment stage.</summary>
    internal const uint ProgEditBindless = 0, ProgEditDeferred = 1, ProgEditNoSunSoft = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_prog_text(uint id, uint variant, uint flags, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_translate(uint id, uint variant, byte scalarBlocks, RustShdText* texts, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_prog_units(uint table, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_edit(uint edit, RustShdText* texts, RustP16GlslBuf* outText);

    /// <summary>Program <paramref name="id"/>'s stages as GL would compile them, a mesh program's in its task and mesh
    /// fields; the error says why there are none. <paramref name="fellBack"/>: an override broke the program's own contract
    /// and the shipped stages stand in.</summary>
    internal static RustP16GlslProgram ProgText(uint id, bool embedded, bool quiet, out bool fellBack)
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
    internal static RustP16GlslProgram ProgTranslate(uint id, string task, string vs, string fs, bool scalarBlocks)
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

    /// <summary><paramref name="fs"/> after edit <paramref name="edit"/> (<c>ProgEdit*</c>); <paramref name="vs"/> is the half
    /// the bindless one reads.</summary>
    internal static string ProgEdit(uint edit, string vs, string fs)
    {
        byte[] v = Encoding.UTF8.GetBytes(vs), f = Encoding.UTF8.GetBytes(fs);
        RustP16GlslBuf buf = default;
        bool edited;
        fixed (byte* vp = v) fixed (byte* fp = f)
        {
            RustShdText* texts = stackalloc RustShdText[2] { Lend(vp, v), Lend(fp, f) };
            edited = cxrs_prog_edit(edit, texts, &buf) != 0;
        }
        string text = TakeP16GlslString(buf);
        return edited ? text : fs;
    }

    private static RustShdText Lend(byte* p, byte[] b) => new() { Ptr = p, Len = (nuint)b.Length };
}
