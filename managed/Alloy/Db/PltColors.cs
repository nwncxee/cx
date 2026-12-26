using System;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using static CX.Framework.StructPlace;

namespace CX.Alloy.Db;

/// <summary>A creature's PLT colours, as per-instance DATA rather than a composite: the PLT file is held once
/// (<see cref="TexKind.Plt"/>, RG8) and the palettes once (<see cref="PltPalettes"/>), with only the ten ROW
/// indices per object -- so a colour change is one byte into <see cref="SceneDb.ObjPltRow"/> plus a dirty bit.
/// The rows reach the shader as one <c>uvec4</c> per DRAW record in a block of its own (<see cref="Binding"/>).</summary>
internal static unsafe class PltColors
{
    /// <summary>Layers a PLT pixel may name: ten, one palette each.</summary>
    internal const int Layers = SceneDb.PltLayers;

    /// <summary>SSBO binding of the per-record PLT row block: persistent, bound once per frame.</summary>
    internal const uint Binding = SsboSlots.Plt;

    /// <summary>Records the block holds: one per ownership slot plus the sky's reserved block, i.e. exactly
    /// <c>AlloyRenderer.MaxRecords</c> -- the block is indexed by the same slot the draw record is.</summary>
    private static int Records => AlloyRenderer.MaxRecords;

    /// <summary>Six uints per record: five row words holding the ten rows two per word (16 bits each, because
    /// a master-palette row runs to 1791 and does not fit a byte), then a flag word whose low bit says this
    /// draw's diffuse IS a PLT. A zero flag word therefore means "not layered", which is what every
    /// non-creature record leaves it as.</summary>
    internal const int WordsPerRecord = 6, RowWords = 5;
    /// <summary>The flag word's bits: the draw is PLT-resolved, and its sampler clamps rather than repeats
    /// (<c>cx_plt.glsl</c> does its own addressing and cannot see a sampler's wrap mode). The third says the
    /// rows are staged for a reader that is NOT the diffuse resolve -- the palette tint, whose diffuse is an
    /// ordinary texture and whose hosted stage still reads the wearer's scheme.</summary>
    internal const uint FlagPlt = 1, FlagClamp = 2, FlagRows = 4;

    /// <summary>What Rust keeps (<c>cx_core::alloy::db::colours</c>): the words of every record, how many of them the GPU's buffer
    /// has, how often they were sent, and what was written.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct View { public uint* Words; public int Len, Sent; public long Sends, Writes, Orphans; }

    [DllImport("cxrs")] private static extern IntPtr cxrs_colours_new(int records, View* view, int* layout, int n);
    [DllImport("cxrs")] private static extern void cxrs_colours_free(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_colours_stage(IntPtr t, int slot, ushort* rows, int stage, View* view);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_colours_orphan(IntPtr t, int slot, View* view);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_colours_send(IntPtr t, View* view);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_colours_lost(IntPtr t, View* view);

    private static IntPtr _table = Open(out _view);
    private static View _view;
    private static ReadOnlySpan<uint> Words => new(_view.Words, _view.Len);
    private static long _colorWrites;

    private static IntPtr Open(out View view)
    {
        View v;
        ReadOnlySpan<int> layout = [sizeof(View), At(&v, &v.Words), At(&v, &v.Len), At(&v, &v.Sent), At(&v, &v.Sends), At(&v, &v.Writes), At(&v, &v.Orphans)];
        fixed (int* at = layout)
        {
            IntPtr t = cxrs_colours_new(Records, &v, at, layout.Length);
            if (t == IntPtr.Zero || v.Len != Records * WordsPerRecord) throw new InvalidOperationException("the colour table is not Rust's");
            view = v;
            return t;
        }
    }

    internal static void Attach(ExtenderLog log) { }

    // ---- the colour-change path: one record write ----

    /// <summary>Set object <paramref name="obj"/>'s palette row for <paramref name="layer"/>. This is the
    /// whole of the game's colour path (<c>AurSetPalette</c> and the appearance setters route here): a byte
    /// and a dirty bit, never a re-composite.</summary>
    internal static void SetRow(DbId obj, int layer, int row)
    {
        if (!SceneDb.Objects.Valid(obj) || (uint)layer >= Layers) return;
        int at = obj.Index * Layers + layer;
        ushort v = (ushort)Clamp(row);
        if (SceneDb.ObjPltRow[at] == v) return;
        SceneDb.ObjPltRow[at] = v;
        _colorWrites++;
        SceneDb.Objects.Mark(obj.Index, Dirty.Material);
    }

    /// <summary>All ten rows at once -- the shape <c>AurTextureSetLayered(tex, name, int* rows, int count)</c>
    /// and <c>Material::ReplaceTexturePLT</c> hand over, so the seam passes the engine's own array straight
    /// through.</summary>
    internal static void SetRows(DbId obj, ReadOnlySpan<int> rows)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        int n = Math.Min(rows.Length, Layers);
        bool changed = false;
        for (int l = 0; l < n; l++)
        {
            int at = obj.Index * Layers + l;
            ushort v = (ushort)Clamp(rows[l]);
            if (SceneDb.ObjPltRow[at] == v) continue;
            SceneDb.ObjPltRow[at] = v;
            changed = true;
        }
        if (!changed) return;
        _colorWrites++;
        SceneDb.Objects.Mark(obj.Index, Dirty.Material);
    }

