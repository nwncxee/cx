using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>Found tests on which textures an eviction picks and what a restore tells the records, on this device
/// uncapped: eviction is asked for directly. Oracle: each name's residency and the record epoch, by hand.</summary>
internal static partial class GpuGolden
{
    /// <summary>Side of each texture these tests evict; any size serves, since the eviction is asked for one texture's bytes.</summary>
    private const int EvictSide = 16;

    /// <summary>The found eviction tests, under a name of their own; a failure fails <paramref name="suite"/> too.</summary>
    private static void EvictFoundSelfCheck(VkBackend vk, Checker suite, ExtenderLog log)
    {
        var check = new Checker(log, "GpuGolden.EvictFound");
        VkTextures.DeviceForCheck(vk);
        SmallLevelsComeBack(vk, check, log);
        PiecesComeBack(vk, check, log);
        NestedEvictionRefused(vk, check, log);
        FailedReadKeepsTextures(vk, check, log);
        uint held = VkTextures.NewName(), loose = VkTextures.NewName();
        int slot = -1;
        try
        {
            bool made = !OwnedTexture(vk, held, EvictSide, "golden evict held").IsNull
                      & !OwnedTexture(vk, loose, EvictSide, "golden evict loose").IsNull;
            check.Expect(made, "evict found: a 16x16 owned texture was refused");
            if (made)
            {
                slot = RecordHeldSpared(vk, check, log, held, loose);
                RestoreRestagesRecords(vk, check, log, loose);
                PaletteHeldSpared(vk, check, log, loose);
            }
        }
        finally
        {
            AlloyRenderer.DropHoldFixture(slot);
            VkTextures.Forget(held);
            VkTextures.Forget(loose);
            VkTextures.DeviceForCheck(null);
        }
        if (vk.HostSharesDevice)
        {
            FullHeapEvicts(check, log);
            UploadMakesRoom(check, log);
            UploadAsksOnlyASharedHeap(check, log, hostApart: false);
            UploadAsksOnlyASharedHeap(check, log, hostApart: true);
        }
        if (!check.Ok) suite.Ok = false;
        log.Info(check.Ok ? "GpuGolden.EvictFound: passed" : "GpuGolden.EvictFound: FAILED");
    }

    /// <summary>Side and levels of the small-level textures: 6, 3 and 1, so no level of the one-byte one but the first
    /// is whole words, nor any but the first of the two-byte one.</summary>
    private const int TailSide = 6, TailLevels = 3;

    // Given a one-byte and a two-byte texture whose levels go down to 1x1, so the last ones hold under four bytes
    // When room is asked for and both are idle, then both are drawn again
    // Then both leave the device, and come back with every byte of every level
    private static void SmallLevelsComeBack(VkBackend vk, Checker check, ExtenderLog log)
    {
        uint one = VkTextures.NewName(), two = VkTextures.NewName();
        try
        {
            check.Expect(TailTexture(vk, one, Format.R8, 1) & TailTexture(vk, two, Format.Rg8, 2), "evict small levels: a texture or its fill was refused");
            for (int f = 0; f < 3; f++) ResidencyFrame(vk, log);
            bool evicted = vk.Residents?.Evict(VkTextures.Bytes(one) + VkTextures.Bytes(two)) == true;
            check.Expect(evicted && !VkTextures.Resident(one) && !VkTextures.Resident(two),
                         "evict small levels: idle one- and two-byte textures stayed on the device, so nothing evicted with them is freed either");
            if (!evicted) return;
            VkTextures.Index((int)one);
            VkTextures.Index((int)two);
            ResidencyFrame(vk, log);
            TailReads(vk, check, log, one, Format.R8, 1);
            TailReads(vk, check, log, two, Format.Rg8, 2);
        }
        finally
        {
            VkTextures.Forget(one);
            VkTextures.Forget(two);
        }
    }

