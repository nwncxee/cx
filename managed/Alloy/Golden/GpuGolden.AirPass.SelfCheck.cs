using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The air pass (<see cref="AlloyRenderer.VkAirFixture"/>): a field of dust and mist over a level floor, a wind ribbon
/// across the view and a row of air particles ahead, recorded as the live pass records it. The air must change the
/// scene colour and the particles must mark the reactive mask. The frame's words are logged as a hash, every word of
/// both targets: the parity oracle between the C# recording and Rust's.
/// </summary>
internal static partial class GpuGolden
{
    private static void AirPassSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Given dust and mist over a level floor, a ribbon across the view and particles ahead
        // When Alloy records its air pass
        // Then the scene colour changes, and the frame's words hash the same on every recording path
        AlloyRenderer.AirFixtureFrame? f = AlloyRenderer.VkAirFixture(vk, log, out string why);
        check.Expect(f != null, $"air golden: the fixture recorded ({why})");
        if (f == null) return;
        ulong hash = 14695981039346656037UL;
        foreach (ulong w in f.Hdr) hash = (hash ^ w) * 1099511628211UL;
        foreach (byte r in f.React) hash = (hash ^ r) * 1099511628211UL;
        Vector4 g = AlloyRenderer.AirFixtureGround;
        ulong ground = BitConverter.HalfToUInt16Bits((Half)g.X) | (ulong)BitConverter.HalfToUInt16Bits((Half)g.Y) << 16
                       | (ulong)BitConverter.HalfToUInt16Bits((Half)g.Z) << 32 | (ulong)BitConverter.HalfToUInt16Bits((Half)g.W) << 48;
        int lit = 0, masked = 0;
        foreach (ulong w in f.Hdr)
            if (w != ground) lit++;
        foreach (byte r in f.React)
            if (r != 0) masked++;
        log.Always($"GpuGolden: air frame {hash:x16}, {lit} pixels changed, {masked} masked");
        check.Expect(lit > 0, "air golden: the air pass changed no pixel of the scene colour");
        check.Expect(masked > 0, "air golden: the particles marked no pixel of the reactive mask");
    }
}
