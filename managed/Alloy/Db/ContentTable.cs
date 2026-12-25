using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using static CX.Framework.StructPlace;

namespace CX.Alloy.Db;

/// <summary>The CONTENT TABLE (<c>cx_conbuf.glsl</c>): what a content pair's stages need of their material and nothing
/// else in the world reads -- its parameters (<see cref="ContentRows"/>) and its four palette maps as bindless handles. A
/// row is per MATERIAL, or per OBJECT for a row carrying that object's own uniforms, so a record carries only its index,
/// in <c>feat.z</c>.</summary>
internal static unsafe partial class ContentTable
{
    /// <summary>SSBO binding of the table. A SHARED point (<see cref="SsboSlots.Shared"/> and up), rebound at
    /// every lit program bind: nothing else in the lit bracket claims it, and its other tenants rebind it.</summary>
    internal const uint Binding = SsboSlots.Content;

    /// <summary>Initial row capacity (64-row bitset multiple), soft limit triggering idle-model eviction, and sanity ceiling.</summary>
    internal const int InitialRows = 256, SoftRowLimit = 32768, MaxRows = 1 << 20;

    /// <summary>16-byte <c>uConHdr</c> (<c>rowCount, laneBase, 0, 0</c>) leading <c>CxContentBuf</c>, and uvec4 words per row.</summary>
    internal const int BlockHeaderBytes = 16;
    private const int RowWords = 3;

    /// <summary>Parameter lanes one content pair may take. A float parameter is one uniform component and one lane, so GL's
    /// guaranteed 1024 components per stage are 1024 lanes; a vec4-only pair reaches the guarantee at 256.</summary>
    internal const int ContentLanes = 1024;

    /// <summary>Sanity ceiling for the lane pool (16M uvec4s = 256 MiB).</summary>
    internal const int MaxPool = 1 << 24;

    /// <summary>Lanes one <c>uvec4</c> of a row's on-mask covers.</summary>
    private const int LanesPerMask = 128;

    /// <summary>Lanes a <see cref="SayRow"/> line names; a longer pair says how many it left out.</summary>
    private const int SayLanes = 128;

    /// <summary>Palette map slots a row carries, which is <see cref="AlloyRenderer.PalSlots"/>.</summary>
    internal const int PalSlots = AlloyRenderer.PalSlots;

    /// <summary>One row's header, as <c>cx_conbuf.glsl</c>'s <c>CxConRow</c> declares it under std430: every member
    /// 16-aligned, so the C# sequential layout is the GPU's byte for byte. Its lanes live in the pool after the rows.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Row
    {
        /// <summary><c>texture7</c>..<c>texture10</c> as bindless handles: <c>pal01</c> then <c>pal23</c>, each
        /// 64-bit handle low word first, which is how a <c>uvec2</c> reads it.</summary>
        public PaletteHandles Pal;
        /// <summary>The row's first pool entry (<c>cp.x</c>), where its on-mask starts.</summary>
        public uint CpAt;
        /// <summary>The row's lane count (<c>cp.y</c>); 0 = every parameter reads its GLSL default.</summary>
        public uint CpN;
        /// <summary>The pool entry of the row's lane 0 (<c>cp.z</c>), past its on-mask.</summary>
        public uint CpLanes;
        /// <summary><c>cp.w</c>, unused.</summary>
        public uint CpPadW;
    }

    /// <summary>One pool entry, a <c>uvec4</c> of <c>uConLanes</c>: 128 on-bits, or one lane's four floats as bits.</summary>
    [InlineArray(4)]
    internal struct PoolEntry { private uint _word; }

    /// <summary>The on-mask word holding lane <paramref name="lane"/>, in a row's <paramref name="masks"/>.</summary>
    internal static ref uint MaskWord(Span<PoolEntry> masks, int lane) => ref masks[lane / LanesPerMask][(lane / 32) & 3];

    /// <summary>Lane <paramref name="lane"/>'s bit in its <see cref="MaskWord"/>.</summary>
    internal static uint MaskBit(int lane) => 1u << (lane & 31);

    /// <summary>The four palette handles of a row.</summary>
    [InlineArray(PalSlots)]
    internal struct PaletteHandles { private ulong _handle; }

    /// <summary>Bytes per row header on the GPU.</summary>
    internal static int RowBytes => sizeof(Row);

    [DllImport("cxrs")]
    private static extern int cxrs_content_span_of(int lanes);
    [DllImport("cxrs")]
    private static extern IntPtr cxrs_content_new(int* layout, int n);
    [DllImport("cxrs")]
    private static extern void cxrs_content_free(IntPtr t);
    [DllImport("cxrs")]
    private static extern Head* cxrs_content_head(IntPtr t);
    [DllImport("cxrs")]
    private static extern int cxrs_content_row(IntPtr t, int recipe, uint obj, Make make);
    [DllImport("cxrs")]
    private static extern void cxrs_content_release(IntPtr t, int row, int recipe);
    [DllImport("cxrs")]
    private static extern void cxrs_content_object(IntPtr t, uint obj, int touched);
    [DllImport("cxrs")]
    private static extern void cxrs_content_stir(IntPtr t);
    [DllImport("cxrs")]
    private static extern void cxrs_content_drawn(IntPtr t, int on);
    [DllImport("cxrs")]
    private static extern int cxrs_content_ask(IntPtr t);
    [DllImport("cxrs")]
    private static extern void cxrs_content_passed(IntPtr t, int ask);
    [DllImport("cxrs")]
    private static extern int cxrs_content_short(IntPtr t, int share);
    [DllImport("cxrs")]
    private static extern int cxrs_content_live(IntPtr t, Live* rows, int n, long* version);
    [DllImport("cxrs")]
    private static extern Filled cxrs_content_fill_row(IntPtr t, Due* due, IntPtr mtr, int* head, int uniforms, int overs, char* text, int textLen);
    [DllImport("cxrs")]
    private static extern int cxrs_content_palettes(IntPtr t, Live* rows, ulong* handles, int n, ulong none);
    [DllImport("cxrs")]
    private static extern int cxrs_content_handle(IntPtr t, int row, int k, ulong handle);
    [DllImport("cxrs")]
    private static extern nuint cxrs_content_snapshot(IntPtr t, byte* into, nuint len, int* rows);
    [DllImport("cxrs")]
    private static extern int cxrs_content_lane(IntPtr t, int row, int lane, Vector4* value);
    [DllImport("cxrs")]
    private static extern int cxrs_content_at(IntPtr t, int row, Row* at, Live* whose, int* span);
    [DllImport("cxrs")]
    private static extern void cxrs_content_books(IntPtr t, int objects, Books* books);
    [DllImport("cxrs")]
    private static extern void cxrs_content_limit(IntPtr t, int cap, int freeze);

