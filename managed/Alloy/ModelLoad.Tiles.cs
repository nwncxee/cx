using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The tile models of an area load, read ahead out of the area message itself -- the area's own tiles,
/// not every model its tileset declares. The peek does NOT anchor at <c>CNWTileSetManager::GetTileSet</c>: a
/// VARIABLE grass block sits between that call and the first tile, so the cursor there names no tile record. It
/// anchors on the loop's own first <c>CNWTileSet::GetTileData</c>, whose id is the oracle the shape is proved against.</summary>
internal static unsafe partial class ModelLoad
{
    private static ExtenderLog? _tileLog;
    private static TileSetGetTileDataFn* _tileGetDataSlot;
    private static bool _tileArmed;

    /// <summary>The three <c>ReadINT</c>s that open a tile record: id, orientation, height.</summary>
    private const int TileInts = 3;
    /// <summary>Bits of the record's flags word that each add one optional <c>ReadBYTE</c>. Only the low byte
    /// is tested (<c>0x01</c> .. <c>0x80</c>) on both builds.</summary>
    private const int TileFlagMask = 0xff;   // not-an-offset: the flags word's low byte, one optional ReadBYTE per set bit
    /// <summary>Tile records one area may have before the peek refuses it. The biggest stock area grid is
    /// 32x32; this leaves two orders of magnitude of headroom and still bounds a nonsense width*height.</summary>
    private const int MaxTileRecords = 1 << 16;

    /// <summary>The tileset <c>LoadArea</c> is about to index, and the area it is loading: together they say a
    /// tile block is coming and how many records it has. Cleared when the block ends, so the same
    /// <c>GetTileData</c> from <c>CNWCArea::SetTile</c> @0x708e60 mid-game peeks nothing.</summary>
    private static IntPtr _tileSet, _tileArea;
    /// <summary>The ids read ahead, in loop order. Grown once per area at most; the walk is the only writer.</summary>
    private static int[] _tileIds = new int[1024];
    private static int _tileTotal, _tileSeen;
    private static bool _tilePeeked, _tileBlockOff;
    private static int _tileStood;
    /// <summary>Ids already offered for this block: one area uses a tile many times over, and the repeats
    /// then cost neither a <c>GetTileData</c> nor a resref read.</summary>
    private static readonly HashSet<int> _tileKinds = new();
    /// <summary>What the last block read ahead, for the <c>[load]</c> line.</summary>
    internal static int TileOffers;

    /// <summary>The hook install. Refuses loudly and installs nothing when the symbol or an offset is missing:
    /// the engine then reads every tile model on the main thread, as it does without CX. Not <c>CNWTile::SetID</c>,
    /// the store just before it: on Windows that is four bytes, too short for funchook's jump.</summary>
    internal static void InstallTiles(ExtenderLog log, HookService hooks)
    {
        _tileLog = log;
        SelfCheckGuard.Run("ModelLoad.Tiles.SelfCheck", log, () =>
        {
            SelfCheckTiles(log);
            SelfCheckAreaKey(log);
        });
        if (!SymbolMap.Require(log, "ModelLoad.Tiles", SymbolMap.TileSetGetTileData)
            || !EngineLayout.Require(log, "ModelLoad.Tiles", "CNWMessage", "CNWCArea", "CNWTileSet", "CNWTileData"))
            return;
        _tileGetDataSlot = hooks.ChainTileSetGetTileData(&OnTileGetData, 100);
        if (_tileGetDataSlot == null)
        {
            log.Always("ModelLoad.Tiles: REFUSED -- CNWTileSet::GetTileData did not hook; the engine reads every tile "
                       + "model on the main thread");
            return;
        }
        _tileArmed = true;
        log.Info("ModelLoad.Tiles: watching LoadArea's tile loop -- the first tile's GetTileData reads the rest of the "
                 + "grid out of the message and offers their models in the order the loop will use them");
    }

    /// <summary>Called at <c>LoadArea</c> entry, before the engine has read anything of this area. The
    /// tile block state starts clean and the stand-down from a previous area is lifted.</summary>
    private static void ResetTilesForArea(IntPtr area)
    {
        ResetTiles();
        _tileArea = area;
        _tileBlockOff = false;
    }

    /// <summary><c>LoadArea</c> returned: a tileset asked for outside it (the module load asks for its areas'
    /// tilesets and reads their data) is not a tile block.</summary>
    internal static void CloseTileWindow()
    {
        ResetTiles();
        _tileArea = IntPtr.Zero;
    }

    /// <summary>The block is over (or was never ours): nothing more is peeked until the next
    /// <c>GetTileSet</c>.</summary>
    private static void ResetTiles()
    {
        _tileSet = IntPtr.Zero;
        _tilePeeked = false;
        _tileSeen = 0;
        _tileTotal = 0;
        _tileKinds.Clear();
    }

