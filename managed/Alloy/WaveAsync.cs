using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Engine;
using CX.Framework;
using static CX.Alloy.TexLoadRead;

namespace CX.Alloy;

/// <summary>
/// Eliminates main-thread freezes caused by <c>CResWave::OnResourceServiced</c> synchronously decoding
/// <c>BMU V1.0</c> MP3-compressed <c>.wav</c> resources (ambient loops, area sounds, music stingers) whenever
/// the player walks into a sound source's hearing radius.
/// <para>
/// Sounds bound through <c>CExoSoundSource::SetResRef</c> or started through <c>CExoSoundSourceInternal::Play</c>
/// are read and decoded on a dedicated background worker using the engine's stateless <c>OpenMP3_*</c> routines
/// into standard 46-byte-header RIFF/WAVE PCM buffers held in a bounded LRU cache. <c>CExoResMan::Demand</c>
/// serves cached PCM buffers directly through <c>CExoResMan::Malloc</c> so <c>CResWave::OnResourceServiced</c>
/// sees <c>RIFF</c> and completes in microseconds with standard engine ownership.
/// </para>
/// </summary>
internal static unsafe class WaveAsync
{
    internal const ushort WavResType = 4;
    internal const int WavHeaderBytes = 46;
    private const int ResRefMax = 16;

    /// <summary>Maximum decoded PCM bytes retained across the session before evicting least-recently-used waves.</summary>
    internal const long MaxCacheBytes = 128L << 20;
    /// <summary>Sanity ceiling for a single decoded RIFF/WAVE buffer entering the cache.</summary>
    private const int MaxSingleWaveBytes = 48 << 20;
    /// <summary>Scratch sizes for stateless engine OpenMP3 stack objects (Linux/Win Decoder is ~31.8 KiB).</summary>
    private const int LibBufBytes = 64;
    private const int IterBufBytes = 128;
    private const int FrameBufBytes = 128;
    private const int DecBufBytes = 65536;
    private const int MaxSamplesPerFrame = 1152;

    [StructLayout(LayoutKind.Sequential)]
    private struct StereoSample
    {
        public short Left;
        public short Right;
    }

    // FourCC / header tags in little-endian u32 form.
    private const uint BmuMagic0 = 0x20554d42u;  // not-an-offset: FourCC 'BMU '
    private const uint BmuMagic1 = 0x302e3156u;  // not-an-offset: FourCC 'V1.0'
    private const uint RiffMagic = 0x46464952u;  // not-an-offset: FourCC 'RIFF'
    private const uint WaveMagic = 0x45564157u;  // not-an-offset: FourCC 'WAVE'
    private const uint FmtMagic  = 0x20746d66u;  // not-an-offset: FourCC 'fmt '
    private const uint DataMagic = 0x61746164u;  // not-an-offset: FourCC 'data'
    private const uint ResStatusServiced = 0x04u;  // not-an-offset: CRes serviced status bit
    private const uint ResStatusServicing = 0x10u; // not-an-offset: CRes servicing-in-progress bit

    private const int DemandChainPriority = 0;
    private const int PlayChainPriority = 0;
    private const int SetResRefChainPriority = 0;

    /// <summary>Zero-allocation 16-byte lowercase ASCII key for <c>CResRef</c> lookups on hot hooks.</summary>
    internal readonly struct ResRefKey : IEquatable<ResRefKey>
    {
        public readonly ulong Lo;
        public readonly ulong Hi;

        private ResRefKey(ulong lo, ulong hi) { Lo = lo; Hi = hi; }

        public bool IsEmpty => Lo == 0 && Hi == 0;

        public static ResRefKey From(ReadOnlySpan<byte> raw)
        {
            ulong lo = 0, hi = 0;
            int n = Math.Min(raw.Length, ResRefMax);
            for (int i = 0; i < n; i++)
            {
                byte c = raw[i];
                if (c == 0) break;
                if (c is >= (byte)'A' and <= (byte)'Z') c = (byte)(c + ('a' - 'A'));
                if (i < 8) lo |= (ulong)c << (i * 8);
                else hi |= (ulong)c << ((i - 8) * 8);
            }
            return new ResRefKey(lo, hi);
        }

        public static ResRefKey From(ReadOnlySpan<char> name)
        {
            Span<byte> buf = stackalloc byte[ResRefMax];
            int n = Math.Min(name.Length, ResRefMax);
            for (int i = 0; i < n; i++)
            {
                char ch = name[i];
                if (ch == '\0') { n = i; break; }
                buf[i] = ch < 128 ? (byte)ch : (byte)'?';
            }
            return From(buf[..n]);
        }

        public int WriteAscii(Span<byte> dst)
        {
            int n = 0;
            for (int i = 0; i < ResRefMax && i < dst.Length; i++)
            {
                byte b = (byte)((i < 8 ? Lo >> (i * 8) : Hi >> ((i - 8) * 8)) & 0xffu); // not-an-offset: byte mask
                if (b == 0) break;
                dst[n++] = b;
            }
            return n;
        }

        public bool Equals(ResRefKey other) => Lo == other.Lo && Hi == other.Hi;
        public override bool Equals(object? obj) => obj is ResRefKey other && Equals(other);
        public override int GetHashCode() => HashCode.Combine(Lo, Hi);
    }

