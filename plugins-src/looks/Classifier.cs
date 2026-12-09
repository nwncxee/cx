// The cx.look classifier: each recipe's foliage class and painted-water look, read off what the content already says (no
// tag, no edit to a model or texture), packed into the two look lanes glsl/decode.glsl reads. Cold: once per recipe.
using CX.PluginSdk;

namespace CX.Plugins.Looks;

/// <summary>The mesh queries a classification may ask, as cx.look serves them (stand-ins in /lookscheck).</summary>
internal unsafe struct MeshQuery
{
    public delegate* unmanaged[Cdecl]<int, float, float> UpShare;
    public delegate* unmanaged[Cdecl]<int, ulong, float> SurfaceShare;
}

internal static unsafe class Classifier
{
    /// <summary>The foliage classes a recipe can carry: none, a thin cut-out card (light passes through it from behind), or
    /// foliage proper (also shaded as one rounded canopy).</summary>
    internal const byte LeafNone = 0, LeafThin = 1, LeafFoliage = 2;
    /// <summary>Why an alpha-tested recipe is no leaf: not refused, drawn by a content pair's own stage, another reason.</summary>
    internal const byte WhyNone = 0, WhyContent = 1, WhyOther = 2;

    /// <summary>decode.glsl's CX_LEAF_STILL: a foliage code at or below it does not sway.</summary>
    internal const float LeafStill = -10f;
    /// <summary>decode.glsl's CX_WATER_LOOK: painted water, between the leaf codes.</summary>
    internal const float WaterCode = -5f;
    /// <summary>The thin card's code; a refusal is this minus its reason.</summary>
    internal const float ThinCode = -1f;
    /// <summary>The least canopy radius a swaying code carries, so a point-sized part still reads as foliage.</summary>
    internal const float MinRadius = 0.1f;

    /// <summary>Name fragments stock and community foliage carries in its texture, node or model name. One vote, never the
    /// verdict alone: a name is the builder's habit, not a measurement.</summary>
    private static readonly string[] LeafWords =
        ["leaf", "leav", "foli", "tree", "bush", "shrub", "hedge", "ivy", "vine", "fern", "frond", "branch", "canop", "willow"];
    /// <summary>Words that hold a <see cref="LeafWords"/> fragment and name no plant.</summary>
    private static readonly string[] LeafFalseWords = ["street", "ravine", "divine"];
    /// <summary>A leafy mean colour: green over red by this much, and over blue by <see cref="GreenOverBlue"/>. Measured
    /// over the whole diffuse, holes included, so the ratios matter rather than the level.</summary>
    private const float GreenOverRed = 0.95f, GreenOverBlue = 1.2f, WarmOverBlue = 1.5f;
    /// <summary>Votes a thin card needs to be foliage: a dangly mesh is two, a leafy name and a leafy colour one each.</summary>
    private const int VotesDangly = 2, VotesNeeded = 2;

    /// <summary>Words in a texture or node name that say water.</summary>
    private static readonly string[] WaterWords = ["water", "pond", "river", "stream", "lake", "swamp", "marsh", "puddle"];
    private static readonly string[] WaterFalseWords = ["waterfall", "fall"];
    /// <summary>surfacemat.2da's water rows: Water 6, Puddles 11, Swamp 12, DeepWater 17 (stock row ids).</summary>
    internal const ulong WaterSurfaces = (1UL << 6) | (1UL << 11) | (1UL << 12) | (1UL << 17);
    /// <summary>How far a water sheet may rise across its extent (metres), and how level its normals must be: the material
    /// tags the bed and the shallows under real water too, and those slope.</summary>
    private const float SheetRise = 0.05f, SheetUp = 0.98f;
    /// <summary>A water mesh's normals: this share must face up within <see cref="UpCos"/>.</summary>
    private const float UpCos = 0.7f, UpShare = 0.8f;

