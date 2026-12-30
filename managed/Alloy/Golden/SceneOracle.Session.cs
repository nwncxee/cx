using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>What <see cref="SceneFeedScript"/> borrows from the session, pinned while it runs and given back after: the seam's
/// tables, the model source, the renderer's slots, the arena, the grids, every counter a period line reads.</summary>
internal sealed class SceneSession : IDisposable
{
    internal readonly SceneSlotsByHand Call;
    private readonly List<Action> _back = [];
    private readonly Checker _check;

    internal SceneSession(Checker check, ExtenderLog log, Action<Dictionary<string, ModelDef>>? models = null)
    {
        _check = check;
        check.Expect(SceneDb.Objects.Live == 0 && SceneDb.Scenes.Live == 0,
            $"no earlier suite left a record ({SceneDb.Scenes.Live} scenes, {SceneDb.Objects.Live} objects)");

        Hold(PartTree.Log, v => PartTree.Log = v, null);
        Hold(MeshArena.Log, v => MeshArena.Log = v, null);
        Hold(DrawRecipe.Log, v => DrawRecipe.Log = v, null);
        Hold(Facade.InSelfCheck, v => Facade.InSelfCheck = v, true);
        Hold(PartTree.ResolveModel, v => PartTree.ResolveModel = v, PartTree.ResolveModel);
        Hold(PartTree.OnReference, v => PartTree.OnReference = v, PartTree.OnReference);
        Hold(ObjectBridge.ObjectDestroy, v => ObjectBridge.ObjectDestroy = v, ObjectSlots.DestroyRecord);
        Hold(ObjectBridge.ObjectSceneDestroyed, v => ObjectBridge.ObjectSceneDestroyed = v, ObjectSlots.LeaveDeadScene);
        Hold(DbInputs.ChunkSpawn, v => DbInputs.ChunkSpawn = v, DbInputs.ChunkSpawn);
        Hold(DbInputs.ChunkInit, v => DbInputs.ChunkInit = v, DbInputs.ChunkInit);
        Hold(DbInputs.ChunkPlace, v => DbInputs.ChunkPlace = v, DbInputs.ChunkPlace);
        Hold(DbInputs.ChunkScene, v => DbInputs.ChunkScene = v, DbInputs.ChunkScene);
        Hold(DbInputs.ChunkDestroy, v => DbInputs.ChunkDestroy = v, DbInputs.ChunkDestroy);
        Hold(ObjectFns.ResourcePresent, v => ObjectFns.ResourcePresent = v, n => n == SceneFeedScript.Unreadable);
        Hold(ObjectFns.MissingModels, v => ObjectFns.MissingModels = v, 0);
        Hold(ObjectFns.UnreadableModels, v => ObjectFns.UnreadableModels = v, 0);
        Hold(DbScene.TakeCounters(), DbScene.PutCounters, default);
        Hold(DbCamera.TakeCounters(), DbCamera.PutCounters, default);
        Hold(SceneDb.GeomFade, v => SceneDb.GeomFade = v, 0);
        Hold(SceneDb.BlindLights, v => SceneDb.BlindLights = v, default);
        Hold(Renderer.AuthoredLod.V, v => Renderer.AuthoredLod.V = v, true);
        Hold(TileBuild.SnapshotGridState(), TileBuild.RestoreGridState, TileBuild.SnapshotGridState());
        TileBuild.ResetAll();
        TileBuild.BorderWindow(false);

        var source = new Source();
        (models ?? SceneFeedScript.Models)(source.Models);
        Hold(ModelCache.BudgetOverride, v => ModelCache.BudgetOverride = v, long.MaxValue);
        Hold(ModelCache.EvictingAfter, v => ModelCache.EvictingAfter = v, MeshArena.Forget);
        Hold(ModelCache.Evicting, v => ModelCache.Evicting = v, static m => { TileBuild.Forget(m); DrawRecipe.Forget(m); });
        Hold(ModelCache.Source, ModelCache.SetSource, null);
        ModelCache.SetSource(source);
        int textures = TexRegistry.Watermark;
        _back.Add(() => _check.Expect(TexRegistry.RewindTo(textures), "the script's textures still hold slots"));
        long ranges = MeshArena.Holders;
        _back.Add(() => { PartTree.ResetForCheck(); _check.Expect(MeshArena.Holders == ranges, $"the script holds {MeshArena.Holders - ranges} mesh ranges after its last step"); });
        AlloyRenderer.DbSnapshot slots = AlloyRenderer.DbTableSnapshot();
        _back.Add(() => { AlloyRenderer.DbTableRestore(slots); DbGrid.Reset(); DbInputs.Reset(); });
        PartTree.ResetForCheck();
        DbGrid.Reset();
        DbInputs.Reset();

        var seam = new SeamRegistry();
        new ObjectSlots().Register(seam);
        new StringSlots().Register(seam);
        new ObjectFns().Register(seam);
        if (!Facade.Built)
        {
            check.Expect(Facade.Build(seam, log, census: false) >= 0, "the seam's tables are built");
            foreach (Action a in seam.AfterBuild) a();
            _back.Add(Facade.DropTables);
        }
        _back.Add(SeamShell.DropAll);
        Call = new SceneSlotsByHand(seam);
    }