    /// <summary>Pool entries a row of <paramref name="lanes"/> lanes takes: its on-mask, then its lanes.</summary>
    internal static int SpanOf(int lanes) => cxrs_content_span_of(lanes);

    /// <summary>The words of the table read without its lock.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Head
    {
        /// <summary>Bumped by every row edit, so a copy of the rows knows when it is stale without comparing them.</summary>
        public long Version;
        /// <summary>Bumped by invalidations that do not bump <see cref="Version"/> (<see cref="TouchObject"/>, <see cref="ContextLost"/>).</summary>
        public long DirtyEpoch;
        public long FreeSerial;
        public int Used, Cap;
        /// <summary>Rows given back that a submit under way may still name.</summary>
        public int Parked;
    }

    /// <summary>What a row is asked for: one that is there, else a new one, or a new one at once.</summary>
    private enum Make { None, Missing, New }

    /// <summary>A live row and whose it is: a recipe's, and the object's whose own uniforms it carries (<see cref="DbId.Value"/>), 0
    /// for the material's own. <see cref="Filled"/> is the layout generation its lanes were filled against, -1 = fill it.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Live { public int Row, Owner; public uint Obj; public int Filled; }

    /// <summary>A row to fill, if it is still that owner's: -1 fills it whosever it is. -1 for <see cref="Epoch"/> notes none.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Due { public int Row, Owner; public uint Obj; public int Epoch; }

    private enum Filled { Gone, Yes, NoRoom, NoRoomFirst }

    [StructLayout(LayoutKind.Sequential)]
    private struct Books
    {
        public long Spilled, PoolSpilled, HandleWrites, ContentFills;
        public int Room, FirstFreeWord, PoolTop, FreeSpans, ObjectRows, Objects, Recipes, Pad;
    }

    /// <summary>Everything mutable, in one owner: the table Rust keeps (<c>cx_core::alloy::db::content_table</c>) with the words
    /// C# reads of it, what the last walk saw and what has been said.</summary>
    private sealed class TableState : IDisposable
    {
        public readonly IntPtr Table = Open();
        public readonly Head* Head;
        /// <summary>The materials whose first filled object row has been logged, by lane and by palette map.</summary>
        public readonly HashSet<string> Said = new(StringComparer.Ordinal), SaidPal = new(StringComparer.Ordinal);
        /// <summary>The live rows of a walk and four handles for each.</summary>
        public Live[] Rows = new Live[64];
        public ulong[] Handles = new ulong[64 * PalSlots];
        public long UploadWalks;
        /// <summary>The device whose frames read the rows (<see cref="DrawnOn"/>).</summary>
        public VkBackend? On;
        /// <summary>Cached inputs from the last <see cref="UploadLocked"/> pass, backing the O(1) dirty gate.</summary>
        public long StampVersion = -1, StampDirtyEpoch = -1, StampContentEpochs = -1;
        public int StampTexSerial = -1, StampContentSettled = -1, StampUsed = -1;
        public ulong StampNullH;
        public ExtenderLog? Log;
        public int? CapOverride;
        public ExtenderLog? SavedLog;

        public TableState() => Head = cxrs_content_head(Table);

        public void Dispose() => cxrs_content_free(Table);
    }

    /// <summary>An empty table of Rust's.</summary>
    private static IntPtr Open()
    {
        Head h; Row r; Live l; Due d; Books b;
        ReadOnlySpan<int> layout =
        [
            sizeof(Head), At(&h, &h.DirtyEpoch), At(&h, &h.FreeSerial), At(&h, &h.Used), At(&h, &h.Cap), At(&h, &h.Parked),
            sizeof(Row), At(&r, &r.CpAt), At(&r, &r.CpN), At(&r, &r.CpLanes),
            sizeof(Live), At(&l, &l.Owner), At(&l, &l.Obj), At(&l, &l.Filled),
            sizeof(Due), At(&d, &d.Owner), At(&d, &d.Obj), At(&d, &d.Epoch),
            sizeof(Books), At(&b, &b.Spilled), At(&b, &b.Room), At(&b, &b.FirstFreeWord), At(&b, &b.PoolTop), At(&b, &b.FreeSpans),
            At(&b, &b.ObjectRows),
        ];
        IntPtr t;
        fixed (int* at = layout) t = cxrs_content_new(at, layout.Length);
        return t != IntPtr.Zero ? t : throw new InvalidOperationException("the content table's structs are not Rust's");
    }

