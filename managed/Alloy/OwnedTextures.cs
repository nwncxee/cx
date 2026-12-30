using System;
using System.Collections;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The textures Alloy DRAWS FROM, uploaded by Alloy from the engine's DECODED PIXELS at its upload
/// funnel, in the ENGINE's context: Alloy's own upload (<see cref="UploadOwn"/>) stands in for the engine's and
/// the engine's cell names Alloy's texture. Resources are keyed on content, never a GL name; residency tables
/// live in Rust (<c>cx_host::services::alloy::owned_textures</c>); lifecycle in docs/owned-resource-lifetimes.md.</summary>
internal static unsafe partial class OwnedTextures
{
    /// <summary>One Alloy-owned texture: the resource behind a content key. <c>Gen</c> counts how many times
    /// the engine has re-uploaded this resource.</summary>
    private readonly struct Entry
    {
        internal readonly uint Owned;
        internal readonly long Bytes;
        internal readonly uint Gen;
        /// <summary>ADR 0023: the drip frame this resource lost its last index entry on; 0 = indexed (in use).</summary>
        internal readonly int Idle;
        internal Entry(uint owned, long bytes, uint gen, int idle = 0) { Owned = owned; Bytes = bytes; Gen = gen; Idle = idle; }
    }

    // ---- Rust-backed table views (preserve exact SelfCheck / SelfCheckCache surface with zero runtime Dictionary churn) ----

    private sealed class RustResView : IEnumerable<KeyValuePair<ulong, Entry>>
    {
        public void Clear() => RustHost.P19TexResClear();
        public bool ContainsKey(ulong key) => RustHost.P19TexResContains(key);
        public bool TryGetValue(ulong key, out Entry e)
        {
            if (RustHost.P19TexResGet(key, out RustOwnedResEntryPod p))
            {
                e = new Entry(p.Owned, p.Bytes, p.Gen, p.Idle);
                return true;
            }
            e = default;
            return false;
        }
        public Entry this[ulong key]
        {
            get => TryGetValue(key, out Entry e) ? e : throw new KeyNotFoundException();
            set => RustHost.P19TexResSet(new RustOwnedResEntryPod { Key = key, Owned = value.Owned, Bytes = value.Bytes, Gen = value.Gen, Idle = value.Idle });
        }
        public IEnumerator<KeyValuePair<ulong, Entry>> GetEnumerator()
        {
            int n = RustHost.P19TexResLen();
            if (n == 0) yield break;
            var buf = new RustOwnedResEntryPod[n];
            int got = RustHost.P19TexResCopyAll(buf);
            for (int i = 0; i < got; i++)
                yield return new KeyValuePair<ulong, Entry>(buf[i].Key, new Entry(buf[i].Owned, buf[i].Bytes, buf[i].Gen, buf[i].Idle));
        }
        IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();
    }

    private sealed class RustIndexView : IEnumerable<KeyValuePair<int, ulong>>
    {
        public void Clear() => RustHost.P19TexIndexClear();
        public bool ContainsKey(int etid) => RustHost.P19TexIndexContains(etid);
        public bool TryGetValue(int etid, out ulong key) => RustHost.P19TexIndexGet(etid, out key);
        public ulong this[int etid]
        {
            get => TryGetValue(etid, out ulong k) ? k : throw new KeyNotFoundException();
            set => RustHost.P19TexIndexSet(etid, value);
        }
        public IEnumerator<KeyValuePair<int, ulong>> GetEnumerator()
        {
            int n = RustHost.P19TexIndexLen();
            if (n == 0) yield break;
            var buf = new RustOwnedIndexEntryPod[n];
            int got = RustHost.P19TexIndexCopyAll(buf);
            for (int i = 0; i < got; i++)
                yield return new KeyValuePair<int, ulong>(buf[i].Etid, buf[i].Key);
        }
        IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();
    }

    private sealed class RustOwnedView : IEnumerable<uint>
    {
        public void Clear() => RustHost.P19TexOwnedSetClear();
        public bool Add(uint name) => RustHost.P19TexOwnedSetAdd(name);
        public IEnumerator<uint> GetEnumerator()
        {
            int n = RustHost.P19TexOwnedSetLen();
            if (n == 0) yield break;
            var buf = new uint[n];
            int got = RustHost.P19TexOwnedSetCopyAll(buf);
            for (int i = 0; i < got; i++) yield return buf[i];
        }
        IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();
    }

