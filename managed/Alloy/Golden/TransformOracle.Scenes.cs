using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

internal unsafe partial class TransformScript
{
    private protected virtual void Play()
    {
        Chapter("standing", Standing);
        Chapter("dressed", Dressed);
        Chapter("riders", Riders);
        Chapter("slowly", Slowly);
        Chapter("thrown", Thrown);
        Chapter("scales", Scales);
        Chapter("the order", Order);
        Chapter("rings", Rings);
        Chapter("a long chain", LongChain);
        Chapter("handed on", HandedOn);
        Chapter("another model", AnotherModel);
        Chapter("anchors that go", Anchors);
        Chapter("tiles and doors", Tiles);
        Chapter("levels", Levels);
        Chapter("levels by a hair", ByAHair);
        Chapter("the camera", Camera);
        Chapter("shadows", ShadowsIn);
        Chapter("lights", Lights);
        Chapter("two views", TwoViews);
        Chapter("an area ends", AreaEnds);
        Chapter("time", Time);
        Chapter("knobs", Knobs);
        Chapter("not finite", NotFinite);
        Chapter("by a script", ByScript);
        Chapter("behaviours", Behaviours);
        Chapter("labels", Labels);
        Chapter("in the middle", InTheMiddle);
        Chapter("the pose layer", PoseLayer);
        Chapter("asked", Asked);
        Chapter("parts by hand", ByHand);
        Chapter("a crowd", Crowd);
        Chapter("two changes at once", Pairs);
        Chapter("a long session", LongSession);
        Chapter("parts of pieces", OfPieces);
        Chapter("pieces that are not shown", PiecesNotShown);
        Chapter("a carrier that goes", CarrierGoes);
    }

    private void Standing()
    {
        Frames("nobody", 2);
        DbId crate = Make("tfo_crate", new Vector3(1, 2, 0));
        Frames("a crate", 3);
        Goes(crate, new Vector3(1.5f, 2, 0)); Frames("it moves", 2);
        Goes(crate, new Vector3(1.5f, 2, 0)); Frames("to where it is", 2);
        Faces(crate, Turn(Vector3.UnitZ, 1f)); Frames("it turns", 2);
        Faces(crate, new Quaternion(0f, 0f, -MathF.Sqrt(0.5f), -MathF.Sqrt(0.5f))); Frames("to the same turn, said otherwise", 2);
        Goes(crate, new Vector3(1.500001f, 2, 0)); Frames("by next to nothing", 2);
        foreach (int n in (int[])[1, 2, 3, 17])
        {
            DbId row = Make($"tfo_row{n}", new Vector3(n, 4, 0), null, Turn(Vector3.UnitX, 0.3f));
            Frames($"{n} parts below each other", 2);
            Goes(row, new Vector3(n, 5, 0)); Frame($"{n} parts move");
        }
        DbId empty = Make("tfo_empty", new Vector3(3, 3, 3)); Frames("one with no bounds", 2);
        SceneDb.Touch(empty, Dirty.Material); Frame("a mark that is not of its place");
        SceneDb.Touch(empty, Dirty.Xform); Frame("and one that is");
        DbId man = Being("tfo_man", new Vector3(0, 3, 0)); Frames("a man", 3);
        Plays(man, "walk"); Frames("walks on the spot", 6);
        for (int k = 1; k <= 8; k++) { Goes(man, new Vector3(k * 0.0625f, 3, 0)); Frame($"and on, frame {k}"); }
        Plays(man, "pause", 1f, RunFlags.Loop, 0.25f); Runs("comes to rest", 40);
        DbAnim.PlayAnimation(man, null, 1f, 0, 0f); Frames("and stands still", 3);
        DbAnim.ForCheck.Again(); Frame("everything anew");
        SceneDb.ObjFlags[crate.Index] |= ObjFlag.Static; SceneDb.Touch(crate, Dirty.Xform); Frame("a thing of the area");
        SceneDb.PartPos[PartOf(crate, 1)] += new Vector3(0, 0, 0.5f); SceneDb.TouchPart(PartOf(crate, 1), Dirty.Xform); Frames("one part of it moves", 2);
        SceneDb.PartPos[PartOf(crate, 1)] += new Vector3(0, 0, 0.000005f); SceneDb.TouchPart(PartOf(crate, 1), Dirty.Xform); Frame("by less than is told");
        DbId none = Make("tfo_crate", new Vector3(9, 9, 0), default(DbId)); Frames("one in no scene", 2);
        Goes(none, new Vector3(9, 8, 0)); Frame("which moves");
    }

    /// <summary>A creature with everything it can wear and hold, each on another part of it or of what is worn.</summary>
    private List<DbId> Outfit(string body, Vector3 at, bool plays = true)
    {
        DbId man = Being(body, at);
        DbId head = Grows(man, "tfo_head", "head"), hand = Grows(man, "tfo_hand", "rhand"), helm = Make("tfo_helm"), sword = Make("tfo_sword"), torch = Make("tfo_torch"), glow = Make("tfo_flame"), wings = Make("tfo_wings"), tail = Make("tfo_tail"), aura = Make("tfo_flame");
        Rides(helm, man, "hair"); Rides(helm, head, "head_g"); Rides(sword, man, "rhand"); Rides(torch, man, "lhand"); Rides(glow, sword, "tip", 3); Rides(wings, man, "wings"); Rides(tail, man, "tail"); Rides(aura, man, "impact", 3);
        DbAnim.SetSynchronizeAnimations(wings, true);
        if (plays) { Plays(man, "walk"); Plays(wings, "walk"); Plays(torch, "burn"); }
        return [man, head, hand, helm, sword, torch, glow, wings, tail, aura];
    }

    private void Dressed()
    {
        List<DbId> of = Outfit("tfo_man", new Vector3(0, 4, 0), plays: false);
        DbId man = of[0], sword = of[4], glow = of[6], wings = of[7];
        Frames("dressed", 3);
        Goes(man, new Vector3(1, 4, 0)); Frames("moves", 2);
        Faces(man, Turn(Vector3.UnitZ, 0.7f)); Frames("turns", 2);
        Plays(man, "walk"); Plays(wings, "walk"); Plays(of[5], "burn"); Frames("walks", 8);
        for (int k = 1; k <= 6; k++) { Goes(man, new Vector3(1 + k * 0.125f, 4, 0)); Faces(man, Turn(Vector3.UnitZ, 0.7f + k * 0.1f)); Frame($"walks on, frame {k}"); }
        Runs("walks on the spot", 48);
        Plays(man, "hit", 1f, 0); Frames("strikes", 4); Runs("and is done", 24);
        Rides(sword, man, "lhand"); Frames("the sword is in the other hand", 2);
        Leaves(sword); Frames("and dropped", 3);
        Goes(sword, new Vector3(5, 5, 0)); Frames("and lies elsewhere, with what is on it", 2);
        Rides(sword, man, "nowhere"); Frame("on a part he has not");
        Rides(sword, man, ""); Frames("on none by name", 2);
        Say($"amputated {_call.Amputate(man, "rhand")}"); Frames("the hand goes", 2);
        DbId again = Grows(man, "tfo_hand", "rhand"); Rides(sword, man, "grip"); Frames("another hand, and the sword by its grip", 3);
        DbId arm = Grows(man, "tfo_forearm", "rforearm_g"); DbId last = Grows(arm, "tfo_hand", "wrist"); Rides(glow, last, "grip", 3); Frames("a forearm, and a hand on that", 4);
        Plays(man, "shrink", 1f, RunFlags.NoFadeIn); Frames("the arm shrinks away", 12);
        Plays(man, "walk", 1f, RunFlags.Loop | RunFlags.NoFadeIn); Frames("and comes back", 6);
        _call.Gate(Shell(man), "rbicep_g", false); Frames("an arm is not shown", 2);
        _call.Gate(Shell(man), "rbicep_g", true); Frames("and shown", 2);
        Ends(again); Frame("the hand is destroyed"); Ends(wings); Frame("the wings are");
        Ends(man); Frames("and he, with everything on him", 3);
        foreach (string body in (string[])["tfo_ogre", "tfo_skinned"])
        {
            List<DbId> next = Outfit(body, new Vector3(-2, 4, 0));
            Frames($"{body} dressed", 6);
            for (int k = 1; k <= 4; k++) { Goes(next[0], new Vector3(-2 + k * 0.25f, 4, 0)); Frame($"{body} walks, frame {k}"); }
            Runs($"{body} on the spot", 24);
            for (int k = next.Count - 1; k >= 0; k -= 2) Ends(next[k]);
            Frames($"{body} loses every other thing", 2);
            Ends(next[0]); Frames($"{body} is gone", 2);
        }
    }