    private static TableState _st = new();
    /// <summary>One walk over the rows at a time: the world's upload and the panels' fill are not the same thread. The rows have a
    /// lock of their own in Rust, held for one call.</summary>
    private static readonly object _lock = new();

    internal static void Attach(ExtenderLog log) => _st.Log = log;

    /// <summary>The table, for <see cref="DrawRecipe.Audit"/> alone.</summary>
    internal static IntPtr TableForAudit => _st.Table;

    internal static int Used => Volatile.Read(ref _st.Head->Used);
    internal static int Cap => Volatile.Read(ref _st.Head->Cap);
    internal static long FreeSerial => Volatile.Read(ref _st.Head->FreeSerial);
    internal static bool HasRoom => Used + Parked < Cap;
    internal static int Parked => Volatile.Read(ref _st.Head->Parked);
    internal static long Version => Volatile.Read(ref _st.Head->Version);

    private static Books BooksOf(TableState s, bool objects = false)
    {
        Books b;
        cxrs_content_books(s.Table, objects ? 1 : 0, &b);
        return b;
    }

    private static Live WhoseIs(int row, out Row at) => WhoseIs(row, out at, out _);

    private static Live WhoseIs(int row, out Row at, out int span)
    {
        Live whose;
        fixed (Row* r = &at) fixed (int* n = &span)
            if (cxrs_content_at(_st.Table, row, r, &whose, n) != 0) return whose;
        at = default;
        span = 0;
        return new Live { Row = row, Owner = -1, Filled = -1 };
    }

    /// <summary>True when fewer than <c>1 / <paramref name="share"/></c> of the soft limit (or pool) remain free,
    /// triggering idle-model eviction without blocking live allocations.</summary>
    internal static bool Short(int share) => cxrs_content_short(_st.Table, share) != 0;

    /// <summary>Smaller row cap for self-checks only; restores the live spill count and log on reset.</summary>
    internal static int? CapOverride
    {
        get => _st.CapOverride;
        set
        {
            TableState s = _st;
            if (value.HasValue && !s.CapOverride.HasValue) (s.SavedLog, s.Log) = (s.Log, null);
            else if (!value.HasValue && s.CapOverride.HasValue) (s.Log, s.SavedLog) = (s.SavedLog, null);
            s.CapOverride = value;
            cxrs_content_limit(s.Table, value ?? -1, 0);
        }
    }

    private static int RowOf(int recipe, uint obj, Make make)
    {
        TableState s = _st;
        int row = cxrs_content_row(s.Table, recipe, obj, make);
        if (row == -2)
            s.Log?.Always($"ContentTable: {Cap} rows is the table's whole capacity -- a further content material reads "
                        + "its uniforms' defaults and no palette maps, and a further object keeps its material's values");
        return Math.Max(row, -1);
    }

    /// <summary>A content pair's row for recipe <paramref name="recipe"/>'s material, or -1 when the table is full (the
    /// pair then reads every uniform's own default). Its lanes are filled at the next <see cref="Upload"/>.</summary>
    internal static int Alloc(int recipe) => RowOf(recipe, 0, Make.New);

    /// <summary>Existing row carrying object <paramref name="obj"/>'s uniforms over <paramref name="recipe"/>, or -1.</summary>
    internal static int TryObjectRow(int recipe, uint obj) => obj == 0 ? -1 : RowOf(recipe, obj, Make.None);

    /// <summary>The row carrying object <paramref name="obj"/>'s own uniforms over recipe <paramref name="recipe"/>'s
    /// material: found, or made. -1 when the table is full -- the record then keeps the material's row.</summary>
    internal static int ObjectRow(int recipe, uint obj) => RowOf(recipe, obj, Make.Missing);

    /// <summary>Recipe <paramref name="recipe"/> is going: its row goes back, and so does every object row over it.
    /// A row another recipe already holds is left alone, because the retire paths may ask twice.</summary>
    internal static void Free(int row, int recipe)
    {
        if (Used != 0) cxrs_content_release(_st.Table, row, recipe);
    }

    /// <summary>Object <paramref name="obj"/> has no uniforms of its own any more, or is gone: its rows go back.</summary>
    internal static void FreeObject(uint obj)
    {
        if (obj != 0) cxrs_content_object(_st.Table, obj, 0);
    }

    /// <summary>Object <paramref name="obj"/>'s uniforms changed: its rows fill again at the next upload.</summary>
    internal static void TouchObject(uint obj)
    {
        if (obj != 0) cxrs_content_object(_st.Table, obj, 1);
    }

    /// <summary>A recipe was given a palette map it lacked: the rows read theirs again at the next upload.</summary>
    internal static void PalettesMoved() => cxrs_content_stir(_st.Table);

    internal static long DirtyEpochForCheck => Volatile.Read(ref _st.Head->DirtyEpoch);

    /// <summary>Fill row <paramref name="row"/>'s lanes for a stage laid out as <paramref name="ps"/>.</summary>
    internal static void FillRow(int row, MtrDef? mtr, ReadOnlySpan<ContentStage.Param> ps,
                                 IReadOnlyList<Seam.MaterialParams.ContentOverride>? overs)
        => FillRow(new Due { Row = row, Owner = -1, Epoch = -1 }, mtr, ps, overs);

