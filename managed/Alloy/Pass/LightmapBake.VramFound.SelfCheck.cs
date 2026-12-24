using System;
using System.IO;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;
using Ladder = CX.Alloy.VramLadderApprovedExamples;

namespace CX.Alloy;

/// <summary>Found tests of the VRAM ladder on the bake's Vulkan path: a scratch of the other size, the pool's page cap,
/// the textures rung's eviction and a waiting bake's retries. Oracles: the column counts and page counts by hand, a
/// texture landed at a hand-picked size, and the device's own count of refused allocations.</summary>
internal static unsafe partial class LightmapBake
{
    /// <summary>The fake GL name the textures found test lands its idle texture under.</summary>
    private const uint FoundTexName = 0xE7000001u;   // not-an-offset: a fake texture name no device made

    /// <summary>MiB the textures found test lands its idle texture at.</summary>
    private const long FoundTexMiB = 3;

    /// <summary>A <c>lightmap.vram</c> of five whole pages.</summary>
    private const int FoundVramMib = 240;

    /// <summary>Every found test on <paramref name="vk"/>, with the bake's and the ladder's state put back after each.</summary>
    internal static void VramFound(VkBackend vk, Checker check, ExtenderLog log)
    {
        vk.DeviceLocalBytes(out long usage, out long budget, out _, out _);
        if (budget - usage < 1024 * GoldMiB) { check.Skip($"the bake's VRAM found tests need 1024 MiB free; the device has {(budget - usage) / GoldMiB} MiB"); return; }
        int cube0 = CasterPass.CubeFaceSize, dyn0 = CasterPass.CubeDynFaceSize;
        Guarded(vk, log, cube0, dyn0, () => WholeAfterHalf(check));
        Guarded(vk, log, cube0, dyn0, () => PoolTakesCap(check));
        Guarded(vk, log, cube0, dyn0, () => TexturesEvict(check, cube0, dyn0));
        Guarded(vk, log, cube0, dyn0, () => WaitAsksOnce(check, log));
        Guarded(vk, log, cube0, dyn0, () => PoolWaitsThenGrows(check, log));
        Guarded(vk, log, cube0, dyn0, () => RefusedReadKeepsTheFrame(vk, check, log));
    }

    /// <summary>Found: under load-hold, a half scratch held when the ladder takes the half back is remade whole on a
    /// roomy device; outside load-hold, incremental bakes default to half-width scratch and 8 cubes.</summary>
    private static void WholeAfterHalf(Checker check)
    {
        Hold = true;
        VramLadder.Period(Ladder.Past, Ladder.Budget);
        VramLadder.Period(Ladder.Past, Ladder.Budget);
        bool half = VkScratch();
        check.Expect(half && _vkb.Cols == HalfCols && ActiveCubes == VkCubesHalf,
                     $"found: past 90% the scratch is not the half one ({_vkb.Cols} columns, {ActiveCubes} cubes)");
        VramLadder.Period(Ladder.Under, Ladder.Budget);
        bool whole = VkScratch();
        int wantCols = CanFullScratch(_vkb.Dev!) ? PageSize : HalfCols;
        check.Expect(whole && _vkb.Cols == wantCols,
                     $"found: under 80% during hold the scratch took {_vkb.Cols} columns, expected {wantCols}");
        Hold = false;
        bool inc = VkScratch();
        check.Expect(inc && _vkb.Cols == HalfCols && ActiveCubes == VkCubesHalf && ScratchIdleFrames == 900,
                     $"found: non-hold incremental bake took {_vkb.Cols} columns / {ActiveCubes} cubes / idle {ScratchIdleFrames}");
    }

