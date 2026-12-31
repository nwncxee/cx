using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

internal static partial class FluidWater
{
    /// <summary>Maximum simultaneously tracked submerged or drying world objects (matches Rust <c>MAX_WET_OBJECTS</c>).</summary>
    internal const int MaxWetObjects = 128;

    private const float WaterBoxPadXY = 0.15f;
    private const float SubmergeMinM = 0.05f;
    private const float SubmergeMaxM = 6.0f;
    private const ObjFlag WetExcludeFlags = ObjFlag.Tile | ObjFlag.Sky | ObjFlag.Gui | ObjFlag.FogTint | ObjFlag.Border;

    internal static short[] NewWetSlotMap()
    {
        var map = new short[SceneDb.MaxObjects];
        Array.Fill(map, (short)-1);
        return map;
    }

    /// <summary>True when at least one world object currently carries water submersion wetness.</summary>
    internal static bool HasAnyWet => _s.WetCount > 0;

    /// <summary>Does any object carry a word that a record takes: water, or the blood on a weapon?</summary>
    internal static bool HasAnyWord => HasAnyWet || Spills.AnyBlood;

    /// <summary>Off-device only: root object <paramref name="o"/> wears the wet bits <paramref name="upper"/>, or none.</summary>
    internal static void WetForCheck(int o, uint upper)
    {
        FluidWaterState s = _s;
        uint was = s.WetUpperByObj[o];
        s.WetUpperByObj[o] = upper;
        s.WetCount += (upper != 0u ? 1 : 0) - (was != 0u ? 1 : 0);
        if (was == 0u && upper != 0u) s.WetClock++;
    }

    /// <summary>A word with this bit speaks of the blood on the object itself, which rides on another, and not of water
    /// (Rust <c>BLOOD</c>).</summary>
    private const uint BloodBit = 1u << 31;

    /// <summary>Object <paramref name="o"/> carries blood as <paramref name="word"/> says, or none for 0. True when that is news.</summary>
    internal static bool Bloody(int o, uint word)
    {
        uint[] words = _s.WetUpperByObj;
        if ((uint)o >= (uint)SceneDb.MaxObjects || words[o] == word || word == 0u && (words[o] & BloodBit) == 0u) return false;
        words[o] = word;
        return true;
    }

    /// <summary>Monotonic clock bumped whenever a dry object acquires non-zero water submersion wetness.</summary>
    internal static int WetClock => _s.WetClock;

    /// <summary>True when at least one recently-emerged wet object is actively dripping water droplets.</summary>
    internal static bool HasActiveDrips => _s.WetDripCount > 0;

    /// <summary>Number of cached horizontal water tile AABBs published for the current area.</summary>
    internal static int WaterBoxCount => _s.WaterBoxCount;

    /// <summary>Number of currently tracked submerged or drying objects.</summary>
    internal static int WetObjectCount => _s.WetCount;

    /// <summary>True when the camera XY currently falls over a cached water tile box.</summary>
    internal static bool CameraOverWater => _s.CamOverWater;

    /// <summary>True when the camera is over water and near or below the wave surface band.</summary>
    internal static bool CameraNearWater => _s.CamNearWater;

    /// <summary>True when underwater, split-lens, or wet-lens camera post-processing should run this frame.</summary>
    internal static bool CameraUnderwaterActive => _s.CamUnderwaterActive;

    /// <summary>Active water surface elevation (m) under the camera, or scene reference water Z when dry.</summary>
    internal static float CameraWaterZ => _s.CamWaterZ;

    /// <summary>The diffuse texture of that water, whose average is the colour the lens sees by; none away from water.</summary>
    internal static TexId CameraWaterDiffuse => _s.CamDiffuse;

    /// <summary>Normalized wet-lens droplet runoff intensity in <c>[0, 1]</c> after emerging from water.</summary>
    internal static float CameraLensWet => _s.CamLensWet;

    /// <summary>Normalized camera lens submersion fraction in <c>[0, 1]</c> across the near-plane and wave band.</summary>
    internal static float CameraSubmergeFrac => _s.CamSubmergeFrac;

    /// <summary>Underwater audio low-pass muffle amount in <c>[0, 1]</c> (0 above water, 1 fully submerged).</summary>
    internal static float CameraAudioMuffle => _s.CamAudioMuffle;