    private void Riders()
    {
        DbId horse = Being("tfo_horse", new Vector3(0, 5, 0)), man = Being("tfo_man", new Vector3(3, 5, 0)), sword = Make("tfo_sword");
        Rides(sword, man, "rhand"); Frames("apart", 2);
        Rides(man, horse, "saddle"); Frames("mounted", 3);
        Plays(horse, "walk"); Frames("the horse walks", 6);
        Plays(man, "walk"); Frames("and he moves on it", 6);
        for (int k = 1; k <= 12; k++) { Goes(horse, new Vector3(k * 0.1875f, 5, 0)); Faces(horse, Turn(Vector3.UnitZ, k * 0.05f)); if (k % 3 == 0) Frame($"they ride, frame {k}"); else AsOne($"they ride, frame {k}", () => Frame("on")); }
        Goes(man, new Vector3(40, 40, 0)); Frames("he is put elsewhere, and is where he rides", 2);
        DbAnim.SetSynchronizeAnimations(man, true); Frames("in the horse's time", 4); DbAnim.SetSynchronizeAnimations(man, false);
        DbId second = Being("tfo_man", default); Rides(second, man, "impact"); Frames("one behind him", 3);
        Leaves(man); Frames("he is off, with the other", 3);
        DbId wagon = Make("tfo_crate", new Vector3(5, 5, 0)); Rides(horse, wagon, "lid"); Rides(man, horse, "saddle"); Frames("the horse on a wagon", 3);
        Goes(wagon, new Vector3(5.5f, 5, 0.25f)); Frames("which moves", 2);
        Ends(horse); Frames("the horse goes from between them", 3);
        Goes(wagon, new Vector3(6, 5, 0)); Frames("and the wagon on", 2);
        foreach (int mode in (int[])[0, 1, 2, 3, 4, 7, -1])
        {
            DbId on = Make("tfo_crate", new Vector3(2, 8, 1), null, Turn(Vector3.UnitY, 0.4f));
            Rides(on, wagon, "side", mode); Faces(on, Turn(Vector3.UnitX, 0.6f)); Frames($"attached by manner {mode}", 2);
            Goes(wagon, new Vector3(6, 5 + (mode & 7) * 0.5f, 0)); Faces(wagon, Turn(Vector3.UnitZ, (mode & 7) * 0.2f)); Frames($"and carried by manner {mode}", 2);
            Ends(on);
        }
        Frame("the wagon alone");
    }

    /// <summary>What is carried a little at a time: whose spheres are brought up to date at once and whose only after some way, and what
    /// was written with no more said than that it is animated.</summary>
    private void Slowly()
    {
        DbId door = Make("tfo_door", new Vector3(0, 4, 0)), still = Make("tfo_crate"), loose = Make("tfo_crate"), hung = Make("tfo_sword");
        SceneDb.ObjFlags[still.Index] |= ObjFlag.Static;
        Rides(still, door, "knob"); Rides(loose, door, "knob"); Rides(hung, loose, "lid");
        Frames("hung on a door", 3);
        for (int k = 1; k <= 8; k++) { Goes(door, new Vector3(k * 0.0625f, 4, 0)); Frame($"it slides, frame {k}"); }
        foreach (float by in (float[])[0.19f, 0.2f, 0.205f, 0.21f, 0.25f]) { Goes(door, SceneDb.ObjPos[door.Index] + new Vector3(0, by, 0)); Frame($"it slides by {F(by)}"); Goes(door, new Vector3(0, 4, 5)); Frame($"and back from {F(by)}"); }
        for (int k = 1; k <= 8; k++) { Faces(door, Turn(Vector3.UnitZ, k * 0.03f)); Frame($"it turns, frame {k}"); }
        SceneDb.ObjPos[door.Index] = new Vector3(1, 1, 1); Frame("written and not said");
        _check.Expect(DbAnim.XformsAuditedNow() == " objects not drawn where they are 1", $"a door that was put elsewhere and not said to be is found, not{DbAnim.XformsAudited()}");
        SceneDb.Touch(door, Dirty.Anim); Frame("said to be animated");
        SceneDb.ObjPos[hung.Index] = new Vector3(2, 2, 2); SceneDb.Touch(hung, Dirty.Material); Frame("said to be painted");
        SceneDb.Touch(hung, Dirty.Anim); Frame("a rider said to be animated");
    }

    private void Thrown()
    {
        DbId man = Being("tfo_man", new Vector3(0, 4, 0)), sword = Make("tfo_sword"), gem = Make("tfo_flame"), rag = Make("tfo_helm");
        Rides(sword, man, "rhand"); Rides(gem, sword, "tip", 3); Rides(rag, sword, "blade"); Plays(man, "walk"); Frames("in his hand", 3);
        Leaves(sword); Plays(gem, "impact"); Frame("thrown");
        for (int k = 1; k <= 24; k++)
        {
            Goes(sword, new Vector3(k * 0.4375f, 4 + k * 0.25f, 1.5f + k * 0.125f - k * k * 0.0078125f)); Faces(sword, Turn(Vector3.UnitY, k * 0.3f));
            if (k % 4 == 1) Frame($"it flies, frame {k}"); else AsOne($"it flies, frame {k}", () => Frame("on"));
        }
        Frames("it lies", 3);
        DbId ogre = Being("tfo_ogre", new Vector3(2, 6, 0)); Rides(sword, ogre, "torso_g"); Plays(ogre, "walk"); Frames("it sticks in another", 6);
        for (int k = 0; k < 6; k++)
        {
            DbId bolt = Make("tfo_bolt", new Vector3(0, 4, 1)), tail = Make("tfo_flame");
            Rides(tail, bolt, "trail", 3); Goes(bolt, new Vector3(k, 5, 1)); Frame($"bolt {k} leaves");
            Goes(bolt, new Vector3(k, 9, 1)); Frame($"bolt {k} flies"); Ends(bolt); if ((k & 1) == 0) Ends(tail); Frame($"bolt {k} is spent");
        }
        Ends(ogre); Frames("whom it stuck in goes", 3);
    }

    private static readonly (string Name, float X)[] Sizes =
        [("one", 1f), ("a half", 0.5f), ("three", 3f), ("minus one", -1f), ("nothing", 0f), ("minus nothing", -0f), ("a thousandth", 0.001f), ("a hair more", 0.0010001f), ("a million", 1e6f), ("a sliver", 1e-30f), ("beyond any square", 1e25f), ("the least there is", float.Epsilon), ("the most there is", float.MaxValue)];

    private void Scales()
    {
        List<DbId> of = Outfit("tfo_man", new Vector3(0, 4, 0));
        Frames("as made", 2);
        foreach ((string name, float x) in Sizes)
            foreach ((int who, string whom) in ((int, string)[])[(0, "he"), (1, "his head"), (4, "his sword"), (6, "what is on the sword")])
                foreach (int channel in (int[])[0, 1])
                {
                    _call.Scale(Shell(of[who]), x, channel); Frame($"{whom} by {name}, channel {channel}");
                    _call.Scale(Shell(of[who]), 1f, channel); AsOne($"{whom} by {name}, channel {channel}, back", () => Frame("on"));
                    SceneDb.ObjScale[of[who].Index] = 1f; SceneDb.Touch(of[who], Dirty.Xform);
                }
        for (int k = 0; k < 10; k++) { _call.Scale(Shell(of[k]), 0.5f + k * 0.25f, k & 1); }
        Frames("each of another size", 4);
        Goes(of[0], new Vector3(1, 5, 0)); Frames("and they move", 3);
        foreach ((string name, float x) in Sizes)
            foreach (int k in (int[])[2, 6, 7])
            {
                SceneDb.PartScale[PartOf(of[0], k)] = x; SceneDb.TouchPart(PartOf(of[0], k), Dirty.Xform); DbAnim.PlayAnimation(of[0], null, 1f, 0, 0f);
                Frame($"part {k} by {name}"); SceneDb.PartScale[PartOf(of[0], k)] = 1f; SceneDb.TouchPart(PartOf(of[0], k), Dirty.Xform);
            }
        foreach (float over in (float[])[0f, 0.125f, 1f])
        {
            DbAnim.SetVisualScale(of[0], 2f, over); Frames($"his looks grow over {F(over)}", 5); Runs($"his looks have grown over {F(over)}", 32);
            DbAnim.SetVisualScale(of[4], 0.25f, over); Frames($"and the sword's shrink over {F(over)}", 5); Runs($"and have shrunk over {F(over)}", 32);
            DbAnim.SetVisualScale(of[0], 1f, 0f); DbAnim.SetVisualScale(of[4], 1f, 0f); Frame($"as they were, {F(over)}");
        }
    }

    private void Order()
    {
        // the rider's row before the carrier's, and after it
        foreach (bool first in (bool[])[true, false])
        {
            string who = first ? "made before" : "made after";
            DbId a = Make("tfo_sword"), b = Make("tfo_crate", new Vector3(3, 3, 0));
            (DbId rider, DbId on) = first ? (a, b) : (b, a);
            Rides(rider, on, "", 0); Frames($"{who}", 2);
            Goes(on, new Vector3(4, 3, 0)); Frames($"{who}: it moves", 2);
            Goes(rider, new Vector3(9, 9, 0)); Goes(on, new Vector3(4, 4, 0)); Frame($"{who}: both do");
            Goes(on, new Vector3(4, 5, 0)); Goes(rider, new Vector3(9, 8, 0)); Frame($"{who}: both, the other first");
            DbId other = Make("tfo_door", new Vector3(-3, 3, 0)); Rides(rider, other, "knob"); Frames($"{who}: on another", 2);
            Goes(on, new Vector3(5, 5, 0)); Frame($"{who}: the first moves without it");
            Plays(other, "opening1", 1f, 0); Frames($"{who}: the other opens", 6);
            Rides(rider, on, ""); Goes(other, new Vector3(-4, 3, 0)); Frame($"{who}: back, and the other moves");
            Ends(on); Frames($"{who}: what carried it goes", 3);
            Goes(rider, new Vector3(1, 1, 1)); Frame($"{who}: it is moved");
            Rides(rider, other, "leaf"); Ends(other); other = Make("tfo_door", new Vector3(-5, 3, 0)); Frames($"{who}: another takes the row of what carried it", 3);
            Ends(rider); Ends(other); Frame($"{who}: all gone");
        }
        // five that ride each other, met in every order
        int[][] orders = [[0, 1, 2, 3, 4], [4, 3, 2, 1, 0], [2, 0, 4, 1, 3], [3, 1, 4, 0, 2]];
        foreach (int[] order in orders)
        {
            string who = string.Join("", order);
            var of = new DbId[5];
            foreach (int k in order) of[k] = Make(k == 0 ? "tfo_horse" : "tfo_sword", new Vector3(k, 6, 0));
            for (int k = 1; k < 5; k++) Rides(of[k], of[k - 1], k == 1 ? "saddle" : "tip", k == 3 ? 3 : 0);
            Frames($"in the order {who}", 2);
            foreach (int k in order) { Goes(of[k], new Vector3(k, 7, 1)); Faces(of[k], Turn(Vector3.UnitX, 0.1f * k)); }
            Frames($"in the order {who}, all moved", 2);
            foreach (int k in order.Reverse()) Goes(of[k], new Vector3(k, 8, 1));
            Plays(of[0], "walk"); Frames($"in the order {who}, and the first walks", 3);
            foreach (int k in order) { Ends(of[k]); AsOne($"in the order {who}, {k} goes", () => Frame("on")); }
        }
    }

