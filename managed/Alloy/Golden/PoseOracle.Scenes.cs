using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;
using CX.Services.Anim;

namespace CX.Alloy;

internal sealed unsafe partial class PoseScript
{
    private static readonly string[] Names = ["walk", "run", "pause", "hit", "cast", "still", "blink", "bare", "odd", "wave", "nothing of the kind"];

    private protected override void Play()
    {
        Chapter("one creature", OneCreature);
        Chapter("each animation", EachAnimation);
        Chapter("changed on the way", Changed);
        Chapter("asked in every manner", EveryManner);
        Chapter("queues", Queues);
        Chapter("from one to another", Transitions);
        Chapter("models above models", Supers);
        Chapter("what is worn", Worn);
        Chapter("lights and smoke", Driven);
        Chapter("looks", Looks);
        Chapter("the layer", Layer);
        Chapter("another model", Another);
        Chapter("not seen", NotSeen);
        Chapter("how often", HowOften);
        Chapter("handed on", HandedOn);
        Chapter("an area ends", AreaEnds);
        Chapter("time", Time);
        Chapter("hours", Hours);
        Chapter("knobs", Knobs);
        Chapter("not finite", NotFinite);
        Chapter("in the middle", InTheMiddle);
        Chapter("whom a behaviour steps", Behaviours);
        Chapter("panels", Panels);
        Chapter("levels", Levels);
        Chapter("a long session", LongSession);
        Chapter("what they leave behind", Behind);
        Chapter("lamps that settle", Settling);
        Chapter("skins", SkinsInOrder);
        Chapter("lines of a panel", Lines);
        Chapter("what keeps one awake", Awake);
        Chapter(Tracks, EveryTrack);
    }

    private static void Does(DbId id, string? anim, float speed = 1f, int flags = 0, float fade = 0f) => DbAnim.PlayAnimation(id, anim, speed, flags, fade);
    private const int Loop = RunFlags.Loop, NoFade = RunFlags.NoFadeIn, Over = RunFlags.AddIn, Later = RunFlags.Queued, Same = RunFlags.InheritTime, Anew = RunFlags.NoReuse, Stop = RunFlags.EndOnly, Fades = RunFlags.FadeOut, FadesNow = RunFlags.FadeNow;

    private void OneCreature()
    {
        Frames("nobody", 1);
        DbId man = One("pfo_man");
        Frames("stands", 2);
        Does(man, "walk", 1f, Loop); Frames("walks", 40);
        Does(man, "pause", 1f, Loop); Frames("comes to rest", 12); Asked(man, "walk", "pause", "run", "nowhere");
        Does(man, "hit"); Frames("strikes", 20); Asked(man, "hit", "pause");
        Does(man, null); Frames("stops", 3); Asked(man, "hit");
        Does(man, "walk", 1f, Loop); Frames("again", 3);
        DbAnim.SetAnimationsEnabled(man, false, false); Frames("is not to be animated", 3); DbAnim.SetAnimationsEnabled(man, true, false); Frames("and is", 3);
        SceneDb.SceneAnimOn[_world.Index] = false; Frames("nobody is to be animated", 3); DbAnim.SetAnimationsEnabled(man, true, true); Frames("but he is", 3); SceneDb.SceneAnimOn[_world.Index] = true; Frames("and all are", 2);
        SceneDb.ObjFlags[man.Index] |= ObjFlag.Static; Frames("as a thing of the area", 3);
    }

    private void EachAnimation()
    {
        foreach (string name in Names)
            foreach ((string how, int flags, float speed) in ((string, int, float)[])[("once", 0, 1f), ("for ever", Loop, 1f), ("at once", NoFade, 1f), ("over what plays", Over | Loop, 1f), ("backwards", Loop, -1f), ("slowly", Loop, 0.3f), ("once backwards", 0, -2f)])
            {
                DbId man = One("pfo_man");
                if ((flags & Over) != 0) Does(man, "pause", 1f, Loop);
                Does(man, name, speed, flags); Frames($"{name} {how}", 2); AsOne($"{name} {how}, on", () => Frames("on", 36)); Frame($"{name} {how}, then"); Asked(man, name);
                Ends(man); AsOne($"{name} {how}, gone", () => Frame("on"));
            }
    }

    private void Changed()
    {
        DbId man = One("pfo_man");
        void From(string name, Action set) { Does(man, null); Does(man, "walk", 1f, Loop | NoFade); AsOne($"{name}, before", () => Frames("on", 9)); set(); Frames(name, 6); AsOne($"{name}, on", () => Frames("on", 40)); Frame($"{name}, then"); }
        From("held", () => Does(man, "walk", 0f, Loop));
        From("faster", () => Does(man, "walk", 3f, Loop));
        From("slower", () => Does(man, "walk", 0.25f, Loop));
        From("turned back", () => Does(man, "walk", -1f, Loop));
        From("anew", () => Does(man, "walk", 1f, Loop | Anew));
        From("no longer for ever", () => Does(man, "walk"));
        From("ended", () => Does(man, "walk", 1f, Stop));
        From("faded", () => Does(man, "walk", 1f, FadesNow));
        From("faded and replaced", () => { Does(man, "walk", 1f, FadesNow); Does(man, "run", 1f, Loop); });
        From("replaced twice", () => { Does(man, "run", 1f, Loop); Does(man, "pause", 1f, Loop); });
        From("replaced twice in a blend", () => { Does(man, "run", 1f, Loop); Frames("a blend is begun", 3); Does(man, "pause", 1f, Loop); Frames("and another", 3); Does(man, "walk", 1f, Loop); });
        From("ended in a blend", () => { Does(man, "run", 1f, Loop); Frames("begun", 3); Does(man, "run", 1f, Stop); });
        From("the older is ended in a blend", () => { Does(man, "run", 1f, Loop); Frames("begun, the older", 3); Does(man, "walk", 1f, Stop); });
        From("the current one", () => { Does(man, "current", 2f, Loop); Asked(man, "walk"); });
        From("in a hurry", () => DbAnim.PoseSaid.Hurries(man, 2f, 1f));
        DbAnim.PoseSaid.Hurries(man, 1f, 100f); Frame("in no hurry");
        for (int k = 14; k <= 18; k++) { Does(man, null); Does(man, "hit", 1f, NoFade); AsOne($"a strike, {k} frames", () => Frames("on", k)); Does(man, "hit"); Frames($"asked for again after {k}", 4); }
        for (int k = 14; k <= 18; k++) { Does(man, null); Does(man, "hit", 1f, NoFade | Fades); AsOne($"a strike that ends, {k} frames", () => Frames("on", k)); Does(man, "hit"); Frames($"asked for again as it ends after {k}", 4); }
    }

    /// <summary>Every set of the ten bits a caller may set, over nothing, over one that plays and over itself.</summary>
    private void EveryManner()
    {
        DbId man = One("pfo_man");
        foreach (string before in (string[])["nothing", "pause", "walk"])
            for (int some = 0; some < 32; some++)
                AsOne($"over {before}, {some * 32:x3} on", () =>
                {
                    _was.Clear();
                    for (int flags = some * 32; flags < some * 32 + 32; flags++)
                    {
                        Does(man, null);
                        if (before != "nothing") { Does(man, before, 1f, Loop | NoFade); Frame($"{flags:x3} before"); }
                        Say($"{DbAnim.PlayAnimation(man, "walk", 1f, flags, 0.1f)}"); Frames($"{flags:x3}", 3);
                        Say($"{DbAnim.PlayAnimation(man, "hit", 1f, flags, 0f)}"); Frame($"{flags:x3} and a strike");
                        Asked(man, "walk", "hit");
                    }
                });
        _was.Clear(); Frame("after");
    }

