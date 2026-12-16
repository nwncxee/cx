using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using CX.Engine;
using CX.Framework;
using static CX.Alloy.TexLoadRead;

namespace CX.Alloy;

/// <summary>
/// Alloy reads and decodes a world texture's DDS or TGA on the <c>cx-load</c> worker. Format priority race,
/// map-icon reservation/fit checks, byte accounting, and sweep rules delegate to Verus-verified Rust.
/// </summary>
internal static unsafe partial class TexLoad
{
    private const ushort KtxResType = 0x819, DdsResType = 0x7f1, Pc4ResType = 0x80b, TgaResType = 3;   // not-an-offset: restype ids
    private static ReadOnlySpan<ushort> FormatOrder => [KtxResType, DdsResType, Pc4ResType, TgaResType];

    private const int MaxEntries = 8192, MaxPending = 4096;
    private const long MaxHeldBytes = 512L << 20;
    private const int LogCap = 8;

    private static ExtenderLog? _log;
    private static bool _armed;
    private static readonly SlotJobTable<LoadJob, LoadEntry> _jobs = new(MaxEntries, MaxPending);
    private static readonly Handles _handles = new();
    private sealed class LooseState { public long Gen; public long AllGen; }
    private static readonly LooseState _loose = new();
    private static long _held, _drip;
    internal static long OfferTicks, BusyTicks;
    private const int DiagCap = 40;
    private static readonly HashSet<long> _neitherKeys = new();
    private static int _diagNeither, _diagEngineTga;
    private static long _offered, _ready, _hits, _tgaHits, _misses, _refused, _resident, _neither, _nwsync, _swept, _bytes, _workTicks, _full, _late;

    private sealed class LoadJob
    {
        public long Key;
        public ulong Sig;
        public TexLocation Loc;
        public byte* Data;
        public DdsReader.Info Info;
        public RasterReader.Raster Tga;
        public string? Why;
        public long Ticks;
        public int MapLimit;
        public bool MapSkipped;
        public uint R0, R1, R2, R3;
        public long LooseGen;
        public long AllGen;
    }

