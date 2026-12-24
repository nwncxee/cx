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

    private const double UploadBudgetMs = 3.0;
    /// <summary>The preview's largest side: the first mip at or under it, and the levels below. A 64 px BC3 level
    /// is 4 KB, so a whole area's previews upload in a few frames.</summary>
    internal const int PreviewSide = 64;

    private sealed class Job
    {
        /// <summary>Its number in the queues; a check's own job has none.</summary>
        public int Seat = -1;
        /// <summary>The device it was taken under (<see cref="Ticket.Device"/>).</summary>
        public uint Device;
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
        /// <summary>The decoded bytes, Rust's and owned by the job until the recycle.</summary>
        public byte* Data;
        /// <summary>The bytes at <see cref="Data"/>, which <see cref="FreeData"/> gives back with it.</summary>
        public long DataLen;
        /// <summary><see cref="Data"/> is a whole chain of texels, not one level for the device to mip.</summary>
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
        /// <summary><see cref="Data"/> is a preview tail  rather than the full chain.</summary>
        public bool Tail;
        /// <summary><see cref="Data"/> holds blocks the decode made or cut, not the ones the file stores.</summary>
        public bool NativeCompressed;
        /// <summary>Short-circuited in <see cref="Work"/> because the slot already landed (e.g. via synchronous load
        /// or an urgent duplicate); <see cref="Finish"/> drops it without uploading or publishing.</summary>
        public bool Skipped;
        /// <summary>The <c>.txi</c> grid and flipbook (<see cref="TxiMaterial"/>); <see cref="Sheet"/> is the whole
        /// image once the decode made the upload one cell of it.</summary>
        public int GridX = 1, GridY = 1, FullW;
        public bool Cycle;
        public float Fps = 1f;
        public TexMotion.Sheet Sheet;
        /// <summary>The <c>.txi</c> ripple words (<see cref="ParseArturo"/>), which decide the container.</summary>
        public ArturoTxi Arturo;
        /// <summary>The running ripple <see cref="HoldRipple"/> built, which <see cref="FileArturo"/> files on the slot.</summary>
        public TexMotion.Ripple Ripple;
        /// <summary>Bytes <see cref="Sheet"/> or <see cref="Ripple"/> keeps, for <see cref="QueueCharge"/>.</summary>
        public long MotionBytes;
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

    /// <summary>Tags the device handed back, a scratch list of the drain's.</summary>
    private sealed class DoneTagState { public readonly List<uint> Tags = []; }
    private static readonly DoneTagState _done = new();

    private sealed class SyncUploadState
    {
        /// <summary>Off-device self-check hook replacing GPU upload + handle mint inside <see cref="EnsureResidentSync"/>.</summary>
        public Func<Job, (uint Name, ulong Handle, string? Why)>? StandIn;
    }
    private static readonly SyncUploadState _sync = new();

    private static bool _worker;
    /// <summary>Per worker: the file handles each one keeps open.</summary>
    [ThreadStatic] private static Handles? _handles;

    /// <summary>Offer slot <paramref name="i"/>'s load, or queue it for a later <see cref="Tick"/>. Game thread.</summary>
    private static void Enqueue(int i, bool priority = true)
    {
        lock (_lock) if (_pend[i] != PendNone) return;   // already queued or in flight: one offer per load, ever
        if (!ResourcesReady(out string? why))
        { Fail(i, $"the resource manager is not attached ({why ?? "no reason given"})"); return; }
        bool fast = priority && !_preview[i] && Renderer.TexPreview.V;
        if (!fast)
        {
            bool room;
            lock (_gate) room = cxrs_work_room() != 0;
            if (!room)
            {
                lock (_lock)
                {
                    cxrs_slots_set_pend(i, PendWaiting);
                    Waits(i);
                }
                return;
            }
        }
        Offer(i, fast, urgent: false);
    }

    /// <summary>Promote an in-game GUI texture still in <see cref="TexState.Loading"/> (or a retry-eligible
    /// <see cref="TexState.Failed"/> slot whose retry window has elapsed) onto the urgent worker lane, ahead of
    /// world textures, NWSync demotion, preview tails, background I/O throttling, and async transfer lag.
    /// Respects any active busy backoff instead of burning retries every frame.
    /// Non-blocking; at most one urgent job is queued per slot load. Game thread.</summary>
    internal static void PromoteUrgent(TexId id)
    {
        if (Resident(id) || !Valid(id)) return;
        int i = id.Index;
        TexState st = _state[i];
        if (st != TexState.Loading && st != TexState.Failed) return;
        if (st == TexState.Loading && (_urgentQueued[i] || (_busy[i] && _busyUrgent[i]))) return;
        lock (_lock)
            if (cxrs_slots_promote(id.Value, _clk.Clock.NowMs) == 0) return;
        if (!ResourcesReady(out _))
        {
            lock (_lock) cxrs_slots_urgent_done(i);
            return;
        }
        _h->Promotions++;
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

        bool standInUpload = _sync.StandIn != null;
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
            if (_state[i] == TexState.Failed && cxrs_slots_retry_failed(id.Value, _clk.Clock.NowMs) == 0) return false;
            resref = _called[i] ?? "";
            gen = _gen[i];
            rev = _revision[i];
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
                    _src.Loc[i] = j.Loc;
                    _src.LooseStamp[i] = stamp;
                    _src.Raw[i] = isRaw;
                    cxrs_slots_located(i, found, flight: 0);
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
                (name, handle, upWhy) = _sync.StandIn!(j);
            }
            else
            {
                name = Device.Upload(j, out upWhy);
                handle = name != 0 ? MintHandle(name, j.Resref) : 0;
            }
            if (name == 0)
            {
                FailSync(id, rev, upWhy ?? "the driver refused the upload", retry: true);
                return false;
            }

            lock (_lock)
            {
                if (cxrs_slots_arrive_now(id.Value, rev, name, handle, Axes(j.Clamp, j.Nearest, j.Mip)) == 0) return Resident(id);
                SetMeanLocked(id, rev, j);
            }
            if (!standInUpload)
            {
                FileCycle(j);
                FileArturo(j);
            }
            Land(id, name, j.Bytes, handle, j.Cov, IsCubeMapTarget(j.BumpyShinyTarget), j.EnvMap, j.CovWhy, j.PltLayers, j.CovHoles, j.CovGraded);
            _h->SyncLoads++;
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
                    cxrs_slots_located(j.Slot, found, flight: 0);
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
        }
        Fail(i, why, retry);
    }

    private static void ResetJob(Job j, int i, uint gen, uint rev, string resref, TexKind kind, bool cuts, bool fast, bool urgent)
    {
        j.Slot = i; j.Gen = gen; j.Revision = rev; j.Resref = resref; j.Kind = kind;
        j.Loc = default; j.TxiLoc = default; j.RawLoc = default;
        j.Data = null; j.DataLen = 0; j.Chained = false; j.Cuts = cuts; j.Why = null; j.Retry = false; j.AutoRetry = false;
        j.W = j.H = j.Levels = 0; j.Bytes = 0; j.QueueBytes = 0; j.Channels = 0;
        j.Fast = fast; j.Urgent = urgent; j.Tail = false; j.NativeCompressed = false; j.Skipped = false;
        FreeMotion(j); j.FullW = 0;
        j.GridX = 1; j.GridY = 1; j.Cycle = false; j.Fps = 1f; j.DataTexture = false; j.Punchthrough = false; j.Arturo = default;
        j.Compressed = false; j.GenMips = false; j.Clamp = false; j.Nearest = false; j.Mip = true;
        j.Cov = TexCoverage.Unknown; j.CovHoles = 0; j.CovGraded = 0; j.PltLayers = 0; j.CovWhy = null;
        j.Mean = default; j.MeanOk = false;
        j.BumpyShinyTarget = null; j.EnvMap = false;
    }

    private static void Offer(int i, bool fast, bool urgent = false)
    {
        string resref = _called[i] ?? "";
        uint gen, rev;
        TexKind kind;
        bool cuts;
        lock (_lock)
        {
            gen = _gen[i];
            rev = _revision[i];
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
                cxrs_slots_urgent_done(i);
                if (!urgent) cxrs_slots_set_pend(i, PendNone);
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
        // putting 1,000+ full-res NWSync textures on the fast lane blocks LightmapBake.Hold for 8-15 s after charts
        // and lightmaps finish. Route them onto the normal streaming queue so cx-tex still loads them during
        // LoadArea + Hold without stalling the loading screen on distant city textures. Urgent GUI textures bypass this.
        if (!urgent && fast && j.Loc.Kind == KindNwSync)
        {
            fast = false;
            j.Fast = false;
            bool room;
            lock (_gate) room = cxrs_work_room() != 0;
            if (!room)
            {
                Recycle(j);
                lock (_lock)
                {
                    cxrs_slots_set_pend(i, PendWaiting);
                    Waits(i);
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
            _src.Loc[i] = j.Loc;
            _src.LooseStamp[i] = stamp;
            _src.Raw[i] = isRaw;
            cxrs_slots_located(i, found, flight: 1);
        }
        StartWorker();
        Offer(j);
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
            cxrs_slots_txi_words(i, Axes(clamp, nearest, mip));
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
        if (_stand.Locate is { } stand) return stand(resref, kind == TexKind.Plt ? PltResType : null, raw, out loc, out found, out why);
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

    private static void Recycle(Job j)
    {
        j.Revision = 0;
        j.QueueBytes = 0;
        j.Why = null;
        j.CovWhy = null;
        j.BumpyShinyTarget = null;
        FreeMotion(j);
        j.Retry = false;
        j.AutoRetry = false;
        j.Urgent = false;
        j.Skipped = false;
        FreeData(j);
        j.NativeCompressed = false;
        lock (_gate) _jobs.Free.Push(j);
    }

    /// <summary>Decode workers: half of the cores, 2..8. Each keeps its own file handles, scratch and NWSync
    /// connection, and nothing else a worker touches is shared.</summary>
    private static int Workers => Math.Clamp(Environment.ProcessorCount / 2, 2, 8);

    private static void StartWorker()
    {
        if (_worker || _stand.ByHand) return;
        _worker = true;
        for (int w = 0; w < Workers; w++)
            new Thread(static () =>
            {
                while (true)
                {
                    Job? j;
                    lock (_gate)
                        while (_stand.ByHand || (j = TakeJob()) == null) Monitor.Wait(_gate);
                    RunJob(j);
                    HandBack(j);
                }
            }) { IsBackground = true, Priority = ThreadPriority.BelowNormal, Name = w == 0 ? "cx-tex" : $"cx-tex-{w}" }.Start();
    }

    private static void RunJob(Job j)
    {
        try { Work(j); }
        catch (Exception e) { j.Why = $"{e.GetType().Name}: {e.Message}"; }
        j.QueueBytes = QueueCharge(j);
    }

    /// <summary>Total CPU bytes held by a queued <see cref="Job"/> (<see cref="Job.Data"/> plus any
    /// <see cref="Job.Sheet"/> or <see cref="Job.Ripple"/> buffers). Used for output-queue backpressure so a
    /// cut grid whose <see cref="Job.Bytes"/> shrinks to one cell for GPU upload throttling still charges its full
    /// retained buffers.</summary>
    private static long QueueCharge(Job j)
    {
        long picture = j.Data == null ? 0 : j.FullW > 0 && !j.Sheet.IsNull ? j.MotionBytes : j.Bytes;
        return Math.Max(j.Bytes, picture + j.MotionBytes);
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
        if (_stand.Decode is { } stand)
        {
            if (stand(j) is { } text) ApplyWorkerTxiText(j, text);
            return;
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
            cxrs_slots_worker_txi(i, Axes(clamp, nearest, mip), blend, decal ? 1 : 0);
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

    /// <summary>WORKER: the bytes the read produced, decoded by Rust, whichever container they came from.</summary>
    private static void Decode(Job j, ReadOnlySpan<byte> raw)
    {
        TexDecode.Ask ask = TexDecode.Ask.None;
        void If(bool on, TexDecode.Ask f) { if (on) ask |= f; }
        If(j.Kind == TexKind.Plt, TexDecode.Ask.Plt);
        If(j.Loc.ResType == TgaResType, TexDecode.Ask.Tga);
        // Never a preview for NWSync: SQLite + zstd already read and decompressed the entire file, so discarding its
        // top mips forces a second fetch and decompress after entering the area.
        If(j.Fast && j.Loc.Kind != KindNwSync, TexDecode.Ask.Preview);
        If(j.Cuts, TexDecode.Ask.Cuts);
        If(j.EnvMap, TexDecode.Ask.EnvMap);
        If(j.DataTexture, TexDecode.Ask.Data);
        If(j.Punchthrough, TexDecode.Ask.Punchthrough);
        If(j.Mip, TexDecode.Ask.Mip);
        If(j.Nearest, TexDecode.Ask.Nearest);
        If(j.Urgent, TexDecode.Ask.Urgent);
        If(j.Arturo.On && j.Arturo.Distort != 0, TexDecode.Ask.Ripple);
        If(j.Kind == TexKind.Plain, TexDecode.Ask.Cut);
        If(Renderer.Bcn.Boot, TexDecode.Ask.Encode);
        If(RasterReader.Owns, TexDecode.Ask.OwnTga);
        bool made = TexDecode.Run(raw, j.Resref, ask, j.GridX, j.GridY, out TexDecode.Picture p);
        PltImage.Count(in p);
        if (!made) { j.Why = p.Why.ToString(); return; }
        Take(j, in p);
        if (j.FullW > 0) KeepSheet(j);
        HoldRipple(j);
    }

    /// <summary>The job takes over a picture.</summary>
    private static void Take(Job j, in TexDecode.Picture p)
    {
        j.Data = p.Px; j.DataLen = p.PxLen; j.Bytes = p.Bytes;
        j.W = p.W; j.H = p.H; j.Levels = p.Levels; j.Channels = p.Channels; j.GlFmt = p.GlFmt; j.FullW = p.FullW;
        j.Compressed = p.Has(TexDecode.Is.Compressed); j.GenMips = p.Has(TexDecode.Is.GenMips); j.Chained = p.Has(TexDecode.Is.Chained);
        j.Tail = p.Has(TexDecode.Is.Tail); j.NativeCompressed = p.Has(TexDecode.Is.Own);
        j.Cov = (TexCoverage)p.Cov; j.CovHoles = p.Holes; j.CovGraded = p.Graded; j.CovWhy = p.CovWhy.ToString(); j.PltLayers = p.PltLayers;
        j.MeanOk = p.Has(TexDecode.Is.Mean); j.Mean = p.Mean;
    }

    /// <summary>The job's picture given back; nothing for a job without one.</summary>
    private static void FreeData(Job j)
    {
        TexDecode.Free(j.Data, j.DataLen);
        j.Data = null;
        j.DataLen = 0;
    }

    /// <summary>What the job kept to move its texture, let go of unless a slot took it.</summary>
    private static void FreeMotion(Job j)
    {
        j.Sheet.Free(); j.Ripple.Free();
        j.Sheet = default; j.Ripple = default; j.MotionBytes = 0;
    }

    /// <summary>The preview out of <paramref name="raw"/>, a window of the file that starts <paramref name="origin"/> bytes in.
    /// False, and the file is to be decoded whole, when the window holds none.</summary>
    private static bool CopyTail(Job j, ReadOnlySpan<byte> raw, DdsReader.Info info, int origin)
    {
        if (!DdsReader.Preview(raw, in info, origin, out TexDecode.Picture p)) return false;
        Take(j, in p);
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
        if (_stand.Locate is { } stand) return stand(resref, resType, raw: false, out loc, out _, out why);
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

    /// <summary>The frame's own point: delete what retired, upload what the worker finished and mint its
    /// handle. Nothing else mints a bindless handle, and nothing else here touches the table or the engine:
    /// the result is published for <see cref="Tick"/> to file.</summary>
    internal static void Drain()
    {
        // FIRST, ahead of the deletes: a record still holding a dead handle must stop before anything here
        // can be followed by a draw. The colour frame runs this before it binds a target, so this is the
        // frame's earliest point at which the renderer's tables may be touched.
        // Only names queued BEFORE the handle drain: a name's handle is queued ahead of it, so each of these
        // has gone non-resident before its delete.
        long drainStart = Ticks();
        TexDevice dev = Device;
        int graves;
        lock (_lock) graves = _h->Graves;
        ZeroDyingHandles();
        for (; graves > 0; graves--)
        {
            uint dead;
            lock (_lock) { if (_h->Graves == 0) break; dead = cxrs_slots_next_grave(); }
            // The handle went non-resident above, but the frames in flight were submitted holding it.
            dev.Forget(dead);
        }
        bool hold = LightmapBake.Hold;
        PollAsyncUploads(dev);
        bool useAsync = !hold && dev.HasTransfer;
        long budget = (long)(UploadBudgetMs * System.Diagnostics.Stopwatch.Frequency / 1000.0);
        lock (_gate) cxrs_work_begin_drain(hold ? 1 : 0, useAsync ? 1 : 0, drainStart, budget);
        bool woke = DrainLane(dev, Lane.Urgent, useAsync: false);
        woke |= DrainLane(dev, Lane.Fast, useAsync);
        woke |= DrainLane(dev, Lane.Full, useAsync);
        if (woke) lock (_gate) Monitor.PulseAll(_gate);
        if (useAsync)
        {
            List<uint> refused = _done.Tags;
            refused.Clear();
            dev.Submit(refused);
            foreach (uint tag in refused)
            {
                if (!Moved(tag, out Landed l, out _, out _)) continue;
                dev.Abandon(tag);
                Publish(new Landed(l.Id, l.Revision, 0, 0, 0, TexCoverage.Unknown, null, false, "the transfer queue refused the async upload", Retry: true));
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
    private static void PollAsyncUploads(TexDevice dev)
    {
        if (dev.Renewed())
            lock (_gate) { cxrs_work_drop_moving(); SweepDropped(); }
        if (!dev.HasTransfer) return;
        List<uint> done = _done.Tags;
        done.Clear();
        if (dev.Poll(done) <= 0) return;
        foreach (uint tag in done)
        {
            if (!Moved(tag, out Landed l, out Words note, out MovingRow row)) continue;
            int i = l.Id.Index;
            bool current;
            lock (_lock) current = CurrentImage(l.Id, l.Revision) && !(_name[i] != 0 && !_preview[i]);
            if (!current)
            {
                dev.Abandon(tag);
                continue;
            }
            if (!dev.Complete(tag))
            {
                Publish(new Landed(l.Id, l.Revision, 0, 0, 0, TexCoverage.Unknown, null, false, "device changed during async upload", Retry: true));
                continue;
            }
            if (!l.Preview)
                lock (_lock) SetMeanLocked(l.Id, l.Revision, row.Mean, row.MeanOk != 0);
            ulong handle = MintHandle(l.Name, note.Resref ?? "");
            if (FramePump.Debug)
                _log?.Always($"TexRegistry: [gpudebug] minted async \"{note.Resref}\" tex {l.Name} {note.W}x{note.H} levels {note.Levels} handle 0x{handle:x}");
            Publish(l with { Handle = handle });
        }
    }

    /// <summary>The sampler changes <see cref="RequestSampler"/> recorded. A handled texture is frozen, so the
    /// slot moves to a copy with the new state and a new handle; the old name retires through the graveyard.
    /// A slot that is not resident yet keeps its wish: the upload reads the same columns.</summary>
    private static void ApplySamplerWishes()
    {
        int left;
        lock (_lock) left = _h->Sampler;
        while (left > 0)
        {
            SlotWish w;
            lock (_lock) if (cxrs_slots_next_wish(&left, &w) == 0) return;
            int i = w.Slot;
            uint target = Device.NewName();
            if (target == 0)
            {
                if (LoudOnce("clone")) _log?.Always($"TexRegistry: the sampler change on \"{NameAt(i)}\" could not copy the texture -- it keeps the state it was minted with");
                continue;
            }
            if (!Device.Clone(w.Name, target, (w.Sampler & SamplerAxes.Clamp) != 0, (w.Sampler & SamplerAxes.Nearest) != 0, (w.Sampler & SamplerAxes.Mipmap) != 0))
            {
                if (Device.Has(w.Name))
                    lock (_lock) cxrs_slots_wish_again(i, w.Name);
                continue;
            }
            ulong fresh = MintHandle(target, NameAt(i) ?? "");
            lock (_lock)
            {
                if (!PublishClone(i, w.Name, target, fresh)) continue;
                lock (_gate) cxrs_work_remint(TexId.Make(i, _gen[i]));
            }
        }
    }

    /// <summary>Moves slot <paramref name="i"/> from <paramref name="name"/> to its sampler copy, unless a reset or
    /// the last release reached the slot while the copy was made: then the copy is freed. Caller holds <see cref="_lock"/>.</summary>
    private static bool PublishClone(int i, uint name, uint target, ulong fresh)
        => cxrs_slots_take_copy(i, name, target, fresh, _handle[i] == 0 && _name[i] == name ? Device.HandleOf(name) : 0) != 0;

    private static void SetMeanLocked(TexId id, uint revision, Job j) => SetMeanLocked(id, revision, j.Mean, j.MeanOk);
    private static void SetMeanLocked(TexId id, uint revision, System.Numerics.Vector3 mean, bool ok)
        => cxrs_slots_set_mean(id.Value, revision, ok ? &mean : null);

    /// <summary>The anisotropy every linear mipmapped texture gets: the player's <c>post.aniso</c> level, bound at
    /// launch because a sampler is minted with its texture. Sampler creation clamps it to the device's ceiling.</summary>
    internal static int Aniso => Post.Aniso.Boot;

    /// <summary>Is this the image the slot still wants: the same tenant, and no reset since the job read it? A
    /// <see cref="TexId"/> outlives several images when a server's texture override changes its file. Caller holds <see cref="_lock"/>.</summary>
    private static bool CurrentImage(TexId id, uint revision)
        => Valid(id) && _revision[id.Index] == revision;

    /// <summary>One finished job, uploaded (over the transfer lane with <paramref name="useAsync"/>, when eligible) and published,
    /// at the frame's own point.</summary>
    private static void Finish(Job j, bool useAsync = false)
    {
        if (j.Skipped) return;
        int i = j.Slot;
        if ((uint)i >= MaxSlots) return;
        TexId id = j.Id;
        lock (_lock) if (!CurrentImage(id, j.Revision) || (_name[i] != 0 && !_preview[i])) return;
        if (j.Why != null) { Publish(new Landed(id, j.Revision, 0, 0, 0, TexCoverage.Unknown, null, false, j.Why, Retry: j.Retry, AutoRetry: j.AutoRetry)); return; }
        if (useAsync && AsyncTransferEligible(j))
        {
            uint dst = Device.NewName();
            uint tag;
            lock (_gate) tag = cxrs_work_next_tag();
            string? asyncWhy = Device.Begin(j, dst, tag, out bool parked, out bool noStaging);
            if (!noStaging)
            {
                if (asyncWhy != null)
                {
                    Publish(new Landed(id, j.Revision, 0, 0, 0, TexCoverage.Unknown, null, false, asyncWhy, Retry: true));
                    return;
                }
                if (parked)
                {
                    if (!j.Tail) lock (_lock) SetMeanLocked(id, j.Revision, j);
                    ulong parkedHandle = MintHandle(dst, j.Resref);
                    Publish(new Landed(id, j.Revision, dst, parkedHandle, j.Bytes, j.Cov, j.BumpyShinyTarget, j.EnvMap, null, j.Tail, j.CovWhy, PltLayers: j.PltLayers, Holes: j.CovHoles, Graded: j.CovGraded));
                    return;
                }
                Moves(tag, new Landed(id, j.Revision, dst, 0, j.Bytes, j.Cov, j.BumpyShinyTarget, j.EnvMap, null, j.Tail, j.CovWhy, PltLayers: j.PltLayers, Holes: j.CovHoles, Graded: j.CovGraded), j);
                return;
            }
        }
        uint name = Device.Upload(j, out string? why);
        if (name == 0) { Publish(new Landed(id, j.Revision, 0, 0, 0, TexCoverage.Unknown, null, false, why ?? "the driver refused the upload", Retry: true)); return; }
        if (!j.Tail) lock (_lock) SetMeanLocked(id, j.Revision, j);
        FileCycle(j);
        FileArturo(j);
        ulong handle = MintHandle(name, j.Resref);
        if (FramePump.Debug)
            _log?.Always($"TexRegistry: [gpudebug] minted \"{j.Resref}\" tex {name} fmt 0x{j.GlFmt:x} {j.W}x{j.H} levels {j.Levels} handle 0x{handle:x}");
        Publish(new Landed(id, j.Revision, name, handle, j.Bytes, j.Cov, j.BumpyShinyTarget, j.EnvMap, null, j.Tail, j.CovWhy, PltLayers: j.PltLayers, Holes: j.CovHoles, Graded: j.CovGraded));
    }

    /// <summary>Every result the drain published since the last <see cref="Tick"/>, in order.</summary>
    private static void FileLanded()
    {
        while (NextLanded(out Landed l)) FileArrival(l);
    }

    /// <summary>One upload's result filed on the game thread; a result for an image the slot no longer wants
    /// frees what it made instead.</summary>
    private static void FileArrival(in Landed l)
    {
        TexId id = l.Id;
        if ((uint)id.Index >= MaxSlots) return;
        SlotArrival what;
        lock (_lock) what = cxrs_slots_arrive(id.Value, l.Revision, l.Name, l.Handle, l.Why != null ? 1 : 0, l.Preview ? 1 : 0);
        if (what == SlotArrival.Stale) return;
        if (l.Why != null)
        {
            // A store that was locked: the slot goes on loading, and is offered again in a while.
            if (l.AutoRetry)
                lock (_lock) if (cxrs_slots_wait_busy(id.Value, l.Revision, what == SlotArrival.FileUrgent ? 1 : 0, _clk.Clock.NowMs) != 0) return;
            Fail(id.Index, l.Why, l.Retry);
            return;
        }
        lock (_lock) cxrs_slots_end_busy(id.Index);
        if (l.Preview)
        {
            LandPreview(id, l.Name, l.Handle, l.Cov, l.Holes, l.Graded);
            if (!_urgentQueued[id.Index]) Enqueue(id.Index);
        }
        else Land(id, l.Name, l.Bytes, l.Handle, l.Cov, IsCubeMapTarget(l.BumpyShinyTarget), l.EnvMap, l.CovWhy, l.PltLayers, l.Holes, l.Graded);
    }

    /// <summary>Re-enqueue any transient busy retries whose backoff has elapsed. Game thread.</summary>
    private static void DrainBusyRetries()
    {
        int at;
        lock (_lock) at = cxrs_slots_busy_waiting();
        if (at == 0) return;
        long now = _clk.Clock.NowMs;
        while (at > 0)
        {
            SlotBusyDue due;
            lock (_lock) if (cxrs_slots_next_busy(&at, now, &due) == 0) return;
            if (due.Urgent != 0) PromoteUrgent(due.Id);
            else Enqueue(due.Id.Index, priority: false);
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
        if (Renderer.On && !PltPalettes.Loaded && _stand.Locate == null) PltPalettes.LoadDefaults();
        while (true)
        {
            TexId r;
            lock (_gate) r = cxrs_work_next_reminted();
            if (r.IsNull) break;
            lock (_lock) cxrs_slots_tell(r.Index);
        }
        FileLanded();
        DrainBusyRetries();
        // After draining arrivals so a mask landing on this tick moves CasterPass on this tick rather than a frame late.
        OverrideReset.Tick();
        while (true)
        {
            TexId next;
            lock (_gate) next = cxrs_work_next_waiting();
            if (next.IsNull) break;
            int i = next.Index;
            lock (_lock)
            {
                if (_pend[i] != PendWaiting) continue;   // released and re-acquired, or retired, while it waited
                cxrs_slots_set_pend(i, PendNone);
            }
            Enqueue(i);
        }
        EvictPastBudget();
        SayLostDependents();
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
        _log?.Info($"texcov: \"{_called[i] ?? ""}\" {covWhy ?? $"no route recorded -> {cov}"}{env}");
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
            var image = new SlotImage
            {
                Name = name, Handle = handle, Bytes = bytes, Cov = cov, Bumpy = bumpyShiny, EnvMap = envMap, PltLayers = pltLayers, Holes = holes, Graded = graded,
            };
            cxrs_slots_land(id.Value, &image);
        }
    }

    /// <summary>Queue a synthetic arrival so a self-check exercises <see cref="Tick"/>'s
    /// drain-before-reset ordering without a worker thread.</summary>
    internal static void QueueLandForCheck(TexId id, uint name, long bytes, ulong handle = 0,
                                           TexCoverage cov = TexCoverage.Unknown, bool preview = false,
                                           byte holes = 0, byte graded = 0)
    {
        uint rev;
        lock (_lock)
        {
            if (!Valid(id)) return;
            rev = _revision[id.Index];
        }
        Publish(new Landed(id, rev, name, handle, bytes, cov, null, false, null, Preview: preview, Holes: holes, Graded: graded));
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
            var image = new SlotImage { Name = name, Handle = handle, Cov = cov, Holes = holes, Graded = graded };
            cxrs_slots_land_preview(id.Value, &image);
        }
    }

    /// <summary>The load failed. Loud once per resref, counted after that, and the slot keeps the white
    /// stand-in as an explicit state -- never a quiet hole. A <paramref name="retry"/> failure (the upload, not the
    /// file) loads again when asked for after <see cref="RetryMs"/>. Game thread.</summary>
    internal static void Fail(int i, string why, bool retry = false)
    {
        string name; TexKind kind;
        lock (_lock)
        {
            name = NameAt(i) ?? "?"; kind = _kind[i];
            cxrs_slots_fail(i, retry ? _clk.Clock.NowMs + RetryMs : 0);
            SweepLocked();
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
        return Device.HandleOf(name);
    }

    // ---- budget ----

    /// <summary>ADR 0023's budget: the period's shared texture budget, which <see cref="TexBudget.BeginPeriod"/>
    /// works out from <c>alloy.texcache</c> and the device's live figures.</summary>
    internal static long BudgetBytes() => TexBudget.Bytes;

    /// <summary>The bytes the world textures hold on the device, resident and idle.</summary>
    private static long HeldLocked() => _h->ResidentBytes + _h->IdleBytes;
    /// <inheritdoc cref="HeldLocked"/>
    internal static long HeldBytes { get { lock (_lock) return HeldLocked(); } }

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
                if (_refs[i] == _tally.Refs[i]) sum += _bytes[i];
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
        lock (_lock) TrimLocked(BudgetBytes() - bytes);
    }

    /// <summary>Retires idle textures, oldest first, until what is held fits <paramref name="bytes"/> or none is left.</summary>
    private static void TrimLocked(long bytes)
    {
        if (_h->IdleHead < 0 || HeldLocked() <= bytes) return;
        cxrs_slots_trim(bytes);
        SweepLocked();
    }

    /// <summary>Every idle texture let go now, oldest first, whatever the budget: the bytes that freed. Game thread;
    /// the names go to the graveyard for the drain.</summary>
    internal static long EvictIdle()
    {
        lock (_lock)
        {
            long freed = cxrs_slots_trim_idle();
            SweepLocked();
            return freed;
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
                TrimLocked(budget);
                if (HeldLocked() <= budget) { TexBudget.NoteOver(0); return; }
            }
            if (!(_stand.EvictModel?.Invoke() ?? ModelCache.EvictLeastRecent())) break;
            TexBudget.CountEvicted();
        }
        lock (_lock) TexBudget.NoteOver(HeldLocked() - budget);
    }

    /// <summary>Terminal per session (<c>docs/owned-resource-lifetimes.md</c>): every name and handle this
    /// registry held is gone with the device, so they are FORGOTTEN rather than deleted, graveyard included.
    /// A slot something still references reloads on the next <see cref="Tick"/>; an idle one is retired, its
    /// whole value having been the name it no longer has. The slots keep their resrefs.</summary>
    internal static void ContextLost()
    {
        lock (_lock)
        {
            lock (_gate)
            {
                // Every slot in use is queued again below, so a job on its way would only load it twice.
                cxrs_work_device_lost();
                SweepDropped();
                Device.DropTransfers();
            }
            // Forgotten, not buried: a queued name or handle of the lost device must not meet one the next device makes.
            var again = new int[MaxSlots];
            int n;
            fixed (int* p = again) n = cxrs_slots_context_lost(p, again.Length);
            SweepLocked();
            for (int k = 0; k < n; k++) Waits(again[k]);
        }
    }
}
