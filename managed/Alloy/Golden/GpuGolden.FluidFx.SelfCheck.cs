using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The fluid effects (<see cref="AlloyRenderer.VkFluidFxFixture"/>): the underwater lens over a camera half a metre
/// under a pool's surface, and splash particles of every kind ahead of it, each recorded as the live pass records it.
/// Then the fluid water and the waterfalls over quads ahead, as the selection hands their draws over.
/// The lens must change every pixel of the scene colour, and the particles and the water some of them. Each frame's words are logged
/// as a hash, every word of both targets: the parity oracle between the C# recording and Rust's.
/// </summary>
internal static partial class GpuGolden
{
    private static unsafe void FluidFxSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        check.Expect(RustHost.cxrs_alloy_fluid_fx_abi_size(0) == (nuint)sizeof(RustAlloyFluidFxFrame)
                     && RustHost.cxrs_alloy_fluid_fx_abi_size(1) == (nuint)sizeof(RustAlloyFluidFxOut),
                     "fluid fx golden: the Rust record's frame and answer match their C# mirrors");
        // Given a camera under a pool's surface over a grey scene, and five splash particles ahead of it
        // When Alloy records its underwater lens, and then its splash particles
        // Then the lens changes every pixel and the splashes some, and each frame hashes the same on every recording path
        var got = AlloyRenderer.VkFluidFxFixture(vk, log, out string why);
        check.Expect(got != null, $"fluid fx golden: the fixture recorded ({why})");
        if (got is not { } r) return;
        Vector4 g = AlloyRenderer.FluidFxFixtureGround;
        ulong ground = BitConverter.HalfToUInt16Bits((Half)g.X) | (ulong)BitConverter.HalfToUInt16Bits((Half)g.Y) << 16
                       | (ulong)BitConverter.HalfToUInt16Bits((Half)g.Z) << 32 | (ulong)BitConverter.HalfToUInt16Bits((Half)g.W) << 48;
        (ulong lensHash, int lensLit, int lensMasked) = FluidFxTally(r.Lens, ground);
        (ulong splashHash, int splashLit, int splashMasked) = FluidFxTally(r.Splash, ground);
        (ulong waterHash, int waterLit, int waterMasked) = FluidFxTally(r.Water, ground);
        log.Always($"GpuGolden: fluid lens {lensHash:x16}, {lensLit} pixels changed, {lensMasked} masked; "
                 + $"fluid splash {splashHash:x16}, {splashLit} pixels changed, {splashMasked} masked; "
                 + $"fluid water {waterHash:x16}, {waterLit} pixels changed, {waterMasked} masked");
        check.Expect(lensLit == r.Lens.Hdr.Length, $"fluid fx golden: the lens changed {lensLit} of {r.Lens.Hdr.Length} pixels");
        check.Expect(splashLit > 0 && splashLit < r.Splash.Hdr.Length,
            $"fluid fx golden: the splashes changed {splashLit} of {r.Splash.Hdr.Length} pixels");
        check.Expect(waterLit > 0 && waterLit < r.Water.Hdr.Length,
            $"fluid fx golden: the water and the waterfalls changed {waterLit} of {r.Water.Hdr.Length} pixels");
    }

    /// <summary>The frame's hash, the pixels off the ground colour and the mask's marked pixels.</summary>
    private static (ulong Hash, int Lit, int Masked) FluidFxTally(AlloyRenderer.FluidFxFixtureFrame f, ulong ground)
    {
        ulong hash = 14695981039346656037UL;
        int lit = 0, masked = 0;
        foreach (ulong w in f.Hdr)
        {
            hash = (hash ^ w) * 1099511628211UL;
            if (w != ground) lit++;
        }
        foreach (byte b in f.React)
        {
            hash = (hash ^ b) * 1099511628211UL;
            if (b != 0) masked++;
        }
        return (hash, lit, masked);
    }
}
