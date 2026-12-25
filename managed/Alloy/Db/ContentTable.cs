using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Framework;
using CX.Graphics;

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
    private static extern IntPtr cxrs_content_pool_new();
    [DllImport("cxrs")]
    private static extern void cxrs_content_pool_free(IntPtr pool);
    [DllImport("cxrs")]
    private static extern int cxrs_content_pool_take_span(IntPtr pool, int row, int len, uint* atOut);
    [DllImport("cxrs")]
    private static extern void cxrs_content_pool_release_span(IntPtr pool, int row);
    [DllImport("cxrs")]
    private static extern int cxrs_content_pool_top(IntPtr pool);
    [DllImport("cxrs")]
    private static extern int cxrs_content_pool_free_count(IntPtr pool);
    [DllImport("cxrs")]
    private static extern int cxrs_content_pool_row_len(IntPtr pool, int row);
    [DllImport("cxrs")]
    private static extern void cxrs_content_pool_freeze_limit(IntPtr pool);

    /// <summary>Pool entries a row of <paramref name="lanes"/> lanes takes: its on-mask, then its lanes.</summary>
    internal static int SpanOf(int lanes) => cxrs_content_span_of(lanes);

    /// <summary>Everything mutable, in one owner: context loss replaces the device half and a fresh session
    /// the rest, so no name from a dead device survives as a field nobody remembered to zero.</summary>
    private sealed class TableState : IDisposable
    {
        public Row[] Rows = new Row[InitialRows];
        /// <summary>Which recipe owns each row, or -1. A row's palette handles are re-read off it at every
        /// <see cref="Upload"/>: a palette map lands asynchronously, and the registry re-makes a texture under us.</summary>
        public int[] Owner = new int[InitialRows];
        /// <summary>A content row's object (<see cref="DbId.Value"/>), whose own uniforms it carries; 0 for the
        /// material's own row.</summary>
        public uint[] Obj = new uint[InitialRows];
        /// <summary>The content layout generation a row's lanes were filled against, -1 = fill it.</summary>
        public int[] Filled = new int[InitialRows];
        /// <summary>Bitset of allocated rows, lowest-index scan anchor, and O(1) indexes.</summary>
        public ulong[] LiveBits = new ulong[InitialRows / 64];
        public int FirstFreeWord;
        public readonly Dictionary<(int Recipe, uint Obj), int> ByObjRow = new();
        public readonly Dictionary<uint, int> ObjHead = new();
        public int[] ObjPrev = new int[InitialRows], ObjNext = new int[InitialRows];
        public readonly Dictionary<int, int> RecObjHead = new();
        public int[] RecPrev = new int[InitialRows], RecNext = new int[InitialRows];
        /// <summary>The lane pool: each row's on-mask entries, then its lanes.</summary>
        public PoolEntry[] Pool = new PoolEntry[256];
        /// <summary>Verus-verified span allocator handle in <c>cxrs</c> owning each row's pool range and free list.</summary>
        public IntPtr PoolAlloc;
        public long PoolSpilled;
        /// <summary>The materials whose first filled object row has been logged, by lane and by palette map.</summary>
        public readonly HashSet<string> Said = new(StringComparer.Ordinal), SaidPal = new(StringComparer.Ordinal);
        public int Used, Cap = MaxRows, Sized, DirtyLo = int.MaxValue, DirtyHi = -1;
        public long Uploads, HandleWrites, Spilled, ContentFills, FreeSerial, UploadWalks;
        /// <summary>Bumped by every row edit, so a copy of the rows knows when it is stale without comparing them.</summary>
        public long Version;
        /// <summary>Bumped by invalidations that do not bump <see cref="Version"/> (<see cref="TouchObject"/>, <see cref="ContextLost"/>).</summary>
        public long DirtyEpoch;
        /// <summary>Cached inputs from the last <see cref="UploadLocked"/> pass, backing the O(1) dirty gate.</summary>
        public long StampVersion = -1, StampDirtyEpoch = -1, StampContentEpochs = -1;
        public int StampTexSerial = -1, StampContentSettled = -1, StampUsed = -1;
        public ulong StampNullH;
        /// <summary>Uploads whose dirty span reached past the buffer, and so were HELD rather than dropped.</summary>
        public long Short;
        public ExtenderLog? Log;
        public int? CapOverride;
        public long SavedSpilled;
        public ExtenderLog? SavedLog;

        public TableState()
        {
            Array.Fill(Owner, -1);
            Array.Fill(ObjPrev, -1);
            Array.Fill(ObjNext, -1);
            Array.Fill(RecPrev, -1);
            Array.Fill(RecNext, -1);
            PoolAlloc = cxrs_content_pool_new();
        }

        public int PoolTop => cxrs_content_pool_top(PoolAlloc);
        public int FreeSpanCount => cxrs_content_pool_free_count(PoolAlloc);
        public int SpanLen(int row) => cxrs_content_pool_row_len(PoolAlloc, row);

        public void Dispose()
        {
            if (PoolAlloc == IntPtr.Zero) return;
            cxrs_content_pool_free(PoolAlloc);
            PoolAlloc = IntPtr.Zero;
        }
    }

    private static TableState _st = new();
    /// <summary>One lock over the rows. A row is written where its RECIPE is interned or its record staged (the
    /// scene feed) and read where the block is uploaded (the Alloy bracket), which are not the same thread; the
    /// writes are per material and the read walks live rows via <see cref="TableState.LiveBits"/>.</summary>
    private static readonly object _lock = new();

    internal static void Attach(ExtenderLog log) => _st.Log = log;

    internal static int Used => Volatile.Read(ref _st.Used);
    internal static int Cap => Volatile.Read(ref _st.Cap);
    internal static long FreeSerial => Volatile.Read(ref _st.FreeSerial);
    internal static bool HasRoom => Used < Cap;

    /// <summary>True when fewer than <c>1 / <paramref name="share"/></c> of the soft limit (or pool) remain free,
    /// triggering idle-model eviction without blocking live allocations.</summary>
    internal static bool Short(int share)
    {
        if (share <= 0) return false;
        lock (_lock)
        {
            TableState s = _st;
            int lim = s.CapOverride ?? SoftRowLimit;
            return RustHost.P18DbSceneContentShortPressure(s.Used, lim, s.PoolTop, MaxPool, share);
        }
    }

    /// <summary>Smaller row cap for self-checks only; restores the live spill count and log on reset.</summary>
    internal static int? CapOverride
    {
        get { lock (_lock) return _st.CapOverride; }
        set
        {
            lock (_lock)
            {
                TableState s = _st;
                if (value.HasValue && !s.CapOverride.HasValue)
                {
                    s.SavedSpilled = s.Spilled;
                    s.SavedLog = s.Log;
                    s.Log = null;
                }
                else if (!value.HasValue && s.CapOverride.HasValue)
                {
                    s.Spilled = s.SavedSpilled;
                    s.Log = s.SavedLog;
                    s.SavedLog = null;
                }
                s.CapOverride = value;
                s.Cap = value.HasValue ? Math.Clamp(value.Value, 1, MaxRows) : MaxRows;
                s.FirstFreeWord = 0;
            }
        }
    }

    private static void Link<TKey>(Dictionary<TKey, int> heads, int[] prev, int[] next, TKey key, int row)
        where TKey : notnull
    {
        int head = heads.TryGetValue(key, out int h) ? h : -1;
        prev[row] = -1;
        next[row] = head;
        if (head >= 0) prev[head] = row;
        heads[key] = row;
    }

    private static void Unlink<TKey>(Dictionary<TKey, int> heads, int[] prev, int[] next, TKey key, int row)
        where TKey : notnull
    {
        int p = prev[row], n = next[row];
        if (p >= 0) next[p] = n;
        else if (n >= 0) heads[key] = n;
        else heads.Remove(key);
        if (n >= 0) prev[n] = p;
        prev[row] = -1;
        next[row] = -1;
    }

    /// <summary>A content pair's row for recipe <paramref name="recipe"/>'s material, or -1 when the table is full (the
    /// pair then reads every uniform's own default). Its lanes are filled at the next <see cref="Upload"/>.</summary>
    internal static int Alloc(int recipe)
    {
        lock (_lock) return AllocLocked(recipe, 0);
    }

    /// <summary>Existing row carrying object <paramref name="obj"/>'s uniforms over <paramref name="recipe"/>, or -1.</summary>
    internal static int TryObjectRow(int recipe, uint obj)
    {
        if (obj == 0) return -1;
        lock (_lock) return _st.ByObjRow.TryGetValue((recipe, obj), out int found) ? found : -1;
    }

    /// <summary>The row carrying object <paramref name="obj"/>'s own uniforms over recipe <paramref name="recipe"/>'s
    /// material: found, or made. -1 when the table is full -- the record then keeps the material's row.</summary>
    internal static int ObjectRow(int recipe, uint obj)
    {
        lock (_lock)
        {
            TableState s = _st;
            if (obj == 0)
            {
                for (int w = 0; w < s.LiveBits.Length; w++)
                    for (ulong b = s.LiveBits[w]; b != 0; b &= b - 1)
                    {
                        int r = (w << 6) + BitOperations.TrailingZeroCount(b);
                        if (s.Owner[r] == recipe && s.Obj[r] == 0) return r;
                    }
                return AllocLocked(recipe, 0);
            }
            if (s.ByObjRow.TryGetValue((recipe, obj), out int found)) return found;
            return AllocLocked(recipe, obj);
        }
    }

    private static void GrowRowsLocked(TableState s, int target)
    {
        int cap = Math.Min(MaxRows, Math.Max(s.Rows.Length, (target + 63) & ~63));
        int oldLen = s.Rows.Length;
        if (cap <= oldLen) return;
        Array.Resize(ref s.Rows, cap);
        Array.Resize(ref s.Owner, cap);
        Array.Resize(ref s.Obj, cap);
        Array.Resize(ref s.Filled, cap);
        Array.Resize(ref s.ObjPrev, cap);
        Array.Resize(ref s.ObjNext, cap);
        Array.Resize(ref s.RecPrev, cap);
        Array.Resize(ref s.RecNext, cap);
        Array.Resize(ref s.LiveBits, cap >> 6);
        Array.Fill(s.Owner, -1, oldLen, cap - oldLen);
        Array.Fill(s.ObjPrev, -1, oldLen, cap - oldLen);
        Array.Fill(s.ObjNext, -1, oldLen, cap - oldLen);
        Array.Fill(s.RecPrev, -1, oldLen, cap - oldLen);
        Array.Fill(s.RecNext, -1, oldLen, cap - oldLen);
        s.FirstFreeWord = Math.Min(s.FirstFreeWord, oldLen >> 6);
    }

    private static int TakeFreeLocked(TableState s, int startWord, int maxWord, int recipe, uint obj)
    {
        for (int w = startWord; w < maxWord; w++)
        {
            ulong free = ~s.LiveBits[w];
            if (free == 0) continue;
            int r = (w << 6) + BitOperations.TrailingZeroCount(free);
            if (r >= s.Cap) break;
            ulong nextBits = s.LiveBits[w] | (1ul << (r & 63));
            s.LiveBits[w] = nextBits;
            s.FirstFreeWord = nextBits == ulong.MaxValue ? w + 1 : w;
            s.Owner[r] = recipe;
            s.Obj[r] = obj;
            s.Filled[r] = -1;
            Volatile.Write(ref s.Used, s.Used + 1);
            s.Rows[r] = default;
            if (obj != 0)
            {
                s.ByObjRow[(recipe, obj)] = r;
                Link(s.ObjHead, s.ObjPrev, s.ObjNext, obj, r);
                Link(s.RecObjHead, s.RecPrev, s.RecNext, recipe, r);
            }
            Touch(r);
            return r;
        }
        return -1;
    }

    private static int AllocLocked(int recipe, uint obj)
    {
        TableState s = _st;
        if (s.Used < s.Cap)
        {
            int capWords = (s.Cap + 63) >> 6;
            int hit = TakeFreeLocked(s, s.FirstFreeWord, Math.Min(s.LiveBits.Length, capWords), recipe, obj);
            if (hit >= 0) return hit;
            if (s.Rows.Length < s.Cap)
            {
                int prevWords = s.LiveBits.Length;
                GrowRowsLocked(s, Math.Min(s.Cap, s.Rows.Length * 2));
                hit = TakeFreeLocked(s, prevWords, Math.Min(s.LiveBits.Length, capWords), recipe, obj);
                if (hit >= 0) return hit;
            }
        }
        if (s.Spilled++ == 0)
            s.Log?.Always($"ContentTable: {s.Cap} rows is the table's whole capacity -- a further content material reads "
                        + "its uniforms' defaults and no palette maps, and a further object keeps its material's values");
        return -1;
    }

    /// <summary>Recipe <paramref name="recipe"/> is going: its row goes back, and so does every object row over it.
    /// A row another recipe already holds is left alone, because the retire paths may ask twice.</summary>
    internal static void Free(int row, int recipe)
    {
        lock (_lock)
        {
            TableState s = _st;
            if (s.Used == 0) return;
            if ((uint)row < (uint)s.Owner.Length && s.Owner[row] == recipe) FreeLocked(row);
            while (s.RecObjHead.TryGetValue(recipe, out int r)) FreeLocked(r);
        }
    }

    /// <summary>Object <paramref name="obj"/> has no uniforms of its own any more, or is gone: its rows go back.</summary>
    internal static void FreeObject(uint obj)
    {
        if (obj == 0) return;
        lock (_lock)
            while (_st.ObjHead.TryGetValue(obj, out int r)) FreeLocked(r);
    }

    /// <summary>Object <paramref name="obj"/>'s uniforms changed: its rows fill again at the next upload.</summary>
    internal static void TouchObject(uint obj)
    {
        if (obj == 0) return;
        lock (_lock)
        {
            TableState s = _st;
            for (int r = s.ObjHead.TryGetValue(obj, out int h) ? h : -1; r >= 0; r = s.ObjNext[r])
                s.Filled[r] = -1;
            Interlocked.Increment(ref s.DirtyEpoch);
        }
    }

    /// <summary>A recipe was given a palette map it lacked: the rows read theirs again at the next upload.</summary>
    internal static void PalettesMoved() => Interlocked.Increment(ref _st.DirtyEpoch);

    internal static long DirtyEpochForCheck => Volatile.Read(ref _st.DirtyEpoch);

    private static void FreeLocked(int row)
    {
        TableState s = _st;
        if (s.Owner[row] < 0) return;
        if (s.Obj[row] != 0)
        {
            s.ByObjRow.Remove((s.Owner[row], s.Obj[row]));
            Unlink(s.ObjHead, s.ObjPrev, s.ObjNext, s.Obj[row], row);
            Unlink(s.RecObjHead, s.RecPrev, s.RecNext, s.Owner[row], row);
        }
        s.Owner[row] = -1;
        s.Obj[row] = 0;
        Volatile.Write(ref s.Used, s.Used - 1);
        int w = row >> 6;
        s.LiveBits[w] &= ~(1ul << (row & 63));
        if (w < s.FirstFreeWord) s.FirstFreeWord = w;
        ReleaseSpan(row);
        s.Rows[row] = default;
        s.FreeSerial++;
        Touch(row);
    }

    /// <summary>Row <paramref name="row"/>'s pool span goes back, for a later row of that size or less.</summary>
    private static void ReleaseSpan(int row)
    {
        cxrs_content_pool_release_span(_st.PoolAlloc, row);
    }

    /// <summary>A pool span of <paramref name="len"/> entries for row <paramref name="row"/>: a freed one that fits, else
    /// the top, grown. False (counted, said once) past <see cref="MaxPool"/>; the row then states no lanes.</summary>
    private static bool TakeSpan(int row, int len)
    {
        TableState s = _st;
        uint at = 0;
        if (cxrs_content_pool_take_span(s.PoolAlloc, row, len, &at) == 0)
        {
            if (s.PoolSpilled++ == 0)
                s.Log?.Always($"ContentTable: the pool's {MaxPool} entries are spent -- a further content row reads "
                            + "its uniforms' defaults");
            return false;
        }
        int top = s.PoolTop;
        if (s.Pool.Length < top) Array.Resize(ref s.Pool, Math.Max(top, 2 * s.Pool.Length));
        s.Rows[row].CpAt = at;
        return true;
    }

    /// <summary>Fill row <paramref name="row"/>'s lanes for a stage laid out as <paramref name="ps"/>.</summary>
    internal static void FillRow(int row, MtrDef? mtr, ReadOnlySpan<ContentStage.Param> ps,
                                 IReadOnlyList<Seam.MaterialParams.ContentOverride>? overs)
    {
        lock (_lock) FillRowLocked(row, mtr, ps, overs);
    }

    private static void FillRowLocked(int row, MtrDef? mtr, ReadOnlySpan<ContentStage.Param> ps,
                                      IReadOnlyList<Seam.MaterialParams.ContentOverride>? overs)
    {
        TableState s = _st;
        Touch(row);
        int n = 0;
        foreach (ContentStage.Param p in ps) n = Math.Max(n, p.Lane + 1);
        n = Math.Min(n, ContentLanes);
        if (!TakeSpan(row, SpanOf(n))) { s.Rows[row].CpN = 0; return; }
        s.Rows[row].CpN = (uint)n;
        int masks = SpanOf(n) - n;
        s.Rows[row].CpLanes = s.Rows[row].CpAt + (uint)masks;
        if (n == 0) return;
        Span<PoolEntry> span = s.Pool.AsSpan((int)s.Rows[row].CpAt, SpanOf(n));
        ContentRows.Fill(span[..masks], MemoryMarshal.Cast<PoolEntry, Vector4>(span[masks..]), mtr, ps, overs);
        if (s.Log != null && mtr != null && s.Obj[row] != 0 && s.Said.Add(mtr.Name)) SayRow(row, mtr.Name, ps, overs?.Count ?? 0);
    }

    /// <summary>One line per material that has an object row, at the first: each lane as name=value, a lane its material
    /// does not state as name=off, up to <see cref="SayLanes"/>, so a content pair that draws wrong shows what it was handed.</summary>
    private static void SayRow(int row, string mtr, ReadOnlySpan<ContentStage.Param> ps, int overs)
    {
        var b = new System.Text.StringBuilder();
        b.Append($"ContentTable: row {row} for {mtr}, object {_st.Obj[row]}, {overs} override(s), {_st.Rows[row].CpN} lanes at {_st.Rows[row].CpAt}:");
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
    private static bool SetHandle(int row, int k, ulong handle)
    {
        ref ulong h = ref _st.Rows[row].Pal[k];
        if (h == handle) return false;
        h = handle;
        _st.HandleWrites++;
        return true;
    }

    private static void Touch(int row)
    {
        Volatile.Write(ref _st.Version, _st.Version + 1);
        if (row < _st.DirtyLo) _st.DirtyLo = row;
        if (row > _st.DirtyHi) _st.DirtyHi = row;
    }

    private static long ContentEpochsHash(int count)
    {
        long hash = count;
        for (int i = 0; i < count; i++)
            hash = hash * 31 + ContentPrograms.Epoch((int)ShaderFeature.Content0 + i);
        return hash;
    }

    /// <summary>Re-read every row's palette handles off its recipe, fill every row whose layout moved, push what changed
    /// and bind the block, in Alloy's bracket (on Vulkan the walk only). A map lands asynchronously and a pair's lanes
    /// are known only once its program built, so this is a per-frame walk of at most <see cref="MaxRows"/> rows. Bound
    /// on EVERY frame -- an unbound binding is an undefined read.</summary>
    internal static void Upload()
    {
        TableState s = Volatile.Read(ref _st);
        long version = Volatile.Read(ref s.Version);
        long dirtyEpoch = Volatile.Read(ref s.DirtyEpoch);
        int used = Volatile.Read(ref s.Used);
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

    private static void UploadLocked()
    {
        TableState s = _st;
        s.UploadWalks++;
        if (s.Used > 0)
        {
            int texSerial = TexRegistry.TableSerial;
            int settled = ContentPrograms.SettledSerial;
            long contentHash = ContentEpochsHash(ContentPrograms.Count);
            // a null handle is a GPU fault on AMD's driver, so every empty slot takes a stand-in's instead
            ulong nullH = AlloyRenderer.HandleFor(OwnedTextures.NullTid());
            for (int w = 0; w < s.LiveBits.Length; w++)
                for (ulong bits = s.LiveBits[w]; bits != 0; bits &= bits - 1)
                {
                    int r = (w << 6) + BitOperations.TrailingZeroCount(bits);
                    int owner = s.Owner[r];
                    if (owner < 0) continue;
                    FillIfDue(r, owner);
                    bool moved = false;
                    for (int k = 0; k < PalSlots; k++)
                    {
                        ulong h = DrawRecipe.PalHandle(owner, k);
                        moved |= SetHandle(r, k, h != 0 ? h : nullH);
                    }
                    if (moved)
                    {
                        Touch(r);
                        if (s.Obj[r] != 0 && DrawRecipe.Mtr(owner) is { } m && s.SaidPal.Add(m.Name))
                            s.Log?.Always($"ContentTable: row {r} for {m.Name} palette handles texture7..10 = "
                                        + $"{s.Rows[r].Pal[0]:x} {s.Rows[r].Pal[1]:x} {s.Rows[r].Pal[2]:x} {s.Rows[r].Pal[3]:x} (null stand-in {nullH:x})");
                    }
                }
            s.StampTexSerial = texSerial;
            s.StampContentSettled = settled;
            s.StampContentEpochs = contentHash;
            s.StampNullH = nullH;
        }
        s.DirtyLo = int.MaxValue; s.DirtyHi = -1;   // the Vulkan frame takes the rows through Snapshot
        Volatile.Write(ref s.StampDirtyEpoch, Volatile.Read(ref s.DirtyEpoch));
        Volatile.Write(ref s.StampVersion, s.Version);
        Volatile.Write(ref s.StampUsed, s.Used);
    }

    /// <summary>Fill every row whose layout or object values moved, for a reader with no world frame to do it: the GUI,
    /// whose doll may be all there is on screen.</summary>
    internal static void FillDue()
    {
        lock (_lock)
        {
            TableState s = _st;
            if (s.Used == 0) return;
            for (int w = 0; w < s.LiveBits.Length; w++)
                for (ulong bits = s.LiveBits[w]; bits != 0; bits &= bits - 1)
                {
                    int r = (w << 6) + BitOperations.TrailingZeroCount(bits);
                    if (s.Owner[r] >= 0) FillIfDue(r, s.Owner[r]);
                }
        }
    }

    /// <summary>Every owned texture a live row's palette slots hold, marked drawn this frame, and how many slots held one: the
    /// rows are resolved to indices only when they change, so a palette drawn every frame looks idle. Cold: an eviction's.</summary>
    internal static int HoldTextures()
    {
        lock (_lock)
        {
            TableState s = _st;
            int held = 0;
            if (s.Used == 0) return 0;
            for (int w = 0; w < s.LiveBits.Length; w++)
                for (ulong bits = s.LiveBits[w]; bits != 0; bits &= bits - 1)
                {
                    ref readonly Row r = ref s.Rows[(w << 6) + BitOperations.TrailingZeroCount(bits)];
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
    }

    /// <summary>A golden's row, its last palette slot holding owned name <paramref name="gl"/>; given back by <see cref="Free"/>
    /// of <see cref="int.MaxValue"/>.</summary>
    internal static int HoldFixture(uint gl)
    {
        lock (_lock)
        {
            int row = AllocLocked(int.MaxValue, 0);
            if (row >= 0) SetHandle(row, PalSlots - 1, VkTextures.HandleOf(gl));
            return row;
        }
    }

    /// <summary>Row <paramref name="r"/>'s lanes, when they are older than its pair's layout. An owner past the recipe
    /// table is a golden's, filled by hand.</summary>
    private static void FillIfDue(int r, int owner)
    {
        TableState s = _st;
        if ((uint)owner >= DrawRecipe.Max) return;
        int epoch = ContentPrograms.Epoch(DrawRecipe.Feat(owner));
        if (s.Filled[r] == epoch) return;
        FillRowLocked(r, DrawRecipe.Mtr(owner), ContentPrograms.Params(DrawRecipe.Feat(owner)),
                      Seam.MaterialParams.ContentOverrides(s.Obj[r]));
        s.Filled[r] = epoch;
        s.ContentFills++;
    }

    internal static long Version => Volatile.Read(ref _st.Version);

    private static int LiveRowExtentLocked(TableState s)
    {
        if (s.Used == 0) return 0;
        for (int w = s.LiveBits.Length - 1; w >= 0; w--)
        {
            ulong bits = s.LiveBits[w];
            if (bits != 0) return (w << 6) + (64 - BitOperations.LeadingZeroCount(bits));
        }
        return 0;
    }

    /// <summary>The GPU block: 16-byte <c>uConHdr</c> (<c>rowCount, rowCount * 3, 0, 0</c>), the live prefix of row
    /// headers, and the lane pool (one zero entry when empty). Copied into <paramref name="into"/>; returns byte length.</summary>
    internal static int Snapshot(ref byte[] into) => Snapshot(ref into, out _);

    /// <inheritdoc cref="Snapshot(ref byte[])"/>
    internal static int Snapshot(ref byte[] into, out int rowCount)
    {
        lock (_lock)
        {
            rowCount = LiveRowExtentLocked(_st);
            int pool = Math.Max(_st.PoolTop, 1);
            int rowBytes = rowCount * RowBytes;
            int n = BlockHeaderBytes + rowBytes + pool * sizeof(PoolEntry);
            if (into.Length < n) into = new byte[Math.Max(n, 2 * into.Length)];
            PoolEntry hdr = default;
            hdr[0] = (uint)rowCount;
            hdr[1] = (uint)(rowCount * RowWords);
            MemoryMarshal.Write(into.AsSpan(0, BlockHeaderBytes), in hdr);
            if (rowCount > 0)
                MemoryMarshal.AsBytes(_st.Rows.AsSpan(0, rowCount)).CopyTo(into.AsSpan(BlockHeaderBytes, rowBytes));
            Span<byte> lanes = into.AsSpan(BlockHeaderBytes + rowBytes, pool * sizeof(PoolEntry));
            if (_st.PoolTop == 0) lanes.Clear();
            else MemoryMarshal.AsBytes(_st.Pool.AsSpan(0, _st.PoolTop)).CopyTo(lanes);
            return n;
        }
    }

    /// <summary>Terminal per session: the buffer belonged to the lost device. The rows themselves are CPU
    /// state, and go up whole on the next <see cref="Upload"/>.</summary>
    internal static void ContextLost()
    {
        _st.Sized = 0;
        _st.DirtyLo = 0; _st.DirtyHi = Math.Max(0, _st.Rows.Length - 1);
        Interlocked.Increment(ref _st.DirtyEpoch);
    }

    /// <summary>Row <paramref name="row"/> as it stands, for the self-check and the live verifier.</summary>
    internal static Row RowAt(int row) => (uint)row < (uint)_st.Rows.Length ? _st.Rows[row] : default;

    /// <summary>Row <paramref name="row"/>'s lane <paramref name="lane"/> and whether its material states it.</summary>
    internal static (bool On, Vector4 Value) LaneAt(int row, int lane)
    {
        if ((uint)row >= (uint)_st.Rows.Length) return (false, default);
        Row r = _st.Rows[row];
        RustContentLaneAddr a = RustHost.P18DbSceneContentLaneAddr(lane, r.CpN, r.CpAt, r.CpLanes, _st.Pool.Length);
        if (a.Valid == 0) return (false, default);
        bool on = (_st.Pool[(int)a.MaskEntry][(int)a.MaskWord] & a.MaskBit) != 0;
        return (on, MemoryMarshal.Cast<PoolEntry, Vector4>(_st.Pool.AsSpan())[(int)a.LaneEntry]);
    }

    internal static string Note()
        => _st.Used == 0 && _st.Uploads == 0 ? ""
         : $"contenttable: {_st.Used}/{_st.Rows.Length} rows, {_st.Uploads} uploads, {_st.HandleWrites} handle writes, {_st.ContentFills} content fills"
         + $", {_st.PoolTop} pool entries"
         + (_st.Spilled == 0 ? "" : $", {_st.Spilled} SPILLED past {_st.Cap}")
         + (_st.PoolSpilled == 0 ? "" : $", {_st.PoolSpilled} SPILLED past the {MaxPool}-entry pool")
         + (_st.Short == 0 ? "" : $", {_st.Short} upload(s) HELD past the buffer's end");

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
        lock (_lock) SetHandle(row, 2, 0x1122334455667788ul);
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
        check.Expect(RowAt(row).Pal[2] == 0ul && _st.Owner[objRow] == -1 && Alloc(recipe: int.MaxValue) == row,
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
        lock (_lock)
        {
            TableState live = _st;
            _st = new TableState();
            try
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
                check.Expect(Used == Count && _st.Rows.Length >= Count && HasRoom,
                             $"table grew from {InitialRows} to {_st.Rows.Length} holding {Used} rows");

                byte[] snap = [];
                int snapBytes = Snapshot(ref snap, out int rowCount);
                ReadOnlySpan<uint> hdr = MemoryMarshal.Cast<byte, uint>(snap.AsSpan(0, BlockHeaderBytes));
                check.Expect(rowCount == Count && hdr[0] == Count && hdr[1] == Count * RowWords
                             && snapBytes == BlockHeaderBytes + Count * RowBytes + sizeof(PoolEntry),
                             $"snapshot header/length mismatched on grown table ({rowCount}, {snapBytes})");

                _st.Filled[10] = 5;
                _st.Filled[8500] = 5;
                TouchObject(8501u);
                check.Expect(_st.Filled[8500] == -1 && _st.Filled[10] == 5,
                             "TouchObject did not invalidate only the target object's row past 8192");

                // Simulate a recipe whose material row spilled (-1) yet owns object rows past 8192.
                Free(-1, Recipe);
                check.Expect(Used == 0 && _st.Owner[8999] == -1 && FreeSerial == serial0 + Count,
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
            finally { _st.Dispose(); _st = live; }
        }
    }

    /// <summary>The pool's books on a table of their own, so a session's rows are not in the sums; the swap needs no frame
    /// in flight, which boot and run-demo give it. Oracle: spans worked by hand, 82 entries each: one mask, 81 lanes.</summary>
    private static void PoolSelfCheck(Checker check)
    {
        lock (_lock)
        {
            TableState live = _st;
            _st = new TableState();
            try
            {
                TableState s = _st;
                for (int r = 0; r < 3; r++) check.Expect(TakeSpan(r, 82), "a span under the pool's limit was refused");
                check.Expect(s.Rows[0].CpAt == 0 && s.Rows[1].CpAt == 82 && s.Rows[2].CpAt == 164 && s.PoolTop == 246,
                             $"three spans of 82 do not sit end to end from 0 (top {s.PoolTop})");

                ReleaseSpan(1);
                ReleaseSpan(0);
                check.Expect(TakeSpan(3, 164) && s.Rows[3].CpAt == 0 && s.PoolTop == 246,
                             $"two freed neighbours do not serve a span of both (at {s.Rows[3].CpAt}, top {s.PoolTop})");
                ReleaseSpan(3);
                check.Expect(TakeSpan(4, 10) && s.Rows[4].CpAt == 0 && TakeSpan(5, 10) && s.Rows[5].CpAt == 10 && s.PoolTop == 246,
                             $"a freed span does not serve smaller rows from its start (at {s.Rows[4].CpAt}, {s.Rows[5].CpAt})");

                ReleaseSpan(2);
                check.Expect(s.PoolTop == 20, $"freeing the top span left the pool's top at {s.PoolTop}, not 20");
                ReleaseSpan(5);
                ReleaseSpan(4);
                check.Expect(s.PoolTop == 0 && s.FreeSpanCount == 0,
                             $"an empty table holds a pool of {s.PoolTop} entries and {s.FreeSpanCount} free spans");

                for (int r = 0; r < 4; r++) TakeSpan(r, 82);
                ReleaseSpan(2);
                ReleaseSpan(0);
                ReleaseSpan(1);
                check.Expect(TakeSpan(4, 246) && s.Rows[4].CpAt == 0 && s.PoolTop == 328,
                             $"three spans freed out of order do not merge (at {s.Rows[4].CpAt}, top {s.PoolTop})");
                ReleaseSpan(4);
                ReleaseSpan(3);

                byte[] into = new byte[32];
                check.Expect(Snapshot(ref into, out int emptyRows) == 32 && emptyRows == 0 && into.Length == 32,
                             "an empty table is not its 16-byte header and one zero entry, in the buffer it was given");
                ReadOnlySpan<uint> emptyHdr = MemoryMarshal.Cast<byte, uint>(into.AsSpan(0, BlockHeaderBytes));
                check.Expect(emptyHdr[0] == 0 && emptyHdr[1] == 0, "empty snapshot header is not zeroed");

                int r0 = Alloc(1);
                check.Expect(r0 == 0 && TakeSpan(r0, 82), "a span was refused on an empty pool");
                s.Pool[1][0] = BitConverter.SingleToUInt32Bits(1f);
                check.Expect(Snapshot(ref into, out int oneRow) == BlockHeaderBytes + RowBytes + 82 * 16 && oneRow == 1 && into.Length >= 64,
                             $"a pool that outgrew the copy took {into.Length} bytes, which grows again at the next row");
                ReadOnlySpan<uint> oneHdr = MemoryMarshal.Cast<byte, uint>(into.AsSpan(0, BlockHeaderBytes));
                check.Expect(oneHdr[0] == 1 && oneHdr[1] == RowWords, "single-row snapshot header is not (1, 3)");
                check.Expect(MemoryMarshal.Read<float>(into.AsSpan(BlockHeaderBytes + RowBytes + 16)) == 1f,
                             "the copy's lanes do not follow the header and the 1 live row");
                Free(r0, 1);

                cxrs_content_pool_freeze_limit(s.PoolAlloc);
                s.Rows[6].CpN = 3;
                FillRow(6, null, [new("p2", ContentStage.ParamKind.Float, 2)], null);
                check.Expect(s.PoolSpilled == 1 && s.Rows[6].CpN == 0 && s.SpanLen(6) == 0 && !LaneAt(6, 2).On,
                             "a row past the pool's limit is not counted and off");
            }
            finally { _st.Dispose(); _st = live; }
        }
    }

    // Given three rows: a live one with textures in its first and last slot, a live one with none, a freed one that had one
    // When an eviction holds what the rows draw
    // Then the two slots of the first hold, and nothing else does
    private static void HoldSelfCheck(Checker check)
    {
        lock (_lock)
        {
            TableState live = _st;
            _st = new TableState();
            try
            {
                int drawn = ObjectRow(int.MaxValue, 1u), bare = ObjectRow(int.MaxValue, 2u), gone = AllocLocked(int.MaxValue - 1, 0);
                uint a = VkTextures.NewName(), b = VkTextures.NewName();
                SetHandle(drawn, 0, VkTextures.HandleOf(a));
                SetHandle(drawn, PalSlots - 1, VkTextures.HandleOf(b));
                SetHandle(gone, 1, VkTextures.HandleOf(a));
                Free(gone, int.MaxValue - 1);
                int held = HoldTextures();
                check.Expect(bare >= 0 && held == 2, $"an eviction holds {held} palette slot(s) of the live rows, not the 2 that carry a texture");
            }
            finally { _st.Dispose(); _st = live; }
        }
    }

    /// <summary>Verifies <see cref="Upload"/> skips locking and walking when no table, texture, context, or program input moved.</summary>
    private static void DirtyGateSelfCheck(Checker check)
    {
        lock (_lock)
        {
            TableState live = _st;
            _st = new TableState();
            try
            {
                TableState s = _st;
                Upload();
                check.Expect(s.UploadWalks == 1 && s.DirtyLo == int.MaxValue && s.DirtyHi == -1,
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
                check.Expect(s.UploadWalks == 4 && s.DirtyLo == int.MaxValue && s.DirtyHi == -1,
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
            finally
            {
                _st.Dispose();
                _st = live;
            }
        }
    }
}
