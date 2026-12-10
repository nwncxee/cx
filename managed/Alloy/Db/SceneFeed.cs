using System;
using System.Numerics;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The SOURCE for the area settings Alloy reads -- fog, the blind lights, the highlight list and the
/// area wind -- over <see cref="SceneDb"/>'s scene columns, plus the <see cref="TickFromView"/> that fills
/// <see cref="FrameInputs"/> from a published view. Nothing here reads engine memory.</summary>
public static class SceneFeed
{
    private static ExtenderLog? _log;

    internal static void Attach(ExtenderLog log) => _log = log;

    // ---- change notices (called from the slots) ------------------------------------------------------

    internal static void FogChanged(DbId s) => SceneDb.TouchScene(s, Dirty.Material);
    internal static void SkyChanged(DbId s) => SceneDb.TouchScene(s, Dirty.Visible);
    internal static void HighlightChanged(DbId s) => SceneDb.TouchScene(s, Dirty.Material);

    private static bool Ok(DbId s) => SceneDb.Scenes.Valid(s);

    // ---- the inputs themselves ----------------------------------------------------------------------

    /// <summary>The session's blind-lights object (<see cref="SceneDb.BlindLights"/>): it holds for every scene.</summary>
    public static DbId BlindLights => SceneDb.BlindLights;
    public static string HighlightTexture(DbId s) => Ok(s) ? SceneDb.SceneHighlightTex[s.Index] : "";

    public static int HighlightCount(DbId s) => Ok(s) ? SceneDb.SceneHighlights[s.Index]?.Count ?? 0 : 0;

    /// <summary>Highlight entry <paramref name="k"/>: the object and its colour.</summary>
    public static bool HighlightAt(DbId s, int k, out DbId obj, out Vector3 colour)
    {
        obj = default; colour = Vector3.One;
        DbList? hl = Ok(s) ? SceneDb.SceneHighlights[s.Index] : null;
        if (hl == null || (uint)k >= (uint)hl.Count) return false;
        obj = hl[k];
        Vector4 a = hl.Aux(k);
        colour = new Vector3(a.X, a.Y, a.Z);
        return true;
    }

    /// <summary>Zero-distance stand-in, reachless-light falloff and fallback range from
    /// <c>LightManager::GetEmitterLighting</c> @0x5c1970.</summary>
    private const float ZeroDistance = 1e-6f, PointAtten = 0.9999f, PointRange = 0.01f;
    /// <summary>Maximum composed-child hops walked when matching an excluded object's part tree.</summary>
    private const int MaxComposedHops = 8;

    /// <summary>The light reaching <paramref name="scene"/>'s focus (<see cref="SceneDb.SceneFocus"/>) --
    /// <c>Scene::GetLightingValueAtFocus</c>'s answer, ported from <c>LightManager::GetEmitterLighting</c>
    /// @0x5c1970: every live local light except those belonging to <paramref name="exclude"/> attenuated
    /// linearly over its reach, plus the area directional ambient and diffuse back in display space, clamped to
    /// 1 per channel. <paramref name="exclude"/> may be null (e.g. when the player has no active creature
    /// light); a non-world scene returns its <see cref="SceneDb.SceneAmbient"/> without sampling the world rig.</summary>
    public static Vector3 LightingAt(DbId scene, DbId exclude)
    {
        if (!Ok(scene)) return Vector3.Zero;
        if (!SceneDb.SceneIsWorld[scene.Index]) return SceneDb.SceneAmbient[scene.Index];
        if (FrameInputs.LightScene != 0 && FrameInputs.LightScene != scene.Value)
            return SceneDb.SceneAmbient[scene.Index];

        Vector3 focus = SceneDb.SceneFocus[scene.Index];
        bool hasExclude = SceneDb.Objects.Valid(exclude);
        int n = Math.Min(FrameInputs.LiveLightCount, FrameInputs.LightCount);
        Vector4[] posRange = FrameInputs.AreaLightPosRange;
        Vector3[] colour = FrameInputs.AreaLightColor;
        IntPtr[] ids = FrameInputs.AreaLightId;

        Vector3 c = Vector3.Zero;
        for (int k = 0; k < n; k++)
        {
            if (hasExclude && OwnedBy(LightOwner(ids[k]), exclude)) continue;
            Vector4 pr = posRange[k];
            float dx = pr.X - focus.X, dy = pr.Y - focus.Y, dz = pr.Z - focus.Z;
            float d = MathF.Sqrt(dx * dx + dy * dy + dz * dz);
            float r = pr.W, a;
            if (d == 0f)
            {
                if (r != 0f) { a = 1f - ZeroDistance / r; if (a < 0f) continue; }
                else a = PointAtten;
            }
            else
            {
                a = 1f - d / (r != 0f ? r : PointRange);
                if (a < 0f) continue;
            }
            c += a * colour[k];
        }
        if (FrameInputs.HasAreaDiffuse) c += AsStored(FrameInputs.AreaDiffuse);
        if (FrameInputs.HasAreaAmbient) c += AsStored(FrameInputs.AreaAmbient);
        return Vector3.Min(c, Vector3.One);
    }

