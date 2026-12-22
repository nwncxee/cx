using System;
using System.Diagnostics;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>Dry interiors of boats and ships in fluid water: hands the placeables standing at the waterline to the Rust
/// hull finder during an obstacle capture and holds the hull map <c>cx_flwater_fs</c> tests.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Side of the hull map: <c>HULL_MAP_RES</c> in <c>cx_core</c>, <c>CX_FL_HULL_RES</c> in <c>cx_fluidblk.glsl</c>.</summary>
    private const int FluidHullRes = 1024;

    /// <summary>One solid part of a placeable that may be a hull.</summary>
    private struct HullWork
    {
        public int Obj, Part, Range;
    }

    /// <summary>Find the hulls among this capture's placeables, then write their interiors into
    /// <c>s.HullMapBytes</c> and the wall slice prepared just before. False when <paramref name="useBudget"/> ran out
    /// first: the live map stays up and the next frame goes on from the cache.</summary>
    private static bool VkFluidPrepareHulls(VkFluidWaterState s, DbId scene, float obsOx, float obsOy, float obsSpan,
                                            int obsSize, bool useBudget)
    {
        nint hulls = FluidWater.EnsureHulls();
        int mapBytes = FluidHullRes * FluidHullRes * 2;
        if (s.HullMapBytes.Length != mapBytes) s.HullMapBytes = new byte[mapBytes];

        int boxN = Math.Min(s.Area.Current.WaterBoxCount, s.WaterBoxScratch.Length);
        if (s.HullWaterScratch.Length < boxN) s.HullWaterScratch = new CxFluidWaterSliceBand[Math.Max(32, boxN)];
        ulong waterSig = FluidSigMix(14695981039346656037UL, (uint)boxN);
        for (int i = 0; i < boxN; i++)
        {
            ref readonly FluidWaterBox b = ref s.WaterBoxScratch[i];
            s.HullWaterScratch[i] = new CxFluidWaterSliceBand
            {
                MinX = b.MinX, MaxX = b.MaxX, MinY = b.MinY, MaxY = b.MaxY, WaterZ = b.WaterZ,
            };
            waterSig = HullSigMix(HullSigMix(waterSig, b.MinX, b.MaxX), b.MinY, b.MaxY);
            waterSig = HullSigMix(waterSig, b.WaterZ, 0f);
        }
        ReadOnlySpan<CxFluidWaterSliceBand> water = s.HullWaterScratch.AsSpan(0, boxN);
        RustHost.FluidHullsBeginPass(hulls, water);

        int n = boxN > 0 ? VkFluidCollectHullWork(s, scene, obsOx, obsOy, obsSpan) : 0;
        long deadline = useBudget
            ? Stopwatch.GetTimestamp() + Math.Max(1L, (long)(Stopwatch.Frequency * (FluidWallColdBudgetMs / 1000.0)))
            : long.MaxValue;
        bool built = false;
        for (int from = 0, to; from < n; from = to)
        {
            int obj = s.HullWorkScratch[from].Obj;
            bool riding = FluidWater.IsObjectBobbing(WetRootObj(obj));
            ulong sig = FluidSigMix(waterSig, riding ? 1u : 0u);
            bool cuts = false;
            for (to = from; to < n && s.HullWorkScratch[to].Obj == obj; to++)
            {
                HullWork w = s.HullWorkScratch[to];
                ref readonly Matrix4x4 pw = ref SceneDb.PartWorld[w.Part];
                cuts |= !MeshArena.Bounds(w.Range, out Vector3 lo, out Vector3 hi, out _, out _)
                     || MaySliceWater(lo, hi, in pw, water);
                sig = FluidSigMix(FluidSigMix(sig, (uint)w.Range), MeshArena.SigOf(w.Range));
                sig = HullSigMix(HullSigMix(sig, pw.M11, pw.M12), pw.M13, pw.M21);
                sig = HullSigMix(HullSigMix(sig, pw.M22, pw.M23), pw.M31, pw.M32);
                sig = HullSigMix(HullSigMix(sig, pw.M33, pw.M41), pw.M42, pw.M43);
            }
            if (!cuts || RustHost.FluidHullsBeginObject(hulls, (uint)obj, sig)) continue;
            if (built && Stopwatch.GetTimestamp() >= deadline) return false;
            built = true;

            bool whole = true;
            for (int k = from; k < to && whole; k++)
            {
                HullWork w = s.HullWorkScratch[k];
                whole = MeshArena.CopyRangeMirror(w.Range, ref s.MirrorVertScratch, out int sf, out int vc,
                                                  ref s.MirrorIdxScratch, out int ic, positionsOnly: true)
                     && RustHost.FluidHullsAddMesh(hulls, s.MirrorVertScratch.AsSpan(0, vc * sf), sf, vc,
                                                   s.MirrorIdxScratch.AsSpan(0, ic), in SceneDb.PartWorld[w.Part]);
            }
            // a mesh gone from the arena leaves nothing cached, so the next capture asks again
            if (whole) RustHost.FluidHullsCommit(hulls, (uint)obj, sig, riding);
        }

        s.HullCount = RustHost.FluidHullsCompose(hulls, obsOx, obsOy, obsSpan, FluidHullRes, s.HullMapBytes,
                                                 obsSize, s.WallSliceBytes);
        return true;
    }

    /// <summary>The rigid solid parts of <paramref name="scene"/>'s placeables in the window, grouped by object. Read from
    /// the objects and not from the capture's draws, which leave out every flat sheet as a wash: a boat's floor and a
    /// ship's deck are often sheets of their own.</summary>
    private static int VkFluidCollectHullWork(VkFluidWaterState s, DbId scene, float minX, float minY, float span)
    {
        if (!SceneDb.Scenes.Valid(scene) || !SceneDb.SceneIsWorld[scene.Index]
            || SceneDb.SceneObjects[scene.Index] is not { } objs)
            return 0;
        const ObjFlag never = ObjFlag.Tile | ObjFlag.Creature | ObjFlag.Sky | ObjFlag.Gui | ObjFlag.FogTint;
        int n = 0;
        for (int k = 0; k < objs.Count; k++)
        {
            DbId id = objs[k];
            if (!SceneDb.Objects.Valid(id)) continue;
            int o = id.Index;
            if ((SceneDb.ObjFlags[o] & (ObjFlag.Placeable | never)) != ObjFlag.Placeable || !SceneDb.ObjVisible[o]) continue;
            Vector4 ball = SceneDb.ObjSphere[o];
            if (ball.W > 0f && (ball.X + ball.W < minX || ball.X - ball.W > minX + span
                                || ball.Y + ball.W < minY || ball.Y - ball.W > minY + span))
                continue;
            byte shown = SceneDb.ObjLodShown[o];
            int first = SceneDb.ObjPartFirst[o], end = first + SceneDb.ObjPartCount[o];
            for (int p = first; p < end; p++)
            {
                if (!SceneDb.Parts.LiveAt(p) || SceneDb.PartKindOf[p] != PartKind.Mesh || SceneDb.PartMerged[p]
                    || !SceneDb.PartEnabled[p] || SceneDb.PartFade[p] <= 0f || SceneDb.LodHidden(SceneDb.PartLodTree[p], shown))
                    continue;
                if (((SceneDb.PartModel[p]?.Classification ?? 0) & HitTest.ClassEffect) != 0) continue;
                int range = SceneDb.PartMesh[p];
                if (range <= 0) continue;
                int recipe = SceneDb.PartRecipe[p];
                if (recipe < 0) continue;   // a node the model hides
                int cls = DrawRecipe.Cls(recipe);
                // solid as the wall slice has it: no glass, nets or sails
                if (cls > (int)AlloyClass.Cutout
                    || cls == (int)AlloyClass.Cutout
                       && (DrawRecipe.Flags(recipe) & (RecipeFlag.Coverage | RecipeFlag.TwoSided)) != 0)
                    continue;
                if (n >= s.HullWorkScratch.Length)
                    Array.Resize(ref s.HullWorkScratch, Math.Max(64, s.HullWorkScratch.Length * 2));
                s.HullWorkScratch[n++] = new HullWork { Obj = o, Part = p, Range = range };
            }
        }
        return n;
    }

    private static ulong HullSigMix(ulong h, float a, float b)
        => FluidSigMix(h, BitConverter.SingleToUInt32Bits(a) | (ulong)BitConverter.SingleToUInt32Bits(b) << 32);

    /// <summary>Upload the composed hull map, unless both it and the image hold no hull. False when refused.</summary>
    private static bool VkFluidUploadHullMap(VkBackend vk, VkFluidWaterState s)
    {
        if (s.HullCount == 0 && s.HullMapEmpty) return true;
        s.HullMapEmpty = false;
        if (!vk.Upload(s.HullMap, 0, 0, s.HullMapBytes)) return false;
        s.HullMapEmpty = s.HullCount == 0;
        return true;
    }

    /// <summary>The hull map (<c>R = signed distance to the hull, G = height of its opening and riding flag</c>), or null
    /// until an obstacle capture has filled it.</summary>
    private static ImageId VkFluidSampleHull()
        => !FluidWater.Active || _vkFluid.LinearClamp.IsNull || !_vkFluid.Area.Current.ObsCaptured ? default : _vkFluid.HullMap;
}
