using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// GPU golden for the environment probe's filter as a capture records it (<c>cx_alloy::probe</c>): the probe made, the
/// capture's six faces cleared to one radiance in place of the face draws, then Rust's box chain, GGX levels and SH9
/// projection, read back. A capture of uniform radiance c is c through every level of the box chain, so the published
/// cube is c at level 0 (a copy of the capture) and at every rougher level (a normalised mean of c); its irradiance is
/// pi x c from every direction, so the SH9 block's band-0 term is pi x c (4 pi steradians x A0 x K0^2 = pi) and every
/// other term is 0 (the cube's symmetries cancel the odd bands, x^2 - y^2 and 3z^2 - 1 exactly); the block's last vec4 is
/// the capture's origin and 1.
/// Oracle: <c>cx_probe_box_c</c>, <c>cx_probe_ggx</c> and <c>cx_probe_sh</c>'s sums, worked by hand.
/// </summary>
internal static partial class GpuGolden
{
    private static void ProbeFilterSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        vk.EndAliasFrame();
        if (!AlloyRenderer.VkProbeFixture(vk, log, out RustAlloyProbeView v))
        {
            check.Expect(false, "GpuGolden: probe filter, the probe's stages or targets were refused (logged above)");
            return;
        }
        int size = v.Size, mid = Math.Min(3, v.Mips - 1), midSide = Math.Max(size >> mid, 1);
        long top = (long)size * size * 8, midBytes = (long)midSide * midSide * 8, lastBytes = 8, shBytes = 160;
        BufferId rb = vk.CreateBuffer(new BufferDesc(top + midBytes + lastBytes + shBytes, BufferUse.CopyDst, MemoryKind.Readback,
                                                     "golden probe filter read"));
        if (rb.IsNull)
        {
            check.Expect(false, "GpuGolden: probe filter, the readback was refused (logged above)");
            return;
        }
        try
        {
            var c = new Vector4(0.5f, 0.25f, 1f, 1f);
            var origin = new Vector3(12.5f, -3.25f, 4f);
            var cl = new CommandList("golden probe filter", 1 << 14, log);
            bool recorded = AlloyRenderer.VkProbeFixtureRun(vk, cl, c, origin);
            check.Expect(recorded, "GpuGolden: probe filter records");
            if (!recorded) return;
            var tex = new ImageId(v.Tex);
            cl.CopyImageToBuffer(new CopyToBufferCmd(tex, new ImageRegion(0, 0, 0, 2), size, size, rb, 0));
            cl.CopyImageToBuffer(new CopyToBufferCmd(tex, new ImageRegion(mid, 0, 0, 1), midSide, midSide, rb, top));
            cl.CopyImageToBuffer(new CopyToBufferCmd(tex, new ImageRegion(v.Mips - 1, 0, 0, 4), 1, 1, rb, top + midBytes));
            cl.CopyBuffer(new CopyBufferCmd(new BufferId(v.Sh), 0, rb, top + midBytes + lastBytes, shBytes));
            var bytes = new byte[top + midBytes + lastBytes + shBytes];
            if (!vk.Submit(cl) || !vk.ReadBack(rb, bytes))
            {
                check.Expect(false, "GpuGolden: probe filter, the submit or its readback was refused (logged above)");
                return;
            }
            var want = new Vector3(c.X, c.Y, c.Z);
            ProbeTexel(check, bytes, 0, want, "level 0, face +y, first texel");
            ProbeTexel(check, bytes, (int)top - 8, want, "level 0, face +y, last texel");
            ProbeTexel(check, bytes, (int)(top + midBytes / 2), want, $"level {mid}, face -x, middle");
            ProbeTexel(check, bytes, (int)(top + midBytes), want, $"level {v.Mips - 1}, face +z, its one texel");
            ReadOnlySpan<Vector4> sh = MemoryMarshal.Cast<byte, Vector4>(bytes.AsSpan((int)(top + midBytes + lastBytes), (int)shBytes));
            Vector3 band0 = new(sh[0].X, sh[0].Y, sh[0].Z), irr = MathF.PI * want;
            check.Expect(Vector3.Distance(band0, irr) < 0.01f * irr.Length(), $"GpuGolden: probe filter SH band 0 is {band0}, want {irr}");
            for (int k = 1; k < 9; k++)
            {
                var t = new Vector3(sh[k].X, sh[k].Y, sh[k].Z);
                check.Expect(t.Length() < 0.01f * irr.Length(), $"GpuGolden: probe filter SH term {k} is {t}, want 0");
            }
            check.Expect(sh[9] == new Vector4(origin, 1f), $"GpuGolden: probe filter SH origin is {sh[9]}, want {new Vector4(origin, 1f)}");
            log.Info($"GpuGolden: probe filter, {size}px x {v.Mips} levels and the SH9 block");
        }
        finally
        {
            vk.WaitSubmitted();
            vk.Destroy(rb);
        }
    }

    /// <summary>The half-float texel at <paramref name="at"/> in <paramref name="bytes"/> is <paramref name="want"/>.</summary>
    private static void ProbeTexel(Checker check, byte[] bytes, int at, Vector3 want, string label)
    {
        var got = new Vector3((float)BitConverter.ToHalf(bytes, at), (float)BitConverter.ToHalf(bytes, at + 2),
                              (float)BitConverter.ToHalf(bytes, at + 4));
        check.Expect(Vector3.Distance(got, want) < 3e-3f, $"GpuGolden: probe filter {label} is {got}, want {want}");
    }
}