    private sealed class RustBorrowedView : IEnumerable<int>
    {
        public int Count => RustHost.P19TexBorrowedLen();
        public void Clear() => RustHost.P19TexBorrowedClear();
        public bool Add(int tid) => RustHost.P19TexBorrowAdd(tid);
        public IEnumerator<int> GetEnumerator()
        {
            int n = RustHost.P19TexBorrowedLen();
            if (n == 0) yield break;
            var buf = new int[n];
            int got = RustHost.P19TexBorrowedCopyAll(buf);
            for (int i = 0; i < got; i++) yield return buf[i];
        }
        IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();
    }

    private sealed class RustPendingView
    {
        public int Count => RustHost.P19TexPendingLen();
        public uint this[int idx] => RustHost.P19TexPendingAt(idx);
        public void RemoveRange(int start, int count) => RustHost.P19TexPendingRemoveRange(start, count);
    }

    /// <summary>Content key -> Alloy's texture (Rust-backed view).</summary>
    private static readonly RustResView _res = new();
    /// <summary>Engine GL name -> content key (Rust-backed view).</summary>
    private static readonly RustIndexView _index = new();
    /// <summary>Owned texture name set (Rust-backed view).</summary>
    private static readonly RustOwnedView _owned = new();
    /// <summary>Distinct borrowed engine texture names (Rust-backed view).</summary>
    private static readonly RustBorrowedView _borrowed = new();
    /// <summary>Pending retired owned texture names (Rust-backed view).</summary>
    private static readonly RustPendingView _pending = new();

    private static ExtenderLog? _log;
    private static bool _armed
    {
        get => RustHost.P19TexIsArmed();
        set => RustHost.P19TexSetArmed(value);
    }

    /// <summary>Is the owned-texture path live? Read by the handle cache, which changes its invalidation
    /// discipline entirely on the answer (see <c>Issue.WipeHandles</c>).</summary>
    internal static bool Armed => RustHost.P19TexIsArmed();

    /// <summary>A self-check's own arming, which it restores with the answer: off stands the device down for
    /// textures, so a check of the no-device path runs on a machine that has one.</summary>
    internal static bool ArmForCheck(bool on) => RustHost.P19TexSetArmed(on);

    /// <summary>Engine textures Alloy samples BORROWED, distinct by GL name.</summary>
    internal static int Borrowed => RustHost.P19TexBorrowedLen();

    /// <summary>The high-water figure the <c>/knobs</c> residency line reports, in MiB.</summary>
    internal static long PeakMib => RustHost.P19TexGetStatsSnap().PeakBytes / OneMiB;

