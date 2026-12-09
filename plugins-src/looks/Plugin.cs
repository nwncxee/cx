// Looks: CX's optional surface looks as a plugin -- foliage light and sway, character rim light, contact shadows, surface
// detail, tile-edge blending and the water looks -- spliced into Alloy's shaders through cx.shader slots, with the
// per-recipe foliage and painted-water lanes from a cx.look classifier.
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.PluginSdk;

namespace CX.Plugins.Looks;

internal static unsafe class Plugin
{
    private sealed class LooksState
    {
        public CxShaderService* Shader;
        public CxLookService* Look;
        public int Detail = -1, Rim = -1, Leaves = -1, LeafWind = -1, Contact = -1, TileBlend = -1,
                   Surfaces = -1, Clarity = -1, Shore = -1, Ripples = -1, Shine = -1;
        public int Lit = -1, Water = -1, Paint = -1;
        /// <summary>Painted-water recipes said on the log so far, to <see cref="WaterLogCap"/>.</summary>
        public readonly HashSet<int> WaterSaid = [];
    }

    private static readonly LooksState _s = new();
    private const int WaterLogCap = 20;

    /// <summary>The slots this plugin fills, each from glsl/&lt;slot&gt;.glsl (sway, leaf and wlook include the lane decode).</summary>
    private static readonly string[] Slots = ["sway", "leaf", "wlook", "rim", "seam", "detail", "contact", "water", "tblend"];

    [UnmanagedCallersOnly(EntryPoint = "cx_plugin_init", CallConvs = [typeof(CallConvCdecl)])]
    private static int Init(CxHostTable* host, int self)
    {
        if (!Cx.Attach(host, self)) return 1;
        _s.Shader = Cx.Service<CxShaderService>("cx.shader", 1);
        _s.Look = Cx.Service<CxLookService>("cx.look", 1);
        if (_s.Shader == null || _s.Look == null) { Cx.Log("cx.shader or cx.look v1 missing: looks off"); return 1; }

        _s.Leaves = Cx.Toggle("leaves", "Light through leaves", true,
            "Leaves and other thin cut-out surfaces glow when the sun is behind them, and trees are shaded as rounded canopies "
            + "instead of flat cards. Found automatically; nothing in the module needs changing.");
        _s.LeafWind = Cx.Toggle("leafwind", "Leaves move in the wind", true,
            "Foliage found by Light through leaves sways gently, more at the edge of each canopy and more in a windy area. "
            + "Trees built to sway keep their own motion as well.", CxAbi.TierAdvanced);
        _s.Rim = Cx.Slider("rim", "Character rim light", 0f, 1f, 0.05f, 0.25f,
            "Creatures catch the light along their silhouettes, so they stand out from busy backgrounds. 0 is off.", CxAbi.TierAdvanced);
        _s.Detail = Cx.Slider("detail", "Surface detail on plain textures", 0f, 1f, 0.05f, 0f,
            "Surfaces with only a colour texture -- most stock content -- get a gentle bump read from that texture's light and "
            + "dark, up close. Painted shadows can read as dents, so it is off by default; 0.3 to 0.5 is a good start.", CxAbi.TierAdvanced);
        _s.Contact = Cx.Slider("contact", "Contact shadows", 0f, 1f, 0.05f, 0.3f,
            "Small sharp sun shadows where things touch the ground or each other -- feet, props, creases -- that the main "
            + "shadow map is too coarse to show. The value is how far they reach, in metres. 0 is off.");
        _s.TileBlend = Cx.Slider("tileblend", "Blend ground across tile edges", 0f, 1f, 0.05f, 1f,
            "Where two tiles' ground textures meet on the area's 10 m grid, they blend into each other over a ragged band "
            + "instead of meeting in a ruled line. Ground only: walls, props and figures keep their edges. Needs Screen-space "
            + "reflections on.", CxAbi.TierAdvanced);
        _s.Surfaces = Cx.Slider("surfaces", "Water on painted water", 0f, 1f, 0.05f, 1f,
            "Ponds and streams that the game draws as a flat painted texture -- a rippling water texture, or one named as "
            + "water -- get a water surface over the paint: moving ripples, reflections and the rain's rings. 0 leaves them "
            + "as painted.", CxAbi.TierAdvanced);
        _s.Clarity = Cx.Slider("clarity", "Water clarity", 0f, 1f, 0.05f, 0.6f,
            "Water is clear where it is shallow, showing its bed, and takes on its own colour as it deepens. 0 is the stock "
            + "look, where water whose texture is solid shows no bed at all.", CxAbi.TierAdvanced);
        _s.Shore = Cx.Slider("shore", "Soft shorelines and foam", 0f, 1f, 0.05f, 0.5f,
            "The water's edge fades into the bank instead of ending in a hard line, with a thin broken foam line along it. "
            + "0 is the stock hard edge.", CxAbi.TierAdvanced);
        _s.Ripples = Cx.Slider("ripples", "Fine ripples", 0f, 1f, 0.05f, 0.5f,
            "Small moving ripples over the stock waves, so still water in a calm area still moves and catches the light. "
            + "0 is the stock surface.", CxAbi.TierAdvanced);
        _s.Shine = Cx.Slider("shine", "Reflection strength", 0f, 1f, 0.05f, 0.35f,
            "How strongly water reflects what is around it when seen head-on. Real water reflects little straight down and "
            + "almost everything at a glancing angle; 0 is that physical amount alone.", CxAbi.TierAdvanced);

        _s.Lit = Param("looklit");
        _s.Water = Param("lookwater");
        _s.Paint = Param("lookpaint");
        if (_s.Lit < 0 || _s.Water < 0 || _s.Paint < 0) { Cx.Log("no room for the looks parameters: looks off"); return 1; }
        foreach (string slot in Slots)
        {
            int rc = Splice(slot, Glsl(slot));
            if (rc != 0) Cx.Log($"slot '{slot}' refused ({rc})");
        }
        int cr = _s.Look->Classifier(Cx.Self, &OnClassify, null);
        if (cr != 0) Cx.Log($"cx.look classifier refused ({cr}): no foliage or painted water");

        foreach (int k in (int[])[_s.Detail, _s.Rim, _s.Contact, _s.TileBlend, _s.Surfaces, _s.Clarity, _s.Shore, _s.Ripples, _s.Shine])
            Cx.Host->KnobOnChange(k, &OnParams, null);
        Cx.Host->KnobOnChange(_s.Leaves, &OnLanes, null);
        Cx.Host->KnobOnChange(_s.LeafWind, &OnLanes, null);
        Push();
        Cx.Command("lookscheck", "Runs the looks plugin's own logic checks.", &OnCheck);
        return 0;
    }

