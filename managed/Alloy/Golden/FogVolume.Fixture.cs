using System.Numerics;

namespace CX.Alloy;

/// <summary>The FSR sky golden's fixture: a volume marked built for the main view, so the resolve reads one.</summary>
internal static partial class FogVolume
{
    /// <summary>Mark this frame's whole-fog volume built over <paramref name="d"/> slices, for an identity view-projection;
    /// <see cref="NotBuilt"/> takes it down.</summary>
    internal static void FixtureBuilt(int d)
    {
        ref FogVolumeArea a = ref _area.Current;
        a.Built = true; a.Veil = false; a.D = d; a.Vp = Matrix4x4.Identity; a.InvLog = 1f;
    }
}
