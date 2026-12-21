using System;
using System.Runtime.CompilerServices;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy.Seam;

/// <summary>Everything about the seam that can be proven in a stub host -- no engine, no GL, no game. Covers
/// the measured slot order on BOTH OS layouts, the shell's layout against the engine's offsets, the <c>DbId</c>
/// round trip through the header, pointer normalisation of a sub-object vptr, SafePointer back-reference
/// nulling, the poison path and two-frame quarantine, and a setter leaving shell word and column agreeing.</summary>
internal static unsafe partial class FacadeSelfCheck
{
    /// <summary>The SafePointerList head at the start of a shell, laid out by hand from the build file's offsets
    /// (array +0x8, count +0x10, capacity +0x14): the oracle for the <c>Gob</c> view's own rows.</summary>
    [StructLayout(LayoutKind.Explicit, Size = 0x18)]
    private struct SafeListHead
    {
        [FieldOffset(0x8)] public nint Array;   // not-an-offset: the build file's literal, kept apart from the rows under test
        [FieldOffset(0x10)] public int Count;   // not-an-offset: as above
        [FieldOffset(0x14)] public int Cap;   // not-an-offset: as above
    }

    /// <summary>A block that is not a facade: nothing but a word where a vptr would be.</summary>
    private struct ForeignBlock
    {
        public nint Vptr;
        private long _rest0, _rest1, _rest2, _rest3, _rest4, _rest5, _rest6;
    }

    internal static bool Run(ExtenderLog log)
    {
        var check = new Checker(log);
        Vtables(check);
        Layout(check);
        Shells(check, log);
        Lod(check);
        return check.Ok;
    }

    /// <summary>The <c>.lod</c> read and the part range it builds: <c>NewCAurObject</c>'s sscanf fields, its
    /// defaults where the file stops, and the level tags <see cref="SceneDb.LodHidden"/> reads.</summary>
    private static void Lod(Checker check)
    {
        ObjectFns.ParseLod("plc_tree\n20.5 plc_tree_l1\n40 plc_tree_l2\n", out string m0, out float d1, out string m1, out float d2, out string m2);
        check.Expect(m0 == "plc_tree" && d1 == 20.5f && m1 == "plc_tree_l1" && d2 == 40f && m2 == "plc_tree_l2",
            ".lod: level-0 model, near, level-1 model, far, level-2 model");
        ObjectFns.ParseLod("plc_tree 20 plc_tree_l1", out m0, out d1, out m1, out d2, out m2);
        check.Expect(m1 == "plc_tree_l1" && d1 == 20f && d2 == 99999f && m2 == "",
            ".lod: a file that stops after level 1 keeps the engine's never-switch far distance and no level 2");
        ObjectFns.ParseLod("plc_tree x plc_tree_l1", out m0, out d1, out m1, out _, out _);
        check.Expect(m0 == "plc_tree" && d1 == 99999f && m1 == "",
            ".lod: an unparsable distance stops the scan there, as sscanf does");
        ObjectFns.ParseLod(null, out m0, out d1, out _, out _, out _);
        check.Expect(m0 == "" && d1 == 99999f, "no .lod: no names, never switch");

        check.Expect(ObjectFns.TryTwinBodyPart("pmh0_footl001", out string twin) && twin == "pmh0_footr001",
            "twin body part maps left foot to right foot");
        check.Expect(ObjectFns.TryTwinBodyPart("PFH0_BICEPL015", out twin) && twin == "PFH0_BICEPR015",
            "twin body part preserves case on uppercase resrefs");
        check.Expect(ObjectFns.TryTwinBodyPart("pme0_forearml003", out twin) && twin == "pme0_forearmr003",
            "twin body part maps forearm left to right");
        check.Expect(!ObjectFns.TryTwinBodyPart("pmh0_footr001", out _)
                     && !ObjectFns.TryTwinBodyPart("pmh0_chest001", out _)
                     && !ObjectFns.TryTwinBodyPart("pmh0_footlabc", out _)
                     && !ObjectFns.TryTwinBodyPart("plc_tree", out _),
            "twin body part rejects right parts, non-paired parts, non-digit suffixes, and placeables");

        static ModelDef Dummies(string name, int n)
        {
            var m = new ModelDef { Name = name };
            m.Nodes = new NodeDef[n];
            for (int k = 0; k < n; k++)
                m.Nodes[k] = new NodeDef { Name = name + k, Index = k, Parent = k - 1, Kind = NodeKind.Dummy,
                                           Children = k + 1 < n ? new[] { k + 1 } : System.Array.Empty<int>() };
            return m;
        }
        DbId obj = SceneDb.Objects.Alloc();
        if (obj.IsNull) { check.Expect(false, "no object slot for the LOD tree check"); return; }
        try
        {
            DbFeed.InitObject(obj.Index);
            bool built = PartTree.Build(obj, Dummies("cxtest_l0", 3),
                new PartTree.TreeOptions { Lod1 = Dummies("cxtest_l1", 2), Lod2 = Dummies("cxtest_l2", 1) });
            int first = SceneDb.ObjPartFirst[obj.Index], n = SceneDb.ObjPartCount[obj.Index];
            check.Expect(built && n == 6, $"the three trees share one range (got {n} parts)");
            if (n != 6) return;
            check.Expect(SceneDb.PartLodTree[first] == 1 && SceneDb.PartLodTree[first + 2] == 1
                         && SceneDb.PartLodTree[first + 3] == 2 && SceneDb.PartLodTree[first + 5] == 3,
                "each tree is tagged level + 1");
            check.Expect(SceneDb.PartParent[first + 3] == -1 && SceneDb.PartParent[first + 4] == first + 3,
                "an alternate is its own root, its parents inside its own tree");
            check.Expect(!SceneDb.LodHidden(1, 0) && SceneDb.LodHidden(2, 0) && SceneDb.LodHidden(1, 1)
                         && !SceneDb.LodHidden(2, 1) && !SceneDb.LodHidden(0, 2),
                "level 0 shows tree 1 only, level 1 tree 2 only, and an untagged part shows at every level");
            PartTree.Build(obj, Dummies("cxtest_plain", 2));
            check.Expect(SceneDb.PartLodTree[SceneDb.ObjPartFirst[obj.Index]] == 0,
                "an object with no alternates stays untagged");
        }
        finally
        {
            PartTree.Free(obj);
            SceneDb.Objects.Free(obj);
        }
    }

    /// <summary>A check's resource lookup: only <see cref="Present"/> is there, so every <see cref="Mint"/> is a record
    /// with no model. Disposing it puts the game's lookup and the unreadable-model count back.</summary>
    private readonly struct UnreadableModelScope : IDisposable
    {
        internal const string Present = "cx_present_unreadable";
        private readonly Func<string, bool> _lookup;
        private readonly long _unreadable;

        private UnreadableModelScope(Func<string, bool> lookup, long unreadable) { _lookup = lookup; _unreadable = unreadable; }

        internal static UnreadableModelScope Enter()
        {
            var scope = new UnreadableModelScope(ObjectFns.ResourcePresent, ObjectFns.UnreadableModels);
            ObjectFns.ResourcePresent = n => n == Present;
            return scope;
        }

        /// <summary>A fresh record for a model that cannot be read; its shell is <see cref="Facade.ObjectShell"/>'s.</summary>
        internal static DbId Mint() => Facade.Object(ObjectFns.CreateForCheck(Present), SeamSlot.Unnamed);

        public void Dispose()
        {
            ObjectFns.ResourcePresent = _lookup;
            ObjectFns.UnreadableModels = _unreadable;
        }
    }

    /// <summary>What <c>NewCAurObject</c> answers when the model does not load, which is two different answers.
    /// A model the resource lookup does not know is a NULL, as the engine's own factory answers it. A model
    /// whose resource IS there and CX could not read mints a record with NO model instead: <c>CGuiObject::SetModel</c>
    /// @0x586520 falls back to <c>GUI_empty</c> and dereferences it at +0x45 unchecked, so a NULL there faults.</summary>
    private static void Factory(Checker check)
    {
        using var models = UnreadableModelScope.Enter();
        long unreadable = ObjectFns.UnreadableModels, missing = ObjectFns.MissingModels;
        try
        {
            check.Expect(ObjectFns.CreateForCheck("cx_absent_model") == 0,
                "a model the resource lookup does not know must still be a NULL, the way the engine answers it");

            long objects = SceneDb.Objects.Live;
            nint shell = ObjectFns.CreateForCheck(UnreadableModelScope.Present);
            check.Expect(shell != 0,
                "a model whose resource is present and unreadable must mint an object, not the NULL the engine's "
                + "GUI path dereferences");
            if (shell == 0) return;
            DbId id = Facade.Object(shell, SeamSlot.Unnamed);
            check.Expect(!id.IsNull, "the minted record did not come back from its shell");
            check.Expect(SceneDb.ObjModel[id.Index] == null && SceneDb.ObjPartCount[id.Index] == 0,
                "an object minted for an unreadable model must hold no model and no parts");
            check.Expect(ObjectFns.UnreadableModels == unreadable + 1 && ObjectFns.Stats().Contains("unreadable-model="),
                "the unreadable-model refusal must be counted on the period line");
            DbId child = UnreadableModelScope.Mint();
            check.Expect(!child.IsNull, "the owned child was not minted");
            check.Expect(SceneDb.PieceLink(id, child), "the owned child would not link onto the record");
            ObjectSlots.DestroyRecord(id);
            check.Expect(SceneDb.Objects.Live == objects && !SceneDb.Objects.Valid(child),
                "the minted record and the child it owns were not both released");
        }
        // The counters go back (the scope restores the unreadable one): a session's line must start at zero, or
        // this check is the first thing the next crash report sees on it.
        finally
        {
            ObjectFns.MissingModels = missing;
        }
    }

