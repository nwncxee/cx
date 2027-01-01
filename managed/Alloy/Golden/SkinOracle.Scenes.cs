using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;
using CX.Services.Anim;

namespace CX.Alloy;

internal sealed unsafe partial class SkinScript
{
    private protected override void Play()
    {
        Chapter("one body", OneBody);
        Chapter("bones by name", ByName);
        Chapter("bones by number", ByNumber);
        Chapter("shares", SharesOfAll);
        Chapter("what is worn", Dressed);
        Chapter("pieces on pieces", OnPieces);
        Chapter("bodies replaced", Replaced);
        Chapter("seams", Seams);
        Chapter("seams that are not sewn", NotSewn);
        Chapter("one after another", Bursts);
        Chapter("sizes", AllSizes);
        Chapter("not finite", NotFinite);
        Chapter("rows handed on", HandedOn);
        Chapter("an area ends", AreaEnds);
        Chapter("far off", FarOff);
        Chapter("time", Time);
        Chapter("asked beside the step", Beside);
        Chapter("in panels", Panels);
        Chapter("a long session", LongSession);
        Chapter("just so and just not", JustNot);
        Chapter("light that turns, and two skins", TwoSkins);
    }

    private static void Walks(DbId id) => Plays(id, "walk", 1f, RunFlags.Loop | RunFlags.NoFadeIn);

    private void OneBody()
    {
        Frames("nobody", 1);
        DbId man = One("sfo_man");
        Frames("stands", 3);
        Walks(man); Frames("walks", 12); Runs("walks on", 40);
        DbAnim.PlayAnimation(man, null, 1f, 0, 0f); Frames("stops", 3);
        Bends(man, "torso_g", Turn(Vector3.UnitZ, 1f)); Frames("is turned", 2); Puts(man, "pelvis_g", new Vector3(0f, 0.5f, 0f)); Frames("is moved", 2); Puts(man, "lhand_g", new Vector3(9f, 9f, 9f)); Frames("a bone that is not his skin's", 2);
        Goes(man, new Vector3(3f, 2f, 0f)); Frames("goes", 2); Faces(man, Turn(Vector3.UnitZ, 1f)); Frames("turns", 2);
        int skin = Named(man, "torso_s");
        SceneDb.PartEnabled[skin] = false; DbAnim.PoseWritten(man); Frames("off", 2); SceneDb.PartEnabled[skin] = true; DbAnim.PoseWritten(man); Frames("on", 2);
        SceneDb.PartMerged[skin] = true; DbAnim.PoseWritten(man); Frames("merged", 2); SceneDb.PartMerged[skin] = false; DbAnim.PoseWritten(man); Frames("on its own", 2);
        SceneDb.ObjVisible[man.Index] = false; Bends(man, "torso_g", Turn(Vector3.UnitX, 1f)); Frames("not seen", 2); SceneDb.ObjVisible[man.Index] = true; Frames("seen", 2);
        DbId other = One("sfo_man", new Vector3(2f, 0f, 0f)); Walks(other); Frames("two", 4); Ends(man); Frames("one goes", 3); man = One("sfo_ogre"); Frames("another comes", 3);
    }

    private void ByName()
    {
        foreach (string on in (string[])["sfo_man", "sfo_bare", "sfo_twins"])
            foreach (string cloth in (string[])["sfo_case", "sfo_lost", "sfo_roots", "sfo_twice", "sfo_strange", "sfo_wide", "sfo_wider", "sfo_stated"])
            {
                DbId man = One(on), worn = Grows(man, cloth, "rootdummy");
                Frames($"{cloth} on {on}", 2); Bends(man, "torso_g", Turn(Vector3.UnitZ, 1f)); Puts(man, "neck_g", new Vector3(0f, 1f, 0f)); Frames($"{cloth} on {on}, bent", 2);
                if (SceneDb.Objects.Valid(worn)) Ends(worn); Ends(man); Frame($"{cloth} on {on}, gone");
            }
        foreach (string alone in (string[])["sfo_twice", "sfo_lost", "sfo_roots", "sfo_stated"])
        {
            DbId it = Make(alone); Frames($"{alone} alone", 2); Puts(it, "tail_g", new Vector3(1f, 0f, 0f)); Frames($"{alone} alone, moved", 2);
            DbId man = One("sfo_man"); Rides(it, man, "torso_g"); Frames($"{alone} carried", 2); Bends(man, "torso_g", Turn(Vector3.UnitZ, 1f)); Frames($"{alone} carried, bent", 2); Ends(it); Ends(man); Frame($"{alone}, gone");
        }
    }