    private static bool FillRow(Due due, MtrDef? mtr, ReadOnlySpan<ContentStage.Param> ps, IReadOnlyList<Seam.MaterialParams.ContentOverride>? overs)
    {
        TableState s = _st;
        Filled got;
        using (var w = new ContentRows.Words(mtr?.Name ?? "", ps, overs))
            fixed (int* head = w.Head) fixed (char* text = w.Text)
                got = cxrs_content_fill_row(s.Table, &due, mtr?.Rust ?? IntPtr.Zero, head, w.Uniforms, w.Overs, text, w.TextLen);
        GC.KeepAlive(mtr);
        if (got == Filled.NoRoomFirst)
            s.Log?.Always($"ContentTable: the pool's {MaxPool} entries are spent -- a further content row reads "
                        + "its uniforms' defaults");
        if (got == Filled.Yes && s.Log != null && mtr != null && !ps.IsEmpty && WhoseIs(due.Row, out Row at).Obj is not 0 and uint obj
            && at.CpN != 0 && s.Said.Add(mtr.Name)) SayRow(due.Row, obj, at, mtr.Name, ps, overs?.Count ?? 0);
        return got != Filled.Gone;
    }

    /// <summary>One line per material that has an object row, at the first: each lane as name=value, a lane its material
    /// does not state as name=off, up to <see cref="SayLanes"/>, so a content pair that draws wrong shows what it was handed.</summary>
    private static void SayRow(int row, uint obj, in Row at, string mtr, ReadOnlySpan<ContentStage.Param> ps, int overs)
    {
        var b = new System.Text.StringBuilder();
        b.Append($"ContentTable: row {row} for {mtr}, object {obj}, {overs} override(s), {at.CpN} lanes at {at.CpAt}:");
        foreach (ContentStage.Param p in ps[..Math.Min(ps.Length, SayLanes)])
        {
            (bool on, Vector4 v) = LaneAt(row, p.Lane);
            b.Append(on ? $" {p.Name}={v.X:G9}" : $" {p.Name}=off");
        }
        if (ps.Length > SayLanes) b.Append($" and {ps.Length - SayLanes} more");
        _st.Log!.Always(b.ToString());
    }

    /// <summary>One palette map's handle into row <paramref name="row"/>, slot <paramref name="k"/> of
    /// <see cref="PalSlots"/> (<c>texture7</c> is 0).</summary>
    private static void SetHandle(int row, int k, ulong handle) => cxrs_content_handle(_st.Table, row, k, handle);

    private static long ContentEpochsHash(int count)
    {
        long hash = count;
        for (int i = 0; i < count; i++)
            hash = hash * 31 + ContentPrograms.Epoch((int)ShaderFeature.Content0 + i);
        return hash;
    }

    /// <summary>Re-read every row's palette handles off its recipe, fill every row whose layout moved, in Alloy's bracket. A
    /// map lands asynchronously and a pair's lanes are known only once its program built, so every frame asks; one in which none
    /// of the walk's inputs moved takes no lock and calls nothing of the table's.</summary>
    internal static void Upload()
    {
        TableState s = Volatile.Read(ref _st);
        if (Volatile.Read(ref s.Head->Parked) != 0) AskPassed(s);
        long version = Volatile.Read(ref s.Head->Version);
        long dirtyEpoch = Volatile.Read(ref s.Head->DirtyEpoch);
        int used = Volatile.Read(ref s.Head->Used);
        if (used == 0)
        {
            if (Volatile.Read(ref s.StampUsed) == 0
                && version == Volatile.Read(ref s.StampVersion)
                && dirtyEpoch == Volatile.Read(ref s.StampDirtyEpoch))
                return;
            lock (_lock) UploadLocked();
            return;
        }
        int texSerial = TexRegistry.TableSerial;
        int settled = ContentPrograms.SettledSerial;
        long contentHash = ContentEpochsHash(ContentPrograms.Count);
        ulong nullH = AlloyRenderer.HandleFor(OwnedTextures.NullTid());
        if (Volatile.Read(ref s.StampUsed) == used
            && version == Volatile.Read(ref s.StampVersion)
            && dirtyEpoch == Volatile.Read(ref s.StampDirtyEpoch)
            && texSerial == s.StampTexSerial
            && settled == s.StampContentSettled
            && contentHash == s.StampContentEpochs
            && nullH == s.StampNullH)
            return;
        lock (_lock) UploadLocked();
    }

    /// <summary>A frame's list reads the rows: from now on one given back waits for the submit that may still name it.
    /// The session's device alone: a golden's own is gone before its last rows are.</summary>
    internal static void DrawnOn(VkBackend vk)
    {
        if (_st.On == null && vk == AlloyDevice.VulkanMade) ParkFor(vk);
    }

    private static void ParkFor(VkBackend vk)
    {
        _st.On = vk;
        cxrs_content_drawn(_st.Table, 1);
    }

    /// <summary>Asks the device when what is recorded by now has run, for the rows given back since the last ask. On its thread.</summary>
    private static void AskPassed(TableState s)
    {
        if (s.On is not { } vk) return;
        int ask = cxrs_content_ask(s.Table);
        if (ask != 0) vk.WhenPassed(vk.FreeStamp, Passed, ask);
    }

    private static readonly Action<int, bool> Passed = static (ask, _) => cxrs_content_passed(_st.Table, ask);

    /// <summary>The live rows as they are now, and the version they are of.</summary>
    private static Span<Live> LiveRows(TableState s, out long version)
    {
        while (true)
        {
            long at;
            int n;
            fixed (Live* rows = s.Rows) n = cxrs_content_live(s.Table, rows, s.Rows.Length, &at);
            version = at;
            if (n <= s.Rows.Length) return s.Rows.AsSpan(0, n);
            s.Rows = new Live[Math.Max(n, 2 * s.Rows.Length)];
        }
    }

