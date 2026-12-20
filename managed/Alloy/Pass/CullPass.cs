using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The cull dispatch's six frustum planes, at std140's vec4 stride -- which is
/// <see cref="CullPlane"/>'s own layout, so the block's member and the record are one declaration.</summary>
[InlineArray(6)]
internal struct CullPlanes { private CullPlane _e; }

/// <summary>Per-record tight world AABB and cull tags, parallel to <c>_dSph</c> (<c>CxCullBox</c>, binding 15):
/// <c>Min.xyz</c>/<c>Max.xyz</c> hold the tight world box (with <c>Min.X &gt; Max.X</c> or both zero falling back
/// to the bounding sphere); <c>Min.W</c> holds the encoded HLOD chunk-switch tag (<see cref="CullPass.EncodeHlod"/>);
/// <c>Max.W</c> holds integer tag bits (<see cref="CullPass.BoxFlagSmallProp"/>,
/// <see cref="CullPass.BoxFlagCharacter"/>, <see cref="CullPass.BoxFlagPlayer"/>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct CullBox
{
    public Vector4 Min;
    public Vector4 Max;
}

/// <summary>The <c>CxCull</c> block in the GLSL's own member order (<c>cx_cullblk.glsl</c>). C# sequential
/// layout IS std140 here: no member is a vec3 or an array of anything narrower than a vec4, so neither side
/// pads, and <see cref="Pin"/> holds the two together.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct CullBlock
{
    public Matrix4x4 Vp, PyrVp;
    public CullPlanes Planes;
    public Vector4 FogOrigin, Eye, FogBank;
    public Vector2 PyrSize;
    public float MaxLod, LodPx, LodScale, FogCull, ClipZ;
    public int DrawN, HiZ, Rej, CompactBelow, NoSortFrom, NoSortTo, SortEnd;
    public float LodPx1, LodPx2, HlodDist, SmallPx;
    public float CharLodPx1, CharLodPx2;
    public int PlayerFull;

    /// <summary>The GLSL against this struct. A member moved in either file stages every term after it into
    /// its neighbour -- a wrong frustum plane, with nothing in the log.</summary>
    internal static void Pin(Checker check)
    {
        var b = default(CullBlock);
        (string Name, int Offset)[] at =
        [
            ("uVP", Std140.At(ref b, ref b.Vp)), ("uPyrVP", Std140.At(ref b, ref b.PyrVp)),
            ("uPlanes", Std140.At(ref b, ref b.Planes)), ("uFogOrigin", Std140.At(ref b, ref b.FogOrigin)),
            ("uCullEye", Std140.At(ref b, ref b.Eye)), ("uFogBank", Std140.At(ref b, ref b.FogBank)), ("uPyrSize", Std140.At(ref b, ref b.PyrSize)),
            ("uMaxLod", Std140.At(ref b, ref b.MaxLod)), ("uLodPx", Std140.At(ref b, ref b.LodPx)),
            ("uLodScale", Std140.At(ref b, ref b.LodScale)), ("uFogCull", Std140.At(ref b, ref b.FogCull)),
            ("uClipZ", Std140.At(ref b, ref b.ClipZ)), ("uDrawN", Std140.At(ref b, ref b.DrawN)),
            ("uHiZ", Std140.At(ref b, ref b.HiZ)), ("uRej", Std140.At(ref b, ref b.Rej)),
            ("uCompactBelow", Std140.At(ref b, ref b.CompactBelow)),
            ("uNoSortFrom", Std140.At(ref b, ref b.NoSortFrom)), ("uNoSortTo", Std140.At(ref b, ref b.NoSortTo)),
            ("uSortEnd", Std140.At(ref b, ref b.SortEnd)),
            ("uLodPx1", Std140.At(ref b, ref b.LodPx1)), ("uLodPx2", Std140.At(ref b, ref b.LodPx2)),
            ("uHlodDist", Std140.At(ref b, ref b.HlodDist)), ("uSmallPx", Std140.At(ref b, ref b.SmallPx)),
            ("uCharLodPx1", Std140.At(ref b, ref b.CharLodPx1)), ("uCharLodPx2", Std140.At(ref b, ref b.CharLodPx2)),
            ("uPlayerFull", Std140.At(ref b, ref b.PlayerFull)),
        ];
        Std140.Pin(check, ShaderSource.Get("cx_cullblk.glsl"), "CxCull", UboSlots.Cull, Unsafe.SizeOf<CullBlock>(), at);
        // ...and Rust's copy, which is the one that fills the block, against this one member by member
        for (int i = 0; i < at.Length; i++)
            check.Expect(RustHost.cxrs_alloy_cull_abi((byte)(32 + i)) == (nuint)at[i].Offset,
                $"CxCull: cx_alloy puts {at[i].Name} at {RustHost.cxrs_alloy_cull_abi((byte)(32 + i))}, the mirror at {at[i].Offset}");
        check.Expect(RustHost.cxrs_alloy_cull_abi(3) == (nuint)Unsafe.SizeOf<CullBlock>()
                  && RustHost.cxrs_alloy_cull_abi(3) == (nuint)Unsafe.SizeOf<RustAlloyCullBlock>()
                  && RustHost.cxrs_alloy_cull_abi(0) == (nuint)Unsafe.SizeOf<RustAlloyCullArgs>()
                  && RustHost.cxrs_alloy_cull_abi(1) == (nuint)Unsafe.SizeOf<RustAlloyCullOut>()
                  && RustHost.cxrs_alloy_cull_abi(2) == (nuint)Unsafe.SizeOf<RustAlloyCullView>()
                  && RustHost.cxrs_alloy_cull_abi(4) == (nuint)Unsafe.SizeOf<RustAlloyCullStage>()
                  && RustHost.cxrs_alloy_cull_abi(5) == (nuint)Unsafe.SizeOf<RustAlloyCullData>(),
            "the colour cull's shared structs are the sizes cx_alloy declares");
        check.Expect(RustHost.cxrs_alloy_cull_abi(6) == (nuint)Std140.BlockBytes<CullBlock>()
                  && RustHost.cxrs_alloy_cull_abi(7) == (nuint)Unsafe.SizeOf<CullSrcRec>()
                  && RustHost.cxrs_alloy_cull_abi(8) == (nuint)Unsafe.SizeOf<Sphere>()
                  && RustHost.cxrs_alloy_cull_abi(9) == (nuint)Unsafe.SizeOf<CullBox>()
                  && RustHost.cxrs_alloy_cull_abi(10) == (nuint)(CullPass.CmdUints * sizeof(uint)),
            "cx_alloy sends the block, the records, the bounds and the boxes as wide as the stages read them");
        check.Expect(RustHost.cxrs_alloy_cull_abi(11) == UboSlots.Cull && RustHost.cxrs_alloy_cull_abi(12) == CullPass.BindSrc
                  && RustHost.cxrs_alloy_cull_abi(13) == CullPass.BindSphere && RustHost.cxrs_alloy_cull_abi(14) == CullPass.BindCmd
                  && RustHost.cxrs_alloy_cull_abi(15) == CullPass.BindOutSlot && RustHost.cxrs_alloy_cull_abi(16) == CullPass.BindCount
                  && RustHost.cxrs_alloy_cull_abi(17) == CullPass.BindKey && RustHost.cxrs_alloy_cull_abi(18) == CullPass.BindRej
                  && RustHost.cxrs_alloy_cull_abi(19) == CullPass.BindBox && RustHost.cxrs_alloy_cull_abi(20) == CullPass.PyramidUnit,
            "cx_alloy binds the block, the buffers and the pyramid on the slots the stages declare");
    }
}