    private void ByNumber()
    {
        foreach (string form in (string[])["sfo_list", "sfo_list_bound", "sfo_list_short", "sfo_map", "sfo_map_bound", "sfo_map_short", "sfo_map_torn", "sfo_map_twice", "sfo_map_none", "sfo_list_none", "sfo_list_wild", "sfo_map_far", "sfo_map_low", "sfo_chain", "sfo_listed"])
        {
            DbId man = One(form); Frames($"{form}", 2); Walks(man); Frames($"{form} walks", 3); Bends(man, "torso_g", Turn(Vector3.UnitX, 1f)); Puts(man, "c20", new Vector3(1f, 0f, 0f)); Frames($"{form} bent", 2);
            DbId other = One(form, new Vector3(1f, 1f, 0f)); Frames($"two of {form}", 2); Ends(other); Ends(man); Frame($"{form}, gone");
        }
        foreach (string head in (string[])["sfo_head_map", "sfo_head_bound"])
            foreach (string on in (string[])["sfo_man", "sfo_map_bound", "sfo_bare"])
            {
                DbId man = One(on), worn = Grows(man, head, "rootdummy"); Frames($"{head} on {on}", 2); Bends(man, "neck_g", Turn(Vector3.UnitX, 1f)); Frames($"{head} on {on}, bent", 2);
                Becomes(man, "sfo_ogre"); Frames($"{head} on {on}, replaced", 2); if (SceneDb.Objects.Valid(worn)) Ends(worn); Ends(man); Frame($"{head} on {on}, gone");
            }
        DbId alone = Make("sfo_head_map"); Frames("a map of a body's, alone", 2); DbId horse = One("sfo_man"); Rides(alone, horse, "head_g"); Frames("and carried", 2);
    }

    private void SharesOfAll()
    {
        foreach (string how in (string[])["sfo_less", "sfo_more", "sfo_none", "sfo_six", "sfo_below", "sfo_onlost", "sfo_past", "sfo_nan", "sfo_big"])
        {
            DbId man = One(how), even = One("sfo_man", new Vector3(2f, 0f, 0f)); Frames($"{how}", 2); Bends(man, "torso_g", Turn(Vector3.UnitX, 1f)); Frames($"{how} bent", 2);
            Grows(man, how + "_head", "rootdummy"); Grows(even, how + "_head", "rootdummy"); Frames($"{how} with a head", 3);
            Bends(man, "neck_g", Turn(Vector3.UnitX, 1f)); Bends(even, "neck_g", Turn(Vector3.UnitX, 1f)); Frames($"{how} with a head, bent", 2); Ends(man); Ends(even); Frame($"{how}, gone");
        }
    }

    private void Dressed()
    {
        DbId man = One("sfo_man"); Frames("bare", 2);
        DbId head = Grows(man, "sfo_head", "rootdummy"); Frames("a head", 3); DbId glove = Grows(man, "sfo_glove", "rhand_g"); Frames("a glove", 3); DbId ring = Grows(glove, "sfo_ring", "sfo_glove"); Frames("a ring on the glove", 3);
        Walks(man); Frames("walks", 6); Runs("walks on", 30);
        DbId robe = Make("sfo_robe"); Rides(robe, man, "sfo_man"); Frames("a robe that is carried", 3); Walks(robe); DbAnim.SetSynchronizeAnimations(robe, true); Frames("and walks with him", 4); Ends(robe); Frames("and is laid off", 2);
        DbId grown = Grows(man, "sfo_robe", "rootdummy"); Frames("a robe that is grown", 4); Ends(grown); Frames("and gone", 2);
        Ends(head); Frames("no head", 3); head = Grows(man, "sfo_head_four", "rootdummy"); Frames("another head", 3);
        Say($"amputated {_call.Amputate(man, "rhand_g")}"); Frames("the hand goes", 3); Grows(man, "sfo_glove", "rhand_g"); Frames("and is back", 3);
        SceneDb.PartEnabled[PartOf(head, 1)] = false; DbAnim.TreeChanged(head); Frames("a head that is off", 3); SceneDb.PartEnabled[PartOf(head, 1)] = true; DbAnim.TreeChanged(head); Frames("and on", 3);
        SceneDb.PartMerged[Named(man, "torso_s")] = true; DbAnim.TreeChanged(man); Frames("a torso that is drawn with another", 3); SceneDb.PartMerged[Named(man, "torso_s")] = false; DbAnim.TreeChanged(man); Frames("and is not", 3);
        DbId horse = One("tfo_horse", new Vector3(3f, 0f, 0f)); Walks(horse); Rides(man, horse, "saddle"); Frames("mounted", 4); Leaves(man); Frames("and off", 3);
        Ends(man); Frames("he goes", 2);
    }

