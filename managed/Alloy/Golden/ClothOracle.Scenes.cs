using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;

namespace CX.Alloy;

internal sealed unsafe partial class ClothScript
{
    private protected override void Play()
    {
        Scene("a banner", ABanner);
        Scene("worn", Worn);
        Scene("on the move", OnTheMove);
        Scene("pieces", Pieces);
        Scene("mounted", Mounted);
        Scene("walls", Walls);
        Scene("many walls", ManyWalls);
        Scene("time to look", TimeToLook);
        Scene("air", Airs);
        Scene("posed", Posed);
        Scene("frames long and short", FrameTimes);
        Scene("frame rates", FrameRates);
        Scene("hours", Hours);
        Scene("far off", FarOff);
        Scene("not seen", NotSeen);
        Scene("knobs", Knobs);
        Scene("kinds", Kinds);
        Scene("odd files", OddFiles);
        Scene("not finite", NotFinite);
        Scene("bones run out", ManyBones);
        Scene("a mouth", AMouth);
        Scene("mouths on top of each other", Mouths);
        Scene("an area ends", AreaEnds);
        Scene("panels", Panels);
        Scene("rows handed on", HandedOn);
        Scene("a long session", LongSession);
        Scene("cloaks by their animations", () => Swinging(false, Mantled));
        Scene("cloaks by their weight", () => { Swinging(true, Mantled); Counted(); });
        Scene("a cloak alone", () => Swinging(true, Alone));
    }

    private void ABanner()
    {
        Frames("nobody", 1);
        DbId one = Make("cfo_banner", new Vector3(2f, 2f, 0f)); Frames("hangs", 12); Runs("hangs on", 60);
        DbId bush = Make("cfo_bush", new Vector3(4f, 2f, 0f)), wide = Make("cfo_wide", new Vector3(-3f, 2f, 0f)); Frames("a bush and a wide one beside it", 6); Runs("they blow", 40);
        Goes(one, new Vector3(2f, 2f, 0.5f)); Frames("is moved", 4); Faces(one, Turn(Vector3.UnitZ, 1f)); Frames("is turned", 4); Faces(one, Turn(Vector3.UnitX, 1f)); Frames("lies", 4); Runs("lies on", 30);
        _call.Scale(Shell(one), 2f, 0); Frames("is twice as large", 4); _call.Scale(Shell(one), 0.01f, 0); Frames("is tiny", 3); _call.Scale(Shell(one), 0f, 0); Frames("is nothing", 3); _call.Scale(Shell(one), 1f, 0); Frames("is itself", 3);
        Ends(one); Frames("is gone", 2); one = Make("cfo_ribbon"); Frames("another", 4);
    }

    private void Worn()
    {
        DbId man = One("cfo_man"); Frames("stands", 6); Runs("stands on", 60);
        Walks(man); Frames("walks on the spot", 8); Runs("walks on", 32); Stops(man); Frames("stops", 6);
        DbId maid = One("cfo_maid", new Vector3(2f, 0f, 0f)); Walks(maid); Frames("another comes", 6);
        Bends(man, "torso_g", Turn(Vector3.UnitX, 0.3f)); Frames("leans", 4); Bends(man, "neck_g", Turn(Vector3.UnitX, -0.5f)); Frames("looks up", 4); Runs("stays so", 30);
        Becomes(man, "cfo_maid"); Frames("is dressed anew", 4); Becomes(man, "cfo_bare"); Frames("is undressed", 2); Becomes(man, "cfo_man"); Frames("is dressed again", 4);
        Plays(man, "dies", flags: 0); Frames("falls dead", 34); Runs("lies", 40); Ends(man); Frames("is carried off", 2);
        Plays(maid, "shrink", flags: 0); Frames("shrinks to nothing", 18);
    }

    private void OnTheMove()
    {
        DbId man = One("cfo_man"), maid = One("cfo_maid", new Vector3(3f, 0f, 0f)); Walks(man); Frames("stands", 4);
        Goes(man, "walks", 8, new Vector3(0.0625f, 0f, 0f)); Goes(man, "runs", 16, new Vector3(0f, 0.25f, 0f)); AsOne("runs on", () => Goes(man, "runs", 40, new Vector3(0f, 0.25f, 0f)));
        Frames("stands still", 8); Goes(man, "falls", 12, new Vector3(0f, 0f, -0.3f)); Frames("is down", 4);
        for (int k = 1; k <= 12; k++) { Faces(man, Turn(Vector3.UnitZ, k * 0.25f)); Frame($"turns on the spot, frame {k}"); }
        Faces(man, new Quaternion(0f, 0f, 1f, 0f)); Frames("is turned about at once", 4);
        Goes(man, new Vector3(20f, 20f, 0f)); Frames("is elsewhere", 4); Goes(man, new Vector3(21f, 20f, 0f)); Frames("a yard on", 4); Goes(man, new Vector3(23.5f, 20f, 0f)); Frames("three yards on", 4);
        Goes(maid, "glides", 10, new Vector3(0.01f, 0f, 0f)); Runs("everybody rests", 90); Frames("rests", 3);
    }

