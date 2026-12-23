using System;
using System.Diagnostics;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Falling rain and snow through task and mesh stages where the device offers them: one draw culls, lights and emits
/// every kept drop, with no record buffer and no indirect command between. The task stage makes the compute cull's own
/// decision (<c>CxWxPlace</c>), so either path draws the same drops in the same places.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The mesh path's programs on one device, by the rain and snow slots <see cref="VkWxState.Prog"/> uses.</summary>
    private sealed class VkWxMeshState
    {
        public readonly VkProg?[] Prog = new VkProg?[2];
        /// <summary>The program was asked for; its pipeline over the scene, and after the resolve, is made.</summary>
        public readonly bool[] Tried = new bool[2], Made = new bool[2], LateMade = new bool[2];
    }

    /// <summary>Lattice points one task workgroup walks: <c>CX_WX_GROUP</c> in <c>cx_wx_load</c>.</summary>
    private const int VkWxTaskGroup = 32;

    /// <summary>The line the weather pass says when it starts drawing through <paramref name="path"/>, or null when it
    /// already said it for that path.</summary>
    private static string? VkWxPathLine(VkWxState s, VkBackend vk, Weather.WxPath path)
    {
        if (s.SaidPath == path) return null;
        s.SaidPath = path;
        return path == Weather.WxPath.Mesh
            ? "AlloyRenderer: the Vulkan precipitation draws through mesh shaders -- task stages cull and light each drop, mesh stages emit the kept ones, one draw"
            : $"AlloyRenderer: the Vulkan precipitation is culled and lit in compute and drawn indirect -- {vk.MeshRefusal ?? "mesh shaders sit out while rain writes its own motion"}";
    }

    /// <summary>Whether this frame's <paramref name="k"/> (0 rain, 1 snow) and its <paramref name="drips"/> draw through the
    /// mesh path: the device offers it, its programs built, and the frame writes no rain motion (<paramref name="motion"/>).</summary>
    private static bool VkWxMeshPath(VkBackend vk, VkWxState s, int k, int drips, bool motion, ExtenderLog log, bool sync = false)
        => !motion && VkWxMeshEnsure(vk, s, k, log, sync) && (drips <= 0 || VkWxMeshEnsure(vk, s, 0, log, sync));

    /// <summary>For the mesh path golden: the path a rain frame with roof drips takes on <paramref name="vk"/>, writing rain's
    /// own motion or not, and the line the pass says once about it; <paramref name="again"/> is whether a second ask would say it again.</summary>
    internal static Weather.WxPath VkWxPath(VkBackend vk, ExtenderLog log, out string line, out bool again, bool motion = false)
    {
        var s = new VkWxState { Dev = vk };
        Weather.WxPath path = VkWxMeshPath(vk, s, 0, 1, motion, log, sync: true) ? Weather.WxPath.Mesh : Weather.WxPath.Compute;
        line = VkWxPathLine(s, vk, path) ?? "";
        again = VkWxPathLine(s, vk, path) != null;
        return path;
    }

    /// <summary>Program <paramref name="k"/> (0 rain and drips, 1 snow) as task, mesh and fragment stages, and its
    /// pipeline over the scene, made once per device (or by the link worker unless <paramref name="sync"/>). False on a
    /// device without mesh shaders, while the worker still builds it, or when refused.</summary>
    private static bool VkWxMeshEnsure(VkBackend vk, VkWxState s, int k, ExtenderLog log, bool sync = false)
    {
        if (!vk.MeshShaders) return false;
        VkWxMeshState m = s.MeshState ??= new VkWxMeshState();
        if (m.Made[k]) return true;
        if (m.Tried[k] && m.Prog[k] == null) return false;
        if (!m.Tried[k])
        {
            m.Tried[k] = true;
            m.Prog[k] = VkGet(vk, k == 1 ? ProgEffect.SnowMesh : ProgEffect.RainMesh);
        }
        WorldPipe pipe = m.Prog[k] is { } p ? VkWorldPipeline(vk, p, true, VkTargets.Particles, VkWxBlend, default, wait: sync) : WorldPipe.Refused;
        if (pipe != WorldPipe.Refused) return m.Made[k] = pipe == WorldPipe.Made;
        VkProgFree(vk, m.Prog[k]);
        m.Prog[k] = null;
        log.Always($"AlloyRenderer: the Vulkan {VkWxLabel(k)} mesh program was REFUSED (logged above) -- the precipitation is culled in compute instead");
        return false;
    }

    /// <summary>Whether mesh program <paramref name="k"/> has its pipeline after the resolve, built by the link worker so no
    /// frame waits for it; refused, it is said once and the precipitation draws in the scene from the next frame.</summary>
    private static bool VkWxMeshLateReady(VkBackend vk, VkWxState s, int k, ExtenderLog log)
    {
        if (s.MeshState is not { } m || m.Prog[k] is not { } p) return false;
        if (m.LateMade[k] || s.LateFailed) return m.LateMade[k];
        WorldPipe pipe = VkWorldPipeline(vk, p, true, VkTargets.WeatherLate, VkWxBlend, default, wait: false);
        if (pipe == WorldPipe.Refused) VkWxLateRefused(s, $"its {VkWxLabel(k)} mesh pipeline was REFUSED (logged above)", log);
        return m.LateMade[k] = pipe == WorldPipe.Made;
    }

    /// <summary>Under the loading hold: step weather mesh stage compilation and queue both scene and late mesh
    /// pipelines onto the link worker within <paramref name="deadlineTicks"/>. True when done (or disabled/unsupported).</summary>
    internal static bool VkWxMeshPrewarmStep(VkBackend vk, long deadlineTicks, ExtenderLog log)
    {
        if (!Weather.Enabled.V || !vk.MeshShaders) return true;
        VkWxState s = _vkWx;
        if (s.Dev != vk) _vkWx = s = new VkWxState { Dev = vk };
        for (int k = 0; k < 2; k++)
        {
            bool builtStage = s.MeshState is not { } m || !m.Tried[k];
            VkWxMeshEnsure(vk, s, k, log);
            VkWxMeshLateReady(vk, s, k, log);
            if (builtStage && Stopwatch.GetTimestamp() >= deadlineTicks) return false;
        }
        return true;
    }

    /// <summary><paramref name="count"/> lattice points of <paramref name="kind"/> (1 rain, 2 snow, 3 drips) through mesh
    /// program <paramref name="k"/> join the world pass being gathered: over the scene, or <paramref name="late"/> after the
    /// resolve. False only when the arena is full.</summary>
    private static bool VkWxMeshDraw(VkWxState s, int k, int kind, int count, in Matrix4x4 view, in Matrix4x4 proj, int* viewport,
                                     float near, float far, bool lit, bool late, ReadOnlySpan<ImageBinding> own = default)
    {
        if (count <= 0) return true;
        VkProg p = s.MeshState!.Prog[k]!;
        RustAlloyWeatherTerms t = VkWxTerms(RustAlloyWeatherTerms.Draws | RustAlloyWeatherTerms.Walks, kind, view, proj, viewport, near, far, lit);
        (t.Count, t.FallStep) = (count, s.Step);
        int loose = VkEffect(p, in t), pass = VkArenaPass();
        if (loose < 0 || pass < 0) return false;
        if (VkWorldOwnBind(p, loose, default, pass, 0, own))
            VkWorldMesh((count + VkWxTaskGroup - 1) / VkWxTaskGroup, late ? VkWxLateDepth : VkWxDepth,
                        late ? VkTargets.WeatherLate : VkTargets.Particles, VkWxBlend);
        return true;
    }
}