    private static void UploadLocked()
    {
        TableState s = _st;
        s.UploadWalks++;
        // read ahead of what they stand for: what another thread moves meanwhile opens the gate again
        long dirtyEpoch = Volatile.Read(ref s.Head->DirtyEpoch);
        Span<Live> rows = LiveRows(s, out long version);
        int used = rows.Length;
        if (used > 0)
        {
            int texSerial = TexRegistry.TableSerial;
            int settled = ContentPrograms.SettledSerial;
            long contentHash = ContentEpochsHash(ContentPrograms.Count);
            // a null handle is a GPU fault on AMD's driver, so every empty slot takes a stand-in's instead
            ulong nullH = AlloyRenderer.HandleFor(OwnedTextures.NullTid());
            if (s.Handles.Length < used * PalSlots) s.Handles = new ulong[s.Rows.Length * PalSlots];
            Span<ulong> to = s.Handles;
            foreach (ref readonly Live r in rows)
            {
                if (FillIfDue(r)) version++;
                for (int k = 0; k < PalSlots; k++) to[k] = DrawRecipe.PalHandle(r.Owner, k);
                to = to[PalSlots..];
            }
            int moved;
            fixed (Live* r = rows) fixed (ulong* h = s.Handles) moved = cxrs_content_palettes(s.Table, r, h, used, nullH);
            version += moved;
            if (moved != 0) SayPalettes(s, rows, nullH);
            s.StampTexSerial = texSerial;
            s.StampContentSettled = settled;
            s.StampContentEpochs = contentHash;
            s.StampNullH = nullH;
        }
        Volatile.Write(ref s.StampDirtyEpoch, dirtyEpoch);
        Volatile.Write(ref s.StampVersion, version);
        Volatile.Write(ref s.StampUsed, used);
    }

    /// <summary>One line per material that has an object row, at the first whose palette maps moved.</summary>
    private static void SayPalettes(TableState s, ReadOnlySpan<Live> rows, ulong nullH)
    {
        foreach (ref readonly Live r in rows)
        {
            if (r.Filled == 0 || r.Obj == 0 || DrawRecipe.Mtr(r.Owner) is not { } m || !s.SaidPal.Add(m.Name)) continue;
            WhoseIs(r.Row, out Row at);
            s.Log?.Always($"ContentTable: row {r.Row} for {m.Name} palette handles texture7..10 = "
                        + $"{at.Pal[0]:x} {at.Pal[1]:x} {at.Pal[2]:x} {at.Pal[3]:x} (null stand-in {nullH:x})");
        }
    }

    /// <summary>Fill every row whose layout or object values moved, for a reader with no world frame to do it: the GUI,
    /// whose doll may be all there is on screen.</summary>
    internal static void FillDue()
    {
        if (Used == 0) return;
        lock (_lock)
            foreach (ref readonly Live r in LiveRows(_st, out _)) FillIfDue(r);
    }

    /// <summary>Every owned texture a live row's palette slots hold, marked drawn this frame, and how many slots held one: the
    /// rows are resolved to indices only when they change, so a palette drawn every frame looks idle. Cold: an eviction's.</summary>
    internal static int HoldTextures()
    {
        int held = 0;
        if (Used == 0) return 0;
        lock (_lock)
            foreach (ref readonly Live live in LiveRows(_st, out _))
            {
                WhoseIs(live.Row, out Row r);
                for (int k = 0; k < PalSlots; k++)
                {
                    uint gl = r.Pal[k] != 0 ? RustHost.P19TexVkGlOfHandle(r.Pal[k]) : 0;
                    if (gl == 0) continue;
                    VkTextures.Held(gl);
                    held++;
                }
            }
        return held;
    }

    /// <summary>A golden's row, its last palette slot holding owned name <paramref name="gl"/>; given back by <see cref="Free"/>
    /// of <see cref="int.MaxValue"/>.</summary>
    internal static int HoldFixture(uint gl)
    {
        int row = Alloc(int.MaxValue);
        if (row >= 0) SetHandle(row, PalSlots - 1, VkTextures.HandleOf(gl));
        return row;
    }

    /// <summary>Row <paramref name="r"/>'s lanes, when they are older than its pair's layout: true when they were filled. An owner
    /// past the recipe table is a golden's, filled by hand.</summary>
    private static bool FillIfDue(in Live r)
    {
        if ((uint)r.Owner >= DrawRecipe.Max) return false;
        int feat = DrawRecipe.Feat(r.Owner), epoch = ContentPrograms.Epoch(feat);
        return r.Filled != epoch
            && FillRow(new Due { Row = r.Row, Owner = r.Owner, Obj = r.Obj, Epoch = epoch }, DrawRecipe.Mtr(r.Owner), ContentPrograms.Params(feat),
                       Seam.MaterialParams.ContentOverrides(r.Obj));
    }

    /// <summary>The GPU block: 16-byte <c>uConHdr</c> (<c>rowCount, rowCount * 3, 0, 0</c>), the live prefix of row
    /// headers, and the lane pool (one zero entry when empty). Copied into <paramref name="into"/>; returns byte length.</summary>
    internal static int Snapshot(ref byte[] into) => Snapshot(ref into, out _);

    /// <inheritdoc cref="Snapshot(ref byte[])"/>
    internal static int Snapshot(ref byte[] into, out int rowCount)
    {
        while (true)
        {
            int n, rows;
            fixed (byte* to = into) n = (int)cxrs_content_snapshot(_st.Table, to, (nuint)into.Length, &rows);
            rowCount = rows;
            if (n <= into.Length) return n;
            into = new byte[Math.Max(n, 2 * into.Length)];
        }
    }

    /// <summary>Terminal per session: the buffer belonged to the lost device. The rows themselves are CPU
    /// state, and go up whole on the next <see cref="Upload"/>.</summary>
    internal static void ContextLost()
    {
        _st.On = null;
        cxrs_content_drawn(_st.Table, 0);
        cxrs_content_stir(_st.Table);
    }