    private static void ClearCameraUnderwater(FluidWaterState s)
    {
        s.CamOverWater = false;
        s.CamNearWater = false;
        s.CamUnderwaterActive = false;
        s.CamWaterZ = 0f;
        s.CamDiffuse = default;
        s.CamLensWet = 0f;
        s.CamSubmergeFrac = 0f;
        s.CamAudioMuffle = 0f;
        s.CamLensWetMs = 0u;
    }

    /// <summary>Track camera lens water submersion, split-lens activity, and emerging wet-lens droplet runoff
    /// via Verus-verified Rust. Hot: allocates nothing.</summary>
    internal static void UpdateCamera(Vector3 eyePos, float near, float fovY, float dt = -1f)
    {
        FluidWaterState s = _s;
        if (!Active || !float.IsFinite(eyePos.X + eyePos.Y + eyePos.Z))
        {
            ClearCameraUnderwater(s);
            return;
        }

        float stepDt = dt >= 0f ? (float.IsFinite(dt) ? Math.Clamp(dt, 0f, 1f) : 0f) : s.LastFrameDt;
        float safeNear = float.IsFinite(near) ? Math.Clamp(near, 0.05f, 2f) : 0.25f;
        float safeFov = float.IsFinite(fovY) ? Math.Clamp(fovY, 0.2f, 2.6f) : 1.0f;
        float nearHalfH = safeNear * MathF.Tan(safeFov * 0.5f);
        float padXY = Math.Clamp(safeNear * 0.85f, 0.12f, 0.50f);

        bool overWater = false;
        float waterZ = s.RefWaterZ;
        TexId diffuse = default;
        int boxCount = s.WaterBoxCount;
        if (boxCount > 0)
        {
            FluidWaterBox[] boxes = s.WaterBoxes;
            float bestZ = float.NegativeInfinity;
            for (int i = 0; i < boxCount; i++)
            {
                ref FluidWaterBox b = ref boxes[i];
                if (eyePos.X < b.MinX - padXY || eyePos.X > b.MaxX + padXY
                    || eyePos.Y < b.MinY - padXY || eyePos.Y > b.MaxY + padXY)
                    continue;
                if (!float.IsFinite(b.WaterZ)) continue;
                if (!overWater || b.WaterZ > bestZ)
                {
                    bestZ = b.WaterZ;
                    diffuse = b.Diffuse;
                    overWater = true;
                }
            }
            if (overWater) waterZ = bestZ;
        }

        const int waveAmpMm = 650; // conservative wave crest ceiling (mm)
        int camZMm = (int)MathF.Round(Math.Clamp(eyePos.Z * 1000f, -500_000f, 500_000f));
        int waterZMm = (int)MathF.Round(Math.Clamp(waterZ * 1000f, -500_000f, 500_000f));
        int nearHalfHMm = (int)MathF.Round(Math.Clamp(nearHalfH * 1000f, 10f, 2000f));
        uint dtMs = (uint)MathF.Round(Math.Clamp(stepDt * 1000f, 0f, 5000f));

        uint subMilli = overWater
            ? RustHost.FluidWaterCameraSubmergeFracMilli(camZMm, waterZMm, nearHalfHMm, waveAmpMm)
            : 0u;
        // Audio uses a tighter physical ear-depth band (±20 cm around waterZ) so dry air above calm
        // water never muffles while dipping even 14 cm below a shallow stream reaches full muffle.
        uint audioSubMilli = overWater
            ? RustHost.FluidWaterCameraSubmergeFracMilli(camZMm, waterZMm, 120, 80)
            : 0u;
        uint nextWetMs = Water.WetLens.V
            ? RustHost.FluidWaterStepCameraLensWet(s.CamLensWetMs, subMilli, dtMs)
            : 0u;
        if (Water.WetLens.V && s.WaterfallCount > 0 && subMilli < 50u)
        {
            float camSpray = RustHost.FluidWaterSampleWaterfallSpray(
                eyePos.X, eyePos.Y, eyePos.Z,
                s.WaterfallLines.AsSpan(0, s.WaterfallCount),
                s.LastWindX, s.LastWindY, s.LastWindSpeed);
            if (camSpray > 0.18f)
            {
                uint targetMs = (uint)MathF.Round(Math.Clamp(camSpray * 2400f, 0f, 2600f));
                uint sprayGain = (uint)MathF.Round(dtMs * (0.85f + camSpray * 2.2f));
                if (nextWetMs < targetMs)
                    nextWetMs = Math.Min(targetMs, nextWetMs + sprayGain);
            }
        }
        bool active = RustHost.FluidWaterCameraUnderwaterActive(
            overWater, camZMm, waterZMm, nearHalfHMm, waveAmpMm, nextWetMs);

        s.CamOverWater = overWater;
        s.CamWaterZ = overWater ? waterZ : s.RefWaterZ;
        s.CamDiffuse = diffuse;
        s.CamLensWetMs = nextWetMs;
        s.CamLensWet = nextWetMs * (1f / 4500f);
        s.CamSubmergeFrac = subMilli * 0.001f;
        s.CamAudioMuffle = RustHost.FluidWaterUnderwaterAudioMuffleMilli(audioSubMilli) * 0.001f;
        s.CamUnderwaterActive = active;
        s.CamNearWater = overWater && eyePos.Z < waterZ + nearHalfH + 1.15f;
    }