    /// <summary>Found: the pool tracks logical <see cref="PoolLimit"/> lazily at 0 resident layers until pages are
    /// requested, grows in step-2 or exact tiers up to the cap, releases on <see cref="Revoke"/>, and obeys ladder caps.</summary>
    private static void PoolTakesCap(Checker check)
    {
        int vram = Lightmap.Vram.V;
        Lightmap.Vram.V = FoundVramMib;
        try
        {
            VkPool();
            check.Expect(_vkb.PoolLimit == 5 && _vkb.Layers == 0,
                         $"found: precondition: a lightmap.vram of {FoundVramMib} gave limit {_vkb.PoolLimit} / {_vkb.Layers} resident, expected 5 / 0");
            check.Expect(VkEnsurePages(3, exact: false) && _vkb.Layers == 4,
                         $"found: lazy step-2 request for 3 pages made {_vkb.Layers} layers, expected 4");
            check.Expect(VkEnsurePages(5, exact: true) && _vkb.Layers == 5,
                         $"found: exact request for 5 pages made {_vkb.Layers} layers, expected 5");
            Revoke();
            check.Expect(_vkb.Layers == 0, $"found: Revoke left {_vkb.Layers} resident layers instead of releasing them");
            VramLadder.Period(Ladder.Past, Ladder.Budget);
            VramLadder.Period(Ladder.Past, Ladder.Budget);
            VramLadder.AreaChanged(Ladder.Past, Ladder.Budget, FoundVramMib);
            VkPool();
            check.Expect(_vkb.PoolLimit == 1 && _vkb.Layers == 0,
                         $"found: the ladder capped the pool at {VramLadder.PoolCap} pages and got limit {_vkb.PoolLimit} / {_vkb.Layers} resident");
            check.Expect(VkEnsurePages(3, exact: false) && _vkb.Layers == 1,
                         $"found: requesting 3 pages under a 1-page ladder cap made {_vkb.Layers} layers, expected 1");
        }
        finally
        {
            if (_vkb.Layers > 0) VkFreePages();
            Revoke();
            Lightmap.Vram.V = vram;
        }
    }

    /// <summary>Found: the textures rung lets an idle texture go and its line says what that freed.
    /// Oracle: one texture landed at <see cref="FoundTexMiB"/> MiB by hand.</summary>
    private static void TexturesEvict(Checker check, int cube0, int dyn0)
    {
        const string resref = "cx_vramfound_t";
        var heard = new System.Collections.Generic.List<string>();
        var ear = new ExtenderLog { Tap = heard.Add };
        TexId id = TexRegistry.Acquire(resref);
        try
        {
            TexRegistry.Land(id, FoundTexName, FoundTexMiB * GoldMiB);
            TexRegistry.Release(id);
            check.Expect(TexRegistry.StateOf(id) == TexState.Idle, $"found: precondition: the released texture is {TexRegistry.StateOf(id)}, not idle");
            VramLadder.Reset(ear, cube0, dyn0);
            VramLadder.Period(Ladder.Past, Ladder.Budget);
            string? line = heard.Find(l => l.Contains(VramLadder.TexturesTag, StringComparison.Ordinal));
            long? freed = line == null ? null : AlloyRenderer.ClauseMiB(line, VramLadder.FreedKey);
            check.Expect(TexRegistry.StateOf(id) != TexState.Idle && freed >= FoundTexMiB,
                         $"found: past 90% the textures rung left the idle texture {TexRegistry.StateOf(id)} and freed {freed?.ToString() ?? "no"} MiB, not at least {FoundTexMiB}");
        }
        finally { TexRegistry.Forget(resref); }
    }

    /// <summary>Found: a waiting bake asks the device for its scratch once, not again in the same frame and period.
    /// Oracle: the device's count of refused allocations, unmoved by the second ask.</summary>
    private static void WaitAsksOnce(Checker check, ExtenderLog log)
    {
        VkBackend? capped = VkBackend.TryCreate(log, capMib: 512);
        check.Expect(capped != null, "found: the 512 MiB capped device was refused (logged above)");
        if (capped == null) return;
        BakeVkState mine = _vkb;
        _vkb = new BakeVkState { Dev = capped };
        BufferId ballast = capped.CreateBuffer(new BufferDesc(400 * GoldMiB, BufferUse.Storage, MemoryKind.Device, "golden vram ballast"));
        try
        {
            check.Expect(!ballast.IsNull, "found: the 400 MiB ballast did not fit under the 512 MiB cap");
            if (ballast.IsNull) return;
            VramLadder.Period(Ladder.Past, Ladder.Budget);
            VramLadder.Period(Ladder.Past, Ladder.Budget);
            VkScratch();
            int faults = capped.Faults;
            check.Expect(ScratchWaits, "found: precondition: with no room for half the scratch the bake did not wait");
            bool went = VkScratch();
            check.Expect(!went && capped.Faults == faults,
                         $"found: the waiting bake asked again in the same frame and period ({capped.Faults - faults} more refusals, went {went})");
        }
        finally
        {
            if (!ballast.IsNull) capped.Destroy(ballast);
            _bakePage = -1;
            VkFreeScratch();
            _vkb = mine;
            VkSync(_vkb);
            capped.Dispose();
        }
    }

