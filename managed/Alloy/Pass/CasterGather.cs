using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The <c>CxGather</c> block in the GLSL's own member order (<c>cx_gatherblk.glsl</c>). Rust fills it
/// (<c>cx_alloy::caster_gather::GatherBlock</c>); this mirror pins the GLSL and Rust's offsets to one layout. C#
/// sequential layout IS std140 here: every vec3 is followed by the float that fills its fourth lane, and the only
/// array is of vec4.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct GatherBlock
{
    public CullPlanes Planes;
    public Vector3 Focus;
    public float Reach;
    public Vector3 Dir;
    public float Along;
    public float LodR1, LodR2;
    public int DrawN, ViewN, Point, Cull, Set, Rx, Groups, SphN;

    /// <summary>The GLSL against this struct. A member moved in either file stages every term after it into its
    /// neighbour -- a wrong cull plane or another view's detail thresholds, with nothing in the log.</summary>
    internal static void Pin(Checker check)
    {
        var b = default(GatherBlock);
        (string Name, int Offset)[] at =
        [
            ("uPlanes", Std140.At(ref b, ref b.Planes)), ("uFocus", Std140.At(ref b, ref b.Focus)),
            ("uReach", Std140.At(ref b, ref b.Reach)), ("uDir", Std140.At(ref b, ref b.Dir)),
            ("uAlong", Std140.At(ref b, ref b.Along)), ("uLodR1", Std140.At(ref b, ref b.LodR1)),
            ("uLodR2", Std140.At(ref b, ref b.LodR2)), ("uDrawN", Std140.At(ref b, ref b.DrawN)),
            ("uViewN", Std140.At(ref b, ref b.ViewN)), ("uPoint", Std140.At(ref b, ref b.Point)),
            ("uCull", Std140.At(ref b, ref b.Cull)), ("uSet", Std140.At(ref b, ref b.Set)),
            ("uRx", Std140.At(ref b, ref b.Rx)), ("uGroups", Std140.At(ref b, ref b.Groups)),
            ("uSphN", Std140.At(ref b, ref b.SphN)),
        ];
        Std140.Pin(check, ShaderSource.Get("cx_gatherblk.glsl"), "CxGather", UboSlots.Gather, Unsafe.SizeOf<GatherBlock>(), at);
        // ...and Rust's copy, which is the one that fills the block, against this one member by member
        for (int i = 0; i < at.Length; i++)
            check.Expect(RustHost.cxrs_alloy_caster_gather_abi((byte)(16 + i)) == (nuint)at[i].Offset,
                $"CxGather: cx_alloy puts {at[i].Name} at {RustHost.cxrs_alloy_caster_gather_abi((byte)(16 + i))}, the mirror at {at[i].Offset}");
        check.Expect(RustHost.cxrs_alloy_caster_gather_abi(3) == (nuint)Unsafe.SizeOf<GatherBlock>()
                  && RustHost.cxrs_alloy_caster_gather_abi(0) == (nuint)Unsafe.SizeOf<RustAlloyGatherArgs>()
                  && RustHost.cxrs_alloy_caster_gather_abi(1) == (nuint)Unsafe.SizeOf<RustAlloyGatherOut>()
                  && RustHost.cxrs_alloy_caster_gather_abi(2) == (nuint)Unsafe.SizeOf<RustAlloyGatherView>(),
            "the caster cull's shared structs are the sizes cx_alloy declares");
        check.Expect(RustHost.cxrs_alloy_caster_gather_abi(4) == CasterGather.Rotation
                  && RustHost.cxrs_alloy_caster_gather_abi(5) == CasterGather.CmdBytes
                  && RustHost.cxrs_alloy_caster_gather_abi(6) == CasterGather.CountExtra,
            "cx_alloy rotates as many output pairs, writes commands as wide and counts as many tallies as the draws read");
        check.Expect(RustHost.cxrs_alloy_caster_gather_abi(8) == CasterGather.BindSrc
                  && RustHost.cxrs_alloy_caster_gather_abi(9) == CullPass.BindSphere
                  && RustHost.cxrs_alloy_caster_gather_abi(10) == CasterGather.BindCmd
                  && RustHost.cxrs_alloy_caster_gather_abi(11) == CasterGather.BindCount
                  && RustHost.cxrs_alloy_caster_gather_abi(12) == CasterGather.BindCast
                  && RustHost.cxrs_alloy_caster_gather_abi(13) == CasterGather.BindView
                  && RustHost.cxrs_alloy_caster_gather_abi(14) == UboSlots.Gather,
            "cx_alloy binds the caster cull's buffers where its two stages declare them");
        // the records Rust strides by: a source record, a view record, a sphere and a command
        check.Expect(Unsafe.SizeOf<CasterSrcRec>() == 44 && Unsafe.SizeOf<CasterViewRec>() == 128
                  && Unsafe.SizeOf<Sphere>() == 16 && Unsafe.SizeOf<DrawCmdRec>() == 20,
            "the caster cull's records are the strides cx_alloy::caster_gather reads them at");
    }
}

