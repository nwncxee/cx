using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Live per-object wave buoyancy spring-damper and GPU probe state tracked by <see cref="FluidWater"/>.</summary>
internal struct BuoyancyEntry
{
    public DbId ObjId;
    public int ObjIdx;
    public float PosX, PosY, BaseZ, WaterZ, Radius, RefHeight, GroundClearance;
    public float WaveZ, SlopeX, SlopeY;
    public float BobZ, BobVelZ, TiltX, TiltVelX, TiltY, TiltVelY;
    public int FlowMode;
    public bool HasAuthFlow, IsCreature, WantProbe, IsBobbing;
    public int LastSeenFrame;
    public Matrix4x4 DeltaMatrix;
}

internal static partial class FluidWater
{
    /// <summary>Maximum simultaneously tracked bobbing or wave-probed world objects (matches Rust <c>MAX_BUOYANCY_OBJECTS</c>).</summary>
    internal const int MaxBuoyancyObjects = 128;

    internal const string ShdBobCs = "cx_flbob_cs";

    private const ObjFlag BuoyExcludeFlags = ObjFlag.Tile | ObjFlag.Sky | ObjFlag.Gui | ObjFlag.FogTint;
    private const byte BuoyKindNone = 0, BuoyKindVertical = 1, BuoyKindMatrix = 2;

    /// <summary>True while wave buoyancy runs, which is whenever fluid water does: what bobs is the server's to say
    /// (per-instance <c>CxBuoyancy</c>, <c>placeables.2da</c>, <c>cx_water.2da</c>), so the player has no switch.</summary>
    internal static bool BuoyancyActive => Active;

    /// <summary>True when at least one object currently has a non-zero buoyancy offset or tilt.</summary>
    internal static bool HasAnyBob => _s.BuoyActiveCount > 0 || _s.RaisedCount > 0;

    /// <summary>Draws object <paramref name="o"/> and what rides on it <paramref name="z"/> metres higher than it is, until
    /// <see cref="Lower"/>: a marker lies on top of the snow. False for what floats, which is the water's to move.</summary>
    internal static bool Raise(int o, float z)
    {
        FluidWaterState s = _s;
        if ((uint)o >= (uint)SceneDb.MaxObjects || s.BuoySlotByObj[o] >= 0) return false;
        s.BuoyZByObj[o] = z;
        if (s.BuoyKindByObj[o] == BuoyKindVertical) return true;
        s.BuoyKindByObj[o] = BuoyKindVertical;
        s.RaisedCount++;
        s.BuoyancyClock++;
        return true;
    }

    /// <summary>Metres object <paramref name="o"/> is drawn above where it is.</summary>
    internal static float RaisedBy(int o) => _s.BuoyKindByObj[o] == BuoyKindNone ? 0f : _s.BuoyZByObj[o];

    /// <summary>Draws object <paramref name="o"/>, which was raised, where it is again.</summary>
    internal static void Lower(int o)
    {
        FluidWaterState s = _s;
        s.RaisedCount--;
        s.BuoyancyClock++;
        if (s.BuoySlotByObj[o] < 0) (s.BuoyKindByObj[o], s.BuoyZByObj[o]) = (BuoyKindNone, 0f);
    }

    /// <summary>Total number of currently tracked buoyancy entries (probed or settling).</summary>
    internal static int BuoyancyCount => _s.BuoyCount;

    /// <summary>Number of objects requesting a GPU wave-height/slope probe this frame.</summary>
    internal static int BuoyancyProbeCount => _s.BuoyProbeCount;

    /// <summary>Monotonic clock bumped when an object transitions between stationary and bobbing.</summary>
    internal static int BuoyancyClock => _s.BuoyancyClock;

    /// <summary>True when root object <paramref name="rootObjIdx"/> currently carries a buoyancy offset or tilt.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool IsObjectBobbing(int rootObjIdx)
        => (uint)rootObjIdx < (uint)SceneDb.MaxObjects && _s.BuoyKindByObj[rootObjIdx] != BuoyKindNone;