    /// <summary>The bytes <see cref="TailTexture"/> fills level <paramref name="level"/> with.</summary>
    private static byte[] TailTexels(int level, int texel)
    {
        int side = Math.Max(1, TailSide >> level);
        var px = new byte[side * side * texel];
        for (int i = 0; i < px.Length; i++) px[i] = (byte)(17 + 60 * level + 90 * texel + i);
        return px;
    }

    /// <summary>An owned <paramref name="texel"/>-byte texture with every level filled by hand; false when refused.</summary>
    private static bool TailTexture(VkBackend vk, uint gl, Format f, int texel)
    {
        bool ok = !VkTextures.Create(vk, gl, f, TailSide, TailSide, TailLevels, false, ResidencySampler, $"golden evict small levels {f}").IsNull;
        for (int l = 0; l < TailLevels; l++) ok = ok && VkTextures.Upload(vk, gl, l, TailTexels(l, texel));
        return ok;
    }

    /// <summary><paramref name="gl"/> is on the device and each level reads the bytes <see cref="TailTexture"/> gave it.</summary>
    private static void TailReads(VkBackend vk, Checker check, ExtenderLog log, uint gl, Format f, int texel)
    {
        const int Slot = 128;   // room for the largest level, 72 bytes
        ImageId img = VkTextures.ResidentImage(gl);
        BufferId rb = vk.CreateBuffer(new BufferDesc(TailLevels * Slot, BufferUse.CopyDst, MemoryKind.Readback, "golden evict small levels read"));
        try
        {
            check.Expect(!img.IsNull && !rb.IsNull, $"evict small levels: the {f} texture did not come back, or its readback was refused");
            if (img.IsNull || rb.IsNull) return;
            var cl = new CommandList("golden evict small levels readback", 1 << 10, log);
            for (int l = 0; l < TailLevels; l++)
            {
                int side = Math.Max(1, TailSide >> l);
                cl.CopyImageToBuffer(new CopyToBufferCmd(img, new ImageRegion(l, 0, 0, 0), side, side, rb, l * Slot));
            }
            bool ran = vk.Submit(cl) && vk.WaitSubmitted();
            check.Expect(ran, $"evict small levels: the {f} readback was refused");
            for (int l = 0; ran && l < TailLevels; l++)
            {
                byte[] want = TailTexels(l, texel), got = new byte[want.Length];
                check.Expect(vk.ReadMapped(rb, l * Slot, got) && got.AsSpan().SequenceEqual(want),
                             $"evict small levels: {f} level {l} came back with other bytes than it was evicted with");
            }
        }
        finally { vk.Destroy(rb); }
    }

    /// <summary>The pieces golden's textures: levels wider than tall and block rows that end short, with more bytes in
    /// all (over 600 KiB by hand) than the 64 KiB readback they leave through; the last has block-compressed levels of
    /// 360000 and 90000 bytes, which leave in parts themselves.</summary>
    private static readonly (Format F, int W, int H, int Mips)[] PieceTextures =
        [(Format.Rgba8, 200, 150, 3), (Format.Bc3, 200, 120, 3), (Format.Rg8, 90, 170, 2),
         (Format.Bc3, 600, 600, 2)];