    /// <summary>A panel page with more riders than the shell's attach list keeps (17, <c>Gob::AddAttachment</c>
    /// @0x5424a0): every one of them follows the page into its scene and out again -- the character sheet's
    /// missing ability labels and the tabs that leaked into each other.</summary>
    private static void Riders(Checker check)
    {
        using var models = UnreadableModelScope.Enter();
        const int N = 40;
        var kids = new DbId[N];
        DbId page = default, sc = default;
        try
        {
            page = UnreadableModelScope.Mint();
            nint ps = Facade.ObjectShell(page);
            for (int i = 0; i < N; i++)
            {
                kids[i] = UnreadableModelScope.Mint();
                SceneDb.SetAttachTo(kids[i].Index, page);
            }
            SceneDb.SetAttachTo(kids[3].Index, default);
            sc = DbScene.Create("sceneGUI_cx_riders");
            ObjectSlots.JoinScene(page, ps, sc, 0);
            int inScene = 0;
            for (int i = 0; i < N; i++) if (SceneDb.ObjScene[kids[i].Index].Value == sc.Value) inScene++;
            check.Expect(inScene == N - 1, $"every rider of a page joins its scene, past the attach list's 17 ({inScene} of {N - 1})");
            check.Expect(SceneDb.ObjScene[kids[3].Index].IsNull, "a detached rider does not follow its old parent");
            ObjectSlots.JoinScene(page, ps, default, 0);
            int left = 0;
            for (int i = 0; i < N; i++) if (SceneDb.ObjScene[kids[i].Index].IsNull) left++;
            check.Expect(left == N, $"every rider leaves with its page ({left} of {N})");
            // A button list chains each row to the row before it: a chain far deeper than any recursion cap.
            for (int i = 1; i < N; i++) SceneDb.SetAttachTo(kids[i].Index, kids[i - 1]);
            SceneDb.SetAttachTo(kids[0].Index, page);
            ObjectSlots.JoinScene(page, ps, sc, 0);
            int chained = 0;
            for (int i = 0; i < N; i++) if (SceneDb.ObjScene[kids[i].Index].Value == sc.Value) chained++;
            check.Expect(chained == N, $"a chain of riders {N} deep follows its page whole ({chained} of {N})");
            ObjectSlots.JoinScene(page, ps, default, 0);
        }
        finally
        {
            for (int i = 0; i < N; i++) if (!kids[i].IsNull) ObjectSlots.DestroyRecord(kids[i]);
            if (!page.IsNull) ObjectSlots.DestroyRecord(page);
            if (!sc.IsNull) DbScene.Destroy(sc);
        }
    }

    /// <summary>What an <c>UpdateScenes</c> listener on a page records: the rider it watches, the rider's scene when
    /// the listener ran, and how many times it ran. With <see cref="Kill"/> set, the listener destroys that record.</summary>
    private struct SceneEventProbe { public int Rider; public uint Seen; public int Calls; public DbId Kill; }

    [UnmanagedCallersOnly]
    private static void RecordRiderScene(nint self, nint name, nint data)
    {
        var probe = (SceneEventProbe*)data;
        if (probe == null) return;
        probe->Seen = SceneDb.ObjScene[probe->Rider].Value;
        probe->Calls++;
        if (!probe->Kill.IsNull) ObjectSlots.DestroyRecord(probe->Kill);
    }

    /// <summary>A page leaving its scene fires <c>UpdateScenes</c>, which the game's own listeners hear before the seam
    /// carries the riders; a camera's riders are carried too, and a page its listener destroyed carries nothing.
    /// Oracle: <c>Gob::SetScene</c> @0x43e020 writes the page's scene, then fires the event its listeners carry.</summary>
    private static void SceneEventOrder(Checker check)
    {
        using var models = UnreadableModelScope.Enter();
        DbId page = default, rider = default, panel = default, view = default, cam = default;
        nint ps = 0, cb = 0, camShell = 0;
        try
        {
            page = UnreadableModelScope.Mint();
            rider = UnreadableModelScope.Mint();
            ps = Facade.ObjectShell(page);
            nint rs = Facade.ObjectShell(rider);
            SceneDb.SetAttachTo(rider.Index, page);
            panel = DbScene.Create("sceneGUI_cx_evorder_panel");
            view = DbScene.Create("sceneGUI_cx_evorder_view");
            ObjectSlots.JoinScene(page, ps, panel, 0);
            ObjectSlots.JoinScene(rider, rs, view, 0);
            fixed (byte* n = "UpdateScenes\0"u8)
            {
                var probe = new SceneEventProbe { Rider = rider.Index };
                cb = CallbackList.Add(ps, (nint)(delegate* unmanaged<nint, nint, nint, void>)&RecordRiderScene, (nint)n, 0);
                DbScene.Leave(panel, page);
                Facade.SetSceneWord(ps, 0);
                ObjectSlots.FireEvent(ps, (nint)n, (nint)(&probe));
                check.Expect(probe.Calls == 1, $"the page's UpdateScenes listener runs once ({probe.Calls})");
                check.Expect(probe.Seen == view.Value,
                    "the game's UpdateScenes listener sees the rider still in its own scene: a cross-scene attach keeps that scene there");
                check.Expect(SceneDb.ObjScene[rider.Index].IsNull, "the seam still carries a plain rider out with its page");

                // A listener that destroys its page: the seam carries nothing for the dead record afterwards.
                ObjectSlots.JoinScene(page, ps, panel, 0);
                ObjectSlots.JoinScene(rider, rs, view, 0);
                DbScene.Leave(panel, page);
                Facade.SetSceneWord(ps, 0);
                var killer = new SceneEventProbe { Rider = rider.Index, Kill = page };
                ObjectSlots.FireEvent(ps, (nint)n, (nint)(&killer));
                check.Expect(killer.Calls == 1 && !SceneDb.Objects.Valid(page), "the listener destroyed its page");
                check.Expect(SceneDb.ObjScene[rider.Index].Value == view.Value,
                    "nothing is carried for a page its own listener destroyed");
                page = default;
                cb = 0;

                // A camera's CAurObject is its +8 sub-object, and the seam carries a camera's riders all the same.
                DbId camObj = FacadeParts.NewCameraObject("cx_evorder_cam");
                cam = DbCamera.Create(camObj);
                camShell = cam.IsNull ? 0 : Facade.Mint(FacadeKind.Camera, cam);
                if (camShell == 0) { check.Expect(false, "no camera for the camera rider check"); return; }
                SceneDb.CamFacade[cam.Index] = camShell;
                nint gob = new CX.Engine.Camera(camShell).GobSub;
                SceneDb.ObjFacade[camObj.Index] = gob;
                SceneDb.SetAttachTo(rider.Index, camObj);
                ObjectSlots.JoinScene(camObj, gob, panel, 0);
                check.Expect(SceneDb.ObjScene[rider.Index].Value == panel.Value, "a camera's rider joins the camera's scene");
                DbScene.Leave(panel, camObj);
                Facade.SetSceneWord(gob, 0);
                ObjectSlots.FireEvent(gob, (nint)n, 0);
                check.Expect(SceneDb.ObjScene[rider.Index].IsNull, "UpdateScenes on a camera carries its rider out with it");
            }
        }
        finally
        {
            if (cb != 0) CallbackList.Remove(ps, cb);
            if (!rider.IsNull) ObjectSlots.DestroyRecord(rider);
            if (!page.IsNull) ObjectSlots.DestroyRecord(page);
            if (camShell != 0) Facade.Retire(camShell);
            if (!cam.IsNull) DbCamera.Destroy(cam);
            if (!panel.IsNull) DbScene.Destroy(panel);
            if (!view.IsNull) DbScene.Destroy(view);
        }
    }