    private void Rings()
    {
        DbId a = Make("tfo_sword", new Vector3(1, 1, 0)), b = Make("tfo_sword", new Vector3(2, 1, 0)), c = Make("tfo_sword", new Vector3(3, 1, 0)), rider = Make("tfo_flame");
        Rides(rider, a, "tip"); Rides(a, b, "tip"); Rides(b, c, "tip"); Frames("a chain of three", 2);
        Rides(c, a, "tip"); Frames("which closes", 3);
        Goes(b, new Vector3(5, 5, 0)); Frames("and is pushed", 2);
        Asks(a); Asks(rider); Frame("and asked");
        Leaves(b); Frames("and is opened", 3);
        DbId d = Make("tfo_crate", new Vector3(4, 4, 0)); Rides(d, d, "lid"); Frames("one on itself", 3);
        Goes(d, new Vector3(4, 5, 0)); Frames("moves", 2); Leaves(d); Frames("and lets go", 2);
        DbId e = Make("tfo_sword", new Vector3(6, 1, 0)), f = Make("tfo_sword", new Vector3(7, 1, 0)); Rides(e, f, "tip"); Rides(f, e, "tip"); Frames("two on each other", 2);
        Plays(e, "none"); Goes(e, new Vector3(6, 2, 0)); Frames("moved", 2); Ends(e); Frames("one goes", 3);
    }

    private void LongChain()
    {
        var of = new List<DbId> { Make("tfo_row1", new Vector3(0, 5, 0)) };
        for (int k = 1; k < 300; k++) { of.Add(Make("tfo_row1")); _call.Attach(of[k], of[k - 1], "", 0); }
        _answers.Clear();
        Frames("three hundred in a row", 2);
        Goes(of[0], new Vector3(1, 5, 0)); Frames("the first moves", 3);
        Goes(of[150], new Vector3(1, 5, 0)); Frames("the middle is pushed", 2);
        Asks(of[299]); Asks(of[255]); Asks(of[256]); Frame("the last is asked where it is");
        Leaves(of[100]); Goes(of[100], new Vector3(2, 2, 0)); Frames("the middle lets go", 3);
        Goes(of[0], new Vector3(3, 5, 0)); Frame("the first moves again");
        foreach (float x in (float[])[2f, 1f]) { DbAnim.SetVisualScale(of[0], x, 0f); Frames($"the looks of the first by {F(x)}", 2); }
        Ends(of[50]); Frames("one goes from between", 3);
    }

    private void HandedOn()
    {
        DbId man = Being("tfo_man", new Vector3(0, 4, 0)), sword = Make("tfo_sword"), crate = Make("tfo_crate", new Vector3(3, 3, 0));
        Rides(sword, man, "rhand"); Plays(man, "walk"); Frames("before", 2);
        for (int k = 0; k < 6; k++)
        {
            Ends(man); man = Being(k % 2 == 0 ? "tfo_ogre" : "tfo_man", new Vector3(k, 4, 0)); Frame($"his row goes to another, {k}");
            Rides(sword, man, k == 3 ? "none" : "lhand"); Frame($"who takes the sword, {k}");
            Ends(sword); sword = Make(k % 3 == 0 ? "tfo_helm" : "tfo_sword", new Vector3(k, 6, 0)); Frame($"whose row goes on as well, {k}");
            Rides(sword, man, "rhand"); Plays(man, "walk"); Frame($"and is taken, {k}");
        }
        Ends(crate); Ends(sword); Ends(man);
        DbId[] row = [.. Enumerable.Range(0, 5).Select(k => Make(k == 0 ? "tfo_door" : "tfo_row3", new Vector3(k, 1, 0)))];
        for (int k = 1; k < 5; k++) Rides(row[k], row[0], "leaf"); Frames("four on a door", 2);
        Ends(row[2]); Ends(row[0]); row[0] = Make("tfo_row17", new Vector3(8, 1, 0)); row[2] = Make("tfo_door", new Vector3(9, 1, 0)); Frames("two go, and two take their rows", 3);
        Goes(row[0], new Vector3(8, 2, 0)); Goes(row[2], new Vector3(9, 2, 0)); Frames("and move", 2);
        for (int k = 0; k < 20; k++) { DbId x = Make("tfo_sword"); Rides(x, row[2], "knob"); if (k % 2 == 0) Ends(x); }
        Frames("twenty come and ten go", 2);
        DbId v = Make("tfo_crate", new Vector3(1, 1, 0)); _at.Visual[v.Value] = (new Vector3(0, 0, 1), Quaternion.Identity, 2f, true); DbAnim.SetVisualTransformed(v); DbAnim.SetVisualScale(v, 2f, 0f); Frame("one that is looked at otherwise");
        Ends(v); v = Make("tfo_crate", new Vector3(1, 1, 0)); Frames("and the next on its row is not", 2);
        DbId t = Make("tfo_tree", new Vector3(0, 60, 0)); Frames("a tree far off", 3); Ends(t); t = Make("tfo_crate", new Vector3(0, 60, 0)); Frames("a crate on its row", 2);
    }

    private void AnotherModel()
    {
        List<DbId> of = Outfit("tfo_man", new Vector3(0, 4, 0));
        DbId man = of[0];
        Frames("before", 2);
        foreach (string to in (string[])["tfo_ogre", "tfo_crate", "tfo_skinned", "tfo_man"])
        {
            ModelDef m = ModelCache.Acquire(to)!;
            SceneDb.ObjModel[man.Index] = m;
            PartTree.Build(man, m); SceneDb.Touch(man, Dirty.Tree | Dirty.Xform); DbAnim.TreeChanged(man); DbAnim.ComposeFor(man);
            Frames($"he is {to}", 3);
            Plays(man, "walk"); Goes(man, new Vector3(1, 4, 0)); Frames($"and walks as {to}", 3);
            foreach (DbId id in of.Skip(3)) if (SceneDb.Objects.Valid(id)) Rides(id, man, to == "tfo_crate" ? "lid" : "rhand", 0);
            Frames($"all in one hand of {to}", 2);
        }
    }

    private void Anchors()
    {
        DbId man = Being("tfo_man", new Vector3(0, 4, 0)), sword = Make("tfo_sword"), crate = Make("tfo_crate", new Vector3(4, 4, 0));
        Rides(sword, man, "rhand"); Frames("before", 2);
        int part = SceneDb.ObjAttachPart[sword.Index];
        foreach ((string name, int p) in ((string, int)[])[("none", -1), ("beyond all", SceneDb.MaxParts), ("far below", int.MinValue), ("nobody's", SceneDb.MaxParts - 1), ("another's", PartOf(crate, 1)), ("his own again", part)])
        { SceneDb.ObjAttachPart[sword.Index] = p; SceneDb.Touch(sword, Dirty.Xform); Frames($"on part {name}", 2); Goes(man, SceneDb.ObjPos[man.Index] + new Vector3(0.5f, 0, 0)); Frame($"on part {name}, he moves"); }
        DbId brazier = Make("tfo_brazier", new Vector3(2, 2, 0)); Frames("a fire that a bowl refers to", 2);
        DbId fire = SceneDb.PartRefObj[PartOf(brazier, 2)]; Say(fire.IsNull ? "no fire" : $"fire o{fire.Index}");
        Goes(brazier, new Vector3(2, 3, 0)); Frames("the bowl moves", 2); _call.Scale(Shell(brazier), 2f, 0); Frames("and grows", 2);
        if (!fire.IsNull) { SceneDb.PartRefObj[PartOf(brazier, 2)] = default; SceneDb.Touch(brazier, Dirty.Xform); Frames("which no longer refers to it", 2); }
        DbId head = Grows(man, "tfo_head", "head"), helm = Make("tfo_helm"); Rides(helm, man, "hair"); Frames("a helm on the hair of his head", 2);
        Ends(head); Frames("the head goes", 3);
    }

