using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The refused-room golden's fixture: a colour state of its own that holds nothing but the scene targets.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Scene targets on a device of the golden's, asked for as a frame asks.</summary>
    internal sealed class VkTargetsFixture(VkBackend dev)
    {
        private readonly VkColourState _s = new() { Dev = dev };

        /// <summary>One frame's ask at <paramref name="w"/> x <paramref name="h"/>; false when it ends Alloy.</summary>
        internal bool Ask(int w, int h, ExtenderLog log)
            => _s.W == w && _s.H == h && _s.TargetTries == 0 || VkSceneTargets(dev, _s, w, h, log);

        /// <summary>Tries refused for room so far; 0 is a world that draws.</summary>
        internal int Tries => _s.TargetTries;

        internal ImageId DepthCopy => _s.DepthRead;

        /// <summary>Is every scene target there?</summary>
        internal bool Whole => !(_s.Hdr.IsNull || _s.Depth.IsNull || _s.G0.IsNull || _s.G1.IsNull || _s.G2.IsNull || _s.G3.IsNull
                                 || _s.React.IsNull || _s.Glow.IsNull || _s.DepthRead.IsNull);
    }
}