/// <summary>
/// Alloy's own visibility (ADR 0017): a compute dispatch tests each draw's world bounding sphere against this
/// pass's frustum and, for the colour pass, a hi-Z pyramid; survivors compact into an indirect command buffer
/// with a per-batch count, submitted so no count comes back to the CPU. Standing down means the caller's
/// existing <c>BaseVertex</c> submission -- a cull that cannot run must never mean an empty world.
/// </summary>
internal static unsafe class CullPass
{
    /// <summary>SSBO bindings (<see cref="SsboSlots"/>), private to the dispatch except
    /// <see cref="AlloyRenderer.BindDrawIdx"/>, which the compacted slot buffer takes at DRAW time.</summary>
    internal const uint BindSrc = SsboSlots.CullSrc, BindSphere = SsboSlots.CullSphere, BindCmd = SsboSlots.CullCmd,
                        BindOutSlot = SsboSlots.CullOut, BindCount = SsboSlots.CullCount, BindKey = SsboSlots.CullKey,
                        BindRej = SsboSlots.CullRej, BindBox = SsboSlots.CullBox;

    /// <summary>Uints per source record: index count, first index, base vertex, record slot, batch, the batch's
    /// output base, plus LOD1 (index count, first index) and LOD2 (index count, first index) so <see cref="CullCs"/>
    /// picks mesh detail on the GPU without per-frame CPU restaging.</summary>
    internal const int SrcUints = 10;

    /// <summary>HLOD chunk edge length in world metres (4 tiles x 10m = 40m).</summary>
    internal const float HlodChunkSize = 40f;
    /// <summary>HLOD chunk-switch modes encoded in <see cref="CullBox.Min"/>'s W lane.</summary>
    internal const int HlodNone = 0, HlodMember = 1, HlodProxy = 2;
    /// <summary>Exact bitmask flags encoded in <see cref="CullBox.Max"/>'s W lane (shared with <c>cx_cull_c.glsl</c>
    /// and <c>cx_core::alloy::async_jobs</c>).</summary>
    internal const uint BoxFlagSmallProp = 1u, BoxFlagCharacter = 2u, BoxFlagPlayer = 4u;

    /// <summary>Encode a 4x4 tile chunk coordinate (<paramref name="cx"/>, <paramref name="cy"/> in [-128, 127]) and
    /// <paramref name="mode"/> (0 = none, 1 = member tile, 2 = merged chunk proxy) into a normal finite float32 in
    /// <c>[1.0, 1.03125)</c> (or <c>0f</c> for mode 0) so IEEE NaN/subnormal can never occur.</summary>
    internal static float EncodeHlod(int cx, int cy, int mode)
        => RustHost.P19TailsCullEncodeHlod(cx, cy, mode);

    /// <summary>Decode an HLOD tag previously produced by <see cref="EncodeHlod"/>.</summary>
    internal static void DecodeHlod(float w, out int cx, out int cy, out int mode)
        => RustHost.P19TailsCullDecodeHlod(w, out cx, out cy, out mode);
    /// <summary>Uints per <c>DrawElementsIndirectCommand</c>: count, instanceCount, firstIndex, baseVertex,
    /// baseInstance. Fixed by GL, and the stride the draw calls pass.</summary>
    internal const int CmdUints = 5;

    /// <summary>Do both compute stages stride the source list by <see cref="SrcUints"/>? The stride is a
    /// layout shared with GLSL, so the shader text is what says whether the two halves still agree -- a drift
    /// reads every draw out of its neighbour's record, silently.</summary>
    internal static bool SourceStrideSafe()
        => CullCs.Contains($"uint b = i * {SrcUints}u;")
        && SortCs.Contains($"uint b = i * {SrcUints}u;")
        && SortCs.Contains($"uSrc[j * {SrcUints}u + 4u] != batch")
        && SortCs.Contains("uCmd[c + 1u] = dropped ? 0u : 1u;");

    /// <summary>Compute workgroup size; the dispatch is 1D over draws.</summary>
    internal const int GroupSize = 64;

    /// <summary>The dispatch phases, and the <see cref="PhaseCount"/> output sets they fill. Each holds its own
    /// verdicts: <see cref="PhaseRetest"/> is the prepass's second phase, because an indirect-count draw takes a
    /// CPU byte offset for the start and phase one's count never comes back to say where its survivors end, and
    /// <see cref="PhaseMirror"/> is the planar mirror's, recorded after the colour pass has drawn.</summary>
    internal const int PhasePrepass = 0, PhaseColour = 1, PhaseRetest = 2, PhaseMirror = 3, PhaseCount = 4;
    /// <summary>The shader's <c>uRej</c> mode per phase: the colour phase ignores the verdict buffer, phase
    /// one WRITES it, phase two READS it and tests only the marked draws.</summary>
    internal const int RejOff = 0, RejWrite = 1, RejRead = 2;

    /// <summary>Run the prepass's second phase (<c>/alloy retest</c>). Off = phase one tests the frustum
    /// alone, which is the before half of the measurement.</summary>
    internal static bool Retest => Renderer.Retest.V;
    internal const bool DefRetest = true;

    /// <summary>Live dial behind <c>/alloy cull</c>, three-state rather than two because culling is the one
    /// system whose bug is invisible geometry. <b>0</b> stands the whole pass down -- every owned part drawn
    /// every frame, with no cull anywhere, slow and correct, which is what makes it the A/B for "is the cull
    /// eating this?"; <b>1</b> is the frustum test alone; <b>2</b> adds the hi-Z occlusion test.</summary>
    internal static int Mode => Renderer.Cull.V;
    internal const int ModeOff = 0, ModeHiZ = 2;

    /// <summary>LOD selection, in pixels: a draw whose bounding sphere projects to a screen radius smaller
    /// than this is dropped by the same dispatch that culls it. 0 disables it and <c>/alloy cull 0</c> stands
    /// it down with everything else, because it IS the cull shader. No tile exemption -- the hole it can
    /// leave is by construction under <see cref="LodPx"/> pixels wide.</summary>
    internal static float LodPx => Renderer.Lod.V;

    /// <summary>Drop geometry the fog has already painted over: a fragment past
    /// <see cref="SceneFog.OpaqueDistance"/> is EXACTLY the fully-fogged colour. Opaque is not enough, though
    /// -- what is behind it must be that colour too -- so the test is two conditions a frustum plane cannot
    /// express: past that distance AND entirely below the eye, where a downward ray never reaches the sky. Under the
    /// volumetric fog the sky behind a draw takes the same air as the draw, so the test is the distance alone, grown
    /// by how much the bank has thinned at the draw's top (<see cref="SceneFog.CullBankInputs"/>).</summary>
    internal static bool FogCull => SceneFog.Cull;