    // Given idle textures, plain and block-compressed, and a readback that holds 64 KiB at most
    // When room is asked for all of them
    // Then all leave the device a piece at a time, and come back with every byte of every level
    /// <summary>Oracle: the bytes each level was filled with. The hold on the readback's size stands in for a full
    /// single heap, so the pieces run on any card.</summary>
    private static void PiecesComeBack(VkBackend vk, Checker check, ExtenderLog log)
    {
        var gls = new uint[PieceTextures.Length];
        long all = 0;
        try
        {
            for (int i = 0; i < gls.Length; i++)
            {
                (Format f, int w, int h, int mips) = PieceTextures[i];
                gls[i] = VkTextures.NewName();
                bool ok = !VkTextures.Create(vk, gls[i], f, w, h, mips, false, ResidencySampler, $"golden evict pieces {f}").IsNull;
                for (int l = 0; l < mips; l++) ok = ok && VkTextures.Upload(vk, gls[i], l, PieceTexels(i, l));
                check.Expect(ok, $"evict pieces: the {f} texture or its fill was refused");
                all += VkTextures.Bytes(gls[i]);
            }
            for (int f = 0; f < 3; f++) ResidencyFrame(vk, log);
            VkTextures.CapReadbackForCheck(64 << 10);
            long before = vk.Submits;
            bool evicted = vk.Residents?.Evict(all) == true;
            check.Expect(evicted && Array.TrueForAll(gls, gl => !VkTextures.Resident(gl)),
                         "evict pieces: idle textures stayed on the device because no readback held them all at once");
            check.Expect(all > 3 * (64 << 10) && vk.Submits - before >= 4, $"evict pieces: {all} bytes left through 64 KiB in {vk.Submits - before} submits");
            if (!evicted) return;
            foreach (uint gl in gls) VkTextures.Index((int)gl);
            ResidencyFrame(vk, log);
            for (int i = 0; i < gls.Length; i++) PieceReads(vk, check, log, i, gls[i]);
        }
        finally
        {
            VkTextures.CapReadbackForCheck(long.MaxValue);
            foreach (uint gl in gls) VkTextures.Forget(gl);
        }
    }

    /// <summary>Level <paramref name="level"/> of piece texture <paramref name="i"/>: no two rows the same.</summary>
    private static byte[] PieceTexels(int i, int level)
    {
        (Format f, int w, int h, _) = PieceTextures[i];
        w = Math.Max(1, w >> level);
        h = Math.Max(1, h >> level);
        var px = new byte[f == Format.Bc3 ? (w + 3) / 4 * ((h + 3) / 4) * 16 : w * h * (f == Format.Rg8 ? 2 : 4)];
        for (int b = 0; b < px.Length; b++) px[b] = (byte)(b * 7 + b / 251 + 31 * level + 101 * i);
        return px;
    }

    /// <summary>Piece texture <paramref name="i"/> is on the device and each level reads the bytes it was filled with.</summary>
    private static void PieceReads(VkBackend vk, Checker check, ExtenderLog log, int i, uint gl)
    {
        (Format f, int w, int h, int mips) = PieceTextures[i];
        ImageId img = VkTextures.ResidentImage(gl);
        check.Expect(!img.IsNull, $"evict pieces: the {f} texture did not come back");
        for (int l = 0; l < mips && !img.IsNull; l++)
        {
            byte[] want = PieceTexels(i, l), got = new byte[want.Length];
            BufferId rb = vk.CreateBuffer(new BufferDesc(want.Length, BufferUse.CopyDst, MemoryKind.Readback, "golden evict pieces read"));
            var cl = new CommandList("golden evict pieces readback", 1 << 10, log);
            cl.CopyImageToBuffer(new CopyToBufferCmd(img, new ImageRegion(l, 0, 0, 0), Math.Max(1, w >> l), Math.Max(1, h >> l), rb, 0));
            bool ran = !rb.IsNull && vk.Submit(cl) && vk.WaitSubmitted() && vk.ReadMapped(rb, 0, got);
            check.Expect(ran && got.AsSpan().SequenceEqual(want), $"evict pieces: {f} level {l} came back with other bytes than it left with");
            vk.Destroy(rb);
        }
    }

