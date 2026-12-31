using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Graphics.Rhi;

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
/// not compile, and whether it is the last text there is. One of the table's own (<see cref="RustHost.PassPrograms"/>, its
/// slot the program's number) comes with the Vulkan GLSL the two are of.</summary>
internal readonly record struct ProgOffer(byte Pass, uint Slot, string Label, byte[] Vs, byte[] Fs, bool Last, string VsText, string FsText);

/// <summary>The same as it is handed over (<c>Offered</c>, <c>cx_alloy/src/programs/slots.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustProgOffered
{
    public RustShdText Label, A, B, AText, BText;
    public uint Slot;
    public byte Pass, Last;
}

/// <summary>How a load went (<c>ProgOut</c>, <c>cx_ffi/src/alloy/program_slots.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustProgOut
{
    public RustP16GlslBuf Lost, Declared, Layout;
    public uint Pipe;
    public byte External;
}

/// <summary>How a native stage's pass was built (<c>StagePassOut</c>, <c>cx_ffi/src/alloy/program_slots.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustProgStagePassOut
{
    public RustProgOut Made;
    public fixed int Group[3];
}

/// <summary>The dispatches recorded here rather than by a pass in Rust, by their slot in <see cref="RustHost.PassOwned"/>
/// (<c>OWNED</c>, <c>cx_alloy/src/programs/dispatch.rs</c>).</summary>
internal enum ProgOwned : uint
{
    SplashPre, MoverApply, FftInit, FftSpec, FftH, FftV, FftPack, Obstacle, ObsDiffuse, ObsApply, FlowIter, FlowGrad,
    NsAdvect, NsDivergence, NsSor, NsProject, Ripple, GroundWet, Particles, Bob, GrassScatter, Spill, GrassTufts,
}

/// <summary>What a dispatch's text is made at: the workgroup's side, for one that takes it, and whether the device runs wave
/// operations and packs the bloom's levels.</summary>
internal readonly record struct ProgAt(int Side = 0, bool Wave = false, bool Packed = false)
{
    /// <summary>The form a load takes for it (<c>cx_alloy::programs::slots::Form</c>), its program a pipeline of the caller's
    /// when <paramref name="owned"/>.</summary>
    internal uint Form(bool owned) => (uint)(Side | (Wave ? 0x1000 : 0) | (Packed ? 0x2000 : 0)) << 16 | (owned ? 0x3ffu : RustHost.ProgPlain);
}

/// <summary>Where one loose uniform sits in its block: its byte offset and size.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct ProgField
{
    public int Offset, Size;
}

/// <summary>How a load went.</summary>
internal sealed class ProgLoaded
{
    /// <summary>0, the pass's refusal or <see cref="RustHost.ProgNothing"/>.</summary>
    public uint Code;
    /// <summary>The name each lost override is counted under.</summary>
    public string[] Lost = [];
    /// <summary>What a hosted stage's program or a dispatch's declares.</summary>
    public VkProgramText Declares = new();
    /// <summary>A dispatch's loose block: its bytes, 0 for none, and where each loose uniform sits in it.</summary>
    public int BlockBytes;
    public ProgField[] Fields = [];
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
    internal const uint ProgNothing = 0x100;   // not-an-offset: an answer no refusal code reaches

    /// <summary><c>cx_alloy::PASS_OWNED</c>: no pass, the dispatches of <see cref="ProgOwned"/>.</summary>
    internal const byte PassOwned = 71;

    /// <summary><c>cx_alloy::PASS_PROGRAMS</c>: no pass, the table's graphics programs.</summary>
    internal const byte PassPrograms = 72;

    private const uint ProgScalarBlocks = 1, ProgTextLive = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_load_stage_pass(nint dev, RustShdText* texts, uint flags, RustProgStagePassOut* outMade);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_stage_pass_text(RustShdText* texts, uint flags, RustP16GlslBuf* outText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_stage_module(byte pass, uint slot, byte* src, nuint len, RustP16GlslBuf* outModule);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prog_module_refusal(byte* module, nuint moduleLen, byte fragment, byte* host, nuint hostLen, RustP16GlslBuf* outWhy);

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
    private static extern void cxrs_prog_take(delegate* unmanaged[Cdecl]<RustProgOffered*, byte> take);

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
        if (_shdThrown != null) return;
        try { _progCalls.Notice?.Invoke(); }
        catch (Exception e) { _shdThrown = ExceptionDispatchInfo.Capture(e); }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte ProgTakeThunk(RustProgOffered* o)
    {
        const byte Refused = 1;
        if (_progCalls.Taker is not { } take || _shdThrown != null) return Refused;
        try
        {
            return take(new ProgOffer(o->Pass, o->Slot, Encoding.UTF8.GetString(Lent(o->Label)), Lent(o->A).ToArray(), Lent(o->B).ToArray(),
                                      o->Last != 0, Encoding.UTF8.GetString(Lent(o->AText)), Encoding.UTF8.GetString(Lent(o->BText))));
        }
        catch (Exception e)
        {
            _shdThrown = ExceptionDispatchInfo.Capture(e);
            return Refused;
        }
    }

    private static ReadOnlySpan<byte> Lent(RustShdText t) => new(t.Ptr, (int)t.Len);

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
        return TakeLoaded(dev, code, in o);
    }

    private static ProgLoaded TakeLoaded(nint dev, uint code, in RustProgOut o)
    {
        string names = TakeP16GlslString(o.Lost);
        byte[] declared = TakeP16GlslBytes(o.Declared), layout = TakeP16GlslBytes(o.Layout);
        if (_shdThrown != null && o.Pipe != 0) VkNative.cxrs_vk_pipe_destroy(dev, o.Pipe);
        ShdRethrow();
        return new ProgLoaded
        {
            Code = code, Lost = names.Split('\n', StringSplitOptions.RemoveEmptyEntries), Declares = UnpackProgram(declared),
            BlockBytes = LayoutBytes(layout), Fields = LayoutFields(layout), Pipe = o.Pipe, External = o.External != 0,
        };
    }