    private void Pieces()
    {
        DbId man = One("cfo_bare"), cape = Grows(man, "cfo_cape", "torso_g"), braid = Grows(man, "cfo_braid", "head_g"); Frames("a cape and a braid", 6); SceneDb.PartEnabled[Named(man, "head_g")] = false; Frames("no head is seen", 3); SceneDb.PartEnabled[Named(man, "head_g")] = true; Frames("a head is seen", 3); Walks(man); Frames("walks", 6); Goes(man, "runs", 12, new Vector3(0.25f, 0f, 0f));
        SceneDb.ObjVisible[cape.Index] = false; Frames("no cape is seen", 3); SceneDb.ObjVisible[cape.Index] = true; Frames("a cape is seen", 3);
        SceneDb.PartEnabled[Named(man, "torso_g")] = false; DbAnim.PoseWritten(man); Frames("the body under it is off", 3); SceneDb.PartEnabled[Named(man, "torso_g")] = true; DbAnim.PoseWritten(man); Frames("and on", 3);
        SceneDb.PartEnabled[Named(cape, "cape")] = false; Frames("the cloth is off", 3); SceneDb.PartEnabled[Named(cape, "cape")] = true; Frames("and on again", 3);
        SceneDb.PartMerged[Named(cape, "cape")] = true; Frames("the cloth is merged", 3); SceneDb.PartMerged[Named(cape, "cape")] = false; Frames("and is not", 3);
        DbId second = Grows(cape, "cfo_braid", "cape"); Frames("a braid on the cape", 4); DbId third = Grows(second, "cfo_braid", "clasp"); DbId fourth = Grows(third, "cfo_braid", "clasp"); Frames("and two on that", 4);
        DbId sword = Make("cfo_banner"); Rides(sword, man, "rbicep_g"); Frames("holds a banner", 6); Goes(man, "runs with it", 6, new Vector3(0f, 0.25f, 0f)); Leaves(sword); Frames("lets go of it", 6);
        Ends(braid); Frames("no braid", 3); Ends(man); Frames("nobody", 3);
    }

    private void Mounted()
    {
        DbId horse = One("cfo_horse", new Vector3(1f, 1f, 0f)), man = One("cfo_man"); Frames("side by side", 3); Rides(man, horse, "saddle"); Walks(horse); Frames("mounts", 6);
        Goes(horse, "rides", 24, new Vector3(0f, 0.375f, 0f)); Faces(horse, Turn(Vector3.UnitZ, 1f)); Frames("turns", 6); DbId banner = Make("cfo_banner"); Rides(banner, man, "rbicep_g"); Goes(horse, "with a banner", 8, new Vector3(0.375f, 0f, 0f));
        SceneDb.ObjFlags[man.Index] &= ~ObjFlag.Creature; Frames("the rider is a thing", 4); SceneDb.ObjFlags[man.Index] |= ObjFlag.Creature; Leaves(man); Frames("dismounts", 6); Ends(horse); Frames("the horse goes", 3);
    }

    private void Walls()
    {
        DbId wall = Make("cfo_wall"), banner = Make("cfo_banner", new Vector3(0f, -0.1875f, 0.5f)); Frames("just hung", 15); Frames("looks for walls", 4); AlloyWind.BlowsForCheck(new Vector3(1.5f, 1.5f, 0f)); Frames("is blown at the wall", 12); Runs("is blown on", 60);
        AlloyWind.BlowsForCheck(default); Goes(banner, new Vector3(0.5f, -0.1875f, 0.5f)); Frames("is moved", 18); Goes(wall, new Vector3(0f, 1f, 0f)); Frames("the wall is moved", 4); Later("ten seconds on", 3);
        Goes(wall, default); Later("the wall is back", 3); DbId door = Make("cfo_door", new Vector3(0f, -0.5f, 0f)), ghost = Make("cfo_ghost", new Vector3(0f, -0.5f, 0f)), man = One("cfo_bare", new Vector3(0.5f, -0.5f, 0f));
        Later("a door, a ghost and somebody before it", 3); Ends(door); Ends(ghost); Ends(man); Later("they go", 3);
        SceneDb.ObjVisible[wall.Index] = false; Later("the wall is not seen", 3); SceneDb.ObjVisible[wall.Index] = true; SceneDb.PartEnabled[Named(wall, "stone")] = false; Later("its stone is off", 3);
        SceneDb.PartEnabled[Named(wall, "stone")] = true; _call.Scale(Shell(wall), 0.5f, 0); Later("a smaller wall", 3); _call.Scale(Shell(wall), 1f, 0); Sizes(wall, "stone", -1f); Later("a wall inside out", 3);
        Sizes(wall, "stone", 0f); Later("a wall of nothing", 3); Sizes(wall, "stone", 1f); Rides(wall, banner, "pole"); Later("a wall that hangs on it", 3); Leaves(wall);
        Ends(wall); Later("no wall", 3); Ends(banner); DbId cloak = One("cfo_man", new Vector3(0f, 0f, 0f)); wall = Make("cfo_wall", new Vector3(0f, 0.375f, 0f)); Frames("somebody stands by a wall", 20); Runs("leans on it", 40); Goes(cloak, "walks along it", 6, new Vector3(0.0625f, 0f, 0f)); Frames("stands again", 18);
    }

