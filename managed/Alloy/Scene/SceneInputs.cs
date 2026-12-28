using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// What feeds the Alloy shadow pipeline; it renders nothing -- <see cref="CasterPass"/> is the ONE shadow
/// system. Here live the shared per-frame shadow focus (published as <c>FrameInputs.Focus</c>), the
/// departed-light fade the engine has no edge for, and the engine reads the database has no column for.
/// </summary>
/// <remarks>Hot: the shadow slot runs once a frame and allocates nothing.</remarks>
public sealed unsafe partial class SceneInputs : IExtenderService
{
    /// <summary>How far ahead of the camera the map centre marches (<c>/shadow focusdist</c>).</summary>
    private static float _focusDist => Shadows.FocusDist.V;
    private static ExtenderLog? _log;
    private static bool _localLoggedOnce;   // slice 6: one-shot log of the first frame that records point lights

    // ---- the shared shadow focus ----
    // Verified via Ghidra: current area = *(CClientExoApp::GetModule(*g_pAppManager) + 0xf8) (the engine's own
    // HandleServerToPlayerArea chain); CNWCArea+8 = the ARE Flags DWORD (CNWSArea::PackAreaIntoMessage writes
    // m_nFlags@+8 -> CNWCArea::LoadArea reads it into +8), bit 0 = interior.
    private static IntPtr _appMgr;                    // &g_pAppManager (deref per use)
    private static GetModuleFn _getModule;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        // Restart knobs (shadow.enabled, shadow.stage): this arms the feed, so it is a boot decision,
        // read through Boot.
        bool enabled = Shadows.Enabled.Boot;
        int stage = Shadows.Stage.Boot;
        if (stage < 4) log.Info($"SceneInputs: shadow.stage={stage} -- the shadows feed stops after {(stage < 3 ? "the focus" : "the cube bind (no bake)")}");

        SelfCheckGuard.Run("SceneInputs", log, () =>
        {
            ShadowMath.SelfCheck(log);
            SkyMath.SelfCheck(log);
            FadeSelfCheck(log);
            FrameRead.SelfCheck(log);
        });
        // CurrentArea() is DB mode's fog and interior source too, so it resolves whatever the shadows say.
        _appMgr = Native.Sym(SymbolMap.AppManager);
        _getModule = EngineFn.GetModule;

