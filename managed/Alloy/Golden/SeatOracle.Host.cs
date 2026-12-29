using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy;

internal static partial class RecipeOracle
{
    /// <summary>The rows of <see cref="SeatOracle"/>: its scenes on this oracle's host.</summary>
    internal static List<string> SeatRows(Checker check, ExtenderLog log, StringBuilder? said)
        => Script.SeatRows(check, log, said);

    private sealed partial class Script
    {
        internal static List<string> SeatRows(Checker check, ExtenderLog log, StringBuilder? said)
        {
            var s = new Script { _check = check, _log = log, _said = said };
            RunSeats(s.PlaySeats);
            return s._rows;
        }

        private Checker _check = null!;
        private ExtenderLog _log = null!;
        private StringBuilder? _said;
        /// <summary>The seats of the scene that runs, when it is one of <see cref="SeatOracle"/>'s.</summary>
        private AlloyRenderer.SeatsForCheck? _table;
        private DbId _world, _panel;
        /// <summary>A scene threw: what it borrowed may be anywhere, so nothing runs after it.</summary>
        private bool _stopped;

        private static void RunSeats(Action play)
        {
            // a row keeps what its last tenant was until another is made there, and a suite after this one counts by these two
            ObjFlag[] flags = SceneDb.ObjFlags.AsSpan().ToArray();
            DbId[] owners = SceneDb.PartObj.AsSpan().ToArray();
            try { play(); }
            finally { flags.CopyTo(SceneDb.ObjFlags.AsSpan()); owners.CopyTo(SceneDb.PartObj.AsSpan()); }
        }

        private void PlaySeats()
        {
            Seats("what a part is", Kinds);
            Seats("how it is laid over", SeatOverrides);
            Seats("one frame", OneFrame);
            Seats("runs handed on", RunsHandedOn);
            Seats("scenes", ScenesMove);
            Seats("a recipe under a seat", RecipesMove);
            Seats("a texture under a seat", TexturesMove);
            Seats("a content pair under a seat", PairsMove);
            Seats("a mesh late", MeshesLate, verts: 60);
            Seats("rows short", RowsShort);
            Seats("who casts", Casts);
            Seats("levels and bones", LevelsAndBones);
            Seats("bad ranges", BadRanges);
            Seats("edges", SeatEdges);
            Seats("no seat left", NoSeatLeft);
            Seats("too many waiting", TooManyWaiting, verts: 8);
            Seats("a grid by itself", GridAlone);
            Seats("a long session", LongSeats);
            Seats("the engine's script", EngineScript);
        }

        private void Seats(string name, Action play, int? verts = null, Func<AlloyRenderer.StageForCheck>? staged = null)
        {
            if (_stopped) return;
            _scene = name;
            _answers.Clear();
            nint scenes = SceneDb.Scenes.FreshForCheck();
            bool lit = Renderer.Light.V, casts = Shadows.FlipCollect.V;
            (Renderer.Light.V, Shadows.FlipCollect.V) = (true, false);
            try
            {
                using (_on = new Host(Say, verts))
                using (_table = new AlloyRenderer.SeatsForCheck())
                using (_stage = staged?.Invoke())
                {
                    _check.Expect(_table.Unclaimed.Count == 0, $"every column of a seat is recorded; nothing claims {string.Join(", ", _table.Unclaimed)}");
                    _world = MakeScene(true);
                    _panel = MakeScene(false);
                    play();
                    _stage?.Sound("at the end of the scene");
                    foreach (DbId id in Everything()) Gone(id);
                    Fold("everything gone");
                    _check.Expect(AlloyRenderer.LiveForCheck(0) == 0, $"{name}: no seat is left taken");
                    _stage?.Sound("with everything gone");
                    _stage?.Over();
                }
            }
            catch (Exception e) { _stopped = true; _check.Expect(false, $"the scene `{name}` stopped after `{_rows.LastOrDefault()?.Split('\t')[1]}`: {e}"); }
            finally
            {
                (_table, _stage) = (null, null);
                SceneDb.Scenes.PutBackForCheck(scenes);
                (Renderer.Light.V, Shadows.FlipCollect.V) = (lit, casts);
            }
        }

        private static IEnumerable<DbId> Everything()
        {
            var all = new List<DbId>();
            for (int o = 1; o < SceneDb.Objects.High; o++) if (SceneDb.Objects.LiveAt(o)) all.Add(SceneDb.Objects.IdAt(o));
            return all;
        }

        private static DbId MakeScene(bool world)
        {
            DbId id = SceneDb.Scenes.Alloc();
            SceneDb.SceneIsWorld[id.Index] = world;
            return id;
        }

        private void SeatRow(string key, string answers)
        {
            AlloyRenderer.SeatsForCheck t = _table!;
            _rows.Add($"answers\t{key}\t{answers}");
            Row("seats", t.Seats());
            Row("columns", t.Columns(_said, key));
            Row("chains", t.Chains());
            Row("books", t.Books());
            Row("marked", t.Marked());
            Row("inputs", Inputs());
            Row("order", t.Order());
            Row("grids", t.Grids());
            void Row(string kind, string what)
            {
                if (what != "-" && _said_was.GetValueOrDefault(kind) != what) _rows.Add($"{kind}\t{key}\t{what}");
                _said_was[kind] = what;
            }
        }

        private readonly Dictionary<string, string> _said_was = new(StringComparer.Ordinal);