    /// <summary>Apply root object <paramref name="rootObjIdx"/>'s live wave bobbing offset or rigid waterline tilt
    /// to a staged draw matrix (<paramref name="model"/>). Hot: allocation-free, never mutates <c>SceneDb</c>.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static void ApplyBuoyancyModel(int rootObjIdx, ref Matrix4x4 model)
    {
        FluidWaterState s = _s;
        if (s.BuoyActiveCount == 0 || (uint)rootObjIdx >= (uint)SceneDb.MaxObjects) return;
        byte k = s.BuoyKindByObj[rootObjIdx];
        if (k == BuoyKindNone) return;
        if (k == BuoyKindVertical) model.M43 += s.BuoyZByObj[rootObjIdx];
        else model *= s.BuoyMatByObj[rootObjIdx];
    }

    /// <summary>Off-device only: root object <paramref name="o"/> rides <paramref name="z"/> higher, or is moved by <paramref name="by"/>, or lies still.</summary>
    internal static void BobForCheck(int o, float z, Matrix4x4? by)
    {
        FluidWaterState s = _s;
        byte was = s.BuoyKindByObj[o], now = by != null ? BuoyKindMatrix : z != 0f ? BuoyKindVertical : BuoyKindNone;
        (s.BuoyKindByObj[o], s.BuoyZByObj[o], s.BuoyMatByObj[o]) = (now, z, by ?? Matrix4x4.Identity);
        s.BuoyActiveCount += (now != BuoyKindNone ? 1 : 0) - (was != BuoyKindNone ? 1 : 0);
        if (was != now) s.BuoyancyClock++;
    }

    /// <summary>Read live buoyancy state for root object <paramref name="rootObjIdx"/> (diagnostics/SelfCheck).</summary>
    internal static bool TryGetBuoyancyState(
        int rootObjIdx, out float bobZ, out float tiltX, out float tiltY, out float refHeight, out bool wantProbe, out bool active)
    {
        FluidWaterState s = _s;
        if ((uint)rootObjIdx < (uint)SceneDb.MaxObjects)
        {
            int slot = s.BuoySlotByObj[rootObjIdx];
            if ((uint)slot < (uint)s.BuoyCount && s.BuoyEntries[slot].ObjIdx == rootObjIdx)
            {
                ref BuoyancyEntry e = ref s.BuoyEntries[slot];
                bobZ = e.BobZ;
                tiltX = e.TiltX;
                tiltY = e.TiltY;
                refHeight = e.RefHeight;
                wantProbe = e.WantProbe;
                active = e.IsBobbing;
                return true;
            }
        }
        bobZ = tiltX = tiltY = refHeight = 0f;
        wantProbe = active = false;
        return false;
    }

    private static void ClearBuoyancy(FluidWaterState s)
    {
        bool hadActive = s.BuoyActiveCount > 0;
        for (int i = 0; i < s.BuoyCount; i++)
        {
            int o = s.BuoyEntries[i].ObjIdx;
            if ((uint)o < (uint)SceneDb.MaxObjects)
            {
                s.BuoySlotByObj[o] = -1;
                s.BuoyKindByObj[o] = BuoyKindNone;
                s.BuoyZByObj[o] = 0f;
                s.BuoyMatByObj[o] = Matrix4x4.Identity;
            }
            s.BuoyEntries[i] = default;
        }
        s.BuoyCount = 0;
        s.BuoyActiveCount = 0;
        s.BuoyProbeCount = 0;
        if (hadActive) s.BuoyancyClock++;
    }

    private static void RemoveBuoyAt(FluidWaterState s, int idx)
    {
        int o = s.BuoyEntries[idx].ObjIdx;
        if ((uint)o < (uint)SceneDb.MaxObjects && s.BuoySlotByObj[o] == idx)
        {
            if (s.BuoyKindByObj[o] != BuoyKindNone) s.BuoyancyClock++;
            s.BuoySlotByObj[o] = -1;
            s.BuoyKindByObj[o] = BuoyKindNone;
            s.BuoyZByObj[o] = 0f;
            s.BuoyMatByObj[o] = Matrix4x4.Identity;
        }
        int last = --s.BuoyCount;
        if (idx != last)
        {
            s.BuoyEntries[idx] = s.BuoyEntries[last];
            int movedObj = s.BuoyEntries[idx].ObjIdx;
            if ((uint)movedObj < (uint)SceneDb.MaxObjects)
                s.BuoySlotByObj[movedObj] = (short)idx;
        }
        s.BuoyEntries[last] = default;
    }

