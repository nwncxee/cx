// The snow layer's pure logic: the ground map raster, its settle and lift, the rings, and how deep the layer stands.
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Plugins.Snow;

/// <summary>One ground map texel as the pass's RG32F image reads it: the ground's height and the share of the depth snow
/// holds there.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct GroundTexel
{
    public float Z, Share;
}

/// <summary>
/// Lying snow as a surface of its own, standing on the walkable ground. The area's walkmesh -- the faces the engine
/// tests a step against, cell by cell -- is rastered into a height map once it settles; each frame a grid around the
/// focus is raised over that height by the snow on the ground, carved by the footprint field, and drawn lit after the
/// deferred lights, as the grass is. Creatures still stand on the walkmesh, so their feet stand in the snow.
/// </summary>
internal static class Layer
{
    /// <summary>Height map texels per metre: a walkmesh face is planar, so a quarter metre holds its slope.</summary>
    internal const float GroundTexelsPerM = 4f;
    /// <summary>The inner ring, which prints carve: its cell and cells across (12 m at 5 cm).</summary>
    internal const float InnerCell = 0.05f;
    internal const int InnerCells = 240;
    /// <summary>The middle ring, carved too but coarser, so prints and furrows read out to 12 m: its cell and cells
    /// across (24 m at 10 cm). The inner ring's side is a whole number of these cells.</summary>
    internal const float MidCell = 0.1f;
    internal const int MidCells = 240;
    /// <summary>The outer ring, uncarved: its cell and cells across (64 m at half a metre). The middle ring's side is a
    /// whole number of these cells, so the outer ring leaves out exactly whole quads.</summary>
    internal const float OuterCell = 0.5f;
    internal const int OuterCells = 128;
    /// <summary>The rings, finest first: inner, middle, outer.</summary>
    internal const int Rings = 3;
    /// <summary>How far a full print carves toward the ground: what is left under it is the snow it packed.</summary>
    internal const float CarveShare = 0.85f;
    /// <summary>The bank a print or a furrow pushes up beside it, as a share of the depth, and how far out its near and
    /// far taps read: the near ring shapes a print's lip, the far one a wading body's banks.</summary>
    internal const float RimShare = 1.0f, RimM = 0.08f, BankM = 0.26f;
    /// <summary>The thinnest layer drawn: under it the ground's own snow cover shading carries the look, and a layer
    /// this close to the ground would fight its mesh.</summary>
    internal const float MinLayerM = 0.02f;
    /// <summary>Metres over which the depth thins to nothing toward ground snow does not lie on (a wall, water).</summary>
    internal const float EdgeM = 0.75f;
    /// <summary>Seconds the walkmesh must hold still before it is rastered: an area's tiles file over several frames.</summary>
    internal const double SettleSeconds = 0.5;
    /// <summary>Metres per centimetre, for the depth knob.</summary>
    internal const float MPerCm = 0.01f;
    /// <summary>Cells across the largest area (32 tiles).</summary>
    internal const int MaxCells = 32;
    /// <summary>surfacemat.2da rows snow lies on: the ground a dry step sounds on (CX's <c>Weather.DrySurfaces</c>, rows
    /// 1 3 4 5 10 14 20 22), plus Mud 13 and Snow 19 -- a winter tileset's ground is the Snow row, which the step's set
    /// leaves out because it already sounds of snow. ponytail: stock row ids; read the <c>Label</c> column if a server
    /// renumbers.</summary>
    internal const ulong SnowSurfaces = (1UL << 1) | (1UL << 3) | (1UL << 4) | (1UL << 5) | (1UL << 10) | (1UL << 14) | (1UL << 20) | (1UL << 22)
                                        | (1UL << 13) | (1UL << 19);
    /// <summary>The deepest layer drawn, cm, whoever sets it.</summary>
    internal const float MaxDepthCm = 40f;
    /// <summary>Seconds after an area load returns in which the server's depth is taken at once. Counted from the
    /// load's end, not its start: a load outlasts any short window, and the server's value for the new area can land
    /// after it, so starting at the load left the last area's depth easing away for minutes.</summary>
    internal const float ServerSnapSec = 30f;
    /// <summary>How fast a change in the server's depth is drawn, metres a second: a centimetre over ten seconds.</summary>
    internal const float ServerEaseMPerSec = 0.001f;
    /// <summary>The server's depth at which the ground is fully white, cm: thinner snow lies patchy.</summary>
    internal const float ServerCoverFullCm = 2f;
    /// <summary>The layer depth that buries the grass outright: a field thins from the thinnest drawn layer to this.</summary>
    internal const float GrassBuryM = 0.1f;
    /// <summary>How far above the walkmesh the drawn ground may lift the map: a tile's drawn drifts and humps stand
    /// clear of its coarse walkmesh by this much, and anything higher (a wall top, a bridge) is not ground.</summary>
    internal const float TileRiseM = 0.5f;
    /// <summary>The steepest drawn face the snow follows, as the least up-share of its normal (60 degrees).</summary>
    internal const float TileUpMin = 0.5f;
    /// <summary>Box passes the lift is softened over: each spreads it a texel further.</summary>
    private const int LiftBlurPasses = 2;

