using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>What lies on a frame's surfaces, by the cut of a deferred lit program that is enough for it
/// (<c>cx_core::alloy::shader::surfaces</c>, which says what each lacks). <see cref="Any"/> is the whole program.</summary>
internal enum Surfaces : byte { Any, Dry, Rain, Snow }

/// <summary>
/// The programs that fill the G-buffer, cut for what lies on the frame's surfaces: a driver gives a program the registers of its
/// longest path whether a pixel takes it or not, so the code for rain, snow and spilled fluid costs a frame without them on every
/// pixel. Rust names the cut once a frame, and only while every term it lacks is exactly zero. A cut and its pipelines are built off
/// the frame the first time one could draw with them, and the whole program draws until then: nothing waits when the weather turns
/// or something is spilled.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>How far one cut of a program is.</summary>
    private struct VkCutSlot
    {
        public VkProg? Prog;
        /// <summary>It is here, or there will be none.</summary>
        public bool Settled;
        /// <summary>The frame that asked last.</summary>
        public int Asked;
    }

    /// <summary>What this frame's lit draws may wear, but for the wet and the bloody (<see cref="Batch.Stained"/>). Asked behind the
    /// spills, the last pass that lays anything on a surface.</summary>
    private static Surfaces VkSurfaces()
    {
        Vector4 w = Weather.SurfaceTerms(_capturing);
        return (Surfaces)RustHost.cxrs_alloy_surfaces(w.X, w.Y, w.Z, w.W, VkDecalFold >= DecalLayer.ModeSpill ? (byte)1 : (byte)0);
    }

    /// <summary>Has the G-buffer pass ahead draw for surfaces <paramref name="on"/>.</summary>
    private static void VkCutBegin(Surfaces on) => (_vkdef.Surfaces, _vkdef.Cuttable, _vkdef.Cut) = (on, 0, 0);

    /// <summary>What draws batch <paramref name="g"/> in the place of <paramref name="whole"/>: its cut for this frame's surfaces, or
    /// itself while that or its pipeline is being built, where it has none, and where somebody in the batch is wet or bloody.</summary>
    private static VkProg VkCutReady(VkProg whole, int g, VkTargets targets, int blendKey)
    {
        VkDeferredState d = _vkdef;
        if (d.Surfaces == Surfaces.Any || !whole.Deferred) return whole;
        d.Cuttable++;
        if (_batch[g].Stained || VkCutOf(whole, d.Surfaces) is not { } cut) return whole;
        int fmt = _batch[g].Vao & ~DbArenaVaoBit;
        if ((uint)fmt >= MeshArena.Formats || MeshArena.VkVbo((MeshArena.Fmt)fmt).IsNull) return whole;
        // the whole program's own first: a frame that goes back to it, for a spill say, has nothing else to draw with
        if (VkPipeline(whole, fmt, targets, blendKey) != WorldPipe.Made || VkPipeline(cut, fmt, targets, blendKey) != WorldPipe.Made) return whole;
        d.Cut++;
        return cut;
    }

    /// <summary>Program <paramref name="whole"/> cut for surfaces <paramref name="on"/>: null while a worker compiles it, and for good
    /// where there is no such cut or it was refused, which is said once.</summary>
    private static VkProg? VkCutOf(VkProg whole, Surfaces on)
    {
        if (whole.Cuts.Length == 0) whole.Cuts = new VkCutSlot[(int)Surfaces.Snow];
        ref VkCutSlot at = ref whole.Cuts[(int)on - 1];
        if (at.Settled || at.Asked == _frameSeq) return at.Prog;
        at.Asked = _frameSeq;
        VkBackend vk = _vkc.Dev!;
        ContentPoll found = SlotPrograms.Cut(vk, whole.Handle, on, out ulong made, out string why);
        if (found == ContentPoll.Waiting) return null;
        at.Settled = true;
        if (found == ContentPoll.Ready) at.Prog = VkProgOf(vk, new ProgGot(made, Made: true, whole.Embedded, Lost: []), lit: true);
        if (at.Prog is { } cut)
        {
            cut.Id = whole.Id;
            cut.Deferred = true;
            if (whole.Feat != 0) VkContentDress(cut, whole.Feat, whole.Variant, whole.Epoch, whole.StageA, whole.StageB);
            _log?.Info($"AlloyRenderer: Vulkan {cut.Label} built -- frames of {on} surfaces draw it for {whole.Label}");
        }
        else if (found != ContentPoll.Unasked)
        {
            if (why.Length > 0) _log?.Always(why);
            _log?.Always($"AlloyRenderer: Vulkan {whole.Label} {on} NOT RUN (logged above) -- the whole program draws");
        }
        return at.Prog;
    }

    /// <summary>The period line's clause: the last frame's surfaces, and how many of the batches a cut could draw it drew.</summary>
    internal static string VkCutNote()
        => $"surfaces {_vkdef.Surfaces}{(_vkdef.Surfaces == Surfaces.Any ? "" : $" ({_vkdef.Cut} of {_vkdef.Cuttable} G-buffer batches by the cut for them)")}";
}