    /// <summary>The <see cref="SceneDb"/> object owning an <see cref="FrameInputs.AreaLightId"/> entry, or null.</summary>
    private static DbId LightOwner(IntPtr id)
    {
        long raw = (long)id;
        if (raw >= 1 && raw <= SceneDb.MaxParts)
        {
            int p = (int)(raw - 1);
            return SceneDb.Parts.LiveAt(p) ? SceneDb.PartObj[p] : default;
        }
        if (raw > SceneDb.MaxParts)
        {
            long lit = raw - (SceneDb.MaxParts + 1L);
            if ((ulong)lit < (ulong)SceneDb.Lights.Capacity && SceneDb.Lights.LiveAt((int)lit))
                return SceneDb.LitObj[(int)lit];
        }
        return default;
    }

    /// <summary>True when <paramref name="owner"/> is <paramref name="exclude"/> or a <see cref="SeamFlag.Composed"/>
    /// piece grafted into its part tree (matching <c>Gob::CollectLights</c> @0x53fa90).</summary>
    private static bool OwnedBy(DbId owner, DbId exclude)
    {
        DbId cur = owner;
        for (int hop = 0; hop <= MaxComposedHops && SceneDb.Objects.Valid(cur); hop++)
        {
            if (cur.Value == exclude.Value) return true;
            int i = cur.Index;
            if ((SceneDb.ObjSeamFlags[i] & (uint)SeamFlag.Composed) == 0) return false;
            DbId next = SceneDb.ObjAttachTo[i];
            if (next.IsNull || next.Value == cur.Value) return false;
            cur = next;
        }
        return false;
    }

    /// <summary>Invert <see cref="AlloyLights.SrgbGamma"/> back to display space, matching <c>LightManager</c>'s
    /// authored directional colours.</summary>
    private static Vector3 AsStored(Vector3 linear)
    {
        const float inv = 1f / AlloyLights.SrgbGamma;
        return new Vector3(MathF.Pow(MathF.Max(linear.X, 0f), inv),
                           MathF.Pow(MathF.Max(linear.Y, 0f), inv),
                           MathF.Pow(MathF.Max(linear.Z, 0f), inv));
    }

    /// <summary>The same fill from a published <c>RenderSnapshot.ViewRec</c>: the camera AS RECORDED, since
    /// re-reading the columns would hand frame N's geometry frame N+1's camera.</summary>
    /// <param name="h">Hoisted ENGINE terms; nothing under this call reads engine memory.</param>
    internal static void TickFromView(DbId scene, DbId camera, in RenderSnapshot.ViewRec v, in FrameHoist h)
    {
        // The renderer's own view latch, from the SNAPSHOT's matrices, fed before anything else this view
        // does: DrawOwned refuses a frame with no measured world camera, terminally for the session.
        AlloyCamera.NoteDbView(in ViewOf(in v), v.World);
        if (!Ok(scene)) return;
        SceneTerms(scene, in v, in h);
        CamTerms(v.CamPos, v.CamRot, v.Fovy, v.Aspect, v.Near, v.Far, v.W, v.H, v.Perspective);
    }

    /// <summary>The area wind in the engine's shader block, as <c>GLRender::CheckAndUpdateUniformDirtyDataForFrame</c>
    /// @0x5d4e50 copies it (<c>*(currentscene+0x160)+0x20</c> into block <c>+0x28</c>). That copy runs only from
    /// <c>Scene::Render</c>, which Alloy never enters, so this does it; the game's <c>setglobalwind</c> still
    /// lands in the shell's own <c>WindManager</c>. Called at the FOLD, because it WRITES engine memory.</summary>
    private static void RuntimeWind(DbId scene)
    {
        if (AlloyRenderer.Rt.Ptr == 0) return;
        nint sc = SceneDb.SceneFacade[scene.Index];
        if (sc == 0) return;
        var wm = new WindManager(new Scene(sc).WindManager);
        if (wm.IsNull) return;
        AlloyRenderer.Rt.AreaWind = wm.BaseWind;
        AlloyWind.SyncTuning(wm.Ptr);
    }