    /// <summary>One tile id, mid-<c>LoadArea</c>: the loop asks the tileset it is loading for each record's data,
    /// right after reading the record's three ints. Cold -- once per tile -- and the read-ahead runs on the first.</summary>
    [UnmanagedCallersOnly]
    private static IntPtr OnTileGetData(IntPtr tileSet, int id)
    {
        if (_tileArmed && _armed && _tileArea != IntPtr.Zero && tileSet == _tileSet && _tileSet != IntPtr.Zero
            && !_tileBlockOff) TrackTile(id);
        return (*_tileGetDataSlot)(tileSet, id);
    }

    /// <summary>Peek the grid on the first tile, then hold the engine to what was peeked.</summary>
    private static void TrackTile(int id)
    {
        IntPtr msg = ClientApi.Message();
        if (msg == IntPtr.Zero) { StandTile("the client's CNWCMessage did not resolve"); return; }
        var m = new CNWMessage(msg);
        ReadOnlySpan<byte> buf = m.Bytes;
        uint cursor = m.Cursor;
        if (buf.IsEmpty || cursor > (uint)buf.Length) { StandTile("the message buffer is not readable"); return; }
        if (!_tilePeeked) { PeekTiles(buf, cursor, id); return; }

        var st = new RustP17AaTileBlockState
        {
            Total = _tileTotal,
            Seen = _tileSeen,
            Peeked = _tilePeeked ? (byte)1 : (byte)0,
            BlockOff = _tileBlockOff ? (byte)1 : (byte)0,
            Stood = _tileStood,
        };
        byte step = RustHost.P17AaTileTrackStep(ref st, _tileIds, id);
        _tileSeen = st.Seen;
        if (step == RustHost.P17AaTrackMismatch)
            StandTile($"tile {_tileSeen} of {_tileTotal} arrived as id {id}, not the one read ahead");
        else if (step == RustHost.P17AaTrackComplete)
            ResetTiles();
    }

    /// <summary>Read the grid out of the message and offer its models in the loop's own order, so the worker
    /// stays one record ahead of the engine rather than racing it (the job queue is FIFO).</summary>
    private static void PeekTiles(ReadOnlySpan<byte> buf, uint cursor, int id)
    {
        long t0 = Stopwatch.GetTimestamp();
        if (_tileArea == IntPtr.Zero) { StandTile("LoadArea's area never reached the read-ahead"); return; }
        var area = new CNWCArea(_tileArea);
        if (!RustHost.P17AaTilesGridCount(area.TileWidth, area.TileHeight, out int n))
        {
            StandTile($"the area reports a {area.TileWidth}x{area.TileHeight} tile grid");
            return;
        }
        int tiles = new CNWTileSet(_tileSet).TileCount;
        if (tiles <= 0) { StandTile("the tileset reports no tiles"); return; }
        if (!WalkTiles(buf, cursor, id, false, n, tiles)
            && !WalkTiles(buf, cursor, id, true, n, tiles))
        {
            StandTile($"the bytes before cursor {cursor} do not read back as {n} tile record(s) of tileset {tiles}");
            return;
        }
        _tilePeeked = true;
        AreaKeyTiles(_tileFold, n);
        _tileSeen = 0;
        _tileTotal = n;
        _tilesPeeked += n;
        TileOffers = 0;
        byte* resref = stackalloc byte[ResRefChars + 2];   // GetModelResRef writes all 17 bytes of the CResRef
        int budget = TexLoad.MapBudget, icons = 0;
        for (int k = 0; k < n; k++) OfferTileModel(_tileIds[k], resref, ref budget, ref icons);
        OfferTicks += Stopwatch.GetTimestamp() - t0;
        _tileLog?.Info($"ModelLoad.Tiles: {n} tile(s) ahead, {_tileKinds.Count} distinct, {TileOffers} model(s) offered");
        if (n == 1) ResetTiles();
    }

    /// <summary>Accept a record shape only when the id the engine was handed reads back where that shape says it
    /// is, every record of the grid fits the buffer and names a tile the tileset has. Delegated to the
    /// Verus-verified Rust walker (checking <c>cursor &lt;= b.Length</c> and computing the exact FNV-1a fold).</summary>
    private static bool WalkTiles(ReadOnlySpan<byte> b, uint cursor, int id, bool typed, int n, int tiles)
    {
        if (n <= 0 || n > MaxTileRecords) return false;
        if (_tileIds.Length < n) _tileIds = new int[n];
        RustP17AaTileWalkOutcome res = RustHost.P17AaTilesWalk(b, cursor, id, typed, n, tiles, _tileIds.AsSpan());
        if (res.Ok == 0) return false;
        _tileFold = res.Fold;
        return true;
    }