    /// <summary>Replace the cached area water tile AABBs (called once per area from <c>VkFluidSubdivSync</c>).</summary>
    internal static void SetWaterBoxes(ReadOnlySpan<FluidWaterBox> boxes)
    {
        FluidWaterState s = _s;
        int n = boxes.Length;
        if (n <= 0)
        {
            s.WaterBoxCount = 0;
            s.HasWaterUnion = false;
            return;
        }
        if (s.WaterBoxes.Length < n)
            Array.Resize(ref s.WaterBoxes, Math.Max(32, n));
        boxes.CopyTo(s.WaterBoxes);
        s.WaterBoxCount = n;
        BuildWaterGrid(s);
        float minX = float.MaxValue, maxX = float.MinValue, minY = float.MaxValue, maxY = float.MinValue;
        for (int i = 0; i < n; i++)
        {
            ref readonly FluidWaterBox b = ref boxes[i];
            if (!float.IsFinite(b.MinX + b.MaxX + b.MinY + b.MaxY)) continue;
            if (b.MinX < minX) minX = b.MinX;
            if (b.MaxX > maxX) maxX = b.MaxX;
            if (b.MinY < minY) minY = b.MinY;
            if (b.MaxY > maxY) maxY = b.MaxY;
        }
        if (maxX > minX && maxY > minY)
            SetWaterUnionBounds(minX, maxX, minY, maxY);
    }

    /// <summary>True when root object <paramref name="rootObjIdx"/> currently has non-zero submersion wetness.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool IsObjectWet(int rootObjIdx)
        => (uint)rootObjIdx < (uint)SceneDb.MaxObjects && _s.WetUpperByObj[rootObjIdx] != 0u;

    /// <summary>Pack <paramref name="rootObjIdx"/>'s submersion wetness (bits 4..9) and world waterline Z
    /// (bits 10..23) into <paramref name="baseExt2Y"/> while preserving <c>CxOrm</c>/<c>CxFootprints</c>
    /// bits 0..3. Hot: allocation-free and thread-safe for parallel staging workers.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static float PackExt2Y(float baseExt2Y, int rootObjIdx)
    {
        FluidWaterState s = _s;
        if (s.WetCount == 0 || (uint)rootObjIdx >= (uint)SceneDb.MaxObjects)
            return baseExt2Y;
        uint upper = s.WetUpperByObj[rootObjIdx];
        if (upper == 0u) return baseExt2Y;
        uint low4 = (uint)(int)baseExt2Y & 0xFu;
        return (float)(low4 | upper);
    }

    /// <summary>Read live wetness and world waterline Z for root object <paramref name="rootObjIdx"/> (diagnostics/SelfCheck).</summary>
    internal static bool TryGetWetState(int rootObjIdx, out float wetness, out float wetTopZ, out float dripRate, out bool inWater)
    {
        FluidWaterState s = _s;
        if ((uint)rootObjIdx < (uint)SceneDb.MaxObjects)
        {
            int slot = s.WetSlotByObj[rootObjIdx];
            if ((uint)slot < (uint)s.WetCount && s.WetEntries[slot].ObjIdx == rootObjIdx)
            {
                ref WetObjectEntry e = ref s.WetEntries[slot];
                wetness = e.Wetness;
                wetTopZ = e.WetTopZ;
                dripRate = e.DripRate;
                inWater = e.InWater;
                return true;
            }
        }
        wetness = wetTopZ = dripRate = 0f;
        inWater = false;
        return false;
    }

