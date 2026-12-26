using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Alloy.Seam;

namespace CX.Services.Nui;

/// <summary>
/// A throwaway creature in a free-standing GUI viewport, built the way character creation builds its preview: a
/// <c>CNWCCreature</c> of our own, registered like any object, dressed from a copy of a real creature's appearance
/// record, its model taken into a <c>CGuiViewport</c> named <see cref="ViewName"/>. The real creature is only read.
/// There are <see cref="MaxViews"/> <see cref="ModelSlot"/>s, one doll each; a view claims one for as long as it shows. Past them are
/// <see cref="MaxStillDolls"/> more, which the still views take turns on (<c>NuiModelView.Still.cs</c>).
/// </summary>
internal static unsafe class NuiModelDoll
{
    /// <summary>The scene name every doll asks for. The engine, and <c>DbScene.UniqueName</c> beside it, keep scene names unique by
    /// appending a number, so the second live doll's scene is <c>sceneGUI_guiModelView1</c>. A slot is told apart by its scene's
    /// pointer, never its name.</summary>
    internal const string ViewName = "guiModelView";
    /// <summary>The most dolls alive at once, across NUI windows, cards and the held image. A view past the cap keeps its stand-in.</summary>
    internal const int MaxViews = 8;
    /// <summary>The dolls the still views are drawn with, and the slots there are in all (<c>cx_alloy::gui::MAX_VIEWS</c>).</summary>
    internal const int MaxStillDolls = 6, Dolls = MaxViews + MaxStillDolls;
    /// <summary>The engine's invalid object id, the value an id slot holds before <c>AddInternalObject</c> fills it.</summary>
    internal const uint InvalidId = 0x7f000000;   // not-an-offset: INVALID_OBJECT_ID
    /// <summary>Character creation first-build flags for <c>SetAppearance</c>: body (with its parts), head, tail, wing and cloak; 0x40 would build the base body only.</summary>
    internal const byte BuildFlags = 0x2f;   // not-an-offset: SetAppearance flag bits
    /// <summary>The flags for a model that is not built from body parts (a hell hound, an ogre, a beholder): bit 0x40 takes the engine's
    /// base-body path, the only one that builds such a model, and the low bits still add its head, tail and wings.</summary>
    private const byte BuildFlagsSimple = 0x4e;   // not-an-offset: SetAppearance flag bits
    private const int InfoMax = 256;   // not-an-offset: room for either OS's CCAppearanceInfo
    /// <summary>Room for an appearance record on either OS.</summary>
    internal const int RecordMax = InfoMax;
    private static int InfoBytes => EngineLayout.SizeOfAppearanceInfo;

    /// <summary>Everything one doll owns. Replaced whole by <see cref="Destroy"/>.</summary>
    internal sealed class DollState
    {
        public IntPtr Creature, Viewport, Camera, Scene, Model;
        /// <summary>A model with no creature behind it: the <c>CAurObject</c> made by name (<c>Raw</c>), or the throwaway item whose
        /// model it is (<c>Item</c>). At most one is set, and only when <c>Creature</c> is not.</summary>
        public IntPtr Raw, Item;
        public uint Id = InvalidId;
        public bool Registered, Enabled;
    }

    /// <summary>One doll's place: the doll, the texture its scene is drawn into, its background and light, and the hands it holds.
    /// A view claims a slot, fills it, and gives it back.</summary>
    internal sealed class ModelSlot
    {
        public readonly int Index;
        public DollState Doll = new();
        /// <summary>The GL texture the doll's layer is drawn into (0 = the screen), its size, its background colour, and whether a
        /// frame has landed in it since the doll was built.</summary>
        public uint TargetTex;
        public int TargetW, TargetH;
        public readonly float[] Bg = new float[4];
        public bool Rendered, Claimed;
        /// <summary>One of the slots only still views use.</summary>
        public bool ForStill => Index >= MaxViews;
        /// <summary>How many draws the last captured layer had, whether nothing of it was still on its way, and how many layers in a row
        /// were drawn so, each with as many draws as the one before.</summary>
        public int LayerDraws;
        public bool LayerWhole;
        public volatile int WholeLayers;
        public ModelLight Light = NuiModelLook.EngineLight;
        public readonly NuiModelGear.GearState Gear = new();
        /// <summary>The body parts and colours the server put over the target's.</summary>
        public NuiModelParts Body = NuiModelParts.None;
        public ModelSlot(int index) => Index = index;
    }

