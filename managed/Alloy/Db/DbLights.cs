using CX.Engine;
using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary><b>The lights of a frame</b>: the area-light terms, the local-light set and the bake's static set. The walk is Rust's
/// (<see cref="LightRig"/>); what the bake has to say of each light, the gamma of the area's own light and the frame's terms are here. A
/// light's part index is the id its rows store and compare: stable for its life, unique, and never recycled.</summary>
internal static partial class DbLights
{
    /// <summary>A light at or past this range is the engine's DIRECTIONAL pair (the area's sun and ambient),
    /// not a local light: the same test the engine walk makes, through the same layout constant.</summary>
    private static float DirectionalRange => EngineLayout.DirectionalRange;

    /// <summary>The bake as the kept rig had it.</summary>
    private sealed class BakeState
    {
        public bool Produces;
        public ulong SetHash;
        /// <summary>The bake was told of the lights that stand, has none of the others, and has <see cref="Still"/> of them.</summary>
        public bool Synced;
        public int Still;
        /// <summary><see cref="DbInputs.LightRev"/> of the last whole walk: another one now asks for the next.</summary>
        public uint Rev;

        public bool Same => Produces == LightmapBake.Produces && SetHash == LightmapBake.SetHash;
        /// <summary>The bake has all it asks for, and its set is the one the rig was walked with.</summary>
        public bool Has(nint area) => !LightmapBake.NeedsWalk(area) && Same && (!LightmapBake.Produces || LightmapBake.SetHash != 0);
    }

    private static readonly BakeState _bake = new();

    /// <summary>Gather this scene's lights into <c>FrameInputs</c>; once per world frame, before the draw.</summary>
    /// <param name="h">The frame's hoisted engine terms -- the area's VALUES, not a live <c>CNWCArea</c>, so
    /// this walk reads no engine memory.</param>
    internal static void Walk(DbId scene, in FrameHoist h)
    {
        LightRig.Pass p = Pass(scene, in h);
        LightRig.Did did;
        // a frame in which everything has to be walked in any case takes one call, any other that comes to it two
        if ((p.Flags & (LightRig.Flag.Wants | LightRig.Flag.BakeMoved)) == 0 && LightRig.Now.Rev == _bake.Rev)
        {
            int unsettled = DbInputs.FactsOfRefs();
            did = LightRig.Walk(in p);
            if (did.How == LightRig.How.Kept) return;
            if (did.How == LightRig.How.Partial)
            {
                Told(in did, in h, unsettled);
                Terms(in did, in p);
                return;
            }
            if (did.How == LightRig.How.Replayed && Replayed(in did))
            {
                Terms(in did, in p);
                return;
            }
        }
        LightRig.Now.Scene = scene.Value;   // whose blending lights the bake waits for
        bool had = _bake.Has(h.Area);
        _bake.Synced = false;
        LightmapBake.BeginWalkDb(h.Area, h.PlaceableLights);
        LightmapBake.NoteUnsettled(DbInputs.FactsOfAll());
        p.Flags |= LightRig.Flag.Whole;
        did = LightRig.Walk(in p);
        LightmapBake.CensusDynamic += did.Plain;
        LightRig.Now.Counts.Fixed = Record(in did, 0, did.Count);
        LightmapBake.EndWalk();
        _bake.Synced = had && _bake.Has(h.Area) && LightRig.Now.Refs == 0;
        (_bake.Produces, _bake.SetHash, _bake.Rev) = (LightmapBake.Produces, LightmapBake.SetHash, LightRig.Now.Rev);
        Terms(in did, in p);
    }

