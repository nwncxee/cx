using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>
/// The NWSync store (the engine's <c>NWSYNC</c> alias), read by Alloy on its own thread. A manifest resource is the
/// one container kind whose <c>RESID</c> carries no location -- the engine re-queries by
/// <c>(manifestSha1, resref, restype)</c> -- so there is nothing for a worker to seek to, and this class replays
/// that two-step query itself. Every miss is counted and the caller then reads the resource the ordinary way.
/// </summary>
internal static unsafe class NwSyncReader
{
    /// <summary>The alias the engine roots the store at: <c>"%s/nwsyncmeta.sqlite3"</c> / <c>"%s/nwsyncdata_%u.sqlite3"</c>
    /// over its path. <c>nwn.ini</c>'s <c>[Alias]</c> may move it anywhere; <see cref="DirName"/> under the user
    /// directory is only the default the engine itself falls back to.</summary>
    private const string AliasName = "NWSYNC";
    /// <summary>The default store directory's name under the user directory, when no alias answers.</summary>
    private const string DirName = "nwsync";
    private const string MetaFile = "nwsyncmeta.sqlite3";
    private const string ShardGlob = "nwsyncdata_*.sqlite3";

    private const string MetaSql =
        "select resref_sha1 from manifest_resrefs where manifest_sha1 = ? and resref = ? and restype = ? limit 1";
    private const string DataSql = "select size, data from resrefs where sha1 = ?";
    private const string ShardKeysSql = "select sha1 from resrefs";

    /// <summary>A SHA-1 as the store spells it: 40 lowercase hex digits.</summary>
    private const int HexLen = 40;
    /// <summary>The engine's own resref ceiling (<c>CResRef</c> is 16 bytes).</summary>
    private const int ResRefMax = 16;
    /// <summary>More shard files than any install has had; a store past this is a bug, not a bigger library.</summary>
    private const int MaxShards = 64;
    /// <summary>The largest resource this reader will allocate for. The store's own column is an int, and the
    /// biggest NWSync payload in the wild is a few MiB; a header claiming more is corrupt.</summary>
    private const int MaxPlain = 256 << 20;

    // ---- the blob framing (CompressedBufferHandler::DecompressFromBuffer @0x54eb60) ----
    /// <summary>The <c>NSYC</c> FourCC the NWSync handler is built with, as a little-endian int.</summary>
    private const int NsycMagic = 0x4359534e;   // not-an-offset: the FourCC 'NSYC'
    /// <summary>The only header version the engine accepts (it refuses anything else outright).</summary>
    private const int NsycVersion = 3;
    /// <summary>The handler's provider slot: 0 none, 1 zlib, 2 zstd. Every live row is 2.</summary>
    private const int ProviderZstd = 2;
    /// <summary>magic + version + provider + plain size.</summary>
    /// <summary>An NWSync blob up to its zstd frame: the NSYC header, the zstd provider's pair, then the frame.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct NsycBlob
    {
        public int Magic, Version, Provider, Plain, ZstdTag, ZstdDict;
        public byte Frame;
    }

    private const int NsycHeader = 16;
    /// <summary>The zstd provider's own pair ahead of the frame: a format tag that must be 1, and a dictionary id.</summary>
    private const int ZstdSubHeader = 8;

    // ---- sqlite3 ----
    private const int SqliteOk = 0, SqliteRow = 100;
    /// <summary>Our own connection: read-only, used by one thread.</summary>
    private const int OpenRead = 0x1 | 0x8000;   // not-an-offset: SQLITE_OPEN_READONLY | SQLITE_OPEN_NOMUTEX
    /// <summary>The self-check alone opens this way, to build its own fixture store.</summary>
    private const int OpenWrite = 0x2 | 0x4 | 0x8000;   // not-an-offset: SQLITE_OPEN_READWRITE | _CREATE | _NOMUTEX

    private static ExtenderLog? _log;
    private static volatile bool _armed;
    /// <summary>The knob is on and the engine's sqlite3/zstd resolved: <see cref="TryRead"/> may answer.</summary>
    internal static bool Armed => _armed;

    /// <summary>Moves with each new session and each manifest made a search source: a cache of what a resref's file holds starts over then.</summary>
    internal static long ContentEdge => ((long)ServerPolicy.Session << 32) | (uint)_opens;

    /// <summary>One manifest made a search source, as the main thread published it. Immutable identity, plus an
    /// optional background-built <see cref="ShardIndex"/> mapping 64-bit SHA-1 prefix -> shard index for O(1) fetch.</summary>
    private sealed class Source(string dir, string manifest)
    {
        public readonly string Dir = dir;
        public readonly string Manifest = manifest;
        public int IndexStarted;
        public volatile Dictionary<ulong, byte>? ShardIndex;
    }

    /// <summary>The live source, or null when no manifest is a search source. Written by the main thread only.</summary>
    private static volatile Source? _source;
    /// <summary>Every manifest the engine currently holds, as <c>AddManifest</c> announced them. More than one
    /// and <see cref="_source"/> stays null: which table wins a resref is the resource manager's priority walk,
    /// and this reader will not guess it.</summary>
    private static readonly List<string> _manifests = new();

    // ---- reader-owned, one per reading thread ----

    /// <summary>One thread's whole connection to the store: its own handles, prepared statements and zstd
    /// context. Nothing in it is ever touched by another thread, so no statement is ever stepped twice over, and
    /// SQLite is built <c>THREADSAFE=1</c> in both client binaries, which is what makes that sound.</summary>
    private sealed class Reader
    {
        /// <summary>The source these handles were built for, or null when there are none.</summary>
        public Source? Bound;
        /// <summary>The handles are open AND match <see cref="Bound"/>. A bind that failed leaves this false with
        /// the source still latched, so a broken store is diagnosed once per manifest edge, not once per read.</summary>
        public bool Ok;
        public IntPtr Meta, MetaStmt, Dctx;
        public readonly IntPtr[] ShardDb = new IntPtr[MaxShards];
        public readonly IntPtr[] ShardStmt = new IntPtr[MaxShards];
        public int Shards;
        /// <summary>The manifest hex as SQLite sees it. NATIVE, not a pinned managed array: it is bound
        /// SQLITE_STATIC, so the pointer must stay put from the bind until the statement is reset -- a GC that
        /// moved it in between would leave the statement holding a stale address.</summary>
        public byte* ManifestUtf8;
        /// <summary>The shard <see cref="Fetch"/> last answered from: whose statement still owns the blob.</summary>
        public int LastShard;
        /// <summary>Reusable read buffer for <see cref="CachePack"/> hits (zero per-hit allocation).</summary>
        public byte[]? PackScratch;
    }

    private const ushort ResTypeTga = 3, ResTypeWav = 4, ResTypePlt = 6,
                         ResTypeMdl = 2002, ResTypeWok = 2016, ResType2da = 2017, ResTypeTxi = 2022,
                         ResTypeDwk = 2052, ResTypePwk = 2053, ResTypeSsf = 2060,
                         ResTypeShd = 2069, ResTypeMtr = 2072, ResTypeLod = 2078;
    /// <summary>Compressed blob cap for foreground media (<c>.wav</c>/<c>.tga</c>/<c>.plt</c>) entering
    /// <see cref="CachePack"/> so portraits, footsteps, and PLT skins stay contiguous without letting multi-MiB
    /// ambient tracks churn hot models and walkmeshes.</summary>
    private const int MaxSmallMediaPackBytes = 2 << 20;

    /// <summary>Whether a foreground NWSync read of <paramref name="restype"/> should probe <see cref="CachePack"/>.
    /// Background world-texture streaming never enters the pack so tens of GiB of DDS tiles cannot evict hot
    /// models, walkmeshes, shaders, portraits, and sounds.</summary>
    internal static bool IsPackableResType(ushort restype, bool background)
        => !background && restype is ResTypeMdl or ResTypeMtr or ResTypeWok or ResTypeDwk or ResTypePwk
                                  or ResTypeShd or ResTypeTxi or ResType2da or ResTypeSsf or ResTypeLod
                                  or ResTypeWav or ResTypeTga or ResTypePlt;

    /// <summary>Whether a fetched NWSync blob should be queued into <see cref="CachePack"/>.</summary>
    internal static bool ShouldEnqueuePack(ushort restype, int blobLen, bool background)
    {
        if (blobLen <= 0 || blobLen > CachePack.MaxRecordBytes || !IsPackableResType(restype, background))
            return false;
        if (restype is ResTypeWav or ResTypeTga or ResTypePlt && blobLen > MaxSmallMediaPackBytes)
            return false;
        return true;
    }

    /// <summary>Persistent content-addressed pack cache for foreground NWSync blobs so repeat creature, placeable,
    /// walkmesh, shader, portrait, and sound loads avoid random 4 KiB overflow-page chains across multi-GB SQLite shards.</summary>
    private sealed class PackState
    {
        public readonly object Gate = new();
        public CachePack? Pack;
        public long Hits, Queued;
    }

    private static readonly PackState _pack = new();

