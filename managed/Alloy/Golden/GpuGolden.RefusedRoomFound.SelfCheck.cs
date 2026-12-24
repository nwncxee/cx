using System;
using System.Collections.Generic;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>Found tests on what a refusal for want of video memory leaves behind, each on a device capped small and
/// filled by hand. Oracle: what was refused is asked for again once there is room, and not before its time.</summary>
internal static partial class GpuGolden
{
    /// <summary>The refused-room goldens' cap, MiB.</summary>
    private const int RoomCapMiB = 256;

    /// <summary>The found refused-room tests, under a name of their own; a failure fails <paramref name="suite"/> too.</summary>
    private static void RefusedRoomFoundSelfCheck(Checker suite, ExtenderLog log)
    {
        var check = new Checker(log, "GpuGolden.RefusedRoomFound");
        OnFullHeap(check, "palette", (dev, room) => PaletteSentAgain(dev, check, log, room));
        OnFullHeap(check, "scene targets", (dev, room) => SceneTargetsWait(dev, check, log, room));
        if (!check.Ok) suite.Ok = false;
        log.Info(check.Ok ? "GpuGolden.RefusedRoomFound: passed" : "GpuGolden.RefusedRoomFound: FAILED");
    }

    /// <summary><paramref name="body"/> on a capped device whose every device-local heap is full to the last MiB, with the
    /// call that empties them again.</summary>
    private static void OnFullHeap(Checker check, string why, Action<VkBackend, Action> body)
    {
        VkBackend? dev = Capped(check, [], RoomCapMiB, why);
        if (dev == null) return;
        try
        {
            var held = new List<BufferId> { Filler(dev, 0, "golden room filler"), OtherHeapsFiller(dev, "golden room other heaps") };
            held.AddRange(HoleFillers(dev, "golden room hole"));
            body(dev, () => { foreach (BufferId b in held) dev.Destroy(b); });
        }
        finally { dev.Dispose(); }
    }

