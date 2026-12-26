using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;

namespace CX.Alloy;

internal static partial class RecipeOracle
{
    /// <summary>What one scene borrows: an empty recipe table, content table, material feed, texture table, mesh arena, model
    /// cache, pair registry and scene tables. Everything goes back at <see cref="Dispose"/>.</summary>
    private sealed class Host : IDisposable
    {
        internal readonly TexRegistry.OracleHost Tex;
        internal readonly StandInFiles Files;
        internal readonly Source Cached = new();
        /// <summary>Models the scene made past the cache, forgotten at its end.</summary>
        internal readonly List<ModelDef> Loose = [];
        /// <summary>The dynamic recipes and proxies the scene still holds.</summary>
        internal readonly List<int> Own = [];
        internal readonly MeshArena.OracleHost Arena;
        private readonly Stack<Action> _back = new();
        private readonly Dictionary<string, string> _was = [];
        private int _parts = 1;
        internal Action<string> Left { get; init; } = static _ => { };

        internal Host(Action<string> say, int? verts)
        {
            var log = new ExtenderLog { Tap = line => say($"\"{line}\"") };
            Keep(new ModelCache.SetAsideForCheck(Cached, new ExtenderLog()));
            Arena = Keep(new MeshArena.OracleHost(static _ => { }, verts, null, null));
            Tex = Keep(new TexRegistry.OracleHost(static _ => { }));
            nint objects = SceneDb.Objects.FreshForCheck();
            _back.Push(() => SceneDb.Objects.PutBackForCheck(objects));
            object pairs = ContentPrograms.TakeForCheck();
            _back.Push(() => ContentPrograms.PutBackForCheck(pairs));
            object resets = OverrideReset.TakeForCheck();
            _back.Push(() => OverrideReset.PutBackForCheck(resets));
            Keep(new ContentTable.SetAsideForCheck(log));
            Keep(new DrawRecipe.SetAsideForCheck(log));
            ModelCache.Evicting = DrawRecipe.Forget;
            ModelCache.EvictingAfter = MeshArena.Forget;
            Files = Keep(new StandInFiles());
            PartTable.WaterForCheck(false);
            _back.Push(static () => PartTable.WaterForCheck(null));
        }

        private T Keep<T>(T held) where T : IDisposable { _back.Push(held.Dispose); return held; }

        public void Dispose()
        {
            for (int p = 1; p < SceneDb.Parts.High; p++) if (SceneDb.PartRecipe[p] >= 0) DrawRecipe.Assign(p, -1);
            foreach (int r in Own) if (DrawRecipe.Held(r) && DrawRecipe.IsDynamic(r)) DrawRecipe.RetireDynamic(DrawRecipe.IdOf(r));
            foreach (ModelDef m in Loose) DrawRecipe.Forget(m);
            while (ModelCache.EvictLeastRecent()) { }
            Left(DrawRecipe.LeftForCheck());
            while (_back.Count > 0) _back.Pop()();
        }

        internal int Part()
        {
            int p = SceneDb.Parts.Alloc().Index;
            _parts = Math.Max(_parts, p + 1);
            return p;
        }

        /// <summary>What moved since the last call of each kind of thing the tables hold, a line each.</summary>
        internal string Recipes() => Moved("recipe", DrawRecipe.High, DrawRecipe.RowForCheck);

        internal string Rows()
        {
            ulong none = AlloyRenderer.HandleFor(OwnedTextures.NullTid());
            return Moved("row", ContentTable.RowsForCheck, r => ContentTable.RowForCheck(r, none));
        }

        /// <summary>Who holds what: each texture and mesh range with its references, each part with its recipe and marks.</summary>
        internal string Holds()
        {
            string t = Moved("texture", TexRegistry.Watermark, TexRegistry.HeldForCheck);
            string m = Moved("mesh", MeshArena.HighForCheck, static i => MeshArena.AtForCheck(i) is var r and >= 0 && MeshArena.RefsOf(r) > 0
                             ? $"{MeshArena.OracleHost.Name(r)} refs {MeshArena.RefsOf(r)}" : null);
            string p = Moved("part", _parts, static i => i == 0 || !SceneDb.Parts.LiveAt(i) ? null
                             : $"{i}->{SceneDb.PartRecipe[i]}{(SceneDb.Parts.DirtyAt(i) is var d && d != 0 ? $" {d}" : "")}");
            SceneDb.Parts.TakeDirty();
            (string Kind, string What)[] kinds = [("textures", t), ("meshes", m), ("parts", p)];
            string all = string.Join(" | ", kinds.Where(static k => k.What != "-").Select(static k => $"{k.Kind} {k.What}"));
            return all.Length == 0 ? "-" : all;
        }

        private string Moved(string kind, int high, Func<int, string?> say)
        {
            var moved = new List<string>();
            for (int i = 0; i < Math.Max(high, _was.TryGetValue(kind, out string? h) ? int.Parse(h, CultureInfo.InvariantCulture) : 0); i++)
            {
                string key = $"{kind} {i}", now = (i < high ? say(i) : null) ?? $"{i} gone";
                if (_was.GetValueOrDefault(key, $"{i} gone") == now) continue;
                _was[key] = now;
                moved.Add(now);
            }
            _was[kind] = high.ToString(CultureInfo.InvariantCulture);
            return moved.Count == 0 ? "-" : moved.Count <= 12 ? string.Join("; ", moved)
                 : $"{moved.Count} moved {TexRegistry.OracleHost.Digest(string.Join('\n', moved))}: {moved[0]}; .. {moved[^1]}";
        }
    }

    /// <summary>The cache's models, by name.</summary>
    private sealed class Source : IModelSource
    {
        internal readonly Dictionary<string, Func<ModelDef>> Models = new(StringComparer.OrdinalIgnoreCase);
        public object? Locate(string resref, out string? why)
        {
            bool have = Models.ContainsKey(resref);
            why = have ? null : "not in the script";
            return have ? resref : null;
        }
        public ModelDef? Parse(object token, out string? why) { why = null; return Models[(string)token](); }
    }
}