/// <summary>
/// Shadow caster selection in compute, in <see cref="CullPass"/>'s shape (ADR 0018): one staging pass per
/// FRAME, then per view a handful of uniforms, one dispatch that tests each caster and compacts the survivors
/// into an indirect command buffer, and one <c>glMultiDrawElementsIndirectCount</c> per batch -- no count ever
/// comes back to the CPU. The bounds are <see cref="CullPass"/>'s own spheres, so both culls test one set.
/// </summary>
internal static unsafe class CasterGather
{
    /// <summary>SSBO bindings private to this dispatch (<see cref="SsboSlots"/>), beside
    /// <see cref="CullPass.BindSphere"/>, which it also reads because the bounds are the colour cull's own.</summary>
    internal const uint BindSrc = SsboSlots.GatherSrc, BindCmd = SsboSlots.GatherCmd, BindCount = SsboSlots.GatherCount,
                        BindCast = SsboSlots.CastSphere;

    // CX-50: ...and the two COARSE runs of the same mesh, out of which every view picks one by its own texel
    // size. ONE record per caster whatever levels it has: the staging, its batch regions, the command buffer
    // and the thread count are all per caster, and a record per level would multiply every one of them --
    // four more words per record is the cheaper half of that trade. A level a mesh does not have is a zero
    // count, and the dispatch then bakes the finer run it does have, so a caster never bakes nothing.
    /// <summary>Uints per source record, and their order -- index count, first index, base vertex, OWNERSHIP
    /// slot (the sphere index, and the <c>baseInstance</c> the depth stages read <c>uDraw</c> through), batch,
    /// batch output base, the DYNAMIC flag (1 = a mover this frame, which the set filter tests), then count
    /// and first index at detail level 1 and at level 2. Otherwise <see cref="CullPass.SrcUints"/>'s layout.</summary>
    internal const int SrcUints = 11;
    /// <summary>The source word that carries the set flag -- the one word the standing staging rewrites
    /// per frame, so its index is a contract shared with <c>GatherCs</c>.</summary>
    internal const int SetFlagWord = 6;
    /// <summary>The coarse runs' words, a contract shared with both dispatches: count then first index,
    /// level 1 then level 2.</summary>
    internal const int Cnt1Word = 7, First1Word = 8, Cnt2Word = 9, First2Word = 10;

    /// <summary>Which half of the population a dispatch admits. <see cref="SetAll"/> = no filter (the
    /// sun, and the combined bake <c>/shadow split 0</c> restores); <see cref="SetStatic"/> = still casters
    /// only; <see cref="SetDynamic"/> = movers only. Applied BEFORE the cull and independent of
    /// <c>/shadow gather 0</c>, because the filter is what the two arrays' contents MEAN, not a cull.</summary>
    internal const int SetAll = 0, SetStatic = 1, SetDynamic = 2;
    /// <summary>Uints per <c>DrawElementsIndirectCommand</c>. Fixed by GL.</summary>
    internal const int CmdUints = 5, CmdBytes = CmdUints * 4;
    /// <summary>Count-buffer words past the per-batch counts: the receiver-cull tally, then triangles baked
    /// at each detail level. A shared contract with both dispatches, which index them off <c>uGroups</c>.</summary>
    internal const int CountExtra = 1 + MeshLod.Levels;
    /// <summary>Where one level's triangle tally sits in the count buffer -- past the per-batch counts and
    /// the receiver word. The one expression: both dispatches spell it and <see cref="Sample"/> reads it.</summary>
    internal static int TriWord(int groups, int level) => RustHost.P18PassLightCasterGatherTriWord(groups, level);
    /// <summary>Command/count buffer pairs rotated per VIEW, against a write-after-read: view K's indirect
    /// draws source their commands from one pair while view K+Rotation's dispatch rewrites it. Reusing a pair
    /// R views later leaves R-1 symmetric barriers standing between the last read and the rewrite, so 2 is the
    /// proven floor (pinned by <c>CasterPass.SelfCheck</c>) and 3 is that floor with one spare.</summary>
    internal const int Rotation = 3;

