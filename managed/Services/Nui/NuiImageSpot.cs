using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// Thin facade for <c>cx_host::services::nui_hit_test</c> image spot tracking.
/// </summary>
internal static class NuiImageSpot
{
    internal static void Watch(NuiModelDoll.ModelSlot slot, uint tex)
        => RustHost.NuiSpotWatch(slot.Index, tex);

    internal static bool PointerOn(NuiModelDoll.ModelSlot slot)
        => RustHost.NuiSpotPointerOn(slot.Index);
}
