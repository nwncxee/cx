using System;
using System.Numerics;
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
        // a cleared part keeps nothing: no recorded script sees a dead row, so what each column is emptied to is asked here
        Parts.AllocRange(1, out int p);
        (DbId some, Vector3 far) = (DbId.Make(3, 1), new Vector3(9f));
        (PartObj[p], PartRefObj[p], PartNode[p], PartParent[p], PartMesh[p]) = (some, some, 7, 7, 7);
        (PartEnabled[p], PartMerged[p], PartPltOwn[p], PartKindOf[p]) = (true, true, true, PartKind.Light);
        (PartPos[p], PartSelfIllum[p], PartBMin[p], PartBMax[p], PartCenter[p], PartRadius[p]) = (far, far, far, far, far, 9f);
        (PartScale[p], PartRot[p], PartWorld[p]) = (9f, default, default);
        Span<int> textures = PartTexId.AsSpan(p * 4, 4);
        textures.Fill(7);
        PartMtl[p] = new PartMaterial { RenderHint = 7, Render = true, RotateTexture = true };
        Parts.Empty(p);
        check.Expect(PartObj[p].IsNull && PartRefObj[p].IsNull && PartNode[p] == 0 && PartParent[p] == -1 && PartMesh[p] == -1,
                     "a cleared part still names its object, its node or its mesh");
        check.Expect(!PartEnabled[p] && !PartMerged[p] && !PartPltOwn[p] && PartKindOf[p] == PartKind.Dummy, "a cleared part keeps its kind or a flag");
        check.Expect(PartPos[p] == default && PartSelfIllum[p] == default && PartBMin[p] == default && PartBMax[p] == default
                     && PartCenter[p] == default && PartRadius[p] == 0f, "a cleared part keeps its place, its glow or its bounds");
        check.Expect(PartScale[p] == 1f && PartRot[p] == Quaternion.Identity && PartWorld[p] == Matrix4x4.Identity, "a cleared part has no unit pose");
        check.Expect(textures.IndexOfAnyExcept(0) < 0 && PartMtl[p] is { RenderHint: 0, Render: false, RotateTexture: false },
                     "a cleared part keeps a texture or its material");
        Parts.Seed(p);
        Parts.FreeRange(p);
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
        Tiles.Free(tile);
        check.Expect(TableStats().Contains("tile FREES REFUSED"), "a tile freed twice is not counted");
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