    private void OnPieces()
    {
        DbId man = One("sfo_man"), on = man; var all = new List<DbId>();
        for (int k = 0; k < 10; k++) { on = Grows(on, k % 2 == 0 ? "sfo_head" : "sfo_glove", k == 0 ? "rootdummy" : k % 2 == 0 ? "sfo_glove" : "own"); all.Add(on); Frames($"{k + 1} deep", 2); }
        Walks(man); Frames("walks", 4); Bends(all[4], "own", Turn(Vector3.UnitX, 1f)); Frames("the fifth is bent", 2); Ends(all[6]); Frames("the seventh goes", 3); Ends(all[1]); Frames("the second goes", 3);
        foreach (DbId id in all) if (SceneDb.Objects.Valid(id)) { Ends(id); Frame("one more goes"); }
    }

    private void Replaced()
    {
        foreach (string to in (string[])["sfo_ogre", "sfo_thin", "sfo_bare", "sfo_map_bound", "sfo_twins", "tfo_crate"])
        {
            DbId man = One("sfo_man"), head = Grows(man, "sfo_head", "rootdummy"); Walks(man); Frames($"before {to}", 3);
            Becomes(man, to); Frames($"is {to}", 4); Becomes(head, "sfo_head_four"); Frames($"is {to}, with another head", 3); Becomes(man, "sfo_man"); Frames($"was {to}", 3);
            Walks(man); DbAnim.SetVisualScale(man, 2f, 0.25f); Frames($"was {to}, and grows", 6); Ends(man); if (SceneDb.Objects.Valid(head)) Ends(head); Frame($"{to} is over");
        }
    }

    private static readonly string[] Heads = ["sfo_head", "sfo_head_even", "sfo_head_wide", "sfo_head_hard", "sfo_head_soft", "sfo_head_bare", "sfo_head_flat", "sfo_head_four", "sfo_head_own", "sfo_head_map", "sfo_head_bound"];

    private void Seams()
    {
        foreach (string body in (string[])["sfo_man", "sfo_map", "sfo_map_bound", "sfo_list_bound", "sfo_twins_map", "sfo_thin"])
            foreach (string head in Heads)
            {
                DbId man = One(body); Grows(man, head, "rootdummy"); Frames($"{head} on {body}", 2); Bends(man, "neck_g", Turn(Vector3.UnitX, 1f)); Frames($"{head} on {body}, bent", 2); Ends(man); Frame($"{head} on {body}, gone");
            }
        DbId three = One("sfo_man"); foreach (string head in Heads[..5]) Grows(three, head, "rootdummy"); Frames("five heads", 3); Bends(three, "neck_g", Turn(Vector3.UnitX, 1f)); Frames("five heads, bent", 2); Ends(three); Frame("five heads, gone");
        DbId some = One("sfo_man"); Grows(some, "sfo_some", "rootdummy"); Frames("thirty heads", 2); Ends(some); Frame("thirty heads, gone");
        DbId[] same = [.. Enumerable.Range(0, 3).Select(k => One("sfo_man", new Vector3(k, 0f, 0f)))]; foreach (DbId id in same) Grows(id, "sfo_head", "rootdummy"); Frames("three who are alike", 3); Ends(same[0]); Frames("two", 2); Ends(same[2]); Frames("one", 2);
        DbAnim.TreeChanged(same[1]); Frames("sewn again", 2);
        int torso = Named(same[1], "torso_s"); (SceneDb.PartMtrOverride[torso], SceneDb.PartMtr[torso]) = (true, MtrDef.Parse([], "sfo_other")); DbAnim.TreeChanged(same[1]); Frames("in another material", 2);
    }

