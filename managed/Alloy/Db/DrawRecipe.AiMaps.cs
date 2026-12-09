using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Services.Plugins.Host;

namespace CX.Alloy.Db;

/// <summary>The cx.texture derived-map seam: the normal, roughness and height maps a plugin derives
/// (<see cref="TextureHost.MapsProvided"/>) that a recipe takes where its material names none. Kept out of
/// <c>DrawRecipe.cs</c> so upstream merges meet one call.</summary>
internal static unsafe partial class DrawRecipe
{
    /// <summary>The recipe slots the derived maps fill beside <see cref="NormalRecipeSlot"/>.</summary>
    private const int RoughRecipeSlot = 3, HeightRecipeSlot = 4;
    /// <summary>Per recipe: its normal map is a plugin's, derived from the diffuse (the record's leaf.z).</summary>
    private static readonly bool[] _plugMap = new bool[Max];

    /// <summary>Does recipe <paramref name="r"/> draw a plugin-derived normal map; the record carries it in leaf.z, which
    /// cx_plug_ai.glsl reads as <c>derived</c>.</summary>
    internal static bool PluginMapped(int r) => (uint)r < Max && _plugMap[r];

    /// <summary>Does recipe <paramref name="r"/> take a derived normal map: a plugin makes them, a lit mesh with a plain or
    /// PLT diffuse, no content pair, not additive, no dangly or morphing motion, not a head by model or texture name (a
    /// face would crater; a recompiled head's root name can lose its <c>_head</c>) and not a portrait or screen texture.</summary>
    private static bool DerivesNormal(int r, NodeDef nd, int feat, bool additive)
        => (TextureHost.MapsProvided & TextureHost.MapNormal) != 0 && !additive && feat == 0 && !string.IsNullOrEmpty(TexName(r, 0))
           && nd.Kind is not (NodeKind.Dangly or NodeKind.AnimMesh) && !_declWater[r] && !IsHead(_model[r]?.Name)
           && !TexRegistry.HeadTexture(TexName(r, 0)) && !TexRegistry.ScreenTexture(TexName(r, 0));

    /// <summary>A character's head model (<c>p??#_head###</c>): faces keep their own look, whatever armour around them takes.</summary>
    internal static bool IsHead(string? model) => model != null && model.Contains("_head", StringComparison.OrdinalIgnoreCase);

    /// <summary>Slot <paramref name="s"/>'s texture once a missing normal, roughness or height map is derived from the diffuse.</summary>
    private static TexId DerivedMap(int r, int s, TexId id, NodeDef nd, int feat, bool additive, MtrDef? mtr, MeshDef mesh, ref int mask)
    {
        if (s == NormalRecipeSlot) _plugMap[r] = false;
        if (!id.IsNull) return id;
        uint maps = TextureHost.MapsProvided;
        // a map-less slot 1 takes the normal map the registry derives from the diffuse
        bool derived = s == NormalRecipeSlot && DerivesNormal(r, nd, feat, additive);
        if (derived) { id = TexRegistry.Acquire(TexName(r, 0), cell: TexRegistry.NormalCell); mask |= MaskBitOf(s, feat); _plugMap[r] = true; }
        // its roughness map beside it, which the synthesis takes as declared content
        if (s == RoughRecipeSlot && (maps & TextureHost.MapRough) != 0 && !Tex(r, NormalRecipeSlot).IsNull
            && string.IsNullOrEmpty(TexName(r, NormalRecipeSlot)) && SlotName(SpecRecipeSlot, mtr, mesh).Length == 0)
        { id = TexRegistry.Acquire(TexName(r, 0), cell: TexRegistry.RoughCell); mask |= MaskBitOf(s, feat); }
        // and its height map, which the lit stage's parallax march reads
        if (s == HeightRecipeSlot && (maps & TextureHost.MapHeight) != 0 && !Tex(r, NormalRecipeSlot).IsNull
            && string.IsNullOrEmpty(TexName(r, NormalRecipeSlot)))
        { id = TexRegistry.Acquire(TexName(r, 0), cell: TexRegistry.HeightCell); mask |= MaskBitOf(s, feat); }
        return id;
    }
}
