using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Framework;
using CX.Graphics;
using CX.Alloy.Mdl;
using static CX.Alloy.TexLoadRead;

namespace CX.Alloy.Db;

/// <summary>The registry's load pipeline; which thread owns each hop is the contract. <b>Game thread</b>
/// (<see cref="Enqueue"/>/<see cref="Offer"/>) resolves the resref to a <see cref="TexLocation"/> VALUE record,
/// since <c>CExoResMan</c> is not thread-safe, so every engine-memory read happens there; the <c>cx-tex</c>
/// worker (<see cref="Work"/>) decodes, pure; the bracket (<see cref="Drain"/>) uploads; <see cref="Tick"/> files.</summary>
internal static unsafe partial class TexRegistry
{
    /// <summary>Resource types: TGA, DDS and PLT (<c>CResHelper&lt;CResPLT,6&gt;</c>). The registry asks for
    /// the PLT alone for a <see cref="TexKind.Plt"/> slot, and otherwise the DDS/TGA pair in the order the
    /// engine's format race (<see cref="TexLoad.Winner"/>) ranks them.</summary>
    private const ushort TgaResType = 3, PltResType = 6, DdsResType = 0x7f1;   // not-an-offset: restype ids

    /// <summary>Loads in flight at once. The queue IS the budget: past it an acquire stays
    /// <see cref="TexState.Loading"/> and is offered on a later <see cref="Drain"/>.</summary>
    private const int MaxPending = 128;
    /// <summary>Uploads per bracket outside the hold, capped by <see cref="UploadBudgetMs"/> so fast DDS transfers
    /// drain quickly without stalling a frame on slow uncompressed TGAs.</summary>
    private const int UploadsPerFrame = 32;
    private const double UploadBudgetMs = 3.0;
    /// <summary>The preview's largest side: the first mip at or under it, and the levels below. A 64 px BC3 level
    /// is 4 KB, so a whole area's previews upload in a few frames.</summary>
    internal const int PreviewSide = 64;
    /// <summary>Fast-queue uploads per bracket, and the bytes they may spend: previews are tiny, but a small texture
    /// decoded whole on the fast queue (a TGA, a PLT, or an NWSync DDS) is not.</summary>
    private const int FastUploadsPerFrame = 64;
    private const long FastBytesPerFrame = 12L << 20;
    /// <summary>Urgent GUI uploads per bracket outside the hold: drained ahead of world streaming so in-game panels
    /// settle in one frame without starving or stalling on a huge minimap burst.</summary>
    private const int UrgentUploadsPerFrame = 32;
    private const long UrgentBytesPerFrame = 12L << 20;
    /// <summary>Full-queue upload byte ceiling per bracket outside the hold so burst streaming stays well inside
    /// Vulkan's staging budget and never forces a synchronous staging wait.</summary>
    private const long FullBytesPerFrame = 12L << 20;
    private const long TotalBytesPerFrame = 16L << 20;
    private const long OutFastByteCap = 64L << 20;
    private const long HoldOutFastByteCap = 256L << 20;
    /// <summary>Decoded payload byte ceiling for <see cref="_out"/> outside the hold (2 frames of upload lookahead):
    /// prevents cx-tex workers from buffering hundreds of MiB of native texture blobs ahead of GPU consumption.</summary>
    private const long OutByteCap = 32L << 20;
    private const long HoldOutByteCap = 128L << 20;

    private sealed class Job
    {
        public int Slot;
        public uint Gen;
        public uint Revision;
        public TexId Id => TexId.Make(Slot, Gen);
        public string Resref = "";
        public TexKind Kind;
        public TexLocation Loc;
        /// <summary>Optional <c>.txi</c> location resolved on the game thread so the worker reads it off the main loop.</summary>
        public TexLocation TxiLoc;
        /// <summary>Fallback TGA location when <see cref="TxiLoc"/> turns out to be procedural/grid and prefers TGA over DDS.</summary>
        public TexLocation RawLoc;
        /// <summary>The decoded bytes, native and owned by the job until the upload or the recycle.</summary>
        public byte* Data;
        /// <summary><see cref="Data"/> is a whole RGBA8 chain from <see cref="MipChain"/>, not one level for the device to mip.</summary>
        public bool Chained;
        /// <summary>This texture cuts a surface: <see cref="TexRegistry.Acquire"/> says so.</summary>
        public bool Cuts;
        /// <summary>The <c>.txi</c> says <c>data 1</c> (<see cref="ParseTxi"/>): its bytes go up as the file holds them,
        /// with no coverage scan and no rebuilt chain.</summary>
        public bool DataTexture;
        /// <summary>The <c>.txi</c> says <c>blending punchthrough</c>: always drawn as a hard 0.2 cutout, so
        /// <see cref="MipChain"/> preserves level-0 coverage even when edges are anti-aliased.</summary>
        public bool Punchthrough;
        public int W, H, Levels, Channels;
        /// <summary>The GL internal format and the (format, type) pair of an uncompressed upload.</summary>
        public uint GlFmt;
        public bool Compressed, GenMips, Clamp, Nearest, Mip;
        public TexCoverage Cov;
        /// <summary>Quantized alpha hole (<c>a &lt;= 51</c>) and graded (<c>51 &lt; a &lt; 245</c>) fractions in
        /// <c>[0, 255]</c>.</summary>
        public byte CovHoles, CovGraded;
        /// <summary>A PLT's layers (<see cref="PltImage.LayerMask"/>), 0 for any other kind.</summary>
        public ushort PltLayers;
        /// <summary>Which decode answered <see cref="Cov"/>, in the words the <c>texcov:</c> line prints -- the
        /// route by which a texture that draws solid can be named out of <c>cx.log</c>. Null until a decode sets it.</summary>
        public string? CovWhy;
        /// <summary>The image's mean colour (its own encoding), for the sky-matched fog; valid when MeanOk.</summary>
        public System.Numerics.Vector3 Mean;
        public bool MeanOk;
        /// <summary>The target resref named by the slot's <c>.txi</c> <c>bumpyshinytexture</c> line, or null when
        /// absent/commented/<c>NULL</c>. Resolved to a cubemap check (<see cref="IsCubeMapTarget"/>) on the game
        /// thread before landing.</summary>
        public string? BumpyShinyTarget;
        /// <summary>The slot's <c>.txi</c> names an active <c>envmaptexture</c> (<c>Material::ParseField</c>
        /// @0x5c5850, <c>Material::HasEnvMap</c> @0x5c6180) -- the flag the lit stage spends the diffuse alpha as
        /// reflectivity on. <see cref="TxiNamesEnvMap"/>.</summary>
        public bool EnvMap;
        public long Bytes;
        /// <summary>Retained CPU memory bytes (native + managed) charged against the output queue backpressure cap.</summary>
        public long QueueBytes;
        public string? Why;
        /// <summary>Failure was transient (e.g. NWSync SQLITE_BUSY) and should retry rather than sticking on the white stand-in.</summary>
        public bool Retry;
        /// <summary>Transient lock failure that <see cref="Tick"/> re-enqueues automatically for already-held slots.</summary>
        public bool AutoRetry;
        /// <summary>Came off the fast queue: a preview pass, which a texture needing no preview finishes whole.</summary>
        public bool Fast;
        /// <summary>Urgent GUI texture: runs ahead of world streaming with foreground I/O, no preview tail, and
        /// synchronous GPU upload (no async transfer-queue frame lag).</summary>
        public bool Urgent;
        /// <summary><see cref="Data"/> is a preview tail (native, from <see cref="TryTail"/>) rather than the full chain.</summary>
        public bool Tail;
        /// <summary><see cref="Data"/> holds compressed BCn blocks allocated directly via <see cref="NativeMemory"/>
        /// (worker-encoded TGA or mip-capped companion DDS) rather than <see cref="DdsReader.Prepare"/> headroom.</summary>
        public bool NativeCompressed;
        /// <summary>Short-circuited in <see cref="Work"/> because the slot already landed (e.g. via synchronous load
        /// or an urgent duplicate); <see cref="Finish"/> drops it without uploading or publishing.</summary>
        public bool Skipped;
        /// <summary>The <c>.txi</c> grid and flipbook (<see cref="TxiMaterial"/>); <see cref="Pixels"/> is the whole
        /// image once <see cref="CutGrid"/> made the upload one cell of it.</summary>
        public int GridX = 1, GridY = 1, FullW;
        public bool Cycle;
        public float Fps = 1f;
        public byte[]? Pixels;
        /// <summary>The <c>.txi</c> ripple words (<see cref="ParseArturo"/>), which decide the container.</summary>
        public ArturoTxi Arturo;
        /// <summary>The running ripple <see cref="HoldRipple"/> built, which <see cref="FileArturo"/> files on the slot.</summary>
        public Arturo? Ripple;
    }

    /// <summary>Cached <c>cube 1</c> verdicts for <c>bumpyshinytexture</c> target resrefs (game thread).</summary>
    private sealed class CubeMapCacheState
    {
        public readonly Dictionary<string, bool> ByName = new(StringComparer.OrdinalIgnoreCase);
    }
    private static readonly CubeMapCacheState _cubeCache = new();

    /// <summary>Last non-empty argument for a <c>.txi</c> keyword, matched line-by-line on the first token as
    /// <c>Material::ParseField</c> @0x5c5850 and <c>firstword</c> @0x546630 do (so <c>#</c>-commented lines are
    /// ignored).</summary>
    private static string? TxiKeywordValue(string? txi, string keyword)
    {
        if (txi == null) return null;
        string? value = null;
        foreach (string raw in txi.Split('\n'))
        {
            ReadOnlySpan<char> line = raw.AsSpan().Trim();
            int sp = line.IndexOfAny(' ', '\t');
            if (sp < 0) continue;
            if (!line[..sp].Equals(keyword, StringComparison.OrdinalIgnoreCase)) continue;
            ReadOnlySpan<char> val = line[(sp + 1)..].Trim();
            int vsp = val.IndexOfAny(' ', '\t');
            if (vsp >= 0) val = val[..vsp];
            if (!val.IsEmpty) value = val.ToString();
        }
        return value;
    }

    /// <summary>Target resref named by an active <c>bumpyshinytexture</c> line, or null when absent, commented, or
    /// <c>NULL</c> (<c>Material::ParseField</c> @0x5c5850, <c>Material::Load</c>).</summary>
    private static string? TxiBumpyShinyTarget(string? txi)
    {
        string? target = TxiKeywordValue(txi, "bumpyshinytexture");
        return target == null || target.Equals("NULL", StringComparison.OrdinalIgnoreCase) ? null : target;
    }

    /// <summary>Does <paramref name="txi"/> name an active non-<c>NULL</c> <c>envmaptexture</c>
    /// (<c>Material::HasEnvMap</c> @0x5c6180)?</summary>
    private static bool TxiNamesEnvMap(string? txi)
        => TxiKeywordValue(txi, "envmaptexture") is string v && !v.Equals("NULL", StringComparison.OrdinalIgnoreCase);

    /// <summary>Does <paramref name="txi"/> mark the texture as a cubemap (<c>cube 1</c> / <c>cube true</c>), as
    /// <c>CAurTextureBasic::ParseField</c> @0x5881e0 and <c>Parse(char const*, bool&amp;)</c> @0x546900 set
    /// <c>CAurTexture::IsCubeMap</c> @0x584430?</summary>
    private static bool TxiIsCubeMap(string? txi)
    {
        if (txi == null) return false;
        bool cube = false;
        foreach (string raw in txi.Split('\n'))
        {
            ReadOnlySpan<char> line = raw.AsSpan().Trim();
            int sp = line.IndexOfAny(' ', '\t');
            if (sp < 0 || !line[..sp].Equals("cube", StringComparison.OrdinalIgnoreCase)) continue;
            ReadOnlySpan<char> val = line[(sp + 1)..].Trim();
            int vsp = val.IndexOfAny(' ', '\t');
            if (vsp >= 0) val = val[..vsp];
            if (val.Equals("1", StringComparison.Ordinal) || val.Equals("true", StringComparison.OrdinalIgnoreCase))
                cube = true;
            else if (val.Equals("0", StringComparison.Ordinal) || val.Equals("false", StringComparison.OrdinalIgnoreCase))
                cube = false;
        }
        return cube;
    }

    /// <summary>Does <paramref name="target"/>'s <c>.txi</c> declare <c>cube 1</c>? Matches
    /// <c>Material::HasBumpyShinyMap</c> @0x5c5ca0, which tests <c>CAurTexture::IsCubeMap</c> and drops non-cubemap
    /// targets (such as 2D glass/metal reflection maps) instead of routing the material into the water pass.
    /// Game thread.</summary>
    private static bool IsCubeMapTarget(string? target)
    {
        if (string.IsNullOrEmpty(target)) return false;
        if (_cubeCache.ByName.TryGetValue(target, out bool cached)) return cached;
        byte[]? bytes = ReadResourceBytes(target, TextFontLoad.ResTxi, out string? why);
        if (bytes == null)
        {
            if (why != null) return false;
            _cubeCache.ByName[target] = false;
            return false;
        }
        bool isCube = TxiIsCubeMap(System.Text.Encoding.ASCII.GetString(bytes));
        _cubeCache.ByName[target] = isCube;
        return isCube;
    }

    /// <summary>What the bracket publishes back to the game thread: the slot it uploaded for, the image revision
    /// it uploaded against, and either a name and handle or the reason there is none, and whether asking again may fix it.</summary>
    private readonly record struct Landed(TexId Id, uint Revision, uint Name, ulong Handle, long Bytes,
                                         TexCoverage Cov, string? BumpyShinyTarget, bool EnvMap, string? Why,
                                         bool Preview = false, string? CovWhy = null, bool Retry = false, ushort PltLayers = 0,
                                         byte Holes = 0, byte Graded = 0, bool AutoRetry = false);

    private static readonly Queue<Job> _in = new(), _out = new();
    /// <summary>The fast queue: every new load's first pass, ahead of every full one (<see cref="Job.Fast"/>).
    /// Not bounded by <see cref="MaxPending"/> -- what it holds is a preview's few KB.</summary>
    private static readonly Queue<Job> _inFast = new(), _outFast = new();
    private static int _fastPending;

    /// <summary>Total decoded payload bytes waiting in <see cref="_outFast"/> for upload throttling.</summary>
    private sealed class FastOutState { public long Bytes; public bool Yielded; }
    private static readonly FastOutState _outFastState = new();
    /// <summary>Total decoded payload bytes waiting in <see cref="_out"/> for native RAM backpressure.</summary>
    private sealed class FullOutState { public long Bytes; public bool Yielded; }
    private static readonly FullOutState _outState = new();

