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
    /// the part's place by the step, which is what the engine's three <c>Part::GetWorld</c> calls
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

/// <summary><b>One emitter as <see cref="Particles"/> draws it</b>, once per emitter and frame out of its model, its channels
/// (<see cref="DbEmitterChannels"/>) and its part's columns.</summary>
internal struct Emitter
{
    /// <summary>The database part index.</summary>
    internal int Part;
    internal DbId Obj;
    internal int Type, Blend, GridX, GridY;
    internal bool NoCull, Splat, Tinted;
    /// <summary>Is the emitter's tile mid-fade? <c>AnimateParticles</c>' and <c>RenderEmitter</c>'s shared
    /// opening exit: a fading tile's emitter neither steps nor draws.</summary>
    internal bool Faded;
    internal short LifeInterp;
    /// <summary>The scale sprites are measured in: the one that placed the emitter on its object (<see cref="EmitterSim.PlacedScale"/>).</summary>
    internal float Scale;
    internal float Life, AlphaStart, AlphaEnd, Fps, FrameStart, FrameEnd, SizeStartX, SizeEndX, SizeStartY, SizeEndY;
    internal Vector3 ColorStart, ColorEnd;
    /// <summary>Where it is, and how it is turned, which only render type 1 is asked for.</summary>
    internal Vector3 Pos;
    /// <inheritdoc cref="Pos"/>
    internal Quat Orient;
}

internal static unsafe partial class EmitterSim
{
    /// <summary>Flag bits 3 and 9 of the <c>MdlNodeEmitter</c> flag word: <c>MdlNodeEmitter::IsTinted</c>
    /// @0x4aafc0 is <c>flags &gt;&gt; 3 &amp; 1</c> and <c>IsSplat</c> @0x4ab070 is <c>flags &gt;&gt; 9 &amp;
    /// 1</c> -- read off the word with the other nine rather than through two more calls.</summary>
    private const int FTinted = 1 << 3, FSplat = 1 << 9;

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
        // PartEmitter::AnimateParticles @0x5ac660 exits while the owning TileData's reveal (+0xc8) is below 1;
        // PartFade (roof fade) and PartReveal (fog of war) were split into separate columns, so check both.
        e.Faded = SceneDb.PartFade[part] < 1f || SceneDb.PartReveal[part] < 1f;
        e.Pos = new Vector3(w.M41, w.M42, w.M43);
        if (type == 1) e.Orient = RotationOf(in w);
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

    /// <summary>Where the emitter of <paramref name="part"/> stands, and half the side of the square round it that it covers now: what it
    /// spawns on and, of sprites that lie flat, what they reach past that. False for none, and for one that throws objects or bursts.</summary>
    internal static bool Covers(int part, out Vector3 at, out float half)
    {
        (at, half) = (default, 0f);
        Emitter e = default;
        if (!FillDbForRender(part, ref e)) return false;
        NodeDef nd = SceneDb.PartModel[part]!.Nodes[SceneDb.PartNode[part]];
        EmitterDef d = nd.Emitter!;
        if (d.IsChunk || d.UpdateMode is ModeExplosion or ModeLightning) return false;
        Vector4[] rest = RestOf(nd);
        int b = DbEmitterChannels.BlockOf(part);
        half = 0.005f * MathF.Max(Ch1(rest, b, ChXSize), Ch1(rest, b, ChYSize));   // the sides are centimetres
        if (e.Type == FlatOnWorld) half += 0.5f * MathF.Max(MathF.Max(e.SizeStartX, e.SizeEndX), MathF.Max(e.SizeStartY, e.SizeEndY));
        half *= e.Scale;
        at = e.Pos;
        return true;
    }

    /// <summary>The render type of sprites that lie level (<c>Billboard_to_World_Z</c>).</summary>
    private const int FlatOnWorld = 2;

    /// <summary>The model <c>classification</c> bit an <c>effect</c>/<c>effects</c> model sets (<c>Model+0x8e</c> bit 0).</summary>
    internal const byte ClassEffect = 1;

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