    private void Queues()
    {
        DbId man = One("pfo_man");
        Does(man, "hit", 1f, Fades); Does(man, "walk", 1f, Loop | Later); Frames("one after another", 24);
        Does(man, null); Does(man, "hit", 1f, Fades); Does(man, "cast", 1f, Later | Fades); Does(man, "walk", 1f, Loop | Later); Asked(man, "hit", "cast", "walk"); Frames("two after one", 60);
        Does(man, null);
        for (int k = 0; k < 12; k++) { Does(man, k % 2 == 0 ? "walk" : "run", 1f, Over | Anew | Loop); Frame($"{k + 1} over each other"); }
        AsOne("more than there is room for", () => Frames("on", 30)); Frame("more than there is room for, then");
        for (int k = 0; k < 12; k++) { Does(man, Names[k % 5], 1f, Later | Anew); if (k % 3 == 0) Frame($"{k + 1} to come"); }
        AsOne("many to come", () => Frames("on", 60)); Frame("many to come, then");
        Does(man, "pause", 1f, Loop | NoFade); Frames("and all are replaced", 3);
        Does(man, "run", 1f, Loop | Same); Frames("in the time of the one before", 4); Does(man, null); Does(man, "run", 1f, Loop | Same); Frames("in the time of none", 3);
        DbId[] many = [.. Enumerable.Range(0, 600).Select(k => Being("tfo_flame", new Vector3(k % 20, k / 20, 0)))];
        foreach (DbId id in many) Does(id, "walk", 1f, Loop);
        AsOne("six hundred that play", () => Frames("on", 6)); foreach (DbId id in many.Where(static (_, k) => k % 3 == 0)) Does(id, null); AsOne("a third stops", () => Frames("on", 3)); foreach (DbId id in many) Ends(id); Frames("all are gone", 2);
    }

    private void Transitions()
    {
        foreach (float fade in (float[])[0f, 0.0001f, 0.1f, 0.5f, 5f, -1f])
            foreach ((string a, string b) in ((string, string)[])[("walk", "run"), ("run", "hit"), ("pause", "odd"), ("cast", "blink"), ("bare", "walk")])
            {
                DbId man = One("pfo_man");
                Does(man, a, 1f, Loop | NoFade); AsOne($"{a}, for {b} by {F(fade)}", () => Frames("on", 7));
                Does(man, b, 1f, Loop, fade); Frames($"{a} to {b} by {F(fade)}", 3); AsOne($"{a} to {b} by {F(fade)}, on", () => Frames("on", 24)); Frame($"{a} to {b} by {F(fade)}, then");
                Ends(man); AsOne($"{a} to {b} by {F(fade)}, gone", () => Frame("on"));
            }
        foreach (float takes in (float[])[0f, 0.03125f, 1f, 30f])
        {
            ModelDef m = ModelCache.Acquire("pfo_base")!;
            AnimDef run = m.Anims.First(static x => x.Name == "pause");
            float was = run.TransTime;
            run.TransTime = takes; DbAnim.RestateClip(run);
            DbId man = One("pfo_man"); Does(man, "walk", 1f, Loop | NoFade); Frame($"before one that takes {F(takes)}"); Does(man, "pause", 1f, Loop); Frames($"one that takes {F(takes)}", 5); AsOne($"one that takes {F(takes)}, on", () => Frames("on", 40)); Frame($"one that takes {F(takes)}, then");
            Ends(man); run.TransTime = was; DbAnim.RestateClip(run); ModelCache.Release(m);
        }
        // in the time of the one before, which nobody ends: the newest is the first to be all there, and two go at once. One whose steps end on 1
        // to the last bit takes nobody along.
        ModelDef of = ModelCache.Acquire("pfo_base")!;
        AnimDef quick = of.Anims.First(static x => x.Name == "pause");
        float quickly = quick.TransTime;
        foreach (float takes in (float[])[0.1f, 0.125f])
        {
            quick.TransTime = takes; DbAnim.RestateClip(quick);
            DbId last = One("pfo_man");
            Does(last, "walk", 1f, Loop | NoFade); Frame($"one of three, {F(takes)}"); Does(last, "run", 1f, Loop | Same); Frame($"two of three, {F(takes)}"); Does(last, "pause", 1f, Loop | Same); Frames($"three, {F(takes)}", 6);
            Ends(last);
        }
        quick.TransTime = quickly; DbAnim.RestateClip(quick); ModelCache.Release(of);
    }

    private void Supers()
    {
        foreach (string model in (string[])["pfo_base", "pfo_mid", "pfo_man", "pfo_small", "pfo_deep"])
        {
            DbId man = One(model);
            foreach (string name in (string[])["walk", "run", "none such", "WALK", "", "NULL"]) { Does(man, name, 1f, Loop); Frames($"{model}: `{name}`", 3); Asked(man, name); AsOne($"{model}: `{name}`, on", () => Frames("on", 20)); }
            Say($"{DbAnim.LoadAddInAnimations(man, "pfo_extra")} {DbAnim.LoadAddInAnimations(man, "not there")} {DbAnim.LoadAddInAnimations(man, "")}");
            foreach (string name in (string[])["dance", "hit", "walk"]) { Does(man, name, 1f, Loop); Frames($"{model} with more: {name}", 3); Asked(man, name); AsOne($"{model} with more: {name}, on", () => Frames("on", 20)); }
            Does(man, "dance", 1f, Loop); Frame($"{model}: dances"); DbAnim.RemoveAddInAnimations(man); Frames($"{model}: and has it no more", 3); Asked(man, "dance"); Does(man, "dance", 1f, Loop); Frames($"{model}: and is asked to", 3);
            Ends(man); Frame($"{model} is gone");
        }
        DbId alone = One("pfo_alone"); DbAnim.LoadAddInAnimations(alone, "pfo_extra"); Does(alone, "dance", 1f, Loop | NoFade); Frames("one who has learned to dance", 4);
        DbAnim.RemoveAddInAnimations(alone); Frames("and forgot it as he does", 2); Does(alone, "dance", 1f, Loop); Frames("and is asked again", 4); Does(alone, "none such"); Frame("and for what he never knew");
    }

    private void Worn()
    {
        DbId man = One("pfo_man", new Vector3(0, 4, 0));
        DbId hand = Grows(man, "pfo_hand", "rhand"), head = Grows(man, "pfo_head", "head"), other = Grows(man, "pfo_other", "lhand"), onRoot = Grows(man, "pfo_head", "pfo_man");
        Grows(man, "pfo_belt", "pfo_man");
        DbId wings = Thing("pfo_wings"), ring = Grows(hand, "pfo_ring", "ring"), sword = Thing("tfo_sword");
        Rides(wings, man, "wings"); Rides(sword, man, "grip"); DbAnim.SetSynchronizeAnimations(wings, true);
        Frames("dressed", 2);
        Does(man, "walk", 1f, Loop); Does(wings, "walk", 1f, Loop); Frames("walks", 12); AsOne("walks on", () => Frames("on", 40));
        Does(man, "hit"); Frames("strikes", 6); DbAnim.PoseSaid.Hurries(man, 2f, 2f); Frames("in a hurry, and the wings with him", 8);
        Say($"amputated {_call.Amputate(man, "rhand")}"); Frames("the hand goes", 2); hand = Grows(man, "pfo_hand", "rhand"); Frames("another hand, while he strikes", 3); Does(man, "walk", 1f, Loop); Frames("and he walks", 4);
        Does(hand, "walk", 1f, Loop); Frames("a hand that is told to walk", 3);
        Ends(head); Frames("the head goes", 2); head = Grows(man, "pfo_head", "head"); Frames("and is back", 3);
        SceneDb.PartMerged[PartOf(man, 5)] = true; Frames("an arm that is drawn with another part", 3); SceneDb.PartMerged[PartOf(man, 5)] = false; Frames("and is not", 2);
        SceneDb.PartMerged[PartOf(hand, 1)] = true; Frames("a finger that is", 2); SceneDb.PartMerged[PartOf(hand, 1)] = false;
        DbId horse = One("tfo_horse", new Vector3(3, 5, 0)); Rides(man, horse, "saddle"); Does(horse, "walk", 1f, Loop); Frames("mounted", 6); DbAnim.SetSynchronizeAnimations(man, true); DbAnim.PoseSaid.Hurries(horse, 0.5f, 10f); Frames("in the horse's time", 6);
        Leaves(man); Frames("and off", 3); Ends(wings); Ends(man); Frames("he goes", 2);
    }