    private static LightRig.Pass Pass(DbId scene, in FrameHoist h)
    {
        LightRig.Flag flags = LightRig.Flag.None;
        if (h.HaveArea) flags |= LightRig.Flag.HaveArea;
        if (h.Night) flags |= LightRig.Flag.Night;
        if (_sun.AmbientSet) flags |= LightRig.Flag.SunAmbient;
        if (_sun.DiffuseSet) flags |= LightRig.Flag.SunDiffuse;
        if (LightmapBake.NeedsWalk(h.Area)) flags |= LightRig.Flag.Wants;
        if (!_bake.Same) flags |= LightRig.Flag.BakeMoved;
        if (_bake.Synced) flags |= LightRig.Flag.Synced;
        float amp = Lighting.Flicker.V;
        return new()
        {
            Ambient = h.Ambient, Diffuse = h.Diffuse, SunAmbient = _sun.Ambient, SunDiffuse = _sun.Diffuse,
            RadiusMult = h.RadiusMult, Flicker = amp, Time = amp <= 0f ? 0f : DbInputs.FlickerTime() * Lighting.FlickerSpeed.V,
            Overbright = AlloyLights.OverbrightScale, Directional = DirectionalRange,
            Scene = scene.Value, Blind = SceneFeed.BlindLights.Value, Fade = SceneInputs.FadeFrames, Flags = flags,
        };
    }

    /// <summary>The bake hears of every light of a walk that took those that stand as they were.</summary>
    private static void Told(in LightRig.Did did, in FrameHoist h, int unsettled)
    {
        bool had = _bake.Has(h.Area);
        LightmapBake.BeginWalkDb(h.Area, h.PlaceableLights);
        LightmapBake.NoteUnsettled(unsettled);
        LightmapBake.CensusDynamic += did.Plain;
        _bake.Still = Record(in did, 0, did.Still);
        int others = Record(in did, did.Still, did.Count);
        LightRig.Now.Counts.Fixed = _bake.Still + others;
        LightmapBake.EndWalk();
        if (had && others == 0 && _bake.Has(h.Area)) _bake.Synced = true;
    }

    /// <summary>The bake knows those that stand, and none of the others may be its own: false when one is, and all are to be walked.</summary>
    private static bool Replayed(in LightRig.Did did)
    {
        LightRig.Now.Counts.Fixed = _bake.Still;
        LightmapBake.CensusDynamic += did.Plain;
        if (Record(in did, 0, did.Count) != 0) return false;
        if ((did.Flags & LightRig.Has.FadeLater) != 0) LightRig.Fade(SceneInputs.FadeFrames);
        LightmapBake.EndWalk();
        return true;
    }

    /// <summary>Asks the bake of the candidates from <paramref name="first"/> to <paramref name="end"/> and writes down what it says; how many that
    /// light this frame are its own.</summary>
    private static unsafe int Record(in LightRig.Did did, int first, int end)
    {
        int own = 0;
        for (LightRig.Candidate* c = did.Candidates + first, last = did.Candidates + end; c < last; c++)
        {
            if (!LightmapBake.RecordDb(c->Id, c->Pos, c->Reach, c->Colour, ambient: false, isStatic: true, out int setIndex) || c->Row < 0) continue;
            LightRig.Fixed[c->Row] = true;
            LightRig.SetIndex[c->Row] = setIndex;
            own++;
        }
        return own;
    }

    /// <summary>The area's own light as a walk found it. An area pair that is no longer in the scene stops lighting it, but the SUN is
    /// deliberately not taken back: an interior has none, and the caster pass gates on <c>FrameInputs.Interior</c> for exactly that. The
    /// colour goes through the receiver's own gamma here (<c>AlloyLights.SrgbGamma</c>) because every consumer of
    /// <c>FrameInputs.Area*</c> expects it pre-compensated; handing it linear is a base term that looks washed out.</summary>
    private static void Terms(in LightRig.Did did, in LightRig.Pass p)
    {
        FrameInputs.Blind = p.Blind != 0;
        FrameInputs.HasAreaAmbient = (did.Flags & LightRig.Has.Ambient) != 0;
        FrameInputs.HasAreaDiffuse = (did.Flags & LightRig.Has.Diffuse) != 0;
        if (FrameInputs.HasAreaAmbient) FrameInputs.AreaAmbient = Coded(did.Ambient);
        // Blind lights fade the area pair out as well, so the grey stand-in an unread ambient gets is wrong here.
        else if (FrameInputs.Blind) (FrameInputs.AreaAmbient, FrameInputs.HasAreaAmbient) = (Vector3.Zero, true);
        if (FrameInputs.HasAreaDiffuse) (FrameInputs.AreaDiffuse, FrameInputs.AreaDiffuseDir) = (Coded(did.Diffuse), did.ToLight);
        if ((did.Flags & LightRig.Has.Sun) != 0) (FrameInputs.SunDir, FrameInputs.HasSun) = (did.Travel, true);

        static Vector3 Coded(Vector3 c) => new(MathF.Pow(c.X, AlloyLights.SrgbGamma), MathF.Pow(c.Y, AlloyLights.SrgbGamma), MathF.Pow(c.Z, AlloyLights.SrgbGamma));
    }

