using System.Numerics;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// Thin facade for <c>cx_host::services::nui_hit_test</c> image spot tracking: a doll's slot has the spot of its index, a still
/// view (<c>NuiModelView.Still.cs</c>) one after the slots.
/// </summary>
internal static class NuiImageSpot
{
    internal static void Watch(NuiModelDoll.ModelSlot slot, uint tex)
        => RustHost.NuiSpotWatch(slot.Index, tex);

    internal static bool PointerOn(NuiModelDoll.ModelSlot slot)
        => RustHost.NuiSpotPointerOn(slot.Index);

    /// <summary>Watch still <paramref name="still"/>'s texture (0 = no more).</summary>
    internal static void WatchStill(int still, uint tex)
        => RustHost.NuiSpotWatch(NuiModelDoll.Dolls + still, tex);

    /// <summary>Where still <paramref name="still"/> was drawn this frame: x, y, width, height.</summary>
    internal static bool StillRect(int still, out Vector4 at)
        => RustHost.NuiSpotRect(NuiModelDoll.Dolls + still, out at);
}
