using System;
using System.Linq;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;

namespace CX.Alloy;

internal static partial class RecipeOracle
{
    /// <summary>The scenes of <see cref="SeatOracle.LinesSelfCheck"/>.</summary>
    internal static void SeatLines(Checker check, ExtenderLog log) => Script.SeatLines(check, log);

    private sealed partial class Script
    {
        internal static void SeatLines(Checker check, ExtenderLog log)
        {
            var s = new Script { _check = check, _log = log };
            RunSeats(() => s.Seats("a frame that throws", FramesThatThrow));
            void FramesThatThrow() => s.FramesThatThrow();
        }

        private static int SlotOf(int part) => SceneDb.PartSlot[part];
        private static void Wears(int part, int recipe) { DrawRecipe.Assign(part, recipe); SceneDb.TouchPart(part, Dirty.Material); }

        /// <summary>A frame of the publisher's without a row of the record.</summary>
        private void Goes() { FoldOnly(); FrameGoes(); _answers.Clear(); }

        /// <summary>A frame in which every line that asks <paramref name="torn"/> for a node throws. What it had left to do is done by the
        /// next, over whatever the scene has become in between.</summary>
        private void Breaks(ModelDef torn)
        {
            NodeDef[] had = torn.Nodes;
            torn.Nodes = null!;
            bool threw = false;
            try { FoldOnly(); }
            catch (NullReferenceException) { threw = true; }
            finally { torn.Nodes = had; _answers.Clear(); }
            _check.Expect(threw, "a frame that asks a model without nodes for one throws");
        }

        private void FramesThatThrow()
        {
            Picture("orc_o");
            ModelDef two = Model("orc_two", Quad("orc_o"), Quad("orc_o", 1f)), torn = Model("orc_torn", Quad("orc_o", 2f));
            int other = DrawRecipe.Intern(Model("orc_other", Quad("orc_o", 3f)), 1, false);
            DbId x = Thing(two, new Vector3(10, 10, 0)), y = Thing(two, new Vector3(20, 10, 0)), t = Thing(torn, new Vector3(30, 10, 0));
            Goes(); Goes();
            int early = PartOf(x), late = PartOf(y), bad = PartOf(t);

            // The walk stops before `late`, since the line of `bad` reads seats. `early` is behind it by then.
            SceneDb.TouchPart(early, Dirty.Material); Wears(bad, -1); Wears(late, other);
            Breaks(torn);
            _check.Expect(AlloyRenderer._oDbRecipe[SlotOf(late)] != other, "the frame broke off between two pieces");
            Wears(early, other);
            Goes();
            _check.Expect(AlloyRenderer._oDbRecipe[SlotOf(early)] == other, "a part marked again after its frame broke off draws what it wears now");
            _check.Expect(AlloyRenderer._oDbRecipe[SlotOf(late)] == other, "and so does one that the frame had not come to");

            // Every mark is seen and taken when this one throws: what is behind the line is on no list but the fold's.
            Wears(bad, -1); MaterialParams.Set(y, "Specularity", "0.5", "", null);
            _ = AlloyRenderer.DbHlodFacts(SlotOf(late), out _, out _, out _, out _, out _, out _, out _, out _, out _, out _, out _, out _, out _, out ParamRow was, out _);
            Breaks(torn);
            Goes();
            _ = AlloyRenderer.DbHlodFacts(SlotOf(late), out _, out _, out _, out _, out _, out _, out _, out _, out _, out _, out _, out _, out _, out ParamRow now, out _);
            _check.Expect(!was.Equals(now), "a line behind the one that threw is done with the next frame");

            // parts that come with a recipe are seated by the walk itself, so their lines are left when the first throws
            DbId Dressed(ModelDef m, Vector3 at) { DbId id = Thing(m, at); foreach (int p in PartsOf(id)) DrawRecipe.Assign(p, other); return id; }
            DbId first = Dressed(torn, new Vector3(40, 10, 0)), goes = Dressed(two, new Vector3(50, 10, 0));
            Breaks(torn);
            int[] slots = [.. PartsOf(goes).Select(SlotOf)];
            _check.Expect(slots.All(static s => s >= 0 && AlloyRenderer.WrittenForCheck(s) < 0), "the table is ahead of the columns after a frame that threw");
            Gone(goes);
            Goes();
            _check.Expect(slots.All(static s => AlloyRenderer.WrittenForCheck(s) < 0), "a seat whose part has gone since is not written for it");

            // One leaves its seat, the line of it is left, and somebody is seated there by hand, as the stand-ins of far tiles are.
            Gone(first);
            DbId leaves = Dressed(two, new Vector3(60, 10, 0));
            Goes();
            int[] freed = [.. PartsOf(leaves).Select(SlotOf)];
            foreach (int s in freed) LightmapBake.RecordForCheck(s);
            _ = Dressed(torn, new Vector3(40, 10, 0));
            SceneDb.ObjScene[leaves.Index] = _panel; SceneDb.Touch(leaves, Dirty.Tree);
            Breaks(torn);
            int hand = SceneDb.ObjPartFirst[y.Index], slot = AlloyRenderer.DbSeat(hand, other);
            _check.Expect(freed.Contains(slot), $"the seat {slot} that was given out is one of those left ({string.Join(' ', freed)})");
            _check.Expect(!LightmapBake.HasRecordForSelfCheck(slot), "nothing of the last tenant stays when his line comes later");
            Goes();
            _check.Expect(AlloyRenderer.WrittenForCheck(slot) == hand, "the line of who left does not empty the seat of who came");
            _check.Expect(freed.All(s => s == slot || AlloyRenderer.WrittenForCheck(s) < 0), "and the seat nobody took is emptied");
            AlloyRenderer.DbRelease(hand);
            MaterialParams.Forget(y);
        }
    }
}