    /// <summary>Ring <paramref name="k"/>'s cell, in metres.</summary>
    internal static float CellOf(int k) => k switch { 0 => InnerCell, 1 => MidCell, _ => OuterCell };

    /// <summary>Ring <paramref name="k"/>'s cells across.</summary>
    internal static int CellsOf(int k) => k switch { 0 => InnerCells, 1 => MidCells, _ => OuterCells };

    /// <summary>Whether prints carve ring <paramref name="k"/>: all but the outer one.</summary>
    internal static bool Carves(int k) => k < Rings - 1;

    /// <summary>Vertices ring <paramref name="k"/> draws: six a quad.</summary>
    internal static int RingVertices(int k) => CellsOf(k) * CellsOf(k) * 6;

    /// <summary>How far the layer has built toward its settled depth (0..1, slower than the cover whitens), the server's
    /// depth as drawn (metres, easing toward what it says now) and when the player last arrived in an area: the
    /// server's depth snaps, not eases, until <see cref="ServerSnapSec"/> after it.</summary>
    internal sealed class FillState
    {
        public float Fill, ServerM;
        public long SnapTicks;
    }

    /// <summary>Eases the drawn server depth toward <paramref name="cm"/>, at once inside <see cref="ServerSnapSec"/> of an
    /// area edge.</summary>
    internal static void FollowServer(FillState f, float dt, float cm, long now)
    {
        float target = cm * MPerCm;
        bool snap = (float)(now - f.SnapTicks) / Stopwatch.Frequency < ServerSnapSec;
        float step = ServerEaseMPerSec * dt;
        f.ServerM = snap ? target : f.ServerM + Math.Clamp(target - f.ServerM, -step, step);
    }

    /// <summary>Builds the layer under falling snow at <paramref name="density"/> over <paramref name="buildSec"/> and
    /// melts it at <paramref name="meltPerSec"/>; <paramref name="arrive"/> sets it settled, as the cover is on arrival.</summary>
    internal static void Accumulate(FillState f, float dt, bool snowing, float density, float meltPerSec, bool arrive, float buildSec)
    {
        if (arrive) f.Fill = 1f;
        float rate = snowing ? density / MathF.Max(buildSec, 1f) : -meltPerSec;
        f.Fill = Math.Clamp(f.Fill + rate * dt, 0f, 1f);
    }

    /// <summary>Clears the layer at an area edge or while the weather is off.</summary>
    internal static void Clear(FillState f, long now)
    {
        f.Fill = f.ServerM = 0f;
        f.SnapTicks = now;
    }

    /// <summary>The depth the layer draws at, metres: the server's (<paramref name="serverCm"/> &gt;= 0) or the settled
    /// local depth, under how much snow lies on the ground (<paramref name="shown"/>, the cover times its knob).</summary>
    internal static float Depth(FillState f, bool on, float serverCm, float shown, float standCm, float strength)
        => !on ? 0f : serverCm >= 0f ? f.ServerM * MathF.Min(1f, shown) : standCm * MPerCm * MathF.Min(shown, f.Fill * strength);

    /// <summary>The share of the grass a layer <paramref name="depth"/> deep has buried.</summary>
    internal static float GrassBuried(float depth) => Math.Clamp((depth - MinLayerM) / (GrassBuryM - MinLayerM), 0f, 1f);