    // Given two idle textures and a list held for the next submit, whose callback asks for room itself
    // When an eviction runs, and its own wait hands that callback back
    // Then the callback's eviction is refused, and the textures come back with every byte
    private static void NestedEvictionRefused(VkBackend vk, Checker check, ExtenderLog log)
    {
        uint one = VkTextures.NewName(), two = VkTextures.NewName();
        try
        {
            check.Expect(TailTexture(vk, one, Format.R8, 1) & TailTexture(vk, two, Format.Rg8, 2), "nested eviction: a texture or its fill was refused");
            for (int f = 0; f < 3; f++) ResidencyFrame(vk, log);
            long bytes = VkTextures.Bytes(one) + VkTextures.Bytes(two);
            int faults = vk.Faults;
            bool evicting = false, asked = false, nested = false;
            var cl = new CommandList("golden nested eviction", 1 << 8, log);
            cl.WhenDone((_, _) => { asked = evicting; nested = vk.Residents?.Evict(bytes) == true; }, 0);
            // Held, so that the eviction's own submit is what sends it: a list sent here may be done, and its callback run, before
            // the eviction begins.
            bool held = vk.HoldForPresent(cl);
            evicting = true;
            bool evicted = held && vk.Residents?.Evict(bytes) == true;
            evicting = false;
            check.Expect(evicted && asked, $"nested eviction: precondition: the eviction ran ({evicted}) and the callback in it ({asked})");
            check.Expect(!nested && vk.Faults == faults, $"nested eviction: an eviction ran inside another (freed {nested}, {vk.Faults - faults} faults)");
            VkTextures.Index((int)one);
            VkTextures.Index((int)two);
            ResidencyFrame(vk, log);
            TailReads(vk, check, log, one, Format.R8, 1);
            TailReads(vk, check, log, two, Format.Rg8, 2);
        }
        finally
        {
            VkTextures.Forget(one);
            VkTextures.Forget(two);
        }
    }

    // Given an idle texture and a device that refuses to be read back
    // When room is asked for
    // Then nothing is freed, and the texture keeps its place and its bytes
    private static void FailedReadKeepsTextures(VkBackend vk, Checker check, ExtenderLog log)
    {
        uint gl = VkTextures.NewName();
        try
        {
            check.Expect(TailTexture(vk, gl, Format.R8, 1), "failed read: the texture or its fill was refused");
            for (int f = 0; f < 3; f++) ResidencyFrame(vk, log);
            VkTextures.FailReadsForCheck(true);
            bool evicted = vk.Residents?.Evict(VkTextures.Bytes(gl)) == true;
            VkTextures.FailReadsForCheck(false);
            check.Expect(!evicted && VkTextures.Resident(gl), "failed read: a texture whose texels were never read was freed");
            if (!VkTextures.Resident(gl)) { VkTextures.Index((int)gl); ResidencyFrame(vk, log); }
            TailReads(vk, check, log, gl, Format.R8, 1);
        }
        finally
        {
            VkTextures.FailReadsForCheck(false);
            VkTextures.Forget(gl);
        }
    }

    /// <summary>The full-heap golden's cap and the room its last fillers take, the least a readback asks for.</summary>
    private const int FullCapMiB = 256;
    private const long FullHole = 64 << 10;

    // Given a device whose one heap is so full that not even the least readback fits, and an idle texture on it
    // When an eviction runs
    // Then the texture leaves through the readback held since the device came, and comes back once there is room
    private static void FullHeapEvicts(Checker check, ExtenderLog log)
    {
        VkBackend? dev = Capped(check, [], FullCapMiB, "evict full heap");
        if (dev == null) return;
        VkTextures.DeviceForCheck(dev);
        try
        {
            uint idle = VkTextures.NewName();
            check.Expect(!OwnedTexture(dev, idle, EvictSide, "golden evict full").IsNull, "evict full heap: the idle texture was refused");
            for (int f = 0; f < 3; f++) ResidencyFrame(dev, log);
            var held = new List<BufferId> { Filler(dev, 0, "golden evict filler") };
            held.AddRange(HoleFillers(dev, "golden evict hole"));
            held.AddRange(HoleFillers(dev, "golden evict small hole", FullHole, FullCapMiB * 16));
            BufferId least = dev.CreateReadback(FullHole, FullHole, "golden evict least", out _);
            check.Expect(least.IsNull, "evict full heap: precondition: the filled heap still seats the least readback");
            dev.Destroy(least);
            check.Expect(dev.Residents?.Evict(VkTextures.Bytes(idle)) == true && !VkTextures.Resident(idle),
                         "evict full heap: the idle texture stayed, though the held readback could take it out");
            foreach (BufferId b in held) dev.Destroy(b);
            for (int f = 0; f < 3; f++) ResidencyFrame(dev, log);
            VkTextures.Index((int)idle);
            for (int f = 0; f < 3; f++) ResidencyFrame(dev, log);
            check.Expect(VkTextures.Index((int)idle) != 0, "evict full heap: the texture did not come back once the heap had room");
            VkTextures.Forget(idle);
        }
        finally
        {
            VkTextures.DeviceForCheck(null);
            dev.Dispose();
        }
    }

