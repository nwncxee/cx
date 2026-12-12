using System;
using System.Numerics;
using System.Runtime.CompilerServices;

namespace CX.Alloy;

/// <summary>The scene tint a <c>tinted</c> emitter's colour pair is multiplied by, sampled once at the
/// emitter's origin out of Alloy's own light rig.</summary>
internal static unsafe partial class Particles
{
    /// <summary>The engine's stand-in for "no distance at all": a light sampled at its own position attenuates
    /// by this over its reach rather than by the limit.</summary>
    private const float TintZeroDistance = 1e-6f;
    /// <summary>A light with no reach: it attenuates to this at its own position, and is given
    /// <see cref="TintPointRange"/> of reach everywhere else.</summary>
    private const float TintPointAtten = 0.9999f, TintPointRange = 0.01f;

    /// <summary>Light count past which <see cref="SceneTint"/> bins lights into a 2D XY grid instead of
    /// scanning the whole area rig linearly.</summary>
    private const int TintGridThreshold = 16;
    /// <summary>Uniform 2D XY grid resolution (32x32 = 1024 cells).</summary>
    private const int TintGridDim = 32, TintGridCells = TintGridDim * TintGridDim;
    /// <summary>Minimum cell width in world units (matches NWN's 10 m tile size).</summary>
    private const float TintMinCellSize = 10f;
    /// <summary>Lights spanning more than this many cells ride the small global list instead of bloating cells.</summary>
    private const int TintMaxCellsPerLight = 64;
    /// <summary>Boundary pad added when binning light reaches so cell-edge samples never miss on rounding.</summary>
    private const float TintCellPad = 1e-3f;
    /// <summary>Sentinel packed in <see cref="TintGridState.LightCells"/> for global-list lights.</summary>
    private const uint TintGlobalMarker = uint.MaxValue;

    private sealed class TintGridState
    {
        public readonly int[] CellStart = new int[TintGridCells];
        public readonly int[] CellCount = new int[TintGridCells];
        public readonly int[] CellCursor = new int[TintGridCells];
        public int[] Entries = new int[2048];
        public int[] Globals = new int[64];
        public uint[] LightCells = new uint[256];
        public int GlobalCount;
        public float MinX, MinY, InvCell;
        public float BoundMinX, BoundMaxX, BoundMinY, BoundMaxY;
        public bool HasBinned, AnySubtractive;
        public bool InPass, GridReady;

        public bool AreaValid, HasDif, HasAmb;
        public Vector3 LastDif, LastAmb, AreaBase;
    }

    private static readonly TintGridState _tint = new();

    /// <summary>Open a particle build pass so the spatial tint grid builds lazily at most once per frame.</summary>
    private static void BeginTintPass()
    {
        _tint.InPass = true;
        _tint.GridReady = false;
    }

    /// <summary>Close a particle build pass so standalone callers always sample the live light rig.</summary>
    private static void EndTintPass()
    {
        _tint.InPass = false;
        _tint.GridReady = false;
    }

