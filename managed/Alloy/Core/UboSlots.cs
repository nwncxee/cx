using System;
using System.Collections.Generic;
using System.Text.RegularExpressions;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>The uniform-block binding contract, written down once, like <see cref="SsboSlots"/>. Every
/// non-opaque uniform Alloy sets lives in one of these blocks, so the GLSL is what Vulkan accepts
/// and a program switch costs no uniform traffic.</summary>
internal static class UboSlots
{
    /// <summary>The whole budget. A binding index must be under the driver's
    /// <c>MAX_UNIFORM_BUFFER_BINDINGS</c> and no stage may declare more blocks than its
    /// <c>MAX_*_UNIFORM_BLOCKS</c>; 12 is the smaller floor, Vulkan's guaranteed
    /// <c>maxPerStageDescriptorUniformBuffers</c>, so one number covers both.</summary>
    internal const uint Budget = 12;

    /// <summary>Persistent: bound once per pass and read by every program in it without a rebind, so each
    /// owns its point outright and nothing else may bind there.</summary>
    internal const uint Pass = 0, ProbeSh = 1, Engine = 2, Impulses = 5, Fluid = 6;

    /// <summary>The first shared point. Everything from here up is bound by its own pass right before its
    /// draw or dispatch, so two passes that never run inside one another may share a point -- provided no one
    /// PROGRAM links stages from both, which is what <see cref="Blocks"/>'s text list holds.</summary>
    internal const uint Shared = 3;

    /// <summary>A pass's own terms, on the first shared point: one block per pass, read by every program that
    /// pass runs and rebound before each of its dispatches.</summary>
    internal const uint Cull = 3, Deferred = 3, Ssao = 3, Gather = 3, MotionCam = 3;

    /// <summary>Vulkan only: the block a translated stage's loose uniforms are gathered into (<c>VkGlsl</c>). No
    /// embedded text declares it; the colour pass binds it with each program, so it shares no point with a pass's
    /// own block.</summary>
    internal const uint Loose = 4;

    /// <summary>The sky engine's CxSky block (cx_se_block.glsl): the blended sky profile and the sky state the engine
    /// resolves each frame. Owned outright like the persistent points, so the dome and every pass it dispatches read
    /// it without a rebind. The GLSL writes it as <c>binding = CX_SKY_BINDING</c>, a macro cx_se_lib.glsl defines
    /// ahead of the block; <see cref="Check"/> resolves the macro and holds it to this point.</summary>
    internal const uint Sky = 7;

    /// <summary>Every block name the GLSL declares, the point C# binds it on, and -- on a shared point -- every
    /// text allowed to declare it. The list is the one net for the hazard a text-at-a-time scan cannot see:
    /// two blocks on one point inside one program both source that point's buffer, and nothing in the GLSL
    /// says which texts a program pairs.</summary>
    private static readonly Dictionary<string, (uint At, string[] Texts)> Blocks = new()
    {
        ["CxPass"] = (Pass, []),
        ["CxProbeSh"] = (ProbeSh, []),
        ["CxEngine"] = (Engine, []),
        ["CxImpulses"] = (Impulses, []),
        ["CxFluid"] = (Fluid, []),
        ["CxSky"] = (Sky, []),
        ["CxCull"] = (Cull, ["cx_cullblk.glsl", "cx_cull_c.glsl", "cx_cullsort_c.glsl"]),
        ["CxDeferred"] = (Deferred, ["cx_defblk.glsl", "cx_deferred_cs.glsl", "cx_defsun_cs.glsl", "cx_oitfol_cs.glsl", "cx_moverdebt.glsl", "cx_moverapply.glsl", "cx_airdust_cs.glsl",
                                   "cx_airdustup.glsl"]),
        ["CxSsao"] = (Ssao, ["cx_ssaolib.glsl", "cx_ssao_f.glsl", "cx_ssao_fs.glsl", "cx_ssaoblur_f.glsl",
                             "cx_ssaoblur_fs.glsl", "cx_aoaccum_f.glsl"]),
        ["CxGather"] = (Gather, ["cx_gatherblk.glsl", "CasterGather.GatherCs", "CasterGather.LayerCs"]),
        ["CxMotionCam"] = (MotionCam, ["cx_motioncam_f.glsl"]),
    };

    /// <summary>A uniform block's declaration: std140, scalar block layout, or the macro a block whose layout
    /// follows the device takes its qualifier from. The point is a literal or a macro (<see cref="Point"/>).</summary>
    private static readonly Regex Decl =
        new(@"layout\((?:std140|scalar|" + VkGlsl.LayoutMacro + @"),\s*binding\s*=\s*(\w+)\)\s*uniform\s+(\w+)");

    /// <summary>The point a declaration names: its literal, or the value the last <c>#define NAME &lt;digits&gt;</c> ahead
    /// of it in the same text gives its macro; null when nothing ahead defines the macro.</summary>
    private static uint? Point(string src, Match m)
    {
        string at = m.Groups[1].Value;
        if (uint.TryParse(at, out uint n)) return n;
        uint? found = null;
        foreach (Match d in Regex.Matches(src[..m.Index], @"^[ \t]*#[ \t]*define[ \t]+" + Regex.Escape(at) + @"[ \t]+(\d+)[ \t]*$",
                                          RegexOptions.Multiline))
            found = uint.Parse(d.Groups[1].Value);
        return found;
    }