    internal enum PrepState : byte { Ready, Plain, InFlight }
    private enum EntryKind : byte { InFlight, Plain, Decoded }

    private sealed class CacheEntry
    {
        public ResRefKey Key;
        public EntryKind Kind;
        public byte[]? Pcm;
        public LinkedListNode<CacheEntry>? LruNode;
        public bool Urgent;
    }

    private readonly struct DecodeJob(ResRefKey key, TexLocation loc, int gen, bool urgent)
    {
        public readonly ResRefKey Key = key;
        public readonly TexLocation Loc = loc;
        public readonly int Gen = gen;
        public readonly bool Urgent = urgent;
    }

    private sealed class WaveState
    {
        public readonly object Gate = new();
        public readonly Dictionary<ResRefKey, CacheEntry> Entries = new(256);
        public readonly LinkedList<CacheEntry> Lru = new();
        public readonly Queue<DecodeJob> Urgent = new();
        public readonly Queue<DecodeJob> Prefetch = new();
        public long CachedBytes;
        public long Edge = long.MinValue;
        public int Gen;
        public bool Armed;
        public bool WorkerStarted;
        public ExtenderLog? Log;

        public ResManDemandFn* NextDemand;
        public SoundSrcInternalPlayFn* NextPlay;
        public SoundSourceSetResRefFn* NextSetResRef;

        // Cached native function pointers verified at Install().
        public OpenMp3LibCtorFn Mp3LibCtor;
        public OpenMp3IterCtorFn Mp3IterCtor;
        public OpenMp3IterGetNextFn Mp3IterGetNext;
        public OpenMp3DecCtorFn Mp3DecCtor;
        public OpenMp3DecProcessFn Mp3DecProcess;
        public OpenMp3FrameCtorFn Mp3FrameCtor;
        public OpenMp3FrameGetModeFn Mp3FrameGetMode;
        public OpenMp3FrameGetSampleRateFn Mp3FrameGetSampleRate;

        // Period telemetry.
        public long Prefetched, Decoded, PlainSeen, CacheHits, SyncCaptured, DeferredPlays, Evicted;
        public long DecodedBytes;
    }

    private static readonly WaveState _st = new();

    /// <summary>Arm logging state (before hooks install).</summary>
    internal static void Attach(ExtenderLog log) => _st.Log = log;

    /// <summary>Install <c>CExoResMan::Demand</c>, <c>CExoSoundSource::SetResRef</c>, and
    /// <c>CExoSoundSourceInternal::Play</c> hooks once every required engine routine resolves.</summary>
    internal static void Install(ExtenderLog log, HookService hooks)
    {
        _st.Log = log;
        if (!ResLocate.Attach(out string? why))
        {
            log.Info($"WaveAsync: stood down -- {why}");
            return;
        }
        if (EngineFn.ResManMalloc == null
            || EngineFn.SoundSrcInternalWithinRange == null
            || EngineFn.SoundAddNonPlayingLooping == null
            || EngineFn.OpenMp3LibCtor == null
            || EngineFn.OpenMp3IterCtor == null
            || EngineFn.OpenMp3IterGetNext == null
            || EngineFn.OpenMp3DecCtor == null
            || EngineFn.OpenMp3DecProcess == null
            || EngineFn.OpenMp3FrameCtor == null
            || EngineFn.OpenMp3FrameGetMode == null
            || EngineFn.OpenMp3FrameGetSampleRate == null)
        {
            log.Info("WaveAsync: stood down -- one or more OpenMP3/sound symbols did not resolve");
            return;
        }
        _st.Mp3LibCtor = EngineFn.OpenMp3LibCtor;
        _st.Mp3IterCtor = EngineFn.OpenMp3IterCtor;
        _st.Mp3IterGetNext = EngineFn.OpenMp3IterGetNext;
        _st.Mp3DecCtor = EngineFn.OpenMp3DecCtor;
        _st.Mp3DecProcess = EngineFn.OpenMp3DecProcess;
        _st.Mp3FrameCtor = EngineFn.OpenMp3FrameCtor;
        _st.Mp3FrameGetMode = EngineFn.OpenMp3FrameGetMode;
        _st.Mp3FrameGetSampleRate = EngineFn.OpenMp3FrameGetSampleRate;

        _st.NextDemand = hooks.ChainResManDemand(&OnResManDemand, DemandChainPriority);
        if (_st.NextDemand == null)
        {
            log.Info("WaveAsync: CExoResMan::Demand did not chain -- standing down");
            return;
        }
        _st.NextPlay = hooks.ChainSoundSrcInternalPlay(&OnSoundSourceInternalPlay, PlayChainPriority);
        _st.NextSetResRef = hooks.ChainSoundSourceSetResRef(&OnSoundSourceSetResRef, SetResRefChainPriority);
        _st.Armed = true;
        log.Info($"WaveAsync: armed -- async BMU V1.0 MP3 decoding with {MaxCacheBytes >> 20} MiB PCM LRU cache"
                 + (_st.NextPlay == null ? " (play deferral unavailable)" : "")
                 + (_st.NextSetResRef == null ? " (SetResRef prefetch unavailable)" : ""));
    }