    private void ManyWalls()
    {
        DbId banner = Make("cfo_wide", new Vector3(0f, -0.1875f, 0.5f)), ribbon = Make("cfo_ribbon", new Vector3(0.5f, -0.1875f, 1f)), mosaic = Make("cfo_mosaic"); Frames("a mosaic", 20); Runs("by a mosaic", 30);
        Ends(mosaic); DbId fine = Make("cfo_fine"); Later("more faces than are kept", 4); Runs("by all those", 20); Ends(fine); DbId lace = Make("cfo_lace"); Later("more faces than are looked at", 4);
        Ends(lace); DbId tile = Make("cxtest_flat", new Vector3(0f, 0f, 1f)); Later("a floor", 4); for (int k = 0; k < 12; k++) Make("cfo_wall", new Vector3(0f, 0.25f + k * 0.0625f, 0f)); Later("twelve walls", 4); Runs("by twelve walls", 30);
        DbId heavy = Make("cfo_heavy", new Vector3(0f, -0.1875f, 0f)); Frames("one of two thousand points", 20); Ends(tile); Ends(ribbon); Later("looks again", 3);
    }

    private void TimeToLook()
    {
        Make("cfo_wall"); DbId[] row = [.. Enumerable.Range(0, 6).Select(k => Make("cfo_ribbon", new Vector3(k * 0.25f - 0.75f, -0.1875f, 1f)))]; DbAnim.ClothSaid.LookTakes(6000); Frames("looks are slow", 24); DbAnim.ClothSaid.LookTakes(1000); foreach (DbId id in row) Goes(id, SceneDb.ObjPos[id.Index] + new Vector3(0f, 0f, 0.25f)); Frames("looks are quicker", 24);
        DbAnim.ClothSaid.LookTakes(0); Runs("looks take no time", 20); At(0.001f, "within one window", 20); Later("all at once", 3);
    }

    private void Airs()
    {
        DbId banner = Make("cfo_banner", new Vector3(2f, 2f, 0f)), man = One("cfo_man"), bush = Make("cfo_bush", new Vector3(-2f, 1f, 0f)), stock = Make("cfo_norig", new Vector3(4f, 2f, 0f)); Frames("a breeze", 4);
        foreach (float w in (float[])[0f, 0.1f, 1f, 2f, 20f]) { AlloyWind.BlowsForCheck(new Vector3(w, w, 0f)); Frames($"wind {F(w)}", 3); Runs($"wind {F(w)} on", 24); }
        AlloyWind.BlowsForCheck(new Vector3(-1f, 0f, 2f)); Frames("up", 3); AlloyWind.BlowsForCheck(new Vector3(float.NaN, 1f, 0f)); Frames("no number", 3); AlloyWind.BlowsForCheck(default);
        AlloyWind.AddGust(new Vector3(2f, 2.5f, 2f), 3f, 0.5f, 2.5f); AlloyWind.AddGust(new Vector3(0f, 0.5f, 1f), 2f, 0.25f, 40f); Frames("a gust", 10);
        DbId runner = One("cfo_bare", new Vector3(3f, -4f, 0f)); SceneDb.ObjSeamFlags[runner.Index] |= (uint)SeamFlag.Wind; SceneDb.ObjSeamWind[runner.Index] = 2.5f; SceneDb.ObjSeamFlags[man.Index] |= (uint)SeamFlag.Wind; SceneDb.ObjSeamWind[man.Index] = 2.5f; Goes(runner, "one runs past", 24, new Vector3(0f, 0.375f, 0f)); Goes(man, "blows at himself", 8, new Vector3(0.25f, 0f, 0f));
        WorldImpulses.Blast(new Vector3(1f, 0f, 0.5f), 5f); Frames("a burst", 24); WorldImpulses.Blast(new Vector3(1f, 1f, 0.5f), 8f, strength: 3f); WorldImpulses.ProjectileWake(new Vector3(3f, 1f, 1f), new Vector3(1f, 2f, 1.5f), default); WorldImpulses.CombatHit(new Vector3(2f, 1.5f, 1f), new Vector2(0f, 1f), 1f); Frames("two blows and a bolt", 16);
        _pins.Hold(WorldImpulses.Cloth.V, WorldImpulses.Cloth.SetTransient, 0f); WorldImpulses.Blast(new Vector3(1f, 0f, 0.5f), 5f); Frames("cloth feels no burst", 4); WorldImpulses.Cloth.SetTransient(2f); Frames("twice", 4); WorldImpulses.Strength.SetTransient(0f); Frames("none is felt", 3); WorldImpulses.Strength.SetTransient(1f);
        ViewKnobs.Wind.SetTransient(false); Frames("the wind is the engine's", 3); ViewKnobs.Wind.SetTransient(true); FrameInputs.Interior = true; AlloyWind.BlowsForCheck(new Vector3(0.5f, 0f, 0f)); Frames("indoors", 4); AlloyWind.BlowsForCheck(default); Frames("indoors in no wind", 4); Runs("indoors on", 60); FrameInputs.Interior = false; Frames("outdoors", 4);
    }

