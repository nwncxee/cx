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
        if (check.Ok) log.Info("SceneDb.ColumnsSelfCheck: passed");
        return check.Ok;
    }

    private static bool Throws<T>(Action body) where T : Exception
    {
        try { body(); return false; }
        catch (T) { return true; }
    }
}