    /// <summary>Pin <paramref name="rows"/> on part <paramref name="part"/> alone: the rows of the
    /// <c>ReplaceTexture</c> that swapped its texture, which win over its object's from then on.</summary>
    internal static void SetPartRows(int part, ReadOnlySpan<int> rows)
    {
        if ((uint)part >= (uint)SceneDb.MaxParts) return;
        int n = Math.Min(rows.Length, Layers), at = part * Layers;
        bool changed = !SceneDb.PartPltOwn[part];
        for (int l = 0; l < Layers; l++)
        {
            ushort v = l < n ? (ushort)Clamp(rows[l]) : (ushort)0;
            if (SceneDb.PartPltRow[at + l] == v) continue;
            SceneDb.PartPltRow[at + l] = v;
            changed = true;
        }
        SceneDb.PartPltOwn[part] = true;
        if (!changed) return;
        _colorWrites++;
        DbId obj = SceneDb.PartObj[part];
        if (SceneDb.Objects.Valid(obj)) SceneDb.Objects.Mark(obj.Index, Dirty.Material);
    }

    /// <inheritdoc cref="SetPartRows(int, ReadOnlySpan{int})"/>
    internal static void SetPartRows(int part, ReadOnlySpan<ushort> rows)
    {
        if ((uint)part >= (uint)SceneDb.MaxParts) return;
        int n = Math.Min(rows.Length, Layers), at = part * Layers;
        bool changed = !SceneDb.PartPltOwn[part];
        for (int l = 0; l < Layers; l++)
        {
            ushort v = l < n ? (ushort)Clamp(rows[l]) : (ushort)0;
            if (SceneDb.PartPltRow[at + l] == v) continue;
            SceneDb.PartPltRow[at + l] = v;
            changed = true;
        }
        SceneDb.PartPltOwn[part] = true;
        if (!changed) return;
        _colorWrites++;
        DbId obj = SceneDb.PartObj[part];
        if (SceneDb.Objects.Valid(obj)) SceneDb.Objects.Mark(obj.Index, Dirty.Material);
    }

    /// <summary>Part <paramref name="part"/> goes back to its object's rows (<c>Gob::RestoreTexture</c>).</summary>
    internal static void ClearPart(int part)
    {
        if ((uint)part >= (uint)SceneDb.MaxParts || !SceneDb.PartPltOwn[part]) return;
        SceneDb.PartPltOwn[part] = false;
        _colorWrites++;
        SceneDb.Parts.Mark(part, Dirty.Material);
    }

    /// <summary>A piece grafted onto <paramref name="parent"/> takes the parent's rows when it has none. The
    /// engine's colour is on the layered texture, so a body part that arrives after the colour call still
    /// draws coloured; CX's piece is a fresh object whose rows would otherwise be row 0 on every layer --
    /// <c>pal_skin01</c>'s first colour over metal, cloth and leather alike.</summary>
    internal static void Inherit(DbId child, DbId parent)
    {
        if (!SceneDb.Objects.Valid(child) || !SceneDb.Objects.Valid(parent)) return;
        int c = child.Index * Layers, p = parent.Index * Layers;
        for (int l = 0; l < Layers; l++) if (SceneDb.ObjPltRow[c + l] != 0) return;
        SceneDb.ObjPltRow.AsSpan(p, Layers).CopyTo(SceneDb.ObjPltRow.AsSpan(c, Layers));
        _colorWrites++;
        SceneDb.Objects.Mark(child.Index, Dirty.Material);
    }

    /// <summary>A row outside the master palette would sample off the texture. Clamped and counted rather
    /// than trusted: a scheme integer comes from content.</summary>
    private static int Clamp(int row)
    {
        if (RustHost.P18SaPltClampRow(row, out RustSaPltClampResult r))
        {
            if (r.Clamped != 0) _clamped++;
            return r.Row;
        }
        return row < 0 ? 0 : PltPalettes.Height - 1;
    }
    private static long _clamped;

