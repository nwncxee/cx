using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>How long a built texture is kept: the VRAM-budgeted cache whose world edge retires the INDEX while
/// the resource stays warm. All residency/eviction/metadata tables live in Rust (<c>cx_host::services::alloy::owned_textures</c>).</summary>
internal static unsafe partial class OwnedTextures
{
    /// <summary>VRAM the cache may hold, in bytes: the period's texture budget, shared with the world
    /// textures (<see cref="Db.TexBudget"/>). A non-negative override replaces it for self-checks only.</summary>
    internal static long Budget()
    {
        long over = RustHost.P19TexGetBudgetOverride();
        return over >= 0 ? over : Db.TexBudget.Bytes;
    }

    /// <summary>The bytes the cache holds, in use and idle.</summary>
    internal static long CacheBytes => RustHost.P19TexGetStatsSnap().TotalBytes;

    /// <summary>Post-build scalars of a plain texture, keyed on its cell-0 content key.</summary>
    private struct TexMeta
    {
        public int W, H, Bpp, Compressed, NumX, NumY;
        public float Alpha;
        public TexSource Source;

        internal RustOwnedTexMetaPod ToPod() => new()
        {
            W = W, H = H, Bpp = Bpp, Compressed = Compressed, NumX = NumX, NumY = NumY,
            Alpha = Alpha, ResType = Source.ResType,
            R0 = Source.R0, R1 = Source.R1, R2 = Source.R2, R3 = Source.R3,
        };

        internal static TexMeta FromPod(in RustOwnedTexMetaPod p) => new()
        {
            W = p.W, H = p.H, Bpp = p.Bpp, Compressed = p.Compressed, NumX = p.NumX, NumY = p.NumY,
            Alpha = p.Alpha, Source = new TexSource(p.ResType, p.R0, p.R1, p.R2, p.R3),
        };
    }

    /// <summary>The file a resref resolves to: the format that won the engine's race and that key entry's <c>RESID</c>.</summary>
    internal readonly record struct TexSource(ushort ResType, uint R0, uint R1, uint R2, uint R3);

    /// <summary>Where <paramref name="name"/> resolves now.</summary>
    private static TexSource SourceOf(byte* name)
    {
        ushort rt = TexLoad.Winner(name, out IntPtr winTable, out IntPtr entry);
        if (ResLocate.Find(name, ResTypes.Png, out IntPtr pngTable, out IntPtr pngEntry))
        {
            int winKind = rt == 0 ? 0 : new CExoKeyTable(winTable).Kind;
            uint winR2 = rt == 0 ? 0u : new CKeyTableEntry(entry).ResId[2];
            int pngKind = new CExoKeyTable(pngTable).Kind;
            uint pngR2 = new CKeyTableEntry(pngEntry).ResId[2];
            if (RustHost.P19TexLoadPngBeatsWinner(rt, winKind, winR2, pngKind, pngR2))
            {
                rt = ResTypes.Png;
                entry = pngEntry;
            }
        }
        if (rt == 0) return default;
        Span<uint> id = new CKeyTableEntry(entry).ResId;
        return new TexSource(rt, id[0], id[1], id[2], id[3]);
    }

    /// <summary>Does <paramref name="resref"/> resolve to a PNG, which the engine's texture loader does not read? Game thread, cold.</summary>
    internal static bool IsPng(string resref)
    {
        if (resref.Length is 0 or > ShaderResource.ResRefBytes || (!ResLocate.Ready && !ResLocate.Attach(out _))) return false;
        Span<byte> name = stackalloc byte[ShaderResource.ResRefBytes + 1];
        CX.Alloy.Db.TexRegistry.ResRef(resref, name);
        fixed (byte* p = name) return SourceOf(p).ResType == ResTypes.Png;
    }

    /// <summary>Plain un-schemed cell-0 FNV-1a 64 content key for <paramref name="resref"/>, matching <see cref="Key"/>.</summary>
    internal static ulong PlainKey(string resref) => RustHost.P19TexPlainKey(resref);

    /// <summary>Forget warm cache metadata for the named resrefs so subsequent engine resets rebuild from disk.</summary>
    internal static void InvalidateWarm(IEnumerable<string> resrefs)
    {
        if (RustHost.P19TexMetaCount() == 0) return;
        foreach (string r in resrefs)
            if (!string.IsNullOrEmpty(r)) RustHost.P19TexMetaRemove(PlainKey(r));
    }

    /// <summary>Forget all warm cache metadata (full refresh or archive mount edge).</summary>
    internal static void InvalidateWarmAll() => RustHost.P19TexMetaClear();