    private void Tiles()
    {
        nint s = SceneDb.SceneFacade[_world.Index];
        for (int x = 0; x < 3; x++) for (int y = 0; y < 2; y++) _call.SpawnTile(s, (x + y) % 2 == 0 ? "cxtest_tile" : "cxtest_flat", TileBuild.CellPos(x + 1, y + 1, x & 1), (x + y) & 3);
        Frames("six tiles", 3);
        Vector3 at = TileBuild.CellPos(1, 1, 0);
        DbId prop = _call.SpawnStatic(s, "tfo_crate", at + new Vector3(1, 1, 0), new Quaternion(0f, 0f, 0.6f, 0.8f)), lamp = _call.SpawnStatic(s, "tfo_lamp", at + new Vector3(2, 1, 0), Quaternion.Identity);
        Frames("a crate and a lamp that belong to the area", 3);
        DbId door = Make("tfo_door", at + new Vector3(3, 3, 0)), chest = Make("tfo_crate", at + new Vector3(4, 3, 0)), plume = Make("tfo_flame");
        Rides(plume, chest, "lid", 3); Frames("a door and a chest", 3);
        Plays(door, "opening1", 1f, 0); Frames("it opens", 8); Runs("it is open", 20);
        Goes(chest, at + new Vector3(4, 4, 0)); Frames("the chest is moved", 2);
        if (!prop.IsNull) { SceneDb.ObjPos[prop.Index] += new Vector3(0, 0, 0.5f); SceneDb.Touch(prop, Dirty.Xform); Frames("what belongs to the area is", 2); Say($"o{prop.Index}"); }
        if (!lamp.IsNull) { DbId on = Make("tfo_flame"); Rides(on, lamp, "post"); Frames("a flame on what stands", 2); }
        _call.SpawnTile(s, "cxtest_flat", at, 3); Frames("a tile is another", 2);
        _call.At(11, s, TileBuild.CellPos(2, 1, 1)); Frames("and one is taken out", 2);
        _call.Scene(16, s); Frames("the fades are reset", 2);
    }

    private void Levels()
    {
        DbId[] trees = [.. Enumerable.Range(0, 12).Select(k => Make(k % 3 == 2 ? "tfo_bush" : "tfo_tree", new Vector3(k % 2 * 3, k * 6 - 10, 0)))];
        Frames("twelve trees", 5);
        for (int k = 0; k <= 60; k += 4) { Eye(new Vector3(0, -20 + k, 6), Vector3.UnitY); if (k % 20 == 0) Frame($"{k} on"); else AsOne($"{k} on", () => Frame("on")); }
        for (int k = 60; k >= 0; k -= 3) AsOne($"{k} back", () => { Eye(new Vector3(0, -20 + k, 6), Vector3.UnitY); Frame("on"); });
        Eye(new Vector3(0, -19.95f, 6), Vector3.UnitY); Frame("by next to nothing"); Eye(new Vector3(0, -19.85f, 6), Vector3.UnitY); Frame("by a little more");
        Goes(trees[2], new Vector3(0, 80, 0)); Frames("a tree is moved off", 4); Goes(trees[2], new Vector3(0, -15, 0)); Frames("and near", 4);
        Eye(new Vector3(0, 400, 6), Vector3.UnitY); Frames("the eye jumps", 4);
        Eye(default, default, valid: false); Frames("and is gone", 2);
        Eye(new Vector3(0, -20, 6), Vector3.UnitY); Frames("and back", 4);
        foreach (float hyst in (float[])[0f, 1f, 0.1f]) { Renderer.LodHyst.SetTransient(hyst); for (int k = 0; k < 24; k++) { Eye(new Vector3(0, -20 + k % 12, 6), Vector3.UnitY); AsOne($"held by {F(hyst)}, {k}", () => Frame("on")); } }
        Renderer.AuthoredLod.SetTransient(false); Goes(trees[0], new Vector3(1, -10, 0)); Frames("no levels", 4); Renderer.AuthoredLod.SetTransient(true); Goes(trees[0], new Vector3(0, -10, 0)); Frames("and again", 4);
        foreach ((float near, float far) in ((float, float)[])[(0f, 0f), (40f, 20f), (-1f, 5f), (float.NaN, float.NaN), (float.PositiveInfinity, float.PositiveInfinity)])
        { DbAnim.SetLodDistances(trees[0], near, far); Goes(trees[0], SceneDb.ObjPos[trees[0].Index] + new Vector3(0.25f, 0, 0)); Frames($"a tree of {F(near)} and {F(far)}", 3); }
        foreach (float? told in (float?[])[2f, 0.5f, 0f, -1f, float.NaN, float.PositiveInfinity, null]) { _at.LodSetting(told); Goes(trees[4], SceneDb.ObjPos[trees[4].Index] + new Vector3(0.25f, 0, 0)); Frames($"the player's setting is {(told is { } t ? F(t) : "none")}", 3); }
        ModelDef? one = ModelCache.Acquire("tfo_tree1");
        foreach ((string name, ModelDef? a, ModelDef? b) in ((string, ModelDef?, ModelDef?)[])[("none", null, null), ("one", one, null), ("two", one, one), ("only the second", null, one)])
        { DbAnim.SetLodModels(trees[1], a, b); Goes(trees[1], SceneDb.ObjPos[trees[1].Index] + new Vector3(0.25f, 0, 0)); Frames($"a tree with {name}", 2); }
        for (int k = 0; k < 12; k += 2) { Ends(trees[k]); AsOne($"tree {k} goes", () => Frame("on")); }
        Goes(trees[5], new Vector3(0, 90, 0)); Frames("those that are left", 3);
        DbId still = Make("tfo_tree", new Vector3(0, 0, 0), _panel); _panels = true; Frames("one on a panel", 3); Ends(still);
    }

    /// <summary>An eye that drifts over the edge of a tree's first level between two steps of one frame, too little to be looked at and enough.
    /// (From frame to frame the list of what is dirty is another each time, and everything is looked at.)</summary>
    private void ByAHair()
    {
        Make("tfo_tree");
        static void From(float far) => Eye(new Vector3(0, -far, 0), Vector3.UnitY);
        foreach ((float first, float then) in ((float, float)[])[(21.9f, 21.9f), (21.93f, 22.02f), (21.9f, 22.05f), (18.3f, 18.15f), (18.21f, 18.12f), (18.3f, 18.1f)])
        {
            _between = () => { From(then); DbAnim.Animate(_world, 0f); };
            From(first);
            Frames($"from {F(first)} to {F(then)}", 2);
        }
    }

    private void Camera()
    {
        List<DbId> of = Outfit("tfo_man", new Vector3(0, 0, 0));
        DbId far = Being("tfo_ogre", new Vector3(5, 90, 0)), flame = Make("tfo_flame", new Vector3(-3, 0, 0)), torch = Make("tfo_torch", new Vector3(4, -40, 0)), lamp = Make("tfo_lamp", new Vector3(4, -42, 0));
        Plays(far, "walk"); Plays(flame, "impact"); Plays(torch, "burn"); Plays(lamp, "burn");
        Frames("in view", 4);
        for (int k = 1; k <= 16; k++) { Eye(new Vector3(0, -20, 6), new Vector3(MathF.Sqrt(k / 16f), 1f - k / 8f, 0)); if (k % 4 == 0) Frame($"it turns, frame {k}"); else AsOne($"it turns, frame {k}", () => Frame("on")); }
        Frames("he is behind it", 6); Runs("for a while", 40);
        Goes(of[0], new Vector3(1, 0, 0)); Frames("he moves behind it", 3);
        Plays(of[0], "hit", 1f, 0); Frames("strikes behind it", 4);
        DbId late = Being("tfo_man", new Vector3(2, 0, 0)); Plays(late, "walk"); Frames("another comes behind it", 4);
        Eye(new Vector3(0, -20, 6), Vector3.UnitY); Frames("it looks back", 5);
        Eye(new Vector3(300, 300, 6), Vector3.UnitY); Frames("it jumps away", 4);
        Eye(new Vector3(0, 80, 6), Vector3.UnitY); Frames("to the far one", 4);
        Eye(new Vector3(0, -20, 6), Vector3.UnitY, 10f); Frames("and sees no farther than ten", 4);
        Eye(new Vector3(0, -20, 6), Vector3.UnitY, 200f, perspective: false); Frames("without depth", 3);
        Eye(default, default, valid: false); Frames("not at all", 3);
        AlloyCamera.WorldViewForCheck(default); Frames("as before any was seen", 3);
        Eye(new Vector3(0, -20, 6), -Vector3.UnitZ); Frames("straight down", 3);
        for (int k = 0; k < 40; k++) { Eye(new Vector3(k * 2, -20 + k, 6), new Vector3(1 - k % 3, 1, 0)); AsOne($"it walks, {k}", () => Frame("on")); }
        Eye(new Vector3(0, -20, 6), Vector3.UnitY); Frames("home", 4);
        SceneDb.ObjFlags[far.Index] &= ~ObjFlag.Creature; Goes(far, new Vector3(1, 1, 0)); Frames("one that is no creature", 3);
    }

