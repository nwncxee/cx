using CX.Alloy.Db;

namespace CX.Alloy.Mdl;

/// <summary>Whether a row of the scene still holds a model that left the cache. Such a row draws, for the model is whole as long
/// as somebody has it, but its memory is out of the budget's reach, and the name's next request parses it again.</summary>
public static partial class ModelCache
{
    private sealed class AuditState
    {
        public int At, Found;
        /// <summary>The rows the last whole pass found.</summary>
        public int Gone;
        public long Passes;
        public string? Named;
    }
    private static readonly AuditState _audit = new();

    /// <summary>Looks through a 64th of the parts, objects and tiles, once a frame. It changes nothing. Answers the whole passes
    /// made so far.</summary>
    internal static long Audit()
    {
        AuditState a = _audit;
        int parts = SceneDb.Parts.High, objects = SceneDb.Objects.High, tiles = SceneDb.Tiles.High;
        int all = parts + objects + tiles;
        for (int n = all / 64 + 1; n > 0 && a.At < all; n--, a.At++)
        {
            int row = a.At;
            if (row < parts) { Look(SceneDb.PartModel[row], "part", row); continue; }
            row -= parts;
            if (row < objects)
            {
                Look(SceneDb.ObjModel[row], "object", row);
                Look(SceneDb.ObjSeamLodModel1[row], "object", row);
                Look(SceneDb.ObjSeamLodModel2[row], "object", row);
                continue;
            }
            row -= objects;
            Look(SceneDb.TileModel[row], "tile", row);
        }
        if (a.At < all) return a.Passes;
        if (a.Found > 0 && a.Gone == 0) Say("gone-in-a-row", $"ModelCache: {a.Found} rows of the scene hold a model that was evicted, {a.Named} the first");
        (a.At, a.Gone, a.Found) = (0, a.Found, 0);
        return ++a.Passes;
    }

    /// <summary>The rows the last pass of <see cref="Audit"/> found.</summary>
    internal static int GoneInRows => _audit.Gone;

    private static void Look(ModelDef? def, string what, int row)
    {
        if (def == null || def.StoreId.IsNone || ReferenceEquals(_store.Models[def.StoreId.Place], def)) return;
        if (_audit.Found++ == 0) _audit.Named = $"{def.Name} in {what} {row}";
    }
}
