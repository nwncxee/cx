using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Alloy.Db;

namespace CX.Alloy;

/// <summary>The local-light shadow cubes. Whom each is of, and which of its faces and of its page's are baked again, is Rust's
/// (<c>cx_core::alloy::db::casters::bakes::cubes</c>): <see cref="CasterBakes.BakeCubes"/> says it in one call.
/// <para>A cube holds who stands still and is baked when that changes; what moves near its light has a page of six smaller faces, baked while it
/// moves, and the receiver takes the nearer of the two depths, so nothing is copied to put them together.</para></summary>
public sealed unsafe partial class CasterPass
{
    /// <summary>Local-light cube ceiling: how long the receiver's <c>uLocalLight</c> array is, and the most
    /// <c>shadow.cubes</c> may ask for. Raising it costs uniform slots only -- the cube array itself is
    /// grown to cover occupied slots, up to the configured count.</summary>
    internal const int MaxCubes = CasterBakes.Cubes;
    /// <summary>Local lights that get a shadow cube (<c>shadow.cubes</c>, 0 = off) and the per-face size
    /// (<c>shadow.cubesize</c>). A cube ARRAY has no sampler ceiling -- the cost is VRAM and nothing else --
    /// and a torch-lit street routinely declares 60+ shadow-casting lights, where a small budget's membership
    /// churns as the player walks, which reads as shadows popping.</summary>
    private static int _cubeLights = 32, _cubeSize = 512;
    /// <summary>The least near plane of a cube face. Bigger is better depth precision; it also means a
    /// caster closer to the light than this is not recorded, so it stays small.</summary>
    private const float CubeNear = 0.3f;

    /// <summary>Cubes the receiver may read, by the highest: a light that lost a face to a ring stall is not in
    /// this count, so the receiver never samples a cube with one stale face in it.</summary>
    internal static ref int CubeCount => ref CasterBakes.Maps.Cubes;
    /// <summary>Per cube slot: the position the cube was baked from (xyz) and its far plane (w), 0 for one that is lit. The receiver
    /// reads the light's geometry from HERE, never from the live light, so its depth comparison stays welded
    /// to the depth it samples.</summary>
    internal static Col<CubeCaster> CubeLight => CasterBakes.CubeLit;
    /// <summary>Engine light identity per cube slot (equality only, never dereferenced -- the engine frees
    /// PartLight on area boundaries). This is what binds a light in the walk's snapshot to its cube.</summary>
    internal static Col<IntPtr> CubeLightId => CasterBakes.CubeId;
    /// <summary>Face size of the cube array as rendered -- the receiver's texel scale.</summary>
    internal static int CubeFaceSize => _cubeSize;

    /// <summary>The face size the moving-caster cubes draw at.</summary>
    internal static int CubeDynFaceSize => _cubeDynSize;

    /// <summary>Draw the light cubes at <paramref name="cube"/> and the moving-caster cubes at <paramref name="dyn"/>:
    /// both arrays are remade at their next bake, and every cube bakes again into them.</summary>
    internal static void DrawCubesAt(int cube, int dyn)
    {
        if (cube == _cubeSize && dyn == _cubeDynSize) return;
        _cubeSize = cube; _cubeDynSize = dyn;
        CasterBakes.Happened(CasterBakes.Edge.Resized);
    }

    /// <summary>The still cubes' near plane: the self-shadow skip radius (<c>shadow.near</c> x <c>light.radius</c>),
    /// never under <see cref="CubeNear"/>. The geometry a light node sits in (a brazier's bowl) casts nothing,
    /// on live receivers exactly as in the bake -- the two disagreeing cut a creature's shadow off near it.</summary>
    /// <remarks>A dynamic page has its own (<see cref="CubeDynNear"/>).</remarks>
    internal static float CubeNearPlane => MathF.Max(CubeNear, AlloyLights.ShadowNearWorld);

