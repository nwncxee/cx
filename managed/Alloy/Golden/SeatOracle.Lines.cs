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
            RunSeats(() =>
            {
                s.Seats("a frame that throws", s.FramesThatThrow);
                s.Seats("the last line throws", s.LastLineThrows, verts: 60);
                s.Seats("what goes with a tenant", s.TenantsGo);
                s.Seats("what is asked again", s.AskedAgain);
                s.Seats("what the audit says", s.AuditSpeaks);
            });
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

            DbId brief = Thing(two, new Vector3(35, 10, 0));
            Goes();
            Wears(bad, -1); SceneDb.TouchPart(PartOf(brief), Dirty.Material);
            Breaks(torn);
            Gone(brief);
            Goes();
            _check.Expect(SeatTable.Now.Live == PartsOf(x).Concat(PartsOf(y)).Concat(PartsOf(t)).Count(static p => SlotOf(p) >= 0),
                          "a part that has gone since is not staged in a seat it no longer has");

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

        /// <summary>Every mark is taken and only the last line throws, but one before it found no geometry: nobody but the list knows that it
        /// waits, and the quiet frame after has to hear of it.</summary>
        private void LastLineThrows()
        {
            Picture("orc_o");
            ModelDef torn = Model("orc_torn", Quad("orc_o", 99f));
            DbId[] all = [.. Enumerable.Range(0, 14).Select(k => Thing(Model($"orc_v{k}", Quad("orc_o", k)), new Vector3(k * 4, 10, 0)))];
            DbId t = Thing(torn, new Vector3(30, 10, 0));
            Goes(); Goes();
            _check.Expect(DbFeed.Retrying == 0, $"fifteen meshes fit, and {DbFeed.Retrying} wait");
            Wears(PartOf(all[0]), DrawRecipe.Intern(Model("orc_more", Quad("orc_o", 50f)), 1, false)); Wears(PartOf(t), -1);
            Breaks(torn);
            _check.Expect((DbFeed.Retrying, SceneDb.Parts.DirtyCount) == (0, 0), "every mark is taken, and the fold has not heard of who waits");
            Goes();
            _check.Expect(DbFeed.Retrying == 1, $"{DbFeed.Retrying} wait: who found no geometry in a frame whose last line threw is asked again");
        }

        private void TenantsGo()
        {
            Picture("orc_o");
            ModelDef one = Model("orc_one", Quad("orc_o")), two = Model("orc_two", Quad("orc_o", 1f));
            DbId x = Thing(one, new Vector3(10, 10, 0), Still), y = Thing(two, new Vector3(20, 10, 0));
            Goes();
            int part = PartOf(x), slot = SlotOf(part), root = SceneDb.ObjPartFirst[y.Index];
            LightmapBake.RecordForCheck(slot);
            AlloyRenderer.DrawnForCheck(slot);
            Gone(x);
            _check.Expect(!LightmapBake.HasRecordForSelfCheck(slot), "the light baked for a part goes with it");
            int again = AlloyRenderer.DbSeat(root, SceneDb.PartRecipe[PartOf(y)]);
            _check.Expect(again == slot, $"the next has its seat ({again}, not {slot})");
            _check.Expect(AlloyRenderer.RecordForCheck(again) == (false, false, 0), $"and neither its record nor what it waited for ({AlloyRenderer.RecordForCheck(again)})");
            AlloyRenderer.DbRelease(root);
        }

        private void AskedAgain()
        {
            Picture("orc_o");
            ModelDef m = Model("orc_two", Quad("orc_o"), Quad("orc_o", 1f));
            DbId x = Thing(m, new Vector3(10, 10, 0)), y = Thing(m, new Vector3(20, 10, 0), Still), z = Thing(m, new Vector3(30, 10, 0), TileOf);
            Goes(); Goes();
            bool Shadows(DbId id) { _ = CasterPass.TakeInvalidateForCheck(); AlloyRenderer.DbRecipeChanged(PartOf(id)); return CasterPass.TakeInvalidateForCheck(); }
            _check.Expect(Shadows(y) && !Shadows(x), "a material that changes in place has the world's shadows baked again, under a still thing alone");

            bool Tiles() { int was = AlloyRenderer.StaticTileSetGen; AlloyRenderer.DbRecipeChanged(PartOf(z)); return AlloyRenderer.StaticTileSetGen != was; }
            _check.Expect(Tiles(), "a tile's part that changes moves the clock of the tiles");
            TileHlod.StandInForCheck(PartOf(z), true);
            _check.Expect(!Tiles(), "one that stands in for a block of them does not");
            TileHlod.StandInForCheck(PartOf(z), false);
            _check.Expect(Tiles(), "and does when it no longer stands in");

            int o = x.Index, first = SceneDb.ObjPartFirst[o], bad = DbFeed.BadRange;
            SceneDb.ObjPartFirst[o] = -5;
            _ = DbFeed.Visible(_world, AlloyRenderer.SeatsForCheck.Six(), 0f);
            SceneDb.ObjPartFirst[o] = first;
            _check.Expect(DbFeed.BadRange == bad + 1, $"a view that meets a bad run counts it ({DbFeed.BadRange - bad})");
        }

        /// <summary>The publisher's frames walk the seats, and the <c>/alloy</c> line names what they found.</summary>
        private void AuditSpeaks()
        {
            Picture("orc_o");
            ModelDef m = Model("orc_two", Quad("orc_o"), Quad("orc_o", 1f));
            DbId x = Thing(m, new Vector3(10, 10, 0));
            Goes();
            int part = PartOf(x), slot = SlotOf(part), recipe = SceneDb.PartRecipe[part];
            string sound = Audited();
            _check.Expect(sound.Length == 0, $"sound seats are not spoken of (`{sound}`)");
            SeatTable.NameForCheck(slot, part, recipe + 1);
            string named = Audited();
            SeatTable.NameForCheck(slot, part, recipe);
            _check.Expect(named == " | seats: seats out of order 1", $"a seat in another recipe's chain is named (`{named}`)");
            sound = Audited();
            _check.Expect(sound.Length == 0, $"and no more when it is right again (`{sound}`)");

            static string Audited()
            {
                Action<RenderSnapshot.Frame>? fold = RenderSnapshot.Fold;
                RenderSnapshot.Fold = null;
                try
                {
                    // two passes of 64 frames: the first may have begun before
                    for (int k = 0; k < 128; k++) { RenderSnapshot.Release(); RenderSnapshot.Publish(); }
                    RenderSnapshot.Release();
                }
                finally { RenderSnapshot.Fold = fold; }
                string all = SceneDb.TableStats();
                int at = all.IndexOf(" | seats:", StringComparison.Ordinal);
                return at < 0 ? "" : all[at..];
            }
        }
    }
}
