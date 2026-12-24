namespace CX.Alloy.Seam;

internal static unsafe partial class SceneFns
{
    /// <summary>The scene factory as the game calls it, for the self-checks.</summary>
    internal static delegate* unmanaged<byte*, nint> NewSceneSlot => &OnNewCAurScene;

    /// <inheritdoc cref="NewSceneSlot"/>
    internal static delegate* unmanaged<byte*, nint> NewCameraSlot => &OnNewCAurCamera;

    /// <summary><c>SetAlphaObject</c> as the game calls it, for the self-checks.</summary>
    internal static delegate* unmanaged<nint, float, void> SetAlphaSlot => &OnSetAlpha;
}
