using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The delete path: the engine's texture-delete funnel, the filter that keeps a retired resource for the
/// cache, and the bracket drain that frees names and drops dead bindless handles. All retire/defer-ring tables
/// live in Rust (<c>cx_host::services::alloy::owned_textures</c>).</summary>
internal static unsafe partial class OwnedTextures
{
    private static int _diagLeft = 8;
    private const int MaxLevels = 16;
    private const long OneMiB = 1024 * 1024;

    /// <summary>Reusable scratch buffers for <see cref="Drain"/> and <see cref="DropDeadHandles"/> so
    /// frames with retired names allocate nothing after warmup.</summary>
    private sealed class DrainScratchState
    {
        public uint[] DueBuf = new uint[256];
        public uint[] DueVkBuf = new uint[128];
        public uint[] PendBuf = new uint[256];
        public uint[] HandleBuf = new uint[256];
        public uint[] ForgetBuf = new uint[128];
        public readonly List<uint> PendingList = new(256);
        public readonly HashSet<uint> HandleSet = new(256);

        public static uint[] Ensure(ref uint[] buf, int need)
        {
            if (buf.Length < need) buf = new uint[Math.Max(need, buf.Length * 2)];
            return buf;
        }
    }

    private static readonly DrainScratchState _drainScratch = new();

    [UnmanagedCallersOnly]
    private static void OnDeleteTextures(uint n, uint* names)
    {
        if (names != null)
            for (uint i = 0; i < n; i++) GuiPassVk.ForgetEngine(names[i]);
        if (Budget() > 0 && names != null && n > 0 && n <= 4096)
        {
            uint* pass = stackalloc uint[(int)n];
            FilterRetire(n, names, out uint passN, pass);
            if (passN > 0 && _origDelete != null) _origDelete(passN, pass);
            return;
        }
        Retire(n, names);
        if (_origDelete != null) _origDelete(n, names);
    }

    /// <summary>The cache-mode delete: batched into Rust with zero managed allocations.</summary>
    private static uint FilterRetire(uint n, uint* names, out uint passN, uint* pass = null)
    {
        if (names == null || n == 0) { passN = 0; return 0; }
        uint* scrub = stackalloc uint[n <= 4096 ? (int)n : 1];
        uint scrubCap = n <= 4096 ? n : 0;
        RustOwnedFilterRetireOut r = RustHost.P19TexFilterRetire(
            names, n, Renderer.OnVulkan, pass, pass != null ? n : 0, scrubCap > 0 ? scrub : null, scrubCap);
        uint scrubCount = Math.Min(r.Kept, scrubCap);
        for (uint i = 0; i < scrubCount; i++) ScrubEngineBoundCache(scrub[i]);
        passN = r.PassCount;
        return r.Kept;
    }

    /// <summary>The budget-0 delete path, batched into Rust with zero managed allocations.</summary>
    private static void Retire(uint n, uint* names)
    {
        if (names == null || n == 0) return;
        RustHost.P19TexRetire(names, n, Renderer.OnVulkan);
    }

    /// <summary>Is this name one of ours? The bindless path mints a handle only when it is.</summary>
    internal static bool IsOwned(int name) => name > 0 && RustHost.P19TexIsOwned(name);

    /// <summary>A name Alloy itself deletes leaves the index NOW.</summary>
    private static void Forget(uint name) => RustHost.P19TexForget(name);

    /// <summary>Frames since the table was attached, counted on the frame anchor.</summary>
    private static int _dripFrame
    {
        get => RustHost.P19TexGetDripFrame();
        set => RustHost.P19TexSetDripFrame(value);
    }

    /// <summary>The engine just generated <paramref name="name"/>, so any non-owned index entry on it is stale.</summary>
    private static void FreshName(uint name) => RustHost.P19TexFreshName(name);

    /// <summary>The name an owned draw should sample for this engine texture id. Hot: single FFI lookup, zero allocations.</summary>
    internal static int Draw(int engineTid)
    {
        RustOwnedDrawOut r = RustHost.P19TexDraw(engineTid);
        if (r.BorrowedNew != 0) NoteBorrowLog(engineTid, r.BorrowKind);
        return r.TexId;
    }

