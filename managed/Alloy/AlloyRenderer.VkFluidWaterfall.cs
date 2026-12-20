using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Fluid waterfall discovery, waterfall mesh subdivision, and post-horizontal-water waterfall rendering.
/// Runs waterfall detection once per area geometry rebuild via Rust (<c>cx_core::alloy::sims::waterfall</c>)
/// and draws detected waterfalls right after horizontal fluid water with a conditional framebuffer snapshot
/// so crests, curtains, and plunge bases refract and depth-feather cleanly against both rocks and pools.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    private const float FluidWaterfallSubdivEdgeM = 0.75f;
    private const float FluidWaterfallNearWaterPadM = 2.5f;

    /// <summary>Inspect one candidate slot's mesh mirror in world space and append a
    /// <see cref="CxFluidWaterfallCandInput"/> summary if its geometry is valid and eligible.</summary>
    private static void VkFluidTryAppendWaterfallCand(
        VkFluidWaterState s,
        int slot,
        int part,
        int recipe,
        int objIdx,
        bool isWaterClass,
        ReadOnlySpan<CxFluidWaterBoxInput> waterBoxes,
        ref int candCount,
        ref int lastMirrorRange,
        ref ulong lastMirrorSig,
        ref int mirrorStride,
        ref int mirrorVertCount,
        ref int mirrorIdxCount)
    {
        if (candCount >= 256) return;
        MtrDef? mtr = DrawRecipe.Mtr(recipe);
        bool explicitWaterfall = mtr is { HasFluidParams: true, FluidMode: FluidWater.FlowModeWaterfall };
        bool explicitOptOut = mtr is { HasFluidParams: true, FluidMode: < 0 };
        if (explicitOptOut) return;

        int range = DrawRecipe.Range(recipe);
        ulong rangeSig = MeshArena.SigOf(range);
        if (range <= 0 || rangeSig == 0) return;

        ref readonly Matrix4x4 world = ref SceneDb.PartWorld[part];
        if (!explicitWaterfall && !isWaterClass)
        {
            if (waterBoxes.IsEmpty) return;
            // Fast bounding-sphere XY rejection against horizontal water boxes so 99%+ of scene parts skip mirror reads.
            if (VkFluidTryPartWorldSphere(recipe, in world, out Vector3 sphC, out float sphR))
            {
                bool nearAny = false;
                float pad = sphR + FluidWaterfallNearWaterPadM;
                for (int b = 0; b < waterBoxes.Length; b++)
                {
                    ref readonly CxFluidWaterBoxInput wb = ref waterBoxes[b];
                    if (sphC.X >= wb.MinX - pad && sphC.X <= wb.MaxX + pad
                        && sphC.Y >= wb.MinY - pad && sphC.Y <= wb.MaxY + pad)
                    {
                        nearAny = true;
                        break;
                    }
                }
                if (!nearAny) return;
            }
        }

        uint flags = 0u;
        if (explicitWaterfall) flags |= FluidWater.WfCandExplicitWaterfall;
        if (isWaterClass) flags |= FluidWater.WfCandHasWaterClass;
        if ((SceneDb.ObjFlags[objIdx] & ObjFlag.Tile) != 0) flags |= FluidWater.WfCandIsTile;

        RecipeFlag rf = DrawRecipe.Flags(recipe);
        TexId diffTex = DbTexOf(part, recipe, 0);
        if ((rf & RecipeFlag.AnimMesh) != 0 || TexRegistry.Animated(diffTex))
            flags |= FluidWater.WfCandAnimUv;
        if (_oCls[slot] == (byte)AlloyClass.Blended
            || TexRegistry.Graded(diffTex)
            || SceneDb.PartAlpha[part] < 0.99f)
            flags |= FluidWater.WfCandSoftAlpha;

        Vector3 selfIllum = SceneDb.PartSelfIllum[part];
        float illumLum = selfIllum.X * 0.30f + selfIllum.Y * 0.59f + selfIllum.Z * 0.11f;
        bool emissiveReject = illumLum > 0.38f || TexRegistry.TxiAdditive(diffTex);

        int nameVote = RustHost.FluidWaterWaterfallNameClass(TexRegistry.ResrefOf(diffTex));
        if (nameVote == 0 && mtr != null && mtr.Name.Length > 0)
            nameVote = RustHost.FluidWaterWaterfallNameClass(mtr.Name);
        if (nameVote == 0)
        {
            ModelDef? model = SceneDb.PartModel[part];
            int nodeIdx = SceneDb.PartNode[part];
            if (model != null && (uint)nodeIdx < (uint)model.Nodes.Length)
                nameVote = RustHost.FluidWaterWaterfallNameClass(model.Nodes[nodeIdx].Name);
        }
        if (nameVote < 0 || emissiveReject) flags |= FluidWater.WfCandRejectEmissive;
        else if (nameVote > 0) flags |= FluidWater.WfCandNameHint;

        // Cheap pre-filter for non-water, non-explicit parts: require animated UVs or a positive water/fall
        // name cue before copying vertex mirrors (eliminates solid cliffs AND static Blended grassrim/foliage).
        if (!explicitWaterfall && !isWaterClass)
        {
            if ((flags & FluidWater.WfCandRejectEmissive) != 0) return;
            if ((flags & (FluidWater.WfCandAnimUv | FluidWater.WfCandNameHint)) == 0)
                return;
        }

        if (!VkFluidEnsureRangeMirror(s, range, rangeSig, ref lastMirrorRange, ref lastMirrorSig,
                                      ref mirrorStride, ref mirrorVertCount, ref mirrorIdxCount)
            || mirrorVertCount < 3 || mirrorIdxCount < 3 || mirrorStride < 8)
            return;

        float minX = float.MaxValue, maxX = float.MinValue;
        float minY = float.MaxValue, maxY = float.MinValue;
        float minZ = float.MaxValue, maxZ = float.MinValue;
        float steepMinX = float.MaxValue, steepMaxX = float.MinValue;
        float steepMinY = float.MaxValue, steepMaxY = float.MinValue;
        float steepMinZ = float.MaxValue, steepMaxZ = float.MinValue;
        double sumArea = 0.0, nonHorizArea = 0.0, curtainArea = 0.0;
        double sumNx = 0.0, sumNy = 0.0, sumNz = 0.0;
        double steepSumNx = 0.0, steepSumNy = 0.0, steepSumNz = 0.0;

        float[] verts = s.MirrorVertScratch;
        ushort[] idxs = s.MirrorIdxScratch;
        for (int t = 0; t + 2 < mirrorIdxCount; t += 3)
        {
            int i0 = idxs[t], i1 = idxs[t + 1], i2 = idxs[t + 2];
            if (i0 >= mirrorVertCount || i1 >= mirrorVertCount || i2 >= mirrorVertCount) continue;
            int o0 = i0 * mirrorStride, o1 = i1 * mirrorStride, o2 = i2 * mirrorStride;
            Vector3 p0 = Vector3.Transform(new Vector3(verts[o0], verts[o0 + 1], verts[o0 + 2]), world);
            Vector3 p1 = Vector3.Transform(new Vector3(verts[o1], verts[o1 + 1], verts[o1 + 2]), world);
            Vector3 p2 = Vector3.Transform(new Vector3(verts[o2], verts[o2 + 1], verts[o2 + 2]), world);
            if (!float.IsFinite(p0.X + p0.Y + p0.Z + p1.X + p1.Y + p1.Z + p2.X + p2.Y + p2.Z)) continue;

            float tMinX = MathF.Min(p0.X, MathF.Min(p1.X, p2.X));
            float tMaxX = MathF.Max(p0.X, MathF.Max(p1.X, p2.X));
            float tMinY = MathF.Min(p0.Y, MathF.Min(p1.Y, p2.Y));
            float tMaxY = MathF.Max(p0.Y, MathF.Max(p1.Y, p2.Y));
            float tMinZ = MathF.Min(p0.Z, MathF.Min(p1.Z, p2.Z));
            float tMaxZ = MathF.Max(p0.Z, MathF.Max(p1.Z, p2.Z));
            if (tMinX < minX) minX = tMinX;
            if (tMaxX > maxX) maxX = tMaxX;
            if (tMinY < minY) minY = tMinY;
            if (tMaxY > maxY) maxY = tMaxY;
            if (tMinZ < minZ) minZ = tMinZ;
            if (tMaxZ > maxZ) maxZ = tMaxZ;

            Vector3 fn = Vector3.Cross(p1 - p0, p2 - p0);
            float area2 = fn.Length();
            if (area2 <= 1e-6f) continue;
            sumArea += area2;
            sumNx += fn.X;
            sumNy += fn.Y;
            sumNz += fn.Z;

            // Steep subset (|nz| <= 0.88 covers both ~30 deg curved waterfall lips and vertical curtains
            // while excluding stitched flat horizontal pools |nz| ~ 1.0 in NWN tiles like tno01_b82_01).
            if (MathF.Abs(fn.Z) <= 0.88f * area2)
            {
                nonHorizArea += area2;
                if (MathF.Abs(fn.Z) <= 0.55f * area2) curtainArea += area2;
                if (tMinX < steepMinX) steepMinX = tMinX;
                if (tMaxX > steepMaxX) steepMaxX = tMaxX;
                if (tMinY < steepMinY) steepMinY = tMinY;
                if (tMaxY > steepMaxY) steepMaxY = tMaxY;
                if (tMinZ < steepMinZ) steepMinZ = tMinZ;
                if (tMaxZ > steepMaxZ) steepMaxZ = tMaxZ;
                steepSumNx += fn.X;
                steepSumNy += fn.Y;
                steepSumNz += fn.Z;
            }
        }
        if (sumArea <= 1e-5 || maxX < minX || maxY < minY || maxZ < minZ) return;

        // NWN tiles frequently stitch flat horizontal pool planes and a curved lip + vertical curtain into
        // one AlloyClass.Water mesh (e.g. tno01_b82_01). Extract strictly the steep sub-sheet's bounds,
        // normals, and span while marking WfCandMixedWaterMesh so the horizontal pool stays in the depth-
        // writing water pass and the curtain + plunge line integrate into the fluid simulation.
        float rawNonHorizFrac = (float)(nonHorizArea / sumArea);
        bool useSteepSubset = false;
        if (isWaterClass && !explicitWaterfall)
        {
            bool hasSteepDrop = nonHorizArea >= 0.9 && (steepMaxZ - steepMinZ) >= 0.45f;
            if (!hasSteepDrop) return;
            if (rawNonHorizFrac < 0.75f)
            {
                flags |= FluidWater.WfCandMixedWaterMesh;
                useSteepSubset = true;
            }
        }

        float candMinX = useSteepSubset ? steepMinX : minX;
        float candMaxX = useSteepSubset ? steepMaxX : maxX;
        float candMinY = useSteepSubset ? steepMinY : minY;
        float candMaxY = useSteepSubset ? steepMaxY : maxY;
        float candMinZ = useSteepSubset ? steepMinZ : minZ;
        float candMaxZ = useSteepSubset ? steepMaxZ : maxZ;
        double nArea = useSteepSubset ? nonHorizArea : sumArea;
        float avgNx = (float)((useSteepSubset ? steepSumNx : sumNx) / nArea);
        float avgNy = (float)((useSteepSubset ? steepSumNy : sumNy) / nArea);
        float avgNz = (float)((useSteepSubset ? steepSumNz : sumNz) / nArea);
        float nonHorizFrac = useSteepSubset ? 1.0f : rawNonHorizFrac;

        // Compute principal horizontal curtain span along tangent perpendicular to horizontal face normal.
        float nxyLen = MathF.Sqrt(avgNx * avgNx + avgNy * avgNy);
        float tx, ty;
        if (nxyLen > 1e-3f)
        {
            tx = -avgNy / nxyLen;
            ty = avgNx / nxyLen;
        }
        else if ((candMaxX - candMinX) >= (candMaxY - candMinY))
        {
            tx = 1f; ty = 0f;
        }
        else
        {
            tx = 0f; ty = 1f;
        }

        // Prefer strictly vertical curtain triangles (|nz| <= 0.55) for span endpoints so the plunge line
        // lands right on the falling sheet rather than back on a curved crest or adjacent flat pool.
        // Also track average forward depth along the horizontal normal so curved curtains (e.g. tno01_b82_01)
        // place the plunge segment on the visible drop face rather than behind its recessed side wings.
        bool filterSpanCurtain = curtainArea > 0.25;
        bool filterSpanSteep = !filterSpanCurtain && (useSteepSubset || nonHorizArea > 0.25);
        float outNx = nxyLen > 1e-3f ? avgNx / nxyLen : -ty;
        float outNy = nxyLen > 1e-3f ? avgNy / nxyLen : tx;
        double fwdSum = 0.0;
        int fwdCnt = 0;
        float minProj = float.MaxValue, maxProj = float.MinValue;
        Vector2 pLo = new(0.5f * (candMinX + candMaxX), 0.5f * (candMinY + candMaxY));
        Vector2 pHi = pLo;
        for (int t = 0; t + 2 < mirrorIdxCount; t += 3)
        {
            int i0 = idxs[t], i1 = idxs[t + 1], i2 = idxs[t + 2];
            if (i0 >= mirrorVertCount || i1 >= mirrorVertCount || i2 >= mirrorVertCount) continue;
            int o0 = i0 * mirrorStride, o1 = i1 * mirrorStride, o2 = i2 * mirrorStride;
            Vector3 p0 = Vector3.Transform(new Vector3(verts[o0], verts[o0 + 1], verts[o0 + 2]), world);
            Vector3 p1 = Vector3.Transform(new Vector3(verts[o1], verts[o1 + 1], verts[o1 + 2]), world);
            Vector3 p2 = Vector3.Transform(new Vector3(verts[o2], verts[o2 + 1], verts[o2 + 2]), world);
            if (!float.IsFinite(p0.X + p0.Y + p0.Z + p1.X + p1.Y + p1.Z + p2.X + p2.Y + p2.Z)) continue;

            if (filterSpanCurtain || filterSpanSteep)
            {
                Vector3 fn = Vector3.Cross(p1 - p0, p2 - p0);
                float area2 = fn.Length();
                float maxNz = filterSpanCurtain ? 0.55f : 0.88f;
                if (area2 <= 1e-6f || MathF.Abs(fn.Z) > maxNz * area2) continue;
            }

            fwdSum += (p0.X * outNx + p0.Y * outNy) + (p1.X * outNx + p1.Y * outNy) + (p2.X * outNx + p2.Y * outNy);
            fwdCnt += 3;

            float q0 = p0.X * tx + p0.Y * ty;
            if (q0 < minProj) { minProj = q0; pLo = new Vector2(p0.X, p0.Y); }
            if (q0 > maxProj) { maxProj = q0; pHi = new Vector2(p0.X, p0.Y); }
            float q1 = p1.X * tx + p1.Y * ty;
            if (q1 < minProj) { minProj = q1; pLo = new Vector2(p1.X, p1.Y); }
            if (q1 > maxProj) { maxProj = q1; pHi = new Vector2(p1.X, p1.Y); }
            float q2 = p2.X * tx + p2.Y * ty;
            if (q2 < minProj) { minProj = q2; pLo = new Vector2(p2.X, p2.Y); }
            if (q2 > maxProj) { maxProj = q2; pHi = new Vector2(p2.X, p2.Y); }
        }
        if (fwdCnt > 0 && nxyLen > 1e-3f)
        {
            float avgFwd = (float)(fwdSum / fwdCnt);
            float dLo = avgFwd - (pLo.X * outNx + pLo.Y * outNy);
            float dHi = avgFwd - (pHi.X * outNx + pHi.Y * outNy);
            pLo = new Vector2(pLo.X + outNx * dLo, pLo.Y + outNy * dLo);
            pHi = new Vector2(pHi.X + outNx * dHi, pHi.Y + outNy * dHi);
        }

        if (candCount >= s.WfCandScratch.Length)
            Array.Resize(ref s.WfCandScratch, Math.Max(32, s.WfCandScratch.Length * 2));
        s.WfCandScratch[candCount++] = new CxFluidWaterfallCandInput
        {
            Slot = slot,
            Flags = flags,
            MinX = candMinX,
            MaxX = candMaxX,
            MinY = candMinY,
            MaxY = candMaxY,
            MinZ = candMinZ,
            MaxZ = candMaxZ,
            AvgNx = avgNx,
            AvgNy = avgNy,
            AvgNz = avgNz,
            NonHorizFrac = nonHorizFrac,
            SpanP0X = pLo.X,
            SpanP0Y = pLo.Y,
            SpanP1X = pHi.X,
            SpanP1Y = pHi.Y,
        };
    }

    /// <summary>Scan eligible static/placeable slots across Water, Blended, Opaque, and Cutout classes,
    /// run Rust waterfall detection against horizontal <see cref="FluidWaterBox"/>es, publish active
    /// plunge lines to <see cref="FluidWater"/>, and emit subdivided waterfall runs into <c>s.SubdivVerts</c>.</summary>
    private static void VkFluidSyncWaterfalls(
        VkFluidWaterState s,
        int boxCount,
        int fallbackTex,
        float waterMaxEdge,
        ref int totalVerts,
        ref int runCount,
        ref int lastMirrorRange,
        ref ulong lastMirrorSig,
        ref int mirrorStride,
        ref int mirrorVertCount,
        ref int mirrorIdxCount,
        out int waterfallRunCount)
    {
        waterfallRunCount = 0;
        s.WfMatchBySlot.Clear();

        if (s.WfBoxScratch.Length < boxCount)
            Array.Resize(ref s.WfBoxScratch, Math.Max(32, boxCount));
        for (int i = 0; i < boxCount; i++)
        {
            ref readonly FluidWaterBox b = ref s.WaterBoxScratch[i];
            s.WfBoxScratch[i] = new CxFluidWaterBoxInput
            {
                MinX = b.MinX,
                MaxX = b.MaxX,
                MinY = b.MinY,
                MaxY = b.MaxY,
                WaterZ = b.WaterZ,
                TexId = b.TexId,
            };
        }
        ReadOnlySpan<CxFluidWaterBoxInput> waterBoxes = boxCount > 0 ? s.WfBoxScratch.AsSpan(0, boxCount) : default;

        int candCount = 0;
        ReadOnlySpan<AlloyClass> scanClasses = [AlloyClass.Water, AlloyClass.Blended, AlloyClass.Opaque, AlloyClass.Cutout];
        for (int ci = 0; ci < scanClasses.Length; ci++)
        {
            AlloyClass cls = scanClasses[ci];
            bool isWaterClass = cls == AlloyClass.Water;
            int from = _clsStart[(int)cls], to = _clsEnd[(int)cls];
            for (int k = from; k < to; k++)
            {
                int slot = _order[k];
                if (_oTri[slot] == IntPtr.Zero || !DbSlot(slot) || _gate[slot].EnrollGen == 0) continue;
                int recipe = _oDbRecipe[slot];
                if (isWaterClass && VkWaterIsHostedContent(DrawRecipe.Feat(recipe))) continue;
                if (!isWaterClass && ShaderFeatures.IsContent(DrawRecipe.Feat(recipe))) continue;
                int part = _oDbPart[slot];
                if (!SceneDb.Parts.LiveAt(part) || !SceneDb.PartEnabled[part] || SceneDb.PartMerged[part]) continue;
                DbId obj = SceneDb.PartObj[part];
                if (!SceneDb.Objects.Valid(obj)) continue;
                int o = obj.Index;
                ObjFlag of = SceneDb.ObjFlags[o];
                if (!SceneDb.ObjVisible[o]
                    || (of & (ObjFlag.Sky | ObjFlag.Creature | ObjFlag.Gui | ObjFlag.FogTint | ObjFlag.Border)) != 0)
                    continue;
                if (((SceneDb.PartModel[part]?.Classification ?? 0) & HitTest.ClassEffect) != 0) continue;
                DbId sc = SceneDb.ObjScene[o];
                if (!SceneDb.Scenes.Valid(sc) || !SceneDb.SceneIsWorld[sc.Index]) continue;

                VkFluidTryAppendWaterfallCand(s, slot, part, recipe, o, isWaterClass, waterBoxes,
                    ref candCount, ref lastMirrorRange, ref lastMirrorSig,
                    ref mirrorStride, ref mirrorVertCount, ref mirrorIdxCount);
            }
        }

        if (candCount == 0)
        {
            bool changedEmpty = FluidWater.SetWaterfalls(default, default);
            if (changedEmpty) s.Area.Current.FlowSolved = false;
            return;
        }

        if (s.WfMatchScratch.Length < candCount)
            Array.Resize(ref s.WfMatchScratch, Math.Max(32, candCount));
        if (!RustHost.FluidWaterDetectWaterfalls(
                waterBoxes,
                s.WfCandScratch.AsSpan(0, candCount),
                s.WfMatchScratch.AsSpan(0, candCount),
                s.WfLineScratch,
                out int matchCount,
                out int lineCount)
            || matchCount <= 0 || lineCount <= 0)
        {
            bool changedNone = FluidWater.SetWaterfalls(default, default);
            if (changedNone) s.Area.Current.FlowSolved = false;
            return;
        }

        int capturedCount = 0;
        if (s.WfCapturedSlotsScratch.Length < matchCount)
            Array.Resize(ref s.WfCapturedSlotsScratch, Math.Max(32, matchCount));
        for (int mi = 0; mi < matchCount; mi++)
        {
            ref readonly CxFluidWaterfallCandMatch m = ref s.WfMatchScratch[mi];
            s.WfMatchBySlot[m.Slot] = mi;
            if ((m.Flags & FluidWater.WfMatchCapturedNonWater) != 0)
                s.WfCapturedSlotsScratch[capturedCount++] = m.Slot;
        }

        int prevWfClock = FluidWater.WaterfallClock;
        bool linesChanged = FluidWater.SetWaterfalls(
            s.WfLineScratch.AsSpan(0, lineCount),
            s.WfCapturedSlotsScratch.AsSpan(0, capturedCount));
        if (linesChanged) s.Area.Current.FlowSolved = false;
        if (FluidWater.WaterfallClock != prevWfClock) FluidWater.MarkObstacleDirty();

        // Update any already-emitted AlloyClass.Water runs that matched as waterfalls, and emit
        // subdivided waterfall geometry for newly captured non-water slots (and vertical water slots).
        for (int r = 0; r < runCount; r++)
        {
            ref SubdivRun run = ref s.SubdivRuns[r];
            if (!s.WfMatchBySlot.TryGetValue(run.Slot, out int mi)) continue;
            ref readonly CxFluidWaterfallCandMatch m = ref s.WfMatchScratch[mi];
            bool isMixedWater = (m.Flags & FluidWater.WfMatchMixedWaterMesh) != 0;

            // Re-subdivide matched water slots with vertical triangles enabled (using the exact same
            // waterMaxEdge on mixed tiles so horizontal pool borders stay crack-free against neighbors).
            int part = _oDbPart[run.Slot];
            int recipe = _oDbRecipe[run.Slot];
            int range = DrawRecipe.Range(recipe);
            ulong rangeSig = MeshArena.SigOf(range);
            if (totalVerts < FluidSubdivMaxVerts
                && VkFluidEnsureRangeMirror(s, range, rangeSig, ref lastMirrorRange, ref lastMirrorSig,
                                            ref mirrorStride, ref mirrorVertCount, ref mirrorIdxCount)
                && mirrorVertCount >= 3 && mirrorIdxCount >= 3 && mirrorStride >= 8)
            {
                ref readonly Matrix4x4 world = ref SceneDb.PartWorld[part];
                float sx = MathF.Sqrt(world.M11 * world.M11 + world.M12 * world.M12 + world.M13 * world.M13);
                float sy = MathF.Sqrt(world.M21 * world.M21 + world.M22 * world.M22 + world.M23 * world.M23);
                float sz = MathF.Sqrt(world.M31 * world.M31 + world.M32 * world.M32 + world.M33 * world.M33);
                float worldScale = MathF.Max(MathF.Max(sx, MathF.Max(sy, sz)), 0.1f);
                float subdivEdge = isMixedWater
                    ? MathF.Max(waterMaxEdge, 0.1f)
                    : MathF.Min(MathF.Max(waterMaxEdge, 0.1f), FluidWaterfallSubdivEdgeM);
                uint need = RustHost.FluidWaterSubdivWaterfallCount(
                    s.MirrorVertScratch.AsSpan(0, mirrorVertCount * mirrorStride), mirrorStride, mirrorVertCount,
                    s.MirrorIdxScratch.AsSpan(0, mirrorIdxCount), worldScale, subdivEdge);
                int avail = FluidSubdivMaxVerts - totalVerts;
                if (need > 0 && avail >= (int)need)
                {
                    int wantCap = totalVerts + (int)need;
                    if (s.SubdivVerts.Length < wantCap)
                        Array.Resize(ref s.SubdivVerts, wantCap);
                    int firstVert = totalVerts;
                    int written = RustHost.FluidWaterSubdivideWaterfall(
                        s.MirrorVertScratch.AsSpan(0, mirrorVertCount * mirrorStride), mirrorStride, mirrorVertCount,
                        s.MirrorIdxScratch.AsSpan(0, mirrorIdxCount), worldScale, subdivEdge,
                        (float)run.Slot, s.SubdivVerts.AsSpan(firstVert, (int)need));
                    if (written > 0)
                    {
                        totalVerts += written;
                        run.FirstVert = firstVert;
                        run.VertCount = written;
                    }
                }
            }

            // Mixed horizontal+waterfall tiles stay in the normal depth-writing water pass so flat pool
            // faces keep FFT/river optics & depth writes; sloped/vertical pixels shade via uFlFallSeg/Meta.
            if (isMixedWater) continue;

            float fallSpeed = RustHost.FluidWaterWaterfallDropSpeed(m.TopZ, m.BotZ);
            bool softAlpha = (m.Flags & FluidWater.WfMatchSoftAlpha) != 0;
            int ownTex = run.Tex;
            int poolTex = m.PoolTex > 0 ? m.PoolTex : (ownTex > 0 ? ownTex : fallbackTex);
            run.IsWaterfall = true;
            run.Tex = poolTex;
            run.AlphaTex = softAlpha && ownTex > 0 ? ownTex : 0;
            run.Flow = new Vector4(m.TopZ, m.BotZ, fallSpeed, run.AlphaTex > 0 ? 1f : 0f);
            run.FlowTune = new Vector4(run.FlowTune.X > 0.01f ? run.FlowTune.X : 1f,
                                       run.FlowTune.Y > 0.01f ? run.FlowTune.Y : 1f,
                                       FluidWater.FlowModeWaterfall,
                                       m.WaterfallIdx);
            waterfallRunCount++;
        }

        for (int mi = 0; mi < matchCount; mi++)
        {
            ref readonly CxFluidWaterfallCandMatch m = ref s.WfMatchScratch[mi];
            if ((m.Flags & FluidWater.WfMatchCapturedNonWater) == 0) continue;
            if (totalVerts >= FluidSubdivMaxVerts) break;

            int slot = m.Slot;
            int part = _oDbPart[slot];
            int recipe = _oDbRecipe[slot];
            int range = DrawRecipe.Range(recipe);
            ulong rangeSig = MeshArena.SigOf(range);
            if (!VkFluidEnsureRangeMirror(s, range, rangeSig, ref lastMirrorRange, ref lastMirrorSig,
                                          ref mirrorStride, ref mirrorVertCount, ref mirrorIdxCount)
                || mirrorVertCount < 3 || mirrorIdxCount < 3 || mirrorStride < 8)
                continue;

            ref readonly Matrix4x4 world = ref SceneDb.PartWorld[part];
            float sx = MathF.Sqrt(world.M11 * world.M11 + world.M12 * world.M12 + world.M13 * world.M13);
            float sy = MathF.Sqrt(world.M21 * world.M21 + world.M22 * world.M22 + world.M23 * world.M23);
            float sz = MathF.Sqrt(world.M31 * world.M31 + world.M32 * world.M32 + world.M33 * world.M33);
            float worldScale = MathF.Max(MathF.Max(sx, MathF.Max(sy, sz)), 0.1f);

            uint need = RustHost.FluidWaterSubdivWaterfallCount(
                s.MirrorVertScratch.AsSpan(0, mirrorVertCount * mirrorStride), mirrorStride, mirrorVertCount,
                s.MirrorIdxScratch.AsSpan(0, mirrorIdxCount), worldScale, FluidWaterfallSubdivEdgeM);
            if (need == 0) continue;
            int avail = FluidSubdivMaxVerts - totalVerts;
            if (avail < 3) break;
            int wantCap = (int)Math.Min((long)totalVerts + need, (long)FluidSubdivMaxVerts);
            if (s.SubdivVerts.Length < wantCap)
                Array.Resize(ref s.SubdivVerts, wantCap);

            int firstVert = totalVerts;
            int written = RustHost.FluidWaterSubdivideWaterfall(
                s.MirrorVertScratch.AsSpan(0, mirrorVertCount * mirrorStride), mirrorStride, mirrorVertCount,
                s.MirrorIdxScratch.AsSpan(0, mirrorIdxCount), worldScale, FluidWaterfallSubdivEdgeM,
                (float)slot, s.SubdivVerts.AsSpan(firstVert, Math.Min((int)need, avail)));
            if (written <= 0) continue;

            totalVerts += written;
            int ownTex = VkFluidResolveSlotTex(slot, part, recipe, 0);
            int poolTex = m.PoolTex > 0 ? m.PoolTex : (fallbackTex > 0 ? fallbackTex : ownTex);
            bool softAlpha = (m.Flags & FluidWater.WfMatchSoftAlpha) != 0;
            FluidWater.ResolveFlow(DrawRecipe.Mtr(recipe), out _, out Vector4 mtrTune, out _);
            float fallSpeed = RustHost.FluidWaterWaterfallDropSpeed(m.TopZ, m.BotZ);

            if (runCount >= s.SubdivRuns.Length)
                Array.Resize(ref s.SubdivRuns, Math.Max(32, s.SubdivRuns.Length * 2));
            s.SubdivRuns[runCount++] = new SubdivRun
            {
                Slot = slot,
                Tex = poolTex,
                AlphaTex = softAlpha && ownTex > 0 ? ownTex : 0,
                BlendKey = 0,
                Cull = CullMode.None,
                FirstVert = firstVert,
                VertCount = written,
                Flow = new Vector4(m.TopZ, m.BotZ, fallSpeed, softAlpha && ownTex > 0 ? 1f : 0f),
                FlowTune = new Vector4(mtrTune.X > 0.01f ? mtrTune.X : 1f,
                                       mtrTune.Y > 0.01f ? mtrTune.Y : 1f,
                                       FluidWater.FlowModeWaterfall,
                                       m.WaterfallIdx),
                Matter = FluidWater.ResolveMatter(DrawRecipe.Mtr(recipe)),
                FlowMapTex = 0,
                FlowMapName = "",
                IsWaterfall = true,
            };
            waterfallRunCount++;
        }
    }

    /// <summary>Pipeline for the post-horizontal-water waterfall pass: depth-tested (no depth write),
    /// standard alpha blending for soft rock/pool edge feathering, and two-sided culling.</summary>
    private static PipelineId VkFluidWaterfallPipe(VkBackend vk, VkFluidWaterState s, VkProg p)
    {
        if (!s.WaterfallPipe.IsNull) return s.WaterfallPipe;
        var d = new PipelineDesc
        {
            Vs = p.Vs,
            Fs = p.Fs,
            Layout = s.SubdivLayout,
            Topo = Topology.Triangles,
            Raster = new RasterState(CullMode.None),
            Depth = new DepthState(true, false, WorldDepth.NearerOrEqual),
            Label = "vk fluid waterfall",
        };
        d.Targets.ColorCount = 2;
        d.Targets.Colors[0] = Format.Rgba16F;
        d.Targets.Colors[1] = Format.R8;
        d.Targets.Depth = Format.D32F;
        d.Targets.Samples = 1;
        d.Blend[0] = new AttachmentBlend(true, BlendFactor.SrcAlpha, BlendFactor.OneMinusSrcAlpha,
                                         BlendFactor.One, BlendFactor.OneMinusSrcAlpha);
        d.Blend[1] = ReactiveBlend(p);
        s.WaterfallPipe = vk.CreatePipeline(in d);
        return s.WaterfallPipe;
    }

    /// <summary>Draw frustum-visible waterfall runs right after horizontal fluid water, capturing a
    /// conditional HDR color + depth snapshot first so crests, curtains, and plunge bases refract and
    /// depth-feather seamlessly against both terrain and the live horizontal fluid pools.</summary>
    private static void VkFluidWaterfallPass(
        VkBackend vk,
        CommandList cl,
        VkColourState c,
        VkFluidWaterState s,
        VkProg p,
        in Matrix4x4 vp,
        int* viewport,
        float near,
        float far,
        ReadOnlySpan<Vector4> planes,
        int fallbackTex,
        ExtenderLog log)
    {
        ref VkFluidArea a = ref s.Area.Current;
        if (a.WaterfallRunCount <= 0) return;

        int vw = viewport[2], vh = viewport[3];
        if (vw <= 0 || vh <= 0) return;

        // First check whether any waterfall run is actually visible in frustum before copying HDR/Depth.
        bool anyVisible = false;
        for (int r = 0; r < a.SubdivRunCount; r++)
        {
            ref SubdivRun run = ref s.SubdivRuns[r];
            if (!run.IsWaterfall || run.VertCount <= 0) continue;
            if (!VkFluidRunVisible(run.Slot, out int part, out int recipe)) continue;
            if (VkFluidTryPartWorldSphere(recipe, in SceneDb.PartWorld[part], out Vector3 rc, out float rr)
                && !FluidSphereInFrustum(planes, rc, rr + FluidWaveCullMargin))
                continue;
            anyVisible = true;
            break;
        }
        if (!anyVisible) return;

        VkWaterState w = _vkWater;
        if (!w.Ready || w.Col.IsNull || w.Dep.IsNull) return;
        PipelineId wfPipe = VkFluidWaterfallPipe(vk, s, p);
        if (wfPipe.IsNull) return;

        cl.BeginLabel("fluid waterfalls"u8);
        var region = new ImageRegion(0, 0, 0, 0);
        cl.CopyImage(new CopyImageCmd(c.Hdr, region, w.Col, region, vw, vh, 1));
        cl.CopyImage(new CopyImageCmd(c.Depth, region, w.Dep, region, vw, vh, 1));
        cl.ReadImages([w.Col, w.Dep]);

        int arena0 = c.ArenaUsed;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try { VkFluidWaterTerms(p, in vp, viewport, near, far); }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(p.Block);
        int pass = VkArenaPass();
        if (loose < 0 || pass < 0)
        {
            cl.EndLabel();
            return;
        }

        CommandList side = s.WaterfallSide ??= new CommandList("vulkan fluid waterfalls", WaterArenaBytes, log);
        side.Reset();
        side.SetViewport(0, 0, vw, vh);
        var push = new VkBatchPush { AlphaCut = AlloyClasses.Discard((byte)AlloyClass.Water) };
        side.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<VkBatchPush>(in push)));
        side.BindVertexBuffer(s.SubdivVbo);
        var depthState = new DepthState(true, false, WorldDepth.NearerOrEqual);

        Vector4 stagedFlow = new(float.NaN), stagedTune = new(float.NaN), stagedMatter = new(float.NaN);
        Span<ImageBinding> alphaOwn = stackalloc ImageBinding[1];
        bool drewAny = false;

        for (int r = 0; r < a.SubdivRunCount; r++)
        {
            ref SubdivRun run = ref s.SubdivRuns[r];
            if (!run.IsWaterfall || run.VertCount <= 0) continue;
            if (!VkFluidRunVisible(run.Slot, out int part, out int recipe)) continue;
            if (VkFluidTryPartWorldSphere(recipe, in SceneDb.PartWorld[part], out Vector3 rc, out float rr)
                && !FluidSphereInFrustum(planes, rc, rr + FluidWaveCullMargin))
                continue;

            int poolTex = run.Tex > 0 ? run.Tex : VkFluidResolveSlotTex(run.Slot, part, recipe, fallbackTex);
            int alphaTex = run.AlphaTex;
            if (alphaTex == 0 && run.Flow.W > 0.5f)
                alphaTex = VkFluidResolveSlotTex(run.Slot, part, recipe, 0);
            Vector4 runFlow = new(run.Flow.X, run.Flow.Y, run.Flow.Z, alphaTex > 0 ? 1f : 0f);
            Vector4 runTune = run.FlowTune;

            if (runFlow != stagedFlow || runTune != stagedTune || run.Matter != stagedMatter)
            {
                LooseBlock.Capture(p.Members, p.Block);
                try
                {
                    LooseBlock.Set(s.FlowLoc, runFlow.X, runFlow.Y, runFlow.Z, runFlow.W);
                    LooseBlock.Set(s.FlowTuneLoc, runTune.X, runTune.Y, runTune.Z, runTune.W);
                    LooseBlock.Set(s.MatterLoc, run.Matter.X, run.Matter.Y, run.Matter.Z, run.Matter.W);
                }
                finally { LooseBlock.EndCapture(); }
                int nextLoose = VkArena(p.Block);
                if (nextLoose < 0) continue;
                loose = nextLoose;
                stagedFlow = runFlow;
                stagedTune = runTune;
                stagedMatter = run.Matter;
            }

            ReadOnlySpan<ImageBinding> sampledOwn = default;
            if (alphaTex > 0)
            {
                ImageId aImg = VkTextures.Image(alphaTex);
                if (!aImg.IsNull)
                {
                    alphaOwn[0] = new ImageBinding(TextureSlots.FluidFlowMap, aImg, VkTextures.SamplerId(alphaTex));
                    sampledOwn = alphaOwn;
                }
            }

            VkBindSet(side, p, c, loose, pass, c.Slots, poolTex, default, default, sampledOwn, VkBindBy.Colour);
            side.SetPipeline(wfPipe);
            side.SetDepthState(depthState);
            side.SetRasterState(new RasterState(CullMode.None));
            side.Draw(run.VertCount, 1, run.FirstVert);
            Counters._batches++;
            Counters._draws++;
            Counters._drawsByClass[(byte)AlloyClass.Water]++;
            drewAny = true;
        }

        if (drewAny)
        {
            ReadOnlySpan<ColorAttachment> colors = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), VkReactiveAttach(c)];
            var depth = new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
            VkFlushPass(cl, side, arena0, new RenderPassDesc(colors, depth), writesDepth: false);
        }
        cl.EndLabel();
    }
}