    /// <summary>Live dial behind <c>/shadow gather</c>: 1 = the dispatch culls, 0 = it admits every staged
    /// caster into every view, the same A/B pair <c>/alloy cull</c> spells for the colour path. The third
    /// bisect step is <c>shadow.mode=0</c>, which hands the whole shadow question back to the engine's
    /// stencil.</summary>
    internal static int Mode => Shadows.Gather.V ? 1 : 0;
    /// <summary>Live dial behind <c>/shadow receiver</c>: 1 = a view flagged as re-baked under this
    /// frame's camera also rejects casters whose shadow volume cannot reach the camera frustum; 0 = the
    /// light-cone tests alone. Inside <see cref="Mode"/>'s gate, so <c>/shadow gather 0</c> still disables
    /// everything. Its own dial because the bake A/B has to isolate this term from the cone cull.</summary>
    internal static int Receiver => Shadows.Receiver.V ? 1 : 0;
    /// <summary>This frame's receiver frustum, six planes as <c>ShadowMath.ReceiverPlanes</c> writes
    /// them (already pushed out by the camera epoch's slack). Filled by <c>CasterPass</c> once per frame.</summary>
    internal static readonly CullPlane[] Planes = new CullPlane[6];

    private static ExtenderLog? _log;
    /// <summary>Dispatches that ran over the dynamic source rather than the full staging -- against
    /// <see cref="Views"/> plus <see cref="LayerDispatches"/>, the period line's witness for S8.</summary>
    internal static long DynDispatches;

    /// <summary>Views dispatched, batches submitted, and the latent sample's tally (survivors and staged
    /// draws of one view per frame, three frames late) -- the gather's half of the caster pass's period
    /// line.</summary>
    internal static long Views, Batches, SampledKept, SampledStaged, Samples;
    /// <summary>S8: the same three over the samples whose dispatch ran on the DYNAMIC source. Kept apart
    /// because the two populations are two orders of magnitude apart -- averaging ~438 staged draws with ~37k
    /// gives a figure that describes neither.</summary>
    internal static long SampledKeptDyn, SampledStagedDyn, SamplesDyn, SampledRxDyn;
    /// <summary>Of the sampled view's staged draws, how many the receiver-frustum test rejected
    /// (the word after the per-batch counts, <c>uCnt[uGroups]</c>).</summary>
    internal static long SampledRx;
    /// <summary>Triangles the sampled views baked at each detail level, per view, over the period: the
    /// bake's answer to <c>MeshLod.Drew</c>. Levels 1 and 2 reading 0 in a dense outdoor area means every
    /// cascade is still baking full detail.</summary>
    internal static readonly long[] SampledTris = new long[MeshLod.Levels];
    /// <summary>Frames whose staged source matched the persistent buffer byte for byte, so nothing was
    /// uploaded -- the number that says the per-frame upload is really gone.</summary>
    internal static long UploadsSkipped, Uploads;

    internal static void Init(ExtenderLog log) => _log = log;

    internal const uint BindView = SsboSlots.ViewTbl;
    internal const int ViewShift = 18;
    /// <summary>Floats per view-table record, the shader's <c>CxView</c>: mat4 vp + (focus, reach) + (dir, along)
    /// + (receiver, point, set, layer) + (the two detail thresholds, two spare). std430 gives it no padding.</summary>
    internal const int ViewFloats = 32;

    /// <summary>The view table's GLSL declaration, shared by the layered dispatch and both layered depth
    /// stages -- <c>AlloyRenderer.DrawBufDecl</c>'s pattern, so the three cannot drift apart.</summary>
    internal static string ViewTblDecl => ShaderSource.Get("cx_viewtbl.glsl");

    /// <summary>Layered dispatches issued, and views they covered -- the period line's halves.</summary>
    internal static long LayerDispatches, LayerViews;

    private static readonly string Slope =
        CasterPass.FaceConeSlope.ToString("R", System.Globalization.CultureInfo.InvariantCulture);

    /// <summary>The cull (<c>cx_core::alloy::shader::stages::caster_cull</c>). One thread per staged draw; a survivor appends
    /// into its batch's own output region.</summary>
    internal static string GatherCs => SlotPrograms.Text(RustHost.PassCasterGather, RustHost.GatherSlotView).Cs;

    /// <summary>The layered cull: <see cref="GatherCs"/>'s tests with the view's parameters read out of the view table, and one
    /// thread per (draw, view) pair.</summary>
    internal static string LayerCs => SlotPrograms.Text(RustHost.PassCasterGather, RustHost.GatherSlotLayer).Cs;