    private static int AllocBuoySlot(FluidWaterState s, bool isCreature)
    {
        if (s.BuoyCount < MaxBuoyancyObjects)
            return s.BuoyCount++;

        int victim = -1;
        for (int i = 0; i < s.BuoyCount; i++)
        {
            ref BuoyancyEntry e = ref s.BuoyEntries[i];
            if (isCreature && !e.IsCreature)
            {
                victim = i;
                break;
            }
            if (!e.WantProbe && !e.IsBobbing)
            {
                victim = i;
                break;
            }
        }
        if (victim < 0) return -1;

        int oldObj = s.BuoyEntries[victim].ObjIdx;
        if ((uint)oldObj < (uint)SceneDb.MaxObjects && s.BuoySlotByObj[oldObj] == victim)
        {
            if (s.BuoyKindByObj[oldObj] != BuoyKindNone) s.BuoyancyClock++;
            s.BuoySlotByObj[oldObj] = -1;
            s.BuoyKindByObj[oldObj] = BuoyKindNone;
            s.BuoyZByObj[oldObj] = 0f;
            s.BuoyMatByObj[oldObj] = Matrix4x4.Identity;
        }
        s.BuoyEntries[victim] = default;
        return victim;
    }

    private static bool SampleBuoyancyWaterBox(
        FluidWaterState s,
        float x,
        float y,
        bool matchZBand,
        float minZ,
        float maxZ,
        out float waterZ,
        out int flowMode,
        out bool hasAuthFlow,
        out bool hasZoneBuoy,
        out uint zoneBuoyMilli)
    {
        waterZ = s.RefWaterZ;
        flowMode = 0;
        hasAuthFlow = false;
        hasZoneBuoy = false;
        zoneBuoyMilli = 0u;
        if (s.WaterBoxCount <= 0) return false;
        FluidWaterBox[] boxes = s.WaterBoxes;
        float bestZ = float.NegativeInfinity;
        bool hit = false;
        bool hitBand = false;
        foreach (uint i in WaterBoxesAt(s, x, y))
        {
            ref FluidWaterBox b = ref boxes[i];
            if (b.OptOut) continue;
            if (x < b.MinX - WaterBoxPadXY || x > b.MaxX + WaterBoxPadXY
                || y < b.MinY - WaterBoxPadXY || y > b.MaxY + WaterBoxPadXY)
                continue;
            if (!float.IsFinite(b.WaterZ)) continue;
            bool inBand = matchZBand && minZ <= b.WaterZ + 0.08f && maxZ >= b.WaterZ - 0.15f;
            if (!hit || (inBand && !hitBand) || (inBand == hitBand && b.WaterZ > bestZ))
            {
                bestZ = b.WaterZ;
                flowMode = b.FlowMode;
                hasAuthFlow = (b.FlowVx * b.FlowVx + b.FlowVy * b.FlowVy) > 1e-4f;
                hasZoneBuoy = b.HasZoneBuoyancy;
                zoneBuoyMilli = b.ZoneBuoyancyMilli;
                hit = true;
                hitBand = inBand;
            }
        }
        if (hit) waterZ = bestZ;
        return hit;
    }

    private static void EnsureBuoyancyTable(FluidWaterState s)
    {
        if (s.BuoyTableOverrideForTest) return;
        long edge = NwSyncReader.ContentEdge * 2 + (GameGate.InModule ? 1 : 0);
        if (edge == s.BuoyTableEdge) return;
        s.BuoyTableEdge = edge;
        byte[]? raw = TexRegistry.ReadResourceBytes("placeables", ResTypes.TwoDa, out _);
        LoadBuoyancyTableBytes(s, raw ?? ReadOnlySpan<byte>.Empty);
    }

