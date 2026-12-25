using System;
using System.Collections.Generic;

namespace CX.Alloy.Db;

/// <summary>The recipes whose texture the full table refused. <see cref="Pump"/> asks for them again once a slot can take a
/// name, behind <see cref="MakeRoom"/>, which evicts what no area draws. The refusal itself evicts nothing: a recipe is
/// interned in the middle of a fill, and each eviction walks the recipe table.</summary>
internal static unsafe partial class DrawRecipe
{
    /// <summary>Refused recipes one frame asks for again at most.</summary>
    private const int RefusedPerFrame = 64;

    /// <summary>How often a frame looked for a slot, and how many recipes it asked for again.</summary>
    private sealed class RefusedState { public long Looked, Asked; }
    private static readonly RefusedState _refused = new();

    /// <summary>Does recipe <paramref name="r"/> name a texture the full table refused, which it is still to get?</summary>
    internal static bool AwaitsTexture(int r) => _awaits.Or0(r);

    /// <summary>How many recipes wait for a texture the full table refused.</summary>
    internal static int AwaitingTextures => _head->Refused;

    /// <summary>Asks for the refused textures again, up to <see cref="RefusedPerFrame"/> recipes, until the table refuses.
    /// A held slot is never taken for one, so what is drawn stays, and a recipe that has its textures is not asked again.</summary>
    private static void AskRefusedAgain()
    {
        RefusedState s = _refused;
        if (_head->Refused == 0) return;
        s.Looked++;
        if (TexRegistry.SlotsShort(1)) return;
        for (int k = 0, r; k < RefusedPerFrame && (r = cxrs_recipes_refused_next(_table)) >= 0; k++)
        {
            if (!AskAgain(r)) return;
            cxrs_recipes_forget_refusal(_table, r);
        }
    }

    /// <summary>Gives recipe <paramref name="r"/> the textures it misses, and has the parts on it staged again when it got
    /// any; false when the table refused one again.</summary>
    private static bool AskAgain(int r)
    {
        _refused.Asked++;
        bool all = true, any = false, palette = false;
        for (int s = 0; s < TexSlots && all; s++)
        {
            int o = r * TexSlots + s;
            string? name = _tex[o];
            if (!_texId[o].IsNull || string.IsNullOrEmpty(name)) continue;
            TexId id = TexRegistry.Acquire(name, cuts: s == 0 && (_said[r] & Said.Additive) == 0, priority: s == 0);
            if (id.IsNull) { all = false; break; }
            cxrs_recipes_give(_table, r, s, id, TexRegistry.Resident(id) ? 0 : 1);
            any = true;
            palette |= s >= PalRecipeSlot0;
            if (s != 0) continue;
            bool moved = LookAgain(r, material: false, noted: false);
            BuildWanted();
            if (moved) AlloyRenderer.DbReclassified(new ReadOnlySpan<int>(in r));
            AlloyRenderer.DbDiffuseGiven(r, id);
        }
        if (any) AlloyRenderer.DbTexturesGiven(r);
        if (palette) ContentTable.PalettesMoved();
        return all;
    }
}