    /// <summary>Wired once from <see cref="AlloyRenderer"/>'s init, before any frame runs.</summary>
    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        _engBoundTex = (uint*)Native.Sym(SymbolMap.GlBoundTextures);
        if (_engBoundTex == null)
            log.Info("OwnedTextures: GLRender::m_boundTextures unresolved -- a name that dies outside the engine's DeleteTextures leaves its bind cache stale (#461)");
        bool wanted = Renderer.OwnedTex.Boot;
        bool bcnWanted = Renderer.Bcn.Boot;
        int transBudget = Renderer.BcnDrip.Boot;
        int budgetCfgMb = Renderer.TexCache.Boot;
        bool single = Renderer.TexSingle.Boot;
        int texDelete = Renderer.TexDelete.Boot;
        bool handleDrop = Renderer.HandleDrop.Boot;
        RustHost.P19TexConfigureBoot(wanted, bcnWanted, transBudget, budgetCfgMb, single, texDelete, handleDrop);
        DdsReader.Attach(log);
        TexLoad.Attach(log);
        if (wanted)
            log.Info(bcnWanted
                ? "OwnedTextures: BCn transcode armed -- uncompressed uploads are re-encoded BC1/BC3 (alloy.bcn=0 in cx.cfg to keep them raw)"
                : "OwnedTextures: BCn transcode off (alloy.bcn=0) -- uncompressed uploads stay raw");
        if (wanted) _pltOnGpu = (int*)Native.Sym(SymbolMap.PltOnGpu);
        if (wanted)
        {
            log.Info(_pltOnGpu != null
                ? "OwnedTextures: PLT compositing forced to the CPU -- player-character and tinted-creature "
                + "textures reach the upload funnel and become ownable"
                : "OwnedTextures: g_bGeneratePLTOnGPU unresolved -- PLT textures stay GPU-composited and BORROWED");
            KeepPltOnCpu();
        }
        log.Info(wanted
            ? "OwnedTextures: armed -- Alloy uploads from the engine's decoded pixels (alloy.ownedtex=0 to draw from engine ids)"
            : "OwnedTextures: stood down (alloy.ownedtex=0) -- owned draws sample engine texture ids");
        FrameRegistry.Global.Register(FramePhase.Start, 20, Maintain, "OwnedTextures.maintain", log);
    }

    /// <summary>Once a frame inside the engine's present, where the engine's context is current and this is
    /// the only thread that writes these tables.</summary>
    private static void Maintain()
    {
        RustHost.P19TexDripTick();
        RefreshPreContext();
        CensusSettleCheck();
        DripTranscodes();
        DdsReader.Tick();
        TexLoad.Drip();
        ModelLoad.Drip();
        TexStream.Tick();
    }

    /// <summary>Chain the two engine funnels this table lives on: UPLOAD and DELETE.</summary>
    internal static void Install(ExtenderLog log, HookService hooks)
    {
        if (!Armed) return;
        _origCreate = hooks.InstallRiCreateTexture(&OnCreateTexture);
        log.Info(_origCreate != null
            ? "OwnedTextures: watching RenderInterface::CreateTexture -- Alloy uploads every engine texture from its decoded pixels"
            : "OwnedTextures: CreateTexture not installed -- every texture is BORROWED (owned draws sample engine ids)");

        _origDelete = hooks.InstallRiDeleteTextures(&OnDeleteTextures);
        _origBuildAndStoreTexture = hooks.InstallAurTextureBuildAndStoreTexture(&OnBuildAndStoreTexture);
        _znam = EngineFn.OperatorNewArray;
        int cfgMb = RustHost.P19TexGetBudgetCfgMb();
        log.Info(_origBuildAndStoreTexture != null && _znam != null
            ? $"OwnedTextures: watching CAurTextureBasic::BuildAndStoreTexture -- a resident texture is handed back without a read, decode or upload (alloy.texcache {(cfgMb < 0 ? "auto" : cfgMb.ToString())})"
            : "OwnedTextures: BuildAndStoreTexture not hooked or operator new[] unresolved -- textures are kept across the world edge but every build is cold");
        log.Info(_origDelete != null
            ? "OwnedTextures: watching RenderInterface::DeleteTextures -- a tid stops resolving the moment it stops meaning its resource"
            : "OwnedTextures: DeleteTextures not installed -- a recycled engine name will resolve the previous area's resource");

        if (_pltOnGpu != null)
        {
            _origGlImageBasic = hooks.InstallAurTextureGlImageBasic(&OnGlImageBasic);
            _origConstructImage = hooks.ChainAurTextureConstructImage(&OnConstructImage, ConstructPriority);
            log.Info(_origConstructImage != null && _origGlImageBasic != null
                ? "OwnedTextures: GPU-PLT held at zero on both readers -- an options-apply that re-enables it "
                + "cannot rebuild a character outside the upload funnel any more (#358)"
                : "OwnedTextures: a GPU-PLT reader did not install -- the flag is only re-asserted per frame, so "
                + "an options-apply can still rebuild PLT textures GPU-side and leave them BORROWED (#358)");
        }
        TexStream.Install(log, hooks);
        ModelLoad.Install(log, hooks);
    }

    private static AurTextureConstructImageFn* _origConstructImage;
    /// <summary>Outside <see cref="RasterReader"/>'s link on the same function: the hold covers its work too.</summary>
    private const int ConstructPriority = 50;
    private static AurTextureGlImageBasicFn _origGlImageBasic;

    [UnmanagedCallersOnly]
    private static void OnConstructImage(IntPtr tex)
    {
        KeepPltOnCpu();
        (*_origConstructImage)(tex);
        if (Db.PltVerify.On) Db.PltVerify.Offer(tex);
    }

    [UnmanagedCallersOnly]
    private static int OnGlImageBasic(IntPtr tex, byte useSubImage)
    {
        KeepPltOnCpu();
        return _origGlImageBasic != null ? _origGlImageBasic(tex, useSubImage) : 0;
    }

    private static RiCreateTextureFn _origCreate;
    private static RiDeleteTexturesFn _origDelete;
    private static long _retired
    {
        get => RustHost.P19TexGetRetired();
        set => RustHost.P19TexSetRetired(value);
    }

    /// <summary>The name byte the key hashes from: <see cref="CAurTextureBasic.ResolvedName"/>.</summary>
    private static byte* NameOf(IntPtr tex) => (byte*)Unsafe.AsPointer(ref new CAurTextureBasic(tex).ResolvedName);

    private static uint* _engBoundTex;
    private const int EngTexStages = 16;

    /// <summary>What the engine's own DeleteTextures would have done with this name. Cold; 16 compares.</summary>
    private static void ScrubEngineBoundCache(uint name)
    {
        if (_engBoundTex == null || name == 0) return;
        for (int i = 0; i < EngTexStages; i++)
            if (_engBoundTex[i * 2 + 1] == name) _engBoundTex[i * 2 + 1] = 0;
    }

    [UnmanagedCallersOnly]
    private static void OnCreateTexture(IntPtr tex, byte useSubImage, int cell)
    {
        long t0 = FrameZones.Now;
        bool single = RustHost.P19TexIsSingle();
        bool handled = single && Adopt(tex, cell, single: true);
        if (!handled)
        {
            if (_origCreate != null) _origCreate(tex, useSubImage, cell);
            if (!single) Adopt(tex, cell, single: false);
        }
        FrameZones.Add(FrameZones.Zone.Tex, t0);
        FrameZones.Count(FrameZones.Ev.TexUpload);
    }

    /// <summary>The upload handler's body, split out so <see cref="SelfCheck"/> can exercise it.</summary>
    private static bool Adopt(IntPtr tex, int cell, bool single)
    {
        if (!Armed || _origCreate == null) return false;
        if (!AurTex.IsBasic(tex)) return false;

        var b = new CAurTextureBasic(tex);
        uint* cells = (uint*)b.CellNames;
        int nx = b.NumX, ny = b.NumY;
        if (cells == null || nx <= 0 || ny <= 0 || cell < 0) return false;
        long totalCells = (long)nx * ny;
        if (cell >= totalCells) return false;
        int etid = (int)cells[cell];
        if (etid <= 0) return false;
        if (!RustHost.P19TexValidateGridCell(nx, ny, cell)) { Declined(etid, Borrow.Grid); return false; }
        int n = (int)totalCells;
        FreshName((uint)etid);

        if (!FramePump.Available)
        {
            Declined(etid, Borrow.PreContext);
            RustHost.P19TexBorrowAdd(etid);
            return false;
        }

        ulong key = Key(tex, cell);
        uint dst = UploadOwn(tex, cell, out uint err, out Decline why);
        bool empty = dst == 0 && single && why == Decline.EngineToo;
        if (empty) dst = UploadEmpty(tex);
        if (dst == 0)
        {
            Declined(etid, why == Decline.Oversize ? Borrow.Oversize : single ? Borrow.Refused : Borrow.StoodDown);
            if (_diagLeft > 0)
            {
                _diagLeft--;
                _log?.Info($"OwnedTextures: tid {etid} {(single ? "left to the engine" : "borrowed")} -- "
                         + (why == Decline.Oversize ? $"level 0 is past GL_MAX_TEXTURE_SIZE ({MaxTexSize()}), which the engine's upload downsamples to fit"
                            : err != 0 ? $"Alloy's upload gave 0x{err:x}" : $"not a shape Alloy uploads ({TexScan.Describe(tex)})"));
            }
            RustHost.P19TexBorrowAdd(etid);
            return false;
        }
        if (empty && RustHost.P19TexBorrowIncEmpty() <= EmptyDiag)
            _log?.Always($"OwnedTextures: tid {etid} drawn EMPTY -- the engine's own upload produces no pixels for it "
                       + $"either ({TexScan.Describe(tex)})");
        long bytes = Measure(dst);
        bool bcnActive = RustHost.P19TexTransSnap().BcnActive != 0;
        bool wantBcn = bcnActive && b.CompressedSize == 0 && tex != RasterReader.Unpacked;
        bool scanned = TexScan.Scan(tex, cell, CoverageAlpha, wantBcn, out TexScan.Result scan);

        if (single)
        {
            cells[cell] = dst;
            if (cell == 0) b.GlId = (int)dst;
            RustHost.P19TexMarkSingleAdopt((uint)etid, dst, Renderer.OnVulkan);
            etid = (int)dst;
        }
        Replace(key, etid, dst, bytes);
        Census(tex, bytes, 0, n, cell);
        HighWater();
        RustHost.P19TexSetStat(dst, scanned, scan.Holes, scan.Graded);
        if (AlloyCensus._dumpTex != null && AlloyCensus.TexName(tex).Contains(AlloyCensus._dumpTex, StringComparison.OrdinalIgnoreCase))
            _log?.Info($"[dumpframe] SCAN tex={AlloyCensus.TexName(tex)} cell={cell} scanned={scanned} compressed={b.CompressedSize != 0} refusedFmt={TexScan.LastRefusedFormat} holes={scan.Holes:F2} graded={scan.Graded:F2} {scan.W}x{scan.H} owned={dst}");
        if (wantBcn && scan.Rgba is { } pixels)
        {
            // Interface art and portraits draw texel for pixel, where a block's colour error shows, and are too small to save by it.
            if ((long)scan.W * scan.H > (scan.Mips ? WholeMipTexels : WholeTexels)) EnqueueTranscode(key, etid, dst, bytes, pixels, scan.W, scan.H, scan.Mips);
            else TexScan.PixelPool.Return(pixels);
        }
        return true;
    }

    /// <summary>For the period line: how many textures came down the one-upload path rather than the engine's
    /// copy plus Alloy's, and what the DDS formats did.</summary>
    internal static string UploadNote()
    {
        RustOwnedStatsSnap s = RustHost.P19TexGetStatsSnap();
        return $"single upload {(RustHost.P19TexIsSingle() ? "on" : "off")} ({s.SingleUploads} textures{DdsFormatNote(in s)}, "
             + $"{s.CutoutChains} alpha-weighted chain(s))";
    }

    /// <summary>The hole and graded-alpha fractions of an owned name (or of the owned copy behind an engine tid).</summary>
    internal static bool TryHoles(int tid, out float holes, out float graded)
    {
        holes = 1f; graded = 0f;
        if (!RustHost.P19TexTryStat(tid, out RustOwnedTexStatPod st)) return false;
        holes = st.Holes; graded = st.Graded;
        return true;
    }

    /// <summary>Adopt a freshly uploaded texture as the resource behind <paramref name="key"/>, retiring
    /// whatever held that key before.</summary>
    private static void Replace(ulong key, int etid, uint owned, long bytes, bool preserveIdle = false)
    {
        RustOwnedReplaceOut r = RustHost.P19TexReplace(key, etid, owned, bytes, preserveIdle);
        if (r.Swapped != 0) AlloyRenderer.NoteOwnedNameSwapped(r.OldOwned, owned);
    }

    /// <summary>64-bit FNV-1a over resolved name (ASCII lower-cased) and PLT scheme array, cell in low 16 bits.</summary>
    private static ulong Key(IntPtr tex, int cell)
    {
        byte* nm = NameOf(tex);
        int nameLen = 0;
        if (nm != null) while (nameLen < 256 && nm[nameLen] != 0) nameLen++;
        var b = new CAurTextureBasic(tex);
        int n = b.SchemeCount;
        int* sch = (int*)b.Schemes;
        if (sch == null || n < 0) n = 0;
        return RustHost.P19TexContentKey(nm, nameLen, sch, n, (uint)cell);
    }

    /// <summary>The atlas cell's field in a key; <see cref="MaxCells"/> is what the funnels refuse past it.</summary>
    private const ulong CellMask = 0xFFFF;   // not-an-offset: key bit field
    private const int MaxCells = (int)CellMask + 1;

    /// <summary>How much VRAM <paramref name="tex"/> occupies, over every level its image holds.</summary>
    private static long Measure(uint tex) => VkTextures.Bytes(tex);

    /// <summary>The NAME edge: the objects went with the device. Names are dropped and nothing is deleted.</summary>
    internal static void ContextLost()
    {
        RustHost.P19TexContextLost();
        _borrowState = new BorrowState();
        DropTranscodes();
        Issue.ForgetHandles();
    }
}
