using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using CX.Services.Plugins.Host;

namespace CX.Alloy;

/// <summary>
/// The plugin compute steps (cx.pass v2, <see cref="PassHost"/>) on Vulkan: at <c>frame.compute</c>, after the light
/// clusters and ahead of the prepass, each step's record callback stages its uniforms and array and issues dispatches
/// through <see cref="PluginComputeDispatch"/> over the storage images it declared. The image a step publishes is handed
/// over for sampling after its dispatches, and any colour-path stage that declares its sampler
/// (<c>cx_plug_images.glsl</c>) reads it there.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>One compute step's resources on one device.</summary>
    private sealed class VkPluginComputeEntry
    {
        public bool Tried, Ok;
        public VkDefStage? Stage;
        public readonly ImageId[] Images = new ImageId[PassHost.MaxComputeImages];
        public readonly long[] SeedGen = [-1L, -1L, -1L, -1L];
        public int[] Uniforms = [];
        public int ArrayLoc = -1;
    }

    /// <summary>Every compute step's resources on the current device, the list a callback dispatches into, and the
    /// published image as last handed over for sampling.</summary>
    private sealed class VkPluginComputeState
    {
        public VkBackend? Dev;
        public SamplerId Linear;
        public readonly VkPluginComputeEntry?[] Entries = new VkPluginComputeEntry?[PassHost.MaxPasses];
        public CommandList? Cl;
        public int Dispatched;
        public ImageId Shown;
    }

    private static readonly VkPluginComputeState _vkpc = new();

    /// <summary>cx.pass <c>frame.compute</c>: each compute step's callback into <paramref name="cl"/>, outside any render
    /// pass. Nothing in a capture, which would step a simulation twice in one frame.</summary>
    private static void VkPluginComputes(VkBackend vk, CommandList cl, int* viewport, float near, float far, ExtenderLog log)
    {
        if (!PassHost.Any(PassHost.FrameCompute) || _capturing) return;
        VkPluginComputeState g = _vkpc;
        if (g.Dev != vk)
        {
            g.Dev = vk;
            g.Linear = default;
            g.Shown = default;
            Array.Clear(g.Entries);
        }
        if (g.Linear.IsNull) g.Linear = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp));
        g.Cl = cl;
        for (int i = 0; i < PassHost.Count && i < PassHost.MaxPasses; i++)
        {
            PassHost.PassEntry e = PassHost.At(i);
            if (e.Point != PassHost.FrameCompute || e.Compute is not { } c) continue;
            VkPluginComputeEntry pe = g.Entries[i] ??= new VkPluginComputeEntry();
            if (!VkPluginComputeEnsure(vk, cl, pe, e, c, log)) continue;
            VkPluginComputeSeeds(vk, pe, c);
            cl.BeginLabel(e.Label);
            g.Dispatched = 0;
            var rec = new CxPassRec { Pass = i, Width = viewport[2], Height = viewport[3], NearZ = near, FarZ = far };
            PassHost.Recording = i;
            try { e.Record(e.User, &rec); }
            finally { PassHost.Recording = -1; }
            cl.EndLabel();
            if (i != PassHost.PublishedPass) continue;
            ImageId shown = pe.Images[Math.Clamp(c.Shown, 0, c.Images.Length - 1)];
            if (g.Dispatched == 0 && shown == g.Shown) continue;
            ReadOnlySpan<ImageId> done = [shown];
            cl.ReadImages(done);
            g.Shown = shown;
        }
        g.Cl = null;
    }

    /// <summary>The step's program and images, made once per device before its first record; a refusal is said once and
    /// the step sits the session out. A new image starts cleared unless its plugin handed texels for it.</summary>
    private static bool VkPluginComputeEnsure(VkBackend vk, CommandList cl, VkPluginComputeEntry pe, PassHost.PassEntry e,
                                              PassHost.ComputeEntry c, ExtenderLog log)
    {
        if (pe.Tried) return pe.Ok;
        pe.Tried = true;
        string label = $"plugin {e.Plugin} {e.Name}";
        VkProgramText t = VkPrograms.PluginComputeText(c.Cs, label, out string src);
        VkDefStage? st = VkDefCompile(vk, t, src, label, log);
        if (st == null || _vkpc.Linear.IsNull)
        {
            log.Always($"AlloyRenderer: the Vulkan {label} compute step was REFUSED (logged above) -- it sits this session out");
            return false;
        }
        pe.Stage = st;
        pe.Uniforms = new int[e.Uniforms.Length];
        LooseBlock.Resolve(st.Names, () =>
        {
            for (int k = 0; k < e.Uniforms.Length; k++) pe.Uniforms[k] = LooseBlock.Loc(e.Uniforms[k]);
            pe.ArrayLoc = c.Array != null ? LooseBlock.Loc(c.Array) : -1;
        });
        for (int k = 0; k < c.Images.Length; k++)
        {
            CxPassImage d = c.Images[k];
            Format fmt = d.Format switch { PassHost.FormatR32F => Format.R32F, PassHost.FormatRg32F => Format.Rg32F, _ => Format.Rgba32F };
            pe.Images[k] = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, fmt, d.Width, d.Height, 1, 1, 1, 1,
                                                        ImageUse.Storage | ImageUse.Sampled | ImageUse.CopyDst, $"vk {label} image {k}"));
            if (pe.Images[k].IsNull)
            {
                log.Always($"AlloyRenderer: the Vulkan {label} compute step's image {k} ({d.Width}x{d.Height}) was REFUSED -- it sits this session out");
                return false;
            }
            // the seed's upload lands at the head of the submit, so a clear recorded here would wipe it
            if (c.Seeds[k] == null) cl.ClearImage(pe.Images[k]);
        }
        pe.Ok = true;
        log.Always($"AlloyRenderer: Vulkan {label} compute step built ({c.Images.Length} images)");
        return true;
    }

    /// <summary>Each image's texels when its plugin handed a new generation. Cold: a seed changes when the plugin says.</summary>
    private static void VkPluginComputeSeeds(VkBackend vk, VkPluginComputeEntry pe, PassHost.ComputeEntry c)
    {
        for (int k = 0; k < c.Images.Length; k++)
        {
            if (c.SeedGen[k] == pe.SeedGen[k] || c.Seeds[k] is not { } seed) continue;
            vk.Upload(pe.Images[k], 0, 0, MemoryMarshal.AsBytes(seed.AsSpan()));
            pe.SeedGen[k] = c.SeedGen[k];
        }
    }

    /// <summary>cx.pass <c>dispatch</c>: the staged uniforms and array into the arena, the step's images at their slots,
    /// then <paramref name="x"/> by <paramref name="y"/> by <paramref name="z"/> groups. Only inside the step's own record
    /// callback; a dispatch after one that wrote an image waits on it. Hot: no allocation, no lock.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    internal static int PluginComputeDispatch(CxPassRec* rec, int x, int y, int z)
    {
        VkPluginComputeState g = _vkpc;
        if (PassHost.Recorded(rec) is not { } c || g.Cl is not { } cl || g.Entries[rec->Pass] is not { Ok: true, Stage: { } st } pe) return -1;
        if (x is < 1 or > PassHost.MaxGroups || y is < 1 or > PassHost.MaxGroups || z is < 1 or > PassHost.MaxGroups) return -1;
        PassHost.PassEntry e = PassHost.At(rec->Pass);
        int at = -1;
        if (st.Block.Length > 0)
        {
            Array.Clear(st.Block);
            LooseBlock.Capture(st.Members, st.Block);
            try
            {
                for (int k = 0; k < pe.Uniforms.Length; k++)
                    if (pe.Uniforms[k] >= 0) LooseBlock.Set(pe.Uniforms[k], e.Staged[k]);
                if (pe.ArrayLoc >= 0 && c.ArrayCount > 0)
                    LooseBlock.SetEach(pe.ArrayLoc, 4, MemoryMarshal.Cast<Vector4, float>(c.StagedArray.AsSpan(0, c.ArrayCount)));
            }
            finally { LooseBlock.EndCapture(); }
            at = VkArena(st.Block);
            if (at < 0) return -3;
            cl.UpdateBuffer(_vkc.Arena, at, st.Block);
        }
        VkColourState s = _vkc;
        Span<BufferBinding> ubo = stackalloc BufferBinding[4];
        Span<ImageBinding> sampled = stackalloc ImageBinding[8];
        Span<ImageBinding> images = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        int nu = 0, nt = 0, ni = 0;
        foreach (VkOpaque o in st.Opaques)
        {
            if (o.Set != 0) continue;
            switch (o.Kind)
            {
                case VkBindKind.UniformBlock when nu < ubo.Length:
                    ubo[nu++] = o.Binding == UboSlots.Loose && at >= 0 ? new BufferBinding(o.Binding, s.Arena, at, st.Block.Length)
                                                                      : new BufferBinding(o.Binding, s.ZeroUbo);
                    break;
                case VkBindKind.StorageImage when ni < images.Length:
                    // a slot past the step's images reads its first: the stage declared more than it was given
                    int img = o.Binding < (uint)c.Images.Length ? c.Bind[o.Binding] : 0;
                    images[ni++] = new ImageBinding(o.Binding, pe.Images[img]);
                    break;
                case VkBindKind.Sampled when nt < sampled.Length:
                    sampled[nt++] = new ImageBinding(o.Binding, s.Tex2D, s.Linear);
                    break;
            }
        }
        cl.SetPipeline(st.Pipe);
        VkBindTally.Count(VkBindBy.Effects);
        cl.BindSet(0, new BindSet(ubo[..nu], default, sampled[..nt], images[..ni]));
        cl.Dispatch(x, y, z);
        g.Dispatched++;
        return 0;
    }

    /// <summary>The published image (cx.pass <c>publish</c>) for a stage's sampler named <paramref name="name"/>, as its
    /// step last handed it over; false for any other name, or before the step first ran on this device.</summary>
    private static bool VkPluginImage(string name, out ImageId img, out SamplerId smp)
    {
        VkPluginComputeState g = _vkpc;
        img = g.Shown;
        smp = g.Linear;
        return !img.IsNull && !smp.IsNull && g.Dev == _vkc.Dev && name == PassHost.PublishedSampler;
    }
}
