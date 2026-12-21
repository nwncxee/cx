using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The lightmap bake's GPU half on Vulkan, a shim over <c>cx_alloy::lightmap</c> (pass 52): this side builds the bake
/// program (its three stages translated from GL's) and the encoder, fills their loose blocks and the bake's pass block,
/// and hands Rust the draws; Rust owns the pipelines, every image and records the steps, the encodes and the copies.
/// <see cref="LightmapBake"/> owns the flow.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The bake program and the encoder's reflection on one device (Rust holds the encoder itself), with the
    /// encoder's set-0 bindings as masks and the bake's own-binding lists, grown only past their high water.</summary>
    private sealed class VkLmState
    {
        public VkBackend? Dev;
        public bool Tried;
        public VkProg? Bake;
        public ShaderId Gs;
        public VkDefStage? Enc;
        public uint EncUbo, EncTex, EncImg;
        public int BLight = -1, BColor = -1, BMode = -1, BCube = -1, BCubes = -1, ERegion = -1, ELayer = -1, EBand = -1;
        public ImageBinding[] Own = new ImageBinding[8], Images = new ImageBinding[4];
    }

    /// <summary>The encoder's stage and define.</summary>
    private const string VkLmEncShd = "cx_bakeenc_c", VkLmEncDefine = "CX_BAKEENC_LAYER 1";

    private static VkLmState _vkLm = new();

    /// <summary>Runs <paramref name="body"/> with the lightmap programs dropped, as a shader hot-reload leaves them, and
    /// puts them back: the self-check's way to reach that state whatever an earlier suite built.</summary>
    internal static void VkLmDroppedForCheck(Action body)
    {
        VkLmState was = _vkLm;
        _vkLm = new VkLmState();
        try { body(); }
        finally { _vkLm = was; }
    }

    /// <summary>Drop compiled lightmap bake and encoder programs on <paramref name="vk"/> while preserving page arrays and charts.</summary>
    private static void VkLmDropPrograms(VkBackend vk)
    {
        VkLmState s = _vkLm;
        if (s.Dev != vk) return;
        VkLmFree(vk, s, s.Bake);
        s.Tried = false;
    }

    /// <summary>The bake program <paramref name="p"/> (its Rust handle with it), the geometry stage, the encoder's
    /// reflection and Rust's encoder dropped from <paramref name="s"/>.</summary>
    private static void VkLmFree(VkBackend vk, VkLmState s, VkProg? p)
    {
        VkProgFree(vk, p);
        s.Bake = null;
        vk.Destroy(s.Gs); s.Gs = default;
        VkDefStageFree(vk, ref s.Enc);
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassLightmap);
    }

    /// <summary>Both programs, handed to Rust, and the bake's <c>Static</c> pipelines made by Rust, once per device; a
    /// refusal is logged and stays.</summary>
    internal static bool VkLmReady(VkBackend vk, ExtenderLog log)
    {
        VkLmState s = _vkLm;
        if (s.Dev != vk) _vkLm = s = new VkLmState { Dev = vk };
        if (s.Tried) return s.Bake != null;
        s.Tried = true;
        VkProg? p = VkBuild(vk, VkLmText(log, out string gs), "lightmap bake", false, log);
        byte[]? g = VulkanToolchain.Compile(VkBackend.Translate(gs), "vk lightmap bake gs", ShaderStage.Geometry, out string ge);
        if (g == null) log.Always($"AlloyRenderer: the Vulkan lightmap bake's geometry stage did not compile -- {ge}");
        ShaderId gid = g == null ? default : vk.CreateShader(ShaderStage.Geometry, g, "vk lightmap bake gs");
        nint dev = vk.Handle;
        s.Enc = VkDefBuild(vk, VkLmEncShd, VkLmEncDefine, "vk lightmap encoder", log, ShaderResource.Override(VkLmEncShd, log), out _,
                           default, (spirv, last) => VkLmLoad(dev, spirv, last));
        vk.WakeLinkerIfQueued();
        if (p != null)
            LooseBlock.Resolve(p.Names, () =>
            {
                s.BLight = LooseBlock.Loc("uBakeLight"); s.BColor = LooseBlock.Loc("uBakeColor");
                s.BMode = LooseBlock.Loc("uBakeMode"); s.BCube = LooseBlock.Loc("uBakeCube");
                s.BCubes = LooseBlock.Loc("uLocalCubes");
            });
        if (s.Enc != null)
        {
            LooseBlock.Resolve(s.Enc.Names, () =>
            {
                s.ERegion = LooseBlock.Loc("uRegion");
                s.ELayer = LooseBlock.Loc("uPageLayer");
                s.EBand = LooseBlock.Loc("uBandX");
            });
            s.EncUbo = s.EncTex = s.EncImg = 0;
            foreach (VkOpaque o in s.Enc.Opaques)
            {
                if (o.Set != 0 || (uint)o.Binding >= 32) continue;
                uint bit = 1u << (int)o.Binding;
                if (o.Kind == VkBindKind.UniformBlock) s.EncUbo |= bit;
                else if (o.Kind == VkBindKind.Sampled) s.EncTex |= bit;
                else if (o.Kind == VkBindKind.StorageImage) s.EncImg |= bit;
            }
        }
        s.Gs = gid;
        if (p != null && !gid.IsNull && s.Enc != null)
        {
            p.Rust = VkRustAdd(vk, p.Vs, p.Fs, p.Plan ??= VkBindPlan.Build(p.Opaques), p.Label, gid);
            p.RustDev = dev;
            RustAlloyLightmapView view = default;
            RustAlloyLightmapOut o;
            if (p.Rust != 0
                && RustHost.cxrs_alloy_lightmap_ready(dev, p.Rust, _vkc.Layouts[(int)MeshArena.Fmt.Static].Value, &view, &o) == RustHost.PassReady)
            {
                s.Bake = p;
                return true;
            }
        }
        VkLmFree(vk, s, p);
        log.Always("AlloyRenderer: the Vulkan lightmap bake or encoder was REFUSED (logged above) -- nothing bakes on Vulkan "
                 + "this session; surfaces with a cached bake still read it");
        return false;
    }

    /// <summary>The bake's three stages as GL compiles them, its per-rect terms moved onto the push block (a light step
    /// is hundreds of draws, past what a loose block a draw would leave of the arena): slot, rect origin and scale,
    /// disc floor, channel and depth step. Returns the program's pair translated; <paramref name="gs"/> the geometry stage.</summary>
    private static VkProgramText VkLmText(ExtenderLog log, out string gs)
    {
        const string what = "LightmapBake vk bake";
        string v = VkLmFinal(LightmapBake.BakeVs, log, what), g = VkLmFinal(LightmapBake.BakeGs, log, what);
        string f = VkLmFinal(LightmapBake.BakeFs, log, what);
        v = v.Replace("uniform int uSlot;", "uniform int uDrawBase;\n#define uSlot uDrawBase\n", StringComparison.Ordinal)
             .Replace("uniform vec4 uRect;", "uniform int uDecal;\nuniform int uSolid;\nuniform float uAlphaCut;\n"
                                           + "#define uRect vec4(float(uDecal), float(uSolid), uAlphaCut, 0.0)\n", StringComparison.Ordinal);
        f = f.Replace("uniform int uBakeChan;", "uniform int uOitGob;\n#define uBakeChan uOitGob\n", StringComparison.Ordinal)
             .Replace("uniform float uLocalSoftWorld;", "uniform float uAoDirect;\n#define uLocalSoftWorld uAoDirect\n", StringComparison.Ordinal);
        var push = new System.Text.StringBuilder("layout(push_constant) uniform CxBatch {");
        foreach (var (t, n) in VkGlsl.Push) push.Append(' ').Append(t).Append(' ').Append(n).Append(';');
        push.Append(" };\n#define uBakeDepth (float(uSsaoOn) / ").Append(LightmapBake.BakeDepthSteps).Append(".0)\n");
        gs = ShaderStages.AfterVersion(g.Replace("uniform float uBakeDepth;", "", StringComparison.Ordinal), push.ToString());
        return VkGlsl.Translate(v, f, VkPrograms.Units);
    }

    /// <summary>The encoder's SPIR-V handed to Rust's slot 0; false (and, on the last try, refused) when the device
    /// would not take it.</summary>
    private static bool VkLmLoad(nint dev, byte[] spirv, bool last)
    {
        fixed (byte* p = spirv)
            return RustHost.cxrs_alloy_program_load(dev, RustHost.PassLightmap, 0, p, (nuint)spirv.Length, null, 0, last ? (byte)1 : (byte)0) == 0;
    }

    private static string VkLmFinal(string src, ExtenderLog log, string what)
        => ShaderResource.Tokens(VanillaShader.Splice(ShaderTexts.Lib(src, log, what), log, what, true, true));

    /// <summary>One bake pass over <paramref name="draws"/> into the scratch planes of <paramref name="view"/>: coverage
    /// (<paramref name="step"/> 0, clearing the planes first) or light step <paramref name="step"/> of the page, its
    /// shadow in slot <paramref name="cube"/> of <paramref name="cubes"/>, the planes' column 0 at page column
    /// <paramref name="bandX"/>. False when the programs are dropped, the uniform arena is full or Rust refused the
    /// recording.</summary>
    internal static bool VkLmBake(CommandList cl, ref RustAlloyLightmapView view, int step, Vector4 light, Vector3 colour, int cube,
                                  ImageId cubes, int cubeSize, int bandX, ReadOnlySpan<RustAlloyLightmapDraw> draws)
    {
        VkLmState s = _vkLm;
        VkColourState vc = _vkc;
        if (s.Bake is not VkProg p || s.Dev is not VkBackend vk) return false;
        bool cover = step == 0;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        LooseBlock.Set(s.BMode, cover ? 0 : 1);
        LooseBlock.Set(s.BLight, [light.X, light.Y, light.Z, light.W]);
        LooseBlock.Set(s.BColor, [colour.X, colour.Y, colour.Z]);
        LooseBlock.Set(s.BCube, cube);
        LooseBlock.Set(s.BCubes, cover ? 0 : cube + 1);
        LooseBlock.EndCapture();
        int arena0 = vc.ArenaUsed;
        PassBlock blk = default;
        int* vp = stackalloc int[4] { 0, 0, LightmapBake.PageSize, LightmapBake.PageSize };
        AlloyLights.FillDraw((byte*)&blk, vp, 1f, 100f);
        if (!cover)
        {
            // the scratch cube as this step's slot, filtered as GL's bake filters its one cube (LightmapBake.BakeLight)
            blk.Light[cube] = new CubeCaster(new Vector3(light.X, light.Y, light.Z), light.W);
            blk.LocalPlane = new Vector2(MathF.Max(AlloyLights.ShadowNearWorld, CasterPass.CubeNearPlane), 1f / cubeSize);
            blk.LocalSoft = new Vector4(AlloyLights.ShadowSoft, AlloyLights.ShadowNearWorld, 0f, Lightmap.Gi.V);
            blk.LocalFloor = AlloyLights.ShadowFloor;
            blk.LocalPcss = new Vector4(AlloyLights.ShadowSource, 0f, 16f, 0f);
            blk.Fade[cube].Value = 1f;
        }
        var reads = default(VkRustReads);
        VkRustRead(p, ref reads);
        int pass = VkArena(MemoryMarshal.AsBytes(new ReadOnlySpan<PassBlock>(in blk)));
        int engine = (reads.Ubo & 1u << (int)VkUboKind.Engine) != 0 ? VkEngine() : -1;
        VkRustBinds(vc, in reads, pass, engine, vc.Slots, out RustAlloyFrameBinds binds);
        VkBindPlan plan = p.Plan!;
        VkRustRoom(ref s.Own, 2 + plan.Sampled.Length);
        VkRustRoom(ref s.Images, plan.Images.Length);
        int no = 0, ni = 0;
        if (!cover)
        {
            s.Own[no++] = new ImageBinding(CubeUnit, cubes, vc.Shadow);
            s.Own[no++] = new ImageBinding(TextureSlots.LocalShadowRaw, cubes, vc.Raw);
        }
        VkRustOwn(p, vc, 0, default, s.Own, ref no, s.Images, ref ni);
        var f = new RustAlloyLightmapBakeFrame
        {
            Prog = p.Rust, Index = MeshArena.VkEbo, Step = step, BandX = bandX,
            L0 = vc.Layouts[0], L1 = vc.Layouts[1], L2 = vc.Layouts[2], L3 = vc.Layouts[3],
            V0 = MeshArena.VkVbo((MeshArena.Fmt)0), V1 = MeshArena.VkVbo((MeshArena.Fmt)1),
            V2 = MeshArena.VkVbo((MeshArena.Fmt)2), V3 = MeshArena.VkVbo((MeshArena.Fmt)3),
        };
        RustAlloyLightmapOut o = default;
        byte rec = RustHost.PassFailed;
        if (pass >= 0)
            fixed (RustAlloyLightmapDraw* pd = draws)
            fixed (byte* pb = p.Block, pa = vc.ArenaBytes)
            fixed (ImageBinding* po = s.Own)
            fixed (RustAlloyLightmapView* pv = &view)
            {
                var lists = new RustAlloyLightmapLists
                {
                    Draws = pd, Block = pb, Own = po, NDraws = draws.Length, NBlock = p.Block.Length, NOwn = no,
                };
                var arena = new RustAlloyArena { Bytes = pa, Cap = ArenaCap, From = arena0, Used = vc.ArenaUsed, Align = vc.Align, Buffer = vc.Arena };
                rec = RustHost.cxrs_alloy_lightmap_bake(vk.Handle, &f, &lists, &binds, &arena, pv, &o);
                vc.ArenaUsed = arena.Used;
            }
        return VkLmLanded(cl, vc, arena0, rec, o.Bytes);
    }

    /// <summary>Rust's answer to a bake step or an encode: its commands spliced into <paramref name="cl"/> when it
    /// recorded; otherwise the blocks staged for it after <paramref name="arena0"/>, which no upload carried, are staged
    /// again by their next reader. True when it recorded.</summary>
    private static bool VkLmLanded(CommandList cl, VkColourState vc, int arena0, byte rec, int bytes)
    {
        if (rec != RustHost.PassRecorded)
        {
            if (vc.PassAt >= arena0) vc.PassAt = -1;
            if (vc.EngineAt >= arena0) vc.EngineAt = -1;
            return false;
        }
        cl.AppendRust(bytes);
        VkBindTally.Count(VkBindBy.Effects);
        return true;
    }

    /// <summary>One band of the page's finish: blocks (<paramref name="bx"/>, <paramref name="by"/>) + <paramref name="bw"/> x
    /// <paramref name="bh"/> of the scratch planes of <paramref name="view"/> encoded into its block images, plane C
    /// written into <paramref name="layer"/> of its page C <paramref name="bandX"/> columns further right. False when the
    /// encoder is dropped, the uniform arena is full or Rust refused the recording.</summary>
    internal static bool VkLmEncode(CommandList cl, ref RustAlloyLightmapView view, int layer, int bx, int by, int bw, int bh, int bandX)
    {
        VkLmState s = _vkLm;
        VkColourState vc = _vkc;
        if (s.Enc is not VkDefStage st || s.Dev is not VkBackend vk) return false;
        Array.Clear(st.Block);
        LooseBlock.Capture(st.Members, st.Block);
        LooseBlock.Set(s.ERegion, (ReadOnlySpan<int>)[bx, by, bw, bh]);
        LooseBlock.Set(s.ELayer, layer);
        LooseBlock.Set(s.EBand, bandX);
        LooseBlock.EndCapture();
        var f = new RustAlloyLightmapEncodeFrame
        {
            Layer = layer, Bx = bx, By = by, Bw = bw, Bh = bh, BandX = bandX,
            UboMask = s.EncUbo, TexMask = s.EncTex, ImgMask = s.EncImg, LooseSlot = (uint)UboSlots.Loose, ZeroUbo = vc.ZeroUbo,
        };
        int arena0 = vc.ArenaUsed;
        RustAlloyLightmapOut o;
        byte rec;
        fixed (byte* pb = st.Block, pa = vc.ArenaBytes)
        fixed (RustAlloyLightmapView* pv = &view)
        {
            var arena = new RustAlloyArena { Bytes = pa, Cap = ArenaCap, From = arena0, Used = vc.ArenaUsed, Align = vc.Align, Buffer = vc.Arena };
            rec = RustHost.cxrs_alloy_lightmap_encode(vk.Handle, &f, pb, st.Block.Length, &arena, pv, &o);
            vc.ArenaUsed = arena.Used;
        }
        return VkLmLanded(cl, vc, arena0, rec, o.Bytes);
    }
}
