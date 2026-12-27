using System;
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
    }
}
