using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The alias groups past the approved examples: two members used in one submit each read back their own colour, a
/// group's allocation follows its largest member, and every way a lane can hold two live members at once is refused.
/// Oracles: hand-written clear colours, the device's own size for a lone image, and the refusal count before a case.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>The alias goldens past the approved ones, on a settle buffer of their own.</summary>
    private static void VmaMoreSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        BufferId settle = vk.CreateBuffer(new BufferDesc(64, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden vma more settle"));
        check.Expect(!settle.IsNull, "the alias goldens' settle buffer was refused (logged above)");
        if (settle.IsNull) return;
        AliasOneSubmit(vk, check, log);
        AliasTwoLive(vk, check, log);
        AliasStaleStorageRead(vk, check, log);
        AliasPartialCopyRefused(vk, check, log);
        AliasUsedThroughGrow(vk, check, log, settle, handedOver: false);
        AliasUsedThroughGrow(vk, check, log, settle, handedOver: true);
        AliasFollowsLargest(vk, check, log, settle, 4, 64, dropLarger: false);
        AliasFollowsLargest(vk, check, log, settle, 4, 64, dropLarger: true);
        vk.Destroy(settle);
    }

    /// <summary>Clear <paramref name="img"/> to <paramref name="c"/> in a pass of its own, into <paramref name="cl"/>.</summary>
    private static void ClearInto(CommandList cl, ImageId img, Vector4 c)
    {
        ReadOnlySpan<ColorAttachment> at = [new ColorAttachment(img, 0, 0, LoadOp.Clear, StoreOp.Store, c)];
        cl.BeginRenderPass(new RenderPassDesc(at));
        cl.EndRenderPass();
    }

    /// <summary>Holds the ordering between two members inside one submit, at a size whose copy outlasts a clear, and
    /// that the ordered use of two members refuses nothing; turns red when the barrier a claim places stops waiting
    /// on the other member's work, or when one member's write and read is taken for two live members.</summary>
    private static void AliasOneSubmit(VkBackend vk, Checker check, ExtenderLog log)
    {
        const int Side = 4096, Bytes = Side * Side * 4;
        ImageId first = Target(vk, Side, "golden alias one-submit first", "golden one"), second = Target(vk, Side, "golden alias one-submit second", "golden one");
        BufferId ra = vk.CreateBuffer(new BufferDesc(Bytes, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden alias one-submit read a"));
        BufferId rb = vk.CreateBuffer(new BufferDesc(Bytes, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden alias one-submit read b"));
        try
        {
            check.Expect(!first.IsNull && !second.IsNull && !ra.IsNull && !rb.IsNull, "a one-submit alias target was refused (logged above)");
            if (first.IsNull || second.IsNull || ra.IsNull || rb.IsNull) return;
            vk.EndAliasFrame();
            int faults = vk.Faults;
            var cl = new CommandList("golden alias one submit", 1 << 10, log);
            ClearInto(cl, first, new Vector4(1, 0, 0, 1));
            cl.CopyImageToBuffer(new CopyToBufferCmd(first, new ImageRegion(0, 0, 0, 0), Side, Side, ra, 0));
            ClearInto(cl, second, new Vector4(0, 0, 1, 1));
            cl.CopyImageToBuffer(new CopyToBufferCmd(second, new ImageRegion(0, 0, 0, 0), Side, Side, rb, 0));
            var got = new byte[Bytes];
            check.Expect(vk.Submit(cl), "the one-submit alias list was refused (logged above)");
            check.Expect(vk.ReadBack(ra, got) && Solid(got, 255, 0, 0, 255), "inside one submit the first member does not read back its red");
            check.Expect(vk.ReadBack(rb, got) && Solid(got, 0, 0, 255, 255), "inside one submit the second member does not read back its blue");
            check.Expect(vk.Faults == faults, $"two members written and read in turn logged {vk.Faults - faults} refusals, not none");
        }
        finally
        {
            vk.Destroy(first); vk.Destroy(second); vk.Destroy(ra); vk.Destroy(rb);
        }
    }

    /// <summary>Holds that a member written while another member's write is unread is refused; turns red when a lane
    /// discards one member's bytes for another's without saying so.</summary>
    private static void AliasTwoLive(VkBackend vk, Checker check, ExtenderLog log)
    {
        ImageId a = Target(vk, 4, "golden two live a", "golden two live"), b = Target(vk, 4, "golden two live b", "golden two live");
        BufferId rb = vk.CreateBuffer(new BufferDesc(64, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden two live back"));
        try
        {
            check.Expect(!a.IsNull && !b.IsNull && !rb.IsNull, "a two-live-members target was refused (logged above)");
            if (a.IsNull || b.IsNull || rb.IsNull) return;
            vk.EndAliasFrame();
            int faults = vk.Faults;
            var cl = new CommandList("golden two live", 1 << 10, log);
            ClearInto(cl, a, new Vector4(1, 0, 0, 1));
            ClearInto(cl, b, new Vector4(0, 0, 1, 1));
            check.Expect(vk.Submit(cl), "the two-live-members list was refused (logged above)");
            check.Expect(vk.Faults == faults + 1,
                         $"a member written over an unread write logged {vk.Faults - faults} refusals, not 1");
            faults = vk.Faults;
            var back = new CommandList("golden two live read", 1 << 10, log);
            back.CopyImageToBuffer(new CopyToBufferCmd(a, new ImageRegion(0, 0, 0, 0), 4, 4, rb, 0));
            check.Expect(vk.Submit(back), "the read of the discarded member was refused (logged above)");
            check.Expect(vk.Faults == faults + 1,
                         $"reading the member whose bytes went logged {vk.Faults - faults} refusals, not 1");
        }
        finally { vk.Destroy(a); vk.Destroy(b); vk.Destroy(rb); }
    }

    /// <summary>Holds that a STORAGE read of a member another member took the memory from is refused; turns red when
    /// GENERAL is read as a write and the read starts from undefined memory with nothing said.</summary>
    private static void AliasStaleStorageRead(VkBackend vk, Checker check, ExtenderLog log)
    {
        ImageId a = Target(vk, 4, "golden stale read a", "golden stale read", ImageUse.Storage);
        ImageId b = Target(vk, 4, "golden stale read b", "golden stale read", ImageUse.Storage);
        BufferId rb = vk.CreateBuffer(new BufferDesc(64, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden stale read back"));
        try
        {
            check.Expect(!a.IsNull && !b.IsNull && !rb.IsNull, "a stale-read target was refused (logged above)");
            if (a.IsNull || b.IsNull || rb.IsNull) return;
            vk.EndAliasFrame();
            int faults = vk.Faults;
            var cl = new CommandList("golden stale read", 1 << 10, log);
            ClearInto(cl, a, new Vector4(1, 0, 0, 1));
            cl.CopyImageToBuffer(new CopyToBufferCmd(a, new ImageRegion(0, 0, 0, 0), 4, 4, rb, 0));
            ClearInto(cl, b, new Vector4(0, 0, 1, 1));
            check.Expect(vk.Submit(cl), "the stale-read list was refused (logged above)");
            check.Expect(vk.Faults == faults, $"writing one member, reading it and writing the other logged {vk.Faults - faults} refusals, not none");
            faults = vk.Faults;
            var read = new CommandList("golden stale storage read", 1 << 10, log);
            ReadOnlySpan<ImageId> one = [a];
            read.ReadImages(one, Access.StorageRead);
            check.Expect(vk.Submit(read), "the stale storage read was refused (logged above)");
            check.Expect(vk.Faults == faults + 1,
                         $"a storage read of the member whose memory went logged {vk.Faults - faults} refusals, not 1");
        }
        finally { vk.Destroy(a); vk.Destroy(b); vk.Destroy(rb); }
    }

    /// <summary>Holds that a partial CopyImage or BlitImage claiming an aliased image (after another member or
    /// <see cref="VkBackend.EndAliasFrame"/>) is refused loudly, while a full-mip copy succeeds and initializes
    /// the image so subsequent same-frame sub-rect patches are accepted. Oracle: hand-written clear colours.</summary>
    private static void AliasPartialCopyRefused(VkBackend vk, Checker check, ExtenderLog log)
    {
        const int Side = 4, Bytes = Side * Side * 4;
        ImageId src = Target(vk, Side, "golden partial src", null);
        ImageId patchSrc = Target(vk, Side, "golden partial patch", null);
        ImageId a = Target(vk, Side, "golden partial a", "golden partial copy");
        ImageId b = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, Side, Side, 1, 1, 1, 1,
                                                 ImageUse.Sampled | ImageUse.CopyDst | ImageUse.CopySrc,
                                                 "golden partial b", "golden partial copy"));
        BufferId rb = vk.CreateBuffer(new BufferDesc(Bytes, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden partial back"));
        try
        {
            check.Expect(!src.IsNull && !patchSrc.IsNull && !a.IsNull && !b.IsNull && !rb.IsNull,
                         "a partial-copy alias fixture target was refused (logged above)");
            if (src.IsNull || patchSrc.IsNull || a.IsNull || b.IsNull || rb.IsNull) return;
            vk.EndAliasFrame();
            var setup = new CommandList("golden partial setup", 1 << 10, log);
            ClearInto(setup, src, new Vector4(0, 1, 0, 1));
            ClearInto(setup, patchSrc, new Vector4(0, 0, 1, 1));
            ClearInto(setup, a, new Vector4(1, 0, 0, 1));
            setup.CopyImageToBuffer(new CopyToBufferCmd(a, new ImageRegion(0, 0, 0, 0), Side, Side, rb, 0));
            check.Expect(vk.Submit(setup), "the partial-copy fixture setup was refused (logged above)");

            int faults = vk.Faults;
            var partCopy = new CommandList("golden partial copy", 1 << 10, log);
            partCopy.CopyImage(new CopyImageCmd(src, new ImageRegion(0, 0, 0, 0), b, new ImageRegion(0, 0, 0, 0), 2, 2, 1));
            check.Expect(!vk.Submit(partCopy) && vk.Faults == faults + 1,
                         $"a partial CopyImage claiming an aliased image logged {vk.Faults - faults} refusals, not 1");

            faults = vk.Faults;
            var partBlit = new CommandList("golden partial blit", 1 << 10, log);
            partBlit.BlitImage(new BlitImageCmd(src, new Rect(0, 0, 2, 2), b, new Rect(0, 0, 2, 2), Filter.Nearest));
            check.Expect(!vk.Submit(partBlit) && vk.Faults == faults + 1,
                         $"a partial BlitImage claiming an aliased image logged {vk.Faults - faults} refusals, not 1");

            faults = vk.Faults;
            var full = new CommandList("golden full copy", 1 << 10, log);
            full.CopyImage(new CopyImageCmd(src, new ImageRegion(0, 0, 0, 0), b, new ImageRegion(0, 0, 0, 0), Side, Side, 1));
            full.CopyImageToBuffer(new CopyToBufferCmd(b, new ImageRegion(0, 0, 0, 0), Side, Side, rb, 0));
            var got = new byte[Bytes];
            check.Expect(vk.Submit(full) && vk.Faults == faults,
                         $"a full-mip CopyImage claiming an aliased image logged {vk.Faults - faults} refusals, not none");
            check.Expect(vk.ReadBack(rb, got) && Solid(got, 0, 255, 0, 255),
                         "a full-mip CopyImage into an aliased image did not read back solid green");

            faults = vk.Faults;
            var patch = new CommandList("golden same-frame patch", 1 << 10, log);
            patch.CopyImage(new CopyImageCmd(patchSrc, new ImageRegion(0, 0, 0, 0), b, new ImageRegion(0, 0, 0, 0), 2, 2, 1));
            patch.CopyImageToBuffer(new CopyToBufferCmd(b, new ImageRegion(0, 0, 0, 0), Side, Side, rb, 0));
            check.Expect(vk.Submit(patch) && vk.Faults == faults,
                         $"a same-frame partial CopyImage after full init logged {vk.Faults - faults} refusals, not none");
            check.Expect(vk.ReadBack(rb, got)
                         && got[0] == 0 && got[1] == 0 && got[2] == 255 && got[3] == 255
                         && got[60] == 0 && got[61] == 255 && got[62] == 0 && got[63] == 255,
                         "a same-frame sub-rect patch over an initialized aliased image did not preserve untouched green pixels");

            vk.EndAliasFrame();
            faults = vk.Faults;
            var nextFrame = new CommandList("golden next-frame partial", 1 << 10, log);
            nextFrame.CopyImage(new CopyImageCmd(src, new ImageRegion(0, 0, 0, 0), b, new ImageRegion(0, 0, 0, 0), 2, 2, 1));
            check.Expect(!vk.Submit(nextFrame) && vk.Faults == faults + 1,
                         $"a partial CopyImage after EndAliasFrame logged {vk.Faults - faults} refusals, not 1");
        }
        finally { vk.Destroy(src); vk.Destroy(patchSrc); vk.Destroy(a); vk.Destroy(b); vk.Destroy(rb); }
    }

    /// <summary>Holds that a member a submit of this frame used keeps its bytes when a larger member grows its group
    /// mid-frame, its write unread or already handed over for sampling, and that the group is one allocation again once
    /// the frame ends; turns red when the grow remakes the used member on fresh memory.</summary>
    private static void AliasUsedThroughGrow(VkBackend vk, Checker check, ExtenderLog log, BufferId settle, bool handedOver)
    {
        string lane = handedOver ? "golden grow read" : "golden grow unread";
        string how = handedOver ? "handed over for sampling" : "written and unread";
        ImageId a = Target(vk, 4, lane + " small", lane);
        BufferId rb = vk.CreateBuffer(new BufferDesc(64, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, lane + " back"));
        ImageId big = default;
        try
        {
            check.Expect(!a.IsNull && !rb.IsNull, $"a {lane} target was refused (logged above)");
            if (a.IsNull || rb.IsNull) return;
            vk.EndAliasFrame();
            Settle(vk, log, settle);
            long held = vk.Allocations.Count;
            var cl = new CommandList(lane, 1 << 10, log);
            ClearInto(cl, a, new Vector4(1, 0, 0, 1));
            if (handedOver) cl.ReadImages([a]);
            check.Expect(vk.Submit(cl), $"the {lane} clear was refused (logged above)");
            int faults = vk.Faults;
            big = Target(vk, 64, lane + " large", lane);
            check.Expect(!big.IsNull, $"the member that grows the {lane} group was refused (logged above)");
            var after = new CommandList(lane + " after", 1 << 10, log);
            after.CopyImageToBuffer(new CopyToBufferCmd(a, new ImageRegion(0, 0, 0, 0), 4, 4, rb, 0));
            check.Expect(vk.Submit(after), $"the {lane} read after the grow was refused (logged above)");
            var got = new byte[64];
            check.Expect(vk.ReadBack(rb, got) && Solid(got, 255, 0, 0, 255),
                         $"a member {how} does not read back its red after a larger member grew its group mid-frame");
            check.Expect(vk.Faults == faults, $"a mid-frame grow past a member {how} logged {vk.Faults - faults} refusals, not none");
            vk.EndAliasFrame();
            Settle(vk, log, settle);
            check.Expect(vk.Allocations.Count == held,
                         $"once the frame ended the {lane} group holds {vk.Allocations.Count - held} allocations more than one");
        }
        finally
        {
            vk.Destroy(a); vk.Destroy(big); vk.Destroy(rb);
            vk.EndAliasFrame();
            Settle(vk, log, settle);
        }
    }

    /// <summary>Every RGBA8 texel of <paramref name="t"/> is the one colour given.</summary>
    internal static bool Solid(byte[] t, byte r, byte g, byte b, byte a)
    {
        for (int i = 0; i < t.Length; i += 4)
            if (t[i] != r || t[i + 1] != g || t[i + 2] != b || t[i + 3] != a) return false;
        return true;
    }

    /// <summary>Holds a group's allocation at the size of its largest live member: it grows to a member made after a
    /// smaller one, and gives the memory back when the larger one goes. Oracle: the bytes the device charges for a
    /// lone image of the size the group should end at.</summary>
    private static void AliasFollowsLargest(VkBackend vk, Checker check, ExtenderLog log, BufferId settle,
                                            int small, int large, bool dropLarger)
    {
        int want = dropLarger ? small : large;
        Settle(vk, log, settle);
        (long Count, long Bytes) before = vk.Allocations;
        ImageId lone = Target(vk, want, "golden largest lone", null);
        long alone = vk.Allocations.Bytes - before.Bytes;
        vk.Destroy(lone);
        Settle(vk, log, settle);
        before = vk.Allocations;
        ImageId a = Target(vk, small, "golden largest small", "golden largest"),
                b = Target(vk, large, "golden largest large", "golden largest");
        if (dropLarger) vk.Destroy(b);
        vk.EndAliasFrame();
        Settle(vk, log, settle);
        long held = vk.Allocations.Bytes - before.Bytes;
        check.Expect(!a.IsNull && !b.IsNull, "a target of the largest-member group was refused (logged above)");
        check.Expect(held == alone, $"a group of a {small}x{small} and a {large}x{large}"
                                  + $"{(dropLarger ? " whose larger went" : "")} holds {held} bytes, not the {alone} a lone {want}x{want} takes");
        vk.Destroy(a);
        if (!dropLarger) vk.Destroy(b);
        vk.EndAliasFrame();
        Settle(vk, log, settle);
    }
}