    /// <summary>Colour writes so far: the rows a palette part's class reads moved when this did.</summary>
    internal static long ColourWrites => _colorWrites;

    /// <summary>The object record is going: zero its rows. A <see cref="DbId"/> index is recycled and these
    /// are not derived from anything the next tenant sets, so without this a new creature wears the dead
    /// one's skin, hair and armour. No dirty mark -- the record is being freed, and the free marks it.</summary>
    internal static void Free(DbId obj)
    {
        if ((uint)obj.Index >= SceneDb.MaxObjects) return;
        SceneDb.ObjPltRow.AsSpan(obj.Index * Layers, Layers).Clear();
    }

    internal static ushort Row(DbId obj, int layer)
        => SceneDb.Objects.Valid(obj) && (uint)layer < Layers ? SceneDb.ObjPltRow[obj.Index * Layers + layer] : (ushort)0;

    // ---- the draw record's side ----

    /// <summary>Read-only worker check: true when <see cref="Stage"/> would write a record's words or clear
    /// a dead-object slot, false when the slot already carries the exact target rows and flags (so a stage worker
    /// does not need to defer this part to the main thread).</summary>
    internal static bool NeedsStage(int slot, DbId obj, int part = -1, bool rowsOnly = false)
    {
        if ((uint)slot >= (uint)Records) return false;
        if (!SceneDb.Objects.Valid(obj)) return Flagged(slot);
        bool own = (uint)part < (uint)SceneDb.MaxParts && SceneDb.PartPltOwn[part];
        ReadOnlySpan<ushort> r = (own ? SceneDb.PartPltRow : SceneDb.ObjPltRow).AsSpan((own ? part : obj.Index) * Layers, Layers);
        ReadOnlySpan<uint> w = Words.Slice(slot * WordsPerRecord, WordsPerRecord);
        uint flags = rowsOnly ? FlagRows : FlagPlt;
        if (w[RowWords] != flags) return true;
        for (int k = 0; k < RowWords; k++)
        {
            int pair = k << 1;
            uint packed = r[pair] | ((uint)r[pair + 1] << 16);
            if (w[k] != packed) return true;
        }
        return false;
    }

    /// <summary>Stage record <paramref name="slot"/>'s row word from part <paramref name="part"/>'s own rows,
    /// else object <paramref name="obj"/>'s -- for a part whose diffuse is a PLT, and with
    /// <paramref name="rowsOnly"/> for one whose SHADER reads the wearer's scheme off an ordinary diffuse.
    /// Every other record is cleared by <see cref="Clear"/>; allocation-free, as the staging walk is hot.</summary>
    internal static void Stage(int slot, DbId obj, int part = -1, bool rowsOnly = false)
    {
        fixed (View* view = &_view)
        {
            // A record staged against a dead object would read ObjPltRow at a raw index: the rows of whoever
            // holds that slot now, or past the column. Clear the flag and count it instead.
            if (!SceneDb.Objects.Valid(obj)) { cxrs_colours_orphan(_table, slot, view); return; }
            bool own = (uint)part < (uint)SceneDb.MaxParts && SceneDb.PartPltOwn[part];
            ReadOnlySpan<ushort> r = (own ? SceneDb.PartPltRow : SceneDb.ObjPltRow).AsSpan((own ? part : obj.Index) * Layers, Layers);
            fixed (ushort* rows = r) cxrs_colours_stage(_table, slot, rows, rowsOnly ? 1 : 0, view);
        }
    }

    /// <summary>Does record <paramref name="slot"/> currently carry the PLT flag? A plain read; the stage uses
    /// it to keep a record that must be CLEARED on the main thread.</summary>
    internal static bool Flagged(int slot)
        => (uint)slot < (uint)Records && _view.Words[slot * WordsPerRecord + RowWords] != 0;

    /// <summary>Record <paramref name="slot"/> is not PLT-resolved (the ordinary case). Only the flag word is
    /// cleared: the rows are stale but never read, and zeroing six words per non-PLT record every restage is
    /// work the whole scene would pay for a handful of creatures.</summary>
    internal static void Clear(int slot)
    {
        if (!Flagged(slot)) return;
        fixed (View* view = &_view) cxrs_colours_stage(_table, slot, null, 0, view);
    }

    // ---- the staleness audit's mirror (CX-120) ----

    /// <summary>What the last <see cref="Upload"/> pushed, word for word. Allocated only while
    /// <c>alloy.staleaudit</c> is armed: a record whose words differ from this is one the GPU never got.</summary>
    private static uint[] _mirror = Array.Empty<uint>();

