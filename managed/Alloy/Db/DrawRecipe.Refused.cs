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

    private sealed class RefusedState
    {
        /// <summary>Each recipe once, with the generation it was refused under; <see cref="At"/> is its place, or -1.</summary>
        public readonly List<(int Recipe, uint Gen)> List = new(64);
        public readonly int[] At = NoPlaces();
        /// <summary>How often a frame looked for a slot, and how many recipes it asked for again.</summary>
        public long Looked, Asked;

        private static int[] NoPlaces() { var a = new int[Max]; Array.Fill(a, -1); return a; }
    }
    private static readonly RefusedState _refused = new();

    /// <summary>Does recipe <paramref name="r"/> name a texture the full table refused, which it is still to get?</summary>
    internal static bool AwaitsTexture(int r) => (uint)r < Max && _refused.At[r] >= 0;

    /// <summary>How many recipes wait for a texture the full table refused.</summary>
    internal static int AwaitingTextures => _refused.List.Count;

    private static void NoteRefused(int r)
    {
        RefusedState s = _refused;
        if (s.At[r] >= 0) return;
        s.At[r] = s.List.Count;
        s.List.Add((r, Gen(r)));
    }

    private static void ForgetRefused(int r)
    {
        RefusedState s = _refused;
        int at = s.At[r];
        if (at < 0) return;
        int last = s.List.Count - 1;
        s.List[at] = s.List[last];
        s.At[s.List[at].Recipe] = at;
        s.List.RemoveAt(last);
        s.At[r] = -1;
    }

    /// <summary>Asks for the refused textures again, up to <see cref="RefusedPerFrame"/> recipes, until the table refuses.
    /// A held slot is never taken for one, so what is drawn stays, and a recipe that has its textures is not asked again.</summary>
    private static void AskRefusedAgain()
    {
        RefusedState s = _refused;
        if (s.List.Count == 0) return;
        s.Looked++;
        if (TexRegistry.SlotsShort(1)) return;
        for (int k = 0; k < RefusedPerFrame && s.List.Count > 0; k++)
        {
            (int r, uint gen) = s.List[^1];
            bool all = !Held(r) || Gen(r) != gen || AskAgain(r);
            if (!all) return;
            ForgetRefused(r);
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
            string name = _tex[o];
            if (_texId[o] != 0 || string.IsNullOrEmpty(name)) continue;
            TexId id = TexRegistry.Acquire(name, cuts: s == 0 && !_idx.HintAdditive[r], priority: s == 0);
            if (id.IsNull) { all = false; break; }
            _texId[o] = id.Value;
            if (!TexRegistry.Resident(id)) AddTexWait(o);
            any = true;
            palette |= s >= PalRecipeSlot0;
            if (s != 0) continue;
            string? material = _idx.MatKey[r];   // LinkDiffuse lets go of it
            LinkDiffuse(r, id);
            LinkMat(r, material);
            if (ReclassifyOne(r, material: false)) AlloyRenderer.DbReclassified(new ReadOnlySpan<int>(in r));
            AlloyRenderer.DbDiffuseGiven(r, id);
        }
        if (any) AlloyRenderer.DbTexturesGiven(r);
        if (palette) ContentTable.PalettesMoved();
        return all;
    }
}