    /// <summary>Side of the idle texture an upload buffer takes the place of, 4 MiB by hand, and the buffer's bytes: past
    /// any hole the MiB fillers leave.</summary>
    private const int UploadIdleSide = 1024;
    private const long UploadBytes = 2 << 20;

    // Given a device whose one heap is full, with an idle texture on it
    // When a buffer the CPU writes is asked for
    // Then the texture leaves and the buffer has its room, as a device buffer would
    private static void UploadMakesRoom(Checker check, ExtenderLog log)
    {
        VkBackend? dev = Capped(check, [], FullCapMiB, "evict for an upload");
        if (dev == null) return;
        VkTextures.DeviceForCheck(dev);
        uint idle = VkTextures.NewName();
        try
        {
            check.Expect(!OwnedTexture(dev, idle, UploadIdleSide, "golden evict for an upload").IsNull, "evict for an upload: the idle texture was refused");
            for (int f = 0; f < 3; f++) ResidencyFrame(dev, log);
            Filler(dev, 0, "golden upload filler");
            HoleFillers(dev, "golden upload hole");
            var want = new BufferDesc(UploadBytes, BufferUse.Uniform, MemoryKind.Upload, "golden upload");
            VkBackend.IResidents? residents = dev.Residents;
            dev.Residents = null;
            check.Expect(dev.CreateBuffer(want).IsNull, "evict for an upload: precondition: the filled heap still seats the buffer");
            dev.Residents = residents;
            check.Expect(!dev.CreateBuffer(want).IsNull && !VkTextures.Resident(idle),
                         "evict for an upload: a buffer the CPU writes was refused while an idle texture held its room");
        }
        finally
        {
            VkTextures.Forget(idle);
            VkTextures.DeviceForCheck(null);
            dev.Dispose();
        }
    }

    /// <summary>A texture table with nothing idle, which counts the times it is asked for room.</summary>
    private sealed class AskedForRoom : VkBackend.IResidents
    {
        public int Asked;
        public bool Evict(long bytes) { Asked++; return false; }
        public void FrameEnd() { }
    }