    /// <summary>Drop cached PCM waves on a module transition so overrides/haks of the next module take effect.</summary>
    internal static void ModuleEdge()
    {
        lock (_st.Gate)
        {
            ClearLocked();
            _st.Edge = NwSyncReader.ContentEdge;
        }
    }

    /// <summary>Period-line telemetry clause, empty when no waves have been touched.</summary>
    internal static string Note()
    {
        long pref = Volatile.Read(ref _st.Prefetched);
        long dec = Volatile.Read(ref _st.Decoded);
        long hits = Volatile.Read(ref _st.CacheHits);
        long cap = Volatile.Read(ref _st.SyncCaptured);
        long def = Volatile.Read(ref _st.DeferredPlays);
        if (pref == 0 && dec == 0 && hits == 0 && cap == 0 && def == 0) return "";
        long mib = Volatile.Read(ref _st.CachedBytes) >> 20;
        long ev = Volatile.Read(ref _st.Evicted);
        return $"waves: {dec} decoded ({Volatile.Read(ref _st.DecodedBytes) >> 20} MiB), {hits} cache hits, "
             + $"{def} deferred plays, {pref} queued, {Volatile.Read(ref _st.PlainSeen)} plain"
             + (cap > 0 ? $", {cap} sync-captured" : "")
             + $", cache {mib}/{MaxCacheBytes >> 20} MiB"
             + (ev > 0 ? $" ({ev} evicted)" : "");
    }

    private static void SyncEdge()
    {
        long edge = NwSyncReader.ContentEdge;
        if (_st.Edge == edge) return;
        lock (_st.Gate)
        {
            if (_st.Edge == edge) return;
            ClearLocked();
            _st.Edge = edge;
        }
    }

    private static void ClearLocked()
    {
        _st.Entries.Clear();
        _st.Lru.Clear();
        _st.Urgent.Clear();
        _st.Prefetch.Clear();
        _st.CachedBytes = 0;
        _st.Gen++;
    }

    private static void EnsureWorkerLocked()
    {
        if (_st.WorkerStarted) return;
        _st.WorkerStarted = true;
        var t = new Thread(WorkerLoop)
        {
            Name = "cx-wave",
            IsBackground = true,
            Priority = ThreadPriority.BelowNormal,
        };
        t.Start();
    }

    // ---- hooks ----

    [UnmanagedCallersOnly]
    private static void OnSoundSourceSetResRef(IntPtr src, ResRef* resref, int setAuto)
    {
        (*_st.NextSetResRef)(src, resref, setAuto);
        if (!_st.Armed || resref == null) return;
        ReadOnlySpan<byte> raw = MemoryMarshal.AsBytes(MemoryMarshal.CreateReadOnlySpan(ref *resref, 1));
        ResRefKey key = ResRefKey.From(raw);
        if (key.IsEmpty) return;
        SyncEdge();
        PrepareMain(key, raw, urgent: false);
    }

    [UnmanagedCallersOnly]
    private static uint OnSoundSourceInternalPlay(IntPtr srcPtr, int fromList, int resume)
    {
        if (!_st.Armed || srcPtr == IntPtr.Zero)
            return (*_st.NextPlay)(srcPtr, fromList, resume);

        var src = new CExoSoundSourceInternal(srcPtr);
        if (src.SoundEngine.Ptr == IntPtr.Zero || src.SoundEngine.Enabled == 0)
            return (*_st.NextPlay)(srcPtr, fromList, resume);
        if ((src.Voice3d.Ptr != IntPtr.Zero && src.Voice3d.Source != 0)
            || (src.Voice2d.Ptr != IntPtr.Zero && src.Voice2d.Source != 0))
            return (*_st.NextPlay)(srcPtr, fromList, resume);
        if (src.Demanded != 0 || src.OneShot != 0)
            return (*_st.NextPlay)(srcPtr, fromList, resume);

        CRes res = src.Res;
        if (res.Ptr == IntPtr.Zero || (res.Status & ResStatusServiced) != 0 || res.KeyEntry == IntPtr.Zero)
            return (*_st.NextPlay)(srcPtr, fromList, resume);

        var ke = new CKeyTableEntry(res.KeyEntry);
        if (ke.ResType != WavResType)
            return (*_st.NextPlay)(srcPtr, fromList, resume);

        bool looping = src.Looping != 0;
        bool inRange = src.Is3d == 0 || EngineFn.SoundSrcInternalWithinRange(srcPtr) != 0;
        // Audible non-looping one-shot/interval sounds play immediately; looping sounds and inaudible
        // out-of-range 3D sounds defer while the background worker checks/decodes any BMU V1.0 MP3.
        if (!looping && inRange)
            return (*_st.NextPlay)(srcPtr, fromList, resume);

        ResRefKey key = ResRefKey.From(ke.ResRef);
        if (key.IsEmpty)
            return (*_st.NextPlay)(srcPtr, fromList, resume);

        SyncEdge();
        if (PrepareMain(key, ke.ResRef, urgent: inRange) != PrepState.InFlight)
            return (*_st.NextPlay)(srcPtr, fromList, resume);

        Interlocked.Increment(ref _st.DeferredPlays);
        if (looping)
        {
            if (src.List == 0)
                EngineFn.SoundAddNonPlayingLooping(src.SoundEngine.Ptr, srcPtr);
            uint len = src.Length;
            return len != 0 ? len : 1u;
        }
        uint cachedLen = src.Length;
        return cachedLen != 0 ? cachedLen : 1000u;
    }