    /// <summary>Row <paramref name="row"/> as it stands, for the self-check and the live verifier.</summary>
    internal static Row RowAt(int row) { WhoseIs(row, out Row at); return at; }

    /// <summary>Row <paramref name="row"/>'s lane <paramref name="lane"/> and whether its material states it.</summary>
    internal static (bool On, Vector4 Value) LaneAt(int row, int lane)
    {
        Vector4 v = default;
        int on = cxrs_content_lane(_st.Table, row, lane, &v);
        return (on == 2, v);
    }

    internal static string Note()
    {
        if (Used == 0) return "";
        Books b = BooksOf(_st);
        return $"contenttable: {Used}/{b.Room} rows, {b.HandleWrites} handle writes, {b.ContentFills} content fills"
             + $", {b.PoolTop} pool entries"
             + (b.Spilled == 0 ? "" : $", {b.Spilled} SPILLED past {Cap}")
             + (b.PoolSpilled == 0 ? "" : $", {b.PoolSpilled} SPILLED past the {MaxPool}-entry pool");
    }

    /// <summary>Off-device: the row layout against the GLSL declaration text, and the allocation contract. Oracle:
    /// <c>cx_conbuf.glsl</c>'s own declaration, its binding and lane count -- a second artifact rather
    /// than a restatement -- plus hand-written values through a row.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        string src = ShaderSource.Get("cx_conbuf.glsl");
        check.Expect(src.Contains($"#define CX_CP_MASK {LanesPerMask}") && src.Contains($"#define CX_CON_ROW_WORDS {RowWords}"),
          $"cx_conbuf.glsl does not declare CX_CP_MASK {LanesPerMask} and CX_CON_ROW_WORDS {RowWords}");
        check.Expect(src.Contains($"layout(std430, binding = {Binding}) readonly buffer CxContentBuf {{ uvec4 uConHdr; uvec4 uConWords[]; }};"),
          $"cx_conbuf.glsl does not declare CxContentBuf at binding {Binding}");
        // std430 over RowWords uvec4s: three 16-byte members
        check.Expect(RowBytes == RowWords * 16 && BlockHeaderBytes == sizeof(PoolEntry)
                     && Marshal.OffsetOf<Row>(nameof(Row.Pal)) == 0 && Marshal.OffsetOf<Row>(nameof(Row.CpAt)) == 32
                     && Marshal.OffsetOf<Row>(nameof(Row.CpN)) == 36 && Marshal.OffsetOf<Row>(nameof(Row.CpLanes)) == 40,
          $"the row is {RowBytes} bytes, or a member is not where std430 puts it (pal 0, cp.x 32, cp.y 36, cp.z 40)");
        check.Expect(SpanOf(0) == 0 && SpanOf(1) == 2 && SpanOf(128) == 129 && SpanOf(129) == 131 && SpanOf(1024) == 1032,
          "a row's span is not ceil(lanes / 128) mask entries plus one entry a lane");