    // Given a full device, and the same one taken for a card whose CPU memory is a heap of its own
    // When a buffer the CPU writes is refused for room
    // Then the textures are asked to make some on the first, and left alone on the second, where theirs cannot hold it
    private static void UploadAsksOnlyASharedHeap(Checker check, ExtenderLog log, bool hostApart)
    {
        VkBackend? dev = Capped(check, [], FullCapMiB, "room for an upload", hostApart);
        if (dev == null) return;
        try
        {
            check.Expect(dev.HostSharesDevice != hostApart, $"room for an upload: precondition: the device shares its heap {dev.HostSharesDevice}, apart {hostApart}");
            Filler(dev, 0, "golden upload filler");
            HoleFillers(dev, "golden upload hole");
            var table = new AskedForRoom();
            dev.Residents = table;
            int faults = dev.Faults;
            bool made = !dev.CreateBuffer(new BufferDesc(UploadBytes, BufferUse.Uniform, MemoryKind.Upload, "golden upload")).IsNull;
            check.Expect(!made && dev.LastRefusalWasRoom && dev.Faults == faults + 1,
                         $"room for an upload: precondition: the filled heap seats the buffer ({made}), or its refusal is not one fault ({dev.Faults - faults}): {dev.LastFault}");
            check.Expect(table.Asked == (hostApart ? 0 : 1),
                         $"room for an upload: with the CPU's memory {(hostApart ? "a heap of its own" : "on the textures' heap")} they were asked for room {table.Asked} times");
        }
        finally
        {
            dev.Residents = null;
            dev.Dispose();
        }
    }

    // Given a record that holds texture T, staged once, then many frames with no restage, and a texture no record holds drawn since
    // When eviction runs for one texture's room
    // Then T stays on the device and the texture no record holds is evicted
    private static int RecordHeldSpared(VkBackend vk, Checker check, ExtenderLog log, uint held, uint loose)
    {
        ResidencyFrame(vk, log);
        VkTextures.Index((int)held);
        int slot = AlloyRenderer.HoldFixture(held);
        check.Expect(slot >= 0, "evict held: no record slot was free for the fixture");
        for (int f = 0; f < 3; f++) ResidencyFrame(vk, log);
        VkTextures.Index((int)loose);
        for (int f = 0; f < 3; f++) ResidencyFrame(vk, log);
        bool evicted = vk.Residents?.Evict(VkTextures.Bytes(loose)) == true;
        check.Expect(evicted, "evict held: nothing was evicted, though one texture no record holds is idle");
        check.Expect(VkTextures.Resident(held), "evict held: the texture a live record holds was evicted because the record was not restaged");
        check.Expect(!VkTextures.Resident(loose), "evict held: the idle texture no record holds stayed on the device");
        return slot;
    }

    // Given a live content row whose last palette slot holds texture T, and frames in which no row changed
    // When eviction runs for T's room, then again with the row freed
    // Then T stays on the device while the row lives, and goes once it is free
    private static void PaletteHeldSpared(VkBackend vk, Checker check, ExtenderLog log, uint palette)
    {
        int row = Db.ContentTable.HoldFixture(palette);
        check.Expect(row >= 0, "evict palette: no content row was free for the fixture");
        for (int f = 0; f < 3; f++) ResidencyFrame(vk, log);
        vk.Residents?.Evict(VkTextures.Bytes(palette));
        check.Expect(VkTextures.Resident(palette), "evict palette: a live content row's palette was evicted as idle");
        Db.ContentTable.Free(row, int.MaxValue);
        for (int f = 0; f < 3; f++) ResidencyFrame(vk, log);
        vk.Residents?.Evict(VkTextures.Bytes(palette));
        check.Expect(!VkTextures.Resident(palette), "evict palette: the freed row's palette stayed on the device");
    }

    // Given a parked texture a restaged record asked for, so the record holds the stand-in's index
    // When the frame's end seats it again
    // Then every record is staged again, and a frame that seats nothing stages none
    private static void RestoreRestagesRecords(VkBackend vk, Checker check, ExtenderLog log, uint parked)
    {
        check.Expect(VkTextures.Index((int)parked) == 0, "restore: precondition: the evicted texture did not draw the stand-in");
        int before = AlloyRenderer.RecordEpoch;
        ResidencyFrame(vk, log);
        check.Expect(VkTextures.Resident(parked), "restore: the wanted texture was not seated at the frame's end");
        int seated = AlloyRenderer.RecordEpoch;
        check.Expect(seated != before, "restore: the texture came back but no record is staged again, so each keeps the stand-in's index");
        ResidencyFrame(vk, log);
        check.Expect(AlloyRenderer.RecordEpoch == seated, "restore: a frame that seated nothing staged every record again");
    }
}