    [UnmanagedCallersOnly]
    private static long OnResManDemand(IntPtr resman, IntPtr resPtr)
    {
        if (!_st.Armed || resman == IntPtr.Zero || resPtr == IntPtr.Zero)
            return (*_st.NextDemand)(resman, resPtr);

        var r = new CRes(resPtr);
        bool wasServiced = (r.Status & ResStatusServiced) != 0;
        bool isWav = false;
        ResRefKey key = default;
        if (!wasServiced && r.SourceKind != 0 && r.KeyEntry != IntPtr.Zero)
        {
            var ke = new CKeyTableEntry(r.KeyEntry);
            if (ke.ResType == WavResType)
            {
                isWav = true;
                key = ResRefKey.From(ke.ResRef);
                if (!key.IsEmpty)
                {
                    SyncEdge();
                    if (TryGetCached(key, out byte[]? pcm) && pcm != null)
                    {
                        int prevSize = r.Size;
                        r.Size = pcm.Length;
                        if (EngineFn.ResManMalloc(resman, resPtr) != 0 && r.Data != IntPtr.Zero)
                        {
                            fixed (byte* src = pcm)
                                Buffer.MemoryCopy(src, (void*)r.Data, pcm.Length, pcm.Length);
                            int ok = r.OnResourceServiced();
                            if (ok != 0)
                            {
                                r.Status = (r.Status & ~ResStatusServicing) | ResStatusServiced;
                                r.Demands = (ushort)(r.Demands + 1);
                                Interlocked.Increment(ref _st.CacheHits);
                                return (long)r.Data;
                            }
                        }
                        r.Size = prevSize;
                    }
                }
            }
        }

        long ret = (*_st.NextDemand)(resman, resPtr);
        if (!wasServiced && isWav && ret != 0 && !key.IsEmpty)
            CaptureAfterSyncDemand(key, resPtr, (byte*)ret);
        return ret;
    }

    /// <summary>Main thread: if <c>CResWave::OnResourceServiced</c> just decoded a BMU V1.0 MP3 synchronously,
    /// copy the resulting RIFF/WAVE PCM into the LRU cache so re-entering hearing range never decodes it twice.</summary>
    private static void CaptureAfterSyncDemand(ResRefKey key, IntPtr resPtr, byte* data)
    {
        var wave = new CResWave(resPtr);
        if (wave.Compressed == 0)
        {
            MarkPlain(key, _st.Gen);
            return;
        }
        Span<byte> hdr = stackalloc byte[12];
        fixed (byte* hp = hdr)
            Buffer.MemoryCopy(data, hp, 12, 12);
        uint magic0 = BinaryPrimitives.ReadUInt32LittleEndian(hdr);
        uint riffSize = BinaryPrimitives.ReadUInt32LittleEndian(hdr[4..]);
        uint magic2 = BinaryPrimitives.ReadUInt32LittleEndian(hdr[8..]);
        long total = (long)riffSize + 8L;
        if (magic0 != RiffMagic || magic2 != WaveMagic || total < WavHeaderBytes || total > MaxSingleWaveBytes)
            return;
        byte[] copy = new byte[(int)total];
        Marshal.Copy((IntPtr)data, copy, 0, copy.Length);
        StoreDecoded(key, copy, _st.Gen, fromSync: true);
    }

    // ---- queue + cache ----

    private static PrepState PrepareMain(ResRefKey key, ReadOnlySpan<byte> rawRef, bool urgent)
    {
        int gen;
        lock (_st.Gate)
        {
            gen = _st.Gen;
            if (_st.Entries.TryGetValue(key, out CacheEntry? e))
            {
                if (e.Kind == EntryKind.Decoded)
                {
                    TouchLocked(e);
                    return PrepState.Ready;
                }
                if (e.Kind == EntryKind.Plain) return PrepState.Plain;
                if (urgent && !e.Urgent)
                {
                    e.Urgent = true;
                    // Upgrade already-queued job to urgent without duplicating decode work (worker skips completed keys).
                    if (TryLocateMain(rawRef, out TexLocation loc))
                    {
                        _st.Urgent.Enqueue(new DecodeJob(key, loc, gen, urgent: true));
                        Monitor.Pulse(_st.Gate);
                    }
                }
                return PrepState.InFlight;
            }
        }

        if (!TryLocateMain(rawRef, out TexLocation found))
        {
            MarkPlain(key, gen);
            return PrepState.Plain;
        }

        lock (_st.Gate)
        {
            if (gen != _st.Gen) return PrepState.Plain;
            if (_st.Entries.TryGetValue(key, out CacheEntry? existing))
                return existing.Kind switch
                {
                    EntryKind.Decoded => PrepState.Ready,
                    EntryKind.Plain => PrepState.Plain,
                    _ => PrepState.InFlight,
                };
            _st.Entries[key] = new CacheEntry { Key = key, Kind = EntryKind.InFlight, Urgent = urgent };
            var job = new DecodeJob(key, found, gen, urgent);
            if (urgent) _st.Urgent.Enqueue(job);
            else _st.Prefetch.Enqueue(job);
            EnsureWorkerLocked();
            Monitor.Pulse(_st.Gate);
        }
        Interlocked.Increment(ref _st.Prefetched);
        return PrepState.InFlight;
    }