        int row = Alloc(recipe: int.MaxValue);
        check.Expect(row >= 0, "the table would not allocate a row");
        if (row < 0) { log.Info("ContentTable.SelfCheck: FAILED"); return false; }
        SetHandle(row, 2, 0x1122334455667788ul);
        check.Expect(RowAt(row).Pal[2] == 0x1122334455667788ul && BitConverter.IsLittleEndian,
          "a palette handle did not land in its slot, or the host does not store it low word first as a uvec2 reads it");
        int objRow = ObjectRow(int.MaxValue, 7u);
        check.Expect(objRow >= 0 && objRow != row && ObjectRow(int.MaxValue, 7u) == objRow,
          "an object row is not its own, or a second ask makes another");
        MtrDef wide = MtrDef.Parse(System.Text.Encoding.ASCII.GetBytes(
            "customshaderfs wide\nparameter float p0 -1\nparameter float p79 16711680\nparameter float p130 0.5\n"), "wide_mat");
        var wps = new ContentStage.Param[131];
        for (int i = 0; i < wps.Length; i++) wps[i] = new($"p{i}", ContentStage.ParamKind.Float, i);
        long before = Version;
        FillRow(row, wide, wps, [new("", "p79", "255.000000 0.000000 0.000000 0.000000")]);
        check.Expect(Version > before, "filling a row left its version, so the block on the GPU keeps the old lanes");
        check.Expect(RowAt(row).CpN == 131 && LaneAt(row, 0) == (true, new Vector4(-1f, 0, 0, 0))
                     && LaneAt(row, 79) == (true, new Vector4(255f, 0, 0, 0)) && LaneAt(row, 130) == (true, new Vector4(0.5f, 0, 0, 0))
                     && !LaneAt(row, 1).On && !LaneAt(row, 129).On,
          "a 131-parameter pair did not get a lane for each, an object override past lane 12 did not land, or an unstated lane is on");
        Free(row, int.MaxValue);
        check.Expect(RowAt(row).Pal[2] == 0ul && WhoseIs(objRow, out _).Owner == -1 && Alloc(recipe: int.MaxValue) == row,
          "a freed row was not cleared, its object row outlived the recipe, or the row did not come back to the next ask");
        Free(row, int.MaxValue);
        PoolSelfCheck(check);
        TableScaleSelfCheck(check);
        DirtyGateSelfCheck(check);
        HoldSelfCheck(check);
        log.Info(check.Ok ? $"ContentTable.SelfCheck: passed ({InitialRows}..{MaxRows} rows of {RowBytes} bytes at binding {Binding})"
                          : "ContentTable.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>Dynamic row growth from <see cref="InitialRows"/> past 8192, snapshot header/prefix packing,
    /// orphan cleanup on <c>Free(-1, recipe)</c>, <see cref="TouchObject"/>, and <see cref="Short"/> pressure.
    /// Oracle: hand-computed counts, offsets, and row ranges.</summary>
    private static void TableScaleSelfCheck(Checker check)
    {
        using (new SetAsideForCheck(null))
        {
            check.Expect(InitialRows % 64 == 0 && SoftRowLimit < MaxRows, "row sizes align to 64-bit LiveBits words");
            const int Recipe = 42, Count = 9000;
            long serial0 = FreeSerial;
            for (int k = 0; k < Count; k++)
            {
                int r = ObjectRow(Recipe, (uint)(k + 1));
                check.Expect(r == k, $"row {k} landed at {r}");
                if (r != k) break;
            }
            check.Expect(Used == Count && BooksOf(_st).Room >= Count && HasRoom,
                         $"table grew from {InitialRows} to {BooksOf(_st).Room} holding {Used} rows");

            byte[] snap = [];
            int snapBytes = Snapshot(ref snap, out int rowCount);
            ReadOnlySpan<uint> hdr = MemoryMarshal.Cast<byte, uint>(snap.AsSpan(0, BlockHeaderBytes));
            check.Expect(rowCount == Count && hdr[0] == Count && hdr[1] == Count * RowWords
                         && snapBytes == BlockHeaderBytes + Count * RowBytes + sizeof(PoolEntry),
                         $"snapshot header/length mismatched on grown table ({rowCount}, {snapBytes})");

            foreach (int filled in (int[])[10, 8500]) FillRow(new Due { Row = filled, Owner = Recipe, Obj = (uint)filled + 1, Epoch = 5 }, null, default, null);
            TouchObject(8501u);
            check.Expect(WhoseIs(8500, out _).Filled == -1 && WhoseIs(10, out _).Filled == 5,
                         "TouchObject did not invalidate only the target object's row past 8192");

            // Simulate a recipe whose material row spilled (-1) yet owns object rows past 8192.
            Free(-1, Recipe);
            check.Expect(Used == 0 && WhoseIs(8999, out _).Owner == -1 && FreeSerial == serial0 + Count,
                         "Free(-1, recipe) did not release all object rows owned by a spilled material recipe");

            CapOverride = 16;
            for (int k = 0; k < 15; k++) Alloc(Recipe);
            check.Expect(!Short(16), "Short(16) fired while 1 of 16 rows stayed free");
            int last = Alloc(Recipe);
            check.Expect(Short(16) && !HasRoom, "Short(16) did not fire on a full 16-row table");
            Free(last, Recipe);
            check.Expect(!Short(16) && HasRoom, "Short(16) did not clear after freeing a row");
            Free(-1, Recipe);
            CapOverride = null;
        }
    }

    /// <summary>The pool's books on a table of their own, so a session's rows are not in the sums. Oracle: spans worked by hand;
    /// 81 lanes take 82 entries, one mask and 81 lanes, 162 take 164, 9 take 10 and 244 take 246.</summary>
    private static void PoolSelfCheck(Checker check)
    {
        using (new SetAsideForCheck(null))
        {
            static ContentStage.Param[] Lanes(int n) => [.. System.Linq.Enumerable.Range(0, n).Select(static k => new ContentStage.Param($"p{k}", ContentStage.ParamKind.Float, k))];
            // recipe r's row r, with n lanes, and where they start
            static uint Take(int r, int n) { int row = ObjectRow(r, 0); FillRow(row, null, Lanes(n), null); return RowAt(row).CpAt; }
            static void Give(int r) => Free(ObjectRow(r, 0), r);
            static int Top() => BooksOf(_st).PoolTop;

            check.Expect(Take(0, 81) == 0 && Take(1, 81) == 82 && Take(2, 81) == 164 && Top() == 246,
                     $"three spans of 82 do not sit end to end from 0 (top {Top()})");
            Give(1); Give(0);
            check.Expect(Take(3, 162) == 0 && Top() == 246, $"two freed neighbours do not serve a span of both (top {Top()})");
            Give(3);
            check.Expect(Take(4, 9) == 0 && Take(5, 9) == 10 && Top() == 246, $"a freed span does not serve smaller rows from its start (top {Top()})");
            Give(2);
            check.Expect(Top() == 20, $"freeing the top span left the pool's top at {Top()}, not 20");
            Give(5); Give(4);
            check.Expect(Top() == 0 && BooksOf(_st).FreeSpans == 0, $"an empty table holds a pool of {Top()} entries and {BooksOf(_st).FreeSpans} free spans");

            for (int r = 0; r < 4; r++) Take(r, 81);
            Give(2); Give(0); Give(1);
            check.Expect(Take(4, 244) == 0 && Top() == 328, $"three spans freed out of order do not merge (top {Top()})");
            Give(4); Give(3);

            byte[] into = new byte[32];
            check.Expect(Snapshot(ref into, out int emptyRows) == 32 && emptyRows == 0 && into.Length == 32,
                     "an empty table is not its 16-byte header and one zero entry, in the buffer it was given");
            ReadOnlySpan<uint> emptyHdr = MemoryMarshal.Cast<byte, uint>(into.AsSpan(0, BlockHeaderBytes));
            check.Expect(emptyHdr[0] == 0 && emptyHdr[1] == 0, "empty snapshot header is not zeroed");

            int r0 = Alloc(1);
            FillRow(r0, MtrDef.Parse("parameter float p0 1\n"u8, "one"), Lanes(81), null);
            check.Expect(r0 == 0 && Snapshot(ref into, out int oneRow) == BlockHeaderBytes + RowBytes + 82 * 16 && oneRow == 1 && into.Length >= 64,
                     $"a pool that outgrew the copy took {into.Length} bytes, which grows again at the next row");
            ReadOnlySpan<uint> oneHdr = MemoryMarshal.Cast<byte, uint>(into.AsSpan(0, BlockHeaderBytes));
            check.Expect(oneHdr[0] == 1 && oneHdr[1] == RowWords, "single-row snapshot header is not (1, 3)");
            check.Expect(MemoryMarshal.Read<float>(into.AsSpan(BlockHeaderBytes + RowBytes + 16)) == 1f,
                     "the copy's lanes do not follow the header and the 1 live row");
            Free(r0, 1);

            cxrs_content_limit(_st.Table, 0, freeze: 1);
            int refused = Alloc(6);
            FillRow(refused, null, [new("p2", ContentStage.ParamKind.Float, 2)], null);
            check.Expect(BooksOf(_st).PoolSpilled == 1 && RowAt(refused).CpN == 0 && Top() == 0 && !LaneAt(refused, 2).On,
                     "a row past the pool's limit is not counted and off");
        }
    }

    // Given three rows: a live one with textures in its first and last slot, a live one with none, a freed one that had one
    // When an eviction holds what the rows draw
    // Then the two slots of the first hold, and nothing else does
    private static void HoldSelfCheck(Checker check)
    {
        using (new SetAsideForCheck(null))
        {
            int drawn = ObjectRow(int.MaxValue, 1u), bare = ObjectRow(int.MaxValue, 2u), gone = Alloc(int.MaxValue - 1);
            uint a = VkTextures.NewName(), b = VkTextures.NewName();
            SetHandle(drawn, 0, VkTextures.HandleOf(a));
            SetHandle(drawn, PalSlots - 1, VkTextures.HandleOf(b));
            SetHandle(gone, 1, VkTextures.HandleOf(a));
            Free(gone, int.MaxValue - 1);
            int held = HoldTextures();
            check.Expect(bare >= 0 && held == 2, $"an eviction holds {held} palette slot(s) of the live rows, not the 2 that carry a texture");
        }
    }

    /// <summary>Verifies <see cref="Upload"/> skips locking and walking when no table, texture, context, or program input moved.</summary>
    /// <summary>On a golden's device: a row a submitted list may name is not handed on before that list has run.</summary>
    internal static void ParkForCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        bool Runs(string list) => vk.Submit(new CommandList(list, 256, log));
        using (new SetAsideForCheck(null))
        {
            ParkFor(vk);
            int row = Alloc(int.MaxValue);
            SetHandle(row, 1, 5);
            Free(row, int.MaxValue);
            int next = Alloc(int.MaxValue - 1);
            Upload();
            check.Expect(row >= 0 && next != row && (Used, Parked) == (1, 1) && RowAt(row).Pal[1] == 5,
                $"content rows: row {row} was given back, the next is {next}, {Used} are used and {Parked} wait for the GPU");
            check.Expect(Runs("golden content rows") && vk.WaitSubmitted() && Runs("golden content rows landed") && Parked == 0 && Alloc(int.MaxValue) == row,
                $"content rows: {Parked} still wait after the GPU finished, or row {row} was not the next to be had");
            Free(row, int.MaxValue);
            ContextLost();
            check.Expect((Used, Parked) == (1, 0), $"content rows: {Parked} wait for a device that is gone");
        }
    }

