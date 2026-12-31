using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.ExceptionServices;
using CX.Framework;

namespace CX.Alloy;

/// <summary>What a frame's bakes go by, and the two things they ask of the device while they are decided.</summary>
public sealed unsafe partial class CasterPass
{
    private static ref CasterBakes.Tally _tally => ref CasterBakes.Maps.Tally;
    /// <summary>The frames the cascades, the cubes and the cover were last good in.</summary>
    private static ref int _cascadeStamp => ref CasterBakes.Maps.CascadesAt;
    private static ref int _cubeStamp => ref CasterBakes.Maps.CubesAt;
    private static ref int _coverStamp => ref CasterBakes.CoverMap.At;
    /// <summary>Which of the two passes ran, and did it come to its end? One that did not leaves views that nobody told of this frame's movers,
    /// so the blanket invalidate stays until every pass that ran is through: a shadow frozen mid-move otherwise.</summary>
    private static ref bool _sunRan => ref CasterBakes.Maps.SunRan;
    private static ref bool _sunScanned => ref CasterBakes.Maps.SunWhole;
    private static ref bool _cubeRan => ref CasterBakes.Maps.CubesRan;
    private static ref bool _cubeScanned => ref CasterBakes.Maps.CubesWhole;

    /// <summary>What the frame bakes by, once its staging is made. The lights and whether the device takes a bake are said by each pass.</summary>
    private static CasterBakes.Ask BakesBy(Vector3 focus)
    {
        // The SAME predicate and slack the receiver-side light cull runs: a light whose LIT SPHERE misses the frustum shades nothing that is seen.
        bool camera = FrameInputs.HasPerspective && FrameInputs.HasSceneCam;
        Vector3 eye = FrameInputs.SceneCamPos;
        var a = new CasterBakes.Ask
        {
            Clear = &BakeClears, Reserve = &BakeReserves,
            Frame = _frameSeq, SunSize = _mapSize, CubeSize = _cubeSize, MovingSize = _cubeDynSize,
            Cascades = _cascades, Cubes = _cubeLights, Pages = _cubeDynPages, Focus = focus, Sun = Vector3.Normalize(FrameInputs.SunDir), SunReach = _maxDist,
            Fits = Shadows.SunLatch.V, SunFull = Shadows.SunFull.V, CubeReach = Shadows.CubeDist.V, Near = CubeNearPlane,
            Fade = _fadeFrames, FadeCubes = Shadows.FadeSlots.V, Ranks = Shadows.DynRanks.V, Full = Shadows.DynFull.V, MostCubes = Shadows.StaticCap.V,
            Hold = DynHoldFrames, Px1 = Lod.Px1.V, Px2 = Lod.Px2.V, Bias = Lod.Bias.V,
            Eye = eye, LookAt = camera ? eye + Vector3.Normalize(FrameInputs.SceneCamFwd) : eye,
            Fovy = FrameInputs.CamFovy, Aspect = FrameInputs.CamAspect, EyeNear = FrameInputs.CamNear, EyeFar = FrameInputs.CamFar,
        };
        for (int i = 0; i < _cascades; i++) if (GrassField.CastsInto(i)) a.Grass |= 1u << i;
        Say(ref a, CasterBakes.Asks.Invalidate, _frameInvalidate);
        Say(ref a, CasterBakes.Asks.Staged, _gStaged);
        Say(ref a, CasterBakes.Asks.Selects, CasterGatherVk.Active);
        Say(ref a, CasterBakes.Asks.Armed, VkArmed);
        Say(ref a, CasterBakes.Asks.Pending, _vk.PendingContent.Count != 0);
        Say(ref a, CasterBakes.Asks.Split, _split);
        Say(ref a, CasterBakes.Asks.SunSplit, _sunSplitCfg);
        Say(ref a, CasterBakes.Asks.Events, Shadows.DynEvents.V);
        Say(ref a, CasterBakes.Asks.SeenAnew, _rxForce);
        Say(ref a, CasterBakes.Asks.Camera, camera);
        Say(ref a, CasterBakes.Asks.Detail, Shadows.Detail.V);
        Say(ref a, CasterBakes.Asks.Levels, MeshLod.On);
        return a;
    }

    private static void Say(ref CasterBakes.Ask a, CasterBakes.Asks flag, bool it) => a.Flags = it ? a.Flags | flag : a.Flags & ~flag;

    /// <summary>What Rust asks for in the middle of a pass: 1 for done, 0 for not, and -1 when the device takes no bake any more. An exception waits for
    /// <see cref="BakeAnswers"/>: there is no way for it through Rust.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int BakeClears(int map, int layer)
    {
        try { return VkClearLayer((CasterMap)map, layer) ? 1 : VkArmed ? 0 : -1; }
        catch (Exception e) { _reuse.Threw ??= ExceptionDispatchInfo.Capture(e); return -1; }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int BakeReserves(int cubes)
    {
        try
        {
            CasterBakes.Room room = VkReserveCubes(cubes);
            return room != CasterBakes.Room.None ? (int)room : VkArmed ? 0 : -1;
        }
        catch (Exception e) { _reuse.Threw ??= ExceptionDispatchInfo.Capture(e); return -1; }
    }

    /// <summary>What the frame's views were recorded into is not to be read: every map is baked again.</summary>
    private static void MapsLost()
    {
        CasterBakes.Happened(CasterBakes.Edge.Lost);
        _invalidate = true;
    }

    /// <summary>The array of what moves in the cascades went.</summary>
    private static void SunMoversGone()
    {
        for (int i = 0; i < MaxCascades; i++) (CasterBakes.CascadeOf[i].MovingBaked, SunDynMask[i]) = (false, 0f);
    }

    /// <summary>After a call that bakes: what was thrown in it goes on, and a queue that was full, or a device that took nothing, is said.</summary>
    private static void BakeAnswers()
    {
        ref CasterBakes.Shown maps = ref CasterBakes.Maps;
        if (maps.Full) { maps.Full = false; VkQueueFull(); }
        if (_reuse.Threw is not { } threw) return;
        _reuse.Threw = null;
        threw.Throw();
    }
}