    private void NotSewn()
    {
        foreach (string head in (string[])["sfo_head_few", "sfo_head_unseen", "sfo_head_hollow", "sfo_head_empty", "sfo_head_hole", "sfo_head_none", "sfo_head_full", "sfo_many", "sfo_head_great"])
        {
            DbAnim.SkinSaid.SaysAnew();
            DbId man = One("sfo_man"), worn = Grows(man, head, "rootdummy"); Frames(head, 2); DbId second = Grows(man, head == "sfo_head_great" ? "sfo_head_great2" : "sfo_head", "rootdummy"); Frames($"{head} and a good one", 2);
            if (SceneDb.Objects.Valid(worn)) Ends(worn); Frames($"{head} goes", 2); Ends(man); Frame($"{head}, all gone");
        }
    }

    private void Bursts()
    {
        foreach ((string how, double ms) in ((string, double)[])[("everybody at once", DbAnim.SkinSaid.Everybody), ("one a frame", DbAnim.SkinSaid.OneBody)])
        {
            DbAnim.SkinSaid.MaySew(ms);
            DbId[] many = [.. Enumerable.Range(0, 8).Select(k => One(k % 3 == 0 ? "sfo_map_bound" : "sfo_man", new Vector3(k, k % 2, 0f)))];
            for (int k = 0; k < many.Length; k++) Grows(many[k], Heads[k], "rootdummy");
            Walks(many[2]); Frames($"{how}", 10); DbAnim.TreeChanged(many[3]); DbAnim.TreeChanged(many[1]); Frames($"{how}, two again", 4); Ends(many[4]); DbAnim.TreeChanged(many[5]); DbAnim.TreeChanged(many[6]); Ends(many[5]); Frames($"{how}, and one of those who wait goes", 4);
            DbAnim.TreeChanged(many[7]); DbAnim.TreeChanged(many[0]); DbAnim.Settle(); Row($"{how}, a loading picture is up"); Frames($"{how}, it is over", 3);
            foreach (DbId id in many) Ends(id); Frames($"{how}, gone", 2);
        }
        DbAnim.SkinSaid.MaySew(DbAnim.SkinSaid.Everybody);
    }

    private void AllSizes()
    {
        foreach (string body in (string[])["sfo_man", "sfo_map_bound", "sfo_mirror", "sfo_zero", "sfo_ogre"])
        {
            DbId man = One(body); Grows(man, "sfo_head", "rootdummy"); Frames($"{body}", 2);
            foreach (float by in (float[])[0.5f, 3f, 1e-4f, -1f, 0f, 1f]) { DbAnim.SetVisualScale(man, by, 0f); Frames($"{body} x{F(by)}", 2); }
            foreach (float by in (float[])[2f, -1f, 0f, 1f]) { Sizes(man, "torso_g", by); Frames($"{body}, a bone x{F(by)}", 2); }
            foreach (float by in (float[])[2f, 0f, 1f]) { Sizes(man, "torso_s", by); Frames($"{body}, its skin x{F(by)}", 2); }
            Plays(man, "shrink"); Frames($"{body} shrinks", 10); Ends(man); Frame($"{body}, gone");
        }
    }