    private void Driven()
    {
        DbId man = One("pfo_man"), torch = Thing("tfo_torch", new Vector3(2, 2, 0)), still = One("pfo_man", new Vector3(4, 4, 0));
        Frames("nothing plays", 2);
        Does(man, "cast", 1f, NoFade); Does(torch, "burn", 1f, Loop); Does(still, "still", 1f, Loop); Frames("cast", 34); Frames("and it is over", 3);
        Does(man, "walk", 1f, Loop); Frames("smoke as he walks", 10);
        Does(man, "cast", 1f, Loop); Frames("cast again, from the walk", 12); Does(man, null); Frames("stopped", 2);
        DbAnim.ControlLightColour(PartOf(man, 12), new Vector3(0.5f, 0.25f, 1f)); Frames("his lamp is given a colour", 2); Does(man, "cast"); Frames("which is played over", 6);
        DbAnim.ControlLightColour(-1, Vector3.One); DbAnim.ControlLightColour(SceneDb.MaxParts, Vector3.One); Frame("nobody's lamp");
        DbChannelWrite? sink = DbAnim.ChannelSink; DbAnim.ChannelSink = null; Frames("nobody takes what an emitter is driven by", 4); DbAnim.ChannelSink = sink; Frames("somebody does", 2);
        for (int p = 0; p < 16; p++) Say($"{(DbAnim.LitMoving(PartOf(still, p)) ? "moves" : "-")}");
        Say($"{V(DbAnim.LitColour3(PartOf(still, 12), Vector3.Zero))} {F(DbAnim.LitRadius1(PartOf(still, 12), -1f))} {F(DbAnim.LitMul1(PartOf(still, 12), -1f))} {F(DbAnim.LitRadius1(-1, -1f))}"); Frame("what is lit");
        SceneDb.ObjFlags[still.Index] |= ObjFlag.Static; Does(still, "cast", 1f, Loop | NoFade); Frames("one of the area", 5);
        Does(man, null); _dt = 0f; Does(man, "wave"); Frames("a flag that does not count yet", 2); _dt = 1f / 32f; Frames("and does", 6); AsOne("and waves", () => Frames("on", 30)); Frame("and has waved");
        Becomes(man, "pfo_man"); Does(man, "walk", 1f, Loop); Frames("the lamp is another's", 4);
    }

    private void Looks()
    {
        DbId man = One("pfo_man", new Vector3(0, 4, 0)), at = One("pfo_small", new Vector3(3, 8, 0));
        void Look(float yaw = 60f, float pitch = 45f, float far = 0f, string head = "head", string part = "head") => DbAnim.BeginLookAt(man, at, part, head, yaw, pitch, 0f, far);
        Frames("before", 2);
        Look(); Frames("looks", 12); AsOne("looks on", () => Frames("on", 40)); Frame("has looked");
        Does(man, "walk", 1f, Loop); Frames("looks as he walks", 6);
        Goes(at, new Vector3(-6, -3, 2)); Frames("at one who goes behind him", 8); Goes(at, new Vector3(0, 5, 30)); Frames("and up", 6);
        DbAnim.EndLookAt(man); Frames("looks no more", 12); DbAnim.EndLookAt(man); Frame("and is told again");
        Look(); Frames("begins again", 4); DbAnim.EndLookAt(man); Frames("ends in the middle", 3); Look(20f, 10f); Frames("and begins in that", 6);
        Look(120f, 200f, 5f); Frames("with limits that are none", 3); Goes(at, new Vector3(0, 60, 0)); Frames("at one who is too far", 12); Goes(at, new Vector3(3, 8, 0));
        Look(-5f, float.NaN, -1f); Frames("with limits that are nonsense", 4); DbAnim.EndLookAt(man);
        Look(head: "none"); Look(part: "none"); Look(head: "neck_g", part: "rhand"); Frames("by the neck at a hand", 5);
        DbAnim.LookAtAim(man, 30f, -20f); Frame("aimed"); DbAnim.LookAtAim(man, float.NaN, 0f); Frames("aimed nowhere", 2);
        Say($"{(DbAnim.LookAtMeasure(man, new Vector3(1, 1, 0), out float yaw, out float pitch) ? "measured" : "not")} {F(yaw)}/{F(pitch)} {DbAnim.LookingAt(man)}"); Frame("measured");
        Becomes(at, "pfo_man"); Frames("the one he looks at is another body", 3); Look(); Frames("looked at again", 3); Ends(at); Frames("who goes", 4); at = One("pfo_small", new Vector3(-3, 8, 0)); Frames("and another has the row", 12);
        Look(); Frames("he looks at that one", 3); Becomes(man, "pfo_deep"); Frames("and is another himself", 4);
        Look(); Goes(at, SceneDb.ObjPos[man.Index]); Frames("at one who stands in him", 3); DbAnim.BeginLookAt(man, man, "rhand", "head", 60f, 60f, 0f, 0f); Frames("at his own hand", 4);
        DbAnim.BeginLookAt(default, man, "head", "head", 1f, 1f, 0f, 0f); DbAnim.EndLookAt(default); DbAnim.LookAtAim(default, 1f, 1f); Frame("nobody looks");
    }

    private void Layer()
    {
        DbAnim.PoseBefore = &Before;
        DbAnim.PoseAfter = &After;
        DbId man = One("pfo_man", new Vector3(0, 4, 0)), crate = Thing("tfo_crate", new Vector3(3, 3, 0)), rider = One("pfo_small");
        Rides(rider, crate, "lid");
        Does(man, "walk", 1f, Loop); Does(rider, "walk", 1f, Loop); Frames("two calls", 5);
        Ears.Bends = true; Frames("the neck is bent", 8);
        Does(man, "run", 1f, Loop); Frames("into another", 10);
        DbAnim.BeginLookAt(man, crate, "lid", "head", 60f, 60f, 0f, 0f); Frames("and he looks", 6); DbAnim.EndLookAt(man);
        Does(man, null); Frames("nothing plays", 3); Ears.Bends = false; Frames("straight again", 3);
        DbAnim.PoseWorld(PartOf(man, 4), out Vector3 at, out Quaternion q); Say($"{V(at)} {DbAnim.ForCheck.Q(q)}");
        AnimDef walk = ModelCache.Resolve(SceneDb.ObjModel[man.Index]!, "walk").Anim!;
        foreach (float t in (float[])[-1f, 0f, 0.3f, 0.99f, 1f, 7f, float.NaN]) Say($"at {F(t)} {V(DbAnim.SampledPos(PartOf(man, 7), walk, t, 0.5f))}");
        Frame("sampled");
        Say($"{DbAnim.RunCount(man)} {DbAnim.RunCount(rider)} {DbAnim.RunCount(default)}"); int s = DbAnim.RunSlot(rider, 0); Say($"{F(DbAnim.RunRate(s))} {F(DbAnim.RunTime(s))} {F(DbAnim.RunBlend(s))} {F(DbAnim.RunFade(s))} {DbAnim.RunFlagsOf(s)} {DbAnim.RunAnim(s)?.Name} {F(DbAnim.RunPosScale(s))}");
        DbAnim.RunTime(s) = 0.5f; DbAnim.RunRate(s) = 2f; DbAnim.RunBlend(s) = 0.5f; Frames("a run is written to", 4);
    }