    /// <summary>Automatic bounded backoff retries for transient NWSync lock failures (<c>SQLITE_BUSY</c>) so
    /// already-acquired tile and placeable textures recover without waiting for a fresh <c>Acquire</c>.</summary>
    private const int MaxBusyRetries = 5;
    private const long BusyRetryDelayMs = 100;
    private struct BusyRetryEntry { public TexId Id; public uint Revision; public long DueMs; }
    private sealed class BusyRetryState
    {
        public readonly List<BusyRetryEntry> Pending = new();
        public readonly byte[] Attempts = new byte[MaxSlots];
        public readonly bool[] Scheduled = new bool[MaxSlots];
        public readonly bool[] Urgent = new bool[MaxSlots];
    }
    private static readonly BusyRetryState _busyRetry = new();
    private static long _previews;
    private static readonly Stack<Job> _pool = new();
    private static readonly Queue<int> _waiting = new();
    private static readonly Queue<Landed> _landed = new();
    /// <summary>Slots the bracket re-minted a handle for (a sampler change, or an idle slot acquired again).
    /// <see cref="Tick"/> marks their dependents: a record staged while the handle was 0 drew black.</summary>
    private static readonly Queue<int> _reminted = new();
    private static readonly object _gate = new();
    private static int _pending;

    private readonly record struct AsyncPendingTex(int Slot, TexId Id, uint Revision, uint Name,
                                                   CX.Rhi.ImageId Image, CX.Rhi.SamplerId SamplerId,
                                                   CX.Rhi.Format Fmt, int W, int H, int Mips, bool Grey,
                                                   CX.Rhi.SamplerDesc Sampler, string Label, long ImgBytes,
                                                   string Resref, long Bytes, TexCoverage Cov,
                                                   string? BumpyShinyTarget, bool EnvMap, bool Tail, string? CovWhy,
                                                   ushort PltLayers, byte CovHoles, byte CovGraded,
                                                   System.Numerics.Vector3 Mean, bool MeanOk);

    private sealed class AsyncTransferState
    {
        public CX.Graphics.Rhi.VkBackend? Dev;
        public uint NextTag = 1;
        public readonly Dictionary<uint, AsyncPendingTex> Pending = new();
        public readonly List<uint> DoneTags = new();
        public int Count;
    }

    private static readonly AsyncTransferState _async = new();

    /// <summary>Urgent GUI streaming lane and synchronous foreground load state (owned in one class for static-gate compliance).</summary>
    private sealed class UrgentState
    {
        public readonly Queue<Job> In = new();
        public readonly Queue<Job> Out = new();
        public readonly bool[] Queued = new bool[MaxSlots];
        public int Pending;
        public long OutBytes;
        public long SyncLoads, UrgentPromotions;
        /// <summary>Off-device self-check hook replacing GPU upload + handle mint inside <see cref="EnsureResidentSync"/>.</summary>
        public Func<Job, (uint Name, ulong Handle, string? Why)>? SyncUploadStandIn;
    }
    private static readonly UrgentState _urg = new();

    /// <summary>Textures on their way in: being read and decoded, transferring asynchronously, or queued behind
    /// <see cref="MaxPending"/>. The streaming bar's texture term; 0 once an area has settled.</summary>
    internal static int InFlight { get { lock (_gate) return _pending + _waiting.Count + _fastPending + _urg.Pending + _async.Count; } }

    /// <summary>Fast-queue textures still decoding/uploading or waiting in <see cref="_landed"/> to be filed.</summary>
    internal static int FastInFlight { get { lock (_gate) return _fastPending + _urg.Pending + _landed.Count + _async.Count; } }
    private static bool _worker;
    /// <summary>Per worker: the file handles each one keeps open.</summary>
    [ThreadStatic] private static Handles? _handles;
    /// <summary>The worker's one decode buffer for the coverage scan, grown to the largest level 0 it has
    /// met. Worker-thread only, like <see cref="_handles"/>: a managed array per texture would put
    /// large-object allocations on it, and NativeAOT's GC stops the main thread for those.</summary>
    [ThreadStatic] private static byte[]? _covScratch;

    /// <summary>Offer slot <paramref name="i"/>'s load, or queue it for a later <see cref="Tick"/>. Game thread.</summary>
    private static void Enqueue(int i, bool priority = true)
    {
        lock (_lock) if (cxrs_tex_get_pend(_tbl, i) != PendNone) return;   // already queued or in flight: one offer per load, ever
        if (!ResLocate.Ready && !ResLocate.Attach(out string? why))
        { Fail(i, $"the resource manager is not attached ({why ?? "no reason given"})"); return; }
        bool fast = priority && !_preview[i] && Renderer.TexPreview.V;
        if (!fast)
        {
            bool room;
            lock (_gate) room = _pending < MaxPending;
            if (!room)
            {
                lock (_lock)
                {
                    cxrs_tex_set_pend(_tbl, i, PendWaiting);
                    lock (_gate) _waiting.Enqueue(i);
                }
                return;
            }
        }
        Offer(i, fast, urgent: false);
    }

    /// <summary>Promote an in-game GUI texture still in <see cref="TexState.Loading"/> (or a retry-eligible
    /// <see cref="TexState.Failed"/> slot whose retry window has elapsed) onto the urgent worker lane, ahead of
    /// world textures, NWSync demotion, preview tails, background I/O throttling, and async transfer lag.
    /// Respects any active <see cref="BusyRetryState"/> backoff instead of burning retries every frame.
    /// Non-blocking; at most one urgent job is queued per slot load. Game thread.</summary>
    internal static void PromoteUrgent(TexId id)
    {
        if (Resident(id) || !Valid(id)) return;
        int i = id.Index;
        TexState st = _state[i];
        if (st != TexState.Loading && st != TexState.Failed) return;
        if (st == TexState.Loading && _urg.Queued[i]) return;
        lock (_lock)
        {
            if (!Valid(id) || (_name[i] != 0 && !_preview[i])) return;
            if (_state[i] == TexState.Failed)
            {
                if (cxrs_tex_retry_failed(_tbl, id.Value, _clk.Clock.NowMs) == 0) return;
                SyncSlotLocked(i);
                SyncTableLocked();
                BumpInvalidateLocked();
            }
            else if (_state[i] != TexState.Loading)
            {
                return;
            }
            if (_urg.Queued[i]) return;
            if (_busyRetry.Scheduled[i])
            {
                _busyRetry.Urgent[i] = true;
                return;
            }
            _urg.Queued[i] = true;
        }
        if (!ResLocate.Ready && !ResLocate.Attach(out _))
        {
            lock (_lock) _urg.Queued[i] = false;
            return;
        }
        _urg.UrgentPromotions++;
        Offer(i, fast: false, urgent: true);
    }

    /// <summary>Ensure <paramref name="id"/> is fully resident on the device right now (game/device thread only),
    /// bypassing worker queues, NWSync demotion, 64 px preview tails, background I/O throttling, and transfer-queue
    /// frame lag. Used for loading screens, pre-game native GUI panels, and bitmap fonts so frame 0 draws complete
    /// artwork instead of floating text or a blank loading screen. Returns true once fully resident (never a preview).</summary>
    internal static bool EnsureResidentSync(TexId id)
    {
        if (Resident(id)) return true;
        if (!Valid(id)) return false;
        int i = id.Index;

        bool standInUpload = _urg.SyncUploadStandIn != null;
        if (!standInUpload)
        {
            if (VkTextures.Device(_log) is not CX.Graphics.Rhi.VkBackend vk || !vk.OnOwnThread)
                return false;
        }

        string resref;
        uint gen, rev;
        TexKind reqKind;
        bool cuts;
        lock (_lock)
        {
            if (!Valid(id)) return false;
            if (_name[i] != 0 && !_preview[i]) return true;
            if (_state[i] == TexState.Failed)
            {
                if (cxrs_tex_retry_failed(_tbl, id.Value, _clk.Clock.NowMs) == 0) return false;
                SyncSlotLocked(i);
                SyncTableLocked();
                BumpInvalidateLocked();
            }
            resref = _resref[i] ?? "";
            gen = _gen[i];
            rev = cxrs_tex_slot_revision(_tbl, i);
            reqKind = _requestedKind[i];
            cuts = _cuts[i];
        }

        bool standInRes = _resStandIn.Read != null;
        if (!standInRes && !ResLocate.Ready && !ResLocate.Attach(out _))
            return false;

        Job j = Rent();
        try
        {
            ResetJob(j, i, gen, rev, resref, reqKind, cuts, fast: false, urgent: true);
            string? txi = ReadResourceText(resref, TextFontLoad.ResTxi);
            bool isRaw = false;
            if (txi != null)
            {
                TxiSampler(i, txi);
                TxiMaterial(i, txi, j);
                j.BumpyShinyTarget = TxiBumpyShinyTarget(txi);
                j.EnvMap = TxiNamesEnvMap(txi);
                isRaw = TxiIsProcedural(j.Arturo, j.GridX, j.GridY);
            }
            lock (_lock)
            {
                if (!CurrentImage(id, rev)) return false;
                if (_name[i] != 0 && !_preview[i]) return true;
                j.Clamp = _clamp[i];
                j.Nearest = _nearest[i];
                j.Mip = _mipmap[i];
            }

            if (standInRes)
            {
                if (!ReadStandInSync(j, resref, reqKind, isRaw))
                {
                    if (j.Why != null && !j.AutoRetry) FailSync(id, rev, j.Why, j.Retry);
                    return false;
                }
            }
            else
            {
                uint* resId = stackalloc uint[ResLocate.ResIdWords];
                bool located = LocateFor(resref, reqKind, isRaw, resId, out j.Loc, out TexKind found, out string? locateWhy);
                ResetSourceNote(i, resref, located, in j.Loc, locateWhy);
                if (!located)
                {
                    FailSync(id, rev, locateWhy ?? "no resource", retry: false);
                    return false;
                }
                j.Kind = found;
                long stamp = j.Loc.Kind == KindLoose ? LooseStamp(j.Loc.Path) : 0;
                lock (_lock)
                {
                    if (!CurrentImage(id, rev)) return false;
                    if (_name[i] != 0 && !_preview[i]) return true;
                    _kind[i] = found;
                    _src.Loc[i] = j.Loc;
                    _src.LooseStamp[i] = stamp;
                    _src.Raw[i] = isRaw;
                    cxrs_tex_bump_serial(_tbl);
                    SyncTableLocked();
                }

                if (j.Loc.Kind == KindNwSync)
                {
                    NwSyncWork(j, background: false);
                }
                else
                {
                    NwSyncReader.BeginForeground();
                    try
                    {
                        if (!(_handles ??= new Handles()).Read(j.Loc, out ReadOnlySpan<byte> raw, out string? readWhy))
                            j.Why = readWhy ?? "the read failed";
                        else
                            Decode(j, raw);
                    }
                    finally { NwSyncReader.EndForeground(); }
                }
                if (j.Why != null)
                {
                    // Transient lock (SQLITE_BUSY): keep slot Loading so async/retry recovers without stranding white.
                    if (j.AutoRetry) return false;
                    FailSync(id, rev, j.Why, j.Retry);
                    return false;
                }
            }

            lock (_lock)
            {
                if (!CurrentImage(id, rev)) return false;
                if (_name[i] != 0 && !_preview[i]) return true;
            }

            uint name;
            ulong handle;
            string? upWhy;
            if (standInUpload)
            {
                (name, handle, upWhy) = _urg.SyncUploadStandIn!(j);
            }
            else
            {
                name = Upload(j, out upWhy);
                handle = name != 0 ? MintHandle(name, j.Resref) : 0;
            }
            if (name == 0)
            {
                FailSync(id, rev, upWhy ?? "the driver refused the upload", retry: true);
                return false;
            }

            lock (_lock)
            {
                if (!CurrentImage(id, rev) || (_name[i] != 0 && !_preview[i]))
                {
                    DropValue(handle);
                    _graveyard.Enqueue(name);
                    return Resident(id);
                }
                _mean[i] = j.Mean;
                _meanOk[i] = j.MeanOk;
                // Upload already read _clamp/_nearest/_mipmap; drop any pending sampler clone wish if unchanged.
                if (_samplerWish[i] && _clamp[i] == j.Clamp && _nearest[i] == j.Nearest && _mipmap[i] == j.Mip)
                    _samplerWish[i] = false;
                cxrs_tex_check_arrival(_tbl, id.Value, rev);
                _urg.Queued[i] = false;
                _busyRetry.Scheduled[i] = false;
                _busyRetry.Urgent[i] = false;
                _busyRetry.Attempts[i] = 0;
            }
            if (!standInUpload)
            {
                FileCycle(j);
                FileArturo(j);
            }
            Land(id, name, j.Bytes, handle, j.Cov, IsCubeMapTarget(j.BumpyShinyTarget), j.EnvMap, j.CovWhy, j.PltLayers, j.CovHoles, j.CovGraded);
            _urg.SyncLoads++;
            return Resident(id);
        }
        finally { Recycle(j); }
    }

    private static bool ReadStandInSync(Job j, string resref, TexKind reqKind, bool isRaw)
    {
        Span<ushort> types = stackalloc ushort[3];
        int nTypes;
        if (reqKind == TexKind.Plt) { types[0] = PltResType; nTypes = 1; }
        else
        {
            types[0] = isRaw ? TgaResType : DdsResType;
            types[1] = isRaw ? DdsResType : TgaResType;
            types[2] = PltResType;
            nTypes = reqKind == TexKind.Plain ? 2 : 3;
        }
        string? why = null;
        for (int t = 0; t < nTypes; t++)
        {
            ushort rt = types[t];
            byte[]? raw = _resStandIn.Read!(resref, rt, out string? readWhy);
            if (raw != null)
            {
                TexKind found = rt == PltResType ? TexKind.Plt : TexKind.Plain;
                j.Kind = found;
                j.Loc = new TexLocation(0, 0, resref, 0, raw.Length, raw.Length, false, rt);
                lock (_lock)
                {
                    if (!CurrentImage(j.Id, j.Revision)) return false;
                    _kind[j.Slot] = found;
                    cxrs_tex_bump_serial(_tbl);
                    SyncTableLocked();
                }
                Decode(j, raw);
                return j.Why == null;
            }
            if (readWhy != null) why ??= readWhy;
        }
        j.Why = why ?? "no DDS, TGA or PLT resource of that name";
        return false;
    }

    private static void FailSync(TexId id, uint rev, string why, bool retry)
    {
        int i = id.Index;
        lock (_lock)
        {
            if (!CurrentImage(id, rev) || (_name[i] != 0 && !_preview[i]) || _state[i] == TexState.Failed)
                return;
            _urg.Queued[i] = false;
        }
        _busyRetry.Attempts[i] = 0;
        Fail(i, why, retry);
    }

