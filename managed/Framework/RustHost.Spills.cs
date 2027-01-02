using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>A piece of floor to capture from above (Rust <c>SheetAsk</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxSpillAsk
{
    public uint Id;
    public float X, Y, Top;
    /// <summary>For a wall what <see cref="X"/> (to the right along it), <see cref="Y"/> (up) and <see cref="Top"/> (out of it)
    /// count from, and the way out; for the ground both are 0.</summary>
    public Vector3 Origin;
    public Vector2 Over;
}

/// <summary>A page of film's place in the world (Rust <c>PageHead</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxSpillHead
{
    public uint Slot, Lies;
    public float X, Y, Low, High;
    /// <summary>As <see cref="CxSpillAsk.Origin"/> and <see cref="CxSpillAsk.Over"/>.</summary>
    public Vector3 Origin;
    public Vector2 Over;
}

/// <summary>A parcel of fluid in the air (Rust <c>DropShown</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxSpillDrop
{
    public Vector3 At;
    public float Radius;
    public Vector3 Speed;
    public uint Row;
    /// <summary>The string it is drawn out to behind itself, m, and since when it flies, s.</summary>
    public float Long, Age;
}

/// <summary>Where the effect of a hit came up (Rust <c>Struck</c>): its place, the way it faces, the middle of the creature,
/// and the place of the part that carries it.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxSpillStruck
{
    public Vector3 At;
    public Vector2 Faces, Mid;
    public Vector3 From;
    public uint Body;
    public int Part;
}

/// <summary>What a foot is: a pad or a hoof, or a sole.</summary>
public enum SpillFoot : uint { Pad, Right, Left }

/// <summary>A foot coming down (Rust <c>Step</c>): <see cref="Long"/> and <see cref="Wide"/> are half-sizes.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxSpillStep
{
    public uint Walker, Foot;
    public SpillFoot Kind;
    public Vector3 At;
    public Vector2 Along;
    public float Long, Wide;
}

/// <summary>One page's dispatch: <c>CxSpillPush</c> of <c>cx_spill_cs</c>, member for member (Rust <c>PagePush</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxSpillPush
{
    public Vector4 Ray, RayX, RayY, Page;
    public int X0, Y0, X1, Y1;
    public Vector4 Over;
}

/// <summary>One row of <c>cx_fluids.2da</c> (Rust <c>FluidRow</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxFluidRow
{
    public fixed byte Model[16];
    public float Liters, Radius, Pour, Height, Power, Direction, Pitch, Scatter;
    public float Viscosity, Stickiness, Edge, Soak, Dry, Opacity, Gloss;
    public Vector3 Colour;
    /// <summary>Not 0: spread as soon as it comes up.</summary>
    public uint Instant;
}

/// <summary>Bridge to the free fluids (<c>cx_host::services::alloy::spills</c>).</summary>
public static unsafe partial class RustHost
{
    /// <summary>Cells a side of a captured floor, pages at most, and cells of a page with its rim (Rust <c>SHEET</c>,
    /// <c>PAGES_MAX</c>, <c>CELLS</c>).</summary>
    public const int SpillSheet = 512, SpillPages = 256, SpillCells = 130 * 130;
    /// <summary>Ground kinds a side of a captured floor, and the one for grass (Rust <c>KINDS</c>, <c>GRASS</c>).</summary>
    public const int SpillKinds = 16, SpillGrass = 250;
    /// <summary>A captured floor's side and depth, m and how far over what asked for it it begins (Rust <c>SHEET * CELL</c>, <c>SHEET_DEPTH</c>, <c>SHEET_HEAD</c>).</summary>
    public const float SpillSheetSide = 5.12f, SpillSheetDepth = 12f, SpillSheetHead = 0.4f;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern int cxrs_spill_table(byte* bytes, uint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern byte cxrs_spill_row(uint i, CxFluidRow* row);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern byte cxrs_spill_mint(uint obj, byte* model, uint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern byte cxrs_spill_set(uint obj, byte* name, uint nameLen, byte* value, uint valueLen);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern void cxrs_spill_died(uint obj);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern uint cxrs_spill_source(uint i);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern byte cxrs_spill_stand(uint obj, float* at, float dt);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern byte cxrs_spill_hit(uint obj, byte* model, uint len, byte bleeds);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern uint cxrs_spill_fresh(uint i);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern void cxrs_spill_strike(uint obj, CxSpillStruck* struck);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern uint cxrs_spill_wound(uint i, int* part);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern void cxrs_spill_bleed(uint i, Vector3* from, float dt);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern void cxrs_spill_staunch(uint body);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern void cxrs_spill_step(CxSpillStep* step);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern void cxrs_spill_clear(byte area);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern void cxrs_spill_again();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern byte cxrs_spill_frame(float dt);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern byte cxrs_spill_ask(CxSpillAsk* ask);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern void cxrs_spill_wall(CxSpillAsk* ask, float* verts, uint floats, uint stride, ushort* index, uint n, Matrix4x4* world);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern void cxrs_spill_floor(uint id, float* depth, uint n, byte* kinds);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern IntPtr cxrs_spill_drew(byte* off);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern void cxrs_spill_smear(uint weapon);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern uint cxrs_spill_blade(uint i, uint* word);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern void cxrs_spill_wash(uint i, float dt);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern byte cxrs_spill_page(CxSpillHead* head, ulong* cells, uint n);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern uint cxrs_spill_drops(CxSpillDrop* into, uint n);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)] private static extern uint cxrs_spill_view(Matrix4x4* vp, Vector3* eye, Vector2* depth, Vector2* size, CxSpillHead* heads, CxSpillPush* to, uint n, float snow);

    /// <summary>Read <c>cx_fluids.2da</c>, empty for none: how many models it names.</summary>
    public static int SpillTable(ReadOnlySpan<byte> bytes) { fixed (byte* p = bytes) return cxrs_spill_table(p, (uint)bytes.Length); }

    /// <summary>Row <paramref name="i"/> of the table, false past its end.</summary>
    public static bool SpillRow(int i, out CxFluidRow row) { fixed (CxFluidRow* r = &row) { *r = default; return cxrs_spill_row((uint)i, r) != 0; } }

    /// <summary>An object came up with <paramref name="model"/>: true when that is a fluid.</summary>
    public static bool SpillMint(uint obj, string model)
    {
        if (model.Length > 16) return false;
        byte* b = stackalloc byte[16];
        for (int i = 0; i < model.Length; i++) b[i] = model[i] < 128 ? (byte)model[i] : (byte)'?';
        return cxrs_spill_mint(obj, b, (uint)model.Length) != 0;
    }

    /// <summary>An effect came up with <paramref name="model"/>: true for the blood of a hit, which bleeds when
    /// <paramref name="bleeds"/>.</summary>
    public static bool SpillHit(uint obj, string model, bool bleeds)
    {
        if (model.Length > 16 || !model.StartsWith("vwp_", StringComparison.OrdinalIgnoreCase)) return false;
        byte* b = stackalloc byte[16];
        for (int i = 0; i < model.Length; i++) b[i] = model[i] < 128 ? (byte)model[i] : (byte)'?';
        return cxrs_spill_hit(obj, b, (uint)model.Length, bleeds ? (byte)1 : (byte)0) != 0;
    }

    /// <summary>The <paramref name="i"/>th effect of a hit that has thrown nothing yet, 0 past the last.</summary>
    public static uint SpillFresh(int i) => cxrs_spill_fresh((uint)i);

    /// <summary>That effect stands in the world.</summary>
    public static void SpillStrike(uint obj, in CxSpillStruck s) { fixed (CxSpillStruck* p = &s) cxrs_spill_strike(obj, p); }

    /// <summary>Whose the <paramref name="i"/>th wound is, 0 past the last, and on which part.</summary>
    public static uint SpillWound(int i, out int part) { fixed (int* p = &part) { *p = -1; return cxrs_spill_wound((uint)i, p); } }

    /// <summary>The <paramref name="i"/>th wound's part is at <paramref name="from"/>, or not <paramref name="seen"/>.</summary>
    public static void SpillBleed(int i, Vector3 from, bool seen, float dt) => cxrs_spill_bleed((uint)i, seen ? &from : null, dt);

    /// <summary>The wounds of a creature that is gone close; all of them for 0.</summary>
    public static void SpillStaunch(uint body) => cxrs_spill_staunch(body);

    /// <summary>The next swing that drew blood, once: the creature that struck, none for one that is gone, and with which hand.</summary>
    public static bool SpillDrew(out IntPtr creature, out bool off)
    {
        byte o = 0;
        creature = cxrs_spill_drew(&o);
        off = o != 0;
        if (creature == IntPtr.Zero) return false;
        if (creature == 1) creature = IntPtr.Zero;
        return true;
    }

    /// <summary><paramref name="weapon"/> struck the blow <see cref="SpillDrew"/> told of last.</summary>
    public static void SpillSmear(uint weapon) => cxrs_spill_smear(weapon);

    /// <summary>The <paramref name="i"/>th weapon that carries blood and its word for the draw record, 0 past the last.</summary>
    public static uint SpillBlade(int i, out uint word) { fixed (uint* w = &word) { *w = 0; return cxrs_spill_blade((uint)i, w); } }

    /// <summary>The <paramref name="i"/>th weapon was under water for <paramref name="dt"/> seconds.</summary>
    public static void SpillWash(int i, float dt) => cxrs_spill_wash((uint)i, dt);

    /// <summary>A foot comes down.</summary>
    public static void SpillStep(in CxSpillStep s) { fixed (CxSpillStep* p = &s) cxrs_spill_step(p); }

    /// <summary>A script set <paramref name="name"/> on the object: true when that is a fluid's own parameter.</summary>
    public static bool SpillSet(uint obj, string name, string value)
    {
        if (!name.StartsWith("cxfluid", StringComparison.OrdinalIgnoreCase)) return false;
        byte[] n = Encoding.UTF8.GetBytes(name), v = Encoding.UTF8.GetBytes(value);
        fixed (byte* np = n, vp = v) return cxrs_spill_set(obj, np, (uint)n.Length, vp, (uint)v.Length) != 0;
    }

    public static void SpillDied(uint obj) => cxrs_spill_died(obj);

    /// <summary>The <paramref name="i"/>th object that is a fluid, 0 past the last.</summary>
    public static uint SpillSource(int i) => cxrs_spill_source((uint)i);

    /// <summary>The object stands in the world this frame, <paramref name="distance"/> from the player and on the screen
    /// or not: false when it is drawn as it is.</summary>
    public static bool SpillStand(uint obj, Vector3 at, Vector2 faces, float distance, bool inView, float dt)
    {
        float* p = stackalloc float[7] { at.X, at.Y, at.Z, faces.X, faces.Y, distance, inView ? 1f : 0f };
        return cxrs_spill_stand(obj, p, dt) != 0;
    }

    /// <summary>Everything lying and flying goes; <paramref name="area"/> when the player came to another one.</summary>
    public static void SpillClear(bool area) => cxrs_spill_clear(area ? (byte)1 : (byte)0);

    /// <summary>The renderer lost its pages: every one is told again.</summary>
    public static void SpillAgain() => cxrs_spill_again();

    /// <summary><paramref name="dt"/> seconds passed.</summary>
    public static void SpillFrame(float dt) => cxrs_spill_frame(dt);

    public static bool SpillAsk(out CxSpillAsk ask) { fixed (CxSpillAsk* a = &ask) { *a = default; return cxrs_spill_ask(a) != 0; } }

    /// <summary>The mesh of a part standing where <paramref name="ask"/> is captured, ahead of its <see cref="SpillFloor"/>.</summary>
    public static void SpillWall(in CxSpillAsk ask, ReadOnlySpan<float> verts, int stride, ReadOnlySpan<ushort> index, in Matrix4x4 world)
    {
        fixed (CxSpillAsk* a = &ask)
        fixed (float* v = verts)
        fixed (ushort* i = index)
        fixed (Matrix4x4* w = &world)
            cxrs_spill_wall(a, v, (uint)verts.Length, (uint)stride, i, (uint)index.Length, w);
    }

    /// <summary>Floor <paramref name="id"/> was captured; empty for one that failed, which is asked for again.
    /// <paramref name="kinds"/> says what its ground is made of, <see cref="SpillKinds"/> a side.</summary>
    public static void SpillFloor(uint id, ReadOnlySpan<float> depth, ReadOnlySpan<byte> kinds)
    {
        if (kinds.Length != SpillKinds * SpillKinds) kinds = default;
        fixed (float* d = depth)
        fixed (byte* k = kinds)
            cxrs_spill_floor(id, d, (uint)depth.Length, k);
    }

    /// <summary>The next page that changed, its cells into <paramref name="cells"/> unless it is gone.</summary>
    public static bool SpillPage(out CxSpillHead head, Span<ulong> cells)
    {
        fixed (CxSpillHead* h = &head)
        fixed (ulong* c = cells) { *h = default; return cxrs_spill_page(h, c, (uint)cells.Length) != 0; }
    }

    /// <summary>The parcels in the air: how many <paramref name="into"/> took.</summary>
    public static int SpillDrops(Span<CxSpillDrop> into) { fixed (CxSpillDrop* p = into) return (int)cxrs_spill_drops(p, (uint)into.Length); }

    /// <summary>The dispatches of the pages on the screen: how many. <paramref name="depth"/> is the projection's M33 and M43;
    /// <paramref name="snow"/> how high snow may stand over the ground with what was spilled on top of it.</summary>
    public static int SpillView(in Matrix4x4 vp, Vector3 eye, Vector2 depth, Vector2 size, ReadOnlySpan<CxSpillHead> heads, Span<CxSpillPush> to, float snow)
    {
        fixed (Matrix4x4* m = &vp)
        fixed (CxSpillHead* h = heads)
        fixed (CxSpillPush* o = to)
            return (int)cxrs_spill_view(m, &eye, &depth, &size, h, o, (uint)Math.Min(heads.Length, to.Length), snow);
    }
}