    private void Another()
    {
        DbId man = One("pfo_man", new Vector3(0, 4, 0));
        DbId head = Grows(man, "pfo_head", "head");
        Does(man, "walk", 1f, Loop); Frames("before", 6);
        foreach (string to in (string[])["pfo_small", "tfo_crate", "pfo_deep", "pfo_man"]) { Becomes(man, to); Frames($"he is {to}", 3); Does(man, "run", 1f, Loop); Frames($"and runs as {to}", 3); Does(man, "walk", 1f, Loop); Frames($"and walks as {to}", 3); }
        ModelDef was = SceneDb.ObjModel[man.Index]!, now = ModelCache.Acquire("pfo_deep")!;
        SceneDb.ObjModel[man.Index] = now; DbAnim.RebindActiveRuns(man); PartTree.Build(man, now); DbAnim.TreeChanged(man); Frames("a file is read anew under what plays", 4); Asked(man, "walk");
        SceneDb.ObjModel[man.Index] = ModelCache.Acquire("tfo_crate")!; DbAnim.RebindActiveRuns(man); Frames("and has no such animation any more", 3); SceneDb.ObjModel[man.Index] = was; DbAnim.RebindActiveRuns(man); Frames("and has it again", 3);
        DbId crate = Thing("tfo_crate", new Vector3(3, 3, 0)); Does(crate, "walk", 1f, Loop); Frames("one that has none", 2);
        AnimDef[] had = was.Anims; Ends(head); Say($"{had.Length}"); Frames("without a head", 2);
    }

    private void NotSeen()
    {
        DbId man = One("pfo_man", new Vector3(0, 0, 0)), once = One("pfo_man", new Vector3(2, 0, 0)), torch = Thing("tfo_torch", new Vector3(1, 1, 0));
        Does(man, "walk", 1f, Loop); Does(once, "hit", 1f, NoFade | Fades); Does(torch, "burn", 1f, Loop); Frames("seen", 4);
        Eye(new Vector3(0, -20, 6), -Vector3.UnitY); Frames("the eye turns away", 4); AsOne("for long", () => Frames("on", 200)); Frame("for long, then"); Asked(man, "walk"); Asked(once, "hit");
        Does(once, "cast", 1f, NoFade); Does(man, "run", 1f, Loop); Frames("something begins that nobody sees", 5); AsOne("and goes on", () => Frames("on", 60)); Asked(once, "cast"); Frame("and goes on, then");
        Eye(new Vector3(0, -20, 6), Vector3.UnitY); Frames("the eye is back", 6); AsOne("and stays", () => Frames("on", 40)); Asked(once, "cast"); Frame("and stays, then");
        for (int k = 0; k < 6; k++) { Eye(new Vector3(0, -20, 6), k % 2 == 0 ? -Vector3.UnitY : Vector3.UnitY); Frames($"to and fro {k}", 2); }
        DbAnim.BeginLookAt(man, torch, "stick", "head", 60f, 60f, 0f, 0f); Eye(new Vector3(0, -20, 6), -Vector3.UnitY); Frames("he looks, and nobody sees it", 4); DbAnim.EndLookAt(man); Eye(new Vector3(0, -20, 6), Vector3.UnitY); Frames("and he is seen", 4);
        DbAnim.AnimateObject(man, 0.125f); Frame("the game steps him by itself"); Eye(new Vector3(0, -20, 6), -Vector3.UnitY); DbAnim.AnimateObject(man, 0.125f); DbAnim.AnimateObject(man, 0.125f); Frames("and twice while he is not seen", 2);
    }

    private void HowOften()
    {
        DbId[] line = [.. Enumerable.Range(0, 24).Select(k => One("pfo_man", new Vector3(k % 3 * 2, k * 6 - 12, 0)))];
        foreach (DbId id in line) Does(id, "walk", 1f, Loop | NoFade);
        Frames("a line that goes far", 12); AsOne("on", () => Frames("on", 40)); Frame("then");
        for (int k = 0; k < 40; k++) { Eye(new Vector3(0, -20 + k * 1.5f, 6), Vector3.UnitY); if (k % 10 == 0) Frame($"the eye walks {k}"); else AsOne($"the eye walks {k}", () => Frame("on")); }
        for (int k = 40; k > 0; k--) { Eye(new Vector3(0, -20 + k * 1.5f, 6), Vector3.UnitY); AsOne($"the eye walks back {k}", () => Frame("on")); }
        Eye(new Vector3(0, -20, 6), Vector3.UnitY);
        _camera = _call.NewCamera("camera"); SceneDb.CamViewAngle[_camera.Index] = 55f; SceneDb.CamFollow[_camera.Index] = line[12]; Frames("one of them is the player", 4);
        Does(line[20], "hit", 1f, NoFade); Does(line[21], "cast", 1f, NoFade); Frames("two far off do something else", 10);
        DbId sword = Thing("tfo_sword"); Rides(sword, line[18], "rhand"); Frames("one holds a sword", 4);
        DbId[] crowd = [.. Enumerable.Range(0, 60).Select(k => One("pfo_small", new Vector3(k % 10 * 2 - 10, k / 10 * 3 - 8, 0)))];
        foreach (DbId id in crowd) Does(id, "walk", 1f, Loop);
        Frames("a crowd", 4); AsOne("a crowd, on", () => Frames("on", 60)); Frame("a crowd, then");
        foreach (float dt in (float[])[0.2f, 0.004f, 0.5f]) { _dt = dt; Frames($"by {F(dt)}", 4); AsOne($"by {F(dt)}, on", () => Frames("on", 16)); }
        _dt = 1f / 32f; foreach (DbId id in crowd.Skip(20)) Ends(id); Frames("most go", 4); SceneDb.CamFollow[_camera.Index] = default; Frames("nobody is the player", 3);
        Eye(default, default, valid: false); Frames("no eye", 3); Eye(new Vector3(0, -20, 6), Vector3.UnitY); Frames("and one", 3);
        for (int k = 0; k < 8; k++) { Goes(line[k + 8], new Vector3(k, 0, 0)); Frame($"they come near {k}"); }
    }

    private void HandedOn()
    {
        for (int k = 0; k < 5; k++)
        {
            DbId man = One(k % 2 == 0 ? "pfo_man" : "pfo_small", new Vector3(k, 4, 0)), at = One("pfo_man", new Vector3(-k, 6, 0));
            Does(man, "walk", 1f, Loop); Does(man, "hit", 1f, Over); DbAnim.BeginLookAt(man, at, "head", "head", 60f, 60f, 0f, 0f); DbAnim.PoseSaid.Hurries(man, 3f, 1f); DbAnim.SetVisualScale(man, 2f, 1f); DbAnim.LoadAddInAnimations(man, "pfo_extra"); Frames($"round {k}", 4);
            Ends(k % 2 == 0 ? man : at); DbId next = One("pfo_man", new Vector3(k, 9, 0)); Frames($"round {k}, a row is handed on", 3); Does(next, "dance", 1f, Loop); Frames($"round {k}, and plays", 3);
            Ends(next); Ends(man); Ends(at); Frame($"round {k} is over");
        }
        DbId lit = One("pfo_man"); Does(lit, "cast", 1f, NoFade); Frames("one who burns", 12); Ends(lit); lit = One("pfo_man"); Frames("the next does not", 3); Does(lit, "walk", 1f, Loop); Frames("and smokes from nothing", 4);
    }