    private void Posed()
    {
        DbId one = Make("cfo_curtain", new Vector3(1f, 1f, 0f)); Frames("hangs", 8); Plays(one, "opening1", flags: 0); Frames("opens", 36); Frames("has opened", 24); Plays(one, "opened1"); Frames("stays open", 12); Runs("stays open on", 30); Plays(one, "default"); Frames("closes at once", 24); Runs("is closed", 30);
        Plays(one, "opening1"); Frames("swings to and fro", 10); _dt = 0f; Frames("paused", 3); _dt = 1f / 32f; Dangly.Motion.SetTransient(Dangly.MotionVanilla); Frames("the stock way", 4); Dangly.Motion.SetTransient(Dangly.MotionAuto); Frames("by itself", 4); Stops(one); Frames("stops", 24);
        Bends(one, "rail", Turn(Vector3.UnitX, 0.2f)); Frames("is held by hand", 6); Bends(one, "rail", Quaternion.Identity); Puts(one, "cloth", new Vector3(0f, 0f, 0.25f)); Frames("the cloth itself", 6); Puts(one, "cloth", default); Runs("and let go", 40);
        DbId man = One("cfo_bare"); Rides(one, man, "torso_g"); Plays(one, "opened1"); Frames("is worn", 6); Leaves(one); Frames("is not worn", 6);
        Plays(one, "veiled"); Frames("is veiled", 6); Dangly.Enabled.SetTransient(false); Frames("and rigid", 3); Dangly.Enabled.SetTransient(true); Frames("and sways", 3);
        DbId stiff = Make("cfo_stiff", new Vector3(3f, 1f, 0f)); Frames("a stiff one", 4); Plays(stiff, "opening1"); Frames("crosses its rest", 40); Stops(stiff); Frames("is let be", 20);
    }

    private void FrameTimes()
    {
        DbId banner = Make("cfo_banner", new Vector3(2f, 2f, 0f)), man = One("cfo_man"), stock = Make("cfo_norig", new Vector3(4f, 2f, 0f)), bush = Make("cfo_bush", new Vector3(-2f, 1f, 0f)); Walks(man); Frames("stands", 4);
        foreach (float dt in (float[])[0f, 1e-9f, 1e-4f, 1f / 1000f, 1f / 250f, 1f / 20f, 1f / 10f, 0.25f, 1f, 5f, 600f]) { At(dt, $"frames of {F(dt)}", 3); Frames($"after those of {F(dt)}", 2); }
        At(-1f, "backward", 2); Frames("after that", 2); At(float.NaN, "no time", 2); Frames("after no time", 2); At(float.PositiveInfinity, "for ever", 1); Frames("after for ever", 2);
        float[] jumps = [0.001f, 0.1f, 0.016f, 0.3f, 0f, 0.008f, 0.05f, 0.033f]; AsOne("they jump about", () => { for (int k = 0; k < 64; k++) { _dt = jumps[k * 5 % 8]; Goes(man, SceneDb.ObjPos[man.Index] + new Vector3(4f * _dt, 0f, 0f)); Frame($"jump {k}"); } }); _dt = 1f / 32f; Frames("steady", 3);
    }

    private void FrameRates()
    {
        foreach (int rate in (int[])[30, 60, 144])
        {
            DbId man = One("cfo_man"), banner = Make("cfo_banner", new Vector3(3f, 2f, 0f)), stock = Make("cfo_norig", new Vector3(5f, 2f, 0f)); _dt = 1f / rate; AsOne($"a second at {rate}", () => { for (int k = 0; k < rate; k++) { Goes(man, SceneDb.ObjPos[man.Index] + new Vector3(3f / rate, 0f, 0f)); Frame($"{k}"); } });
            _was.Remove("cloth"); Goes(man, SceneDb.ObjPos[man.Index] + new Vector3(3f / rate, 0f, 0f)); Frame($"a second at {rate}, its end"); AsOne($"then stands at {rate}", () => Frames("stands", rate)); Frame($"then stands at {rate}, its end"); Ends(man); Ends(banner); Ends(stock); Frame($"{rate} is over");
        }
    }