        bool armed = Arm(enabled, EngineFn.RiGetGlobalShaderParamf);
        nint edgeCb = armed ? (nint)(delegate* unmanaged[Cdecl]<void>)&OnFrameEdge : 0;
        if (!RustHost.P18SceneInputsInit(hooks, armed, stage, edgeCb) || !armed) return;
    }

    // ---- #336: the fade-out the engine has no edge for ----
    // Backed by cx_host::services::alloy::scene_inputs::SceneInputsRustService.

    /// <summary>Frames a departed light takes to fade. <c>/light fadeout</c>; 0 = pop, as before.</summary>
    internal static int FadeFrames => Lighting.Fadeout.V;
    internal const int FadeFramesBoot = 20;
    /// <summary>Lights allowed to fade at once. More than this vanishing in ONE frame is a load edge -- an
    /// area transition unlinks the whole list -- and the ghosts are dropped rather than played out.</summary>
    private const int MaxGhosts = 16;

    /// <summary>At least one departed light is still fading out; <see cref="DbLights"/> must keep walking until it retires.</summary>
    internal static bool HasFadingLights => RustHost.P18SceneInputsHasFading();

    /// <summary>Cached O(1) lookup tables for <see cref="BindLightCubes"/> and scratch spans for Rust fadeout.</summary>
    private sealed class SceneInputsState
    {
        public const int CubeCap = 256, CubeMask = CubeCap - 1;
        public readonly IntPtr[] CachedCubeIds = new IntPtr[CasterPass.MaxCubes];
        public readonly IntPtr[] CubeKeys = new IntPtr[CubeCap];
        public readonly int[] CubeSlots = new int[CubeCap];
        public readonly int[] CubeStamps = new int[CubeCap];
        public int CachedCubeCount = -1;
        public int CubeStamp;

        public RustP18DepartedLightRec[] FadeBuf = new RustP18DepartedLightRec[64];
        public readonly RustP18GhostLightRec[] GhostOut = new RustP18GhostLightRec[MaxGhosts];
    }

    private static readonly SceneInputsState _st = new();

    private static int HashPtr(IntPtr id)
    {
        ulong x = (ulong)id.ToInt64() * 11400714819323198485UL;
        return (int)(x >> 32);
    }

    /// <summary>World edge: the last set and its ghosts are the departed area's lights, at its positions; none
    /// of them may fade out inside the next one.</summary>
    internal static void Revoke() { RustHost.P18SceneInputsRevoke(); _st.CachedCubeCount = -1; }

    /// <summary>The fade bookkeeping, headless. Verified against the Rust departed-light ghost state machine.</summary>
    internal static void FadeSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "SceneInputs.FadeSelfCheck");

        // Plain field writes on the knob, not Sets: nothing runs and nothing is written to the file.
        int fadeWas = FadeFrames;
        Lighting.Fadeout.V = 3;
        RustHost.P18SceneInputsRevoke();

        void Lit(params int[] ids)
        {
            FrameInputs.BeginAreaLights(ids.Length);
            foreach (int id in ids)
                FrameInputs.RecordAreaLight(id, new Vector3(id, 0f, 0f), 10f, Vector3.One);
            FadeDepartedLights();
        }

        Lit(1, 2);
        check.Expect(FrameInputs.LightCount == 2 && RustHost.P18SceneInputsGhostCount() == 0, "two lit lights, nothing fading");
        Lit(1);
        check.Expect(RustHost.P18SceneInputsGhostCount() == 1 && FrameInputs.LightCount == 2, "a departed light is still emitted, once");
        check.Expect(FrameInputs.AreaLightPosRange[1].W < 10f, "...at a shrunken radius");
        check.Expect(FrameInputs.AreaLightPosRange[1].W > 0f, "...and not to nothing on its first frame");
        Lit(1); Lit(1); Lit(1);
        check.Expect(RustHost.P18SceneInputsGhostCount() == 0 && FrameInputs.LightCount == 1, "and retires after FadeFrames frames");
        Lit(1, 2); Lit(1);
        check.Expect(RustHost.P18SceneInputsGhostCount() == 1, "light 2 fades again");
        Lit(1, 2);
        check.Expect(RustHost.P18SceneInputsGhostCount() == 0 && FrameInputs.LightCount == 2, "a light that comes back drops its ghost");
        Lighting.Fadeout.V = 3;
        RustHost.P18SceneInputsRevoke();
        // Crowd >= 16: departed light fades, returning light drops ghost, reordered IDs don't false-fade.
        var crowd = new int[20];
        for (int i = 0; i < crowd.Length; i++) crowd[i] = 500 + i;
        Lit(crowd);
        check.Expect(RustHost.P18SceneInputsGhostCount() == 0 && FrameInputs.LightCount == 20, "crowd >= 16 lit cleanly");
        var crowdMinusOne = new int[19];
        for (int i = 0; i < crowdMinusOne.Length; i++) crowdMinusOne[i] = 500 + (crowdMinusOne.Length - i); // reversed & dropped 500
        Lit(crowdMinusOne);
        check.Expect(RustHost.P18SceneInputsGhostCount() == 1 && FrameInputs.LightCount == 20, "hash-set path fades the one departed light even when reordered");
        Lit(crowd);
        check.Expect(RustHost.P18SceneInputsGhostCount() == 0 && FrameInputs.LightCount == 20, "hash-set path drops ghost when departed light returns");
        // The load edge: more leavers than the cap in one frame is an area transition, not a torch.
        Lit(1, 2, 3, 4); Lighting.Fadeout.V = 3; RustHost.P18SceneInputsRevoke();
        var many = new int[MaxGhosts + 4];
        for (int i = 0; i < many.Length; i++) many[i] = 100 + i;
        Lit(many); Lit(1);
        check.Expect(RustHost.P18SceneInputsGhostCount() == 0, "a whole list vanishing at once fades nothing");
        Lighting.Fadeout.V = 0; Lit(1, 2); Lit(1);
        check.Expect(RustHost.P18SceneInputsGhostCount() == 0 && FrameInputs.LightCount == 1, "fadeout 0 pops, as before");

        Lighting.Fadeout.V = fadeWas;
        RustHost.P18SceneInputsRevoke();
        FrameInputs.BeginAreaLights(0);
        log.Info(check.Ok ? "SceneInputs.FadeSelfCheck: passed" : "SceneInputs.FadeSelfCheck: FAILED -- see above");
    }

    /// <summary>Age the fading lights, emit them, and take this frame's set as the next comparison via
    /// <c>SceneInputsRustService</c>.</summary>
    private static void FadeDepartedLights()
    {
        int cur = FrameInputs.LightCount;
        SceneInputsState st = _st;
        if (cur > st.FadeBuf.Length)
            st.FadeBuf = new RustP18DepartedLightRec[Math.Max(cur * 2, 64)];
        IntPtr[] areaIds = FrameInputs.AreaLightId;
        Vector4[] areaPosW = FrameInputs.AreaLightPosRange;
        Vector3[] areaCol = FrameInputs.AreaLightColor;
        bool[] areaAmb = FrameInputs.AreaLightAmbient;
        for (int i = 0; i < cur; i++)
        {
            st.FadeBuf[i] = new RustP18DepartedLightRec
            {
                Id = unchecked((ulong)areaIds[i].ToInt64()),
                PosRange = areaPosW[i],
                Color = areaCol[i],
                Ambient = areaAmb[i] ? (byte)1 : (byte)0,
            };
        }
        int emitted = RustHost.P18SceneInputsFadeDeparted(
            st.FadeBuf.AsSpan(0, cur), FadeFrames, st.GhostOut);
        for (int i = 0; i < emitted; i++)
        {
            ref RustP18GhostLightRec g = ref st.GhostOut[i];
            FrameInputs.RecordAreaLight(
                (IntPtr)unchecked((long)g.Id),
                new Vector3(g.PosRange.X, g.PosRange.Y, g.PosRange.Z),
                g.PosRange.W, g.Color, g.Ambient != 0, ghost: true);
        }
    }
    /// <summary>RenderInterface::GetGlobalShaderParamf -- param 0x12 = the engine's light-radius multiplier.</summary>
    private static RiGetGlobalShaderParamfFn _getGspF;

    /// <summary>Take the engine's global-param read the light feed latches through, whatever the shadows say; false
    /// when the shadows feed stays unarmed.</summary>
    internal static bool Arm(bool shadows, RiGetGlobalShaderParamfFn gsp)
    {
        _getGspF = gsp;
        return shadows;
    }

    /// <summary>Latch the two constants the engine's point-light attenuation is built from, out of the
    /// global-param array the radius multiplier comes from (<c>GLRender::SetUniforms</c> @0x4cd341 reads
    /// 0x12/0x13/0x14). Read on every walk -- they are player-changeable graphics settings -- and by the area
    /// key at <c>LoadArea</c>'s return, which on the login load runs before any walk. Returns the multiplier.</summary>
    internal static float LatchAtten()
    {
        float radiusMult = _getGspF != null ? _getGspF(0x12) : 1f;
        if (!(radiusMult > 0f)) radiusMult = 1f;
        if (_getGspF != null)
            CX.Alloy.AlloyLights.LatchAtten(_getGspF(0x13), _getGspF(0x14), radiusMult);
        return radiusMult;
    }
    /// <summary>The light walk's tail: the departure fade, the bake's static-set close, and the count the
    /// settle checks read. They live here rather than inline in one walk's body so that any light SOURCE
    /// closes the walk identically.</summary>
    internal static void FinishWalk()
    {
        FadeDepartedLights();
        LightmapBake.EndWalk();
    }

    /// <summary>CPU-side light-&gt;cube bind: cube slot per AREA light (-1 = no cube), the one thing that tells
    /// the Alloy lit stage which cube layer a light's shadow lives in. Driven from the pass slot AFTER the
    /// bake, so the mapping and the cube contents describe the same frame.</summary>
    private static void BindLightCubes(bool fresh)
    {
        int lightCount = FrameInputs.LightCount;
        if (!fresh || CasterPass.CubeCount <= 0)
        {
            if (lightCount > 0) Array.Fill(FrameInputs.AreaLightSlot, -1, 0, lightCount);
            FrameInputs.LightsWithCube = 0;
            return;
        }
        SceneInputsState st = _st;
        Span<IntPtr> cubeIds = CasterPass.CubeLightId.AsSpan();
        int cubeCount = Math.Min(CasterPass.CubeCount, st.CachedCubeIds.Length);
        if (st.CachedCubeCount != cubeCount
            || !cubeIds[..cubeCount].SequenceEqual(st.CachedCubeIds.AsSpan(0, cubeCount)))
        {
            st.CachedCubeCount = cubeCount;
            cubeIds[..cubeCount].CopyTo(st.CachedCubeIds);
            int stamp = ++st.CubeStamp;
            if (stamp == 0)
            {
                Array.Clear(st.CubeStamps);
                stamp = st.CubeStamp = 1;
            }
            IntPtr[] keys = st.CubeKeys;
            int[] slots = st.CubeSlots;
            int[] stamps = st.CubeStamps;
            for (int c = 0; c < cubeCount; c++)
            {
                IntPtr id = cubeIds[c];
                if (id == IntPtr.Zero) continue;
                int idx = HashPtr(id) & SceneInputsState.CubeMask;
                while (stamps[idx] == stamp)
                {
                    if (keys[idx] == id) goto nextCube;
                    idx = (idx + 1) & SceneInputsState.CubeMask;
                }
                stamps[idx] = stamp;
                keys[idx] = id;
                slots[idx] = c;
            nextCube:;
            }
        }
        int curStamp = st.CubeStamp;
        IntPtr[] cKeys = st.CubeKeys;
        int[] cSlots = st.CubeSlots;
        int[] cStamps = st.CubeStamps;
        IntPtr[] areaIds = FrameInputs.AreaLightId;
        int[] areaSlots = FrameInputs.AreaLightSlot;
        int bound = 0;
        for (int i = 0; i < lightCount; i++)
        {
            IntPtr id = areaIds[i];
            int slot = -1;
            if (id != IntPtr.Zero)
            {
                int idx = HashPtr(id) & SceneInputsState.CubeMask;
                while (cStamps[idx] == curStamp)
                {
                    if (cKeys[idx] == id) { slot = cSlots[idx]; break; }
                    idx = (idx + 1) & SceneInputsState.CubeMask;
                }
            }
            areaSlots[i] = slot;
            if (slot >= 0) bound++;
        }
        // A cube nothing binds to is written every frame and read by no one, and the receiver's -1 path
        // returns "lit" in silence -- so rendered-cube counts alone cannot tell a working shadow from an
        // absent one. This is the number that can.
        FrameInputs.LightsWithCube = bound;
    }

    /// <summary>The cubes bound to the lights as the shadow slot does it, for a check that has no slot and no maps.</summary>
    internal static void BindForCheck(bool fresh) => BindLightCubes(fresh);

    /// <summary>The focus of a frame that begins, for a check.</summary>
    internal static Vector3 FocusForCheck(DbId camera)
    {
        RustHost.P18SceneInputsFrameEdge();
        _dbCamera = camera;
        return ShadowFocus();
    }

    /// <summary>The map centre for this frame -- computed once and cached inside <c>SceneInputsRustService</c>.</summary>
    private static Vector3 ShadowFocus()
    {
        Vector3? follow = DbFollowFocus();
        Vector3 ground = follow.HasValue
            ? Vector3.Zero
            : ShadowMath.CameraGroundFocus(FrameInputs.CameraPos, FrameInputs.CameraRot, _focusDist);
        RustP18FocusUpdateOut res = RustHost.P18SceneInputsUpdateFocus(
            follow.HasValue, follow.GetValueOrDefault(), ground);
        if (res.Transitioned != 0)
        {
            _log?.Info($"SceneInputs: focus source -> {FocusName(res.Source)} at ({res.Focus.X:F1},{res.Focus.Y:F1},{res.Focus.Z:F1}) " +
                       $"(prev {FocusName(res.PrevSource)} held {res.PrevFrames} frames)");
        }
        if (res.Jumped != 0)
        {
            uint frameIdx = res.CurFrames > 0 ? res.CurFrames - 1 : 0;
            _log?.Info($"SceneInputs: [focusjump] {FocusName(res.Source)} z {res.PrevZ:F3} -> {res.Focus.Z:F3} "
                       + $"at ({res.Focus.X:F3},{res.Focus.Y:F3}) frame {frameIdx}");
        }
        FrameInputs.Focus = res.Focus;
        FrameInputs.HasFocus = true;   // the nearest-K key for light recording
        return res.Focus;
    }

    /// <summary>The shadow half of the frame anchor: the shared shadow focus and the world-caster bake,
    /// called from the DB world pass after the light rig and before the colour pass.
    /// <para>The light walk and the interior read are NOT here: the database owns both
    /// (<c>DbLights.Walk</c>, <c>SceneFeed</c>).</para></summary>
    internal static void DbShadowSlot(DbId camera)
    {
        _dbCamera = camera;
        int stage = RustHost.P18SceneInputsTryBeginPass();
        if (stage < 2) return;
        ShadowFocus();
        if (stage < 3) { RustHost.P18SceneInputsMarkPassDone(); return; }
        // Net of Pose: the bake poses every owned skinmesh first and Pose has its own row.
        long tBake = FrameZones.Now, pose0 = FrameZones.Ticks(FrameZones.Zone.Pose);
        if (stage >= 4) CasterPass.OnPassSlot();
        FrameZones.Add(FrameZones.Zone.Bake, tBake, FrameZones.Ticks(FrameZones.Zone.Pose) - pose0);
        // AFTER the bake, so a light and the cube it points at come from the SAME bake: binding before it
        // would map this frame's lights onto last frame's slot assignment.
        BindLightCubes(CasterPass.CubesFresh);
        RustHost.P18SceneInputsMarkPassDone();
    }

    /// <summary>The current CNWCArea, or the null view while the chain is unavailable. Walks the engine's own
    /// chain (**g_pAppManager -&gt; CClientExoApp::GetModule -&gt; module+0xf8; the global needs TWO derefs --
    /// CAppManager first, its first field is the CClientExoApp*), every deref guarded. Compared, never
    /// retained. Alloc-free, once per frame.</summary>
    internal static CNWCArea CurrentArea()
    {
        if (_appMgr == IntPtr.Zero || _getModule == null) return default;
        IntPtr mgr = *(IntPtr*)_appMgr;          // CAppManager*
        if (mgr == IntPtr.Zero) return default;
        IntPtr app = *(IntPtr*)mgr;              // CClientExoApp* (mgr's first field -- the UiHostService gate chain)
        if (app == IntPtr.Zero) return default;
        var module = new CNWCModule(_getModule(app));
        return module.IsNull ? default : module.CurrentArea;
    }

    private static string FocusName(int s) => s switch { 0 => "camera-target", 2 => "camera-ground", _ => "none" };

    /// <summary>The world camera the DB pass is drawing, published by it so the focus can ask the database
    /// what that camera follows. Default (invalid) outside a DB world pass.</summary>
    private static DbId _dbCamera;

    /// <summary>The world camera the DB pass last drew, for a diagnostic that needs to ask what it follows.</summary>
    internal static DbId DbWorldCamera => _dbCamera;

    /// <summary>The object the world camera follows, which is the PC. One column read; null when the camera
    /// follows nothing (a cutscene camera, or before the chase behaviour has solved), and the caller falls
    /// back to the camera-ground focus.</summary>
    private static Vector3? DbFollowFocus()
    {
        if (!SceneDb.Cameras.Valid(_dbCamera)) return null;
        DbId target = SceneDb.CamFollow[_dbCamera.Index];
        return SceneDb.Objects.Valid(target) ? SceneDb.ObjPos[target.Index] : null;
    }

    /// <summary>Managed callback invoked from <c>SceneInputsRustService</c>'s <c>PrePresent</c> frame edge.</summary>
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnFrameEdge() => LogLocalLights();

    /// <summary>One-shot dump of the shadow-worthy point lights the database walk recorded, so the feed is provable
    /// independently of whether CasterPass got cubes out of it. Cold -- the string build runs once.</summary>
    private static void LogLocalLights()
    {
        if (_localLoggedOnce || FrameInputs.LocalLightCount == 0 || _log == null) return;
        _localLoggedOnce = true;
        var sb = new System.Text.StringBuilder();
        for (int i = 0; i < FrameInputs.LocalLightCount; i++)
        {
            Vector3 p = FrameInputs.LocalLightPos[i];
            sb.Append($" [{i}]=({p.X:F1},{p.Y:F1},{p.Z:F1}) r{FrameInputs.LocalLightRange[i]:F1}");
        }
        _log.Info($"SceneInputs: {FrameInputs.LocalLightCount} point light(s) recorded (slice 6):{sb}");
    }

}
