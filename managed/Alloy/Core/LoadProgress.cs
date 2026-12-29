using System;
using System.Runtime.InteropServices;
using CX.Alloy.Db;

namespace CX.Alloy;

/// <summary>What an area load still owes the screen, for whoever waits on it (the loading picture, the area-change effect) and
/// whoever keeps out of its way (the chart cleanup). The counts are Rust's (<c>tex_work</c>, <c>load_builds</c>).</summary>
internal static class LoadProgress
{
    [DllImport("cxrs")] private static extern void cxrs_load_build_waits();
    [DllImport("cxrs")] private static extern void cxrs_load_frame_ends();
    [DllImport("cxrs")] private static extern int cxrs_load_builds();
    [DllImport("cxrs")] private static extern int cxrs_load_builds_so_far();

    /// <summary>Textures asked for that have neither landed nor failed. Any thread.</summary>
    internal static int Textures => TexRegistry.InFlight;

    /// <summary>Texture results filed since the start, landed or failed: it grows for as long as textures keep arriving. Any
    /// thread.</summary>
    internal static long TexturesFiled => TexRegistry.Filed;

    /// <summary>These are the next whole images to load. Game thread.</summary>
    internal static void Prefer(ReadOnlySpan<TexId> ids) => TexRegistry.Prefer(ids);

    /// <summary>Draws and passes that sat the last frame out because their program or pipeline is still being built.</summary>
    internal static int Builds => cxrs_load_builds();

    /// <summary>A draw or a pass sits this frame out for a build. Rust passes call <c>load_builds::waits</c>.</summary>
    internal static void BuildWaits() => cxrs_load_build_waits();

    /// <summary>Those of the frame being recorded so far. A pass whose result is kept reads it before and after, and does not
    /// keep one that something is missing from.</summary>
    internal static int BuildsSoFar => cxrs_load_builds_so_far();

    /// <summary>The frame is presented.</summary>
    internal static void FrameEnds() => cxrs_load_frame_ends();
}