    private void Hold<T>(T had, Action<T> put, T now) { put(now); _back.Add(() => put(had)); }

    public void Dispose()
    {
        // the models leave first, while what evicting one lets go of is still the script's
        ModelCache.SetSource(null);
        for (int k = _back.Count - 1; k >= 0; k--) _back[k]();
    }

    /// <summary>The script's models, read as the resource tables' are.</summary>
    private sealed class Source : IModelSource
    {
        internal readonly Dictionary<string, ModelDef> Models = new(StringComparer.OrdinalIgnoreCase);

        public object? Locate(string resref, out string? why)
        {
            bool have = Models.ContainsKey(resref);
            why = have ? null : "not in the script";
            return have ? resref : null;
        }

        public ModelDef? Parse(object token, out string? why) { why = null; return Models[(string)token]; }
    }
}

/// <summary>The engine-facing functions of the seam, called as the game calls them: by the slot's Linux index, through the
/// pointer the vtable holds.</summary>
internal sealed unsafe class SceneSlotsByHand(SeamRegistry seam)
{
    private readonly bool _win = OperatingSystem.IsWindows();

    private nint GobAt(int slot) => seam.Impls[RustHost.P17SmVtableLogical((byte)SeamTable.Gob, slot)];

    private static nint SceneSlot(int slot) => slot < SceneSlots.Count ? SceneSlots.Table[slot] : SceneOnlySlots.Table[slot - SceneOnlySlots.First];

    private nint Factory(string symbol)
    {
        foreach (SeamRegistry.Replacement r in seam.Replacements) if (r.Symbol == symbol) return r.Handler;
        throw new InvalidOperationException($"the seam no longer answers {symbol}");
    }

    private static byte[] Z(string s) => Encoding.UTF8.GetBytes(s + "\0");
    private static Vec3 V(Vector3 v) => new() { X = v.X, Y = v.Y, Z = v.Z };

    internal DbId NewObject(string model)
    {
        fixed (byte* m = Z(model))
        {
            nint shell = ((delegate* unmanaged<nint, nint, nint, nint>)Factory(SymbolMap.NewCAurObject))((nint)m, 0, 0);
            return shell == 0 ? default : Facade.Object(shell, SeamSlot.Unnamed);
        }
    }

    internal DbId NewText(int lines)
    {
        nint text = ((delegate* unmanaged<int, nint>)Factory(SymbolMap.NewCAurString))(lines);
        return text == 0 ? default : Facade.Object(text, SeamSlot.Unnamed);
    }

    internal DbId NewScene(string name)
    {
        fixed (byte* n = Z(name))
        {
            nint shell = SceneFns.NewSceneSlot(n);
            return shell == 0 ? default : Facade.SceneId(shell);
        }
    }