    private static void ClearWetness(FluidWaterState s)
    {
        for (int i = 0; i < s.WetCount; i++)
        {
            int o = s.WetEntries[i].ObjIdx;
            if ((uint)o < (uint)SceneDb.MaxObjects)
            {
                s.WetSlotByObj[o] = -1;
                s.WetUpperByObj[o] = 0u;
            }
            s.WetEntries[i] = default;
        }
        s.WetCount = 0;
        s.WetDripCount = 0;
    }

    private static void RemoveWetAt(FluidWaterState s, int idx)
    {
        int o = s.WetEntries[idx].ObjIdx;
        if ((uint)o < (uint)SceneDb.MaxObjects && s.WetSlotByObj[o] == idx)
        {
            s.WetSlotByObj[o] = -1;
            s.WetUpperByObj[o] = 0u;
        }
        int last = --s.WetCount;
        if (idx != last)
        {
            s.WetEntries[idx] = s.WetEntries[last];
            int movedObj = s.WetEntries[idx].ObjIdx;
            if ((uint)movedObj < (uint)SceneDb.MaxObjects)
                s.WetSlotByObj[movedObj] = (short)idx;
        }
        s.WetEntries[last] = default;
    }

    /// <summary>Allocate a slot in <see cref="FluidWaterState.WetEntries"/>, prioritizing creatures over
    /// static/dynamic non-creatures when the table is full.</summary>
    private static int AllocWetSlot(FluidWaterState s, bool isCreature)
    {
        if (s.WetCount < MaxWetObjects)
            return s.WetCount++;

        int victim = -1;
        uint lowestLevel = uint.MaxValue;
        for (int i = 0; i < s.WetCount; i++)
        {
            ref WetObjectEntry e = ref s.WetEntries[i];
            if (isCreature && !e.IsCreature)
            {
                if (e.LevelMs < lowestLevel)
                {
                    lowestLevel = e.LevelMs;
                    victim = i;
                }
            }
            else if (!e.InWater && e.IsCreature == isCreature && e.LevelMs < lowestLevel)
            {
                lowestLevel = e.LevelMs;
                victim = i;
            }
        }
        if (victim < 0) return -1;

        int oldObj = s.WetEntries[victim].ObjIdx;
        if ((uint)oldObj < (uint)SceneDb.MaxObjects && s.WetSlotByObj[oldObj] == victim)
        {
            s.WetSlotByObj[oldObj] = -1;
            s.WetUpperByObj[oldObj] = 0u;
        }
        s.WetEntries[victim] = default;
        return victim;
    }

    private static bool SampleWaterSubmersion(FluidWaterState s, float x, float y, float baseZ, out float submersionM)
    {
        submersionM = 0f;
        if (s.WaterBoxCount <= 0) return false;
        FluidWaterBox[] boxes = s.WaterBoxes;
        float bestSub = 0f;
        bool hit = false;
        foreach (uint i in WaterBoxesAt(s, x, y))
        {
            ref FluidWaterBox b = ref boxes[i];
            if (x < b.MinX - WaterBoxPadXY || x > b.MaxX + WaterBoxPadXY
                || y < b.MinY - WaterBoxPadXY || y > b.MaxY + WaterBoxPadXY)
                continue;
            float sub = b.WaterZ - baseZ;
            if (sub >= SubmergeMinM && sub <= SubmergeMaxM && (!hit || sub > bestSub))
            {
                bestSub = sub;
                hit = true;
            }
        }
        if (hit) submersionM = bestSub;
        return hit;
    }