    private static bool TryLocateMain(ReadOnlySpan<byte> rawRef, out TexLocation loc)
    {
        loc = default;
        ResRef rr = default;
        Span<byte> dst = MemoryMarshal.AsBytes(MemoryMarshal.CreateSpan(ref rr, 1));
        dst.Clear();
        int n = Math.Min(rawRef.Length, ResRefMax);
        for (int i = 0; i < n; i++)
        {
            byte c = rawRef[i];
            if (c == 0) break;
            if (c is >= (byte)'A' and <= (byte)'Z') c = (byte)(c + ('a' - 'A'));
            dst[i] = c;
        }
        if (!ResLocate.Find(&rr, WavResType, out IntPtr table, out IntPtr entry))
            return false;
        uint* resId = stackalloc uint[ResLocate.ResIdWords];
        // OnSoundSourceSetResRef runs after NextSetResRef and OnSoundSourceInternalPlay runs with an existing
        // CRes header on the key entry (e.Res != 0); ResLocate.Locate only reads container metadata into loc.
        return ResLocate.Locate(table, entry, resId, out loc, out _, out _, allowResident: true);
    }

    private static bool TryGetCached(ResRefKey key, out byte[]? pcm)
    {
        lock (_st.Gate)
        {
            if (_st.Entries.TryGetValue(key, out CacheEntry? e) && e.Kind == EntryKind.Decoded && e.Pcm != null)
            {
                TouchLocked(e);
                pcm = e.Pcm;
                return true;
            }
        }
        pcm = null;
        return false;
    }

    private static void MarkPlain(ResRefKey key, int gen)
    {
        lock (_st.Gate)
        {
            if (gen != _st.Gen) return;
            if (_st.Entries.TryGetValue(key, out CacheEntry? e))
            {
                if (e.Kind == EntryKind.Decoded) return;
                e.Kind = EntryKind.Plain;
            }
            else
            {
                _st.Entries[key] = new CacheEntry { Key = key, Kind = EntryKind.Plain };
            }
        }
        Interlocked.Increment(ref _st.PlainSeen);
    }

    private static void StoreDecoded(ResRefKey key, byte[] pcm, int gen, bool fromSync)
    {
        if (pcm.Length > MaxSingleWaveBytes)
        {
            MarkPlain(key, gen);
            return;
        }
        lock (_st.Gate)
        {
            if (gen != _st.Gen) return;
            if (_st.Entries.TryGetValue(key, out CacheEntry? existing) && existing.Kind == EntryKind.Decoded)
            {
                TouchLocked(existing);
                return;
            }
            EvictForLocked(pcm.Length);
            CacheEntry entry = existing ?? new CacheEntry { Key = key };
            entry.Kind = EntryKind.Decoded;
            entry.Pcm = pcm;
            entry.LruNode = _st.Lru.AddFirst(entry);
            _st.Entries[key] = entry;
            _st.CachedBytes += pcm.Length;
        }
        if (fromSync) Interlocked.Increment(ref _st.SyncCaptured);
        else
        {
            Interlocked.Increment(ref _st.Decoded);
            Interlocked.Add(ref _st.DecodedBytes, pcm.Length);
        }
    }

    private static void TouchLocked(CacheEntry e)
    {
        if (e.LruNode != null && !ReferenceEquals(e.LruNode, _st.Lru.First))
        {
            _st.Lru.Remove(e.LruNode);
            _st.Lru.AddFirst(e.LruNode);
        }
    }

    private static void EvictForLocked(int need)
    {
        while (_st.CachedBytes + need > MaxCacheBytes && _st.Lru.Last != null)
        {
            CacheEntry victim = _st.Lru.Last.Value;
            _st.Lru.RemoveLast();
            victim.LruNode = null;
            if (victim.Pcm != null)
            {
                _st.CachedBytes -= victim.Pcm.Length;
                victim.Pcm = null;
            }
            _st.Entries.Remove(victim.Key);
            Interlocked.Increment(ref _st.Evicted);
        }
    }

    // ---- worker thread ----