    /// <summary>The recipe's foliage class and, for an alpha-tested one refused, why.</summary>
    internal static byte LeafOf(in CxLookRecipe r, string tex, string node, string model, out byte why)
    {
        why = WhyNone;
        uint f = r.Flags;
        if ((f & CxLookFlags.Cutout) == 0) return LeafNone;
        // alpha-TESTED, hard or soft edged: a graded diffuse still draws through the cutout class
        bool refused = (f & (CxLookFlags.CovCutout | CxLookFlags.CovBlended)) == 0
                       || (f & CxLookFlags.Lit) == 0 || (f & (CxLookFlags.Wash | CxLookFlags.AnimMesh)) != 0
                       // a true skin is a body; a dangly node carries Skinned too when rigged, and a tree's leaves are often that
                       || (f & CxLookFlags.Skinned) != 0 && (f & CxLookFlags.Dangly) == 0
                       || (f & CxLookFlags.Effect) != 0;
        if ((f & CxLookFlags.Content) != 0) { why = WhyContent; return LeafNone; }
        if (refused) { why = WhyOther; return LeafNone; }
        int votes = (f & CxLookFlags.Dangly) != 0 ? VotesDangly : 0;
        if (LeafName(tex) || LeafName(node) || LeafName(model)) votes++;
        if ((f & CxLookFlags.Mean) != 0 && LeafHue(r.MeanR, r.MeanG, r.MeanB)) votes++;
        return votes >= VotesNeeded ? LeafFoliage : LeafThin;
    }

    /// <summary>A leafy mean colour: green, or an autumn red, orange or yellow -- warm well above blue.</summary>
    internal static bool LeafHue(float red, float green, float blue)
        => green > red * GreenOverRed && green > blue * GreenOverBlue || MathF.Max(red, green) > blue * WarmOverBlue;

    /// <summary>Does <paramref name="name"/> carry a foliage word that is not part of a known non-plant word?</summary>
    internal static bool LeafName(string name) => Says(name, LeafWords, LeafFalseWords);

    internal static bool WaterName(string name) => Says(name, WaterWords, WaterFalseWords);

    private static bool Says(string name, string[] yes, string[] no)
    {
        if (name.Length == 0) return false;
        foreach (string w in no) if (name.Contains(w, StringComparison.OrdinalIgnoreCase)) return false;
        foreach (string w in yes) if (name.Contains(w, StringComparison.OrdinalIgnoreCase)) return true;
        return false;
    }

    /// <summary>Why the recipe is painted water, or null: a lit, upward-facing, static part whose faces carry a water
    /// material on a level sheet, whose diffuse is an arturo ripple, or whose name says water, and that the water class
    /// does not already draw. A tileset's animated water mesh counts; a few banked faces do not disqualify it.</summary>
    internal static string? WaterWhy(in CxLookRecipe r, string tex, string node, MeshQuery q)
    {
        uint f = r.Flags;
        if ((f & CxLookFlags.Water) != 0 || (f & CxLookFlags.Lit) == 0 || (f & (CxLookFlags.Skinned | CxLookFlags.Dangly)) != 0
            || (f & CxLookFlags.Content) != 0 || !(q.UpShare(r.Recipe, UpCos) >= UpShare))
            return null;
        if (r.Rise <= SheetRise && q.UpShare(r.Recipe, SheetUp) >= 1f && q.SurfaceShare(r.Recipe, WaterSurfaces) >= 0.5f)
            return "water material";
        if ((f & CxLookFlags.RippleTxi) != 0) return "ripple .txi";
        return WaterName(tex) || WaterName(node) ? "by name" : null;
    }

    /// <summary>The two look lanes, as decode.glsl reads them: x the canopy centre's x and y, y its z and the code, each
    /// pair as two halves. The code is the canopy radius for foliage that sways, <see cref="LeafStill"/> minus it for
    /// foliage that does not, -1 a thin card, -2/-3 why refused (only with <paramref name="leaves"/>), -5 painted water,
    /// 0 none.</summary>
    internal static void Lanes(in CxLookRecipe r, string tex, string node, string model, MeshQuery q, bool leaves, bool wind,
                               out uint x, out uint y, out string? water)
    {
        byte why = WhyNone;
        byte leaf = leaves ? LeafOf(r, tex, node, model, out why) : LeafNone;
        water = leaf == LeafNone ? WaterWhy(r, tex, node, q) : null;
        float code = leaf == LeafFoliage ? (wind ? MathF.Max(r.Radius, MinRadius) : LeafStill - r.Radius)
                   : leaf == LeafThin ? ThinCode
                   : water != null ? WaterCode
                   : why != WhyNone ? ThinCode - why : 0f;
        bool canopy = leaf == LeafFoliage;
        x = canopy ? Halves(r.CentreX, r.CentreY) : 0u;
        y = Halves(canopy ? r.CentreZ : 0f, code);
    }

    /// <summary>Two floats as GLSL's packHalf2x16 lays them out: <paramref name="lo"/> in the low half.</summary>
    internal static uint Halves(float lo, float hi)
        => BitConverter.HalfToUInt16Bits((Half)lo) | (uint)BitConverter.HalfToUInt16Bits((Half)hi) << 16;
}