    /// <summary>The colour the game last set on the sun's ambient or diffuse part (<c>SunFns</c>, the seam's
    /// <c>controlpart</c>): the day/night blend and any scripted palette, which the ARE pair is only the
    /// load-time default of. Kept across areas -- the game sets it again on every day/night update.</summary>
    internal static void SunColour(bool ambient, Vector3 c)
    {
        if (ambient) (_sun.Ambient, _sun.AmbientSet) = (c, true);
        else (_sun.Diffuse, _sun.DiffuseSet) = (c, true);
    }

    /// <summary>One object and not four statics: the native compiler fails on a struct that is filled from two static vectors side by side.</summary>
    private sealed class SunState
    {
        public Vector3 Ambient, Diffuse;
        public bool AmbientSet, DiffuseSet;
    }
    private static readonly SunState _sun = new();

    /// <summary>The engine's own lit radius and colour pair (<c>GetLightAdjustedRadius</c> @0x4c0c10 and
    /// <c>GetLightAdjustedColor</c> @0x4c0b60), ported: the radius is range x intensity times the global
    /// radius multiplier, boosted by the max colour channel when that exceeds 1, and the colour divided back
    /// down by the same max -- an overbright light spends its surplus on REACH, not on hue.</summary>
    internal static void Adjust(float range, float inten, float radiusMult, ref Vector3 rgb, out float adjR)
        => RustHost.P17DbLightAdjust(range, inten, radiusMult, AlloyLights.OverbrightScale, ref rgb, out adjR);

    internal static string Stats()
    {
        ref LightRig.Counts n = ref LightRig.Now.Counts;
        return $"dblights: {LightRig.Now.Reused} frames reused, {n.Walked} walked ({n.Tile} tile, {n.Deduped} deduped), {n.Admitted} admitted "
         + $"({n.Fixed} static), {n.Skipped} skipped (hidden {n.Off}, no reach {n.NoReach}, no multiplier {n.NoStrength}, "
         + $"black {n.Black}; {n.Posed} of them posed by an animation), area amb/dif {n.Ambient}/{n.Diffuse}"
         + (FrameInputs.Blind ? " BLIND LIGHTS (one object's lights alone, no area pair, no baked pages)" : "")
         + (FrameInputs.HasAreaAmbient ? "" : " NO AREA AMBIENT")
         + (FrameInputs.HasAreaDiffuse ? "" : " NO AREA DIFFUSE");
    }

    /// <summary>Off-device: the arithmetic, the admission (blind lights included) and the area pair's published
    /// direction. A light dropped here is an unlit area, and a radius that drifted from the engine's is every
    /// lit sphere the wrong size. Oracle: hand-written expected values over a synthetic database.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DbLights.SelfCheck");
        // The fixture's hoisted terms are "no area, unit radius multiplier": off-device there is no CNWCArea
        // to read, which is also the main-menu state.
        var noArea = new FrameHoist { RadiusMult = 1f };

        // The area light arrives as console text (CNWCArea::SetGlobalLightDiffuse's own sprintf, %f format).
        check.Expect(CX.Alloy.Seam.SunFns.Parse("sun gidy_sun_diff color 0.250000 0.500000 1.000000"u8, out bool amb, out Vector3 sc)
                     == CX.Alloy.Seam.SunFns.Verdict.Colour && !amb && sc == new Vector3(0.25f, 0.5f, 1f),
                     "controlpart's sun diffuse line parses to its colour");
        check.Expect(CX.Alloy.Seam.SunFns.Parse("SUN gidy_sun_amb color 0.1 0.2 0.3"u8, out amb, out _)
                     == CX.Alloy.Seam.SunFns.Verdict.Colour && amb, "...the ambient part, case-blind as FindGob is");
        check.Expect(CX.Alloy.Seam.SunFns.Parse("lamp01 light color 1 1 1"u8, out _, out _)
                     == CX.Alloy.Seam.SunFns.Verdict.NoObject, "...and any other object answers as the engine's would");

