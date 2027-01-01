using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The composition half of <see cref="DbAnim"/>'s suite: how names resolve across appended pieces,
/// which piece an amputation takes, and what a tree change does to the objects riding the creature. Reached
/// from <c>DbAnim.SelfCheck.cs</c>'s <c>SelfCheck</c>, which is the suite's one entry point.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>A name that only an APPENDED piece carries resolves against the whole composition, and both
    /// overloads of the question give the same answer. <c>Gob::Append</c> asks with a managed string, and a
    /// creature's later body parts anchor to nodes the earlier ones brought -- so an overload that searched
    /// only the base model refused those appends and the pieces never existed.</summary>
    private static void Composition(Checker check)
    {
        DbId scene = SceneDb.Scenes.Alloc();
        DbId body = Subject(Chain(), scene, out _);
        DbId piece = Subject(Graft(), scene, out int pieceFirst);
        check.Expect(SceneDb.PieceLink(body, piece), "the piece would not link onto the body");

        check.Expect(CX.Alloy.Seam.ObjectSlots.PartByName(body, "gmid") == pieceFirst + 1,
                     "a part only an appended piece carries resolves against the composition");
        check.Expect(CX.Alloy.Seam.ObjectSlots.PartByName(body, "mid") != pieceFirst + 1,
                     "...and the base model's own name still wins");
        check.Expect(CX.Alloy.Seam.ObjectSlots.PartByName(body, "no_such_node") < 0,
                     "...while a name nothing carries is still -1");

        SceneDb.PieceDropAll(body);
        Drop(piece);
        Drop(body);
        SceneDb.Scenes.Free(scene);
        CompositionDepth(check);
        Reanchored(check);
        PassedOver(check);
        LetGoByBehaviour(check);
        SeenFromAfar(check);
        SaidAnew(check);
        InClothesOfTheirOwn(check);
    }

    /// <summary>The model an object shows from afar is posed by its own nodes. Oracle: <see cref="Chain"/>'s "mid" is at x = 2 after a second, and
    /// here it is the last node, beside another.</summary>
    private static void SeenFromAfar(Checker check)
    {
        ModelDef near = Chain(), far = Chain();
        (far.Name, far.Anims) = ("cx_selfcheck_far", []);
        (far.Nodes[1].Name, far.Nodes[2].Name, far.Nodes[2].Parent) = ("else", "mid", 0);   // a name counts under its own parent alone
        (far.Nodes[0].Children, far.Nodes[1].Children) = ([1, 2], []);
        DbId scene = SceneDb.Scenes.Alloc();
        DbId obj = Subject(near, scene, out int first);
        for (int p = first; p < first + 3; p++) SceneDb.PartModel[p] = far;
        (SceneDb.ObjSeamLodModel1[obj.Index], SceneDb.ObjLodShown[obj.Index]) = (far, 1);
        ScanTree(obj.Index);
        PlayAnimation(obj, "wave", 1f, RunFlags.NoFadeIn, 0f);
        _rTime[Slot(obj.Index, 0)] = 1f;
        Pose(obj, 1f);
        check.Expect(SceneDb.PartPos[first + 2] == new Vector3(2f, 0f, 0f) && SceneDb.PartPos[first + 1].X == 0f,
                     $"what is seen from afar moves by its own nodes' names ({SceneDb.PartPos[first + 1]}, {SceneDb.PartPos[first + 2]})");
        (SceneDb.ObjSeamLodModel1[obj.Index], SceneDb.ObjLodShown[obj.Index]) = (null, 0);
        Drop(obj);
        SceneDb.Scenes.Free(scene);
    }

    /// <summary>Five people on one body, each in sixteen pieces that nobody else wears: how a piece fits is said once, however long they play, and
    /// each piece goes on moving, as does whoever comes after them. Oracle: the places written into the animation here.</summary>
    private static void InClothesOfTheirOwn(Checker check)
    {
        const int People = 5, Pieces = 16;
        ModelDef body = Chain();
        // a node for each piece under "leaf", with the name of the piece's own root
        var nodes = new List<AnimNode>(body.Anims[0].Nodes);
        for (int k = 0; k < Pieces; k++)
        {
            nodes.Add(new AnimNode { Name = $"piece{k}", Parent = 2,
                Controllers = [new ControllerTrack { Type = Ctl.Position, Columns = 3, Times = new[] { 0f, 1f }, Values = new[] { 0f, 0f, 0f, 0f, k + 1f, 0f } }] });
        }
        body.Anims[0].Nodes = [.. nodes];
        DbId scene = SceneDb.Scenes.Alloc();
        var all = new List<(DbId Body, DbId[] Worn, int[] At)>();
        for (int who = 0; who <= People; who++)
        {
            DbId one = Subject(body, scene, out int first);
            var worn = new DbId[Pieces];
            var at = new int[Pieces];
            for (int k = 0; k < Pieces; k++)
            {
                ModelDef piece = Chain();
                (piece.Name, piece.Anims, piece.Nodes[0].Name) = ($"cx_selfcheck_piece{who}_{k}", [], $"piece{k}");
                worn[k] = Subject(piece, scene, out at[k]);
                SceneDb.ObjAttachTo[worn[k].Index] = one;
                SceneDb.SetAttachPart(worn[k].Index, first + 2);
                SceneDb.ObjSeamFlags[worn[k].Index] |= (uint)SeamFlag.Composed;
                check.Expect(SceneDb.PieceLink(one, worn[k]), "a piece would not link onto its body");
            }
            PlayAnimation(one, "wave", 1f, RunFlags.NoFadeIn | RunFlags.Loop, 0f);
            all.Add((one, worn, at));
        }

        int Still(int who, float t)
        {
            (DbId one, _, int[] at) = all[who];
            _rTime[Slot(one.Index, 0)] = t;
            Pose(one, 1f);
            int still = 0;
            for (int k = 0; k < Pieces; k++) if (SceneDb.PartPos[at[k]] != new Vector3(0f, (k + 1f) * t, 0f)) still++;
            return still;
        }

        int before = PosesHeld.Fits, wrong = 0;
        for (int frame = 0; frame < 40; frame++)
            for (int who = 0; who < People; who++) wrong += Still(who, frame % 2 == 0 ? 0.5f : 1f);
        check.Expect(_posing->Request.Pass == _frame, "the store hears which walk over the objects it is, by which it knows what is old");
        check.Expect(wrong == 0, $"every piece of every outfit moves with the body ({wrong} did not)");
        check.Expect(PosesHeld.Fits - before == People * Pieces + 1, $"how each fits is held once ({PosesHeld.Fits - before} for {People * Pieces} pieces and the body)");
        void Leaves(int who)
        {
            SceneDb.PieceDropAll(all[who].Body);
            foreach (DbId piece in all[who].Worn)
            {
                (SceneDb.ObjAttachTo[piece.Index], SceneDb.ObjSeamFlags[piece.Index]) = (default, 0u);
                SceneDb.SetAttachPart(piece.Index, -1);
                Drop(piece);
            }
            Drop(all[who].Body);
        }
        for (int who = 0; who < People; who++) Leaves(who);
        check.Expect(Still(People, 0.5f) == 0 && _posing->Crammed == 0, "and whoever comes when they have left moves too");

        var heard = new List<string>();
        (ExtenderLog? was, bool said) = (_log, _crammed.Said);
        (_log, _crammed.Said) = (new ExtenderLog { Tap = heard.Add }, false);
        for (int k = 0; k < 2; k++)
        {
            RestateAnim(body.Anims[0]);
            _posing->Crammed = 1;
            check.Expect(Still(People, 0.5f) == 0, "it moves although the store was full");
        }
        (_log, _crammed.Said) = (was, said);
        check.Expect(heard.FindAll(static l => l.Contains("than there is room for")).Count == 1, $"that the store is full is said once ({string.Join(" / ", heard)})");
        Leaves(People);
        RestateAnim(body.Anims[0]);
        SceneDb.Scenes.Free(scene);
    }

    /// <summary>An animation that Rust let go is stated again when it plays on.</summary>
    private static void SaidAnew(Checker check)
    {
        ModelDef m = Chain();
        DbId scene = SceneDb.Scenes.Alloc();
        DbId obj = Subject(m, scene, out int first);
        PlayAnimation(obj, "wave", 1f, RunFlags.NoFadeIn, 0f);
        int s = Slot(obj.Index, 0);
        _rTime[s] = 0.5f;
        Pose(obj, 1f);
        float before = SceneDb.PartPos[first + 1].X;
        PoseHeld held = PosesHeld;
        RestateAnim(m.Anims[0]);
        check.Expect(PosesHeld.Anims == held.Anims - 1 && PosesHeld.Fits == held.Fits - 1, "an animation that goes takes how it fits with it");
        _rTime[s] = 1f;
        Pose(obj, 1f);
        check.Expect(before < 2f && SceneDb.PartPos[first + 1].X == 2f && PosesHeld.Anims == held.Anims && PosesHeld.Fits == held.Fits,
                     $"and comes back when it plays on ({before} then {SceneDb.PartPos[first + 1].X})");
        RestateAnim(m.Anims[0]);
        Drop(obj);
        SceneDb.Scenes.Free(scene);
    }

    // Given an effect attached to a node that lives on a creature's appended piece
    // When the creature's tree changes (an Append or Amputate)
    // Then the effect is re-anchored to that node on the piece and keeps following it
    /// <summary>A tree change re-resolves a rider by name across the whole composition, as its first attach
    /// did. Oracle: the fixture's seated part index, and the piece leaf's place worked out by hand.</summary>
    private static void Reanchored(Checker check)
    {
        DbId scene = SceneDb.Scenes.Alloc();
        DbId body = Subject(Chain(), scene, out int first);
        DbId piece = Subject(Graft(), scene, out int pieceFirst);
        DbId fx = Subject(Chain(), scene, out _);
        DbId loose = Subject(Chain(), scene, out _);
        check.Expect(SceneDb.PieceLink(body, piece), "the piece would not link onto the body");
        SceneDb.ObjAttachTo[loose.Index] = body;
        SceneDb.SetAttachPart(loose.Index, -1);
        SceneDb.ObjAttachTo[piece.Index] = body;
        SceneDb.SetAttachPart(piece.Index, first + 2);
        SceneDb.ObjSeamFlags[piece.Index] |= (uint)SeamFlag.Composed;
        SceneDb.ObjAttachTo[fx.Index] = body;
        SceneDb.SetAttachPart(fx.Index, pieceFirst + 2);

        TreeChanged(body);
        check.Expect(SceneDb.ObjAttachPart[fx.Index] == pieceFirst + 2,
                     "a rider on an appended piece's node keeps that node when the creature's tree changes");
        check.Expect(SceneDb.ObjAttachPart[piece.Index] == first + 2,
                     "...and the piece keeps the anchor it was appended at");
        check.Expect(SceneDb.ObjAttachPart[loose.Index] == -1,
                     "...and a rider attached with no part and no node name stays off every part");
        SceneDb.ObjAttachPart[fx.Index] = first + 1;
        TreeChanged(body);
        check.Expect(SceneDb.ObjAttachPart[fx.Index] == pieceFirst + 2,
                     "...and a rider whose index went stale is moved back onto the piece's node by its name");

        SceneDb.ObjPos[body.Index] = new Vector3(5f, -3f, 1f);
        Moved(body.Index);
        ComposeObject(body);
        Moved(piece.Index); ComposeObject(piece);
        Moved(fx.Index); ComposeObject(fx);
        // The body's leaf is (0,0,2) in object space and the graft's nodes sit on their parent: (5,-3,3).
        check.Expect(NearV(Translation(SceneDb.ObjWorld[fx.Index]), new Vector3(5f, -3f, 3f)),
                     "...and follows the piece's node as the creature moves");

        SceneDb.ObjAttachTo[fx.Index] = default;
        SceneDb.SetAttachPart(fx.Index, -1);
        SceneDb.ObjAttachTo[loose.Index] = default;
        SceneDb.ObjSeamFlags[piece.Index] &= ~(uint)SeamFlag.Composed;
        SceneDb.ObjAttachTo[piece.Index] = default;
        SceneDb.SetAttachPart(piece.Index, -1);
        SceneDb.PieceDropAll(body);
        Drop(loose);
        Drop(fx);
        Drop(piece);
        Drop(body);
        SceneDb.Scenes.Free(scene);
        // The tree change and the composes leave marks and a cursor the next check's compose would read.
        SceneDb.Objects.TakeDirty();
        SceneDb.Parts.TakeDirty();
        _dirtyUpTo = 0;
    }

    /// <summary>Who rides a creature is not put on a node of its own when the creature's tree changes, nor on one of what hangs on it, though these
    /// are the newest pieces of that name. Oracle: the parts as they were laid out, each of the three pieces having all the names.</summary>
    private static void PassedOver(Checker check)
    {
        DbId scene = SceneDb.Scenes.Alloc();
        DbId body = Subject(Chain(), scene, out int first);
        Span<int> at = stackalloc int[3];
        Span<DbId> worn = stackalloc DbId[3];
        for (int k = 0; k < 3; k++)
        {
            worn[k] = Subject(Graft(), scene, out at[k]);
            check.Expect(SceneDb.PieceLink(body, worn[k]), "a piece would not link onto the body");
            SceneDb.ObjAttachTo[worn[k].Index] = body;
            SceneDb.ObjSeamFlags[worn[k].Index] |= (uint)SeamFlag.Composed;
            SceneDb.SetAttachPart(worn[k].Index, k == 0 ? first + 1 : k == 1 ? at[0] + 1 : at[1] + 2);
        }
        TreeChanged(body);
        check.Expect(SceneDb.ObjAttachPart[worn[1].Index] == at[0] + 1,
                     $"a piece is on part {SceneDb.ObjAttachPart[worn[1].Index]} after its creature's tree changed, and not on the older piece's {at[0] + 1}");
        check.Expect(SceneDb.ObjAttachPart[worn[2].Index] == at[1] + 2, "...and one that hangs on that piece is still on it");
        fixed (byte* gmid = "gmid\0"u8)
            check.Expect(CX.Alloy.Seam.ObjectSlots.PartByName(body, gmid, worn[1]) == at[0] + 1 && CX.Alloy.Seam.ObjectSlots.PartByName(body, gmid) == at[2] + 1,
                         "...and the engine's bytes find the same, and for nobody in particular the newest");
        AllocMark before = AllocMark.Start();
        Reanchor(body);
        check.Expect(before.Delta() == 0, "...and the search makes no garbage");

        check.Expect(SceneDb.PieceUnlink(body, worn[0]), "the oldest piece would not come off");
        TreeChanged(body);
        check.Expect(SceneDb.ObjAttachPart[worn[1].Index] == -1, "...and with the older piece gone it is on no part, and not on its own");

        SceneDb.PieceDropAll(body);
        for (int k = 2; k >= 0; k--)
        {
            SceneDb.ObjSeamFlags[worn[k].Index] &= ~(uint)SeamFlag.Composed;
            SceneDb.ObjAttachTo[worn[k].Index] = default;
            SceneDb.SetAttachPart(worn[k].Index, -1);
            Drop(worn[k]);
        }
        Drop(body);
        SceneDb.Scenes.Free(scene);
        SceneDb.Objects.TakeDirty();
        SceneDb.Parts.TakeDirty();
        _dirtyUpTo = 0;
    }

    /// <summary>A behaviour that has solved places its object, and nothing else does until it is taken away. Oracle: the leaf of
    /// <see cref="Chain"/>, two above its object.</summary>
    private static void LetGoByBehaviour(Checker check)
    {
        DbId scene = SceneDb.Scenes.Alloc();
        DbId body = Subject(Chain(), scene, out int first), rider = Subject(Chain(), scene, out _);
        int i = rider.Index;
        SceneDb.ObjPos[body.Index] = new Vector3(5f, -3f, 1f);
        SceneDb.ObjPos[i] = new Vector3(9f, 9f, 9f);
        SceneDb.ObjAttachTo[i] = body;
        SceneDb.SetAttachPart(i, first + 2);
        Moved(body.Index);
        _behavior[i] = 1;   // one that is only compared with what comes after it
        Mark(i, XformMark.Placing, true);
        Moved(i);
        ComposeObject(rider);
        check.Expect(BehaviourPlacing(i) && NearV(Translation(SceneDb.ObjWorld[i]), new Vector3(9f, 9f, 9f)), "whom a behaviour places stays where that put it");
        SetBehavior(rider, 0);
        ComposeObject(rider);
        check.Expect(!BehaviourPlacing(i) && NearV(Translation(SceneDb.ObjWorld[i]), new Vector3(5f, -3f, 3f)), "...and is on its part again once the behaviour is taken away");

        SceneDb.ObjAttachTo[i] = default;
        SceneDb.SetAttachPart(i, -1);
        Drop(rider);
        Drop(body);
        SceneDb.Scenes.Free(scene);
        SceneDb.Objects.TakeDirty();
        SceneDb.Parts.TakeDirty();
        _dirtyUpTo = 0;
    }

    /// <summary>The name search stops at the 8 levels of composition every piece walk covers, whatever the
    /// data does: a chain grafted deeper answers for the levels inside it and -1 for the ones past it. It is
    /// asked on every update, so following a corrupt chain down is the game thread.</summary>
    private static void CompositionDepth(Checker check)
    {
        DbId scene = SceneDb.Scenes.Alloc();
        DbId[] chain = new DbId[10];   // deeper than the 8 levels the search covers
        bool built = true;
        for (int i = 0; i < chain.Length; i++)
        {
            chain[i] = Subject(Graft($"deep{i}_g"), scene, out _);
            if (i > 0) built &= SceneDb.PieceLink(chain[i - 1], chain[i]);
        }
        check.Expect(built, "the deep composition would not link");
        check.Expect(CX.Alloy.Seam.ObjectSlots.PartByName(chain[0], "deep7_g") >= 0,
                     "the search stopped short of the 8 levels of composition it covers");
        check.Expect(CX.Alloy.Seam.ObjectSlots.PartByName(chain[0], "deep8_g") < 0,
                     "the search went past the 8 levels of composition it covers");

        for (int i = chain.Length - 1; i >= 0; i--)
        {
            SceneDb.PieceDropAll(chain[i]);
            SceneDb.PieceForget(chain[i].Index);
            Drop(chain[i]);
        }
        SceneDb.Scenes.Free(scene);
        // Ten records created and freed leave that many marks and a reader's cursor past them; the next
        // check's compose reads both, so this fixture closes on a frame boundary.
        SceneDb.Objects.TakeDirty();
        SceneDb.Parts.TakeDirty();
        _dirtyUpTo = 0;
    }

    /// <summary>An amputation takes the piece ROOTED at the name, not the first that merely holds a part of
    /// it. Two grafted pieces share every inner node name here, as a creature's body parts do -- matching on
    /// containment took whichever was appended last, so a re-equip removed the wrong piece and left the old
    /// one under the new one.</summary>
    private static void Amputation(Checker check)
    {
        DbId scene = SceneDb.Scenes.Alloc();
        DbId body = Subject(Chain(), scene, out _);
        DbId chest = Subject(Graft("chest_g"), scene, out _);
        DbId arm = Subject(Graft("arm_g"), scene, out _);
        // Appended head-first, as Gob::Append links them: arm, then chest.
        check.Expect(SceneDb.PieceLink(body, arm) && SceneDb.PieceLink(body, chest),
                     "both pieces would not link onto the body");

        DbId take = CX.Alloy.Seam.ObjectSlots.AmputateTarget(body, "arm_g", out bool byContainment);
        check.Expect(take.Value == arm.Value, "an amputation takes the piece ROOTED at the name");
        check.Expect(!byContainment, "...on its root, not by containment");

        // "gmid" is a node BOTH pieces carry, which is the ambiguous case the engine never reaches.
        take = CX.Alloy.Seam.ObjectSlots.AmputateTarget(body, "gmid", out byContainment);
        check.Expect(take.Value == chest.Value && byContainment,
                     "a name no piece is rooted at falls back to the first that holds it, and says so");
        check.Expect(CX.Alloy.Seam.ObjectSlots.AmputateTarget(body, "no_such_node", out _).IsNull,
                     "...and a name nothing carries takes nothing");

        SceneDb.PieceDropAll(body);
        Drop(arm);
        Drop(chest);
        Drop(body);
        SceneDb.Scenes.Free(scene);
    }

    /// <summary><see cref="Chain"/>'s shape under names nothing else uses, for the composition check.</summary>
    private static ModelDef Graft(string root = "groot")
    {
        var m = new ModelDef { Name = "cx_selfcheck_graft", AnimScale = 1f, BMin = new Vector3(-1f), BMax = new Vector3(1f) };
        m.Nodes = new[]
        {
            new NodeDef { Name = root, Index = 0, Parent = -1, Children = new[] { 1 }, Kind = NodeKind.Dummy },
            new NodeDef { Name = "gmid", Index = 1, Parent = 0, Children = new[] { 2 }, Kind = NodeKind.Dummy },
            new NodeDef { Name = "gleaf", Index = 2, Parent = 1, Children = Array.Empty<int>(), Kind = NodeKind.Dummy },
        };
        for (int i = 0; i < m.Nodes.Length; i++) m.NodeByName[m.Nodes[i].Name] = i;
        return m;
    }
}