    /// <summary>What this class keeps between calls: the log, the app manager's slot and the slots.</summary>
    private sealed class DollOwnerState
    {
        public ExtenderLog? Log;
        public IntPtr AppMgr;
        public readonly ModelSlot[] Slots = new ModelSlot[Dolls];
        public DollOwnerState() { for (int i = 0; i < Slots.Length; i++) Slots[i] = new ModelSlot(i); }
    }

    private static readonly DollOwnerState _o = new();

    /// <summary>A free slot, now claimed, or null at the cap.</summary>
    internal static ModelSlot? Claim()
    {
        foreach (ModelSlot s in _o.Slots) if (!s.Claimed && !s.ForStill) { s.Claimed = true; return s; }
        return null;
    }

    /// <summary>The <paramref name="n"/>th of the still views' slots, now claimed.</summary>
    internal static ModelSlot ClaimStill(int n)
    {
        ModelSlot s = _o.Slots[MaxViews + n];
        s.Claimed = true;
        return s;
    }

    /// <summary>The slot goes back: its doll is taken down and its texture, background and light forgotten.</summary>
    internal static void Free(ModelSlot s)
    {
        if (s.Doll.Model != IntPtr.Zero || s.Doll.Viewport != IntPtr.Zero) Destroy(s);
        s.TargetTex = 0; s.TargetW = s.TargetH = 0;
        Array.Clear(s.Bg);
        s.Light = NuiModelLook.EngineLight;
        s.Body = NuiModelParts.None;
        s.Claimed = false;
        foreach (ModelSlot o in _o.Slots) if (o.Claimed) return;
        NuiModelGuard.Forget();
    }

    /// <summary>The slot's doll has drawn nothing yet.</summary>
    private static void Forget(ModelSlot s)
    {
        s.Rendered = s.LayerWhole = false;
        s.LayerDraws = s.WholeLayers = 0;
    }

    internal static ReadOnlySpan<ModelSlot> Slots => _o.Slots;

    /// <summary>The slot whose doll's scene is <paramref name="scene"/> (an engine <c>Scene</c> or Alloy's facade for one), or null.</summary>
    internal static ModelSlot? OfScene(IntPtr scene)
    {
        if (scene == IntPtr.Zero) return null;
        foreach (ModelSlot s in _o.Slots) if (s.Doll.Scene == scene) return s;
        return null;
    }

    /// <summary>The claimed slot that draws into <paramref name="tex"/>, or null.</summary>
    internal static ModelSlot? OfTexture(uint tex)
    {
        if (tex == 0) return null;
        foreach (ModelSlot s in _o.Slots) if (s.Claimed && s.TargetTex == tex) return s;
        return null;
    }

    internal static void SetTarget(ModelSlot s, uint tex, int w, int h) { s.TargetTex = tex; s.TargetW = w; s.TargetH = h; }
    /// <summary>The slot's layer was captured with <paramref name="draws"/> draws: the doll's first frame has landed. <paramref name="whole"/>:
    /// no part of it waited for a texture, its geometry or its pose.</summary>
    internal static void MarkRendered(ModelSlot s, int draws, bool whole)
    {
        s.Rendered = true;
        s.LayerWhole = whole && draws == s.LayerDraws;
        s.LayerDraws = draws;
    }