    /// <summary>Engine manifest, SQLite, and <c>CExoResMan::ServiceFromManifest</c> hook state.</summary>
    private sealed class EngineHookState
    {
        public ResManAddManifestFn OrigAdd;
        public ResManRemoveManifestFn OrigRemove;
        public ResManServiceFromManifestFn OrigServiceFromManifest;
        public Sqlite3OpenV2Fn OrigSqliteOpen;
        public long ManifestServed;
        public long EngineDbTuned;
    }

    private static readonly EngineHookState _engineHooks = new();
    [ThreadStatic] private static bool _inOwnOpen;

    /// <summary>Classification of an engine <c>sqlite3_open_v2</c> path for read-cache tuning.</summary>
    internal enum EngineDbKind { None, Meta, Shard }

    /// <summary>Identify <c>nwsyncmeta.sqlite3</c> and <c>nwsyncdata_*.sqlite3</c> filenames without allocating.</summary>
    internal static EngineDbKind ClassifySqlitePath(ReadOnlySpan<byte> utf8Path)
    {
        int start = 0;
        for (int i = utf8Path.Length - 1; i >= 0; i--)
        {
            byte c = utf8Path[i];
            if (c == (byte)'/' || c == (byte)'\\') { start = i + 1; break; }
        }
        ReadOnlySpan<byte> name = utf8Path[start..];
        if (EqualsAsciiIgnoreCase(name, "nwsyncmeta.sqlite3"u8)) return EngineDbKind.Meta;
        ReadOnlySpan<byte> prefix = "nwsyncdata_"u8;
        ReadOnlySpan<byte> suffix = ".sqlite3"u8;
        if (name.Length > prefix.Length + suffix.Length
            && EqualsAsciiIgnoreCase(name[..prefix.Length], prefix)
            && EqualsAsciiIgnoreCase(name[^suffix.Length..], suffix))
        {
            ReadOnlySpan<byte> mid = name[prefix.Length..^suffix.Length];
            for (int i = 0; i < mid.Length; i++)
                if (mid[i] is < (byte)'0' or > (byte)'9') return EngineDbKind.None;
            return EngineDbKind.Shard;
        }
        return EngineDbKind.None;
    }

    private static bool EqualsAsciiIgnoreCase(ReadOnlySpan<byte> a, ReadOnlySpan<byte> b)
    {
        if (a.Length != b.Length) return false;
        for (int i = 0; i < a.Length; i++)
        {
            byte ca = a[i], cb = b[i];
            if (ca is >= (byte)'A' and <= (byte)'Z') ca = (byte)(ca + ('a' - 'A'));
            if (cb is >= (byte)'A' and <= (byte)'Z') cb = (byte)(cb + ('a' - 'A'));
            if (ca != cb) return false;
        }
        return true;
    }

    private static void EnsurePack()
    {
        if (_pack.Pack != null) return;
        lock (_pack.Gate)
        {
            if (_pack.Pack != null) return;
            string path = Path.Combine(UserFolders.Cache, "nwsync-pack.bin");
            _pack.Pack = CachePack.Open(path,
                shouldPause: static () => LightmapBake.Hold,
                beforeIo: static () => WaitBackgroundIo(acquirePermit: true),
                afterIo: ReleaseBackgroundIo);
        }
    }

    [ThreadStatic] private static Reader? _tls;

    // ---- counters (Note) ----
    private static int _calls, _hits, _closedMiss, _metaMiss, _dataMiss, _staleMiss, _busyMiss, _errors, _opens, _ambiguous;
    /// <summary>Ticks spent in each stage of a read, summed over every thread: what says whether the store's
    /// cost is the lookup, the blob fetch or the decompression.</summary>
    private static long _metaTicks, _fetchTicks, _zstdTicks;
    /// <summary>Shards the last bind opened, for <see cref="Note"/> alone.</summary>
    private static int _noteShards;

    /// <summary>One counter, atomically: several reading threads share them, and a refusal that is not counted
    /// is a silent fallback.</summary>
    private static void Bump(ref int counter) => Interlocked.Increment(ref counter);