    private static void ResetJob(Job j, int i, uint gen, uint rev, string resref, TexKind kind, bool cuts, bool fast, bool urgent)
    {
        j.Slot = i; j.Gen = gen; j.Revision = rev; j.Resref = resref; j.Kind = kind;
        j.Loc = default; j.TxiLoc = default; j.RawLoc = default;
        j.Data = null; j.Chained = false; j.Cuts = cuts; j.Why = null; j.Retry = false; j.AutoRetry = false;
        j.W = j.H = j.Levels = 0; j.Bytes = 0; j.QueueBytes = 0; j.Channels = 0;
        j.Fast = fast; j.Urgent = urgent; j.Tail = false; j.NativeCompressed = false; j.Skipped = false;
        j.Pixels = null; j.FullW = 0; j.Ripple = null;
        j.GridX = 1; j.GridY = 1; j.Cycle = false; j.Fps = 1f; j.DataTexture = false; j.Punchthrough = false; j.Arturo = default;
        j.Compressed = false; j.GenMips = false; j.Clamp = false; j.Nearest = false; j.Mip = true;
        j.Cov = TexCoverage.Unknown; j.CovHoles = 0; j.CovGraded = 0; j.PltLayers = 0; j.CovWhy = null;
        j.Mean = default; j.MeanOk = false;
        j.BumpyShinyTarget = null; j.EnvMap = false;
    }

    private static void Offer(int i, bool fast, bool urgent = false)
    {
        string resref = _resref[i] ?? "";
        uint gen, rev;
        TexKind kind;
        bool cuts;
        lock (_lock)
        {
            gen = _gen[i];
            rev = cxrs_tex_slot_revision(_tbl, i);
            kind = urgent ? _requestedKind[i] : _kind[i];
            cuts = _cuts[i];
        }
        Job j = Rent();
        ResetJob(j, i, gen, rev, resref, kind, cuts, fast, urgent);
        bool isRaw = false;
        // The .txi is its own resource (CResHelper<CResTXI,2022>). Only the in-memory table lookup happens on the
        // game thread; the file/NWSync read and parse run on cx-tex so streaming textures never stall the main loop.
        if (_resStandIn.Read != null)
        {
            string? txi = ReadResourceText(resref, TextFontLoad.ResTxi);
            TxiSampler(i, txi);
            TxiMaterial(i, txi, j);
            j.BumpyShinyTarget = TxiBumpyShinyTarget(txi);
            j.EnvMap = TxiNamesEnvMap(txi);
            isRaw = TxiIsProcedural(j.Arturo, j.GridX, j.GridY);
        }
        else if (TryLocateResource(resref, TextFontLoad.ResTxi, out TexLocation txiLoc, out _))
        {
            j.TxiLoc = txiLoc;
        }
        j.Clamp = _clamp[i]; j.Nearest = _nearest[i]; j.Mip = _mipmap[i];
        uint* resId = stackalloc uint[ResLocate.ResIdWords];
        bool located = LocateFor(resref, j.Kind, isRaw, resId, out j.Loc, out TexKind found, out string? why);
        ResetSourceNote(i, resref, located, in j.Loc, why);
        if (!located)
        {
            Recycle(j);
            lock (_lock)
            {
                _urg.Queued[i] = false;
                if (!urgent) cxrs_tex_set_pend(_tbl, i, PendNone);
            }
            FailSync(TexId.Make(i, gen), rev, why ?? "no resource", retry: false);
            return;
        }
        if (!j.TxiLoc.IsNull && found != TexKind.Plt && j.Loc.ResType != TgaResType)
        {
            if (LocateFor(resref, j.Kind, raw: true, resId, out TexLocation rawLoc, out _, out _) && rawLoc.ResType == TgaResType)
                j.RawLoc = rawLoc;
        }
        // NWSync blobs have no 64 px preview tail (TryTail is skipped to avoid double SQLite+zstd reads), so
        // putting 1,000+ full-res NWSync textures on _inFast blocks LightmapBake.Hold for 8-15 s after charts
        // and lightmaps finish. Route them onto the normal streaming queue so cx-tex still loads them during
        // LoadArea + Hold without stalling the loading screen on distant city textures. Urgent GUI textures bypass this.
        if (!urgent && fast && j.Loc.Kind == KindNwSync)
        {
            fast = false;
            j.Fast = false;
            bool room;
            lock (_gate) room = _pending < MaxPending;
            if (!room)
            {
                Recycle(j);
                lock (_lock)
                {
                    cxrs_tex_set_pend(_tbl, i, PendWaiting);
                    lock (_gate) _waiting.Enqueue(i);
                }
                return;
            }
        }
        // Auto resolved to whatever the resource tables hold, and that is the slot's kind from here on: a PLT
        // takes the pair decode and the shader resolve, anything else the ordinary one. The slot KEY does not
        // carry the kind, so this cannot split one file across two slots.
        j.Kind = found;
        long stamp = j.Loc.Kind == KindLoose ? LooseStamp(j.Loc.Path) : 0;
        lock (_lock)
        {
            _kind[i] = found;
            _src.Loc[i] = j.Loc;
            _src.LooseStamp[i] = stamp;
            _src.Raw[i] = isRaw;
            cxrs_tex_bump_serial(_tbl);
            cxrs_tex_set_pend(_tbl, i, PendFlight);
            SyncTableLocked();
        }
        StartWorker();
        lock (_gate)
        {
            if (urgent) { _urg.Pending++; _urg.In.Enqueue(j); }
            else if (fast) { _fastPending++; _inFast.Enqueue(j); }
            else { _pending++; _in.Enqueue(j); }
            Monitor.Pulse(_gate);
        }
    }

    /// <summary>The sampler words <c>CAurTextureBasic::ParseField</c> @0x5881e0 reads from the texture's own
    /// <c>.txi</c> -- <c>clamp</c> (+200), <c>mipmap</c> (+0xe4), <c>filter</c> (+0xe5) -- which
    /// <c>GLRender::SetTextureParameters</c> @0x5ca180 applies. No <c>.txi</c> keeps the ctor's 0/1/1.</summary>
    private static void TxiSampler(int i, string? txi)
    {
        if (txi == null) return;
        lock (_lock)
        {
            bool clamp = _clamp[i], nearest = _nearest[i], mip = _mipmap[i];
            TxiSamplerWords(txi, ref clamp, ref nearest, ref mip);
            if ((_samplerOverrides[i] & SamplerOverrides.Clamp) == 0) _clamp[i] = clamp;
            if ((_samplerOverrides[i] & SamplerOverrides.Nearest) == 0) _nearest[i] = nearest;
            if ((_samplerOverrides[i] & SamplerOverrides.Mipmap) == 0) _mipmap[i] = mip;
        }
    }

    /// <summary>The sampler words of one <c>.txi</c> text, applied over the state the slot already has: a word
    /// the text does not name leaves its flag where it was, as the engine's ctor defaults do.</summary>
    private static void TxiSamplerWords(string? txi, ref bool clamp, ref bool nearest, ref bool mip)
    {
        if (txi == null) return;
        foreach (string raw in txi.Split('\n'))
        {
            string line = raw.Trim();
            int sp = line.IndexOfAny([' ', '\t']);
            if (sp < 0 || !int.TryParse(line.AsSpan(sp + 1).Trim(), out int v)) continue;
            ReadOnlySpan<char> key = line.AsSpan(0, sp);
            // ponytail: one bool for both axes, so a one-axis clamp (1 or 2) clamps both; per-axis = a bits column.
            if (key.Equals("clamp", StringComparison.OrdinalIgnoreCase)) clamp = (v & 3) != 0;
            else if (key.Equals("filter", StringComparison.OrdinalIgnoreCase)) nearest = v == 0;
            else if (key.Equals("mipmap", StringComparison.OrdinalIgnoreCase)) mip = v != 0;
        }
    }

    /// <summary>Is there a PLT named <paramref name="resref"/>? <c>Material::ReplaceTexturePLT</c> @0x5c7a10's
    /// <c>CExoResMan::Exists(resref, 6)</c> gate: a coloured replace with no PLT changes nothing. Game thread.</summary>
    internal static bool PltExists(string resref)
    {
        Span<byte> name = stackalloc byte[ShaderResource.ResRefBytes + 1];
        TexRegistry.ResRef(resref, name);
        fixed (byte* p = name) return ResLocate.Find(p, PltResType, out _, out _);
    }

    private sealed class TexSourceState
    {
        public readonly TexLocation[] Loc = new TexLocation[MaxSlots];
        public readonly long[] LooseStamp = new long[MaxSlots];
        public readonly bool[] Raw = new bool[MaxSlots];
        public Func<TexId, string, TexKind, bool>? Override;
    }
    private static readonly TexSourceState _src = new();

    /// <summary>Off-device hook for <see cref="SourceChanged"/>; null runs live source checks.</summary>
    internal static Func<TexId, string, TexKind, bool>? SourceChangedOverride
    {
        get => _src.Override;
        set => _src.Override = value;
    }

    private static long LooseStamp(string? path)
    {
        if (string.IsNullOrEmpty(path)) return 0;
        try
        {
            var fi = new FileInfo(path);
            return fi.Exists ? unchecked(fi.LastWriteTimeUtc.Ticks * 397L ^ fi.Length) : 0;
        }
        catch (IOException) { return 0; }
        catch (UnauthorizedAccessException) { return 0; }
    }

    /// <summary>True when two resolved <see cref="TexLocation"/> records name the exact same resource and stamp.</summary>
    internal static bool SameSource(in TexLocation a, long aStamp, in TexLocation b, long bStamp)
        => a.Kind == b.Kind
        && a.TableId == b.TableId
        && a.Offset == b.Offset
        && a.StoredSize == b.StoredSize
        && a.PlainSize == b.PlainSize
        && a.ResType == b.ResType
        && string.Equals(a.Path, b.Path, StringComparison.Ordinal)
        && (a.Kind != KindLoose || aStamp == bStamp);

    /// <summary>True when <paramref name="resref"/> now resolves to a different backing resource than <paramref name="id"/> loaded.</summary>
    internal static bool SourceChanged(TexId id, string resref, TexKind kind)
    {
        if (_src.Override is { } fn) return fn(id, resref, kind);
        if (!Valid(id)) return true;
        if (!ResLocate.Ready) return false;
        TexLocation prev;
        long prevStamp;
        bool prevRaw;
        lock (_lock)
        {
            if (!Valid(id)) return true;
            prev = _src.Loc[id.Index];
            prevStamp = _src.LooseStamp[id.Index];
            prevRaw = _src.Raw[id.Index];
        }
        if (prev.IsNull) return false;
        string? txi = ReadResourceText(resref, TextFontLoad.ResTxi);
        ParseTxi(txi, out _, out _, out int gx, out int gy, out _, out _, out _);
        ParseArturo(txi, out ArturoTxi arturo);
        bool nowRaw = TxiIsProcedural(in arturo, gx, gy);
        if (nowRaw != prevRaw) return true;
        uint* resId = stackalloc uint[ResLocate.ResIdWords];
        if (!LocateFor(resref, kind, raw: nowRaw, resId, out TexLocation now, out _, out _)) return true;
        long nowStamp = now.Kind == KindLoose ? LooseStamp(now.Path) : 0;
        return !SameSource(in prev, prevStamp, in now, nowStamp);
    }

    /// <summary>Where this resref's bytes live, for the kind asked. A PLT slot takes the PLT restype alone --
    /// a PLT and a DDS of the same name are different images and resolving one as the other is how a head
    /// ends up wearing a wall. A DDS/TGA pair goes in the engine's race order, except that
    /// <paramref name="raw"/> puts the TGA first -- <see cref="TxiIsProcedural"/>.</summary>
    private static bool LocateFor(string resref, TexKind kind, bool raw, uint* resId, out TexLocation loc, out TexKind found, out string? why)
    {
        loc = default; why = null; found = TexKind.Plain;
        Span<byte> name = stackalloc byte[ShaderResource.ResRefBytes + 1];
        TexRegistry.ResRef(resref, name);
        Span<ushort> types = stackalloc ushort[3];
        int nTypes;
        fixed (byte* p = name)
        {
            if (kind == TexKind.Plt) { types[0] = PltResType; nTypes = 1; }
            else
            {
                bool tga = raw || TexLoad.Winner(p, out _, out _) == TgaResType;
                types[0] = tga ? TgaResType : DdsResType; types[1] = tga ? DdsResType : TgaResType; types[2] = PltResType;
                nTypes = kind == TexKind.Plain ? 2 : 3;
            }
            for (int t = 0; t < nTypes; t++)
            {
                ushort rt = types[t];
                if (!ResLocate.Find(p, rt, out IntPtr table, out IntPtr entry)) continue;
                if (ResLocate.Locate(table, entry, resId, out loc, out string? w, out ResLocate.Source src, allowResident: true))
                { found = rt == PltResType ? TexKind.Plt : TexKind.Plain; return true; }
                why ??= w ?? $"restype {rt} is {src}";
            }
        }
        why ??= kind switch
        {
            TexKind.Plt => "no PLT resource of that name",
            TexKind.Plain => "no DDS or TGA resource of that name",
            _ => "no DDS, TGA or PLT resource of that name",
        };
        return false;
    }

    /// <summary>The <c>texreset:</c> note, once per reload a server's override reset caused: the file the name
    /// reads NOW -- the key entry's own resref (the override's target when one is set), its restype and the
    /// container that won -- or that nothing answers to it. The reset line names only what was reset, and a
    /// <c>texcov:</c> line only the decode, so without this a log cannot say which file an override put on a
    /// part. Game thread.</summary>
    private static void ResetSourceNote(int i, string resref, bool located, in TexLocation loc, string? why)
    {
        lock (_lock)
        {
            if (!_resetSource[i]) return;
            _resetSource[i] = false;
        }
        if (_log == null) return;
        if (!located) { _log.Info($"texreset: \"{resref}\" now reads nothing -- {why ?? "no resource"}"); return; }
        string target = resref;
        Span<byte> name = stackalloc byte[ShaderResource.ResRefBytes + 1];
        TexRegistry.ResRef(resref, name);
        fixed (byte* p = name)
            if (ResLocate.Find(p, loc.ResType, out _, out IntPtr entry))
            {
                Span<byte> r = new CX.Engine.CKeyTableEntry(entry).ResRef;
                int n = r.IndexOf((byte)0);
                target = System.Text.Encoding.ASCII.GetString(n < 0 ? r : r[..n]);
            }
        string container = loc.Kind switch
        {
            KindBif => "BIF",
            KindErf => "hak/erf",
            KindLoose => "directory",
            KindNwSync => "NWSync",
            _ => $"kind {loc.Kind}",
        };
        string where = loc.Kind == KindNwSync ? container : $"{container} {loc.Path}";
        string alias = string.Equals(target, resref, StringComparison.OrdinalIgnoreCase) ? "its own file" : $"OVERRIDE -> \"{target}\"";
        _log.Info($"texreset: \"{resref}\" now reads {alias}, restype {loc.ResType}, from {where}");
    }

