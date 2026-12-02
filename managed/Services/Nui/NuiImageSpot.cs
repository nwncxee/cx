using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// Thin facade for <c>cx_host::services::nui_hit_test</c> image spot tracking.
/// </summary>
internal static class NuiImageSpot
{
    /// <summary>Slot token held by <see cref="NuiModelDoll.ModelSlot"/>; slot index identifies it in Rust.</summary>
    internal sealed class Spot { }

    internal static void Init() { }

    internal static void Watch(NuiModelDoll.ModelSlot slot, uint tex)
        => RustHost.NuiSpotWatch(slot.Index, tex);

    internal static bool PointerOn(NuiModelDoll.ModelSlot slot)
        => RustHost.NuiSpotPointerOn(slot.Index);

    internal static void Track()
        => RustHost.NuiSpotTrack();
}