    /// <summary>The knobs into the three parameters the slot texts read (CX_PLUG_LOOKLIT, _LOOKWATER, _LOOKPAINT).</summary>
    private static void Push()
    {
        _s.Shader->SetParam(_s.Lit, Cx.GetFloat(_s.Detail), Cx.GetFloat(_s.Rim), Cx.GetFloat(_s.TileBlend), Cx.GetFloat(_s.Contact));
        _s.Shader->SetParam(_s.Water, Cx.GetFloat(_s.Clarity), Cx.GetFloat(_s.Shore), Cx.GetFloat(_s.Ripples), Cx.GetFloat(_s.Shine));
        _s.Shader->SetParam(_s.Paint, Cx.GetFloat(_s.Surfaces), 0f, 0f, 0f);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnParams(void* user, int knob) => Push();

    /// <summary>Leaves and their wind live in the lanes, not a parameter: the vertex stages bind no pass block.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnLanes(void* user, int knob) => _s.Look->Reclassify();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnClassify(void* user, CxLookRecipe* r, uint* lanes)
    {
        string tex = Str(r->Texture), node = Str(r->Node), model = Str(r->Model);
        var q = new MeshQuery { UpShare = _s.Look->UpShare, SurfaceShare = _s.Look->SurfaceShare };
        Classifier.Lanes(*r, tex, node, model, q, Cx.GetBool(_s.Leaves), Cx.GetBool(_s.LeafWind), out lanes[0], out lanes[1], out string? water);
        if (water != null && _s.WaterSaid.Count < WaterLogCap && _s.WaterSaid.Add(r->Recipe))
            Cx.Log($"painted water found -- texture '{tex}' on {model} ({water})");
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnCheck(void* user, byte* args, byte* reply, int cap) => Cx.Reply(reply, cap, SelfCheck.Run());

    private static string Str(byte* p) => p == null ? "" : Marshal.PtrToStringUTF8((IntPtr)p) ?? "";

    /// <summary>An embedded slot text (glsl/<paramref name="name"/>.glsl), the files of this plugin it includes spliced in.</summary>
    internal static string Glsl(string name) => SlotText.Stage(name + ".glsl");

    private static int Param(string name)
    {
        byte[] b = Encoding.UTF8.GetBytes(name + "\0");
        fixed (byte* p = b) return _s.Shader->Param(Cx.Self, p);
    }

    private static int Splice(string slot, string glsl)
    {
        byte[] s = Encoding.UTF8.GetBytes(slot + "\0"), g = Encoding.UTF8.GetBytes(glsl + "\0");
        fixed (byte* ps = s)
        fixed (byte* pg = g)
            return _s.Shader->Splice(Cx.Self, ps, pg);
    }
}