    private void Hours()
    {
        DbId man = One("cfo_man"), banner = Make("cfo_banner", new Vector3(3f, 2f, 0f)), stock = Make("cfo_norig", new Vector3(5f, 2f, 0f)), wall = Make("cfo_wall", new Vector3(3f, 2.25f, 0f)); Walks(man); Frames("begin", 3);
        for (int h = 1; h <= 4; h++) { DbAnim.ClothSaid.Passes(36_000_000_000 - 10_000_000); Runs($"hour {h}", 48); }
        DbAnim.ClothSaid.Passes(36_000_000_000L * 24 * 40); Runs("forty days", 32); AsOne("five minutes", () => { for (int k = 0; k < 9600; k++) { DbAnim.Animate(_world, _dt); DbAnim.ClothSaid.Passes(312_500); DbAnim.Settle(); DbFeed.FoldForCheck(); SceneDb.Objects.TakeDirty(); SceneDb.Parts.TakeDirty(); SceneDb.Scenes.TakeDirty(); MeshArena.Pump(); } }); Frames("after them", 3);
    }

    private void FarOff()
    {
        DbId man = One("cfo_man"), banner = Make("cfo_banner", new Vector3(2f, 2f, 0f)), stock = Make("cfo_norig", new Vector3(4f, 2f, 0f)), wall = Make("cfo_wall", new Vector3(2f, 2.1875f, 0f)); Walks(man); Frames("near", 20);
        foreach (float y in (float[])[-20f, -30f, -45f, -70f, -110f, -200f, -46f, -6f]) { Eye(new Vector3(0f, y, 6f), Vector3.UnitY, 400f); Frames($"from {F(y)}", 5); Runs($"from {F(y)} on", 20); }
        Eye(new Vector3(0f, -6f, 3f), -Vector3.UnitY); Frames("nobody looks", 4); Runs("for long", 60); Near(); Frames("and is seen", 4); _pins.Hold(Renderer.AnimDist.V, Renderer.AnimDist.SetTransient, 1f); Frames("all is far", 6); Renderer.AnimDist.SetTransient(0f); Frames("none is", 6);
    }

    private void NotSeen()
    {
        DbId man = One("cfo_man"), banner = Make("cfo_banner", new Vector3(2f, 2f, 0f)); Walks(man); Frames("seen", 4); SceneDb.ObjVisible[man.Index] = SceneDb.ObjVisible[banner.Index] = false; Frames("not seen", 4); Goes(man, new Vector3(0.5f, 0f, 0f)); Runs("not seen on", 40); SceneDb.ObjVisible[man.Index] = SceneDb.ObjVisible[banner.Index] = true; Frames("seen again", 5);
        nint scene = SceneDb.SceneFacade[_world.Index]; ObjectSlots.JoinScene(man, Shell(man), default, 0); Frames("in no scene", 3); ObjectSlots.JoinScene(man, Shell(man), _world, scene); Frames("in it again", 4);
    }

    private void Knobs()
    {
        DbId man = One("cfo_man"), banner = Make("cfo_banner", new Vector3(2f, 2f, 0f)), bush = Make("cfo_bush", new Vector3(-2f, 1f, 0f)), wall = Make("cfo_wall", new Vector3(2f, 2.1875f, 0f)); Walks(man); Frames("as it ships", 18);
        void Turned<T>(Knob<T> k, string name, params T[] to) { T was = k.V; foreach (T v in to) { k.SetTransient(v); Frames($"{name} {string.Create(System.Globalization.CultureInfo.InvariantCulture, $"{v}")}", 3); } k.SetTransient(was); Frames($"{name} as it was", 2); }
        Turned(Dangly.Motion, "motion", Dangly.MotionVanilla); Turned(Dangly.Enabled, "swaying", false); Turned(Dangly.Sway, "sway", false); Turned(Dangly.Swing, "swing", false); Turned(Dangly.Jiggle, "jiggle", false); Frames("holds", 16); Turned(Dangly.Collide, "collide", false); Frames("holds again", 16);
        Turned(Dangly.WindGain, "wind gain", 0f, 3f); Turned(Dangly.Tilt, "tilt", 0f, 0.5f); Turned(Dangly.Breeze, "breeze", 0f, 2f); Turned(Dangly.Cage, "cage", 0.5f, 4f); Turned(Dangly.Strand, "strand", 0f, 2f); Turned(Dangly.Still, "still", 0f, 1f);
        AlloyRenderer.SelfCheckSkinning(false); Frames("nothing is skinned", 4); AlloyRenderer.SelfCheckSkinning(true); Frames("skinned again", 4); Goes(man, "runs", 6, new Vector3(0.25f, 0f, 0f));
    }