    internal DbId NewCamera(string name)
    {
        fixed (byte* n = Z(name))
        {
            nint shell = SceneFns.NewCameraSlot(n);
            if (shell == 0) return default;
            for (int i = 1; i < SceneDb.Cameras.High; i++)
                if (SceneDb.Cameras.LiveAt(i) && SceneDb.CamFacade[i] == shell) return SceneDb.Cameras.IdAt(i);
            return default;
        }
    }

    internal void Gob(int slot, nint self) => ((delegate* unmanaged<nint, void>)GobAt(slot))(self);
    internal void GobInt(int slot, nint self, int v) => ((delegate* unmanaged<nint, int, void>)GobAt(slot))(self, v);
    internal void GobByte(int slot, nint self, byte v) => ((delegate* unmanaged<nint, byte, void>)GobAt(slot))(self, v);
    internal void Destroy(nint self) => Gob(1, self);

    internal void SetPosition(nint self, Vector3 at)
    {
        EVec v = EVec.From(at), sret;
        if (_win) ((delegate* unmanaged<nint, nint, EVec, nint>)GobAt(23))(self, (nint)(&sret), v);
        else ((delegate* unmanaged<nint, EVec, EVec>)GobAt(23))(self, v);
    }

    internal void SetOrientation(nint self, Quaternion q)
    {
        EQuat v = EQuat.From(q), sret;
        if (_win) ((delegate* unmanaged<nint, nint, EQuat, nint>)GobAt(24))(self, (nint)(&sret), v);
        else ((delegate* unmanaged<nint, EQuat, EQuat>)GobAt(24))(self, v);
    }

    internal void Scale(nint self, float scale, int channel) => ((delegate* unmanaged<nint, float, int, byte>)GobAt(55))(self, scale, channel);
    internal void Tint(nint self, Vector3 c, float a) => ((delegate* unmanaged<nint, EVec, float, int, void>)GobAt(48))(self, EVec.From(c), a, 1);
    internal void Illuminate(nint self, Vector3 c) => ((delegate* unmanaged<nint, EVec, int, void>)GobAt(49))(self, EVec.From(c), 1);
    internal void Wind(nint self, bool on, float strength) => ((delegate* unmanaged<nint, byte, float, void>)GobAt(56))(self, on ? (byte)1 : (byte)0, strength);
    internal void SetAlpha(nint self, float a) => SceneFns.SetAlphaSlot(self, a);

    internal int Gate(nint self, string node, bool on)
    {
        fixed (byte* n = Z(node)) return ((delegate* unmanaged<nint, nint, int, byte>)GobAt(47))(self, (nint)n, on ? 1 : 0);
    }

    internal int Append(DbId to, string model, string node)
    {
        fixed (byte* m = Z(model), n = Z(node)) return ((delegate* unmanaged<nint, nint, nint, int>)GobAt(45))(Facade.ObjectShell(to), (nint)m, (nint)n);
    }

    internal int Amputate(DbId from, string node)
    {
        fixed (byte* n = Z(node)) return ((delegate* unmanaged<nint, nint, int>)GobAt(46))(Facade.ObjectShell(from), (nint)n);
    }

    /// <summary>A behaviour of the game's own put on an object, 0 to take it away.</summary>
    internal void Behave(nint self, nint behaviour) => ((delegate* unmanaged<nint, nint, void>)GobAt(22))(self, behaviour);

    internal bool Listen(nint self, string to, delegate* unmanaged<nint, nint, nint, void> heard)
    {
        fixed (byte* n = Z(to)) return ((delegate* unmanaged<nint, nint, nint, nint, nint>)GobAt(11))(self, (nint)heard, (nint)n, 0) != 0;
    }

    /// <summary>A part placed in the world, or in its parent with <paramref name="local"/>.</summary>
    internal int PlacePart(nint self, string node, Vector3 at, Quaternion q, bool local)
    {
        fixed (byte* n = Z(node)) return ((delegate* unmanaged<nint, nint, EVec, EQuat, int>)GobAt(local ? 41 : 39))(self, (nint)n, EVec.From(at), EQuat.From(q));
    }

