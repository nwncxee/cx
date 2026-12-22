using System;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

internal static partial class GuiPassVk
{
    /// <summary>How a model-view content draw was drawn, one bit each in the Rust pass's route answer.</summary>
    private enum ModelRoute { Fallback, Captured, Solid, Fringe, Sorted, Weighted, Coverage }

    /// <summary>Whether sorted-alpha draw <paramref name="d"/> of a model view may take the order-free path: the
    /// programs it needs (the resolve, its pair's front and accumulation variants) built, and its pair returned in
    /// <paramref name="variants"/>. The pipelines and targets are the Rust pass's, which may still keep it sorted.</summary>
    private static bool CanAccumulate(VkBackend vk, in GuiCapture.Draw d, GuiContent.VkPair? content, ExtenderLog log, out GuiContent.VkPair? variants)
    {
        GuiVkState s = _s;
        variants = null;
        if (!OitPass.OrderFree || (uint)d.ArenaFmt >= MeshArena.Formats
            || d.Prim is not (EngineTokens.TRIANGLES or EngineTokens.TRIANGLE_STRIP)) return false;
        GuiContent.VkPair p = s.GuiPair;
        if (d.Content != 0)
        {
            if (d.ConAt < 0 || s.ConRows.IsNull) return false;
            ref var c = ref GuiCapture.Con.Draws[d.ConAt];
            // A pending verdict must never send an alpha-changing pair through the plain path.
            if (!ContentPrograms.AskReady(c.Feat) || Issue.SitsOitOut(ContentPrograms.MayAlterAlpha(c.Feat),
                DrawRecipe.Src(c.Recipe), DrawRecipe.Dst(c.Recipe))) return false;
            if (content?.Twin == null) return false;
            p = content;
        }
        if (s.ResolveFailed || p.VariantFailed) return false;
        if (!s.ResolveTried)
        {
            s.ResolveTried = true;
            if (!LoadStage(vk, RustHost.GuiProgModelResolve, out _))
            {
                s.ResolveFailed = true;
                log.Always("GuiPassVk: weighted resolve unavailable, keeping sorted previews");
                return false;
            }
        }
        if (p.Front == RustHost.GuiNoProg) p.Front = Variant(vk, p, true);
        if (p.Accum == RustHost.GuiNoProg) p.Accum = Variant(vk, p, false);
        if (p.Front == RustHost.GuiNoProg || p.Accum == RustHost.GuiNoProg)
        {
            p.VariantFailed = true;
            log.Always($"GuiPassVk: {p.Label} weighted variants unavailable, keeping sorted blending");
            return false;
        }
        variants = p;
        return true;
    }

    /// <summary><paramref name="p"/>'s front-distance (<paramref name="front"/>) or accumulation variant loaded under
    /// a program id of its own: the id, or <see cref="RustHost.GuiNoProg"/> when it has no text or did not build.</summary>
    private static uint Variant(VkBackend vk, GuiContent.VkPair p, bool front)
    {
        uint id = GuiContent.TakeId(vk);
        if (id == RustHost.GuiNoProg) return id;
        if (SlotPrograms.Load(vk, RustHost.PassGui, id, RustHost.ProgWeightedForm(p.Id, front), null, out _, out _) == 0) return id;
        GuiContent.GiveId(id);
        return RustHost.GuiNoProg;
    }
}
