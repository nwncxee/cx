using System;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The grass class (<see cref="PassId.GrassOwned"/>) on Vulkan: <see cref="GrassField"/>'s own bake and plan, the
/// scatter regenerating every visible blade into the command and record buffers, then the cards' depth prepass and the
/// procedural blades and atlas cards drawn indirect from them, after the deferred lights. The same draws go again
/// into the sun cascades the next frame's bake re-baked, and into the velocity field after the camera's.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The class's resources on one device, replaced whole with the device.</summary>
    private sealed class VkGrassState
    {
        public VkBackend? Dev;
        public bool Tried, Live, CastLive, MotionLive, Prepass;
        public VkProg? Cards, Blades, CardDepth, BladeDepth, CardMotion, BladeMotion;
        public readonly GrassField.VkLocs LC = new(), LB = new(), LCD = new(), LBD = new(), LCM = new(), LBM = new();
        public VkDefStage? Scatter;
        public GrassField.ScatterLoc LS;
        /// <summary>Rust made the stages' cascade and velocity pipelines (a refused one's path casts, or paints, nothing).</summary>
        public bool CastCards, CastBlades, MotionCards, MotionBlades;
        public BufferId Faces, Patches, Mats, Out, Cmd;
        public long PatchCap, MatCap, OutCap;
        public long OutEpoch = -1;
        public ImageId Push, Ground;
        public int GroundW, GroundH;
        /// <summary>The ground copy's format on this device, settled when the class opens.</summary>
        public Format GroundFmt;
        /// <summary>The push field's generation the image holds; -1 = never sent.</summary>
        public long PushSent = -1;
        public SamplerId Clamp;
        public int Step;
        /// <summary>Still-camera scatter cache: when the unjittered camera, eye, push field, and staged
        /// patch/material tables match the last frame's scatter, <see cref="Out"/> and <see cref="Cmd"/> remain valid.</summary>
        public bool ScatterValid;
        public Matrix4x4 ScatterVp;
        public Vector3 ScatterEye;
        public long ScatterCullGen = -1;
        public uint ScatterDataHash;
        public GrassField.VkScatterKey ScatterKey;
    }

    private static VkGrassState _vkGrass = new();

    /// <summary>Drop all compiled Vulkan grass programs and pipelines on <paramref name="vk"/> while preserving persistent buffers and images.
    /// On a content edge, preserve the scatter compute stage, grass programs, and all 8 pipelines when the spliced card/blade
    /// GLSL text is unchanged so cross-server transitions with identical resource chains avoid a ~150 ms synchronous rebuild.</summary>
    private static void VkGrassDropPrograms(VkBackend vk, bool contentEdge = false)
    {
        VkGrassState g = _vkGrass;
        if (g.Dev != vk) return;
        if (contentEdge && g.Tried && g.Scatter != null && g.Cards != null && !g.Cards.Embedded && _log is ExtenderLog log)
        {
            (string Vs, string Fs)? cardsGl = VkPrograms.GlText(VkPrograms.Id.Grass, log, embeddedOnly: false);
            bool cardsSame = cardsGl is { } cg
                && string.Equals(g.Cards.GlVs, cg.Vs, StringComparison.Ordinal)
                && string.Equals(g.Cards.GlFs, cg.Fs, StringComparison.Ordinal);
            bool bladesSame = false;
            if (cardsSame && g.Blades != null && !g.Blades.Embedded)
            {
                (string Vs, string Fs)? bladesGl = VkPrograms.GlText(VkPrograms.Id.GrassBlade, log, embeddedOnly: false);
                bladesSame = bladesGl is { } bg
                    && string.Equals(g.Blades.GlVs, bg.Vs, StringComparison.Ordinal)
                    && string.Equals(g.Blades.GlFs, bg.Fs, StringComparison.Ordinal);
            }
            if (cardsSame && bladesSame) return;
        }
        g.CastCards = g.CastBlades = g.MotionCards = g.MotionBlades = false;
        VkDefStageFree(vk, ref g.Scatter);
        VkProgFree(vk, g.Cards); VkProgFree(vk, g.Blades);
        VkProgFree(vk, g.CardDepth); VkProgFree(vk, g.BladeDepth);
        VkProgFree(vk, g.CardMotion); VkProgFree(vk, g.BladeMotion);
        g.Cards = g.Blades = g.CardDepth = g.BladeDepth = g.CardMotion = g.BladeMotion = null;
        g.Tried = false;
        g.Prepass = false;
        g.Step = 0;
    }

    /// <summary>What one grass draw writes: the scene colour, the cards' prepass depth, a sun cascade's depth, or the
    /// velocity field.</summary>
    private enum GrassDraw : byte { Colour, Prepass, Cast, Motion }

    /// <summary>One grass draw's terms: its kind, the camera (and last frame's, for the velocity), the viewport and
    /// clip range, the light rig, the ground copy, and whether the cards' fringe blends over the prepass's core.</summary>
    private readonly struct VkGrassView(GrassDraw kind, Matrix4x4* vp, Matrix4x4* prevVp, int* viewport, float near, float far,
                                        bool lightingOn, bool ground, bool soft)
    {
        public readonly GrassDraw Kind = kind;
        public readonly Matrix4x4* Vp = vp, PrevVp = prevVp;
        public readonly int* Viewport = viewport;
        public readonly float Near = near, Far = far;
        public readonly bool LightingOn = lightingOn, Ground = ground, Soft = soft;
    }

    /// <summary>The cards' fringe over the prepass's core, as an engine blend pair (<c>1 + src * 8 + dst</c>): source
    /// alpha over one minus it.</summary>
    private const int GrassFringe = 1 + 0 * 8 + 1;
    /// <summary>Initial lazy allocation tier for <c>vk grass records</c> (4 MiB), doubling up to <see cref="GrassField.VkRecordBytes"/>.</summary>
    private const long GrassOutMinBytes = 4L << 20;

    private static long VkGrassOutTier(long needBytes)
    {
        long cap = GrassOutMinBytes;
        while (cap < needBytes && cap < GrassField.VkRecordBytes)
            cap = Math.Min(cap * 2, GrassField.VkRecordBytes);
        return Math.Min(cap, GrassField.VkRecordBytes);
    }

    /// <summary>Undo this frame's sub-pixel projection jitter from a perspective unfolded view-projection matrix so
    /// still-camera scatter checks and patch culling do not oscillate with the Halton cycle.</summary>
    private static Matrix4x4 VkGrassUnjitter(in Matrix4x4 gl)
    {
        float jx = PostChain.JitterX, jy = PostChain.JitterY;
        if ((jx == 0f && jy == 0f) || _lodScale == 0f) return gl;
        Matrix4x4 u = gl;
        u.M11 -= jx * u.M14; u.M21 -= jx * u.M24; u.M31 -= jx * u.M34; u.M41 -= jx * u.M44;
        u.M12 -= jy * u.M14; u.M22 -= jy * u.M24; u.M32 -= jy * u.M34; u.M42 -= jy * u.M44;
        return u;
    }

    private static bool VkGrassNear(float a, float b)
        => MathF.Abs(a - b) <= 1e-5f * MathF.Max(1f, MathF.Max(MathF.Abs(a), MathF.Abs(b)));

    private static bool VkGrassVecNear(in Vector3 a, in Vector3 b)
        => VkGrassNear(a.X, b.X) && VkGrassNear(a.Y, b.Y) && VkGrassNear(a.Z, b.Z);

    private static bool VkGrassMatNear(in Matrix4x4 a, in Matrix4x4 b)
        => VkGrassNear(a.M11, b.M11) && VkGrassNear(a.M12, b.M12) && VkGrassNear(a.M13, b.M13) && VkGrassNear(a.M14, b.M14)
        && VkGrassNear(a.M21, b.M21) && VkGrassNear(a.M22, b.M22) && VkGrassNear(a.M23, b.M23) && VkGrassNear(a.M24, b.M24)
        && VkGrassNear(a.M31, b.M31) && VkGrassNear(a.M32, b.M32) && VkGrassNear(a.M33, b.M33) && VkGrassNear(a.M34, b.M34)
        && VkGrassNear(a.M41, b.M41) && VkGrassNear(a.M42, b.M42) && VkGrassNear(a.M43, b.M43) && VkGrassNear(a.M44, b.M44);

    /// <summary>The grass class into <paramref name="cl"/>: the tables sent, the scatter's two dispatches (cached when the
    /// unjittered camera, push field, and staged tables are unchanged), the ground copy, then one pass of blades and cards.
    /// False only when the uniform arena is full.</summary>
    private static bool VkGrassPass(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 vp, int* viewport,
                                    float near, float far, bool lightingOn, ExtenderLog log)
    {
        VkGrassState g = _vkGrass;
        if (g.Dev != vk) _vkGrass = g = new VkGrassState { Dev = vk };
        if (_capturing) return true;
        long epoch = GrassField.VkEpoch;
        if (g.OutEpoch != epoch)
        {
            g.OutEpoch = epoch;
            g.ScatterValid = false;
            if (!g.Out.IsNull)
            {
                vk.Destroy(g.Out);
                g.Out = default;
                g.OutCap = 0;
            }
        }
        // the velocity sweep and the cascades read what the pass last drew: off, that is nothing
        if (!GrassField.VkOn) { g.ScatterValid = false; GrassField.VkDrew(default, false); return true; }
        if (!VkGrassEnsure(vk, g, log)) { g.ScatterValid = false; return true; }
        Matrix4x4 m = vp, gl = WorldDepth.Unfold(vp), glClean = VkGrassUnjitter(in gl);
        bool staged = GrassField.StageVk(&glClean, g.Blades != null, out GrassField.VkFrame f);
        GrassField.VkTakeRead(cl);
        if (!staged || f.Patches == 0)
        {
            g.ScatterValid = false;
            return true;
        }
        long needOut = GrassField.VkRecordBytesNeeded(in f);
        if (g.Out.IsNull || g.OutCap < needOut)
        {
            if (!HeldBuffer.Grow(vk, ref g.Out, ref g.OutCap, VkGrassOutTier(needOut), BufferUse.Storage, MemoryKind.Device, PipeFeatures.Grass + "records"))
            {
                g.OutCap = 0;
                g.ScatterValid = false;
                GrassField.VkDrew(default, false);
                return true;
            }
            g.ScatterValid = false;
        }
        ReadOnlySpan<byte> faces = GrassField.VkNewFaces(out long faceAt);
        bool facesChanged = !faces.IsEmpty;
        if (facesChanged) cl.UpdateBuffer(g.Faces, faceAt, faces);
        ReadOnlySpan<byte> push = GrassField.VkPush(ref g.PushSent);
        if (!push.IsEmpty) vk.Upload(g.Push, 0, 0, push);

        long cullGen = GrassField.VkPushCullGen;
        Vector3 eye = EyePos;
        GrassField.VkScatterKey key = GrassField.VkScatterState(in f, g.Blades != null);
        bool candidate = g.ScatterValid && !facesChanged
                      && g.ScatterCullGen == cullGen && key == g.ScatterKey
                      && VkGrassVecNear(in eye, in g.ScatterEye) && VkGrassMatNear(in glClean, in g.ScatterVp);
        uint dataHash = 0;
        bool cacheHit = candidate && (dataHash = GrassField.VkScatterDataHash(in f)) == g.ScatterDataHash;
        int arena0;
        if (!cacheHit)
        {
            ReadOnlySpan<byte> patches = MemoryMarshal.AsBytes(GrassField.VkPatches(f.Patches));
            ReadOnlySpan<byte> mats = MemoryMarshal.AsBytes(GrassField.VkMats(f.Mats));
            if (!HeldBuffer.Doubled(vk, ref g.Patches, ref g.PatchCap, Math.Max(patches.Length, 64), BufferUse.Storage, MemoryKind.Upload, PipeFeatures.Grass + "patches")
                || !HeldBuffer.Doubled(vk, ref g.Mats, ref g.MatCap, Math.Max(mats.Length, 64), BufferUse.Storage, MemoryKind.Upload, PipeFeatures.Grass + "materials"))
            {
                g.ScatterValid = false;
                return true;
            }
            cl.UpdateBuffer(g.Patches, 0, patches);
            cl.UpdateBuffer(g.Mats, 0, mats);
            Span<uint> cmd = stackalloc uint[GrassField.VkCmds * 4];
            GrassField.VkCommands(cmd);
            cl.UpdateBuffer(g.Cmd, 0, MemoryMarshal.AsBytes(cmd));

            // both scatter blocks staged, then the arena range they took sent ahead of the dispatches reading it
            arena0 = c.ArenaUsed;
            VkDefStage sc = g.Scatter!;
            int scatter = VkGrassScatterBlock(g, &glClean, 0), clamp = VkGrassScatterBlock(g, &glClean, f.Mats);
            if (scatter < 0 || clamp < 0) { g.ScatterValid = false; return false; }
            int len = (c.ArenaUsed - arena0 + 3) & ~3;
            cl.UpdateBuffer(c.Arena, arena0, c.ArenaBytes.AsSpan(arena0, Math.Min(len, ArenaCap - arena0)));
            cl.SetPipeline(sc.Pipe);
            VkGrassScatterBind(cl, g, c, scatter);
            cl.Dispatch(f.Patches, f.Split);
            VkGrassScatterBind(cl, g, c, clamp);
            cl.Dispatch(1);

            g.ScatterValid = true;
            g.ScatterVp = glClean;
            g.ScatterEye = eye;
            g.ScatterCullGen = cullGen;
            g.ScatterKey = key;
            g.ScatterDataHash = candidate ? dataHash : GrassField.VkScatterDataHash(in f);
        }

        // the frame as it stands before the grass, for the root blend and the blades' fade into the ground
        bool ground = GrassField.VkWantsGround(in f) && VkGrassGround(vk, g, c.W, c.H);
        if (ground)
        {
            cl.BlitImage(new BlitImageCmd(c.Hdr, new Rect(0, 0, c.W, c.H), g.Ground, new Rect(0, 0, g.GroundW, g.GroundH), Filter.Linear));
            ReadOnlySpan<ImageId> read = [g.Ground];
            cl.ReadImages(read);
        }
        ReadOnlySpan<ImageBinding> own = [new(TextureSlots.GrassPush, g.Push, g.Clamp),
                                          new(TextureSlots.GrassGround, ground ? g.Ground : c.Tex2D, g.Clamp)];
        Span<BufferBinding> storage = stackalloc BufferBinding[6];
        int ns = 0;
        storage[ns++] = new BufferBinding(SsboSlots.GrassMats, g.Mats);
        storage[ns++] = new BufferBinding(SsboSlots.GrassInst, g.Out);
        if (lightingOn && !VkDeferredLights().IsNull)
        {
            storage[ns++] = new BufferBinding(SsboSlots.Lights, VkDeferredLights());
            if (!VkClusterCounts.IsNull) storage[ns++] = new BufferBinding(SsboSlots.ClusterCount, VkClusterCounts);
            if (!VkClusterIdx.IsNull) storage[ns++] = new BufferBinding(SsboSlots.ClusterIdx, VkClusterIdx);
            if (!VkMovers.IsNull) storage[ns++] = new BufferBinding(SsboSlots.Movers, VkMovers);
        }

        VkWorldBegin(WorldKindGrass);
        arena0 = c.ArenaUsed;
        bool prepass = f.Slots > 0 && g.Prepass;
        if (prepass)
        {
            var pre = new VkGrassView(GrassDraw.Prepass, &m, null, viewport, near, far, false, ground, true);
            if (!VkGrassDraws(g, g.CardDepth!, g.LCD, in f, in pre, true, VkTargets.ForwardDepth, 0,
                              new DepthState(true, true, WorldDepth.Nearer), own, storage[..ns])) { VkWorldAbandon(arena0); return false; }
        }
        var colour = new VkGrassView(GrassDraw.Colour, &m, null, viewport, near, far, lightingOn, ground, prepass);
        if (f.BladeNear + f.BladeFar > 0 && g.Blades != null
            && !VkGrassDraws(g, g.Blades, g.LB, in f, in colour, false, VkTargets.Forward, 0,
                             new DepthState(true, true, WorldDepth.NearerOrEqual), own, storage[..ns])) { VkWorldAbandon(arena0); return false; }
        if (f.Slots > 0 && g.Cards != null
            && !VkGrassDraws(g, g.Cards, g.LC, in f, in colour, true, VkTargets.Forward, prepass ? GrassFringe : 0,
                             new DepthState(true, !prepass, WorldDepth.NearerOrEqual), own, storage[..ns])) { VkWorldAbandon(arena0); return false; }
        ReadOnlySpan<ColorAttachment> colors = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default)];
        if (_vkWorld.NBatches == 0) VkWorldAbandon(arena0);
        else if (!VkWorldFlush(cl, c, arena0, colors, new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear),
                               viewport[2], viewport[3], indirect: false, phase: 0, commands: g.Cmd))
        {
            GrassField.VkDrew(default, false);
            return true;
        }
        GrassField.VkDrew(in f, ground);
        if (!g.Live)
        {
            g.Live = true;
            log.Always($"AlloyRenderer: the Vulkan grass is LIVE -- {f.Patches} patch(es) scattered, {f.BladeNear}+{f.BladeFar} "
                     + $"blade record(s) reserved, {f.Slots} card slot(s){(ground ? ", the ground copy taken" : "")}; the card prepass "
                     + $"{(g.Prepass ? "on, the fringe blended" : "REFUSED, the cards write their own depth")}, casting into the sun "
                     + $"cascades {VkGrassArmed(g.CastCards, g.CastBlades, g.Blades)}, velocity {VkGrassArmed(g.MotionCards, g.MotionBlades, g.Blades)}");
        }
        return true;
    }

    /// <summary>A late draw's state for the LIVE line: both paths armed, or which one was refused.</summary>
    private static string VkGrassArmed(bool cards, bool blades, VkProg? bladeStage)
        => !cards ? "REFUSED" : bladeStage != null && !blades ? "armed for cards, REFUSED for blades" : "armed";

    /// <summary>One stage's blades (both regions, a strip each) or cards (every slot with its atlas) into the world pass
    /// being gathered, each draw a plain batch on its own bind and block, into <paramref name="targets"/> blended by engine
    /// pair <paramref name="blend"/> under <paramref name="depth"/>. A program Rust refused sits its draws out (said once).
    /// False only when the uniform arena is full.</summary>
    private static bool VkGrassDraws(VkGrassState g, VkProg p, GrassField.VkLocs v, in GrassField.VkFrame f, in VkGrassView d,
                                     bool cards, VkTargets targets, int blend, DepthState depth, ReadOnlySpan<ImageBinding> own,
                                     ReadOnlySpan<BufferBinding> storage)
    {
        int n = cards ? f.Slots : 2;
        for (int k = 0; k < n; k++)
        {
            int tid = 0;
            Vector3 dif = default, amb = default;
            if (cards) { if ((tid = GrassField.VkSlot(k, out dif, out amb)) == 0) continue; }
            else if ((k == 0 ? f.BladeNear : f.BladeFar) <= 0 || (d.Kind == GrassDraw.Motion && k == 1)) continue;
            int at = VkGrassBlock(p, v, in d, cards, k == 1, dif, amb);
            int pass = d.Kind == GrassDraw.Colour ? VkArenaPass() : -1;
            if (at < 0 || d.Kind == GrassDraw.Colour && pass < 0) return false;
            if (!VkWorldOwnBind(p, at, storage, pass, tid, own)) continue;
            VkWorldPlain(cards ? 2 + k : k, !cards, depth, targets, blend);
        }
        return true;
    }

    /// <summary>A draw's loose block: the colour terms (the pass block staged inside) or the depth ones, then the blade
    /// strip's segments or the card material's colours. Its arena offset.</summary>
    private static int VkGrassBlock(VkProg p, GrassField.VkLocs v, in VkGrassView d, bool cards, bool farBlades, Vector3 dif, Vector3 amb)
    {
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            if (d.Kind == GrassDraw.Colour)
                GrassField.VkColourTerms(v, d.Vp, d.Viewport, d.Near, d.Far, d.LightingOn, d.Ground, cards, d.Soft);
            else GrassField.VkDepthTerms(v, d.Vp, d.Viewport, d.Kind == GrassDraw.Cast, d.Soft, d.PrevVp, d.Ground);
            if (cards)
            {
                LooseBlock.Set(v.L.MatDif, [dif.X, dif.Y, dif.Z]);
                LooseBlock.Set(v.L.MatAmb, [amb.X, amb.Y, amb.Z]);
            }
            else LooseBlock.Set(v.L.Segments, GrassField.VkSegments(farBlades));
        }
        finally { LooseBlock.EndCapture(); }
        return VkArena(p.Block);
    }

    /// <summary>Last pass's blades and cards into the sun cascade layers the caster flush just re-baked -- the bits of
    /// <paramref name="statMask"/> in <paramref name="stat"/>, of <paramref name="dynMask"/> in <paramref name="dyn"/> --
    /// under each cascade's baked matrix. The flush runs ahead of this frame's scatter, so the records are last frame's.</summary>
    internal static void VkGrassShadows(VkBackend vk, CommandList cl, ImageId stat, int statMask, ImageId dyn, int dynMask, int size)
    {
        VkGrassState g = _vkGrass;
        if ((statMask | dynMask) == 0 || g.Dev != vk) return;
        GrassField.VkFrame f = GrassField.VkLast(out _);
        bool blades = f.BladeNear + f.BladeFar > 0 && g.CastBlades, cards = f.Slots > 0 && g.CastCards;
        if (f.Patches == 0 || g.Out.IsNull || !(blades || cards)) return;
        VkColourState c = _vkc;
        Span<ImageBinding> ownB = stackalloc ImageBinding[CastOwnMax], ownC = stackalloc ImageBinding[CastOwnMax];
        ownB = ownB[..(blades ? VkGrassCastOwn(g.BladeDepth!, g, c, ownB) : 0)];
        ownC = ownC[..(cards ? VkGrassCastOwn(g.CardDepth!, g, c, ownC) : 0)];
        ReadOnlySpan<BufferBinding> storage = [new(SsboSlots.GrassMats, g.Mats), new(SsboSlots.GrassInst, g.Out)];
        int* viewport = stackalloc int[4] { 0, 0, size, size };
        var cast = new DepthState(true, true, GlDepth.NearerOrEqual);
        int drawn = 0;
        for (int t = 0; t < 2; t++)
        {
            int mask = t == 0 ? statMask : dynMask;
            ImageId img = t == 0 ? stat : dyn;
            for (int i = 0; !img.IsNull && mask >> i != 0; i++)
            {
                if ((mask >> i & 1) == 0) continue;
                Matrix4x4 vp = WorldDepth.FoldGl(CasterPass.CascadeVpOf(i));
                var d = new VkGrassView(GrassDraw.Cast, &vp, null, viewport, 0f, 0f, false, false, false);
                VkWorldBegin(WorldKindGrassCast);
                int arena0 = c.ArenaUsed;
                if (blades && !VkGrassDraws(g, g.BladeDepth!, g.LBD, in f, in d, false, VkTargets.Cast, 0, cast, ownB, storage)
                    || cards && !VkGrassDraws(g, g.CardDepth!, g.LCD, in f, in d, true, VkTargets.Cast, 0, cast, ownC, storage))
                {
                    VkWorldAbandon(arena0);
                    return;
                }
                if (_vkWorld.NBatches == 0) { VkWorldAbandon(arena0); continue; }
                if (!VkWorldFlush(cl, c, arena0, default, new DepthAttachment(img, 0, i, LoadOp.Load, StoreOp.Store, GlDepth.Clear),
                                  size, size, indirect: false, phase: 0, commands: g.Cmd)) return;
                drawn++;
            }
        }
        if (!g.CastLive && drawn > 0)
        {
            g.CastLive = true;
            _log?.Always($"AlloyRenderer: the Vulkan grass shadows are LIVE -- {drawn} cascade layer(s) took last frame's "
                       + $"{f.BladeNear + f.BladeFar} blade record(s) and {f.Slots} card slot(s) at {size}px");
        }
    }

    /// <summary>Did the card cascade caster build? Without it the bake re-bakes no cascade for the grass.</summary>
    internal static bool VkGrassCasts => _vkGrass.CastCards;

    /// <summary>Room for a depth stage's own images: the push field, the ground copy and each shadow map it declares.</summary>
    private const int CastOwnMax = 16;

    /// <summary>A cast program's own images into <paramref name="own"/>: the push field, and a stand-in for the ground
    /// copy and for every shadow map it declares -- the arrays the bake is writing may not be bound for reading.</summary>
    private static int VkGrassCastOwn(VkProg p, VkGrassState g, VkColourState c, Span<ImageBinding> own)
    {
        int n = 0;
        own[n++] = new ImageBinding(TextureSlots.GrassPush, g.Push, g.Clamp);
        own[n++] = new ImageBinding(TextureSlots.GrassGround, c.Tex2D, g.Clamp);
        foreach (VkOpaque o in p.Opaques)
            if (o.Set == 0 && o.Kind == VkBindKind.Sampled && !VkShadowMap(o.Name).IsNull && n < own.Length)
                own[n++] = VkStandInOf(in o, c);
        return n;
    }

    /// <summary>This frame's blades and cards into the velocity field <paramref name="vel"/> after the camera's and the
    /// movers', against the scene depth: each surviving fragment paints its own sway's vector, so TAA does not smear it.</summary>
    internal static void VkGrassMotion(VkBackend vk, CommandList cl, ImageId vel, int w, int h, Matrix4x4* vp, in Matrix4x4 prevVp)
    {
        VkGrassState g = _vkGrass;
        if (g.Dev != vk || _capturing) return;
        GrassField.VkFrame f = GrassField.VkLast(out bool ground);
        bool blades = f.BladeNear > 0 && g.MotionBlades, cards = f.Slots > 0 && g.MotionCards;
        if (f.Patches == 0 || g.Out.IsNull || !(blades || cards)) return;
        VkColourState c = _vkc;
        Matrix4x4 prev = prevVp;
        int* viewport = stackalloc int[4] { 0, 0, w, h };
        var d = new VkGrassView(GrassDraw.Motion, vp, &prev, viewport, 0f, 0f, false, ground, false);
        ReadOnlySpan<ImageBinding> own = [new(TextureSlots.GrassPush, g.Push, g.Clamp), new(TextureSlots.GrassGround, c.Tex2D, g.Clamp)];
        ReadOnlySpan<BufferBinding> storage = [new(SsboSlots.GrassMats, g.Mats), new(SsboSlots.GrassInst, g.Out)];
        var tested = new DepthState(true, false, WorldDepth.NearerOrEqual);
        VkWorldBegin(WorldKindGrassMotion);
        int arena0 = c.ArenaUsed;
        if (blades && !VkGrassDraws(g, g.BladeMotion!, g.LBM, in f, in d, false, VkTargets.Velocity, 0, tested, own, storage)
            || cards && !VkGrassDraws(g, g.CardMotion!, g.LCM, in f, in d, true, VkTargets.Velocity, 0, tested, own, storage)
            || _vkWorld.NBatches == 0)
        {
            VkWorldAbandon(arena0);
            return;
        }
        ReadOnlySpan<ColorAttachment> colors = [new(vel, 0, 0, LoadOp.Load, StoreOp.Store, default)];
        if (!VkWorldFlush(cl, c, arena0, colors, new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear),
                          w, h, indirect: false, phase: 0, writesDepth: false, commands: g.Cmd)) return;
        if (!g.MotionLive)
        {
            g.MotionLive = true;
            _log?.Always($"AlloyRenderer: the Vulkan grass velocity is LIVE -- {f.BladeNear} near-blade record(s) and "
                       + $"{f.Slots} card slot(s) over the camera field");
        }
    }

    /// <summary>One scatter dispatch's loose block, <paramref name="clamp"/> its pass switch; its arena offset.</summary>
    private static int VkGrassScatterBlock(VkGrassState g, Matrix4x4* vp, int clamp)
    {
        VkDefStage sc = g.Scatter!;
        Array.Clear(sc.Block);
        LooseBlock.Capture(sc.Members, sc.Block);
        try { GrassField.VkScatterTerms(in g.LS, vp, clamp); }
        finally { LooseBlock.EndCapture(); }
        return VkArena(sc.Block);
    }

    /// <summary>The scatter's set: its block, the five buffers it reads and writes, the push field.</summary>
    private static void VkGrassScatterBind(CommandList cl, VkGrassState g, VkColourState c, int loose)
    {
        VkDefStage sc = g.Scatter!;
        Span<BufferBinding> ubo = stackalloc BufferBinding[4];
        Span<BufferBinding> ssbo = stackalloc BufferBinding[8];
        Span<ImageBinding> sampled = stackalloc ImageBinding[4];
        int nu = 0, ns = 0, nt = 0;
        foreach (VkOpaque o in sc.Opaques)
        {
            if (o.Set != 0) continue;
            switch (o.Kind)
            {
                case VkBindKind.UniformBlock:
                    ubo[nu++] = o.Binding == UboSlots.Loose ? new BufferBinding(o.Binding, c.Arena, loose, sc.Block.Length)
                              : new BufferBinding(o.Binding, c.ZeroUbo);
                    break;
                case VkBindKind.StorageBlock:
                    ssbo[ns++] = new BufferBinding(o.Binding, o.Binding switch
                    {
                        SsboSlots.GrassFaces => g.Faces, SsboSlots.GrassPatches => g.Patches, SsboSlots.GrassMats => g.Mats,
                        SsboSlots.GrassOut => g.Out, SsboSlots.GrassCmd => g.Cmd, _ => c.ZeroSsbo,
                    });
                    break;
                case VkBindKind.Sampled:
                    sampled[nt++] = new ImageBinding(o.Binding, g.Push, g.Clamp);
                    break;
            }
        }
        VkBindTally.Count(VkBindBy.Effects);
        cl.BindSet(0, new BindSet(ubo[..nu], ssbo[..ns], sampled[..nt], default));
    }

    /// <summary>How the ground copy is reached: the scene colour blits into it and the blades sample it, filtered.</summary>
    private const ImageUse GroundUse = ImageUse.Sampled | ImageUse.CopyDst;

    /// <summary>The ground copy at half the scene's size, made on first ask and resized with the view.</summary>
    private static bool VkGrassGround(VkBackend vk, VkGrassState g, int w, int h)
    {
        int gw = Math.Max(w / 2, 1), gh = Math.Max(h / 2, 1);
        if (!g.Ground.IsNull && g.GroundW == gw && g.GroundH == gh) return true;
        vk.Destroy(g.Ground);
        g.Ground = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, g.GroundFmt, gw, gh, 1, 1, 1, 1,
                                                GroundUse, PipeFeatures.Grass + "ground copy", AliasLanes.Wide));
        g.GroundW = gw; g.GroundH = gh;
        return !g.Ground.IsNull;
    }

    /// <summary>Under the loading hold: step grass compute scatter and grass graphics pipelines within
    /// <paramref name="deadlineTicks"/>. True when done (or disabled/refused).</summary>
    internal static bool VkGrassPrewarmStep(VkBackend vk, long deadlineTicks, ExtenderLog log)
    {
        if (!GrassField.VkOn) return true;
        VkGrassState g = _vkGrass;
        if (g.Dev != vk) _vkGrass = g = new VkGrassState { Dev = vk };
        if (g.Tried) return true;
        return VkGrassAdvance(vk, g, deadlineTicks, log);
    }

    /// <summary>The scatter, the stages, their pipelines and the class's buffers, made once per device. Without the
    /// scatter or the card stage the class sits the session out, said once; without the blades every atlas draws as
    /// cards, as GL's build falls back.</summary>
    private static bool VkGrassEnsure(VkBackend vk, VkGrassState g, ExtenderLog log)
    {
        if (!g.Tried) VkGrassAdvance(vk, g, long.MaxValue, log);
        return g.Scatter != null && g.Cards != null;
    }

    /// <summary>True when a grass depth/velocity auxiliary program may fall back to its embedded stage
    /// (only when the paired colour stage is itself embedded).</summary>
    internal static bool GrassAuxiliaryAllowsFallback(bool mainStageIsEmbedded) => mainStageIsEmbedded;

    /// <summary>The scatter dispatch, translated from <paramref name="src"/>.</summary>
    private static VkProgramText VkGrassScatterText(out string src)
        => VkGlsl.TranslateCompute(src = ShaderResource.Tokens(GrassField.ScatterCs), GrassField.VkUnits);

    private static bool VkGrassAdvance(VkBackend vk, VkGrassState g, long deadlineTicks, ExtenderLog log)
    {
        const int DoneStep = 6;
        while (g.Step < DoneStep)
        {
            switch (g.Step)
            {
                case 0:
                {
                    if (g.Clamp.IsNull) g.Clamp = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp));
                    // the blades read three channels of the ground and none of them negative, so it needs no alpha and no sign
                    if (g.GroundFmt == Format.Unknown) g.GroundFmt = PackedColour.Or16F(vk, GroundUse, PipeFeatures.Grass + "ground copy", log);
                    g.Scatter = VkDefCompile(vk, VkGrassScatterText(out string src), src, PipeFeatures.Grass + "scatter", log);
                    if (g.Scatter != null)
                    {
                        VkGrassState s = g;
                        LooseBlock.Resolve(g.Scatter.Names, () => s.LS = GrassField.ScatterLocs());
                    }
                    g.Step = 1;
                    break;
                }
                case 1:
                    g.Cards = VkGrassProgram(vk, VkPrograms.Id.Grass, g.LC, log);
                    if (g.Cards != null && !VkWorldPlainPipeline(vk, g.Cards, false, VkTargets.Forward)) { VkProgFree(vk, g.Cards); g.Cards = null; }
                    g.Step = 2;
                    break;
                case 2:
                    g.Blades = VkGrassProgram(vk, VkPrograms.Id.GrassBlade, g.LB, log);
                    if (g.Blades != null && !VkWorldPlainPipeline(vk, g.Blades, true, VkTargets.Forward))
                    {
                        VkProgFree(vk, g.Blades);
                        g.Blades = null;
                    }
                    g.Step = 3;
                    break;
                case 3:
                    if (g.Faces.IsNull) g.Faces = vk.CreateBuffer(new BufferDesc(GrassField.VkFaceBytes, BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, PipeFeatures.Grass + "faces"));
                    if (g.Cmd.IsNull) g.Cmd = vk.CreateBuffer(new BufferDesc(GrassField.VkCmds * 4 * sizeof(uint), BufferUse.Storage | BufferUse.Indirect | BufferUse.CopyDst,
                                                                               MemoryKind.Device, PipeFeatures.Grass + "commands"));
                    if (g.Push.IsNull) g.Push = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, GrassField.VkPushRes, GrassField.VkPushRes, 1, 1, 1, 1,
                                                                             ImageUse.Sampled | ImageUse.CopyDst, PipeFeatures.Grass + "push field"));
                    if (g.Scatter == null || g.Cards == null || g.Faces.IsNull || g.Cmd.IsNull || g.Push.IsNull || g.Clamp.IsNull)
                    {
                        VkGrassDropPrograms(vk);
                        g.Step = DoneStep;
                        g.Tried = true;
                        log.Always("AlloyRenderer: the Vulkan grass scatter, card stage or a buffer was REFUSED (logged above) -- NO grass is "
                                 + "drawn on Vulkan this session");
                        return true;
                    }
                    if (g.Blades == null) log.Always("AlloyRenderer: the Vulkan blade stage was REFUSED (logged above) -- every grass atlas draws as cards");
                    g.Step = 4;
                    break;
                case 4:
                {
                    bool cardsEmbedded = g.Cards!.Embedded;
                    g.CardDepth = VkGrassProgram(vk, VkPrograms.Id.GrassDepth, g.LCD, log,
                                                 forceEmbedded: cardsEmbedded, allowEmbeddedFallback: GrassAuxiliaryAllowsFallback(cardsEmbedded));
                    g.CardMotion = VkGrassProgram(vk, VkPrograms.Id.GrassMotion, g.LCM, log,
                                                  forceEmbedded: cardsEmbedded, allowEmbeddedFallback: GrassAuxiliaryAllowsFallback(cardsEmbedded));
                    // the prepass needs both its core and the cards' blended fringe over it
                    g.Prepass = g.CardDepth != null && VkWorldPlainPipeline(vk, g.CardDepth, false, VkTargets.ForwardDepth)
                             && VkWorldPlainPipeline(vk, g.Cards, false, VkTargets.Forward, GrassFringe);
                    g.CastCards = g.CardDepth != null && VkWorldPlainPipeline(vk, g.CardDepth, false, VkTargets.Cast);
                    g.MotionCards = g.CardMotion != null && VkWorldPlainPipeline(vk, g.CardMotion, false, VkTargets.Velocity);
                    g.Step = 5;
                    break;
                }
                case 5:
                    if (g.Blades != null)
                    {
                        bool bladesEmbedded = g.Blades.Embedded;
                        g.BladeDepth = VkGrassProgram(vk, VkPrograms.Id.GrassBladeDepth, g.LBD, log,
                                                      forceEmbedded: bladesEmbedded, allowEmbeddedFallback: GrassAuxiliaryAllowsFallback(bladesEmbedded));
                        g.BladeMotion = VkGrassProgram(vk, VkPrograms.Id.GrassBladeMotion, g.LBM, log,
                                                       forceEmbedded: bladesEmbedded, allowEmbeddedFallback: GrassAuxiliaryAllowsFallback(bladesEmbedded));
                        g.CastBlades = g.BladeDepth != null && VkWorldPlainPipeline(vk, g.BladeDepth, true, VkTargets.Cast);
                        g.MotionBlades = g.BladeMotion != null && VkWorldPlainPipeline(vk, g.BladeMotion, true, VkTargets.Velocity);
                    }
                    if (!g.Prepass)
                        log.Always("AlloyRenderer: the Vulkan grass card prepass was REFUSED (logged above) -- the cards write their own depth, "
                                 + "with no blended fringe");
                    if (!g.CastCards || g.Blades != null && !g.CastBlades)
                        log.Always("AlloyRenderer: a Vulkan grass cascade caster was REFUSED (logged above) -- that path casts no sun shadow");
                    if (!g.MotionCards || g.Blades != null && !g.MotionBlades)
                        log.Always("AlloyRenderer: a Vulkan grass velocity program was REFUSED (logged above) -- TAA takes the camera's vectors "
                                 + "over that path");
                    g.Step = DoneStep;
                    g.Tried = true;
                    return true;
            }
            if (Stopwatch.GetTimestamp() >= deadlineTicks) return false;
        }
        g.Tried = true;
        return true;
    }

    /// <summary>Program <paramref name="id"/> and its locations, or null (logged by the build).</summary>
    private static VkProg? VkGrassProgram(VkBackend vk, VkPrograms.Id id, GrassField.VkLocs v, ExtenderLog log,
                                          bool forceEmbedded = false, bool allowEmbeddedFallback = true)
    {
        VkProg? p = VkBuild(vk, id, log, forceEmbedded, allowEmbeddedFallback);
        if (p == null) return null;
        LooseBlock.Resolve(p.Names, () => { v.L = GrassField.Locate(); v.F = Programs.FeatLocs(); });
        return p;
    }
}