    private void ShadowsIn()
    {
        DbId man = Being("tfo_man", new Vector3(0, -26, 0)); Plays(man, "walk"); // behind the eye
        Frames("the sun is on him", 3);
        for (int k = 0; k < 20; k++) { Goes(man, new Vector3(-k * 4, -21, 0)); if (k % 5 == 0) Frame($"{k * 4} to the side"); else AsOne($"{k * 4} to the side", () => Frame("on")); }
        FrameInputs.HasSun = false; Frames("no sun", 3); FrameInputs.HasSun = true;
        FrameInputs.Interior = true; Frames("under a roof", 3); FrameInputs.Interior = false;
        foreach (Vector3 sun in (Vector3[])[new(0, 0.999f, -0.04f), new(0, 0, -1), new(0, 1, 0), new(0, 0.6f, 0.8f), default]) { FrameInputs.SunDir = sun; Goes(man, new Vector3(0, -30, 0)); Frames($"a sun along {V(sun)}", 2); }
        foreach (float d in (float[])[0f, 10f, 200f]) { Shadows.Dist.SetTransient(d); FrameInputs.SunDir = new Vector3(0, 0.8f, -0.6f); Frames($"shadows as long as {F(d)}", 2); }
        FrameInputs.HasSun = false;
        void Lamps(params (Vector3 At, float Reach)[] of) { FrameInputs.LocalLightCount = 0; foreach ((Vector3 at, float reach) in of) { FrameInputs.LocalLightPos[FrameInputs.LocalLightCount] = at; FrameInputs.LocalLightRange[FrameInputs.LocalLightCount++] = reach; } }
        Lamps((new Vector3(0, -32, 2), 14f)); Frames("a lamp behind him", 3);
        Lamps((new Vector3(0, -32, 2), 5f)); Frames("which does not reach the view", 3);
        Lamps((new Vector3(0, -32, 2), 14f)); Shadows.CubeDist.SetTransient(8f); Frames("and is too far off", 2);
        (FrameInputs.HasFocus, FrameInputs.Focus) = (true, new Vector3(0, -30, 0)); Frames("but not from where one looks", 2);
        Shadows.CubeDist.SetTransient(0f); FrameInputs.HasFocus = false; Frames("at any distance", 2); Shadows.CubeDist.SetTransient(40f);
        Lamps([.. Enumerable.Range(0, 24).Select(k => (new Vector3(k - 12, -28 - k % 3, 2), 8f + k % 5))]); Frames("four and twenty lamps", 3);
        Goes(man, new Vector3(0, -21, 0)); Frames("he comes nearer", 2);
        Lamps((new Vector3(float.NaN, 0, 0), 9f), (new Vector3(0, -25, 2), float.PositiveInfinity), (new Vector3(0, -25, 2), -3f)); Frames("lamps that are none", 3);
        Lamps(); Frames("dark", 2);
    }

    private void Lights()
    {
        DbId lamp = Make("tfo_lamp", new Vector3(0, -60, 0)), torch = Make("tfo_torch", new Vector3(2, -60, 0)), man = Being("tfo_man", new Vector3(4, -60, 0)), held = Make("tfo_torch");
        Rides(held, man, "rhand"); Plays(lamp, "burn"); Plays(torch, "burn"); Plays(held, "burn"); Plays(man, "walk");
        Frames("lights behind the eye", 5); Runs("for a while", 24);
        DbAnim.ControlLightColour(PartOf(lamp, 2), new Vector3(0.5f, 0.25f, 1f)); Frames("one is given a colour", 4);
        Eye(new Vector3(0, -20, 6), -Vector3.UnitY); Frames("seen", 4); Eye(new Vector3(0, -20, 6), Vector3.UnitY); Frames("and not", 4);
        Ends(torch); torch = Make("tfo_crate", new Vector3(2, -60, 0)); Plays(torch, "burn"); Frames("a crate where a torch was", 3);
    }

    private void TwoViews()
    {
        List<DbId> of = Outfit("tfo_man", new Vector3(0, 4, 0));
        DbId doll = Make("tfo_man", new Vector3(0, 1, 0), _panel), blade = Make("tfo_sword", default, _panel), behind = Being("tfo_ogre", new Vector3(0, -60, 0));
        _call.Gob(67, Shell(doll)); Rides(blade, doll, "rhand"); Plays(doll, "pause"); Plays(behind, "walk");
        Frames("a panel nobody steps", 3);
        _panels = true; Frames("a panel and the world", 5);
        Eye(new Vector3(0, -20, 6), -Vector3.UnitY); Frames("the world looks away, the panel does not", 4);
        int turn = 0;
        _between = () => { Eye(new Vector3(0, -20, 6), turn++ % 2 == 0 ? Vector3.UnitY : -Vector3.UnitY); DbAnim.Settle(); };
        Frames("a second view of each frame", 4);
        _between = () => { DbAnim.Settle(); DbAnim.Settle(); }; Frames("settled three times", 3);
        _between = () => DbAnim.Animate(_world, 0f); Frames("the world stepped twice, the second by nothing", 3);
        _between = () => DbAnim.Animate(_world, _dt); Frames("the world stepped twice", 3);
        _between = null;
        ObjectSlots.JoinScene(doll, Shell(doll), _world, SceneDb.SceneFacade[_world.Index]); Goes(doll, new Vector3(3, 3, 0)); Frames("the doll steps out of the panel", 4);
        ObjectSlots.JoinScene(doll, Shell(doll), default, 0); Frames("into no scene", 3);
        SceneDb.SceneAnimOn[_world.Index] = false; Goes(of[0], new Vector3(1, 4, 0)); Frames("the world is not to be stepped", 3); SceneDb.SceneAnimOn[_world.Index] = true; Frames("and is", 2);
    }

    private void AreaEnds()
    {
        for (int round = 0; round < 3; round++)
        {
            List<DbId> of = Outfit(round == 1 ? "tfo_ogre" : "tfo_man", new Vector3(round, 4, 0));
            DbId tree = Make("tfo_tree", new Vector3(3, 30, 0)); DbId fixedThing = _call.SpawnStatic(SceneDb.SceneFacade[_world.Index], "tfo_crate", new Vector3(12, 12, 0), Quaternion.Identity);
            Frames($"area {round}", 4);
            if (round == 1) { _between = null; for (int k = 0; k < 6; k++) { Goes(of[0], new Vector3(round, 4 + k, 0)); DbAnim.Settle(); Row($"a loading picture is up, {k}"); } }   // nothing steps, nothing is folded
            if (round == 2) { DbFeed.ContextLost(); DbAnim.DanglyBonesContextLost(); Frames("the device is lost", 3); Goes(of[0], new Vector3(9, 4, 0)); Frames("and he moves", 2); }
            TileBuild.ResetAll();
            nint old = SceneDb.SceneFacade[_world.Index];
            if (round == 0) { foreach (int i in Living()) if (SceneDb.Objects.LiveAt(i)) Ends(SceneDb.Objects.IdAt(i)); }
            _call.DestroyScene(old);
            AsOne($"area {round} is gone", () => { DbAnim.Settle(); Row("on"); });
            _world = _call.NewScene("sceneArea"); _call.InitGrid(SceneDb.SceneFacade[_world.Index], 8, 8, 1);
            if (SceneDb.Objects.Valid(of[0])) { ObjectSlots.JoinScene(of[0], Shell(of[0]), _world, SceneDb.SceneFacade[_world.Index]); Goes(of[0], new Vector3(0, 6, 0)); Frames($"he goes on from area {round}", 4); }
            Frames($"after area {round}", 2);
            foreach (int i in Living()) if (SceneDb.Objects.LiveAt(i)) Ends(SceneDb.Objects.IdAt(i));
        }
    }

    private void Time()
    {
        List<DbId> of = Outfit("tfo_man", new Vector3(0, 4, 0));
        DbId far = Being("tfo_ogre", new Vector3(3, 60, 0)); Plays(far, "walk");
        Frames("as ever", 3);
        foreach ((string name, float dt) in ((string, float)[])[("no time at all", 0f), ("a hair", 1e-6f), ("a thousandth", 0.001f), ("a second", 1f), ("ten", 10f), ("an hour", 3600f), ("backwards", -0.25f), ("not a number", float.NaN), ("for ever", float.PositiveInfinity), ("as ever again", 1f / 32f)])
        { _dt = dt; Goes(of[0], new Vector3(1, 4, 0)); Frames(name, 3); Goes(of[0], new Vector3(0, 4, 0)); Frame($"{name}, he moves"); }
        for (int k = 0; k < 60; k++) { _dt = (k * 7 % 11) / 128f; AsOne($"uneven, {k}", () => Frame("on")); }
        _dt = 0f; Goes(of[0], new Vector3(2, 4, 0)); Frames("paused, and moved", 4); _dt = 1f / 32f; Frames("and on", 3);
    }

    private void Knobs()
    {
        List<DbId> of = Outfit("tfo_skinned", new Vector3(0, 4, 0));
        DbId behind = Being("tfo_man", new Vector3(0, -40, 0)), far = Being("tfo_man", new Vector3(0, 60, 0)), tree = Make("tfo_tree", new Vector3(2, 10, 0)), sheet = Make("tfo_crate", new Vector3(200, 100, 0));
        Rides(sheet, of[0], "torso_g", 4); Plays(behind, "walk"); Plays(far, "walk");
        Frames("as shipped", 3);
        foreach (float d in (float[])[0f, 5f, 160f, 30f]) { Renderer.AnimDist.SetTransient(d); Frames($"posed as far as {F(d)}", 6); }
        foreach (float h in (float[])[0f, 1f, 0.1f]) { Renderer.LodHyst.SetTransient(h); Eye(new Vector3(0, -12 + h, 6), Vector3.UnitY); Frames($"levels held by {F(h)}", 2); }
        foreach (bool on in (bool[])[false, true]) { Dangly.Enabled.SetTransient(on); Frames($"cloaks {(on ? "swing" : "hang")}", 4); }
        foreach (bool on in (bool[])[false, true]) { Renderer.AuthoredLod.SetTransient(on); Eye(new Vector3(0, -14, on ? 7 : 6), Vector3.UnitY); Frames($"levels {(on ? "on" : "off")}", 3); }
        foreach (float s in (float[])[2f, 0.5f, 0f, -1f, float.NaN, 1.25f, 1f]) { DbAnim.TestGuiScale = s; Frames($"panels by {F(s)}", 3); Goes(of[0], new Vector3(s > 0f ? s : 0f, 4, 0)); Frame($"panels by {F(s)}, he moves"); }
        foreach (float d in (float[])[0f, 5f, 60f]) { Shadows.Dist.SetTransient(d); Goes(behind, new Vector3(0, -30, 0)); Frames($"shadows to {F(d)}", 2); }
    }

