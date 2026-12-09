using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>Fork-owned: the plugin stages the Vulkan post stack draws after the built-in grading stages and before
/// the anti-aliaser. Kept out of <c>PostStack.Vk.cs</c> so upstream merges meet two calls.</summary>
internal static unsafe partial class PostStack
{
    private sealed partial class StageVk
    {
        /// <summary>A plugin stage's uniform locations, in <see cref="PluginStage.Uniforms"/> order, and its debug label.</summary>
        public int[] Plug = [];
        public byte[]? Label;
    }

    private sealed partial class StackVkState
    {
        /// <summary>One per <see cref="PluginStages.All"/> entry, grown when the registry is.</summary>
        public StageVk[] Plugins = [];
    }

    /// <summary>Builds what plugin stages are missing and returns the mask of those that draw this frame.</summary>
    private static uint PluginsLive(VkBackend vk, StackVkState s, ExtenderLog log)
    {
        PluginStage[] plugs = PluginStages.All;
        if (s.Plugins.Length != plugs.Length) s.Plugins = NewPluginStages(s.Plugins, plugs.Length);
        uint plive = 0;
        if (Post.Stack.V)
            for (int j = 0; j < plugs.Length; j++)
            {
                if (!plugs[j].On.V) continue;
                StageVk v = s.Plugins[j];
                if (!v.Tried) BuildPlugin(vk, plugs[j], v, log);
                if (v.P != null) plive |= 1u << j;
            }
        return plive;
    }

    /// <summary>Draws the live plugin stages, ping-ponging <paramref name="read"/> and <paramref name="write"/>; the last
    /// stage of the stack writes the screen.</summary>
    private static void DrawPlugins(VkBackend vk, CommandList cl, StackVkState s, uint plive, Rect rect, ImageId depth,
                                    ref ImageId read, ref ImageId write, ref int left, ExtenderLog log)
    {
        PluginStage[] plugs = PluginStages.All;
        for (int j = 0; j < plugs.Length; j++)
        {
            if ((plive & 1u << j) == 0) continue;
            StageVk pv = s.Plugins[j];
            bool plast = --left == 0;
            ImageId pinto = plast ? vk.Screen() : write;
            cl.BeginLabel(pv.Label ??= System.Text.Encoding.UTF8.GetBytes("plugin " + plugs[j].Id));
            PostChainVk.Open(pv.P!);
            LooseBlock.Set(pv.Dither, plast ? PostChain.DitherLsb : 0f);
            for (int u = 0; u < pv.Plug.Length; u++) LooseBlock.Set(pv.Plug[u], plugs[j].Uniforms[u].Value.V);
            int pat = PostChainVk.Close(cl, pv.P!);
            PostChainVk.Draw(cl, pv.P!, PostChainVk.FormatOf(pinto), PostChainVk.Blend.None, pinto, plast ? LoadOp.Clear : LoadOp.DontCare,
                             plast ? rect : new Rect(0, 0, s.W, s.H), pat, new PostChainVk.Inputs(read, default, depth), log);
            cl.EndLabel();
            (read, write) = (write, read);
        }
    }

    /// <summary><paramref name="had"/>'s plugin stages kept and new ones added up to <paramref name="n"/>.</summary>
    private static StageVk[] NewPluginStages(StageVk[] had, int n)
    {
        var a = new StageVk[n];
        for (int i = 0; i < n; i++) a[i] = i < had.Length ? had[i] : new StageVk();
        return a;
    }

    /// <summary>Plugin <paramref name="p"/>'s program: the stack's head and main around its body. A refusal is said once
    /// and sits the plugin out for the session.</summary>
    private static void BuildPlugin(VkBackend vk, PluginStage p, StageVk v, ExtenderLog log)
    {
        v.Tried = true;
        v.P = PostChainVk.Program(vk, PostChain.FullscreenVs, PluginStages.Fragment(p), $"plugin {p.Id}", g =>
        {
            v.Dither = g.Loc("uDither");
            v.Plug = new int[p.Uniforms.Length];
            for (int u = 0; u < v.Plug.Length; u++) v.Plug[u] = g.Loc(p.Uniforms[u].Name);
        }, log);
        if (v.P == null) log.Always($"PostStack: the {p.Id} plugin's stage did not build on Vulkan (logged above) -- it sits the session out");
    }
}
