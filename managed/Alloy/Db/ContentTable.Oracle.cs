using System;
using System.Collections.Generic;
using System.Globalization;
using System.Numerics;
using System.Text;
using CX.Framework;

namespace CX.Alloy.Db;

internal static unsafe partial class ContentTable
{
    /// <summary>An empty table for <c>RecipeOracle</c>, whose lines go to <paramref name="log"/>; the session's comes back when
    /// this is disposed.</summary>
    internal sealed class SetAsideForCheck : IDisposable
    {
        private readonly TableState _had = _st;

        internal SetAsideForCheck(ExtenderLog? log) { lock (_lock) _st = new TableState { Log = log }; }

        public void Dispose() { lock (_lock) { _st.Dispose(); _st = _had; } }
    }

    /// <summary>Rows the table has memory for: the bound of a walk over it.</summary>
    internal static int RowsForCheck => BooksOf(_st).Room;

    /// <summary>Every word of row <paramref name="row"/> and the lanes behind it, null for a free one. A free row that is not
    /// all zero says so.</summary>
    internal static string? RowForCheck(int row, ulong standIn)
    {
        Live whose = WhoseIs(row, out Row r, out int span);
        if (whose.Owner == -1)
        {
            bool clear = whose.Obj == 0 && span == 0 && r is { CpAt: 0, CpN: 0, CpLanes: 0, CpPadW: 0 };
            for (int k = 0; k < PalSlots; k++) clear &= r.Pal[k] == 0;
            return clear ? null : $"{row} FREE AND NOT CLEAR";
        }
        var b = new StringBuilder();
        b.Append(CultureInfo.InvariantCulture, $"{row} of {whose.Owner}");
        if (whose.Obj != 0) b.Append(CultureInfo.InvariantCulture, $" object {whose.Obj:x}");
        b.Append(CultureInfo.InvariantCulture, $" filled {whose.Filled} cp {r.CpAt},{r.CpN},{r.CpLanes},{r.CpPadW} span {span} pal");
        for (int k = 0; k < PalSlots; k++)
            b.Append(' ').Append(r.Pal[k] == 0 ? "0" : r.Pal[k] == standIn ? "null" : $"h{r.Pal[k] - TexRegistry.OracleDevice.HandleBase}");
        int n = Math.Min((int)r.CpN, 1024), on = 0;
        for (int lane = 0; lane < n; lane++)
        {
            (bool set, Vector4 v) = LaneAt(row, lane);
            if (!set) { if (v != default) b.Append(CultureInfo.InvariantCulture, $" LANE {lane} OFF WITH A VALUE"); continue; }
            if (++on <= 24) b.Append(CultureInfo.InvariantCulture, $" l{lane}={DrawRecipe.Floats([v.X, v.Y, v.Z, v.W])}");
        }
        if (on > 24) b.Append(CultureInfo.InvariantCulture, $" .. {on} on");
        return b.ToString();
    }

    /// <summary>The table's sums and counters.</summary>
    internal static string BooksForCheck()
    {
        TableState s = _st;
        Books b = BooksOf(s, objects: true);
        return string.Create(CultureInfo.InvariantCulture,
            $"rows {Used}/{b.Room} cap {Cap} free-word {b.FirstFreeWord} pool {b.PoolTop} free-spans {b.FreeSpans} version {Version} epoch {DirtyEpochForCheck}"
            + $" walks {s.UploadWalks} fills {b.ContentFills} handles {b.HandleWrites} freed {FreeSerial} spilled {b.Spilled}+{b.PoolSpilled}"
            + $" by-object {b.ObjectRows},{b.Objects},{b.Recipes}");
    }
}