    private void AreaEnds()
    {
        for (int round = 0; round < 3; round++)
        {
            DbId man = One("pfo_man", new Vector3(0, 4, 0)), door = Thing("tfo_door", new Vector3(2, 4, 0)); DbId hand = Grows(man, "pfo_hand", "rhand");
            Does(man, "walk", 1f, Loop); Does(door, "opening1", 1f, NoFade); Frames($"area {round}", 6);
            if (round == 1) { Does(man, "hit"); for (int k = 0; k < 4; k++) { DbAnim.Settle(); Row($"a loading picture is up {k}"); } _dt = 4f; Frame("and one long frame"); _dt = 1f / 32f; }
            if (round == 2) { DbFeed.ContextLost(); Frames("the device is lost", 2); }
            nint old = SceneDb.SceneFacade[_world.Index]; Ends(door);
            _call.DestroyScene(old); DbAnim.Settle(); Row($"area {round} is gone");
            _world = _call.NewScene("sceneArea"); _call.InitGrid(SceneDb.SceneFacade[_world.Index], 8, 8, 1);
            if (SceneDb.Objects.Valid(man)) { ObjectSlots.JoinScene(man, Shell(man), _world, SceneDb.SceneFacade[_world.Index]); Frames($"he goes on from area {round}", 4); Asked(man, "walk"); Ends(man); }
            Frames($"after area {round}", 2);
        }
    }

    private void Time()
    {
        DbId man = One("pfo_man", new Vector3(0, 4, 0)), once = One("pfo_man", new Vector3(3, 4, 0)), far = One("pfo_man", new Vector3(0, 60, 0));
        foreach ((string name, float dt) in ((string, float)[])[("no time", 0f), ("a hair", 1e-7f), ("a thousandth", 0.001f), ("a quarter", 0.25f), ("just one length", 1f), ("a little more", 1.0001f), ("two and a half", 2.5f), ("an hour", 3600f), ("backwards", -0.25f), ("as ever", 1f / 32f)])
        { foreach (DbId id in (DbId[])[man, far]) { Does(id, null); Does(id, "walk", 1f, Loop); } Does(once, "hit", 1f, Fades); Frames($"before {name}", 3); _dt = dt; Frames(name, 5); _dt = 1f / 32f; Frame($"after {name}"); }
        for (int k = 0; k < 90; k++) { _dt = (k * 7 % 13) / 160f; if (k % 30 == 0) Frame($"uneven {k}"); else AsOne($"uneven {k}", () => Frame("on")); }
        _dt = 0f; Frames("paused", 3); Does(man, "hit"); Frames("asked for in the pause", 3); _dt = 1f / 32f; Frames("and on", 3);
        foreach (float fps in (float[])[20f, 30f, 60f, 144f, 500f]) { _dt = 1f / fps; Does(man, "walk", 1f, Loop | NoFade); AsOne($"at {F(fps)} a second", () => Frames("on", (int)fps + 4)); Frame($"at {F(fps)} a second, then"); }
    }

    private void Hours()
    {
        DbId man = One("pfo_man", new Vector3(0, 4, 0)), looks = One("pfo_small", new Vector3(2, 4, 0)), far = One("pfo_man", new Vector3(0, 70, 0));
        Does(man, "walk", 1f, Loop); Does(looks, "run", 0.37f, Loop); Does(far, "pause", 1.01f, Loop); DbAnim.BeginLookAt(looks, man, "head", "head", 60f, 60f, 0f, 0f);
        for (int hour = 1; hour <= 4; hour++)
        {
            long heard = 0;
            for (int k = 0; k < 6000; k++) { DbAnim.Animate(_world, 0.6f); DbAnim.Settle(); heard += _events.Count; _events.Clear(); DbFeed.FoldForCheck(); SceneDb.Objects.TakeDirty(); SceneDb.Parts.TakeDirty(); SceneDb.Scenes.TakeDirty(); }
            Say($"{heard} events"); Asked(man, "walk"); Asked(looks, "run"); Asked(far, "pause"); Frame($"hour {hour}");
        }
        Does(man, "hit", 1f, NoFade | Fades); Frames("and a strike", 20);
    }

    private void Knobs()
    {
        DbId man = One("pfo_man", new Vector3(0, 4, 0)), far = One("pfo_man", new Vector3(0, 60, 0));
        Does(man, "walk", 1f, Loop); Does(far, "walk", 1f, Loop); Frames("as shipped", 4);
        foreach (string name in (string[])["curves", "crossfade", "enabled"])
            foreach (bool on in (bool[])[false, true]) { (name == "enabled" ? AnimKnobs.Enabled : Knob(name)).SetTransient(on); Frames($"{name} {(on ? "on" : "off")}", 4); Does(man, on ? "walk" : "run", 1f, Loop); Frames($"{name} {(on ? "on" : "off")}, into another", 7); }
        foreach (float d in (float[])[0f, 10f, 160f, 30f]) { Renderer.AnimDist.SetTransient(d); Frames($"posed as far as {F(d)}", 8); }
        foreach (bool on in (bool[])[false, true]) { Dangly.Enabled.SetTransient(on); Frames($"cloth {(on ? "swings" : "hangs")}", 2); }
    }

    private void NotFinite()
    {
        float[] odd = [float.NaN, float.PositiveInfinity, float.NegativeInfinity, float.MaxValue, 1e-40f];
        DbId man = One("pfo_man", new Vector3(0, 4, 0));
        void Then(string name) { Frames(name, 3); _dt = 1f / 32f; Does(man, null); Does(man, "walk", 1f, Loop | NoFade); AsOne($"{name}, after", () => Frames("on", 5)); }
        Then("before");
        foreach (float x in odd)
        {
            _dt = x; Then($"a frame of {F(x)}");
            Does(man, "run", x, Loop); Then($"a speed of {F(x)}"); Does(man, "run", 1f, Loop, x); Then($"a fade of {F(x)}");
            DbAnim.PoseSaid.Hurries(man, x, 1f); Then($"a hurry to {F(x)}"); DbAnim.PoseSaid.Hurries(man, 1f, x); Then($"a hurry by {F(x)}"); DbAnim.PoseSaid.Hurries(man, 1f, 1000f); Then($"no hurry of {F(x)}");
            DbAnim.PoseSaid.Puts(man, 0, x); Then($"at the time {F(x)}"); DbAnim.PoseSaid.Puts(man, 0, 0.5f, x); Then($"at the weight {F(x)}");
            DbAnim.SetVisualScale(man, x, 0.1f); Then($"looks of {F(x)}"); DbAnim.SetVisualScale(man, 2f, x); Then($"looks over {F(x)}"); DbAnim.SetVisualScale(man, 1f, 0f);
            ModelDef m = ModelCache.Acquire("pfo_base")!; AnimDef run = m.Anims.First(static a => a.Name == "pause"); (float length, float takes) = (run.Length, run.TransTime);
            run.Length = x; DbAnim.RestateClip(run); Does(man, "pause", 1f, Loop); Then($"one as long as {F(x)}"); run.Length = length; DbAnim.RestateClip(run); run.TransTime = x; DbAnim.RestateClip(run); Does(man, "pause", 1f, Loop); Then($"one that takes {F(x)}"); run.TransTime = takes; DbAnim.RestateClip(run); ModelCache.Release(m);
            int p = PartOf(man, 2); SceneDb.PartRot[p] = new Quaternion(x, 0, 0, 1); SceneDb.PartPos[p] = new Vector3(x, 0, 0); SceneDb.PartScale[p] = x; Does(man, "run", 1f, Loop); Then($"a part at {F(x)}");
            DbId at = One("pfo_man", new Vector3(3, 3, 0)); Goes(at, new Vector3(x, 0, 0)); DbAnim.BeginLookAt(man, at, "head", "head", 60f, 60f, 0f, 0f); Then($"looks at {F(x)}"); Ends(at); AsOne($"looked at {F(x)}", () => Frames("on", 12));
        }
    }

