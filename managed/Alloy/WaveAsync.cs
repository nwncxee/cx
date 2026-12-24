using System;
using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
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
/// Bounded 128 MiB decoded PCM LRU cache, job queues, generation tracking, RIFF/WAVE header construction,
/// and batched float-&gt;PCM conversion are owned by Rust (<c>cx_host::services::alloy::wave_async</c> +
/// <c>cx_core::alloy::async_jobs::wave_cache</c>), keeping decoded PCM off the managed LOH and making hot
/// hook lookups O(1) and zero-allocation.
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

    // FourCC / header tags in little-endian u32 form (for SelfCheck verification).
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

        internal ResRefKey(ulong lo, ulong hi) { Lo = lo; Hi = hi; }

        public bool IsEmpty => Lo == 0 && Hi == 0;

        public static ResRefKey From(ReadOnlySpan<byte> raw)
        {
            RustWaveResRefKey k = RustHost.P19AsyncWavePackResRef(raw);
            return new ResRefKey(k.Lo, k.Hi);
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

        public int WriteAscii(Span<byte> dst) => RustHost.P19AsyncWaveWriteAscii(Lo, Hi, dst);

        public bool Equals(ResRefKey other) => Lo == other.Lo && Hi == other.Hi;
        public override bool Equals(object? obj) => obj is ResRefKey other && Equals(other);
        public override int GetHashCode() => HashCode.Combine(Lo, Hi);
    }

    internal enum PrepState : byte { Ready = 0, Plain = 1, InFlight = 2 }

    private sealed class WaveState
    {
        public readonly object WorkerGate = new();
        public readonly AutoResetEvent Wake = new(false);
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
        RustHost.P19AsyncWaveSetArmed(true);
        log.Info($"WaveAsync: armed -- async BMU V1.0 MP3 decoding with {MaxCacheBytes >> 20} MiB Rust PCM LRU cache"
                 + (_st.NextPlay == null ? " (play deferral unavailable)" : "")
                 + (_st.NextSetResRef == null ? " (SetResRef prefetch unavailable)" : ""));
    }

    /// <summary>Drop cached PCM waves on a module transition so overrides/haks of the next module take effect.</summary>
    internal static void ModuleEdge() => _ = RustHost.P19AsyncWaveModuleEdge(NwSyncReader.ContentEdge);

    /// <summary>Period-line telemetry clause, empty when no waves have been touched.</summary>
    internal static string Note()
    {
        RustWaveTelemetrySnapshot s = RustHost.P19AsyncWaveSnapshot();
        if (s.Prefetched == 0 && s.Decoded == 0 && s.CacheHits == 0 && s.SyncCaptured == 0 && s.DeferredPlays == 0)
            return "";
        ulong mib = s.CachedBytes >> 20;
        return $"waves: {s.Decoded} decoded ({s.DecodedBytes >> 20} MiB), {s.CacheHits} cache hits, "
             + $"{s.DeferredPlays} deferred plays, {s.Prefetched} queued, {s.PlainSeen} plain"
             + (s.SyncCaptured > 0 ? $", {s.SyncCaptured} sync-captured" : "")
             + $", cache {mib}/{MaxCacheBytes >> 20} MiB"
             + (s.Evicted > 0 ? $" ({s.Evicted} evicted)" : "");
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static void SyncEdge() => _ = RustHost.P19AsyncWaveSyncEdge(NwSyncReader.ContentEdge);

    private static void EnsureWorker()
    {
        if (Volatile.Read(ref _st.WorkerStarted)) return;
        lock (_st.WorkerGate)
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

        RustHost.P19AsyncWaveRecordDeferredPlay();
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
                    int pcmLen = RustHost.P19AsyncWaveLookupLen(key.Lo, key.Hi);
                    if (pcmLen >= WavHeaderBytes && pcmLen <= MaxSingleWaveBytes)
                    {
                        int prevSize = r.Size;
                        r.Size = pcmLen;
                        if (EngineFn.ResManMalloc(resman, resPtr) != 0 && r.Data != IntPtr.Zero)
                        {
                            if (RustHost.P19AsyncWaveCopyCached(key.Lo, key.Hi, (byte*)r.Data, pcmLen) == pcmLen)
                            {
                                int ok = r.OnResourceServiced();
                                if (ok != 0)
                                {
                                    r.Status = (r.Status & ~ResStatusServicing) | ResStatusServiced;
                                    r.Demands = (ushort)(r.Demands + 1);
                                    RustHost.P19AsyncWaveRecordCacheHit();
                                    return (long)r.Data;
                                }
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
    /// copy the resulting RIFF/WAVE PCM directly into Rust's off-LOH LRU cache without a managed array copy.</summary>
    private static void CaptureAfterSyncDemand(ResRefKey key, IntPtr resPtr, byte* data)
    {
        if (data == null) return;
        int gen = RustHost.P19AsyncWaveCurrentGen();
        var wave = new CResWave(resPtr);
        if (wave.Compressed == 0)
        {
            RustHost.P19AsyncWaveMarkPlain(key.Lo, key.Hi, gen);
            return;
        }
        ulong total = RustHost.P19AsyncWaveValidateSyncCapturePtr(data, 12);
        if (total < WavHeaderBytes || total > MaxSingleWaveBytes)
            return;
        _ = RustHost.P19AsyncWaveStoreDecodedPtr(key.Lo, key.Hi, data, (int)total, gen, fromSync: true);
    }

    // ---- queue + cache ----

    private static PrepState PrepareMain(ResRefKey key, ReadOnlySpan<byte> rawRef, bool urgent)
    {
        RustWaveProbeOut probe = RustHost.P19AsyncWaveProbe(key.Lo, key.Hi, urgent);
        if (probe.NeedLocate == 0)
            return (PrepState)probe.PrepState;

        if (!TryLocateMain(rawRef, out TexLocation found))
        {
            if (probe.UpgradedUrgent == 0)
                RustHost.P19AsyncWaveMarkPlain(key.Lo, key.Hi, probe.Gen);
            return probe.UpgradedUrgent != 0 ? PrepState.InFlight : PrepState.Plain;
        }

        string pathStr = found.Path ?? "";
        int maxUtf8 = Encoding.UTF8.GetMaxByteCount(pathStr.Length);
        bool enqueued;
        if (maxUtf8 <= 512)
        {
            Span<byte> pbuf = stackalloc byte[maxUtf8];
            int n = Encoding.UTF8.GetBytes(pathStr, pbuf);
            enqueued = RustHost.P19AsyncWaveEnqueue(
                key.Lo, key.Hi, probe.Gen, urgent,
                found.Kind, found.TableId, found.Offset, found.StoredSize, found.PlainSize,
                found.Compressed, found.ResType, pbuf[..n]);
        }
        else
        {
            byte[] heap = Encoding.UTF8.GetBytes(pathStr);
            enqueued = RustHost.P19AsyncWaveEnqueue(
                key.Lo, key.Hi, probe.Gen, urgent,
                found.Kind, found.TableId, found.Offset, found.StoredSize, found.PlainSize,
                found.Compressed, found.ResType, heap);
        }

        if (enqueued)
        {
            EnsureWorker();
            _st.Wake.Set();
        }
        return (PrepState)RustHost.P19AsyncWaveProbe(key.Lo, key.Hi, reqUrgent: false).PrepState;
    }

    private static bool TryLocateMain(ReadOnlySpan<byte> rawRef, out TexLocation loc)
    {
        loc = default;
        ResRef rr = default;
        Span<byte> dst = MemoryMarshal.AsBytes(MemoryMarshal.CreateSpan(ref rr, 1));
        dst.Clear();
        ResRefKey k = ResRefKey.From(rawRef);
        _ = k.WriteAscii(dst);
        if (!ResLocate.Find(&rr, WavResType, out IntPtr table, out IntPtr entry))
            return false;
        uint* resId = stackalloc uint[ResLocate.ResIdWords];
        // OnSoundSourceSetResRef runs after NextSetResRef and OnSoundSourceInternalPlay runs with an existing
        // CRes header on the key entry (e.Res != 0); ResLocate.Locate only reads container metadata into loc.
        return ResLocate.Locate(table, entry, resId, out loc, out _, out _, allowResident: true);
    }

    // ---- worker thread ----

    private static void WorkerLoop()
    {
        Affinity.ClearThis();   // created by the (possibly pinned) main thread, which spins on this worker's lock
        var handles = new Handles();
        byte* libBuf = (byte*)NativeMemory.AlignedAlloc(LibBufBytes, 16);
        byte* iterBuf = (byte*)NativeMemory.AlignedAlloc(IterBufBytes, 16);
        byte* frameBuf = (byte*)NativeMemory.AlignedAlloc(FrameBufBytes, 16);
        byte* decBuf = (byte*)NativeMemory.AlignedAlloc(DecBufBytes, 64);
        float[] sampleBuf = GC.AllocateArray<float>(2 * MaxSamplesPerFrame, pinned: true);
        byte[] pathBuf = new byte[512];
        try
        {
            while (true)
            {
                byte st = RustHost.P19AsyncWaveDequeue(pathBuf, out RustWaveJobMetaOut job);
                if (st == RustHost.P19WaveDequeuePathTooSmall)
                {
                    int need = checked((int)job.PathLen);
                    pathBuf = new byte[Math.Max(need, pathBuf.Length * 2)];
                    continue;
                }
                if (st == 0)
                {
                    _st.Wake.WaitOne();
                    continue;
                }
                string path = job.PathLen == 0 ? "" : Encoding.UTF8.GetString(pathBuf, 0, (int)job.PathLen);
                var loc = new TexLocation(
                    job.LocKind, job.LocTableId, path, job.LocOffset,
                    job.LocStoredSize, job.LocPlainSize, job.LocCompressed != 0, job.LocResType);
                var key = new ResRefKey(job.KeyLo, job.KeyHi);
                ProcessJob(key, loc, job.Gen, job.Urgent != 0, handles, libBuf, iterBuf, frameBuf, decBuf, sampleBuf);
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

    private static void ProcessJob(ResRefKey key, in TexLocation loc, int gen, bool urgent, Handles handles,
                                   byte* libBuf, byte* iterBuf, byte* frameBuf, byte* decBuf, float[] sampleBuf)
    {
        try
        {
            if (loc.Kind == KindNwSync)
            {
                if (!NwSyncReader.Armed) { RustHost.P19AsyncWaveMarkPlain(key.Lo, key.Hi, gen); return; }
                Span<byte> rr = stackalloc byte[ResRefMax];
                int len = key.WriteAscii(rr);
                if (!NwSyncReader.TryRead(rr[..len], WavResType, out byte* data, out int size, background: !urgent))
                {
                    RustHost.P19AsyncWaveMarkPlain(key.Lo, key.Hi, gen);
                    return;
                }
                try
                {
                    if (size < 8 || !RustHost.P19AsyncWaveIsBmuPtr(data, 8))
                    {
                        RustHost.P19AsyncWaveMarkPlain(key.Lo, key.Hi, gen);
                        return;
                    }
                    if (!DecodeAndStorePtr(key, gen, data, size, libBuf, iterBuf, frameBuf, decBuf, sampleBuf))
                        RustHost.P19AsyncWaveMarkPlain(key.Lo, key.Hi, gen);
                }
                finally { NativeMemory.Free(data); }
                return;
            }

            if (!handles.Read(loc, out ReadOnlySpan<byte> raw, out _) || !IsBmuHeader(raw))
            {
                RustHost.P19AsyncWaveMarkPlain(key.Lo, key.Hi, gen);
                return;
            }
            fixed (byte* rawPtr = raw)
            {
                if (!DecodeAndStorePtr(key, gen, rawPtr, raw.Length, libBuf, iterBuf, frameBuf, decBuf, sampleBuf))
                    RustHost.P19AsyncWaveMarkPlain(key.Lo, key.Hi, gen);
            }
        }
        catch (Exception e)
        {
            _st.Log?.Info($"WaveAsync: worker decode faulted -- {e.Message}");
            RustHost.P19AsyncWaveMarkPlain(key.Lo, key.Hi, gen);
        }
    }

    /// <summary>True when <paramref name="raw"/> begins with the 8-byte <c>BMU V1.0</c> MP3 wrapper header.</summary>
    internal static bool IsBmuHeader(ReadOnlySpan<byte> raw) => RustHost.P19AsyncWaveIsBmu(raw);

    /// <summary>Write a 46-byte standard PCM RIFF/WAVE header matching <c>CResWave::GetWaveInfo</c> and
    /// <c>OpenAL_SDL_LoadWAV_RW</c> into <paramref name="dst"/>.</summary>
    internal static void WriteRiffWaveHeader(Span<byte> dst, uint pcmBytes, ushort channels, uint sampleRate)
        => _ = RustHost.P19AsyncWaveWriteRiff(dst, pcmBytes, channels, sampleRate);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static short ClipToShort(float v) => RustHost.P19AsyncWaveClipI16(v);

    private static bool DecodeAndStorePtr(ResRefKey key, int gen, byte* rawPtr, int rawSize,
                                          byte* libBuf, byte* iterBuf, byte* frameBuf, byte* decBuf, float[] sampleBuf)
    {
        if (rawPtr == null || rawSize <= 8) return false;
        NativeMemory.Clear(libBuf, LibBufBytes);
        NativeMemory.Clear(iterBuf, IterBufBytes);
        NativeMemory.Clear(frameBuf, FrameBufBytes);
        NativeMemory.Clear(decBuf, DecBufBytes);

        _st.Mp3LibCtor((IntPtr)libBuf);
        byte* mp3Start = rawPtr + 8;
        fixed (float* samplePtr = sampleBuf)
        {
            _st.Mp3IterCtor((IntPtr)iterBuf, (IntPtr)libBuf, mp3Start, (uint)(rawSize - 8));
            _st.Mp3DecCtor((IntPtr)decBuf, (IntPtr)libBuf);
            _st.Mp3FrameCtor((IntPtr)frameBuf);

            int cap = RustHost.P19AsyncWaveEstimateDecodeCap(rawSize);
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

                uint frameBytesU = RustHost.P19AsyncWaveFramePcmBytes(count, mono);
                if (frameBytesU == 0) continue;
                ulong nextPos = RustHost.P19AsyncWaveNextDecodePos((ulong)pos, frameBytesU);
                if (nextPos == 0) return false;
                int frameBytes = (int)frameBytesU;
                if ((int)nextPos > buf.Length)
                {
                    long nextCap = Math.Min((long)MaxSingleWaveBytes, Math.Max((long)buf.Length * 2L, (long)nextPos));
                    Array.Resize(ref buf, (int)nextCap);
                }

                int written = RustHost.P19AsyncWaveConvertPcmFrame(left, right, (int)count, mono, buf.AsSpan(pos, frameBytes));
                if (written != frameBytes) return false;
                pos = (int)nextPos;
            }

            int pcmBytes = pos - WavHeaderBytes;
            if (pcmBytes <= 0 || sampleRate == 0) return false;
            ushort channels = allMono ? (ushort)1 : (ushort)2;
            if (!RustHost.P19AsyncWaveWriteRiff(buf.AsSpan(0, WavHeaderBytes), (uint)pcmBytes, channels, sampleRate))
                return false;
            return RustHost.P19AsyncWaveStoreDecoded(key.Lo, key.Hi, buf.AsSpan(0, pos), gen, fromSync: false);
        }
    }

    // ---- self-check ----

    /// <summary>Off-device self-check covering <see cref="ResRefKey"/> case folding, BMU header detection,
    /// RIFF/WAVE header layout, clipping bounds, and Rust LRU eviction accounting.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "WaveAsync.SelfCheck");

        // 1. Zero-alloc ResRefKey case folding, truncation at NUL, and round-trip ASCII encoding.
        ResRefKey k1 = ResRefKey.From("Amb_Rain_01\0garbage"u8);
        ResRefKey k2 = ResRefKey.From("AMB_RAIN_01"u8);
        ResRefKey k3 = ResRefKey.From("amb_rain_01".AsSpan());
        Span<byte> ascii = stackalloc byte[ResRefMax];
        int asciiLen = k1.WriteAscii(ascii);
        string rt = Encoding.ASCII.GetString(ascii[..asciiLen]);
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

        // 5. Rust LRU cache store, hit, copy, eviction, and module-edge clear.
        RustWaveTelemetrySnapshot before = RustHost.P19AsyncWaveSnapshot();
        int gen = RustHost.P19AsyncWaveClearCache();
        ResRefKey wa = ResRefKey.From("test_wave_a"u8);
        ResRefKey wb = ResRefKey.From("test_wave_b"u8);
        check.Expect(RustHost.P19AsyncWaveStoreDecoded(wa.Lo, wa.Hi, wav, gen, fromSync: false),
            "Rust LRU accepts valid 46+400 byte RIFF wave");
        RustHost.P19AsyncWaveMarkPlain(wb.Lo, wb.Hi, gen);
        int lenA = RustHost.P19AsyncWaveLookupLen(wa.Lo, wa.Hi);
        int lenB = RustHost.P19AsyncWaveLookupLen(wb.Lo, wb.Hi);
        byte[] gotA = new byte[wav.Length];
        int copiedA = RustHost.P19AsyncWaveCopyCached(wa.Lo, wa.Hi, gotA);
        check.Expect(lenA == wav.Length && copiedA == wav.Length && gotA.AsSpan().SequenceEqual(wav) && lenB == 0,
            "cache returns stored decoded WAV and ignores Plain entries");
        ModuleEdge();
        check.Expect(RustHost.P19AsyncWaveLookupLen(wa.Lo, wa.Hi) == 0 && RustHost.P19AsyncWaveSnapshot().CachedBytes == 0,
            "ModuleEdge clears cached waves and resets byte total");
        RustHost.P19AsyncWaveRestoreTelemetry(before.Decoded, before.DecodedBytes, before.PlainSeen, before.Evicted);

        log.Info(check.Ok ? "WaveAsync.SelfCheck: passed" : "WaveAsync.SelfCheck: FAILED");
        return check.Ok;
    }
}
