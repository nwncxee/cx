using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Packed 16-byte lowercase ResRef key matching `cx_core::alloy::async_jobs::WaveResRefKey`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustWaveResRefKey
{
    public ulong Lo;
    public ulong Hi;
    public byte Len;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

/// <summary>Validated RIFF/WAVE header parameters matching `cx_core::alloy::async_jobs::WaveRiffParamsOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustWaveRiffParamsOut
{
    public byte Valid;
    private byte _p0;
    public ushort Channels;
    public uint PcmBytes;
    public uint RiffSize;
    public uint SampleRate;
    public uint ByteRate;
    public ushort BlockAlign;
    private ushort _p1;
    public ulong TotalBytes;
}

/// <summary>Hot-hook probe outcome matching `cx_core::alloy::async_jobs::WaveProbeOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustWaveProbeOut
{
    public byte PrepState;
    public byte NeedLocate;
    public byte UpgradedUrgent;
    private byte _p0;
    public int Gen;
}

/// <summary>Dequeued wave decode job metadata matching `cx_core::alloy::async_jobs::WaveJobMetaOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustWaveJobMetaOut
{
    public byte Found;
    public byte LocKind;
    public byte LocCompressed;
    public byte Urgent;
    public ushort LocResType;
    private ushort _p0;
    public ulong KeyLo;
    public ulong KeyHi;
    public long LocOffset;
    public uint LocTableId;
    public int Gen;
    public int LocStoredSize;
    public int LocPlainSize;
    public uint PathLen;
    private uint _p1;
}

/// <summary>WaveAsync service telemetry snapshot matching `cx_core::alloy::async_jobs::WaveTelemetrySnapshot`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustWaveTelemetrySnapshot
{
    public byte Armed;
    private byte _p0, _p1, _p2;
    public int Gen;
    public long Edge;
    public ulong CachedBytes;
    public ulong EntryCount;
    public ulong QueuedUrgent;
    public ulong QueuedPrefetch;
    public ulong Prefetched;
    public ulong Decoded;
    public ulong PlainSeen;
    public ulong CacheHits;
    public ulong SyncCaptured;
    public ulong DeferredPlays;
    public ulong Evicted;
    public ulong DecodedBytes;
}

/// <summary>SlotJobTable queue & generation counters matching `cx_core::alloy::async_jobs::SlotQueueCounters`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSlotQueueCounters
{
    public ulong Gen;
    public uint MaxPending;
    public uint Queued;
    public uint Running;
    public uint Completed;
    public uint StaleRunning;
    private uint _p0;
}

/// <summary>MeshChart.Ledger header metadata matching `cx_core::alloy::async_jobs::ChartLedgerHeaderOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustChartLedgerHeaderOut
{
    public byte Status;
    public byte HasLods;
    private ushort _p0;
    public int Version;
    public ulong Content;
    public ulong ExpectedBytes;
    public int HdrBytes;
    public int InVerts;
    public int InIndices;
    public int OutVerts;
    public int Out0N;
    public int Out1N;
    public int Out2N;
    public ushort W;
    public ushort H;
}

/// <summary>Validated GL movie sub-texture row shape matching `cx_core::alloy::async_jobs::MovieRowsOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustMovieRowsOut
{
    public byte Ok;
    private byte _p0, _p1, _p2;
    public uint Format;
    public uint Type;
    public int Bpp;
    public int Width;
    public int Height;
    public int Align;
    public int Pitch;
    public long Bytes;
    public long RgbaBytes;
}

/// <summary>Validated I420 Y/U/V plane layout matching `cx_core::alloy::async_jobs::MovieI420LayoutOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustMovieI420LayoutOut
{
    public byte Ok;
    private byte _p0, _p1, _p2;
    public uint ChromaW;
    public uint ChromaH;
    private uint _p3;
    public ulong YBytes;
    public ulong UBytes;
    public ulong VBytes;
    public ulong TotalBytes;
}

/// <summary>FrameDiff pass gate outcome matching `cx_core::alloy::async_jobs::FrameDiffGateOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustFrameDiffGateOut
{
    public byte ShouldDump;
    public byte Done;
    private byte _p0, _p1, _p2, _p3, _p4, _p5;
    public long PassCount;
}

/// <summary>Shadow LOD thresholds matching `cx_core::alloy::async_jobs::MeshLodShadowThreshOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustMeshLodShadowThreshOut
{
    public float R1;
    public float R2;
}

/// <summary>Effective GPU cull LOD thresholds matching `cx_core::alloy::async_jobs::MeshLodCullThreshOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustMeshLodCullThreshOut
{
    public float LodPx1;
    public float LodPx2;
    public float CharLodPx1;
    public float CharLodPx2;
    public int PlayerFull;
}

/// <summary>CPU keyhole terms verdict matching `cx_core::alloy::async_jobs::FrameDiffKeyholeTermsOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustFrameDiffKeyholeTermsOut
{
    public float Off;
    public float FloorTerm;
    public byte OffOk;
    public byte FloorOk;
    public byte ApertureOk;
    private byte _p0;
}

/// <summary>CPU keyhole probe evaluation matching `cx_core::alloy::async_jobs::FrameDiffKeyholeProbeOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustFrameDiffKeyholeProbeOut
{
    public float Off;
    public float Rad;
    public float WorldZ;
    public float FloorTerm;
    public float Lvl;
    public byte Punch;
    public byte Verdict;
    private ushort _p0;
}

/// <summary>Centre-ray AABB intersection matching `cx_core::alloy::async_jobs::FrameDiffRayHitOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustFrameDiffRayHitOut
{
    public byte Hit;
    private byte _p0, _p1, _p2;
    public float T;
}

/// <summary>FrameDiff comparison metrics matching `cx_core::alloy::async_jobs::FrameDiffMetricsOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustFrameDiffMetricsOut
{
    public ulong ValidCount;
    public ulong NanCount;
    public float MaxAbs;
    public float MeanAbs;
    public float Rmse;
    private uint _p0;
}

public static unsafe partial class RustHost
{
    // Shared status constants matching cx_core::alloy::async_jobs::types
    internal const byte P19WaveDequeuePathTooSmall = 2;
    internal const byte P19SlotFinishLive = 1;
    internal const byte P19AreaKeyOk = 0;
    internal const byte P19AreaKeyLoadFailed = 1;
    internal const byte P19AreaKeyNoArea = 2;
    internal const byte P19AreaKeyNoTileset = 3;
    internal const byte P19AreaKeyTileBlockOff = 4;
    internal const byte P19AreaKeyNoTileKey = 5;
    internal const byte P19AreaKeyTileCountMismatch = 6;
    internal const byte P19AreaKeyObjBlockOff = 7;
    internal const byte P19AreaKeyNoObjKey = 8;
    internal const byte P19AreaKeyObjCountMismatch = 9;
    internal const byte P19AreaKeyAttenUnlatched = 10;

    internal const byte P19ModelVerifyPass = 0;
    internal const byte P19ModelVerifyFailFound = 1;
    internal const byte P19ModelVerifyFailScale = 2;
    internal const byte P19ModelVerifyFailMemo = 3;

    internal const byte P19ChartDeserOk = 0;
    internal const byte P19ChartDeserVersion = 1;
    internal const byte P19ChartDeserKey = 2;
    internal const byte P19ChartDeserTruncation = 3;

    internal const byte P19KhVerdictPunch = 0;
    internal const byte P19KhVerdictNotEnabled = 1;
    internal const byte P19KhVerdictOffGeZero = 2;
    internal const byte P19KhVerdictFloorClamp = 3;
    internal const byte P19KhVerdictLevelLow = 4;

    // =======================================================================
    // 1. WaveAsync (`cxrs_p19_async_wave_*`)
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p19_async_wave_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_async_wave_set_armed(byte armed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_wave_is_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_wave_pack_resref(byte* rawPtr, nuint rawLen, RustWaveResRefKey* outKey);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_async_wave_write_ascii(ulong lo, ulong hi, byte* dstPtr, nuint dstLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_wave_is_bmu(byte* rawPtr, nuint rawLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_wave_validate_riff(uint pcmBytes, ushort channels, uint sampleRate, RustWaveRiffParamsOut* outParams);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_wave_write_riff(byte* dstPtr, nuint dstLen, uint pcmBytes, ushort channels, uint sampleRate);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern ulong cxrs_p19_async_wave_validate_sync_capture(byte* hdrPtr, nuint hdrLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_async_wave_estimate_decode_cap(nuint rawSize);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p19_async_wave_frame_pcm_bytes(uint sampleCount, byte mono);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern ulong cxrs_p19_async_wave_next_decode_pos(ulong pos, uint frameBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern short cxrs_p19_async_wave_clip_i16(float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_async_wave_convert_pcm_frame(
        float* leftPtr, nuint leftLen, float* rightPtr, nuint rightLen,
        nuint count, byte mono, byte* dstPtr, nuint dstLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_async_wave_sync_edge(long edge);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_async_wave_module_edge(long edge);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_async_wave_clear_cache();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_async_wave_current_gen();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_wave_probe(ulong keyLo, ulong keyHi, byte reqUrgent, RustWaveProbeOut* outProbe);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_wave_enqueue(
        ulong keyLo, ulong keyHi, int gen, byte urgent,
        byte locKind, uint locTableId, long locOffset, int locStoredSize, int locPlainSize,
        byte locCompressed, ushort locResType, byte* pathPtr, nuint pathLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_wave_dequeue(byte* pathDst, nuint pathCap, RustWaveJobMetaOut* outJob);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_async_wave_mark_plain(ulong keyLo, ulong keyHi, int gen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p19_async_wave_store_decoded(
        ulong keyLo, ulong keyHi, byte* pcmPtr, nuint pcmLen, int gen, byte fromSync);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_async_wave_lookup_len(ulong keyLo, ulong keyHi);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_async_wave_copy_cached(ulong keyLo, ulong keyHi, byte* dstPtr, nuint dstLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_async_wave_record_cache_hit();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_async_wave_record_deferred_play();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_wave_snapshot(RustWaveTelemetrySnapshot* outSnap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_async_wave_restore_telemetry(ulong decoded, ulong decodedBytes, ulong plainSeen, ulong evicted);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_async_wave_set_max_cache_for_test(ulong maxBytes);

    internal static void P19AsyncWaveSetArmed(bool armed) => cxrs_p19_async_wave_set_armed(armed ? (byte)1 : (byte)0);
    internal static bool P19AsyncWaveIsArmed() => cxrs_p19_async_wave_is_armed() != 0;

    internal static RustWaveResRefKey P19AsyncWavePackResRef(ReadOnlySpan<byte> raw)
    {
        RustWaveResRefKey k = default;
        fixed (byte* p = raw)
            _ = cxrs_p19_async_wave_pack_resref(p, (nuint)raw.Length, &k);
        return k;
    }

    internal static int P19AsyncWaveWriteAscii(ulong lo, ulong hi, Span<byte> dst)
    {
        fixed (byte* p = dst)
            return (int)cxrs_p19_async_wave_write_ascii(lo, hi, p, (nuint)dst.Length);
    }

    internal static bool P19AsyncWaveIsBmu(ReadOnlySpan<byte> raw)
    {
        fixed (byte* p = raw)
            return cxrs_p19_async_wave_is_bmu(p, (nuint)raw.Length) != 0;
    }

    internal static bool P19AsyncWaveIsBmuPtr(byte* rawPtr, int rawLen)
        => rawPtr != null && rawLen > 0 && cxrs_p19_async_wave_is_bmu(rawPtr, (nuint)rawLen) != 0;

    internal static bool P19AsyncWaveWriteRiff(Span<byte> dst, uint pcmBytes, ushort channels, uint sampleRate)
    {
        fixed (byte* p = dst)
            return cxrs_p19_async_wave_write_riff(p, (nuint)dst.Length, pcmBytes, channels, sampleRate) != 0;
    }

    internal static ulong P19AsyncWaveValidateSyncCapture(ReadOnlySpan<byte> hdr)
    {
        fixed (byte* p = hdr)
            return cxrs_p19_async_wave_validate_sync_capture(p, (nuint)hdr.Length);
    }

    internal static ulong P19AsyncWaveValidateSyncCapturePtr(byte* hdrPtr, int hdrLen)
        => hdrPtr == null || hdrLen <= 0 ? 0UL : cxrs_p19_async_wave_validate_sync_capture(hdrPtr, (nuint)hdrLen);

    internal static int P19AsyncWaveEstimateDecodeCap(int rawSize)
        => rawSize <= 0 ? 64 * 1024 : (int)cxrs_p19_async_wave_estimate_decode_cap((nuint)rawSize);

    internal static uint P19AsyncWaveFramePcmBytes(uint sampleCount, bool mono)
        => cxrs_p19_async_wave_frame_pcm_bytes(sampleCount, mono ? (byte)1 : (byte)0);

    internal static ulong P19AsyncWaveNextDecodePos(ulong pos, uint frameBytes)
        => cxrs_p19_async_wave_next_decode_pos(pos, frameBytes);

    internal static short P19AsyncWaveClipI16(float v) => cxrs_p19_async_wave_clip_i16(v);

    internal static int P19AsyncWaveConvertPcmFrame(
        ReadOnlySpan<float> left, ReadOnlySpan<float> right, int count, bool mono, Span<byte> dst)
    {
        if (count <= 0) return 0;
        fixed (float* lp = left, rp = right)
        fixed (byte* dp = dst)
            return (int)cxrs_p19_async_wave_convert_pcm_frame(
                lp, (nuint)left.Length, rp, (nuint)right.Length,
                (nuint)count, mono ? (byte)1 : (byte)0, dp, (nuint)dst.Length);
    }

    internal static int P19AsyncWaveSyncEdge(long edge) => cxrs_p19_async_wave_sync_edge(edge);
    internal static int P19AsyncWaveModuleEdge(long edge) => cxrs_p19_async_wave_module_edge(edge);
    internal static int P19AsyncWaveClearCache() => cxrs_p19_async_wave_clear_cache();
    internal static int P19AsyncWaveCurrentGen() => cxrs_p19_async_wave_current_gen();

    internal static RustWaveProbeOut P19AsyncWaveProbe(ulong keyLo, ulong keyHi, bool reqUrgent)
    {
        RustWaveProbeOut o = default;
        _ = cxrs_p19_async_wave_probe(keyLo, keyHi, reqUrgent ? (byte)1 : (byte)0, &o);
        return o;
    }

    internal static bool P19AsyncWaveEnqueue(
        ulong keyLo, ulong keyHi, int gen, bool urgent,
        byte locKind, uint locTableId, long locOffset, int locStoredSize, int locPlainSize,
        bool locCompressed, ushort locResType, ReadOnlySpan<byte> pathUtf8)
    {
        fixed (byte* p = pathUtf8)
            return cxrs_p19_async_wave_enqueue(
                keyLo, keyHi, gen, urgent ? (byte)1 : (byte)0,
                locKind, locTableId, locOffset, locStoredSize, locPlainSize,
                locCompressed ? (byte)1 : (byte)0, locResType, p, (nuint)pathUtf8.Length) != 0;
    }

    internal static byte P19AsyncWaveDequeue(Span<byte> pathDst, out RustWaveJobMetaOut job)
    {
        RustWaveJobMetaOut j = default;
        byte status;
        fixed (byte* p = pathDst)
            status = cxrs_p19_async_wave_dequeue(p, (nuint)pathDst.Length, &j);
        job = j;
        return status;
    }

    internal static void P19AsyncWaveMarkPlain(ulong keyLo, ulong keyHi, int gen)
        => cxrs_p19_async_wave_mark_plain(keyLo, keyHi, gen);

    internal static bool P19AsyncWaveStoreDecoded(ulong keyLo, ulong keyHi, ReadOnlySpan<byte> pcm, int gen, bool fromSync)
    {
        fixed (byte* p = pcm)
            return cxrs_p19_async_wave_store_decoded(keyLo, keyHi, p, (nuint)pcm.Length, gen, fromSync ? (byte)1 : (byte)0) != 0;
    }

    internal static bool P19AsyncWaveStoreDecodedPtr(ulong keyLo, ulong keyHi, byte* pcmPtr, int pcmLen, int gen, bool fromSync)
        => pcmPtr != null && pcmLen > 0
        && cxrs_p19_async_wave_store_decoded(keyLo, keyHi, pcmPtr, (nuint)pcmLen, gen, fromSync ? (byte)1 : (byte)0) != 0;

    internal static int P19AsyncWaveLookupLen(ulong keyLo, ulong keyHi)
        => (int)cxrs_p19_async_wave_lookup_len(keyLo, keyHi);

    internal static int P19AsyncWaveCopyCached(ulong keyLo, ulong keyHi, byte* dstPtr, int dstLen)
        => dstPtr == null || dstLen <= 0 ? 0 : (int)cxrs_p19_async_wave_copy_cached(keyLo, keyHi, dstPtr, (nuint)dstLen);

    internal static int P19AsyncWaveCopyCached(ulong keyLo, ulong keyHi, Span<byte> dst)
    {
        fixed (byte* p = dst)
            return (int)cxrs_p19_async_wave_copy_cached(keyLo, keyHi, p, (nuint)dst.Length);
    }

    internal static void P19AsyncWaveRecordCacheHit() => cxrs_p19_async_wave_record_cache_hit();
    internal static void P19AsyncWaveRecordDeferredPlay() => cxrs_p19_async_wave_record_deferred_play();

    internal static RustWaveTelemetrySnapshot P19AsyncWaveSnapshot()
    {
        RustWaveTelemetrySnapshot s = default;
        _ = cxrs_p19_async_wave_snapshot(&s);
        return s;
    }

    internal static void P19AsyncWaveRestoreTelemetry(ulong decoded, ulong decodedBytes, ulong plainSeen, ulong evicted)
        => cxrs_p19_async_wave_restore_telemetry(decoded, decodedBytes, plainSeen, evicted);

    internal static void P19AsyncWaveSetMaxCacheForTest(ulong maxBytes)
        => cxrs_p19_async_wave_set_max_cache_for_test(maxBytes);

    // =======================================================================
    // 2. SlotJobTable (`cxrs_p19_async_slot_*`)
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_async_slot_key_pack(int slot, int item);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_async_slot_key_slot(long key);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_async_slot_key_item(long key);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_slot_queue_new(int maxPending, RustSlotQueueCounters* outC);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_slot_queue_has_room(RustSlotQueueCounters* c);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_slot_queue_offer(RustSlotQueueCounters* c);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_slot_queue_claim_worker(RustSlotQueueCounters* c);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_slot_queue_withdraw(RustSlotQueueCounters* c);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_slot_queue_worker_finish(RustSlotQueueCounters* c, ulong jobGen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_slot_queue_take(RustSlotQueueCounters* c);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_slot_queue_revoke(RustSlotQueueCounters* c);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_slot_file_matches(byte hasEntry, ulong claimSig, ulong jobSig, ulong jobGen, ulong curGen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_async_slot_filter_keys(long* keysPtr, nuint keysLen, int slot, long* outPtr, nuint outLen);

    internal static long P19AsyncSlotKeyPack(int slot, int item) => cxrs_p19_async_slot_key_pack(slot, item);
    internal static int P19AsyncSlotKeySlot(long key) => cxrs_p19_async_slot_key_slot(key);
    internal static int P19AsyncSlotKeyItem(long key) => cxrs_p19_async_slot_key_item(key);

    internal static RustSlotQueueCounters P19AsyncSlotQueueNew(int maxPending)
    {
        RustSlotQueueCounters c = default;
        _ = cxrs_p19_async_slot_queue_new(maxPending, &c);
        return c;
    }

    internal static bool P19AsyncSlotQueueHasRoom(in RustSlotQueueCounters c)
    {
        fixed (RustSlotQueueCounters* p = &c)
            return cxrs_p19_async_slot_queue_has_room(p) != 0;
    }

    internal static bool P19AsyncSlotQueueOffer(ref RustSlotQueueCounters c)
    {
        fixed (RustSlotQueueCounters* p = &c)
            return cxrs_p19_async_slot_queue_offer(p) != 0;
    }

    internal static bool P19AsyncSlotQueueClaimWorker(ref RustSlotQueueCounters c)
    {
        fixed (RustSlotQueueCounters* p = &c)
            return cxrs_p19_async_slot_queue_claim_worker(p) != 0;
    }

    internal static bool P19AsyncSlotQueueWithdraw(ref RustSlotQueueCounters c)
    {
        fixed (RustSlotQueueCounters* p = &c)
            return cxrs_p19_async_slot_queue_withdraw(p) != 0;
    }

    internal static byte P19AsyncSlotQueueWorkerFinish(ref RustSlotQueueCounters c, ulong jobGen)
    {
        fixed (RustSlotQueueCounters* p = &c)
            return cxrs_p19_async_slot_queue_worker_finish(p, jobGen);
    }

    internal static bool P19AsyncSlotQueueTake(ref RustSlotQueueCounters c)
    {
        fixed (RustSlotQueueCounters* p = &c)
            return cxrs_p19_async_slot_queue_take(p) != 0;
    }

    internal static void P19AsyncSlotQueueRevoke(ref RustSlotQueueCounters c)
    {
        fixed (RustSlotQueueCounters* p = &c)
            _ = cxrs_p19_async_slot_queue_revoke(p);
    }

    internal static bool P19AsyncSlotFileMatches(bool hasEntry, ulong claimSig, ulong jobSig, ulong jobGen, ulong curGen)
        => cxrs_p19_async_slot_file_matches(hasEntry ? (byte)1 : (byte)0, claimSig, jobSig, jobGen, curGen) != 0;

    internal static int P19AsyncSlotFilterKeys(ReadOnlySpan<long> keys, int slot, Span<long> dst)
    {
        fixed (long* kp = keys, dp = dst)
            return (int)cxrs_p19_async_slot_filter_keys(kp, (nuint)keys.Length, slot, dp, (nuint)dst.Length);
    }

    // =======================================================================
    // 3. ModelLoad & AreaKey (`cxrs_p19_async_model_*`, `cxrs_p19_async_areakey_*`)
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_model_is_mdl_ext(byte* extPtr, nuint extLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_async_model_extract_supermodel(byte* rawPtr, nuint rawLen, byte* outPtr, nuint outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_async_model_alloc_bytes(nuint prefixBytes, nuint rawLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_async_model_held_sub(long held, int freed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_model_should_sweep(byte hasData, byte isOut, byte overBudget, long drip, long entryDrip);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern ulong cxrs_p19_async_areakey_fold_i64(ulong h, long v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern ulong cxrs_p19_async_areakey_fold_tileset(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_areakey_fold_placeables(
        byte* bufPtr, nuint bufLen, uint rec0, uint count, uint stride, uint at, ulong* outHash);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_areakey_validate_end(
        byte loadOk, byte hasArea, byte tilesetOk, byte tileBlockOff, byte tileKeyOk,
        int tileFoldN, int tileW, int tileH,
        byte objBlockOff, byte objKeyOk, int objFoldN, int staticPlaceableCount, byte attenLatched);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern ulong cxrs_p19_async_areakey_compute_final(
        ulong tilesetFold, int tileW, int tileH, ulong tileFold, ulong objFold, int objFoldN, uint areaFlags, ulong settingsHash);

    internal static bool P19AsyncModelIsMdlExt(ReadOnlySpan<byte> ext)
    {
        fixed (byte* p = ext)
            return cxrs_p19_async_model_is_mdl_ext(p, (nuint)ext.Length) != 0;
    }

    internal static bool P19AsyncModelIsMdlExtPtr(byte* extPtr, int extLen)
        => extPtr != null && extLen > 0 && cxrs_p19_async_model_is_mdl_ext(extPtr, (nuint)extLen) != 0;

    internal static int P19AsyncModelExtractSupermodel(ReadOnlySpan<byte> raw, Span<byte> outName)
    {
        fixed (byte* rp = raw, op = outName)
            return (int)cxrs_p19_async_model_extract_supermodel(rp, (nuint)raw.Length, op, (nuint)outName.Length);
    }

    internal static nuint P19AsyncModelAllocBytes(int prefixBytes, int rawLen)
        => prefixBytes < 0 || rawLen <= 0 ? 0 : cxrs_p19_async_model_alloc_bytes((nuint)prefixBytes, (nuint)rawLen);

    internal static long P19AsyncModelHeldSub(long held, int freed) => cxrs_p19_async_model_held_sub(held, freed);

    internal static bool P19AsyncModelShouldSweep(bool hasData, bool isOut, bool overBudget, long drip, long entryDrip)
        => cxrs_p19_async_model_should_sweep(
            hasData ? (byte)1 : (byte)0, isOut ? (byte)1 : (byte)0, overBudget ? (byte)1 : (byte)0, drip, entryDrip) != 0;

    internal static ulong P19AsyncAreaKeyFoldI64(ulong h, long v) => cxrs_p19_async_areakey_fold_i64(h, v);

    internal static ulong P19AsyncAreaKeyFoldTileset(byte* resrefPtr, int maxLen)
        => resrefPtr == null || maxLen <= 0 ? 0UL : cxrs_p19_async_areakey_fold_tileset(resrefPtr, (nuint)maxLen);

    internal static bool P19AsyncAreaKeyFoldPlaceables(ReadOnlySpan<byte> buf, uint rec0, uint count, uint stride, uint at, out ulong hash)
    {
        ulong h = 0;
        byte ok;
        fixed (byte* p = buf)
            ok = cxrs_p19_async_areakey_fold_placeables(p, (nuint)buf.Length, rec0, count, stride, at, &h);
        hash = h;
        return ok != 0;
    }

    internal static byte P19AsyncAreaKeyValidateEnd(
        bool loadOk, bool hasArea, bool tilesetOk, bool tileBlockOff, bool tileKeyOk,
        int tileFoldN, int tileW, int tileH,
        bool objBlockOff, bool objKeyOk, int objFoldN, int staticPlaceableCount, bool attenLatched)
        => cxrs_p19_async_areakey_validate_end(
            loadOk ? (byte)1 : (byte)0, hasArea ? (byte)1 : (byte)0, tilesetOk ? (byte)1 : (byte)0,
            tileBlockOff ? (byte)1 : (byte)0, tileKeyOk ? (byte)1 : (byte)0,
            tileFoldN, tileW, tileH,
            objBlockOff ? (byte)1 : (byte)0, objKeyOk ? (byte)1 : (byte)0,
            objFoldN, staticPlaceableCount, attenLatched ? (byte)1 : (byte)0);

    internal static ulong P19AsyncAreaKeyComputeFinal(
        ulong tilesetFold, int tileW, int tileH, ulong tileFold, ulong objFold, int objFoldN, uint areaFlags, ulong settingsHash)
        => cxrs_p19_async_areakey_compute_final(tilesetFold, tileW, tileH, tileFold, objFold, objFoldN, areaFlags, settingsHash);

    // =======================================================================
    // 4. ModelVerify (`cxrs_p19_async_verify_*`)
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_async_verify_name_len(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_verify_chain_step(int depth);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_verify_mesh_bounds(int vertCount, int idxCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_verify_index_bounds(ushort* idxPtr, nuint idxLen, nuint vertCount, byte rejectDegenerate);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_verify_scale_agrees(float cxScale, float engScale, float eps);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_verify_eval_lookup(
        ulong minePtr, ulong engPtr, float mineScale, float engScale, byte memoMatches, float memoScale, float eps);

    internal static int P19AsyncVerifyNameLen(byte* ptr, int maxLen)
        => ptr == null || maxLen <= 0 ? 0 : (int)cxrs_p19_async_verify_name_len(ptr, (nuint)maxLen);

    internal static bool P19AsyncVerifyChainStep(int depth) => cxrs_p19_async_verify_chain_step(depth) != 0;

    internal static bool P19AsyncVerifyMeshBounds(int vertCount, int idxCount)
        => cxrs_p19_async_verify_mesh_bounds(vertCount, idxCount) != 0;

    internal static bool P19AsyncVerifyIndexBounds(ReadOnlySpan<ushort> indices, int vertCount, bool rejectDegenerate)
    {
        if (vertCount <= 0) return false;
        fixed (ushort* p = indices)
            return cxrs_p19_async_verify_index_bounds(p, (nuint)indices.Length, (nuint)vertCount, rejectDegenerate ? (byte)1 : (byte)0) != 0;
    }

    internal static bool P19AsyncVerifyScaleAgrees(float cxScale, float engScale, float eps)
        => cxrs_p19_async_verify_scale_agrees(cxScale, engScale, eps) != 0;

    internal static byte P19AsyncVerifyEvalLookup(
        ulong minePtr, ulong engPtr, float mineScale, float engScale, bool memoMatches, float memoScale, float eps)
        => cxrs_p19_async_verify_eval_lookup(minePtr, engPtr, mineScale, engScale, memoMatches ? (byte)1 : (byte)0, memoScale, eps);

    // =======================================================================
    // 5. MeshLod (`cxrs_p19_async_lod_*`)
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_async_lod_level(float r, float dist, float scale, float px1, float px2, float bias);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_async_lod_level_batch(
        float* rPtr, float* dPtr, nuint len, float scale, float px1, float px2, float bias, byte* outPtr, nuint outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_lod_shadow_thresholds(
        byte on, float texel, float px1, float px2, float bias, RustMeshLodShadowThreshOut* outT);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_async_lod_shadow_level(float q, float r1, float r2);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_async_lod_drawn_add(long curTris, int indices);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p19_async_lod_box_flags(byte isChar, byte isPlayer, byte isSmallProp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_async_lod_character_level(
        float r, float dist, float scale, byte charsOn, byte playerFull, byte isPlayer,
        float charPx1, float charPx2, float bias);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_lod_cull_thresholds(
        byte on, float px1, float px2, byte charsOn, byte playerFull, float charPx1, float charPx2,
        float bias, RustMeshLodCullThreshOut* outT);

    internal static int P19AsyncLodLevel(float r, float dist, float scale, float px1, float px2, float bias)
        => cxrs_p19_async_lod_level(r, dist, scale, px1, px2, bias);

    internal static int P19AsyncLodLevelBatch(ReadOnlySpan<float> radii, ReadOnlySpan<float> dists, float scale, float px1, float px2, float bias, Span<byte> outLevels)
    {
        int n = Math.Min(radii.Length, dists.Length);
        fixed (float* rp = radii, dp = dists)
        fixed (byte* op = outLevels)
            return (int)cxrs_p19_async_lod_level_batch(rp, dp, (nuint)n, scale, px1, px2, bias, op, (nuint)outLevels.Length);
    }

    internal static RustMeshLodShadowThreshOut P19AsyncLodShadowThresholds(bool on, float texel, float px1, float px2, float bias)
    {
        RustMeshLodShadowThreshOut t = default;
        _ = cxrs_p19_async_lod_shadow_thresholds(on ? (byte)1 : (byte)0, texel, px1, px2, bias, &t);
        return t;
    }

    internal static int P19AsyncLodShadowLevel(float q, float r1, float r2) => cxrs_p19_async_lod_shadow_level(q, r1, r2);
    internal static long P19AsyncLodDrawnAdd(long curTris, int indices) => cxrs_p19_async_lod_drawn_add(curTris, indices);

    internal static uint P19AsyncLodBoxFlags(bool isChar, bool isPlayer, bool isSmallProp)
        => cxrs_p19_async_lod_box_flags(isChar ? (byte)1 : (byte)0, isPlayer ? (byte)1 : (byte)0, isSmallProp ? (byte)1 : (byte)0);

    internal static int P19AsyncLodCharacterLevel(
        float r, float dist, float scale, bool charsOn, bool playerFull, bool isPlayer,
        float charPx1, float charPx2, float bias)
        => cxrs_p19_async_lod_character_level(
            r, dist, scale, charsOn ? (byte)1 : (byte)0, playerFull ? (byte)1 : (byte)0,
            isPlayer ? (byte)1 : (byte)0, charPx1, charPx2, bias);

    internal static RustMeshLodCullThreshOut P19AsyncLodCullThresholds(
        bool on, float px1, float px2, bool charsOn, bool playerFull, float charPx1, float charPx2, float bias)
    {
        RustMeshLodCullThreshOut t = default;
        _ = cxrs_p19_async_lod_cull_thresholds(
            on ? (byte)1 : (byte)0, px1, px2, charsOn ? (byte)1 : (byte)0, playerFull ? (byte)1 : (byte)0,
            charPx1, charPx2, bias, &t);
        return t;
    }

    // =======================================================================
    // 6. MeshChart.Ledger (`cxrs_p19_async_chart_*`)
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_chart_expected_bytes(int ver, int nv, int ni, int n1, int n2, ulong* outBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern ulong cxrs_p19_async_chart_budget_bytes(long totalBytes, ulong percent, ulong minBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_chart_prune_plan(ulong* sizesPtr, nuint sizesLen, ulong budget, nuint* outDel, ulong* outRem);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_chart_validate_header(
        byte* blobPtr, nuint blobLen, ulong expectedContent, int expectedVerts, int expectedIndices, RustChartLedgerHeaderOut* outHdr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_async_chart_serialize(
        ulong content, int inVerts, int inIndices, int outVerts, int out0N, int out1N, int out2N, ushort w, ushort h,
        ushort* xrefPtr, nuint xrefLen, float* uvPtr, nuint uvLen,
        ushort* out0Ptr, nuint out0Len, ushort* out1Ptr, nuint out1Len, ushort* out2Ptr, nuint out2Len,
        byte* dstPtr, nuint dstLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_chart_unpack_body(
        byte* blobPtr, nuint blobLen, RustChartLedgerHeaderOut* hdrPtr,
        ushort* xrefPtr, nuint xrefLen, float* uvPtr, nuint uvLen,
        ushort* out0Ptr, nuint out0Len, ushort* out1Ptr, nuint out1Len, ushort* out2Ptr, nuint out2Len);

    internal static bool P19AsyncChartExpectedBytes(int ver, int nv, int ni, int n1, int n2, out ulong bytes)
    {
        ulong b = 0;
        byte ok = cxrs_p19_async_chart_expected_bytes(ver, nv, ni, n1, n2, &b);
        bytes = b;
        return ok != 0;
    }

    internal static long P19AsyncChartBudgetBytes(long totalBytes, ulong percent, ulong minBytes)
        => (long)cxrs_p19_async_chart_budget_bytes(totalBytes, percent, minBytes);

    internal static bool P19AsyncChartPrunePlan(ReadOnlySpan<ulong> sizesOldestFirst, ulong budget, out int deleteCount, out ulong remaining)
    {
        nuint del = 0;
        ulong rem = 0;
        byte ok;
        fixed (ulong* sp = sizesOldestFirst)
            ok = cxrs_p19_async_chart_prune_plan(sp, (nuint)sizesOldestFirst.Length, budget, &del, &rem);
        deleteCount = (int)del;
        remaining = rem;
        return ok != 0;
    }

    internal static RustChartLedgerHeaderOut P19AsyncChartValidateHeader(
        ReadOnlySpan<byte> blob, ulong expectedContent, int expectedVerts, int expectedIndices)
    {
        RustChartLedgerHeaderOut hdr = default;
        fixed (byte* p = blob)
            _ = cxrs_p19_async_chart_validate_header(p, (nuint)blob.Length, expectedContent, expectedVerts, expectedIndices, &hdr);
        return hdr;
    }

    internal static int P19AsyncChartSerialize(
        ulong content, int inVerts, int inIndices, int outVerts, int out0N, int out1N, int out2N, ushort w, ushort h,
        ReadOnlySpan<ushort> xref, ReadOnlySpan<float> uv,
        ReadOnlySpan<ushort> out0, ReadOnlySpan<ushort> out1, ReadOnlySpan<ushort> out2,
        Span<byte> dst)
    {
        fixed (ushort* xp = xref, o0p = out0, o1p = out1, o2p = out2)
        fixed (float* up = uv)
        fixed (byte* dp = dst)
            return (int)cxrs_p19_async_chart_serialize(
                content, inVerts, inIndices, outVerts, out0N, out1N, out2N, w, h,
                xp, (nuint)xref.Length, up, (nuint)uv.Length,
                o0p, (nuint)out0.Length, o1p, (nuint)out1.Length, o2p, (nuint)out2.Length,
                dp, (nuint)dst.Length);
    }

    internal static byte P19AsyncChartUnpackBody(
        ReadOnlySpan<byte> blob, in RustChartLedgerHeaderOut hdr,
        Span<ushort> xref, Span<float> uv,
        Span<ushort> out0, Span<ushort> out1, Span<ushort> out2)
    {
        fixed (byte* bp = blob)
        fixed (RustChartLedgerHeaderOut* hp = &hdr)
        fixed (ushort* xp = xref, o0p = out0, o1p = out1, o2p = out2)
        fixed (float* up = uv)
            return cxrs_p19_async_chart_unpack_body(
                bp, (nuint)blob.Length, hp,
                xp, (nuint)xref.Length, up, (nuint)uv.Length,
                o0p, (nuint)out0.Length, o1p, (nuint)out1.Length, o2p, (nuint)out2.Length);
    }

    // =======================================================================
    // 7. CubeStrip (`cxrs_p19_async_cube_*`)
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_cube_rotate(
        byte* srcPtr, nuint srcLen, nuint n, nuint px, int turns, byte* dstPtr, nuint dstLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_cube_place(
        byte* facePtr, nuint faceLen, nuint n, nuint px, nuint faceIdx, byte* stripPtr, nuint stripLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_cube_cut(
        byte* imgPtr, nuint imgLen, nuint w, nuint slotH, nuint px, nuint nx, nuint ny, nuint cell, nuint faceIdx, byte* dstPtr, nuint dstLen);

    internal static bool P19AsyncCubeRotate(ReadOnlySpan<byte> src, int n, int px, int turns, Span<byte> dst)
    {
        if (n <= 0 || px <= 0) return false;
        fixed (byte* sp = src, dp = dst)
            return cxrs_p19_async_cube_rotate(sp, (nuint)src.Length, (nuint)n, (nuint)px, turns, dp, (nuint)dst.Length) != 0;
    }

    internal static bool P19AsyncCubePlace(ReadOnlySpan<byte> face, int n, int px, int faceIdx, Span<byte> strip)
    {
        if (n <= 0 || px <= 0 || faceIdx < 0) return false;
        fixed (byte* fp = face, sp = strip)
            return cxrs_p19_async_cube_place(fp, (nuint)face.Length, (nuint)n, (nuint)px, (nuint)faceIdx, sp, (nuint)strip.Length) != 0;
    }

    internal static bool P19AsyncCubeCut(ReadOnlySpan<byte> img, int w, int slotH, int px, int nx, int ny, int cell, int faceIdx, Span<byte> dst)
    {
        if (w <= 0 || slotH <= 0 || px <= 0 || nx <= 0 || ny <= 0 || cell < 0 || faceIdx < 0) return false;
        fixed (byte* ip = img, dp = dst)
            return cxrs_p19_async_cube_cut(
                ip, (nuint)img.Length, (nuint)w, (nuint)slotH, (nuint)px, (nuint)nx, (nuint)ny, (nuint)cell, (nuint)faceIdx, dp, (nuint)dst.Length) != 0;
    }

    // =======================================================================
    // 8. MovieFrame (`cxrs_p19_async_movie_*`)
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_movie_rows_of(int selector, int extFormat, int width, int height, int align, RustMovieRowsOut* outRows);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_movie_rows_widen(
        int bpp, int width, int height, int pitch, byte* srcPtr, nuint srcLen, byte* dstPtr, nuint dstLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_movie_i420_validate(
        int width, int height, uint yStride, uint uStride, uint vStride,
        ulong yOffset, ulong uOffset, ulong vOffset, ulong bufLen, RustMovieI420LayoutOut* outLayout);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_movie_i420_packed(int width, int height, RustMovieI420LayoutOut* outLayout);

    internal static RustMovieRowsOut P19AsyncMovieRowsOf(int selector, int extFormat, int width, int height, int align)
    {
        RustMovieRowsOut o = default;
        _ = cxrs_p19_async_movie_rows_of(selector, extFormat, width, height, align, &o);
        return o;
    }

    internal static bool P19AsyncMovieRowsWiden(int bpp, int width, int height, int pitch, ReadOnlySpan<byte> src, Span<byte> dst)
    {
        fixed (byte* sp = src, dp = dst)
            return cxrs_p19_async_movie_rows_widen(bpp, width, height, pitch, sp, (nuint)src.Length, dp, (nuint)dst.Length) != 0;
    }

    internal static bool P19AsyncMovieI420Validate(
        int width, int height, uint yStride, uint uStride, uint vStride,
        ulong yOffset, ulong uOffset, ulong vOffset, ulong bufLen, out RustMovieI420LayoutOut layout)
    {
        RustMovieI420LayoutOut l = default;
        byte ok = cxrs_p19_async_movie_i420_validate(width, height, yStride, uStride, vStride, yOffset, uOffset, vOffset, bufLen, &l);
        layout = l;
        return ok != 0;
    }

    internal static bool P19AsyncMovieI420Packed(int width, int height, out RustMovieI420LayoutOut layout)
    {
        RustMovieI420LayoutOut l = default;
        byte ok = cxrs_p19_async_movie_i420_packed(width, height, &l);
        layout = l;
        return ok != 0;
    }

    // =======================================================================
    // 9. FrameDiff (`cxrs_p19_async_framediff_*`)
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_framediff_step_gate(int want, long passCount, byte done, RustFrameDiffGateOut* outGate);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_framediff_keyhole_terms(
        float diaB, float minZ, float camDist, float camPitch, float playerZ, RustFrameDiffKeyholeTermsOut* outTerms);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_framediff_centre_ray_aabb(
        float ex, float ey, float ez, float fx, float fy, float fz,
        float mnx, float mny, float mnz, float mxx, float mxy, float mxz, RustFrameDiffRayHitOut* outHit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_framediff_keyhole_probe(
        float t, float camDist, float camPitch, float diaA, float diaB, float eyeZ, float fwdZ, float playerZ, float dissolve,
        RustFrameDiffKeyholeProbeOut* outProbe);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_async_framediff_select_top_k(
        float* keysPtr, int* idxPtr, nuint len, nuint k, int* outIdxPtr, float* outKeysPtr, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_async_framediff_compare_metrics(
        float* aPtr, float* bPtr, nuint len, RustFrameDiffMetricsOut* outM);

    internal static RustFrameDiffGateOut P19AsyncFrameDiffStepGate(int want, long passCount, bool done)
    {
        RustFrameDiffGateOut g = default;
        _ = cxrs_p19_async_framediff_step_gate(want, passCount, done ? (byte)1 : (byte)0, &g);
        return g;
    }

    internal static RustFrameDiffKeyholeTermsOut P19AsyncFrameDiffKeyholeTerms(
        float diaB, float minZ, float camDist, float camPitch, float playerZ)
    {
        RustFrameDiffKeyholeTermsOut o = default;
        _ = cxrs_p19_async_framediff_keyhole_terms(diaB, minZ, camDist, camPitch, playerZ, &o);
        return o;
    }

    internal static bool P19AsyncFrameDiffCentreRayAabb(
        float ex, float ey, float ez, float fx, float fy, float fz,
        float mnx, float mny, float mnz, float mxx, float mxy, float mxz, out float t)
    {
        RustFrameDiffRayHitOut o = default;
        byte hit = cxrs_p19_async_framediff_centre_ray_aabb(ex, ey, ez, fx, fy, fz, mnx, mny, mnz, mxx, mxy, mxz, &o);
        t = o.T;
        return hit != 0;
    }

    internal static RustFrameDiffKeyholeProbeOut P19AsyncFrameDiffKeyholeProbe(
        float t, float camDist, float camPitch, float diaA, float diaB, float eyeZ, float fwdZ, float playerZ, float dissolve)
    {
        RustFrameDiffKeyholeProbeOut o = default;
        _ = cxrs_p19_async_framediff_keyhole_probe(t, camDist, camPitch, diaA, diaB, eyeZ, fwdZ, playerZ, dissolve, &o);
        return o;
    }

    internal static int P19AsyncFrameDiffSelectTopK(
        ReadOnlySpan<float> keys, ReadOnlySpan<int> indices, int k, Span<int> outIdx, Span<float> outKeys)
    {
        int len = Math.Min(keys.Length, indices.Length);
        int cap = Math.Min(outIdx.Length, outKeys.Length);
        if (len <= 0 || cap <= 0 || k <= 0) return 0;
        fixed (float* kp = keys, okp = outKeys)
        fixed (int* ip = indices, oip = outIdx)
            return (int)cxrs_p19_async_framediff_select_top_k(kp, ip, (nuint)len, (nuint)k, oip, okp, (nuint)cap);
    }

    internal static RustFrameDiffMetricsOut P19AsyncFrameDiffCompareMetrics(ReadOnlySpan<float> a, ReadOnlySpan<float> b)
    {
        RustFrameDiffMetricsOut m = default;
        int len = Math.Min(a.Length, b.Length);
        if (len <= 0) return m;
        fixed (float* ap = a, bp = b)
            _ = cxrs_p19_async_framediff_compare_metrics(ap, bp, (nuint)len, &m);
        return m;
    }
}