    private void InTheMiddle()
    {
        DbId man = default, other = default;
        void Then(string name, string at, Action<DbId> what, Action? first = null)
        {
            _then.Clear(); man = One("pfo_man", new Vector3(0, 4, 0)); other = One("pfo_small", new Vector3(2, 4, 0)); Does(other, "run", 1f, Loop);
            first?.Invoke(); if (first == null) Does(man, "walk", 1f, Loop | NoFade);
            _then[at] = what; Frames(name, 10); AsOne($"{name}, on", () => Frames("on", 40)); Frame($"{name}, then"); _then.Clear(); Ends(man); Ends(other); Frame($"{name}, over");
        }
        Then("a step starts another", "snd_footstep", id => Does(id, "run", 1f, Loop));
        Then("a step starts itself anew", "snd_footstep", id => Does(id, "walk", 1f, Loop | Anew));
        Then("a step puts one over", "snd_footstep", id => Does(id, "wave", 1f, Over));
        Then("a step ends all", "snd_footstep", id => Does(id, null));
        Then("a step ends all and starts", "snd_footstep", id => { Does(id, null); Does(id, "walk", 1f, Loop | NoFade); });
        Then("a step ends him", "snd_footstep", Ends);
        Then("a step ends another", "snd_footstep", id => { if (id.Value == man.Value) Ends(other); });
        Then("a step makes one", "snd_footstep", _ => { if (Living().Length < 12) Does(One("pfo_small", new Vector3(1, 1, 0)), "walk", 1f, Loop); }); foreach (int i in Living()) Ends(SceneDb.Objects.IdAt(i));
        Then("the wrap starts another", "loopwalk", id => Does(id, "run", 1f, Loop));
        Then("the wrap ends all", "loopwalk", id => Does(id, null)); Then("the wrap ends him", "loopwalk", Ends);
        Then("the wrap puts the time elsewhere", "loopwalk", id => DbAnim.RunTime(DbAnim.RunSlot(id, 0)) = 0.4f); Then("the wrap turns it back", "loopwalk", id => DbAnim.RunRate(DbAnim.RunSlot(id, 0)) = -1f);
        Then("the end starts another", "donehit", id => Does(id, "walk", 1f, Loop), () => Does(man, "hit", 1f, NoFade | Fades)); Then("the end starts itself", "donehit", id => Does(id, "hit", 1f, NoFade | Fades), () => Does(man, "hit", 1f, NoFade | Fades));
        Then("the end ends him", "donehit", Ends, () => Does(man, "hit", 1f, NoFade | Fades)); Then("the start of what waited ends all", "startwalk", id => Does(id, null), () => { Does(man, "hit", 1f, NoFade | Fades); Does(man, "walk", 1f, Loop | Later); });
        Then("the start starts", "startrun", id => Does(id, "walk", 1f, Loop), () => Does(man, "run", 1f, Loop)); Then("two that start each other", "startrun", id => { _then["startwalk"] = who => Does(who, "run", 1f, Loop | Anew); Does(id, "walk", 1f, Loop | Anew); }, () => Does(man, "run", 1f, Loop));
        Then("being replaced starts another", "donewalk", id => Does(id, "pause", 1f, Loop), () => { Does(man, "walk", 1f, Loop | NoFade); Frame("walks first"); _then["donewalk"] = id => Does(id, "pause", 1f, Loop); Does(man, "run", 1f, Loop); });
        Then("a strike in the middle of its events", "hit", id => Does(id, "walk", 1f, Loop), () => Does(man, "hit", 1f, NoFade)); Then("a step moves him", "snd_footstep", id => Goes(id, SceneDb.ObjPos[id.Index] + new Vector3(0.5f, 0, 0)));
        Then("a step changes his body", "snd_footstep", id => Becomes(id, "pfo_deep")); Then("a step asks", "snd_footstep", id => { Asked(id, "walk", "run"); AsksPose(id); }); Then("a step looks", "snd_footstep", id => DbAnim.BeginLookAt(id, other, "head", "head", 60f, 60f, 0f, 0f));
        Then("a step has the other stepped", "snd_footstep", id => { if (id.Value == man.Value) DbAnim.AnimateObject(other, 0.1f); }); Then("a step has himself stepped", "snd_footstep", id => { if (_events.Count < 40) DbAnim.AnimateObject(id, 0.05f); });
    }

    private void AsksPose(DbId id) { if (_call.PartAt(Shell(id), "rhand", out Vector3 at, out _)) Say($"rhand at {V(at)}"); }

    private void Behaviours()
    {
        DbId man = One("pfo_man", new Vector3(0, 4, 0)), label = Thing("tfo_crate", new Vector3(2, 2, 0)), other = One("pfo_small", new Vector3(3, 3, 0));
        Does(man, "walk", 1f, Loop); Does(other, "walk", 1f, Loop);
        DbAnim.ForCheck.Installs(label, Sayer(), true); Frames("one that a behaviour moves", 4); DbAnim.ForCheck.Installs(other, Sayer(), true); Frames("and one that walks", 6);
        DbAnim.ForCheck.Installs(label, _at.Behaviour(DbBehaviorKind.Attach, Shell(man), PartOf(man, 7), new Vector3(0, 0, 0.5f)), true); Frames("one that hangs on a hand", 6);
        Goes(other, new Vector3(0, 70, 0)); Frames("a behaviour far off", 6); DbAnim.ForCheck.Installs(other, 0, true); Frames("and none any more", 6);
        Eye(new Vector3(0, -20, 6), -Vector3.UnitY); DbAnim.ForCheck.Installs(man, Sayer(), true); Frames("behind the eye", 6); Ends(man); Frames("he goes", 3);
    }

    private void Panels()
    {
        DbId doll = Listens(Make("pfo_man", default, _panel)), man = One("pfo_man", new Vector3(0, 4, 0));
        Does(doll, "pause", 1f, Loop); Does(man, "pause", 1f, Loop); Frames("a panel nobody steps", 2); _panels = true; Frames("and is stepped", 6);
        for (int k = 0; k < 6; k++) { Does(doll, "walk", 1f, Loop); Does(man, "walk", 1f, Loop); Frame($"told to walk each frame {k}"); }
        _between = () => DbAnim.Animate(_world, _dt); Frames("the world stepped twice", 3); _between = () => DbAnim.Animate(_panel, 0f); Frames("the panel stepped twice", 3); _between = null;
        ObjectSlots.JoinScene(doll, Shell(doll), default, 0); Frames("into no scene", 2); DbAnim.AnimateObject(doll, 0.1f); DbAnim.AnimateObject(doll, 0.1f); Frame("where the game steps it");
        ObjectSlots.JoinScene(doll, Shell(doll), _world, SceneDb.SceneFacade[_world.Index]); Frames("into the world", 3);
    }

    private void Levels()
    {
        DbId[] trees = [.. Enumerable.Range(0, 4).Select(k => Thing("tfo_tree", new Vector3(k, k * 14 - 10, 0)))];
        foreach (DbId id in trees) Does(id, "walk", 1f, Loop);
        Frames("trees that sway", 8);
        for (int k = 0; k < 10; k++) { Eye(new Vector3(0, -20 + k * 6, 6), Vector3.UnitY); Frame($"the eye comes nearer {k}"); }
        ModelDef one = ModelCache.Acquire("tfo_tree1")!, two = ModelCache.Acquire("tfo_tree2")!; DbAnim.SetLodModels(trees[1], one, two); DbAnim.SetLodModels(trees[2], two, null); Eye(new Vector3(0, -40, 6), Vector3.UnitY); Frames("others stand in for two", 6);
    }

