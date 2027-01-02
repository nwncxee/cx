using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The programs a frame can ask for are compiled before it does, or a stage held up by the compiler is a stall on screen.
/// Oracle: the toolchain's count of fresh compiles around a load of every program.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>Holds that after a warm-up no program of the tables is compiled where it is loaded; turns red when a load asks
    /// for another text than the warm-up made, or for a program it leaves out.</summary>
    private static void WarmUpSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        const int Passes = 256, Slots = 32;
        SlotPrograms.Warm(vk, early: true);
        SlotPrograms.Warm(vk, early: false);
        WarmTwiceSelfCheck(vk, check);
        BrokenOverrideSelfCheck(vk, check);
        int before = VulkanToolchain.FreshCompiles, asked = 0;
        string late = "";
        void Load(string what, Action load)
        {
            int was = VulkanToolchain.FreshCompiles;
            load();
            if (VulkanToolchain.FreshCompiles != was) late += $" {what}";
        }
        // the passes are left as they are
        RustHost.ProgTaker = _ => { asked++; return 0; };
        try
        {
            for (uint id = 0; id <= (uint)ProgEffect.SnowSheetDepth; id++)
            {
                if (id == (uint)ProgEffect.ContentLit) continue;
                if (!vk.MeshShaders && id is (uint)ProgEffect.RainMesh or (uint)ProgEffect.SnowMesh) continue;
                Load($"program {id}", () => SlotPrograms.Get(vk, id));
            }
            int side = vk.Caps.MaxComputeInvocations >= 256 ? 16 : 8;
            for (int pass = 0; pass < Passes; pass++)
                for (uint slot = 0; slot < Slots; slot++)
                {
                    // its text is the hosted chain's
                    if (pass == RustHost.PassStack && slot == PostStack.OracleSlot(FbPostStage.ShdFs)) continue;
                    if (!vk.WaveOps && (pass == RustHost.PassDeferred && slot is RustHost.DefSlotWave or RustHost.DefSlotWaveFilm or RustHost.DefSlotKindWave
                                        || pass == RustHost.PassOit && slot == RustHost.OitSlotFoliageWave)) continue;
                    bool sided = pass is RustHost.PassHdrSpace or RustHost.PassBloom || pass == RustHost.PassOit && slot == RustHost.OitSlotComposite
                              || pass == RustHost.PassSsr && slot == RustHost.SsrSlotDry;
                    var at = new ProgAt(sided ? side : 0, vk.WaveOps, PostChainVk.BloomPacks(vk));
                    int was = asked;
                    Load($"dispatch {pass}.{slot}", () => SlotPrograms.Dispatch(vk, (byte)pass, slot, at));
                    // a slot of no dispatch is made at nothing
                    if (asked == was) Load($"slot {pass}.{slot}", () => SlotPrograms.Load(vk, (byte)pass, slot));
                }
        }
        finally { RustHost.ProgTaker = null; }
        AlloyRenderer.DispatchWaveSelfCheck(vk, check);
        const int Programs = 56, Dispatches = 73, Stages = 42;
        int want = Programs - (vk.MeshShaders ? 0 : 2) + Dispatches - (vk.WaveOps ? 0 : 4) + Stages;
        check.Expect(asked == want, $"warm-up: {asked} programs were loaded, not {want}");
        check.Expect(late.Length == 0, $"warm-up: compiled where it was loaded:{late}");
        log.Info($"GpuGolden: warm-up, {asked} programs, {VulkanToolchain.FreshCompiles - before} compiled at their load");
    }

    /// <summary>A second warm-up finds every module held: nothing is compiled, and nobody is told that something is.</summary>
    private static void WarmTwiceSelfCheck(VkBackend vk, Checker check)
    {
        int held = VulkanToolchain.FreshCompiles, told = 0;
        RustHost.ProgSetNotice(() => told++);
        try { SlotPrograms.Warm(vk, early: false); }
        finally { RustHost.ProgSetNotice(LightmapBake.CompileNotice); }
        check.Expect(VulkanToolchain.FreshCompiles == held && told == 0,
                     $"warm-up: the second time compiled {VulkanToolchain.FreshCompiles - held} stage(s) and raised {told} notice(s)");
    }

    /// <summary>An override the compiler refuses is compiled by the warm-up alone and said by its load alone; mended, the next
    /// warm-up takes it. Oracle: the toolchain's count of fresh compiles, and the lines that carry the compiler's word for the
    /// name written into the override. The halo's, since a world program tries its override without its regions next, which is
    /// another text.</summary>
    private static void BrokenOverrideSelfCheck(VkBackend vk, Checker check)
    {
        const string Stage = "cx_halo_fs", Broken = "cxNoSuchName";
        string shipped = ShaderSource.Get(Stage + ".glsl"), text = shipped + $"\nfloat CxBroken() {{ return {Broken}; }}\n";
        var heard = new List<string>();
        ExtenderLog? was = RustHost.Redirect(new ExtenderLog { Tap = heard.Add });
        int Said() { int n = heard.Count(l => l.Contains(Broken, StringComparison.Ordinal)); heard.Clear(); return n; }
        (int Fresh, ProgGot Got) Load(uint flags = 0)
        {
            int from = VulkanToolchain.FreshCompiles;
            ProgGot got = SlotPrograms.Get(vk, (uint)ProgEffect.Halos, flags);
            RustHost.ProgFree(vk.Handle, got.Handle);
            return (VulkanToolchain.FreshCompiles - from, got);
        }
        try
        {
            HostedFixture.Over<bool>(n => n == Stage ? text : null, () =>
            {
                Load(RustHost.ProgGetEmbedded);   // the stage that stands in is held, so what is counted is the override
                heard.Clear();
                SlotPrograms.Warm(vk, early: false);
                check.Expect(Said() == 0, "warm-up: a stage it could not compile is its load's to say");
                (int fresh, ProgGot got) = Load();
                int said = Said();
                check.Expect(fresh == 0 && said == 1 && got is { Made: true, Embedded: true },
                             $"a broken override was compiled {fresh} more time(s) at its load and said {said} time(s); the shipped stage stands in: {got.Embedded}");
                text = shipped + "\n// mended\n";
                SlotPrograms.Warm(vk, early: false);
                (fresh, got) = Load();
                check.Expect(fresh == 0 && Said() == 0 && got is { Made: true, Embedded: false }, $"a mended override is not taken: {fresh} compiled at its load");
                return true;
            });
        }
        finally { RustHost.Redirect(was); }
    }
}
