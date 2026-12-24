using System;
using CX.Framework;

namespace CX.Alloy.Db;

public static partial class SceneDb
{
    /// <summary>The columns Rust lends: each has the one field that reads it, a wrong name or shape is refused where it
    /// is bound, and a read outside a column, or of one nobody bound, throws rather than answering.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool ColumnsSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "SceneDb.ColumnsSelfCheck");
        check.Expect(PartSlot[MaxParts - 1] == -1 && PartWorld.Length == MaxParts, "a column is not as it was made");
        string untaken = string.Join(' ', SceneColumnBook.Untaken());
        check.Expect(untaken.Length == 0, $"columns Rust makes and no field reads: {untaken}");
        check.Expect(Throws<InvalidOperationException>(() => _ = SceneColumnBook.Bind<int>(nameof(PartSlot), MaxParts)), "a column was bound twice");
        check.Expect(Throws<InvalidOperationException>(() => _ = SceneColumnBook.Bind<int>("PartNoSuch", MaxParts)), "a column Rust does not know was bound");
        check.Expect(Throws<InvalidOperationException>(() => _ = SceneColumnBook.Bind<byte>(nameof(PartMesh), MaxParts)), "a column was bound at another element size");
        check.Expect(Throws<InvalidOperationException>(() => _ = SceneColumnBook.Bind<int>(nameof(PartMesh), MaxObjects)), "a column was bound at another length");
        check.Expect(Throws<IndexOutOfRangeException>(() => _ = default(Col<int>)[0]), "a column nobody bound was read");
        check.Expect(Throws<IndexOutOfRangeException>(() => _ = PartSlot[MaxParts]) && Throws<IndexOutOfRangeException>(() => _ = PartSlot[-1]),
                     "a column was read past its end");
        check.Expect(Throws<ArgumentOutOfRangeException>(() => PartSlot.AsSpan(MaxParts - 1, 2).Clear()), "a span ran past its column");
        StartsSelfCheck(check);
        // the audit: a live tile that names a scene which is gone, found once a pass and no longer once it lets go
        (DbId scene, DbId tile) = (Scenes.Alloc(), Tiles.Alloc());
        (DbId was, TileScene[tile.Index]) = (TileScene[tile.Index], scene);
        string standing = Held();
        Scenes.Free(scene);
        string held = Held();
        TileScene[tile.Index] = default;
        check.Expect(held != standing && held.Contains(nameof(TileScene)) && Held() == standing,
                     $"the audit said '{held}' of a tile whose scene is gone, and '{standing}' before");
        TileScene[tile.Index] = was;
        Tiles.Free(tile);
        // and a live part that names a mesh the arena never had; the arena answers from the moment it is there
        int meshes = MeshArena.MeshCount;
        DbId part = Parts.Alloc();
        (int mesh, PartMesh[part.Index]) = (PartMesh[part.Index], -1);
        standing = Held();
        PartMesh[part.Index] = (1 << 20) - 1;
        held = Held();
        PartMesh[part.Index] = -1;
        check.Expect(held != standing && held.Contains(nameof(PartMesh)) && Held() == standing,
                     $"the audit said '{held}' of a part whose mesh is gone, and '{standing}' before, with {meshes} mesh(es) there");
        PartMesh[part.Index] = mesh;
        Parts.Free(part);
        // a table of its own: a refusal counted on the session's would stand on its /alloy line
        using (var own = new DbTable(4))
        {
            DbId twice = own.Alloc();
            own.Free(twice);
            check.Expect(RowStats("own", own).Length == 0, $"a table that refused nothing says '{RowStats("own", own)}'");
            own.Free(twice);
            check.Expect(RowStats("own", own) == ", 1 own FREES REFUSED (not live)", $"a row freed twice reads '{RowStats("own", own)}'");
        }
        if (check.Ok) log.Info("SceneDb.ColumnsSelfCheck: passed");
        return check.Ok;
    }

    /// <summary>What two whole passes find: the first one may have been under way.</summary>
    private static string Held()
    {
        for (long to = Audit() + 2; Audit() < to;) { }
        return RustHost.SceneAudited();
    }

    private static bool Throws<T>(Action body) where T : Exception
    {
        try { body(); return false; }
        catch (T) { return true; }
    }
}