    private void NotFinite()
    {
        float[] odd = [float.NaN, float.PositiveInfinity, float.NegativeInfinity, float.MaxValue, 1e-40f];
        List<DbId> of = Outfit("tfo_man", new Vector3(0, 4, 0), plays: false);
        DbId tree = Make("tfo_tree", new Vector3(3, 10, 0));
        Frames("before", 2);
        foreach (float x in odd)
            foreach ((int who, string whom) in ((int, string)[])[(0, "he"), (4, "his sword")])
            {
                DbId id = of[who];
                void Try(string what, Action set) { set(); Frame($"{whom}: {what} is {F(x)}"); Goes(id, new Vector3(0, 4, 0)); Faces(id, Quaternion.Identity); SceneDb.ObjScale[id.Index] = 1f; SceneDb.Touch(id, Dirty.Xform); AsOne($"{whom}: {what} was {F(x)}", () => Frames("on", 2)); }
                Try("place", () => Goes(id, new Vector3(x, 4, 0)));
                Try("turn", () => Faces(id, new Quaternion(0, x, 0, 1)));
                Try("size", () => { SceneDb.ObjScale[id.Index] = x; SceneDb.Touch(id, Dirty.Xform); });
                Try("looks", () => DbAnim.SetVisualScale(id, x, 0f)); DbAnim.SetVisualScale(id, 1f, 0f);
            }
        foreach (float x in odd)
        {
            int p = PartOf(of[0], 2);
            SceneDb.PartPos[p] = new Vector3(0, x, 0.25f); SceneDb.TouchPart(p, Dirty.Xform); Frame($"a part's place is {F(x)}"); SceneDb.PartPos[p] = new Vector3(0, 0, 0.25f);
            SceneDb.PartRot[p] = new Quaternion(x, 0, 0, 1); SceneDb.TouchPart(p, Dirty.Xform); Frame($"a part's turn is {F(x)}"); SceneDb.PartRot[p] = Quaternion.Identity;
            SceneDb.PartScale[p] = x; SceneDb.TouchPart(p, Dirty.Xform); Frame($"a part's size is {F(x)}"); SceneDb.PartScale[p] = 1f; SceneDb.TouchPart(p, Dirty.Xform); Frame($"a part's size was {F(x)}");
            Eye(new Vector3(x, -20, 6), Vector3.UnitY); Frames($"the eye is at {F(x)}", 2); Eye(new Vector3(0, -20, 6), Vector3.UnitY); Frame($"the eye was at {F(x)}");
            FrameInputs.SunDir = new Vector3(0, x, -1f); Frame($"the sun is along {F(x)}"); FrameInputs.SunDir = new Vector3(0.6f, 0f, -0.8f);
            Goes(tree, new Vector3(x, 10, 0)); Frame($"the tree is at {F(x)}"); Goes(tree, new Vector3(3, 10, 0)); Frame($"the tree was at {F(x)}");
        }
        Faces(of[0], default); Frames("no turn at all", 2); Faces(of[0], new Quaternion(3, 0, 0, 4)); Frames("a turn that is five long", 3);
    }

    private void ByScript()
    {
        List<DbId> of = Outfit("tfo_man", new Vector3(0, 4, 0));
        Frames("plain", 2);
        void Looks(DbId id, Vector3 by, Quaternion q, float scale, bool travels) { _at.Visual[id.Value] = (by, q, scale, travels); DbAnim.SetVisualTransformed(id); }
        Looks(of[0], new Vector3(0, 0, 1), Turn(Vector3.UnitX, 0.5f), 1.5f, false); Frames("he is looked at otherwise", 4);
        Looks(of[0], new Vector3(0, 0, 2), Turn(Vector3.UnitX, 0.5f), 2f, true); Frames("and is on his way", 4);
        _at.Visual[of[0].Value] = (new Vector3(0, 0, 3), Quaternion.Identity, 2.5f, true); Frames("farther, and nobody says so", 3);
        _at.Visual[of[0].Value] = (new Vector3(0, 0, 3), Quaternion.Identity, 2.5f, false); Frames("he has arrived", 3);
        Looks(of[4], new Vector3(1, 0, 0), Quaternion.Identity, 0.5f, false); Frames("his sword is, too", 3);
        Goes(of[0], new Vector3(1, 4, 0)); Frames("he moves", 2);
        Looks(of[1], new Vector3(0, 0, 0.5f), Quaternion.Identity, 3f, false); Frames("his head is", 3);
        Looks(of[0], default, Quaternion.Identity, 0f, false); Frames("to nothing", 3);
        Looks(of[0], default, Quaternion.Identity, 1f, false); Frames("and back", 3);
        DbId crate = Make("tfo_crate", new Vector3(4, 4, 0)); Looks(crate, new Vector3(0, 0, 1), Quaternion.Identity, 1f, true); Frames("a crate that nothing plays on", 4);
        _at.Visual[crate.Value] = (new Vector3(0, 0, 1.5f), Quaternion.Identity, 1f, false); Frames("comes to rest", 3);
    }