    private static Job Rent()
    {
        lock (_gate) if (_pool.Count > 0) return _pool.Pop();
        return new Job();
    }

    private static void Recycle(Job j)
    {
        j.Revision = 0;
        j.QueueBytes = 0;
        j.Why = null;
        j.CovWhy = null;
        j.BumpyShinyTarget = null;
        j.Pixels = null;
        j.Ripple = null;
        j.Retry = false;
        j.AutoRetry = false;
        j.Urgent = false;
        j.Skipped = false;
        if (j.Data != null)
        {
            if (j.Tail || j.NativeCompressed) NativeMemory.Free(j.Data);
            else if (j.Kind == TexKind.Plain && j.Compressed) DdsReader.FreePrepared(j.Data);
            else NativeMemory.Free(j.Data);
            j.Data = null;
        }
        j.NativeCompressed = false;
        lock (_gate) _pool.Push(j);
    }

    /// <summary>Decode workers: half of the cores, 2..8. Each keeps its own file handles, scratch and NWSync
    /// connection, and nothing else a worker touches is shared.</summary>
    private static int Workers => Math.Clamp(Environment.ProcessorCount / 2, 2, 8);

    private static void StartWorker()
    {
        if (_worker) return;
        _worker = true;
        for (int w = 0; w < Workers; w++)
            new Thread(static () =>
            {
                while (true)
                {
                    Job j;
                    lock (_gate)
                    {
                        while (true)
                        {
                            bool hold = LightmapBake.Hold;
                            long fastCap = hold ? HoldOutFastByteCap : OutFastByteCap;
                            long fullCap = hold ? HoldOutByteCap : OutByteCap;
                            if (_urg.In.Count > 0) { j = _urg.In.Dequeue(); break; }
                            bool canFast = _inFast.Count > 0 && _outFastState.Bytes < fastCap;
                            bool canFull = _in.Count > 0 && _outState.Bytes < fullCap;
                            if (canFast) { j = _inFast.Dequeue(); break; }
                            if (canFull) { j = _in.Dequeue(); break; }
                            Monitor.Wait(_gate);
                        }
                    }
                    try { Work(j); }
                    catch (Exception e) { j.Why = $"{e.GetType().Name}: {e.Message}"; }
                    long qBytes = QueueCharge(j);
                    j.QueueBytes = qBytes;
                    lock (_gate)
                    {
                        if (j.Urgent) { _urg.Out.Enqueue(j); _urg.OutBytes += qBytes; }
                        else if (j.Fast) { _outFast.Enqueue(j); _outFastState.Bytes += qBytes; }
                        else { _out.Enqueue(j); _outState.Bytes += qBytes; }
                    }
                }
            }) { IsBackground = true, Priority = ThreadPriority.BelowNormal, Name = w == 0 ? "cx-tex" : $"cx-tex-{w}" }.Start();
    }

    /// <summary>Total CPU bytes held by a queued <see cref="Job"/> (native <see cref="Job.Data"/> plus any managed
    /// <see cref="Job.Pixels"/> sheet or <see cref="Job.Ripple"/> buffers). Used for output-queue backpressure so a
    /// cut grid whose <see cref="Job.Bytes"/> shrinks to one cell for GPU upload throttling still charges its full
    /// retained buffers.</summary>
    private static long QueueCharge(Job j)
    {
        long nativeBytes = j.Data != null
            ? (j.FullW > 0 && j.Pixels != null ? j.Pixels.LongLength : j.Bytes)
            : 0;
        long managedBytes = (j.Pixels?.LongLength ?? 0)
            + (j.Ripple != null ? (long)j.Ripple.Src.Length + j.Ripple.Out.Length : 0);
        return Math.Max(j.Bytes, nativeBytes + managedBytes);
    }

    /// <summary>The worker: read and decode. No GL, no engine memory -- everything it reads was copied for it
    /// at the offer, so nothing it holds can outlive a table the engine rebuilt. NWSync (kind 5) carries no
    /// container path -- its <see cref="TexLocation.Path"/> is the bare resref -- so it is read through
    /// <see cref="NwSyncReader"/> and not through a file handle.</summary>
    private static void Work(Job j)
    {
        lock (_lock)
        {
            if (!CurrentImage(j.Id, j.Revision) || (_name[j.Slot] != 0 && !_preview[j.Slot]))
            { j.Skipped = true; return; }
        }
        bool bg = !j.Urgent && !LightmapBake.Hold;
        if (!j.TxiLoc.IsNull && !ApplyWorkerTxi(j, bg)) return;
        if (j.Loc.Kind == KindNwSync) { NwSyncWork(j, bg); return; }
        if (bg) NwSyncReader.WaitBackgroundIo(acquirePermit: false);
        Handles handles = _handles ??= new Handles();
        if (j.Fast && !j.Urgent && j.Kind != TexKind.Plt && j.Loc.ResType == DdsResType && j.GridX * j.GridY <= 1
            && handles.ReadPreview(j.Loc, PreviewSide, out ReadOnlySpan<byte> window, out DdsReader.Info layout, out int origin)
            && CopyTail(j, window, layout, origin))
            return;
        if (!handles.Read(j.Loc, out ReadOnlySpan<byte> raw, out string? why)) { j.Why = why ?? "the read failed"; return; }
        Decode(j, raw);
    }

    /// <summary>WORKER: read and apply the texture's <c>.txi</c> off the game thread before decoding the pixels.
    /// Returns false when a transient NWSync lock aborts the job for retry.</summary>
    private static bool ApplyWorkerTxi(Job j, bool background)
    {
        string? txi = null;
        if (j.TxiLoc.Kind == KindNwSync)
        {
            if (NwSyncReader.Armed)
            {
                Span<byte> name = stackalloc byte[j.TxiLoc.Path.Length];
                System.Text.Encoding.ASCII.GetBytes(j.TxiLoc.Path, name);
                if (NwSyncReader.TryRead(name, j.TxiLoc.ResType, out byte* blob, out int size, out NwSyncReader.ReadStatus st, background: background))
                {
                    try { txi = System.Text.Encoding.ASCII.GetString(blob, size); }
                    finally { NativeMemory.Free(blob); }
                }
                else if (st is NwSyncReader.ReadStatus.Busy or NwSyncReader.ReadStatus.Closed)
                {
                    j.Why = st == NwSyncReader.ReadStatus.Busy
                        ? "NWSync store was locked reading .txi (SQLITE_BUSY)"
                        : "NWSync store was transiently closed reading .txi";
                    j.Retry = true;
                    j.AutoRetry = true;
                    return false;
                }
            }
        }
        else
        {
            if (background) NwSyncReader.WaitBackgroundIo(acquirePermit: false);
            if ((_handles ??= new Handles()).Read(j.TxiLoc, out ReadOnlySpan<byte> raw, out _))
                txi = System.Text.Encoding.ASCII.GetString(raw);
        }
        if (txi == null) return true;
        ApplyWorkerTxiText(j, txi);
        return true;
    }

    /// <summary>Parse <paramref name="txi"/> and apply its sampler/material words to <paramref name="j"/>'s slot
    /// only if the slot still holds the same image revision (guards against slot recycle or override reset).</summary>
    private static void ApplyWorkerTxiText(Job j, string txi)
    {
        ParseTxi(txi, out byte blend, out bool decal, out j.GridX, out j.GridY, out j.Cycle, out j.Fps, out j.DataTexture);
        j.Punchthrough = blend == TxiBlendPunchthrough;
        ParseArturo(txi, out j.Arturo);
        j.BumpyShinyTarget = TxiBumpyShinyTarget(txi);
        j.EnvMap = TxiNamesEnvMap(txi);
        bool isRaw = TxiIsProcedural(j.Arturo, j.GridX, j.GridY);
        int i = j.Slot;
        lock (_lock)
        {
            if (!CurrentImage(j.Id, j.Revision) || (_name[i] != 0 && !_preview[i])) return;
            bool clamp = _clamp[i], nearest = _nearest[i], mip = _mipmap[i];
            TxiSamplerWords(txi, ref clamp, ref nearest, ref mip);
            if ((_samplerOverrides[i] & SamplerOverrides.Clamp) == 0) _clamp[i] = clamp;
            if ((_samplerOverrides[i] & SamplerOverrides.Nearest) == 0) _nearest[i] = nearest;
            if ((_samplerOverrides[i] & SamplerOverrides.Mipmap) == 0) _mipmap[i] = mip;
            if (_txiBlend[i] != blend || _txiDecal[i] != decal)
            {
                _txiBlend[i] = blend;
                _txiDecal[i] = decal;
                CoverageSerial++;
                BumpSerialLocked();
            }
            j.Clamp = _clamp[i];
            j.Nearest = _nearest[i];
            j.Mip = _mipmap[i];
            if (isRaw && !j.RawLoc.IsNull)
            {
                j.Loc = j.RawLoc;
                _src.Loc[i] = j.Loc;
                _src.Raw[i] = true;
                if (j.Loc.Kind == KindLoose) _src.LooseStamp[i] = LooseStamp(j.Loc.Path);
            }
        }
    }

    /// <summary>The NWSync read: <see cref="NwSyncReader"/> hands over a decompressed blob this thread owns,
    /// so the decode runs inside the lifetime and the blob is freed on every path out.</summary>
    private static void NwSyncWork(Job j, bool background)
    {
        if (!NwSyncReader.Armed) { j.Why = "NWSync is not armed, and the location has no container path"; return; }
        Span<byte> name = stackalloc byte[j.Loc.Path.Length];
        System.Text.Encoding.ASCII.GetBytes(j.Loc.Path, name);
        if (!NwSyncReader.TryRead(name, j.Loc.ResType, out byte* data, out int size, out NwSyncReader.ReadStatus st, background: background))
        {
            if (st is NwSyncReader.ReadStatus.Busy or NwSyncReader.ReadStatus.Closed)
            {
                j.Why = st == NwSyncReader.ReadStatus.Busy
                    ? "NWSync store was locked (SQLITE_BUSY)"
                    : "NWSync store was transiently closed";
                j.Retry = true;
                j.AutoRetry = true;
            }
            else
            {
                j.Why = "NWSync has no row for it (counted on the nwsync note)";
            }
            return;
        }
        try { Decode(j, new ReadOnlySpan<byte>(data, size)); }
        finally { NativeMemory.Free(data); }
    }