    private static void LoadBuoyancyTableBytes(FluidWaterState s, ReadOnlySpan<byte> raw)
    {
        s.BuoyByModel.Clear();
        if (!raw.IsEmpty)
        {
            uint total = RustHost.FluidWaterParsePlaceables2da(raw, default);
            if (total > 0)
            {
                var entries = new CxFluidBuoyancyTableEntry[total];
                uint written = RustHost.FluidWaterParsePlaceables2da(raw, entries);
                int n = (int)Math.Min(written, (uint)entries.Length);
                for (int i = 0; i < n; i++)
                {
                    int len = Math.Min((int)entries[i].ModelLen, 16);
                    if (len <= 0) continue;
                    string model = Encoding.ASCII.GetString(entries[i].Model[..len]);
                    s.BuoyByModel[model] = entries[i].StrengthMilli;
                }
            }
        }
        if (s.BuoyActiveCount > 0) s.BuoyancyClock++;
    }

    /// <summary>Replace the cached <c>placeables.2da</c> buoyancy table with raw bytes (SelfCheck only).</summary>
    internal static int LoadBuoyancyTableForTest(ReadOnlySpan<byte> raw)
    {
        FluidWaterState s = _s;
        s.BuoyTableOverrideForTest = true;
        LoadBuoyancyTableBytes(s, raw);
        return s.BuoyByModel.Count;
    }

    private static bool TryResolvePlaceableBuoyancyMilli(FluidWaterState s, int o, out uint strengthMilli)
    {
        if (s.BuoyByModel.Count == 0)
        {
            strengthMilli = 0u;
            return false;
        }
        string? name = SceneDb.ObjModel[o]?.Name;
        if (string.IsNullOrEmpty(name))
        {
            strengthMilli = 0u;
            return false;
        }
        return s.BuoyByModel.TryGetValue(name, out strengthMilli);
    }

    private static float MeasureCreatureHeight(int o, float baseZ)
    {
        float modelH = 0f;
        ModelDef? mdl = SceneDb.ObjModel[o];
        if (mdl != null && mdl.BMax.Z > mdl.BMin.Z && float.IsFinite(mdl.BMax.Z + mdl.BMin.Z))
        {
            float sc = float.IsFinite(SceneDb.ObjScale[o]) ? Math.Clamp(SceneDb.ObjScale[o], 0.1f, 10f) : 1f;
            modelH = (mdl.BMax.Z - mdl.BMin.Z) * sc;
        }
        float liveH = 0f;
        Vector3 bmin = SceneDb.HitObjBMin[o];
        Vector3 bmax = SceneDb.HitObjBMax[o];
        if (bmin.Z <= bmax.Z && float.IsFinite(bmin.Z + bmax.Z) && bmax.Z > baseZ)
            liveH = bmax.Z - baseZ;

        uint self = SceneDb.Objects.IdAt(o).Value;
        int visited = 0;
        for (int k = SceneDb.FirstRider(o); k != 0 && visited < 32; k = SceneDb.NextRider(k - 1))
        {
            int c = k - 1;
            if ((uint)c >= (uint)SceneDb.MaxObjects || !SceneDb.Objects.LiveAt(c)) continue;
            if (SceneDb.RiderParent(c).Value != self) continue;
            visited++;
            if ((SceneDb.HitObjClass[c] & HitTest.ClassEffect) != 0) continue;
            Vector3 cbmin = SceneDb.HitObjBMin[c];
            Vector3 cbmax = SceneDb.HitObjBMax[c];
            if (cbmin.Z <= cbmax.Z && float.IsFinite(cbmin.Z + cbmax.Z) && cbmax.Z > baseZ)
                liveH = MathF.Max(liveH, cbmax.Z - baseZ);
        }

        float h = MathF.Max(modelH, liveH);
        return h > 0.1f && float.IsFinite(h) ? Math.Clamp(h, 0.45f, 6.0f) : 1.8f;
    }