    /// <summary>Many frames of anything, by a seed of its own.</summary>
    private void LongSession()
    {
        uint seed = 0x6C078965;
        int Next(int n) { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; return (int)(seed % (uint)n); }   // not-an-offset: xorshift
        string[] models = ["pfo_man", "pfo_small", "pfo_deep", "pfo_wings", "tfo_torch", "tfo_flame", "tfo_horse", "tfo_tree"];
        var all = new List<DbId>();
        _then["blur_start"] = id => { if (Next(2) == 0) Does(id, Names[Next(5)], 1f, Loop); }; _then["snd_footstep"] = id => { if (Next(40) == 0) Ends(id); }; _then["donehit"] = id => { if (Next(3) == 0) Does(id, "walk", 1f, Loop); };
        for (int part = 0; part < 24; part++)
            AsOne($"part {part}", () =>
            {
                _was.Clear();
                for (int frame = 0; frame < 60; frame++)
                {
                    all.RemoveAll(static id => !SceneDb.Objects.Valid(id));
                    for (int k = Next(6); k >= 0; k--)
                    {
                        var spot = new Vector3(Next(60) - 30, Next(120) - 30, 0);
                        if (all.Count < 8 || all.Count < 50 && Next(4) == 0) { string m = models[Next(models.Length)]; DbId id = m.StartsWith("pfo", StringComparison.Ordinal) ? One(m, spot) : Thing(m, spot); all.Add(id); if (Next(2) == 0) Does(id, "walk", 1f, Loop); continue; }
                        DbId a = all[Next(all.Count)], b = all[Next(all.Count)];
                        if (!SceneDb.Objects.Valid(a) || !SceneDb.Objects.Valid(b)) continue;
                        switch (Next(18))
                        {
                            case 0 or 1 or 2 or 3 or 4: Does(a, Names[Next(Names.Length)], (Next(9) - 2) * 0.5f, Next(3) == 0 ? Next(1024) : Next(2) * Loop, Next(4) * 0.125f); break;   // not-an-offset: any set of the flags
                            case 5: Goes(a, spot); break;
                            case 6: Rides(a, b, Next(2) == 0 ? "rhand" : "head"); break;
                            case 7: Leaves(a); break;
                            case 8: Ends(a); break;
                            case 9 or 10: DbAnim.BeginLookAt(a, b, "head", "head", 60f, 45f, 0f, Next(2) * 20f); break;
                            case 11: DbAnim.EndLookAt(a); break;
                            case 12: DbAnim.SetSynchronizeAnimations(a, Next(2) == 0); break;
                            case 13: DbAnim.PoseSaid.Hurries(a, Next(5) * 0.5f, Next(4)); break;
                            case 14: Grows(a, Next(2) == 0 ? "pfo_head" : "pfo_hand", Next(2) == 0 ? "head" : "rhand"); break;
                            case 15: DbAnim.LoadAddInAnimations(a, "pfo_extra"); break;
                            case 16: Asked(a, Names[Next(Names.Length)]); break;
                            default: DbAnim.AnimateObject(a, Next(4) * 0.05f); break;
                        }
                    }
                    if (Next(12) == 0) Eye(new Vector3(Next(41) - 20, Next(81) - 60, 6), new Vector3(Next(3) - 1, Next(2) * 2 - 1, 0));
                    _dt = Next(10) == 0 ? Next(5) * 0.25f : 1f / 32f;
                    Frame($"{frame}");
                }
            });
        _then.Clear(); _was.Clear();
    }

    /// <summary>The wind and the mist of those who move, the air of a strike: who walks, what he wears and rides, a thing, one who is not seen.</summary>
    private void Behind()
    {
        DbId man = One("pfo_man", new Vector3(0, 4, 0)), crate = Thing("tfo_crate", new Vector3(3, 3, 0)), far = One("pfo_small", new Vector3(0, 70, 0));
        DbId hand = Grows(man, "pfo_hand", "rhand"), sword = Thing("tfo_sword"), imp = One("pfo_small"); Rides(sword, man, "grip"); Rides(imp, man, "wings");
        foreach (DbId id in (DbId[])[man, crate, sword, far]) { SceneDb.ObjSeamFlags[id.Index] |= (uint)SeamFlag.Wind; SceneDb.ObjSeamWind[id.Index] = 1f + id.Index; }
        Frames("nobody has moved", 2);
        for (int k = 1; k <= 4; k++) { Goes(man, new Vector3(k * 0.25f, 4, 0)); Goes(crate, new Vector3(3, 3 + k * 0.5f, 0)); Goes(far, new Vector3(k, 70, 0)); Frame($"they move {k}"); }
        Frames("and stand", 2);
        Goes(man, new Vector3(40, 4, 0)); Frame("he is set down elsewhere"); Goes(man, new Vector3(0, 4, 0)); Frame("and back");
        Does(man, "hit", 1f, NoFade); Does(far, "hit", 1f, NoFade); Does(imp, "hit", 1f, NoFade); Frames("strikes", 12);
        Eye(new Vector3(0, -20, 6), -Vector3.UnitY); for (int k = 1; k <= 3; k++) { Goes(man, new Vector3(-k, 4, 0)); Frame($"nobody sees him move {k}"); } Eye(new Vector3(0, -20, 6), Vector3.UnitY); Frames("and one does", 2);
        Does(man, "walk", 1f, Loop); Leaves(imp); for (int k = 1; k <= 4; k++) { Goes(man, new Vector3(0, 4 + k * 0.25f, 0)); Frame($"walks {k}"); }
        _then["snd_footstep"] = id => Goes(id, SceneDb.ObjPos[id.Index] + new Vector3(0, 0.125f, 0)); Frames("a step moves him", 30); _then.Clear();
        SceneDb.ObjSeamFlags[man.Index] &= ~(uint)SeamFlag.Wind; Goes(man, new Vector3(1, 1, 0)); Frames("he blows no more", 2); Ends(man); man = One("pfo_man", new Vector3(5, 5, 0)); Frames("the next stands elsewhere", 3);
        Say($"{hand.IsNull}"); Frame("then");
    }

    /// <summary>Lamps whose animation comes in while a lightmap is baked: they are stepped at once, seen or not, until they are all there.</summary>
    private void Settling()
    {
        DbId[] lamps = [.. Enumerable.Range(0, 4).Select(k => Thing("tfo_torch", new Vector3(2 * k, k == 3 ? 150 : k == 2 ? -40 : 4, 0)))]; DbId man = One("pfo_man", new Vector3(1, 100, 0)), behind = One("pfo_man", new Vector3(1, -50, 0));
        foreach (bool bakes in (bool[])[false, true])
        {
            LightmapBake.Hold = bakes;
            foreach (DbId id in lamps) { Does(id, null); Does(id, "burn", 1f, Loop); }
            foreach (DbId id in (DbId[])[man, behind]) { Does(id, null); Does(id, "still", 1f, Loop | Same); Does(id, "walk", 1f, Loop | Same); }
            Frames(bakes ? "a map is baked" : "no map is baked", 14);
        }
        LightmapBake.Hold = false; Frames("it is baked", 3);
    }