    /// <summary>Where the view record keeps its first detail threshold, in bytes, measured off the record itself.</summary>
    private static long ViewLodAt()
    {
        CasterViewRec v = default;
        return (byte*)&v.LodR1 - (byte*)&v;
    }

    /// <summary>What <c>CasterPass.SelfCheck</c> pins about the layered dispatch, on <see cref="SourceSafe"/>'s
    /// argument: every term whose silent drift deletes a shadow, spelled from the same constants.</summary>
    internal static bool LayerSafe()
    {
        string layer = LayerCs;
        return layer.Contains($"float lim = t * {Slope} + 2.0 * r;")
            && layer.Contains("offEnds = abs(t) > uViewTbl[vi].b.w + r;")
            && layer.Contains("offAxis = dot(perp, perp) > (reach + r) * (reach + r);")
            && layer.Contains($"binding = {CullPass.BindSphere})") && layer.Contains("CxCullSphere")
            && layer.Contains($"binding = {BindCast})") && layer.Contains("if (s.w >= 1e29) { vec4 g = uCast[slot];")
            && layer.Contains("vec4 s = slot < uSphN ? uSph[slot] : vec4(0.0, 0.0, 0.0, 1e30);")
            && layer.Contains("if (uCull != 0 && s.w < 1e29)")
            && layer.Contains($"uint b = i * {SrcUints}u;")
            && layer.Contains("if (set == 1 && uSrc[b + 6u] != 0u) return;")
            && layer.Contains("if (set == 2 && uSrc[b + 6u] == 0u) return;")
           // CX-50: the detail pick, reading this view's own thresholds out of the view table's d lane --
           // whose float offsets are pinned against the struct DECLARATION both depth stages share -- and
           // the command taking the PICKED run. A pick whose result nothing reads is full detail
           // everywhere, silently, and a lane one float over is another view's thresholds.
            && ViewTblDecl.Contains("struct CxView { mat4 vp; vec4 a; vec4 b; vec4 c; vec4 d; };")
            && ViewFloats == 32 && sizeof(CasterViewRec) == 32 * sizeof(float) && ViewLodAt() == 28 * sizeof(float)
            && layer.Contains("float lq = vc.y != 0.0 ? s.w / max(length(s.xyz - uViewTbl[vi].a.xyz), 1e-4) : s.w;")
            && layer.Contains("if (lq < uViewTbl[vi].d.x)")
            && layer.Contains("if (lq < uViewTbl[vi].d.y && c2 != 0u) { cnt = c2; first = uSrc[b + 10u]; lvl = 2u; }")
            && layer.Contains("else if (c1 != 0u) { cnt = c1; first = uSrc[b + 8u]; lvl = 1u; }")
            && layer.Contains("atomicAdd(uCnt[uint(uGroups) + 1u + lvl], cnt / 3u);")
            && layer.Contains("uint c1 = uSrc[b + 7u], c2 = uSrc[b + 9u];")
            && layer.Contains("uCmd[q] = cnt;") && layer.Contains("uCmd[q + 2u] = first;")
           // the pack: the shift is ViewShift on both sides, the batch region scales by the view count, and
           // the slot rides the low bits the depth stage masks back out
            && layer.Contains($"uCmd[q + 4u] = uint(slot) | (vi << {ViewShift}u);")
            && layer.Contains("uint o = uSrc[b + 5u] * uint(uViewN) + atomicAdd(uCnt[uSrc[b + 4u]], 1u);")
            && layer.Contains($"binding = {BindView})")
           // #488: the receiver cull is per-VIEW flagged (c.x), inside the uCull gate, and conservative in
           // the two-spheres form; a rejection tallies past the batch counts, never into one
            && layer.Contains("bool offAxis, offEnds, rx = uRx != 0 && vc.x != 0.0;")
            && layer.Contains("if (dot(pl.xyz, p0) + pl.w < -r0 && dot(pl.xyz, p1) + pl.w < -r1) return true;")
            && layer.Contains("if (rx && CxShadowMisses(s.xyz, r0, p1, r1)) { atomicAdd(uCnt[uGroups], 1u); return; }")
            && layer.Contains("if (dist <= r) rx = false;")
            && layer.Contains("p1 = s.xyz + dir * max(0.0, uViewTbl[vi].b.w - t);")
            && layer.Contains($"binding = {BindSrc})") && layer.Contains($"binding = {BindCmd})")
            && layer.Contains($"binding = {BindCount})");
    }