    // Given a page pool on a full device that has room for no more pages
    // When it is asked to grow, asked again at once, and asked after the heap emptied and a period passed
    // Then it keeps its pages and baked light stays on, the second ask costs the device nothing, and the third grows it
    /// <summary>Oracle: the hand-written cap and ballast, the page counts by hand, and the device's count of refusals.
    /// The page arrays are only sampled, so none spills to system RAM and a full card's pool waits like any other.</summary>
    private static void PoolWaitsThenGrows(Checker check, ExtenderLog log)
    {
        VkBackend? capped = VkBackend.TryCreate(log, capMib: 512);
        check.Expect(capped != null, "found: the 512 MiB capped device was refused (logged above)");
        if (capped == null) return;
        BakeVkState mine = _vkb;
        int vram = Lightmap.Vram.V;
        Lightmap.Vram.V = FoundVramMib;
        _vkb = new BakeVkState { Dev = capped };
        BufferId ballast = default, rb = capped.CreateBuffer(new BufferDesc(64, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden vram read"));
        try
        {
            check.Expect(VkEnsurePages(1, exact: true) && _vkb.Layers == 1, "found: precondition: one page did not fit under the 512 MiB cap");
            ballast = capped.CreateBuffer(new BufferDesc(400 * GoldMiB, BufferUse.Storage, MemoryKind.Device, "golden vram ballast"));
            check.Expect(!ballast.IsNull, "found: precondition: the 400 MiB ballast did not fit beside one page");
            bool grew = VkEnsurePages(5, exact: true);
            check.Expect(!grew && _vkb.Layers == 1 && !_down.Failed,
                         $"found: one refused growth left {_vkb.Layers} pages, stood down {_down.Failed}: baked light is off for the session");
            int faults = capped.Faults;
            check.Expect(!VkEnsurePages(5, exact: true) && capped.Faults == faults, "found: the waiting pool asked the device again in the same frame");
            capped.Destroy(ballast); ballast = default;
            GpuGolden.Settle(capped, log, rb);
            for (int f = 0; f < VkBackend.MoveBackPeriod; f++) capped.MoveBackCheck();
            check.Expect(VkEnsurePages(5, exact: true) && _vkb.Layers == 5 && !_vkb.PoolWaits, $"found: with room again the pool has {_vkb.Layers} pages, not 5");
        }
        finally
        {
            if (!ballast.IsNull) capped.Destroy(ballast);
            capped.Destroy(rb);
            VkFreePages();
            _vkb = mine;
            VkSync(_vkb);
            Lightmap.Vram.V = vram;
            capped.Dispose();
        }
    }

    // Given a page pool that waits for room, and a device that refuses the readback of the last page that has some
    // When that page lands
    // Then the frame that baked it is submitted with its scratch alive, and the scratch goes after it
    /// <summary>Oracle: the device takes every frame's list with no fault, and no bake reached the disk cache. Both
    /// refusals are forced, so the card's size does not matter.</summary>
    private static void RefusedReadKeepsTheFrame(VkBackend vk, Checker check, ExtenderLog log)
    {
        string dir = GoldDir();
        try
        {
            int faults = vk.Faults;
            byte[]? pages = FixtureBake(vk, log, dir, out _, out _, starved: true);
            check.Expect(pages != null && vk.Faults == faults,
                         $"found: a landing with its readback refused while the pool waits lost its frame or kept its scratch (baked {pages != null}, {vk.Faults - faults} faults: {vk.LastFault})");
            int files = Directory.GetFiles(dir, "*", SearchOption.AllDirectories).Length;
            check.Expect(files == 0, $"found: precondition: {files} file(s) were cached though every readback was refused");
        }
        finally { Directory.Delete(dir, true); }
    }
}
