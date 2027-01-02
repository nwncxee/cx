using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Material-level override for footprint rendering and stamping (<c>parameter int CxFootprints</c>).</summary>
internal enum FootprintMode : byte
{
    /// <summary>Omitted: automatic behavior (weather snow and soft <c>surfacemat.2da</c> terrain surfaces).</summary>
    Auto = 0,
    /// <summary><c>CxFootprints 0</c>: never stamps or draws footprints on this surface.</summary>
    Off = 1,
    /// <summary><c>CxFootprints 1</c>: forces footprints on (auto/sand-like style when not on snow/dirt/mud).</summary>
    On = 2,
    /// <summary><c>CxFootprints 2</c>: forces snow-style footprints on this surface.</summary>
    Snow = 3,
    /// <summary><c>CxFootprints 3</c>: forces sand-style footprints on this surface.</summary>
    Sand = 4,
    /// <summary><c>CxFootprints 4</c>: forces dirt-style footprints on this surface.</summary>
    Dirt = 5,
    /// <summary><c>CxFootprints 5</c>: forces mud-style footprints on this surface.</summary>
    Mud = 6,
}

/// <summary>A material parameter the engine's <c>SetMaterialParam</c> or a <c>.mtr</c> can set on a draw record.</summary>
internal enum ParamName : byte
{
    None, Specularity, Roughness, Metallicness, CustomSpecularColor,
    CxMetallic, CxRoughness, CxClearcoat, CxClearcoatRoughness, CxSheenColor, CxSheenRoughness, CxEmissiveStrength, CxOrm,
    CxSnowCover, CxRainWetness, CxFootprints,
    /// <summary>The words that mark a surface as skin or strands, in the order of <c>cx_core::alloy::db::kind::WORDS</c>.</summary>
    CxSkin, CxSkinSoftness, CxThinness, CxStrand, CxStrandRoughness, CxStrandAngle, CxStrandSecond,
}

/// <summary>The material terms a recipe stages verbatim into its draw record: the two stock PBR vec4s, then
/// ADR 0026's three extension vec4s. A zero in the stock terms means "not declared".</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct ParamRow
{
    /// <summary><c>Ext2.Y</c> bit packing: bit 0 is <c>CxOrm</c>, bits 1..3 hold <see cref="FootprintMode"/>.</summary>
    internal const int Ext2OrmBit = 1;
    internal const int Ext2FootprintsShift = 1;
    internal const int Ext2FootprintsMask = 7 << Ext2FootprintsShift;

    /// <summary>The stock PBR terms.</summary>
    public float Specularity, Roughness, Metallicness;
    /// <summary>Material-driven slot-mask bits ORed into the record's live slot mask (<see cref="AlloyRenderer.NoSnowBit"/>, <see cref="AlloyRenderer.NoWetBit"/>),
    /// and above the mask the snow the material gives up (<see cref="AlloyRenderer.SnowLessShift"/>).</summary>
    public int SlotFlags;
    /// <summary><c>CustomSpecularColor</c>, then whether it was declared (black is the engine's "none").</summary>
    public float CustomR, CustomG, CustomB, CustomDeclared;
    /// <summary>(CxMetallic, CxRoughness, CxClearcoat, CxClearcoatRoughness), (CxSheenColor.rgb, CxSheenRoughness),
    /// (CxEmissiveStrength, packed CxOrm|CxFootprints flags, _, _). A material marked as skin or strands has its mark and that
    /// kind's numbers in place of the sheen (<c>cx_core::alloy::db::kind</c>).</summary>
    public MaterialExt Ext;
    /// <summary><c>DisplacementOffset</c> and <c>DisplacementMultiplier</c>: the height map's march, 0 = not declared.</summary>
    public float DisplacementOffset, DisplacementMultiplier;
    /// <summary><c>CxTransmission</c>, <c>CxIor</c>, <c>CxThickness</c> and <c>CxAttenuationDistance</c>, then
    /// <c>CxAttenuationColor</c> with 1 beside it: a pane of glass, 0 = not declared (<c>cx_core::alloy::db::glass</c>). A material with no
    /// transmission is not glass, whatever else it states.</summary>
    public Vector4 Glass, GlassColour;
    /// <summary>The look words (<c>cx_core::alloy::db::glass::Look</c>), 0 = not stated: <c>CxPaneMask</c> (mode, low, high) and
    /// <c>CxDiffuseTransmission</c>; <c>CxBackingColor</c> and <c>CxBacking</c>; <c>CxBackingGlow</c> and 1 where the backing's colour
    /// is stated; <c>CxSolid</c>, <c>CxDispersion</c>, nothing, nothing. Glass alone has them, but for the mask, which a
    /// <c>CxClearcoat</c> keeps to as well.</summary>
    public Vector4 Pane, Backing, BackingGlow, Body;

    /// <summary>Whether any look word is stated.</summary>
    public readonly bool HasLook => Pane != default || Backing != default || BackingGlow != default || Body != default;

    /// <summary>Whether <c>CxOrm</c> is enabled in <c>Ext2.Y</c> (bit 0).</summary>
    public readonly bool Orm => RustHost.P19BatchesParamExt2GetOrm(Ext.Ext2.Y);

    /// <summary>Material <c>CxFootprints</c> override unpacked from <c>Ext2.Y</c> bits 1..3.</summary>
    public readonly FootprintMode Footprints => (FootprintMode)RustHost.P19BatchesParamExt2GetFootprints(Ext.Ext2.Y);

    /// <summary>Set or clear the <c>CxOrm</c> bit in <c>Ext2.Y</c> without disturbing <see cref="Footprints"/>.</summary>
    public void SetOrm(bool on) => Ext.Ext2.Y = RustHost.P19BatchesParamExt2SetOrm(Ext.Ext2.Y, on);

    /// <summary>Store <paramref name="mode"/> in <c>Ext2.Y</c> bits 1..3 without disturbing <see cref="Orm"/>.</summary>
    public void SetFootprints(FootprintMode mode)
        => Ext.Ext2.Y = RustHost.P19BatchesParamExt2SetFootprints(Ext.Ext2.Y, (byte)mode);

    /// <summary>Map a numeric <c>CxFootprints</c> parameter value (0..5) to its <see cref="FootprintMode"/>.</summary>
    public static FootprintMode ParseFootprintValue(float v)
        => (FootprintMode)RustHost.P19BatchesParamParseFootprintValue(v);

    /// <summary>Set the first component of <paramref name="name"/>, as the engine's own setter does.</summary>
    public void Set(ParamName name, float v)
    {
        unsafe
        {
            fixed (ParamRow* p = &this)
                RustHost.P19BatchesParamRowSet(p, (byte)name, v);
        }
    }
}