    private struct LoadEntry : ISlotEntry
    {
        public ulong Sig { get; set; }
        public IntPtr Data;
        public DdsReader.Info Info;
        public RasterReader.Raster Tga;
        public ushort ResType;
        public uint R0, R1, R2, R3;
        public long Bytes, Drip, LooseGen, AllGen;
        public bool IsLoose, MapIcon;
    }

    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        if (!ResLocate.Attach(out string? why))
        {
            log.Always($"TexLoad: REFUSED -- {why}; the engine reads every texture file on the main thread");
            return;
        }
        if (!Renderer.DdsRead.Boot)
        {
            log.Always("TexLoad: REFUSED -- the DDS decoder slot is the engine's (alloy.ddsread=0), so nothing prefetched here could ever be handed back; the engine reads every texture file on the main thread");
            return;
        }
        _armed = true;
        AttachRaster(log);
        log.Info($"TexLoad: armed -- every world DDS and TGA a material asks for (during an area load, inside LoadArea's texture suspend) is read and decoded on the cx-load worker");
    }

    internal static string Note()
        => !_armed ? "" : $"; texload: {_hits} served ({_tgaHits} TGA), {_misses} missed, {_ready} ready, {_bytes >> 20} MiB read, {_workTicks / (Stopwatch.Frequency / 1000)} ms on cx-load"
                          + $" (offered {_offered}, {_neither} neither DDS nor TGA, {_resident} resident, {_nwsync} from NWSync, {_refused} REFUSED, {_full} past the queue/hold cap, {_late} still reading at the hand-back, {_swept} swept) map_ready={_icons.Ready} map_served={_icons.Served}";

    internal static void Offer(IntPtr basic)
    {
        long t0 = Stopwatch.GetTimestamp();
        OfferOne(basic);
        OfferTicks += Stopwatch.GetTimestamp() - t0;
    }

    internal const int MapBudget = 32 << 20;
    private sealed class IconReadState { public long Served, Ready; }
    private static readonly IconReadState _icons = new();

    internal static bool OfferMapIcon(ReadOnlySpan<byte> icon, ref int budget)
    {
        if (!_armed || !TexStream.InTransition || !DdsReader.OwnsRelease
            || icon.Length != ShaderResource.ResRefBytes || icon[0] == 0) return false;
        Span<byte> name = stackalloc byte[ShaderResource.ResRefBytes + 1];
        icon.CopyTo(name);
        name[^1] = 0;
        int before = budget;
        fixed (byte* p = name)
            OfferName(p, IntPtr.Zero, ref budget);
        return budget < before;
    }

    internal static int MapReservation(int stored, int budget)
        => RustHost.P19TexLoadMapReservation(stored, budget);

    internal static bool MapFits(ReadOnlySpan<byte> raw, bool dds, int limit)
    {
        if (dds) return DdsReader.Parse(raw, out var i, out _)
            && RustHost.P19TexLoadMapFitsDds(i.Faces, i.ChainBytes, limit, DdsReader.PrefixBytes);
        return RasterReader.ParseTga(raw, out var t, out _) == RasterReader.Verdict.Pixels
            && RustHost.P19TexLoadMapFitsTga(t.W, t.H, t.Px, limit);
    }

    private static void OfferOne(IntPtr basic)
    {
        if (!_armed || basic == IntPtr.Zero || new CAurTextureBasic(basic).Schemes != IntPtr.Zero) return;
        byte* name = NameOf(basic);
        if (name == null || *name == 0) return;
        int ignored = 0;
        OfferName(name, basic, ref ignored);
    }

    private static void OfferName(byte* name, IntPtr basic, ref int budget)
    {
        bool map = basic == IntPtr.Zero;
        long key = (long)ResLocate.Key(name);
        if (_jobs.Entries.ContainsKey(key)) return;
        _offered++;
        if (!_jobs.QueueHasRoom || _held >= MaxHeldBytes) { _full++; return; }
        ushort rt = Winner(name, out IntPtr table, out IntPtr entry);
        if (rt != DdsResType && rt != TgaResType)
        {
            if (map) return;
            _neither++;
            _neitherKeys.Add(key);
            if (TexStream.InTransition && ++_diagNeither <= DiagCap) _log?.Info($"TexLoad: [diag] offered {Marshal.PtrToStringAnsi((IntPtr)name)} (requested {Marshal.PtrToStringAnsi((IntPtr)Unsafe.AsPointer(ref new CAurTextureBasic(basic).Name))}): neither DDS nor TGA wins -- {Race(name)}");
            return;
        }
        uint* resId = stackalloc uint[ResLocate.ResIdWords];
        if (!Locate(table, entry, resId, out TexLocation loc, out string? why))
        {
            if (why == null) return;
            if (++_refused <= LogCap) _log?.Always($"TexLoad: {Marshal.PtrToStringAnsi((IntPtr)name)}: {why} -- the engine reads it");
            return;
        }
        int limit = 0;
        if (map)
        {
            if (loc.Kind is not (KindErf or KindBif) || loc.Compressed
                || (rt == TgaResType && (_rasterSlot == null || _engRaster == null))) return;
            limit = MapReservation(loc.StoredSize, budget);
            if (limit == 0 || _held > MaxHeldBytes - limit) return;
            budget -= limit;
        }
        LoadJob j = _jobs.Rent();
        j.MapLimit = limit; j.MapSkipped = false;
        j.Key = key; j.Sig = loc.TableId; j.Loc = loc; j.Data = null; j.Why = null; j.Ticks = 0;
        j.LooseGen = Volatile.Read(ref _loose.Gen);
        j.AllGen = Volatile.Read(ref _loose.AllGen);
        j.R0 = resId[0]; j.R1 = resId[1]; j.R2 = resId[2]; j.R3 = resId[3];
        _jobs.Start("cx-load", Worker);
        _jobs.Offer(j, key, loc.TableId);
        _jobs.Entries[key] = new LoadEntry { MapIcon = map, Sig = loc.TableId, ResType = rt, IsLoose = loc.Kind == KindLoose, LooseGen = j.LooseGen, AllGen = j.AllGen };
    }

    internal static void InvalidateLoose()
    {
        Interlocked.Increment(ref _loose.Gen);
        if (_jobs.Entries.Count == 0) return;
        List<long>? dead = null;
        foreach (var kv in _jobs.Entries)
            if (kv.Value.IsLoose) (dead ??= new List<long>()).Add(kv.Key);
        if (dead == null) return;
        for (int i = 0; i < dead.Count; i++)
        {
            if (!_jobs.Entries.TryGetValue(dead[i], out LoadEntry e)) continue;
            if (e.Data != IntPtr.Zero)
            {
                Free(e);
                _held = Math.Max(0, _held - e.Bytes);
            }
            _jobs.Entries.Remove(dead[i]);
        }
    }

    internal static void InvalidateAll()
    {
        Interlocked.Increment(ref _loose.Gen);
        Interlocked.Increment(ref _loose.AllGen);
        if (_jobs.Entries.Count == 0) return;
        foreach (var kv in _jobs.Entries)
        {
            if (kv.Value.Data != IntPtr.Zero)
            {
                Free(kv.Value);
                _held = Math.Max(0, _held - kv.Value.Bytes);
            }
        }
        _jobs.Entries.Clear();
    }

    private static readonly Action<LoadJob> Worker = Work;

    private static byte* NameOf(IntPtr basic)
    {
        var b = new CAurTextureBasic(basic);
        byte* resolved = (byte*)Unsafe.AsPointer(ref b.ResolvedName);
        return *resolved != 0 ? resolved : (byte*)Unsafe.AsPointer(ref b.Name);
    }

    internal static ushort Winner(byte* name, out IntPtr table, out IntPtr entry)
    {
        table = entry = IntPtr.Zero;
        Span<IntPtr> tables = stackalloc IntPtr[FormatOrder.Length];
        Span<IntPtr> entries = stackalloc IntPtr[FormatOrder.Length];
        Span<int> kinds = stackalloc int[FormatOrder.Length];
        if (ResLocate.ResMan == IntPtr.Zero) return 0;
        ResRef rr = ResRef.Of(name);
        for (int f = 0; f < FormatOrder.Length; f++)
        {
            kinds[f] = 0;
            if (!ResLocate.Find(&rr, FormatOrder[f], out tables[f], out entries[f])) continue;
            kinds[f] = new CExoKeyTable(tables[f]).Kind;
        }
        int won = Pick(kinds);
        if (won < 0) return 0;
        table = tables[won]; entry = entries[won];
        return FormatOrder[won];
    }

    internal static int Pick(ReadOnlySpan<int> kinds)
        => kinds.Length < 4 ? -1 : RustHost.P19TexLoadPickFormat(kinds[0], kinds[1], kinds[2], kinds[3]);

    internal static int KindRank(int kind) => RustHost.P19TexLoadKindRank(kind);

    private static string Race(byte* name)
    {
        ResRef rr = ResRef.Of(name);
        var sb = new StringBuilder();
        for (int f = 0; f < FormatOrder.Length; f++)
        {
            int kind = ResLocate.Find(&rr, FormatOrder[f], out IntPtr table, out _) ? new CExoKeyTable(table).Kind : 0;
            sb.Append($"{(f > 0 ? ", " : "")}0x{FormatOrder[f]:x} kind {kind}");
        }
        return sb.ToString();
    }

    internal static void NoteEngineTga(IntPtr name)
    {
        if (!_armed || !TexStream.InTransition || ++_diagEngineTga > DiagCap) return;
        long key = (long)ResLocate.Key((byte*)name);
        string why = _jobs.Entries.TryGetValue(key, out LoadEntry e)
                ? $"an entry is held (restype 0x{e.ResType:x}, {(e.Data == IntPtr.Zero ? "still reading" : "ready")})"
            : _neitherKeys.Contains(key) ? "offered, but the race found neither DDS nor TGA"
            : "never offered";
        _log?.Info($"TexLoad: [diag] the engine read TGA {Marshal.PtrToStringAnsi(name)} -- {why}");
    }

    private static bool Locate(IntPtr tablePtr, IntPtr entryPtr, uint* resId, out TexLocation loc, out string? why)
    {
        bool ok = ResLocate.Locate(tablePtr, entryPtr, resId, out loc, out why, out ResLocate.Source src);
        if (src == ResLocate.Source.Resident) _resident++;
        else if (src == ResLocate.Source.NwSync) _nwsync++;
        return ok;
    }

    private static void Work(LoadJob j)
    {
        long t0 = Stopwatch.GetTimestamp();
        try
        {
            if (j.Loc.Kind == KindNwSync) NwSync(j);
            else if (_handles.Read(j.Loc, out ReadOnlySpan<byte> raw, out j.Why)) Prepare(j, raw);
        }
        catch (Exception e) { j.Why = e.Message; }
        j.Ticks = Stopwatch.GetTimestamp() - t0;
        Interlocked.Add(ref BusyTicks, j.Ticks);
    }

    private static void Prepare(LoadJob j, ReadOnlySpan<byte> raw)
    {
        if (j.MapLimit > 0 && !MapFits(raw, j.Loc.ResType == DdsResType, j.MapLimit))
        {
            j.MapSkipped = true;
            return;
        }
        if (j.Loc.ResType == TgaResType) j.Data = RasterReader.PrepareTga(raw, out j.Tga, out j.Why);
        else j.Data = DdsReader.Prepare(raw, out j.Info, out j.Why);
    }

    private static void NwSync(LoadJob j)
    {
        Span<byte> name = stackalloc byte[j.Loc.Path.Length];
        Encoding.ASCII.GetBytes(j.Loc.Path, name);
        if (!NwSyncReader.TryRead(name, j.Loc.ResType, out byte* data, out int size))
        {
            j.Why = "NWSync: no row (counted on the nwsync note)";
            return;
        }
        try { Prepare(j, new ReadOnlySpan<byte>(data, size)); }
        finally { NativeMemory.Free(data); }
    }

    internal static void Drip()
    {
        if (!_armed) return;
        _drip++;
        SwapRaster();
        Publish();
        Sweep();
    }

    private static void Publish()
    {
        while (_jobs.TryTake(out LoadJob j))
        {
            if (j.Data == null)
            {
                if (_jobs.Entries.TryGetValue(j.Key, out LoadEntry cur)
                    && cur.Data == IntPtr.Zero
                    && cur.Sig == j.Sig
                    && cur.LooseGen == j.LooseGen
                    && cur.AllGen == j.AllGen)
                {
                    _jobs.Entries.Remove(j.Key);
                }
                if (!j.MapSkipped && ++_refused <= LogCap) _log?.Always($"TexLoad: {j.Loc.Path}+{j.Loc.Offset}: {j.Why ?? "no bytes"} -- the engine reads it");
            }
            else
            {
                bool tga = j.Loc.ResType == TgaResType;
                bool isLoose = j.Loc.Kind == KindLoose;
                long tgaBytes = (long)j.Tga.W * j.Tga.H * j.Tga.Px;
                long bytes = RustHost.P19TexLoadPublishBytes(tga, tgaBytes, DdsReader.PrefixBytes, j.Info.ChainBytes);
                var e = new LoadEntry { MapIcon = j.MapLimit > 0, Sig = j.Sig, Data = (IntPtr)j.Data, Info = j.Info, Tga = j.Tga, ResType = j.Loc.ResType,
                                        Bytes = bytes, Drip = _drip, LooseGen = j.LooseGen, AllGen = j.AllGen, IsLoose = isLoose,
                                        R0 = j.R0, R1 = j.R1, R2 = j.R2, R3 = j.R3 };
                if (j.AllGen == Volatile.Read(ref _loose.AllGen)
                    && (!isLoose || j.LooseGen == Volatile.Read(ref _loose.Gen))
                    && _jobs.File(j.Key, j.Sig, e))
                { _held += bytes; _bytes += bytes; _ready++; if (e.MapIcon) _icons.Ready++; }
                else Free(e);
            }
            _workTicks += j.Ticks;
            j.Data = null; j.Loc = default; j.Why = null; j.MapLimit = 0; j.MapSkipped = false;
            _jobs.Recycle(j);
        }
    }

    private static void Sweep()
    {
        byte mode = RustHost.P19TexLoadShouldSweep(_held, _jobs.Entries.Count, _drip);
        if (mode == 0) return;
        bool overBudget = mode == 2;
        List<long>? dead = null;
        foreach (var kv in _jobs.Entries)
        {
            if (kv.Value.Data == IntPtr.Zero) continue;
            if (!RustHost.P19TexLoadEntryExpired(overBudget, _drip, kv.Value.Drip)) continue;
            (dead ??= new List<long>()).Add(kv.Key);
        }
        if (dead == null) return;
        for (int i = 0; i < dead.Count; i++)
        {
            if (!_jobs.Entries.TryGetValue(dead[i], out LoadEntry e)) continue;
            Free(e);
            _held = Math.Max(0, _held - e.Bytes);
            _swept++;
            _jobs.Entries.Remove(dead[i]);
        }
    }

    internal static byte* Take(IntPtr name, out DdsReader.Info info)
    {
        byte* data = Take(name, DdsResType, out LoadEntry e);
        info = e.Info;
        return data;
    }

    internal static byte* TakeTga(IntPtr name, out RasterReader.Raster tga)
    {
        byte* data = Take(name, TgaResType, out LoadEntry e);
        tga = e.Tga;
        if (data != null) _tgaHits++;
        return data;
    }

    private static byte* Take(IntPtr name, ushort resType, out LoadEntry e)
    {
        e = default;
        if (!_armed || name == IntPtr.Zero) return null;
        long key = (long)ResLocate.Key((byte*)name);
        if (!_jobs.Entries.TryGetValue(key, out e)) { if (resType == DdsResType) _misses++; e = default; return null; }
        if (e.ResType != resType) { e = default; return null; }
        if (e.Data == IntPtr.Zero)
        {
            Publish();
            if (!_jobs.Entries.TryGetValue(key, out e) || e.Data == IntPtr.Zero) { _misses++; _late++; e = default; return null; }
        }
        _jobs.Entries.Remove(key);
        _held = Math.Max(0, _held - e.Bytes);
        if ((e.MapIcon && Winner((byte*)name, out _, out _) != resType)
            || !StillAt((byte*)name, e) || e.AllGen != Volatile.Read(ref _loose.AllGen) || (e.IsLoose && e.LooseGen != Volatile.Read(ref _loose.Gen)))
        {
            Free(e);
            _misses++;
            e = default;
            return null;
        }
        _hits++;
        if (e.MapIcon) _icons.Served++;
        return (byte*)e.Data;
    }

    private static void Free(in LoadEntry e)
    {
        if (e.ResType == TgaResType) NativeMemory.Free((void*)e.Data);
        else DdsReader.FreePrepared((byte*)e.Data);
    }

    private static bool StillAt(byte* name, in LoadEntry e)
        => ResLocate.StillAt(name, e.ResType, e.R0, e.R1, e.R2, e.R3);
}