    /// <summary>Raster triangle <paramref name="tri"/> (world) into the map, clipped to its walkmesh cell
    /// <paramref name="cell"/> (min xy, max xy): each texel centre inside takes the plane's height where that is the
    /// highest yet, and with it whether snow lies there.</summary>
    internal static void Raster(float[] height, byte[] snow, int w, int h, float ox, float oy, float tpm,
                                ReadOnlySpan<Vector3> tri, bool holds, Vector4 cell)
    {
        Vector3 a = tri[0], b = tri[1], c = tri[2];
        float area = (b.X - a.X) * (c.Y - a.Y) - (c.X - a.X) * (b.Y - a.Y);
        if (MathF.Abs(area) < 1e-8f) return;
        float minX = MathF.Max(MathF.Min(a.X, MathF.Min(b.X, c.X)), cell.X), maxX = MathF.Min(MathF.Max(a.X, MathF.Max(b.X, c.X)), cell.Z);
        float minY = MathF.Max(MathF.Min(a.Y, MathF.Min(b.Y, c.Y)), cell.Y), maxY = MathF.Min(MathF.Max(a.Y, MathF.Max(b.Y, c.Y)), cell.W);
        int x0 = Math.Max((int)MathF.Floor((minX - ox) * tpm - 0.5f), 0), x1 = Math.Min((int)MathF.Ceiling((maxX - ox) * tpm - 0.5f), w - 1);
        int y0 = Math.Max((int)MathF.Floor((minY - oy) * tpm - 0.5f), 0), y1 = Math.Min((int)MathF.Ceiling((maxY - oy) * tpm - 0.5f), h - 1);
        float inv = 1f / area;
        for (int y = y0; y <= y1; y++)
        for (int x = x0; x <= x1; x++)
        {
            float px = ox + (x + 0.5f) / tpm, py = oy + (y + 0.5f) / tpm;
            if (px < cell.X || px > cell.Z || py < cell.Y || py > cell.W) continue;
            float wa = ((b.X - px) * (c.Y - py) - (c.X - px) * (b.Y - py)) * inv;
            float wb = ((c.X - px) * (a.Y - py) - (a.X - px) * (c.Y - py)) * inv;
            float wc = 1f - wa - wb;
            if (wa < -1e-5f || wb < -1e-5f || wc < -1e-5f) continue;
            float z = wa * a.Z + wb * b.Z + wc * c.Z;
            int i = y * w + x;
            if (z <= height[i]) continue;
            height[i] = z;
            snow[i] = holds ? (byte)1 : (byte)0;
        }
    }

    /// <summary>Take each drawn height that stands above the walkmesh by no more than <see cref="TileRiseM"/>, as a lift
    /// widened one texel and softened over <see cref="LiftBlurPasses"/> box passes: a texel-by-texel lift stepped the
    /// layer in 25 cm blocks. Returns the texels lifted.</summary>
    internal static int Lift(float[] height, float[] drawn, int w, int h)
    {
        var lift = new float[w * h];
        for (int i = 0; i < lift.Length; i++)
        {
            float z = drawn[i], g = height[i];
            if (!float.IsNegativeInfinity(z) && !float.IsNegativeInfinity(g) && z > g && z - g <= TileRiseM) lift[i] = z - g;
        }
        var tmp = new float[w * h];
        // widen first, so the softening never lets a hump's crest back through
        Box(lift, tmp, w, h, max: true);
        for (int k = 0; k < LiftBlurPasses; k++) Box(lift, tmp, w, h, max: false);
        int lifted = 0;
        for (int i = 0; i < lift.Length; i++)
        {
            if (lift[i] <= 0f || float.IsNegativeInfinity(height[i])) continue;
            height[i] += lift[i];
            lifted++;
        }
        return lifted;
    }

    /// <summary>One 3x3 pass over <paramref name="v"/> in place (<paramref name="tmp"/> is scratch of the same size): the
    /// neighbourhood's maximum, or its mean.</summary>
    private static void Box(float[] v, float[] tmp, int w, int h, bool max)
    {
        for (int y = 0; y < h; y++)
        for (int x = 0; x < w; x++)
        {
            float acc = 0f;   // a lift is never negative, so 0 seeds the maximum too
            int n = 0;
            for (int dy = -1; dy <= 1; dy++)
            for (int dx = -1; dx <= 1; dx++)
            {
                int xx = x + dx, yy = y + dy;
                if ((uint)xx >= (uint)w || (uint)yy >= (uint)h) continue;
                float t = v[yy * w + xx];
                acc = max ? MathF.Max(acc, t) : acc + t;
                n++;
            }
            tmp[y * w + x] = max ? acc : acc / n;
        }
        Array.Copy(tmp, v, v.Length);
    }