    private static void ReadObjectBounds(int o, bool isCreature, out Vector3 pos, out float baseZ, out float radius)
    {
        pos = SceneDb.ObjWorld[o].Translation;
        baseZ = pos.Z;
        if (isCreature)
        {
            float sr = SceneDb.ObjSphere[o].W;
            radius = sr > 0.1f && float.IsFinite(sr) ? Math.Clamp(sr * 0.35f, 0.28f, 0.95f) : 0.42f;
            return;
        }
        Vector3 bmin = SceneDb.HitObjBMin[o];
        Vector3 bmax = SceneDb.HitObjBMax[o];
        if (bmin.Z <= bmax.Z && float.IsFinite(bmin.X + bmin.Y + bmin.Z + bmax.X + bmax.Y + bmax.Z))
        {
            baseZ = MathF.Min(baseZ, bmin.Z);
            float spanXY = MathF.Max(bmax.X - bmin.X, bmax.Y - bmin.Y);
            radius = Math.Clamp(spanXY * 0.35f, 0.25f, 1.1f);
            return;
        }
        float r = SceneDb.ObjSphere[o].W;
        radius = r > 0.1f && float.IsFinite(r) ? Math.Clamp(r * 0.45f, 0.25f, 1.1f) : 0.45f;
    }

    private static void StepWetEntry(
        FluidWaterState s,
        int slot,
        DbId id,
        int o,
        bool isCreature,
        float x,
        float y,
        float baseZ,
        float radius,
        bool inWater,
        float submersionM,
        float dt,
        int frameSeq)
    {
        ref WetObjectEntry e = ref s.WetEntries[slot];
        if (!RustHost.FluidWaterStepWetness(
                e.LevelMs, e.LineRelMm, dt, inWater, submersionM, baseZ, out CxFluidWetStep step))
            return;

        uint upperBits = step.WetQ > 0u
            ? RustHost.FluidWaterPackWetExt2Y(0u, step.LevelMs, step.WetTopZ)
            : 0u;

        e.ObjId = id;
        e.ObjIdx = o;
        e.LevelMs = step.LevelMs;
        e.LineRelMm = step.LineRelMm;
        e.UpperBits = upperBits;
        e.Wetness = step.Wetness;
        e.WetTopZ = step.WetTopZ;
        e.DripRate = step.DripRate;
        e.PosX = x;
        e.PosY = y;
        e.BaseZ = baseZ;
        e.Radius = radius;
        e.InWater = inWater && submersionM >= SubmergeMinM;
        e.IsCreature = isCreature;
        e.LastSeenFrame = frameSeq;

        uint prevUpper = s.WetUpperByObj[o];
        s.WetSlotByObj[o] = (short)slot;
        s.WetUpperByObj[o] = upperBits;
        if (prevUpper == 0u && upperBits != 0u) s.WetClock++;
    }

    /// <summary>Detect water submersion for this frame's water candidates (creatures and non-tile objects), and step
    /// 60-second drying and dripping rates via Verus-verified Rust. Hot: allocates nothing.</summary>
    private static void StepWetness(FluidWaterState s, DbId scene, int frameSeq, float dt)
    {
        int boxCount = s.WaterBoxCount;
        ReadOnlySpan<DbId> objs = s.Grid.Cand.AsSpan(0, s.Grid.CandCount);

        if (boxCount > 0 || s.WaterfallCount > 0 || s.WetCount > 0)
        {
            ReadOnlySpan<CxFluidWaterfallLine> wfLines = s.WaterfallCount > 0
                ? s.WaterfallLines.AsSpan(0, s.WaterfallCount)
                : default;
            foreach (DbId id in objs)
            {
                int o = id.Index;
                ObjFlag flags = SceneDb.ObjFlags[o];
                if ((flags & WetExcludeFlags) != 0) continue;
                if ((SceneDb.HitObjClass[o] & 1) != 0) continue; // skip VFX / effect models

                bool isCreature = (flags & ObjFlag.Creature) != 0;
                int existing = s.WetSlotByObj[o];
                bool tracked = (uint)existing < (uint)s.WetCount && s.WetEntries[existing].ObjId == id;

                ReadObjectBounds(o, isCreature, out Vector3 pos, out float baseZ, out float radius);
                if (!float.IsFinite(pos.X + pos.Y + baseZ)) continue;

                float subM = 0f;
                bool inWater = boxCount > 0 && SampleWaterSubmersion(s, pos.X, pos.Y, baseZ, out subM);
                if (!inWater && !wfLines.IsEmpty)
                {
                    float spray = RustHost.FluidWaterSampleWaterfallSpray(
                        pos.X, pos.Y, baseZ + 0.65f, wfLines, s.LastWindX, s.LastWindY, s.LastWindSpeed);
                    if (spray > 0.15f)
                    {
                        inWater = true;
                        subM = isCreature ? 1.75f : 1.15f;
                    }
                }
                if (!inWater && !tracked) continue;

                int slot = tracked ? existing : AllocWetSlot(s, isCreature);
                if (slot < 0) continue;

                StepWetEntry(s, slot, id, o, isCreature, pos.X, pos.Y, baseZ, radius,
                             inWater, inWater ? subM : 0f, dt, frameSeq);
            }
        }

        // Compact expired entries and advance any tracked wet object not visited in the scene walk above.
        int dripCount = 0;
        for (int i = s.WetCount - 1; i >= 0; i--)
        {
            ref WetObjectEntry e = ref s.WetEntries[i];
            if (e.LastSeenFrame != frameSeq)
            {
                if (!SceneDb.Objects.Valid(e.ObjId) || SceneDb.ObjScene[e.ObjIdx].Value != scene.Value)
                {
                    RemoveWetAt(s, i);
                    continue;
                }
                ReadObjectBounds(e.ObjIdx, e.IsCreature, out Vector3 pos, out float baseZ, out float radius);
                float px = float.IsFinite(pos.X) ? pos.X : e.PosX;
                float py = float.IsFinite(pos.Y) ? pos.Y : e.PosY;
                float bz = float.IsFinite(baseZ) ? baseZ : e.BaseZ;
                StepWetEntry(s, i, e.ObjId, e.ObjIdx, e.IsCreature, px, py, bz, radius,
                             inWater: false, submersionM: 0f, dt, frameSeq);
            }
            if (s.WetEntries[i].LevelMs == 0u)
            {
                RemoveWetAt(s, i);
                continue;
            }
            if (!s.WetEntries[i].InWater && s.WetEntries[i].DripRate > 0f)
                dripCount++;
        }
        s.WetDripCount = dripCount;
    }

