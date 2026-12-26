using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The script behind <see cref="SceneOracle"/>: what a session does to the scene database, in a few hundred engine
/// calls. Scenes, objects, tiles, cameras and texts come, change, move, fade and go; indices and names are used again;
/// textures and materials change under them; the tables fill, wrap and empty. Each step records what the calls answered, the
/// tables' books, and which columns moved.</summary>
internal sealed unsafe partial class SceneFeedScript
{
    private readonly SceneTables _db;
    private readonly SceneSlotsByHand _call;
    private readonly StandInFiles _files;
    private readonly List<string> _rows = [];
    private readonly StringBuilder _answers = new();
    private Action<string>? _folded;

    private SceneFeedScript(SceneTables db, SceneSlotsByHand call, StandInFiles files) => (_db, _call, _files) = (db, call, files);

    /// <summary>One run over tables of its own, everything it borrows given back. With <paramref name="said"/>, every value a
    /// step moved is written there too; <paramref name="folded"/> is called after every fold, with the step's name.</summary>
    internal static List<string> Run(Checker check, ExtenderLog log, StringBuilder? said, Action<string>? folded = null)
    {
        using var session = new SceneSession(check, log);
        using var files = new StandInFiles();
        using var db = new SceneTables { Said = said };
        using IDisposable pieces = SceneDb.OwnPieceCountsForCheck();
        check.Expect(db.Unclaimed.Count == 0, $"every column of the scene database is recorded; no table claims {string.Join(", ", db.Unclaimed)}");
        var script = new SceneFeedScript(db, session.Call, files) { _folded = folded };
        script.Files();
        try { script.Play(); }
        catch (Exception e) { check.Expect(false, $"the script stopped after `{script._rows.LastOrDefault()?.Split('\t')[1]}`: {e}"); }
        finally { script.Leave(); }
        return script._rows;
    }

    internal static string Id(DbId id) => id.IsNull ? "null" : $"{id.Index}.{id.Gen}";

    // ---- the record ----

    /// <summary>Something a call answered, on the next step's row.</summary>
    private void Say(string what) => _answers.Append(_answers.Length == 0 ? "" : ", ").Append(what);

    private void Step(string name)
    {
        _rows.Add($"answers\t{name}\t{(_answers.Length == 0 ? "-" : _answers)}");
        _answers.Clear();
        _rows.Add($"tables\t{name}\t{_db.Books()}");
        _rows.Add($"columns\t{name}\t{_db.Moved(name)}");
    }

    /// <summary>A frame boundary after what <paramref name="name"/> did: the fold, then the dirty lists taken, in the
    /// publisher's order.</summary>
    private void Frame(string name)
    {
        int recycled = DbFeed.Recycled, bad = DbFeed.BadRange, leaked = DbFeed.LeakedJoins, bare = DbFeed.NoRecipe;
        int wrote = DbFeed.FoldForCheck();
        SceneDb.Objects.TakeDirty();
        SceneDb.Parts.TakeDirty();
        SceneDb.Scenes.TakeDirty();
        SceneDb.Cameras.TakeDirty();
        Say($"wrote {wrote}: seated {DbFeed.LastSeated} released {DbFeed.LastReleased} rewritten {DbFeed.LastRewritten}");
        Count("recycled", DbFeed.Recycled - recycled);
        Count("bad ranges", DbFeed.BadRange - bad);
        Count("re-init releases", DbFeed.LeakedJoins - leaked);
        Count("without a model", DbFeed.NoRecipe - bare);
        Count("waiting", DbFeed.Retrying);
        Say(_db.Holds());
        Say($"grid {DbGrid.Filed} filed {DbGrid.Movers} movers {DbGrid.Unboxed} unboxed");
        Step(name + ", folded");
        _folded?.Invoke(name);
        SeamShell.Frame();
        MeshArena.FrameEdgeForCheck();
    }

    private void Count(string what, int n) { if (n != 0) Say($"{what} {n}"); }

    /// <summary>What <paramref name="name"/> did, and the frame after it.</summary>
    private void Both(string name) { Step(name); Frame(name); }

    // ---- the calls ----

    private DbId Make(string model)
    {
        DbId id = _call.NewObject(model);
        Say($"{model} is {Id(id)}");
        return id;
    }

    /// <summary>A model made and put into <paramref name="scene"/> at <paramref name="at"/>, as the game's own two calls do.</summary>
    private DbId Put(string model, DbId scene, Vector3 at)
    {
        DbId id = Make(model);
        Join(id, scene);
        Move(id, at);
        return id;
    }

    private static void Join(DbId id, DbId scene)
        => ObjectSlots.JoinScene(id, Facade.ObjectShell(id), scene, SceneDb.Scenes.Valid(scene) ? SceneDb.SceneFacade[scene.Index] : 0);

    private void Move(DbId id, Vector3 at) => _call.SetPosition(Facade.ObjectShell(id), at);

    private void Destroy(DbId id) => _call.Destroy(Facade.ObjectShell(id));

    private DbId Scene(string name)
    {
        DbId id = _call.NewScene(name);
        Say($"\"{(name.Length > 20 ? name[..20] + "..." : name)}\" is {Id(id)} named \"{(id.IsNull ? "" : SceneDb.SceneName[id.Index])}\"");
        return id;
    }