    internal bool PartAt(nint self, string node, out Vector3 at, out Quaternion q)
    {
        EVec v = default;
        EQuat r = default;
        int found;
        fixed (byte* n = Z(node)) found = ((delegate* unmanaged<nint, nint, EVec*, EQuat*, int>)GobAt(40))(self, (nint)n, &v, &r);
        (at, q) = (v.V, r.Q);
        return found != 0;
    }

    internal bool Attach(DbId rider, DbId to, string node, int mode)
    {
        fixed (byte* n = Z(node)) return ((delegate* unmanaged<nint, nint, nint, int, nint>)GobAt(20))(Facade.ObjectShell(rider), Facade.ObjectShell(to), (nint)n, mode) != 0;
    }

    internal void Scene(int slot, nint s) => ((delegate* unmanaged<nint, void>)SceneSlot(slot))(s);
    internal void SceneOf(int slot, nint s, nint obj) => ((delegate* unmanaged<nint, nint, void>)SceneSlot(slot))(s, obj);
    internal void SceneAt(int slot, nint s, nint obj, nint anchor) => ((delegate* unmanaged<nint, nint, nint, void>)SceneSlot(slot))(s, obj, anchor);
    internal void DestroyScene(nint s) => Scene(1, s);
    internal void InitGrid(nint s, int w, int h, int border) => ((delegate* unmanaged<nint, int, int, int, byte, float, void>)SceneSlot(6))(s, w, h, border, 0, 10f);
    internal void Highlight(nint s, nint obj, Vector3 c) { Vec3 v = V(c); ((delegate* unmanaged<nint, nint, Vec3*, void>)SceneSlot(36))(s, obj, &v); }
    internal void Sky(nint s, nint a, nint b) => ((delegate* unmanaged<nint, nint, nint, nint, nint, void>)SceneSlot(43))(s, a, b, 0, 0);
    internal void SkyAlpha(nint s, float alpha, int mode) => ((delegate* unmanaged<nint, float, int, void>)SceneSlot(44))(s, alpha, mode);

    internal void Fog(nint s, float near, float far, Vector3 c)
    {
        Vec3 v = V(c);
        ((delegate* unmanaged<nint, float, float, void>)SceneSlot(18))(s, near, far);
        ((delegate* unmanaged<nint, Vec3*, void>)SceneSlot(21))(s, &v);
        Scene(20, s);
    }

    internal void At(int slot, nint s, Vector3 at) { Vec3 v = V(at); ((delegate* unmanaged<nint, Vec3*, void>)SceneSlot(slot))(s, &v); }

    internal nint SpawnTile(nint s, string model, Vector3 at, int turn, Quaternion? q = null)
    {
        Vec3 v = V(at);
        Quat r = q ?? Quaternion.Identity;
        fixed (byte* m = Z(model)) return ((delegate* unmanaged<nint, byte*, Vec3*, int, int, Quat*, nint>)SceneSlot(7))(s, m, &v, turn, 0, q == null ? null : &r);
    }

    internal DbId SpawnStatic(nint s, string model, Vector3 at, Quaternion q)
    {
        int had = SceneDb.Objects.Live;
        SpawnTile(s, model, at, 0, q);
        return SceneDb.Objects.Live == had ? default : TileBuild.StaticObject;
    }

    internal void TileColours(nint s, Vector3 at, Vector3 a, Vector3 b) { Vec3 v = V(at), x = V(a), y = V(b); ((delegate* unmanaged<nint, Vec3*, Vec3*, Vec3*, void>)SceneSlot(8))(s, &v, &x, &y); }
    internal void TileFlames(nint s, Vector3 at, nint a, nint b) { Vec3 v = V(at); ((delegate* unmanaged<nint, Vec3*, nint, nint, void>)SceneSlot(9))(s, &v, a, b); }

    internal void TileTexture(nint s, Vector3 at, string now, string was)
    {
        Vec3 v = V(at);
        fixed (byte* n = Z(now), w = Z(was)) ((delegate* unmanaged<nint, Vec3*, byte*, byte*, void>)SceneSlot(10))(s, &v, n, w);
    }
}