    /// <summary>A library that leaves its block's point to the text including it, and says so: it refuses to compile
    /// until the macro is defined (<c>#ifndef NAME</c> then <c>#error</c>), so on its own it binds nothing.</summary>
    private static bool LeftToIncluder(string src, string macro) =>
        Regex.IsMatch(src, @"#[ \t]*ifndef[ \t]+" + Regex.Escape(macro) + @"\b[^\n]*\n[ \t]*#[ \t]*error\b");

    /// <summary>Oracle: the GLSL text itself -- every embedded stage and library with its includes spliced,
    /// plus the stages composed in C#. Each declaration is under the budget, at its table point, and alone on
    /// that point within its own text; a shared point's block comes only from the texts listed for it; a
    /// persistent point holds only its own block; and members land where the staging struct puts them.</summary>
    internal static bool Check(ExtenderLog log)
    {
        var check = new Checker(log);
        int decls = 0;
        var declared = new HashSet<(string Block, string Text)>();
        var deferred = new HashSet<string>();
        var bound = new HashSet<string>();
        foreach ((string name, string src) in ShaderSource.EveryStage())
        {
            var claimed = new Dictionary<uint, string>();
            foreach (Match m in Decl.Matches(src))
            {
                decls++;
                string block = m.Groups[2].Value;
                if (Point(src, m) is not uint at)
                {
                    check.Expect(LeftToIncluder(src, m.Groups[1].Value),
                      $"{name}: {block}'s binding {m.Groups[1].Value} is defined nowhere ahead of it");
                    deferred.Add(block);
                    continue;
                }
                declared.Add((block, name));
                bound.Add(block);
                check.Expect(at < Budget, $"{name}: {block} on point {at}, past the budget of {Budget}");
                if (Blocks.TryGetValue(block, out (uint At, string[] Texts) row))
                {
                    check.Expect(at == row.At, $"{name}: {block} on point {at}, UboSlots binds {row.At}");
                    check.Expect(at != Shared || Array.IndexOf(row.Texts, name) >= 0,
                      $"{name}: {block} is on shared point {at} and UboSlots does not list this text for it -- "
                    + "a program pairing it with another block's stage would read that pass's bytes");
                }
                else check.Expect(false, $"{name}: {block} has no row in UboSlots");
                check.Expect(!claimed.TryGetValue(at, out string? other) || other == block,
                  $"{name}: {block} and {other} both claim point {at}");
                claimed[at] = block;
            }
            check.Expect(claimed.Count <= Budget, $"{name} declares {claimed.Count} blocks, past the per-stage budget of {Budget}");
        }
        check.Expect(decls >= Blocks.Count, $"only {decls} declarations found for {Blocks.Count} blocks -- the pattern stopped matching");
        foreach ((string block, (uint _, string[] texts)) in Blocks)
            foreach (string text in texts)
                check.Expect(declared.Contains((block, text)), $"UboSlots lists {text} for {block}, which no longer declares it");
        // a block whose library leaves the point to its includer is checked only where some text defines it
        foreach (string block in deferred)
            check.Expect(bound.Contains(block), $"{block}'s binding macro is defined by no text that includes it");
        EngineBlockPacked.Pin(check);
        CullBlock.Pin(check);
        DeferredBlock.Pin(check);
        SsaoBlock.Pin(check);
        GatherBlock.Pin(check);
        MotionCamBlock.Pin(check);
        ImpulseBlock.Pin(check);
        FluidBlock.Pin(check);
        // ...and the override guard's own predicate, against hand-written texts: an override of a stage that
        // reads the block is refused for a member left loose, the SAME text is left alone as an override of a
        // stage whose member was always loose, a stale block body is refused, and the shipped stages pass.
        string def = ShaderSource.Get("cx_deferred_cs.glsl");
        string loose = "#version 460 core\nuniform mat4 uInvVp;\nvoid main() { }";
        check.Expect(!RendererContract.BlocksSafe(def, loose), "a cx_deferred_cs override declaring uInvVp loose is refused");
        check.Expect(RendererContract.BlocksSafe(ShaderSource.Get("cx_defshadow_cs.glsl"), loose),
          "...and the same text passes for cx_defshadow_cs, whose own uInvVp was never a block member");
        check.Expect(!RendererContract.BlocksSafe(def, def.Replace("int uTiles;", "int uTileN;", StringComparison.Ordinal)),
          "...and so is a block whose body is not the library's");
        foreach (string stage in new[] { "cx_ssao_f.glsl", "cx_ssaoblur_f.glsl",
                                         "cx_cull_c.glsl", "cx_cullsort_c.glsl", "cx_deferred_cs.glsl" })
            check.Expect(RendererContract.BlocksSafe(ShaderSource.Get(stage), ShaderSource.Get(stage)),
              $"the shipped {stage} passes the guard");
        check.Expect(RendererContract.BlocksSafe(def, "#version 460 core\nvoid main() { }"), "a stage that reads no block is untouched");
        var owner = new Dictionary<uint, string>();
        foreach ((string block, (uint at, string[] _)) in Blocks)
            if (at != Shared && !owner.TryAdd(at, block))
                check.Expect(false, $"persistent point {at} is shared by {owner[at]} and {block}");
        log.Info(check.Ok ? $"UboSlots.SelfCheck: passed ({decls} declarations under {Budget} points)" : "UboSlots.SelfCheck: FAILED");
        return check.Ok;
    }
}