    /// <summary>One tile id -&gt; its <c>CNWTileData</c> -&gt; its model resref -&gt; an offer. Repeats cost
    /// nothing.</summary>
    private static void OfferTileModel(int id, byte* resref, ref int budget, ref int icons)
    {
        if (!_tileKinds.Add(id)) return;
        // the trampoline, not the hooked entry: the read-ahead's own lookups are not records of the loop
        IntPtr td = _tileGetDataSlot != null ? (*_tileGetDataSlot)(_tileSet, id) : new CNWTileSet(_tileSet).TileSetGetTileData(id);
        if (td == IntPtr.Zero) return;
        var data = new CNWTileData(td);
        if (icons < 1024 && budget > 0 && TexLoad.OfferMapIcon(data.MapIcon, ref budget)) icons++;
        data.TileDataGetModelResRef(resref);
        resref[ResRefChars] = 0;   // a CResRef's 17th byte is its buffered LENGTH, not a terminator
        OfferOne(resref);
        TileOffers++;
    }

    /// <summary>The read-ahead disagreed with the engine, or a source it needs went missing: stop offering for
    /// this area and say so. The engine's own loads are untouched either way.</summary>
    private static void StandTile(string why)
    {
        ResetTiles();
        var st = new RustP17AaTileBlockState { Stood = _tileStood };
        bool logIt = RustHost.P17AaTileStandDown(ref st);
        _tileBlockOff = st.BlockOff != 0;
        _tileStood = st.Stood;
        if (logIt)
            _tileLog?.Always($"ModelLoad.Tiles: read-ahead STOOD DOWN -- {why}. The engine reads this area's "
                             + "tile models on the main thread, as it does without CX");
    }

    /// <summary>Off-device, no engine: a message buffer is built in each of the two shapes the stream can have,
    /// with records carrying different flag words so a walk that got the variable stride wrong cannot reach the
    /// last one, and <see cref="WalkTiles"/> must recognise it from the cursor and the first tile's id. Then the
    /// refusals: a wrong id, a grid running past the buffer, and an id the tileset does not have.</summary>
    internal static bool SelfCheckTiles(ExtenderLog log)
    {
        var check = new Checker(log, "ModelLoad.Tiles.SelfCheck");
        const int Records = 4, Pad = 8, Tiles = 500;
        int[] ids = { 17, 0, 499, 42 };
        ushort[] flags = { 0x0000, 0x00ff, 0x0081, 0x1234 };   // not-an-offset: fixture flag words, low byte = byte count

        foreach (bool typed in new[] { false, true })
        {
            uint type = typed ? 1u : 0u;
            uint ints = (uint)TileInts * (4 + type), word = 2 + type, one = 1 + type;
            int len = Pad;
            for (int k = 0; k < Records; k++)
                len += (int)(ints + word + (uint)BitOperations.PopCount(flags[k] & (uint)TileFlagMask) * one);
            Span<byte> bs = stackalloc byte[len];
            bs.Clear();
            uint p = Pad;
            for (int k = 0; k < Records; k++)
            {
                Put(bs, p + type, ids[k]);
                p += ints;
                Put(bs, p + type, flags[k]);
                p += word + (uint)BitOperations.PopCount(flags[k] & (uint)TileFlagMask) * one;
            }

            uint cursor = Pad + ints;
            check.Expect(WalkTiles(bs, cursor, ids[0], typed, Records, Tiles),
                         $"typed={typed}: the first tile's shape is recognised");
            check.Expect(_tileIds[0] == ids[0] && _tileIds[Records - 1] == ids[Records - 1],
                         $"typed={typed}: every record reads back at the flags-dependent stride");
            check.Expect(!WalkTiles(bs, cursor, ids[0] + 1, typed, Records, Tiles),
                         $"typed={typed}: a different tile id is not this shape");
            check.Expect(!WalkTiles(bs, cursor, ids[0], typed, Records + 1, Tiles),
                         $"typed={typed}: a grid running past the buffer is refused");
            check.Expect(!WalkTiles(bs, cursor, ids[0], typed, Records, 499),
                         $"typed={typed}: an id the tileset does not have is refused");
            check.Expect(!WalkTiles(bs, (uint)(ints - 1), ids[0], typed, Records, Tiles),
                         $"typed={typed}: a cursor with no room for a record ahead of it is refused");
        }
        ResetTiles();
        log.Info(check.Ok ? "ModelLoad.Tiles.SelfCheck: passed" : "ModelLoad.Tiles.SelfCheck: FAILED");
        return check.Ok;
    }
}

/// <summary>The tile read-ahead's one install, in its own service: <c>ModelLoad</c>'s own install site belongs
/// to the model read.</summary>
internal sealed class ModelTileLoadService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks) => ModelLoad.InstallTiles(log, hooks);
}