    /// <summary>A drop leaves its body at least this far above the feet, or it would land as it comes up, m.</summary>
    private const float DripClearM = 0.14f;

    /// <summary>How far round the spot it leaves from a drop comes up, m. Past the 0.01 that marks a dripping mover.</summary>
    private const float DripSpotM = 0.02f;

    /// <summary>Append emerging dripping objects into unused <c>uFlMoverPos/Vel</c> slots using negative radius
    /// (<c>mp.w &lt; -0.01</c>, skipped by <c>cx_flrip_cs</c> and read by <c>cx_flpart_cs</c>): a drop comes up within that
    /// radius of xy and between the heights <c>mv.w</c> and <c>mv.x</c>. That is one spot of the body as it is posed, another
    /// one each frame; a thing with no mesh to pose drips round its middle, no higher than its box.</summary>
    private static int AppendDripMovers(FluidWaterState s, int count)
    {
        if (count >= MaxMovers || s.WetDripCount <= 0) return count;

        // Pass 1: prioritize dripping creatures (player & NPCs), Pass 2: dripping non-creature objects.
        for (int pass = 0; pass < 2 && count < MaxMovers; pass++)
        {
            bool wantCreature = pass == 0;
            for (int i = 0; i < s.WetCount && count < MaxMovers; i++)
            {
                ref WetObjectEntry e = ref s.WetEntries[i];
                if (e.IsCreature != wantCreature || e.InWater || e.DripRate <= 0f || !SceneDb.ObjVisible[e.ObjIdx]) continue;
                float lo = e.BaseZ + DripClearM, hi = e.WetTopZ;
                if (DbAnim.SurfaceSpot(e.ObjId, lo, hi, (uint)e.LastSeenFrame, out Vector3 at, out int parts))
                {
                    s.MoverPos[count] = new Vector4(at.X, at.Y, e.BaseZ, -DripSpotM);
                    s.MoverVel[count] = new Vector4(at.Z, e.Wetness, e.DripRate, at.Z);
                }
                else if (parts == 0)
                {
                    float boxTop = SceneDb.HitObjBMax[e.ObjIdx].Z;
                    if (SceneDb.HitObjBMin[e.ObjIdx].Z <= boxTop) hi = MathF.Min(hi, boxTop);
                    s.MoverPos[count] = new Vector4(e.PosX, e.PosY, e.BaseZ, -Math.Clamp(e.Radius, 0.25f, 1.2f));
                    s.MoverVel[count] = new Vector4(MathF.Max(hi, lo + 0.16f), e.Wetness, e.DripRate, lo);
                }
                else continue;
                count++;
            }
        }
        return count;
    }
}
