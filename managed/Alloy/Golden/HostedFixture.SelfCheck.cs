using System;
using System.Linq;
using System.Text;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>A server's hosted stages from texts a check gives, by the renderer's own path: the resource chain answers with
/// them, and a pair is read and a sky built from it as they are in the client. The game's thread.</summary>
internal static class HostedFixture
{
    /// <summary><paramref name="made"/> while the chain holds <paramref name="stages"/> and nothing else, each a server's own copy
    /// when <paramref name="server"/>.</summary>
    internal static T Over<T>(Func<string, string?> stages, Func<T> made, bool server = false)
    {
        var saved = ShaderResource.FreshLooseOverride;
        Func<string, bool>? won = VanillaShader.Winner.Content;
        try
        {
            StageResources.Forget();
            ShaderResource.FreshLooseOverride = (r, type) => type == ShaderResource.ResTypeShd && stages(r) is { } text ? Encoding.UTF8.GetBytes(text) : null;
            if (server) VanillaShader.Winner.Content = r => stages(r) != null;
            return made();
        }
        finally
        {
            ShaderResource.FreshLooseOverride = saved;
            VanillaShader.Winner.Content = won;
            StageResources.Forget();
        }
    }

    /// <summary>Pair (<paramref name="vs"/>, <paramref name="fs"/>)'s five programs by <see cref="ContentVariant"/>, or the reason it
    /// has none in each. <paramref name="host"/> false leaves its regions at their stubs.</summary>
    internal static VkProgramText[] Pair(string vs, string fs, Func<string, string?> stages, bool host = true, bool server = false)
        => Over(stages, () =>
        {
            ContentVariant[] all = Enum.GetValues<ContentVariant>();
            if (RustHost.ContentRead(0, new PairNames(vs, fs), out string? refused, host) is not { } pair)
                return all.Select(_ => new VkProgramText { Error = refused ?? "it adds nothing to the stock pair" }).ToArray();
            try { return all.Select(v => VkGlsl.ToProgramText(RustHost.ContentText(pair.Handle, v, "", VkGlsl.ScalarBlocks))).ToArray(); }
            finally { RustHost.ContentDrop(pair.Handle); }
        }, server);

    /// <summary>Sky pair (<paramref name="vs"/>, <paramref name="fs"/>), an empty half the stock one, its fragment half the native
    /// stage of that name when <paramref name="native"/>.</summary>
    internal static VkProgramText Sky(string vs, string fs, bool native, Func<string, string?> stages, ExtenderLog log)
        => Over(stages, () =>
        {
            int stage = native ? StageResources.Declare(StageResources.Prefix + fs, log) : -1;
            RustP16GlslProgram? t = RustHost.SkyText(SkyStage.Names(vs, fs, false, native), StageResources.VkImageList(stage, -1), VkGlsl.ScalarBlocks);
            return t == null ? new VkProgramText { Error = "no sky text" } : VkGlsl.ToProgramText(t);
        });
}