    /// <summary>A rider attached between two game listeners is carried between them, newest first; detached or
    /// destroyed, it leaves nothing on its parent's list. Oracle: <c>CAurBehaviorAttach</c> @0x4a2d50 registers
    /// <c>UpdateScenesAttach</c> @0x49fc70 on the parent at attach, and <c>Gob::DoEvent</c> walks newest first.</summary>
    private static void SceneEventInterleave(Checker check)
    {
        using var models = UnreadableModelScope.Enter();
        DbId page = default, rider = default, grand = default, panel = default;
        nint ps = 0, older = 0, newer = 0;
        try
        {
            page = UnreadableModelScope.Mint();
            rider = UnreadableModelScope.Mint();
            ps = Facade.ObjectShell(page);
            nint rs = Facade.ObjectShell(rider);
            panel = DbScene.Create("sceneGUI_cx_evmix_panel");
            ObjectSlots.JoinScene(page, ps, panel, 0);
            var before = new SceneEventProbe { Rider = rider.Index };
            var after = new SceneEventProbe { Rider = rider.Index };
            var fn = (nint)(delegate* unmanaged<nint, nint, nint, void>)&RecordRiderScene;
            fixed (byte* n = "UpdateScenes\0"u8)
            {
                older = CallbackList.Add(ps, fn, (nint)n, (nint)(&before));
                int listed = new Gob(ps).CallbackArray.Count;
                ObjectSlots.AttachAt(rider, rs, page, -1, 0);
                check.Expect(new Gob(ps).CallbackArray.Count == listed + 1, "a seam attach registers its rider's listener on the parent");
                newer = CallbackList.Add(ps, fn, (nint)n, (nint)(&after));
                check.Expect(SceneDb.ObjScene[rider.Index].Value == panel.Value, "the rider inherits its page's scene");
                DbScene.Leave(panel, page);
                Facade.SetSceneWord(ps, 0);
                ObjectSlots.FireEvent(ps, (nint)n, 0);
                check.Expect(after.Calls == 1 && after.Seen == panel.Value,
                    "the listener registered after the attach fires before the rider is carried");
                check.Expect(before.Calls == 1 && before.Seen == 0,
                    "the listener registered before the attach fires after the rider is carried");

                ObjectSlots.Detach(rider);
                check.Expect(new Gob(ps).CallbackArray.Count == listed + 1, "a detach takes its rider's listener off the parent");
                ObjectSlots.AttachAt(rider, rs, page, -1, 0);

                ObjectSlots.JoinScene(page, ps, panel, 0);
                ObjectSlots.JoinScene(rider, rs, default, 0);
                fixed (byte* other = "Animate\0"u8) ObjectSlots.FireEvent(ps, (nint)other, 0);
                check.Expect(SceneDb.ObjScene[rider.Index].IsNull, "an event other than UpdateScenes carries no rider");

                grand = UnreadableModelScope.Mint();
                ObjectSlots.AttachAt(grand, Facade.ObjectShell(grand), rider, -1, 0);
                ObjectSlots.JoinScene(rider, rs, panel, 0);
                before = new SceneEventProbe { Rider = grand.Index };
                DbScene.Leave(panel, page);
                Facade.SetSceneWord(ps, 0);
                ObjectSlots.FireEvent(ps, (nint)n, 0);
                check.Expect(before.Seen == 0, "a rider's own rider is carried in that rider's turn, depth first");

                ObjectSlots.JoinScene(page, ps, panel, 0);
                ObjectSlots.JoinScene(rider, rs, panel, 0);
                SceneDb.SetAttachTo(rider.Index, default);
                before = new SceneEventProbe { Rider = rider.Index };
                DbScene.Leave(panel, page);
                Facade.SetSceneWord(ps, 0);
                ObjectSlots.FireEvent(ps, (nint)n, 0);
                check.Expect(before.Seen == panel.Value, "a listener left behind by a re-filed rider carries nothing");
                SceneDb.SetAttachTo(rider.Index, page);
                ObjectSlots.Detach(grand);

                void* beh = NativeMemory.AllocZeroed(0x100);   // not-an-offset: a stand-in behaviour block, Kind Unknown
                try
                {
                    ObjectSlots.JoinScene(page, ps, panel, 0);
                    new Gob(rs).Behavior = (nint)beh;
                    before = new SceneEventProbe { Rider = rider.Index };
                    after = new SceneEventProbe { Rider = rider.Index };
                    DbScene.Leave(panel, page);
                    Facade.SetSceneWord(ps, 0);
                    ObjectSlots.FireEvent(ps, (nint)n, 0);
                    check.Expect(before.Seen == panel.Value && after.Seen == panel.Value,
                        "a rider with a game behaviour is not carried by the seam's listener ahead of the game's");
                    check.Expect(SceneDb.ObjScene[rider.Index].IsNull, "...and is still carried out with its page afterwards");
                }
                finally { new Gob(rs).Behavior = 0; NativeMemory.Free(beh); }

                ObjectSlots.DestroyRecord(rider);
                rider = default;
                check.Expect(new Gob(ps).CallbackArray.Count == listed + 1, "a destroyed rider takes its listener off the parent");
            }
        }
        finally
        {
            if (older != 0) CallbackList.Remove(ps, older);
            if (newer != 0) CallbackList.Remove(ps, newer);
            if (!grand.IsNull) ObjectSlots.DestroyRecord(grand);
            if (!rider.IsNull) ObjectSlots.DestroyRecord(rider);
            if (!page.IsNull) ObjectSlots.DestroyRecord(page);
            if (!panel.IsNull) DbScene.Destroy(panel);
        }
    }

    /// <summary>A tree attached to a parent already in a scene joins it in the engine's order. Oracle: the literal
    /// order p, r, b, b1, a, a1 -- <c>Gob::AttachToObject</c> @0x43e0e0 ends in <c>Gob::SetScene</c> @0x43e020,
    /// which appends, then fires UpdateScenes newest first, each rider carrying its own riders in its turn.</summary>
    private static void InheritOrder(Checker check)
    {
        using var models = UnreadableModelScope.Enter();
        var ids = new DbId[6];
        DbId panel = default;
        try
        {
            for (int k = 0; k < ids.Length; k++) ids[k] = UnreadableModelScope.Mint();
            DbId p = ids[0], r = ids[1], a = ids[2], a1 = ids[3], b = ids[4], b1 = ids[5];
            panel = DbScene.Create("sceneGUI_cx_inherit");
            ObjectSlots.JoinScene(p, Facade.ObjectShell(p), panel, 0);
            ObjectSlots.AttachAt(a, Facade.ObjectShell(a), r, -1, 0);
            ObjectSlots.AttachAt(a1, Facade.ObjectShell(a1), a, -1, 0);
            ObjectSlots.AttachAt(b, Facade.ObjectShell(b), r, -1, 0);
            ObjectSlots.AttachAt(b1, Facade.ObjectShell(b1), b, -1, 0);
            ObjectSlots.AttachAt(r, Facade.ObjectShell(r), p, -1, 0);
            DbList m = DbScene.Members(panel);
            DbId[] want = [p, r, b, b1, a, a1];
            bool same = m.Count == want.Length;
            for (int k = 0; same && k < want.Length; k++) same = m[k] == want[k];
            check.Expect(same, "a tree attached to an in-scene parent joins newest rider first, each with its own riders");
        }
        finally
        {
            for (int k = ids.Length - 1; k >= 0; k--) if (!ids[k].IsNull) ObjectSlots.DestroyRecord(ids[k]);
            if (!panel.IsNull) DbScene.Destroy(panel);
        }
    }

    /// <summary>A text rider deleted while attached, and one of two riders detached, each take only their own
    /// listener off the parent. Oracle: the parent's callback count before the attaches, and the survivor's shell.</summary>
    private static void TextRiderDeath(Checker check)
    {
        using var models = UnreadableModelScope.Enter();
        DbId page = default, other = default, text = default;
        nint ts = 0;
        try
        {
            page = UnreadableModelScope.Mint();
            other = UnreadableModelScope.Mint();
            nint ps = Facade.ObjectShell(page), os = Facade.ObjectShell(other);
            int listed = new Gob(ps).CallbackArray.Count;
            text = TextObjects.Create(default, 1);
            ts = text.IsNull ? 0 : Facade.Mint(FacadeKind.String, text);
            ObjectSlots.Detach(text);
            TextSlots.AttachToObject(text, page, -1, 5);
            ObjectSlots.LinkText(text, page);
            check.Expect(new Gob(ps).CallbackArray.Count == listed, "a text attached with mode 5, which installs no behaviour, listens on nothing");
            ObjectSlots.Detach(text);
            TextSlots.AttachToObject(text, page, -1, 0);
            ObjectSlots.LinkText(text, page);
            ObjectSlots.AttachAt(other, os, page, -1, 0);
            check.Expect(new Gob(ps).CallbackArray.Count == listed + 2, "a text rider and an object rider each listen on the page");
            ObjectSlots.Detach(other);
            ExoArray list = new Gob(ps).CallbackArray;
            check.Expect(list.Count == listed + 1 && new CallBack(list[list.Count - 1]).SeamData == ts,
                "detaching one rider leaves the other rider's listener on the page");
            TextSlots.Destruct(text);
            Facade.Retire(ts);
            text = default;
            check.Expect(new Gob(ps).CallbackArray.Count == listed, "a text rider deleted while attached takes its listener off the page");
        }
        finally
        {
            if (!text.IsNull) { TextSlots.Destruct(text); if (ts != 0) Facade.Retire(ts); }
            if (!other.IsNull) ObjectSlots.DestroyRecord(other);
            if (!page.IsNull) ObjectSlots.DestroyRecord(page);
        }
    }