    // Given a full device and a master palette it has not been sent
    // When the palette is sent, sent again at once, changed, and sent after the heap emptied and a period passed
    // Then the refused send is not taken for a sent one, the second asks nothing, the changed one is asked for at once, the
    // one after the period goes out, and the next one lands every colour
    private static void PaletteSentAgain(VkBackend dev, Checker check, ExtenderLog log, Action room)
    {
        const long Send = 3;
        var rgba = new byte[PltPalettes.Height * PltPalettes.RowBytes];
        for (int i = 0; i < rgba.Length; i++) rgba[i] = (byte)(i * 5 + i / 253);
        var copy = new PltPalettes.VkCopy();
        PltPalettes.SendVk(dev, ref copy, "golden palette", rgba, Send);
        check.Expect(copy.Image.IsNull && copy.Sends != Send, "palette: precondition: the full heap seated it, or the refused palette is marked as sent");
        int faults = dev.Faults;
        PltPalettes.SendVk(dev, ref copy, "golden palette", rgba, Send);
        check.Expect(dev.Faults == faults, "palette: a refused palette was asked for again in the same frame");
        PltPalettes.VkCopy newer = copy;
        PltPalettes.SendVk(dev, ref newer, "golden palette", rgba, Send + 1);
        check.Expect(dev.Faults > faults, "palette: a newer palette waits out the delay of the refused one before it, so the old colours stay on screen");
        faults = dev.Faults;
        PltPalettes.SendVk(dev, ref newer, "golden palette", rgba, Send + 1);
        check.Expect(dev.Faults == faults, "palette: the newer palette, refused too, was asked for again in the same frame");
        room();
        for (int f = 0; f < Period; f++) ResidencyFrame(dev, log);
        PltPalettes.SendVk(dev, ref copy, "golden palette", rgba, Send);
        check.Expect(!copy.Image.IsNull && copy.Sends == Send, "palette: with room again the palette was not sent");
        // the next send goes into the image the copy has: one of the golden's own here, for the palette's cannot be read back
        copy = new PltPalettes.VkCopy
        {
            Image = dev.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, PltPalettes.Width, PltPalettes.Height, 1, 1, 1, 1,
                                                  ImageUse.Sampled | ImageUse.CopyDst | ImageUse.CopySrc, "golden palette kept")),
            Sends = Send,
        };
        ImageId kept = copy.Image;
        PltPalettes.SendVk(dev, ref copy, "golden palette", rgba, Send + 1);
        check.Expect(!kept.IsNull && copy.Image == kept && copy.Sends == Send + 1, "palette: the next send did not go into the image it has");
        if (kept.IsNull) return;
        BufferId rb = dev.CreateBuffer(new BufferDesc(rgba.Length, BufferUse.CopyDst, MemoryKind.Readback, "golden palette read"));
        var cl = new CommandList("golden palette readback", 1 << 10, log);
        cl.CopyImageToBuffer(new CopyToBufferCmd(copy.Image, new ImageRegion(0, 0, 0, 0), PltPalettes.Width, PltPalettes.Height, rb, 0));
        var got = new byte[rgba.Length];
        check.Expect(!rb.IsNull && dev.Submit(cl) && dev.WaitSubmitted() && dev.ReadMapped(rb, 0, got) && got.AsSpan().SequenceEqual(rgba),
                     "palette: the palette on the device holds other colours than were sent");
        dev.Destroy(rb);
    }

    /// <summary>Side of the scene targets the golden asks for: 8 MiB of scene colour by hand, past any hole left.</summary>
    private const int SceneSide = 1024;

    // Given a full device and a frame at a new resolution
    // When the scene targets are asked for every frame, for longer than they are tried, then again at another size, and the heap empties
    // Then a device with system RAM to spill to has them all at once, the depth copy too; one without waits, asking
    // at the retry's rate, ends in a failure when no room ever comes, and has them all once some does
    private static void SceneTargetsWait(VkBackend dev, Checker check, ExtenderLog log, Action room)
    {
        var lines = new List<string>();
        var ear = new ExtenderLog { Tap = lines.Add };
        var scene = new AlloyRenderer.VkTargetsFixture(dev);
        bool ok = scene.Ask(SceneSide, SceneSide, ear);
        if (!dev.HostSharesDevice)
        {
            check.Expect(ok && scene.Whole && dev.InSystemRam(scene.DepthCopy),
                         $"scene targets: on a full card they did not all land in system RAM (whole {scene.Whole}), so a resolution change ends Alloy");
            room();
            return;
        }
        check.Expect(ok && scene.Tries == 1, $"scene targets: one refusal for room did not wait (goes on {ok}, tries {scene.Tries}), so a resolution change ends Alloy");
        int frames = 0, asks = 1, faults = dev.Faults;
        while (ok && frames < 1000)
        {
            ResidencyFrame(dev, log);
            frames++;
            ok = scene.Ask(SceneSide, SceneSide, ear);
            if (dev.Faults == faults) continue;
            faults = dev.Faults;
            asks++;
        }
        check.Expect(!ok && asks == 20 && frames == 19 * 30, $"scene targets: room that never comes was asked for {asks} times over {frames} frames, not 20 over 570");
        check.Expect(Count(lines, "[vram] scene waits") == 1, "scene targets: the wait was not said once");
        check.Expect(scene.Ask(SceneSide / 2, SceneSide, ear) && scene.Tries == 1, "scene targets: precondition: another size did not wait");
        room();
        for (int f = 0; f < 30; f++) ResidencyFrame(dev, log);
        check.Expect(scene.Ask(SceneSide / 2, SceneSide, ear) && scene.Whole && scene.Tries == 0 && Count(lines, "[vram] scene goes on") == 1,
                     "scene targets: with room again they were not made, so the world stays undrawn");
    }
}