    /// <summary>The scene tint at one world point, as <c>LightManager::GetEmitterLighting</c> @0x5c1970 sums
    /// it: each light's colour faded linearly over its own reach, the area pair added unattenuated, every
    /// channel clamped to 1. Binned per area cell for rigs past <see cref="TintGridThreshold"/>.</summary>
    internal static Vector3 SceneTint(Vector3 origin)
    {
        int n = FrameInputs.LightCount;
        Vector3 areaBase = AreaTintBase();
        if (n <= 0) return Vector3.Min(areaBase, Vector3.One);

        Vector4[] posRange = FrameInputs.AreaLightPosRange;
        Vector3[] colour = FrameInputs.AreaLightColor;
        if (n <= TintGridThreshold)
        {
            _tintLights += n;
            Vector3 t = areaBase;
            for (int i = 0; i < n; i++)
                AccumulateTintLight(origin, posRange[i], colour[i], ref t);
            return Vector3.Min(t, Vector3.One);
        }

        TintGridState st = _tint;
        if (!st.InPass || !st.GridReady)
            BuildTintGrid(posRange, colour, n);

        bool canEarlyOut = !st.AnySubtractive;
        if (canEarlyOut && areaBase.X >= 1f && areaBase.Y >= 1f && areaBase.Z >= 1f)
            return Vector3.One;

        Vector3 sum = areaBase;
        if (st.HasBinned
            && origin.X >= st.BoundMinX && origin.X <= st.BoundMaxX
            && origin.Y >= st.BoundMinY && origin.Y <= st.BoundMaxY)
        {
            int cx = ClampTintCell(origin.X, st.MinX, st.InvCell);
            int cy = ClampTintCell(origin.Y, st.MinY, st.InvCell);
            int cell = cy * TintGridDim + cx;
            int start = st.CellStart[cell], count = st.CellCount[cell];
            int[] entries = st.Entries;
            for (int k = 0; k < count; k++)
            {
                _tintLights++;
                int idx = entries[start + k];
                AccumulateTintLight(origin, posRange[idx], colour[idx], ref sum);
                if (canEarlyOut && sum.X >= 1f && sum.Y >= 1f && sum.Z >= 1f)
                    return Vector3.One;
            }
        }

        int gn = st.GlobalCount;
        int[] globals = st.Globals;
        for (int k = 0; k < gn; k++)
        {
            _tintLights++;
            int idx = globals[k];
            AccumulateTintLight(origin, posRange[idx], colour[idx], ref sum);
            if (canEarlyOut && sum.X >= 1f && sum.Y >= 1f && sum.Z >= 1f)
                return Vector3.One;
        }
        return Vector3.Min(sum, Vector3.One);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static void AccumulateTintLight(Vector3 origin, Vector4 pr, Vector3 col, ref Vector3 t)
    {
        float dx = pr.X - origin.X, dy = pr.Y - origin.Y, dz = pr.Z - origin.Z;
        float d2 = dx * dx + dy * dy + dz * dz;
        float r = pr.W, a;
        if (d2 == 0f)
        {
            a = r != 0f ? 1f - TintZeroDistance / r : TintPointAtten;
        }
        else
        {
            float reach = r != 0f ? r : TintPointRange;
            if (reach > 0f && d2 > reach * reach) return;
            a = 1f - MathF.Sqrt(d2) / reach;
            if (a < 0f) return;
        }
        t += a * col;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static int ClampTintCell(float v, float min, float invCell)
    {
        float f = (v - min) * invCell;
        if (f <= 0f) return 0;
        if (f >= TintGridDim - 1) return TintGridDim - 1;
        return (int)f;
    }

    private static void AddTintGlobal(TintGridState st, int idx)
    {
        if (st.GlobalCount == st.Globals.Length)
            Array.Resize(ref st.Globals, st.Globals.Length * 2);
        st.Globals[st.GlobalCount++] = idx;
    }

    private static void BuildTintGrid(Vector4[] posRange, Vector3[] colour, int n)
    {
        TintGridState st = _tint;
        if (st.LightCells.Length < n)
        {
            int cap = st.LightCells.Length;
            while (cap < n) cap *= 2;
            st.LightCells = new uint[cap];
        }

        float minX = float.MaxValue, minY = float.MaxValue;
        float maxX = float.MinValue, maxY = float.MinValue;
        bool anyFinite = false, anySub = false;
        for (int i = 0; i < n; i++)
        {
            Vector3 c = colour[i];
            if (c.X < 0f || c.Y < 0f || c.Z < 0f) anySub = true;
            Vector4 pr = posRange[i];
            if (pr.W < 0f || !float.IsFinite(pr.X) || !float.IsFinite(pr.Y) || !float.IsFinite(pr.W)) continue;
            anyFinite = true;
            if (pr.X < minX) minX = pr.X;
            if (pr.X > maxX) maxX = pr.X;
            if (pr.Y < minY) minY = pr.Y;
            if (pr.Y > maxY) maxY = pr.Y;
        }

        st.GlobalCount = 0;
        st.AnySubtractive = anySub;
        if (!anyFinite)
        {
            st.HasBinned = false;
            for (int i = 0; i < n; i++) AddTintGlobal(st, i);
            st.GridReady = true;
            return;
        }

        float span = MathF.Max(maxX - minX, maxY - minY);
        float cellSize = MathF.Max(TintMinCellSize, span / (TintGridDim - 1));
        float invCell = 1f / cellSize;
        st.MinX = minX;
        st.MinY = minY;
        st.InvCell = invCell;

        int[] cellCount = st.CellCount;
        Array.Clear(cellCount, 0, TintGridCells);
        uint[] lightCells = st.LightCells;
        bool hasBinned = false;
        float bMinX = float.MaxValue, bMaxX = float.MinValue;
        float bMinY = float.MaxValue, bMaxY = float.MinValue;

        for (int i = 0; i < n; i++)
        {
            Vector4 pr = posRange[i];
            if (pr.W < 0f || !float.IsFinite(pr.X) || !float.IsFinite(pr.Y) || !float.IsFinite(pr.W))
            {
                AddTintGlobal(st, i);
                lightCells[i] = TintGlobalMarker;
                continue;
            }
            float reach = (pr.W > 0f ? pr.W : TintPointRange) + TintCellPad;
            float loX = pr.X - reach, hiX = pr.X + reach;
            float loY = pr.Y - reach, hiY = pr.Y + reach;
            int x0 = ClampTintCell(loX, minX, invCell);
            int x1 = ClampTintCell(hiX, minX, invCell);
            int y0 = ClampTintCell(loY, minY, invCell);
            int y1 = ClampTintCell(hiY, minY, invCell);
            if ((x1 - x0 + 1) * (y1 - y0 + 1) > TintMaxCellsPerLight)
            {
                AddTintGlobal(st, i);
                lightCells[i] = TintGlobalMarker;
                continue;
            }
            hasBinned = true;
            if (loX < bMinX) bMinX = loX;
            if (hiX > bMaxX) bMaxX = hiX;
            if (loY < bMinY) bMinY = loY;
            if (hiY > bMaxY) bMaxY = hiY;
            lightCells[i] = (uint)(x0 | (x1 << 6) | (y0 << 12) | (y1 << 18));
            for (int cy = y0; cy <= y1; cy++)
            {
                int row = cy * TintGridDim;
                for (int cx = x0; cx <= x1; cx++) cellCount[row + cx]++;
            }
        }

        int[] cellStart = st.CellStart;
        int[] cellCursor = st.CellCursor;
        int acc = 0;
        for (int c = 0; c < TintGridCells; c++)
        {
            cellStart[c] = acc;
            cellCursor[c] = acc;
            acc += cellCount[c];
        }
        if (st.Entries.Length < acc)
        {
            int cap = st.Entries.Length;
            while (cap < acc) cap *= 2;
            st.Entries = new int[cap];
        }

        int[] entries = st.Entries;
        for (int i = 0; i < n; i++)
        {
            uint packed = lightCells[i];
            if (packed == TintGlobalMarker) continue;
            int x0 = (int)(packed & 63u);
            int x1 = (int)((packed >> 6) & 63u);
            int y0 = (int)((packed >> 12) & 63u);
            int y1 = (int)((packed >> 18) & 63u);
            for (int cy = y0; cy <= y1; cy++)
            {
                int row = cy * TintGridDim;
                for (int cx = x0; cx <= x1; cx++) entries[cellCursor[row + cx]++] = i;
            }
        }

        st.HasBinned = hasBinned;
        st.BoundMinX = bMinX;
        st.BoundMaxX = bMaxX;
        st.BoundMinY = bMinY;
        st.BoundMaxY = bMaxY;
        st.GridReady = true;
    }

    /// <summary>Cached sum of authored-space area diffuse and ambient, refreshed only when either moves.</summary>
    private static Vector3 AreaTintBase()
    {
        TintGridState st = _tint;
        bool hasDif = FrameInputs.HasAreaDiffuse, hasAmb = FrameInputs.HasAreaAmbient;
        Vector3 dif = hasDif ? FrameInputs.AreaDiffuse : Vector3.Zero;
        Vector3 amb = hasAmb ? FrameInputs.AreaAmbient : Vector3.Zero;
        if (st.AreaValid && st.HasDif == hasDif && st.HasAmb == hasAmb && st.LastDif == dif && st.LastAmb == amb)
            return st.AreaBase;
        Vector3 sum = Vector3.Zero;
        if (hasDif) sum += AsStored(dif);
        if (hasAmb) sum += AsStored(amb);
        st.HasDif = hasDif;
        st.HasAmb = hasAmb;
        st.LastDif = dif;
        st.LastAmb = amb;
        st.AreaBase = sum;
        st.AreaValid = true;
        return sum;
    }

    /// <summary>An area term back in the space a light record stores it in. The rig linearises the pair for the
    /// shaders (<see cref="AlloyLights.SrgbGamma"/>); the tint is the one reader that wants the authored value,
    /// because what it multiplies is an authored vertex colour.</summary>
    private static Vector3 AsStored(Vector3 linear)
    {
        const float inv = 1f / AlloyLights.SrgbGamma;
        return new Vector3(MathF.Pow(MathF.Max(linear.X, 0f), inv),
                           MathF.Pow(MathF.Max(linear.Y, 0f), inv),
                           MathF.Pow(MathF.Max(linear.Z, 0f), inv));
    }
}
