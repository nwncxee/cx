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
            for (uint id = 0; id <= (uint)ProgEffect.IdView; id++)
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
                    if (!vk.WaveOps && (pass == RustHost.PassDeferred && slot is RustHost.DefSlotWave or RustHost.DefSlotWaveFilm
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
        const int Programs = 48, Dispatches = 67, Stages = 39;
        int want = Programs - (vk.MeshShaders ? 0 : 2) + Dispatches - (vk.WaveOps ? 0 : 3) + Stages;
        check.Expect(asked == want, $"warm-up: {asked} programs were loaded, not {want}");
        check.Expect(late.Length == 0, $"warm-up: compiled where it was loaded:{late}");
        log.Info($"GpuGolden: warm-up, {asked} programs, {VulkanToolchain.FreshCompiles - before} compiled at their load");
    }
}