    private static void DirtyGateSelfCheck(Checker check)
    {
        using (new SetAsideForCheck(null))
        {
            TableState s = _st;
            Upload();
            check.Expect(s.UploadWalks == 1,
                         $"initial empty Upload walked {s.UploadWalks} times");
            Upload();
            check.Expect(s.UploadWalks == 1, $"clean empty Upload did not short-circuit ({s.UploadWalks})");

            int r = ObjectRow(int.MaxValue, 11u);
            Upload();
            check.Expect(r >= 0 && s.UploadWalks == 2, $"Upload did not run after allocating row ({s.UploadWalks})");
            Upload();
            check.Expect(s.UploadWalks == 2, $"clean populated Upload did not short-circuit ({s.UploadWalks})");

            TouchObject(11u);
            Upload();
            check.Expect(s.UploadWalks == 3, $"TouchObject did not invalidate Upload gate ({s.UploadWalks})");
            Upload();
            check.Expect(s.UploadWalks == 3, $"clean Upload after TouchObject did not short-circuit ({s.UploadWalks})");

            ContextLost();
            Upload();
            check.Expect(s.UploadWalks == 4,
                         $"ContextLost did not invalidate Upload gate ({s.UploadWalks})");
            Upload();
            check.Expect(s.UploadWalks == 4, $"clean Upload after ContextLost did not short-circuit ({s.UploadWalks})");

            TexRegistry.BumpTableSerialForCheck();
            Upload();
            check.Expect(s.UploadWalks == 5, $"TexRegistry.TableSerial bump did not invalidate Upload gate ({s.UploadWalks})");
            Upload();
            check.Expect(s.UploadWalks == 5, $"clean Upload after TexRegistry change did not short-circuit ({s.UploadWalks})");

            Free(r, int.MaxValue);
            Upload();
            check.Expect(s.UploadWalks == 6 && Used == 0, $"Free did not run Upload clear pass ({s.UploadWalks})");
            Upload();
            check.Expect(s.UploadWalks == 6, $"clean empty Upload after Free did not short-circuit ({s.UploadWalks})");
        }
    }
}