    /// <summary>The map's final pairs: each texel's height (an empty one takes its nearest neighbour's, so filtering
    /// never reaches toward minus infinity) and the share of the depth it holds, thinned to nothing over
    /// <paramref name="edgeTexels"/> toward any texel snow does not lie on. The count of texels that hold any.</summary>
    internal static int Settle(float[] height, byte[] snow, int w, int h, float edgeTexels, GroundTexel[] pairs)
    {
        // empty texels take a neighbour's height, a ring at a time
        for (int pass = 0; pass < 8; pass++)
        {
            bool any = false;
            for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
            {
                int i = y * w + x;
                if (!float.IsNegativeInfinity(height[i])) continue;
                float best = float.NegativeInfinity;
                if (x > 0 && !float.IsNegativeInfinity(height[i - 1])) best = MathF.Max(best, height[i - 1]);
                if (x < w - 1 && !float.IsNegativeInfinity(height[i + 1])) best = MathF.Max(best, height[i + 1]);
                if (y > 0 && !float.IsNegativeInfinity(height[i - w])) best = MathF.Max(best, height[i - w]);
                if (y < h - 1 && !float.IsNegativeInfinity(height[i + w])) best = MathF.Max(best, height[i + w]);
                if (!float.IsNegativeInfinity(best)) { height[i] = best; any = true; }
            }
            if (!any) break;
        }
        float floor = float.PositiveInfinity;
        foreach (float z in height) if (!float.IsNegativeInfinity(z)) floor = MathF.Min(floor, z);
        if (float.IsPositiveInfinity(floor)) floor = 0f;
        // the distance to the nearest texel snow does not lie on, by a two-pass chamfer
        var dist = new float[w * h];
        const float Diag = 1.41421356f;
        for (int i = 0; i < dist.Length; i++) dist[i] = snow[i] != 0 ? float.PositiveInfinity : 0f;
        for (int y = 0; y < h; y++)
        for (int x = 0; x < w; x++)
        {
            int i = y * w + x;
            float d = dist[i];
            if (x > 0) d = MathF.Min(d, dist[i - 1] + 1f);
            if (y > 0) d = MathF.Min(d, dist[i - w] + 1f);
            if (x > 0 && y > 0) d = MathF.Min(d, dist[i - w - 1] + Diag);
            if (x < w - 1 && y > 0) d = MathF.Min(d, dist[i - w + 1] + Diag);
            dist[i] = d;
        }
        for (int y = h - 1; y >= 0; y--)
        for (int x = w - 1; x >= 0; x--)
        {
            int i = y * w + x;
            float d = dist[i];
            if (x < w - 1) d = MathF.Min(d, dist[i + 1] + 1f);
            if (y < h - 1) d = MathF.Min(d, dist[i + w] + 1f);
            if (x < w - 1 && y < h - 1) d = MathF.Min(d, dist[i + w + 1] + Diag);
            if (x > 0 && y < h - 1) d = MathF.Min(d, dist[i + w - 1] + Diag);
            dist[i] = d;
        }
        int holding = 0;
        for (int i = 0; i < w * h; i++)
        {
            float t = Math.Clamp((dist[i] - 0.5f) / MathF.Max(edgeTexels, 1f), 0f, 1f);
            float share = snow[i] != 0 ? t * t * (3f - 2f * t) : 0f;
            pairs[i] = new GroundTexel { Z = float.IsNegativeInfinity(height[i]) ? floor : height[i], Share = share };
            if (share > 0f) holding++;
        }
        return holding;
    }

    /// <summary>Ring <paramref name="k"/>'s grid: its world origin, its cell and its cells across, and the next finer
    /// ring's rect, which it leaves out (none for the inner one). Each snaps to the next coarser ring's cell, so the
    /// window a ring leaves out is whole quads of it.</summary>
    internal static (Vector4 Grid, Vector4 Hole) Ring(Vector2 focus, int k)
    {
        Vector2 o = RingOrigin(focus, k);
        var grid = new Vector4(o.X, o.Y, CellOf(k), CellsOf(k));
        if (k == 0) return (grid, default);
        Vector2 i = RingOrigin(focus, k - 1);
        float side = CellsOf(k - 1) * CellOf(k - 1);
        return (grid, new Vector4(i.X, i.Y, i.X + side, i.Y + side));
    }

    /// <summary>Ring <paramref name="k"/>'s corner, snapped to the next coarser ring's cell.</summary>
    private static Vector2 RingOrigin(Vector2 focus, int k)
    {
        float half = CellsOf(k) * CellOf(k) * 0.5f, snap = CellOf(Math.Min(k + 1, Rings - 1));
        return new Vector2(MathF.Floor((focus.X - half) / snap) * snap, MathF.Floor((focus.Y - half) / snap) * snap);
    }

    /// <summary>The ground share under (<paramref name="x"/>, <paramref name="y"/>), nearest texel; 0 off the map.</summary>
    internal static float ShareAt(GroundTexel[] map, int w, int h, float ox, float oy, float x, float y)
    {
        int tx = (int)MathF.Floor((x - ox) * GroundTexelsPerM), ty = (int)MathF.Floor((y - oy) * GroundTexelsPerM);
        return (uint)tx < (uint)w && (uint)ty < (uint)h ? map[ty * w + tx].Share : 0f;
    }
}
