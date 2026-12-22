using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>The hosted stage as it is handed over (<c>HostedIn</c>, <c>cx_ffi/src/alloy/program_slots.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustProgHostedIn
{
    public RustShdText Fs, Images;
    public byte Native;
}

/// <summary>The post stack's hosted stage: its fragment text and, when it is built from a native stage, that stage's images
/// as <see cref="RustHost.ProgStageUnits"/> takes them; null without one.</summary>
internal sealed record ProgHosted(string Fs, string? Images = null);

/// <summary>One program on its way to a pass: the slot (the GUI pass's program id), the modules, empty for a text that did
/// not compile, and whether it is the last text there is.</summary>
internal readonly record struct ProgOffer(byte Pass, uint Slot, string Label, byte[] Vs, byte[] Fs, bool Last);

/// <summary>How a load went (<c>ProgOut</c>, <c>cx_ffi/src/alloy/program_slots.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustProgOut
{
    public RustP16GlslBuf Lost, Declared, Layout;
    public uint Pipe;
    public byte External;
}

/// <summary>What a dispatch's text is made at: the workgroup's side, for one that takes it, and whether the device runs wave
/// operations and packs the bloom's levels.</summary>
internal readonly record struct ProgAt(int Side = 0, bool Wave = false, bool Packed = false)
{
    /// <summary>The form a load takes for it (<c>cx_alloy::programs::slots::Form</c>), its program a pipeline of the caller's
    /// when <paramref name="owned"/>.</summary>
    internal uint Form(bool owned) => (uint)(Side | (Wave ? 0x1000 : 0) | (Packed ? 0x2000 : 0)) << 16 | (owned ? 0x3ffu : RustHost.ProgPlain);
}

/// <summary>How a load went.</summary>
internal sealed class ProgLoaded
{
    /// <summary>0, the pass's refusal or <see cref="RustHost.ProgNothing"/>.</summary>
    public uint Code;
    /// <summary>The name each lost override is counted under.</summary>
    public string[] Lost = [];
    /// <summary>What a hosted stage's program or a dispatch's declares.</summary>
    public RustP16GlslProgram Declares = new();
    /// <summary>A dispatch's loose block: its bytes, then each loose uniform's offset and size; empty for none.</summary>
    public int[] Layout = [];
    /// <summary>The pipeline, under a form that hands it over.</summary>
    public uint Pipe;
    /// <summary>The dispatch is an override's or an author's module.</summary>
    public bool External;
}

/// <summary>The passes' program slots in Rust (<c>cx_alloy::programs::slots</c>). A load, and the callbacks it makes, is the
/// game thread's; the rest runs on any.</summary>
public static unsafe partial class RustHost
{
    /// <summary>A load's answer for a slot with no text for this module (<c>slots::NOTHING</c>).</summary>
    internal const uint ProgNothing = 0x100;

    private const uint ProgScalarBlocks = 1, ProgTextLive = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_prog_load(nint dev, byte pass, uint slot, uint variant, RustProgHostedIn* hosted, uint flags, RustProgOut* outLoaded);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_prog_load_interface(nint dev, uint id, RustShdText* texts, byte* units, nuint unitsLen, uint flags);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_slot_text(byte pass, uint slot, uint variant, RustProgHostedIn* hosted, uint flags, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_stage_units(RustShdText* texts, byte* units, nuint unitsLen, uint storage, RustP16GlslBuf* outUnits);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_shared_unit(byte* src, nuint len, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_weighted(RustShdText* texts, byte front, uint flags, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_prog_set_notice(delegate* unmanaged[Cdecl]<void> notice);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_prog_take(delegate* unmanaged[Cdecl]<byte, uint, byte*, nuint, byte*, nuint, byte*, nuint, byte, byte> take);

    /// <summary>What a load calls back.</summary>
    private sealed class ProgCallbacks
    {
        public Action? Notice;
        public Func<ProgOffer, byte>? Taker;
    }

    private static readonly ProgCallbacks _progCalls = new();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void ProgNoticeThunk()
    {
        if (_shdSource.Thrown != null) return;
        try { _progCalls.Notice?.Invoke(); }
        catch (Exception e) { _shdSource.Thrown = ExceptionDispatchInfo.Capture(e); }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte ProgTakeThunk(byte pass, uint slot, byte* label, nuint labelLen, byte* vs, nuint vsLen, byte* fs, nuint fsLen, byte last)
    {
        const byte Refused = 1;
        if (_progCalls.Taker is not { } take || _shdSource.Thrown != null) return Refused;
        try
        {
            return take(new ProgOffer(pass, slot, Encoding.UTF8.GetString(label, (int)labelLen),
                                      new ReadOnlySpan<byte>(vs, (int)vsLen).ToArray(), new ReadOnlySpan<byte>(fs, (int)fsLen).ToArray(), last != 0));
        }
        catch (Exception e)
        {
            _shdSource.Thrown = ExceptionDispatchInfo.Capture(e);
            return Refused;
        }
    }

    /// <summary>Registers what a load calls ahead of a compile that holds the game's thread up.</summary>
    internal static void ProgSetNotice(Action notice)
    {
        _progCalls.Notice = notice;
        cxrs_prog_set_notice(&ProgNoticeThunk);
    }

    /// <summary>Self-check seam: takes each program in place of its pass, and answers its code; null in the client.</summary>
    internal static Func<ProgOffer, byte>? ProgTaker
    {
        get => _progCalls.Taker;
        set
        {
            _progCalls.Taker = value;
            cxrs_prog_take(value == null ? null : &ProgTakeThunk);
        }
    }

    /// <summary>The form a <see cref="ProgLoad"/> takes for interface program <paramref name="of"/> as a model
    /// view's front-distance (<paramref name="front"/>) or accumulation pass.</summary>
    internal static uint ProgWeightedForm(uint of, bool front) => of << 16 | (front ? 0x1ffu : 0x2ffu);

    /// <summary>Loads slot <paramref name="slot"/> of pass <paramref name="pass"/> in form <paramref name="form"/>.</summary>
    internal static ProgLoaded ProgLoad(nint dev, byte pass, uint slot, uint form, ProgHosted? hosted, bool scalarBlocks)
    {
        RustProgOut o = default;
        byte[] fs = Encoding.UTF8.GetBytes(hosted?.Fs ?? ""), images = Encoding.UTF8.GetBytes(hosted?.Images ?? "");
        uint code;
        fixed (byte* f = fs) fixed (byte* i = images)
        {
            var h = new RustProgHostedIn { Fs = Lend(f, fs), Images = Lend(i, images), Native = hosted?.Images != null ? (byte)1 : (byte)0 };
            code = cxrs_prog_load(dev, pass, slot, form, hosted != null ? &h : null, scalarBlocks ? ProgScalarBlocks : 0, &o);
        }
        string names = TakeP16GlslString(o.Lost);
        byte[] declared = TakeP16GlslBytes(o.Declared), layout = TakeP16GlslBytes(o.Layout);
        ShdRethrow();
        return new ProgLoaded
        {
            Code = code, Lost = names.Split('\n', StringSplitOptions.RemoveEmptyEntries), Declares = UnpackProgram(declared),
            Layout = MemoryMarshal.Cast<byte, int>(layout).ToArray(), Pipe = o.Pipe, External = o.External != 0,
        };
    }

    /// <summary>Loads interface program <paramref name="id"/> from the two stages given: 0 or the refusal.</summary>
    internal static uint ProgLoadInterface(nint dev, uint id, string label, string vs, string fs, IReadOnlyDictionary<string, uint> units, bool scalarBlocks)
    {
        byte[] l = Encoding.UTF8.GetBytes(label), v = Encoding.UTF8.GetBytes(vs), f = Encoding.UTF8.GetBytes(fs), u = PackUnits(units);
        uint code;
        fixed (byte* lp = l) fixed (byte* vp = v) fixed (byte* fp = f) fixed (byte* up = u)
        {
            RustShdText* texts = stackalloc RustShdText[3] { Lend(lp, l), Lend(vp, v), Lend(fp, f) };
            code = cxrs_prog_load_interface(dev, id, texts, up, (nuint)u.Length, scalarBlocks ? ProgScalarBlocks : 0);
        }
        ShdRethrow();
        return code;
    }

    /// <summary>The shipped program of a slot in form <paramref name="form"/> as Vulkan GLSL, over <paramref name="hosted"/>'s
    /// fragment text when given; for a dispatch under <paramref name="live"/> what a load would build first.</summary>
    internal static RustP16GlslProgram ProgSlotText(byte pass, uint slot, uint form, ProgHosted? hosted, bool live, bool scalarBlocks)
    {
        RustP16GlslBuf buf = default;
        byte[] fs = Encoding.UTF8.GetBytes(hosted?.Fs ?? ""), images = Encoding.UTF8.GetBytes(hosted?.Images ?? "");
        bool known;
        fixed (byte* f = fs) fixed (byte* i = images)
        {
            var h = new RustProgHostedIn { Fs = Lend(f, fs), Images = Lend(i, images), Native = hosted?.Images != null ? (byte)1 : (byte)0 };
            known = cxrs_prog_slot_text(pass, slot, form, hosted != null ? &h : null, (scalarBlocks ? ProgScalarBlocks : 0) | (live ? ProgTextLive : 0), &buf) != 0;
        }
        byte[] packed = TakeP16GlslBytes(buf);
        ShdRethrow();
        return known ? UnpackProgram(packed) : new RustP16GlslProgram { Error = $"pass {pass} has no slot {slot}" };
    }

    /// <summary><paramref name="units"/> with a binding for every one of <paramref name="images"/> that <paramref name="text"/>
    /// declares, storage images below <paramref name="storage"/>; null with <paramref name="why"/>. An image is a line: a digit
    /// (1 it keeps last frame's half, 2 it is a volume), then its name.</summary>
    internal static Dictionary<string, uint>? ProgStageUnits(IReadOnlyDictionary<string, uint> units, string text, string images, uint storage, out string why)
    {
        byte[] t = Encoding.UTF8.GetBytes(text), i = Encoding.UTF8.GetBytes(images), u = PackUnits(units);
        RustP16GlslBuf buf = default;
        bool ok;
        fixed (byte* tp = t) fixed (byte* ip = i) fixed (byte* up = u)
        {
            RustShdText* texts = stackalloc RustShdText[2] { Lend(tp, t), Lend(ip, i) };
            ok = cxrs_prog_stage_units(texts, up, (nuint)u.Length, storage, &buf) != 0;
        }
        byte[] got = TakeP16GlslBytes(buf);
        why = ok ? "" : Encoding.UTF8.GetString(got);
        return ok ? ReadUnits(got) : null;
    }

    /// <summary>Two samplers of full-screen stage <paramref name="fs"/> on one unit, as "uA and uB on unit n"; null when each
    /// has its own.</summary>
    internal static string? ProgSharedUnit(string fs)
    {
        byte[] f = Encoding.UTF8.GetBytes(fs);
        RustP16GlslBuf buf = default;
        bool shared;
        fixed (byte* p = f) shared = cxrs_prog_shared_unit(p, (nuint)f.Length, &buf) != 0;
        string said = TakeP16GlslString(buf);
        return shared ? said : null;
    }

    /// <summary>Interface pair <paramref name="vs"/>/<paramref name="fs"/> as <see cref="ProgWeightedForm"/> loads it, as Vulkan
    /// GLSL; null for a fragment stage that has no such form.</summary>
    internal static RustP16GlslProgram? ProgWeighted(string vs, string fs, bool front, bool scalarBlocks)
    {
        byte[] v = Encoding.UTF8.GetBytes(vs), f = Encoding.UTF8.GetBytes(fs);
        RustP16GlslBuf buf = default;
        bool made;
        fixed (byte* vp = v) fixed (byte* fp = f)
        {
            RustShdText* texts = stackalloc RustShdText[2] { Lend(vp, v), Lend(fp, f) };
            made = cxrs_prog_weighted(texts, front ? (byte)1 : (byte)0, scalarBlocks ? ProgScalarBlocks : 0, &buf) != 0;
        }
        byte[] packed = TakeP16GlslBytes(buf);
        ShdRethrow();
        return made ? UnpackProgram(packed) : null;
    }
}
