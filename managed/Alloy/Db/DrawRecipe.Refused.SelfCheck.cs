using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db
{

    internal static partial class DbSelfCheck
    {
        /// <summary>Found tests: a recipe whose texture the full table refused gets it once slots open. Oracles: hand-built
        /// models with a texture of their own per node, a table the checks fill and open themselves, the names of the textures
        /// each recipe ends with.</summary>
        [SelfCheckSuite(SuitePhase.AfterServices)]
        internal static void RefusedRecipesSelfCheck(ExtenderLog log)
        {
            if (EvictionSuite(log, "DbSelfCheck.RefusedRecipes.SelfCheck", RefusedBurst, RefusedWhileFull, RefusedThenReused, RefusedHoldsNoOldId, GoneModelIsLetGo))
                log.Info($"DbSelfCheck.RefusedRecipes: {RefusedNote}");
        }

        /// <summary>The node's recipes of <paramref name="m"/> without the texture they name: none, or another's.</summary>
        private static int White(ModelDef m)
        {
            int white = 0;
            for (int n = 1; n < m.Nodes.Length; n++)
            {
                int r = DrawRecipe.Intern(m, n, plan: false);
                if (r < 0 || TexRegistry.ResrefOf(DrawRecipe.Tex(r, 0)) != DrawRecipe.TexName(r, 0)) white++;
            }
            return white;
        }

        // Given a texture table full of idle models' textures
        // When an area of 2,560 textures never seen is asked for in one frame
        // Then what the table refused is there some frames later, nothing the area holds was let go for it, and the frames
        // after that ask for nothing
        private static void RefusedBurst(Checker check)
        {
            const int nodes = 32;
            RecipeFloor();
            var src = new ResidencySource();
            string[] idle = Models(src, "cx_rfi_m", TexRegistry.MaxSlots / nodes, nodes);
            string[] area = Models(src, "cx_rfa_m", 80, nodes);
            using TexRegistry.Quieted quiet = TexRegistry.Quiet();
            ModelCache.SetSource(src);
            try
            {
                DrawIdleUntil(idle, 0, 1024);
                for (int k = 0; k < 50; k++) DrawRecipe.Pump();
                var parts = new ModelDef[area.Length];
                int white = 0;
                for (int i = 0; i < area.Length; i++) white += White(parts[i] = ModelCache.Acquire(area[i])!);
                var given = new List<TexId>();
                foreach (ModelDef m in parts)
                    for (int n = 1; n < m.Nodes.Length; n++)
                        if (DrawRecipe.Tex(DrawRecipe.Intern(m, n, plan: false), 0) is { IsNull: false } id) given.Add(id);
                check.Expect(white > 1000 && DrawRecipe.AwaitingTextures == white,
                             $"burst: {white} of {area.Length * nodes} textures refused and {DrawRecipe.AwaitingTextures} waiting; the table was to refuse over 1,000 of them");

                int frames = 0;
                long worst = 0;
                for (; frames < 200 && DrawRecipe.AwaitingTextures > 0; frames++)
                {
                    long t = Stopwatch.GetTimestamp();
                    DrawRecipe.Pump();
                    worst = Math.Max(worst, Stopwatch.GetTimestamp() - t);
                }
                int still = 0;
                foreach (ModelDef m in parts) still += White(m);
                check.Expect(still == 0 && frames <= 64, $"burst: {still} of {white} refused textures still missing after {frames} frames");
                check.Expect(given.TrueForAll(TexRegistry.Valid), "burst: a texture the area held was let go to make room for a refused one");

                (long looked, long asked) = DrawRecipe.RefusedWorkForCheck;
                for (int k = 0; k < 20; k++) DrawRecipe.Pump();
                AllocMark before = AllocMark.Start();
                for (int k = 0; k < 20; k++) DrawRecipe.Pump();
                long bytes = before.Delta();
                check.Expect(DrawRecipe.RefusedWorkForCheck == (looked, asked) && bytes == 0,
                             $"burst: with nothing refused, 40 frames looked {DrawRecipe.RefusedWorkForCheck.Looked - looked} times and allocated {bytes} bytes");
                RefusedNote = $"{white} refused, all there after {frames} frames, the longest {Stopwatch.GetElapsedTime(0, worst).TotalMilliseconds:F1} ms";
            }
            finally { EndEviction([.. TexturesOf(idle, nodes), .. TexturesOf(area, nodes)]); }
        }

        // Given a table full of textures in use
        // When a model's textures are refused
        // Then no frame asks the table for them, lets a texture go or allocates, and each slot that opens fills one
        private static void RefusedWhileFull(Checker check)
        {
            RecipeFloor();
            var src = new ResidencySource();
            string[] names = Models(src, "cx_rff_m", 1, 4);
            ModelCache.SetSource(src);
            var table = new TexRegistry.FullTable();
            try
            {
                ModelDef m = ModelCache.Acquire(names[0])!;
                int white = White(m);
                long asked = DrawRecipe.RefusedWorkForCheck.Asked;
                int held = table.Held();
                for (int k = 0; k < 4; k++) DrawRecipe.Pump();
                AllocMark before = AllocMark.Start();
                long t = Stopwatch.GetTimestamp();
                for (int k = 0; k < 100; k++) DrawRecipe.Pump();
                double us = Stopwatch.GetElapsedTime(t).TotalMicroseconds / 100;
                long bytes = before.Delta();
                check.Expect(white == 4 && DrawRecipe.AwaitingTextures == 4, $"full: {white} of 4 refused, {DrawRecipe.AwaitingTextures} waiting");
                check.Expect(DrawRecipe.RefusedWorkForCheck.Asked == asked && table.Held() == held && bytes == 0,
                             $"full: 104 frames asked {DrawRecipe.RefusedWorkForCheck.Asked - asked} times, let {held - table.Held()} textures go and allocated {bytes} bytes");
                var left = new List<int>();
                for (int k = 0; k < 4; k++)
                {
                    table.Open(1);
                    DrawRecipe.Pump();
                    left.Add(White(m));
                }
                check.Expect(left is [3, 2, 1, 0] && DrawRecipe.AwaitingTextures == 0,
                             $"full: four slots opened in turn left {string.Join(", ", left)} parts without their texture");
                RefusedNote += $"; a frame that waits on a table that stays full takes {us:F0} us";
            }
            finally { ModelCache.SetSource(null); table.Dispose(); EndEviction(TexturesOf(names, 4)); }
            check.Expect(table.GaveBack, "full: a texture of the check still holds a slot");
        }

        // Given a refused recipe whose model goes before a slot opens
        // When another model takes its place in the recipe table and is refused too
        // Then the one that went is asked for no more, and the new one gets its own textures
        private static void RefusedThenReused(Checker check)
        {
            RecipeFloor();
            var src = new ResidencySource();
            string[] gone = Models(src, "cx_rfg_m", 1, 4), next = Models(src, "cx_rfn_m", 1, 4);
            ModelCache.SetSource(src);
            var table = new TexRegistry.FullTable();
            try
            {
                ModelDef m = ModelCache.Acquire(gone[0])!;
                var was = new List<int>();
                for (int n = 1; n < m.Nodes.Length; n++) was.Add(DrawRecipe.Intern(m, n, plan: false));
                ModelCache.Release(m);
                ModelCache.EvictLeastRecent();
                check.Expect(DrawRecipe.AwaitingTextures == 0, $"reused: {DrawRecipe.AwaitingTextures} recipes of a model that went still wait");
                for (int k = 0; k < 4; k++) DrawRecipe.Pump();
                ModelDef fresh = ModelCache.Acquire(next[0])!;
                int white = White(fresh), same = 0;
                for (int n = 1; n < fresh.Nodes.Length; n++) if (was.Contains(DrawRecipe.Intern(fresh, n, plan: false))) same++;
                check.Expect(white == 4 && same > 0, $"reused: precondition: {white} of 4 refused, {same} on a slot the first model had");
                table.Open(8);
                DrawRecipe.Pump();
                check.Expect(White(fresh) == 0, $"reused: {White(fresh)} of 4 parts without their own texture once slots opened");
                int stray = 0;
                foreach (string t in TexturesOf(gone, 4)) stray += TexRegistry.RefsOf(t);
                check.Expect(stray == 0, $"reused: {stray} references on textures of the model that went");
            }
            finally { ModelCache.SetSource(null); table.Dispose(); EndEviction([.. TexturesOf(gone, 4), .. TexturesOf(next, 4)]); }
            check.Expect(table.GaveBack, "reused: a texture of the check still holds a slot");
        }

        /// <summary>An entry from an earlier tenant of the recipe's slot is dropped, and the tenant now there is not touched.</summary>
        private static void RefusedHoldsNoOldId(Checker check)
        {
            RecipeFloor();
            int r = DrawRecipe.FlagsForCheck(0);
            try
            {
                DrawRecipe.RefusedForCheck(r, DrawRecipe.Gen(r) - 1, "cx_rfo_t");
                DrawRecipe.Pump();
                check.Expect(!DrawRecipe.AwaitsTexture(r) && DrawRecipe.Tex(r, 0).IsNull && TexRegistry.RefsOf("cx_rfo_t") == 0,
                             "old id: a recipe was given a texture an earlier tenant of its slot had been refused");
            }
            finally { DrawRecipe.ReleaseForCheck(r); TexRegistry.Forget("cx_rfo_t"); }
        }

        // Given a model the cache evicted while a part of it still stands
        // When the part takes a recipe of its own and gives it back, or is refused one by a full table
        // Then the table names the model no more, and names one that is still in the cache on
        private static void GoneModelIsLetGo(Checker check)
        {
            var src = new ResidencySource();
            string[] names = Models(src, "cx_rgm_m", 1, 1);
            ModelCache.SetSource(src);
            var log = DrawRecipe.Log;
            DbId part = SceneDb.Parts.Alloc();
            SceneDb.PartRecipe[part.Index] = -1;
            try
            {
                ModelDef m = ModelCache.Acquire(names[0])!;
                ulong key = 0x5E1F_C4EC_0000_0010UL;   // not-an-offset: a fixture key
                RecipeId Own() => DrawRecipe.IdOf(DrawRecipe.InternDynamic(m, 1, MeshArena.AcquireDynamic(m.Nodes[1].Mesh!, key++)));
                RecipeId id = Own();
                DrawRecipe.RetireDynamic(id);
                check.Expect(!id.IsNull && DrawRecipe.NumbersForCheck(m), "gone model: precondition: one in the cache keeps its number past a recipe");
                DrawRecipe.Log = null;   // the eviction in use is on purpose
                DrawRecipe.Assign(part.Index, Own().Slot);
                ModelCache.Release(m);
                ModelCache.EvictLeastRecent();
                check.Expect(!ModelCache.Holds(m) && !DrawRecipe.NumbersForCheck(m), "gone model: precondition: the eviction did not take the number");
                RecipeId a = Own(), b = Own();
                DrawRecipe.Assign(part.Index, b.Slot);   // the one its eviction left goes
                check.Expect(!a.IsNull && !b.IsNull && DrawRecipe.NumbersForCheck(m), "gone model: its recipes cannot be found by it");
                DrawRecipe.RetireDynamic(a);
                check.Expect(DrawRecipe.NumbersForCheck(m), "gone model: let go of while a recipe of it is left");
                DrawRecipe.RetireDynamic(b);
                DrawRecipe.Assign(part.Index, -1);
                check.Expect(!DrawRecipe.NumbersForCheck(m), "gone model: kept in memory once its last recipe went");
                DrawRecipe.CapOverride = 1;
                int full = DrawRecipe.FlagsForCheck(0), range = MeshArena.AcquireDynamic(m.Nodes[1].Mesh!, key);
                check.Expect(DrawRecipe.InternDynamic(m, 1, range) < 0 && !DrawRecipe.NumbersForCheck(m), "gone model: kept in memory by a recipe a full table refused");
                MeshArena.Release(range);
                DrawRecipe.ReleaseForCheck(full);
            }
            finally
            {
                DrawRecipe.CapOverride = null;
                DrawRecipe.Log = log;
                SceneDb.Parts.Free(part);
                ModelCache.SetSource(null);
                EndEviction(TexturesOf(names, 1));
            }
        }

        /// <summary>What the burst measured, for the suite's line.</summary>
        private static string RefusedNote
        {
            get => _refusedNote.Text;
            set => _refusedNote.Text = value;
        }
        private sealed class NoteState { public string Text = ""; }
        private static readonly NoteState _refusedNote = new();
    }

    internal static unsafe partial class DrawRecipe
    {
        /// <summary>How often a frame looked for a slot for a refused texture, and how many recipes it asked for again.</summary>
        internal static (long Looked, long Asked) RefusedWorkForCheck => (_refused.Looked, _refused.Asked);

        /// <summary>Does the arrival of material <paramref name="name"/> reach recipe <paramref name="r"/>?</summary>
        internal static bool MaterialFindsForCheck(string name, int r)
        {
            return Under(name).Contains(r);
        }

        /// <summary>Files <paramref name="r"/> as refused under <paramref name="gen"/>, naming <paramref name="tex"/>.</summary>
        internal static void RefusedForCheck(int r, uint gen, string tex)
        {
            int diffuse = r * TexSlots;
            _tex[diffuse] = tex;
            cxrs_recipes_refuse_for_check(_table, r, gen);
        }
    }

    internal static partial class TileHlod
    {
        /// <summary>Found test: when refused textures come, the parts that lack them are staged again and no other; a part that
        /// waits for one is merged into no proxy. Oracle: seated tiles, the marks each carries after one pump.</summary>
        [SelfCheckSuite(SuitePhase.AfterServices)]
        internal static void RefusedRestageSelfCheck(ExtenderLog log)
        {
            var check = new Checker(log, "TileHlod.RefusedRestage.SelfCheck");
            const string shared = "cx_rrs_shared", late = "cx_rrs_late", pal = "cx_rrs_pal";
            bool wasLight = Renderer.Light.V;
            if (!wasLight) Renderer.Light.SetTransient(true);
            AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
            Revoke();
            DbId scene = SceneDb.Scenes.Alloc();
            SceneDb.SceneIsWorld[scene.Index] = true;
            var objs = new List<DbId>();
            var parts = new List<DbId>();
            var table = new TexRegistry.FullTable();
            ModelDef a = Tile("a", shared, "cx_rrs_na"), b = Tile("b", shared, "cx_rrs_nb"), full = Tile("c", shared, ""), dark = Tile("d", late, ""), loading = Tile("e", "cx_rrs_e", "");
            int palette = -1;
            RecipeId paletteId = default;
            TexId sharedId = default, lateId = default;
            try
            {
                sharedId = table.OpenFor(shared, TexCoverage.Opaque);
                ModelDef[] models = [a, b, full, dark];
                var rec = new int[4];
                var slot = new int[4];
                var part = new int[4];
                for (int k = 0; k < 4; k++) rec[k] = DrawRecipe.Intern(models[k], 1, plan: false);
                DrawRecipe.Reclassify();
                for (int k = 0; k < 4; k++)
                    slot[k] = SeatFixture(scene, models[k], rec[k], ObjFlag.Tile | ObjFlag.Static, Matrix4x4.CreateTranslation(5f + 10f * k, 5f, 0f),
                                          0, 1f, 0, objs, parts, out part[k]);
                bool Merges(int k) => IsEligible(slot[k], scene, out _, out _, out _);
                check.Expect(DrawRecipe.AwaitsTexture(rec[0]) && DrawRecipe.AwaitsTexture(rec[1]) && !DrawRecipe.AwaitsTexture(rec[2])
                             && DrawRecipe.AwaitsTexture(rec[3]), "precondition: the two normal maps and the late diffuse are refused, the shared one is not");
                check.Expect(new MaterialKey(rec[0], false, false).Equals(new MaterialKey(rec[1], false, false)),
                             "precondition: two materials that differ in a refused map read as one");
                check.Expect(!Merges(0) && !Merges(1) && Merges(2), $"a tile that waits for a texture is merged into a proxy ({Merges(0)}, {Merges(1)}), or one that does not is not ({Merges(2)})");

                // the late diffuse is here already, held by somebody else, when it is asked for again
                lateId = table.OpenFor(late, TexCoverage.Opaque);
                table.Open(1);
                SceneDb.Parts.TakeDirty();
                for (int k = 0; k < 4 && DrawRecipe.AwaitingTextures > 1; k++) DrawRecipe.Pump();
                int given = DrawRecipe.AwaitsTexture(rec[0]) ? 1 : 0;
                check.Expect(DrawRecipe.AwaitingTextures == 1 && Marked(part[given]) && Marked(part[3]) && !Marked(part[1 - given]) && !Marked(part[2]),
                             $"one normal map and the diffuse came: marked for staging a {Marked(part[0])}, b {Marked(part[1])}, c {Marked(part[2])}, d {Marked(part[3])}; came {(given == 0 ? "a" : "b")}, d");
                check.Expect(AlloyRenderer.TexKeyForCheck(slot[3]) == AlloyRenderer.TexKeyOf(lateId.Value) && AlloyRenderer.TexKeyOf(lateId.Value) != 0,
                             "a tile given its diffuse still sorts by none");
                check.Expect(AlloyRenderer.DbHlodFacts(slot[3], out _, out _, out byte cls, out _, out _, out _, out _, out _, out _, out _, out _, out _, out _, out _, out _)
                             && cls == (byte)AlloyClass.Opaque, "a tile given its opaque diffuse keeps the class of an unknown one");
                check.Expect(CasterPass.StreamMaskPendingForCheck(lateId) && !CasterPass.StreamMaskPendingForCheck(sharedId),
                             "the shadow of the tile given its diffuse is not baked again, or another's is");

                SceneDb.Parts.TakeDirty();
                table.Open(1);
                DrawRecipe.Pump();
                check.Expect(DrawRecipe.AwaitingTextures == 0 && Marked(part[1 - given]) && !Marked(part[given]) && !Marked(part[2]) && !Marked(part[3]),
                             "the last normal map came, and not its tile alone is marked for staging");
                check.Expect(Merges(0) && Merges(1) && !new MaterialKey(rec[0], false, false).Equals(new MaterialKey(rec[1], false, false)),
                             "tiles that have their textures are merged into no proxy, or two materials still read as one");

                // a diffuse still loading when it is given: its class follows when it lands, and its material still finds it
                table.Fill();
                int e = DrawRecipe.Intern(loading, 1, plan: false);
                table.Open(1);
                DrawRecipe.Pump();
                TexRegistry.Land(DrawRecipe.Tex(e, 0), 0xF4FFFFFFu, 16, cov: TexCoverage.Opaque);
                DrawRecipe.Reclassify();
                check.Expect(DrawRecipe.Cls(e) == (int)AlloyClass.Opaque && DrawRecipe.MaterialFindsForCheck("cx_rrs_e", e),
                             $"a diffuse given late landed opaque, and its class is {(AlloyClass)DrawRecipe.Cls(e)}, or no longer found by its material's name");

                // a palette map is read off the recipe by the content rows, which look again only when told
                table.Fill();
                MtrDef mtr = MtrDef.Parse(System.Text.Encoding.ASCII.GetBytes($"texture{AlloyRenderer.PalTexture0} {pal}\n"), "cx_rrs_mtr");
                palette = DrawRecipe.InternDynamic(full, 1, MeshArena.Acquire(full.Nodes[1].Mesh!, null), mtrOverride: true, overrideMtr: mtr);
                paletteId = DrawRecipe.IdOf(palette);
                bool waited = DrawRecipe.AwaitsTexture(palette);
                long epoch = ContentTable.DirtyEpochForCheck;
                table.Open(1);
                DrawRecipe.Pump();
                check.Expect(waited && TexRegistry.RefsOf(pal) == 1 && ContentTable.DirtyEpochForCheck != epoch,
                             $"a refused palette map came ({TexRegistry.RefsOf(pal)} held), and the content rows were not told");
            }
            catch (Exception e) { check.Expect(false, $"threw -- {e}"); }
            finally
            {
                DrawRecipe.RetireDynamic(paletteId);
                foreach (DbId p in parts)
                {
                    DrawRecipe.Assign(p.Index, -1);
                    AlloyRenderer.DbRelease(p.Index);
                    DbFeed.InitPart(p.Index);
                    SceneDb.Parts.Free(p);
                }
                // a fixture that takes the row next may set only what it needs
                foreach (DbId o in objs) { DbFeed.InitObject(o.Index); SceneDb.Objects.Free(o); }
                SceneDb.SceneIsWorld[scene.Index] = false;
                SceneDb.Scenes.Free(scene);
                foreach (ModelDef m in (ModelDef[])[a, b, full, dark, loading]) DrawRecipe.Forget(m);
                DrawRecipe.Pump();
                DrawRecipe.Pump();
                MeshArena.FrameEdgeForCheck();
                CasterPass.ForgetStreamMaskForCheck(lateId);
                TexRegistry.Release(sharedId);
                TexRegistry.Release(lateId);
                foreach (string t in (string[])[shared, late, pal, "cx_rrs_na", "cx_rrs_nb", "cx_rrs_e"]) TexRegistry.Forget(t);
                table.Dispose();
                check.Expect(table.GaveBack, "a texture of the check still holds a slot");
                AlloyRenderer.DbTableRestore(snap);
                AlloyRenderer.DbSetGen++;
                AlloyRenderer.DbOrder();
                SceneDb.Scenes.TakeDirty();
                SceneDb.Objects.TakeDirty();
                SceneDb.Parts.TakeDirty();
                if (!wasLight) Renderer.Light.SetTransient(false);
            }
            log.Info(check.Ok ? "TileHlod.RefusedRestage.SelfCheck: passed" : "TileHlod.RefusedRestage.SelfCheck: FAILED");

            static bool Marked(int part) => (SceneDb.Parts.DirtyAt(part) & Dirty.Texture) != 0;
            static ModelDef Tile(string name, string diffuse, string normal)
            {
                ModelDef m = MakeTileModel("cx_rrs_" + name, diffuse, 0x5252_0000UL + name[0], tileFade: 0);
                m.Nodes[1].Mesh!.Textures[1] = normal;
                return m;
            }
        }
    }
}

namespace CX.Alloy
{
    public sealed unsafe partial class AlloyRenderer
    {
        internal static int TexKeyForCheck(int slot) => _oTexKey[slot];
    }

    public sealed unsafe partial class CasterPass
    {
        internal static bool StreamMaskPendingForCheck(Db.TexId id) => CasterTable.AwaitsForCheck(id, forget: false);
        internal static void ForgetStreamMaskForCheck(Db.TexId id) => CasterTable.AwaitsForCheck(id, forget: true);
    }
}