    private static void Mirror(int from, int n)
    {
        if (!AlloyRenderer.StaleAuditOn) return;
        if (_mirror.Length != _view.Len) _mirror = new uint[_view.Len];
        Words.Slice(from, n).CopyTo(_mirror.AsSpan(from));
    }

    /// <summary>Which of record <paramref name="slot"/>'s words the GPU does not have, or null.</summary>
    internal static string? MirrorDiff(int slot)
    {
        if (_mirror.Length != _view.Len || (uint)slot >= (uint)Records) return null;
        int b = slot * WordsPerRecord;
        for (int k = 0; k < WordsPerRecord; k++)
            if (Words[b + k] != _mirror[b + k])
                return $"PLT word {k} is 0x{Words[b + k]:x8} on the CPU and 0x{_mirror[b + k]:x8} on the GPU "
                     + "(the rows changed without reaching the upload)";
        return null;
    }

    /// <summary>Which of record <paramref name="slot"/>'s staged rows disagree with the database's rows for
    /// its part or object, or null. The audit's second question: the staged word against the live column.</summary>
    internal static string? ExpectedDiff(int slot, DbId obj, int part)
    {
        if ((uint)slot >= (uint)Records || !SceneDb.Objects.Valid(obj)) return null;
        bool own = (uint)part < (uint)SceneDb.MaxParts && SceneDb.PartPltOwn[part];
        int at = own ? part * Layers : obj.Index * Layers, b = slot * WordsPerRecord;
        Col<ushort> r = own ? SceneDb.PartPltRow : SceneDb.ObjPltRow;
        for (int k = 0; k < RowWords; k++)
        {
            uint w = r[at + k * 2] | ((uint)r[at + k * 2 + 1] << 16);
            if (Words[b + k] != w)
                return $"staged rows word {k} is 0x{Words[b + k]:x8}, the database says 0x{w:x8} "
                     + $"({(own ? "the part's own rows" : "its object's rows")})";
        }
        return null;
    }

    /// <summary>The rows word a record carries, for the self-check and the live verifier.</summary>
    internal static uint WordAt(int slot, int word)
        => (uint)slot < (uint)Records && (uint)word < WordsPerRecord ? Words[slot * WordsPerRecord + word] : 0u;

    /// <summary>What was staged since the last call goes with this frame, which sends <see cref="Sent"/> whole when
    /// <see cref="Sends"/> moved. A still scene moves nothing.</summary>
    internal static void Upload()
    {
        long sends = _view.Sends;
        fixed (View* view = &_view) cxrs_colours_send(_table, view);
        if (_view.Sends != sends) Mirror(0, _view.Sent);
    }

    /// <summary>The words the GPU buffer holds, and how many sends there have been: a second backend re-sends them
    /// whole when the count moves.</summary>
    internal static ReadOnlySpan<uint> Sent => Words[.._view.Sent];

    /// <inheritdoc cref="Sent"/>
    internal static long Sends => _view.Sends;

    /// <summary>Terminal per session: the buffer belonged to the lost context. The rows themselves live in
    /// <see cref="SceneDb.ObjPltRow"/> and are re-uploaded whole on the next <see cref="Upload"/>.</summary>
    internal static void ContextLost()
    {
        fixed (View* view = &_view) cxrs_colours_lost(_table, view);
    }

    /// <summary>Off-device only: a block nobody staged a colour into, until the call it answers puts the one before back.</summary>
    internal static Action FreshForCheck()
    {
        (IntPtr table, View view) = (_table, _view);
        _table = Open(out _view);
        return () =>
        {
            cxrs_colours_free(_table);
            (_table, _view) = (table, view);
        };
    }

    internal static string Note()
        => $"pltrows: {_colorWrites} colour writes, {_view.Writes} record writes, {_view.Sends} uploads"
         + (_clamped == 0 ? "" : $", {_clamped} rows CLAMPED to the master palette")
         + (_view.Orphans == 0 ? "" : $", {_view.Orphans} records staged against a DEAD object");

    /// <summary>Off-device: the colour path is a record write (not a composite), the packing round-trips, and
    /// the flag word is what tells a PLT record from every other one.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        bool ok = true;
        void Expect(bool cond, string what)
        {
            if (cond) return;
            ok = false;
            log.Always($"PltColors.SelfCheck: {what}");
        }
        // The check writes the real columns, so its tallies go back afterwards: a period line is a report of
        // what the session did, not of what its self-check did.
        (long svColour, long svClamped) = (_colorWrites, _clamped);
        Action back = FreshForCheck();
        Expect(WordsPerRecord == RowWords + 1 && RowWords * 2 >= Layers,
            $"{RowWords} row words cannot hold {Layers} rows");

