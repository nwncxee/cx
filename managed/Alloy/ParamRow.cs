using System;
using System.Runtime.InteropServices;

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
    /// <summary>Material-driven slot-mask bits ORed into the record's live slot mask (<see cref="AlloyRenderer.NoSnowBit"/>, <see cref="AlloyRenderer.NoWetBit"/>).</summary>
    public int SlotFlags;
    /// <summary><c>CustomSpecularColor</c>, then whether it was declared (black is the engine's "none").</summary>
    public float CustomR, CustomG, CustomB, CustomDeclared;
    /// <summary>(CxMetallic, CxRoughness, CxClearcoat, CxClearcoatRoughness), (CxSheenColor.rgb, CxSheenRoughness),
    /// (CxEmissiveStrength, packed CxOrm|CxFootprints flags, _, _).</summary>
    public MaterialExt Ext;
    /// <summary><c>DisplacementOffset</c> and <c>DisplacementMultiplier</c>: the height map's march, 0 = not declared.</summary>
    public float DisplacementOffset, DisplacementMultiplier;

    /// <summary>Whether <c>CxOrm</c> is enabled in <c>Ext2.Y</c> (bit 0).</summary>
    public readonly bool Orm => ((int)Ext.Ext2.Y & Ext2OrmBit) != 0;

    /// <summary>Material <c>CxFootprints</c> override unpacked from <c>Ext2.Y</c> bits 1..3.</summary>
    public readonly FootprintMode Footprints => (FootprintMode)(((int)Ext.Ext2.Y >> Ext2FootprintsShift) & 7);

    /// <summary>Set or clear the <c>CxOrm</c> bit in <c>Ext2.Y</c> without disturbing <see cref="Footprints"/>.</summary>
    public void SetOrm(bool on)
    {
        int flags = (int)Ext.Ext2.Y;
        Ext.Ext2.Y = on ? (flags | Ext2OrmBit) : (flags & ~Ext2OrmBit);
    }

    /// <summary>Store <paramref name="mode"/> in <c>Ext2.Y</c> bits 1..3 without disturbing <see cref="Orm"/>.</summary>
    public void SetFootprints(FootprintMode mode)
    {
        int flags = ((int)Ext.Ext2.Y & ~Ext2FootprintsMask) | (((int)mode & 7) << Ext2FootprintsShift);
        Ext.Ext2.Y = flags;
    }

    /// <summary>Map a numeric <c>CxFootprints</c> parameter value (0..5) to its <see cref="FootprintMode"/>.</summary>
    public static FootprintMode ParseFootprintValue(float v)
    {
        int n = (int)MathF.Round(v);
        return n switch
        {
            <= 0 => FootprintMode.Off,
            1 => FootprintMode.On,
            2 => FootprintMode.Snow,
            3 => FootprintMode.Sand,
            4 => FootprintMode.Dirt,
            _ => FootprintMode.Mud,
        };
    }

    /// <summary>Set the first component of <paramref name="name"/>, as the engine's own setter does.</summary>
    public void Set(ParamName name, float v)
    {
        switch (name)
        {
            case ParamName.Specularity: Specularity = v; break;
            case ParamName.Roughness: Roughness = v; break;
            case ParamName.Metallicness: Metallicness = v; break;
            case ParamName.CustomSpecularColor: CustomR = v; break;
            case ParamName.CxMetallic: Ext.Ext0.X = v; break;
            case ParamName.CxRoughness: Ext.Ext0.Y = v; break;
            case ParamName.CxClearcoat: Ext.Ext0.Z = v; break;
            case ParamName.CxClearcoatRoughness: Ext.Ext0.W = v; break;
            case ParamName.CxSheenColor: Ext.Ext1.X = v; break;
            case ParamName.CxSheenRoughness: Ext.Ext1.W = v; break;
            case ParamName.CxEmissiveStrength: Ext.Ext2.X = v; break;
            case ParamName.CxOrm: SetOrm(v > 0.5f); break;
            case ParamName.CxSnowCover:
                if (v < 0.5f) SlotFlags |= AlloyRenderer.NoSnowBit;
                else SlotFlags &= ~AlloyRenderer.NoSnowBit;
                break;
            case ParamName.CxRainWetness:
                if (v < 0.5f) SlotFlags |= AlloyRenderer.NoWetBit;
                else SlotFlags &= ~AlloyRenderer.NoWetBit;
                break;
            case ParamName.CxFootprints: SetFootprints(ParseFootprintValue(v)); break;
        }
    }
}
