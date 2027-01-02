using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>A recording of the world golden's scene (<see cref="AlloyRenderer.VkWorldFixture"/>), off the frame's draw order or off
/// cull-shaped indirect lists. The rest says what lies on its surfaces and what draws them; plain, it is dry and drawn whole.</summary>
internal sealed record WorldFixtureShot(bool Indirect = false)
{
    /// <summary>Which of the deferred lit programs the frame's sun has it take.</summary>
    public ProgId Prog { get; init; } = ProgId.LitDeferred;
    /// <summary>The content pair every batch draws through instead, 0 for none.</summary>
    public int Feat { get; init; }
    /// <summary>How wet, how much snow, how full of puddles.</summary>
    public Vector3 Weather { get; init; }
    /// <summary>The pass writes the water that stands on its surfaces too, as it does for splashes that cannot take it from the
    /// area's wetness map.</summary>
    public bool Puddles => Weather.Z > 0f;
    /// <summary>What every draw's record says of how wet from a swim or how bloody it is, and whether the batches say so too.</summary>
    public float Word { get; init; }
    public bool Stained { get; init; }
    /// <summary>A fluid stands on every pixel, as a spill leaves it in the decal layer.</summary>
    public bool Pool { get; init; }
    /// <summary>The surfaces the G-buffer pass is told the frame has.</summary>
    public Surfaces On { get; init; }
    /// <summary>The coat (strength, roughness) and the sheen every draw's record has, as <see cref="MtrParams.ResetExt"/> leaves them
    /// where a material declares neither. Past 2 the sheen's last number marks them as skin and past 3 as strands.</summary>
    public Vector2 Coat { get; init; } = new(0f, -1f);
    public Vector4 Sheen { get; init; } = new(0f, 0f, 0f, -1f);
    /// <summary>The way to a white sun that casts no shadow, zero for a frame without one.</summary>
    public Vector3 Sun { get; init; }
}

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The targets the G-buffer pass of <paramref name="shot"/> draws into.</summary>
    private static VkTargets WorldFixtureTargets(WorldFixtureShot shot) => WorldFixtureG3(shot) ? VkTargets.Colour : VkTargets.ColourDry;

    /// <summary>Does it keep the G-buffer's last target? For its puddles, or for a layer its batches' pair sets, as a frame does.</summary>
    private static bool WorldFixtureG3(WorldFixtureShot shot) => shot.Puddles || VkKindsDrawn() != 0;

    /// <summary>Which half of its strip's width pixel <paramref name="i"/> shows, 0 or 1; -1 where no strip lies, or two do and the
    /// nearer may have a hole.</summary>
    internal static int WorldFixtureHalf(int i)
    {
        float ndc = (i % WorldFixtureSide + 0.5f) * 2f / WorldFixtureSide - 1f;
        int half = -1;
        foreach (WorldFixtureDraw p in WorldFixturePlan)
        {
            float u = (ndc * (10f - p.Z) - p.X0) / (p.X1 - p.X0);   // the camera stands at z = 10 and sees as wide as it is far
            if (u is < 0f or >= 1f) continue;
            if (half >= 0) return -1;
            half = u < 0.5f ? 0 : 1;
        }
        return half;
    }

    /// <summary>Recordings a shot waits for what a worker builds, ten milliseconds apart.</summary>
    private const int WorldFixtureTries = 6000;

    /// <summary>The fixture's scene as <paramref name="shot"/> has it until <paramref name="p"/> goes, <paramref name="checker"/> standing
    /// in for the noise that water and snow gather by and for the snow's lumps; what was refused, or "".</summary>
    private static string WorldFixtureDress(VkBackend vk, VkColourState s, WorldFixtureShot shot, ImageId checker, UniformPins p, ExtenderLog log)
    {
        p.Hold(_log, v => _log = v, log);   // a pair's program is asked for by a renderer that is up
        VkDeferredState d = VkDefOn(vk);
        d.SunActive = false;
        d.SunGbufActive = shot.Prog == ProgId.LitDeferredNoSun;
        d.NoSoftGbufActive = shot.Prog == ProgId.LitDeferredNoSoft;
        p.Hold(s.FrameNow, v => s.FrameNow = v, 40f);
        p.Hold(_vkSpill.LiveAt, v => _vkSpill.LiveAt = v, -1);
        p.Hold(_vkWxs, v => _vkWxs = v, new VkWxSurfState { Dev = vk, NoiseTex = checker, SnowClump = checker, Tile = s.Raw });
        Weather.WorldFixturePins(p, shot.Weather);
        if (shot.Sun != Vector3.Zero)
            p.Hold((FrameInputs.HasAreaDiffuse, FrameInputs.AreaDiffuse, FrameInputs.AreaDiffuseDir),
                   v => (FrameInputs.HasAreaDiffuse, FrameInputs.AreaDiffuse, FrameInputs.AreaDiffuseDir) = v, (true, Vector3.One, Vector3.Normalize(shot.Sun)));
        SurfaceKind marked = shot.Sheen.W switch { >= 3f => SurfaceKind.Strand, >= 2f => SurfaceKind.Skin, _ => SurfaceKind.None };
        for (int g = 0; g < WorldFixtureGroups; g++) (_batch[g].Feat, _batch[g].Stained, _batch[g].Kinds) = (shot.Feat, shot.Stained, marked);
        for (int i = WorldFixtureSlot; i < WorldFixtureSlot + WorldFixtureDrawN; i++)
        {
            (_dData[i].FeatX, _dData[i].Ext.Ext2.Y, _dData[i].Ext.Ext1) = (shot.Feat, shot.Word, shot.Sheen);
            (_dData[i].Ext.Ext0.Z, _dData[i].Ext.Ext0.W) = (shot.Coat.X, shot.Coat.Y);
        }
        for (int t = 0; !WorldFixtureBuilt(vk, s, shot); t++)
        {
            if (d.SunGbufFailed || d.NoSoftGbufFailed) return $"{shot.Prog} was refused";
            if (t == WorldFixtureTries) return $"{shot.Prog}, content {shot.Feat}, was not built";
            WorldFixtureNextFrame();
        }
        return "";
    }

    /// <summary>Has a worker built what draws <paramref name="shot"/> whole?</summary>
    private static bool WorldFixtureBuilt(VkBackend vk, VkColourState s, WorldFixtureShot shot)
    {
        VkTargets into = WorldFixtureTargets(shot);
        if (_vkdef.SunGbufActive && !VkDefNoSunGbufReady(vk, s, into) || _vkdef.NoSoftGbufActive && !VkDefNoSoftGbufReady(vk, s, into)) return false;
        ContentVariant twin = _vkdef.SunGbufActive ? ContentVariant.DeferredNoSun : ContentVariant.Deferred;
        if (ContentPrograms.IsForwardOnly(shot.Feat)) twin = ContentVariant.Forward;
        return shot.Feat == 0 || VkContentReady(shot.Feat, twin, 0, into, 0) != null;
    }

    /// <summary>Does <paramref name="shot"/> draw with a cut that did not draw all it can in <paramref name="f"/>, its last frame of
    /// <paramref name="passes"/>?</summary>
    private static bool WorldFixtureWaits(WorldFixtureShot shot, WorldFixtureFrame f, int passes)
        => shot.On != Surfaces.Any && !shot.Stained && f.Cut < f.Cuttable && passes < WorldFixtureTries;

    /// <summary>The next frame, the workers given time and the surfaces left as they are.</summary>
    private static void WorldFixtureNextFrame()
    {
        BlockingWait.Sleep(10, "a self-check, before any frame");
        VkFixtureNextFrame();
        Weather.WorldFixtureStill();
    }

    /// <summary>Four millimetres of blood over the whole frame, level and shiny, as <c>cx_spill_cs</c> leaves it: on the ground, which
    /// lies <paramref name="under"/> metres below what the frame shows, <paramref name="raised"/> when that is further than the ground's relief.</summary>
    private static bool WorldFixturePool(VkBackend vk, CommandList cl, VkColourState s, ExtenderLog log, float under = 0f, bool raised = false)
    {
        VkDecalState d = VkDecalOwner(vk);
        if (!VkDecalEnsure(vk, d, s, WorldFixtureSide, WorldFixtureSide, log)) return false;
        ReadOnlySpan<ColorAttachment> pool =
        [
            new(d.Nrm, 0, 0, LoadOp.Clear, StoreOp.Store, new Vector4(0f, 0f, 4f - 1000f * under, (raised ? 4f : 2f) + 255f / 128f)),
            new(d.Pbr, 0, 0, LoadOp.Clear, StoreOp.Store, new Vector4(0.5f, 0.05f, 0.05f, 0.9f)),
        ];
        cl.BeginRenderPass(new RenderPassDesc(pool));
        cl.EndRenderPass();
        _vkSpill.LiveAt = _frameSeq;
        return true;
    }

    /// <summary>Lets go of what was built of content pair <paramref name="feat"/>, whose number the next check's may take.</summary>
    internal static void VkContentForgetForCheck(VkBackend vk, int feat)
    {
        vk.WaitSubmitted();
        foreach (ContentVariant v in Enum.GetValues<ContentVariant>())
        {
            _vkc.ContentFailed.Remove(VkContentKey(feat, v));
            if (_vkc.Content.Remove(VkContentKey(feat, v), out VkProg? p)) VkProgFree(vk, p);
        }
    }
}