    /// <summary>Dynamic-pool face size (<c>shadow.dynsize</c>) and page count (<c>shadow.dyncount</c>, 0 = no
    /// pool, split permanently off; defaults to the cube budget so the pool never starves into the combined
    /// fallback). A PAGE is one light's six mover-only faces, claimed only while a mover stands inside that
    /// light, which is what keeps its VRAM a fraction of the static array's.</summary>
    private static int _cubeDynSize = 256, _cubeDynPages = 16;
    /// <summary><c>/shadow split 1|0</c>: the A/B. Off = one combined bake per cube on the plain
    /// predicate.</summary>
    private static bool _split => Shadows.Split.V;
    /// <summary>Per cube slot: the pool PAGE holding its movers, PLUS ONE -- 0 means "no movers near this
    /// light", which is also what a receiver program that never sets the uniform reads, so a stale content
    /// override degrades to static-only rather than to sampling page zero.</summary>
    internal static Col<float> CubeDynPage => CasterBakes.CubePage;
    /// <summary>Per cube slot: the near plane its pool page was rendered with, which the receiver's depth reference has to
    /// match. A character beside a standing lamp casts from closer than the lamp's own model does; a light that moves or is
    /// carried keeps <see cref="CubeNearPlane"/>, or whoever holds it would shade it.</summary>
    internal static Col<float> CubeDynNear => CasterBakes.CubeNear;
    /// <summary>Spheres per slot in <see cref="CubeDynSphere"/>. One union sphere round every mover in a 36u
    /// reach covered the whole plaza, so the hot path's ray test rejected nothing -- and so did four once a
    /// busy plaza put twenty-odd movers under every lamp. A miss is a few ALU ops on a broadcast read; a
    /// false hit is the point-light body and a cube tap.</summary>
    internal const int DynSpheres = CasterBakes.Balls;
    /// <summary>Per slot: <see cref="DynSpheres"/> spheres (xyz, r; r &lt; 0 = unused) round the dynamic movers
    /// in the light's reach -- the only thing its page can shadow. The lit stage skips the hot path wherever the
    /// light-to-fragment ray misses all of them. Sphere 0 = the light's reach while it roams (the page then
    /// holds everything).</summary>
    internal static Col<float> CubeDynSphere => CasterBakes.BallsAt;
    /// <summary>Bumped whenever <see cref="CubeDynSphere"/> is rewritten, so the upload runs once per frame.</summary>
    internal static int CubeDynSphereGen => CasterBakes.Maps.Balls;

    /// <summary>Frames a cube slot's shadow takes to fade in after its first bake and out after its light
    /// drops from the budget; 0 = pop.</summary>
    private static int _fadeFrames => Shadows.Fade.V;
    /// <summary>Per-slot shadow strength for the receiver (uLocalFade), 0..1.</summary>
    internal static Col<float> CubeFade => CasterBakes.CubeFade;

    /// <summary>May the colour pass sample the cubes right now? Same single test as
    /// <see cref="CascadesFresh"/>: rendered on the most recent frame tick or not at all, which covers the
    /// vanilla verdict, a module unload and a disarm together.</summary>
    internal static bool CubesFresh
        => CubeCount > 0 && !_vk.Cubes.IsNull && _cubeStamp == _frameSeq;

    private static void CubePass(CasterBakes.Ask* ask)
    {
        CasterBakes.CubesDid did;
        ask->Lights = FrameInputs.LocalLightCount;
        fixed (Vector3* at = FrameInputs.LocalLightPos.AsSpan()) fixed (float* reach = FrameInputs.LocalLightRange.AsSpan())
        fixed (IntPtr* id = FrameInputs.LocalLightId.AsSpan()) fixed (bool* carried = FrameInputs.LocalLightCarried.AsSpan())
        {
            ask->LightAt = at; ask->LightReach = reach; ask->LightId = id; ask->LightCarried = carried;
            did = CasterBakes.BakeCubes(ask);
        }
        ask->Lights = 0;
        if (did.Baked != 0) FrameZones.Count(FrameZones.Ev.CubeStatic, did.Baked);
        if (did.Held != 0) FrameZones.Count(FrameZones.Ev.CubeHeld, did.Held);
        if (did.Moving != 0) FrameZones.Count(FrameZones.Ev.CubeDyn, did.Moving);
        BakeAnswers();
    }

    /// <summary>Pool pages currently claimed -- the period line's occupancy figure. Cold.</summary>
    private static int DynPagesUsed()
    {
        int used = 0;
        for (int p = 0; p < _cubeDynPages && p < MaxCubes; p++) if (CasterBakes.PageOf[p].Of >= 0) used++;
        return used;
    }

    /// <summary>Hot-path census since boot: slots publishing mover spheres, the spheres, the spheres whose light
    /// stands inside their own cone's apex reach (every fragment in the light's range is hot), roaming slots.
    /// Read by the period line and by <c>/alloy bench</c> per step.</summary>
    internal static long HotSlots => _tally.HotCubes;
    internal static long HotSpheres => _tally.HotBalls;
    internal static long HotEngulf => _tally.HotWithin;
    internal static long HotRoam => _tally.HotRoams;
    /// <summary>Casters admitted as moving, summed since boot (the bench's per-step "what the scene did").</summary>
    internal static long MoverFrames;
}
