using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// GPU goldens for Depth of Field + Volumetric Fog + Sky silhouettes (#249):
/// 1) Bare-sky volumetric fog laid before DoF eliminates the dark outline around blurred distant silhouettes, matching
///    an analytical clear-sky reference (and the deferred-to-resolve negative control reproduces the dark outline).
/// 2) Under a sky dome with <see cref="Post.SkyRaw"/>, <see cref="PostStack.DofSkyVk"/> blurs the sky mask across
///    out-of-focus distant and near-field silhouettes while keeping sharp foreground characters free of sky bleed.
/// 3) Under FSR-style unjittered HDR with jittered render-size depth, passing the UV jitter to
///    <see cref="DepthOfField.Record"/> keeps the DoF silhouette aligned across opposite jitter phases.
/// </summary>
internal static partial class GpuGolden
{
    private const int DofFogEdge = DofSide / 2;

    private static void DofFogSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        DofBareSkyFogCheck(vk, check, log);
        DofSkyRawSeamCheck(vk, check, log);
        DofNearFieldSkyCheck(vk, check, log);
        DofJitterUnshiftCheck(vk, check, log);
    }

    /// <summary>Run <see cref="DepthOfField.Record"/> and <see cref="PostChainVk.Record"/> on a <see cref="DofSide"/>
    /// scene, optionally laying <see cref="PostStack.SkyFogVk"/> ahead of DoF and/or blurring the sky coverage with
    /// <see cref="PostStack.DofSkyVk"/>. Returns row <paramref name="rowY"/> as 0..255 RGB levels, or null on refusal.</summary>
    private static unsafe Vector3[]? DofResolveRow(VkBackend vk, ExtenderLog log, Func<int, int, (float R, float G, float B)> colour,
                                                   Func<int, int, float> depthAt, in DepthOfField.Scene scene, in DofSet set,
                                                   bool skyFogBeforeDof, bool dofSky, bool dome, bool fogVol, int rowY)
    {
        float keepBloom = Post.Bloom.V, keepExp = Post.Exposure.V;
        int keepTone = Post.Tonemap.V;
        bool keepSkyRaw = Post.SkyRaw.V, keepFogOn = FrameInputs.FogOn;
        Matrix4x4 keepInvVp = AlloyRenderer.SkyInvVp;
        float keepJx = PostChain.JitterX, keepJy = PostChain.JitterY;
        ImageId hdr = PostImage(vk, Format.Rgba16F, DofSide, DofSide,
                                ImageUse.Sampled | ImageUse.CopyDst | ImageUse.ColorTarget | ImageUse.Storage, "golden doffog hdr");
        ImageId depth = PostImage(vk, Format.R32F, DofSide, DofSide, ImageUse.Sampled | ImageUse.CopyDst, "golden doffog depth");
        ImageId into = PostImage(vk, Format.Rgba8, DofSide, DofSide, ImageUse.ColorTarget | ImageUse.CopySrc, "golden doffog resolve");
        ImageId vol = fogVol
            ? vk.CreateImage(new ImageDesc(ImageKind.Tex3D, Format.Rgba16F, SkyFogSide, SkyFogSide, SkyFogSide, 1, 1, 1,
                                           ImageUse.Sampled | ImageUse.CopyDst, "golden doffog vol"))
            : default;
        BufferId rb = vk.CreateBuffer(new BufferDesc(DofSide * DofSide * 4L, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden doffog read"));
        try
        {
            if (!AlloyRenderer.VkFixtureEnsure(vk, DofSide, DofSide, log)
                || hdr.IsNull || depth.IsNull || into.IsNull || rb.IsNull || (fogVol && vol.IsNull))
            {
                log.Always("GpuGolden: doffog, an image or readback was refused (logged above)");
                return null;
            }
            Post.Bloom.V = 0f;
            Post.SkyRaw.V = dome;
            Post.Tonemap.V = 2;
            Post.Exposure.V = dome ? 2.0f : 1.0f;
            FrameInputs.FogOn = false;
            AlloyRenderer.SkyInvVp = dome ? Matrix4x4.Identity : default;
            PostChain.JitterX = 0f; PostChain.JitterY = 0f;

            if (fogVol)
            {
                var v = new Half[SkyFogSide * SkyFogSide * SkyFogSide * 4];
                for (int i = 0; i < v.Length; i += 4)
                {
                    v[i] = v[i + 1] = v[i + 2] = (Half)0.35f;
                    v[i + 3] = (Half)0.25f;
                }
                if (!vk.Upload(vol, 0, 0, MemoryMarshal.AsBytes(v.AsSpan()))) return null;
                AlloyRenderer.VkFogFixture(vk, vol);
                FogVolume.FixtureBuilt(SkyFogSide);
            }

            var px = new DofPx[DofSide * DofSide];
            var d = new float[DofSide * DofSide];
            for (int y = 0; y < DofSide; y++)
            {
                Span<DofPx> pRow = px.AsSpan(y * DofSide, DofSide);
                Span<float> dRow = d.AsSpan(y * DofSide, DofSide);
                for (int x = 0; x < DofSide; x++)
                {
                    (float r, float g, float b) = colour(x, y);
                    pRow[x] = new DofPx((Half)r, (Half)g, (Half)b, (Half)1f);
                    dRow[x] = depthAt(x, y);
                }
            }
            if (!vk.Upload(hdr, 0, 0, MemoryMarshal.AsBytes(px.AsSpan())) || !vk.Upload(depth, 0, 0, MemoryMarshal.AsBytes(d.AsSpan())))
                return null;

            DepthOfField.Scene sc = scene;
            return DofWith(in set, () =>
            {
                DepthOfField.Forget();
                var cl = new CommandList("golden doffog", 1 << 14, log);
                PostChainVk.BeginFrame();
                bool fogged = skyFogBeforeDof && PostStack.SkyFogVk(vk, cl, hdr, depth, DofSide, DofSide, dome, log);
                ImageId cur = hdr;
                bool ran = DepthOfField.Record(vk, cl, ref cur, depth, DofSide, DofSide, in sc, 1f / 60f,
                                               DofNearPlane, DofFarPlane, log, out DofCmd cmd);
                PostChainVk.SkyInput sky = new(depth, Cover: false, Fogged: fogged);
                if (ran && dofSky)
                    sky = PostStack.DofSkyVk(vk, cl, depth, sky, in cmd, DofSide, DofSide, log);
                int* full = stackalloc int[4] { 0, 0, DofSide, DofSide };
                if (!PostChainVk.Record(vk, cl, cur, sky, PostChainVk.GlowInput.None, into, false, full, full, default, log)
                    || !vk.Submit(cl))
                    return null;
                if (PostRead(vk, log, into, DofSide, DofSide, 4, rb) is not { } bytes) return null;
                ReadOnlySpan<BlitTexel> all = MemoryMarshal.Cast<byte, BlitTexel>(bytes);
                ReadOnlySpan<BlitTexel> slice = all.Slice(rowY * DofSide, DofSide);
                var row = new Vector3[DofSide];
                for (int x = 0; x < DofSide; x++) row[x] = new Vector3(slice[x].R, slice[x].G, slice[x].B);
                return row;
            });
        }
        finally
        {
            if (fogVol) { FogVolume.NotBuilt(); AlloyRenderer.VkFogFixture(vk, default); }
            DepthOfField.Drop(vk);
            vk.Destroy(rb); vk.Destroy(vol); vk.Destroy(into); vk.Destroy(depth); vk.Destroy(hdr);
            Post.Bloom.V = keepBloom; Post.Exposure.V = keepExp; Post.Tonemap.V = keepTone;
            Post.SkyRaw.V = keepSkyRaw; FrameInputs.FogOn = keepFogOn;
            AlloyRenderer.SkyInvVp = keepInvVp;
            PostChain.JitterX = keepJx; PostChain.JitterY = keepJy;
        }
    }

    /// <summary>Issue #249 core oracle: bare-sky volumetric fog laid before DoF leaves no dark outline around a blurred
    /// distant silhouette, matching an analytical clear-sky reference. Negative control: deferring bare-sky fog until
    /// resolve produces the dark outline.</summary>
    private static void DofBareSkyFogCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Fog volume scatters 0.35 with transmittance 0.25: a bare-sky clear of 0 becomes 0.35, and a wall of 0.16
        // fogged by the same volume is 0.16 * 0.25 + 0.35 = 0.39.
        const float wallFogged = 0.16f * 0.25f + 0.35f, skyFogged = 0.35f;
        var set = new DofSet(Enabled: true, Amount: 5f, DeadZone: 3f, Focus: Dof.FocusPlayer, NeverBlur: false);
        DepthOfField.Scene cam = DofCamera(8f, 0f);
        static float DepthFn(int x, int y) => x < DofFogEdge ? DofDepthOf(35f) : 0f;

        Vector3[]? fixedRow = DofResolveRow(vk, log, static (x, y) => x < DofFogEdge ? (wallFogged, wallFogged, wallFogged) : (0f, 0f, 0f),
                                            DepthFn, in cam, in set, skyFogBeforeDof: true, dofSky: false, dome: false, fogVol: true, DofFogEdge);
        Vector3[]? refRow = DofResolveRow(vk, log, static (x, y) => x < DofFogEdge ? (wallFogged, wallFogged, wallFogged) : (skyFogged, skyFogged, skyFogged),
                                          DepthFn, in cam, in set, skyFogBeforeDof: false, dofSky: false, dome: false, fogVol: false, DofFogEdge);
        Vector3[]? unfixedRow = DofResolveRow(vk, log, static (x, y) => x < DofFogEdge ? (wallFogged, wallFogged, wallFogged) : (0f, 0f, 0f),
                                              DepthFn, in cam, in set, skyFogBeforeDof: false, dofSky: false, dome: false, fogVol: true, DofFogEdge);
        check.Expect(fixedRow != null && refRow != null && unfixedRow != null, "doffog: bare-sky DoF runs succeeded");
        if (fixedRow == null || refRow == null || unfixedRow == null) return;

        float fixedDiff = 0f, fixedDip = 0f, unfixedDip = 0f;
        float floorLevel = MathF.Min(refRow[DofFogEdge - 32].X, refRow[DofFogEdge + 32].X);
        for (int x = DofFogEdge - 16; x <= DofFogEdge + 16; x++)
        {
            fixedDiff = MathF.Max(fixedDiff, SkyMax(fixedRow[x] - refRow[x]));
            fixedDip = MathF.Max(fixedDip, floorLevel - fixedRow[x].X);
            unfixedDip = MathF.Max(unfixedDip, floorLevel - unfixedRow[x].X);
        }
        check.Expect(fixedDiff <= 2f, $"doffog: bare-sky fog before DoF matches analytical clear-sky reference across silhouette (max diff {fixedDiff:F1} levels)");
        check.Expect(fixedDip <= 2f, $"doffog: bare-sky fog before DoF leaves no dark outline dip (dip {fixedDip:F1} levels)");
        check.Expect(unfixedDip > 15f, $"doffog: negative control (bare-sky fog deferred to resolve) reproduces the dark outline (dip {unfixedDip:F1} levels)");
        log.Info($"GpuGolden: doffog bare-sky, fixed diff {fixedDiff:F1}, fixed dip {fixedDip:F1}, unfixed dip {unfixedDip:F1} levels");
    }

    /// <summary>Sky dome + <see cref="Post.SkyRaw"/> + DoF: blurred distant silhouettes transition smoothly without a sharp
    /// <c>depth == 0</c> seam, while sharp foreground characters keep zero sky halo.</summary>
    private static void DofSkyRawSeamCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Identical linear colour on wall and sky so any discontinuity comes purely from raw sky vs exposed+ACES scene.
        static (float, float, float) Uniform(int x, int y) => (0.25f, 0.25f, 0.25f);
        var set = new DofSet(Enabled: true, Amount: 5f, DeadZone: 3f, Focus: Dof.FocusPlayer, NeverBlur: false);
        DepthOfField.Scene cam = DofCamera(8f, 0f);

        // 1) Blurred distant wall (35m) against sky dome (depth = 0).
        static float FarDepth(int x, int y) => x < DofFogEdge ? DofDepthOf(35f) : 0f;
        Vector3[]? withDofSky = DofResolveRow(vk, log, Uniform, FarDepth, in cam, in set,
                                              skyFogBeforeDof: false, dofSky: true, dome: true, fogVol: false, DofFogEdge);
        Vector3[]? rawMask = DofResolveRow(vk, log, Uniform, FarDepth, in cam, in set,
                                           skyFogBeforeDof: false, dofSky: false, dome: true, fogVol: false, DofFogEdge);
        check.Expect(withDofSky != null && rawMask != null, "doffog: sky-dome distant DoF runs succeeded");
        if (withDofSky != null && rawMask != null)
        {
            float stepWith = 0f, stepRaw = 0f;
            float wallLvl = withDofSky[DofFogEdge - 32].X, skyLvl = withDofSky[DofFogEdge + 32].X;
            float lo = MathF.Min(wallLvl, skyLvl) - 2f, hi = MathF.Max(wallLvl, skyLvl) + 2f;
            bool bounded = true;
            for (int x = DofFogEdge - 12; x < DofFogEdge + 12; x++)
            {
                stepWith = MathF.Max(stepWith, MathF.Abs(withDofSky[x + 1].X - withDofSky[x].X));
                stepRaw = MathF.Max(stepRaw, MathF.Abs(rawMask[x + 1].X - rawMask[x].X));
                bounded &= withDofSky[x].X >= lo && withDofSky[x].X <= hi;
            }
            check.Expect(stepRaw > 20f, $"doffog: unblurred sky mask produces a sharp Post.SkyRaw seam (step {stepRaw:F1} levels)");
            check.Expect(stepWith < stepRaw * 0.45f && bounded,
                         $"doffog: DofSkyVk smooths blurred distant silhouette against Post.SkyRaw (step {stepWith:F1} vs {stepRaw:F1} levels, bounded={bounded})");
            log.Info($"GpuGolden: doffog sky-raw distant, step {stepWith:F1} vs unblurred {stepRaw:F1} levels");
        }

        // 2) Sharp foreground object (8m, inside focus band) against blurred sky dome: zero sky bleed inside object.
        static float SharpDepth(int x, int y) => x < DofFogEdge ? DofDepthOf(8f) : 0f;
        Vector3[]? sharpRow = DofResolveRow(vk, log, Uniform, SharpDepth, in cam, in set,
                                            skyFogBeforeDof: false, dofSky: true, dome: true, fogVol: false, DofFogEdge);
        check.Expect(sharpRow != null, "doffog: sky-dome sharp foreground DoF run succeeded");
        if (sharpRow != null)
        {
            float insideRef = sharpRow[DofFogEdge - 32].X;
            float skyRef = sharpRow[DofFogEdge + 32].X;
            float edgeErr = MathF.Max(MathF.Abs(sharpRow[DofFogEdge - 1].X - insideRef), MathF.Abs(sharpRow[DofFogEdge - 2].X - insideRef));
            float openSkyErr = MathF.Abs(sharpRow[DofFogEdge + 6].X - skyRef);
            check.Expect(edgeErr <= 2f, $"doffog: sharp foreground silhouette keeps pure graded colour with zero sky halo (edge err {edgeErr:F1} levels)");
            check.Expect(openSkyErr <= 2f, $"doffog: blurred sky beside sharp foreground keeps raw sky colour (err {openSkyErr:F1} levels)");
            log.Info($"GpuGolden: doffog sky-raw sharp fg, edge err {edgeErr:F1}, open sky err {openSkyErr:F1} levels");
        }
    }

    /// <summary>Near-field blurred foreground object (5.5m) in front of a sky dome (focus at 30m): <see cref="PostStack.DofSkyVk"/>
    /// fades sky coverage smoothly across the near-field blur instead of jumping sharply at <c>depth == 0</c>.</summary>
    private static void DofNearFieldSkyCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        static (float, float, float) Uniform(int x, int y) => (0.25f, 0.25f, 0.25f);
        static float NearDepth(int x, int y) => x < DofFogEdge ? DofDepthOf(5.5f) : 0f;
        var set = new DofSet(Enabled: true, Amount: 5f, DeadZone: 3f, Focus: Dof.FocusPlayer, NeverBlur: false);
        DepthOfField.Scene cam = DofCamera(30f, 0f);

        Vector3[]? withDofSky = DofResolveRow(vk, log, Uniform, NearDepth, in cam, in set,
                                              skyFogBeforeDof: false, dofSky: true, dome: true, fogVol: false, DofFogEdge);
        Vector3[]? rawMask = DofResolveRow(vk, log, Uniform, NearDepth, in cam, in set,
                                           skyFogBeforeDof: false, dofSky: false, dome: true, fogVol: false, DofFogEdge);
        check.Expect(withDofSky != null && rawMask != null, "doffog: near-field sky-dome DoF runs succeeded");
        if (withDofSky == null || rawMask == null) return;

        float stepWith = 0f, stepRaw = 0f;
        for (int x = DofFogEdge - 12; x < DofFogEdge + 12; x++)
        {
            stepWith = MathF.Max(stepWith, MathF.Abs(withDofSky[x + 1].X - withDofSky[x].X));
            stepRaw = MathF.Max(stepRaw, MathF.Abs(rawMask[x + 1].X - rawMask[x].X));
        }
        check.Expect(stepRaw > 20f, $"doffog: near-field unblurred sky mask produces a sharp Post.SkyRaw seam (step {stepRaw:F1} levels)");
        check.Expect(stepWith < stepRaw * 0.55f,
                     $"doffog: DofSkyVk smooths near-field silhouette against Post.SkyRaw (step {stepWith:F1} vs {stepRaw:F1} levels)");
        log.Info($"GpuGolden: doffog sky-raw near-field, step {stepWith:F1} vs unblurred {stepRaw:F1} levels");
    }

    /// <summary>FSR + DoF depth unjittering: an unjittered display-size HDR image paired with a render-size depth buffer
    /// rasterised at two opposite sub-pixel jitters produces consistent DoF silhouettes when <see cref="DofCmd.JitterUvX"/>
    /// unshifts depth, and shifts visibly when unjittering is omitted.</summary>
    private static void DofJitterUnshiftCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // 921 is ~0.9 scale of DofSide (1024), placing DofFogEdge (512) at render texel centre 460.5 so +-0.45 px
        // opposite jitters flip texel 460 between foreground (8m) and background (45m) just like a real FSR edge.
        const int rSide = 921;
        var set = new DofSet(Enabled: true, Amount: 5f, DeadZone: 3f, Focus: Dof.FocusPlayer, NeverBlur: false);
        DepthOfField.Scene cam = DofCamera(8f, 0f);

        DofPx[]? RunJitter(float jxPx, bool passJitter)
        {
            ImageId hdr = PostImage(vk, Format.Rgba16F, DofSide, DofSide, ImageUse.Sampled | ImageUse.CopyDst | ImageUse.CopySrc, "golden dofjitter hdr");
            ImageId depth = PostImage(vk, Format.R32F, rSide, rSide, ImageUse.Sampled | ImageUse.CopyDst, "golden dofjitter depth");
            BufferId rb = vk.CreateBuffer(new BufferDesc(DofSide * DofSide * 8L, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden dofjitter read"));
            try
            {
                if (hdr.IsNull || depth.IsNull || rb.IsNull) return null;
                var px = new DofPx[DofSide * DofSide];
                for (int y = 0; y < DofSide; y++)
                {
                    Span<DofPx> row = px.AsSpan(y * DofSide, DofSide);
                    for (int x = 0; x < DofSide; x++)
                    {
                        bool fg = x < DofFogEdge;
                        row[x] = fg
                            ? new DofPx((Half)1f, (Half)0f, (Half)0f, (Half)1f)
                            : new DofPx((Half)0f, (Half)DofChecker(x, y), (Half)0f, (Half)1f);
                    }
                }
                var d = new float[rSide * rSide];
                float sx = (float)DofSide / rSide;
                for (int y = 0; y < rSide; y++)
                {
                    Span<float> row = d.AsSpan(y * rSide, rSide);
                    for (int x = 0; x < rSide; x++)
                    {
                        float dispX = (x + 0.5f - jxPx) * sx;
                        row[x] = DofDepthOf(dispX < DofFogEdge ? 8f : 45f);
                    }
                }
                if (!vk.Upload(hdr, 0, 0, MemoryMarshal.AsBytes(px.AsSpan())) || !vk.Upload(depth, 0, 0, MemoryMarshal.AsBytes(d.AsSpan())))
                    return null;
                return DofWith(in set, () =>
                {
                    DepthOfField.Forget();
                    ImageId into = hdr;
                    var cl = new CommandList("golden dofjitter", 1 << 12, log);
                    Vector2 jitterUv = passJitter ? new Vector2(jxPx / rSide, 0f) : default;
                    DepthOfField.Record(vk, cl, ref into, depth, DofSide, DofSide, in cam, 1f / 60f,
                                        DofNearPlane, DofFarPlane, log, jitterUv);
                    if (!vk.Submit(cl)) return null;
                    if (PostRead(vk, log, into, DofSide, DofSide, 8, rb) is not { } bytes) return null;
                    return MemoryMarshal.Cast<byte, DofPx>(bytes).ToArray();
                });
            }
            finally
            {
                DepthOfField.Drop(vk);
                vk.Destroy(rb); vk.Destroy(depth); vk.Destroy(hdr);
            }
        }

        DofPx[]? fixedPos = RunJitter(+0.45f, passJitter: true);
        DofPx[]? fixedNeg = RunJitter(-0.45f, passJitter: true);
        DofPx[]? rawPos = RunJitter(+0.45f, passJitter: false);
        DofPx[]? rawNeg = RunJitter(-0.45f, passJitter: false);
        check.Expect(fixedPos != null && fixedNeg != null && rawPos != null && rawNeg != null, "doffog: jittered depth DoF runs succeeded");
        if (fixedPos == null || fixedNeg == null || rawPos == null || rawNeg == null) return;

        float fixedDiff = 0f, rawDiff = 0f;
        for (int x = DofFogEdge - 6; x <= DofFogEdge + 6; x++)
        {
            fixedDiff = MathF.Max(fixedDiff, MathF.Max(MathF.Abs(DofAt(fixedPos, x, DofFogEdge, 0) - DofAt(fixedNeg, x, DofFogEdge, 0)),
                                                       MathF.Abs(DofAt(fixedPos, x, DofFogEdge, 1) - DofAt(fixedNeg, x, DofFogEdge, 1))));
            rawDiff = MathF.Max(rawDiff, MathF.Max(MathF.Abs(DofAt(rawPos, x, DofFogEdge, 0) - DofAt(rawNeg, x, DofFogEdge, 0)),
                                                   MathF.Abs(DofAt(rawPos, x, DofFogEdge, 1) - DofAt(rawNeg, x, DofFogEdge, 1))));
        }
        check.Expect(rawDiff > 0.15f, $"doffog: unshifted opposite depth jitters shift the DoF silhouette (diff {rawDiff:F3})");
        check.Expect(fixedDiff < 0.08f && fixedDiff < rawDiff * 0.4f,
                     $"doffog: unjittered depth holds the DoF silhouette steady across opposite jitters (diff {fixedDiff:F3} vs unshifted {rawDiff:F3})");
        log.Info($"GpuGolden: doffog jitter unshift, fixed diff {fixedDiff:F3} vs unshifted {rawDiff:F3}");

        // Also verify PostStack.DofSkyVk with an unjittered FSR sky-coverage mask + jittered render-size depth.
        DofSkyJitterCheck(vk, check, log, rSide);
    }

    /// <summary>Verifies <see cref="PostStack.DofSkyVk"/> aligns jittered render-size depth against an unjittered
    /// display-size <see cref="PostStack.FsrSkyVk"/> coverage mask across opposite sub-pixel jitters.</summary>
    private static unsafe void DofSkyJitterCheck(VkBackend vk, Checker check, ExtenderLog log, int rSide)
    {
        float keepBloom = Post.Bloom.V, keepExp = Post.Exposure.V;
        int keepTone = Post.Tonemap.V;
        bool keepSkyRaw = Post.SkyRaw.V, keepFogOn = FrameInputs.FogOn;
        Matrix4x4 keepInvVp = AlloyRenderer.SkyInvVp;
        ImageId hdr = PostImage(vk, Format.Rgba16F, DofSide, DofSide, ImageUse.Sampled | ImageUse.CopyDst, "golden dofskyj hdr");
        ImageId cover = PostImage(vk, Format.R16F, DofSide, DofSide, ImageUse.Sampled | ImageUse.CopyDst, "golden dofskyj cover");
        ImageId depth = PostImage(vk, Format.R32F, rSide, rSide, ImageUse.Sampled | ImageUse.CopyDst, "golden dofskyj depth");
        ImageId into = PostImage(vk, Format.Rgba8, DofSide, DofSide, ImageUse.ColorTarget | ImageUse.CopySrc, "golden dofskyj resolve");
        BufferId rb = vk.CreateBuffer(new BufferDesc(DofSide * DofSide * 4L, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden dofskyj read"));
        try
        {
            if (!AlloyRenderer.VkFixtureEnsure(vk, DofSide, DofSide, log)
                || hdr.IsNull || cover.IsNull || depth.IsNull || into.IsNull || rb.IsNull)
            {
                check.Expect(false, "doffog: DofSkyVk jitter images were made");
                return;
            }
            Post.Bloom.V = 0f; Post.SkyRaw.V = true; Post.Tonemap.V = 2; Post.Exposure.V = 2.0f;
            FrameInputs.FogOn = false; AlloyRenderer.SkyInvVp = Matrix4x4.Identity;

            var px = new DofPx[DofSide * DofSide];
            var cov = new Half[DofSide * DofSide];
            for (int y = 0; y < DofSide; y++)
            {
                Span<DofPx> pRow = px.AsSpan(y * DofSide, DofSide);
                Span<Half> cRow = cov.AsSpan(y * DofSide, DofSide);
                for (int x = 0; x < DofSide; x++)
                {
                    pRow[x] = new DofPx((Half)0.25f, (Half)0.25f, (Half)0.25f, (Half)1f);
                    cRow[x] = (Half)(x < DofFogEdge ? 0f : 1f);
                }
            }
            if (!vk.Upload(hdr, 0, 0, MemoryMarshal.AsBytes(px.AsSpan())) || !vk.Upload(cover, 0, 0, MemoryMarshal.AsBytes(cov.AsSpan())))
            {
                check.Expect(false, "doffog: DofSkyVk jitter base upload succeeded");
                return;
            }

            var set = new DofSet(Enabled: true, Amount: 5f, DeadZone: 3f, Focus: Dof.FocusPlayer, NeverBlur: false);
            DepthOfField.Scene cam = DofCamera(8f, 0f);
            float sx = (float)DofSide / rSide;
            var d = new float[rSide * rSide];

            Vector3[]? RunSky(float jxPx, bool passJitter)
            {
                for (int y = 0; y < rSide; y++)
                {
                    Span<float> row = d.AsSpan(y * rSide, rSide);
                    for (int x = 0; x < rSide; x++)
                    {
                        float dispX = (x + 0.5f - jxPx) * sx;
                        row[x] = dispX < DofFogEdge ? DofDepthOf(8f) : 0f;
                    }
                }
                if (!vk.Upload(depth, 0, 0, MemoryMarshal.AsBytes(d.AsSpan()))) return null;
                return DofWith(in set, () =>
                {
                    DepthOfField.Band band = DepthOfField.Focus(in cam);
                    Vector2 jitterUv = passJitter ? new Vector2(jxPx / rSide, 0f) : default;
                    DofCmd cmd = DepthOfField.Command(hdr, depth, hdr, in band, DofSide, DofNearPlane, DofFarPlane, jitterUv);
                    var cl = new CommandList("golden dofskyj", 1 << 14, log);
                    PostChainVk.BeginFrame();
                    PostChainVk.SkyInput sky = PostStack.DofSkyVk(vk, cl, depth, new PostChainVk.SkyInput(cover, Cover: true),
                                                                  in cmd, DofSide, DofSide, log);
                    int* full = stackalloc int[4] { 0, 0, DofSide, DofSide };
                    if (!PostChainVk.Record(vk, cl, hdr, sky, PostChainVk.GlowInput.None, into, false, full, full, default, log)
                        || !vk.Submit(cl))
                        return null;
                    if (PostRead(vk, log, into, DofSide, DofSide, 4, rb) is not { } bytes) return null;
                    ReadOnlySpan<BlitTexel> slice = MemoryMarshal.Cast<byte, BlitTexel>(bytes).Slice(DofFogEdge * DofSide, DofSide);
                    var row = new Vector3[DofSide];
                    for (int x = 0; x < DofSide; x++) row[x] = new Vector3(slice[x].R, slice[x].G, slice[x].B);
                    return row;
                });
            }

            Vector3[]? fixedPos = RunSky(+0.45f, passJitter: true);
            Vector3[]? fixedNeg = RunSky(-0.45f, passJitter: true);
            check.Expect(fixedPos != null && fixedNeg != null, "doffog: DofSkyVk jitter runs succeeded");
            if (fixedPos == null || fixedNeg == null) return;

            float skyJitterDiff = 0f;
            for (int x = DofFogEdge - 8; x <= DofFogEdge + 8; x++)
                skyJitterDiff = MathF.Max(skyJitterDiff, SkyMax(fixedPos[x] - fixedNeg[x]));
            check.Expect(skyJitterDiff <= 2f, $"doffog: DofSkyVk holds steady across opposite depth jitters (diff {skyJitterDiff:F1} levels)");
            log.Info($"GpuGolden: doffog DofSkyVk jitter diff {skyJitterDiff:F1} levels");
        }
        finally
        {
            vk.Destroy(rb); vk.Destroy(into); vk.Destroy(depth); vk.Destroy(cover); vk.Destroy(hdr);
            Post.Bloom.V = keepBloom; Post.Exposure.V = keepExp; Post.Tonemap.V = keepTone;
            Post.SkyRaw.V = keepSkyRaw; FrameInputs.FogOn = keepFogOn;
            AlloyRenderer.SkyInvVp = keepInvVp;
        }
    }
}