    /// <summary>The extent of the staged sphere CENTRES, and the eye they were culled against. A diagnostic
    /// with one job: the bounds come from <c>PartTriMesh</c>'s bbox, which is world-space for a world-space
    /// part and object-space for a matrix-class one, and that reading has never been verified for TILES. If
    /// it is wrong for them every tile's sphere collapses toward one point, and this line says so.</summary>
    internal static float SpreadX, SpreadY, SpreadZ, SpreadMaxR;
    /// <summary>The diagnostic above, measured by the staging walk that already touches every one of these
    /// spheres.</summary>
    internal static void SetSpread(float x, float y, float z, float maxR)
    { SpreadX = x; SpreadY = y; SpreadZ = z; SpreadMaxR = maxR; }

    /// <summary>The texture unit the hi-Z pyramid is bound on.</summary>
    internal const uint PyramidUnit = TextureSlots.HiZ;

    /// <summary>The six frustum planes of a row-major <c>view*proj</c>, Gribb-Hartmann, normalised so the
    /// plane distance is in world units and the sphere test is a plain compare. Row-major here means the
    /// combination is <c>clip = v * VP</c>, so the planes come off the COLUMNS. <paramref name="eye"/> is the
    /// eye the caller's vp was built from: a mirrored subframe measuring from the wrong camera is the bug.</summary>
    internal static void Planes(in Matrix4x4 m, Span<CullPlane> p, Vector3 eye)
        => RustHost.P19TailsCullExtractPlanes(in m, MemoryMarshal.Cast<CullPlane, float>(p));

    /// <summary>Headless check of the two pieces that are arithmetic rather than GL: the plane extraction
    /// and the compacted list itself, against the CPU-staged one the <c>BaseVertex</c> path would submit.
    /// Both fail silently in the worst possible way -- a wrong plane culls the world, a wrong compaction
    /// draws a neighbour's geometry -- and neither needs a context.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        // A right-handed look-down-(-Z) camera in the row-vector convention the renderer uses.
        Matrix4x4 view = Matrix4x4.CreateLookAt(new Vector3(0, 0, 0), new Vector3(0, 0, -10), Vector3.UnitY);
        Matrix4x4 proj = Matrix4x4.CreatePerspectiveFieldOfView(1.0f, 1.0f, 1f, 100f);
        Matrix4x4 vp = view * proj;
        CullPlane[] planes = new CullPlane[6];
        Planes(in vp, planes, Vector3.Zero);
        bool Inside(Vector3 pt, float r)
        {
            for (int i = 0; i < 6; i++)
                if (planes[i].SignedDistance(pt) < -r) return false;
            return true;
        }
        check.Expect(Inside(new Vector3(0, 0, -10), 1f), "a point straight ahead is inside the frustum");
        check.Expect(!Inside(new Vector3(0, 0, 10), 1f), "a point BEHIND the camera is outside it");
        check.Expect(!Inside(new Vector3(0, 0, -500), 1f), "a point past the far plane is outside it");
        check.Expect(!Inside(new Vector3(200, 0, -10), 1f), "a point far off to the side is outside it");
        check.Expect(Inside(new Vector3(200, 0, -10), 400f), "...and is back inside once its radius reaches the camera");

        // #341: and the fog does NOT touch these planes any more -- the test is the dispatch's, because it
        // needs the sphere's height. A fog that came back to the frustum would cull a skyline again.
        bool fogWas = FrameInputs.FogOn; float endWas = FrameInputs.FogEnd;
        FrameInputs.FogOn = true; FrameInputs.FogEnd = 50f;
        Planes(in vp, planes, Vector3.Zero);
        check.Expect(Inside(new Vector3(0, 0, -60), 1f), "fog does not slide a frustum plane: a point past the fog end survives it");
        FrameInputs.FogOn = fogWas; FrameInputs.FogEnd = endWas;
        Planes(in vp, planes, Vector3.Zero);
        check.Expect(!Inside(new Vector3(0, 0, -500), 1f), "fog off: the far plane is the engine's again");

        // The pack, against what the shader reads out of it. Not a GL call in sight: this is a memory layout
        // shared with GLSL, and every field landing one slot over is a draw reading its neighbour's range.
        CullSrcRec* recs = stackalloc CullSrcRec[2];
        uint* src = (uint*)recs;
        check.Expect(sizeof(CullSrcRec) == 10 * sizeof(uint) && sizeof(CullSrcRec) == SrcUints * sizeof(uint),
                     "the staged record is ten words, the stride both compute stages read");
        check.Expect(sizeof(CullBox) == 8 * sizeof(float), "CullBox is two vec4s (32 bytes, std430-tight)");
        Pack(ref recs[0], 30, 200, 7, 11, 0, 0, 18, 600, 9, 1000);
        Pack(ref recs[1], 60, 400, 9, 13, 0, 0);
        check.Expect(src[0] == 30 && src[1] == 100 && src[2] == 7 && src[3] == 11 && src[4] == 0 && src[5] == 0
                  && src[6] == 18 && src[7] == 300 && src[8] == 9 && src[9] == 500,
          "draw 0 packs count/firstIndex/baseVertex/slot/batch/start + LOD1/LOD2 runs in that order");
        check.Expect(src[SrcUints + 1] == 200 && src[SrcUints + 6] == 0 && src[SrcUints + 8] == 0,
          "...and the byte offset becomes an ELEMENT index (two-byte indices), defaulting absent LODs to zero");
        check.Expect(SourceStrideSafe(), "the cull and sort stages stride the source list by SrcUints");

        // HLOD chunk-switch tag round-trip: always normal finite float in [1.0, 1.03125), exact across signed coords.
        DecodeHlod(EncodeHlod(5, -3, HlodNone), out int h0x, out int h0y, out int h0m);
        bool hlodOk = EncodeHlod(5, -3, HlodNone) == 0f && h0m == 0 && h0x == 0 && h0y == 0;
        ReadOnlySpan<(int cx, int cy, int mode)> hlodCases =
            [(0, 0, HlodMember), (0, 0, HlodProxy), (-128, 127, HlodMember), (127, -128, HlodProxy), (-5, 19, HlodMember), (-5, 19, HlodProxy)];
        foreach ((int cx, int cy, int hm) in hlodCases)
        {
            float w = EncodeHlod(cx, cy, hm);
            DecodeHlod(w, out int dx, out int dy, out int dm);
            hlodOk &= float.IsFinite(w) && w >= 1f && w < 1.03125f && dx == cx && dy == cy && dm == hm;
        }
        check.Expect(hlodOk, "EncodeHlod/DecodeHlod round-trips signed chunk coords and modes as finite floats");

