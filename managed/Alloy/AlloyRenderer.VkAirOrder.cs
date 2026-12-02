using CX.Framework;

namespace CX.Alloy;

public sealed partial class AlloyRenderer
{
    /// <summary>The dust was laid over the scene colour just now, after every world pass flushed so far.</summary>
    private static void VkAirMark() => _vkdef.AirAt = _vkc.WorldPasses;

    /// <summary>World passes flushed over the scene depth since the dust was laid this frame: each drew over the mist and
    /// wrote depth its march never saw. 0 when no dust lay.</summary>
    private static int VkAirUnder() => _vkdef.AirAt < 0 ? 0 : _vkc.WorldPasses - _vkdef.AirAt;

    /// <summary>At the end of the world's passes: say in cx.log where the dust lay the first frame it lies, and again the
    /// first frame a world pass drew over it. Allocates only the frame it speaks.</summary>
    private static void VkAirOrder(ExtenderLog log)
    {
        string? line = VkAirOrderLine();
        if (line is not null) log.Always(line);
    }

    /// <summary>Close this frame's count and give the line <see cref="VkAirOrder"/> says, or null when it says nothing.</summary>
    private static string? VkAirOrderLine()
    {
        VkDeferredState d = _vkdef;
        if (d.AirAt < 0) return null;
        int n = VkAirUnder();
        d.AirAt = -1;
        if (d.AirToldOrder && (n == 0 || d.AirToldUnder)) return null;
        d.AirToldOrder = true;
        d.AirToldUnder |= n > 0;
        return n == 0 ? "AlloyRenderer: the air's dust lies over every world pass of the frame"
                      : $"AlloyRenderer: {n} world pass(es) drew over the air's dust this frame -- the mist lies under them";
    }
}