    /// <summary>Delete what <see cref="Retire"/> and the re-upload path queued, once per frame.</summary>
    internal static void Drain()
    {
        int ev = (int)RustHost.P19TexEvictIfDue(Budget());
        if (ev > 0) FrameZones.Count(FrameZones.Ev.TexEvict, ev);
        DropDeadHandles();

        RustOwnedDrainCountsOut dc = RustHost.P19TexDrainAdvance();
        if (dc.HadWork == 0) return;

        int dueN = (int)dc.DueCount;
        int dueVkN = (int)dc.DueVkCount;
        uint[] dueArr = dueN > 0 ? DrainScratchState.Ensure(ref _drainScratch.DueBuf, dueN) : Array.Empty<uint>();
        uint[] dueVkArr = dueVkN > 0 ? DrainScratchState.Ensure(ref _drainScratch.DueVkBuf, dueVkN) : Array.Empty<uint>();
        RustHost.P19TexCopyDrainDue(dueArr.AsSpan(0, dueN), dueVkArr.AsSpan(0, dueVkN));

        for (int i = 0; i < dueVkN; i++) VkTextures.Forget(dueVkArr[i]);
        if (dueN == 0) return;

        bool delete = RustHost.P19TexGetTexDelete() != 0;
        if (!delete && RustHost.P19TexNoteDeleteDisabled())
            _log?.Info("OwnedTextures: owned textures are NEVER deleted this session (alloy.texdelete=0) -- names leak until the session ends");
        for (int i = 0; i < dueN; i++)
        {
            uint name = dueArr[i];
            ScrubEngineBoundCache(name);
            AlloyRenderer.DropHandle(name);
            VkTextures.Forget(name);
        }
        _log?.Info($"OwnedTextures: {(delete ? "released" : "retired (kept alive)")} {dueN} owned textures (engine names retired so far: {RustHost.P19TexGetRetired()})");
    }

    /// <summary>The handle half of <see cref="Drain"/>, callable ahead of it; idempotent within a frame.</summary>
    internal static void DropDeadHandles()
    {
        RustOwnedDropHandlesCountsOut hc = RustHost.P19TexPrepareDropHandles();
        if (hc.Any == 0) return;

        int pn = (int)hc.PendingCount;
        int hn = (int)hc.HandlesCount;
        int fn = (int)hc.ForgetCount;
        uint[] pBuf = pn > 0 ? DrainScratchState.Ensure(ref _drainScratch.PendBuf, pn) : Array.Empty<uint>();
        uint[] hBuf = hn > 0 ? DrainScratchState.Ensure(ref _drainScratch.HandleBuf, hn) : Array.Empty<uint>();
        uint[] fBuf = fn > 0 ? DrainScratchState.Ensure(ref _drainScratch.ForgetBuf, fn) : Array.Empty<uint>();
        RustHost.P19TexCopyDropHandles(pBuf.AsSpan(0, pn), hBuf.AsSpan(0, hn), fBuf.AsSpan(0, fn));

        _drainScratch.PendingList.Clear();
        for (int i = 0; i < pn; i++) _drainScratch.PendingList.Add(pBuf[i]);
        _drainScratch.HandleSet.Clear();
        for (int i = 0; i < hn; i++) _drainScratch.HandleSet.Add(hBuf[i]);

        AlloyRenderer.NoteOwnedNamesRetired(_drainScratch.PendingList, _drainScratch.HandleSet);
        for (int i = 0; i < fn; i++)
        {
            uint f = fBuf[i];
            _drainScratch.HandleSet.Remove(f);
            AlloyRenderer.DropHandle(f);
        }
        foreach (uint h in _drainScratch.HandleSet) AlloyRenderer.DropHandle(h);
        _drainScratch.PendingList.Clear();
        _drainScratch.HandleSet.Clear();
    }
}
