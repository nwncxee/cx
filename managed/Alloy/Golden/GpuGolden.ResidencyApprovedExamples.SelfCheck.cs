using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Residency goldens (approved-spec): on a device capped through VMA's heap limit, textures and meshes evict and
/// retry instead of landing in system RAM, long-lived images spill and move back, and refusals say so once.
/// Oracles: hand-written caps, sizes in MiB, the words cx.log must hold, and the heap each allocation sits on.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>The cap and texture examples' cap, MiB: alloy.vramcap's value in their Given.</summary>
    private const int CapMib = 3072;

    /// <summary>The spill examples' cap: small enough that a few hundred MiB of filler reaches it.</summary>
    private const int SpillCapMiB = 512;

    /// <summary>One idle texture: 2048x2048 RGBA8 with no mips, 16 MiB by hand.</summary>
    private const int IdleSide = 2048;
    private const long IdleBytes = 16 * MiB;

    /// <summary>A texture that cannot fit: 4096x4096 RGBA8 with no mips, 64 MiB by hand.</summary>
    private const int BigSide = 4096;

    /// <summary>The frames between two move-back tries, by hand: the frame line's period.</summary>
    private const int Period = 300;

    /// <summary>Vertices a mesh grow places, in <see cref="GrowParts"/> meshes under the arena's per-mesh limit: past
    /// 2^18, so the static mirror doubles to 2^19 vertices of 48 bytes, 24 MiB by hand. A growing buffer is asked for
    /// these and the first mesh's 1000 alone: 14,448,000 bytes, 13 whole MiB.</summary>
    private const int GrowVerts = 300_000;
    private const int GrowParts = 5;
    private const int GrowMiB = 24, GrowingMiB = 13;
    private const int StaticFloats = 12;

    private static readonly ushort[] ResidencyTri = [0, 1, 2];

    /// <summary>Every residency golden, each group on a capped device of its own, made and disposed here.</summary>
    private static void ResidencyApprovedSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        UnifiedHeapNothingSpills(vk, log);
        vk.DeviceLocalBytes(out _, out long budget, out long heap, out _);
        if (heap < (CapMib + 1024) * MiB || budget < (CapMib + 1024) * MiB)
        {
            new Checker(log, "GpuGolden.Residency.SelfCheck").Skip(
                $"the texture examples cap a {CapMib}MiB heap and this device's is {heap / MiB}MiB, with a budget of {budget / MiB}MiB");
            return;
        }
        TextureExamples(check, log);
        SpillExamples(check, log);
    }

    /// <summary>Example <paramref name="e"/> under a checker of its own, so one example's result reads apart from the
    /// rest; its failure fails <paramref name="parent"/> too.</summary>
    private static void Example(Checker parent, ExtenderLog log, string e, Action<Checker> body)
    {
        string name = $"GpuGolden.Residency{e}.SelfCheck";
        var c = new Checker(log, name);
        body(c);
        log.Info(c.Ok ? $"{name}: passed" : $"{name}: FAILED");
        parent.Ok &= c.Ok;
    }

    /// <summary>A capped device whose log lands in <paramref name="heard"/>; null (failed) when it is refused.</summary>
    private static VkBackend? Capped(Checker check, List<string> heard, int capMib, string why, bool hostApart = false)
    {
        VkBackend? dev = VkBackend.TryCreate(new ExtenderLog { Tap = heard.Add }, capMib: capMib, hostApart: hostApart);
        check.Expect(dev != null, $"{why}: a device capped at {capMib}MiB was refused");
        return dev;
    }

    /// <summary>One harness frame: a submit, the frame's end, and the move-back check every frame runs.</summary>
    private static void ResidencyFrame(VkBackend vk, ExtenderLog log)
    {
        vk.Submit(new CommandList("golden residency frame", 1 << 8, log));
        vk.EndAliasFrame();
        vk.MoveBackCheck();
    }

    /// <summary>A buffer that takes the room left in the capped heap images and buffers land in, but
    /// <paramref name="leave"/> bytes; null when none is left.</summary>
    private static BufferId Filler(VkBackend vk, long leave, string label)
    {
        vk.LargestHeap(out long size, out long blocks, out _);
        long room = size - blocks - leave;
        return room <= 0 ? default : vk.CreateBuffer(new BufferDesc(room, BufferUse.Vertex, MemoryKind.Device, label));
    }

    /// <summary>A buffer that takes the room the cap gives the device-local heaps besides the largest, which buffers
    /// may land in and images may not; null when they have under a MiB.</summary>
    private static BufferId OtherHeapsFiller(VkBackend vk, string label)
    {
        long all = 0;
        foreach (long h in vk.DeviceLocalHeapSizes()) all += h;
        vk.LargestHeap(out long size, out long blocks, out _);
        long room = all - size - (vk.DeviceBlockBytes() - blocks) - MiB;
        return room <= 0 ? default : vk.CreateBuffer(new BufferDesc(room, BufferUse.Vertex, MemoryKind.Device, label));
    }

    private static readonly SamplerDesc ResidencySampler = new(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp);

    /// <summary>An owned texture through the mirror's own path, as an area load makes one.</summary>
    private static ImageId OwnedTexture(VkBackend vk, uint gl, int side, string label)
        => VkTextures.Create(vk, gl, Format.Rgba8, side, side, 1, false, ResidencySampler, label);

    /// <summary>Lines in <paramref name="lines"/> holding every one of <paramref name="words"/>: the one line count
    /// every approved example over a tapped log reads.</summary>
    internal static int Count(List<string> lines, params string[] words)
    {
        int n = 0;
        foreach (string l in lines)
        {
            bool all = true;
            foreach (string w in words) all &= l.Contains(w, StringComparison.Ordinal);
            if (all) n++;
        }
        return n;
    }

    private static int Evicted(List<uint> names)
    {
        int n = 0;
        foreach (uint gl in names) if (!VkTextures.Resident(gl)) n++;
        return n;
    }

    /// <summary>The meshes that grow the static mirror past <see cref="GrowVerts"/>, keyed from <paramref name="key"/>.</summary>
    private static int[] GrowMeshes(ulong key)
    {
        var m = new int[GrowParts];
        for (int i = 0; i < GrowParts; i++) m[i] = ResidencyMesh(key + (ulong)i, GrowVerts / GrowParts);
        return m;
    }

    private static void Release(int[] meshes)
    {
        foreach (int m in meshes) MeshArena.Release(m);
    }

    /// <summary>A static mesh of <paramref name="nv"/> equal vertices under content key <paramref name="key"/>.</summary>
    private static int ResidencyMesh(ulong key, int nv)
        => MeshArena.AcquireRaw(key, MeshArena.Fmt.Static, nv, new float[nv * StaticFloats], ResidencyTri, 3,
                                null, 0, null, 0, Vector3.Zero, Vector3.One);

    /// <summary>E1, E2, E10, E11 and E3/E4 on a device capped at alloy.vramcap's 3072.</summary>
    private static void TextureExamples(Checker check, ExtenderLog log)
    {
        var heard = new List<string>();
        VkBackend? dev = Capped(check, heard, CapMib, "E1");
        if (dev == null) return;
        PriorityOn(dev, heard, log);
        PriorityAbsent(dev, heard, log);
        ExtenderLog? knobs = KnobGroup.Log;
        ExtenderLog? arenaLog = MeshArena.Log;
        var ear = new ExtenderLog { Tap = heard.Add };
        KnobGroup.Log = ear;
        MeshArena.Log = ear;
        VkTextures.DeviceForCheck(dev);
        var names = new List<uint>();
        BufferId rb = dev.CreateBuffer(new BufferDesc(64, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden residency read"));
        try
        {
            Example(check, log, "E1", c => IdleEvicted(dev, c, log, names));
            foreach (uint gl in names) VkTextures.Forget(gl);
            names.Clear();
            Settle(dev, log, rb);
            uint busy = VkTextures.NewName();
            names.Add(busy);
            OwnedTexture(dev, busy, IdleSide, "golden residency busy");
            VkTextures.Index((int)busy);
            BufferId fill = Filler(dev, 8 * MiB, "golden residency texture filler");
            check.Expect(!fill.IsNull, "E2: the filler that leaves 8MiB of room was refused");
            // E1's freed textures leave their blocks behind them, part empty: without these the refused texture seats there
            List<BufferId> slack = HoleFillers(dev, "golden residency block slack", 16 * MiB, CapMib / 16);
            uint refused = 0;
            Example(check, log, "E2", c => refused = RefusedOnce(dev, c, heard));
            Example(check, log, "E10", c => EachNamedOnce(dev, c, heard));
            Example(check, log, "BusySpared", c => c.Expect(VkTextures.Resident(busy), "BusySpared: a texture drawn this frame was evicted to make room for a refused one"));
            dev.Destroy(fill);
            foreach (BufferId b in slack) dev.Destroy(b);
            Settle(dev, log, rb);
            Example(check, log, "E11", c => OwnImageBack(dev, c, log, refused));
            Settle(dev, log, rb);
            Example(check, log, "GrowsIntoHoles", c => GrowsIntoHoles(dev, c, log, rb));
        }
        finally
        {
            foreach (uint gl in names) VkTextures.Forget(gl);
            VkTextures.DeviceForCheck(null);
            MeshArena.VkForgetForCheck();
            MeshArena.ResetForCheck();
            KnobGroup.Log = knobs;
            MeshArena.Log = arenaLog;
            dev.Destroy(rb);
            dev.Dispose();
        }
    }

    // Given a driver with VK_EXT_memory_priority
    // When the device is created
    // Then cx.log says priorities are on: render targets, shadows and the mesh arena high, textures low
    /// <summary>E3: the creation lines of a device whose driver offers the extension. Oracle: the marker the backend declares.</summary>
    private static void PriorityOn(VkBackend dev, List<string> heard, ExtenderLog log)
    {
        var check = new Checker(log, "GpuGolden.PriorityOn.SelfCheck");
        if (!dev.Offers("VK_EXT_memory_priority\0"u8))
        {
            check.Skip("this host's driver does not offer VK_EXT_memory_priority");
            return;
        }
        int on = Count(heard, VkBackend.PriorityOnTag);
        check.Expect(on == 1, $"E3: {on} creation lines say priorities are on for render targets, shadows and the mesh arena high and textures low, not 1");
        log.Info(check.Ok ? "GpuGolden.PriorityOn.SelfCheck: passed" : "GpuGolden.PriorityOn.SelfCheck: FAILED");
    }

    // Given a driver without it
    // When the device is created
    // Then cx.log says once that it is absent, and nothing else changes
    /// <summary>E4: the creation lines of a device whose driver lacks the extension. Oracle: the marker the backend
    /// declares, and a target that still clears to a hand-written colour.</summary>
    private static void PriorityAbsent(VkBackend dev, List<string> heard, ExtenderLog log)
    {
        var check = new Checker(log, "GpuGolden.PriorityAbsent.SelfCheck");
        if (dev.Offers("VK_EXT_memory_priority\0"u8))
        {
            check.Skip("this host's driver offers VK_EXT_memory_priority, so the device that lacks it is not here");
            return;
        }
        int absent = Count(heard, VkBackend.PriorityAbsentTag);
        check.Expect(absent == 1, $"E4: {absent} creation lines say VK_EXT_memory_priority is absent, not 1");
        BufferId rb = dev.CreateBuffer(new BufferDesc(64, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden residency absent read"));
        ImageId t = Target(dev, 4, "golden residency absent target", null);
        byte[]? got = ClearRead(dev, log, t, new Vector4(0, 1, 0, 1), rb);
        check.Expect(got != null && Solid(got, 0, 255, 0, 255), "E4: a target on the device without priorities does not clear to green");
        dev.Destroy(t);
        dev.Destroy(rb);
    }

    // Given alloy.vramcap 3072 and a session whose textures would pass it
    // When a texture or mesh allocation does not fit the budget
    // Then it is not placed in system RAM: idle textures are evicted and the allocation is tried again
    /// <summary>E1: idle 16 MiB textures fill the 3072 MiB cap, then one more texture and a 24 MiB mesh grow each
    /// land in device memory by evicting idle ones. Oracle: the capped heap's size as VMA reports it, the sizes by
    /// hand, and each allocation's heap.</summary>
    private static void IdleEvicted(VkBackend dev, Checker check, ExtenderLog log, List<uint> names)
    {
        bool arena = MeshArena.ResetForCheck();
        check.Expect(arena, "E1: the arena holds live meshes, so the grow half cannot run");
        int small = arena ? ResidencyMesh(6391, 1000) : 0;
        if (arena) MeshArena.VkPumpForCheck(dev);
        for (int i = 0; i < CapMib / 16 + 2; i++)
        {
            dev.LargestHeap(out long size, out long blocks, out _);
            if (blocks + IdleBytes > size) break;
            uint gl = VkTextures.NewName();
            names.Add(gl);
            if (OwnedTexture(dev, gl, IdleSide, $"golden residency idle {i}").IsNull) break;
        }
        check.Expect(Evicted(names) == 0, $"E1: {Evicted(names)} idle textures were evicted before the cap was reached");
        uint late = VkTextures.NewName();
        ImageId one = OwnedTexture(dev, late, IdleSide, "golden residency one more");
        names.Add(late);
        check.Expect(!one.IsNull, "E1: the texture past the cap was refused, not given room by an eviction");
        check.Expect(one.IsNull || !dev.InSystemRam(one), "E1: the texture past the cap was placed in system RAM");
        int afterTexture = Evicted(names);
        check.Expect(afterTexture >= 1, "E1: the texture past the cap fitted without an idle texture being evicted");
        if (!arena) return;
        BufferId others = OtherHeapsFiller(dev, "golden residency other heaps");
        // a growing buffer takes any room left in a block, so none is left
        List<BufferId> holes = HoleFillers(dev, "golden residency hole");
        holes.AddRange(HoleFillers(dev, "golden residency small hole", LeastPiece, CapMib));
        long backed = dev.Backed(MeshArena.VkVbo(MeshArena.Fmt.Static));
        int beforeGrow = Evicted(names);
        int[] big = GrowMeshes(6400);
        MeshArena.VkPumpForCheck(dev);
        BufferId vbo = MeshArena.VkVbo(MeshArena.Fmt.Static);
        check.Expect(dev.Backed(vbo) > backed, $"E1: the {GrowMiB}MiB mesh grow past the cap was refused, not given room by an eviction");
        check.Expect(vbo.IsNull || !dev.InSystemRam(vbo), $"E1: the {GrowMiB}MiB mesh grow was placed in system RAM");
        check.Expect(Evicted(names) > beforeGrow, "E1: the mesh grow past the cap fitted without an idle texture being evicted");
        if (!others.IsNull) dev.Destroy(others);
        foreach (BufferId b in holes) dev.Destroy(b);
        MeshArena.Release(small);
        Release(big);
        MeshArena.FrameEdgeForCheck();
    }

    // Given that retry still does not fit
    // When the allocation is refused
    // Then the texture draws its fallback for now, and cx.log names the texture and its size once
    /// <summary>E2: a 64 MiB texture with 8 MiB of room and nothing idle to evict. Oracle: the null index the
    /// fallback draws with, and the name and "64 MiB" by hand.</summary>
    private static uint RefusedOnce(VkBackend dev, Checker check, List<string> heard)
    {
        uint gl = VkTextures.NewName();
        ImageId img = OwnedTexture(dev, gl, BigSide, "golden residency refused");
        check.Expect(img.IsNull, "E2: a 64MiB texture was made with 8MiB of room and nothing idle to evict");
        check.Expect(VkTextures.Index((int)gl) == 0, "E2: the refused texture does not draw with the fallback's null index");
        int named = Count(heard, VkTextures.WaitsForRoomTag, "golden residency refused", "64 MiB");
        check.Expect(named == 1, $"E2: cx.log names the refused texture with its 64 MiB {named} times, not once");
        return gl;
    }

    // Given more than eight textures are refused
    // When each is refused
    // Then each is named once with its MiB, and a repeat refusal adds no line
    /// <summary>E10: ten 64 MiB textures refused, then the first refused again. Oracle: ten names and "64 MiB" by hand.</summary>
    private static void EachNamedOnce(VkBackend dev, Checker check, List<string> heard)
    {
        const int Refusals = 10;
        var gls = new uint[Refusals];
        for (int i = 0; i < Refusals; i++)
        {
            gls[i] = VkTextures.NewName();
            OwnedTexture(dev, gls[i], BigSide, $"golden residency many {(char)('a' + i)}");
        }
        for (int i = 0; i < Refusals; i++)
        {
            int named = Count(heard, VkTextures.WaitsForRoomTag, $"golden residency many {(char)('a' + i)}", "64 MiB");
            check.Expect(named == 1, $"E10: refusal {i + 1} of {Refusals} is named with its 64 MiB {named} times, not once");
        }
        int lines = heard.Count;
        OwnedTexture(dev, gls[0], BigSide, "golden residency many a");
        check.Expect(heard.Count == lines, $"E10: the repeat refusal of the first texture added {heard.Count - lines} lines, not 0");
        foreach (uint gl in gls) VkTextures.Forget(gl);
    }

    // Given a texture drew its fallback, and the budget later has room
    // When it is next drawn
    // Then it draws its own image
    /// <summary>E11: E2's refused texture once its filler is gone, asked for by the draw's index lookup after a
    /// period. Oracle: the null index before, a non-null one after.</summary>
    private static void OwnImageBack(VkBackend dev, Checker check, ExtenderLog log, uint gl)
    {
        check.Expect(VkTextures.Index((int)gl) == 0, "E11: precondition: the texture never drew its fallback");
        int waiting = VkTextures.Waiting;
        for (int f = 0; f <= Period; f++) ResidencyFrame(dev, log);
        check.Expect(VkTextures.Index((int)gl) != 0, "E11: with room back, the texture still draws the fallback, not its own image");
        check.Expect(VkTextures.Waiting == waiting - 1, $"E11: the restored texture still counts as waiting for room ({VkTextures.Waiting} waiting, was {waiting})");
        VkTextures.Forget(gl);
    }

    /// <summary>E13, E5 to E9 on a device capped at 512 MiB.</summary>
    private static void SpillExamples(Checker check, ExtenderLog log)
    {
        var heard = new List<string>();
        VkBackend? dev = Capped(check, heard, SpillCapMiB, "E5");
        if (dev == null) return;
        ExtenderLog? casterLog = CasterPass.VkLogForCheck(new ExtenderLog { Tap = heard.Add });
        ExtenderLog? knobs = KnobGroup.Log;
        ExtenderLog? arenaLog = MeshArena.Log;
        var ear = new ExtenderLog { Tap = heard.Add };
        KnobGroup.Log = ear;
        MeshArena.Log = ear;
        VkTextures.DeviceForCheck(dev);
        BufferId rb = dev.CreateBuffer(new BufferDesc(64, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden spill read"));
        try
        {
            Settle(dev, log, rb);
            Example(check, log, "E13", c => MoveBackAllocatesNothing(dev, c, log));
            Spilled? s = null;
            Example(check, log, "E5", c => s = SpillAndDraw(dev, c, log, rb));
            Example(check, log, "E6", c => BackInDevice(dev, c, log, rb, s!));
            Example(check, log, "E7", c => MoveBackRefused(dev, c, log, rb));
            Example(check, log, "E8", c => NeitherHeap(dev, c, log, rb, heard));
            Example(check, log, "E9", c => GrowRefused(dev, c, log, rb, heard, Growing(dev) ? GrowingMiB : GrowMiB));
            Example(check, log, "GrowWaits", c => GrowWaits(dev, c, log, rb, heard, Growing(dev) ? GrowingMiB : GrowMiB));
            MeshArena.WholeBuffersForCheck(true);
            Example(check, log, "E9Whole", c => GrowRefused(dev, c, log, rb, heard, GrowMiB));
            Example(check, log, "GrowWaitsWhole", c => GrowWaits(dev, c, log, rb, heard, GrowMiB));
        }
        finally
        {
            MeshArena.WholeBuffersForCheck(false);
            CasterPass.VkResetForCheck();
            CasterPass.VkLogForCheck(casterLog);
            VkTextures.DeviceForCheck(null);
            MeshArena.VkForgetForCheck();
            MeshArena.ResetForCheck();
            KnobGroup.Log = knobs;
            MeshArena.Log = arenaLog;
            dev.Destroy(rb);
            dev.Dispose();
        }
    }

    // Given nothing is in system RAM
    // When frames run
    // Then the move-back check allocates nothing
    /// <summary>E13: two periods of frames with nothing spilled. Oracle: zero managed bytes allocated by the check,
    /// and one check per frame counted, so a check that never ran cannot pass.</summary>
    private static void MoveBackAllocatesNothing(VkBackend dev, Checker check, ExtenderLog log)
    {
        long checks = dev.MoveBackChecks, bytes = 0;
        for (int f = 0; f < 2 * Period; f++)
        {
            dev.Submit(new CommandList("golden residency quiet", 1 << 8, log));
            dev.EndAliasFrame();
            AllocMark before = AllocMark.Start();
            dev.MoveBackCheck();
            bytes += before.Delta();
        }
        check.Expect(dev.MoveBackChecks - checks == 2 * Period, $"E13: {dev.MoveBackChecks - checks} move-back checks ran over {2 * Period} frames, not one a frame");
        check.Expect(bytes == 0, $"E13: the move-back check allocated {bytes} bytes over {2 * Period} frames with nothing in system RAM");
    }

    /// <summary>What E5 spilled, for E6 to watch move back.</summary>
    private sealed record Spilled(BufferId Fill, List<BufferId> Holes, ImageId Target, ImageId Alias, ImageId Shadow, uint Idle);

    /// <summary>The spill examples' render targets: 1024 square, 4 MiB of RGBA8 by hand, more than a hole VMA leaves.</summary>
    private const int SpillSide = 1024;

    /// <summary>The spill examples' idle texture: 64 square, too small for its eviction to seat a target.</summary>
    private const int SpillIdleSide = 64;

    /// <summary>A cap on the hole fillers, which take a MiB each: past it the cap has room no MiB buffer can seat.</summary>
    private const int MaxHoles = 600;

    /// <summary>MiB buffers in the device-local heaps until one is refused, with no texture evicted to seat them: the
    /// room the largest filler leaves between VMA's blocks.</summary>
    private static List<BufferId> HoleFillers(VkBackend vk, string label) => HoleFillers(vk, label, MiB, MaxHoles);

    /// <summary>The same with buffers of <paramref name="each"/> bytes: above the room a filler left, they seat only in
    /// the space VMA keeps inside blocks whose textures were freed, which the block figure a filler reads counts as taken.</summary>
    private static List<BufferId> HoleFillers(VkBackend vk, string label, long each, int most)
    {
        var holes = new List<BufferId>();
        VkBackend.IResidents? residents = vk.Residents;
        vk.Residents = null;
        for (int i = 0; i < most; i++)
        {
            BufferId b = vk.CreateBuffer(new BufferDesc(each, BufferUse.Vertex, MemoryKind.Device, label));
            if (b.IsNull) break;
            holes.Add(b);
        }
        vk.Residents = residents;
        return holes;
    }

    /// <summary>The shadow array the spill examples ask the caster bake for: 1024 square, 4 layers, 16 MiB by hand.</summary>
    private const int ShadowSide = 1024, ShadowLayers = 4;

    // Given a render target, shadow array, alias group, lightmap pool or TAA history that does not fit after idle textures are evicted
    // When it is allocated
    // Then it lands in system RAM and keeps drawing
    /// <summary>E5: an idle texture, then filler to the cap, then a target, an alias member and the caster's sun
    /// array. Oracle: the heap each sits on, and a hand-written clear colour read back.</summary>
    private static Spilled SpillAndDraw(VkBackend dev, Checker check, ExtenderLog log, BufferId rb)
    {
        uint idle = VkTextures.NewName();
        OwnedTexture(dev, idle, SpillIdleSide, "golden spill idle");
        BufferId fill = Filler(dev, 0, "golden spill filler");
        check.Expect(!fill.IsNull, "E5: the filler that takes the cap's room was refused");
        List<BufferId> holes = HoleFillers(dev, "golden spill hole");
        ImageId target = Target(dev, SpillSide, "golden spill target", null);
        ImageId alias = Target(dev, SpillSide, "golden spill alias", "golden spill lane");
        ImageId shadow = CasterPass.VkSunArrayForCheck(dev, ShadowSide, ShadowLayers);
        check.Expect(!VkTextures.Resident(idle), "E5: the idle texture was not evicted before the long-lived images spilled");
        check.Expect(!target.IsNull && dev.InSystemRam(target), "E5: the render target past the cap is not in system RAM");
        check.Expect(!alias.IsNull && dev.InSystemRam(alias), "E5: the alias group past the cap is not in system RAM");
        check.Expect(!shadow.IsNull && dev.InSystemRam(shadow), "E5: the shadow array past the cap is not in system RAM");
        check.Expect(!CasterPass.BakeStoodDown, "E5: the caster bake stood down over a shadow array that spilled");
        byte[]? t = target.IsNull ? null : ClearRead(dev, log, target, new Vector4(1, 0, 0, 1), rb);
        check.Expect(t != null && Solid(t, 255, 0, 0, 255), "E5: the spilled render target does not draw red");
        byte[]? a = alias.IsNull ? null : ClearRead(dev, log, alias, new Vector4(0, 0, 1, 1), rb);
        check.Expect(a != null && Solid(a, 0, 0, 255, 255), "E5: the spilled alias member does not draw blue");
        return new Spilled(fill, holes, target, alias, shadow, idle);
    }

    // Given an image in system RAM, and use falls under 80% of the budget
    // When the next period starts
    // Then it is back in device memory: an alias group at its frame boundary, a shadow array remade and rebaked with no empty frame, TAA history started over, the lightmap pool's pages relanded from the disk cache
    /// <summary>E6: E5's filler goes, a period and one frame run with the caster asking for its array every frame.
    /// Oracle: the heap each sits on, a hand-written clear colour, and no frame without a shadow array.</summary>
    private static void BackInDevice(VkBackend dev, Checker check, ExtenderLog log, BufferId rb, Spilled s)
    {
        bool wasOut = !s.Target.IsNull && dev.InSystemRam(s.Target) && !s.Alias.IsNull && dev.InSystemRam(s.Alias)
                      && !s.Shadow.IsNull && dev.InSystemRam(s.Shadow);
        check.Expect(wasOut, "E6: precondition: E5 left no image in system RAM to move back");
        dev.Destroy(s.Fill);
        foreach (BufferId b in s.Holes) dev.Destroy(b);
        int empty = 0;
        ImageId shadow = s.Shadow;
        for (int f = 0; f <= Period; f++)
        {
            ResidencyFrame(dev, log);
            shadow = CasterPass.VkSunArrayForCheck(dev, ShadowSide, ShadowLayers);
            if (shadow.IsNull || CasterPass.VkCascadeMap.IsNull) empty++;
        }
        check.Expect(!s.Target.IsNull && !dev.InSystemRam(s.Target), "E6: the render target is still in system RAM a period after room returned");
        check.Expect(!s.Alias.IsNull && !dev.InSystemRam(s.Alias), "E6: the alias group is still in system RAM a period after room returned");
        check.Expect(!shadow.IsNull && !dev.InSystemRam(shadow), "E6: the shadow array is still in system RAM a period after room returned");
        check.Expect(empty == 0, $"E6: {empty} frames had no shadow array while it moved back");
        check.Expect(dev.MovesOf(s.Target) == 1 && dev.MovesOf(shadow) == 1,
            $"E6: the owners saw {dev.MovesOf(s.Target)} moves of the target and {dev.MovesOf(shadow)} of the shadow array, not one each");
        byte[]? a = s.Alias.IsNull ? null : ClearRead(dev, log, s.Alias, new Vector4(0, 1, 0, 1), rb);
        check.Expect(a != null && Solid(a, 0, 255, 0, 255), "E6: the alias member moved back does not draw green");
        dev.Destroy(s.Target);
        dev.Destroy(s.Alias);
        VkTextures.Forget(s.Idle);
        CasterPass.VkResetForCheck();
        Settle(dev, log, rb);
    }

    /// <summary>The move-back-refused example's shadow array: 4096 square, 2 layers of D32F, 128 MiB by hand.</summary>
    private const int MoveSide = 4096, MoveLayers = 2;

    /// <summary>What the move-back-refused example holds after room returns: 400 MiB, under 80% of 512 (409.6) yet
    /// leaving 112 MiB, less than the array's 128.</summary>
    private const int HeldAfterMiB = 400;

    // Given that move back is refused
    // When it is tried
    // Then the old copy keeps drawing from system RAM, no pass stands down, and the next try waits a period
    /// <summary>E7: a 128 MiB shadow array spills, then use falls to 400 of 512 MiB, leaving too little room for it.
    /// Oracle: the sizes by hand, the heap it sits on, and at most one try in each of two periods.</summary>
    private static void MoveBackRefused(VkBackend dev, Checker check, ExtenderLog log, BufferId rb)
    {
        BufferId fill = Filler(dev, 0, "golden move filler");
        ImageId shadow = CasterPass.VkSunArrayForCheck(dev, MoveSide, MoveLayers);
        check.Expect(!shadow.IsNull && dev.InSystemRam(shadow), "E7: precondition: the 128MiB shadow array did not spill to system RAM");
        dev.Destroy(fill);
        Settle(dev, log, rb);
        BufferId held = Filler(dev, (SpillCapMiB - HeldAfterMiB) * MiB, "golden move held");
        int tries = dev.MoveBackTries;
        bool same = true;
        for (int f = 0; f < 2 * Period; f++)
        {
            ResidencyFrame(dev, log);
            same &= CasterPass.VkSunArrayForCheck(dev, MoveSide, MoveLayers) == shadow;
        }
        int tried = dev.MoveBackTries - tries;
        check.Expect(tried >= 1 && tried <= 2, $"E7: {tried} move-back tries over two periods, not one a period");
        check.Expect(same && !shadow.IsNull && dev.InSystemRam(shadow), "E7: the shadow array is no longer the old copy in system RAM after a refused move back");
        check.Expect(!CasterPass.BakeStoodDown, "E7: the caster bake stood down over a refused move back");
        check.Expect(dev.MovesOf(shadow) == 0, $"E7: a refused move back replaced the old copy {dev.MovesOf(shadow)} times");
        dev.Destroy(held);
        CasterPass.VkResetForCheck();
        Settle(dev, log, rb);
    }

    /// <summary>An array no heap takes: 16384 square, 256 layers of D32F, 256 GiB by hand.</summary>
    private const int HugeSide = 16384, HugeLayers = 256;

    // Given neither VRAM nor system RAM takes it
    // When it is allocated
    // Then that pass stands down for now, says so once, and is tried again at the next move back
    /// <summary>E8: the caster asks for a 256 GiB array every frame for two periods. Oracle: a refusal that names heap
    /// room, one stand-down line that is not for the session, and frames whose refusals rose: at most one in any
    /// period's run of frames, whatever frame the period starts on, and at least one over two.</summary>
    private static void NeitherHeap(VkBackend dev, Checker check, ExtenderLog log, BufferId rb, List<string> heard)
    {
        CasterPass.VkSunArrayForCheck(dev, HugeSide, HugeLayers);
        check.Expect(dev.LastFault.Contains(VkBackend.NoRoomTag, StringComparison.Ordinal),
                     $"E8: precondition: the {HugeSide}x{HugeSide}x{HugeLayers} array was refused for something other than heap room: \"{dev.LastFault}\"");
        check.Expect(CasterPass.BakeStoodDown, "E8: the caster bake did not stand down when no heap took its array");
        int inFirst = RetryFrames(dev, log, Period), inSecond = RetryFrames(dev, log, Period);
        check.Expect(inFirst <= 1, $"E8: the stood-down bake was retried on {inFirst} frames inside one period");
        check.Expect(inFirst + inSecond >= 1, "E8: the stood-down bake was not tried again at the next move back");
        int said = Count(heard, CasterPass.StandDownNowTag);
        check.Expect(said == 1, $"E8: the stand-down was said {said} times, not once");
        check.Expect(Count(heard, CasterPass.StandDownSessionTag) == 0, "E8: the stand-down says it is for the session, not for now");
        CasterPass.VkResetForCheck();
        Settle(dev, log, rb);
    }

    /// <summary>Frames out of <paramref name="frames"/> on which the move back or the caster's ask for the huge array added a refusal.</summary>
    private static int RetryFrames(VkBackend dev, ExtenderLog log, int frames)
    {
        int rose = 0;
        for (int f = 0; f < frames; f++)
        {
            int before = dev.Faults;
            ResidencyFrame(dev, log);
            CasterPass.VkSunArrayForCheck(dev, HugeSide, HugeLayers);
            if (dev.Faults > before) rose++;
        }
        return rose;
    }

    // Given a mesh arena grow that does not fit after eviction
    // When it is tried
    // Then the meshes already uploaded keep drawing, and cx.log names the grow and its MiB once
    /// <summary>E9: a mesh uploads, filler leaves no room with nothing idle to evict, then a grow over two pumps.
    /// Oracle: the vertex buffer the first mesh drew from, kept, and the MiB by hand.</summary>
    private static void GrowRefused(VkBackend dev, Checker check, ExtenderLog log, BufferId rb, List<string> heard, int growMiB)
    {
        bool reset = MeshArena.ResetForCheck();
        check.Expect(reset, "E9: the arena holds live meshes");
        if (!reset) return;
        MeshArena.VkForgetForCheck();
        int small = ResidencyMesh(6393, 1000);
        MeshArena.VkPumpForCheck(dev);
        BufferId before = MeshArena.VkVbo(MeshArena.Fmt.Static);
        check.Expect(!before.IsNull, "E9: precondition: the first mesh did not upload");
        long backed = dev.Backed(before);
        int before0 = Count(heard, MeshArena.GrowRefusedTag, $"to {growMiB} MiB");
        List<BufferId> fill = FullHeap(dev, "golden grow filler");
        int[] big = GrowMeshes(6410);
        MeshArena.VkPumpForCheck(dev);
        ResidencyFrame(dev, log);
        MeshArena.VkPumpForCheck(dev);
        BufferId after = MeshArena.VkVbo(MeshArena.Fmt.Static);
        check.Expect(!after.IsNull && after == before, "E9: the refused grow did not leave the uploaded meshes on their own vertex buffer");
        check.Expect(dev.Backed(after) == backed, $"E9: precondition: the full heap gave the arena {dev.Backed(after) - backed} bytes more");
        int named = Count(heard, MeshArena.GrowRefusedTag, $"to {growMiB} MiB") - before0;
        check.Expect(named == 1, $"E9: cx.log names the {growMiB} MiB grow {named} times, not once");
        foreach (BufferId b in fill) dev.Destroy(b);
        MeshArena.Release(small);
        Release(big);
        MeshArena.FrameEdgeForCheck();
        MeshArena.VkForgetForCheck();
        Settle(dev, log, rb);
    }

    // Given a mesh arena grow the device refused
    // When it is refused again a period later, and room returns inside the next period
    // Then cx.log still names it once, and the arena keeps its buffer until that period ends, then grows
    /// <summary>GrowWaits: E9's refusal held for a period, then the filler goes. Oracle: one log line by hand, the
    /// first mesh's vertices kept as they are half a period, past the freed filler, and longer a period after.</summary>
    private static void GrowWaits(VkBackend dev, Checker check, ExtenderLog log, BufferId rb, List<string> heard, int growMiB)
    {
        bool reset = MeshArena.ResetForCheck();
        check.Expect(reset, "GrowWaits: the arena holds live meshes");
        if (!reset) return;
        MeshArena.VkForgetForCheck();
        int before0 = Count(heard, MeshArena.GrowRefusedTag, $"to {growMiB} MiB");
        int small = ResidencyMesh(6393, 1000);
        MeshArena.VkPumpForCheck(dev);
        BufferId before = MeshArena.VkVbo(MeshArena.Fmt.Static);
        long backed = dev.Backed(before);
        List<BufferId> fill = FullHeap(dev, "golden grow-wait filler");
        int[] big = GrowMeshes(6410);
        for (int f = 0; f <= Period + 1; f++) { MeshArena.VkPumpForCheck(dev); ResidencyFrame(dev, log); }
        int named = Count(heard, MeshArena.GrowRefusedTag, $"to {growMiB} MiB") - before0;
        check.Expect(named == 1, $"GrowWaits: two refused periods named the grow {named} times, not once");
        foreach (BufferId b in fill) dev.Destroy(b);
        for (int f = 0; f < Period / 2; f++) { MeshArena.VkPumpForCheck(dev); ResidencyFrame(dev, log); }
        check.Expect(MeshArena.VkVbo(MeshArena.Fmt.Static) == before && dev.Backed(before) == backed, "GrowWaits: the arena tried the grow again inside the period");
        for (int f = 0; f <= Period; f++) { MeshArena.VkPumpForCheck(dev); ResidencyFrame(dev, log); }
        BufferId after = MeshArena.VkVbo(MeshArena.Fmt.Static);
        check.Expect(dev.Backed(after) > backed, "GrowWaits: the arena did not grow a period after room returned");
        MeshArena.Release(small);
        Release(big);
        MeshArena.FrameEdgeForCheck();
        MeshArena.VkForgetForCheck();
        Settle(dev, log, rb);
    }

    /// <summary>Does <paramref name="dev"/> have buffers that take memory a piece at a time?</summary>
    private static bool Growing(VkBackend dev)
    {
        BufferId b = dev.Reserve(new BufferDesc(MiB, BufferUse.Vertex, MemoryKind.Device, "golden growing"));
        dev.Destroy(b);
        return !b.IsNull;
    }

    /// <summary>The least room a growing buffer takes, 256 KiB by hand.</summary>
    private const long LeastPiece = 256 << 10;

    /// <summary>The device-local heaps filled until there is no room for that, no texture evicted for it.</summary>
    private static List<BufferId> FullHeap(VkBackend dev, string label)
    {
        BufferId most = Filler(dev, 8 * MiB, label);
        List<BufferId> fill = HoleFillers(dev, label);
        fill.AddRange(HoleFillers(dev, label, LeastPiece, EveryMiB));
        if (!most.IsNull) fill.Add(most);
        return fill;
    }

    /// <summary>MiB buffers enough to fill what the fillers leave of the capped device-local heaps, and the MiB the
    /// scattered-holes example leaves of the largest: enough that the allocator shares blocks out rather than give each buffer
    /// memory of its own.</summary>
    private const int EveryMiB = 4 * SpillCapMiB, HolesMiB = 1024;

    // Given a full device where room came back in many places and in none of them more than a MiB, as evicted textures leave it
    // When meshes grow the arena past what it holds
    // Then all of them have room at once, in the buffer it had, and such a buffer keeps what it held and reads zero where nothing was written
    /// <summary>#935, at 3072 MiB: a mesh uploads, a filler and MiB buffers fill the heaps, every other one goes and 2 MiB buffers take what holes
    /// are as large, then the grow. Oracle: a buffer
    /// of the grow's size is refused there, and the bytes of <see cref="GrowingKeepsBytes"/>.</summary>
    private static void GrowsIntoHoles(VkBackend dev, Checker check, ExtenderLog log, BufferId rb)
    {
        if (!Growing(dev)) { check.Skip("this device has no sparse residency for buffers, so its arena is made again to grow"); return; }
        bool reset = MeshArena.ResetForCheck();
        check.Expect(reset, "GrowsIntoHoles: the arena holds live meshes");
        if (!reset) return;
        MeshArena.VkForgetForCheck();
        int small = ResidencyMesh(6420, 1000);
        MeshArena.VkPumpForCheck(dev);
        BufferId vbo = MeshArena.VkVbo(MeshArena.Fmt.Static);
        BufferId most = Filler(dev, HolesMiB * MiB, "golden grow most"), others = OtherHeapsFiller(dev, "golden grow other heaps");
        List<BufferId> fill = HoleFillers(dev, "golden grow hole", MiB, EveryMiB);
        for (int i = 0; i < fill.Count; i += 2) dev.Destroy(fill[i]);
        Settle(dev, log, rb);
        // buffers that had memory of their own gave it back to the heap: what is 2 MiB or more in one place is taken again
        List<BufferId> plugs = HoleFillers(dev, "golden grow plug", 2 * MiB, EveryMiB);
        VkBackend.IResidents? residents = dev.Residents;
        dev.Residents = null;
        BufferId whole = dev.CreateBuffer(new BufferDesc(GrowingMiB * MiB, BufferUse.Vertex, MemoryKind.Device, "golden grow whole"));
        dev.Residents = residents;
        check.Expect(whole.IsNull, $"GrowsIntoHoles: precondition: the heap still has {GrowingMiB}MiB in one place");
        dev.Destroy(whole);
        int free = (fill.Count + 1) / 2 - 2 * plugs.Count;
        check.Expect(free >= 2 * GrowingMiB, $"GrowsIntoHoles: precondition: {free}MiB is free in small holes, of {fill.Count}MiB of buffers and {plugs.Count} plugs");
        int[] big = GrowMeshes(6421);
        MeshArena.VkPumpForCheck(dev);
        check.Expect(MeshArena.VkVbo(MeshArena.Fmt.Static) == vbo && !vbo.IsNull, "GrowsIntoHoles: the arena's vertex buffer was replaced");
        check.Expect(dev.Backed(vbo) >= GrowingMiB * MiB, $"GrowsIntoHoles: the arena has {dev.Backed(vbo) / MiB}MiB, with {free}MiB free in small holes");
        GrowingKeepsBytes(dev, check);
        for (int i = 1; i < fill.Count; i += 2) dev.Destroy(fill[i]);
        foreach (BufferId b in plugs) dev.Destroy(b);
        dev.Destroy(most);
        dev.Destroy(others);
        MeshArena.Release(small);
        Release(big);
        MeshArena.FrameEdgeForCheck();
        MeshArena.VkForgetForCheck();
        dev.Destroy(vbo);
        Settle(dev, log, rb);
    }

    /// <summary>A buffer of the arena's kind that can be read back, grown twice in small holes. Oracle: the bytes written at
    /// its start before the second grow and at its end after, 0 between them, and a write past its end refused.</summary>
    private static void GrowingKeepsBytes(VkBackend dev, Checker check)
    {
        const int First = 5 * (int)MiB, Second = 14 * (int)MiB, Written = 4096;
        BufferId b = dev.Reserve(new BufferDesc(64 * MiB, BufferUse.Vertex | BufferUse.CopySrc, MemoryKind.Device, "golden growing bytes"));
        var ones = new byte[Written];
        var twos = new byte[Written];
        Array.Fill(ones, (byte)1);
        Array.Fill(twos, (byte)2);
        bool first = dev.Back(b, First) >= First && dev.Upload(b, 0, ones);
        check.Expect(first && !dev.Upload(b, dev.Backed(b), twos), "GrowsIntoHoles: the first pieces were refused, or a write past them was not");
        bool second = dev.Back(b, Second) >= Second && dev.Upload(b, Second - Written, twos);
        var got = new byte[Second];
        check.Expect(second && dev.ReadBack(b, got), "GrowsIntoHoles: the later pieces or the readback were refused");
        bool kept = got.AsSpan(0, Written).SequenceEqual(ones) && got.AsSpan(Second - Written).SequenceEqual(twos);
        check.Expect(kept && !got.AsSpan(Written, Second - 2 * Written).ContainsAnyExcept((byte)0),
                     "GrowsIntoHoles: a grown buffer lost what it held, or its new pieces do not read zero");
        dev.Destroy(b);
    }

    // Given a device whose only heap is host-visible (an integrated GPU)
    // When it runs
    // Then nothing is refused or reported as in system RAM
    /// <summary>E12: on a device whose every device-local type is host-visible, idle textures, a target and a mesh
    /// grow. Oracle: no refusal counted and no allocation on a heap that is not device-local.</summary>
    private static void UnifiedHeapNothingSpills(VkBackend vk, ExtenderLog log)
    {
        var check = new Checker(log, "GpuGolden.UnifiedHeap.SelfCheck");
        if (!vk.UnifiedMemory)
        {
            check.Skip("this host's device has device-local memory the CPU cannot map: no integrated GPU here");
            return;
        }
        var heard = new List<string>();
        VkBackend? dev = Capped(check, heard, SpillCapMiB, "E12");
        if (dev == null) return;
        VkTextures.DeviceForCheck(dev);
        try
        {
            int faults = dev.Faults;
            uint gl = VkTextures.NewName();
            ImageId tex = OwnedTexture(dev, gl, IdleSide, "golden unified texture");
            ImageId target = Target(dev, 4, "golden unified target", null);
            check.Expect(dev.Faults == faults, $"E12: {dev.Faults - faults} refusals on a device whose only heap is host-visible");
            check.Expect(!tex.IsNull && !dev.InSystemRam(tex), "E12: a texture is reported as in system RAM on an integrated GPU");
            check.Expect(!target.IsNull && !dev.InSystemRam(target), "E12: a render target is reported as in system RAM on an integrated GPU");
            VkTextures.Forget(gl);
            dev.Destroy(target);
        }
        finally
        {
            VkTextures.DeviceForCheck(null);
            dev.Dispose();
        }
    }
}
