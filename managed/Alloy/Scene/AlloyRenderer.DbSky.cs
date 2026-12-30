using CX.Engine;
using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary><b><c>StageSky</c> for the scene database.</b> A sky object carries <see cref="ObjFlag.Sky"/> and
/// so is never in the ordinary draw; this stages it out of <see cref="DbSky.Roles"/> and the sky objects' own
/// part ranges -- one draw record per part with the composed model matrix and the role's alpha in
/// <c>rot.w</c>, the fog tint branch, and all-owned-or-none so a refusal leaves no hole in the sky.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Sky parts refused for want of a resident arena range, and roles refused whole. Counted
    /// rather than logged per frame: the sky restages every pass.</summary>
    private static int _dbSkyNoRange, _dbSkyRefused, _dbSkyRoles, _dbSkyStaged;

    /// <summary>The sky, staged from the scene database. Returns with <see cref="_skyN"/> at 0 (and the draw
    /// cursor rewound) for a scene that draws no sky, which is an interior and not a failure.</summary>
    private static void StageDbSky(DbId scene)
    {
        _skyN = 0; _skyFirst = _drawN;
        if (SkyBox.Disabled || !SceneDb.Scenes.Valid(scene)) { SceneFog.EndSky(); return; }
        Span<DbSky.Role> roles = stackalloc DbSky.Role[DbSky.MaxRoles];
        int nr = DbSky.Roles(scene, roles);
        _dbSkyRoles = nr;
        NoteSkyState(scene, nr);
        // The dome is parked at the scene focus, exactly as Scene::RenderSkyBoxes @0x466910 parks it: the
        // object's own placement is wherever it was created, and the engine path corrects for that the same
        // way (SkyBox.Capture: pos += SkyPos - Gob.Position).
        Vector3 focus = SceneDb.SceneFocus[scene.Index];
        // The CX sky engine, when it is on (SkyEngine.On: the switch, the server's driver, the failure latch -- all
        // Rust's) and all of it is made, replaces every dome role but the fog-tinted band with one draw of its own program
        // over the whole view: the area's dome only says there is a sky, and one open at the top leaves no hole in the
        // engine's. The engine is the whole sky, cross-fades included, so the later roles sit out. Off, it is this loop
        // exactly as it was, and the edge from on to off gives the engine's images back.
        bool engineDrew = SkyStage.EngineDraws;
        // the looks follow the resource set: a module's cx_skylooks.2da read on the frame its content arrives
        SkyEngine.SyncLooks();
        bool engine = SkyEngine.On;
        if (SkyEngine.Edge(engine, out bool wentOff) && wentOff) SkyStage.RetireEngine();
        bool engineStaged = false, stoodIn = false;
        for (int r = 0; r < nr; r++)
        {
            DbId obj = roles[r].Obj;
            if (!SceneDb.Objects.Valid(obj) || !SceneDb.ObjVisible[obj.Index]) { _dbSkyRefused++; continue; }
            int o = obj.Index;
            bool tinted = (SceneDb.ObjFlags[o] & ObjFlag.FogTint) != 0;
            if (engine && !tinted)
            {
                if (engineStaged) continue;
                uint engineProg = SkyStage.EngineProgram();
                if (engineProg != 0)
                {
                    if (!StageSkyCover(engineProg, obj)) { _dbSkyRefused++; _drawN = _skyFirst; _skyN = 0; SceneFog.EndSky(); return; }
                    engineStaged = true;
                    continue;
                }
                // it is still being made, or cannot run (said once, latched): this role and every later one draw as the
                // area has them
                engine = false;
            }
            Vector3 park = RustHost.P19SceneSkyParkOffset(focus, SceneDb.ObjPos[o]);
            int first = SceneDb.ObjPartFirst[o], count = SceneDb.ObjPartCount[o];
            // while a server's own stages are not all made every part of the area's dome draws plainly, and feeds the fog; then they
            // take it over whole
            bool waits = SkyWaits(first, count, in roles[r]);
            stoodIn |= waits;
            int staged = 0;
            for (int p = first; p < first + count; p++)
            {
                if ((uint)p >= SceneDb.MaxParts || !SceneDb.Parts.LiveAt(p)) continue;
                if (!SceneDb.PartEnabled[p]) continue;
                int recipe = SceneDb.PartRecipe[p];
                if (recipe < 0) continue;
                if (_drawN >= MaxOwned || _skyN >= MaxSkyDraws) { staged = -1; break; }
                int skyRange = DrawRecipe.Range(recipe);
                if (!MeshArena.Draw(skyRange, 0, out int baseVertex,
                                    out nint off, out int idxCount, out _) || idxCount <= 0)
                { _dbSkyNoRange++; staged = -1; break; }
                // A material naming its own shader stage(s) (a content sky) is hosted; a stage that will not build
                // refuses the sky rather than drawing a bare dome.
                MtrDef? mtr = SceneDb.PartMtr[p];
                uint prog = SkyProgram(mtr, draws: !waits);
                if (prog == uint.MaxValue) { staged = -1; break; }
                TexId id0 = DbTexOf(p, recipe, 0);
                uint texName = 0;
                if (id0.Value != 0) TexRegistry.TryResident(id0, out texName, out _);
                bool fogged = tinted;
                if (waits && prog != 0)
                {
                    prog = 0;
                    // with no picture of its own the dome is the colour the fogged ground meets it in
                    if (texName == 0 || !SkyPictured(mtr!)) { texName = (uint)OwnedTextures.StandInTid(StandIn.White); fogged = true; }
                }
                if (texName == 0 && (prog == 0 || (id0.Value != 0 && TexRegistry.StateOf(id0) == TexState.Loading)))
                { staged = -1; break; }

                int srec = RustHost.P19SceneSkyRecordSlot(_recOwnCap, _skyN);
                if (srec < 0) { staged = -1; break; }
                int n = _drawN;
                CullPass.Pack(ref _dSrc[n], idxCount, off, baseVertex, srec, 0, 0);
                // The sky's records live in the reserved block above the ownership slots, restaged every pass.
                _dSlot[n] = srec;
                ref DrawRecordBlock rec = ref _dData[srec];
                Matrix4x4 m = SceneDb.PartWorld[p];
                m.M41 += park.X; m.M42 += park.Y; m.M43 += park.Z;
                rec.Model = m;
                // identity texture rotation, no dissolve, the role's alpha; neutral white material terms.
                ref Vector3 tint = ref _skTint[_skyN];
                if (fogged) { fixed (float* t = &tint.X) SceneFog.SkyfadeTint(t); }
                else
                {
                    tint = Vector3.One;
                    // the dome feeds the fog its sky colour; the fog-tinted band must not (it is the fog), and
                    // neither may a hosted stage's diffuse -- fst_sky's is a night moon mask
                    if (prog == 0) SceneFog.NoteSkyDb(id0, roles[r].Alpha);
                }
                rec.Cos = 1f; rec.Sin = 0f; rec.Dissolve = 0f;
                rec.Alpha = tinted ? 1f : roles[r].Alpha;
                rec.AmbR = 1f; rec.AmbG = 1f; rec.AmbB = 1f; rec.AmbW = 0f;
                rec.DifR = 1f; rec.DifG = 1f; rec.DifB = 1f; rec.DifW = 0f;
                rec.EmiR = 0f; rec.EmiG = 0f; rec.EmiB = 0f; rec.EmiW = 0f;
                rec.PbrR = 0f; rec.PbrG = 0f; rec.PbrB = 0f;
                rec.PbrX = 0f; rec.PbrY = 0f; rec.PbrZ = 0f; rec.PbrW = 0f;
                rec.FeatX = 0f; rec.FeatY = -1f; rec.FeatZ = -1f;
                rec.FeatW = DrawRecordBlock.EncodeFeatW(dangly: false, uvSets: MeshArena.CarriesUvSets(MeshArena.PubFormat(skyRange)));
                ref SkyTexUnits tex = ref _skTex[_skyN];
                Span<uint> unitNames = stackalloc uint[MaxEngTex];
                unitNames[0] = texName;
                tex[0] = (int)texName;
                ref TexHandles hh = ref _dTexH[srec];
                bool texMoved = hh[0] != texName;
                hh[0] = texName;
                // Every unit the stage could declare, 0 included: an unbound unit samples black under the
                // engine, never a neighbour's texture.
                for (int k = 1; k < MaxEngTex; k++)
                {
                    TexId id = prog != 0 ? DbTexOf(p, recipe, DrawRecipe.SlotOfUnit(k)) : default;
                    uint name = 0;
                    if (id.Value != 0) TexRegistry.TryResident(id, out name, out _);
                    if (name == 0 && id.Value != 0 && TexRegistry.StateOf(id) == TexState.Loading) { staged = -1; break; }
                    unitNames[k] = name;
                    tex[k] = (int)name;
                    if (k <= 6 && hh[k] != name) { hh[k] = name; texMoved = true; }
                }
                if (staged < 0) break;
                if (hh[7] != 0) { hh[7] = 0; texMoved = true; }
                RustSceneSkyMasksOut skyMasks = RustHost.P19SceneSkyUnitMasks(unitNames, _recOwnCap, _skyN);
                int texMask = skyMasks.TexMask;
                rec.Slots = skyMasks.PbrMask;
                if (texMoved) _texHDirty = true;
                MarkRecordDirty(srec);
                _skFmt[_skyN] = (int)MeshArena.FormatOf(DrawRecipe.Range(recipe));
                _skMode[_skyN] = EngineTokens.TRIANGLES;   // gl-ok: an enum value staged for the pass, no call
                _skSrc[_skyN] = roles[r].Src;
                _skDst[_skyN] = roles[r].Dst;
                _skAlpha[_skyN] = rec.Alpha;
                _skProg[_skyN] = prog;
                _skTexMask[_skyN] = texMask;
                _skMtr[_skyN] = mtr;
                _skObj[_skyN] = obj.Value;
                _skyN++; _drawN = n + 1; staged++;
            }
            // All-owned-or-none, as the engine path is: a role that cannot stage every one of its
            // parts would leave a permanent hole in the sky, so the whole sky sits the frame out.
            if (staged <= 0)
            { _dbSkyRefused++; _drawN = _skyFirst; _skyN = 0; SceneFog.EndSky(); return; }
        }
        _dbSkyStaged = _skyN;
        // another sky draws than did: the environment probe takes it in, from its first face on, the cube it has standing until then
        if (SkyStage.EngineDraws != engineDrew || _vkSky.StoodIn && !stoodIn)
        {
            _probeDome = false;
            _vkProbe.SliceFace = -1;
        }
        _vkSky.StoodIn = stoodIn;
        SceneFog.EndSky();
    }

    /// <summary>Does a server's stage on one of a sky object's parts wait for something: a pass, its program, a pipeline, a texture? All
    /// of them are asked for side by side.</summary>
    private static bool SkyWaits(int first, int count, in DbSky.Role role)
    {
        bool waits = false;
        for (int p = first; p < first + count; p++)
        {
            if ((uint)p >= SceneDb.MaxParts || !SceneDb.Parts.LiveAt(p) || !SceneDb.PartEnabled[p]) continue;
            int recipe = SceneDb.PartRecipe[p];
            if (recipe < 0) continue;
            uint prog = SkyProgram(SceneDb.PartMtr[p], draws: false);
            if (prog is 0 or uint.MaxValue) continue;
            waits |= !SkyTexturesIn(p, recipe);
            if (!SkyStage.Made(prog)) waits |= !SkyStage.Make(prog, (int)MeshArena.FormatOf(DrawRecipe.Range(recipe)), role.Src, role.Dst);
        }
        return waits;
    }

    /// <summary>Has every texture that a hosted stage could read on sky part <paramref name="p"/> landed, or failed?</summary>
    private static bool SkyTexturesIn(int p, int recipe)
    {
        for (int k = 0; k < MaxEngTex; k++)
        {
            TexId id = DbTexOf(p, recipe, DrawRecipe.SlotOfUnit(k));
            if (!TexRegistry.Resident(id) && TexRegistry.StateOf(id) == TexState.Loading) return false;
        }
        return true;
    }

    /// <summary>Is a hosted part's first texture a picture that the plain dome can wear? The mesh's own is, which the .mtr names by its
    /// own name or not at all; any other is the stage's to read, and may be a table or a mask.</summary>
    private static bool SkyPictured(MtrDef mtr)
        => mtr.Textures[0].Length == 0 || mtr.Textures[0].Equals("null", StringComparison.OrdinalIgnoreCase)
        || mtr.Textures[0].Equals(mtr.Name, StringComparison.OrdinalIgnoreCase);

    /// <summary>The sky engine's one draw, <paramref name="prog"/> over the whole view for sky object <paramref name="obj"/>: no
    /// mesh, texture or material of the dome's, so nothing of the area's model has to have arrived. It takes a slot of the
    /// draw list as a dome's part does and leaves it empty. False when the lists are full.</summary>
    private static bool StageSkyCover(uint prog, DbId obj)
    {
        if (_drawN >= MaxOwned || _skyN >= MaxSkyDraws) return false;
        int srec = RustHost.P19SceneSkyRecordSlot(_recOwnCap, _skyN);
        if (srec < 0) return false;
        CullPass.Pack(ref _dSrc[_drawN], 0, 0, 0, srec, 0, 0);
        _dSlot[_drawN] = srec;
        _skFmt[_skyN] = SkyCoverFmt;
        // it replaces what is under it, whichever role it stands in for
        _skSrc[_skyN] = DbSky.BlendSrcAlpha;
        _skDst[_skyN] = DbSky.BlendZero;
        _skTint[_skyN] = Vector3.One;
        _skAlpha[_skyN] = 1f;
        _skProg[_skyN] = prog;
        _skTex[_skyN] = default;
        _skTexMask[_skyN] = 0;
        _skMtr[_skyN] = null;
        _skObj[_skyN] = obj.Value;
        _skyN++;
        _drawN++;
        return true;
    }

    /// <summary>The hosted program for a sky part's material: 0 for the plain unlit stage (no custom stage),
    /// <see cref="uint.MaxValue"/> for a custom stage pair that did not build. <paramref name="draws"/> as
    /// <see cref="SkyStage.Program"/>'s.</summary>
    private static uint SkyProgram(MtrDef? mtr, bool draws)
    {
        if (mtr == null || (mtr.ShaderVs.Length == 0 && mtr.ShaderFs.Length == 0)) return 0;
        uint prog = SkyStage.Program(mtr.ShaderVs, mtr.ShaderFs, draws);
        return prog != 0 ? prog : uint.MaxValue;
    }

    /// <summary>What the scene's four sky slots hold, once per scene. A sky that never draws is either a
    /// scene the game gave no sky (an interior) or one whose slots are set and whose roles refuse, and the
    /// two are indistinguishable from the count alone.</summary>
    private static void NoteSkyState(DbId scene, int roles)
    {
        int i = scene.Index;
        int valid = 0;
        for (int k = 0; k < 4; k++) if (SceneDb.Objects.Valid(SceneDb.SceneSky(scene, k))) valid++;
        // Latched on the STATE, not on the scene: a scene is handed its sky after the first frame it draws,
        // and a line said once per scene would have reported every area as skyless.
        long state = RustHost.P19SceneSkyStateKey(scene.Value, valid, roles, SceneDb.SceneSkyOff[i]);
        if (state == _dbSkySaid) return;
        _dbSkySaid = state;
        _log?.Info($"AlloyRenderer: [db sky] scene {scene.Value}: {roles} role(s), {valid} of 4 slots set, "
                 + $"off={SceneDb.SceneSkyOff[i]} cur={SceneDb.SceneSkyCur[i]} want={SceneDb.SceneSkyDesired[i]} "
                 + $"t={SceneDb.SceneSkyT[i]:F2} fade={SceneDb.Objects.Valid(SceneDb.SceneSkyFade[i])}");
    }

    private static long _dbSkySaid = -1;

    /// <summary>The scene last staged offered a sky (a dome role): false is an interior, which photo mode's Sky tab
    /// says rather than showing controls that could not draw.</summary>
    internal static bool SceneHasSky => _dbSkyRoles > 0;

    /// <summary>The DB sky's clause on the period line: what the scene offered and what reached the pass.
    /// "0 roles" is an interior; roles with nothing staged is a refusal with a reason beside it.</summary>
    internal static string DbSkyNote()
        => $"dbsky: {_dbSkyRoles} role(s), {_dbSkyStaged} draw(s)"
         + (_dbSkyNoRange > 0 ? $", {_dbSkyNoRange} with no arena range" : "")
         + (_dbSkyRefused > 0 ? $", {_dbSkyRefused} refused" : "");
}
