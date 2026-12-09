// /lookscheck: the classifier's pure logic against stand-in recipes and mesh queries, and the slot texts' presence.
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.PluginSdk;

namespace CX.Plugins.Looks;

internal static unsafe class SelfCheck
{
    /// <summary>What the stand-in mesh queries answer.</summary>
    private sealed class StandState
    {
        public float Up7, Up98, Water;
    }

    private static readonly StandState _m = new();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static float StandUp(int recipe, float cosMin) => cosMin >= 0.9f ? _m.Up98 : _m.Up7;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static float StandSurface(int recipe, ulong rows) => rows == Classifier.WaterSurfaces ? _m.Water : 0f;

    private static void Mesh(float up7, float up98, float water) { _m.Up7 = up7; _m.Up98 = up98; _m.Water = water; }

    /// <summary>The decode half of lane y: the code.</summary>
    private static float Code(uint y) => (float)BitConverter.UInt16BitsToHalf((ushort)(y >> 16));

    /// <summary>Every check; "lookscheck: passed (n)" or the first that failed.</summary>
    internal static string Run()
    {
        var q = new MeshQuery { UpShare = &StandUp, SurfaceShare = &StandSurface };
        int n = 0;
        string? bad = null;
        void Is(bool ok, string what) { n++; if (!ok && bad == null) bad = what; }

        // names: a leafy word votes, a false friend does not; water likewise
        Is(Classifier.LeafName("tt_oak_tree01"), "a tree name votes");
        Is(!Classifier.LeafName("street_lamp"), "street is no tree");
        Is(!Classifier.LeafName(""), "no name, no vote");
        Is(Classifier.WaterName("PondSurface"), "water names ignore case");
        Is(!Classifier.WaterName("waterfall01"), "a waterfall is no painted water");
        // colour: green or autumn-warm votes, grey does not
        Is(Classifier.LeafHue(0.2f, 0.4f, 0.1f), "green is leafy");
        Is(Classifier.LeafHue(0.6f, 0.3f, 0.1f), "autumn red is leafy");
        Is(!Classifier.LeafHue(0.5f, 0.5f, 0.5f), "grey is not leafy");

        uint card = CxLookFlags.Lit | CxLookFlags.Cutout | CxLookFlags.CovCutout;
        var r = new CxLookRecipe { Flags = card, CentreX = 1f, CentreY = 2f, CentreZ = 3f, Radius = 2f };
        Mesh(0f, 0f, 0f);
        // a plain card is thin; with a leafy name and colour it is foliage
        Classifier.Lanes(r, "plain", "n", "m", q, true, true, out uint x, out uint y, out _);
        Is(x == 0 && Code(y) == Classifier.ThinCode, "a cut-out card is thin");
        r.Flags = card | CxLookFlags.Mean; r.MeanR = 0.2f; r.MeanG = 0.5f; r.MeanB = 0.1f;
        Classifier.Lanes(r, "leaves01", "n", "m", q, true, true, out x, out y, out _);
        Is(Code(y) == 2f && x == Classifier.Halves(1f, 2f), "a leafy card is swaying foliage, its centre in lane x");
        Classifier.Lanes(r, "leaves01", "n", "m", q, true, false, out _, out y, out _);
        Is(Code(y) == Classifier.LeafStill - 2f, "no wind: the still code carries the radius");
        // dangly alone is two votes
        r.Flags = card | CxLookFlags.Dangly | CxLookFlags.Skinned;
        Classifier.Lanes(r, "plain", "n", "m", q, true, true, out _, out y, out _);
        Is(Code(y) == 2f, "a rigged dangly card is foliage");
        // refusals: content, then any other reason; only with leaves on
        r.Flags = card | CxLookFlags.Content;
        Classifier.Lanes(r, "leaves01", "n", "m", q, true, true, out _, out y, out _);
        Is(Code(y) == -2f, "a content card is refused as -2");
        r.Flags = card | CxLookFlags.Effect;
        Classifier.Lanes(r, "leaves01", "n", "m", q, true, true, out _, out y, out _);
        Is(Code(y) == -3f, "an effect card is refused as -3");
        Classifier.Lanes(r, "leaves01", "n", "m", q, false, true, out x, out y, out _);
        Is(x == 0 && y == 0, "leaves off: no class and no refusal");
        // painted water: a lit, mostly-up part named water or rippling; never the water class itself
        r = new CxLookRecipe { Flags = CxLookFlags.Lit, Rise = 0.01f };
        Mesh(0.9f, 0.5f, 0f);
        Classifier.Lanes(r, "tt_pond", "n", "m", q, true, true, out x, out y, out string? why);
        Is(Code(y) == Classifier.WaterCode && x == 0 && why == "by name", "a pond texture is painted water");
        r.Flags = CxLookFlags.Lit | CxLookFlags.RippleTxi;
        Classifier.Lanes(r, "plain", "n", "m", q, true, true, out _, out y, out why);
        Is(Code(y) == Classifier.WaterCode && why == "ripple .txi", "a ripple .txi is painted water");
        Mesh(1f, 1f, 0.5f);
        r.Flags = CxLookFlags.Lit;
        Classifier.Lanes(r, "plain", "n", "m", q, true, true, out _, out y, out why);
        Is(Code(y) == Classifier.WaterCode && why == "water material", "a level water-material sheet is painted water");
        r.Rise = 0.2f;
        Classifier.Lanes(r, "plain", "n", "m", q, true, true, out _, out y, out _);
        Is(y == 0, "a sloped bed under the water material is not");
        r.Flags = CxLookFlags.Lit | CxLookFlags.Water;
        Classifier.Lanes(r, "pond", "n", "m", q, true, true, out _, out y, out _);
        Is(y == 0, "the water class keeps its own stage");
        Mesh(0.5f, 0f, 0f);
        r.Flags = CxLookFlags.Lit;
        Classifier.Lanes(r, "pond", "n", "m", q, true, true, out _, out y, out _);
        Is(y == 0, "a part mostly not facing up is no water");
        // the slot texts ship, and each defines the function its slot's default does
        foreach ((string file, string fn) in (ReadOnlySpan<(string, string)>)[("sway", "CxPlugSway"), ("leaf", "CxPlugLeaf"),
                 ("wlook", "CxPlugWaterLook"), ("rim", "CxPlugRim"), ("seam", "CxPlugSeam"), ("detail", "CxPlugDetail"),
                 ("contact", "CxPlugContact"), ("water", "CxPlugWaterShore"), ("tblend", "CxPlugTileBlend"), ("decode", "CxLookCode")])
            Is(Plugin.Glsl(file).Contains(fn, StringComparison.Ordinal), "glsl/" + file + ".glsl defines " + fn);
        return bad == null ? $"lookscheck: passed ({n})" : $"lookscheck: FAILED: {bad}";
    }
}