    /// <summary>An invisible creature: <c>CNWCAnimBase::SetAlpha</c>'s colour shift reaches every grafted body
    /// piece always, and the seam riders (head, weapon, effect) when propagated, unless a rider opted out or has
    /// no attach behaviour. Oracle: the literal alpha handed in, against the untouched 1.</summary>
    private static void Shifts(Checker check)
    {
        using var models = UnreadableModelScope.Enter();
        var o = new DbId[7];
        try
        {
            for (int i = 0; i < o.Length; i++) o[i] = UnreadableModelScope.Mint();
            DbId body = o[0], graft = o[1], head = o[2], fx = o[3], quiet = o[4], loose = o[5], late = o[6];
            foreach (DbId g in new[] { graft, late })
            {
                SceneDb.SetAttachTo(g.Index, body);
                ObjectSlots.Flag(g, SeamFlag.Composed, true);
            }
            SceneDb.SetAttachTo(late.Index, default);
            SceneDb.SetAttachTo(head.Index, body);
            SceneDb.SetAttachTo(fx.Index, head);
            SceneDb.SetAttachTo(quiet.Index, body);
            new Gob(Facade.ObjectShell(quiet)).PropagateHilite = 0;
            SceneDb.SetAttachTo(loose.Index, body);
            SceneDb.ObjAttachMode[loose.Index] = SceneDb.AttachNone;
            nint bs = Facade.ObjectShell(body);
            var white = new Vector3(1f, 1f, 1f);

            ObjectSlots.Shift(body, bs, bs, white, 0.5f, false, false, 0);
            check.Expect(SceneDb.ObjTint[body.Index].W == 0.5f && SceneDb.ObjTint[graft.Index].W == 0.5f,
                         "a creature's colour shift reaches its grafted body pieces, propagated or not");
            check.Expect(SceneDb.ObjTint[head.Index].W == 1f, "...and an unpropagated one stops at the creature's own gob");

            ObjectSlots.Shift(body, bs, bs, white, 0.5f, false, true, 0);
            check.Expect(SceneDb.ObjTint[head.Index].W == 0.5f && SceneDb.ObjTint[fx.Index].W == 0.5f,
                         "a propagated shift reaches the riders and the riders' riders");
            check.Expect(SceneDb.ObjTint[quiet.Index].W == 1f && SceneDb.ObjTint[loose.Index].W == 1f,
                         "...but not a rider that turned propagation off, nor one with no attach behaviour");

            SceneDb.SetAttachTo(late.Index, body);
            ObjectSlots.InheritShift(late, body);
            check.Expect(SceneDb.ObjTint[late.Index].W == 0.5f, "a piece appended to an invisible creature is invisible too");

            const string only = Renderer.HighlightOutlineOnly;
            var teal = new Vector3(0.3f, 1f, 1f);
            var tealTint = new Vector4(teal, 0.5f);
            SceneDb.SetAttachTo(late.Index, default);
            bool outer = Highlight.SwapRefreshing(true);
            try
            {
                ObjectSlots.Shift(body, bs, bs, teal, 0f, true, true, 0);
                ObjectSlots.Shift(body, bs, bs, teal, 0.5f, false, true, 0);
            }
            finally { Highlight.SwapRefreshing(outer); }
            SceneDb.SetAttachTo(late.Index, body);
            ObjectSlots.InheritShift(late, body);
            foreach (DbId g in new[] { body, graft, head, fx, late })
            {
                check.Expect(Highlight.DrawTint(g.Index, only) == new Vector4(white, 0.5f) && Highlight.DrawEmissive(g.Index, only) == Vector3.Zero,
                             "the outline-only mode draws a highlighted object in its own colours, and at its own alpha");
                check.Expect(Highlight.DrawTint(g.Index, "outline") == tealTint && Highlight.DrawEmissive(g.Index, "outline") == teal,
                             "...and every other mode with the highlight's tint and light");
            }
            ObjectSlots.Shift(body, bs, bs, teal, 0f, true, true, 0);
            ObjectSlots.Shift(body, bs, bs, teal, 0.5f, false, true, 0);
            check.Expect(Highlight.DrawTint(body.Index, only) == tealTint && Highlight.DrawEmissive(body.Index, only) == teal,
                         "a colour the game gives an object outside a highlight is drawn in every mode");
        }
        finally
        {
            for (int i = o.Length - 1; i >= 0; i--) if (!o[i].IsNull) ObjectSlots.DestroyRecord(o[i]);
        }
    }

    /// <summary>The run root a blended object id comes from: a fresh object is its own, a rider takes its creature's,
    /// a rider's rider follows it, and a detached piece is its own again. Oracle: the handles the check made.</summary>
    private static void RunRoots(Checker check)
    {
        using var models = UnreadableModelScope.Enter();
        var o = new DbId[4];
        try
        {
            for (int i = 0; i < o.Length; i++) o[i] = UnreadableModelScope.Mint();
            DbId body = o[0], head = o[1], fx = o[2], sword = o[3];
            check.Expect(SceneDb.ObjRunRoot[body.Index] == body, "a fresh object is its own run root");
            SceneDb.SetAttachTo(fx.Index, head);
            SceneDb.SetAttachTo(head.Index, body);
            SceneDb.SetAttachTo(sword.Index, body);
            check.Expect(SceneDb.ObjRunRoot[head.Index] == body && SceneDb.ObjRunRoot[sword.Index] == body,
                         "a creature's riders share its run root");
            check.Expect(SceneDb.ObjRunRoot[fx.Index] == body, "...and so does a rider's rider that rode first");
            SceneDb.SetAttachTo(head.Index, default);
            check.Expect(SceneDb.ObjRunRoot[head.Index] == head && SceneDb.ObjRunRoot[fx.Index] == head,
                         "a detached piece is its own run root again, with what rides it");
            check.Expect(SceneDb.ObjRunRoot[sword.Index] == body, "...and its sibling keeps the creature's");
        }
        finally
        {
            for (int i = o.Length - 1; i >= 0; i--) if (!o[i].IsNull) ObjectSlots.DestroyRecord(o[i]);
        }
    }