        // A plain light: radius is range x intensity x the global multiplier, hue untouched.
        var rgb = new Vector3(0.5f, 0.6f, 0.7f);
        Adjust(10f, 2f, 1.5f, ref rgb, out float r);
        check.Expect(MathF.Abs(r - 30f) < 1e-4f, $"a plain light's radius is range x intensity x mult ({r})");
        check.Expect(rgb == new Vector3(0.5f, 0.6f, 0.7f), "...and its colour is untouched");

        // An overbright torch: the surplus goes to REACH and the hue is normalised back down.
        var torch = new Vector3(1.75f, 1.50f, 1.00f);
        Vector3 before = torch;
        Adjust(10f, 1f, 1f, ref torch, out float tr);
        check.Expect(MathF.Abs(tr - 17.5f) < 1e-3f,
                     $"an overbright light spends its surplus on reach ({tr}, expected range x maxc)");
        check.Expect(torch.X <= before.X && torch.Y <= before.Y && torch.Z <= before.Z,
                     "...and its colour comes back DOWN rather than tinting every lit surface");
        check.Expect(MathF.Abs(torch.X / torch.Y - before.X / before.Y) < 1e-3f,
                     "...keeping its hue exactly (the ratio between channels is unchanged)");

        // The admission rules, over a synthetic database. The departure FADE is off for the duration: the walk
        // closes with it (so a light that leaves is still emitted, shrinking, for Fadeout frames), which
        // SceneInputs.FadeSelfCheck owns.
        int fadeWas = Lighting.Fadeout.V;
        Lighting.Fadeout.V = 0;
        DbInputs.Reset();
        ModelDef m = LightModel();
        DbId scene = SceneDb.Scenes.Alloc();
        DbId obj = SceneDb.Objects.Alloc();
        DbFeed.InitObject(obj.Index);
        SceneDb.ObjScene[obj.Index] = scene;
        SceneDb.ObjVisible[obj.Index] = true;
        DbId h = SceneDb.Parts.Alloc();
        int p = h.Index;
        DbFeed.InitPart(p);
        SceneDb.PartObj[p] = obj;
        SceneDb.PartModel[p] = m;
        SceneDb.PartNode[p] = 1;
        SceneDb.PartEnabled[p] = true;
        SceneDb.PartWorld[p] = Matrix4x4.CreateTranslation(3f, 4f, 5f);
        DbInputs.PartCreated(p);

        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 1, $"a live light of this scene is admitted ({FrameInputs.LightCount})");
        check.Expect(FrameInputs.AreaLightId[0] == (IntPtr)(p + 1),
                     "...under its part index as an identity, which no allocator recycles");

        // ...and another scene's is not.
        DbId other = SceneDb.Scenes.Alloc();
        Walk(other, in noArea);
        check.Expect(FrameInputs.LightCount == 0, "a light of another scene is not in this scene's rig");

        // An invisible object's light is off, which is what a door closing on a lit room looks like.
        SceneDb.ObjVisible[obj.Index] = false;
        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 0, "a light on an invisible object does not light");
        SceneDb.ObjVisible[obj.Index] = true;

        // Blind lights (a blindness effect's light): only the named object's lights light the scene.
        DbId blind = SceneDb.Objects.Alloc();
        SceneDb.BlindLights = blind;
        Walk(scene, in noArea);
        check.Expect(FrameInputs.Blind && FrameInputs.LightCount == 0,
                     $"under another object's blind lights this light is out of the rig ({FrameInputs.LightCount})");
        check.Expect(FrameInputs.HasAreaAmbient && FrameInputs.AreaAmbient == Vector3.Zero,
                     "...and the area ambient is black, not the grey stand-in");
        SceneDb.BlindLights = obj;
        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 1, $"...while the blind object's own light still lights ({FrameInputs.LightCount})");
        SceneDb.BlindLights = default;

        // The engine names the blind object and THEN attaches it to the creature, which takes it out of the
        // scene's member list; LightManager's one global keeps naming it, so the blind lights stay on.
        DbScene.Join(scene, blind);
        SceneDb.BlindLights = blind;
        DbScene.Leave(scene, blind);
        SceneDb.ObjScene[obj.Index] = scene;
        Walk(scene, in noArea);
        check.Expect(FrameInputs.Blind && FrameInputs.LightCount == 0,
                     $"blind lights stay on after their object leaves the scene's member list ({FrameInputs.LightCount})");
        Walk(other, in noArea);
        check.Expect(FrameInputs.Blind, "...and hold for another scene too: the engine keeps one, not one per scene");
        SceneDb.BlindLights = default;
        Walk(scene, in noArea);
        check.Expect(!FrameInputs.Blind && FrameInputs.LightCount == 1,
                     $"cleared, every light lights again ({FrameInputs.LightCount})");
        SceneDb.Objects.Free(blind);

        // A TILE light, which is the case the part registry never saw: the Lit table is enumerated directly,
        // so a light node that never became a part still lights its area.
        DbId lid = SceneDb.Lights.Alloc();
        int lk = lid.Index;
        SceneDb.LitObj[lk] = obj;
        SceneDb.LitPart[lk] = -1;
        SceneDb.LitPos[lk] = new Vector3(9f, 8f, 7f);
        SceneDb.LitColour[lk] = new Vector3(1f, 1f, 1f);
        SceneDb.LitRange[lk] = 6f;
        SceneDb.LitMultiplier[lk] = 1f;
        SceneDb.LitDynamic[lk] = false;
        SceneDb.LitShadow[lk] = true;
        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 2, $"a tile light with no part is admitted ({FrameInputs.LightCount})");
        int at = FrameInputs.AreaLightId[0] == DbInputs.LitId(lk) ? 0 : 1;
        check.Expect(FrameInputs.AreaLightId[at] == DbInputs.LitId(lk), "...under its own Lit record as an identity");
        // ...and LitDynamic=false is what the bake is TOLD. Whether it comes back static is the bake's answer,
        // and it is "no" until the arena ranges are charted -- a static light with no page to be lit
        // from is an unlit one (LightmapBake.Produces).
        check.Expect(FrameInputs.AreaLightStatic[at] == LightmapBake.Produces,
                     $"LitDynamic=false reaches the bake as static, and the bake answers for its own ability to "
                   + $"produce a page (Produces={LightmapBake.Produces}, static={FrameInputs.AreaLightStatic[at]})");

        // ...but a TILE's own light is the ambient class whatever its record asks (LitShadow is true above).
        DbId tileId = SceneDb.Tiles.Alloc();
        SceneDb.LitTile[lk] = tileId;
        ResetForSelfCheck();   // the rig's signature leaves out a light's tile, which never changes in its life
        Walk(scene, in noArea);
        at = FrameInputs.AreaLightId[0] == DbInputs.LitId(lk) ? 0 : 1;
        bool casting = false;
        for (int i = 0; i < FrameInputs.LocalLightCount; i++) casting |= FrameInputs.LocalLightId[i] == DbInputs.LitId(lk);
        check.Expect(FrameInputs.AreaLightId[at] == DbInputs.LitId(lk) && FrameInputs.AreaLightAmbient[at]
                     && !FrameInputs.AreaLightStatic[at] && !casting,
                     "a tile's own light lights as a local ambient: no shadow, and nothing for the bake");
        SceneDb.LitTile[lk] = default;
        SceneDb.Tiles.Free(tileId);

        // ...and the same light reached through a part is ONE light, not two.
        DbInputs.RegisterTileLight(p, lk);
        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 1, $"a tile light that also has a part is admitted once ({FrameInputs.LightCount})");

        // ...and still reads its record once the record fold files the part again: reach 6 is the record's,
        // 12 the node's rest key. First a recycled index (destroyed and created while linked)...
        DbInputs.PartDestroyed(p);
        DbInputs.PartCreated(p);
        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 1 && MathF.Abs(FrameInputs.AreaLightPosRange[0].W - 6f) < 1e-3f,
                     $"a tile light's part filed again still reads its record: one light, reach 6 "
                   + $"({FrameInputs.LightCount}, {(FrameInputs.LightCount > 0 ? FrameInputs.AreaLightPosRange[0].W : 0f)})");
        // ...then a part the tiles stream linked while it was a stub, filed once it is live.
        DbInputs.PartDestroyed(p);
        SceneDb.Parts.Free(h);
        DbInputs.RegisterTileLight(p, lk);
        h = SceneDb.Parts.Alloc();
        check.Expect(h.Index == p, $"the part table hands the freed index back ({h.Index}, {p})");
        DbFeed.InitPart(p);
        DbInputs.PartCreated(p);
        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 1 && MathF.Abs(FrameInputs.AreaLightPosRange[0].W - 6f) < 1e-3f,
                     $"a tile light's part linked before it was live reads its record: one light, reach 6 "
                   + $"({FrameInputs.LightCount}, {(FrameInputs.LightCount > 0 ? FrameInputs.AreaLightPosRange[0].W : 0f)})");
        // ...but an index another object now holds is that object's light, not the tile's...
        DbId tenant = SceneDb.Objects.Alloc();
        SceneDb.PartObj[p] = tenant;
        check.Expect(DbInputs.LitOf(p) == -1, $"a part index another object took does not read the old tile's record ({DbInputs.LitOf(p)})");
        SceneDb.PartObj[p] = obj;
        SceneDb.Objects.Free(tenant);
        // ...nor is a record linked on to another part this one's...
        int q = p + 1;
        DbInputs.RegisterTileLight(q, lk);
        check.Expect(DbInputs.LitOf(p) == -1, $"a record linked to another part is not this part's ({DbInputs.LitOf(p)})");
        DbInputs.RegisterTileLight(q, -1);
        DbInputs.RegisterTileLight(p, lk);
        // ...nor a freed one.
        SceneDb.Lights.Free(lid); SceneDb.Lights.TakeDirty();
        check.Expect(DbInputs.LitOf(p) == -1, $"a part whose record was freed reads no record ({DbInputs.LitOf(p)})");
        DbInputs.RegisterTileLight(p, -1);

        // A NEGATIVE light (the Darkness spell's, colour -1): admitted with its colour signed, as the engine passes it,
        // but never baked into the pages and never a shadow caster -- the stock shader has no shadow term, so a
        // shadowed darkness would hand back the dark it takes wherever an object stands between it and a wall.
        DbId nid = SceneDb.Lights.Alloc();
        int nk = nid.Index;
        SceneDb.LitObj[nk] = obj;
        SceneDb.LitPart[nk] = -1;
        SceneDb.LitPos[nk] = new Vector3(1f, 2f, 3f);
        SceneDb.LitColour[nk] = new Vector3(-1f, -1f, -1f);
        SceneDb.LitRange[nk] = 6f;
        SceneDb.LitMultiplier[nk] = 8f;
        SceneDb.LitDynamic[nk] = false;
        SceneDb.LitShadow[nk] = true;
        SceneDb.LitAmbientOnly[nk] = false;
        Walk(scene, in noArea);
        int ni = -1;
        for (int i = 0; i < FrameInputs.LightCount; i++) if (FrameInputs.AreaLightId[i] == DbInputs.LitId(nk)) ni = i;
        bool negCasts = false;
        for (int i = 0; i < FrameInputs.LocalLightCount; i++) negCasts |= FrameInputs.LocalLightId[i] == DbInputs.LitId(nk);
        check.Expect(ni >= 0 && FrameInputs.AreaLightColor[ni] == new Vector3(-1f, -1f, -1f)
                     && MathF.Abs(FrameInputs.AreaLightPosRange[ni].W - 48f) < 1e-3f,
                     "a negative light is admitted with its colour signed and its reach range x multiplier (48)");
        check.Expect(ni >= 0 && !FrameInputs.AreaLightStatic[ni] && !negCasts,
                     $"...and is neither baked nor a shadow caster (static {ni >= 0 && FrameInputs.AreaLightStatic[ni]}, casts {negCasts})");
        SceneDb.Lights.Free(nid); SceneDb.Lights.TakeDirty();

        // The area PAIR's direction lands on the frame the engine moves it.
        Vector3 at0 = new(0f, 0f, 1f), at15 = new(0.0261769483f, 0f, 0.999657325f);   // sin/cos of 1.5 deg
        DbId sid = SceneDb.Lights.Alloc();
        int sk = sid.Index;
        SceneDb.LitObj[sk] = obj;
        SceneDb.LitPart[sk] = -1;
        SceneDb.LitPos[sk] = at0 * SunReach;
        SceneDb.LitColour[sk] = new Vector3(1f, 1f, 1f);
        SceneDb.LitRange[sk] = SunReach;
        SceneDb.LitMultiplier[sk] = 1f;
        SceneDb.LitAmbientOnly[sk] = false;
        Walk(scene, in noArea);
        check.Expect(FrameInputs.HasAreaDiffuse && (FrameInputs.AreaDiffuseDir - at0).Length() < 1e-5f,
                     $"an area's sun is shown where the engine puts it ({FrameInputs.AreaDiffuseDir})");
        check.Expect(FrameInputs.HasSun && FrameInputs.SunDir == -FrameInputs.AreaDiffuseDir,
                     $"...and the sun travels the way the to-light vector came from ({FrameInputs.SunDir})");
        SceneDb.LitPos[sk] = at15 * SunReach;
        Walk(scene, in noArea);
        Vector3 dir = FrameInputs.AreaDiffuseDir;
        check.Expect((dir - at15).Length() < 1e-5f, $"a 1.5 deg step lands on its own frame ({dir})");
        check.Expect(FrameInputs.SunDir == -dir, "...with one direction behind both the cascades and the shading");
        SceneDb.Lights.Free(sid); SceneDb.Lights.TakeDirty();

        // A destroyed light leaves the rig in the same frame, with no sweep and no tombstone.
        DbInputs.PartDestroyed(p);
        Walk(scene, in noArea);
        check.Expect(FrameInputs.LightCount == 0, "a destroyed light is out of the rig at once");

        SceneDb.Parts.Free(h); SceneDb.Objects.Free(obj);
        SceneDb.Scenes.Free(scene); SceneDb.Scenes.Free(other);
        SceneDb.Parts.TakeDirty(); SceneDb.Objects.TakeDirty(); SceneDb.Scenes.TakeDirty();
        DbInputs.Reset();
        Lighting.Fadeout.V = fadeWas;
        FrameInputs.BeginAreaLights();
        FrameInputs.ResetLocalLights();

        RemovalChecks(check);

        log.Info(check.Ok ? "DbLights.SelfCheck: passed"
                          : "DbLights.SelfCheck: FAILED -- a DB-mode area would be lit wrongly or not at all");
        return check.Ok;
    }

    /// <summary>The fixture sun's reach: past <see cref="DirectionalRange"/>, so the walk takes the light for
    /// the area pair and for the sun rather than for a lamp.</summary>
    private const float SunReach = 10000f;

    private static ModelDef LightModel()
    {
        var m = new ModelDef { Name = "cx_lightcheck", ContentHash = 0x11D11D };
        var root = new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy };
        var light = new NodeDef
        {
            Name = "lamp", Index = 1, Parent = 0, Kind = NodeKind.Light,
            Light = new LightDef { Dynamic = true, Shadow = true },
            Controllers = new[]
            {
                new ControllerTrack { Type = Ctl.LightColor, Columns = 3, Times = new[] { 0f }, Values = new[] { 1f, 0.9f, 0.8f } },
                new ControllerTrack { Type = Ctl.LightRadius, Columns = 1, Times = new[] { 0f }, Values = new[] { 12f } },
                new ControllerTrack { Type = Ctl.LightMultiplier, Columns = 1, Times = new[] { 0f }, Values = new[] { 1f } },
            },
        };
        m.Nodes = new[] { root, light };
        m.NodeByName["root"] = 0; m.NodeByName["lamp"] = 1;
        return m;
    }
}