    private static void WorkerLoop()
    {
        var handles = new Handles();
        byte* libBuf = (byte*)NativeMemory.AlignedAlloc(LibBufBytes, 16);
        byte* iterBuf = (byte*)NativeMemory.AlignedAlloc(IterBufBytes, 16);
        byte* frameBuf = (byte*)NativeMemory.AlignedAlloc(FrameBufBytes, 16);
        byte* decBuf = (byte*)NativeMemory.AlignedAlloc(DecBufBytes, 64);
        float[] sampleBuf = GC.AllocateArray<float>(2 * MaxSamplesPerFrame, pinned: true);
        try
        {
            while (true)
            {
                DecodeJob job;
                lock (_st.Gate)
                {
                    while (_st.Urgent.Count == 0 && _st.Prefetch.Count == 0)
                        Monitor.Wait(_st.Gate);
                    job = _st.Urgent.Count > 0 ? _st.Urgent.Dequeue() : _st.Prefetch.Dequeue();
                    if (job.Gen != _st.Gen) continue;
                    if (_st.Entries.TryGetValue(job.Key, out CacheEntry? cur) && cur.Kind != EntryKind.InFlight)
                        continue;
                }
                ProcessJob(in job, handles, libBuf, iterBuf, frameBuf, decBuf, sampleBuf);
            }
        }
        finally
        {
            handles.Dispose();
            NativeMemory.AlignedFree(libBuf);
            NativeMemory.AlignedFree(iterBuf);
            NativeMemory.AlignedFree(frameBuf);
            NativeMemory.AlignedFree(decBuf);
        }
    }

    private static void ProcessJob(in DecodeJob job, Handles handles,
                                   byte* libBuf, byte* iterBuf, byte* frameBuf, byte* decBuf, float[] sampleBuf)
    {
        try
        {
            if (job.Loc.Kind == KindNwSync)
            {
                if (!NwSyncReader.Armed) { MarkPlain(job.Key, job.Gen); return; }
                Span<byte> rr = stackalloc byte[ResRefMax];
                int len = job.Key.WriteAscii(rr);
                if (!NwSyncReader.TryRead(rr[..len], WavResType, out byte* data, out int size, background: !job.Urgent))
                {
                    MarkPlain(job.Key, job.Gen);
                    return;
                }
                byte[]? rawCopy = null;
                try
                {
                    if (size >= 8)
                    {
                        Span<byte> head = stackalloc byte[8];
                        fixed (byte* hp = head) Buffer.MemoryCopy(data, hp, 8, 8);
                        if (IsBmuHeader(head))
                        {
                            rawCopy = GC.AllocateUninitializedArray<byte>(size);
                            Marshal.Copy((IntPtr)data, rawCopy, 0, size);
                        }
                    }
                }
                finally { NativeMemory.Free(data); }
                if (rawCopy == null) { MarkPlain(job.Key, job.Gen); return; }
                byte[]? riff = DecodeBmuToRiff(rawCopy, libBuf, iterBuf, frameBuf, decBuf, sampleBuf);
                if (riff != null) StoreDecoded(job.Key, riff, job.Gen, fromSync: false);
                else MarkPlain(job.Key, job.Gen);
                return;
            }

            if (!handles.Read(job.Loc, out ReadOnlySpan<byte> raw, out _) || !IsBmuHeader(raw))
            {
                MarkPlain(job.Key, job.Gen);
                return;
            }
            byte[]? decoded = DecodeBmuToRiff(raw, libBuf, iterBuf, frameBuf, decBuf, sampleBuf);
            if (decoded != null) StoreDecoded(job.Key, decoded, job.Gen, fromSync: false);
            else MarkPlain(job.Key, job.Gen);
        }
        catch (Exception e)
        {
            _st.Log?.Info($"WaveAsync: worker decode faulted -- {e.Message}");
            MarkPlain(job.Key, job.Gen);
        }
    }

    /// <summary>True when <paramref name="raw"/> begins with the 8-byte <c>BMU V1.0</c> MP3 wrapper header.</summary>
    internal static bool IsBmuHeader(ReadOnlySpan<byte> raw)
        => raw.Length >= 8
        && BinaryPrimitives.ReadUInt32LittleEndian(raw) == BmuMagic0
        && BinaryPrimitives.ReadUInt32LittleEndian(raw[4..]) == BmuMagic1;