    private static void Vtables(Checker check)
    {
        // The counts in CX-183 section 1, which the generator must reproduce.
        (SeamTable t, int lin, int win)[] expect =
        {
            (SeamTable.Gob, 94, 93),
            (SeamTable.Scene, 88, 87),
            (SeamTable.Camera, 41, 33),
            (SeamTable.StringGob, 143, 97),
            (SeamTable.CAurString, 52, 51),
            (SeamTable.CameraGob, 94, 93),
        };
        foreach ((SeamTable t, int lin, int win) e in expect)
        {
            check.Expect(SeamVtables.Linux(e.t).Length == e.lin,
                $"{e.t}'s Linux table is {SeamVtables.Linux(e.t).Length} slots, not the measured {e.lin}");
            check.Expect(SeamVtables.Windows(e.t).Length == e.win,
                $"{e.t}'s Windows table is {SeamVtables.Windows(e.t).Length} slots, not the measured {e.win}");
        }

        // The tables must still be the ones the generator produced from the TSV. A hand edit, or a TSV the
        // generator was never re-run against, is a silently wrong slot -- the kind that dispatches
        // Camera::HitCheck where the game expects Camera::HitCheck(int, int, ...).
        check.Expect(SeamVtables.Hash() == SeamVtables.Digest,
            $"SeamVtables.g.cs no longer matches its generator's digest (re-run tools/seam/gen-vtables.py); "
            + $"table hash {SeamVtables.Hash():x}, expected {SeamVtables.Digest:x}");

        // Rule 3's other half: the secondary vftables must CARRY the derived class's overrides on Windows,
        // not inherit the base's. Camera's Gob table and a plain Gob's were byte-identical once.
        ReadOnlySpan<short> wg = SeamVtables.Windows(SeamTable.Gob), wcg = SeamVtables.Windows(SeamTable.CameraGob);
        int differing = 0;
        for (int i = 0; i < wg.Length && i < wcg.Length; i++) if (wg[i] != wcg[i]) differing++;
        check.Expect(differing == 8,
            $"Camera's Windows Gob table differs from a plain Gob's in {differing} slots, not the measured 8");
        check.Expect(SeamVtables.Windows(SeamTable.CAurString)[0] != SeamVtables.Windows(SeamTable.Gob)[0],
            "a text shell's Windows CAurString table must carry StringGob's destructor, not Gob's");

        // Rule 1: the destructor pair collapses -- Linux 0 and 1 are both Windows 0, and nothing else shifts.
        ReadOnlySpan<short> gl = SeamVtables.Linux(SeamTable.Gob), gw = SeamVtables.Windows(SeamTable.Gob);
        check.Expect(gw[0] == gl[1], "Windows slot 0 of Gob is not Linux's DELETING destructor");

        // Rule 2: MSVC reverses adjacent overloads. Gob's two ReplaceTexture overloads are Linux 12/13 and
        // Windows 11/12 the other way round; GetMinimumBoundingBox's two are declared far apart and do NOT swap.
        check.Expect(gw[11] == gl[13] && gw[12] == gl[12],
            "the ReplaceTexture overload pair is not reversed in the Windows table");
        check.Expect(gw[63] == gl[64] && gw[88] == gl[89],
            "the two GetMinimumBoundingBox overloads moved; they are declared far apart and must not swap");

        // Rule 3: GCC duplicates a secondary-base override into the primary vtable, MSVC does not -- so
        // Camera's primary is 41 on Linux and 33 on Windows, and StringGob's is 143 against 97.
        check.Expect(SeamVtables.Linux(SeamTable.Camera).Length - SeamVtables.Windows(SeamTable.Camera).Length == 8,
            "Camera's primary table should lose exactly eight slots on Windows");
        check.Expect(SeamVtables.Linux(SeamTable.StringGob).Length - SeamVtables.Windows(SeamTable.StringGob).Length == 46,
            "StringGob's primary table should lose exactly 46 slots on Windows");

        // Aliasing: one implementation, one logical slot. A CAurString thunk and the StringGob primary slot
        // behind it share an id, so one registration fills both.
        int viaString = SeamVtables.Logical(SeamTable.CAurString, 4);
        int viaPrimary = SeamVtables.Logical(SeamTable.StringGob, 94);
        check.Expect(viaString == viaPrimary && viaString >= 0,
            "CAurString slot 4 and StringGob slot 94 are the same implementation and must share one logical id");
        // An override of a virtual BOTH bases declare stays in MSVC's primary too: nwmain.exe's StringGob vftable
        // (rva 0xd81440) holds StringGob::GetExternalData at Windows 30, the slot a GUI click reads a label through.
        check.Expect(SeamVtables.Windows(SeamTable.StringGob)[30] == SeamVtables.Windows(SeamTable.CAurString)[8],
            "Windows StringGob slot 30 must be StringGob::GetExternalData (measured), not Gob's -- a label click is lost");

        // Every slot of every table resolves to a logical id: a -1 would be a hole the builder fills with
        // poison and nobody asked for.
        foreach (SeamTable t in Enum.GetValues<SeamTable>())
        {
            bool holes = false;
            foreach (short s in SeamVtables.Linux(t)) holes |= s < 0;
            foreach (short s in SeamVtables.Windows(t)) holes |= s < 0;
            check.Expect(!holes, $"{t}'s slot order has an unfilled index");
        }

        // The offset-to-top words, which are what makes a sub-object pointer normalise without a thunk.
        check.Expect(SeamVtables.OffsetToTop(SeamTable.Gob) == 0, "a primary table's offset-to-top must be 0");
        check.Expect(SeamVtables.OffsetToTop(SeamTable.CameraGob) == -8,
            "Camera's Gob sub-object sits at +8, so its table's offset-to-top is -8");
        check.Expect(SeamVtables.OffsetToTop(SeamTable.CAurString) == -0x4c0,
            "a text shell's CAurString sub-object sits at +0x4c0, so its table's offset-to-top is -0x4c0");

        // The by-value flags: the 17 slots whose declaration differs per OS.
        check.Expect(SeamVtables.ByValue(SeamVtables.Logical(SeamTable.Gob, 25)), "Gob::GetPosition returns a Vector by value");
        check.Expect(!SeamVtables.ByValue(SeamVtables.Logical(SeamTable.Gob, 3)), "Gob::GetName does not return by value");
    }

    private static void Layout(Checker check)
    {
        // The sizes are the engine's own operator new arguments; the offsets are the words game code reads
        // without a vtable. A drift here is a facade the game writes past the end of.
        check.Expect(SeamLayout.GobSize == 0x4c0, "sizeof(Gob) is NewCAurObject's operator_new(0x4c0)");
        check.Expect(SeamLayout.SceneSize == 0x518, "sizeof(Scene) is NewCAurScene's operator_new(0x518)");
        check.Expect(SeamLayout.StringGobSize == 0x558, "sizeof(StringGob) is NewCAurString's operator_new(0x558)");
        check.Expect(EngineLayout.SeamStringGobStringSub == SeamLayout.GobSize,
            "the CAurString sub-object starts exactly at sizeof(Gob); RemoveAuroraString's -0x4c0 depends on it");
        check.Expect(SeamLayout.CameraSize >= 0xe68, "sizeof(Camera) is 0xe68 on Linux and 0xe70 on Windows");
        const int visualXformSize = 0x280;   // not-an-offset: sizeof(CAurObjectVisualTransformData), ten LerpFloats
        check.Expect(EngineLayout.GobScaleLerp + visualXformSize <= SeamLayout.GobSize,
            "the embedded CAurObjectVisualTransformData must fit inside the shell");
        check.Expect(EngineLayout.SeamGobAttachList + 16 <= SeamLayout.GobSize,
            "the attachment list the engine reallocs in place must fit inside the shell");
        // the words game code reads off a shell without a vtable: every one has to land inside it
        foreach (int off in new[]
        {
            EngineLayout.GobSafePointers, EngineLayout.SeamGobName, EngineLayout.GobScene,
            EngineLayout.GobPartTree, EngineLayout.GobPosition, EngineLayout.GobRot, EngineLayout.GobAttach,
            EngineLayout.GobExternalData, EngineLayout.GobCallbacks, EngineLayout.GobScaleBase,
            EngineLayout.SeamGobTriMeshArea,
        })
            check.Expect(off > 0 && off < SeamLayout.GobSize, $"the mirrored word at 0x{off:x} falls outside the shell");
        check.Expect(SeamLayout.SafeListAt(FacadeKind.Camera) == SeamLayout.CameraGobSub + SeamLayout.GobSafeList,
            "a camera's SafePointer list is its Gob sub-object's, i.e. +8 further on");
    }