    private void Behaviours()
    {
        DbId anchor = Make("tfo_door", new Vector3(0, 5, 0)), man = Being("tfo_man", new Vector3(3, 5, 0));
        Plays(anchor, "opening1"); Plays(man, "walk");
        foreach (DbBehaviorKind kind in (DbBehaviorKind[])[DbBehaviorKind.CrossSceneAttach, DbBehaviorKind.CrossSceneAttachOffset, DbBehaviorKind.Attach, DbBehaviorKind.AttachNoOrientation, DbBehaviorKind.Unknown])
            foreach (bool told in (bool[])[false, true])
                foreach (bool stepped in (bool[])[false, true])
                {
                    string who = $"{kind}, {(told ? "told" : "untold")}, {(stepped ? "in the world" : "on a panel")}";
                    DbId label = Make("tfo_crate", new Vector3(9, 9, 0), stepped ? _world : _panel);
                    nint on = _at.Behaviour(kind, Shell(anchor), PartOf(anchor, 3), new Vector3(0, 0, 0.5f)), next = _at.Behaviour(kind, Shell(man), PartOf(man, 7), new Vector3(0.25f, 0, 0));
                    DbAnim.ForCheck.Installs(label, on, told); Frames($"{who}: put on", 3);
                    Goes(anchor, SceneDb.ObjPos[anchor.Index] + new Vector3(0.25f, 0, 0)); Frames($"{who}: what it follows moves", 2);
                    DbAnim.ForCheck.Installs(label, next, told); Frames($"{who}: another", 2);
                    DbAnim.ForCheck.Installs(label, 0, told); Frames($"{who}: taken away", 2);
                    Rides(label, man, "lhand"); DbAnim.ForCheck.Installs(label, on, told); Frames($"{who}: and one that rides", 2);
                    Ends(label); AsOne($"{who}: gone", () => Frame("on"));
                }
        DbId box = Make("tfo_crate", new Vector3(9, 9, 0), _panel);
        foreach (int part in (int[])[-1, SceneDb.MaxParts, SceneDb.MaxParts - 1]) { DbAnim.ForCheck.Installs(box, _at.Behaviour(DbBehaviorKind.CrossSceneAttach, Shell(anchor), part), false); Frames($"at part {(part < 0 ? "none" : part == SceneDb.MaxParts ? "beyond all" : "nobody's")}", 2); }
        DbAnim.ForCheck.Installs(box, _at.Behaviour(DbBehaviorKind.CrossSceneAttach, Shell(anchor), PartOf(anchor, 2)), false); Frame("at one that is"); Ends(anchor); Frames("whose object goes", 3);
        DbId one = Make("tfo_sword", new Vector3(1, 1, 0), _panel), two = Make("tfo_sword", new Vector3(2, 1, 0), _panel);
        DbAnim.ForCheck.Installs(one, _at.Behaviour(DbBehaviorKind.CrossSceneAttach, Shell(two), PartOf(two, 2)), true); DbAnim.ForCheck.Installs(two, _at.Behaviour(DbBehaviorKind.CrossSceneAttach, Shell(one), PartOf(one, 2)), true);
        Frames("two that follow each other", 3); _panels = true; Frames("and are stepped", 3);
    }

    private void Labels()
    {
        DbId sheet = Make("tfo_crate", new Vector3(2, 2, 0), _panel, Turn(Vector3.UnitZ, 0.5f)), man = Being("tfo_man", new Vector3(0, 4, 0));
        DbId label = Label("one", _panel), over = Label("two\nlines", _world);
        Frames("two that ride nothing", 2);
        TextSlots.SetPosition(label, new Vector3(175, 145, 0)); Frame("one is put somewhere");
        foreach (int mode in (int[])[0, 1, 2, 3, 4])
        {
            TextSlots.AttachToObject(label, sheet, PartOf(sheet, 1), mode); TextSlots.SetPositionOffset(label, new Vector3(0.5f, 0.25f, 0)); Frames($"on a sheet by manner {mode}", 2);
            Goes(sheet, new Vector3(2 + mode, 2, 0)); Faces(sheet, Turn(Vector3.UnitZ, 0.5f + mode * 0.25f)); Frames($"which moves, manner {mode}", 2);
            TextSlots.SetPositionOffset(label, new Vector3(mode, 0, 0)); Frames($"put off by {mode}", 2);
        }
        TextSlots.AttachToObject(over, man, PartOf(man, 4), 1); TextSlots.SetPositionOffset(over, new Vector3(0, 0, 1)); Plays(man, "walk"); Frames("over his head", 5);
        TextSlots.AttachToObject(label, sheet, -1, 1); Frames("on a part that is not", 3); Goes(sheet, new Vector3(9, 2, 0)); Frames("which moves", 2);
        nint own = _at.Behaviour(DbBehaviorKind.AttachTranslate, Shell(sheet), PartOf(sheet, 1)), other = _at.Behaviour(DbBehaviorKind.AttachTranslate, Shell(sheet), PartOf(sheet, 2));
        TextSlots.AttachToObject(label, sheet, PartOf(sheet, 1), 1);
        DbAnim.ForCheck.Installs(label, own, false); SceneDb.TextOffsetBehavior[label.Index] = own; SceneDb.TextPosOffset[label.Index] = new Vector3(0, 3, 0); SceneDb.Touch(label, Dirty.Xform); Frames("its offset is of one behaviour", 2);
        DbAnim.ForCheck.Installs(label, other, false); SceneDb.Touch(label, Dirty.Xform); Frames("and it has another", 3);
        TextObjects.Destroy(label); label = Label("three", _panel); Frames("another on its row", 2);
        Ends(sheet); Ends(man); Frames("what they rode goes", 3);
    }

    // ---- what the game does while a creature is stepped ----

    [UnmanagedCallersOnly] private static void Heard(nint self, nint name, nint data) => DbAnim.ForCheck.StandIns.Heard?.Invoke(self);

    private void InTheMiddle()
    {
        List<DbId> of = Outfit("tfo_man", new Vector3(0, 4, 0));
        DbId man = of[0], crate = Make("tfo_crate", new Vector3(5, 5, 0));
        _check.Expect(_call.Listen(Shell(man), "snd_footstep", &Heard), "the script hears his steps");
        int told = 0;
        try
        {
            void Then(string name, Action what) { DbAnim.ForCheck.StandIns.Heard = _ => { told++; what(); }; Runs(name, 36); Say($"{told} steps"); Frame($"{name}, told"); }
            Then("he is asked where he is", () => { Asks(man); AsksPart(man, "rhand"); Asks(of[4]); });
            Then("he is moved", () => Goes(man, SceneDb.ObjPos[man.Index] + new Vector3(0.25f, 0, 0)));
            Then("a crate is moved", () => { Goes(crate, SceneDb.ObjPos[crate.Index] + new Vector3(0, 0.25f, 0)); Asks(crate); });
            Then("he takes the crate and drops it", () => { if (SceneDb.ObjAttachTo[crate.Index].IsNull) Rides(crate, man, "lhand"); else Leaves(crate); });
            Then("one is made", () => { DbId x = Make("tfo_flame", new Vector3(told, 6, 0)); Rides(x, man, "impact", 3); });
            Then("one of them goes", () => { DbId x = SceneDb.Objects.IdAt(Living()[^1]); if (x.Value != man.Value) Ends(x); });
            Then("he turns", () => Faces(man, Turn(Vector3.UnitZ, told * 0.1f)));
            DbId horse = Being("tfo_horse", new Vector3(2, 6, 0));
            Then("he mounts and gets off", () => { if (SceneDb.ObjAttachTo[man.Index].IsNull) Rides(man, horse, "saddle"); else Leaves(man); });
            DbAnim.ForCheck.StandIns.Heard = _ => Ends(man); Frames("he goes in the middle of his step", 36);
        }
        finally { DbAnim.ForCheck.StandIns.Heard = null; }
    }

    private void PoseLayer()
    {
        DbAnim.ForCheck.Layer(true);
        List<DbId> of = Outfit("tfo_man", new Vector3(0, 4, 0));
        Frames("a layer that does nothing", 4);
        DbAnim.ForCheck.StandIns.Bends = Turn(Vector3.UnitX, 0.2f); Frames("one that bends", 5);
        Goes(of[0], new Vector3(1, 4, 0)); Frames("and he moves", 3);
        DbAnim.ForCheck.StandIns.Bends = Turn(Vector3.UnitX, 0.4f); Runs("and bends farther", 24);
        DbAnim.PlayAnimation(of[0], null, 1f, 0, 0f); Frames("while nothing plays", 4);
        DbAnim.ForCheck.StandIns.Bends = Quaternion.Identity; Frames("unbent", 3);
        DbAnim.ForCheck.Layer(false); Frames("and off", 3);
    }

    private void Asked()
    {
        List<DbId> of = Outfit("tfo_man", new Vector3(0, 4, 0));
        Frames("before", 2);
        _between = () => { foreach (DbId id in of) Asks(id); AsksPart(of[0], "rhand"); AsksPart(of[0], "hair"); AsksPart(of[4], "tip"); AsksPart(of[0], "nowhere"); };
        Frames("between step and settling", 3);
        _between = () => { Goes(of[0], SceneDb.ObjPos[of[0].Index] + new Vector3(0.5f, 0, 0)); Asks(of[4]); Asks(of[0]); Goes(of[0], SceneDb.ObjPos[of[0].Index] + new Vector3(0, 0.5f, 0)); AsksPart(of[4], "tip"); };
        Frames("moved and asked and moved and asked", 3);
        _between = () => { SceneDb.PartPos[PartOf(of[0], 2)] += new Vector3(0, 0, 0.125f); SceneDb.TouchPart(PartOf(of[0], 2), Dirty.Xform); Asks(of[1]); AsksPart(of[0], "head"); };
        Frames("a part moved and asked", 3);
        _between = () => { Say(F(DbAnim.PartWorld(-1).M44)); Say(F(DbAnim.PartWorld(SceneDb.MaxParts).M44)); Say(DbAnim.ForCheck.Place(DbAnim.ObjectWorld(default))); DbAnim.PartGetWorld(PartOf(of[4], 2), out Vector3 p, out Quaternion q); Say($"{V(p)} {DbAnim.ForCheck.Q(q)}"); Say($"{DbAnim.PartByName(of[0], "HEAD") - PartOf(of[0], 0)}"); Say($"root {DbAnim.GraftRoot(of[1].Index)} of {of[1].Index}"); };
        Frames("nobody asked", 2);
        _between = null; Frame("after");
    }

    private void ByHand()
    {
        List<DbId> of = Outfit("tfo_man", new Vector3(0, 4, 0), plays: false);
        Frames("before", 2);
        void Puts(string node, Vector3 at, Quaternion q, bool local) { Say($"{node} {_call.PlacePart(Shell(of[0]), node, at, q, local)}"); Frames($"{node} is put {(local ? "in its parent" : "in the world")} at {V(at)}", 2); }
        Puts("rhand", new Vector3(1, 5, 1), Turn(Vector3.UnitX, 0.5f), false); Puts("rhand", new Vector3(0, 0, -0.5f), Turn(Vector3.UnitY, 0.5f), true); Puts("head", new Vector3(0, 4, 3), Quaternion.Identity, false); Puts("none", default, Quaternion.Identity, false);
        SceneDb.PartScale[PartOf(of[0], 1)] = 0f; SceneDb.TouchPart(PartOf(of[0], 1), Dirty.Xform); Puts("rhand", new Vector3(1, 5, 1.5f), Quaternion.Identity, false);
        SceneDb.PartScale[PartOf(of[0], 1)] = 1f; SceneDb.TouchPart(PartOf(of[0], 1), Dirty.Xform); Frames("back", 2);
        SceneDb.TouchPart(PartOf(of[0], 2), Dirty.Material); Frame("a part's stuff alone"); SceneDb.TouchPart(PartOf(of[0], 2), Dirty.Anim); SceneDb.TouchPart(PartOf(of[0], 3), Dirty.Anim); Frame("two parts posed");
        _panels = true; SceneDb.TouchPart(PartOf(of[4], 1), Dirty.Tree); Frame("a part's tree, with a panel");
    }

    /// <summary>The man is told what becomes of a part that is his head's.</summary>
    private void OfPieces()
    {
        List<DbId> of = Outfit("tfo_man", new Vector3(0, 4, 0), plays: false);
        (DbId man, DbId head, DbId helm) = (of[0], of[1], Make("tfo_helm"));
        Rides(helm, man, "hair");
        Frames("before", 2);
        void Puts(string node, Vector3 at, bool local)
        {
            Say($"{node} {_call.PlacePart(Shell(man), node, at, Quaternion.Identity, local)}");
            Frame($"{node} is put {(local ? "in its parent" : "in the world")} at {V(at)}");
            _check.Expect(Vector3.Distance(SceneDb.ObjWorld[helm.Index].Translation, SceneDb.PartWorld[PartOf(head, 2)].Translation) < 1e-5f, $"the helm goes where {node} takes the hair");
        }
        Puts("head_g", new Vector3(0, 0, 1), true);
        _check.Expect(Vector3.Distance(SceneDb.PartWorld[PartOf(head, 1)].Translation, SceneDb.ObjWorld[head.Index].Translation + Vector3.UnitZ) < 1e-5f, "a part of his head is where he was told to put it");
        Puts("hair", new Vector3(0, 0, 2), true); Puts("hair", new Vector3(0, 4, 5), false);
        Frames("and stays there", 2);
    }

    private void PiecesNotShown()
    {
        List<DbId> of = Outfit("tfo_man", new Vector3(0, 4, 0), plays: false);
        (DbId man, DbId head) = (of[0], of[1]);
        Frames("before", 2);
        bool Boxed() => SceneDb.HitObjBMin[head.Index].X <= SceneDb.HitObjBMax[head.Index].X;
        _call.Gate(Shell(man), "head_g", false); Frame("his face is not shown"); _check.Expect(!Boxed(), "a head whose face is not shown has nothing to point at");
        _call.Gate(Shell(man), "head_g", true); Frame("and shown"); _check.Expect(Boxed(), "and has it again");
        _call.Gate(Shell(man), "head_g", false); Frame("his face is not shown again");
        Grows(man, "tfo_hand", "hair"); Frame("something grows on his hair, for which his face is shown"); _check.Expect(Boxed(), "whatever something grows on is there to be pointed at");
    }

    /// <summary>What an ogre of thrice the size carried is of its own size when he is gone, whether it is moved or not.</summary>
    private void CarrierGoes()
    {
        DbId ogre = Being("tfo_man", new Vector3(0, 4, 0)), crate = Make("tfo_crate"), label = Label("his name", _world);
        DbAnim.SetVisualScale(ogre, 3f, 0f);
        Rides(crate, ogre, "rhand"); TextSlots.AttachToObject(label, ogre, PartOf(ogre, 1), 0);
        Frames("before", 2);
        float Size(DbId id) => SceneDb.ObjWorld[id.Index].GetRow(0).Length();
        void Are(float x) => _check.Expect(MathF.Abs(Size(crate) - x) < 1e-3f && MathF.Abs(Size(label) - x) < 1e-3f, $"what he carried is {x} large, not {Size(crate)} and {Size(label)}");
        Are(3f); Ends(ogre); Frame("he goes"); Are(1f); Frames("and nothing moves", 2);
        Goes(crate, new Vector3(1, 1, 0)); Frame("the crate is moved"); Are(1f);
    }

    private void Crowd()
    {
        var all = new List<DbId>();
        for (int k = 0; k < 40; k++)
        {
            DbId man = Being(k % 5 == 0 ? "tfo_ogre" : "tfo_man", new Vector3(k % 8 * 2 - 8, k / 8 * 9, 0)); all.Add(man); Plays(man, k % 3 == 0 ? "walk" : "pause");
            DbId sword = Make("tfo_sword"); _call.Attach(sword, man, "rhand", 0);
            if (k is 0 or 15 or 16 or 17 or 31 or 32 or 39) Frame($"{k + 1} of them");
        }
        Frames("forty", 6); Runs("forty for a while", 40);
        for (int k = 0; k < 30; k++)
        {
            for (int j = 0; j < 40; j += 3) Goes(all[j], SceneDb.ObjPos[all[j].Index] + new Vector3((j % 5 - 2) * 0.125f, (j % 7 - 3) * 0.125f, 0));
            Eye(new Vector3(k * 0.5f, -20 + k * 0.5f, 6), Vector3.UnitY); if (k % 10 == 0) Frame($"they fight, frame {k}"); else AsOne($"they fight, frame {k}", () => Frame("on"));
        }
        for (int k = 0; k < 40; k += 2) Ends(all[k]); Frames("half of them fall", 4); Runs("the others stand", 40);
    }

    /// <summary>Any two of what can happen to a man with a sword, in one frame, both ways round.</summary>
    private void Pairs()
    {
        List<DbId> of = [];
        (string, Action)[] ways =
        [
            ("he moves", () => Goes(of[0], SceneDb.ObjPos[of[0].Index] + new Vector3(0.375f, 0, 0))), ("he turns", () => Faces(of[0], Turn(Vector3.UnitZ, 0.6f))), ("he grows", () => _call.Scale(Shell(of[0]), 1.5f, 0)), ("his looks grow", () => DbAnim.SetVisualScale(of[0], 2f, 0f)),
            ("he drops the sword", () => Leaves(of[4])), ("he takes it in the other hand", () => Rides(of[4], of[0], "lhand")), ("the sword is moved", () => Goes(of[4], new Vector3(7, 7, 7))), ("his hand goes", () => _call.Amputate(of[0], "rhand")), ("a head grows", () => Grows(of[0], "tfo_head", "head")),
            ("he strikes", () => Plays(of[0], "hit", 1f, 0)), ("he stops", () => DbAnim.PlayAnimation(of[0], null, 1f, 0, 0f)), ("the eye turns away", () => Eye(new Vector3(0, -20, 6), -Vector3.UnitY)), ("he goes", () => Ends(of[0])), ("the sword goes", () => Ends(of[4])),
            ("he is asked", () => { if (SceneDb.Objects.Valid(of[0])) Asks(of[0]); }), ("the sword is asked", () => { if (SceneDb.Objects.Valid(of[4])) Asks(of[4]); }), ("a part of him is moved", () => { SceneDb.PartPos[PartOf(of[0], 6)] = new Vector3(0, 0, -1); SceneDb.TouchPart(PartOf(of[0], 6), Dirty.Xform); }),
        ];
        for (int a = 0; a < ways.Length; a++)
            for (int b = 0; b < ways.Length; b++)
            {
                if (a == b || ways[a].Item1 == "he goes" && !ways[b].Item1.Contains("asked", StringComparison.Ordinal) || ways[a].Item1 == "the sword goes" && ways[b].Item1.Contains("sword", StringComparison.Ordinal) && !ways[b].Item1.Contains("asked", StringComparison.Ordinal) || ways[a].Item1 == "the sword goes" && ways[b].Item1 == "he takes it in the other hand") continue;
                (string name, Action first) = ways[a];
                (string then, Action second) = ways[b];
                AsOne($"{name}, then {then}", () =>
                {
                    _was.Clear();
                    Eye(new Vector3(0, -20, 6), Vector3.UnitY);
                    of = Outfit("tfo_man", new Vector3(0, 4, 0)); Frames("before", 2);
                    first(); second(); Frames("both", 3);
                    foreach (int i in Living()) if (SceneDb.Objects.LiveAt(i)) Ends(SceneDb.Objects.IdAt(i));
                    Frame("gone");
                });
            }
        _was.Clear();
    }

    /// <summary>Many frames of anything, by a seed of its own.</summary>
    private void LongSession()
    {
        uint seed = 0x2545F491;
        int Next(int n) { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; return (int)(seed % (uint)n); }   // not-an-offset: xorshift
        string[] models = ["tfo_man", "tfo_ogre", "tfo_horse", "tfo_sword", "tfo_crate", "tfo_flame", "tfo_tree", "tfo_door", "tfo_torch", "tfo_helm", "tfo_row3", "tfo_brazier"], nodes = ["rhand", "lhand", "head", "saddle", "tip", "lid", "", "back", "knob", "torso_g", "nowhere"];
        var all = new List<DbId>();
        DbId Any() => all[Next(all.Count)];
        Vector3 Spot() => new(Next(81) * 0.5f - 20f, Next(161) * 0.5f - 40f, Next(9) * 0.25f);
        for (int part = 0; part < 24; part++)
            AsOne($"part {part}", () =>
            {
                _was.Clear();
                for (int frame = 0; frame < 50; frame++)
                {
                    all.RemoveAll(static id => !SceneDb.Objects.Valid(id));
                    for (int k = Next(6); k >= 0; k--)
                    {
                        if (all.Count < 6 || all.Count < 60 && Next(4) == 0) { string m = models[Next(models.Length)]; DbId id = Next(3) == 0 && m is "tfo_man" or "tfo_ogre" or "tfo_horse" ? Being(m, Spot()) : Make(m, Spot()); all.Add(id); if (Next(2) == 0) Plays(id, "walk"); continue; }
                        DbId a = Any(), b = Any();
                        if (!SceneDb.Objects.Valid(a) || !SceneDb.Objects.Valid(b)) continue;
                        switch (Next(16))
                        {
                            case 0 or 1 or 2: Goes(a, Spot()); break;
                            case 3 or 4: Goes(a, SceneDb.ObjPos[a.Index] + new Vector3(0.125f, 0, 0)); break;
                            case 5: Faces(a, Turn(Vector3.UnitZ, Next(8) * 0.25f)); break;
                            case 6 or 7 or 8: Rides(a, b, nodes[Next(nodes.Length)], Next(5)); break;
                            case 9: Leaves(a); break;
                            case 10: _call.Scale(Shell(a), 0.5f + Next(5) * 0.5f, Next(2)); break;
                            case 11: Ends(a); break;
                            case 12: Plays(a, Next(2) == 0 ? "walk" : "opening1", 1f, Next(2) == 0 ? RunFlags.Loop : 0, 0.125f); break;
                            case 13: Asks(a); break;
                            case 14: DbAnim.SetVisualScale(a, 0.5f + Next(4) * 0.5f, Next(3) * 0.25f); break;
                            default: Grows(a, Next(2) == 0 ? "tfo_head" : "tfo_hand", nodes[Next(3)]); break;
                        }
                    }
                    if (Next(12) == 0) Eye(new Vector3(Next(41) - 20, Next(81) - 60, 6), new Vector3(Next(3) - 1, Next(2) * 2 - 1, 0));
                    _dt = Next(10) == 0 ? Next(5) * 0.125f : 1f / 32f;
                    Frame($"{frame}");
                }
            });
        _was.Clear();
    }
}