    private static int LayoutBytes(byte[] layout) => layout.Length > 0 ? MemoryMarshal.Read<int>(layout) : 0;

    private static ProgField[] LayoutFields(byte[] layout)
        => layout.Length > 0 ? MemoryMarshal.Cast<byte, ProgField>(layout.AsSpan(sizeof(int))).ToArray() : [];

    /// <summary>Builds the pass <paramref name="resref"/> a native stage declares as a pipeline of the caller's,
    /// <paramref name="what"/> its name in the log and <paramref name="images"/> the stage's, as <see cref="ProgStageUnits"/>
    /// takes them; <paramref name="group"/> its workgroup's side along each axis. Null, logged, when refused.</summary>
    internal static ProgLoaded? ProgLoadStagePass(nint dev, string resref, string what, string images, bool scalarBlocks, out (int X, int Y, int Z) group)
    {
        byte[] r = Encoding.UTF8.GetBytes(resref), w = Encoding.UTF8.GetBytes(what), i = Encoding.UTF8.GetBytes(images);
        RustProgStagePassOut o = default;
        bool made;
        fixed (byte* rp = r) fixed (byte* wp = w) fixed (byte* ip = i)
        {
            RustShdText* texts = stackalloc RustShdText[3] { Lend(rp, r), Lend(wp, w), Lend(ip, i) };
            made = cxrs_prog_load_stage_pass(dev, texts, scalarBlocks ? ProgScalarBlocks : 0, &o) != 0;
        }
        group = (o.Group[0], o.Group[1], o.Group[2]);
        ProgLoaded p = TakeLoaded(dev, 0, in o.Made);
        return made ? p : null;
    }

    /// <summary>For the checks: the text of such a pass in the shipped wrapper as Vulkan GLSL.</summary>
    internal static VkProgramText ProgStagePassText(string resref, string what, string images, bool scalarBlocks)
    {
        byte[] r = Encoding.UTF8.GetBytes(resref), w = Encoding.UTF8.GetBytes(what), i = Encoding.UTF8.GetBytes(images);
        RustP16GlslBuf buf = default;
        fixed (byte* rp = r) fixed (byte* wp = w) fixed (byte* ip = i)
        {
            RustShdText* texts = stackalloc RustShdText[3] { Lend(rp, r), Lend(wp, w), Lend(ip, i) };
            cxrs_prog_stage_pass_text(texts, scalarBlocks ? ProgScalarBlocks : 0, &buf);
        }
        byte[] packed = TakeP16GlslBytes(buf);
        ShdRethrow();
        return UnpackProgram(packed);
    }

    /// <summary>For the checks: Vulkan GLSL <paramref name="src"/> as compute slot <paramref name="slot"/> of
    /// <paramref name="pass"/> would build it, by an author's module for the slot's file when there is one
    /// (<paramref name="authored"/>) or the compiler. Null when neither made one.</summary>
    internal static byte[]? ProgStageModule(byte pass, uint slot, string src, out bool authored)
    {
        byte[] s = Encoding.UTF8.GetBytes(src);
        RustP16GlslBuf buf = default;
        byte made;
        fixed (byte* p = s) made = cxrs_prog_stage_module(pass, slot, p, (nuint)s.Length, &buf);
        byte[] module = TakeP16GlslBytes(buf);
        ShdRethrow();
        authored = made == 2;
        return made != 0 ? module : null;
    }

    /// <summary>For the checks: why <paramref name="module"/> cannot stand in for the compute stage <paramref name="host"/>, or
    /// for a <paramref name="fragment"/> stage that declares the same; null when it can.</summary>
    internal static string? ProgModuleRefusal(byte[] module, bool fragment, string host)
    {
        byte[] h = Encoding.UTF8.GetBytes(host);
        RustP16GlslBuf buf = default;
        byte refused;
        fixed (byte* m = module) fixed (byte* p = h)
            refused = cxrs_prog_module_refusal(m, (nuint)module.Length, fragment ? (byte)1 : (byte)0, p, (nuint)h.Length, &buf);
        string why = TakeP16GlslString(buf);
        return refused != 0 ? why : null;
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
    internal static VkProgramText ProgSlotText(byte pass, uint slot, uint form, ProgHosted? hosted, bool live, bool scalarBlocks)
    {
        RustP16GlslBuf buf = default;
        byte[] fs = Encoding.UTF8.GetBytes(hosted?.Fs ?? ""), images = Encoding.UTF8.GetBytes(hosted?.Images ?? "");
        byte known;
        fixed (byte* f = fs) fixed (byte* i = images)
        {
            var h = new RustProgHostedIn { Fs = Lend(f, fs), Images = Lend(i, images), Native = hosted?.Images != null ? (byte)1 : (byte)0 };
            known = cxrs_prog_slot_text(pass, slot, form, hosted != null ? &h : null, (scalarBlocks ? ProgScalarBlocks : 0) | (live ? ProgTextLive : 0), &buf);
        }
        byte[] packed = TakeP16GlslBytes(buf);
        ShdRethrow();
        return known != 0 ? UnpackProgram(packed) : new VkProgramText { Error = $"pass {pass} has no slot {slot}" };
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

    /// <summary>For the checks: interface pair <paramref name="vs"/>/<paramref name="fs"/> as <see cref="ProgWeightedForm"/> loads it, as Vulkan
    /// GLSL; null for a fragment stage that has no such form.</summary>
    internal static VkProgramText? ProgWeighted(string vs, string fs, bool front, bool scalarBlocks)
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
