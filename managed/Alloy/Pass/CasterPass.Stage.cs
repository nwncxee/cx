using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Alloy.Db;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The gather's staging, which is Rust's (<see cref="CasterTable"/>), and what of it goes to the device: the records the compute
/// shader reads in batch order, and once more those of the moving casters.</summary>
public sealed unsafe partial class CasterPass
{
    private static Col<CasterTable.Batch> _gBatch => CasterTable.Batches;
    /// <summary>Batches of the staging, its records, and of those the ones the frame draws from: none when the device did not take them.</summary>
    private static ref int _gGroups => ref CasterTable.Now.Batches;
    private static int _gN => CasterTable.Now.Staged;
    private static ref int _gDrawN => ref CasterTable.Now.Drawn;

    /// <summary>One frame in this many every staged word and the dynamic source are looked at again; both must find nothing.
    /// <c>/shadow refreshall 1</c> marks every entry, which is the whole-list A/B over the same machinery.</summary>
    private const int StageAuditEvery = 64;

    /// <summary>Indirect calls the set-occupancy skip did not issue -- the period line's witness for it.</summary>
    private static long _mdiSkipped;
    /// <summary>Per batch: the chunk's view sets, as a bit per <c>CasterGather.Set*</c>. A batch may be
    /// skipped only when NO view in the chunk could admit one of its casters.</summary>
    private static bool BatchIdle(int g, int sets)
        => RustHost.P19TailsCasterBatchIdle(_gBatch[g].Moving, _gBatch[g].Len, sets);

    /// <summary>Batches that run the bindless mask stage or a content twin: counted on the period line.</summary>
    private static string MaskedBatches()
    {
        int b = 0, c = 0;
        for (int g = 0; g < _gGroups; g++)
        {
            if (_gBatch[g].Stage == StageMask) b++;
            else if (IsContentStage(_gBatch[g].Stage)) c++;
        }
        return c > 0 ? $"{b} masked bindless, {c} content" : $"{b} masked bindless";
    }

    /// <summary>The frame produced a coherent staging -- a non-empty one the gather accepted, or a
    /// genuinely empty world. False = the gather refused a non-empty staging (no program, no sphere buffer
    /// yet), and the views must NOT bake -- baking would clear live shadows out of the maps.</summary>
    private static bool _gStaged;

    /// <summary>Stage the whole frame once, in batch order, and publish it. Everything per-view that is not the cull itself happens here
    /// exactly once. False = a non-empty staging was REFUSED, so the views must idle; an empty world stages true and its views bake clears.</summary>
    private static bool GatherStage(CasterTable.Pass* pass)
    {
        // the device may have made the programs since the list was brought up to date
        pass->Flags = _vk.Mask != null ? pass->Flags | CasterTable.Flag.Masks : pass->Flags & ~CasterTable.Flag.Masks;
        CasterTable.Staged did = _reuse.Staged = CasterTable.Stage(pass);
        if (did.Whole && did.Count == 0) { _gDrawN = 0; return true; }
        bool stood = did.Count == 0
                     || VkGatherBegin(did.Count, CasterTable.SourceAt, did.Whole || did.More,
                                      MemoryMarshal.Cast<byte, int>(Native.Records(did.Changed, did.ChangedCount)), did.From);
        _gDrawN = stood ? did.Count : 0;
        if (!stood) { StandDynamicSource(); return false; }
        _count.Masked += CasterTable.Now.Masked;
        if (did.Over) _count.Over++;
        if (did.Half) _count.Half++;
        if (did.Moving <= 0) StandDynamicSource();
        else if (VkDynamicSource(did.Moving, CasterTable.MovingSourceAt)) { _count.Sourced++; _count.SourcedRecords += did.Moving; }
        return true;
    }

    /// <summary>The period's triangles baked per detail level, per sampled view -- the bake's twin of
    /// <c>MeshLod.Drew</c>, off the gather's own latent count sample. Empty where no view was sampled, so a
    /// driver without the readback entry points loses the figure and nothing else.</summary>
    private static string SampledTriLine()
    {
        long n = CasterGather.Samples + CasterGather.SamplesDyn;
        if (n <= 0) return "";
        long[] t = CasterGather.SampledTris;
        if (t[0] + t[1] + t[2] == 0) return ", no triangles baked in the sampled views";
        return $", baked {t[0] / n}/{t[1] / n}/{t[2] / n} tris per sampled view at detail 0/1/2"
             + (Shadows.Detail.V ? "" : " (per-view detail OFF: /shadow detail 1)");
    }

    // The directional pass retains the exact ghost and static-set membership verdict for this fit.
    private static bool MovingEventInFit(Vector3 c, Vector3 dir, float radius, float margin)
        => CasterTable.Now.EventSpheres > 0
           && RustHost.P19TailsCasterMovingEventInFit(c, dir, radius, margin, CasterTable.EventSpheresAt, CasterTable.Now.EventSpheres);
}