    /// <summary>What <c>CasterPass.SelfCheck</c> pins about the dispatch: the cull it runs is the CPU
    /// reference's, over the SHARED sphere buffer, with the shared exemption, conservative in the direction
    /// that costs a draw. Text rather than arithmetic because GLSL cannot be run headless, but every term
    /// that would silently delete a shadow if it drifted is named here.</summary>
    internal static bool SourceSafe()
    {
        string gather = GatherCs;
        return gather.Contains("if (t < -r) return true;")
            && gather.Contains($"float lim = t * {Slope} + 2.0 * r;")
            && gather.Contains("return lim < 0.0 || dSq - t * t > lim * lim;")
            && gather.Contains("offEnds = abs(t) > uAlong + r;")
            && gather.Contains("offAxis = dot(perp, perp) > (uReach + r) * (uReach + r);")
           // #303: the shared bounds, at the colour cull's own binding, with its own exemption value.
            && gather.Contains($"binding = {CullPass.BindSphere})") && gather.Contains("CxCullSphere")
            && gather.Contains($"binding = {BindCast})") && gather.Contains("if (s.w >= 1e29) { vec4 g = uCast[slot];")
           // CX-530 review: a slot the bound generation does not reach is exempt, never a zero-radius bound
           // at the origin, which would cull every caster the generation is short of
            && gather.Contains("vec4 s = slot < uSphN ? uSph[slot] : vec4(0.0, 0.0, 0.0, 1e30);")
            && gather.Contains("if (uCull != 0 && s.w < 1e29)")
            && gather.Contains("uCmd[q + 4u] = uint(slot);")
           // #488: same receiver cull, flagged per dispatch
            && gather.Contains("bool offAxis, offEnds, rx = uRx != 0;")
            && gather.Contains("if (dot(pl.xyz, p0) + pl.w < -r0 && dot(pl.xyz, p1) + pl.w < -r1) return true;")
            && gather.Contains("if (rx && CxShadowMisses(s.xyz, r0, p1, r1)) { atomicAdd(uCnt[uGroups], 1u); return; }")
            && gather.Contains("if (dist <= r) rx = false;")
            && gather.Contains("p1 = s.xyz + uDir * max(0.0, uAlong - t);")
           // #305: the set filter reads the staged dynamic flag at the record stride, in BOTH directions --
           // a filter that lost either arm bakes the same caster into both arrays, and min() then hides it.
           // CX-50: ...and the stride is the one the staging writes, spelled as a LITERAL in the GLSL and
           // interpolated here, so a record that grows on one side only fails this.
            && gather.Contains("uint b = i * 11u;") && SrcUints == 11
            && gather.Contains("if (uSet == 1 && uSrc[b + 6u] != 0u) return;")
            && gather.Contains("if (uSet == 2 && uSrc[b + 6u] == 0u) return;")
           // CX-50: the detail pick, and the command taking the PICKED run rather than the record's level-0
           // words -- a pick whose result nothing reads is full detail everywhere, silently. Every word index
           // is a LITERAL in the GLSL against the const the staging writes at, so the two cannot renumber
           // apart; the ladder is MeshArena.Draw's (level 2 where it exists, else level 1, else the base
           // run); and an entry turned OFF (count 0) stays off at every level.
            && Cnt1Word == 7 && First1Word == 8 && Cnt2Word == 9 && First2Word == 10
            && gather.Contains("float lq = uPoint != 0 ? s.w / max(length(s.xyz - uFocus), 1e-4) : s.w;")
            && gather.Contains("if (lq < uLodR1)")
            && gather.Contains("if (lq < uLodR2 && c2 != 0u) { cnt = c2; first = uSrc[b + 10u]; lvl = 2u; }")
            && gather.Contains("else if (c1 != 0u) { cnt = c1; first = uSrc[b + 8u]; lvl = 1u; }")
           // ...and the per-level tally sits past the batch counts and the receiver word, where Sample reads it
            && gather.Contains($"atomicAdd(uCnt[uint(uGroups) + {TriWord(0, 0)}u + lvl], cnt / 3u);")
            && CountExtra == 4 && MeshLod.Levels == 3
            && gather.Contains("uint c1 = uSrc[b + 7u], c2 = uSrc[b + 9u];")
            && gather.Contains("if (cnt != 0u && uLodR1 > 0.0)")
            && gather.Contains("uCmd[q] = cnt;") && gather.Contains("uCmd[q + 2u] = first;")
            && gather.Contains($"binding = {BindSrc})") && gather.Contains($"binding = {BindCmd})")
            && gather.Contains($"binding = {BindCount})");
    }
}
