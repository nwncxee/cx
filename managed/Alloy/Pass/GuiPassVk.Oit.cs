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

    // Same material body for both passes. The preview stores positive view depth directly
    // because its projection does not use the world's reversed depth mapping.
    internal static string? WeightedText(string fs, bool front, ExtenderLog log)
    {
        int at = fs.LastIndexOf("void main()", StringComparison.Ordinal);
        if (at < 0 || !fs.Contains("out vec4 frag;", StringComparison.Ordinal)) return null;
        string body = fs.Remove(at, "void main()".Length).Insert(at, "void CxModelShade()")
            .Replace("out vec4 frag;", "layout(location = 0) out vec4 frag;", StringComparison.Ordinal);
        string tail = Text(front ? "cx_mvfront.glsl" : "cx_mvoit.glsl", log);
        if (front) tail = tail.Replace("CX_MODEL_FRONT_CUT",
            AlloyRenderer.OitFrontDepthCut.ToString("R", System.Globalization.CultureInfo.InvariantCulture), StringComparison.Ordinal);
        return body + "\n" + tail;
    }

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
            if (LoadStage(vk, in ModelResolve, log, out _, out _, out _) != 0)
            {
                s.ResolveFailed = true;
                log.Always("GuiPassVk: weighted resolve unavailable, keeping sorted previews");
                return false;
            }
        }
        if (p.Front == RustHost.GuiNoProg) p.Front = Variant(vk, p, true, log);
        if (p.Accum == RustHost.GuiNoProg) p.Accum = Variant(vk, p, false, log);
        if (p.Front == RustHost.GuiNoProg || p.Accum == RustHost.GuiNoProg)
        {
            p.VariantFailed = true;
            log.Always($"GuiPassVk: {p.Label} weighted variants unavailable, keeping sorted blending");
            return false;
        }
        variants = p;
        return true;
    }

    /// <summary>The front-distance (<paramref name="front"/>) or accumulation variant of a pair whose stages are
    /// <paramref name="vs"/> and <paramref name="fs"/>; null when the fragment stage has no such text.</summary>
    internal static VkProgramText? VariantText(string vs, string fs, bool front, ExtenderLog log)
        => WeightedText(fs, front, log) is { } weighted ? VkGlsl.Translate(vs, weighted, EmptyUnits) : null;

    /// <summary><paramref name="p"/>'s front-distance (<paramref name="front"/>) or accumulation variant loaded under
    /// a program id of its own: the id, or <see cref="RustHost.GuiNoProg"/> when it has no text or did not build.</summary>
    private static uint Variant(VkBackend vk, GuiContent.VkPair p, bool front, ExtenderLog log)
    {
        if (p.ModelVs == null || p.ModelFs == null || VariantText(p.ModelVs, p.ModelFs, front, log) is not { } t) return RustHost.GuiNoProg;
        uint id = GuiContent.TakeId(vk);
        if (ReflectedProgram.LoadGui(vk, id, t, p.Label + (front ? " front" : " accumulation"), !front, true, log) == 0) return id;
        GuiContent.GiveId(id);
        return RustHost.GuiNoProg;
    }
}
