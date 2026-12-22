using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The area's water boxes filed under a grid, and the objects a frame's wetness and buoyancy steps have any
/// business with. An area holds thousands of placeables and most stand nowhere near water.</summary>
internal static partial class FluidWater
{
    /// <summary>The grid over the current water boxes and this frame's candidate list. The grid is rebuilt with the
    /// boxes, the list every frame.</summary>
    internal sealed class WaterGridState
    {
        public CxWaterGridHead Head;
        public readonly uint[] Starts = new uint[RustHost.WaterGridRes * RustHost.WaterGridRes + 1];
        public uint[] Items = [];
        public CxFluidWaterSliceBand[] Bands = [];
        public DbId[] Cand = new DbId[256];
        public int CandCount;
    }

    /// <summary>File the boxes <see cref="SetWaterBoxes"/> just published. Cold: once per area.</summary>
    private static void BuildWaterGrid(FluidWaterState s)
    {
        WaterGridState g = s.Grid;
        int n = s.WaterBoxCount;
        if (g.Bands.Length < n) g.Bands = new CxFluidWaterSliceBand[Math.Max(32, n)];
        for (int i = 0; i < n; i++)
        {
            ref readonly FluidWaterBox b = ref s.WaterBoxes[i];
            g.Bands[i] = new CxFluidWaterSliceBand { MinX = b.MinX, MaxX = b.MaxX, MinY = b.MinY, MaxY = b.MaxY, WaterZ = b.WaterZ };
        }
        ReadOnlySpan<CxFluidWaterSliceBand> bands = g.Bands.AsSpan(0, n);
        long need = RustHost.WaterGridBuild(bands, WaterBoxPadXY, g.Starts, g.Items, out g.Head);
        if (need <= g.Items.Length) return;
        g.Items = new uint[need];
        RustHost.WaterGridBuild(bands, WaterBoxPadXY, g.Starts, g.Items, out g.Head);
    }

    /// <summary>Indices into <see cref="FluidWaterState.WaterBoxes"/>, ascending, of every box that can hold the
    /// point (padding included). The caller still tests each box; an empty answer means dry ground.</summary>
    private static ReadOnlySpan<uint> WaterBoxesAt(FluidWaterState s, float x, float y)
    {
        WaterGridState g = s.Grid;
        float fx = (x - g.Head.OriginX) * g.Head.InvX, fy = (y - g.Head.OriginY) * g.Head.InvY;
        if (!(fx >= 0f && fx < RustHost.WaterGridRes && fy >= 0f && fy < RustHost.WaterGridRes)) return default;
        int c = (int)fy * RustHost.WaterGridRes + (int)fx;
        int from = (int)g.Starts[c];
        return g.Items.AsSpan(from, (int)g.Starts[c + 1] - from);
    }

    /// <summary>List the scene's visible root models that stand over water by pivot or by box centre, or that the
    /// wetness or buoyancy step is still tracking. A waterfall's spray reaches past the boxes, so with one in the area
    /// every root model is listed. Hot: allocates only while the list grows.</summary>
    private static void GatherWaterCandidates(FluidWaterState s, DbId scene)
    {
        WaterGridState g = s.Grid;
        g.CandCount = 0;
        bool wet = s.WaterBoxCount > 0, all = s.WaterfallCount > 0;
        if (!wet && !all && s.WetCount == 0 && s.BuoyCount == 0) return;
        if (!SceneDb.Scenes.Valid(scene) || !SceneDb.SceneIsWorld[scene.Index]) return;
        if (SceneDb.SceneObjects[scene.Index] is not { } objs) return;

        int n = objs.Count;
        for (int k = 0; k < n; k++)
        {
            DbId id = objs[k];
            if (!SceneDb.Objects.Valid(id)) continue;
            int o = id.Index;
            if (!all && s.WetSlotByObj[o] < 0 && s.BuoySlotByObj[o] < 0)
            {
                if (!wet) continue;
                Vector3 pos = SceneDb.ObjWorld[o].Translation;
                if (WaterBoxesAt(s, pos.X, pos.Y).IsEmpty)
                {
                    Vector3 mid = (SceneDb.HitObjBMin[o] + SceneDb.HitObjBMax[o]) * 0.5f;
                    if (WaterBoxesAt(s, mid.X, mid.Y).IsEmpty) continue;
                }
            }
            if (!SceneDb.ObjVisible[o] || SceneDb.ObjKindOf[o] != ObjKind.Model) continue;
            if (SceneDb.Objects.Valid(SceneDb.ObjAttachTo[o])) continue; // roots only; riders inherit via ObjRunRoot
            if (g.CandCount == g.Cand.Length) Array.Resize(ref g.Cand, g.Cand.Length * 2);
            g.Cand[g.CandCount++] = id;
        }
    }
}