    /// <summary>Decode the bytes the read produced, whichever container they came from.</summary>
    private static void Decode(Job j, ReadOnlySpan<byte> raw)
    {
        // Never slice a preview tail for NWSync: SQLite + zstd already read and decompressed the entire file,
        // so discarding mip 0..N-1 forces a second SQLite fetch + zstd decompress after entering the area.
        if (j.Fast && j.Kind != TexKind.Plt && j.Loc.ResType != TgaResType && j.Loc.Kind != KindNwSync && j.GridX * j.GridY <= 1 && TryTail(j, raw)) return;
        if (j.Kind == TexKind.Plt)
        {
            byte* rg = PltImage.Decode(raw, out int w, out int h, out int levels, out int layerMask, out string? pw);
            if (rg == null) { j.Why = pw ?? "not a PLT"; return; }
            j.Data = rg; j.W = w; j.H = h; j.Levels = levels;
            j.PltLayers = (ushort)layerMask;
            j.GlFmt = EngineTokens.RG8;
            j.Compressed = false; j.GenMips = false;
            j.Bytes = PltImage.ChainBytes(w, h, levels);
            // A PLT carries no alpha of its own: the composite's alpha is the PALETTE texel's (ImageDecode
            // @0x4b6580 and fs_pltgen.shd copy the palette RGBA whole), and that channel is NOT coverage --
            // it is the engine's REFLECTIVITY mask (#121: fEnvMapLevel = 1 - alpha). The shipped palettes say
            // so outright: along pal_armor01's row 44 the alpha ramps DOWN from 219 to 40 as the intensity
            // rises, and measured on the stock male body 33% of pmh0_chest004's texels and 62% of
            // pmh0_legr015's resolve at or under the 0.2 discard -- Cutout punched a third of the armour away.
            // Vanilla does not test it: every PLT-wearing appearance (MODELTYPE P, all 23 rows) names an
            // ENVMAP, which gives its gob an env map, which makes Material::GetIsOpaque @0x4c6190 answer
            // opaque without asking the texture -- so the part draws in the dynamic OPAQUE bucket, where
            // Scene::RenderDynamicGeometry @0x46df80 leaves state 1 off and fAlphaDiscardValue is -1
            // (GLRender::SetUniforms @0x4ccbf0). Turn creature env mapping off and the engine bakes the same
            // reading in: ImageFillAlpha @0x4b8c30 writes rgb = mix(envGrey, rgb, a) and then a = 255.
            // Opaque is that verdict. (The sheen itself still waits on an env map -- DrawRecipe's ponytail marker.)
            // ...on an env-mapped gob. A gob the game gives NO env map (a cloakmodel.2da row whose ENVMAP is
            // ****, CNWCCreatureAppearance::CreateCloak @0x736c90) is asked HasAlpha, which a PLT always answers
            // yes, so there the palette alpha is coverage; that is per instance (and per colour: a graded row
            // blends), so AlloyRenderer.DbClsOf says it.
            j.Cov = TexCoverage.Opaque;
            j.CovHoles = 0; j.CovGraded = 0;
            j.CovWhy = "PLT -> Opaque where its gob is env-mapped (palette alpha = reflectivity); a cutout on the "
                     + "palette alpha where it is not, blended where it wears a graded colour";
            return;
        }
        if (j.Loc.ResType == TgaResType)
        {
            byte* px = RasterReader.PrepareTga(raw, out RasterReader.Raster r, out string? tw);
            if (px == null) { j.Why = tw ?? "the TGA was refused"; return; }
            j.Data = px; j.W = r.W; j.H = r.H; j.Levels = Levels(r.W, r.H); j.Channels = r.Px;
            j.GlFmt = r.Px switch { 1 => EngineTokens.R8, 3 => EngineTokens.RGB8, _ => EngineTokens.RGBA8 };
            j.Compressed = false; j.GenMips = true;
            j.Bytes = r.Bytes;
            ReadOnlySpan<byte> sheet = new(px, r.Bytes);
            if (j.DataTexture) DataVerdict(j, "TGA");
            else
            {
                j.Cov = TexCoverageOf.OfRasterStats(sheet, r.W, r.H, r.Px, out j.CovHoles, out j.CovGraded);
                j.CovWhy = TexCoverageOf.Why($"TGA, {r.Px} channel(s)", j.Cov);
            }
            j.MeanOk = TexScan.MeanOfRaster(px, r.W, r.H, r.Px, out j.Mean);
            if (j.Cuts && !j.EnvMap && !j.DataTexture && r.Px == 4 && j.GridX * j.GridY <= 1 && MipChain.RasterNative(sheet, r.W, r.H, out long chainBytes, forceCoverage: j.Punchthrough) is var built && built != null)
            {
                NativeMemory.Free(px);
                j.Data = px = built; j.Chained = true; j.Bytes = chainBytes;
            }
            CutGrid(j);
            // Widen 3-channel non-grid TGAs to RGBA8 on the worker thread so the main thread uploads directly
            // without a managed LOH allocation or scalar Pack() loop.
            if (!j.Chained && j.FullW == 0 && j.Channels == 3)
            {
                int pixels = j.W * j.H;
                int rgbaBytes = pixels * 4;
                var rgba = new NativeBuffer<byte>();
                if (rgba.Take(rgbaBytes))
                {
                    Span<byte> dst = rgba.Span;
                    for (int p = 0; p < pixels; p++)
                    {
                        int si = p * 3, di = p * 4;
                        dst[di] = sheet[si];
                        dst[di + 1] = sheet[si + 1];
                        dst[di + 2] = sheet[si + 2];
                        dst[di + 3] = 255;
                    }
                    NativeMemory.Free(j.Data);
                    j.Data = rgba.Pointer;
                    j.Channels = 4;
                    j.GlFmt = EngineTokens.RGBA8;
                    j.Bytes = rgbaBytes;
                    sheet = rgba.Span;
                }
            }
            HoldRipple(j);
            // Generate standard 2x2 box-filtered mip chains on the worker thread for static TGAs so the bracket
            // uploads all levels directly over the async transfer queue without inline graphics BlitMips stalls.
            if (!j.Chained && j.GenMips && j.Mip && j.Levels > 1 && j.FullW == 0 && j.Ripple == null && j.Channels is 1 or 4)
            {
                byte* boxChain = MipChain.BoxChainNative(sheet, j.W, j.H, j.Channels, out long boxBytes);
                if (boxChain != null)
                {
                    NativeMemory.Free(j.Data);
                    j.Data = boxChain;
                    j.Chained = true;
                    j.GenMips = false;
                    j.Bytes = boxBytes;
                }
            }
            TryEncodeTgaBcn(j);
            return;
        }
        if (TryCapCompanionDds(j, raw)) return;
        byte* chain = DdsReader.Prepare(raw, out DdsReader.Info info, out string? dw);
        if (chain == null) { j.Why = dw ?? "the DDS was refused"; return; }
        if (info.Faces != 1) { DdsReader.FreePrepared(chain); j.Why = $"{info.Faces} faces -- a cube map is not a registry texture"; return; }
        uint fmt = DdsReader.GlFormat(info.Format);
        if (fmt == 0) { DdsReader.FreePrepared(chain); j.Why = $"{info.Format} has no GL internal format"; return; }
        // Present, not Levels: CopyChain pads mips it cannot rebuild with one corner block, which a minified quad samples.
        j.Data = chain; j.W = info.W; j.H = info.H; j.Levels = info.Present;
        j.Channels = info.Channels; j.GlFmt = fmt; j.Compressed = true; j.GenMips = false;
        j.Bytes = info.ChainBytes;
        Span<byte> stored = new(chain, checked((int)info.ChainBytes));
        if (j.DataTexture) DataVerdict(j, $"DDS {info.Format}");
        else
        {
            byte[] sc = _covScratch ?? Array.Empty<byte>();
            j.Cov = TexCoverageOf.OfBcnStats(stored[..DdsReader.LevelSize(info.W, info.H, info.Channels)],
                                             info.W, info.H, info.Format, ref sc, out j.CovHoles, out j.CovGraded);
            j.CovWhy = TexCoverageOf.Why($"DDS {info.Format}, {info.Channels} channel(s)", j.Cov);
            _covScratch = sc;
        }
        if (info.Format is DdsReader.Fmt.Bc1 or DdsReader.Fmt.Bc3)
            j.MeanOk = TexScan.MeanOfDxt(chain, info.W, info.H, info.Format == DdsReader.Fmt.Bc3, out j.Mean);
        if (j.Cuts && !j.EnvMap && !j.DataTexture) MipChain.Dds(stored, info.W, info.H, info.Present, info.Format, forceCoverage: j.Punchthrough);
    }

    /// <summary>Minimum TGA dimension eligible for worker-thread BC1/BC3 transcode.</summary>
    private const int TgaBcnMinSide = 64;

    /// <summary>Maximum dimension for PBR companion DDS maps (<c>_n</c>/<c>_s</c>/<c>_r</c>/<c>_h</c>/<c>_ao</c>,
    /// BC4/BC5, or <c>data 1</c>) when the file carries mips below level 0.</summary>
    private const int CompanionMaxSide = 1024;

    /// <summary>Encode a static, mipped RGBA8 TGA chain to BC1/BC3 on the worker thread using
    /// <see cref="BcnEncode.EncodeLevel"/> so it uploads compressed over the async transfer lane.</summary>
    private static void TryEncodeTgaBcn(Job j)
    {
        if (!Renderer.Bcn.Boot || j.DataTexture || !j.Chained || !j.Mip || j.Urgent || j.Nearest) return;
        if (j.FullW != 0 || j.Ripple != null || j.Pixels != null || j.Channels != 4) return;
        if (j.W < TgaBcnMinSide || j.H < TgaBcnMinSide || (j.W & 3) != 0 || (j.H & 3) != 0) return;
        if (j.Resref.EndsWith("_n", StringComparison.OrdinalIgnoreCase)) return;
        bool bc3 = j.Cov != TexCoverage.Opaque || j.EnvMap;
        long total = 0;
        for (int l = 0, w = j.W, h = j.H; l < j.Levels; l++, w = Math.Max(1, w >> 1), h = Math.Max(1, h >> 1))
            total += BcnEncode.LevelSize(w, h, bc3);
        if (total <= 0 || total > int.MaxValue) return;
        var dst = new NativeBuffer<byte>();
        if (!dst.Take(checked((int)total))) return;
        long srcOff = 0, dstOff = 0;
        Span<byte> dstSpan = dst.Span;
        for (int l = 0, w = j.W, h = j.H; l < j.Levels; l++, w = Math.Max(1, w >> 1), h = Math.Max(1, h >> 1))
        {
            int srcSz = w * h * 4;
            int dstSz = BcnEncode.LevelSize(w, h, bc3);
            BcnEncode.EncodeLevel(Level(j, srcOff, srcSz), w, h, bc3, dstSpan.Slice((int)dstOff, dstSz));
            srcOff += srcSz;
            dstOff += dstSz;
        }
        NativeMemory.Free(j.Data);
        j.Data = dst.Pointer;
        j.NativeCompressed = true;
        j.Compressed = true;
        j.Chained = false;
        j.GenMips = false;
        j.Channels = bc3 ? 4 : 3;
        j.GlFmt = DdsReader.GlFormat(bc3 ? DdsReader.Fmt.Bc3 : DdsReader.Fmt.Bc1);
        j.Bytes = total;
    }

