using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The mutable half of one emitter -- every field the simulation WRITES and reads back on the next
/// step, in the simulation's own slot. The basis is three vectors rather than nine floats because that is what
/// every reader wants: the engine's <c>basis[9]</c> is column-major X, Y, Z axes and nothing indexes it as a
/// matrix.</summary>
internal struct EmitMut
{
    /// <summary>The emitter transform the particles are currently expressed in -- refreshed from
    /// <see cref="Emitter.WorldPos"/> by the step, which is what the engine's three <c>Part::GetWorld</c> calls
    /// in <c>AnimateParticles</c> @0x4ac660 wrote.</summary>
    internal Vector3 Pos;
    /// <inheritdoc cref="Pos"/>
    internal Quat Orient;
    /// <summary>The frame the particles were last expressed against (<c>inherit</c> rebases THROUGH it).</summary>
    internal Vector3 PrevPos;
    /// <inheritdoc cref="PrevPos"/>
    internal Quat PrevRot;
    /// <summary>The OWNER's transform as the previous step left it (<c>inherit_local</c>/<c>inherit_part</c>
    /// measure their own motion against it). A different record from <see cref="PrevPos"/>.</summary>
    internal Vector3 PrevWorldPos;
    /// <inheritdoc cref="PrevWorldPos"/>
    internal Quat PrevWorldRot;
    /// <summary>The spawn basis: X, Y and Z axes of <see cref="Orient"/>.</summary>
    internal Vector3 Bx, By, Bz;
    /// <summary>A trail's spacing the last spawn did not consume.</summary>
    internal Vector3 P2pLeftover;
    /// <summary>Fractional births carried between frames.</summary>
    internal float SpawnAcc;
    /// <summary>The explosion's fired latch, or the lightning's seconds-since-fractal clock.</summary>
    internal float ModeClock;
    /// <summary>Has the inherit basis been seeded, and is the emitter birthing?</summary>
    internal byte Seeded, Birthing;
    /// <summary>Consecutive steps moving at continuous projectile speed, to separate traveling blasts from spawn jumps.</summary>
    internal byte FastSteps;
    /// <summary>Lightning: the emitter-to-target delta and the emitter position the last fractal was built at.
    /// </summary>
    internal Vector3 BoltLastDelta, BoltLastPos;
}

/// <summary><b>One emitter, as a value.</b> Every parameter <see cref="EmitterSim"/> and
/// <see cref="Particles"/> read, snapshotted once per emitter per frame out of the scene database's
/// <see cref="EmitterDef"/> + <see cref="DbEmitterChannels"/> + part columns. A snapshot and not a facade
/// because the movers read the position, the previous frame and the basis once PER PARTICLE.</summary>
internal struct Emitter
{
    /// <summary>The database part index, or -1 for an unfilled snapshot.</summary>
    internal int Part;
    /// <summary>The owning database object, in DB mode.</summary>
    internal DbId Obj;
    /// <summary>The database's chunk-spawn scene, in DB mode.</summary>
    internal DbId Scene;

    // ---- the node's own declarations ----
    internal int Flags;
    internal short RenderOrder;
    internal bool Chunk, Loop, NoCull, Splat, Tinted;
    /// <summary><c>spawntype</c> 1: a fountain births along the distance its emitter travelled, not by time.</summary>
    internal bool Trail;
    /// <summary>DB mode only: the <c>chunkName</c> resref a chunk emitter spawns objects of.</summary>
    internal string? ChunkName;
    internal float ConeCap, WindStrength, WindFalloff;
    internal int GridX, GridY;
    /// <summary>The update mode, as <c>MdlNodeEmitter::InternalCreateInstance</c> @0x4af5c0 picks it.</summary>
    internal int Mode;

    // ---- the parameters (engine fields written by the model's controllers) ----
    internal int Type, Blend;
    internal short LifeInterp;
    internal float BirthRate, Life, Velocity, RandVel, Spread, Spin, Gravity, Bounce,
                   CombineTime, P2pDrag, P2pGrav, Bezier2, Bezier3, DeadSpace,
                   SpawnX, SpawnY, BlurLength, BoltDelay, BoltRadius, ZigZag,
                   AlphaStart, AlphaEnd, Fps, FrameStart, FrameEnd,
                   SizeStartX, SizeEndX, SizeStartY, SizeEndY, ViewRadius;
    internal Vector3 ColorStart, ColorEnd;

    // ---- this frame's placement and gates ----
    /// <summary>This frame's world transform, from <c>Part::GetWorld</c> or <see cref="SceneDb.PartWorld"/>.
    /// The step copies it into <see cref="EmitMut.Pos"/> where the engine called the vcall.</summary>
    internal Vector3 WorldPos;
    /// <inheritdoc cref="WorldPos"/>
    internal Quat WorldRot;
    /// <summary>Does this emitter have an owner (a <c>Gob</c> / a database object) at all?</summary>
    internal bool HasOwner;
    internal Vector3 OwnerPos;
    internal Quat OwnerRot;
    /// <summary>The scale sprites, spawn extents and speeds are measured in: the one that placed the emitter on its object
    /// (<see cref="EmitterSim.PlacedScale"/>). One without an owner is unscaled.</summary>
    internal float Scale;
    /// <summary>The emitter part's own scale -- the lightning zigzag's amplitude is measured in it.</summary>
    internal float PartScale;
    /// <summary>Is the emitter's tile mid-fade? <c>AnimateParticles</c>' and <c>RenderEmitter</c>'s shared
    /// opening exit: a fading tile's emitter neither steps nor draws.</summary>
    internal bool Faded;
    /// <summary>Does the p2p target exist, and where is it?</summary>
    internal bool HasTarget;
    internal Vector3 TargetPos;
    internal Quat TargetRot;
    /// <summary>The detonation REQUEST, cleared by the explosion step.</summary>
    internal bool Detonate;