    private static void StepBuoyEntry(
        FluidWaterState s,
        int slot,
        DbId id,
        int o,
        bool isCreature,
        float px,
        float py,
        float baseZ,
        float waterZ,
        float radius,
        float refHeight,
        float groundClearance,
        int flowMode,
        bool hasAuthFlow,
        float effWeight,
        bool wantProbe,
        float dt,
        int frameSeq)
    {
        ref BuoyancyEntry e = ref s.BuoyEntries[slot];
        if (!RustHost.FluidWaterStepBuoyancy(
                e.BobZ, e.BobVelZ,
                e.TiltX, e.TiltVelX,
                e.TiltY, e.TiltVelY,
                e.WaveZ, e.SlopeX, e.SlopeY,
                effWeight, dt, isCreature, groundClearance,
                out CxFluidBuoyancyStep step))
            return;

        bool isActive = step.Active != 0u;
        byte prevKind = s.BuoyKindByObj[o];
        byte nextKind = BuoyKindNone;
        float bobZ = step.BobZ;
        float tx = step.TiltX;
        float ty = step.TiltY;
        Matrix4x4 delta = Matrix4x4.Identity;

        if (isActive && (MathF.Abs(bobZ) > 1e-4f || MathF.Abs(tx) > 1e-4f || MathF.Abs(ty) > 1e-4f))
        {
            if (isCreature)
            {
                nextKind = BuoyKindVertical;
            }
            else
            {
                nextKind = BuoyKindMatrix;
                delta = Matrix4x4.CreateTranslation(-px, -py, -waterZ)
                      * Matrix4x4.CreateRotationX(tx)
                      * Matrix4x4.CreateRotationY(ty)
                      * Matrix4x4.CreateTranslation(px, py, waterZ + bobZ);
            }
        }

        e.ObjId = id;
        e.ObjIdx = o;
        e.PosX = px;
        e.PosY = py;
        e.BaseZ = baseZ;
        e.WaterZ = waterZ;
        e.Radius = radius;
        e.RefHeight = refHeight;
        e.GroundClearance = groundClearance;
        e.BobZ = bobZ;
        e.BobVelZ = step.BobVelZ;
        e.TiltX = tx;
        e.TiltVelX = step.TiltVelX;
        e.TiltY = ty;
        e.TiltVelY = step.TiltVelY;
        e.FlowMode = flowMode;
        e.HasAuthFlow = hasAuthFlow;
        e.IsCreature = isCreature;
        e.WantProbe = wantProbe;
        e.IsBobbing = nextKind != BuoyKindNone;
        e.LastSeenFrame = frameSeq;
        e.DeltaMatrix = delta;

        s.BuoySlotByObj[o] = (short)slot;
        s.BuoyKindByObj[o] = nextKind;
        s.BuoyZByObj[o] = nextKind == BuoyKindVertical ? bobZ : 0f;
        s.BuoyMatByObj[o] = delta;
        if ((prevKind == BuoyKindNone) != (nextKind == BuoyKindNone)) s.BuoyancyClock++;
    }

    private const uint HullWatchMinFrames = 60;

    /// <summary>One waterline placeable's identity, pose (to 2 cm) and whether it bobs, summed over all of them so their
    /// order does not matter.</summary>
    private static ulong HullWatchOf(DbId id, in Matrix4x4 w, bool bobbing)
    {
        static ulong Mix(ulong h, float v) => (h ^ (uint)(int)MathF.Round(v * 50f)) * 1099511628211UL;
        ulong h = (14695981039346656037UL ^ (uint)id.Value) * 1099511628211UL;
        h = Mix(Mix(Mix(h, w.M41), w.M42), w.M43);
        h = Mix(Mix(Mix(h, w.M11), w.M12), w.M13);
        h = Mix(Mix(Mix(h, w.M21), w.M22), w.M23);
        h = Mix(Mix(Mix(h, w.M31), w.M32), w.M33);
        return (h ^ (bobbing ? 1UL : 0UL)) * 1099511628211UL;
    }