    private static AurTextureBuildAndStoreTextureFn _origBuildAndStoreTexture;
    private static OperatorNewArrayFn _znam;
    private const int PltMarker = 4;

    private static bool Plain(IntPtr tex)
    {
        var b = new CAurTextureBasic(tex);
        return b.FlagNeverBuild == 0 && b.FlagCube == 0 && b.Schemes == IntPtr.Zero
               && b.PltKind != PltMarker && b.Controller == IntPtr.Zero;
    }

    [UnmanagedCallersOnly]
    private static void OnBuildAndStoreTexture(IntPtr tex)
    {
        if (Armed && Budget() > 0 && Plain(tex) && TryWarm(tex)) return;
        if (_origBuildAndStoreTexture != null) _origBuildAndStoreTexture(tex);
        if (Armed && Budget() > 0) Capture(tex);
    }

    /// <summary>The cold build just finished: remember what it produced, if every cell came through the funnel.</summary>
    private static void Capture(IntPtr tex)
    {
        var b = new CAurTextureBasic(tex);
        if (!AurTex.IsBasic(tex) || !Plain(tex) || b.Image != IntPtr.Zero || b.ResolvedName == 0) return;
        uint* cells = (uint*)b.CellNames;
        int nx = b.NumX, ny = b.NumY;
        if (cells == null || nx <= 0 || ny <= 0 || b.FlagBuilt == 0) return;
        long total = (long)nx * ny;
        if (total <= 0 || total > MaxCells) return;
        if (!RustHost.P19TexCaptureCheckCells(cells, (int)total)) return;
        var m = new TexMeta
        {
            W = b.Width, H = b.Height, Bpp = b.Bpp,
            Compressed = b.CompressedSize, NumX = nx, NumY = ny,
            Alpha = b.AlphaMean,
            Source = SourceOf(NameOf(tex)),
        };
        RustHost.P19TexMetaSet(Key(tex, 0), m.ToPod());
    }

    /// <summary>The warm path: every cell of this texture is resident, so hand the engine Alloy's names and
    /// scalars and skip the read, decode, and upload.</summary>
    private static bool TryWarm(IntPtr tex)
    {
        if (_znam == null || !AurTex.IsBasic(tex) || new CAurTextureBasic(tex).ResolvedName == 0) return false;
        ulong k0 = Key(tex, 0);
        if (!WarmMeta(k0, SourceOf(NameOf(tex)), out TexMeta m)) { RustHost.P19TexRecordCacheMiss(); return false; }
        long rawCells = (long)m.NumX * m.NumY;
        if (m.NumX <= 0 || m.NumY <= 0 || rawCells <= 0 || rawCells > 4096) return false;
        int cells = (int)rawCells;
        uint[]? big = cells > 64 ? new uint[cells] : null;
        Span<uint> names = big != null ? big.AsSpan() : stackalloc uint[cells];
        if (RustHost.P19TexWarmResolveCells(k0, m.NumX, m.NumY, names) != cells) return false;
        IntPtr arrPtr = _znam((nuint)cells * 4);
        if (arrPtr == IntPtr.Zero) return false;
        uint* dst = (uint*)arrPtr;
        for (int i = 0; i < cells; i++) dst[i] = names[i];
        RustHost.P19TexWarmCommitCells(k0, names);
        FillWarm(tex, arrPtr, in m);
        FrameZones.Count(FrameZones.Ev.TexWarm);
        return true;
    }

    private static bool WarmMeta(ulong k0, in TexSource now, out TexMeta m)
    {
        if (RustHost.P19TexMetaCheckWarm(k0, now.ResType, now.R0, now.R1, now.R2, now.R3, out RustOwnedTexMetaPod pod))
        {
            m = TexMeta.FromPod(in pod);
            return true;
        }
        m = default;
        return false;
    }

    /// <summary>The field writes alone, so the self-check can run them over a stand-in object.</summary>
    private static void FillWarm(IntPtr tex, IntPtr names, in TexMeta m)
    {
        var b = new CAurTextureBasic(tex);
        b.CellNames = names;
        b.GlId = *(int*)names;
        b.NumX = (short)m.NumX; b.NumY = (short)m.NumY;
        b.Width = m.W; b.Height = m.H; b.Bpp = m.Bpp;
        b.CompressedSize = m.Compressed;
        b.AlphaMean = m.Alpha;
        b.Image = IntPtr.Zero;
        b.FlagBuilt = 1; b.FlagNoImage = 0;
    }

