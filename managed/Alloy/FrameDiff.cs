using System;
using System.Numerics;
using CX.Alloy.Seam;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>One frame, dumped as <c>key=value</c> lines <c>diff</c> can line up: every input the picture is a
/// function of -- camera, frame uniforms, the light list as the cluster pass receives it, the full draw record
/// of a handful of parts picked by WORLD POSITION rather than by slot, so two dumps name the same tile. Armed
/// by <c>alloy.framediff</c> = the pass to dump at, counted from the area edge (0 = off).</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary><c>CxKeyhole</c>'s inputs and its verdict, re-evaluated ON THE CPU from the very uniform values
    /// the frame uploads -- NaN/Inf-hardened in Rust.</summary>
    private static void KeyholeTerms(Action<string> P)
    {
        ShaderExposedRuntimeData rt = Rt;
        if (rt.Ptr == 0 || _shaderConstF == null) { P("keyhole: no runtime block or shader constants"); return; }
        float diaA = _shaderConstF[KeyholeDiaA], diaB = _shaderConstF[KeyholeDiaB], minZ = _shaderConstF[KeyholeMinZ];
        float camDist = rt.CamDist, camPitch = rt.CamPitch;
        Vector3 player = rt.PlayerPos;
        RustFrameDiffKeyholeTermsOut kt = RustHost.P19AsyncFrameDiffKeyholeTerms(diaB, minZ, camDist, camPitch, player.Z);
        P($"keyhole: dia=({diaA:F3},{diaB:F3}) minZ={minZ:F2} camDist={camDist:F2} camPitch={camPitch:F2} "
        + $"player=({player.X:F2},{player.Y:F2},{player.Z:F2})");
        P($"keyhole: off={kt.Off:F3} ({(kt.OffOk != 0 ? "ok" : "CUT REFUSED -- off >= 0")}) "
        + $"floorTerm={kt.FloorTerm:F3} ({(kt.FloorOk != 0 ? "ok" : "CUT REFUSED -- level zeroed")}) "
        + $"aperture={(kt.ApertureOk != 0 ? "ok" : "CUT REFUSED -- zero diameter")}");
    }

    private static bool _diffDone;
    /// <summary>World passes since the last area edge, reset by <see cref="AlloyRenderer.AreaEdge"/>, so the
    /// knob means "N world passes after this area came up". <c>Counters._frames</c> cannot serve: it is the
    /// PERIOD counter, reset every reporting period, so it never reaches a value past one period's length.</summary>
    private static long _diffPass;

    private sealed class FrameDiffScratchState
    {
        public float[] Keys = Array.Empty<float>();
        public int[] Indices = Array.Empty<int>();
    }

    private static readonly FrameDiffScratchState _diffScratch = new();

    private static void EnsureDiffScratch(int count)
    {
        if (_diffScratch.Keys.Length < count) _diffScratch.Keys = new float[count];
        if (_diffScratch.Indices.Length < count) _diffScratch.Indices = new int[count];
    }

    /// <summary>NaN/Inf-guarded frame-diff comparison metrics (L1, max-abs, RMSE) backed by Rust.</summary>
    internal static RustFrameDiffMetricsOut CompareFrameMetrics(ReadOnlySpan<float> a, ReadOnlySpan<float> b)
        => RustHost.P19AsyncFrameDiffCompareMetrics(a, b);

    /// <summary>Everything the camera-follow object (the PC) carries, so a wrong focus Z names the column that
    /// holds it.</summary>
    private static string DbFollowDump()
    {
        DbId cam = SceneInputs.DbWorldCamera;
        if (!SceneDb.Cameras.Valid(cam)) return "no camera";
        DbId o = SceneDb.CamFollow[cam.Index];
        if (!SceneDb.Objects.Valid(o)) return $"cam={cam.Value} follows nothing";
        int i = o.Index;
        nint shell = Facade.ObjectShell(o);
        Vector3 sp = shell != 0 ? Facade.ShellPos(shell) : new Vector3(float.NaN);
        return $"obj={o.Value} model='{SceneDb.ObjSeamModelName[i]}' flags={SceneDb.ObjFlags[i]} "
             + $"scene={SceneDb.ObjScene[i].Value} attachTo={SceneDb.ObjAttachTo[i].Value} "
             + $"pos={F3(SceneDb.ObjPos[i])} world.t={F3(SceneDb.ObjWorld[i].Translation)} "
             + $"shell={(shell != 0 ? "yes" : "NO")} shellPos={F3(sp)}";
    }

    /// <summary>Restart the count: a new area is a new settling.</summary>
    internal static void FrameDiffAreaEdge() { _diffPass = 0; _diffDone = false; }

    /// <summary>Dump this frame if the knob names this pass. Called once per world pass, after the records are
    /// staged and the frame's uniforms are final.</summary>
    internal static void FrameDiffDump()
    {
        int want = Renderer.FrameDiff.Boot;
        RustFrameDiffGateOut gate = RustHost.P19AsyncFrameDiffStepGate(want, _diffPass, _diffDone);
        _diffPass = gate.PassCount;
        _diffDone = gate.Done != 0;
        if (gate.ShouldDump == 0) return;
        void P(string s) => _log?.Always($"[framediff] {s}");

        // ---- (1) camera ----
        ref readonly AlloyView v = ref AlloyCamera.WorldView;
        P($"cam.valid={v.Valid} cam.persp={v.Perspective} cam.fovy={v.Fovy:F4} cam.aspect={v.Aspect:F4}");
        P($"cam.near={v.Near:F4} cam.far={v.Far:F4} cam.depth={v.DepthNear:F4}..{v.DepthFar:F4}");
        P($"cam.viewport={v.X},{v.Y},{v.W},{v.H}");
        P($"cam.eye={F3(_eyePos)}");
        Mat("cam.view", v.View);
        Mat("cam.proj", v.Proj);

        // ---- (2) frame uniforms ----
        P($"fi.areaAmb={F3(FrameInputs.AreaAmbient)} has={FrameInputs.HasAreaAmbient}");
        P($"fi.areaDif={F3(FrameInputs.AreaDiffuse)} has={FrameInputs.HasAreaDiffuse} dir={F3(FrameInputs.AreaDiffuseDir)}");
        P($"fi.sun={F3(FrameInputs.SunDir)} has={FrameInputs.HasSun}");
        // The engine's OWN area uniforms: renderer state rather than scene memory.
        P($"engine.area {FrameRead.EngineAreaTerms()}");
        KeyholeTerms(P);
        // The AREA's own palette, the game-layer source of the diffuse term: what the derived value above is
        // checked against.
        CNWCArea dbg = SceneInputs.CurrentArea();
        // A null area scene and a live facade are different faults, so both fog words are printed.
        if (!dbg.IsNull)
        {
            Scene asc = dbg.Scene;
            P($"area.scene={dbg.Scene.Ptr:x} fogEnable={(asc.IsNull ? -1 : asc.FogEnable)} "
            + $"start={(asc.IsNull ? 0f : asc.FogStart):F3} end={(asc.IsNull ? 0f : asc.FogEnd):F3}");
        }
        if (!dbg.IsNull)
            P($"area.palette night={dbg.IsNight} dayDif={dbg.DayDiffuse[0]:F3},{dbg.DayDiffuse[1]:F3},{dbg.DayDiffuse[2]:F3} "
            + $"nightDif={dbg.NightDiffuse[0]:F3},{dbg.NightDiffuse[1]:F3},{dbg.NightDiffuse[2]:F3} "
            + $"dayAmb={dbg.DayAmbient[0]:F3},{dbg.DayAmbient[1]:F3},{dbg.DayAmbient[2]:F3} "
            + $"nightAmb={dbg.NightAmbient[0]:F3},{dbg.NightAmbient[1]:F3},{dbg.NightAmbient[2]:F3} "
            + $"nightFog={dbg.NightFog[0]:F3},{dbg.NightFog[1]:F3},{dbg.NightFog[2]:F3}/{dbg.NightFogAmount} "
            + $"dayFog={dbg.DayFog[0]:F3},{dbg.DayFog[1]:F3},{dbg.DayFog[2]:F3}/{dbg.DayFogAmount}");
        P($"fi.fog={FrameInputs.FogOn} start={FrameInputs.FogStart:F3} end={FrameInputs.FogEnd:F3} col={F3(FrameInputs.FogColor)}");
        P($"fi.interior={FrameInputs.Interior} focus={F3(FrameInputs.Focus)} has={FrameInputs.HasFocus}");
        P("follow." + DbFollowDump());
        ref Target t = ref _tgt.Pass;
        P($"target.clear={t.Clear0:F4},{t.Clear1:F4},{t.Clear2:F4},{t.Clear3:F4} srgb={t.Srgb}");
        P($"target.vp={t.Vp0},{t.Vp1},{t.Vp2},{t.Vp3}");

        // ---- (3) the light list, as the cluster pass receives it ----
        P($"lights.area={FrameInputs.LightCount} local={FrameInputs.LocalLightCount} withCube={FrameInputs.LightsWithCube}");
        int ln = Math.Min(FrameInputs.LightCount, 12);
        for (int i = 0; i < ln; i++)
        {
            Vector4 pr = FrameInputs.AreaLightPosRange[i];
            Vector3 c = FrameInputs.AreaLightColor[i];
            P($"light[{i}] pos={pr.X:F2},{pr.Y:F2},{pr.Z:F2} r={pr.W:F2} rgb={c.X:F3},{c.Y:F3},{c.Z:F3} "
              + $"amb={FrameInputs.AreaLightAmbient[i]} static={FrameInputs.AreaLightStatic[i]}");
        }

        // ---- (4) the five parts NEAREST THE PLAYER, batched top-K selection in Rust (NaN-safe) ----
        Vector3 anchor = Rt.Ptr != 0 ? Rt.PlayerPos : _eyePos;
        EnsureDiffScratch(Math.Max(_orderCount, Math.Max(_ownCount, _stageRouted)));
        int cand = 0;
        for (int k = 0; k < _orderCount; k++)
        {
            int i = _order[k];
            if (_oTri[i] == IntPtr.Zero) continue;
            float dx = _oBx[i] - anchor.X, dy = _oBy[i] - anchor.Y, dz = _oBz[i] - anchor.Z;
            _diffScratch.Indices[cand] = i;
            _diffScratch.Keys[cand] = dx * dx + dy * dy + dz * dz;
            cand++;
        }
        Span<int> pick = stackalloc int[SampleParts];
        Span<float> key = stackalloc float[SampleParts];
        int n = RustHost.P19AsyncFrameDiffSelectTopK(
            _diffScratch.Keys.AsSpan(0, cand), _diffScratch.Indices.AsSpan(0, cand), SampleParts, pick, key);
        P($"parts.ordered={_orderCount} sampled={n}");
        for (int s = 0; s < n; s++)
        {
            int i = pick[s];
            ref DrawRecordBlock r = ref _dData[i];
            Matrix4x4 mm = r.Model;
            P($"part[{s}] at={mm.M41:F2},{mm.M42:F2},{mm.M43:F2} cls={_oCls[i]} lit={_oLit[i]} "
              + $"slots={_oSlots[i]} feat={r.FeatX:F1},{r.FeatY:F1},{r.FeatZ:F1},{r.FeatW:F1}");
            P($"part[{s}] amb={r.AmbR:F3},{r.AmbG:F3},{r.AmbB:F3},{r.AmbW:F3} dif={r.DifR:F3},{r.DifG:F3},{r.DifB:F3},{r.DifW:F3}");
            P($"part[{s}] emi={r.EmiR:F3},{r.EmiG:F3},{r.EmiB:F3},{r.EmiW:F1} rot={r.Cos:F3},{r.Sin:F3},{r.Dissolve:F3},{r.Alpha:F3}");
            P($"part[{s}] pbr={r.PbrR:F3},{r.PbrG:F3},{r.PbrB:F3},{r.Slots:F1} spc={r.PbrX:F3},{r.PbrY:F3},{r.PbrZ:F3},{r.PbrW:F3}");
            P($"part[{s}] ext={r.Ext.Ext0.X:F3},{r.Ext.Ext0.Y:F3},{r.Ext.Ext0.Z:F3},{r.Ext.Ext0.W:F3} "
              + $"hidden={r.Ext.Ext2.W:F3} tid={_recTid[i]} slotmask={_recSlotMask[i]}");
            ref Sphere sp = ref _dSph[i];
            P($"part[{s}] sphere={sp.Center.X:F2},{sp.Center.Y:F2},{sp.Center.Z:F2},r={sp.Radius:F2} "
              + $"count={_dCount[i]} base={_dBase[i]} off={(long)_dOff[i]}");
        }

        // ---- (5) the BLENDED population, named ----
        int bcand = 0;
        for (int i = 0; i < _ownCount; i++)
        {
            if (_oTri[i] == IntPtr.Zero || _oCls[i] != (int)AlloyClass.Blended || _dCount[i] <= 0) continue;
            float dx = _oBx[i] - anchor.X, dy = _oBy[i] - anchor.Y, dz = _oBz[i] - anchor.Z;
            _diffScratch.Indices[bcand] = i;
            _diffScratch.Keys[bcand] = dx * dx + dy * dy + dz * dz;
            bcand++;
        }
        Span<int> bpick = stackalloc int[BlendSample];
        Span<float> bkey = stackalloc float[BlendSample];
        int bn = RustHost.P19AsyncFrameDiffSelectTopK(
            _diffScratch.Keys.AsSpan(0, bcand), _diffScratch.Indices.AsSpan(0, bcand), BlendSample, bpick, bkey);
        for (int s = 0; s < bn; s++)
        {
            int i = bpick[s];
            int dbp = _oDbPart[i];
            string node = dbp >= 0
                ? Db.PartTree.NameOf(dbp)
                : (_oNode[i] == IntPtr.Zero ? "" : new MdlNode(_oNode[i]).NameText ?? "");
            string model = "", tex = "";
            if (dbp >= 0)
            {
                Db.DbId po = Db.SceneDb.PartObj[dbp];
                if (Db.SceneDb.Objects.Valid(po)) model = Db.SceneDb.ObjSeamModelName[po.Index];
                int rec = Db.SceneDb.PartRecipe[dbp];
                Mdl.MeshDef? md = rec >= 0 ? Db.DrawRecipe.Mesh(rec) : null;
                if (md != null) tex = md.Textures[0];
            }
            ref DrawRecordBlock r = ref _dData[i];
            Matrix4x4 mm = r.Model;
            P($"blend[{s}] node='{node}' model='{model}' tex0='{tex}' at={mm.M41:F2},{mm.M42:F2},{mm.M43:F2} "
              + $"cls={_oCls[i]} lit={_oLit[i]} nocull={_oNoCull[i]} src={_oSrc[i]} dst={_oDst[i]} wash={_oWash[i]}");
            P($"blend[{s}] amb={r.AmbR:F3},{r.AmbG:F3},{r.AmbB:F3},{r.AmbW:F3} dif={r.DifR:F3},{r.DifG:F3},{r.DifB:F3},{r.DifW:F3}");
            P($"blend[{s}] emi={r.EmiR:F3},{r.EmiG:F3},{r.EmiB:F3},{r.EmiW:F1} rot={r.Cos:F3},{r.Sin:F3},{r.Dissolve:F3},{r.Alpha:F3} "
              + $"feat={r.FeatX:F1},{r.FeatY:F1},{r.FeatZ:F1},{r.FeatW:F1}");
            P($"blend[{s}] tid={_recTid[i]} slotmask={_recSlotMask[i]} count={_dCount[i]}");
        }
        P($"blend.count={bn}");
        KeyholeColumn(P);
        P("end");
    }

    /// <summary>Parts sampled per dump. Enough to see a pattern, few enough to read.</summary>
    private const int SampleParts = 5;

    /// <summary>Blended parts sampled per dump, nearest the player. The population the invisible-helper
    /// questions live in is larger than the opaque sample needs to be.</summary>
    private const int BlendSample = 16;

    /// <summary>Parts reported down the centre ray. The roof is one of the first few.</summary>
    private const int KhProbe = 6;

    /// <summary>What the screen centre is looking at, and whether the keyhole would cut it: the staged parts
    /// the centre ray pierces, nearest first, evaluated on the CPU in NaN/div0-hardened Rust.</summary>
    private static void KeyholeColumn(Action<string> P)
    {
        ShaderExposedRuntimeData rt = Rt;
        if (rt.Ptr == 0 || _shaderConstF == null) { P("khcol: no runtime block or shader constants"); return; }
        ref readonly AlloyView v = ref AlloyCamera.WorldView;
        if (!Matrix4x4.Invert(v.View, out Matrix4x4 camToWorld)) { P("khcol: the view is not invertible"); return; }
        var fwd = Vector3.Normalize(new Vector3(-camToWorld.M31, -camToWorld.M32, -camToWorld.M33));
        Vector3 eye = _eyePos;
        float diaA = _shaderConstF[KeyholeDiaA], diaB = _shaderConstF[KeyholeDiaB];
        EnsureDiffScratch(_stageRouted);
        int hcand = 0;
        for (int k = 0; k < _stageRouted; k++)
        {
            int i = _pass[k];
            if (_pkVerdict[k] != Staged || _dCount[i] <= 0) continue;
            if (!CentreRayHits(eye, fwd, i, out float t)) continue;
            _diffScratch.Indices[hcand] = k;
            _diffScratch.Keys[hcand] = t;
            hcand++;
        }
        Span<int> pick = stackalloc int[KhProbe];
        Span<float> key = stackalloc float[KhProbe];
        int n = RustHost.P19AsyncFrameDiffSelectTopK(
            _diffScratch.Keys.AsSpan(0, hcand), _diffScratch.Indices.AsSpan(0, hcand), KhProbe, pick, key);
        P($"khcol: eye={F3(eye)} fwd={F3(fwd)} hits={n} of {_stageRouted} routed");
        for (int s = 0; s < n; s++)
        {
            int k = pick[s], i = _pass[k];
            float t = key[s];
            ref Box b = ref _oBox[i];
            ref DrawRecordBlock r = ref _dData[i];
            string node = _oDbPart[i] >= 0
                ? Db.PartTree.NameOf(_oDbPart[i])
                : (_oNode[i] == IntPtr.Zero ? "" : new MdlNode(_oNode[i]).NameText ?? "");
            RustFrameDiffKeyholeProbeOut kp = RustHost.P19AsyncFrameDiffKeyholeProbe(
                t, rt.CamDist, rt.CamPitch, diaA, diaB, eye.Z, fwd.Z, rt.PlayerPos.Z, r.Dissolve);
            string verdictText = kp.Verdict switch
            {
                RustHost.P19KhVerdictPunch => "PUNCH",
                RustHost.P19KhVerdictNotEnabled => "not enabled",
                RustHost.P19KhVerdictOffGeZero => "off >= 0",
                RustHost.P19KhVerdictFloorClamp => "floor clamp",
                _ => "level below 0,3",
            };
            P($"khcol[{s}] depth={t:F2} slot={i} dbpart={_oDbPart[i]} node='{node}' cls={_oCls[i]} "
            + $"lit={_oLit[i]} dis={_pkDis[k]} rec.dissolve={r.Dissolve:F2} tid={_recTid[i]} "
            + $"feat={r.FeatX:F1},{r.FeatY:F1} box=({b.Min.X:F1},{b.Min.Y:F1},{b.Min.Z:F1})..({b.Max.X:F1},{b.Max.Y:F1},{b.Max.Z:F1})");
            P($"khcol[{s}] off={kp.Off:F2} r={kp.Rad:F3} worldZ={kp.WorldZ:F2} floorTerm={kp.FloorTerm:F2} "
            + $"lvl={kp.Lvl:F3} -> {verdictText}");
        }
    }

    /// <summary>Does the centre ray pierce this slot's world box, and at what distance? NaN/Inf-guarded slab test.</summary>
    private static bool CentreRayHits(Vector3 eye, Vector3 fwd, int i, out float t)
    {
        ref Box b = ref _oBox[i];
        return RustHost.P19AsyncFrameDiffCentreRayAabb(
            eye.X, eye.Y, eye.Z, fwd.X, fwd.Y, fwd.Z,
            b.Min.X, b.Min.Y, b.Min.Z, b.Max.X, b.Max.Y, b.Max.Z, out t);
    }

    private static string F3(Vector3 v) => $"{v.X:F3},{v.Y:F3},{v.Z:F3}";

    private static void Mat(string name, in Matrix4x4 m)
    {
        _log?.Always($"[framediff] {name}=[{m.M11:F4},{m.M12:F4},{m.M13:F4},{m.M14:F4}]"
                   + $"[{m.M21:F4},{m.M22:F4},{m.M23:F4},{m.M24:F4}]"
                   + $"[{m.M31:F4},{m.M32:F4},{m.M33:F4},{m.M34:F4}]"
                   + $"[{m.M41:F4},{m.M42:F4},{m.M43:F4},{m.M44:F4}]");
    }
}