    private void Kinds()
    {
        string[] all = ["cfo_banner", "cfo_wide", "cfo_ribbon", "cfo_aslant", "cfo_loose", "cfo_flat", "cfo_point", "cfo_bush", "cfo_norig", "cfo_fewer", "cfo_nothing", "cfo_unseen", "tfo_skinned"];
        foreach (string kind in all) { DbId one = Make(kind, new Vector3(1f, 1f, 0f)); Frames(kind, 4); Goes(one, new Vector3(1.25f, 1f, 0f)); Frames($"{kind} moved", 2); Runs($"{kind} on", 20); Ends(one); }
        DbId[] both = [Make("cfo_banner"), Make("cfo_banner", new Vector3(2f, 0f, 0f))]; Frames("two of one kind", 3); int p = Named(both[0], "cloth"); int had = SceneDb.PartMesh[p]; SceneDb.PartMesh[p] = -1; Frames("one's mesh is not in the arena", 3); SceneDb.PartMesh[p] = had; Frames("and is", 3);
    }

    private void OddFiles()
    {
        foreach (string kind in (string[])["give", "give2", "give3", "tight", "tight2", "tight3", "period", "period2", "period3", "held", "held2", "torn", "stock", "stock2", "stock3", "stock4"])
        { DbId one = Make($"cfo_odd_{kind}", new Vector3(1f, 1f, 0f)); Frames(kind, 3); Goes(one, new Vector3(1.25f, 1f, 0f)); Frames($"{kind} moved", 2); Runs($"{kind} on", 20); Ends(one); }
    }

    private void NotFinite()
    {
        DbId man = One("cfo_man"), banner = Make("cfo_banner", new Vector3(2f, 2f, 0f)), stock = Make("cfo_norig", new Vector3(4f, 2f, 0f)), wall = Make("cfo_wall", new Vector3(2f, 2.1875f, 0f)); Frames("sound", 18);
        foreach (float x in (float[])[float.NaN, float.PositiveInfinity, 1e30f, -1e18f])
            foreach (DbId id in (DbId[])[man, banner, stock])
            {
                Vector3 was = SceneDb.ObjPos[id.Index]; string who = $"o{id.Index} {F(x)}"; SceneDb.ObjPos[id.Index] = new Vector3(x, 0f, 0f); DbAnim.PoseWritten(id); Frames($"{who} place", 2); SceneDb.ObjPos[id.Index] = was; DbAnim.PoseWritten(id); Frames($"{who} place back", 3);
                int p = SceneDb.ObjPartFirst[id.Index]; SceneDb.PartScale[p] = x; DbAnim.PoseWritten(id); Frames($"{who} size", 2); SceneDb.PartScale[p] = 1f; DbAnim.PoseWritten(id); Frames($"{who} size back", 3);
            }
        SceneDb.PartRot[SceneDb.ObjPartFirst[man.Index]] = new Quaternion(float.NaN, 0f, 0f, 1f); DbAnim.PoseWritten(man); Frames("a turn that is none", 2); SceneDb.PartRot[SceneDb.ObjPartFirst[man.Index]] = Quaternion.Identity; DbAnim.PoseWritten(man); Frames("a turn again", 3);
        foreach (Knob<float> k in (Knob<float>[])[Dangly.WindGain, Dangly.Tilt, Dangly.Cage, Dangly.Strand, Dangly.Still, Dangly.Breeze]) { float was = k.V; k.SetTransient(float.NaN); Frames($"{k.Key} is none", 2); k.SetTransient(was); Frames($"{k.Key} back", 2); }
        Goes(wall, new Vector3(float.NaN, 0f, 0f)); Later("a wall nowhere", 3);
    }

    private void ManyBones()
    {
        DbId many = Make("cfo_many"); Frames("thirty-three", 3); DbId more = Make("cfo_many", new Vector3(0f, 3f, 0f)); Frames("twice as many", 3); Ends(many); Frames("half go", 2); many = Make("cfo_wide", new Vector3(0f, 6f, 0f)); Frames("one takes their place", 3);
        DbAnim.DanglyBonesContextLost(); Frames("the card is lost", 4); SceneDb.PartEnabled[Named(more, "b3")] = false; Frames("one is off", 2); Ends(more); Frames("the rest go", 2); DbAnim.DanglyBonesContextLost(); DbFeed.ContextLost(); Frames("lost again", 3);
    }