    /// <summary>Those who wear a skin, and what one's event does to one who was stepped before him or comes after.</summary>
    private void SkinsInOrder()
    {
        DbId[] three = [.. Enumerable.Range(0, 3).Select(k => One("tfo_skinned", new Vector3(3 * k, 4, 0)))]; DbId a = three[0], b = three[1], c = three[2];
        Frames("they stand", 2);
        foreach (DbId id in three) Does(id, "walk", 1f, Loop | NoFade); Frames("they walk", 6);
        DbId sword = Thing("tfo_sword"), head = Grows(b, "tfo_skinned", "head"); Rides(sword, a, "rhand"); Frames("one wears another", 4);
        void On(string name, Action<DbId> what) { _then["snd_footstep"] = what; Frames(name, 20); _then.Clear(); Frames($"{name}, and no more", 2); foreach (DbId id in three) if (SceneDb.Objects.Valid(id)) Does(id, "walk", 1f, Loop | NoFade); }
        On("a step moves the two others", id => { foreach (DbId o in three) if (o.Value != id.Value) Goes(o, SceneDb.ObjPos[o.Index] + new Vector3(0, 0.125f, 0)); });
        On("a step turns a bone of the two others", id => { foreach (DbId o in three) if (o.Value != id.Value) { SceneDb.PartRot[PartOf(o, 2)] = Turn(Vector3.UnitZ, _events.Count % 3); DbAnim.PoseWritten(o); } });
        On("a step asks where the two others are", id => { foreach (DbId o in three) if (o.Value != id.Value) { AsksPose(o); Goes(o, SceneDb.ObjPos[o.Index] + new Vector3(0.125f, 0, 0)); AsksPose(o); } });
        On("a step starts another on the two others", id => { foreach (DbId o in three) if (o.Value != id.Value) Does(o, "pause", 1f, Loop); });
        On("a step has the others stepped", id => { foreach (DbId o in three) if (o.Value != id.Value && _events.Count < 30) DbAnim.AnimateObject(o, 0.03125f); });
        SceneDb.PartEnabled[PartOf(b, 13)] = false; Frames("a robe is off", 3); SceneDb.PartEnabled[PartOf(b, 13)] = true; Frames("and on", 3);
        Rides(c, b, "rhand"); Frames("one rides another", 5); Rides(b, a, "rhand"); Frames("and he the third", 5); DbAnim.SetVisualScale(a, 2f, 0.25f); Frames("who grows", 10);
        Becomes(b, "tfo_ogre"); Frames("one is another", 3); Becomes(b, "tfo_skinned"); Frames("and himself again", 3); if (SceneDb.Objects.Valid(head)) Ends(head); Frames("without the other", 3);
        On("a step ends the two others", id => { foreach (DbId o in three) if (o.Value != id.Value) Ends(o); });
    }

    /// <summary>What stands on the lines of a panel's text is stepped by no time, with the panel.</summary>
    private void Lines()
    {
        DbId chat = Label("a line", _panel), hidden = Label("another", _panel), world = Label("in the world", _world); SceneDb.ObjVisible[hidden.Index] = false; _panels = true;
        DbId[] on = [.. Enumerable.Range(0, 4).Select(_ => Listens(Make("pfo_man", default, default(DbId))))];
        (DbId Text, DbId[] Has)[] texts = [(chat, [on[0], on[1]]), (hidden, [on[2]]), (world, [on[3]])];
        foreach ((DbId text, DbId[] has) in texts) TextObjects.Of(text)!.PublishedQuads = new QuadList { Attached = [.. has.Select(static id => (id, 0f, 0f))], AttachedCount = has.Length };
        Frames("they stand", 2); foreach (DbId id in on) { Does(id, "walk", 1f, Loop); Does(id, "hit", 1f, Over); } Frames("they are asked to walk", 4);
        SceneDb.ObjVisible[hidden.Index] = true; Frames("one is shown", 3); foreach (DbId id in on) Does(id, "cast", 1f, NoFade | Loop); Frames("another", 3); DbAnim.PoseSaid.Puts(on[0], 0, 0.6f); Frames("at another time", 2);
        Ends(on[1]); Frames("one goes", 2); foreach ((DbId text, _) in texts) TextObjects.Of(text)!.ResetQuads(); Frames("nobody stands on them", 2); foreach (DbId id in on) Ends(id);
    }

    private static readonly float[] Moments = [0f, 1e-6f, 0.1f, 0.25f, 0.2500001f, 0.3f, 0.4f, 0.5f, 0.5000059f, 0.55f, 0.63f, 0.7f, 0.75f, 0.9f, 0.99f, 1f];

    /// <summary>Those who play nothing: one that grows for a while, one whose looks are on their way, and one who ends others on the walk that
    /// steps them all, so that the list they stand in is another when he is done.</summary>
    private void Awake()
    {
        DbId crate = Thing("tfo_crate"), rider = Thing("tfo_sword"), far = Thing("tfo_crate", new Vector3(4, 0, 0)); Rides(rider, crate, "tfo_crate"); Frames("at rest", 3);
        DbAnim.SetVisualScale(crate, 2f, 0.25f); Frames("one grows", 12);
        _at.Visual[far.Value] = (new Vector3(0, 0, 1), Quaternion.Identity, 2f, true); DbAnim.SetVisualTransformed(far); Frames("one is on its way", 4);
        _at.Visual[far.Value] = (new Vector3(0, 0, 2), Quaternion.Identity, 2f, true); Frames("and goes on", 3); _at.Visual[far.Value] = (new Vector3(0, 0, 3), Quaternion.Identity, 2f, false); Frames("and is there", 3);
        DbId[] row = [.. Enumerable.Range(0, 5).Select(k => One("pfo_small", new Vector3(k, 4, 0)))]; foreach (DbId id in row) Does(id, "pause", 1f, Loop); Frames("five wait", 2);
        _then["donehit"] = id => { Ends(row[0]); Ends(row[2]); }; Does(row[4], null); Does(row[4], "hit", 4f, NoFade | Fades); Frames("two go as one ends", 24); _then.Clear();
    }

    /// <summary>Every shape of a track at many moments, in full and as a blend, by the game's own step; and past its ends, asked for by hand.</summary>
    private void EveryTrack()
    {
        foreach (string name in _shapes.Select(static x => x.Model).Distinct().ToList())
        {
            string[] what = [.. _shapes.Where(x => x.Model == name).Select(static x => x.What)];
            var said = new StringBuilder[what.Length];
            for (int k = 0; k < said.Length; k++) said[k] = new StringBuilder();
            DbId id = Make(name, new Vector3(0, 4, 0));
            int first = PartOf(id, 1);
            AnimDef all = SceneDb.ObjModel[id.Index]!.Anims[0];
            all.TransTime = 1e9f; DbAnim.RestateClip(all);   // (so that a weight stays what it is put at)
            Does(id, "all", 1f, Loop | NoFade);
            foreach (bool curves in (bool[])[true, false])
            {
                Knob("curves").SetTransient(curves);
                foreach (float t in Moments)
                    foreach (float weight in (float[])[1f, 0.375f])
                    {
                        DbAnim.PoseSaid.Puts(id, 0, t, weight);
                        AsOne($"{name}, {(curves ? "curved" : "straight")}, at {F(t)} by {F(weight)}", () => { _was.Clear(); Frame("on"); });
                        for (int k = 0; k < said.Length; k++) DbAnim.PoseSaid.Adds(said[k], first + k);
                    }
                if (name.StartsWith("pfo_place", StringComparison.Ordinal))
                    foreach (float t in (float[])[-1f, -0.25f, 1.2f, 1.5f, 5f, 1e30f, float.NaN, float.PositiveInfinity, float.NegativeInfinity])
                        for (int k = 0; k < said.Length; k++) said[k].Append(V(DbAnim.SampledPos(first + k, all, t, 1.5f)));
            }
            for (int k = 0; k < said.Length; k++) _rows.Add($"track\t{name} {what[k]}\t{TexRegistry.OracleHost.Digest(said[k].ToString())}");
            Ends(id); _was.Clear();
            AsOne($"{name} is gone", () => Frame("on"));
        }
        _was.Clear();
    }
}