    /// <summary>Minting, mirrored words, retire and quarantine, and the outline's claim list dropping a retired
    /// shell. Oracle: hand-built shells, literal values and the poison counter left unchanged.</summary>
    private static void Shells(Checker check, ExtenderLog log)
    {
        // Build the tables against a registry with nothing in it: every slot is then the poison entry, which is
        // what this check wants -- it proves the builder, the header and the quarantine, not the slot bodies.
        bool fresh = !Facade.Built;
        if (fresh && Facade.Build(new SeamRegistry(), log, census: false) < 0)
        {
            check.Expect(false, "the vtable block could not be built");
            return;
        }

        foreach (SeamTable t in Enum.GetValues<SeamTable>())
            check.Expect(Facade.Poison(t) != 0 && Facade.Poison(t) != Facade.Table(t),
                $"{t} has no poison twin, or it is the live table");

        Facade.InSelfCheck = true;
        Factory(check);
        Riders(check);
        SceneEventOrder(check);
        SceneEventInterleave(check);
        InheritOrder(check);
        TextRiderDeath(check);
        UnresolvedAttachApprovedExamples(check);
        Shifts(check);
        RunRoots(check);
        SelfCheckGuard.Run("Facade.UnseenChecks", log, () =>
        {
            UnseenSilhouetteApprovedExamples.SelfCheck(log);
            UnseenSelfCheck.Run(log);
            UnseenFadeApprovedExamples.SelfCheck(log);
            UnseenLimitApprovedExamples.SelfCheck(log);
            UnseenServerLookApprovedExamples.SelfCheck(log);
            UnseenLookSelfCheck.Run(log);
        });

        DbId id = SceneDb.Objects.Alloc();
        check.Expect(!id.IsNull, "the objects table would not hand out a record");
        if (id.IsNull) return;

        nint shell = Facade.Mint(FacadeKind.Object, id);
        check.Expect(shell != 0, "a Gob-shaped shell could not be minted");
        if (shell == 0) { SceneDb.Objects.Free(id); return; }

        // The DbId round trip, and that it survives through the vptr rather than through any engine field.
        check.Expect(Facade.Shell(shell) == shell, "a primary pointer must normalise to itself");
        check.Expect(Facade.Object(shell, SeamSlot.Unnamed).Value == id.Value, "the shell did not carry its DbId back");
        check.Expect(*(nint*)shell == Facade.Table(SeamTable.Gob), "the shell's vptr is not the Gob table");

        // A camera shell's two vptrs, and the +8 sub-object normalising without a thunk.
        DbId cam = SceneDb.Cameras.Alloc();
        nint camShell = cam.IsNull ? 0 : Facade.Mint(FacadeKind.Camera, cam);
        if (camShell != 0)
        {
            check.Expect(*(nint*)camShell == Facade.Table(SeamTable.Camera), "a camera's +0 vptr is not the Camera table");
            nint sub = new CX.Engine.Camera(camShell).GobSub;
            check.Expect(*(nint*)sub == Facade.Table(SeamTable.CameraGob), "a camera's +8 vptr is not its Gob table");
            check.Expect(Facade.Shell(sub) == camShell, "a camera's CAurObject sub-object did not normalise to the shell");
            // The sub-object's RECORD and its Gob words. The one handle in a camera shell's header is the
            // CAMERA row's, so without the hop through SceneDb.CamObj the Gob slots a camera reaches through
            // +8 resolve the camera's (index, generation) against the OBJECTS table -- reading, and WRITING,
            // whatever record happens to sit there (the chase camera's own eye, into a foreign object).
            DbId camObj = SceneDb.Objects.Alloc();
            SceneDb.CamObj[cam.Index] = camObj;
            check.Expect(Facade.GobBlock(sub) == sub, "a camera's Gob block is its +8 sub-object, not the shell base");
            check.Expect(!camObj.IsNull && Facade.Object(sub, SeamSlot.Unnamed).Value == camObj.Value,
                "a camera's CAurObject sub-object did not resolve to its own object record");
            SceneDb.CamObj[cam.Index] = default;
            if (!camObj.IsNull) SceneDb.Objects.Free(camObj);
            Facade.Retire(camShell);
            SceneDb.Cameras.Free(cam);
        }

        // A text shell's CAurString sub-object, which the game reaches by the literal +0x4c0.
        DbId text = SceneDb.Objects.Alloc();
        nint textShell = text.IsNull ? 0 : Facade.Mint(FacadeKind.String, text);
        if (textShell != 0)
        {
            nint sub = new StringGob(textShell).StringSub;
            check.Expect(*(nint*)sub == Facade.Table(SeamTable.CAurString), "a text shell's +0x4c0 vptr is not the CAurString table");
            check.Expect(Facade.Shell(sub) == textShell, "a text shell's CAurString sub-object did not normalise to the shell");
            check.Expect(Facade.StringRecord(sub, SeamSlot.Unnamed).Value == text.Value,
                "the CAurString sub-object did not resolve to the text record");
            Facade.Retire(textShell);
            SceneDb.Objects.Free(text);
        }

        // A newborn shell's SafePointer list must already be a VALID, EMPTY CExoArrayList -- {NULL, 0, 0}.
        // The engine's own `SafePointer<CAurObject>::operator=` @0x477d70 is what assigns a CHitInfo's
        // SafePointer at +0x48/+0x50 against it, and it reallocs the array in place from whatever is there:
        // a non-null pointer with a zero capacity, or garbage, is a free() of a pointer we never allocated.
        ref SafeListHead born = ref *(SafeListHead*)shell;
        check.Expect(born.Array == 0 && born.Count == 0 && born.Cap == 0,
            "a newborn shell's SafePointer list is not an empty {NULL, 0, 0} CExoArrayList");

        // The mirrored words: a setter must leave the shell and the column agreeing, because game code reads
        // one and the renderer reads the other.
        var pos = new Vector3(1.5f, -2.25f, 3f);
        var rot = new Quaternion(0.1f, 0.2f, 0.3f, 0.927f);
        Facade.SetXform(id, shell, pos, rot);
        check.Expect(Facade.ShellPos(shell) == pos && SceneDb.ObjPos[id.Index] == pos,
            "the position setter left the shell word and the column disagreeing");
        check.Expect(Facade.ShellRot(shell) == rot && SceneDb.ObjRot[id.Index] == rot,
            "the orientation setter left the shell word and the column disagreeing");
        check.Expect(SceneDb.Objects.DirtyAt(id.Index).HasFlag(Dirty.Xform), "a transform setter must mark Dirty.Xform");

        Facade.SetName(shell, "cx_selfcheck");
        check.Expect(Facade.NameOf(shell) == "cx_selfcheck", "the inline name array did not round trip");
        const int NameRoom = 0x40;   // not-an-offset: the length of the engine's inline name array, from the build file
        var longName = new string('n', NameRoom + 32);
        Facade.SetName(shell, longName);
        check.Expect(Facade.NameOf(shell).Length == NameRoom - 1,
            "a name longer than the engine's array must be truncated, not written past the field");

        // The SafePointer back-reference list, over a synthetic one the way the game builds it: a
        // SafePointer is {target, int index}, the list at +0x08 is {array, count, capacity}, and the retire
        // must zero every target and set every index to -1 (SafePointerList<T>::~SafePointerList @0x445470).
        const int n = 3;
        SafePointerRec* sps = (SafePointerRec*)NativeMemory.AllocZeroed((nuint)(n * sizeof(SafePointerRec)));
        var recs = new Span<SafePointerRec>(sps, n);
        nint* arr = (nint*)NativeMemory.AllocZeroed(n * (nuint)sizeof(nint));
        for (int k = 0; k < n; k++)
        {
            recs[k].Target = shell;
            recs[k].Index = k;
            fixed (SafePointerRec* one = &recs[k]) arr[k] = (nint)one;
        }
        ref SafeListHead head = ref *(SafeListHead*)shell;
        head.Array = (nint)arr;
        head.Count = n;
        head.Cap = n;

        CX.Alloy.Highlight.SetClaim(shell, true);
        long poisonBefore = Facade.PoisonCalls;
        check.Expect(CX.Alloy.Highlight.OwnedHighlightDb(id), "a claimed live shell must answer as owned");
        SeamShell.NoteScene(shell, world: true);   // a never-joined shell is held, and the quarantine checks below need the ring
        Facade.Retire(shell);
        check.Expect(!CX.Alloy.Highlight.Claimed(shell),
            "retiring a facade must drop it from the outline's claim list -- a stale entry is a poison call a "
          + "frame, and a recycled block would inherit the claim");
        CX.Alloy.Highlight.SetClaim(shell, true);
        check.Expect(!CX.Alloy.Highlight.OwnedHighlightDb(id) && Facade.PoisonCalls == poisonBefore,
            "the claim test must compare shells, never resolve a claimed pointer through the facade");
        CX.Alloy.Highlight.SetClaim(shell, false);
        bool nulled = true, unindexed = true;
        for (int k = 0; k < n; k++)
        {
            nulled &= recs[k].Target == 0;
            unindexed &= recs[k].Index == -1;
        }
        check.Expect(nulled, "retiring a facade left a SafePointer still pointing at it");
        check.Expect(unindexed, "retiring a facade left a SafePointer's index set");
        check.Expect(head.Array == 0 && head.Count == 0,
            "the back-reference list was not emptied at retire");
        NativeMemory.Free(sps);

        // The poison path: a retired shell answers no handle, counts the call and names the slot once. The
        // two USE AFTER FREE lines and the one alien line below are this check FIRING the refusal on purpose.
        long before = Facade.PoisonCalls;
        check.Expect(Facade.Object(shell, SeamVtables.Logical(SeamTable.Gob, 25)).IsNull,
            "a retired facade must not resolve to a record");
        check.Expect(Facade.PoisonCalls > before, "a call on a retired facade must be counted");
        check.Expect(*(nint*)shell == Facade.Poison(SeamTable.Gob),
            "retiring a facade must swap its vptr to the poison table -- the slots that answer from the "
            + "shell's own words never resolve a handle, so the table is the only thing that stops them");

        // The quarantine: the block is not handed out again until two published frames have passed.
        int quarantined = SeamShell.Quarantined;
        check.Expect(quarantined > 0, "a retired shell must sit in the quarantine ring");
        SeamShell.Frame();
        SeamShell.Frame();
        check.Expect(Facade.Object(shell, SeamSlot.Unnamed).IsNull,
            "the quarantine must keep answering a retired pointer, not let it resolve");

        // An alien pointer: something that was never a facade is a named refusal, not a crash.
        long aliens = Facade.AlienCalls;
        ForeignBlock* foreign = (ForeignBlock*)NativeMemory.AllocZeroed((nuint)sizeof(ForeignBlock));
        nint notOurs = (nint)foreign;
        check.Expect(Facade.Shell(notOurs) == 0, "a pointer with a foreign vptr must not normalise");
        // review #4: a vptr that merely LANDS inside the vtable block is not one of ours either. The range
        // test alone adjusted such a pointer by whatever the word ahead of it held and handed the result on
        // as a shell -- a wild read in the path whose whole job is to refuse it.
        Span<nint> table = new((void*)Facade.Table(SeamTable.Gob), 2);
        fixed (nint* inside = &table[1]) foreign->Vptr = (nint)inside;
        check.Expect(Facade.Shell(notOurs) == 0,
            "a vptr that points INTO a table rather than at its address point must not normalise");
        foreign->Vptr = 0;
        check.Expect(Facade.Object(notOurs, SeamSlot.Unnamed).IsNull, "a foreign pointer must not resolve to a record");
        check.Expect(Facade.AlienCalls > aliens, "a foreign pointer must be counted");
        NativeMemory.Free(foreign);

        GuiHold(check);
        PartHold(check);
        SceneHold(check);
        Claims(check);

        Facade.InSelfCheck = false;
        SceneDb.Objects.Free(id);
        SceneDb.Objects.TakeDirty();
        if (fresh) Facade.DropTables();
        SeamShell.DropAll();
    }

