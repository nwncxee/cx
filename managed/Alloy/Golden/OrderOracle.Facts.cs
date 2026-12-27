using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The scenes of <see cref="OrderOracle.FactsSelfCheck"/>: nothing of them is recorded.</summary>
internal static partial class RecipeOracle
{
    internal static void OrderFacts(Checker check, ExtenderLog log) => Script.OrderFacts(check, log);

    private sealed partial class Script
    {
        internal static void OrderFacts(Checker check, ExtenderLog log)
        {
            var s = new Script { _check = check, _log = log, _by = AlloyRenderer.StagedBy.Main, _asTheGame = true };
            RunSeats(() =>
            {
                s.Draws("a picture goes from under a kept bucket", s.KeptNameRetired);
                s.Draws("a mover whose line comes late", s.LateMover);
                s.Draws("a frame that throws, and nothing after", s.LateAlone);
                s.Draws("a worker wakes behind the cut", s.WakesBehindTheCut, verts: 20);
            });
        }

        /// <summary>The bucket was culled here and the camera stands, so that nothing but the name speaks against drawing it once more.</summary>
        private void KeptNameRetired()
        {
            Picture("orc_o"); Picture("orc_two");
            ModelDef m = Model("orc_m", Quad("orc_o"), Quad("orc_two", 1f));
            DbId[] all = [.. Enumerable.Range(0, 5).Select(k => Thing(m, new Vector3(10 + k * 8, 10, 0), Still))];
            Renderer.Cull.SetTransient(0);
            Folds("five stand", 6);
            _check.Expect(_draws!.Path == "replayed", $"what stands is replayed, not {_draws.Path}");
            AlloyRenderer.NoteOwnedNameRetired(AlloyRenderer.DiffuseForCheck(SlotOf(PartOf(all[1]))));
            Fold("a name is retired");
            _check.Expect(_draws.Path == "kept anew", $"a bucket with a retired name is made anew, not {_draws.Path}");
            Renderer.Cull.SetTransient(2);
        }

        /// <summary>A line throws, the frame is drawn all the same, and the lines behind it are done with the next. The seats were given out
        /// ahead of all of them.</summary>
        private void LateMover()
        {
            Picture("orc_o");
            ModelDef two = Model("orc_two", Quad("orc_o"), Quad("orc_o", 1f)), torn = Model("orc_torn", Quad("orc_o", 2f));
            int other = DrawRecipe.Intern(Model("orc_other", Quad("orc_o", 3f)), 1, false);
            DbId Dressed(ModelDef m, Vector3 at) { DbId id = Thing(m, at); foreach (int p in PartsOf(id)) DrawRecipe.Assign(p, other); return id; }
            Thing(two, new Vector3(20, 10, 0)); Folds("two that move", 3);
            Dressed(torn, new Vector3(40, 10, 0));
            DbId late = Dressed(two, new Vector3(30, 10, 0));
            Breaks(torn);
            int slot = SlotOf(PartOf(late));
            _check.Expect(slot >= 0 && AlloyRenderer.WrittenForCheck(slot) < 0, "it has its seat, and nothing is written there");
            _draws!.Pass(); FrameGoes();
            _check.Expect(!_draws.Draws(slot), "an empty seat is drawn");
            Thing(two, new Vector3(25, 10, 0));
            Fold("the lines that were left, and another comes");
            _check.Expect(AlloyRenderer.WrittenForCheck(slot) == PartOf(late) && _draws.Draws(slot), $"seat {slot} is written and not drawn");
        }

        /// <summary>As before, but nobody comes or goes afterwards: what is written late says so itself. What stands is found where it stands,
        /// not by a box it had before it was written.</summary>
        private void LateAlone()
        {
            Picture("orc_o");
            ModelDef two = Model("orc_two", Quad("orc_o"), Quad("orc_o", 1f)), torn = Model("orc_torn", Quad("orc_o", 2f));
            int other = DrawRecipe.Intern(Model("orc_other", Quad("orc_o", 3f)), 1, false);
            DbId Dressed(ModelDef m, Vector3 at, ObjFlag of) { DbId id = Thing(m, at, of); foreach (int p in PartsOf(id)) DrawRecipe.Assign(p, other); return id; }
            Thing(two, new Vector3(20, 10, 0)); Thing(two, new Vector3(24, 10, 0), Still); Folds("one that moves and one that stands", 3);
            Dressed(torn, new Vector3(40, 10, 0), ObjFlag.None);
            DbId moves = Dressed(two, new Vector3(30, 10, 0), ObjFlag.None), stands = Dressed(two, new Vector3(34, 10, 0), Still);
            Breaks(torn);
            _draws!.Pass(); FrameGoes();
            Fold("the lines that were left");
            _check.Expect(_draws.Draws(SlotOf(PartOf(moves))), "the one that moves is not drawn");
            _check.Expect(_draws.Batched(SlotOf(PartOf(stands))), "the one that stands is not drawn");
            _check.Expect(OrderTable.Now.Boxless == 0, $"{OrderTable.Now.Boxless} that stand are filed nowhere");
        }

        /// <summary>The stage waits for a worker that hangs no longer than it may, and the pass goes on without it. That worker may write when
        /// the pass is cut already: every part is drawn by its own seat all the same, once, and nothing throws. When the worker is out the
        /// frame is what it was. Oracle: the verdicts of the stage, and the batches before.</summary>
        private void WakesBehindTheCut()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            // five meshes have room, and the solid ones, which are first in every pass, are refused
            ModelDef[] all = [.. Enumerable.Range(0, 8).Select(k => Model($"orc_v{k}", Quad(k > 4 ? "orc_o" : k % 2 == 0 ? "orc_c" : "orc_b", k)))];
            foreach (ObjFlag of in (ObjFlag[])[Still, ObjFlag.None])
                for (int k = 0; k < all.Length; k++) Thing(all[k], new Vector3(20 + k * 2, of == Still ? 10 : 14, 0), of);
            var paths = new HashSet<string>();
            AlloyRenderer.OrderForCheck.View world = World;
            foreach ((string how, int cull, float turn) in ((string, int, float)[])[("a kept area", 2, 0f), ("in view, and the camera stands", 0, 0f), ("in view, and it turns", 0, 0.5f)])
            {
                Renderer.Cull.SetTransient(cull);
                From(world.Eye, world.At);
                Folds(how, 4);
                string before = _draws!.Said();
                _draws.Haunted = true;
                for (int k = 0; k < 4; k++)
                {
                    if (k == 1) StagePool.LeftForCheck();   // or nothing would be made anew that is kept
                    From(world.Eye, world.At + new Vector3(turn * k, 0, 0));
                    FoldOnly(); _draws.Pass(); FrameGoes();
                    paths.Add(_draws.Path);
                }
                _draws.Haunted = false;
                StagePool.LeftForCheck();
                From(world.Eye, world.At);
                Fold($"{how}, and the worker is out"); Folds($"{how}, and it goes on", 3);
                string after = _draws.Said();
                _check.Expect(before == after, $"{how}: the frame is `{after}` when the worker is out, and was `{before}`");
            }
            Renderer.Cull.SetTransient(2);
            _check.Expect(paths.SetEquals(["whole", "kept anew", "replayed"]), $"a worker woke in passes that were {string.Join(", ", paths)}");
        }
    }
}