    /// <summary>The simulation's own state.</summary>
    internal EmitMut M;
}

internal static unsafe partial class EmitterSim
{
    /// <summary>Flag bits 3 and 9 of the <c>MdlNodeEmitter</c> flag word: <c>MdlNodeEmitter::IsTinted</c>
    /// @0x4aafc0 is <c>flags &gt;&gt; 3 &amp; 1</c> and <c>IsSplat</c> @0x4ab070 is <c>flags &gt;&gt; 9 &amp;
    /// 1</c> -- read off the word with the other nine rather than through two more calls.</summary>
    private const int FTinted = 1 << 3, FSplat = 1 << 9;

    /// <summary>Cached pre-cull state produced by <see cref="CullDbFast"/> and consumed by <see cref="FillDbFromPre"/>
    /// so node lookup, channel probing, target search, and view-radius calculation never run twice per in-view emitter.</summary>
    internal struct EmitterPre
    {
        internal int Part;
        internal ModelDef Model;
        internal NodeDef Node;
        internal EmitterDef Def;
        internal DbId Obj;
        internal Vector4[] Rest;
        internal int Block;
        internal Vector3 Pos;
        internal float Radius;
        internal int Mode;
        internal bool HasTarget, HasRefChild, IsEffect;
        internal DbId TargetObj;
        internal float BirthRate;
        internal bool Detonate;
    }

    /// <summary>Lightweight render-only snapshot for <see cref="Particles"/>: reads only the fields
    /// <c>Resolve</c> and <c>BuildEmitter</c> consume, skipping target scans, view radius, and sim-only channels.</summary>
    internal static bool FillDbForRender(int part, ref Emitter e)
    {
        ModelDef? m = SceneDb.PartModel[part];
        int n = SceneDb.PartNode[part];
        NodeDef? nd = m != null && (uint)n < (uint)m.Nodes.Length ? m.Nodes[n] : null;
        EmitterDef? d = nd?.Emitter;
        if (m == null || nd == null || d == null) return false;
        DbId obj = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(obj)) return false;
        int o = obj.Index;
        Vector4[] rest = RestOf(nd);
        int b = DbEmitterChannels.BlockOf(part);
        ref Matrix4x4 w = ref SceneDb.PartWorld[part];

        e = default;
        e.Part = part;
        e.Obj = obj;
        int flags = (int)d.Flags;
        e.Flags = flags;
        e.NoCull = d.TwoSidedTex;
        e.Splat = (flags & FSplat) != 0;
        e.Tinted = (flags & FTinted) != 0;
        e.GridX = d.XGrid;
        e.GridY = d.YGrid;
        int type = d.RenderType;
        e.Type = type;
        e.Blend = d.BlendType;
        e.LifeInterp = 1;

        e.AlphaEnd = Ch1(rest, b, ChAlphaEnd);
        e.AlphaStart = Ch1(rest, b, ChAlphaStart);
        e.ColorEnd = Ch3(rest, b, ChColorEnd);
        e.ColorStart = Ch3(rest, b, ChColorStart);
        e.Fps = Ch1(rest, b, ChFps);
        e.FrameEnd = Ch1(rest, b, ChFrameEnd);
        e.FrameStart = Ch1(rest, b, ChFrameStart);
        e.Life = Ch1(rest, b, ChLifeExp);
        e.SizeStartX = Ch1(rest, b, ChSizeStart);
        e.SizeEndX = Ch1(rest, b, ChSizeEnd);
        e.SizeStartY = Ch1(rest, b, ChSizeStartY);
        e.SizeEndY = Ch1(rest, b, ChSizeEndY);