        DbId obj = SceneDb.Objects.Alloc();
        Expect(!obj.IsNull, "the object table would not allocate");
        if (obj.IsNull) { back(); return ok; }
        SceneDb.Objects.TakeDirty();

        // CreateCloak's own shape: slot*256 + colour, the integers the engine's scheme array carries.
        var rows = new int[Layers];
        for (int l = 0; l < Layers; l++) rows[l] = l * 100 + 7;
        SetRows(obj, rows);
        Expect(SceneDb.Objects.DirtyCount == 1 && (SceneDb.Objects.DirtyAt(obj.Index) & Dirty.Material) != 0,
            "setting the rows did not mark the object Dirty.Material");
        for (int l = 0; l < Layers; l++) Expect(Row(obj, l) == rows[l], $"row {l} did not round-trip");

        SceneDb.Objects.TakeDirty();
        long before = _colorWrites;
        SetRows(obj, rows);
        Expect(_colorWrites == before && SceneDb.Objects.DirtyCount == 0,
            "re-setting the same rows counted a write -- an unchanged colour must cost nothing");
        SetRow(obj, 3, 1234);
        Expect(Row(obj, 3) == 1234 && _colorWrites == before + 1, "a single-layer colour change did not take");
        Expect(SceneDb.Objects.DirtyCount == 1, "a colour change did not mark the object");
        SceneDb.Objects.TakeDirty();

        long clampedBefore = _clamped;
        SetRow(obj, 4, PltPalettes.Height + 10);
        Expect(Row(obj, 4) == PltPalettes.Height - 1 && _clamped == clampedBefore + 1,
            "a row past the master palette was not clamped and counted");

        // A part's class reads the rows it wears (AlloyRenderer.PltClass), so the two writes that move them without
        // a colour call count as writes too: a piece taking its parent's rows, and a part giving its own back.
        DbId child = SceneDb.Objects.Alloc();
        Expect(!child.IsNull, "the object table would not allocate a second record");
        if (!child.IsNull)
        {
            long w0 = _colorWrites;
            Inherit(child, obj);
            Expect(Row(child, 3) == 1234 && _colorWrites == w0 + 1, "a piece taking its parent's rows did not count a write");
            Inherit(child, obj);
            Expect(_colorWrites == w0 + 1, "a piece that has rows took its parent's again");
            SceneDb.Objects.Free(child);
        }
        int part = SceneDb.MaxParts - 1;
        bool wasOwn = SceneDb.PartPltOwn[part];
        SceneDb.PartPltOwn[part] = true;
        long w1 = _colorWrites;
        ClearPart(part);
        Expect(!SceneDb.PartPltOwn[part] && _colorWrites == w1 + 1, "a part giving its own rows back did not count a write");
        ClearPart(part);
        Expect(_colorWrites == w1 + 1, "clearing a part with no rows of its own counted a write");
        SceneDb.PartPltOwn[part] = wasOwn;

        const int Slot = 3;
        Clear(Slot);
        Expect(WordAt(Slot, RowWords) == 0, "a cleared record still claims to be PLT");
        Expect(NeedsStage(Slot, obj), "an unstaged PLT record should report NeedsStage=true");
        Stage(Slot, obj);
        Expect(WordAt(Slot, RowWords) == FlagPlt, "a staged PLT record does not carry the flag");
        Expect(!NeedsStage(Slot, obj), "a freshly staged PLT record should report NeedsStage=false");
        Expect(NeedsStage(Slot, obj, rowsOnly: true), "changing flag mode should report NeedsStage=true");
        for (int l = 0; l < Layers; l++)
        {
            uint w = WordAt(Slot, l >> 1);
            uint got = (l & 1) == 0 ? w & 0xffff : w >> 16;
            Expect(got == Row(obj, l), $"packed row {l} is {got}, not {Row(obj, l)} -- cx_plt.glsl reads it this way");
        }
        SetRow(obj, 2, 777);
        Expect(NeedsStage(Slot, obj), "a live colour change should make NeedsStage=true until restaged");
        Stage(Slot, obj);
        Expect(!NeedsStage(Slot, obj), "restaging after a colour change should clear NeedsStage");
        Clear(Slot);
        SceneDb.Objects.Free(obj);
        SceneDb.Objects.TakeDirty();
        back();
        (_colorWrites, _clamped) = (svColour, svClamped);
        return ok;
    }
}