    /// <summary>Write a 46-byte standard PCM RIFF/WAVE header matching <c>CResWave::GetWaveInfo</c> and
    /// <c>OpenAL_SDL_LoadWAV_RW</c> into <paramref name="dst"/>.</summary>
    internal static void WriteRiffWaveHeader(Span<byte> dst, uint pcmBytes, ushort channels, uint sampleRate)
    {
        uint byteRate = sampleRate * channels * 2u;
        ushort blockAlign = (ushort)(channels * 2u);
        BinaryPrimitives.WriteUInt32LittleEndian(dst[0..], RiffMagic);
        BinaryPrimitives.WriteUInt32LittleEndian(dst[4..], pcmBytes + 38u);
        BinaryPrimitives.WriteUInt32LittleEndian(dst[8..], WaveMagic);
        BinaryPrimitives.WriteUInt32LittleEndian(dst[12..], FmtMagic);
        BinaryPrimitives.WriteUInt32LittleEndian(dst[16..], 18u);
        BinaryPrimitives.WriteUInt16LittleEndian(dst[20..], 1);
        BinaryPrimitives.WriteUInt16LittleEndian(dst[22..], channels);
        BinaryPrimitives.WriteUInt32LittleEndian(dst[24..], sampleRate);
        BinaryPrimitives.WriteUInt32LittleEndian(dst[28..], byteRate);
        BinaryPrimitives.WriteUInt16LittleEndian(dst[32..], blockAlign);
        BinaryPrimitives.WriteUInt16LittleEndian(dst[34..], 16);
        BinaryPrimitives.WriteUInt16LittleEndian(dst[36..], 0);
        BinaryPrimitives.WriteUInt32LittleEndian(dst[38..], DataMagic);
        BinaryPrimitives.WriteUInt32LittleEndian(dst[42..], pcmBytes);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static short ClipToShort(float v)
    {
        if (!(v > -32768f)) return float.IsNaN(v) ? (short)0 : short.MinValue;
        if (v >= 32767f) return short.MaxValue;
        return (short)v;
    }

    private static byte[]? DecodeBmuToRiff(ReadOnlySpan<byte> rawSpan,
                                           byte* libBuf, byte* iterBuf, byte* frameBuf, byte* decBuf, float[] sampleBuf)
    {
        int rawSize = rawSpan.Length;
        if (rawSize <= 8) return null;
        NativeMemory.Clear(libBuf, LibBufBytes);
        NativeMemory.Clear(iterBuf, IterBufBytes);
        NativeMemory.Clear(frameBuf, FrameBufBytes);
        NativeMemory.Clear(decBuf, DecBufBytes);

        _st.Mp3LibCtor((IntPtr)libBuf);
        fixed (byte* mp3Start = &rawSpan[8])
        fixed (float* samplePtr = sampleBuf)
        {
            _st.Mp3IterCtor((IntPtr)iterBuf, (IntPtr)libBuf, mp3Start, (uint)(rawSize - 8));
            _st.Mp3DecCtor((IntPtr)decBuf, (IntPtr)libBuf);
            _st.Mp3FrameCtor((IntPtr)frameBuf);

            // Estimate uncompressed PCM at ~12x MP3 size (typical 128 kbps stereo -> 1411 kbps PCM = 11x)
            // so most tracks decode into a single flat buffer with zero intermediate linked-list allocations.
            int cap = Math.Clamp(rawSize * 12 + WavHeaderBytes, 64 * 1024, MaxSingleWaveBytes);
            byte[] buf = new byte[cap];
            int pos = WavHeaderBytes;
            bool allMono = true;
            uint sampleRate = 0;
            ReadOnlySpan<float> left = sampleBuf.AsSpan(0, MaxSamplesPerFrame);
            ReadOnlySpan<float> right = sampleBuf.AsSpan(MaxSamplesPerFrame, MaxSamplesPerFrame);

            while (_st.Mp3IterGetNext((IntPtr)iterBuf, (IntPtr)frameBuf) != 0)
            {
                uint count = _st.Mp3DecProcess((IntPtr)decBuf, (IntPtr)frameBuf, samplePtr);
                if (count > MaxSamplesPerFrame) count = MaxSamplesPerFrame;
                uint mode = _st.Mp3FrameGetMode((IntPtr)frameBuf);
                uint sr = _st.Mp3FrameGetSampleRate((IntPtr)frameBuf);
                if (sr != 0) sampleRate = sr;
                bool mono = mode == 3u;
                allMono &= mono;

                int frameBytes = (int)(count * (mono ? 2u : 4u));
                if (frameBytes == 0) continue;
                if ((long)pos + frameBytes > MaxSingleWaveBytes) return null;
                if (pos + frameBytes > buf.Length)
                {
                    long next = Math.Min((long)MaxSingleWaveBytes, Math.Max((long)buf.Length * 2L, (long)pos + frameBytes));
                    Array.Resize(ref buf, (int)next);
                }

                if (mono)
                {
                    Span<short> dst = MemoryMarshal.Cast<byte, short>(buf.AsSpan(pos, frameBytes));
                    for (int i = 0; i < (int)count; i++)
                        dst[i] = ClipToShort((left[i] + right[i]) * 16384f);
                }
                else
                {
                    Span<StereoSample> dst = MemoryMarshal.Cast<byte, StereoSample>(buf.AsSpan(pos, frameBytes));
                    for (int i = 0; i < (int)count; i++)
                        dst[i] = new StereoSample { Left = ClipToShort(left[i] * 32767f), Right = ClipToShort(right[i] * 32767f) };
                }
                pos += frameBytes;
            }

            int pcmBytes = pos - WavHeaderBytes;
            if (pcmBytes <= 0 || sampleRate == 0) return null;
            ushort channels = allMono ? (ushort)1 : (ushort)2;
            if (buf.Length != pos) Array.Resize(ref buf, pos);
            WriteRiffWaveHeader(buf, (uint)pcmBytes, channels, sampleRate);
            return buf;
        }
    }

    // ---- self-check ----

    /// <summary>Off-device self-check covering <see cref="ResRefKey"/> case folding, BMU header detection,
    /// RIFF/WAVE header layout, clipping bounds, and LRU eviction accounting.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "WaveAsync.SelfCheck");

        // 1. Zero-alloc ResRefKey case folding, truncation at NUL, and round-trip ASCII encoding.
        ResRefKey k1 = ResRefKey.From("Amb_Rain_01\0garbage"u8);
        ResRefKey k2 = ResRefKey.From("AMB_RAIN_01"u8);
        ResRefKey k3 = ResRefKey.From("amb_rain_01".AsSpan());
        Span<byte> ascii = stackalloc byte[ResRefMax];
        int asciiLen = k1.WriteAscii(ascii);
        string rt = System.Text.Encoding.ASCII.GetString(ascii[..asciiLen]);
        check.Expect(k1.Equals(k2) && k1.Equals(k3) && k1.GetHashCode() == k2.GetHashCode() && rt == "amb_rain_01",
            $"ResRefKey folds ASCII case and NUL-terminates (got '{rt}')");
        check.Expect(ResRefKey.From(""u8).IsEmpty && ResRefKey.From("\0abc"u8).IsEmpty,
            "empty and leading-NUL resrefs are empty keys");

        // 2. BMU V1.0 header detection vs plain RIFF.
        check.Expect(IsBmuHeader("BMU V1.0\xff\xfb"u8), "detects BMU V1.0 header");
        check.Expect(!IsBmuHeader("RIFF\x26\x00\x00\x00WAVE"u8) && !IsBmuHeader("BMU "u8),
            "rejects plain RIFF and truncated headers");

        // 3. 46-byte RIFF/WAVE header layout matching CResWave::GetWaveInfo chunk walk.
        byte[] wav = new byte[WavHeaderBytes + 400];
        WriteRiffWaveHeader(wav, 400u, channels: 2, sampleRate: 44100u);
        uint riffTag = BinaryPrimitives.ReadUInt32LittleEndian(wav.AsSpan(0));
        uint riffSz = BinaryPrimitives.ReadUInt32LittleEndian(wav.AsSpan(4));
        uint waveTag = BinaryPrimitives.ReadUInt32LittleEndian(wav.AsSpan(8));
        uint fmtTag = BinaryPrimitives.ReadUInt32LittleEndian(wav.AsSpan(12));
        uint fmtSz = BinaryPrimitives.ReadUInt32LittleEndian(wav.AsSpan(16));
        ushort ch = BinaryPrimitives.ReadUInt16LittleEndian(wav.AsSpan(22));
        uint sr = BinaryPrimitives.ReadUInt32LittleEndian(wav.AsSpan(24));
        uint br = BinaryPrimitives.ReadUInt32LittleEndian(wav.AsSpan(28));
        ushort ba = BinaryPrimitives.ReadUInt16LittleEndian(wav.AsSpan(32));
        ushort bps = BinaryPrimitives.ReadUInt16LittleEndian(wav.AsSpan(34));
        uint dataTag = BinaryPrimitives.ReadUInt32LittleEndian(wav.AsSpan(38));
        uint dataSz = BinaryPrimitives.ReadUInt32LittleEndian(wav.AsSpan(42));
        check.Expect(riffTag == RiffMagic && riffSz == 438u && waveTag == WaveMagic
                  && fmtTag == FmtMagic && fmtSz == 18u && ch == 2 && sr == 44100u
                  && br == 176400u && ba == 4 && bps == 16 && dataTag == DataMagic && dataSz == 400u,
            "46-byte RIFF/WAVE header matches engine chunk parser and byte-rate fields");

        // 4. Sample clipping bounds.
        check.Expect(ClipToShort(0f) == 0 && ClipToShort(40000f) == short.MaxValue
                  && ClipToShort(-40000f) == short.MinValue && ClipToShort(float.NaN) == 0,
            "ClipToShort clamps out-of-range and NaN samples safely");

        // 5. LRU cache store, hit, touch, and module-edge clear.
        long decBefore = _st.Decoded, bytesBefore = _st.DecodedBytes, plainBefore = _st.PlainSeen;
        int gen;
        lock (_st.Gate) { ClearLocked(); gen = _st.Gen; }
        ResRefKey wa = ResRefKey.From("test_wave_a"u8);
        ResRefKey wb = ResRefKey.From("test_wave_b"u8);
        StoreDecoded(wa, wav, gen, fromSync: false);
        MarkPlain(wb, gen);
        bool hitA = TryGetCached(wa, out byte[]? gotA);
        bool hitB = TryGetCached(wb, out _);
        check.Expect(hitA && ReferenceEquals(gotA, wav) && !hitB,
            "cache returns stored decoded WAV and ignores Plain entries");
        ModuleEdge();
        check.Expect(!TryGetCached(wa, out _) && _st.CachedBytes == 0,
            "ModuleEdge clears cached waves and resets byte total");
        _st.Decoded = decBefore;
        _st.DecodedBytes = bytesBefore;
        _st.PlainSeen = plainBefore;

        log.Info(check.Ok ? "WaveAsync.SelfCheck: passed" : "WaveAsync.SelfCheck: FAILED");
        return check.Ok;
    }
}
