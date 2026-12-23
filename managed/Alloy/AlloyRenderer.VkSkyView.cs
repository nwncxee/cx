using System;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The sky-visibility bake (<see cref="PassId.SkyMap"/>) on Vulkan: the overhead depth view lands in the caster flush
/// like any other, then <see cref="SkyView"/>'s one dispatch turns it into the map the lit stage reads as
/// <c>uSkyMap</c>, once per area and again when the static set changes. The map, the stage's pipeline and the
/// recording are Rust's (<c>cx_alloy::sky_view</c>); this loads the stage and splices what Rust records.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>A bake's rounds: a program load, the evictions <c>VkBackend.MakeRoom</c> may ask for (64), its last
    /// try, and the record that lands. A loop past it is a Rust answer that never settles: the area goes unbaked.</summary>
    private const int VkSkyMaxRounds = 72;

    /// <summary>Drop the compiled sky-visibility compute stage on <paramref name="vk"/> while preserving the baked map image.</summary>
    private static void VkSkyViewDropPrograms(VkBackend vk) => RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassSkyView);

    /// <summary>The baked map, or the null id until a bake landed for the area being drawn.</summary>
    internal static ImageId VkSkyMap => new(_vkc.Dev?.Fake?.SkyMap is { } held ? held : RustHost.cxrs_alloy_sky_view_map());

    /// <summary>The map describes an area that has gone; the next exterior frame bakes again.</summary>
    internal static void VkSkyRevoke() => RustHost.cxrs_alloy_sky_view_revoke();

    /// <summary>The map moved back to device memory and holds nothing: the overhead view renders again, and the bake
    /// after it refills the map.</summary>
    private static void VkSkyFollow(VkBackend vk)
    {
        if (RustHost.cxrs_alloy_sky_view_follow(vk.Handle) != 0) CasterPass.SkyMapLost();
    }

    /// <summary>A bake into <paramref name="map"/> is dropped, and the overhead view owed again, once
    /// <paramref name="moved"/> has run between two frames' follows; the view comes back as it was. Runs on the
    /// goldens' own device, never in a session, so the revoke it reaches is of no live map.</summary>
    internal static bool VkSkyDropsForCheck(VkBackend vk, ImageId map, Action moved)
    {
        int[] seen = [0];
        byte[] valid = [0];
        void Follow()
        {
            fixed (int* s = seen) fixed (byte* v = valid)
                if (RustHost.cxrs_alloy_sky_view_track_follow(vk.Handle, map.Value, s, v) != 0) CasterPass.SkyMapLost();
        }
        bool lost = CasterPass.SkyLostForCheck(() => { Follow(); valid[0] = 1; }, () => { moved(); Follow(); });
        return lost && valid[0] == 0;
    }

    /// <summary>The bake into <paramref name="cl"/>, after the flush that rendered <paramref name="depth"/>. A refusal
    /// is said once and the term stays at 1 everywhere until a shader reload.</summary>
    private static void VkSkyBake(VkBackend vk, CommandList cl, ImageId depth, in SkyFit fit)
    {
        var f = new RustAlloySkyFrame
        {
            Depth = depth.Value, ZeroUbo = _vkc.ZeroUbo.Value,
            ZAt0 = fit.ZAt0, ZPerDepth = fit.ZPerDepth, UvPerMetre = fit.UvPerMetre, RangeM = SkyMath.RangeM,
        };
        RustAlloySkyOut o;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < VkSkyMaxRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            switch (RustHost.cxrs_alloy_sky_view_record(vk.Handle, &f, &o))
            {
                case RustHost.PassRecorded:
                    cl.AppendRust(o.Bytes);
                    VkBindTally.Count(VkBindBy.Effects, o.Binds);
                    SkyView.Baked(in fit);
                    return;
                case RustHost.PassNeedPrograms:
                    VkSkyLoad(vk);
                    break;
                case RustHost.PassNeedRoom:
                    if (!vk.MakeRoom((long)SkyView.MapSize * SkyView.MapSize * 4, ref evictions, ref lastTry)) return;
                    break;
                default:
                    return;
            }
        }
    }

    /// <summary>The bake's stage, loaded; Rust stands the bake down when nothing of it was taken. Cold: once per device and
    /// shader reload.</summary>
    private static void VkSkyLoad(VkBackend vk)
    {
        SlotPrograms.Dispatch(vk, RustHost.PassSkyView, 0);
        vk.WakeLinkerIfQueued();   // a pipeline linked from libraries left its optimised link queued
    }

}