    /// <summary>A shell whose object was ever in a GUI scene, or never joined one, is never handed out again,
    /// even once the ring is full and past its quarantine. Oracle: hand-written
    /// expectations -- the held and unmarked counts, neither address coming back, the churn reusing world shells,
    /// the held-set warning's literal thresholds, and which joins cross the world/GUI boundary.</summary>
    private static void GuiHold(Checker check)
    {
        nint probe = SeamShell.Alloc(FacadeKind.Object, default);
        SeamShell.NoteScene(probe, world: true);
        SeamShell.NoteScene(probe, world: false);

        DbId world = SceneDb.Scenes.Alloc(), gui = SceneDb.Scenes.Alloc(), wobj = SceneDb.Objects.Alloc(), gobj = SceneDb.Objects.Alloc();
        if (world.IsNull || gui.IsNull || wobj.IsNull || gobj.IsNull)
        {
            check.Expect(false, "no records for the GUI hold check");
            return;
        }
        SceneDb.SceneIsWorld[world.Index] = true;
        SceneDb.SceneIsWorld[gui.Index] = false;
        DbFeed.InitObject(wobj.Index);
        DbFeed.InitObject(gobj.Index);
        nint wshell = Facade.Mint(FacadeKind.Object, wobj), gshell = Facade.Mint(FacadeKind.Object, gobj);
        check.Expect(!Facade.Crosses(wobj, gui), "an object with no scene history crosses nothing");
        DbScene.Join(world, wobj);
        DbScene.Join(gui, gobj);
        check.Expect(Facade.Crosses(wobj, gui), "a world object joining a GUI scene crosses the boundary");
        check.Expect(Facade.Crosses(gobj, world), "a GUI object joining a world scene crosses the boundary");
        check.Expect(!Facade.Crosses(wobj, world) && !Facade.Crosses(gobj, gui),
            "a join within the object's own kind of scene crosses nothing");
        DbScene.Leave(gui, gobj);
        DbScene.Leave(world, wobj);
        int held = SeamShell.Held, quarantined = SeamShell.Quarantined;
        Facade.Retire(gshell);
        check.Expect(SeamShell.Held == held + 1 && SeamShell.Quarantined == quarantined,
            "a shell that was in a GUI scene must be held, not queued for reuse");
        Facade.Retire(wshell);
        check.Expect(SeamShell.Held == held + 1 && SeamShell.Quarantined == quarantined + 1,
            "a shell that was only ever in a world scene goes to the reuse ring");

        SeamShell.Retire(probe);
        nint unmarked = SeamShell.Alloc(FacadeKind.Object, default), unmarkedText = SeamShell.Alloc(FacadeKind.String, default),
             unmarkedCam = SeamShell.Alloc(FacadeKind.Camera, default);
        long unmarkedBefore = SeamShell.Unmarked;
        held = SeamShell.Held;
        quarantined = SeamShell.Quarantined;
        SeamShell.Retire(unmarked);
        SeamShell.Retire(unmarkedText);
        SeamShell.Retire(unmarkedCam);
        check.Expect(SeamShell.Held == held + 3 && SeamShell.Quarantined == quarantined,
            "an object, text or camera shell retired before it joined any scene must be held, not queued for reuse");
        check.Expect(SeamShell.Unmarked == unmarkedBefore + 3, "every retire before any scene join must be counted");
        check.Expect(!SeamShell.HeldRunaway(2048) && !SeamShell.HeldRunaway(4095) && SeamShell.HeldRunaway(4096)
                   && !SeamShell.HeldRunaway(6000) && SeamShell.HeldRunaway(8192) && SeamShell.HeldRunaway(1L << 20),
            "the held-set warning fires at 4096 and every doubling after it, and nowhere else");
        // Age what the ring already holds first, so filling it evicts those rather than overflowing.
        for (int f = 0; f < SeamShell.QuarantineFrames; f++) SeamShell.Frame();
        for (int k = 0; k < SeamShell.RingSize; k++)
        {
            nint s = SeamShell.Alloc(FacadeKind.Object, default);
            SeamShell.NoteScene(s, world: true);
            SeamShell.Retire(s);
        }
        for (int f = 0; f < SeamShell.QuarantineFrames; f++) SeamShell.Frame();
        long reused = SeamShell.Reused;
        bool gotGui = false;
        var minted = new nint[SeamShell.RingSize];
        for (int k = 0; k < minted.Length; k++)
        {
            minted[k] = SeamShell.Alloc(FacadeKind.Object, default);
            gotGui |= minted[k] == gshell || minted[k] == probe || minted[k] == unmarked;
        }
        check.Expect(SeamShell.Reused > reused, "a full ring past its quarantine must hand a block back, or this check proves nothing");
        check.Expect(!gotGui, "a retired GUI or never-joined shell was handed out again");
        foreach (nint s in minted) SeamShell.Retire(s);

        SceneDb.Objects.Free(wobj);
        SceneDb.Objects.Free(gobj);
        SceneDb.SceneIsWorld[world.Index] = false;
        SceneDb.Scenes.Free(world);
        SceneDb.Scenes.Free(gui);
    }

    /// <summary>A part shell whose object was ever in a GUI scene, or never in any, is held at the object's death,
    /// so the part allocator cannot hand its address out again. Oracle: hand-written expectations -- the held and
    /// quarantined counts, the freed world parts' addresses as the next two minted, and no held address after.
    /// A world camera's row names its shell's interior, so its part is quarantined too.</summary>
    private static void PartHold(Checker check)
    {
        PartShell.Build();
        DbId world = SceneDb.Scenes.Alloc(), gui = SceneDb.Scenes.Alloc(), wobj = SceneDb.Objects.Alloc(),
             gobj = SceneDb.Objects.Alloc(), uobj = SceneDb.Objects.Alloc(), cobj = SceneDb.Objects.Alloc(),
             churn = SceneDb.Objects.Alloc();
        if (world.IsNull || gui.IsNull || wobj.IsNull || gobj.IsNull || uobj.IsNull || cobj.IsNull || churn.IsNull)
        {
            check.Expect(false, "no records for the GUI part hold check");
            return;
        }
        SceneDb.SceneIsWorld[world.Index] = true;
        SceneDb.SceneIsWorld[gui.Index] = false;
        DbFeed.InitObject(wobj.Index);
        DbFeed.InitObject(gobj.Index);
        DbFeed.InitObject(uobj.Index);
        DbFeed.InitObject(cobj.Index);
        DbFeed.InitObject(churn.Index);
        nint wshell = Facade.Mint(FacadeKind.Object, wobj), gshell = Facade.Mint(FacadeKind.Object, gobj),
             ushell = Facade.Mint(FacadeKind.Object, uobj), cshell = Facade.Mint(FacadeKind.Camera, default);
        SceneDb.ObjFacade[cobj.Index] = new CX.Engine.Camera(cshell).GobSub;
        nint wpart = PartShell.For(wobj, 0), before = PartShell.For(gobj, 0), unjoined = PartShell.For(uobj, 0),
             cpart = PartShell.For(cobj, 0);
        nint remint = 0;
        if (wpart == 0 || before == 0 || unjoined == 0 || cpart == 0)
        {
            check.Skip("no Part vtable in this host, so no part shell can be minted");
        }
        else
        {
            DbScene.Join(world, wobj);
            DbScene.Join(world, cobj);
            DbScene.Join(gui, gobj);
            nint after = PartShell.For(gobj, 1);
            DbScene.Leave(gui, gobj);
            remint = Facade.Mint(FacadeKind.Object, gobj);
            DbScene.Join(world, gobj);
            DbScene.Leave(world, gobj);
            DbScene.Leave(world, wobj);
            DbScene.Leave(world, cobj);
            long held = PartShell.Held, quarantined = PartShell.Quarantined;
            PartShell.FreeAll(gobj);
            check.Expect(PartShell.Held == held + 2 && PartShell.Quarantined == quarantined,
                "both parts of an object that was in a GUI scene, then re-minted into a world one, must be held");
            PartShell.FreeAll(uobj);
            check.Expect(PartShell.Held == held + 3 && PartShell.Quarantined == quarantined,
                "a part of an object that never joined any scene must be held: a GUI layout takes it before the join");
            PartShell.FreeAll(wobj);
            check.Expect(PartShell.Held == held + 3 && PartShell.Quarantined == quarantined + 1,
                "a part of an object only ever in a world scene goes to the quarantine");
            PartShell.FreeAll(cobj);
            check.Expect(PartShell.Held == held + 3 && PartShell.Quarantined == quarantined + 2,
                "a part of a camera only ever in a world scene goes to the quarantine, through its interior pointer");
            check.Expect(!PartShell.Resolve(before, out _, out _) && !PartShell.Resolve(after, out _, out _)
                       && !PartShell.Resolve(unjoined, out _, out _),
                "a held part shell must not resolve to a record");

            for (int f = 0; f < SeamShell.QuarantineFrames; f++) SeamShell.Frame();
            check.Expect(PartShell.Quarantined == quarantined, "the world part must leave its quarantine for the spare list");
            void* other = NativeMemory.AlignedAlloc(PartShell.BlockBytes, PartShell.BlockAlign);
            nint first = PartShell.For(churn, 0), second = PartShell.For(churn, 1);
            NativeMemory.AlignedFree(other);
            check.Expect((first == wpart && second == cpart) || (first == cpart && second == wpart),
                "the two freed world parts' addresses are the next two shells minted, whatever the heap's reuse order");
            bool gotHeld = false;
            for (int k = 0; k < 256; k++)
            {
                nint p = PartShell.For(churn, k);
                gotHeld |= p == before || p == after || p == unjoined;
            }
            check.Expect(!gotHeld, "a held GUI or never-joined part shell was handed out again");
            PartShell.FreeAll(churn);
            for (int f = 0; f < SeamShell.QuarantineFrames; f++) SeamShell.Frame();
        }

        Facade.Retire(gshell);
        Facade.Retire(wshell);
        Facade.Retire(ushell);
        if (remint != 0) Facade.Retire(remint);
        Facade.Retire(cshell);
        SceneDb.ObjFacade[cobj.Index] = 0;
        SceneDb.Objects.Free(cobj);
        SceneDb.Objects.Free(wobj);
        SceneDb.Objects.Free(gobj);
        SceneDb.Objects.Free(uobj);
        SceneDb.Objects.Free(churn);
        SceneDb.SceneIsWorld[world.Index] = false;
        SceneDb.Scenes.Free(world);
        SceneDb.Scenes.Free(gui);
    }

