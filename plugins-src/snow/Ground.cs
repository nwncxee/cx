// The ground map: the area's walkmesh rastered once it settles, lifted to the drawn tiles, handed to the pass as RG32F.
using System.Diagnostics;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.PluginSdk;

namespace CX.Plugins.Snow;

internal static unsafe class Ground
{
    /// <summary>The map and its books: its texels, size and world origin, the walkmesh serial it was rastered from (and
    /// the one waiting to settle), its scene and a generation the pass's copy follows.</summary>
    internal sealed class GroundState
    {
        public GroundTexel[] Map = [];
        public int W, H;
        public float OriginX, OriginY;
        public long BuiltFrom = -1, Pending = -1, PendingAt, Gen;
        public uint Scene;
        public int Cells, Faces, Snowable;
    }

    /// <summary>What a raster in progress writes into: the callbacks from cx.snow's walkers read it.</summary>
    private sealed class BuildState
    {
        public float[] Height = [], Drawn = [];
        public byte[] Snow = [], None = [];
        public int W, H, Faces;
        public float Ox, Oy, Cell;
    }

    private static readonly BuildState _b = new();

    /// <summary>Once a frame before the draw: re-raster the map once the walkmesh has changed and then held still. Cold
    /// except on the frame it rasters.</summary>
    internal static void Tick(GroundState s, CxSnowService* sn)
    {
        long serial = sn->GroundSerial();
        if (serial == s.BuiltFrom) return;
        long now = Stopwatch.GetTimestamp();
        if (serial != s.Pending) { s.Pending = serial; s.PendingAt = now; return; }
        if ((now - s.PendingAt) / (double)Stopwatch.Frequency < Layer.SettleSeconds) return;
        s.BuiltFrom = serial;
        Build(s, sn);
    }

    /// <summary>Raster every cell's walkmesh into the map: the highest face over a texel wins, and the texel holds snow
    /// when that face is ground snow lies on.</summary>
    private static void Build(GroundState s, CxSnowService* sn)
    {
        long t0 = Stopwatch.GetTimestamp();
        s.Scene = sn->GroundScene();
        int n = sn->GroundCells(null, 0);
        var cells = new CxSnowCell[Math.Max(n, 1)];
        fixed (CxSnowCell* p = cells) n = Math.Min(n, sn->GroundCells(p, n));
        s.Cells = n;
        if (n == 0) { s.W = s.H = 0; s.Gen++; return; }
        int cx0 = int.MaxValue, cy0 = int.MaxValue, cx1 = int.MinValue, cy1 = int.MinValue;
        for (int i = 0; i < n; i++)
        {
            cx0 = Math.Min(cx0, cells[i].X); cy0 = Math.Min(cy0, cells[i].Y);
            cx1 = Math.Max(cx1, cells[i].X); cy1 = Math.Max(cy1, cells[i].Y);
        }
        // an area is at most 32x32 tiles; a wider span is a torn-down owner list, not ground to map
        if (cx1 - cx0 >= Layer.MaxCells || cy1 - cy0 >= Layer.MaxCells || cx0 < 0 || cy0 < 0) { s.W = s.H = 0; s.Gen++; return; }
        float cell = sn->GroundCell();
        int w = (int)((cx1 - cx0 + 1) * cell * Layer.GroundTexelsPerM), h = (int)((cy1 - cy0 + 1) * cell * Layer.GroundTexelsPerM);
        BuildState b = _b;
        b.W = w; b.H = h; b.Ox = cx0 * cell; b.Oy = cy0 * cell; b.Cell = cell; b.Faces = 0;
        b.Height = new float[w * h]; b.Snow = new byte[w * h];
        Array.Fill(b.Height, float.NegativeInfinity);
        sn->WalkFaces(null, &OnWalkFace);
        b.Drawn = new float[w * h]; b.None = new byte[w * h];
        Array.Fill(b.Drawn, float.NegativeInfinity);
        sn->TileTris(null, &OnTileTri);
        int lifted = Layer.Lift(b.Height, b.Drawn, w, h);
        var pairs = new GroundTexel[w * h];
        s.Snowable = Layer.Settle(b.Height, b.Snow, w, h, Layer.EdgeM * Layer.GroundTexelsPerM, pairs);
        s.Map = pairs; s.W = w; s.H = h; s.OriginX = b.Ox; s.OriginY = b.Oy; s.Faces = b.Faces;
        s.Gen++;
        b.Height = b.Drawn = []; b.Snow = b.None = [];
        Cx.Log($"ground map {w}x{h} at {1f / Layer.GroundTexelsPerM:F2} m from {n} walkmesh cell(s), {s.Faces} face(s), "
             + $"{lifted} texel(s) raised to the drawn ground, {s.Snowable} texel(s) snow lies on, in {(Stopwatch.GetTimestamp() - t0) * 1000 / Stopwatch.Frequency} ms");
    }

    /// <summary>One walkmesh face, clipped to its own cell.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnWalkFace(void* user, CxSnowTri* t)
    {
        BuildState b = _b;
        Span<Vector3> tri = stackalloc Vector3[3];
        tri[0] = new Vector3(t->Ax, t->Ay, t->Az); tri[1] = new Vector3(t->Bx, t->By, t->Bz); tri[2] = new Vector3(t->Cx, t->Cy, t->Cz);
        bool holds = (uint)t->Surface < 64 && (Layer.SnowSurfaces & (1UL << t->Surface)) != 0;
        var cell = new Vector4(t->CellX * b.Cell, t->CellY * b.Cell, (t->CellX + 1) * b.Cell, (t->CellY + 1) * b.Cell);
        Layer.Raster(b.Height, b.Snow, b.W, b.H, b.Ox, b.Oy, Layer.GroundTexelsPerM, tri, holds, cell);
        b.Faces++;
    }

    /// <summary>One drawn tile triangle that faces up enough for snow to follow it.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnTileTri(void* user, CxSnowTri* t)
    {
        BuildState b = _b;
        Span<Vector3> tri = stackalloc Vector3[3];
        tri[0] = new Vector3(t->Ax, t->Ay, t->Az); tri[1] = new Vector3(t->Bx, t->By, t->Bz); tri[2] = new Vector3(t->Cx, t->Cy, t->Cz);
        Vector3 nrm = Vector3.Cross(tri[1] - tri[0], tri[2] - tri[0]);
        float len = nrm.Length();
        // either winding: a face's up-share, not its sign, says whether snow lies on it
        if (len < 1e-8f || MathF.Abs(nrm.Z) < Layer.TileUpMin * len) return;
        var all = new Vector4(b.Ox, b.Oy, b.Ox + b.W / Layer.GroundTexelsPerM, b.Oy + b.H / Layer.GroundTexelsPerM);
        Layer.Raster(b.Drawn, b.None, b.W, b.H, b.Ox, b.Oy, Layer.GroundTexelsPerM, tri, false, all);
    }
}