    /// <summary>The captured layer of slot <paramref name="index"/> was recorded for the device, <paramref name="late"/> when something it
    /// draws with was not made yet.</summary>
    internal static void LayerDrawn(int index, bool late)
    {
        ModelSlot s = _o.Slots[index];
        s.WholeLayers = s.LayerWhole && !late ? s.WholeLayers + 1 : 0;
        s.LayerWhole = false;
    }
    internal static void SetLight(ModelSlot s, ModelLight l) => s.Light = l;
    internal static void SetBackground(ModelSlot s, float r, float g, float b, float a) { s.Bg[0] = r; s.Bg[1] = g; s.Bg[2] = b; s.Bg[3] = a; }
    internal static void Background(ModelSlot s, float* c) { for (int i = 0; i < 4; i++) c[i] = s.Bg[i]; }

    /// <summary>Oracle: the documented cap (8 views, which the still views' dolls do not count against) and hand-written scene pointers. Claim, find and free act on the slots only.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        var taken = new List<ModelSlot>();
        for (ModelSlot? s = Claim(); s != null; s = Claim()) taken.Add(s);
        check.Expect(taken.Count == 8, "eight views can be alive at once, and the ninth finds no slot");
        taken[2].Doll.Scene = (IntPtr)0x1000;
        taken[5].Doll.Scene = (IntPtr)0x2000;
        taken[5].TargetTex = 77;
        check.Expect(OfScene((IntPtr)0x2000) == taken[5] && OfScene((IntPtr)0x1000) == taken[2] && OfScene((IntPtr)0x3000) == null && OfScene(IntPtr.Zero) == null,
            "a scene belongs to the slot whose doll made it, whatever its name");
        check.Expect(OfTexture(77) == taken[5] && OfTexture(78) == null && OfTexture(0) == null, "a texture belongs to the slot that draws into it");
        Free(taken[5]);
        check.Expect(OfTexture(77) == null && Claim() == taken[5], "a slot given back is found by no texture and is the next one claimed");
        ModelSlot still = ClaimStill(0), last = ClaimStill(MaxStillDolls - 1);
        check.Expect(still.ForStill && !taken.Contains(still) && last.Index == Dolls - 1 && !taken[7].ForStill, "a still view's doll has a slot beside the eight");
        still.TargetTex = 79;
        check.Expect(OfTexture(79) == still, "and is found by its texture as the others are");
        MarkRendered(still, 5, true);
        LayerDrawn(still.Index, false);
        check.Expect(still.WholeLayers == 0, "the first layer has none before it to be like");
        MarkRendered(still, 5, true);
        LayerDrawn(still.Index, false);
        MarkRendered(still, 5, true);
        LayerDrawn(still.Index, false);
        check.Expect(still.WholeLayers == 2, "layers alike with nothing on its way are counted");
        MarkRendered(still, 5, true);
        LayerDrawn(still.Index, true);
        check.Expect(still.WholeLayers == 0, "a pipeline that is not made yet starts the count over");
        foreach (bool whole in (ReadOnlySpan<bool>)[true, false]) { MarkRendered(still, 5, whole); LayerDrawn(still.Index, false); }
        check.Expect(still.WholeLayers == 0, "and so does a texture still loading");
        Forget(still);
        Free(still);
        Free(last);
        foreach (ModelSlot s in taken) { s.Doll = new DollState(); Free(s); }
        check.Expect(Claim() == taken[0], "after every view is gone the first slot is free again");
        Free(taken[0]);
        ValuesCheck(check);
        log.Info(check.Ok ? "NuiModelDoll.SelfCheck: passed" : "NuiModelDoll.SelfCheck: FAILED");
    }

    /// <summary>Oracle: hand-written bytes. A list reads as moved only when it differs from what the doll was last given.</summary>
    private static void ValuesCheck(Checker check)
    {
        byte[] list = [7, 7, 7, 7], had = Array.Empty<byte>();
        check.Expect(!ValuesMoved(default, ref had), "a source with no values and a doll given none has nothing to carry");
        check.Expect(ValuesMoved(list, ref had) && had.AsSpan().SequenceEqual(list), "a new doll takes its source's values whole");
        check.Expect(!ValuesMoved(list, ref had), "the same values are not given twice, or every frame would rebuild the doll's rows");
        list[3] = 9;
        check.Expect(ValuesMoved(list, ref had) && had[3] == 9, "a colour changed in the source's list reaches the doll");
        check.Expect(!ValuesMoved(list, ref had), "...once");
        check.Expect(ValuesMoved(default, ref had) && had.Length == 0, "a source whose values were all reset resets the doll's too");
    }

    internal static bool Init(ExtenderLog log)
    {
        _o.Log = log;
        if (!SymbolMap.Require(log, "NuiModelDoll", SymbolMap.AppManager, SymbolMap.OperatorNew, SymbolMap.OperatorDelete,
                               SymbolMap.NwcCreatureCtor, SymbolMap.NwcCreatureSetAppearance, SymbolMap.GetGameObject,
                               SymbolMap.GetGameObjectArray, SymbolMap.GetClientAIMaster, SymbolMap.AiMasterAddObject,
                               SymbolMap.GameObjectArrayAdd, SymbolMap.GameObjectArrayDelete, SymbolMap.GuiViewportCtor,
                               SymbolMap.GuiViewportDtor, SymbolMap.GuiViewportEnable, SymbolMap.GuiViewportDisable,
                               SymbolMap.GuiViewportSetViewport, SymbolMap.GuiViewportTakeModel, SymbolMap.GuiViewportGetCamera,
                               SymbolMap.ObjSetMaterialParamList)
            || !EngineLayout.Require(log, "NuiModelDoll", "CNWCCreature", "CNWCObject", "MaterialShaderParam", "CGuiViewport", "CCAppearanceInfo", "CAurCamera", "Gob", "CGameObject"))
            return false;
        _o.AppMgr = SymbolMap.Resolve(SymbolMap.AppManager, log);
        return _o.AppMgr != IntPtr.Zero;
    }

    internal static IntPtr App()
    {
        IntPtr mgr = *(IntPtr*)_o.AppMgr;
        return mgr == IntPtr.Zero ? IntPtr.Zero : *(IntPtr*)mgr;
    }

    /// <summary>Does the game-object array still hold <paramref name="obj"/> under <paramref name="id"/>? The array frees every
    /// registered object when the module unloads, so a doll that outlives the module finds its creature already gone.</summary>
    internal static bool Holds(uint id, IntPtr obj)
    {
        IntPtr app = App();
        if (app == IntPtr.Zero || obj == IntPtr.Zero) return false;
        CGameObject go = new CClientExoApp(app).GetGameObject(id);
        return !go.IsNull && go.Ptr == obj;
    }

    /// <summary>False once the module's teardown has freed the slot's registered creature, and its model with it.</summary>
    internal static bool Alive(ModelSlot slot) => !slot.Doll.Registered || Holds(slot.Doll.Id, slot.Doll.Creature);

    /// <summary>The creature behind a client object id, or zero.</summary>
    internal static IntPtr Creature(uint id)
    {
        IntPtr app = App();
        if (app == IntPtr.Zero) return IntPtr.Zero;
        CGameObject go = new CClientExoApp(app).GetGameObject(id);
        return go.IsNull || go.Type != ObjTypeCreature ? IntPtr.Zero : go.AsNWCObject().Ptr;
    }

    /// <summary>The local player's creature, or zero outside a module.</summary>
    internal static IntPtr Player()
    {
        IntPtr app = App();
        if (app == IntPtr.Zero) return IntPtr.Zero;
        var ca = new CClientExoApp(app);
        return ca.Internal.IsNull ? IntPtr.Zero : Creature(ca.Internal.PlayerCreatureId);
    }

    private const byte ObjTypeCreature = 5;   // not-an-offset: CNWCObject type 5, the constructor's argument

    /// <summary>Build the slot's doll as a copy of <paramref name="source"/>, in a viewport covering the screen rectangle.
    /// False = a step failed and the half-built doll was taken down again.</summary>
    internal static bool Build(ModelSlot slot, IntPtr source, int x, int y, int w, int h, bool ai = true)
    {
        ReadOnlySpan<byte> now = InfoOf(source);
        return !now.IsEmpty && BuildFromInfo(slot, now, x, y, w, h, ai);
    }

    /// <summary>Copy the first <see cref="InfoBytes"/> of <paramref name="record"/> into <paramref name="info"/> (<see cref="InfoMax"/> bytes), put the slot's
    /// gear on it, then the server's parts and colours, and swap in the doll's own helmet.</summary>
    private static void Stage(ModelSlot slot, ReadOnlySpan<byte> record, byte* info)
    {
        record.Slice(0, InfoBytes).CopyTo(new Span<byte>(info, InfoBytes));
        NuiModelGear.Dress(slot.Gear, info);
        slot.Body.Apply(info);
        NuiModelHelm.Swap(slot.Gear.Helm, info, InfoBytes);
    }

    /// <summary>Build the slot's doll from <paramref name="record"/>, an appearance record (<see cref="InfoBytes"/> long), in a viewport
    /// covering the screen rectangle. False = a step failed and the half-built doll was taken down again.</summary>
    internal static bool BuildFromInfo(ModelSlot slot, ReadOnlySpan<byte> record, int x, int y, int w, int h, bool ai)
    {
        if (slot.Doll.Model != IntPtr.Zero || slot.Doll.Viewport != IntPtr.Zero) Destroy(slot);
        IntPtr app = App();
        if (app == IntPtr.Zero || record.Length < InfoBytes) return false;
        byte* info = stackalloc byte[InfoMax];
        Stage(slot, record, info);

        var d = new DollState();
        IntPtr mem = EngineFn.OperatorNew((nuint)EngineLayout.SizeOfCreature);
        if (mem == IntPtr.Zero) return false;
        NativeMemory.Clear((void*)mem, (nuint)EngineLayout.SizeOfCreature);
        EngineFn.NwcCreatureCtor(mem);
        d.Creature = mem;
        IntPtr array = EngineFn.GetGameObjectArray(app);
        uint id = InvalidId;
        if (array == IntPtr.Zero || EngineFn.GameObjectArrayAdd(array, &id, mem, 0) != 0)
        {
            _o.Log?.Always("NuiModelDoll: the engine would not register the throwaway creature");
            slot.Doll = d;
            Destroy(slot);
            return false;
        }
        d.Id = id;
        d.Registered = true;
        new CNWCObject(mem).Id = id;
        IntPtr master = EngineFn.GetClientAIMaster(app);
        if (ai && master != IntPtr.Zero) EngineFn.AiMasterAddObject(master, mem);
        d.Model = Dress(mem, (IntPtr)info);
        NuiModelHelm.Settle(slot.Gear.Helm);
        return Show(slot, d, x, y, w, h, $"creature 0x{mem:x} id 0x{id:x}");
    }

    /// <summary>Build the slot's doll around a model of its own, not a creature: <paramref name="model"/> is a <c>CAurObject</c> the caller made,
    /// <paramref name="item"/> the throwaway item it came from (0 for a model made by name). The doll frees both.
    /// False = no model, or a step failed, and the half-built doll was taken down again.</summary>
    internal static bool BuildModel(ModelSlot slot, IntPtr model, IntPtr item, int x, int y, int w, int h)
    {
        if (slot.Doll.Model != IntPtr.Zero || slot.Doll.Viewport != IntPtr.Zero) Destroy(slot);
        var d = new DollState { Model = model, Item = item, Raw = item == IntPtr.Zero ? model : IntPtr.Zero };
        if (model != IntPtr.Zero) Opaque(model);
        return Show(slot, d, x, y, w, h, item == IntPtr.Zero ? "model" : $"item 0x{item:x}");
    }

    /// <summary>Open the viewport over <paramref name="d"/>'s model and make it the slot's doll. A doll with no model is taken down.</summary>
    private static bool Show(ModelSlot slot, DollState d, int x, int y, int w, int h, string what)
    {
        byte* name = stackalloc byte[ViewName.Length + 1];
        NuiModelTarget.AsciiZ(ViewName, new Span<byte>(name, ViewName.Length + 1));
        IntPtr vp = EngineFn.OperatorNew((nuint)EngineLayout.SizeOfGuiViewport);
        NativeMemory.Clear((void*)vp, (nuint)EngineLayout.SizeOfGuiViewport);
        EngineFn.GuiViewportCtor(vp, name);
        d.Viewport = vp;
        IntPtr record = new CGuiViewport(vp).Record;
        d.Scene = record == IntPtr.Zero ? IntPtr.Zero : *(IntPtr*)record;
        d.Camera = EngineFn.GuiViewportGetCamera(vp);
        slot.Doll = d;
        if (d.Model == IntPtr.Zero)
        {
            Destroy(slot);
            return false;
        }
        EngineFn.GuiViewportTakeModel(vp, d.Model);
        EngineFn.GuiViewportSetViewport(vp, x, y, w, h);
        EngineFn.GuiViewportEnable(vp);
        d.Enabled = true;
        string line = $"NuiModelDoll: slot {slot.Index} built -- {what} model 0x{d.Model:x} viewport 0x{vp:x} scene 0x{d.Scene:x} camera 0x{d.Camera:x}";
        if (slot.ForStill) _o.Log?.Info(line);
        else _o.Log?.Always(line);
        return true;
    }

    /// <summary>Give <paramref name="creature"/> the appearance in <paramref name="info"/> and fetch the model it made, opaque. A model
    /// built from body parts comes from the full path; any other kind (the engine's simple and fixed models) only from the base
    /// one, so a creature that has none after the first is built again through it. Zero = the record names no model.</summary>
    private static IntPtr Dress(IntPtr creature, IntPtr info)
    {
        IntPtr model = EngineFn.NwcCreatureSetAppearance(creature, info, BuildFlags) == 0 ? IntPtr.Zero : new CNWCCreature(creature).GetModel(0xff, 1);
        if (model == IntPtr.Zero && EngineFn.NwcCreatureSetAppearance(creature, info, BuildFlagsSimple) != 0)
            model = new CNWCCreature(creature).GetModel(0xff, 1);
        if (model != IntPtr.Zero) Opaque(model);
        return model;
    }

    /// <summary>Delete a <c>CAurObject</c> made by name through its own deleting destructor: Itanium's takes only <c>this</c>, MSVC's also the delete flag.</summary>
    private static void FreeRaw(IntPtr model)
    {
        Delete(new Gob(model).DeleteFn, model);
    }

    private static void Delete(IntPtr dtor, IntPtr obj)
    {
        if (OperatingSystem.IsWindows()) ((delegate* unmanaged<IntPtr, uint, IntPtr>)dtor)(obj, 1);
        else ((delegate* unmanaged<IntPtr, void>)dtor)(obj);
    }

    /// <summary>Take the slot's doll down the way the engine's own creature preview does: leave the view, drop the id, delete the
    /// creature, then the view with its scene and camera.</summary>
    internal static void Destroy(ModelSlot slot)
    {
        long t0 = Stopwatch.GetTimestamp();
        DollState d = slot.Doll;
        bool taken = d.Registered && !Holds(d.Id, d.Creature);
        NuiModelGear.Release(slot.Gear, d.Creature, taken);
        if (!taken) NuiModelVfx.Clear(d.Creature);
        slot.Doll = new DollState();
        Forget(slot);
        IntPtr app = App();
        if (d.Viewport != IntPtr.Zero && d.Enabled) EngineFn.GuiViewportDisable(d.Viewport);
        if (d.Raw != IntPtr.Zero) FreeRaw(d.Raw);
        if (d.Item != IntPtr.Zero) NuiItemIcons.Destroy(d.Item);
        if (taken) _o.Log?.Always("NuiModelDoll: the engine already freed the throwaway creature (module teardown) -- left alone");
        else if (d.Creature != IntPtr.Zero)
        {
            if (d.Registered && app != IntPtr.Zero)
            {
                IntPtr gone;
                EngineFn.GameObjectArrayDelete(EngineFn.GetGameObjectArray(app), d.Id, &gone);
            }
            Delete(new CNWCCreature(d.Creature).DeleteFn, d.Creature);
        }
        if (d.Viewport != IntPtr.Zero)
        {
            EngineFn.GuiViewportDtor(d.Viewport);
            EngineFn.OperatorDelete(d.Viewport);
        }
        _o.Log?.Info($"NuiModelDoll: slot {slot.Index} taken down in {Stopwatch.GetElapsedTime(t0).TotalMilliseconds:F2} ms");
    }

    /// <summary>The colour shift the fade machinery leaves a new creature at: alpha 1, colour white, to the attached parts too.</summary>
    internal static void Opaque(IntPtr model)
    {
        if (model == IntPtr.Zero) return;
        IntPtr fn = new Gob(model).SetColorShiftingFn;
        ((delegate* unmanaged<IntPtr, EVec, float, int, void>)fn)(model, new EVec { X = 1, Y = 1, Z = 1 }, 1f, 1);
    }

    /// <summary>The turn from behind a model to its right side: a model faces +Y in its own frame, so its right is +X.</summary>
    private const float RightSideDeg = 90f;

    /// <summary>Where <see cref="Orbit"/> puts the camera: <paramref name="dist"/> from <paramref name="centre"/> (a point in the model's own space) on the side
    /// <paramref name="yawDeg"/> names, the model standing at <paramref name="at"/> turned by <paramref name="modelRot"/> and shown turned by <paramref name="turn"/>.
    /// <paramref name="look"/> is the camera's turn before any pitch.</summary>
    internal static Vector3 Eye(Vector3 centre, Quaternion turn, Quaternion modelRot, Vector3 at, float dist, float yawDeg, out Quaternion look)
    {
        look = Quaternion.Concatenate(Quaternion.Concatenate(Quaternion.CreateFromAxisAngle(Vector3.UnitZ, (RightSideDeg - yawDeg) * MathF.PI / 180f), Quaternion.Inverse(turn)), modelRot);
        return at + Vector3.Transform(centre, modelRot) + Vector3.Transform(new Vector3(0, -dist, 0), look);
    }

    /// <summary>Aim the slot's camera at <paramref name="centre"/>, a point of the doll's model in its own space, from <paramref name="dist"/> away, <paramref name="yawDeg"/>
    /// degrees clockwise from the model's right side (90 its back, 270 its front), tipped <paramref name="pitchDeg"/> down in place. <paramref name="turn"/> is the
    /// model's own turn about <paramref name="centre"/>, shown by moving the camera round it the other way. The AI's own turn of the model is followed.</summary>
    internal static void Orbit(ModelSlot slot, float dist, Vector3 centre, Quaternion turn, float yawDeg, float pitchDeg = 0f)
    {
        IntPtr c = slot.Doll.Camera, m = slot.Doll.Model;
        if (c == IntPtr.Zero || m == IntPtr.Zero) return;
        var cam = new CAurCamera(c);
        var model = new Gob(m);
        Vector3 p = Eye(centre, turn, model.Rot, model.Position, dist, yawDeg, out Quaternion look);
        var v = new EVec { X = p.X, Y = p.Y, Z = p.Z };
        var q = EQuat.From(Quaternion.Concatenate(Quaternion.CreateFromAxisAngle(Vector3.UnitX, MathF.PI / 2 - pitchDeg * MathF.PI / 180f), look));
        EVec rv;
        EQuat rq;
        if (OperatingSystem.IsWindows())
        {
            ((delegate* unmanaged<IntPtr, EVec*, EVec, IntPtr>)cam.SetPositionFn)(c, &rv, v);
            ((delegate* unmanaged<IntPtr, EQuat*, EQuat, IntPtr>)cam.SetOrientationFn)(c, &rq, q);
        }
        else
        {
            ((delegate* unmanaged<IntPtr, EVec, EVec>)cam.SetPositionFn)(c, v);
            ((delegate* unmanaged<IntPtr, EQuat, EQuat>)cam.SetOrientationFn)(c, q);
        }
    }

    /// <summary>The slot's doll model's place and turn, for the log.</summary>
    internal static string Pose(ModelSlot slot)
    {
        if (slot.Doll.Model == IntPtr.Zero) return "no model";
        var g = new Gob(slot.Doll.Model);
        Quat r = g.Rot;
        return $"at {g.Position} turned (w {r.W:0.###}, z {r.Z:0.###})";
    }

    /// <summary>The appearance record <paramref name="source"/> holds now, as a span over the engine's own bytes.</summary>
    internal static ReadOnlySpan<byte> InfoOf(IntPtr source)
    {
        IntPtr a = source == IntPtr.Zero ? IntPtr.Zero : new CNWCCreature(source).Pathfind.Ptr;
        return a == IntPtr.Zero ? default : new ReadOnlySpan<byte>((void*)a, InfoBytes);
    }

    /// <summary>The slot's doll takes the appearance record <paramref name="now"/> again, as character creation's panel does after each change:
    /// rebuild the body, fetch the model it made, and take that into the view.</summary>
    internal static bool Refresh(ModelSlot slot, ReadOnlySpan<byte> now)
    {
        DollState d = slot.Doll;
        if (d.Creature == IntPtr.Zero || now.Length < InfoBytes) return false;
        byte* info = stackalloc byte[InfoMax];
        Stage(slot, now, info);
        IntPtr model = Dress(d.Creature, (IntPtr)info);
        NuiModelHelm.Settle(slot.Gear.Helm);
        if (model == IntPtr.Zero) return false;
        d.Model = model;
        EngineFn.GuiViewportTakeModel(d.Viewport, model);
        return true;
    }

    /// <summary>The material values <paramref name="from"/> holds reach the copy <paramref name="to"/> when they differ from <paramref name="had"/>, what it was
    /// last given. A doll is a creature of our own, so the server's values land on its source and only this carries them over. True when it gave them.</summary>
    internal static bool FollowValues(IntPtr from, IntPtr to, ref byte[] had)
    {
        var source = new CNWCObject(from);
        if (!ValuesMoved(source.MaterialParamBytes, ref had)) return false;
        fixed (ExoArrayRec* list = &source.MaterialParams) EngineFn.ObjSetMaterialParamList(to, (IntPtr)list);
        return true;
    }

    /// <summary>Does <paramref name="now"/> differ from <paramref name="had"/>? Then <paramref name="had"/> becomes it.</summary>
    internal static bool ValuesMoved(ReadOnlySpan<byte> now, ref byte[] had)
    {
        if (now.SequenceEqual(had)) return false;
        had = now.ToArray();
        return true;
    }

    /// <summary>Per frame: the creature's own AI fades it out again (it is in no area), so the colour shift is put back to
    /// opaque white whenever the model's alpha has dropped.</summary>
    internal static void KeepShown(ModelSlot slot)
    {
        DollState d = slot.Doll;
        if (d.Model == IntPtr.Zero || !Alive(slot)) return;
        if (d.Creature != IntPtr.Zero && new CNWCObject(d.Creature).Visible != 1) EngineFn.ObjSetFadeState(d.Creature, 1);
        if (new Gob(d.Model).Alpha < 1f) Opaque(d.Model);
    }
}