internal static unsafe partial class Weather
{
    /// <summary>Surfaces as wet, as snowed on and as full of puddles as <paramref name="lies"/> says, under what laid it there.</summary>
    internal static void WorldFixturePins(UniformPins p, Vector3 lies)
    {
        Kind kind = lies.X > 0f ? Kind.Rain : lies.Y > 0f ? Kind.Snow : Kind.None;
        p.Hold(Enabled.V, Enabled.SetTransient, true);
        p.Hold((_wet, _snow, _puddle), v => (_wet, _snow, _puddle) = v, (lies.X, lies.Y, lies.Z));
        p.Hold((_off, CurrentKind, Density), v => (_off, CurrentKind, Density) = v, (false, kind, kind == Kind.None ? 0f : 0.65f));
        p.Hold(_surfTick, v => _surfTick = v, new SurfaceTickState());
        p.Hold(_snowArea, v => _snowArea = v, new SnowAreaState());
        p.Hold((_vks.NoiseDone, _vks.ClumpDone), v => (_vks.NoiseDone, _vks.ClumpDone) = v, (true, true));
    }

    /// <summary>Takes this frame's step of the amounts as made: a check's frames all have the same.</summary>
    internal static void WorldFixtureStill() => _surfTick.Frame = AlloyRenderer.FrameSeq;
}