    /// <summary>Every row the script's own scene, object and camera tables still hold, given back whatever stopped it.</summary>
    private void Leave()
    {
        TileBuild.ResetAll();
        for (int i = 1; i < SceneDb.Cameras.High; i++) if (SceneDb.Cameras.LiveAt(i)) DbCamera.Destroy(SceneDb.Cameras.IdAt(i));
        for (int i = 1; i < SceneDb.Objects.High; i++)
        {
            if (!SceneDb.Objects.LiveAt(i)) continue;
            if (SceneDb.ObjKindOf[i] == ObjKind.Text) TextObjects.Destroy(SceneDb.Objects.IdAt(i));
            else ObjectSlots.DestroyRecord(SceneDb.Objects.IdAt(i));
        }
        for (int i = 1; i < SceneDb.Scenes.High; i++)
            if (SceneDb.Scenes.LiveAt(i)) { SceneDb.SceneIsWorld[i] = false; DbScene.Destroy(SceneDb.Scenes.IdAt(i)); }
        DbFeed.FoldForCheck();
    }

    // ---- the content ----

    private const string LateMaterial = "sco_late";

    /// <summary>Every model of the script. Names that begin alike are one thing's levels or parts.</summary>
    internal static void Models(Dictionary<string, ModelDef> into)
    {
        void Add(ModelDef m, byte kind = 4) { m.Classification = kind; into[m.Name] = m; }
        Add(TileBuildCheck.MakeModel("sco_crate", TileBuildCheck.Quad("lid", 1, 0, "sco_wood", 0f, 0f, 1f, 1f, 1f), TileBuildCheck.Quad("side", 2, 0, "sco_iron", 0f, 0f, 1f, 1f, 0f)));
        Add(TileBuildCheck.MakeModel("sco_late_box", TileBuildCheck.Quad("front", 1, 0, LateMaterial, 0f, 0f, 1f, 1f, 0f)));
        NodeDef light = TileBuildCheck.Light("glow", 2, new Vector3(0f, 0f, 2f));
        var smoke = new NodeDef { Name = "smoke", Index = 3, Parent = 0, Kind = NodeKind.Emitter, Emitter = new EmitterDef { Update = "Fountain", Render = "Normal", Blend = "Normal", Texture = "sco_smoke", XGrid = 1, YGrid = 1 } };
        var flame = new NodeDef { Name = "flame", Index = 4, Parent = 0, Kind = NodeKind.Reference, Position = new Vector3(0f, 0f, 2.5f), Reference = new ReferenceDef { Model = "sco_flame", Reattachable = true } };
        Add(TileBuildCheck.MakeModel("sco_lamp", TileBuildCheck.Quad("post", 1, 0, "sco_iron", 0f, 0f, 0.25f, 0.25f, 0f), light, smoke, flame));
        Add(TileBuildCheck.MakeModel("sco_flame", TileBuildCheck.Quad("tongue", 1, 0, "sco_fire", 0f, 0f, 0.25f, 0.25f, 0f)));
        var hand = new NodeDef { Name = "rhand", Index = 2, Parent = 0, Kind = NodeKind.Dummy, Position = new Vector3(0.5f, 0f, 1f) };
        var neck = new NodeDef { Name = "neck", Index = 3, Parent = 0, Kind = NodeKind.Dummy, Position = new Vector3(0f, 0f, 1.75f) };
        Add(TileBuildCheck.MakeModel("sco_body", TileBuildCheck.Quad("torso", 1, 0, "sco_skin", 0f, 0f, 0.5f, 0.5f, 1f), hand, neck));
        Add(TileBuildCheck.MakeModel("sco_head", TileBuildCheck.Quad("face", 1, 0, "sco_skin", 0f, 0f, 0.25f, 0.25f, 0f)));
        Add(TileBuildCheck.MakeModel("sco_helm", TileBuildCheck.Quad("plate", 1, 0, "sco_iron", 0f, 0f, 0.25f, 0.25f, 0f)));
        Add(TileBuildCheck.MakeModel("sco_tree", TileBuildCheck.Quad("crown", 1, 0, "sco_leaf", 0f, 0f, 2f, 2f, 3f), TileBuildCheck.Quad("trunk", 2, 0, "sco_wood", 0f, 0f, 0.5f, 0.5f, 0f)));
        Add(TileBuildCheck.MakeModel("sco_tree1", TileBuildCheck.Quad("crown", 1, 0, "sco_leaf", 0f, 0f, 2f, 2f, 3f)));
        Add(TileBuildCheck.MakeModel("sco_tree2", TileBuildCheck.Quad("crown", 1, 0, "sco_bark", 0f, 0f, 2f, 2f, 3f)));
        foreach (int n in Sizes) Add(TileBuildCheck.MakeModel($"sco_row{n}", [.. Enumerable.Range(1, n - 1).Select(k => new NodeDef { Name = $"d{k}", Index = k, Parent = 0, Kind = NodeKind.Dummy })]));
        Add(TileBuildCheck.TileModel(), HitTest.ClassTile);
        Add(TileBuildCheck.FlatTileModel(), HitTest.ClassTile);
    }

    /// <summary>Part counts on both sides of a size class of the part table.</summary>
    private static readonly int[] Sizes = [2, 3, 4, 5, 8, 9, 17];

    /// <summary>The model whose resource is there and cannot be read.</summary>
    internal const string Unreadable = "sco_torn";

    private void Files()
    {
        _files.Put("sco_tree", ObjectFns.LodResType, "sco_tree\n20 sco_tree1\n40 sco_tree2\n");
        _files.Put("sco_iron", StandInFiles.Mtr, "texture0 sco_iron_d\nparameter float Specularity 0.5\n");
        _files.Put("sco_leaf", StandInFiles.Txi, "blending punchthrough\n");
    }
}