    /// <summary>The frame's wind, on the GAME thread: every WORLD view of the published frame, so the last
    /// world view of the frame wins.</summary>
    internal static void FoldWind(RenderSnapshot.Frame f)
    {
        for (int k = 0; k < f.ViewCount; k++)
            if (f.Views[k].World && Ok(f.Views[k].Scene)) RuntimeWind(f.Views[k].Scene);
    }

    /// <summary>A snapshot view record as the renderer's own <c>AlloyView</c>. Both already hold the same
    /// facts in the same convention (row-vector <c>v * M</c>); this is the field-for-field hand-over.</summary>
    private static ref AlloyView ViewOf(in RenderSnapshot.ViewRec v)
    {
        _dbView.View = v.View; _dbView.Proj = v.Proj;
        _dbView.X = v.X; _dbView.Y = v.Y; _dbView.W = v.W; _dbView.H = v.H;
        _dbView.Aspect = v.Aspect; _dbView.Near = v.Near; _dbView.Far = v.Far; _dbView.Fovy = v.Fovy;
        _dbView.DepthNear = v.DepthNear; _dbView.DepthFar = v.DepthFar;
        _dbView.Perspective = v.Perspective;
        // A view the seam published is a view it measured: the only invalid one is a view nobody drew.
        _dbView.Valid = v.W > 0 && v.H > 0;
        return ref _dbView;
    }

    private static AlloyView _dbView;

    private static void SceneTerms(DbId scene, in RenderSnapshot.ViewRec v, in FrameHoist h)
    {
        FogTerms(scene.Index, in v, in h);
        // FrameInputs.Focus is NOT SceneDb.SceneFocus. It is the SHADOW MAP's centre, whose one writer is
        // SceneInputs.ShadowFocus, the camera-follow target. SceneFocus is the
        // Scene::SetSceneFocus column -- a different question with the same word in it. Publishing it here put
        // the cascades at the origin while the PC stood elsewhere, and it ran per VIEW, so it also overwrote
        // whatever the shadow slot had just published.
        AreaTerms(in h);
    }

    /// <summary>This view's fog into <see cref="FrameInputs"/>. The three sources -- the AREA's own scene, the
    /// scene SHELL's words, the scene columns -- are all engine or game-thread state, so the choice between
    /// them is made at the fold (<see cref="FrameHoist.FoldFog"/>); here it is copied, black under blind lights.</summary>
    private static void FogTerms(int i, in RenderSnapshot.ViewRec v, in FrameHoist h)
    {
        _fogPath = v.Fog.Path;
        FrameInputs.FogOn = v.Fog.On;
        FrameInputs.HasAreaFogAmount = v.Fog.On && v.Fog.Path == FrameHoist.ViewFog.AreaPath;
        FrameInputs.FogAmount = FrameInputs.HasAreaFogAmount ? v.Fog.Amount : 0f;
        if (v.Fog.On)
        {
            FrameInputs.FogStart = v.Fog.Start;
            FrameInputs.FogEnd = v.Fog.End;
            // Scene::DoFog @0x45f1b0's blind-lights branch
            FrameInputs.FogColor = SceneDb.BlindLights.IsNull ? v.Fog.Colour : Vector3.Zero;
        }
        FogNote(i, in h);
    }

    /// <summary>Which source the fold took: 1 the area, 2 the scene columns, 3 the scene shell.</summary>
    private static int _fogPath;
    private static readonly FogNoteState _fogSaid = new();

    /// <summary>What the last fog line said, and whether the fog has moved a whole step of the line's last digit from it:
    /// while a fade runs the engine rewrites the colour every frame, and its rounding moves a colour that is not changing.</summary>
    internal sealed class FogNoteState
    {
        private const float ColourStep = 0.001f, RangeStep = 0.1f;

        private int _path = -1;
        private bool _on, _sky;
        private Vector3 _col;
        private float _end;

