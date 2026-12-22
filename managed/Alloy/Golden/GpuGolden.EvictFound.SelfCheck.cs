using System;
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
            }
        }
        finally
        {
            AlloyRenderer.DropHoldFixture(slot);
            VkTextures.Forget(held);
            VkTextures.Forget(loose);
            VkTextures.DeviceForCheck(null);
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