    private static bool IsPbrCompanion(Job j, DdsReader.Fmt fmt)
    {
        if (j.DataTexture) return true;
        if (fmt is DdsReader.Fmt.Bc4 or DdsReader.Fmt.Bc4S or DdsReader.Fmt.Bc5 or DdsReader.Fmt.Bc5S) return true;
        string r = j.Resref;
        if (string.IsNullOrEmpty(r)) return false;
        return r.EndsWith("_n", StringComparison.OrdinalIgnoreCase)
            || r.EndsWith("_s", StringComparison.OrdinalIgnoreCase)
            || r.EndsWith("_r", StringComparison.OrdinalIgnoreCase)
            || r.EndsWith("_h", StringComparison.OrdinalIgnoreCase)
            || r.EndsWith("_ao", StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>Slice oversized (&gt;1024px) PBR companion DDS maps down to their first mip &lt;= 1024px, reusing the
    /// preview-tail mip math so 2048² normal/spec/rough maps drop 4x in VRAM.</summary>
    private static bool TryCapCompanionDds(Job j, ReadOnlySpan<byte> raw)
    {
        if (!DdsReader.Parse(raw, out DdsReader.Info info, out _) || info.Faces != 1 || info.Present <= 1) return false;
        if (Math.Max(info.W, info.H) <= CompanionMaxSide || !IsPbrCompanion(j, info.Format)) return false;
        uint fmt = DdsReader.GlFormat(info.Format);
        if (fmt == 0 || !SliceLevel(info.W, info.H, info.Channels, CompanionMaxSide, out int first, out int w0, out int h0, out long skip)) return false;
        if (first <= 0 || first >= info.Present) return false;
        int levels = info.Present - first;
        long bytes = 0;
        for (int l = 0, w = w0, h = h0; l < levels; l++, w = Math.Max(1, w >> 1), h = Math.Max(1, h >> 1))
            bytes += DdsReader.LevelSize(w, h, info.Channels);
        long start = info.DataOffset + skip;
        if (start < 0 || bytes <= 0 || bytes > int.MaxValue || start > raw.Length - bytes) return false;
        var dst = new NativeBuffer<byte>();
        if (!dst.Take((int)bytes)) return false;
        raw.Slice((int)start, (int)bytes).CopyTo(dst.Span);
        j.Data = dst.Pointer;
        j.NativeCompressed = true;
        j.W = w0; j.H = h0; j.Levels = levels;
        j.Channels = info.Channels; j.GlFmt = fmt; j.Compressed = true; j.GenMips = false;
        j.Bytes = bytes;
        if (j.DataTexture) DataVerdict(j, $"DDS {info.Format} capped {w0}x{h0}");
        else
        {
            byte[] sc = _covScratch ?? Array.Empty<byte>();
            j.Cov = TexCoverageOf.OfBcnStats(dst.Span[..DdsReader.LevelSize(w0, h0, info.Channels)],
                                             w0, h0, info.Format, ref sc, out j.CovHoles, out j.CovGraded);
            j.CovWhy = TexCoverageOf.Why($"DDS {info.Format} companion {w0}x{h0}", j.Cov);
            _covScratch = sc;
        }
        if (info.Format is DdsReader.Fmt.Bc1 or DdsReader.Fmt.Bc3)
            j.MeanOk = TexScan.MeanOfDxt(j.Data, w0, h0, info.Format == DdsReader.Fmt.Bc3, out j.Mean);
        return true;
    }

    /// <summary>A data texture's coverage, answered without a scan: its alpha holds values, so nothing in it cuts.</summary>
    private static void DataVerdict(Job j, string container)
    {
        j.Cov = TexCoverage.Opaque;
        j.CovHoles = 0; j.CovGraded = 0;
        j.CovWhy = $"{container} marked data by its .txi -> Opaque, unscanned (its bytes go up as stored)";
    }

    /// <summary>The fast pass's preview: the DDS's own mips from the first one at or under <see cref="PreviewSide"/>
    /// down, copied straight out of the file -- no full-chain copy, no full-size coverage scan, which are most of a
    /// decode. False (the fast job then decodes the whole texture) for one that is already that small, one whose
    /// tail the file does not carry, or anything the full decode would refuse and name.</summary>
    private static bool TryTail(Job j, ReadOnlySpan<byte> raw)
    {
        if (!DdsReader.Parse(raw, out DdsReader.Info info, out _) || info.Faces != 1) return false;
        return CopyTail(j, raw, info, 0);
    }

    /// <summary>Same alpha decision, levels and texture bytes for whole and partial reads.
    /// <paramref name="origin"/> is a byte offset within the DDS, never within its containing archive.</summary>
    private static bool CopyTail(Job j, ReadOnlySpan<byte> raw, DdsReader.Info info, int origin)
    {
        uint fmt = DdsReader.GlFormat(info.Format);
        if (fmt == 0 || !TailLevel(info.W, info.H, info.Channels, out int first, out int w0, out int h0, out long skip)) return false;
        if (first >= info.Present) return false;
        int levels = info.Present - first;
        long bytes = 0;
        for (int l = 0, w = w0, h = h0; l < levels; l++, w = Math.Max(1, w >> 1), h = Math.Max(1, h >> 1))
            bytes += DdsReader.LevelSize(w, h, info.Channels);
        long start = info.DataOffset + skip - origin;
        if (start < 0 || bytes <= 0 || start > raw.Length - bytes) return false;
        byte* data = (byte*)NativeMemory.Alloc((nuint)bytes);
        raw.Slice((int)start, (int)bytes).CopyTo(new Span<byte>(data, (int)bytes));
        j.Data = data; j.Tail = true; j.W = w0; j.H = h0; j.Levels = levels;
        j.Channels = info.Channels; j.GlFmt = fmt; j.Compressed = true; j.GenMips = false; j.Bytes = bytes;
        byte[] sc = _covScratch ?? Array.Empty<byte>();
        j.Cov = TexCoverageOf.OfBcnStats(new ReadOnlySpan<byte>(data, DdsReader.LevelSize(w0, h0, info.Channels)),
                                         w0, h0, info.Format, ref sc, out j.CovHoles, out j.CovGraded);
        j.CovWhy = TexCoverageOf.Why($"DDS {info.Format} preview mip {w0}x{h0}", j.Cov);
        _covScratch = sc;
        return true;
    }

    /// <summary>Where a <paramref name="w"/>x<paramref name="h"/> chain's preview starts: the level index, its size,
    /// and the bytes of the levels above it. False when level 0 is already within <see cref="PreviewSide"/>.</summary>
    internal static bool TailLevel(int w, int h, int channels, out int level, out int lw, out int lh, out long skip)
        => SliceLevel(w, h, channels, PreviewSide, out level, out lw, out lh, out skip);

    /// <summary>First mip level of a <paramref name="w"/>x<paramref name="h"/> chain whose largest side fits within
    /// <paramref name="maxSide"/>, plus its dimensions and the byte offset of skipped higher mips.</summary>
    internal static bool SliceLevel(int w, int h, int channels, int maxSide, out int level, out int lw, out int lh, out long skip)
    {
        level = 0; lw = w; lh = h; skip = 0;
        if (Math.Max(w, h) <= maxSide) return false;
        while (Math.Max(lw, lh) > maxSide)
        {
            skip += DdsReader.LevelSize(lw, lh, channels);
            lw = Math.Max(1, lw >> 1); lh = Math.Max(1, lh >> 1); level++;
        }
        return true;
    }

    /// <summary>A self-check's read of one resource: its bytes, or null with <paramref name="why"/> set when it
    /// exists and cannot be read (null <paramref name="why"/>: no such resource), as <see cref="ReadResourceBytes"/> answers.</summary>
    internal delegate byte[]? StandInRead(string resref, ushort resType, out string? why);

    /// <summary>A self-check's stand-in for the engine's resource tables.</summary>
    private sealed class ResourceStandInState { public StandInRead? Read; }
    private static ResourceStandInState _resStandIn = new();

    /// <summary>Answers every resource read while set: a self-check's own files by name and type, with no engine.
    /// Null in a session.</summary>
    internal static StandInRead? ResourceStandIn
    {
        get => _resStandIn.Read;
        set { _resStandIn.Read = value; _cubeCache.ByName.Clear(); }
    }

    /// <summary>In-memory resource table lookup for a small text resource (<c>.txi</c>), without reading its bytes.</summary>
    private static bool TryLocateResource(string resref, ushort resType, out TexLocation loc, out string? why)
    {
        loc = default;
        why = null;
        if (!ResLocate.Ready && !ResLocate.Attach(out why)) return false;
        Span<byte> name = stackalloc byte[ShaderResource.ResRefBytes + 1];
        ResRef(resref, name);
        uint* resId = stackalloc uint[ResLocate.ResIdWords];
        fixed (byte* p = name)
        {
            if (!ResLocate.Find(p, resType, out IntPtr table, out IntPtr entry)) return false;
            if (!ResLocate.Locate(table, entry, resId, out loc, out why, out _, allowResident: true))
            {
                why ??= "cannot locate";
                return false;
            }
            return true;
        }
    }

    /// <summary>One small text resource (a <c>.txi</c>), read through the same location record and file
    /// handles a texture is. Game thread -- it reads the engine's resource tables -- and cold: the caller
    /// caches by name. Null when there is no such resource, which the caller reports.</summary>
    internal static string? ReadResourceText(string resref, ushort resType)
        => ReadResourceBytes(resref, resType, out _) is byte[] b ? System.Text.Encoding.ASCII.GetString(b) : null;

    /// <summary>The bytes behind <see cref="ReadResourceText"/>, from a BIF, a hak, a loose file or NWSync; null
    /// with <paramref name="why"/> set when there is none or it cannot be read (null <paramref name="why"/>: no
    /// such resource). Game thread, cold.</summary>
    internal static byte[]? ReadResourceBytes(string resref, ushort resType, out string? why)
    {
        why = null;
        if (_resStandIn.Read is { } stand) return stand(resref, resType, out why);
        if (!TryLocateResource(resref, resType, out TexLocation loc, out why)) return null;
        if (loc.Kind == KindNwSync)
        {
            if (!NwSyncReader.Armed) { why = "the NWSync reader is not armed"; return null; }
            Span<byte> res = stackalloc byte[loc.Path.Length];
            System.Text.Encoding.ASCII.GetBytes(loc.Path, res);
            if (!NwSyncReader.TryRead(res, loc.ResType, out byte* blob, out int size)) { why = "NWSync read failed"; return null; }
            try { return new ReadOnlySpan<byte>(blob, size).ToArray(); }
            finally { NativeMemory.Free(blob); }
        }
        // Reuse a per-thread Handles set (registered so it closes on module edge) rather than opening/closing
        // a fresh OS file handle on every .txi/.lod/.mtr/.shd lookup during LoadArea.
        NwSyncReader.BeginForeground();
        try
        {
            Handles h = _handles ??= new Handles();
            if (!h.Read(loc, out ReadOnlySpan<byte> raw, out why)) return null;
            return raw.ToArray();
        }
        finally { NwSyncReader.EndForeground(); }
    }

    /// <summary>Levels of the geometric chain down to 1x1.</summary>
    internal static int Levels(int w, int h)
    {
        int n = 1;
        while (w > 1 || h > 1) { w = Math.Max(1, w >> 1); h = Math.Max(1, h >> 1); n++; }
        return n;
    }

    // ---- the frame's deferred work ----

    // The first job in each lane used to bypass the shared time and byte limits.
    // Yield a world lane once, never an urgent UI job or the only pending upload.
    private static bool YieldUpload(bool hold, bool yielded, bool prior, long remaining, long size,
                                    long elapsed, long budget)
        => !hold && !yielded && prior && (elapsed >= budget || size > remaining);

    /// <summary>The frame's own point: delete what retired, upload what the worker finished and mint its
    /// handle. Nothing else mints a bindless handle, and nothing else here touches the table or the engine:
    /// the result goes to <see cref="_landed"/> for <see cref="Tick"/> to file.</summary>
    internal static void Drain()
    {
        // FIRST, ahead of the deletes: a record still holding a dead handle must stop before anything here
        // can be followed by a draw. The colour frame runs this before it binds a target, so this is the
        // frame's earliest point at which the renderer's tables may be touched.
        // Only names queued BEFORE the handle drain: a name's handle is queued ahead of it, so each of these
        // has gone non-resident before its delete.
        long drainStart = System.Diagnostics.Stopwatch.GetTimestamp();
        int graves;
        lock (_lock) graves = _graveyard.Count;
        ZeroDyingHandles();
        for (; graves > 0; graves--)
        {
            uint dead;
            lock (_lock) { if (_graveyard.Count == 0) break; dead = _graveyard.Dequeue(); }
            // The handle went non-resident above, but the frames in flight were submitted holding it.
            VkTextures.Forget(dead);
        }
        bool hold = LightmapBake.Hold;
        CX.Graphics.Rhi.VkBackend? vk = VkTextures.Device(_log);
        PollAsyncUploads(vk);
        bool useAsync = !hold && vk != null && vk.HasTransfer;
        int urgentCap = hold ? 256 : UrgentUploadsPerFrame;
        long urgentByteCap = hold ? 128L << 20 : UrgentBytesPerFrame;
        int fastCap = hold ? 256 : FastUploadsPerFrame;
        long fastByteCap = hold ? 128L << 20 : FastBytesPerFrame;
        int fullCap = hold ? 64 : UploadsPerFrame;
        long fullByteCap = hold ? 128L << 20 : FullBytesPerFrame;
        long totalByteCap = hold ? 256L << 20 : TotalBytesPerFrame;
        long urgentBytes = 0, fastBytes = 0, fullBytes = 0, totalBytes = 0;
        bool wokeUrgent = false, wokeFast = false, wokeFull = false;
        long drainBudget = hold ? long.MaxValue : (long)(UploadBudgetMs * System.Diagnostics.Stopwatch.Frequency / 1000.0);
        for (int n = 0; n < urgentCap && urgentBytes < urgentByteCap && totalBytes < totalByteCap; n++)
        {
            if (n > 0 && System.Diagnostics.Stopwatch.GetTimestamp() - drainStart >= drainBudget) break;
            Job j;
            lock (_gate)
            {
                if (_urg.Out.Count == 0) break;
                j = _urg.Out.Dequeue();
                _urg.Pending--;
                _urg.OutBytes = Math.Max(0, _urg.OutBytes - j.QueueBytes);
                wokeUrgent = true;
            }
            urgentBytes += j.Bytes;
            totalBytes += j.Bytes;
            try { Finish(j, asyncVk: null); } finally { Recycle(j); }
        }
        for (int n = 0; n < fastCap && fastBytes < fastByteCap && totalBytes < totalByteCap; n++)
        {
            if (n > 0 && System.Diagnostics.Stopwatch.GetTimestamp() - drainStart >= drainBudget) break;
            Job j;
            lock (_gate)
            {
                if (_outFast.Count == 0) { _outFastState.Yielded = false; break; }
                if (useAsync && (n > 0 || _async.Count > 0) && !vk!.HasAsyncStagingRoom(_outFast.Peek().Bytes)) break;
                if (YieldUpload(hold, n == 0 && _outFastState.Yielded, wokeUrgent || wokeFast,
                                totalByteCap - totalBytes, _outFast.Peek().Bytes,
                                System.Diagnostics.Stopwatch.GetTimestamp() - drainStart, drainBudget))
                {
                    if (n == 0) _outFastState.Yielded = true;
                    break;
                }
                _outFastState.Yielded = false;
                j = _outFast.Dequeue();
                _fastPending--;
                _outFastState.Bytes = Math.Max(0, _outFastState.Bytes - j.QueueBytes);
                wokeFast = true;
            }
            fastBytes += j.Bytes;
            totalBytes += j.Bytes;
            try { Finish(j, useAsync ? vk : null); } finally { Recycle(j); }
        }
        for (int n = 0; n < fullCap && fullBytes < fullByteCap && totalBytes < totalByteCap; n++)
        {
            if (n > 0 && System.Diagnostics.Stopwatch.GetTimestamp() - drainStart >= drainBudget) break;
            Job j;
            lock (_gate)
            {
                if (_out.Count == 0) { _outState.Yielded = false; break; }
                if (useAsync && (n > 0 || _async.Count > 0) && !vk!.HasAsyncStagingRoom(_out.Peek().Bytes)) break;
                if (YieldUpload(hold, n == 0 && _outState.Yielded, wokeUrgent || wokeFast || wokeFull,
                                totalByteCap - totalBytes, _out.Peek().Bytes,
                                System.Diagnostics.Stopwatch.GetTimestamp() - drainStart, drainBudget))
                {
                    if (n == 0) _outState.Yielded = true;
                    break;
                }
                _outState.Yielded = false;
                j = _out.Dequeue();
                _pending--;
                _outState.Bytes = Math.Max(0, _outState.Bytes - j.QueueBytes);
                wokeFull = true;
            }
            fullBytes += j.Bytes;
            totalBytes += j.Bytes;
            try { Finish(j, useAsync ? vk : null); } finally { Recycle(j); }
        }
        if (wokeUrgent || wokeFast || wokeFull) lock (_gate) Monitor.PulseAll(_gate);
        if (useAsync)
        {
            _async.DoneTags.Clear();
            vk!.SubmitAsyncTransfers(_async.DoneTags);
            if (_async.DoneTags.Count > 0)
            {
                for (int k = 0; k < _async.DoneTags.Count; k++)
                {
                    if (!_async.Pending.Remove(_async.DoneTags[k], out AsyncPendingTex p)) continue;
                    vk.Destroy(p.Image);
                    Publish(new Landed(p.Id, p.Revision, 0, 0, 0, TexCoverage.Unknown, null, false, "the transfer queue refused the async upload", Retry: true));
                }
                _async.DoneTags.Clear();
                lock (_gate) _async.Count = _async.Pending.Count;
            }
        }
        ApplySamplerWishes();
        StepCycles();
        StepRipples();
        // ...and AGAIN: ApplySamplerWishes drops and re-mints handles of its own, and leaving those to the
        // next frame's drain is a whole frame of records pointing at a handle this one just retired.
        ZeroDyingHandles();
    }

    /// <summary>Poll completed asynchronous transfer-queue texture uploads, seat their mirrors and bindless handles,
    /// and publish their arrivals without stalling the graphics queue.</summary>
    private static void PollAsyncUploads(CX.Graphics.Rhi.VkBackend? vk)
    {
        AsyncTransferState st = _async;
        if (st.Dev != vk)
        {
            if (st.Pending.Count > 0)
            {
                st.Pending.Clear();
                st.DoneTags.Clear();
                lock (_gate) st.Count = 0;
            }
            st.Dev = vk;
        }
        if (vk == null || !vk.HasTransfer) return;
        st.DoneTags.Clear();
        int done = vk.PollAsyncTransfers(st.DoneTags);
        if (done <= 0) return;
        for (int k = 0; k < st.DoneTags.Count; k++)
        {
            uint tag = st.DoneTags[k];
            if (!st.Pending.Remove(tag, out AsyncPendingTex p)) continue;
            bool current;
            lock (_lock) current = CurrentImage(p.Id, p.Revision) && !(_name[p.Slot] != 0 && !_preview[p.Slot]);
            if (!current)
            {
                vk.Destroy(p.Image);
                continue;
            }
            CX.Rhi.SamplerDesc sampler = p.Sampler;
            if (!VkTextures.CompleteAsync(vk, p.Name, p.Image, p.SamplerId, p.Fmt, p.W, p.H, p.Mips, p.Grey, in sampler, p.Label, p.ImgBytes))
            {
                vk.Destroy(p.Image);
                Publish(new Landed(p.Id, p.Revision, 0, 0, 0, TexCoverage.Unknown, null, false, "device changed during async upload", Retry: true));
                continue;
            }
            if (!p.Tail)
                lock (_lock) if (CurrentImage(p.Id, p.Revision)) { _mean[p.Slot] = p.Mean; _meanOk[p.Slot] = p.MeanOk; }
            ulong handle = MintHandle(p.Name, p.Resref);
            if (FramePump.Debug)
                _log?.Always($"TexRegistry: [gpudebug] minted async \"{p.Resref}\" tex {p.Name} {p.W}x{p.H} levels {p.Mips} handle 0x{handle:x}");
            Publish(new Landed(p.Id, p.Revision, p.Name, handle, p.Bytes, p.Cov, p.BumpyShinyTarget, p.EnvMap, null, p.Tail, p.CovWhy, PltLayers: p.PltLayers, Holes: p.CovHoles, Graded: p.CovGraded));
        }
        st.DoneTags.Clear();
        lock (_gate) st.Count = st.Pending.Count;
    }

    /// <summary>The sampler changes <see cref="RequestSampler"/> recorded. A handled texture is frozen, so the
    /// slot moves to a copy with the new state and a new handle; the old name retires through the graveyard.
    /// A slot that is not resident yet keeps its wish: the upload reads the same columns.</summary>
    private static void ApplySamplerWishes()
    {
        int limit;
        lock (_lock) limit = _samplerQ.Count;
        for (int step = 0; step < limit; step++)
        {
            int i;
            uint name;
            bool clamp, nearest, mip;
            lock (_lock)
            {
                if (_samplerQ.Count == 0) break;
                i = _samplerQ.Dequeue();
                if (!_samplerWish[i] || _state[i] == TexState.Free) continue;
                if (_state[i] == TexState.Idle || cxrs_tex_slot_refs(_tbl, i) <= 0) continue;
                name = _name[i];
                if (name == 0) continue;       // not uploaded yet; Upload reads _clamp/_nearest/_mipmap itself
                clamp = _clamp[i]; nearest = _nearest[i]; mip = _mipmap[i];
                _samplerWish[i] = false;
            }
            uint target = VkTextures.NewName();
            if (target == 0)
            {
                if (LoudOnce("clone")) _log?.Always($"TexRegistry: the sampler change on \"{_resref[i]}\" could not copy the texture -- it keeps the state it was minted with");
                continue;
            }
            if (!VkTextures.Clone(name, target, VkSampler(clamp, nearest, mip)))
            {
                if (VkTextures.Has(name))
                    lock (_lock)
                        if (_state[i] != TexState.Free && _name[i] == name && !_samplerWish[i])
                        {
                            _samplerWish[i] = true;
                            if (_state[i] == TexState.Resident && cxrs_tex_slot_refs(_tbl, i) > 0) _samplerQ.Enqueue(i);
                        }
                continue;
            }
            ulong fresh = MintHandle(target, _resref[i] ?? "");
            lock (_lock) if (!PublishClone(i, name, target, fresh)) continue;
            lock (_gate) _reminted.Enqueue(i);
        }
    }

    /// <summary>Moves slot <paramref name="i"/> from <paramref name="name"/> to its sampler copy, unless a reset or
    /// the last release reached the slot while the copy was made: then the copy is freed. Caller holds <see cref="_lock"/>.</summary>
    private static bool PublishClone(int i, uint name, uint target, ulong fresh)
    {
        if (cxrs_tex_publish_clone(_tbl, i, _name[i] == name ? 1 : 0, fresh != 0 ? 1 : 0) == 0)
        { DropValue(fresh); _graveyard.Enqueue(target); return false; }
        ulong oldH = _handle[i] != 0 ? _handle[i] : VkTextures.HandleOf(name);
        if (oldH != 0) _dyingHandles.Enqueue(oldH);
        _graveyard.Enqueue(name);
        _name[i] = target; _handle[i] = fresh;
        _samplerDone++; SyncTableLocked(); BumpInvalidateLocked(); if (fresh != 0) _mints++;
        return true;
    }

    /// <summary>The anisotropy every linear mipmapped texture gets: the player's <c>post.aniso</c> level, bound at
    /// launch because a sampler is minted with its texture. Sampler creation clamps it to the device's ceiling.</summary>
    internal static int Aniso => Post.Aniso.Boot;

    /// <summary>Is this the image the slot still wants: the same tenant, and no reset since the job read it? A
    /// <see cref="TexId"/> outlives several images when a server's texture override changes its file. Caller holds <see cref="_lock"/>.</summary>
    private static bool CurrentImage(TexId id, uint revision)
        => cxrs_tex_current_image(_tbl, id.Value, revision) != 0;

    /// <summary>One finished job, uploaded (asynchronously on <paramref name="asyncVk"/> when eligible) and published,
    /// at the frame's own point.</summary>
    private static void Finish(Job j, CX.Graphics.Rhi.VkBackend? asyncVk = null)
    {
        if (j.Skipped) return;
        int i = j.Slot;
        if ((uint)i >= MaxSlots) return;
        TexId id = j.Id;
        lock (_lock) if (!CurrentImage(id, j.Revision) || (_name[i] != 0 && !_preview[i])) return;
        if (j.Why != null) { Publish(new Landed(id, j.Revision, 0, 0, 0, TexCoverage.Unknown, null, false, j.Why, Retry: j.Retry, AutoRetry: j.AutoRetry)); return; }
        if (asyncVk != null && AsyncTransferEligible(j))
        {
            uint dst = VkTextures.NewName();
            string? asyncWhy = MirrorJobAsync(asyncVk, dst, j, out CX.Rhi.ImageId img, out CX.Rhi.SamplerId sid,
                                              out CX.Rhi.Format fmt, out int levels, out bool grey,
                                              out CX.Rhi.SamplerDesc sampler, out string label, out long imgBytes,
                                              out bool parked, out bool noStaging);
            if (!noStaging)
            {
                if (asyncWhy != null)
                {
                    Publish(new Landed(id, j.Revision, 0, 0, 0, TexCoverage.Unknown, null, false, asyncWhy, Retry: true));
                    return;
                }
                if (parked)
                {
                    if (!j.Tail) lock (_lock) if (CurrentImage(id, j.Revision)) { _mean[i] = j.Mean; _meanOk[i] = j.MeanOk; }
                    ulong parkedHandle = MintHandle(dst, j.Resref);
                    Publish(new Landed(id, j.Revision, dst, parkedHandle, j.Bytes, j.Cov, j.BumpyShinyTarget, j.EnvMap, null, j.Tail, j.CovWhy, PltLayers: j.PltLayers, Holes: j.CovHoles, Graded: j.CovGraded));
                    return;
                }
                AsyncTransferState st = _async;
                st.Dev = asyncVk;
                uint tag = st.NextTag++;
                if (tag == 0) tag = st.NextTag++;
                st.Pending[tag] = new AsyncPendingTex(i, id, j.Revision, dst, img, sid, fmt, j.W, j.H, levels, grey,
                                                      sampler, label, imgBytes, j.Resref, j.Bytes, j.Cov,
                                                      j.BumpyShinyTarget, j.EnvMap, j.Tail, j.CovWhy, j.PltLayers,
                                                      j.CovHoles, j.CovGraded, j.Mean, j.MeanOk);
                lock (_gate) st.Count = st.Pending.Count;
                asyncVk.TagAsyncUpload(tag);
                return;
            }
        }
        uint name = Upload(j, out string? why);
        if (name == 0) { Publish(new Landed(id, j.Revision, 0, 0, 0, TexCoverage.Unknown, null, false, why ?? "the driver refused the upload", Retry: true)); return; }
        if (!j.Tail) lock (_lock) if (CurrentImage(id, j.Revision)) { _mean[i] = j.Mean; _meanOk[i] = j.MeanOk; }
        FileCycle(j);
        FileArturo(j);
        ulong handle = MintHandle(name, j.Resref);
        if (FramePump.Debug)
            _log?.Always($"TexRegistry: [gpudebug] minted \"{j.Resref}\" tex {name} fmt 0x{j.GlFmt:x} {j.W}x{j.H} levels {j.Levels} handle 0x{handle:x}");
        Publish(new Landed(id, j.Revision, name, handle, j.Bytes, j.Cov, j.BumpyShinyTarget, j.EnvMap, null, j.Tail, j.CovWhy, PltLayers: j.PltLayers, Holes: j.CovHoles, Graded: j.CovGraded));
    }

    private static void Publish(in Landed l) { lock (_gate) _landed.Enqueue(l); }

    /// <summary>Every result the drain published since the last <see cref="Tick"/>, in order.</summary>
    private static void FileLanded()
    {
        while (true)
        {
            Landed l;
            lock (_gate) { if (_landed.Count == 0) break; l = _landed.Dequeue(); }
            FileArrival(l);
        }
    }

    /// <summary>One upload's result filed on the game thread; a result for an image the slot no longer wants
    /// frees what it made instead.</summary>
    private static void FileArrival(in Landed l)
    {
        TexId id = l.Id;
        if ((uint)id.Index >= MaxSlots) return;
        bool wasUrgent;
        lock (_lock)
        {
            if (cxrs_tex_check_arrival(_tbl, id.Value, l.Revision) == 0)
            {
                DropValue(l.Handle);
                if (l.Name != 0) _graveyard.Enqueue(l.Name);
                return;
            }
            if ((_name[id.Index] != 0 && !_preview[id.Index]) || (l.Why != null && _state[id.Index] == TexState.Failed))
            {
                DropValue(l.Handle);
                if (l.Name != 0) _graveyard.Enqueue(l.Name);
                return;
            }
            wasUrgent = _urg.Queued[id.Index];
            if (!l.Preview) _urg.Queued[id.Index] = false;
        }
        if (l.Why != null)
        {
            if (l.AutoRetry && ScheduleBusyRetry(id, l.Revision, wasUrgent)) return;
            lock (_lock)
            {
                _busyRetry.Scheduled[id.Index] = false;
                _busyRetry.Urgent[id.Index] = false;
                _busyRetry.Attempts[id.Index] = 0;
            }
            Fail(id.Index, l.Why, l.Retry);
        }
        else if (l.Preview)
        {
            lock (_lock)
            {
                _busyRetry.Scheduled[id.Index] = false;
                _busyRetry.Urgent[id.Index] = false;
                _busyRetry.Attempts[id.Index] = 0;
            }
            LandPreview(id, l.Name, l.Handle, l.Cov, l.Holes, l.Graded);
            if (!_urg.Queued[id.Index]) Enqueue(id.Index);
        }
        else
        {
            lock (_lock)
            {
                _busyRetry.Scheduled[id.Index] = false;
                _busyRetry.Urgent[id.Index] = false;
                _busyRetry.Attempts[id.Index] = 0;
            }
            Land(id, l.Name, l.Bytes, l.Handle, l.Cov, IsCubeMapTarget(l.BumpyShinyTarget), l.EnvMap, l.CovWhy, l.PltLayers, l.Holes, l.Graded);
        }
    }

    /// <summary>Defer a transient NWSync/upload failure for automatic re-enqueue in <see cref="Tick"/> while keeping
    /// the slot in <see cref="TexState.Loading"/>, up to <see cref="MaxBusyRetries"/> attempts. Deduplicates
    /// overlapping arrivals so concurrent normal + urgent failures never burn multiple attempts.</summary>
    private static bool ScheduleBusyRetry(TexId id, uint revision, bool urgent)
    {
        int i = id.Index;
        byte attempts;
        lock (_lock)
        {
            if (!CurrentImage(id, revision) || _state[i] != TexState.Loading) return false;
            if (_busyRetry.Scheduled[i])
            {
                if (urgent) _busyRetry.Urgent[i] = true;
                cxrs_tex_set_pend(_tbl, i, PendNone);
                return true;
            }
            attempts = _busyRetry.Attempts[i];
            if (attempts >= MaxBusyRetries) return false;
            attempts++;
            _busyRetry.Attempts[i] = attempts;
            _busyRetry.Scheduled[i] = true;
            _busyRetry.Urgent[i] = urgent;
            cxrs_tex_set_pend(_tbl, i, PendNone);
        }
        _busyRetry.Pending.Add(new BusyRetryEntry { Id = id, Revision = revision, DueMs = _clk.Clock.NowMs + BusyRetryDelayMs * attempts });
        return true;
    }

    /// <summary>Re-enqueue any transient busy retries whose backoff has elapsed. Game thread.</summary>
    private static void DrainBusyRetries()
    {
        List<BusyRetryEntry> list = _busyRetry.Pending;
        if (list.Count == 0) return;
        long now = _clk.Clock.NowMs;
        for (int k = list.Count - 1; k >= 0; k--)
        {
            BusyRetryEntry e = list[k];
            if (now < e.DueMs) continue;
            int last = list.Count - 1;
            list[k] = list[last];
            list.RemoveAt(last);
            int idx = e.Id.Index;
            bool stillLoading, wasUrgent;
            lock (_lock)
            {
                _busyRetry.Scheduled[idx] = false;
                wasUrgent = _busyRetry.Urgent[idx];
                _busyRetry.Urgent[idx] = false;
                stillLoading = CurrentImage(e.Id, e.Revision) && _state[idx] == TexState.Loading;
                if (!stillLoading) _busyRetry.Attempts[idx] = 0;
            }
            if (!stillLoading) continue;
            if (wasUrgent) PromoteUrgent(e.Id);
            else Enqueue(idx, priority: false);
        }
    }

    // ---- the game thread's half ----

    /// <summary>The game thread's frame hop: file what the drain uploaded, offer what was waiting, and evict
    /// past the budget. Everything here either writes <see cref="SceneDb"/> or reads the engine's resource
    /// manager, so it belongs on this thread and nowhere else.</summary>
    internal static void Tick()
    {
        ApplyResets();
        // The seven palettes, read where a resource read belongs: needed the first time a PLT record draws.
        // PltVerify loads them itself when Alloy is off, which is why this does not force it.
        if (Renderer.On && !PltPalettes.Loaded) PltPalettes.LoadDefaults();
        while (true)
        {
            int r;
            lock (_gate) { if (_reminted.Count == 0) break; r = _reminted.Dequeue(); }
            lock (_lock) MarkDependents(r);
        }
        FileLanded();
        DrainBusyRetries();
        // After draining arrivals so a mask landing on this tick moves CasterPass on this tick rather than a frame late.
        OverrideReset.Tick();
        while (true)
        {
            int i;
            lock (_gate) { if (_pending >= MaxPending || _waiting.Count == 0) break; i = _waiting.Dequeue(); }
            lock (_lock)
            {
                if (cxrs_tex_get_pend(_tbl, i) != PendWaiting) continue;   // released and re-acquired, or retired, while it waited
                cxrs_tex_set_pend(_tbl, i, PendNone);
            }
            Enqueue(i);
        }
        EvictPastBudget();
    }

    /// <summary>The upload: one image for the whole chain, then one level at a time. Never respecify -- a mip
    /// read after respecification returned undefined pixels on Mesa/radeonsi, which is the bug behind
    /// every-mip-but-the-base-wrong.</summary>
    private static uint Upload(Job j, out string? why)
    {
        why = null;
        uint n = VkTextures.NewName();
        why = MirrorJob(n, j);
        if (why == null && VkTextures.Has(n)) return n;
        why ??= "the image was made and then gone";
        return 0;
    }

    /// <summary>The <c>texcov:</c> note, once per load, for every texture the cutout test will NOT reach: an
    /// <see cref="TexCoverage.Opaque"/> or <see cref="TexCoverage.Unknown"/> verdict, or an env-mapped one
    /// whose alpha is reflectivity rather than coverage (as in vanilla, whose only <c>AlphaDiscard</c> under
    /// <c>ENVIRONMENT_MAP</c> runs before the diffuse is sampled). Grep it to name a texture drawing solid.</summary>
    private static void TexNote(TexId id, TexCoverage cov, bool envMap, string? covWhy)
    {
        if (cov is not (TexCoverage.Opaque or TexCoverage.Unknown) && !envMap) return;
        int i = id.Index;
        if ((uint)i >= MaxSlots) return;
        string env = envMap ? " -- env-mapped (.txi envmaptexture): its alpha is REFLECTIVITY, never coverage" : "";
        _log?.Info($"texcov: \"{_resref[i] ?? ""}\" {covWhy ?? $"no route recorded -> {cov}"}{env}");
    }

    /// <summary>A texture arrived: the slot takes its name and the handle the bracket minted for it, and every
    /// dependent part record is marked <see cref="Dirty.Texture"/>. Game thread, GL-free -- so the off-device
    /// check drives it with a synthetic name.</summary>
    internal static void Land(TexId id, uint name, long bytes, ulong handle = 0,
                              TexCoverage cov = TexCoverage.Unknown, bool bumpyShiny = false,
                              bool envMap = false, string? covWhy = null, ushort pltLayers = 0,
                              byte holes = 0, byte graded = 0)
    {
        TexNote(id, cov, envMap, covWhy);
        lock (_lock)
        {
            NativeLand o = default;
            cxrs_tex_land(_tbl, id.Value, bytes, handle != 0 ? 1 : 0, &o);
            if (o.RejectDup != 0) { _graveyard.Enqueue(name); DropValue(handle); return; }   // a second upload for one slot: keep the first
            if (o.Accepted == 0) return;
            int i = o.Slot;
            if (o.ReplacedPreview != 0)
            {
                if (_handle[i] != 0) { _dyingHandles.Enqueue(_handle[i]); _handle[i] = 0; }
                if (_name[i] != 0) { _graveyard.Enqueue(_name[i]); _name[i] = 0; }
            }
            MaskSettled(i);
            StreamMaskLandedLocked(i, id, o.ReplacedPreview != 0, cov, envMap);
            bool covMoved = _cov[i] != cov || _bumpyShiny[i] != bumpyShiny || _envMap[i] != envMap || _pltLayers[i] != pltLayers;
            _holes[i] = holes;
            _graded[i] = graded;
            _cov[i] = cov;
            _pltLayers[i] = pltLayers;
            _bumpyShiny[i] = bumpyShiny;
            if (bumpyShiny) _bumpyShinySeen++;
            _envMap[i] = envMap;
            if (envMap) _envMapSeen++;
            if (covMoved) NoteCovChangedLocked(i);
            if (cov == TexCoverage.Unknown) _covUnknown++;
            _name[i] = name;
            if (o.BecameResident != 0) { _handle[i] = handle; if (handle != 0) _mints++; }
            else { DropValue(handle); _handle[i] = 0; }
            _preview[i] = false;
            _urg.Queued[i] = false;
            SyncSlotLocked(i);
            SyncTableLocked();
            _uploads++;
            MarkDependents(i);
        }
    }

    /// <summary>Queue a synthetic arrival on <see cref="_landed"/> so a self-check exercises <see cref="Tick"/>'s
    /// drain-before-reset ordering without a worker thread.</summary>
    internal static void QueueLandForCheck(TexId id, uint name, long bytes, ulong handle = 0,
                                           TexCoverage cov = TexCoverage.Unknown, bool preview = false,
                                           byte holes = 0, byte graded = 0)
    {
        uint rev;
        lock (_lock)
        {
            if (!Valid(id)) return;
            rev = cxrs_tex_slot_revision(_tbl, id.Index);
        }
        lock (_gate) _landed.Enqueue(new Landed(id, rev, name, handle, bytes, cov, null, false, null, Preview: preview, Holes: holes, Graded: graded));
    }

    /// <summary>Allocate a loading slot through the real allocator without queuing a worker read, so an
    /// off-device check can exercise watch/arrival/retire ordering cleanly.</summary>
    internal static TexId AllocForCheck(string resref) => Alloc(resref, TexKind.Auto, 0, out _);

    /// <summary>A preview arrived: the slot draws it -- name, handle and the preview's coverage verdict, so a cutout
    /// leaf is cut out from the first frame -- while it stays <see cref="TexState.Loading"/>, and every part that
    /// was waiting is marked. They register again while it loads, so the full chain's <see cref="Land"/> reaches
    /// them too. Game thread, GL-free.</summary>
    internal static void LandPreview(TexId id, uint name, ulong handle, TexCoverage cov, byte holes = 0, byte graded = 0)
    {
        lock (_lock)
        {
            NativePreview o = default;
            cxrs_tex_land_preview(_tbl, id.Value, handle != 0 ? 1 : 0, &o);
            if (o.Accepted == 0)
            {
                if (o.DropNewName != 0) _graveyard.Enqueue(name);
                if (o.DropNewHandle != 0) DropValue(handle);
                return;
            }
            int i = o.Slot;
            if (o.DropNewHandle != 0) { DropValue(handle); handle = 0; }
            _name[i] = name;
            // Keep _maskWatch[i] armed until full Land() replaces the preview so both transitions restage casters.
            if (_maskWatch[i]) _maskLanded.Landed = true;
            StreamMaskPreviewLocked(i, id, cov);
            _handle[i] = o.KeptHandle != 0 ? handle : 0;
            _preview[i] = true;
            if (_cov[i] == TexCoverage.Unknown && cov != TexCoverage.Unknown)
            {
                _holes[i] = holes; _graded[i] = graded; _cov[i] = cov;
                NoteCovChangedLocked(i);
            }
            SyncSlotLocked(i);
            SyncTableLocked();
            if (o.KeptHandle != 0 && handle != 0) _mints++;
            _previews++;
            MarkDependents(i);
        }
    }

    /// <summary>A minted handle no slot keeps: queued for the bracket, which makes it non-resident and zeroes it
    /// out of the records. Caller holds <see cref="_lock"/>.</summary>
    private static void DropValue(ulong handle)
    {
        if (handle == 0) return;
        _dyingHandles.Enqueue(handle);
    }

    /// <summary>The load failed. Loud once per resref, counted after that, and the slot keeps the white
    /// stand-in as an explicit state -- never a quiet hole. A <paramref name="retry"/> failure (the upload, not the
    /// file) loads again when asked for after <see cref="RetryMs"/>. Game thread.</summary>
    internal static void Fail(int i, string why, bool retry = false)
    {
        string name; TexKind kind;
        lock (_lock)
        {
            NativeFail o = default;
            bool hadPreview = _preview[i];
            cxrs_tex_fail(_tbl, i, retry ? _clk.Clock.NowMs + RetryMs : 0, &o);
            _urg.Queued[i] = false;
            _busyRetry.Scheduled[i] = false;
            _busyRetry.Urgent[i] = false;
            _busyRetry.Attempts[i] = 0;
            _failed++;
            MaskSettled(i);
            StreamMaskFailedLocked(i, TexId.Make(i, _gen[i]), hadPreview);
            name = _resref[i] ?? "?"; kind = _kind[i];
            MarkDependents(i);
            if (o.Retired != 0) CleanupRetiredSlotLocked(i, queueResources: true);
            else { SyncSlotLocked(i); SyncTableLocked(); }
        }
        if (_log is { } log && LoadFailedOnce(name))
            log.Always($"TexRegistry: \"{name}\" ({kind}) did not load -- {why}. "
                + (retry ? "Until it loads when asked for again, a diffuse slot naming it draws the WHITE STAND-IN, a map slot draws unbound (stock)"
                         : "For the rest of the session a diffuse slot naming it draws the WHITE STAND-IN, a map slot draws unbound (stock)"));
    }

    // ---- handles ----

    /// <summary>A resident bindless handle for a freshly uploaded name, minted at the frame's own point and
    /// nowhere else. A handled texture is immutable from that moment -- a change is a new slot, never a
    /// sub-image. 0 when the device mints nothing, which drops the slot's parts to the bound sampler path.</summary>
    private static ulong MintHandle(uint name, string resref)
    {
        if (name == 0) return 0;
        _ = resref;
        return VkTextures.HandleOf(name);
    }

    /// <summary>Release a slot's handle. Caller holds <see cref="_lock"/>, on any thread: no GL here, because
    /// residency is per context and the game thread has the ENGINE's current. The value is queued for
    /// <see cref="ZeroDyingHandles"/>, which makes it non-resident in Alloy's context and zeroes the records' copies.</summary>
    private static void DropHandle(int i)
    {
        bool dropped = cxrs_tex_drop_handle(_tbl, i) != 0;
        if (_handle[i] == 0 && !dropped) return;
        if (_handle[i] != 0) { _dyingHandles.Enqueue(_handle[i]); _handle[i] = 0; }
        SyncTableLocked();
        BumpInvalidateLocked();
    }

    // ---- budget ----

    /// <summary>ADR 0023's budget: the period's shared texture budget, which <see cref="TexBudget.BeginPeriod"/>
    /// works out from <c>alloy.texcache</c> and the device's live figures.</summary>
    internal static long BudgetBytes() => TexBudget.Bytes;

    /// <summary>The bytes the world textures hold on the device, resident and idle.</summary>
    internal static long HeldBytes { get { lock (_lock) return cxrs_tex_resident_bytes(_tbl) + cxrs_tex_idle_bytes(_tbl); } }

    /// <summary>References counted by <see cref="Tally"/> since the last <see cref="TakeSoleBytes"/>, and the slots they name.</summary>
    private sealed class TallyState
    {
        public readonly int[] Refs = new int[MaxSlots];
        public readonly int[] Slots = new int[MaxSlots];
        public int N;
    }
    private static TallyState _tally = new();

    /// <summary>Count one reference to <paramref name="id"/> toward <see cref="TakeSoleBytes"/>; a stale or null id counts
    /// nothing. Game thread.</summary>
    internal static void Tally(TexId id)
    {
        if (!Valid(id)) return;
        int i = id.Index;
        if (_tally.Refs[i]++ == 0) _tally.Slots[_tally.N++] = i;
    }

    /// <summary>Bytes of the tallied textures that hold no reference past the tallied ones, each counted once; the tally
    /// starts over. Game thread, and allocates nothing.</summary>
    internal static long TakeSoleBytes()
    {
        long sum = 0;
        lock (_lock)
            for (int k = 0; k < _tally.N; k++)
            {
                int i = _tally.Slots[k];
                if (cxrs_tex_slot_refs(_tbl, i) == _tally.Refs[i]) sum += cxrs_tex_slot_bytes(_tbl, i);
                _tally.Refs[i] = 0;
            }
        _tally.N = 0;
        return sum;
    }

    /// <summary>The key the texture part gives the period's budget under, as <c>tex budget N MiB</c>.</summary>
    internal const string BudgetKey = "tex budget";

    /// <summary>The key the texture part gives under, as <c>tex over N MiB</c>, by how much the area's own textures pass the budget.</summary>
    internal const string OverKey = "tex over";

    /// <summary>The key the texture part gives the period's evicted models under, as <c>models evicted N</c>.</summary>
    internal const string EvictedKey = "models evicted";

    /// <summary>The frame line's texture part: the period's budget, the models it evicted, and by how many MiB
    /// the current area's own textures pass the budget, given only when they do.</summary>
    internal static string BudgetLine()
    {
        long over = TexBudget.OverBytes >> 20;
        return $"{BudgetKey} {TexBudget.Bytes >> 20} MiB, {EvictedKey} {TexBudget.ModelsEvicted}"
             + (over > 0 ? $", {OverKey} {over} MiB" : "");
    }

    /// <summary>A texture allocation of <paramref name="bytes"/> was refused for room: evict idle textures,
    /// oldest first, until it fits the budget. Game thread, where every upload is seated.</summary>
    internal static void RefusedForRoom(long bytes)
    {
        long room = BudgetBytes() - bytes;
        lock (_lock)
        {
            int head;
            while ((head = cxrs_tex_idle_head(_tbl)) >= 0
                   && cxrs_tex_resident_bytes(_tbl) + cxrs_tex_idle_bytes(_tbl) > room)
                Retire(head);
        }
    }

    /// <summary>Every idle texture let go now, oldest first, whatever the budget: the bytes that freed. Game thread;
    /// the names go to the graveyard for the drain.</summary>
    internal static long EvictIdle()
    {
        lock (_lock)
        {
            long before = cxrs_tex_idle_bytes(_tbl);
            int head;
            while ((head = cxrs_tex_idle_head(_tbl)) >= 0) Retire(head);
            return before - cxrs_tex_idle_bytes(_tbl);
        }
    }

    /// <summary>Trim back to the budget: idle textures oldest first off the LRU head, then, while still over,
    /// the least recently used idle model with the textures only it held. Game thread; the names go to the
    /// graveyard for the drain. What is left over the budget is what the area itself draws.</summary>
    private static void EvictPastBudget()
    {
        long budget = BudgetBytes();
        while (true)
        {
            lock (_lock)
            {
                int head;
                while ((head = cxrs_tex_idle_head(_tbl)) >= 0
                       && cxrs_tex_resident_bytes(_tbl) + cxrs_tex_idle_bytes(_tbl) > budget)
                    Retire(head);
                if (cxrs_tex_resident_bytes(_tbl) + cxrs_tex_idle_bytes(_tbl) <= budget) { TexBudget.NoteOver(0); return; }
            }
            if (!ModelCache.EvictLeastRecent()) break;
            TexBudget.CountEvicted();
        }
        lock (_lock) TexBudget.NoteOver(cxrs_tex_resident_bytes(_tbl) + cxrs_tex_idle_bytes(_tbl) - budget);
    }

    /// <summary>Terminal per session (<c>docs/owned-resource-lifetimes.md</c>): every name and handle this
    /// registry held is gone with the device, so they are FORGOTTEN rather than deleted, graveyard included.
    /// A slot something still references reloads on the next <see cref="Tick"/>; an idle one is retired, its
    /// whole value having been the name it no longer has. The slots keep their resrefs.</summary>
    internal static void ContextLost()
    {
        lock (_lock)
        {
            // Ahead of the clear: the ripples' own textures are forgotten here, so the retires below cannot
            // queue a dead device's names into a graveyard this frame has already emptied.
            _graveyard.Clear();
            // Nothing to zero in the records either: the device that owned them is gone, and the renderer's
            // own loss path rebuilds its tables. The queue is DROPPED rather than drained, so a handle value
            // the next device mints cannot be matched by a stale entry from the old one.
            _dyingHandles.Clear();
            lock (_gate)
            {
                _async.Pending.Clear();
                _async.DoneTags.Clear();
                _async.Dev = null;
                _async.Count = 0;
                // A result not filed yet names an image of the device that went. Its slot keeps the revision, so
                // Tick would take it and leave the slot Resident on a dead name, its reload called off.
                _landed.Clear();
            }
            int high = cxrs_tex_high(_tbl);
            for (int i = 1; i < high; i++)
            {
                NativeContextLost o = default;
                cxrs_tex_context_lost_slot(_tbl, i, &o);
                if (o.Touched == 0) continue;
                if (o.Retired != 0) { CleanupRetiredSlotLocked(i, queueResources: false); continue; }
                _handle[i] = 0;
                _name[i] = 0;
                _preview[i] = false;
                _urg.Queued[i] = false;
                SyncSlotLocked(i);
                SyncTableLocked();
                BumpInvalidateLocked();
                // _cov is NOT cleared: it is a property of the content, the reload derives the same verdict,
                // and clearing it would make every draw re-classify as blended for the frames in between.
                if (o.Reloaded != 0)
                {
                    lock (_gate) _waiting.Enqueue(i);   // lock order is always _lock -> _gate, never the reverse
                    _reloads++;
                }
            }
        }
    }
}