    private void AMouth()
    {
        DbId man = Being("cfo_mouth", default); Frames("is silent", 2); Plays(man, "talk"); Frames("talks", 36); Casts(man); Casts(man, "lips", new Vector3(9f, -1f, 0f), new Vector3(9f, 1f, 0f)); Frames("is pointed at", 1);
        foreach (string say in (string[])["sing", "scroll", "gape", "lisp", "mute", "choke", "gag", "retch", "howl", "talk"]) { Plays(man, say); Frames(say, 10); Plays(man, say, -1f); Frames($"{say} backward", 4); Casts(man); }
        Stops(man); Frames("stops", 4); Plays(man, "sing", flags: 0); Runs("once", 80); Dangly.Enabled.SetTransient(false); Plays(man, "talk"); Frames("no cloth sways", 3); Dangly.Enabled.SetTransient(true); Becomes(man, "cfo_mouth_bare"); Plays(man, "sing"); Frames("has no picture", 6);
        Becomes(man, "cfo_mouth_unseen"); Plays(man, "talk"); Frames("is not drawn", 4); Becomes(man, "cfo_mouth"); Plays(man, "talk"); Frames("is", 4); Eye(new Vector3(0f, -200f, 0f), Vector3.UnitY, 400f); Frames("talks far off", 6); Ends(man); Frames("is gone", 2);
    }

    private void Mouths()
    {
        DbId man = Being("cfo_mouth", default), other = Being("cfo_mouth", new Vector3(1f, 0f, 0f)); Plays(other, "sing"); Plays(man, "talk", fade: 0.5f); Frames("begins softly", 20); Plays(man, "sing", fade: 0.25f); Frames("goes over to a song", 12); Plays(man, "gape", 0.5f, RunFlags.AddIn | RunFlags.Loop, 0.25f); Frames("one over it", 20);
        foreach (float dt in (float[])[0f, 0.001f, 0.2f, 3f]) { At(dt, $"frames of {F(dt)}", 3); } Plays(man, "howl", fade: 1f); Frames("fades into no number", 24); Plays(man, "talk", fade: 0.5f); Frames("and out of it", 20); DbAnim.TreeChanged(man); Frames("its tree is another's", 4); DbFeed.ContextLost(); Frames("the card is lost", 3);
    }

    private void AreaEnds()
    {
        for (int round = 0; round < 3; round++)
        {
            DbId man = One("cfo_man", new Vector3(0f, 2f, 0f)), other = Make("cfo_banner"), stock = Make("cfo_norig", new Vector3(3f, 0f, 0f)), mouth = Being("cfo_mouth", new Vector3(5f, 0f, 0f)); Plays(mouth, "talk"); Make("cfo_wall", new Vector3(0f, 0.1875f, 0f)); Walks(man); Frames($"area {round}", 18);
            if (round == 1) { for (int k = 0; k < 3; k++) { DbAnim.Settle(); Row($"a loading picture is up {k}"); } DbAnim.ClothSaid.Passes(300_000_000); _dt = 4f; Frame("and one long frame"); _dt = 1f / 32f; }
            if (round == 2) { DbAnim.DanglyBonesContextLost(); DbFeed.ContextLost(); Frames("the device is lost", 2); }
            nint old = SceneDb.SceneFacade[_world.Index]; _call.DestroyScene(old); WorldImpulses.Reset(); AlloyWind.Revoke(); DbAnim.Settle(); Row($"area {round} is gone"); _world = _call.NewScene("sceneArea"); _call.InitGrid(SceneDb.SceneFacade[_world.Index], 8, 8, 1);
            if (SceneDb.Objects.Valid(man)) { ObjectSlots.JoinScene(man, Shell(man), _world, SceneDb.SceneFacade[_world.Index]); Goes(man, new Vector3(9f, 9f, 0f)); Frames($"he goes on from area {round}", 3); Ends(man); }
            foreach (DbId id in (DbId[])[other, stock, mouth]) Ends(id); Frames($"after area {round}", 2);
        }
    }

    private void Panels()
    {
        DbId doll = Make("cfo_man", default, _panel), banner = Make("cfo_banner", new Vector3(1f, 0f, 0f), _panel), wall = Make("cfo_wall", new Vector3(1f, 0.1875f, 0f), _panel), man = One("cfo_man"), stock = Make("cfo_norig", new Vector3(3f, 0f, 0f), _panel); SceneDb.ObjFlags[doll.Index] |= ObjFlag.Creature; _panels = true; Frames("one in a panel", 20); Walks(doll); Walks(man); Frames("they walk", 6);
        WorldImpulses.Blast(new Vector3(0f, 1f, 0.5f), 5f); AlloyWind.AddGust(new Vector3(0f, 1f, 1f), 5f, 0.5f, 5f); Frames("a burst", 8); ObjectSlots.JoinScene(doll, Shell(doll), _world, SceneDb.SceneFacade[_world.Index]); Frames("the doll is let out", 4);
    }