    /// <summary>A scene shell that never became a world scene is held at retire, so no later scene -- the world
    /// one included -- can be minted at its address. Oracle: hand-written expectations -- the held and
    /// quarantined counts, and the GUI scene's address never coming back from a churn that does reuse blocks.</summary>
    private static void SceneHold(Checker check)
    {
        DbId world = SceneDb.Scenes.Alloc(), gui = SceneDb.Scenes.Alloc();
        if (world.IsNull || gui.IsNull)
        {
            check.Expect(false, "no records for the scene hold check");
            return;
        }
        nint wshell = Facade.Mint(FacadeKind.Scene, world), gshell = Facade.Mint(FacadeKind.Scene, gui);
        SeamShell.NoteScene(wshell, world: true);
        int held = SeamShell.Held, quarantined = SeamShell.Quarantined;
        Facade.Retire(gshell);
        check.Expect(SeamShell.Held == held + 1 && SeamShell.Quarantined == quarantined,
            "a scene shell that was never a world scene must be held, not queued for reuse");
        Facade.Retire(wshell);
        check.Expect(SeamShell.Held == held + 1 && SeamShell.Quarantined == quarantined + 1,
            "a world scene's shell goes to the reuse ring");

        for (int f = 0; f < SeamShell.QuarantineFrames; f++) SeamShell.Frame();
        long reused = SeamShell.Reused;
        bool gotGui = false;
        for (int k = 0; k < SeamShell.RingSize; k++)
        {
            nint s = SeamShell.Alloc(FacadeKind.Scene, default);
            gotGui |= s == gshell;
            SeamShell.NoteScene(s, world: true);
            SeamShell.Retire(s);
        }
        check.Expect(SeamShell.Reused > reused, "a full scene ring past its quarantine must hand a block back, or this check proves nothing");
        check.Expect(!gotGui, "a retired GUI scene shell was handed out again");

        SceneDb.Scenes.Free(world);
        SceneDb.Scenes.Free(gui);
    }

    /// <summary>The outline's claim list against both destroy paths CX models for a gob, against the audit that
    /// finds a claim no record holds, and against the ceiling, which must refuse loudly rather than swallow a
    /// claim. Oracle: the object table itself, which the claim list is never consulted for.</summary>
    private static void Claims(Checker check)
    {
        var orphan = new ForeignBlock();
        nint stale = (nint)(&orphan);
        // On a claim list of its own: this spends the ceiling and makes the audit drop something, and the
        // session's own counters are what the seam's period line reports to the user.
        string wasReporting = CX.Alloy.Highlight.Stats();
        CX.Alloy.Highlight.HlClaimState saved =
            CX.Alloy.Highlight.SwapClaims(new CX.Alloy.Highlight.HlClaimState());
        try
        {
            DbId id = SceneDb.Objects.Alloc();
            if (id.IsNull) { check.Expect(false, "no record for the claim check"); return; }
            nint shell = Facade.Mint(FacadeKind.Object, id);
            if (shell == 0) { SceneDb.Objects.Free(id); check.Expect(false, "no shell for the claim check"); return; }
            SeamShell.NoteScene(shell, world: true);

            // Each phase below is judged against the count it started from, so one missing drop fails the one
            // check that answers for it instead of cascading into the three after it.
            int before = CX.Alloy.Highlight.ClaimCount;
            CX.Alloy.Highlight.SetClaim(shell, true);
            check.Expect(CX.Alloy.Highlight.ClaimCount == before + 1, "claiming a gob did not grow the claim list");
            ObjectSlots.DestroyComplete(shell);
            bool stillLive = SeamShell.Known(shell, out byte state, out _) && state == SeamShell.StateLive;
            check.Expect(!CX.Alloy.Highlight.Claimed(shell) && CX.Alloy.Highlight.ClaimCount == before && stillLive,
                "the complete-object destructor must drop the outline's claim while the shell is still LIVE: it "
              + "is the one destroy path that never retires, so a claim it keeps is kept for the session");

            DbId byHandle = SceneDb.Objects.Alloc();
            nint handleShell = byHandle.IsNull ? 0 : Facade.Mint(FacadeKind.Object, byHandle);
            if (handleShell == 0) { check.Expect(false, "no second record for the claim check"); return; }
            SeamShell.NoteScene(handleShell, world: true);
            before = CX.Alloy.Highlight.ClaimCount;
            CX.Alloy.Highlight.SetClaim(handleShell, true);
            ObjectSlots.DestroyRecord(byHandle);
            check.Expect(!CX.Alloy.Highlight.Claimed(handleShell) && CX.Alloy.Highlight.ClaimCount == before,
                "a destroy by HANDLE -- what a dying scene runs for each of its members -- must drop the claim too");

            // A claim no object record holds, beside one a record does. Swept first, so the count answers for
            // this entry and not for a drop a check above already failed on.
            CX.Alloy.Highlight.AuditClaims();
            DbId kept = SceneDb.Objects.Alloc();
            nint keptShell = kept.IsNull ? 0 : Facade.Mint(FacadeKind.Object, kept);
            if (keptShell == 0) { check.Expect(false, "no third record for the claim check"); return; }
            SeamShell.NoteScene(keptShell, world: true);
            CX.Alloy.Highlight.SetClaim(keptShell, true);
            CX.Alloy.Highlight.SetClaim(stale, true);
            check.Expect(CX.Alloy.Highlight.AuditClaims() == 1 && !CX.Alloy.Highlight.Claimed(stale)
                      && CX.Alloy.Highlight.Claimed(keptShell),
                "the audit must drop the claim no live object record holds and KEEP the one a record does, "
              + "reading neither block");
            ObjectSlots.DestroyRecord(kept);

            for (nint k = 1; k <= CX.Alloy.Highlight.MaxHlRoots + 1; k++) CX.Alloy.Highlight.SetClaim(k * 8, true);
            check.Expect(CX.Alloy.Highlight.ClaimCount == CX.Alloy.Highlight.MaxHlRoots
                      && CX.Alloy.Highlight.ClaimsRefused == 1,
                "a claim past the ceiling must be refused and COUNTED -- a budget with no counter is why a session "
              + "stopped outlining anything and said nothing");
        }
        finally { CX.Alloy.Highlight.SwapClaims(saved); }
        check.Expect(CX.Alloy.Highlight.Stats() == wasReporting,
            "the claim check spent the session's OWN claim counters: every period line after it would report a "
          + "refused or died-claimed claim the session never caused, and that line is this list's one diagnostic");
    }
}