    private void NotFinite()
    {
        foreach (float odd in (float[])[float.NaN, float.PositiveInfinity, float.NegativeInfinity, 1e30f, 1e-30f])
        {
            DbId man = One("sfo_man"), map = One("sfo_map_bound", new Vector3(2f, 0f, 0f)); foreach (DbId id in (DbId[])[man, map]) Grows(id, "sfo_head", "rootdummy"); string odds = F(odd); Frames($"before {odds}", 2);
            foreach (DbId id in (DbId[])[man, map])
            {
                string who = id.Value == man.Value ? "he" : "the other";
                Puts(id, "torso_g", new Vector3(odd, 0f, 0f)); Frames($"{who}: a bone at {odds}", 2); Puts(id, "torso_g", new Vector3(0f, 0f, 0.25f)); Frames($"{who}: a bone back from {odds}", 2);
                Bends(id, "neck_g", new Quaternion(odd, 0f, 0f, 1f)); Frames($"{who}: a turn of {odds}", 2); Bends(id, "neck_g", Quaternion.Identity); Sizes(id, "torso_s", odd); Frames($"{who}: a skin x{odds}", 2); Sizes(id, "torso_s", 1f); Frames($"{who}: as it was, after {odds}", 2);
                DbAnim.TreeChanged(id); Frames($"{who}: sewn again after {odds}", 2);
            }
            Goes(man, new Vector3(odd, 0f, 0f)); Frames($"he is at {odds}", 2); Ends(man); Ends(map); Frame($"gone after {odds}");
        }
        DbId wild = One("sfo_wild"); Grows(wild, "sfo_head", "rootdummy"); Frames("a body whose bones are nowhere", 3);
    }

    private void HandedOn()
    {
        string[] bodies = ["sfo_man", "sfo_map_bound", "sfo_bare", "sfo_ogre", "sfo_list", "tfo_crate"];
        for (int k = 0; k < 12; k++)
        {
            DbId man = One(bodies[k % 6], new Vector3(k, 0f, 0f)), head = SceneDb.ObjPartCount[man.Index] > 2 ? Grows(man, Heads[k % Heads.Length], "rootdummy") : default; Walks(man); Frames($"round {k}", 2);
            if (k % 3 == 0) { Ends(man); man = One(bodies[(k + 1) % 6]); Frames($"round {k}, the row is another's in the same frame", 2); }
            else if (k % 3 == 1) { PartTree.Build(man, ModelCache.Acquire(bodies[(k + 2) % 6])!); Frames($"round {k}, parts built anew with no word of it", 2); DbAnim.TreeChanged(man); Frames($"round {k}, and the word", 2); }
            else { DbAnim.StitchDropPart(Named(man, SceneDb.ObjPartCount[man.Index] > 11 ? "torso_s" : PartTree.NameOf(PartOf(man, 0)))); DbFeed.InitPart(PartOf(man, 0)); Frames($"round {k}, a part record wiped", 2); }
            if (SceneDb.Objects.Valid(head)) Ends(head); Ends(man); Frame($"round {k} is over");
        }
    }

    private void AreaEnds()
    {
        for (int round = 0; round < 3; round++)
        {
            DbId man = One("sfo_man", new Vector3(0f, 4f, 0f)), other = One("sfo_ogre"); Grows(man, "sfo_head", "rootdummy"); Grows(other, "sfo_head_four", "rootdummy"); Walks(man); Frames($"area {round}", 4);
            if (round == 1) { DbAnim.TreeChanged(man); for (int k = 0; k < 3; k++) { DbAnim.Settle(); Row($"a loading picture is up {k}"); } _dt = 4f; Frame("and one long frame"); _dt = 1f / 32f; }
            if (round == 2) { DbFeed.ContextLost(); Frames("the device is lost", 2); }
            nint old = SceneDb.SceneFacade[_world.Index]; _call.DestroyScene(old); DbAnim.Settle(); Row($"area {round} is gone"); _world = _call.NewScene("sceneArea"); _call.InitGrid(SceneDb.SceneFacade[_world.Index], 8, 8, 1);
            if (SceneDb.Objects.Valid(man)) { ObjectSlots.JoinScene(man, Shell(man), _world, SceneDb.SceneFacade[_world.Index]); Frames($"he goes on from area {round}", 3); Ends(man); }
            if (SceneDb.Objects.Valid(other)) Ends(other); Frames($"after area {round}", 2);
        }
    }