        CullBlock.Pin(check);
        CheckResolveDrawLod(check);
        check.Ok &= Parity(log, vp, planes);
        log.Info(check.Ok ? "CullPass.SelfCheck: passed" : "CullPass.SelfCheck: FAILED -- see above");
    }

    /// <summary>Off-device parity check for <see cref="CullPassVk.ResolveDrawLod"/>: matches <c>cx_cull_c.glsl</c>
    /// across LOD0/1/2, absent-LOD2 fallback, sorted-batch LOD0 preservation, <c>NeverCull</c> exemption, and cull-off.</summary>
    private static void CheckResolveDrawLod(Checker check)
    {
        var blk = new CullBlock
        {
            CompactBelow = 1, NoSortFrom = 2, NoSortTo = 3, SortEnd = 3,
            LodScale = 540f, LodPx1 = 100f, LodPx2 = 40f,
            Eye = new Vector4(0f, 0f, 0f, 0f),
        };
        CullSrcRec full = default, noLod2 = default, sorted = default, oit = default;
        Pack(ref full, 100, 20, 7, 0, 0, 0, 50, 400, 20, 600);
        Pack(ref noLod2, 100, 20, 8, 1, 0, 0, 50, 400, 0, 0);
        Pack(ref sorted, 100, 20, 9, 2, 1, 0, 50, 400, 20, 600);
        Pack(ref oit, 100, 20, 10, 3, 2, 0, 50, 400, 20, 600);
        var near = new Sphere { Center = new Vector3(0f, 0f, -5f), Radius = 1f };    // px = 216 -> LOD0
        var mid = new Sphere { Center = new Vector3(0f, 0f, -15f), Radius = 1f };    // px = 72  -> LOD1
        var far = new Sphere { Center = new Vector3(0f, 0f, -40f), Radius = 1f };    // px = 27  -> LOD2
        var exempt = new Sphere { Center = new Vector3(0f, 0f, -40f), Radius = 1e30f };

        CullPassVk.ResolveDrawLod(in blk, in full, in near, ran: true, out int c0, out int f0, out int b0);
        CullPassVk.ResolveDrawLod(in blk, in full, in mid, ran: true, out int c1, out int f1, out int b1);
        CullPassVk.ResolveDrawLod(in blk, in full, in far, ran: true, out int c2, out int f2, out int b2);
        CullPassVk.ResolveDrawLod(in blk, in noLod2, in far, ran: true, out int cf, out int ff, out int bf);
        CullPassVk.ResolveDrawLod(in blk, in sorted, in far, ran: true, out int cs, out int fs, out int bs);
        CullPassVk.ResolveDrawLod(in blk, in oit, in far, ran: true, out int co, out int fo, out int bo);
        CullPassVk.ResolveDrawLod(in blk, in full, in exempt, ran: true, out int ce, out int fe, out int be);
        CullPassVk.ResolveDrawLod(in blk, in full, in far, ran: false, out int cr, out int fr, out int br);

        check.Expect(c0 == 100 && f0 == 10 && b0 == 7, "ResolveDrawLod keeps LOD0 when px >= LodPx1");
        check.Expect(c1 == 50 && f1 == 200 && b1 == 7, "ResolveDrawLod selects LOD1 when LodPx2 <= px < LodPx1");
        check.Expect(c2 == 20 && f2 == 300 && b2 == 7, "ResolveDrawLod selects LOD2 when px < LodPx2");
        check.Expect(cf == 50 && ff == 200 && bf == 8, "ResolveDrawLod falls back to LOD1 when LOD2 is absent");
        check.Expect(cs == 100 && fs == 10 && bs == 9, "ResolveDrawLod keeps LOD0 for sorted blended batches (cx_cullsort_c)");
        check.Expect(co == 20 && fo == 300 && bo == 10, "ResolveDrawLod selects GPU LOD for order-independent OIT batches");
        check.Expect(ce == 100 && fe == 10 && be == 7, "ResolveDrawLod keeps LOD0 for NeverCull-exempt spheres (skinned/dangly)");
        check.Expect(cr == 100 && fr == 10 && br == 7, "ResolveDrawLod keeps LOD0 when CullPassVk did not run");

        // Given a draw whose two levels are leaf-card levels (a gain above each count)
        // When it stands where a simplified mesh takes its near and its far level
        // Then it is whole at both, and takes its levels by distance alone, as a sphere of MeshLod.LeafRadius would
        CullSrcRec leaf = default;
        Pack(ref leaf, 100, 20, 11, 4, 0, 0, 50, 400, 20, 600, 144, 168);
        var leafNear = new Sphere { Center = new Vector3(0f, 0f, -150f), Radius = 30f };   // as 12.5 m: px = 90 -> LOD1
        var leafFar = new Sphere { Center = new Vector3(0f, 0f, -400f), Radius = 0.1f };   // as 12.5 m: px = 34 -> LOD2
        CullPassVk.ResolveDrawLod(in blk, in leaf, in far, ran: true, out int lc0, out int lf0, out _);
        CullPassVk.ResolveDrawLod(in blk, in leaf, in leafNear, ran: true, out int lc1, out int lf1, out _);
        CullPassVk.ResolveDrawLod(in blk, in leaf, in leafFar, ran: true, out int lc2, out int lf2, out _);
        check.Expect(leaf.IndexCount1 == (50u | 144u << LodGainShift) && leaf.IndexCount2 == (20u | 168u << LodGainShift),
                     "a leaf-card level's gain does not ride above its count");
        check.Expect(lc0 == 100 && lf0 == 10, "a leaf-card level is picked by its part's size");
        check.Expect(lc1 == 50 && lf1 == 200 && lc2 == 20 && lf2 == 300, "a leaf-card level's count is not read under its gain");

        // Character and player LOD overrides via CullBox.Max.W tag bits.
        CullBlock charBlk = blk;
        charBlk.CharLodPx1 = 50f;
        charBlk.CharLodPx2 = 20f;
        charBlk.PlayerFull = 1;
        var charBox = new CullBox { Max = new Vector4(0f, 0f, 0f, BoxFlagCharacter) };
        var playerBox = new CullBox { Max = new Vector4(0f, 0f, 0f, BoxFlagCharacter | BoxFlagPlayer) };
        // mid: px=72 (world LOD1, char LOD0); far: px=27 (world LOD2, char LOD1, player LOD0)
        CullPassVk.ResolveDrawLod(in charBlk, in full, in mid, in charBox, ran: true, out int cmc, out int cmf, out _);
        CullPassVk.ResolveDrawLod(in charBlk, in full, in far, in charBox, ran: true, out int cfc, out int cff, out _);
        CullPassVk.ResolveDrawLod(in charBlk, in full, in far, in playerBox, ran: true, out int pfc, out int pff, out _);
        check.Expect(cmc == 100 && cmf == 10 && cfc == 50 && cff == 200,
                     "ResolveDrawLod applies character thresholds when BoxFlagCharacter is set");
        check.Expect(pfc == 100 && pff == 10,
                     "ResolveDrawLod keeps player parts at LOD0 when PlayerFull is set");
        charBlk.PlayerFull = 0;
        CullPassVk.ResolveDrawLod(in charBlk, in full, in far, in playerBox, ran: true, out int pf0c, out int pf0f, out _);
        check.Expect(pf0c == 50 && pf0f == 200,
                     "ResolveDrawLod applies character thresholds to player when PlayerFull is 0");
        charBlk.CharLodPx1 = 0f;
        CullPassVk.ResolveDrawLod(in charBlk, in full, in far, in charBox, ran: true, out int cofc, out int coff, out _);
        check.Expect(cofc == 100 && coff == 10,
                     "ResolveDrawLod keeps characters at LOD0 when CharLodPx1 is 0");
    }

    /// <summary>One draw's source record, written where the batch walk already writes the same draw's
    /// count/offset/base. The one place the layout <see cref="CullCs"/> reads back is spelled out.</summary>
    internal const int LodGainShift = 24;
    internal const uint LodCountMask = (1u << LodGainShift) - 1u;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static void Pack(ref CullSrcRec r, int idxCount, nint byteOff, int baseVertex, int slot,
                             int batch, int batchStart,
                             int idxCount1 = 0, nint byteOff1 = 0, int idxCount2 = 0, nint byteOff2 = 0,
                             byte gain1 = 0, byte gain2 = 0)
    {
        r.IndexCount = (uint)idxCount;
        // The indirect command's firstIndex is in ELEMENTS; two-byte indices, so the halving is exact.
        r.FirstIndex = (uint)((long)byteOff >> 1);
        r.BaseVertex = (uint)baseVertex;
        r.Slot = (uint)slot;
        r.Batch = (uint)batch;
        r.OutBase = (uint)batchStart;
        // a leaf-card level's gain rides above its count (LodCountMask): the cull hands it to the draw as baseInstance
        r.IndexCount1 = (uint)idxCount1 & LodCountMask | (uint)gain1 << LodGainShift;
        r.FirstIndex1 = (uint)((long)byteOff1 >> 1);
        r.IndexCount2 = (uint)idxCount2 & LodCountMask | (uint)gain2 << LodGainShift;
        r.FirstIndex2 = (uint)((long)byteOff2 >> 1);
    }

    /// <summary>Does the compute-produced draw list agree with the CPU-staged one? A line-by-line port of
    /// <see cref="CullCs"/>'s <c>main</c>, run one invocation at a time -- which is what a sequential
    /// <c>atomicAdd</c> is. Two standards: a COMPACTING batch is asserted as a SET (the atomic's order is not
    /// deterministic on hardware), an ORDERED one as a SEQUENCE, which is the whole point of one.</summary>
    private static bool Parity(ExtenderLog log, Matrix4x4 vp, CullPlane[] planes)
    {
        var check = new Checker(log, "CullPass.ParitySelfCheck");

        // Three batches, all inside the frustum the caller built: straight ahead at 10 units. Batch 2 is
        // the SORTED one -- #290's half, where the back-to-front order is produced rather than inherited.
        const int drawN = 10, groups = 3, compactBelow = 2;
        int* gStart = stackalloc int[groups] { 0, 3, 6 };
        int* gLen = stackalloc int[groups] { 3, 3, 4 };
        CullSrcRec* src = stackalloc CullSrcRec[drawN];
        SphereRec* sph = stackalloc SphereRec[drawN];
        float* key = stackalloc float[drawN];
        var eye = Vector3.Zero;
        int n = 0;
        for (int g = 0; g < groups; g++)
            for (int d = 0; d < gLen[g]; d++, n++)
            {
                Pack(ref src[n], 30 + n, 2 * n, n, n, g, gStart[g]);
                sph[n] = new SphereRec { Centre = new Vector3(0f, 0f, -10f), Radius = 1f };
            }
        // ...and the three populations a cull has to get right: outside the frustum, exempt, sub-pixel.
        sph[1].Centre.X = 500f;                                   // draw 1: far off to the side
        sph[4].Radius = AlloyRenderer.NeverCull;                // draw 4: unknown bounds, never culled
        sph[5].Radius = 0.001f;                                 // draw 5: a speck, for the LOD test
        // The sorted batch: near, far, equally far (the tie), and one the frustum drops.
        sph[6].Centre.Z = -10f;
        sph[7].Centre.Z = -30f;
        sph[8].Centre.Z = -30f;
        sph[9].Centre.X = 500f;

        DrawCmdRec* cmd = stackalloc DrawCmdRec[drawN];
        int* outSlot = stackalloc int[drawN];
        uint* cnt = stackalloc uint[groups];

        // Everything visible: the compaction must reproduce the staged list exactly, batch for batch.
        Emulate(src, sph, drawN, groups, planes, vp, 0f, 0f, compactBelow, eye, key, cmd, outSlot, cnt);
        check.Expect(cnt[0] == 2 && cnt[1] == 3, "only the out-of-frustum draw is dropped when nothing else can be");
        check.Expect(Agrees(src, drawN, groups, gStart, cmd, outSlot, cnt, log),
          "the compacted list agrees with the CPU-staged one draw for draw");

        // #290 (AC1 + AC5), the sorted half. Not "the same set": the submitted order has to BE the
        // back-to-front one, produced from keys the dispatch measured, with the culled draw compacted out.
        check.Expect(cnt[2] == 3, "the sorted batch's count is its survivors, not its staged length");
        check.Expect(outSlot[6] == 7 && outSlot[7] == 8 && outSlot[8] == 6,
          "the sorted batch submits farthest first, and an exact tie keeps the lower staged index");
        check.Expect(Sorted(sph, outSlot, gStart[2], (int)cnt[2], eye, log),
          "...which is to say every neighbour in it is no nearer than the one before");
        check.Expect(Agrees(src, drawN, groups, gStart, cmd, outSlot, cnt, log),
          "...and each of its commands is its own staged draw's range");
        // CX-329: the region is DENSE past the survivors -- the dropped draw takes the slot behind them as a
        // zero-instance command, which is what lets a run of batches submit as one indirect call. Hand
        // counted: batch 2 stages draws 6..9, draw 9 is the one off the frustum, so slot 9 is its padding.
        check.Expect(cmd[9].InstanceCount == 0u && cmd[9].Count == src[9].IndexCount
                     && cmd[9].FirstIndex == src[9].FirstIndex && cmd[9].BaseVertex == src[9].BaseVertex,
          "a dropped sorted draw pads its batch's region with a zero-instance command, not a hole");
        check.Expect(cmd[6].InstanceCount == 1u && cmd[7].InstanceCount == 1u && cmd[8].InstanceCount == 1u,
          "...behind the survivors, which keep the front of the region and draw one instance each");
        // A rank is order-independent by construction; this is what pins that it really is.
        Emulate(src, sph, drawN, groups, planes, vp, 0f, 0f, compactBelow, eye, key, cmd, outSlot, cnt,
                scramble: true);
        check.Expect(cnt[2] == 3 && outSlot[6] == 7 && outSlot[7] == 8 && outSlot[8] == 6,
          "the sort is the same when the atomic hands its draws out backwards");

        // LOD: a speck goes, an exempt record stays, and the ordinary draws are untouched. uLodScale is
        // proj.M22 * viewportH / 2 -- 1.0 * 1080 / 2 for the caller's 90-degree projection.
        Emulate(src, sph, drawN, groups, planes, vp, 1f, 540f, compactBelow, eye, key, cmd, outSlot, cnt);
        check.Expect(cnt[1] == 2 && outSlot[gStart[1]] == 3 && outSlot[gStart[1] + 1] == 4,
          "a sub-pixel draw is LOD-culled and the ones that are not are the ones that survive");
        check.Expect(Agrees(src, drawN, groups, gStart, cmd, outSlot, cnt, log),
          "...and what survives it is still the staged record, field for field");
        Emulate(src, sph, drawN, groups, planes, vp, 1f, 0f, compactBelow, eye, key, cmd, outSlot, cnt);
        check.Expect(cnt[1] == 3, "a pass with no perspective scale runs no LOD test rather than culling everything");
        Emulate(src, sph, drawN, groups, planes, vp, 1e6f, 540f, compactBelow, eye, key, cmd, outSlot, cnt);
        check.Expect(cnt[1] == 1 && outSlot[gStart[1]] == 4,
          "an absurd LOD threshold still cannot touch a NeverCull record");
        check.Expect(cnt[2] == 3, "...nor anything in a SORTED batch, which runs no LOD test at all");

        // #489: the two prepass phases. A stale pyramid says draws 0, 2 and 6 are hidden -- 2 wrongly, and
        // 6 is in the SORTED batch, which phase one must not test. Phase one draws the rest and marks
        // exactly the hi-Z rejects; the fresh pyramid then admits 2, and phase two draws it and nothing else.
        bool* occ = stackalloc bool[drawN];
        uint* rej = stackalloc uint[drawN];
        DrawCmdRec* cmd2 = stackalloc DrawCmdRec[drawN];
        int* out2 = stackalloc int[drawN];
        uint* cnt2 = stackalloc uint[groups];
        occ[0] = true; occ[2] = true; occ[6] = true;
        Emulate(src, sph, drawN, groups, planes, vp, 0f, 0f, compactBelow, eye, key, cmd, outSlot, cnt,
                rejMode: RejWrite, rej: rej, occ: occ);
        check.Expect(cnt[0] == 0 && cnt[1] == 3, "phase one draws what the stale pyramid and the frustum admit");
        check.Expect(rej[0] == 1 && rej[2] == 1 && rej[1] == 0 && rej[3] == 0 && rej[4] == 0 && rej[5] == 0,
          "phase one marks the stale hi-Z rejects and NOT the frustum's");
        check.Expect(rej[6] == 0 && cnt[2] == 3, "a sorted draw is never hi-Z tested in phase one, so it is never marked");
        occ[2] = false;
        Emulate(src, sph, drawN, groups, planes, vp, 0f, 0f, compactBelow, eye, key, cmd2, out2, cnt2,
                rejMode: RejRead, rej: rej, occ: occ);
        check.Expect(cnt2[0] == 1 && out2[0] == 2, "phase two draws exactly the draw the stale pyramid wrongly rejected");
        check.Expect(cnt2[1] == 0 && cnt2[2] == 0, "...and nothing phase one already drew, nor any sorted draw");
        check.Expect(Agrees(src, drawN, groups, gStart, cmd2, out2, cnt2, log), "...as its own staged record");
        // The property the ticket promises: phase one plus phase two IS the fresh-pyramid list.
        Emulate(src, sph, drawN, groups, planes, vp, 0f, 0f, compactBelow, eye, key, cmd, outSlot, cnt, occ: occ);
        check.Expect(cnt[0] == 1 && outSlot[0] == 2 && cnt[1] == 3,
          "the union of the two phases is what a same-frame test against the fresh pyramid draws");
        // A stale rejection the fresh pyramid confirms stays out, but a frustum reject is never re-tested.
        occ[0] = true; rej[1] = 1;   // a forged mark on the off-frustum draw
        Emulate(src, sph, drawN, groups, planes, vp, 0f, 0f, compactBelow, eye, key, cmd2, out2, cnt2,
                rejMode: RejRead, rej: rej, occ: occ);
        check.Expect(cnt2[0] == 1 && out2[0] == 2, "phase two still applies the frustum, and a confirmed occlusion stays culled");

        // OIT non-sorted compaction (noSortFrom..noSortTo) and water/additive tail (>= sortEnd): batch 2 skips sort
        // and compacts directly while keeping its sub-pixel/prepass blended protections.
        Emulate(src, sph, drawN, groups, planes, vp, 0f, 0f, compactBelow, eye, key, cmd, outSlot, cnt,
                noSortFrom: 2, noSortTo: 3, sortEnd: groups);
        check.Expect(cnt[2] == 3 && outSlot[6] == 6 && outSlot[7] == 7 && outSlot[8] == 8
                  && cmd[6].InstanceCount == 1u && cmd[7].InstanceCount == 1u && cmd[8].InstanceCount == 1u,
          "an OIT non-sorted batch compacts directly without rank-sorting");
        Emulate(src, sph, drawN, groups, planes, vp, 0f, 0f, compactBelow, eye, key, cmd, outSlot, cnt,
                noSortFrom: 0, noSortTo: 0, sortEnd: 2);
        check.Expect(cnt[2] == 3 && outSlot[6] == 6 && outSlot[7] == 7 && outSlot[8] == 8,
          "batches at or above sortEnd (water/additive) also compact directly without rank-sorting");

        // GPU mesh LOD selection + small-prop culling + HLOD chunk-switch parity.
        CullBox* boxes = stackalloc CullBox[drawN];
        for (int k = 0; k < drawN; k++) boxes[k] = default;
        CullSrcRec* lodSrc = stackalloc CullSrcRec[drawN];
        for (int k = 0; k < drawN; k++) lodSrc[k] = src[k];
        // Draw 0: near (z=-10, r=1 -> px=108 >= 100 -> LOD0); Draw 2: far (z=-30, r=1 -> px=36 < 40 -> LOD2);
        // Draw 3: mid (z=-15, r=1 -> px=72 in [40,100) -> LOD1).
        Pack(ref lodSrc[0], 30, 0, 0, 0, 0, gStart[0], 18, 200, 9, 400);
        Pack(ref lodSrc[2], 32, 4, 2, 2, 0, gStart[0], 20, 220, 10, 440);
        Pack(ref lodSrc[3], 33, 6, 3, 3, 1, gStart[1], 21, 240, 11, 480);
        SphereRec* lodSph = stackalloc SphereRec[drawN];
        for (int k = 0; k < drawN; k++) lodSph[k] = sph[k];
        lodSph[2].Centre.Z = -30f;
        lodSph[3].Centre.Z = -15f;
        Emulate(lodSrc, lodSph, drawN, groups, planes, vp, 0f, 540f, compactBelow, eye, key, cmd, outSlot, cnt,
                box: boxes, lodPx1: 100f, lodPx2: 40f);
        check.Expect(cnt[0] == 2 && cmd[0].Count == 30u && cmd[0].FirstIndex == 0u
                  && cmd[1].Count == 10u && cmd[1].FirstIndex == 220u
                  && cmd[3].Count == 21u && cmd[3].FirstIndex == 120u,
          "GPU mesh LOD selects LOD0 near, LOD1 mid, and LOD2 far");

        // Small-prop culling: draw 5 (r=0.05 at z=-10 -> 2.7px) is culled only when marked small-prop (Max.W=1).
        lodSph[5].Radius = 0.05f;
        boxes[5].Max.W = 1f;
        Emulate(lodSrc, lodSph, drawN, groups, planes, vp, 0.5f, 540f, compactBelow, eye, key, cmd, outSlot, cnt,
                box: boxes, smallPx: 3.5f);
        check.Expect(cnt[1] == 2, "small-prop clutter under smallPx is culled even above general lodPx");
        boxes[5].Max.W = 0f;
        Emulate(lodSrc, lodSph, drawN, groups, planes, vp, 0.5f, 540f, compactBelow, eye, key, cmd, outSlot, cnt,
                box: boxes, smallPx: 3.5f);
        check.Expect(cnt[1] == 3, "...while an equal-size non-clutter draw survives");
        boxes[5].Max.W = BoxFlagCharacter;
        Emulate(lodSrc, lodSph, drawN, groups, planes, vp, 0.5f, 540f, compactBelow, eye, key, cmd, outSlot, cnt,
                box: boxes, smallPx: 3.5f);
        check.Expect(cnt[1] == 3, "...and a character-tagged draw is never small-prop culled");

        // Character & player mesh LOD overrides in Emulate parity path.
        // Draw 2 (z=-30, r=1 -> px=36): world=LOD2 (10), char (50/20)=LOD1 (20), player(full=1)=LOD0 (32).
        boxes[0].Max.W = 0f;
        boxes[2].Max.W = BoxFlagCharacter;
        boxes[3].Max.W = BoxFlagCharacter | BoxFlagPlayer;
        Emulate(lodSrc, lodSph, drawN, groups, planes, vp, 0f, 540f, compactBelow, eye, key, cmd, outSlot, cnt,
                box: boxes, lodPx1: 100f, lodPx2: 40f, charLodPx1: 50f, charLodPx2: 20f, playerFull: 1);
        check.Expect(cnt[0] == 2 && cmd[1].Count == 20u && cmd[1].FirstIndex == 110u
                  && cmd[3].Count == 33u && cmd[3].FirstIndex == 3u,
          "GPU mesh LOD uses character thresholds for NPCs and keeps player parts at LOD0");
        boxes[2].Max.W = 0f;
        boxes[3].Max.W = 0f;

        // HLOD chunk-switch: chunk (0,0) centre=(20,20) cd=28.3m < 60m keeps member & hides proxy;
        // chunk (2,0) centre=(100,20) cd=102m >= 60m hides member & keeps proxy; hlodDist=0 hides proxies.
        boxes[0].Min.W = EncodeHlod(0, 0, HlodMember);
        boxes[2].Min.W = EncodeHlod(0, 0, HlodProxy);
        boxes[3].Min.W = EncodeHlod(2, 0, HlodMember);
        boxes[5].Min.W = EncodeHlod(2, 0, HlodProxy);
        Emulate(lodSrc, lodSph, drawN, groups, planes, vp, 0f, 0f, compactBelow, eye, key, cmd, outSlot, cnt,
                box: boxes, hlodDist: 60f);
        check.Expect(cnt[0] == 1 && outSlot[0] == 0 && cnt[1] == 2 && outSlot[3] == 4 && outSlot[4] == 5,
          "HLOD switches cleanly from member to proxy at hlodDist with zero overlap and zero gap");
        Emulate(lodSrc, lodSph, drawN, groups, planes, vp, 0f, 0f, compactBelow, eye, key, cmd, outSlot, cnt,
                box: boxes, hlodDist: 0f);
        check.Expect(cnt[0] == 1 && outSlot[0] == 0 && cnt[1] == 2 && outSlot[3] == 3 && outSlot[4] == 4,
          "HLOD off (hlodDist <= 0) keeps members and hides all chunk proxies");
        return check.Ok;
    }

    /// <summary>The port. <c>i</c> is <c>gl_GlobalInvocationID.x</c> and the counter is the atomic; every
    /// other line is <see cref="CullCs"/>'s and <see cref="SortCs"/>'s, in order -- two loops because there
    /// are two dispatches, and the barrier between them is what the loop boundary stands for.
    /// <paramref name="scramble"/> runs the invocations backwards, which the sorted range must survive.</summary>
    private static void Emulate(CullSrcRec* src, SphereRec* sph, int drawN, int groups, CullPlane[] planes, Matrix4x4 vp,
                                float lodPx, float lodScale, int compactBelow, Vector3 eye, float* key,
                                DrawCmdRec* cmd, int* outSlot, uint* cnt, bool scramble = false,
                                int rejMode = 0, uint* rej = null, bool* occ = null,
                                CullBox* box = null, int noSortFrom = 0, int noSortTo = 0, int sortEnd = int.MaxValue,
                                float lodPx1 = 0f, float lodPx2 = 0f, float hlodDist = 0f, float smallPx = 0f,
                                float charLodPx1 = 0f, float charLodPx2 = 0f, int playerFull = 0)
    {
        if (sortEnd == int.MaxValue) sortEnd = groups;
        for (int g = 0; g < groups; g++) cnt[g] = 0;
        for (int q = 0; q < drawN; q++)
        {
            int i = scramble ? drawN - 1 - q : q;
            ref CullSrcRec b = ref src[i];
            uint batch = b.Batch;
            bool isBlended = batch >= (uint)compactBelow;
            bool needsSort = isBlended && batch < (uint)sortEnd
                             && !(batch >= (uint)noSortFrom && batch < (uint)noSortTo);
            if (rejMode == RejRead && (isBlended || rej[i] == 0u)) continue;
            int slot = (int)b.Slot;
            var c = sph[slot].Centre;
            float r = sph[slot].Radius;
            CullBox bx = box != null ? box[slot] : default;
            uint boxFlags = bx.Max.W > 0.5f ? (uint)(bx.Max.W + 0.5f) : 0u;
            bool isSmallProp = (boxFlags & BoxFlagSmallProp) != 0u;
            bool isCharacter = (boxFlags & BoxFlagCharacter) != 0u;
            bool isPlayer = (boxFlags & BoxFlagPlayer) != 0u;
            bool keep = true;
            bool hiz = false;
            uint hbits = BitConverter.SingleToUInt32Bits(bx.Min.W);
            uint hmode = (hbits >> 16) & 3u;
            if (keep && hmode != 0u)
            {
                if (hlodDist <= 0f)
                {
                    if (hmode == 2u) keep = false;
                }
                else
                {
                    float hcx = ((int)(hbits & 0xffu) - 128 + 0.5f) * HlodChunkSize;
                    float hcy = ((int)((hbits >> 8) & 0xffu) - 128 + 0.5f) * HlodChunkSize;
                    float cd = MathF.Sqrt((hcx - eye.X) * (hcx - eye.X) + (hcy - eye.Y) * (hcy - eye.Y));
                    if (hmode == 1u && cd >= hlodDist) keep = false;
                    if (hmode == 2u && cd < hlodDist) keep = false;
                }
            }
            var bLo = new Vector3(bx.Min.X, bx.Min.Y, bx.Min.Z);
            var bHi = new Vector3(bx.Max.X, bx.Max.Y, bx.Max.Z);
            bool hasBox = bLo.X <= bHi.X && bLo.Y <= bHi.Y && bLo.Z <= bHi.Z && (bLo != Vector3.Zero || bHi != Vector3.Zero);
            if (keep && r < 1e29f)
            {
                for (int p = 0; p < 6 && keep; p++)
                {
                    if (hasBox)
                    {
                        Vector3 n = planes[p].Normal;
                        var pv = new Vector3(n.X > 0f ? bHi.X : bLo.X, n.Y > 0f ? bHi.Y : bLo.Y, n.Z > 0f ? bHi.Z : bLo.Z);
                        keep = !(planes[p].SignedDistance(pv) < 0f);
                    }
                    else
                    {
                        keep = !(planes[p].SignedDistance(c) < -r);
                    }
                }
                if (keep && !isBlended && lodScale > 0f)
                {
                    float effLodPx = (isSmallProp && smallPx > 0f) ? MathF.Max(lodPx, smallPx) : lodPx;
                    if (effLodPx > 0f)
                    {
                        float w = Vector4.Transform(new Vector4(c, 1f), vp).W;
                        if (w > 0f && r * lodScale < effLodPx * w) keep = false;
                    }
                }
                // occ stands in for CxOccluded: the pyramid's verdict per slot, which has no CPU model.
                if (keep && occ != null && !(isBlended && rejMode == RejWrite) && occ[slot]) { keep = false; hiz = true; }
            }
            if (rejMode == RejWrite) rej[i] = hiz ? 1u : 0u;
            if (needsSort)
            {
                Vector3 d = c - eye;
                key[i] = keep ? Vector3.Dot(d, d) : -1f;
                if (keep) cnt[batch]++;
                continue;
            }
            if (!keep) continue;
            uint idxCnt = b.IndexCount, firstIdx = b.FirstIndex;
            bool skipLod = isPlayer && playerFull != 0;
            float effPx1 = skipLod ? 0f : (isCharacter ? charLodPx1 : lodPx1);
            float effPx2 = skipLod ? 0f : (isCharacter ? charLodPx2 : lodPx2);
            if (effPx1 > 0f && lodScale > 0f && r < 1e29f && (b.IndexCount1 != 0u || b.IndexCount2 != 0u))
            {
                float dist = Vector3.Distance(c, eye);
                if (dist > 0f)
                {
                    float px = 2f * r * lodScale / dist;
                    if (px < effPx2 && b.IndexCount2 != 0u) { idxCnt = b.IndexCount2; firstIdx = b.FirstIndex2; }
                    else if (px < effPx1 && b.IndexCount1 != 0u) { idxCnt = b.IndexCount1; firstIdx = b.FirstIndex1; }
                }
            }
            uint o = b.OutBase + cnt[batch]++;
            cmd[o] = new DrawCmdRec { Count = idxCnt, InstanceCount = 1u, FirstIndex = firstIdx, BaseVertex = b.BaseVertex };
            outSlot[o] = slot;
        }
        // ...and the second dispatch: the rank sort, which also pads.
        for (int q = 0; q < drawN; q++)
        {
            int i = scramble ? drawN - 1 - q : q;
            ref CullSrcRec b = ref src[i];
            uint batch = b.Batch;
            bool needsSort = batch >= (uint)compactBelow && batch < (uint)sortEnd
                             && !(batch >= (uint)noSortFrom && batch < (uint)noSortTo);
            if (!needsSort) continue;
            float k = key[i];
            uint bas = b.OutBase;
            bool dropped = k < 0f;
            uint rank = 0, live = 0, deadBefore = 0;
            for (uint j = bas; j < (uint)drawN; j++)
            {
                if (src[j].Batch != batch) break;
                float kj = key[j];
                if (kj < 0f) { if (j < (uint)i) deadBefore++; continue; }
                live++;
                if (j == (uint)i) continue;
                if (kj > k || (kj == k && j < (uint)i)) rank++;
            }
            uint o = dropped ? bas + live + deadBefore : bas + rank;
            cmd[o] = new DrawCmdRec { Count = b.IndexCount, InstanceCount = dropped ? 0u : 1u,
                                      FirstIndex = b.FirstIndex, BaseVertex = b.BaseVertex };
            outSlot[o] = (int)b.Slot;
        }
    }

    /// <summary>The submitted run really is back-to-front. Read off the SPHERES rather than the
    /// keys, so a key the emulator computed wrongly cannot agree with itself.</summary>
    private static bool Sorted(SphereRec* sph, int* outSlot, int start, int count, Vector3 eye, ExtenderLog log)
    {
        float prev = float.MaxValue;
        for (int o = start; o < start + count; o++)
        {
            Vector3 d = sph[outSlot[o]].Centre - eye;
            float k = Vector3.Dot(d, d);
            if (k > prev)
            { log.Info($"CullPass.ParitySelfCheck FAIL: output {o} is farther than the one before it"); return false; }
            prev = k;
        }
        return true;
    }

    /// <summary>Every survivor of <paramref name="cmd"/> is a staged draw of its own batch, once, with its
    /// own record slot -- and it landed inside that batch's output region. The two ways a compaction can be
    /// wrong that the draw call cannot survive: a draw written into someone else's region, and a command
    /// paired with the wrong record slot.</summary>
    private static bool Agrees(CullSrcRec* src, int drawN, int groups, int* gStart, DrawCmdRec* cmd,
                              int* outSlot, uint* cnt, ExtenderLog log)
    {
        bool ok = true;
        for (int g = 0; g < groups; g++)
            for (int o = gStart[g]; o < gStart[g] + (int)cnt[g]; o++)
            {
                int found = -1;
                for (int d = 0; d < drawN; d++)
                    if ((int)src[d].Slot == outSlot[o] && (int)src[d].Batch == g)
                        found = d;
                if (found < 0)
                { log.Info($"CullPass.ParitySelfCheck FAIL: output {o} names a slot batch {g} never staged"); ok = false; continue; }
                ref CullSrcRec b = ref src[found];
                ref DrawCmdRec k = ref cmd[o];
                if (k.Count != b.IndexCount || k.InstanceCount != 1u || k.FirstIndex != b.FirstIndex || k.BaseVertex != b.BaseVertex || k.BaseInstance != 0u)
                { log.Info($"CullPass.ParitySelfCheck FAIL: output {o}'s command is not its staged draw's range"); ok = false; }
            }
        return ok;
    }

    /// <summary>The cull itself. One thread per draw; a survivor appends into its batch's own region with an
    /// atomicAdd, so the compacted list keeps every batch's boundaries and only its interior order moves. A
    /// radius of infinity is "do not cull me" -- skinned, dangly, a displacing feature, a degenerate bbox.
    /// Unknown bounds mean visible, always: the failure mode of this pass is invisible geometry.</summary>
    internal static string CullCs => ShaderSource.Get("cx_cull_c.glsl");

    /// <summary>The back-to-front sort, as a RANK rather than a shuffle: a survivor counts how many
    /// survivors of its batch are FARTHER, that count is its offset from the batch's output base, and the
    /// tie-break is the STAGED index. A dropped draw pads behind them, zero-instance, zero-instance.
    /// ponytail: O(n^2) compares per batch across n threads; a bitonic sort drops in if it ever shows.</summary>
    internal static string SortCs => ShaderSource.Get("cx_cullsort_c.glsl");
}
