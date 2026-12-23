using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>A world program's loose block: the values gathered here into the terms a fill takes, the block filled and staged
/// by Rust (<c>cx_alloy::frame::fill</c>). What a pass's binds share is read once for the pass, and again when a flag it is
/// read through moves; what a bind has of its own is read at the bind. A program whose terms are the ones its slice was
/// filled with keeps the slice, without a call.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>What the shared terms are read through: they are read again when any of it moves. <paramref name="Pass"/>
    /// counts the passes gathered, so nothing outlives the pass it was read for.</summary>
    private readonly record struct VkTermsKey(long Pass, int Frame, int VpX, int VpY, int VpW, int VpH, float Near, float Far,
                                              bool Capturing, bool Planar, bool Oit, long FogEpoch);

    /// <summary>The terms the binds of a pass share, and how often each half has come out different.</summary>
    private sealed class VkTermsState
    {
        public VkTermsKey Key;
        public bool Valid, HasLit;
        /// <summary>The pass block's stamp once the lit half was read, which stages it.</summary>
        public long LitStamp;
        public RustAlloyFeatTerms Feat;
        public RustAlloyLitTerms Lit;
        public long FeatSerial, LitSerial;
        public Weather.TrackLatch Tracks = new() { Frame = -1 };
    }

    /// <summary>The bytes of two term structs, which have no padding.</summary>
    private static bool VkSame<T>(in T a, in T b) where T : unmanaged
        => MemoryMarshal.AsBytes(new ReadOnlySpan<T>(in a)).SequenceEqual(MemoryMarshal.AsBytes(new ReadOnlySpan<T>(in b)));

    /// <summary>The shared terms for a bind under this view, read or still standing; <paramref name="lit"/> asks for the lit
    /// half and stages the pass block with it. Outside a gathered pass every bind reads them (<paramref name="again"/>).
    /// Hot: allocates nothing.</summary>
    private static VkTermsState VkSharedTerms(bool lit, int* viewport, float near, float far, bool again)
    {
        VkTermsState t = _vkc.Terms;
        var key = new VkTermsKey(_vkWorld.Passes, _frameSeq, viewport[0], viewport[1], viewport[2], viewport[3], near, far,
                                 _capturing, _planar, _vkc.Oit, FogVolume.Epoch);
        if (again || !t.Valid || key != t.Key)
        {
            t.Key = key;
            t.Valid = true;
            t.HasLit = false;
            FeatureTerms(viewport[2], viewport[3], out RustAlloyFeatTerms f);
            f.Now = VkFrameNow;
            if (!VkSame(in f, in t.Feat)) { t.Feat = f; t.FeatSerial++; }
        }
        if (lit && !(t.HasLit && t.LitStamp == _ps.Stamp))
        {
            VkLitTerms(viewport, near, far, ref t.Tracks, out RustAlloyLitTerms l);
            if (!VkSame(in l, in t.Lit)) { t.Lit = l; t.LitSerial++; }
            t.LitStamp = _ps.Stamp;
            t.HasLit = true;
        }
        return t;
    }

    /// <summary>What the lit stage reads past the feature terms and the pass block, which is staged for the view here.</summary>
    private static void VkLitTerms(int* viewport, float near, float far, ref Weather.TrackLatch tracks, out RustAlloyLitTerms l)
    {
        l = default;
        l.AoCutout = Ao.Cutout.V;
        l.AoMapOff = Ao.Map.V ? 0f : 1f;
        l.SsaoHalf = SsaoPassVk.Half ? 1 : 0;
        StagePass(viewport, near, far);
        l.Cubes = PassCubes;
        l.DecalZ = new Vector2(DecalLayer.Z0, DecalLayer.Z1);
        l.LightOcc = new Vector2(Lighting.HiddenLights.V ? 1f : 0f, GlossyRough);
        l.Material = MaterialModel;
        Weather.LitTerms(ref l, _capturing, ref tracks);
        l.CoverEsm = Weather.EsmTerms(_vkc.Oit);
        Weather.MapTerms(_capturing, out l.WxMapXf, out l.WxMapP);
        SkyView.LitTerms(VkSkyMap, _capturing && !_planar, out l.SkyVp, out l.SkyTerm);
        l.LmPages = LightmapBake.VkLivePages;
        l.LmMovers = LightmapBake.MoverMode;
    }

    /// <summary>What a bind of <paramref name="p"/> has of its own now. A flag that moves inside a pass belongs here.</summary>
    private static void VkBindTerms(VkProg p, in Matrix4x4 vp, out RustAlloyBindTerms b)
    {
        VkColourState s = _vkc;
        b = default;
        b.Vp = vp;
        b.Viz = _capturing ? 0 : _lightViz;
        b.DisplayBlend = s.DisplayBlend ? 1 : 0;
        b.Oit = s.Oit ? 1 : 0;
        if (p.Lit)
        {
            b.Kind = RustHost.FillLit;
            b.MirrorZ = _mirrorZ;
            b.LightRec = s.LightRec ? 1 : 0;
            b.LightVolMap = _vkLightVol.FrameMap;
            b.LightVolLive = _vkLightVol.FrameLive;
            b.FbBound = _vkWater.Ready ? 1 : 0;
            b.Capture = _capturing ? _planar ? 2 : 1 : 0;
            b.LmMoverOff = s.GbufWritten && !s.MoverDebt ? 1 : 0;
        }
        if (p.Lit ? p.Variant != ContentVariant.Depth : p.Id != ProgId.GlowOcclude) return;
        b.HlColour = _vkHl.TwinColour;
        b.HasHl = 1;
    }

    /// <summary>World program <paramref name="p"/>'s loose block for this bind, in the frame's arena: the slice it already has
    /// this frame when every term is the one that was filled in, or the bytes come out the same; else a fresh one. Its offset,
    /// or -1 (said by the arena) when the arena is full. One call into Rust when a term moved, none when not.</summary>
    private static int VkStageLoose(VkProg p, in Matrix4x4 vp, int* viewport, float near, float far)
    {
        VkColourState s = _vkc;
        VkTermsState t = VkSharedTerms(p.Lit, viewport, near, far, again: !_vkWorld.Collecting);
        VkBindTerms(p, in vp, out RustAlloyBindTerms b);
        bool native = p.StageA >= 0 || p.StageB >= 0;
        bool mine = VkLooseMine(p, s);
        if (mine && !native && p.FeatSerial == t.FeatSerial && (!p.Lit || p.LitSerial == t.LitSerial) && VkSame(in b, in p.LastTerms))
        {
            VkBindTally.CountReused();
            return p.LooseAt;
        }
        RustAlloyNativeTerms n = default;
        if (native) StageResources.VkNativeTerms(p.StageA, p.StageB, !_capturing, out n);
        int was = mine ? p.LooseAt : -1, at;
        fixed (RustAlloyFeatTerms* f = &t.Feat)
        fixed (RustAlloyLitTerms* l = &t.Lit)
            at = RustHost.cxrs_alloy_loose_stage(s.ArenaKey, VkLooseOf(p, s), &b, f, p.Lit ? l : null, native ? &n : null, was);
        if (at >= 0 && at == was) VkBindTally.CountReused();
        else
        {
            VkBindTally.CountStaged();
            if (mine && at >= 0) VkLooseChanged(p, s, s.ArenaBytes.Slice(at, p.BlockBytes));
        }
        (p.LooseAt, p.LooseFrame, p.LooseGen) = (at, _frameSeq, s.ArenaGen);
        (p.LastTerms, p.FeatSerial, p.LitSerial) = (b, t.FeatSerial, t.LitSerial);
        if (at >= 0) VkTap(s, p, s.ArenaBytes.Slice(at, p.BlockBytes));
        VkShadowSay(p, t);
        return at;
    }

    /// <summary>Is <paramref name="p"/>'s last slice one of this frame's arena?</summary>
    private static bool VkLooseMine(VkProg p, VkColourState s)
        => p.LooseAt >= 0 && p.LooseFrame == _frameSeq && p.LooseGen == s.ArenaGen;

    /// <summary>The block of <paramref name="p"/> as Rust fills it on this device, made at its first bind.</summary>
    private static ulong VkLooseOf(VkProg p, VkColourState s)
    {
        if (p.Loose != 0 && p.LooseDev == s.ArenaKey) return p.Loose;
        p.LooseDev = s.ArenaKey;
        return p.Loose = RustHost.cxrs_alloy_loose_of(s.ArenaKey, p.Handle);
    }

    /// <summary>The members of <paramref name="p"/>'s block, all it declares. Cold: a check, or a line of the log.</summary>
    private static LooseMember[] VkMembers(VkProg p)
    {
        ulong h = VkLooseOf(p, _vkc);
        return _vkc.Dev?.Fake is { } f && f.Whole.TryGetValue(h, out LooseMember[]? all) ? all : RustHost.LooseMembers(p.LooseDev, h);
    }

    /// <summary>Hands a check's device the block just filled for <paramref name="p"/>. Nothing in the client.</summary>
    private static void VkTap(VkColourState s, VkProg p, ReadOnlySpan<byte> block)
    {
        if (s.Dev?.Fake?.Filled is { } filled) filled(VkMembers(p), block.ToArray());
    }

    /// <summary>The same for a compute stage's block, at arena offset <paramref name="at"/>.</summary>
    private static void VkTap(VkColourState s, VkDefStage st, int at)
    {
        if (s.Dev?.Fake?.Filled is { } filled) filled(st.Members, s.ArenaBytes.Slice(at, st.BlockBytes).ToArray());
    }

    /// <summary>A content pair's caster block at the shadow map's size, staged and recorded into <paramref name="cl"/> outside
    /// any pass; its offset, or -1 when the arena is full. <paramref name="dither"/> is <c>uCastDither</c>.</summary>
    private static int VkStageCaster(CommandList cl, VkProg p, int dither, int mapSize)
    {
        VkColourState s = _vkc;
        FeatureTerms(mapSize, mapSize, out RustAlloyFeatTerms f);
        f.LodBias = 0f;
        f.Now = VkFrameNow;
        var b = new RustAlloyBindTerms { Kind = RustHost.FillCaster, CastDither = dither };
        RustAlloyNativeTerms n = default;
        bool native = p.StageA >= 0 || p.StageB >= 0;
        if (native) StageResources.VkNativeTerms(p.StageA, p.StageB, !_capturing, out n);
        int at = RustHost.cxrs_alloy_loose_stage(s.ArenaKey, VkLooseOf(p, s), &b, &f, null, native ? &n : null, -1);
        if (at < 0) return -1;
        cl.UpdateBuffer(s.Arena, at, s.ArenaBytes.Slice(at, (p.BlockBytes + 3) & ~3));
        VkTap(s, p, s.ArenaBytes.Slice(at, p.BlockBytes));
        return at;
    }
}