    private void FarOff()
    {
        DbId[] line = [.. Enumerable.Range(0, 8).Select(k => One("sfo_man", new Vector3(0f, k * 12 - 12, 0f)))]; foreach (DbId id in line) { Grows(id, "sfo_head", "rootdummy"); Walks(id); } Frames("a line that goes far", 6); Runs("on", 30);
        Eye(new Vector3(0f, -20f, 6f), -Vector3.UnitY); Frames("nobody is seen", 4); DbAnim.TreeChanged(line[1]); DbId late = One("sfo_ogre", new Vector3(1f, 20f, 0f)); Grows(late, "sfo_head", "rootdummy"); Frames("one is dressed meanwhile, one comes", 4); Runs("for long", 40);
        Eye(new Vector3(0f, -20f, 6f), Vector3.UnitY); Frames("seen again", 4); for (int k = 0; k < 6; k++) { Goes(line[0], new Vector3(0f, k * 20f, 0f)); Frames($"one goes off, {k}", 2); }
        foreach (float dt in (float[])[0.2f, 0.004f]) { _dt = dt; Frames($"by {F(dt)}", 4); }
    }

    private void Time()
    {
        DbId man = One("sfo_man"); Grows(man, "sfo_head", "rootdummy"); Walks(man);
        foreach (float dt in (float[])[0f, 1e-6f, 0.5f, 7f, -0.1f, float.NaN, 1f / 32f]) { _dt = dt; Frames($"by {F(dt)}", 4); }
        for (int k = 0; k < 12; k++) { _dt = k % 3 == 0 ? 0f : k % 3 == 1 ? 0.25f : 0.001f; Frame($"uneven {k}"); }
        _dt = 1f / 32f; Runs("hours", 400);
        foreach (Knob<bool> knob in (Knob<bool>[])[AnimKnobs.Enabled, PoseScript.Knob("curves"), PoseScript.Knob("crossfade")]) { bool was = knob.V; knob.SetTransient(!was); Frames($"{knob.Key} turned", 4); knob.SetTransient(was); Frames($"{knob.Key} back", 3); }
    }

    private void Beside()
    {
        DbId man = One("sfo_man"), head = Grows(man, "sfo_head", "rootdummy"); Walks(man); int trees = DbAnim.SkinSaid.GenOf(man);
        void Ask(string when)
        {
            foreach (int p in (int[])[Named(man, "torso_s"), PartOf(head, 1), PartOf(man, 0)]) Say($"{when} {DbAnim.SkinSaid.Asked(p)}");
            for (uint k = 0; k < 4; k++) Say(DbAnim.SurfaceSpot(man, -10f, 10f, k, out Vector3 at, out int parts) ? $"{parts} drips at {V(at)}" : $"{parts} drips not");
            Say($"{DbAnim.SkinSaid.Asked(-1)} {DbAnim.SkinSaid.Asked(SceneDb.MaxParts)} trees {DbAnim.SkinSaid.GenOf(man) - trees}");
        }
        Ask("before a frame"); Frame("asked before a frame"); _between = () => Ask("between"); Frames("asked in between", 6); _between = null;
        DbAnim.TreeChanged(head); Ask("owed a seam"); Frames("asked while a seam is owed", 2); Goes(man, new Vector3(1f, 2f, 3f)); Ask("moved"); Frames("asked when he had moved", 2);
        _between = () => { DbAnim.TreeChanged(man); DbAnim.ComposeFor(man); }; Frames("changed in between", 3); _between = () => DbAnim.AnimateObject(man, 0.03125f); Frames("stepped in between", 3); _between = null; Frames("and no more", 3);
        foreach (int o in Living()) if (SceneDb.Objects.IdAt(o).Value != man.Value) Ends(SceneDb.Objects.IdAt(o)); Ask("without a piece"); Frame("asked without a piece");
    }

    private void Panels()
    {
        DbId doll = Make("sfo_man", default, _panel), head = Grows(doll, "sfo_head", "rootdummy"), man = One("sfo_man"); _panels = true; Frames("one in a panel", 3); Walks(doll); Walks(man); Frames("they walk", 6);
        DbAnim.SkinSaid.MaySew(DbAnim.SkinSaid.OneBody); DbAnim.TreeChanged(doll); DbId other = Make("sfo_ogre", default, _panel); Grows(other, "sfo_head_four", "rootdummy"); Grows(man, "sfo_head", "rootdummy"); Frames("three to sew, two of them in the panel", 5); DbAnim.SkinSaid.MaySew(DbAnim.SkinSaid.Everybody);
        Ends(head); Frames("the doll has no head", 3);
    }