        /// <summary>True, and remembered, when this fog differs from what the last line said.</summary>
        internal bool Changed(int path, bool on, Vector3 col, float end, bool sky)
        {
            if (path == _path && on == _on && sky == _sky && !Moved(end, _end, RangeStep)
                && !Moved(col.X, _col.X, ColourStep) && !Moved(col.Y, _col.Y, ColourStep) && !Moved(col.Z, _col.Z, ColourStep)) return false;
            _path = path; _on = on; _col = col; _end = end; _sky = sky;
            return true;
        }

        /// <summary>A NaN arriving or leaving counts once; a NaN staying does not repeat.</summary>
        private static bool Moved(float now, float said, float step) =>
            float.IsNaN(now) != float.IsNaN(said) || Math.Abs(now - said) >= step;
    }

    /// <summary>One line whenever the fog's source, switch, colour, far range or sky term changes, printing the area's
    /// day/night state and the engine's clear colour beside them, so a wrong fog in a player's session names its source
    /// from cx.log. Cold: a still scene compares its values and writes nothing.</summary>
    private static void FogNote(int i, in FrameHoist h)
    {
        bool on = FrameInputs.FogOn;
        Vector3 col = FrameInputs.FogColor;
        float end = FrameInputs.FogEnd;
        bool haveSky = SceneFog.TrySky(out Vector3 sky);
        if (!_fogSaid.Changed(_fogPath, on, col, end, haveSky)) return;
        float[] clr = ScreenOwner.ClearRgba;
        // the area's terms as the FOLD read them, not a fresh walk. This line runs inside the draw,
        // which may be the render thread, where CurrentArea() is a read of the game thread's memory.
        string area = !h.HaveArea ? "no area"
            : $"area night={h.Night} fog=({h.FogColour.X:F3},{h.FogColour.Y:F3},{h.FogColour.Z:F3}) amount={h.FogAmount:F0} "
            + $"scene={(h.HaveAreaScene ? "set" : "null")} range={h.AreaFogStart:F1}/{h.AreaFogEnd:F1}";
        _log?.Info($"SceneFeed: fog scene={i} path={_fogPath} on={on} col=({col.X:F3},{col.Y:F3},{col.Z:F3}) "
                   + $"start={FrameInputs.FogStart:F1} end={end:F1} | {area} | clear=({clr[0]:F3},{clr[1]:F3},{clr[2]:F3})"
                   + (haveSky ? $" | sky term ({sky.X:F3},{sky.Y:F3},{sky.Z:F3}) mix={SceneFog.SkyMix:F2}" : " | sky term OFF"));
    }

    /// <summary>The area's own flags, from the one place vanilla learns them. <c>SceneIsWorld</c> is NOT this
    /// question -- it means "the scene has a tile grid", so an outdoor area read that way loses its sun, its
    /// weather and its wetness. Interior is <c>CNWCArea</c> flags bit 0, taken off the FOLD every frame: the
    /// area is allocated before <c>LoadArea</c> fills it, so a latch on the pointer reads a zero Flags word.</summary>
    private static void AreaTerms(in FrameHoist h)
    {
        // Never latched on the area pointer: it is allocated before LoadArea fills Flags.
        if (h.Area != _areaPtr || h.Interior != _interior)
        {
            _areaPtr = h.Area; _interior = h.Interior;
            _log?.Info($"SceneFeed: area is {(_interior ? "INTERIOR -- no sun shadows" : "exterior -- sun shadows on")}");
        }
        FrameInputs.Interior = h.Interior;
        FrameInputs.Night = h.Night;
        FrameInputs.AreaPtr = h.Area;
        FrameInputs.AreaExtent = h.Extent;
        FrameInputs.ChanceLightning = h.ChanceLightning;
    }

    private static IntPtr _areaPtr;
    private static bool _interior;

    private static void CamTerms(Vector3 pos, Quaternion rot, float fovy, float aspect, float near, float far,
                                 int w, int h, bool perspective)
    {
        FrameInputs.CameraPos = pos;
        FrameInputs.CameraRot = rot;
        FrameInputs.HasCamera = true;
        FrameInputs.SceneCamPos = pos;
        FrameInputs.SceneCamFwd = FrameRead.ViewForward(rot);
        FrameInputs.CamFovy = fovy;
        FrameInputs.CamAspect = aspect;
        FrameInputs.CamNear = near;
        FrameInputs.CamFar = far;
        FrameInputs.CamViewW = w;
        FrameInputs.CamViewH = h;
        FrameInputs.HasPerspective = perspective;
        FrameInputs.SceneCamP11 = FrameRead.P11(fovy);
        FrameInputs.HasSceneCam = true;
    }
}
