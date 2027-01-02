using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;

namespace CX.Framework;

/// <summary>A tile as its tileset has it (Rust <c>snow_ground::Tile</c>): what its sides (top, bottom, left, right) and
/// corners (top left, top right, bottom left, bottom right) say, as <see cref="RustHost.SnowGroundWord"/> reads their names,
/// and its quarter turns against the clock.</summary>
[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxSnowTile
{
    public int Id, Turns;
    public fixed uint Sides[4];
    public fixed uint Corners[4];
}

/// <summary>A triangle of ground in the area's metres and its <c>surfacemat.2da</c> row (Rust <c>snow_ground::Face</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxSnowFace
{
    public Vector3 A, B, C;
    public uint Surface;
}

/// <summary>A whole map (Rust <c>snow_ground::Shown</c>): its corner, its share of a metre and 1, and its side in texels.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxSnowShown
{
    public Vector4 Lies;
    public uint Side;
}

/// <summary>The map of what an area's snow lies on (<c>cx_core::alloy::pass::env::snow_ground</c>): fed, closed, then worked
/// out a few rows at a time. Every call takes a null map.</summary>
public static unsafe partial class RustHost
{
    [DllImport("cxrs")]
    private static extern nint cxrs_snow_ground_new(int w, int h);

    [DllImport("cxrs")]
    private static extern void cxrs_snow_ground_free(nint map);

    [DllImport("cxrs")]
    private static extern void cxrs_snow_ground_surfaces(nint map, byte* bytes, uint len);

    [DllImport("cxrs")]
    private static extern uint cxrs_snow_ground_tileset(nint map, byte* bytes, uint len);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern uint cxrs_snow_ground_word(byte* name, uint len);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_snow_ground_tile(nint map, int x, int y, CxSnowTile* tile);

    [DllImport("cxrs")]
    private static extern void cxrs_snow_ground_faces(nint map, CxSnowFace* faces, uint n);

    [DllImport("cxrs")]
    private static extern void cxrs_snow_ground_marks(nint map, CxSnowFace* faces, uint n, float holds);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_snow_ground_fire(nint map, float x, float y, float z);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_snow_ground_close(nint map);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern byte cxrs_snow_ground_look(nint map, uint seedA, uint seedB, float windA, float windB, float mix, float x, float y);

    [DllImport("cxrs")]
    private static extern byte cxrs_snow_ground_step(nint map, uint rows);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern byte* cxrs_snow_ground_pixels(nint map, CxSnowShown* shown);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern float cxrs_snow_ground_stands(nint map, float x, float y, float cover, float fullM, float roads);

    /// <summary>A map for an area of <paramref name="w"/> by <paramref name="h"/> tiles; 0 for a size no area has.</summary>
    internal static nint SnowGroundNew(int w, int h) => cxrs_snow_ground_new(w, h);

    internal static void SnowGroundFree(nint map) => cxrs_snow_ground_free(map);

    /// <summary><c>surfacemat.2da</c>, ahead of the faces.</summary>
    internal static void SnowGroundSurfaces(nint map, ReadOnlySpan<byte> file)
    {
        fixed (byte* p = file) cxrs_snow_ground_surfaces(map, p, (uint)file.Length);
    }

    /// <summary>The area's <c>.set</c> file, ahead of its tiles: how many places for doors it has.</summary>
    internal static int SnowGroundTileset(nint map, ReadOnlySpan<byte> file)
    {
        fixed (byte* p = file) return (int)cxrs_snow_ground_tileset(map, p, (uint)file.Length);
    }

    /// <summary>What the name of a tile's side or corner says, for <see cref="CxSnowTile"/>.</summary>
    internal static uint SnowGroundWord(ReadOnlySpan<byte> name)
    {
        fixed (byte* p = name) return cxrs_snow_ground_word(p, (uint)name.Length);
    }

    /// <inheritdoc cref="SnowGroundWord(ReadOnlySpan{byte})"/>
    internal static uint SnowGroundWord(in ExoStringRec name) => cxrs_snow_ground_word(name.Buf, name.Len);

    internal static void SnowGroundTile(nint map, int x, int y, in CxSnowTile tile)
    {
        fixed (CxSnowTile* p = &tile) cxrs_snow_ground_tile(map, x, y, p);
    }

    /// <summary>Faces of the walkmesh, in any order.</summary>
    internal static void SnowGroundFaces(nint map, ReadOnlySpan<CxSnowFace> faces)
    {
        fixed (CxSnowFace* p = faces) cxrs_snow_ground_faces(map, p, (uint)faces.Length);
    }

    /// <summary>Faces of a material that holds <paramref name="holds"/> of the snow open ground does.</summary>
    internal static void SnowGroundMarks(nint map, ReadOnlySpan<CxSnowFace> faces, float holds)
    {
        fixed (CxSnowFace* p = faces) cxrs_snow_ground_marks(map, p, (uint)faces.Length, holds);
    }

    /// <summary>A flame that always burns there.</summary>
    internal static void SnowGroundFire(nint map, Vector3 at) => cxrs_snow_ground_fire(map, at.X, at.Y, at.Z);

    /// <summary>The map has all it needs.</summary>
    internal static void SnowGroundClose(nint map) => cxrs_snow_ground_close(map);

    /// <summary>The pattern of the drifts: two seeds, each with the heading of its own wind, and how far the first has become the second.
    /// True when it is another one, and there is work again.</summary>
    internal static bool SnowGroundLook(nint map, (uint Seed, float Wind) a, (uint Seed, float Wind) b, float mix, Vector2 offset)
        => cxrs_snow_ground_look(map, a.Seed, b.Seed, a.Wind, b.Wind, mix, offset.X, offset.Y) != 0;

    /// <summary><paramref name="rows"/> rows of work; true once the map is whole.</summary>
    internal static bool SnowGroundStep(nint map, int rows) => cxrs_snow_ground_step(map, (uint)rows) != 0;

    /// <summary>Metres of snow nearly anywhere round <paramref name="at"/> under open sky, for what is to lie on top of it: at
    /// <paramref name="cover"/>, with <paramref name="fullM"/> at full cover and roads kept clear by <paramref name="roads"/>.</summary>
    internal static float SnowGroundStands(nint map, Vector2 at, float cover, float fullM, float roads)
        => cxrs_snow_ground_stands(map, at.X, at.Y, cover, fullM, roads);

    /// <summary>The whole map, four bytes a texel, rows from the south; empty while it is not. Good until the next call.</summary>
    internal static ReadOnlySpan<byte> SnowGroundPixels(nint map, out CxSnowShown shown)
    {
        fixed (CxSnowShown* s = &shown)
        {
            byte* p = cxrs_snow_ground_pixels(map, s);
            return p == null ? default : new(p, checked((int)(s->Side * s->Side * 4)));
        }
    }
}