    private void LongSession()
    {
        uint seed = 0x6C078965;
        int Next(int n) { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; return (int)(seed % (uint)n); }   // not-an-offset: xorshift
        string[] bodies = ["sfo_man", "sfo_map_bound", "sfo_list", "sfo_ogre", "sfo_bare", "sfo_less", "sfo_six"], clothes = [.. Heads, "sfo_glove", "sfo_ring", "sfo_robe", "sfo_case", "sfo_lost", "sfo_stated"], nodes = ["rootdummy", "torso_g", "rhand_g"];
        var all = new List<DbId>();
        for (int part = 0; part < 20; part++)
            AsOne($"part {part}", () =>
            {
                _was.Clear();
                for (int frame = 0; frame < 30; frame++)
                {
                    all.RemoveAll(static id => !SceneDb.Objects.Valid(id));
                    for (int k = Next(5); k >= 0; k--)
                    {
                        DbId any = all.Count == 0 ? default : all[Next(all.Count)];
                        switch (any.IsNull ? 0 : Next(10))
                        {
                            case 0 or 1: if (all.Count < 24) { all.Add(One(bodies[Next(bodies.Length)], new Vector3(Next(12) - 6, Next(30) - 10, 0f))); } break;
                            case 2 or 3 or 4: Grows(any, clothes[Next(clothes.Length)], nodes[Next(3)]); break;
                            case 5: { int[] worn = [.. Living().Where(i => SceneDb.ObjAttachTo[i] == any)]; if (worn.Length != 0) Ends(SceneDb.Objects.IdAt(worn[Next(worn.Length)])); break; }
                            case 6: Becomes(any, bodies[Next(bodies.Length)]); break;
                            case 7: Walks(any); break;
                            case 8: if (Next(3) == 0) Ends(any); break;
                            default: { int p = PartOf(any, Next(SceneDb.ObjPartCount[any.Index])); SceneDb.PartRot[p] = Turn(Vector3.UnitY, Next(3)); DbAnim.PoseWritten(any); break; }
                        }
                    }
                    Frame($"frame {frame}");
                }
            });
        _was.Clear(); Frame("then");
    }

    /// <summary>What is sewn and what is not where a hair's breadth decides: how far apart, how sharp an edge, how deep down.</summary>
    private void JustNot()
    {
        foreach (string head in (string[])["sfo_head_near", "sfo_head_off", "sfo_head_edge", "sfo_head_bend"])
        {
            DbId man = One("sfo_man"); Grows(man, head, "rootdummy"); Frames(head, 2); Bends(man, "neck_g", Turn(Vector3.UnitX, 1f)); Frames($"{head}, bent", 2); Ends(man); Frame($"{head}, gone");
        }
        DbId body = One("sfo_man"), on = body; string at = "rootdummy"; var all = new List<DbId>();
        foreach (string head in (string[])["sfo_head_own", "sfo_head_soft", "sfo_head_hard", "sfo_head_even"]) { on = Grows(on, head, at); at = head; all.Add(on); Frames($"{all.Count} one in the other", 2); }
        Bends(body, "neck_g", Turn(Vector3.UnitX, 1f)); Frames("one in the other, bent", 2); Ends(all[2]); Frames("without the third", 2); Ends(body); Frame("one in the other, gone");
        DbId other = One("sfo_man"), worn = Grows(other, "sfo_head", "rootdummy");
        foreach (string node in (string[])["torso_g", "rhand_g", "rootdummy"]) { Rides(worn, other, node); Frames($"moved to {node}", 2); Bends(other, "torso_g", Turn(Vector3.UnitZ, 1f)); Frames($"moved to {node}, bent", 2); }
        Ends(other); Frame("moved, gone");
    }

    private void TwoSkins()
    {
        foreach (string worn in (string[])["sfo_head_twist", "sfo_pair"])
        {
            DbId man = One("sfo_man"); Grows(man, worn, "rootdummy"); Frames(worn, 2); Bends(man, "neck_g", Turn(Vector3.UnitX, 1f)); Frames($"{worn}, bent", 2); Walks(man); Frames($"{worn}, walks", 3);
            Grows(man, worn == "sfo_pair" ? "sfo_head_twist" : "sfo_pair", "rootdummy"); Frames($"{worn} and the other", 3); Ends(man); Frame($"{worn}, gone");
        }
    }
}