    /// <summary>Track this frame's water candidates (swimming creatures, waterline-touching placeables), stepping
    /// critically damped wave buoyancy springs via Verus-verified Rust. Hot: allocates nothing.</summary>
    private static void StepBuoyancy(FluidWaterState s, DbId scene, int frameSeq, float dt)
    {
        if (!Active)
        {
            ClearBuoyancy(s);
            return;
        }

        EnsureBuoyancyTable(s);

        bool hasForce = Water.ForceBuoyancy.V;
        float forceRaw = Water.ForceBuoyancyLevel.V;
        uint forceMilli = hasForce && float.IsFinite(forceRaw)
            ? (uint)MathF.Round(Math.Clamp(forceRaw, 0f, 2f) * 1000f)
            : 0u;

        ulong hullWatch = 0;
        int boxCount = s.WaterBoxCount;
        ReadOnlySpan<DbId> objs = s.Grid.Cand.AsSpan(0, s.Grid.CandCount);

        if (boxCount > 0 || s.BuoyCount > 0)
        {
            foreach (DbId id in objs)
            {
                int o = id.Index;
                ObjFlag flags = SceneDb.ObjFlags[o];
                if ((flags & BuoyExcludeFlags) != 0) continue;
                if ((SceneDb.HitObjClass[o] & (HitTest.ClassEffect | HitTest.ClassDoor)) != 0) continue;

                bool isCreature = (flags & ObjFlag.Creature) != 0;
                bool isPlaceable = !isCreature && (flags & ObjFlag.Placeable) != 0;
                if (!isCreature && !isPlaceable) continue;

                int existing = s.BuoySlotByObj[o];
                bool tracked = (uint)existing < (uint)s.BuoyCount && s.BuoyEntries[existing].ObjId == id;

                Vector3 pos = SceneDb.ObjWorld[o].Translation;
                if (!float.IsFinite(pos.X + pos.Y + pos.Z)) continue;

                Vector3 bmin = SceneDb.HitObjBMin[o];
                Vector3 bmax = SceneDb.HitObjBMax[o];
                bool hasHitBounds = bmin.X <= bmax.X && bmin.Y <= bmax.Y && bmin.Z <= bmax.Z
                    && float.IsFinite(bmin.X + bmin.Y + bmin.Z + bmax.X + bmax.Y + bmax.Z);

                float plcMinZ = pos.Z - 0.25f;
                float plcMaxZ = pos.Z + 0.25f;
                float sampleX = pos.X, sampleY = pos.Y;
                if (isPlaceable)
                {
                    if (hasHitBounds)
                    {
                        plcMinZ = bmin.Z;
                        plcMaxZ = bmax.Z;
                        sampleX = (bmin.X + bmax.X) * 0.5f;
                        sampleY = (bmin.Y + bmax.Y) * 0.5f;
                    }
                    else
                    {
                        float sr = SceneDb.ObjSphere[o].W;
                        if (sr > 0.05f && float.IsFinite(sr))
                        {
                            plcMinZ = SceneDb.ObjSphere[o].Z - sr;
                            plcMaxZ = SceneDb.ObjSphere[o].Z + sr;
                        }
                    }
                }

                float waterZ = 0f;
                int flowMode = 0;
                bool hasAuthFlow = false;
                bool hasZoneBuoy = false;
                uint zoneBuoyMilli = 0u;
                bool usedPivotFallback = false;
                bool overWater = boxCount > 0 && SampleBuoyancyWaterBox(
                    s, sampleX, sampleY, isPlaceable, plcMinZ, plcMaxZ,
                    out waterZ, out flowMode, out hasAuthFlow, out hasZoneBuoy, out zoneBuoyMilli);
                if (!overWater && boxCount > 0 && isPlaceable && hasHitBounds
                    && (sampleX != pos.X || sampleY != pos.Y))
                {
                    overWater = SampleBuoyancyWaterBox(
                        s, pos.X, pos.Y, true, plcMinZ, plcMaxZ,
                        out waterZ, out flowMode, out hasAuthFlow, out hasZoneBuoy, out zoneBuoyMilli);
                    usedPivotFallback = overWater;
                }
                if (isPlaceable && overWater && plcMinZ < waterZ && plcMaxZ > waterZ)
                    hullWatch += HullWatchOf(id, in SceneDb.ObjWorld[o], tracked && s.BuoyEntries[existing].IsBobbing);
                if (!overWater && !tracked) continue;
                if (!overWater)
                {
                    waterZ = s.BuoyEntries[existing].WaterZ;
                    flowMode = s.BuoyEntries[existing].FlowMode;
                    hasAuthFlow = s.BuoyEntries[existing].HasAuthFlow;
                }

                uint instMilli = 0u;
                bool hasInst = !hasForce
                    && Seam.MaterialParams.HasAnyBuoyancy
                    && Seam.MaterialParams.TryGetBuoyancyMilli(id, out instMilli);
                uint tableMilli = 0u;
                bool hasTable = !hasForce && isPlaceable && TryResolvePlaceableBuoyancyMilli(s, o, out tableMilli);
                uint strengthMilli = RustHost.FluidWaterBuoyancyResolveStrengthMilli(
                    isCreature, isPlaceable, hasForce, forceMilli, hasInst, instMilli, hasTable, tableMilli, hasZoneBuoy, zoneBuoyMilli);
                if (strengthMilli == 0u && !tracked) continue;

                float px = pos.X, py = pos.Y, baseZ = pos.Z;
                float refHeight = tracked ? s.BuoyEntries[existing].RefHeight : 1.8f;
                float radius = 0.45f;
                float groundClearance = 0f;
                float effWeight = 0f;
                bool wantProbe = false;

                if (isCreature)
                {
                    float measH = MeasureCreatureHeight(o, baseZ);
                    refHeight = tracked ? MathF.Max(refHeight, measH) : measH;
                    float subM = waterZ - baseZ;
                    int subMm = (int)MathF.Round(Math.Clamp(subM * 1000f, -500_000f, 500_000f));
                    uint hMm = (uint)MathF.Round(Math.Clamp(refHeight * 1000f, 400f, 6_000f));
                    uint rampMilli = overWater && strengthMilli > 0u
                        ? RustHost.FluidWaterCreatureBuoyancyRampMilli(subMm, hMm)
                        : 0u;
                    float rt = rampMilli * 0.001f;
                    float ramp = rt * rt * (3f - 2f * rt);
                    effWeight = ramp * (strengthMilli * 0.001f);
                    wantProbe = overWater && strengthMilli > 0u && subM >= 0.60f * refHeight;
                    groundClearance = (hasHitBounds && bmin.Z > baseZ) ? Math.Clamp(bmin.Z - baseZ, 0f, 1.5f) : 0f;
                    float sr = SceneDb.ObjSphere[o].W;
                    radius = sr > 0.1f && float.IsFinite(sr) ? Math.Clamp(sr * 0.35f, 0.30f, 1.2f) : 0.45f;
                }
                else
                {
                    bool touchesWater = overWater && plcMinZ <= waterZ + 0.08f && plcMaxZ >= waterZ - 0.15f;
                    effWeight = touchesWater ? (strengthMilli * 0.001f) : 0f;
                    wantProbe = touchesWater && strengthMilli > 0u;
                    if (hasHitBounds)
                    {
                        px = usedPivotFallback ? pos.X : sampleX;
                        py = usedPivotFallback ? pos.Y : sampleY;
                        radius = Math.Clamp(MathF.Max(bmax.X - bmin.X, bmax.Y - bmin.Y) * 0.5f, 0.30f, 12.0f);
                    }
                    else
                    {
                        float sr = SceneDb.ObjSphere[o].W;
                        radius = sr > 0.1f && float.IsFinite(sr) ? Math.Clamp(sr * 0.65f, 0.30f, 12.0f) : 0.65f;
                    }
                }

                if (!wantProbe && !tracked) continue;
                int slot = tracked ? existing : AllocBuoySlot(s, isCreature);
                if (slot < 0) continue;

                StepBuoyEntry(
                    s, slot, id, o, isCreature, px, py, baseZ, waterZ, radius, refHeight, groundClearance,
                    flowMode, hasAuthFlow, effWeight, wantProbe, dt, frameSeq);
            }
        }

        // a boat that came, went or moved leaves the captured waterline wrong; one sliding along recaptures once a second
        if (hullWatch != s.HullWatchSig && (s.HullWatchSig == 0 || (uint)(frameSeq - s.HullWatchFrame) >= HullWatchMinFrames))
        {
            s.HullWatchSig = hullWatch;
            s.HullWatchFrame = frameSeq;
            MarkObstacleDirty();
        }

        int activeCount = 0;
        int probeCount = 0;
        for (int i = s.BuoyCount - 1; i >= 0; i--)
        {
            ref BuoyancyEntry e = ref s.BuoyEntries[i];
            if (e.LastSeenFrame != frameSeq)
            {
                if (!SceneDb.Objects.Valid(e.ObjId) || SceneDb.ObjScene[e.ObjIdx].Value != scene.Value)
                {
                    RemoveBuoyAt(s, i);
                    continue;
                }
                StepBuoyEntry(
                    s, i, e.ObjId, e.ObjIdx, e.IsCreature, e.PosX, e.PosY, e.BaseZ, e.WaterZ,
                    e.Radius, e.RefHeight, e.GroundClearance, e.FlowMode, e.HasAuthFlow,
                    effWeight: 0f, wantProbe: false, dt, frameSeq);
            }
            if (!e.IsBobbing && !e.WantProbe && MathF.Abs(e.BobZ) <= 1e-4f && MathF.Abs(e.BobVelZ) <= 1e-3f
                && MathF.Abs(e.TiltX) <= 1e-4f && MathF.Abs(e.TiltY) <= 1e-4f)
            {
                RemoveBuoyAt(s, i);
                continue;
            }
            if (e.IsBobbing) activeCount++;
            if (e.WantProbe) probeCount++;
        }
        s.BuoyActiveCount = activeCount;
        s.BuoyProbeCount = probeCount;
    }