        /// <summary>The lists the fold files a part or an object into beside its seat, in their order.</summary>
        private static string Inputs()
            => $"lights {AlloyRenderer.SeatsForCheck.List([.. Enumerable.Range(0, DbInputs.LightCount).Select(DbInputs.LightPart)])}, emitters {AlloyRenderer.SeatsForCheck.List(DbInputs.EmitterParts)}, "
             + $"panels {string.Join(" | ", Enumerable.Range(1, Math.Max(0, SceneDb.Scenes.High - 1)).Select(s => AlloyRenderer.SeatsForCheck.List(DbGui.ListedForCheck(s))))}";

        // ---- a frame ----

        /// <summary>A frame as the publisher runs it, with no picture after it: textures and materials that landed, the pumps
        /// and the fold, then the dirty lists taken.</summary>
        private void Fold(string name)
        {
            _on.Tex.Clock.Step(50);
            if (_puffs is not { Late: true }) _on.Tex.Work();
            TexRegistry.Drain(); TexRegistry.Tick();
            MtrFeed.Pump();
            _rig?.Begin(); _puffs?.Begin();
            FoldOnly();
            _rig?.Pass(); _puffs?.Pass();
            if (_draws != null) _draws.Pass(); else _stage?.Pass();
            _bakes?.Flush();
            Step(name);
            FrameGoes();
        }

        /// <summary>The frame's edge: what it let go waits for the frame that may still draw it, which is done a frame later.</summary>
        private void FrameGoes()
        {
            ContentTable.Upload();
            MeshArena.FrameEdgeForCheck();
            _on.Arena.Gpu.Submit();
            _on.Arena.Gpu.Pass(_on.Arena.Gpu.Submitted - 1);
        }

        private void Folds(string name, int n) { for (int k = 1; k <= n; k++) Fold(n == 1 ? name : $"{name}, frame {k}"); }

        private void FoldOnly()
        {
            if (_asTheGame) _stage?.Begin();
            int recycled = DbFeed.Recycled, bad = DbFeed.BadRange, leaked = DbFeed.LeakedJoins, bare = DbFeed.NoRecipe, over = DbFeed.RetryOverflow;
            int wrote = DbFeed.FoldForCheck();
            SceneDb.Objects.TakeDirty();
            SceneDb.Parts.TakeDirty();
            SceneDb.Scenes.TakeDirty();
            Say($"wrote {wrote}: seated {DbFeed.LastSeated} released {DbFeed.LastReleased} rewritten {DbFeed.LastRewritten}");
            Count("recycled", DbFeed.Recycled - recycled);
            Count("bad ranges", DbFeed.BadRange - bad);
            Count("re-init releases", DbFeed.LeakedJoins - leaked);
            Count("without a model", DbFeed.NoRecipe - bare);
            Count("waiting", DbFeed.Retrying);
            Count("too many to wait", DbFeed.RetryOverflow - over);
            Count("static parts", DbFeed.StaticPartsLastFrame);
            void Count(string what, int n) { if (n != 0) Say($"{what} {n}"); }
        }

        // ---- objects ----

        private const ObjFlag Still = ObjFlag.Static, TileOf = ObjFlag.Static | ObjFlag.Tile;

        /// <summary>An object with <paramref name="m"/>'s tree at <paramref name="at"/>, as the seam's calls leave one.</summary>
        private DbId Thing(ModelDef m, Vector3 at, ObjFlag flags = ObjFlag.None, DbId? scene = null)
        {
            DbId id = SceneDb.Objects.Alloc();
            int o = id.Index;
            DbFeed.InitObject(o);
            SceneDb.ObjPltRow.AsSpan(o * SceneDb.PltLayers, SceneDb.PltLayers).Clear();   // a new object keeps its row's palette rows
            SceneDb.ObjModel[o] = m;
            SceneDb.ObjScene[o] = scene ?? _world;
            SceneDb.ObjFlags[o] = flags;
            PartTree.Build(id, m);
            Place(id, at);
            return id;
        }

        private static IEnumerable<int> PartsOf(DbId id) => Enumerable.Range(SceneDb.ObjPartFirst[id.Index], SceneDb.ObjPartCount[id.Index]);
        private static int PartOf(DbId id, int k = 1) => SceneDb.ObjPartFirst[id.Index] + k;

        /// <summary>The transform step's writes: the object's sphere and each part's world matrix, marked as it marks them.</summary>
        private static void Place(DbId id, Vector3 at, float radius = 1.5f)
        {
            int o = id.Index;
            SceneDb.ObjPos[o] = at;
            SceneDb.ObjWorld[o] = Matrix4x4.CreateTranslation(at);
            SceneDb.ObjSphere[o] = new Vector4(at, radius);
            foreach (int p in PartsOf(id))
            {
                SceneDb.PartWorld[p] = Matrix4x4.CreateTranslation(at);
                if ((SceneDb.ObjFlags[o] & ObjFlag.Static) != 0) SceneDb.Parts.Mark(p, Dirty.Xform);
            }
            SceneDb.Touch(id, Dirty.Xform);
        }

        /// <summary>Destroyed as the seam destroys one: its parts put back first, so their seats go before the fold.</summary>
        private static void Gone(DbId id) { if (SceneDb.Objects.Valid(id)) { PartTree.Free(id); SceneDb.Objects.Free(id); } }

        /// <summary>Destroyed with its parts' rows given up as they are, so that the fold is who releases their seats.</summary>
        private static void Dropped(DbId id)
        {
            foreach (int p in PartsOf(id))
            {
                if (SceneDb.PartMesh[p] >= 0) { MeshArena.Release(SceneDb.PartMesh[p]); SceneDb.PartMesh[p] = -1; }
                DrawRecipe.Assign(p, -1);
            }
            SceneDb.Parts.FreeRange(SceneDb.ObjPartFirst[id.Index]);
            SceneDb.Objects.Free(id);
        }
    }
}
