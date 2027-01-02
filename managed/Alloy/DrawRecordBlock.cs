using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The three material-extension vec4s that close a draw record.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct MaterialExt
{
    /// <summary>The first extension vec4.</summary>
    public Vector4 Ext0;
    /// <summary>The second extension vec4.</summary>
    public Vector4 Ext1;
    /// <summary>The third extension vec4; its w is the tile's hidden term, 0 meaning explored.</summary>
    public Vector4 Ext2;
}

/// <summary>One bone palette: a matrix per bone, as the pose stage writes them.</summary>
[InlineArray(AlloyRenderer.BoneCount)]
internal struct BonePalette { private Matrix4x4 _e; }

/// <summary>One persistent draw record as the GPU reads it: <see cref="AlloyRenderer.DrawFloats"/> floats, the
/// model matrix first, last frame's model at <see cref="AlloyRenderer.PrevFloat"/> and the extension tail at
/// <see cref="AlloyRenderer.ExtFloat"/>. Field order is the shader's record layout.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct DrawRecordBlock
{
    public Matrix4x4 Model;
    /// <summary><c>Dissolve</c> is 1 where the keyhole cuts the part, else 0. While the part fades before the camera it lies past
    /// them by half the alpha its shadow keeps (<c>cx_castalpha.glsl</c>).</summary>
    public float Cos, Sin, Dissolve, Alpha;
    /// <summary>The material's ambient colour; w its <c>DisplacementOffset</c>.</summary>
    public float AmbR, AmbG, AmbB, AmbW;
    /// <summary>The material's diffuse colour; w its <c>DisplacementMultiplier</c> (0 = the stock 1).</summary>
    public float DifR, DifG, DifB, DifW;
    public float EmiR, EmiG, EmiB, EmiW;
    public float PbrR, PbrG, PbrB, Slots;
    public float PbrX, PbrY, PbrZ, PbrW;
    public float FeatX, FeatY, FeatZ, FeatW;
    public Matrix4x4 Prev;
    public MaterialExt Ext;

    /// <summary>Bit 1 of <c>int(abs(FeatW))</c>: this draw's arena mesh carries UV sets 1..3 (<see cref="Db.MeshArena.CarriesUvSets"/>).
    /// Above it Rust's feed adds how little snow the part holds: three bits of eighths
    /// (<see cref="AlloyRenderer.SnowLessShift"/>), and one for a see-through sheet on the ground.</summary>
    internal const int FeatWUvsBit = 2;

    /// <summary>Encode the dangly marker (sign: negative = dangly) and UV-set presence (<see cref="FeatWUvsBit"/>) into <see cref="FeatW"/>.</summary>
    internal static float EncodeFeatW(bool dangly, bool uvSets)
        => RustHost.P19BatchesEncodeFeatW(dangly, uvSets);
}