        e.Scale = PlacedScale(o);
        e.Faded = IsPartFaded(part);
        e.M.Pos = new Vector3(w.M41, w.M42, w.M43);
        if (type == 1) e.M.Orient = RotationOf(in w);
        return true;
    }

    /// <summary>Object <paramref name="o"/>'s composed scale, its wearer's included: what multiplied the emitter's offset
    /// into <see cref="SceneDb.PartWorld"/>. The engine leaves the wearer's visual scale out of a particle's place and
    /// size alike; CX has it in the place, so a size without it pulls a lightsaber's blade off its hilt.</summary>
    internal static float PlacedScale(int o)
    {
        float s = DbAnim.ScaleOf(in SceneDb.ObjWorld[o]);
        return s > 0f ? s : 1f;
    }

    /// <summary>How much further than its model says an emitter on object <paramref name="o"/> reaches: sprites and speeds
    /// both grow with the object. Never below 1, since wind and chunks do not shrink a reach in step.</summary>
    private static float ReachGrowth(int o) => MathF.Max(1f, PlacedScale(o));

    /// <summary>Fill a snapshot from the scene database -- <see cref="EmitterDef"/>, the node's rest keys
    /// blended with <see cref="DbEmitterChannels"/>, the part's own columns -- and the only place three engine
    /// field names are translated: <c>coneCap</c> is the MDL's <c>deadspace</c>, <c>windStrength</c> and
    /// <c>windFalloff</c> are <c>blastRadius</c>/<c>blastLength</c>, <c>deadSpace</c> the <c>threshold</c> key.</summary>
    internal static bool FillDb(int part, ref Emitter e)
    {
        ModelDef? m = SceneDb.PartModel[part];
        int n = SceneDb.PartNode[part];
        NodeDef? nd = m != null && (uint)n < (uint)m.Nodes.Length ? m.Nodes[n] : null;
        EmitterDef? d = nd?.Emitter;
        if (m == null || nd == null || d == null) return false;
        DbId obj = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(obj)) return false;
        int o = obj.Index;
        Vector4[] rest = RestOf(nd);
        int b = DbEmitterChannels.BlockOf(part);
        ref Matrix4x4 w = ref SceneDb.PartWorld[part];
        var worldPos = new Vector3(w.M41, w.M42, w.M43);
        float viewRadius = RadiusOfWithTarget(part, o, d, rest, b, worldPos, out bool hasTarget, out DbId targetObj, out _, out _);
        float birthRate = Ch1(rest, b, ChBirthRate);
        bool detonate = Ch1(rest, b, ChDetonate) != 0f || SceneDb.PartDetonate[part] != 0;
        FillDbCore(part, obj, o, d, rest, b, in w, worldPos, birthRate, detonate, hasTarget, targetObj, viewRadius, ref e);
        return true;
    }

    /// <summary>Fill an emitter snapshot using pre-resolved cull state without repeating target or radius scans.</summary>
    internal static bool FillDbFromPre(in EmitterPre pre, ref Emitter e)
    {
        ref Matrix4x4 w = ref SceneDb.PartWorld[pre.Part];
        FillDbCore(pre.Part, pre.Obj, pre.Obj.Index, pre.Def, pre.Rest, pre.Block, in w, pre.Pos,
                   pre.BirthRate, pre.Detonate, pre.HasTarget, pre.TargetObj, pre.Radius, ref e);
        return true;
    }

    /// <summary>Simulation-only snapshot using pre-resolved cull state: skips render-only channels and
    /// mode/flag-gated tracks that <see cref="Advance"/> never reads for this emitter.</summary>
    internal static bool FillDbForSim(in EmitterPre pre, ref Emitter e)
    {
        int part = pre.Part;
        DbId obj = pre.Obj;
        int o = obj.Index;
        EmitterDef d = pre.Def;
        Vector4[] rest = pre.Rest;
        int b = pre.Block;
        ref Matrix4x4 w = ref SceneDb.PartWorld[part];
        Vector3 worldPos = pre.Pos;

        e = default;
        e.Part = part;
        e.Obj = obj;
        e.Scene = SceneDb.ObjScene[o];

        int flags = (int)d.Flags;
        int mode = d.UpdateMode;
        int type = d.RenderType;
        e.Flags = flags;
        e.RenderOrder = (short)d.RenderOrder;
        e.Chunk = d.IsChunk;
        e.ChunkName = d.ChunkName;
        e.Loop = d.Loop;
        e.Trail = d.SpawnType != 0;
        e.ConeCap = d.DeadSpace;
        e.WindStrength = d.BlastRadius;
        e.WindFalloff = d.BlastLength;
        e.Mode = mode;
        e.Type = type;
        e.LifeInterp = 1;
        e.BirthRate = pre.BirthRate;
        e.Detonate = pre.Detonate;

        if (b < 0)
        {
            e.Life = rest[ChLifeExp].X;
            e.Gravity = rest[ChMass].X;
            e.Spin = rest[ChParticleRot].X;
            e.Velocity = rest[ChVelocity].X;
            e.RandVel = rest[ChRandVel].X;
            e.Spread = rest[ChSpread].X;
            e.SpawnX = rest[ChXSize].X;
            e.SpawnY = rest[ChYSize].X;
            e.FrameStart = rest[ChFrameStart].X;
            if ((flags & FRandom) != 0) e.FrameEnd = rest[ChFrameEnd].X;
            if ((flags & FBounce) != 0)
            {
                e.Bounce = rest[ChBounceCo].X;
                if (d.IsChunk) e.SizeStartX = rest[ChSizeStart].X;
            }
            if ((flags & FP2P) != 0)
            {
                if ((flags & FP2PSel) != 0)
                {
                    e.CombineTime = rest[ChCombineTime].X;
                    e.Bezier2 = rest[ChP2PBezier2].X;
                    e.Bezier3 = rest[ChP2PBezier3].X;
                }
                else
                {
                    e.P2pDrag = rest[ChDrag].X;
                    e.P2pGrav = rest[ChGrav].X;
                    e.DeadSpace = rest[ChThreshold].X;
                }
            }
            if (type == 6) e.BlurLength = rest[ChBlurLength].X;
            if (mode == ModeLightning)
            {
                e.BoltDelay = rest[ChLightningDelay].X;
                e.BoltRadius = rest[ChLightningRadius].X;
                e.ZigZag = rest[ChLightningScale].X;
            }
            else if (mode == ModeExplosion && d.BlastRadius != 0f)
            {
                Vector4 cs = rest[ChColorStart];
                e.ColorStart = new Vector3(cs.X, cs.Y, cs.Z);
            }
        }
        else
        {
            e.Life = Ch1(rest, b, ChLifeExp);
            e.Gravity = Ch1(rest, b, ChMass);
            e.Spin = Ch1(rest, b, ChParticleRot);
            e.Velocity = Ch1(rest, b, ChVelocity);
            e.RandVel = Ch1(rest, b, ChRandVel);
            e.Spread = Ch1(rest, b, ChSpread);
            e.SpawnX = Ch1(rest, b, ChXSize);
            e.SpawnY = Ch1(rest, b, ChYSize);
            e.FrameStart = Ch1(rest, b, ChFrameStart);
            if ((flags & FRandom) != 0) e.FrameEnd = Ch1(rest, b, ChFrameEnd);
            if ((flags & FBounce) != 0)
            {
                e.Bounce = Ch1(rest, b, ChBounceCo);
                if (d.IsChunk) e.SizeStartX = Ch1(rest, b, ChSizeStart);
            }
            if ((flags & FP2P) != 0)
            {
                if ((flags & FP2PSel) != 0)
                {
                    e.CombineTime = Ch1(rest, b, ChCombineTime);
                    e.Bezier2 = Ch1(rest, b, ChP2PBezier2);
                    e.Bezier3 = Ch1(rest, b, ChP2PBezier3);
                }
                else
                {
                    e.P2pDrag = Ch1(rest, b, ChDrag);
                    e.P2pGrav = Ch1(rest, b, ChGrav);
                    e.DeadSpace = Ch1(rest, b, ChThreshold);
                }
            }
            if (type == 6) e.BlurLength = Ch1(rest, b, ChBlurLength);
            if (mode == ModeLightning)
            {
                e.BoltDelay = Ch1(rest, b, ChLightningDelay);
                e.BoltRadius = Ch1(rest, b, ChLightningRadius);
                e.ZigZag = Ch1(rest, b, ChLightningScale);
            }
            else if (mode == ModeExplosion && d.BlastRadius != 0f)
            {
                e.ColorStart = Ch3(rest, b, ChColorStart);
            }
        }

        e.WorldPos = worldPos;
        e.WorldRot = RotationOf(in w);

        e.HasOwner = true;
        ref Matrix4x4 ow = ref SceneDb.ObjWorld[o];
        e.OwnerPos = ow.Translation;
        e.OwnerRot = SceneDb.ObjRot[o];
        e.Scale = PlacedScale(o);
        e.PartScale = mode == ModeLightning && SceneDb.PartScale[part] > 0f ? SceneDb.PartScale[part] : 1f;
        e.Faded = IsPartFaded(part);
        e.HasTarget = pre.HasTarget;
        if (pre.HasTarget)
        {
            ref Matrix4x4 tw = ref SceneDb.ObjWorld[pre.TargetObj.Index];
            e.TargetPos = tw.Translation;
            e.TargetRot = RotationOf(in tw);
            DbTargets++;
        }
        e.ViewRadius = pre.Radius;

        e.M.Pos = worldPos;
        e.M.Orient = e.WorldRot;
        return true;
    }

    /// <summary>Recompute ballistic view radius for an animated non-effect, non-targeted culled emitter
    /// directly from its channel block so <c>SleepCulled</c> can refresh radius without waking.</summary>
    private static float ViewRadiusFromBlock(NodeDef nd, int b, float wind, float growth)
    {
        Vector4[] rest = RestOf(nd);
        return growth * ViewRadiusOf(Ch1(rest, b, ChMass), Ch1(rest, b, ChLifeExp), Ch1(rest, b, ChVelocity),
                                     Ch1(rest, b, ChRandVel), wind, Ch1(rest, b, ChSizeStart), Ch1(rest, b, ChSizeEnd),
                                     Ch1(rest, b, ChSizeStartY), Ch1(rest, b, ChSizeEndY),
                                     Ch1(rest, b, ChSizeMid), Ch1(rest, b, ChSizeMidY));
    }

    private static void FillDbCore(int part, DbId obj, int o, EmitterDef d, Vector4[] rest, int b,
                                   in Matrix4x4 w, Vector3 worldPos, float birthRate, bool detonate,
                                   bool hasTarget, DbId targetObj, float viewRadius, ref Emitter e)
    {
        e = default;
        e.Part = part;
        e.Obj = obj;
        e.Scene = SceneDb.ObjScene[o];

        e.Flags = (int)d.Flags;
        e.RenderOrder = (short)d.RenderOrder;
        e.Chunk = d.IsChunk;
        e.ChunkName = d.ChunkName;
        e.Loop = d.Loop;
        e.Trail = d.SpawnType != 0;
        e.NoCull = d.TwoSidedTex;
        e.Splat = (e.Flags & FSplat) != 0;
        e.Tinted = (e.Flags & FTinted) != 0;
        e.ConeCap = d.DeadSpace;
        e.WindStrength = d.BlastRadius;
        e.WindFalloff = d.BlastLength;
        e.GridX = d.XGrid;
        e.GridY = d.YGrid;
        e.Mode = d.UpdateMode;
        e.Type = d.RenderType;
        e.Blend = d.BlendType;
        // PartEmitter::Initialize @0x4aaaa0 stores 1 here and nothing in the client ever stores 0, so the
        // engine's index-domain interpolation is dead code on this build. Matched rather than invented.
        e.LifeInterp = 1;

        e.AlphaEnd = Ch1(rest, b, ChAlphaEnd);
        e.AlphaStart = Ch1(rest, b, ChAlphaStart);
        e.BirthRate = birthRate;
        e.Bounce = Ch1(rest, b, ChBounceCo);
        e.ColorEnd = Ch3(rest, b, ChColorEnd);
        e.ColorStart = Ch3(rest, b, ChColorStart);
        e.CombineTime = Ch1(rest, b, ChCombineTime);
        e.P2pDrag = Ch1(rest, b, ChDrag);
        e.Fps = Ch1(rest, b, ChFps);
        e.FrameEnd = Ch1(rest, b, ChFrameEnd);
        e.FrameStart = Ch1(rest, b, ChFrameStart);
        e.P2pGrav = Ch1(rest, b, ChGrav);
        e.Life = Ch1(rest, b, ChLifeExp);
        e.Gravity = Ch1(rest, b, ChMass);
        e.Bezier2 = Ch1(rest, b, ChP2PBezier2);
        e.Bezier3 = Ch1(rest, b, ChP2PBezier3);
        e.Spin = Ch1(rest, b, ChParticleRot);
        e.RandVel = Ch1(rest, b, ChRandVel);
        e.SizeStartX = Ch1(rest, b, ChSizeStart);
        e.SizeEndX = Ch1(rest, b, ChSizeEnd);
        e.SizeStartY = Ch1(rest, b, ChSizeStartY);
        e.SizeEndY = Ch1(rest, b, ChSizeEndY);
        e.Spread = Ch1(rest, b, ChSpread);
        e.DeadSpace = Ch1(rest, b, ChThreshold);
        e.Velocity = Ch1(rest, b, ChVelocity);
        e.SpawnX = Ch1(rest, b, ChXSize);
        e.SpawnY = Ch1(rest, b, ChYSize);
        e.BlurLength = Ch1(rest, b, ChBlurLength);
        e.BoltDelay = Ch1(rest, b, ChLightningDelay);
        e.BoltRadius = Ch1(rest, b, ChLightningRadius);
        e.ZigZag = Ch1(rest, b, ChLightningScale);
        e.Detonate = detonate;

        e.WorldPos = worldPos;
        e.WorldRot = RotationOf(in w);

        e.HasOwner = true;
        ref Matrix4x4 ow = ref SceneDb.ObjWorld[o];
        e.OwnerPos = ow.Translation;
        e.OwnerRot = SceneDb.ObjRot[o];
        e.Scale = PlacedScale(o);
        e.PartScale = SceneDb.PartScale[part] > 0f ? SceneDb.PartScale[part] : 1f;
        // PartEmitter::AnimateParticles @0x5ac660 exits while the owning TileData's reveal (+0xc8) is below 1;
        // PartFade (roof fade) and PartReveal (fog of war) were split into separate columns, so check both.
        e.Faded = IsPartFaded(part);
        e.HasTarget = hasTarget;
        if (hasTarget)
        {
            ref Matrix4x4 tw = ref SceneDb.ObjWorld[targetObj.Index];
            e.TargetPos = tw.Translation;
            e.TargetRot = RotationOf(in tw);
            DbTargets++;
        }
        e.ViewRadius = viewRadius;

        e.M.Pos = worldPos;
        e.M.Orient = e.WorldRot;
    }

    /// <summary>The p2p target, the engine's own rule: <c>SetEmitterTarget</c> @0x4aa7d0 walks the emitter
    /// part's CHILDREN, takes the first reference node among them and makes that node's instance
    /// (<c>PartReference+0x68</c>, <see cref="SceneDb.PartRefObj"/>) the target. A subtree is contiguous in
    /// pre-order, so the walk stops at the first part whose parent is outside it; no allocation.</summary>
    internal static int DbTargets;

    /// <summary>The object a p2p emitter aims at: the first live reference among the emitter part's children.</summary>
    private static bool TargetObj(int part, int o, out DbId t) => TargetObj(part, o, out t, out _);

    /// <summary>The object a p2p emitter aims at, plus whether any child reference node exists under
    /// <paramref name="part"/> so sleeping lightning emitters without reference children stay asleep until the tree changes.</summary>
    private static bool TargetObj(int part, int o, out DbId t, out bool hasRefChild)
    {
        hasRefChild = false;
        int end = SceneDb.ObjPartFirst[o] + SceneDb.ObjPartCount[o];
        for (int c = part + 1; c < end && SceneDb.PartParent[c] >= part; c++)
        {
            if (SceneDb.PartParent[c] != part || SceneDb.PartKindOf[c] != PartKind.Reference) continue;
            hasRefChild = true;
            t = SceneDb.PartRefObj[c];
            if (SceneDb.Objects.Valid(t)) return true;
        }
        t = default;
        return false;
    }

    /// <summary><b>Just enough of the fill to answer the cull</b> -- the emitter's world position, its view
    /// radius and the update mode the dump budget keys on: ten channel reads against the full fill's thirty-odd.
    /// The verdict is bit identical to the full fill's, same columns through the same
    /// <see cref="RadiusOfWithTarget"/>. False for the same two reasons <see cref="FillDb"/> is.</summary>
    internal static bool CullDb(int part, out Vector3 pos, out float radius, out int mode)
    {
        pos = default; radius = 0f; mode = ModeSingle;
        DbId obj = SceneDb.PartObj[part];
        ref Matrix4x4 w = ref SceneDb.PartWorld[part];
        if (!CullDbFast(part, obj, new Vector3(w.M41, w.M42, w.M43), out EmitterPre pre)) return false;
        pos = pre.Pos;
        radius = pre.Radius;
        mode = pre.Mode;
        return true;
    }

    /// <summary>Hot-walk cull returning full <see cref="EmitterPre"/> so callers reuse resolved nodes, channels,
    /// target lookup, and view radius on the fill step.</summary>
    internal static bool CullDbFast(int part, DbId obj, Vector3 pos, out EmitterPre pre)
    {
        pre = default;
        ModelDef? m = SceneDb.PartModel[part];
        int n = SceneDb.PartNode[part];
        NodeDef? nd = m != null && (uint)n < (uint)m.Nodes.Length ? m.Nodes[n] : null;
        EmitterDef? d = nd?.Emitter;
        if (m == null || nd == null || d == null) return false;
        if (!SceneDb.Objects.Valid(obj)) return false;
        Vector4[] rest = RestOf(nd);
        int b = DbEmitterChannels.BlockOf(part);
        float radius = RadiusOfWithTarget(part, obj.Index, d, rest, b, pos,
                                          out bool hasTarget, out DbId targetObj, out bool hasRefChild, out bool isEffect);
        pre = new EmitterPre
        {
            Part = part,
            Model = m,
            Node = nd,
            Def = d,
            Obj = obj,
            Rest = rest,
            Block = b,
            Pos = pos,
            Radius = radius,
            Mode = d.UpdateMode,
            HasTarget = hasTarget,
            HasRefChild = hasRefChild,
            IsEffect = isEffect,
            TargetObj = targetObj,
            BirthRate = Ch1(rest, b, ChBirthRate),
            Detonate = Ch1(rest, b, ChDetonate) != 0f || SceneDb.PartDetonate[part] != 0,
        };
        return true;
    }

    /// <summary>The radius <c>PartEmitter::CalculateRadius</c> @0x4ac350 gives emitter <paramref name="part"/> of object
    /// <paramref name="o"/> at <paramref name="pos"/>, times <see cref="ReachGrowth"/>, also returning the resolved p2p
    /// target.</summary>
    private static float RadiusOfWithTarget(int part, int o, EmitterDef d, Vector4[] rest, int b, Vector3 pos,
                                            out bool aimed, out DbId t, out bool hasRefChild, out bool effect)
    {
        ModelDef? owner = SceneDb.ObjModel[o];
        effect = owner != null && (owner.Classification & ClassEffect) != 0;
        bool needTarget = ((int)d.Flags & FP2P) != 0 || d.UpdateMode == ModeLightning;
        if (needTarget)
        {
            aimed = TargetObj(part, o, out t, out hasRefChild);
        }
        else
        {
            aimed = false; t = default; hasRefChild = false;
        }
        if (effect) return EffectRadius;
        if (aimed)
        {
            ref Matrix4x4 tw = ref SceneDb.ObjWorld[t.Index];
            return Vector3.Distance(pos, tw.Translation);
        }
        float wind = ((int)d.Flags & FWind) != 0 ? StepWindLength() : 0f;
        float ballistic;
        if (b < 0)
        {
            if (!d.TryGetRestBallistic(rest, out ballistic))
            {
                ballistic = ViewRadiusOf(Ch1(rest, -1, ChMass), Ch1(rest, -1, ChLifeExp), Ch1(rest, -1, ChVelocity),
                                         Ch1(rest, -1, ChRandVel), 0f, Ch1(rest, -1, ChSizeStart), Ch1(rest, -1, ChSizeEnd),
                                         Ch1(rest, -1, ChSizeStartY), Ch1(rest, -1, ChSizeEndY),
                                         Ch1(rest, -1, ChSizeMid), Ch1(rest, -1, ChSizeMidY));
                d.RememberRestBallistic(rest, ballistic);
            }
            if (wind > 0f)
                ballistic += wind * MathF.Max(Ch1(rest, -1, ChLifeExp), 0f);
        }
        else
        {
            ballistic = ViewRadiusOf(Ch1(rest, b, ChMass), Ch1(rest, b, ChLifeExp), Ch1(rest, b, ChVelocity),
                                     Ch1(rest, b, ChRandVel), wind, Ch1(rest, b, ChSizeStart), Ch1(rest, b, ChSizeEnd),
                                     Ch1(rest, b, ChSizeStartY), Ch1(rest, b, ChSizeEndY),
                                     Ch1(rest, b, ChSizeMid), Ch1(rest, b, ChSizeMidY));
        }
        float chunkReach = d.IsChunk ? ChunkReach(part, pos) : 0f;
        return MathF.Max(ballistic * ReachGrowth(o), chunkReach);
    }

    /// <summary>The model <c>classification</c> bit an <c>effect</c>/<c>effects</c> model sets (<c>Model+0x8e</c> bit 0).</summary>
    internal const byte ClassEffect = 1;

    /// <summary>The radius <c>CalculateRadius</c> gives an emitter whose owning object's model is classified as an effect.</summary>
    internal const float EffectRadius = 1000f;

    /// <summary><c>CalculateRadius</c>'s three arms: an effect model's fixed <see cref="EffectRadius"/>, else the distance
    /// to the p2p target, else the ballistic reach widened to cover every live chunk object.</summary>
    internal static float RadiusArm(bool effect, bool aimed, float targetDist, float ballistic, float chunkReach)
        => RustHost.P18SceneEmitRadiusArm(effect, aimed, targetDist, ballistic, chunkReach);

    /// <summary>The furthest a live chunk object of part <paramref name="part"/>'s slot reaches from <paramref name="pos"/>:
    /// its distance plus its cull sphere's radius. Zero for an emitter that throws no chunks.</summary>
    private static float ChunkReach(int part, Vector3 pos)
    {
        int at = _slotOfPart[part] - 1;
        if ((uint)at >= (uint)_tabN || _tab[at].Part != part || !_tab[at].Chunk) return 0f;
        ref Slot slot = ref _tab[at];
        float reach = 0f;
        for (int i = 0; i < slot.Live; i++)
        {
            DbId id = ChunkOf(RecordAt(slot.Base + i));
            if (!SceneDb.Objects.Valid(id)) continue;
            Vector4 sphere = SceneDb.ObjSphere[id.Index];
            reach = MathF.Max(reach, Vector3.Distance(pos, new Vector3(sphere.X, sphere.Y, sphere.Z)) + sphere.W);
        }
        return reach;
    }

    /// <summary><c>CalculateRadius</c>'s ballistic arm: the distance a particle travels over its lifetime under gravity
    /// and its launch speed plus the area's base wind speed when the emitter takes wind, plus the half-diagonal of the
    /// largest quad the emitter can reach.</summary>
    internal static float ViewRadiusOf(float mass, float life, float vel, float randVel, float wind,
                                       float sizeStartX, float sizeEndX, float sizeStartY, float sizeEndY,
                                       float sizeMid, float sizeMidY)
        => RustHost.P18SceneEmitViewRadius(mass, life, vel, randVel, wind,
                                           sizeStartX, sizeEndX, sizeStartY, sizeEndY, sizeMid, sizeMidY);

    // ---- the parameter cache (CX-188) ------------------------------------------------------------------

    /// <summary>The controller ids the DB fill reads, one per <c>Ch*</c> ordinal below -- the ordinal IS the
    /// index into this table and into <see cref="NodeDef.EmRest"/>. Keep the two in step; the self-check
    /// asserts every pair.</summary>
    private static readonly int[] _chIds =
    {
        Ctl.EmAlphaEnd, Ctl.EmAlphaStart, Ctl.EmBirthRate, Ctl.EmBounceCo, Ctl.EmColorEnd, Ctl.EmColorStart,
        Ctl.EmCombineTime, Ctl.EmDrag, Ctl.EmFps, Ctl.EmFrameEnd, Ctl.EmFrameStart, Ctl.EmGrav,
        Ctl.EmLifeExp, Ctl.EmMass, Ctl.EmP2PBezier2, Ctl.EmP2PBezier3, Ctl.EmParticleRot, Ctl.EmRandVel,
        Ctl.EmSizeStart, Ctl.EmSizeEnd, Ctl.EmSizeStartY, Ctl.EmSizeEndY, Ctl.EmSpread, Ctl.EmThreshold,
        Ctl.EmVelocity, Ctl.EmXSize, Ctl.EmYSize, Ctl.EmBlurLength, Ctl.EmLightningDelay,
        Ctl.EmLightningRadius, Ctl.EmLightningScale, Ctl.EmDetonate, Ctl.EmSizeMid, Ctl.EmSizeMidY,
    };

    private const int ChAlphaEnd = 0, ChAlphaStart = 1, ChBirthRate = 2, ChBounceCo = 3, ChColorEnd = 4,
                      ChColorStart = 5, ChCombineTime = 6, ChDrag = 7, ChFps = 8, ChFrameEnd = 9,
                      ChFrameStart = 10, ChGrav = 11, ChLifeExp = 12, ChMass = 13, ChP2PBezier2 = 14,
                      ChP2PBezier3 = 15, ChParticleRot = 16, ChRandVel = 17, ChSizeStart = 18,
                      ChSizeEnd = 19, ChSizeStartY = 20, ChSizeEndY = 21, ChSpread = 22, ChThreshold = 23,
                      ChVelocity = 24, ChXSize = 25, ChYSize = 26, ChBlurLength = 27,
                      ChLightningDelay = 28, ChLightningRadius = 29, ChLightningScale = 30,
                      ChDetonate = 31, ChSizeMid = 32, ChSizeMidY = 33, ChCount = 34;

    /// <summary>Ordinal -> the channel index <see cref="DbEmitterChannels"/> files that controller under, or -1
    /// for one it does not carry (<c>sizeMid</c> and <c>sizeMidY</c>, which no animation can write -- so they
    /// are always the node's rest key).</summary>
    private static readonly int[] _chBlock = BuildChBlock();

    /// <summary>Ordinals whose rest key is a THREE-column read. The two fillers build their rest values by
    /// different rules -- a 1-column track's rest is <c>Values[0]</c> and a colour's is zero unless the track
    /// states all three -- and losing that distinction would silently change a colour with a short track.
    /// </summary>
    private static bool Ch3Rest(int ord) => ord == ChColorEnd || ord == ChColorStart;

    private static int[] BuildChBlock()
    {
        var t = new int[ChCount];
        for (int ord = 0; ord < ChCount; ord++) t[ord] = DbEmitterChannels.ChannelOf(_chIds[ord]);
        return t;
    }

    /// <summary>This NODE's rest keys in <c>Ch*</c> ordinals, resolved on first sight and memoised on the node
    /// itself (<see cref="NodeDef.EmRest"/>) -- one array per distinct emitter node, so four hundred torches of
    /// one model share one. Keyed by the node, so there is no invalidation edge: the keys are a pure function
    /// of the immutable <see cref="NodeDef.Controllers"/>, and the memo dies with the model the cache drops.</summary>
    private static Vector4[] RestOf(NodeDef nd)
        // Published only once filled: the resolve is idempotent, so two threads racing cost one duplicate
        // array and no reader can see a half-written one.
        => nd.EmRest ??= ReadRest(nd);

    private static Vector4[] ReadRest(NodeDef nd)
    {
        var t = new Vector4[ChCount];
        for (int ord = 0; ord < ChCount; ord++)
        {
            ControllerTrack? c = nd.Controller(_chIds[ord]);
            t[ord] = Ch3Rest(ord)
                ? c != null && c.Values.Length >= 3
                      ? new Vector4(c.Values[0], c.Values[1], c.Values[2], 0f) : Vector4.Zero
                : new Vector4(c != null && c.Values.Length > 0 ? c.Values[0] : 0f, 0f, 0f, 0f);
        }
        return t;
    }

    /// <summary>What <paramref name="nd"/> says at rest, as Rust has it (<c>emitter_models::Node</c>): by channel, of a colour its first number.</summary>
    internal static void StateRest(NodeDef nd, Span<float> to, out float sizeMid, out float sizeMidY, out Vector3 colorStart)
    {
        Vector4[] rest = nd.EmRest ?? ReadRest(nd);
        for (int ord = 0; ord < to.Length; ord++) to[ord] = rest[ord].X;
        (sizeMid, sizeMidY) = (rest[ChSizeMid].X, rest[ChSizeMidY].X);
        colorStart = new Vector3(rest[ChColorStart].X, rest[ChColorStart].Y, rest[ChColorStart].Z);
    }

    /// <summary>This part's animated value for one controller, or the node's own rest key when no animation has
    /// written it. <paramref name="b"/> is <see cref="DbEmitterChannels.BlockOf"/>, asked once per fill.</summary>
    private static float Ch1(Vector4[] rest, int b, int ord) => Val(rest, b, ord).X;

    /// <inheritdoc cref="Ch1"/>
    private static Vector3 Ch3(Vector4[] rest, int b, int ord)
    {
        Vector4 v = Val(rest, b, ord);
        return new Vector3(v.X, v.Y, v.Z);
    }

    /// <summary><see cref="DbEmitterChannels.Value"/>'s own rule, with the two lookups it repeated per channel
    /// hoisted out: the block's value when this part is animated and the channel is one it carries, the rest
    /// key otherwise.</summary>
    private static Vector4 Val(Vector4[] rest, int b, int ord)
    {
        int ch = _chBlock[ord];
        return b >= 0 && ch >= 0 ? DbEmitterChannels.At(b, ch) : rest[ord];
    }

    /// <summary>The rotation half of a world matrix, with the scale divided out. The database stores a part's
    /// placement as a matrix; the simulation's spawn basis and the type-1 billboard want the quaternion the
    /// engine kept beside it.</summary>
    private static Quat RotationOf(in Matrix4x4 w)
    {
        Vector3 x = new(w.M11, w.M12, w.M13), y = new(w.M21, w.M22, w.M23), z = new(w.M31, w.M32, w.M33);
        float lx = x.Length(), ly = y.Length(), lz = z.Length();
        if (lx <= 0f || ly <= 0f || lz <= 0f) return new Quat { W = 1f };
        var r = new Matrix4x4(x.X / lx, x.Y / lx, x.Z / lx, 0f,
                              y.X / ly, y.Y / ly, y.Z / ly, 0f,
                              z.X / lz, z.Y / lz, z.Z / lz, 0f,
                              0f, 0f, 0f, 1f);
        return Quaternion.CreateFromRotationMatrix(r);
    }

    /// <summary>The update mode, from the model's own <c>update</c> literal -- the same four-way string compare
    /// <c>MdlNodeEmitter::InternalCreateInstance</c> @0x4af5c0 makes. Case-insensitive, because the ASCII
    /// corpus spells it both ways and the engine's own compare is <c>strcasecmp</c>.</summary>
    private static int ModeOf(string update) => EmitterDef.ParseUpdateMode(update);

    /// <summary>The render type, from the model's <c>render</c> literal -- <c>PartEmitter::Initialize</c>
    /// @0x4aaaa0's own seven-way ladder, in its order. Anything it does not recognise stays 0, exactly as the
    /// engine's fall-through does.</summary>
    private static int RenderTypeOf(string render) => EmitterDef.ParseRenderType(render);

    /// <summary>The blend mode, from the model's <c>blend</c> literal: <c>PartEmitter::Initialize</c> stores 0
    /// for <c>Normal</c>, 1 for <c>Punch-Through</c> and 2 for anything else (which is additive).</summary>
    private static int BlendOf(string blend) => EmitterDef.ParseBlendType(blend);

}
