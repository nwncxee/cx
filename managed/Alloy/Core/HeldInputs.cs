namespace CX.Alloy;

/// <summary>Self-check seam: inputs a fill reads off a clock or the texture registry, held at a value. All 0 in the client, where
/// each is read from its source.</summary>
internal static class HeldInputs
{
    internal sealed class HeldState
    {
        /// <summary>Seconds <see cref="TexStream.Clock"/> stands at, and the weather's print clock.</summary>
        public float Clock, TrackNow;
        /// <summary>The names <see cref="FrameSnapshot.OwnNoise"/> and <see cref="AlloyEnvMap.Tid"/> answer with.</summary>
        public int Noise, EnvMap;
    }

    internal static readonly HeldState S = new();
}