    /// <summary>Evict idle resources, oldest first, until the cache fits its budget. Zero managed allocations.</summary>
    private static void Evict()
    {
        int n = (int)RustHost.P19TexEvict(Budget());
        if (n > 0) FrameZones.Count(FrameZones.Ev.TexEvict, n);
    }

    /// <summary>The MODULE edge: clear warm metadata and schedule a full idle flush.</summary>
    internal static void ModuleUnloaded() => RustHost.P19TexModuleUnloaded();

    internal static string CacheNote()
    {
        long b = Budget();
        RustOwnedStatsSnap s = RustHost.P19TexGetStatsSnap();
        return $"texcache: {s.TotalBytes / OneMiB} MiB resident ({s.IdleBytes / OneMiB} idle) of {(b > 0 ? (b / OneMiB).ToString() : b == 0 ? "off" : "unprobed")} MiB, " +
               $"{s.CacheHits} warm builds, {s.CacheMisses} misses, {s.CacheKept} kept across the world edge, {s.CacheEvicted} evicted, {s.MetaCount} keys known, {s.IndexStale} stale index hits, {s.CacheFlushes} module flushes";
    }

    /// <summary>Keep-then-evict, the delete filter, and the warm fill over a stand-in object.</summary>
    internal static void SelfCheckCache(ExtenderLog log)
    {
        bool ok = true;
        long svBudget = RustHost.P19TexGetBudgetOverride();
        int svCfg = RustHost.P19TexGetBudgetCfgMb();
        RustHost.P19TexBytesStateGet(out long svBytes, out long svIdle, out bool svEvict, out bool svFlush);
        var svRes = new Dictionary<ulong, Entry>(_res);
        var svIdx = new Dictionary<int, ulong>(_index);
        var svOwned = new HashSet<uint>(_owned);
        int svPend = _pending.Count, svPendH = RustHost.P19TexPendingHandlesLen();
        int svMetaCount = RustHost.P19TexMetaCount();
        ulong[] svMetaKeys = svMetaCount > 0 ? new ulong[svMetaCount] : Array.Empty<ulong>();
        RustOwnedTexMetaPod[] svMetaVals = svMetaCount > 0 ? new RustOwnedTexMetaPod[svMetaCount] : Array.Empty<RustOwnedTexMetaPod>();
        int svMetaGot = svMetaCount > 0 ? RustHost.P19TexMetaCopyAll(svMetaKeys, svMetaVals) : 0;

        _res.Clear(); _index.Clear(); _owned.Clear(); RustHost.P19TexMetaClear();
        RustHost.P19TexBytesStateSet(0, 0, false, false);
        RustHost.P19TexSetBudgetCfgMb(1);
        RustHost.P19TexSetBudgetOverride(OneMiB);

        int svDrip = _dripFrame;
        ulong kA = 0xA00000000UL, kB = 0xB00000000UL;   // not-an-offset: synthetic content keys for self-check
        Replace(kA, 11, 101, 600 * 1024); _dripFrame = 10;
        Replace(kB, 12, 102, 600 * 1024); _index[13] = kB; _dripFrame = 20;
        uint* dead = stackalloc uint[3] { 11, 102, 12 };
        uint kept = FilterRetire(3, dead, out uint passN);
        ok &= passN == 2 && kept == 1 && _res.ContainsKey(kA) && _res[kA].Idle == 20 && !_index.ContainsKey(11)
              && _res.ContainsKey(kB) && _res[kB].Idle == 20 && RustHost.P19TexPendingHandlesLen() == svPendH + 2;
        Evict();
        RustHost.P19TexBytesStateGet(out long curBytes, out long curIdle, out _, out _);
        ok &= !_res.ContainsKey(kA) && _res.ContainsKey(kB) && _res[kB].Idle == 0 && curBytes == 600 * 1024
              && curIdle == 0 && !RustHost.P19TexPendingHandlesContains(102);

        RustHost.P19TexMetaSet(kB & ~CellMask, default);
        RustHost.P19TexSetBudgetOverride(1L << 40);
        uint* dead2 = stackalloc uint[1] { 13 };
        FilterRetire(1, dead2, out _);
        ModuleUnloaded(); Evict();
        RustHost.P19TexBytesStateGet(out curBytes, out _, out _, out bool curFlush);
        ok &= !_res.ContainsKey(kB) && RustHost.P19TexMetaCount() == 0 && curBytes == 0 && !curFlush;

        Replace(kA, 21, 201, 1024); _dripFrame = 30;
        uint* dead21 = stackalloc uint[1] { 21 };
        FilterRetire(1, dead21, out _);
        RustHost.P19TexBytesStateGet(out _, out curIdle, out _, out _);
        ok &= _res[kA].Idle != 0 && curIdle == 1024;
        Replace(kA, 22, 202, 2048);
        RustHost.P19TexBytesStateGet(out curBytes, out curIdle, out _, out _);
        ok &= _res[kA].Idle == 0 && curIdle == 0 && curBytes == 2048;
        uint* dead22 = stackalloc uint[1] { 22 };
        FilterRetire(1, dead22, out _);
        ModuleUnloaded(); Evict();
        _dripFrame = svDrip;

        byte* obj = stackalloc byte[0x100];   // not-an-offset: stand-in CAurTextureBasic buffer size
        NativeMemory.Clear(obj, 0x100);       // not-an-offset: stand-in buffer size
        uint* arr = stackalloc uint[2] { 7, 8 };
        var m = new TexMeta { W = 64, H = 32, Bpp = 4, Compressed = 0, NumX = 2, NumY = 1, Alpha = 0.5f };
        FillWarm((IntPtr)obj, (IntPtr)arr, in m);
        var objView = new CAurTextureBasic((IntPtr)obj);
        ok &= objView.GlId == 7 && objView.NumX == 2 && objView.NumY == 1
              && objView.Width == 64 && objView.Height == 32 && objView.FlagBuilt == 1
              && objView.Image == IntPtr.Zero && objView.AlphaMean == 0.5f;

        byte* obj2 = stackalloc byte[0x100];  // not-an-offset: stand-in buffer size
        NativeMemory.Clear(obj2, 0x100);      // not-an-offset: stand-in buffer size
        static void Name(byte* o, string n) { byte* d = NameOf((IntPtr)o); for (int i = 0; i < n.Length; i++) d[i] = (byte)n[i]; d[n.Length] = 0; }
        Name(obj, "tex_core_0145_d"); Name(obj2, "tex_core_0154_d");
        ok &= Key((IntPtr)obj, 0) != Key((IntPtr)obj2, 0);
        Name(obj2, "TEX_CORE_0145_D");
        ok &= Key((IntPtr)obj, 0) == Key((IntPtr)obj2, 0) && (Key((IntPtr)obj, 3) & CellMask) == 3
              && (Key((IntPtr)obj, 3) & ~CellMask) == Key((IntPtr)obj, 0);

        Name(obj, "nui_windowh");
        ulong plainKey = PlainKey("NUI_WindowH");
        ok &= plainKey == Key((IntPtr)obj, 0);
        RustHost.P19TexMetaSet(kA, default);
        ok &= !WarmMeta(kA, default, out _) && RustHost.P19TexMetaCount() == 0;
        RustHost.P19TexMetaSet(plainKey, new TexMeta { W = 16, H = 16, NumX = 1, NumY = 1 }.ToPod());
        RustHost.P19TexMetaSet(kB, new TexMeta { W = 32, H = 32, NumX = 1, NumY = 1 }.ToPod());
        InvalidateWarm(new[] { "NUI_WindowH" });
        ok &= RustHost.P19TexMetaCount() == 1;
        InvalidateWarmAll();
        ok &= RustHost.P19TexMetaCount() == 0;

        _res.Clear(); foreach (var kv in svRes) _res[kv.Key] = kv.Value;
        _index.Clear(); foreach (var kv in svIdx) _index[kv.Key] = kv.Value;
        _owned.Clear(); foreach (uint o in svOwned) _owned.Add(o);
        RustHost.P19TexMetaClear();
        for (int i = 0; i < svMetaGot; i++) RustHost.P19TexMetaSet(svMetaKeys[i], svMetaVals[i]);
        if (_pending.Count > svPend) _pending.RemoveRange(svPend, _pending.Count - svPend);
        RustHost.P19TexPendingHandlesRemove(101); RustHost.P19TexPendingHandlesRemove(102);
        RustHost.P19TexPendingHandlesRemove(201); RustHost.P19TexPendingHandlesRemove(202);
        RustHost.P19TexBytesStateSet(svBytes, svIdle, svEvict, svFlush);
        RustHost.P19TexSetBudgetOverride(svBudget);
        RustHost.P19TexSetBudgetCfgMb(svCfg);
        log.Info(ok ? "OwnedTextures.SelfCheckCache: passed" : "OwnedTextures.SelfCheckCache: FAILED -- keep/evict/filter/fill/key drifted");
    }
}