    /// <summary>Pack all wave-probed buoyancy objects into GPU compute request vectors. Hot: allocates nothing.</summary>
    internal static int PackBuoyancyProbes(Span<DbId> outIds, Span<Vector4> outReqs)
    {
        FluidWaterState s = _s;
        int cap = Math.Min(MaxBuoyancyObjects, Math.Min(outIds.Length, outReqs.Length));
        int count = 0;
        for (int i = 0; i < s.BuoyCount && count < cap; i++)
        {
            ref BuoyancyEntry e = ref s.BuoyEntries[i];
            if (!e.WantProbe) continue;
            int code = 1 + (e.FlowMode & 7) + (e.HasAuthFlow ? 8 : 0);
            outIds[count] = e.ObjId;
            outReqs[count] = new Vector4(e.PosX, e.PosY, e.Radius, code);
            count++;
        }
        return count;
    }

    /// <summary>Apply landed async GPU wave-height/slope samples back onto live tracked buoyancy entries.</summary>
    internal static void ApplyBuoyancySamples(ReadOnlySpan<DbId> ids, ReadOnlySpan<Vector4> samples)
    {
        FluidWaterState s = _s;
        int n = Math.Min(ids.Length, samples.Length);
        for (int i = 0; i < n; i++)
        {
            DbId id = ids[i];
            if (!SceneDb.Objects.Valid(id)) continue;
            int o = id.Index;
            int slot = s.BuoySlotByObj[o];
            if ((uint)slot >= (uint)s.BuoyCount || s.BuoyEntries[slot].ObjId != id) continue;
            Vector4 sample = samples[i];
            if (!float.IsFinite(sample.X + sample.Y + sample.Z)) continue;
            ref BuoyancyEntry e = ref s.BuoyEntries[slot];
            e.WaveZ = Math.Clamp(sample.X, -1.5f, 1.5f);
            e.SlopeX = Math.Clamp(sample.Y, -2.0f, 2.0f);
            e.SlopeY = Math.Clamp(sample.Z, -2.0f, 2.0f);
        }
    }
}