    /// <summary>Arm the reader. Once, from the pass roll-call.</summary>
    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        _armed = true;
    }

    /// <summary>Hook the two manifest edges, so <see cref="Open"/>/<see cref="Close"/> track the engine's own
    /// notion of which NWSync manifest is a search source, plus <c>sqlite3_open_v2</c> and
    /// <c>CExoResMan::ServiceFromManifest</c> so engine-side NWSync demands benefit from tuned caches and
    /// <see cref="CachePack"/>.</summary>
    internal static void Install(ExtenderLog log, HookService hooks)
    {
        if (!_armed) return;
        _engineHooks.OrigAdd = hooks.InstallResManAddManifest(&OnAddManifest);
        _engineHooks.OrigRemove = hooks.InstallResManRemoveManifest(&OnRemoveManifest);
        if (_engineHooks.OrigAdd == null || _engineHooks.OrigRemove == null)
        {
            _armed = false;
            log.Always("NwSyncReader: the manifest edges did not hook -- the reader stands down (nothing to open it)");
            return;
        }
        _engineHooks.OrigSqliteOpen = hooks.InstallSqlite3OpenV2(&OnSqlite3OpenV2);
        if (_engineHooks.OrigSqliteOpen == null)
            log.Info("NwSyncReader: sqlite3_open_v2 did not hook -- engine SQLite connections keep default page cache");
        _engineHooks.OrigServiceFromManifest = hooks.InstallResManServiceFromManifest(&OnServiceFromManifest);
        if (_engineHooks.OrigServiceFromManifest == null)
            log.Info("NwSyncReader: CExoResMan::ServiceFromManifest did not hook -- engine manifest demands stay on stock SQLite");
    }

    /// <summary>Tune engine-opened NWSync SQLite handles with larger page caches so B-tree interior/index pages
    /// of multi-GB shards stay resident instead of thrashing SQLite's 2 MiB default cache.</summary>
    [UnmanagedCallersOnly]
    private static int OnSqlite3OpenV2(byte* path, IntPtr* db, int flags, byte* vfs)
    {
        int rc = _engineHooks.OrigSqliteOpen(path, db, flags, vfs);
        if (rc != SqliteOk || _inOwnOpen || path == null || db == null || *db == IntPtr.Zero
            || EngineFn.Sqlite3PrepareV2 == null || EngineFn.Sqlite3Step == null || EngineFn.Sqlite3Finalize == null)
            return rc;
        int len = 0;
        while (len < 4096 && path[len] != 0) len++;
        Span<byte> buf = stackalloc byte[len <= 256 ? len : 256];
        int copyStart = len > buf.Length ? len - buf.Length : 0;
        for (int i = 0; i < buf.Length; i++) buf[i] = path[copyStart + i];
        EngineDbKind kind = ClassifySqlitePath(buf);
        if (kind == EngineDbKind.Meta)
        {
            ExecPragma(*db, "PRAGMA cache_size = -16384");
            ExecPragma(*db, "PRAGMA temp_store = MEMORY");
            if ((flags & 0x1) != 0) ExecPragma(*db, "PRAGMA mmap_size = 268435456");
            Interlocked.Increment(ref _engineHooks.EngineDbTuned);
        }
        else if (kind == EngineDbKind.Shard)
        {
            ExecPragma(*db, "PRAGMA cache_size = -32768");
            ExecPragma(*db, "PRAGMA temp_store = MEMORY");
            Interlocked.Increment(ref _engineHooks.EngineDbTuned);
        }
        return rc;
    }

    /// <summary>Serve engine <c>CExoResMan::ServiceFromManifest</c> demands through <see cref="TryRead"/> and
    /// <see cref="CachePack"/> when a single manifest is active, falling back cleanly to the engine on any guard or miss.</summary>
    [UnmanagedCallersOnly]
    private static int OnServiceFromManifest(IntPtr resman, IntPtr res)
    {
        if (!_armed || _source == null || resman == IntPtr.Zero || res == IntPtr.Zero || EngineFn.ResManMalloc == null)
            return _engineHooks.OrigServiceFromManifest(resman, res);
        var r = new CRes(res);
        if ((r.Status & 4u) != 0 || r.KeyEntry == IntPtr.Zero)
            return _engineHooks.OrigServiceFromManifest(resman, res);
        var ke = new CKeyTableEntry(r.KeyEntry);
        if (!TryRead(ke.ResRef, ke.ResType, out byte* data, out int size, background: false))
            return _engineHooks.OrigServiceFromManifest(resman, res);
        int mallocOk;
        try
        {
            r.Size = size;
            mallocOk = EngineFn.ResManMalloc(resman, res);
            if (mallocOk != 0)
            {
                IntPtr dst = r.Data;
                if (dst == IntPtr.Zero) mallocOk = 0;
                else Buffer.MemoryCopy(data, (void*)dst, size, size);
            }
        }
        finally
        {
            NativeMemory.Free(data);
        }
        if (mallocOk == 0) return 0;
        int ok = r.OnResourceServiced();
        r.Status = (r.Status & ~4u) | (ok != 0 ? 4u : 0u);
        Interlocked.Increment(ref _engineHooks.ManifestServed);
        return ok;
    }

    [UnmanagedCallersOnly]
    private static int OnAddManifest(IntPtr resman, IntPtr sha1, uint priority)
    {
        int ok = _engineHooks.OrigAdd(resman, sha1, priority);
        // AddKeyTable @0x53b490 returns 1 only when BuildNewTable succeeded AND the table was inserted; a 0
        // means no kind-5 table exists, so there is nothing for this reader to answer for.
        if (ok != 0) Open(ReadHex(sha1));
        return ok;
    }

    [UnmanagedCallersOnly]
    private static int OnRemoveManifest(IntPtr resman, IntPtr sha1)
    {
        string? hex = ReadHex(sha1);
        int r = _engineHooks.OrigRemove(resman, sha1);
        if (hex != null) Close(hex);
        return r;
    }

    /// <summary>The hash's hex text, straight out of the engine's <c>Hash::SHA1</c>, or null when it is empty
    /// or malformed. Main thread: this pointer is the caller's stack.</summary>
    private static string? ReadHex(IntPtr sha1)
    {
        if (sha1 == IntPtr.Zero || EngineLayout.Sha1Hex == 0) return null;
        var h = new Sha1(sha1);
        if (h.Empty != 0) return null;                      // the flag is INVERTED: non-zero means no hash
        Span<byte> hex = h.Hex;
        int n = hex.IndexOf((byte)0);
        if (n != HexLen) return null;
        return System.Text.Encoding.ASCII.GetString(hex[..HexLen]);
    }

    /// <summary>A manifest became a search source. MAIN THREAD.</summary>
    /// <param name="manifestHex">40 lowercase hex digits, as the key table names it.</param>
    /// <param name="dirOverride">The store directory; null means the engine's own <c>NWSYNC</c> alias.
    /// Only the self-check passes one.</param>
    internal static void Open(string? manifestHex, string? dirOverride = null)
    {
        if (!_armed || manifestHex is not { Length: HexLen }) return;
        if (!_manifests.Contains(manifestHex)) _manifests.Add(manifestHex);
        Publish(dirOverride);
    }

    /// <summary>That manifest stopped being a search source. MAIN THREAD.</summary>
    internal static void Close(string? manifestHex = null)
    {
        if (manifestHex == null) _manifests.Clear();
        else _manifests.Remove(manifestHex);
        Publish(null);
    }

    /// <summary>Republish what the worker should be reading: exactly one manifest, or nothing.</summary>
    private static void Publish(string? dirOverride)
    {
        string? dir = dirOverride ?? Store();
        if (_manifests.Count != 1 || dir == null)
        {
            if (_manifests.Count > 1 && _source != null) Fail("ambiguous", ref _ambiguous,
                $"{_manifests.Count} NWSync manifests are search sources at once -- which one owns a resref is the " +
                "resource manager's priority walk, which this reader does not replay, so it stands down");
            _source = null;
            return;
        }
        _source = new Source(dir, _manifests[0]);
        _opens++;
        if (dirOverride == null) EnsurePack();
    }

    /// <summary>The store directory the engine itself opens: its <c>NWSYNC</c> alias, else the default under the
    /// user directory, else null before the engine has one. MAIN THREAD.</summary>
    private static string? Store()
    {
        string? alias = Native.AliasPath(AliasName);
        if (!string.IsNullOrEmpty(alias)) return alias;
        string? user = Native.UserDirectory();
        return user == null ? null : Path.Combine(user, DirName);
    }

    /// <summary>Outcome of a single <see cref="TryRead(ReadOnlySpan{byte}, ushort, out byte*, out int, out ReadStatus)"/>
    /// call, distinguishing transient SQLite lock / manifest-edge contention from a genuine missing row.</summary>
    internal enum ReadStatus : byte { Hit, Miss, Busy, Closed, Error }

    /// <summary>Bounded SQLite busy timeout on read-only NWSync handles so brief engine download/checkpoint locks
    /// resolve in place instead of failing textures onto permanent white stand-ins.</summary>
    private const int BusyTimeoutMs = 50;

    /// <summary>
    /// The resource's bytes, decompressed, or false. Any thread: the caller's own handles are built on its first
    /// call and rebound when the manifest changes under it. <paramref name="resref"/> is extensionless and
    /// lowercased before binding -- binary collation, and the store holds only lowercase. On true
    /// <paramref name="data"/> is <c>NativeMemory.Alloc</c>ed and the CALLER frees it; every miss is counted.
    /// </summary>
    internal static bool TryRead(ReadOnlySpan<byte> resref, ushort restype, out byte* data, out int size, bool background = false)
        => TryRead(resref, restype, out data, out size, out _, background);

    /// <inheritdoc cref="TryRead(ReadOnlySpan{byte}, ushort, out byte*, out int, bool)"/>
    internal static bool TryRead(ReadOnlySpan<byte> resref, ushort restype, out byte* data, out int size, out ReadStatus status, bool background = false)
    {
        data = null;
        size = 0;
        status = ReadStatus.Closed;
        if (!_armed) return false;
        Bump(ref _calls);

        Reader r = _tls ??= new Reader();
        Source? src = _source;
        if (src == null)
        {
            // Only the owning thread may close these, and it is here now.
            if (r.Bound != null) Unbind(r);
            Bump(ref _closedMiss);
            return false;
        }
        if (!ReferenceEquals(src, r.Bound)) r.Ok = Rebind(r, src, background);
        if (!r.Ok) { Bump(ref _closedMiss); return false; }

        if (resref.Length is 0 or > ResRefMax) { Bump(ref _metaMiss); status = ReadStatus.Miss; return false; }
        byte* rr = stackalloc byte[ResRefMax];
        int rn = 0;
        for (int i = 0; i < resref.Length && resref[i] != 0; i++)
        {
            byte c = resref[i];
            rr[rn++] = (byte)(c is >= (byte)'A' and <= (byte)'Z' ? c + ('a' - 'A') : c);
        }
        if (rn == 0) { Bump(ref _metaMiss); status = ReadStatus.Miss; return false; }

        byte* sha = stackalloc byte[HexLen + 1];
        void* blob = null;
        int blobLen = 0;
        bool packable = IsPackableResType(restype, background);
        CachePack? pack = packable ? _pack.Pack : null;
        CachePack.PackKey packKey = default;
        bool hasPackKey = false;
        bool packHit = false;
        int packOff = 0, packLen = 0;
        bool metaOk = false, metaBusy = false, gotBlob = false, fetchBusy = false;
        if (background) WaitBackgroundIo(acquirePermit: true);
        else BeginForeground();
        try
        {
            metaOk = MetaLookup(r, rr, rn, restype, sha, out metaBusy);
            if (metaOk)
            {
                if (pack != null && TryParsePackKey(sha, out packKey))
                {
                    hasPackKey = true;
                    packHit = pack.TryRead(packKey, ref r.PackScratch, out packOff, out packLen);
                }
                if (!packHit)
                    gotBlob = Fetch(r, sha, out blob, out blobLen, out fetchBusy);
            }
        }
        finally
        {
            if (background) ReleaseBackgroundIo();
            else EndForeground();
        }
        bool ok;
        if (packHit)
        {
            fixed (byte* p = r.PackScratch!.AsSpan(packOff, packLen))
                ok = Unframe(r, p, packLen, out data, out size);
            if (ok)
            {
                Interlocked.Increment(ref _pack.Hits);
            }
            else
            {
                // Verified pack payload failed NSYC framing: fall back cleanly to SQLite.
                BeginForeground();
                try { gotBlob = Fetch(r, sha, out blob, out blobLen, out fetchBusy); }
                finally { EndForeground(); }
                if (!gotBlob) { status = fetchBusy ? ReadStatus.Busy : ReadStatus.Miss; return false; }
                ok = Unframe(r, (byte*)blob, blobLen, out data, out size);
                EngineFn.Sqlite3Reset(r.ShardStmt[r.LastShard]);
                if (!ok) { status = ReadStatus.Error; return false; }
            }
        }
        else
        {
            if (!metaOk) { status = metaBusy ? ReadStatus.Busy : ReadStatus.Miss; return false; }
            if (!gotBlob) { status = fetchBusy ? ReadStatus.Busy : ReadStatus.Miss; return false; }
            if (hasPackKey && pack != null && ShouldEnqueuePack(restype, blobLen, background))
            {
                byte[] copy = GC.AllocateUninitializedArray<byte>(blobLen);
                fixed (byte* dst = copy) Buffer.MemoryCopy(blob, dst, blobLen, blobLen);
                if (pack.EnqueueOwned(packKey, copy)) Interlocked.Increment(ref _pack.Queued);
            }
            ok = Unframe(r, (byte*)blob, blobLen, out data, out size);
            // The blob belongs to the statement, so it must be let go before anything else steps it.
            EngineFn.Sqlite3Reset(r.ShardStmt[r.LastShard]);
            if (!ok) { status = ReadStatus.Error; return false; }
        }

        if (!ReferenceEquals(_source, src))
        {
            // The manifest changed while this call was in flight: these bytes may not be the ones the live
            // store would answer with, and a caller cannot tell. Throw them away.
            NativeMemory.Free(data);
            data = null;
            size = 0;
            Bump(ref _staleMiss);
            status = ReadStatus.Busy;
            return false;
        }
        Bump(ref _hits);
        status = ReadStatus.Hit;
        return true;
    }

    /// <summary>This thread will not read again: its handles go now. The two loader workers never exit, so only
    /// a thread that does (the self-check's) has to say so.</summary>
    internal static void CloseThread()
    {
        if (_tls != null) Unbind(_tls);
    }

    /// <summary>I/O priority scheduler: bounds concurrent background disk reads (<see cref="HoldBgCap"/> during the
    /// loading hold, <see cref="PlayBgCap"/> during live gameplay so at most one background SSD read is ever in flight
    /// when a foreground model/network read arrives) and yields background readers while foreground I/O is active.</summary>
    private sealed class IoPriorityState
    {
        public readonly object Gate = new();
        public int FgActive;
        public int BgActive;
        public int BgCapOverride;
        public long BgYields;
        public Func<bool>? ExternalForeground;

        public int EffectiveBgCap => BgCapOverride > 0 ? BgCapOverride : (LightmapBake.Hold ? HoldBgCap : PlayBgCap);
    }

    private const int HoldBgCap = 2;
    private const int PlayBgCap = 1;
    private const int DefaultBgCap = HoldBgCap;
    private static readonly IoPriorityState _io = new();

    private static bool IsExternalForeground()
        => _io.ExternalForeground is { } fn ? fn() : RustHost.EngineZonesForegroundIoActive;

    /// <summary>Mark a foreground resource read active so background streaming readers yield disk queue depth.</summary>
    internal static void BeginForeground()
    {
        IoPriorityState io = _io;
        lock (io.Gate) io.FgActive++;
    }

    /// <summary>Release a foreground resource read mark and wake yielded background streaming readers.</summary>
    internal static void EndForeground()
    {
        IoPriorityState io = _io;
        lock (io.Gate)
        {
            if (io.FgActive > 0 && --io.FgActive == 0)
                Monitor.PulseAll(io.Gate);
        }
    }

    /// <summary>Yield a background streaming reader while foreground I/O is active, and optionally acquire one of
    /// the <see cref="DefaultBgCap"/> background disk-fetch permits.</summary>
    internal static void WaitBackgroundIo(bool acquirePermit)
    {
        IoPriorityState io = _io;
        lock (io.Gate)
        {
            bool yielded = false;
            while (true)
            {
                bool ext = IsExternalForeground();
                bool fg = io.FgActive > 0 || ext;
                bool full = acquirePermit && io.BgActive >= io.EffectiveBgCap;
                if (!fg && !full) break;
                if (!yielded) { io.BgYields++; yielded = true; }
                Monitor.Wait(io.Gate, ext && io.FgActive == 0 && !full ? 4 : 16);
            }
            if (acquirePermit) io.BgActive++;
        }
    }

    /// <summary>Release a background I/O permit acquired by <see cref="WaitBackgroundIo"/>.</summary>
    internal static void ReleaseBackgroundIo()
    {
        IoPriorityState io = _io;
        lock (io.Gate)
        {
            if (io.BgActive > 0) io.BgActive--;
            Monitor.PulseAll(io.Gate);
        }
    }

    /// <summary>The period line's clause.</summary>
    internal static string Note()
    {
        if (!_armed) return "";
        string state = _source == null ? "closed" : "open";
        long ms = Stopwatch.Frequency / 1000;
        long bgYields;
        lock (_io.Gate) bgYields = _io.BgYields;
        long packHits = Volatile.Read(ref _pack.Hits);
        long packQueued = Volatile.Read(ref _pack.Queued);
        long manifestServed = Volatile.Read(ref _engineHooks.ManifestServed);
        long engineTuned = Volatile.Read(ref _engineHooks.EngineDbTuned);
        return $", nwsyncread {state} ({_noteShards} shard(s), {_opens} manifest edge(s)): {_calls} call(s), {_hits} hit, " +
               $"{_metaTicks / ms} ms lookup, {_fetchTicks / ms} ms fetch, {_zstdTicks / ms} ms unzip, " +
               $"{_metaMiss} unknown resref, {_dataMiss} no blob, {_closedMiss} closed, {_busyMiss} locked, " +
               $"{_staleMiss} stale, {_ambiguous} ambiguous, {_errors} error(s)" +
               (bgYields > 0 ? $", {bgYields} bg yield(s)" : "") +
               (packHits > 0 || packQueued > 0 ? $", pack {packHits} hit / {packQueued} cached" : "") +
               (manifestServed > 0 ? $", manifest {manifestServed} served" : "") +
               (engineTuned > 0 ? $", tuned {engineTuned} engine db(s)" : "");
    }

    // ---------------------------------------------------------------- reader internals

    /// <summary>Tear one thread's handles down and build them again for <paramref name="src"/>.</summary>
    private static bool Rebind(Reader r, Source src, bool background)
    {
        Unbind(r);
        r.Bound = src;   // latched ahead of every failure path, so a bad store is not re-diagnosed per read
        if (EngineFn.Sqlite3OpenV2 == null || EngineFn.ZstdDecompressDCtx == null)
        {
            Fail("nosym", ref _errors, "sqlite3/zstd did not resolve in this client -- the reader cannot open the store");
            _armed = false;
            return false;
        }
        if (r.ManifestUtf8 == null) r.ManifestUtf8 = (byte*)NativeMemory.Alloc(HexLen);
        System.Text.Encoding.ASCII.GetBytes(src.Manifest, new Span<byte>(r.ManifestUtf8, HexLen));

        string meta = Path.Combine(src.Dir, MetaFile);
        if (!File.Exists(meta))
        {
            Fail("nometa", ref _errors, $"no {MetaFile} under {src.Dir} -- a manifest is a search source with no store behind it");
            return false;
        }
        if (!OpenDb(meta, OpenRead, out r.Meta, isShard: false) || !Prepare(r.Meta, MetaSql, out r.MetaStmt)) return false;

        string[] files;
        try { files = Directory.GetFiles(src.Dir, ShardGlob); }
        catch (IOException e) { Fail("noshards", ref _errors, $"cannot list {src.Dir}: {e.Message}"); return false; }
        // A glob is not an anchor on every platform, and SQLite's own journal siblings sit right beside these
        // files; only a name that really ends in the extension is a shard.
        files = Array.FindAll(files, f => f.EndsWith(".sqlite3", StringComparison.Ordinal));
        Array.Sort(files, StringComparer.Ordinal);
        if (files.Length > MaxShards)
        {
            Fail("shardcap", ref _errors, $"{files.Length} shard files under {src.Dir}, past the {MaxShards} this reader carries");
            return false;
        }
        int shardCacheKiB = background ? 1024 : 8192;
        for (int i = 0; i < files.Length; i++)
        {
            if (!OpenDb(files[i], OpenRead, out IntPtr db, isShard: true, shardCacheKiB: shardCacheKiB)) return false;
            if (!Prepare(db, DataSql, out IntPtr st)) { EngineFn.Sqlite3CloseV2(db); return false; }
            r.ShardDb[r.Shards] = db;
            r.ShardStmt[r.Shards] = st;
            r.Shards++;
        }
        if (r.Shards == 0)
        {
            Fail("noshards", ref _errors, $"no {ShardGlob} under {src.Dir} -- the metadata has no data behind it");
            return false;
        }
        if (r.Dctx == IntPtr.Zero)
        {
            // One context per reading thread for the life of the process, exactly as the engine keeps one per
            // thread and never frees it: nwmain.exe exports no ZSTD_freeDCtx we could anchor.
            r.Dctx = EngineFn.ZstdCreateDCtx();
            if (r.Dctx == IntPtr.Zero) { Fail("nodctx", ref _errors, "ZSTD_createDCtx returned null"); return false; }
        }
        _noteShards = r.Shards;
        _log?.Info($"NwSyncReader: manifest {src.Manifest} open over {r.Shards} shard(s) in {src.Dir} for {Thread.CurrentThread.Name ?? "a reader"}");
        if (r.Shards > 1 && Interlocked.CompareExchange(ref src.IndexStarted, 1, 0) == 0)
            StartShardIndex(src, files);
        return true;
    }

    /// <summary>Scans <c>select sha1 from resrefs</c> across all shards on a background thread once per manifest so
    /// <see cref="Fetch"/> jumps directly to the owning shard in one SQLite query instead of scanning every shard.</summary>
    private static void StartShardIndex(Source src, string[] files)
    {
        new Thread(() =>
        {
            long t0 = Stopwatch.GetTimestamp();
            var map = new Dictionary<ulong, byte>(32768);
            for (int i = 0; i < files.Length && ReferenceEquals(_source, src); i++)
            {
                if (!OpenDb(files[i], OpenRead, out IntPtr db, isShard: true)) continue;
                try
                {
                    if (!Prepare(db, ShardKeysSql, out IntPtr st)) continue;
                    try
                    {
                        while (EngineFn.Sqlite3Step(st) == SqliteRow)
                        {
                            byte* text = EngineFn.Sqlite3ColumnText(st, 0);
                            int n = EngineFn.Sqlite3ColumnBytes(st, 0);
                            if (text != null && n >= 16)
                                map.TryAdd(ShaKey(text), (byte)i);
                        }
                    }
                    finally { EngineFn.Sqlite3Finalize(st); }
                }
                finally { EngineFn.Sqlite3CloseV2(db); }
            }
            if (ReferenceEquals(_source, src) && map.Count > 0)
            {
                src.ShardIndex = map;
                double ms = (Stopwatch.GetTimestamp() - t0) * 1000.0 / Stopwatch.Frequency;
                _log?.Info($"NwSyncReader: indexed {map.Count} SHA-1 keys across {files.Length} shard(s) in {ms:F0} ms");
            }
        })
        { Name = "cx-nwsync-idx", IsBackground = true, Priority = ThreadPriority.BelowNormal }.Start();
    }

    /// <summary>First 16 ASCII hex chars of a 40-char SHA-1 packed into a 64-bit lookup key.</summary>
    private static ulong ShaKey(byte* sha)
    {
        ulong k = 0;
        for (int i = 0; i < 16; i++)
        {
            byte c = sha[i];
            uint d = (uint)(c <= (byte)'9' ? c - (byte)'0' : (c | 0x20) - (byte)'a' + 10);
            k = (k << 4) | (d & 0xFu);
        }
        return k;
    }

    /// <summary>Parse all 40 ASCII hex digits of a SHA-1 into a 160-bit <see cref="CachePack.PackKey"/>.</summary>
    private static bool TryParsePackKey(byte* sha, out CachePack.PackKey key)
    {
        ulong a = 0, b = 0;
        uint c = 0;
        for (int i = 0; i < HexLen; i++)
        {
            byte ch = sha[i];
            uint d;
            if (ch is >= (byte)'0' and <= (byte)'9') d = (uint)(ch - '0');
            else if (ch is >= (byte)'a' and <= (byte)'f') d = (uint)(ch - 'a' + 10);
            else if (ch is >= (byte)'A' and <= (byte)'F') d = (uint)(ch - 'A' + 10);
            else { key = default; return false; }
            if (i < 16) a = (a << 4) | d;
            else if (i < 32) b = (b << 4) | d;
            else c = (c << 4) | d;
        }
        key = new CachePack.PackKey(a, b, c);
        return true;
    }

    /// <summary>Drop one thread's handles. Safe to call twice, and only ever from the thread that owns them.</summary>
    private static void Unbind(Reader r)
    {
        for (int i = 0; i < r.Shards; i++)
        {
            if (r.ShardStmt[i] != IntPtr.Zero) EngineFn.Sqlite3Finalize(r.ShardStmt[i]);
            if (r.ShardDb[i] != IntPtr.Zero) EngineFn.Sqlite3CloseV2(r.ShardDb[i]);
            r.ShardStmt[i] = IntPtr.Zero;
            r.ShardDb[i] = IntPtr.Zero;
        }
        r.Shards = 0;
        r.Ok = false;
        if (r.MetaStmt != IntPtr.Zero) { EngineFn.Sqlite3Finalize(r.MetaStmt); r.MetaStmt = IntPtr.Zero; }
        if (r.Meta != IntPtr.Zero) { EngineFn.Sqlite3CloseV2(r.Meta); r.Meta = IntPtr.Zero; }
        r.Bound = null;
    }

    private static bool OpenDb(string path, int flags, out IntPtr db, bool isShard = false, int shardCacheKiB = 1024)
    {
        db = IntPtr.Zero;
        byte[] utf8 = System.Text.Encoding.UTF8.GetBytes(path + "\0");
        IntPtr h;
        int openRc;
        _inOwnOpen = true;
        try
        {
            fixed (byte* p = utf8)
                openRc = _engineHooks.OrigSqliteOpen != null
                    ? _engineHooks.OrigSqliteOpen(p, &h, flags, null)
                    : EngineFn.Sqlite3OpenV2(p, &h, flags, null);
        }
        finally { _inOwnOpen = false; }
        if (openRc != SqliteOk)
        {
            string why = h == IntPtr.Zero ? "out of memory" : Msg(h);
            if (h != IntPtr.Zero) EngineFn.Sqlite3CloseV2(h);
            Fail("open", ref _errors, $"cannot open {path}: {why}");
            return false;
        }
        // Short bounded wait: brief engine checkpoints/writes clear cleanly without stranding textures, while a
        // longer lock still returns SQLITE_BUSY so callers can retry instead of stalling indefinitely.
        EngineFn.Sqlite3BusyTimeout(h, BusyTimeoutMs);
        if ((flags & 0x1) != 0)   // SQLITE_OPEN_READONLY: keep meta index mapped, avoid redundant 256 MiB mmaps/caches per thread on multi-GB shards
        {
            ExecPragma(h, "PRAGMA query_only = ON");
            ExecPragma(h, isShard ? $"PRAGMA cache_size = -{shardCacheKiB}" : "PRAGMA cache_size = -4096");
            ExecPragma(h, isShard ? "PRAGMA mmap_size = 0" : "PRAGMA mmap_size = 268435456");
            ExecPragma(h, "PRAGMA temp_store = MEMORY");
        }
        db = h;
        return true;
    }

    /// <summary>Best-effort PRAGMA execution using the already-bound prepare/step/finalize symbols.</summary>
    private static void ExecPragma(IntPtr db, string sql)
    {
        byte[] utf8 = System.Text.Encoding.UTF8.GetBytes(sql + "\0");
        IntPtr st;
        fixed (byte* p = utf8)
        {
            if (EngineFn.Sqlite3PrepareV2(db, p, -1, &st, null) != SqliteOk || st == IntPtr.Zero) return;
        }
        _ = EngineFn.Sqlite3Step(st);
        EngineFn.Sqlite3Finalize(st);
    }

    private static bool Prepare(IntPtr db, string sql, out IntPtr stmt)
    {
        stmt = IntPtr.Zero;
        byte[] utf8 = System.Text.Encoding.UTF8.GetBytes(sql + "\0");
        IntPtr st;
        fixed (byte* p = utf8) if (EngineFn.Sqlite3PrepareV2(db, p, -1, &st, null) != SqliteOk || st == IntPtr.Zero)
        {
            Fail("prepare", ref _errors, $"cannot prepare \"{sql}\": {Msg(db)}");
            return false;
        }
        stmt = st;
        return true;
    }

    private static string Msg(IntPtr db)
    {
        byte* p = EngineFn.Sqlite3ErrMsg == null ? null : EngineFn.Sqlite3ErrMsg(db);
        return p == null ? "?" : Marshal.PtrToStringUTF8((IntPtr)p) ?? "?";
    }

    /// <summary>manifest + resref + restype -&gt; the resource's own SHA-1 hex, written NUL-terminated into
    /// <paramref name="sha"/> (41 bytes).</summary>
    private static bool MetaLookup(Reader r, byte* resref, int rn, ushort restype, byte* sha, out bool busy)
    {
        long t0 = Stopwatch.GetTimestamp();
        busy = false;
        IntPtr st = r.MetaStmt;
        EngineFn.Sqlite3Reset(st);
        // SQLITE_STATIC (a null destructor): both buffers stay put until the reset below.
        EngineFn.Sqlite3BindText(st, 1, r.ManifestUtf8, HexLen, IntPtr.Zero);
        EngineFn.Sqlite3BindText(st, 2, resref, rn, IntPtr.Zero);
        EngineFn.Sqlite3BindInt(st, 3, restype);
        int rc = EngineFn.Sqlite3Step(st);
        bool got = false;
        if (rc != SqliteRow)
        {
            if (Busy(rc)) { busy = true; Bump(ref _busyMiss); } else Bump(ref _metaMiss);
        }
        else
        {
            byte* text = EngineFn.Sqlite3ColumnText(st, 0);
            int n = EngineFn.Sqlite3ColumnBytes(st, 0);
            if (text == null || n != HexLen)
            {
                Fail("metarow", ref _errors, $"manifest_resrefs gave a {n}-byte resref_sha1 (expected {HexLen})");
            }
            else
            {
                Buffer.MemoryCopy(text, sha, HexLen, HexLen);
                sha[HexLen] = 0;
                got = true;
            }
        }
        EngineFn.Sqlite3Reset(st);
        Interlocked.Add(ref _metaTicks, Stopwatch.GetTimestamp() - t0);
        return got;
    }

    /// <summary>The stored blob for a SHA-1: every shard is queried in name order and the first row wins (the
    /// engine's own shard-to-hash set lives in its heap, so there is nothing to ask). The pointer is the
    /// statement's and is live only until that statement is reset -- the caller does that.</summary>
    private static bool Fetch(Reader r, byte* sha, out void* blob, out int len, out bool busy)
    {
        long t0 = Stopwatch.GetTimestamp();
        blob = null;
        len = 0;
        busy = false;
        int start = (uint)r.LastShard < (uint)r.Shards ? r.LastShard : 0;
        if (r.Bound?.ShardIndex is { } idx && idx.TryGetValue(ShaKey(sha), out byte hinted) && hinted < r.Shards)
            start = hinted;
        for (int step = 0; step < r.Shards; step++)
        {
            int i = start + step;
            if (i >= r.Shards) i -= r.Shards;
            IntPtr st = r.ShardStmt[i];
            EngineFn.Sqlite3Reset(st);
            EngineFn.Sqlite3BindText(st, 1, sha, HexLen, IntPtr.Zero);
            int rc = EngineFn.Sqlite3Step(st);
            if (rc != SqliteRow)
            {
                busy |= Busy(rc);
                EngineFn.Sqlite3Reset(st);
                continue;
            }
            void* p = EngineFn.Sqlite3ColumnBlob(st, 1);
            int n = EngineFn.Sqlite3ColumnBytes(st, 1);
            if (p == null || n <= 0)
            {
                EngineFn.Sqlite3Reset(st);
                continue;
            }
            r.LastShard = i;
            blob = p;
            len = n;
            Interlocked.Add(ref _fetchTicks, Stopwatch.GetTimestamp() - t0);
            return true;
        }
        Interlocked.Add(ref _fetchTicks, Stopwatch.GetTimestamp() - t0);
        if (busy) Bump(ref _busyMiss); else Bump(ref _dataMiss);
        return false;
    }

    /// <summary>SQLITE_BUSY (5) or SQLITE_LOCKED (6): the engine's own writer has the file.</summary>
    private static bool Busy(int rc) => rc is 5 or 6;

    /// <summary>NSYC header + the zstd provider's pair + a raw frame -&gt; the plain bytes.</summary>
    private static bool Unframe(Reader r, byte* blob, int len, out byte* data, out int size)
    {
        data = null;
        size = 0;
        if (len < NsycHeader + ZstdSubHeader)
        {
            Fail("short", ref _errors, $"a {len}-byte NWSync blob cannot carry its own header");
            return false;
        }
        var hdr = (NsycBlob*)blob;
        int magic = hdr->Magic, version = hdr->Version, provider = hdr->Provider, plain = hdr->Plain;
        if (magic != NsycMagic || version != NsycVersion)
        {
            Fail("header", ref _errors, $"NWSync blob header is magic 0x{magic:x8} version {version} (expected NSYC version {NsycVersion})");
            return false;
        }
        if (provider != ProviderZstd)
        {
            Fail("provider", ref _errors, $"NWSync blob uses compression provider {provider}; this reader implements {ProviderZstd} (zstd) only");
            return false;
        }
        if (plain <= 0 || plain > MaxPlain)
        {
            Fail("plainsize", ref _errors, $"NWSync blob declares a {plain}-byte resource");
            return false;
        }
        if (hdr->ZstdTag != 1 || hdr->ZstdDict != 0)
        {
            Fail("zstdsub", ref _errors,
                 $"zstd payload is tag {hdr->ZstdTag} dictionary {hdr->ZstdDict}; this reader carries no dictionary");
            return false;
        }
        byte* frame = &hdr->Frame;
        nuint frameLen = (nuint)(len - NsycHeader - ZstdSubHeader);
        byte* dst = (byte*)NativeMemory.Alloc((nuint)plain);
        long t0 = Stopwatch.GetTimestamp();
        nuint got = EngineFn.ZstdDecompressDCtx(r.Dctx, dst, (nuint)plain, frame, frameLen);
        Interlocked.Add(ref _zstdTicks, Stopwatch.GetTimestamp() - t0);
        if (got != (nuint)plain)
        {
            // An error comes back as a size_t far past any real length, so this one test covers both "failed"
            // and "disagreed with its own header".
            NativeMemory.Free(dst);
            Fail("zstd", ref _errors, $"zstd produced {got} bytes for a blob declaring {plain}");
            return false;
        }
        data = dst;
        size = plain;
        return true;
    }

    private static readonly HashSet<string> _said = new();

    /// <summary>The first of each reason in full, the rest on the period line.</summary>
    private static void Fail(string reason, ref int counter, string why)
    {
        Interlocked.Increment(ref counter);
        // Both the main thread's manifest edges and the worker's reads reach here, so the "said it once" set
        // is the one piece of shared mutable state in the class.
        bool first;
        lock (_said) first = _said.Add(reason);
        if (first) _log?.Always($"NwSyncReader [{reason}]: {why}");
    }

    // ---------------------------------------------------------------- self-check

    /// <summary>A 96-byte payload compressed to a 47-byte zstd frame, generated once and carried here so the
    /// check needs no compressor -- the engine exports a decompressor, not an encoder, on both platforms.</summary>
    private const string FixtureFrame =
        "28b52ffd0068350100f86378206e7773796e632073656c662d636865636b207061796c6f61643b206301003b48ca09";
    private const string FixturePlain =
        "cx nwsync self-check payload; cx nwsync self-check payload; cx nwsync self-check payload; cx nws";
    private const string FixtureResRef = "cx_check";
    private const ushort FixtureResType = 2022;

    /// <summary>
    /// Builds a throw-away store -- one meta DB and one shard, through the engine's own sqlite3 -- and reads a
    /// known resource back out of it: the two queries, the NSYC framing, the zstd frame, the three refusals
    /// (unknown resref, unknown restype, closed reader) and two threads reading at once. Skips LOUDLY where the
    /// host exports no sqlite3, because a check that quietly passes on an empty host is worse than no check.
    /// </summary>
    /// <summary>Off-device check of <see cref="IoPriorityState"/>: foreground marks and external engine foreground
    /// activity pause background permits until released, and <see cref="DefaultBgCap"/> bounds concurrent background
    /// fetches across worker threads without deadlock.</summary>
    private static void PriorityGateSelfCheck(Checker check)
    {
        Func<bool>? savedExt;
        long savedYields;
        int savedCap;
        lock (_io.Gate)
        {
            savedExt = _io.ExternalForeground;
            savedYields = _io.BgYields;
            savedCap = _io.BgCapOverride;
            _io.BgCapOverride = DefaultBgCap;
            _io.ExternalForeground = static () => false;
        }
        try
        {
            // 1. Explicit BeginForeground / EndForeground holds a background permit until released.
            BeginForeground();
            using var entered = new ManualResetEventSlim(false);
            using var acquired = new ManualResetEventSlim(false);
            var tFg = new Thread(() =>
            {
                entered.Set();
                WaitBackgroundIo(acquirePermit: true);
                acquired.Set();
                ReleaseBackgroundIo();
            }) { IsBackground = true, Name = "cx-nwsync-fgcheck" };
            tFg.Start();
            check.Expect(entered.Wait(2000), "priority-gate fg worker started");
            check.Expect(!acquired.Wait(40), "background permit stayed yielded while BeginForeground was held");
            EndForeground();
            check.Expect(acquired.Wait(2000), "background permit woke immediately on EndForeground");
            tFg.Join(2000);

            // 2. External foreground predicate (CExoResMan::Demand / NetProcessReceivedFrames) also yields background I/O.
            int extFlag = 1;
            lock (_io.Gate) _io.ExternalForeground = () => Volatile.Read(ref extFlag) != 0;
            using var extEntered = new ManualResetEventSlim(false);
            using var extAcquired = new ManualResetEventSlim(false);
            var tExt = new Thread(() =>
            {
                extEntered.Set();
                WaitBackgroundIo(acquirePermit: false);
                extAcquired.Set();
            }) { IsBackground = true, Name = "cx-nwsync-extcheck" };
            tExt.Start();
            check.Expect(extEntered.Wait(2000), "priority-gate external-fg worker started");
            check.Expect(!extAcquired.Wait(40), "background read stayed yielded while ExternalForeground was active");
            Volatile.Write(ref extFlag, 0);
            check.Expect(extAcquired.Wait(2000), "background read resumed once ExternalForeground cleared");
            tExt.Join(2000);

            // 3. Concurrency cap bounds active background permits to DefaultBgCap across 4 workers.
            lock (_io.Gate) _io.ExternalForeground = static () => false;
            int active = 0, peak = 0;
            using var holdGate = new ManualResetEventSlim(false);
            using var twoIn = new ManualResetEventSlim(false);
            var workers = new Thread[4];
            for (int k = 0; k < workers.Length; k++)
            {
                workers[k] = new Thread(() =>
                {
                    WaitBackgroundIo(acquirePermit: true);
                    try
                    {
                        int now = Interlocked.Increment(ref active);
                        int cur;
                        while (now > (cur = Volatile.Read(ref peak))
                               && Interlocked.CompareExchange(ref peak, now, cur) != cur) { }
                        if (now >= DefaultBgCap) twoIn.Set();
                        holdGate.Wait(2000);
                        Interlocked.Decrement(ref active);
                    }
                    finally { ReleaseBackgroundIo(); }
                }) { IsBackground = true, Name = $"cx-nwsync-capcheck-{k}" };
                workers[k].Start();
            }
            check.Expect(twoIn.Wait(2000), "two background workers reached the concurrency cap");
            BlockingWait.Sleep(30, "self-check: verify third and fourth workers stay queued past the background cap");
            int peakWhileHeld = Volatile.Read(ref peak);
            holdGate.Set();
            foreach (Thread w in workers) w.Join(2000);
            check.Expect(peakWhileHeld == DefaultBgCap && Volatile.Read(ref peak) <= DefaultBgCap,
                         $"background permit peak stayed capped at {DefaultBgCap} (saw {peakWhileHeld}/{peak})");
            long afterYields;
            lock (_io.Gate) afterYields = _io.BgYields;
            check.Expect(afterYields > savedYields, "priority-gate counted background yields");

            // 4. Dynamic cap uses PlayBgCap (1) outside Hold and HoldBgCap (2) during Hold.
            bool prevHold = LightmapBake.Hold;
            try
            {
                lock (_io.Gate) _io.BgCapOverride = 0;
                LightmapBake.Hold = false;
                int playCap;
                lock (_io.Gate) playCap = _io.EffectiveBgCap;
                LightmapBake.Hold = true;
                int holdCap;
                lock (_io.Gate) holdCap = _io.EffectiveBgCap;
                check.Expect(playCap == PlayBgCap && holdCap == HoldBgCap,
                             $"dynamic background cap should be {PlayBgCap} in play and {HoldBgCap} in hold (got {playCap}/{holdCap})");
            }
            finally { LightmapBake.Hold = prevHold; }
        }
        finally
        {
            lock (_io.Gate)
            {
                _io.ExternalForeground = savedExt;
                _io.BgYields = savedYields;
                _io.BgCapOverride = savedCap;
                _io.FgActive = 0;
                _io.BgActive = 0;
                Monitor.PulseAll(_io.Gate);
            }
        }
    }

    /// <summary>Off-device check of <see cref="CachePack"/>: persistence across reopen, corruption rejection, and
    /// two-slot generation rotation past the per-slot cap.</summary>
    private static void PackCacheSelfCheck(Checker check)
    {
        string dir = Path.Combine(Path.GetTempPath(), $"cx-pack-selfcheck-{Environment.ProcessId}");
        string basePath = Path.Combine(dir, "test.pack");
        try
        {
            if (Directory.Exists(dir)) Directory.Delete(dir, recursive: true);
            Directory.CreateDirectory(dir);
            var k1 = new CachePack.PackKey(0x1111_2222_3333_4444UL, 0x5555_6666_7777_8888UL, 0x99AA_BBCCu);
            var k2 = new CachePack.PackKey(0xAAAA_BBBB_CCCC_DDDDUL, 0x1234_5678_9ABC_DEF0UL, 0x0F1E_2D3Cu);
            var k3 = new CachePack.PackKey(0xCAFE_BABE_DEAD_BEEFUL, 0x0102_0304_0506_0708UL, 0x1357_2468u);
            byte[] p1 = new byte[120];
            byte[] p2 = new byte[120];
            byte[] p3 = new byte[120];
            for (int i = 0; i < 120; i++) { p1[i] = (byte)(i * 3 + 1); p2[i] = (byte)(i * 5 + 7); p3[i] = (byte)(i * 11 + 3); }

            // 1. Write two records to slot 0 (sized so 2 records hit the rotation threshold on reopen).
            const long smallSlot = 360;
            using (var pack = CachePack.Open(basePath, slotMaxBytes: smallSlot))
            {
                check.Expect(pack.FlushForCheck(3000), "pack startup scan finished");
                check.Expect(pack.EnqueueOwned(k1, (byte[])p1.Clone()), "pack accepted first record");
                check.Expect(pack.EnqueueOwned(k2, (byte[])p2.Clone()), "pack accepted second record");
                check.Expect(pack.FlushForCheck(3000), "pack flushed writes to disk");
                byte[]? scratch = null;
                check.Expect(pack.TryRead(k1, ref scratch, out int o1, out int l1) && l1 == p1.Length
                             && scratch.AsSpan(o1, l1).SequenceEqual(p1), "pack read back first record in-session");
                check.Expect(!pack.EnqueueOwned(k1, (byte[])p1.Clone()), "pack ignored duplicate enqueue for indexed key");
            }

            // 2. Reopen: slot 0 exceeded 87.5% of smallSlot, so slot 1 becomes active while slot 0 stays readable.
            using (var pack2 = CachePack.Open(basePath, slotMaxBytes: smallSlot))
            {
                check.Expect(pack2.FlushForCheck(3000), "reopened pack indexed and rotated cleanly");
                byte[]? scratch = null;
                check.Expect(pack2.TryRead(k1, ref scratch, out int o1, out int l1) && l1 == p1.Length
                             && scratch.AsSpan(o1, l1).SequenceEqual(p1), "slot 0 record remained readable after rotation");
                check.Expect(pack2.TryRead(k2, ref scratch, out int o2, out int l2) && l2 == p2.Length
                             && scratch.AsSpan(o2, l2).SequenceEqual(p2), "slot 0 second record remained readable after rotation");
                check.Expect(pack2.EnqueueOwned(k3, (byte[])p3.Clone()) && pack2.FlushForCheck(3000),
                             "rotated slot 1 accepted new record");
                check.Expect(pack2.TryRead(k3, ref scratch, out int o3, out int l3) && l3 == p3.Length
                             && scratch.AsSpan(o3, l3).SequenceEqual(p3), "slot 1 record read back intact");
            }

            // 3. Flip a payload byte on disk in slot 0 and verify corruption is rejected as a clean miss.
            CachePack.FlipByteForCheck(basePath + ".0", 16 + CachePack.RecHeaderBytes + 5);
            using (var pack3 = CachePack.Open(basePath, slotMaxBytes: smallSlot))
            {
                check.Expect(pack3.FlushForCheck(3000), "reopened pack with corrupted record indexed");
                byte[]? scratch = null;
                check.Expect(!pack3.TryRead(k1, ref scratch, out _, out _),
                             "corrupted pack record failed hash check and returned a clean miss");
                check.Expect(pack3.TryRead(k2, ref scratch, out int o2, out int l2) && l2 == p2.Length
                             && scratch.AsSpan(o2, l2).SequenceEqual(p2), "sibling record in slot 0 stayed intact");
                check.Expect(pack3.TryRead(k3, ref scratch, out int o3, out int l3) && l3 == p3.Length
                             && scratch.AsSpan(o3, l3).SequenceEqual(p3), "slot 1 record stayed intact across reopen");
            }
        }
        catch (Exception e) { check.Expect(false, $"PackCacheSelfCheck threw ({e.Message})"); }
        finally
        {
            try { if (Directory.Exists(dir)) Directory.Delete(dir, recursive: true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
    }

    internal static bool SelfCheck(ExtenderLog log)
    {
        _log ??= log;
        var check = new Checker(log, "NwSyncReader.SelfCheck");
        PriorityGateSelfCheck(check);
        PackCacheSelfCheck(check);
        // Foreground pack classification: hot models/walkmeshes/shaders/2da/sounds/portraits pack; world background never packs.
        check.Expect(IsPackableResType(ResTypeMdl, background: false)
                     && IsPackableResType(ResTypeWok, background: false)
                     && IsPackableResType(ResTypeDwk, background: false)
                     && IsPackableResType(ResTypePwk, background: false)
                     && IsPackableResType(ResTypeShd, background: false)
                     && IsPackableResType(ResTypeSsf, background: false)
                     && IsPackableResType(ResType2da, background: false)
                     && !IsPackableResType(ResTypeMdl, background: true)
                     && !IsPackableResType(2033, background: false),
                     "foreground packability includes models/walkmeshes/shaders/2da/ssf and excludes background and DDS");
        check.Expect(ShouldEnqueuePack(ResTypeWav, 256 << 10, background: false)
                     && ShouldEnqueuePack(ResTypeTga, 512 << 10, background: false)
                     && ShouldEnqueuePack(ResTypePlt, 128 << 10, background: false)
                     && !ShouldEnqueuePack(ResTypeWav, (4 << 20), background: false)
                     && ShouldEnqueuePack(ResTypeMdl, (4 << 20), background: false)
                     && !ShouldEnqueuePack(ResTypeMdl, 1024, background: true),
                     "media pack cap bounds wav/tga/plt to 2 MiB while allowing larger models and blocking background blobs");
        check.Expect(ClassifySqlitePath("/var/nwn/nwsync/nwsyncmeta.sqlite3"u8) == EngineDbKind.Meta
                     && ClassifySqlitePath("D:\\nwn\\nwsync\\NWSYNCMETA.SQLITE3"u8) == EngineDbKind.Meta
                     && ClassifySqlitePath("/tmp/nwsync/nwsyncdata_0.sqlite3"u8) == EngineDbKind.Shard
                     && ClassifySqlitePath("D:\\nwsync\\nwsyncdata_12.sqlite3"u8) == EngineDbKind.Shard
                     && ClassifySqlitePath("/tmp/nwsync/nwsyncdata_0.sqlite3-wal"u8) == EngineDbKind.None
                     && ClassifySqlitePath("/tmp/nwsync/writecheck.sqlite3"u8) == EngineDbKind.None,
                     "engine SQLite path classifier identifies meta and shard files on Linux and Windows without matching journals");
        if (!check.Ok)
        {
            log.Always("NwSyncReader.SelfCheck: FAILED -- I/O priority gate or pack cache invariant broke");
            return false;
        }
        if (EngineFn.Sqlite3OpenV2 == null || EngineFn.Sqlite3Exec == null || EngineFn.ZstdDecompressDCtx == null)
            return check.Skip("this host exports no sqlite3/zstd, so the store cannot be built or read");
        if (EngineFn.Sqlite3ThreadSafe != null && EngineFn.Sqlite3ThreadSafe() == 0)
        {
            log.Always("NwSyncReader.SelfCheck: FAILED -- sqlite3_threadsafe() is 0, so a private connection per thread is not sound");
            return false;
        }

        string dir = Path.Combine(Path.GetTempPath(), "cx-nwsync-selfcheck-" + Environment.ProcessId.ToString());
        string? skip = null;
        bool armed = _armed, ok;
        Source? live = _source;
        _armed = true;
        try
        {
            Directory.CreateDirectory(dir);
            string manifest = new string('a', HexLen);
            string sha = new string('b', HexLen);
            byte[] frame = Convert.FromHexString(FixtureFrame);
            byte[] plain = System.Text.Encoding.ASCII.GetBytes(FixturePlain);
            byte[] blob = new byte[NsycHeader + ZstdSubHeader + frame.Length];
            BitConverter.TryWriteBytes(blob.AsSpan(0), NsycMagic);
            BitConverter.TryWriteBytes(blob.AsSpan(4), NsycVersion);
            BitConverter.TryWriteBytes(blob.AsSpan(8), ProviderZstd);
            BitConverter.TryWriteBytes(blob.AsSpan(12), plain.Length);
            BitConverter.TryWriteBytes(blob.AsSpan(NsycHeader), 1);            // the provider's format tag
            frame.CopyTo(blob.AsSpan(NsycHeader + ZstdSubHeader));

            ok = Exec(Path.Combine(dir, MetaFile),
                      "create table if not exists manifest_resrefs (manifest_sha1 text not null, resref_sha1 text not null, " +
                      "resref text not null, restype int not null); delete from manifest_resrefs; " +
                      $"insert into manifest_resrefs values ('{manifest}', '{sha}', '{FixtureResRef}', {FixtureResType});");
            ok &= Exec(Path.Combine(dir, "nwsyncdata_0.sqlite3"),
                       "create table if not exists resrefs (sha1 text not null primary key, data blob not null, size int not null); " +
                       "delete from resrefs; " +
                       $"insert into resrefs values ('{sha}', x'{Convert.ToHexString(blob)}', {blob.Length});");

            _source = null;
            _manifests.Clear();
            CloseThread();
            lock (_said) _said.Clear();
            ok &= !TryRead("cx_check"u8, FixtureResType, out _, out _, out ReadStatus stClosed) && stClosed == ReadStatus.Closed;        // closed: refused, not read

            Open(manifest, dir);
            ok &= _source != null;
            ok &= TryRead("cx_check"u8, FixtureResType, out byte* got, out int n, out ReadStatus stHit) && stHit == ReadStatus.Hit && n == plain.Length;
            if (ok)
            {
                ok &= new ReadOnlySpan<byte>(got, n).SequenceEqual(plain);
                NativeMemory.Free(got);
            }
            // The store is binary-collated and the engine writes lowercase, so an upper-case resref must still hit.
            ok &= TryRead("CX_CHECK"u8, FixtureResType, out byte* up, out int un) && un == plain.Length;
            if (up != null) NativeMemory.Free(up);
            ok &= !TryRead("cx_nope"u8, FixtureResType, out _, out _, out ReadStatus stMiss) && stMiss == ReadStatus.Miss;         // unknown resref
            ok &= !TryRead("cx_check"u8, 1, out _, out _, out ReadStatus stType) && stType == ReadStatus.Miss;                     // right resref, wrong restype
            // Exclusive lock on the meta DB: reader must surface ReadStatus.Busy instead of conflating with a missing row.
            if (OpenDb(Path.Combine(dir, MetaFile), OpenWrite, out IntPtr lockDb))
            {
                byte[] beginSql = System.Text.Encoding.UTF8.GetBytes("BEGIN EXCLUSIVE;\0");
                byte[] endSql = System.Text.Encoding.UTF8.GetBytes("ROLLBACK;\0");
                int lockRc;
                fixed (byte* p = beginSql) lockRc = EngineFn.Sqlite3Exec(lockDb, p, IntPtr.Zero, IntPtr.Zero, null);
                if (lockRc == SqliteOk)
                {
                    ok &= !TryRead("cx_check"u8, FixtureResType, out _, out _, out ReadStatus stBusy) && stBusy == ReadStatus.Busy;
                    fixed (byte* p = endSql) _ = EngineFn.Sqlite3Exec(lockDb, p, IntPtr.Zero, IntPtr.Zero, null);
                }
                EngineFn.Sqlite3CloseV2(lockDb);
            }
            ok &= _tls is { Shards: 1 } && _errors == 0;
            ok &= Concurrent(log, plain);

            // Two manifests at once: the reader stands down rather than guess the priority walk.
            lock (_said) _said.Add("ambiguous");   // the fixture's stand-down is expected: no warning in a user's log
            Open(new string('c', HexLen), dir);
            ok &= _source == null && !TryRead("cx_check"u8, FixtureResType, out _, out _);
            Close();
            ok &= _source == null;
        }
        catch (IOException e)
        {
            skip = $"cannot build a fixture store under {dir}: {e.Message}";
            ok = true;
        }
        finally
        {
            CloseThread();
            _manifests.Clear();
            _source = live;
            _armed = armed;
            _calls = _hits = _closedMiss = _metaMiss = _dataMiss = _staleMiss = _busyMiss = _errors = _opens = _ambiguous = 0;
            _metaTicks = _fetchTicks = _zstdTicks = 0;
            _noteShards = 0;
            lock (_said) _said.Clear();
            try { Directory.Delete(dir, true); } catch (IOException) { /* a leftover fixture is harmless */ }
        }
        if (skip != null) return check.Skip(skip);
        log.Info(ok ? "NwSyncReader.SelfCheck: passed" : "NwSyncReader.SelfCheck: FAILED");
        return ok;
    }

    /// <summary>Reads a thread beyond the main one runs in the concurrency check. Enough that the two overlap
    /// for real: one read apiece would interleave by luck, not by construction.</summary>
    private const int CheckReaders = 2, CheckReads = 64;

    /// <summary>Two threads read the same fixture store at once, each proving every byte of the payload. Their
    /// handles are their own, so each closes them before it exits.</summary>
    private static bool Concurrent(ExtenderLog log, byte[] plain)
    {
        int bad = 0;
        var threads = new Thread[CheckReaders];
        for (int t = 0; t < CheckReaders; t++)
        {
            threads[t] = new Thread(() =>
            {
                for (int i = 0; i < CheckReads; i++)
                {
                    if (!TryRead("cx_check"u8, FixtureResType, out byte* got, out int n)
                        || n != plain.Length || !new ReadOnlySpan<byte>(got, n).SequenceEqual(plain))
                        Interlocked.Increment(ref bad);
                    if (got != null) NativeMemory.Free(got);
                }
                CloseThread();
            }) { IsBackground = true, Name = $"cx-nwsync-check-{t}" };
            threads[t].Start();
        }
        foreach (Thread th in threads) th.Join();
        if (bad != 0) log.Always($"NwSyncReader.SelfCheck: FAILED -- {bad} of {CheckReaders * CheckReads} concurrent reads did not come back whole");
        return bad == 0;
    }

    /// <summary>Run one script against a read-write connection, for the self-check's fixture store only.</summary>
    private static bool Exec(string path, string sql)
    {
        if (!OpenDb(path, OpenWrite, out IntPtr db)) return false;
        byte[] utf8 = System.Text.Encoding.UTF8.GetBytes(sql + "\0");
        int rc;
        fixed (byte* p = utf8) rc = EngineFn.Sqlite3Exec(db, p, IntPtr.Zero, IntPtr.Zero, null);
        if (rc != SqliteOk) Fail("fixture", ref _errors, $"cannot build {path}: {Msg(db)}");
        EngineFn.Sqlite3CloseV2(db);
        return rc == SqliteOk;
    }
}