    private void HandedOn()
    {
        string[] kinds = ["cfo_man", "cfo_banner", "cfo_norig", "cfo_mouth", "cfo_wide", "cfo_bush", "tfo_crate"];
        for (int k = 0; k < 14; k++)
        {
            DbId one = Make(kinds[k % 7], new Vector3(k * 0.25f, 0f, 0f)); if (k % 7 == 3) Plays(one, "talk"); Frames($"round {k}", 2);
            if (k % 3 == 0) { Ends(one); one = Make(kinds[(k + 1) % 7]); Frames($"round {k}, the row is another's in the same frame", 2); }
            else if (k % 3 == 1) { PartTree.Build(one, ModelCache.Acquire(kinds[(k + 2) % 7])!); Frames($"round {k}, parts built anew with no word of it", 2); DbAnim.TreeChanged(one); Frames($"round {k}, and the word", 2); }
            else { int p = PartOf(one, SceneDb.ObjPartCount[one.Index] - 1); DbFeed.InitPart(p); Frames($"round {k}, a part record wiped", 2); }
            Ends(one); Frame($"round {k} is over");
        }
    }

    private void LongSession()
    {
        uint seed = 0x6C078965;
        int Next(int n) { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; return (int)(seed % (uint)n); }   // not-an-offset: xorshift
        string[] kinds = ["cfo_man", "cfo_maid", "cfo_horse", "cfo_bare", "cfo_banner", "cfo_wide", "cfo_ribbon", "cfo_norig", "cfo_bush", "cfo_curtain", "cfo_mouth", "cfo_wall", "cfo_mosaic", "cfo_door"];
        var all = new List<DbId>();
        for (int part = 0; part < 20; part++)
        {
            AsOne($"part {part}", () =>
            {
                for (int f = 0; f < 24; f++)
                {
                    for (int deed = Next(4); deed > 0; deed--)
                    {
                        all.RemoveAll(static id => !SceneDb.Objects.Valid(id));
                        if (all.Count < 6 || all.Count < 18 && Next(4) == 0) { int k = Next(kinds.Length); all.Add(k < 4 ? One(kinds[k], new Vector3(Next(8), Next(8), 0f)) : Make(kinds[k], new Vector3(Next(8), Next(8), 0f))); continue; }
                        DbId a = all[Next(all.Count)], b = all[Next(all.Count)];
                        switch (Next(16))
                        {
                            case 0: Ends(a); break;
                            case 1: Goes(a, new Vector3(Next(8), Next(8), Next(2))); break;
                            case 2 or 3 or 4: Goes(a, SceneDb.ObjPos[a.Index] + new Vector3(0.0625f * (Next(5) - 2), 0.0625f * (Next(5) - 2), 0f)); break;
                            case 5: Faces(a, Turn(Vector3.UnitZ, Next(8) * 0.25f)); break;
                            case 6: if (SceneDb.ObjPartCount[b.Index] > 1 && a.Value != b.Value) Rides(a, b, PartTree.NameOf(PartOf(b, 1))); break;
                            case 7: Leaves(a); break;
                            case 8: Plays(a, Next(2) == 0 ? "walk" : "opening1", fade: Next(2) * 0.25f); break;
                            case 9: Plays(a, Next(2) == 0 ? "talk" : "sing", fade: Next(3) * 0.25f); break;
                            case 10: if (SceneDb.ObjPartCount[a.Index] > 9) { DbId worn = Grows(a, Next(2) == 0 ? "cfo_cape" : "cfo_braid", Next(2) == 0 ? "torso_g" : "head_g"); if (SceneDb.Objects.Valid(worn)) all.Add(worn); } break;
                            case 11: Becomes(a, kinds[Next(kinds.Length)]); break;
                            case 12: WorldImpulses.Blast(new Vector3(Next(8), Next(8), 0.5f), 2f + Next(6)); break;
                            case 13: AlloyWind.AddGust(new Vector3(Next(8), Next(8), 1f), 1f + Next(4), 0.25f * Next(4), Next(6)); break;
                            case 14: SceneDb.ObjVisible[a.Index] = !SceneDb.ObjVisible[a.Index]; break;
                            case 15: DbAnim.ClothSaid.Passes(50_000_000); break;
                        }
                    }
                    _dt = Next(8) switch { 0 => 0f, 1 => 0.25f, 2 => 1f / 144f, 3 => 1f / 60f, _ => 1f / 32f };
                    if (Next(40) == 0) Dangly.Motion.SetTransient(Dangly.Motion.V == Dangly.MotionAuto ? Dangly.MotionVanilla : Dangly.MotionAuto);
                    if (Next(60) == 0) DbAnim.DanglyBonesContextLost();
                    if (Next(30) == 0) Eye(new Vector3(0f, -6f - 60f * Next(3), 6f), Vector3.UnitY, 400f);
                    Frame($"frame {f}");
                }
            });
        }
        _dt = 1f / 32f; Dangly.Motion.SetTransient(Dangly.MotionAuto); Frames("a quiet end", 2);
        foreach (DbId id in all) Ends(id); Frames("everybody has gone", 2);
    }
}
