using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The light shafts (<see cref="PassId.BeamsOwned"/>) on Vulkan: <see cref="Beams"/>' captured volumes, extruded along
/// the sun by the same stages GL compiles, added over the scene colour with depth tested and not written. They record
/// through the world pass (its beams kind): each volume a direct indexed batch of its arena format with its own loose
/// block, read from the pass's own draw table.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The pass's program, its loose block's locations and its draw table, on one device.</summary>
    private sealed class VkBeamState
    {
        public VkBackend? Dev;
        public VkProg? Prog;
        public bool Tried, Live;
        public int Model = -1, View = -1, Proj = -1, Src = -1, ZClip = -1, Color = -1;
        /// <summary>The pass's own draw table (<see cref="VkWorldOwnDraws"/>): a staged volume's index count, index byte
        /// offset and base vertex.</summary>
        public int[] Count = new int[16], Base = new int[16];
        public nint[] Off = new nint[16];
    }

    private static VkBeamState _vkBeam = new();

    /// <summary>The shafts' blend: engine pair SrcAlpha, One -- added over the scene.</summary>
    private const int VkBeamBlend = 3;

    /// <summary>The shafts test the scene's depth and never write it.</summary>
    private static DepthState VkBeamDepth => new(true, false, WorldDepth.NearerOrEqual);

    /// <summary>Drop the compiled light-beam program on <paramref name="vk"/> (Rust holds its pipelines).</summary>
    private static void VkBeamDropPrograms(VkBackend vk)
    {
        VkBeamState s = _vkBeam;
        if (s.Dev != vk) return;
        VkProgFree(vk, s.Prog);
        s.Prog = null;
        s.Tried = false;
    }

    /// <summary>The beams into <paramref name="cl"/> as their own pass; false only when the uniform arena is full.</summary>
    private static bool VkBeamPass(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 view, in Matrix4x4 proj,
                                   int* viewport, ExtenderLog log)
    {
        VkBeamState s = _vkBeam;
        if (s.Dev != vk) _vkBeam = s = new VkBeamState { Dev = vk };
        if (_capturing) return true;
        int n = Beams.StageVk(out Vector3 dir, out float alpha, out float zClip);
        if (n == 0 || !VkBeamEnsure(vk, s, log)) return true;
        int arena0 = c.ArenaUsed;
        VkBeamBegin(s, n);
        var src = new Vector4(dir, -1f);
        float tint = Beams.VkTint;
        var color = new Vector4(tint, tint, tint, alpha);
        int listed = 0;
        for (int k = 0; k < n; k++)
        {
            (int part, int range) = Beams.VkBeam(k);
            int added = VkBeamAdd(s, listed, range, in SceneDb.PartWorld[part], in view, in proj, src, zClip, color);
            if (added < 0) { VkWorldAbandon(arena0); return false; }
            listed += added;
        }
        if (listed == 0) { VkWorldAbandon(arena0); return true; }
        if (!VkBeamFlush(cl, c, arena0, VkReactiveAttach(c), viewport[2], viewport[3])) return true;
        int drawn = _vkWorld.DrawnDraws;
        if (!s.Live && drawn > 0)
        {
            s.Live = true;
            log.Always($"AlloyRenderer: the Vulkan light shafts are LIVE -- {drawn} of {n} staged volume(s) drawn");
        }
        return true;
    }

    /// <summary>The beams' world pass begun, its own draw table with room for <paramref name="n"/> volumes.</summary>
    private static void VkBeamBegin(VkBeamState s, int n)
    {
        VkWorldBegin(WorldKindBeams);
        VkRustRoom(ref s.Count, n);
        VkRustRoom(ref s.Base, n);
        VkRustRoom(ref s.Off, n);
        VkWorldOwnDraws(s.Count, s.Off, s.Base);
    }

    /// <summary>Arena range <paramref name="range"/>, placed by <paramref name="model"/>, joins the pass as draw table
    /// entry <paramref name="k"/> with its own loose block (the camera, the extrusion <paramref name="src"/> and
    /// <paramref name="zClip"/>, the <paramref name="color"/>): 1 when it joined, 0 when it sits out (no geometry, its
    /// format not resident, or the program refused), -1 when the uniform arena is full.</summary>
    private static int VkBeamAdd(VkBeamState s, int k, int range, in Matrix4x4 model, in Matrix4x4 view, in Matrix4x4 proj,
                                 Vector4 src, float zClip, Vector4 color)
    {
        if (!MeshArena.Runs(range, 0, out int baseVertex, out nint off, out int count, out _)) return 0;
        int f = (int)MeshArena.PubFormat(range);
        if (MeshArena.VkVbo((MeshArena.Fmt)f).IsNull) return 0;
        VkProg p = s.Prog!;
        int at = VkBeamLoose(p, s, in model, in view, in proj, src, zClip, color);
        if (at < 0) return -1;
        if (!VkWorldOwnBind(p, at, default)) return 0;
        s.Count[k] = count;
        s.Off[k] = off;
        s.Base[k] = baseVertex;
        VkWorldIndexed(f, k, VkBeamDepth, VkTargets.Particles, VkBeamBlend);
        return 1;
    }

    /// <summary>One volume's loose block in this frame's arena; negative when it is full.</summary>
    private static int VkBeamLoose(VkProg p, VkBeamState s, in Matrix4x4 model, in Matrix4x4 view, in Matrix4x4 proj, Vector4 src,
                                   float zClip, Vector4 color)
    {
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            LooseBlock.Set(s.Model, model);
            LooseBlock.Set(s.View, view);
            LooseBlock.Set(s.Proj, proj);
            LooseBlock.Set(s.Src, src);
            LooseBlock.Set(s.ZClip, zClip);
            LooseBlock.Set(s.Color, color);
        }
        finally { LooseBlock.EndCapture(); }
        return VkArena(p.Block);
    }

    /// <summary>The gathered beams recorded into <paramref name="cl"/> over the scene colour, the mask
    /// <paramref name="react"/> and the scene depth: false (logged by Rust) when the recording was refused.</summary>
    private static bool VkBeamFlush(CommandList cl, VkColourState c, int arena0, in ColorAttachment react, int w, int h)
    {
        ReadOnlySpan<ColorAttachment> colors = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), react];
        var depth = new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
        return VkWorldFlush(cl, c, arena0, colors, depth, w, h, indirect: false, phase: 0, writesDepth: false);
    }

    /// <summary>The program and its pipeline per arena format, made once per device; a refusal is said once and the
    /// shafts sit out.</summary>
    private static bool VkBeamEnsure(VkBackend vk, VkBeamState s, ExtenderLog log)
    {
        if (s.Tried) return s.Prog != null;
        s.Tried = true;
        VkProg? p = VkGet(vk, ProgEffect.Beams);
        if (p != null)
            LooseBlock.Resolve(p.Names, () =>
            {
                s.Model = LooseBlock.Loc("uModel"); s.View = LooseBlock.Loc("uView"); s.Proj = LooseBlock.Loc("uProj");
                s.Src = LooseBlock.Loc("uProjSrc"); s.ZClip = LooseBlock.Loc("uZClip"); s.Color = LooseBlock.Loc("uColor");
            });
        for (int f = 0; p != null && f < MeshArena.Formats; f++)
        {
            if (VkWorldIndexedPipeline(vk, p, f, VkTargets.Particles, VkBeamBlend)) continue;
            VkProgFree(vk, p);
            p = null;
        }
        s.Prog = p;
        if (p == null) log.Always("AlloyRenderer: the Vulkan light-shaft program was REFUSED (logged above) -- no shafts on Vulkan this session");
        return p != null;
    }
}
