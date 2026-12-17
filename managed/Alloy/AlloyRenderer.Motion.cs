using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Rhi;
using Vortice.Vulkan;

namespace CX.Alloy;

/// <summary>Object motion vectors for movers. After <see cref="MotionVectors"/> has painted the camera field, every
/// opaque or cutout record whose model or pose changed THIS frame is drawn once more into the velocity target against
/// the depth it already wrote, with its current and previous clip positions; a posed skinmesh uses both frames'
/// palettes, a dangly its pre-solve positions. Blended classes stay camera-only.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>This pass's movers, serial-appended by the staging walk. Sized to every draw: a crowd moves
    /// thousands of parts a frame, and a cap would hand the ones past it camera-only vectors -- exactly the
    /// ghosting this pass exists to remove.</summary>
    private static readonly MoverDraw[] _mvDraw = new MoverDraw[MaxOwned];
    private static int _mvN, _mvDrawn;
    /// <summary>DB-mode record rewrites since the last period line: with the model moving (past the record's
    /// 0,1 mm step) and without (alpha, lighting, reveal, prev catch-up). Bumped by the stage workers.</summary>
    private static long _dbRecModel, _dbRecOther;
    private static bool _mvSkinned, _mvDangly;

    /// <summary>One mover: the draw the sweep redraws, and the depth test it redraws under.</summary>
    private struct MoverDraw { internal int Draw; internal CompareOp Test; }

    /// <summary>Dangly positions from before this frame's solve, part-local xyz, appended per owned part by
    /// <see cref="NoteDanglyPrev"/> and reset by the first append of a new frame. Native and growing for
    /// <c>EnsureBoneSlots</c>' reason.</summary>
    private static NativeBuffer<float> _dpStage;
    private static int _dpUsed, _dpSeq = -1;
    /// <summary>Per ownership slot: the frame its snapshot is from, and where in <see cref="_dpStage"/> and
    /// how many vertices.</summary>
    private static readonly int[] _oDpAt = new int[MaxOwned], _oDpBase = new int[MaxOwned], _oDpN = new int[MaxOwned];
    /// <summary>Last frame's dangly vertices, read by the mover sweep alone.</summary>
    internal const uint BindDanglyPrev = SsboSlots.DanglyPrev;

    /// <summary>The dangly solve's hand-off, called before it overwrites <paramref name="outgoing"/>: keep the
    /// outgoing positions of an OWNED part for the mover sweep. Main thread, per dangly part per frame;
    /// allocates only when the stage grows, and a refused grow drops the part to its rigid vectors.</summary>
    internal static void NoteDanglyPrev(int part, ReadOnlySpan<Vector3> outgoing)
    {
        // Unarmed, _frameSeq stands still and the stage would never reset.
        int i = _armed ? SlotOfPart(part) : -1;
        if (i < 0) return;
        if (_dpSeq != _frameSeq) { _dpSeq = _frameSeq; _dpUsed = 0; }
        int cap = RustHost.P19SceneNextDanglyPrevCap(_dpUsed, outgoing.Length, _dpStage.Length);
        if (cap < 0 || (cap > _dpStage.Length && !_dpStage.Grow(cap))) return;
        int floats = outgoing.Length * 3;
        MemoryMarshal.Cast<Vector3, float>(outgoing).CopyTo(_dpStage.Span.Slice(_dpUsed, floats));
        _oDpAt[i] = _frameSeq; _oDpBase[i] = _dpUsed; _oDpN[i] = outgoing.Length;
        _dpUsed += floats;
    }

    /// <summary>Was slot <paramref name="i"/>'s dangly solve snapshotted this frame?</summary>
    private static bool DanglyPrevNow(int i) => _oDpAt[i] == _frameSeq && _dpSeq == _frameSeq;

    /// <summary>A camera CUT -- the camera layer snapping after a stand-down gate lifts, or a mode switch.
    /// Drops every reprojection history, so none of the motion vectors, TAA, the reflections or the occlusion
    /// accumulator carries one frame of the wrong camera. Flag writes only; safe from any point of the frame.</summary>
    public static void CameraCut()
    {
        MotionVectors.Revoke(); TaaStage.Reset(); Fsr.Revoke(); VkSsrRevoke(); SsaoPassVk.Revoke();
    }

    /// <summary>Did a skin's pose change since last frame? Bit for bit: a held pose re-solves to the same matrices.</summary>
    private static bool PaletteMoved(in BonePalette now, in BonePalette prev)
    {
        ReadOnlySpan<Matrix4x4> a = now, b = prev;
        return RustHost.P19ScenePaletteMoved(a, b);
    }

    /// <summary>The two motion levels of one model change: the shadow re-bake's coarse step and the velocity
    /// sweep's fine one.</summary>
    private static (bool Caster, bool Mover) MoveLevels(in Matrix4x4 was, in Matrix4x4 now)
    {
        RustSceneMoveLevelsOut lv = RustHost.P19SceneMoveLevels(in was, in now);
        return (lv.CasterMoved != 0, lv.MoverMoved != 0);
    }

    /// <summary>Is slot <paramref name="i"/> a mover this frame: its model moved at the sweep's step, a posed skin's
    /// palette changed, or a dangly part was solved.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool SlotMoverNow(int i, bool posed, bool dangly)
    {
        bool mv = _mvMovedAt[i] == _frameSeq;
        return posed ? mv || PoseMovedNow(_oBone[i]) : dangly || (mv && _oMx[i]);
    }

    /// <summary>Did the palette at bone base <paramref name="bone"/> change between the two staged frames?</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool PoseMovedNow(int bone)
    {
        if (bone < 0) return false;
        int s = bone / BoneCount;
        return s < _boneSlots && PaletteMoved(in _boneStage.Span[s], in _bonePrevStage.Span[s]);
    }

    /// <summary>Does a moved draw join the sweep: it writes depth -- a blended one as a content pair's plain blend
    /// (<paramref name="hosted"/>) or through <see cref="VkBlendDepth"/> (<paramref name="blendDepth"/>) -- and no
    /// content vertex half of its own (<paramref name="ownVertex"/>) places it where stock skinning would not.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool MoverJoins(int cls, bool ownDepth, bool ownVertex, bool hosted = false, bool blendDepth = false)
        => (cls == (int)AlloyClass.Opaque || cls == (int)AlloyClass.Cutout
            || (cls == (int)AlloyClass.Blended && (hosted || (blendDepth && !ownDepth))))
           && !(ownDepth && ownVertex);

    /// <summary>The sweep's depth test for a mover of class <paramref name="cls"/> whose content pair may cut its own
    /// coverage (<paramref name="ownCoverage"/>): EQUAL for anything with holes, so they keep the camera field.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static CompareOp MoverDepthOf(int cls, bool ownCoverage)
        => cls != (int)AlloyClass.Opaque || ownCoverage ? CompareOp.Equal : WorldDepth.NearerOrEqual;

    /// <summary>Oracle: hand-built palettes and matrices with the steps written out as literals, and the
    /// class table's own members.</summary>
    private static bool MotionSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.MotionSelfCheck");
        BonePalette a = default, b = default;
        Span<Matrix4x4> pa = a, pb = b;
        for (int k = 0; k < pa.Length; k++) { pa[k] = Matrix4x4.Identity; pb[k] = Matrix4x4.Identity; }
        check.Expect(!PaletteMoved(in a, in b), "a held pose is not a mover");
        pb[17].M42 = 0.002f;
        check.Expect(PaletteMoved(in a, in b), "one bone breathing 2 mm makes the skin a mover");

        Matrix4x4 at = Matrix4x4.CreateTranslation(10f, 20f, 0f);
        var (c0, m0) = MoveLevels(in at, Matrix4x4.CreateTranslation(10.00005f, 20f, 0f));
        check.Expect(!c0 && !m0, "a 0,05 mm drift is neither a caster nor a mover");
        var (c1, m1) = MoveLevels(in at, Matrix4x4.CreateTranslation(10.005f, 20f, 0f));
        check.Expect(!c1 && m1, "a 5 mm step moves the velocity but does not re-bake the shadow");
        var (c2, m2) = MoveLevels(in at, Matrix4x4.CreateTranslation(10.02f, 20f, 0f));
        check.Expect(c2 && m2, "a 2 cm step is both");
        Matrix4x4 turned = Matrix4x4.CreateRotationZ(0.003f) * at;
        var (c3, m3) = MoveLevels(in at, in turned);
        check.Expect(!c3 && m3, "a 0,17 degree turn moves the velocity but does not re-bake the shadow");

        {
            // A mill wheel turning 0,003 rad a frame: every frame is under the caster step, the fourth is 0,012 past the bake.
            int i = MaxOwned - 1, keepAt = _recMovedAt[i];
            Matrix4x4 keepModel = _recCastModel[i];
            _recMovedAt[i] = _frameSeq - 9;
            check.Expect(StampCasterMove(i, in at, casterMoved: false, moverMoved: false, enrolled: true) && _recMovedAt[i] == _frameSeq,
                         "a new tenant is stamped a caster move");
            _recMovedAt[i] = _frameSeq - 9;
            int stampedOn = 0;
            for (int n = 1; n <= 4 && stampedOn == 0; n++)
            {
                Matrix4x4 now = Matrix4x4.CreateRotationZ(0.003f * n) * at;
                if (StampCasterMove(i, in now, casterMoved: false, moverMoved: true, enrolled: false)) stampedOn = n;
            }
            check.Expect(stampedOn == 4 && _recMovedAt[i] == _frameSeq, "a slow turn re-bakes its shadow once it adds up to the caster step");
            _recMovedAt[i] = _frameSeq - 9;
            Matrix4x4 back = Matrix4x4.CreateRotationZ(0.015f) * at;
            check.Expect(!StampCasterMove(i, in back, casterMoved: false, moverMoved: true, enrolled: false) && _recMovedAt[i] == _frameSeq - 9,
                         "a sway that stays within the step of the baked pose does not re-bake");
            _recMovedAt[i] = keepAt; _recCastModel[i] = keepModel;
        }

        check.Expect(EnsureBoneSlots(1) && _boneStage.Length > 0 && _bonePrevStage.Length > 0, "the bone stage holds one slot");
        if (_boneStage.Length > 0 && _bonePrevStage.Length > 0)
        {
            int i = MaxOwned - 1, keepBone = _oBone[i], keepSlots = _boneSlots, keepMv = _mvMovedAt[i];
            BonePalette keepNow = _boneStage.Span[0], keepPrev = _bonePrevStage.Span[0];
            _oBone[i] = 0; _boneSlots = 1; _mvMovedAt[i] = _frameSeq - 1;
            _boneStage.Span[0] = a; _bonePrevStage.Span[0] = b;
            check.Expect(SlotMoverNow(i, posed: true, dangly: false), "a standing skin whose staged pose changed is a mover");
            _bonePrevStage.Span[0] = a;
            check.Expect(!SlotMoverNow(i, posed: true, dangly: false), "a standing skin holding its pose is not");
            _oBone[i] = keepBone; _boneSlots = keepSlots; _mvMovedAt[i] = keepMv;
            _boneStage.Span[0] = keepNow; _bonePrevStage.Span[0] = keepPrev;
        }

        check.Expect(MoverJoins((int)AlloyClass.Opaque, ownDepth: false, ownVertex: false), "an opaque part joins the sweep");
        check.Expect(MoverJoins((int)AlloyClass.Cutout, ownDepth: false, ownVertex: false), "a cutout part joins the sweep");
        check.Expect(!MoverJoins((int)AlloyClass.Blended, ownDepth: false, ownVertex: false), "a blended part writes no depth and stays out");
        check.Expect(MoverJoins((int)AlloyClass.Blended, ownDepth: false, ownVertex: false, blendDepth: true),
                     "a depth-writing blended mover (lit or unlit) joins the sweep under VkBlendDepth");
        check.Expect(BlendLaysDepthFor(0),
                     "plain blended batches (including unlit wings) lay depth through DepthFeat so water cannot overwrite them");
        check.Expect(MoverJoins((int)AlloyClass.Blended, ownDepth: true, ownVertex: false, hosted: true),
                     "a content pair's plain blend writes depth and joins the sweep");
        check.Expect(MoverDepthOf((int)AlloyClass.Blended, ownCoverage: false) == CompareOp.Equal, "a blended mover tests EQUAL");
        check.Expect(MoverJoins((int)AlloyClass.Opaque, ownDepth: true, ownVertex: false),
                     "a content pair with the stock vertex half joins the sweep, as hair that cuts its own strands");
        check.Expect(!MoverJoins((int)AlloyClass.Opaque, ownDepth: true, ownVertex: true),
                     "a content pair that places its own vertices stays out");
        check.Expect(MoverDepthOf((int)AlloyClass.Cutout, ownCoverage: false) == CompareOp.Equal, "a cutout mover tests EQUAL, so its holes keep the camera field");
        check.Expect(MoverDepthOf((int)AlloyClass.Opaque, ownCoverage: true) == CompareOp.Equal,
                     "an opaque mover whose content pair cuts its own coverage tests EQUAL, so the gaps between strands keep the camera field");
        check.Expect(MoverDepthOf((int)AlloyClass.Opaque, ownCoverage: false) == CompareOp.GreaterEqual, "an opaque mover keeps the nearer-or-equal test");

        check.Expect(sizeof(VkDrawIndexedIndirectCommand) == CullPass.CmdUints * sizeof(uint),
                     "VkDrawIndexedIndirectCommand matches the five-word indirect command stride");
        check.Expect(MoverBucketCount == MeshArena.Formats * MoverDepthKinds,
                     "mover MDI bucket count covers every arena format and depth test");
        bool bucketBijection = true;
        Span<bool> seenBucket = stackalloc bool[MoverBucketCount];
        for (int f = 0; f < MeshArena.Formats; f++)
            for (int di = 0; di < MoverDepthKinds; di++)
            {
                CompareOp op = MoverDepthFromBucket(di);
                int bucket = MoverBucket(f, op);
                if ((uint)bucket >= (uint)MoverBucketCount || seenBucket[bucket]) bucketBijection = false;
                else seenBucket[bucket] = true;
            }
        check.Expect(bucketBijection, "every (arenaFormat, depthCompare) pair maps to a unique mover MDI bucket");

        VkDrawIndexedIndirectCommand sampleCmd = MoverIndirectCommand(360, 1200, 4096);
        check.Expect(sampleCmd.indexCount == 360u && sampleCmd.instanceCount == 1u && sampleCmd.firstIndex == 1200u
                     && sampleCmd.vertexOffset == 4096 && sampleCmd.firstInstance == 0u,
                     "MoverIndirectCommand populates all five indirect draw fields");

        // Interleaved movers across formats and depth ops scatter stably into contiguous bucket runs with aligned slot/cmd pairs.
        int bStatNear = MoverBucket((int)MeshArena.Fmt.Static, WorldDepth.NearerOrEqual);
        int bStatEq = MoverBucket((int)MeshArena.Fmt.Static, CompareOp.Equal);
        int bSkinNear = MoverBucket((int)MeshArena.Fmt.Skinned, WorldDepth.NearerOrEqual);
        int bUvEq = MoverBucket((int)MeshArena.Fmt.SkinnedUv, CompareOp.Equal);
        ReadOnlySpan<int> srcSlots = [101, 202, 303, 404, 505, 606];
        ReadOnlySpan<byte> srcBuckets = [(byte)bSkinNear, (byte)bStatNear, (byte)bUvEq, (byte)bSkinNear, (byte)bStatEq, (byte)bStatNear];
        ReadOnlySpan<VkDrawIndexedIndirectCommand> srcCmds =
        [
            MoverIndirectCommand(10, 1, 100), MoverIndirectCommand(20, 2, 200), MoverIndirectCommand(30, 3, 300),
            MoverIndirectCommand(40, 4, 400), MoverIndirectCommand(50, 5, 500), MoverIndirectCommand(60, 6, 600),
        ];
        Span<int> bucketCount = stackalloc int[MoverBucketCount];
        for (int m = 0; m < srcBuckets.Length; m++) bucketCount[srcBuckets[m]]++;
        Span<int> bucketStart = stackalloc int[MoverBucketCount];
        Span<int> dstSlots = stackalloc int[srcSlots.Length];
        Span<VkDrawIndexedIndirectCommand> dstCmds = stackalloc VkDrawIndexedIndirectCommand[srcSlots.Length];
        int scattered = ScatterMoverBuckets(srcSlots.Length, srcSlots, srcBuckets, srcCmds, bucketCount, bucketStart, dstSlots, dstCmds);
        check.Expect(scattered == 6
                     && bucketStart[bStatNear] == 0 && bucketCount[bStatNear] == 2
                     && bucketStart[bStatEq] == 2 && bucketCount[bStatEq] == 1
                     && bucketStart[bSkinNear] == 3 && bucketCount[bSkinNear] == 2
                     && bucketStart[bUvEq] == 5 && bucketCount[bUvEq] == 1,
                     "ScatterMoverBuckets computes exact contiguous bucket starts and counts");
        check.Expect(dstSlots[0] == 202 && dstCmds[0].indexCount == 20u && dstCmds[0].vertexOffset == 200
                     && dstSlots[1] == 606 && dstCmds[1].indexCount == 60u && dstCmds[1].vertexOffset == 600
                     && dstSlots[2] == 505 && dstCmds[2].indexCount == 50u && dstCmds[2].vertexOffset == 500
                     && dstSlots[3] == 101 && dstCmds[3].indexCount == 10u && dstCmds[3].vertexOffset == 100
                     && dstSlots[4] == 404 && dstCmds[4].indexCount == 40u && dstCmds[4].vertexOffset == 400
                     && dstSlots[5] == 303 && dstCmds[5].indexCount == 30u && dstCmds[5].vertexOffset == 300,
                     "ScatterMoverBuckets preserves stable per-bucket order and 1:1 slot-to-command pairing");
        return check.Ok;
    }

    private static void NoteMoverDraw(int n, bool skinned, bool dangly, CompareOp test)
    {
        if ((uint)_mvN >= (uint)_mvDraw.Length) return;
        _mvDraw[_mvN++] = new MoverDraw { Draw = n, Test = test };
        _mvSkinned |= skinned;
        _mvDangly |= dangly;
    }

    /// <summary>The [alloy] period term for the sweep; resets the counters.</summary>
    internal static string MoverStats(int frames)
    {
        int d = _mvDrawn; _mvDrawn = 0;
        long rm = System.Threading.Interlocked.Exchange(ref _dbRecModel, 0), ro = System.Threading.Interlocked.Exchange(ref _dbRecOther, 0);
        float f = MathF.Max(frames, 1);
        string db = rm + ro == 0 ? "" : $", db records rewritten {rm / f:F1}/frame moved + {ro / f:F1}/frame other" + RecWhyStats(frames);
        return (d == 0 ? "" : $", {d / f:F1} mover draws/frame") + db;
    }

    /// <summary>Context loss: the frame's queued movers describe a world that is gone.</summary>
    private static void MotionContextLost() { _mvN = 0; _mvSkinned = false; _mvDangly = false; }

    /// <summary>The mover vertex stage. <c>gl_Position</c> is the prepass's exact <see cref="ClipExpr"/> text
    /// under <c>invariant</c>, so the depth test against what the mover already wrote passes where it drew;
    /// the previous clip position rides through the record's <c>prev</c> and last frame's view-projection, and
    /// for a posed skinmesh through last frame's palette at <see cref="BindBonesPrev"/>.</summary>
    internal static string MotionVs => ShaderSource.Get("cx_motion_v.glsl");

    /// <summary>The same convention as <see cref="MotionVectors.CameraFs"/>: prev minus current, render pixels,
    /// the current position unjittered, bounded and never NaN.</summary>
    internal static string MotionFs => ShaderSource.Get("cx_motion_f.glsl");
}
