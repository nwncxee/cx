// AI textures: small model textures upscaled as they load (Real-ESRGAN on DirectML, or the classic Lanczos rebuild), and
// normal, height and roughness maps derived for colour textures that have none (DeepBump), through CX's cx.texture service.
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.PluginSdk;

namespace CX.Plugins.Aitex;

internal static unsafe class Plugin
{
    /// <summary>The smallest side worth an upscale or a derived map: a tiny texture is a flat colour or a gradient.</summary>
    internal const int MinSide = 32;
    /// <summary>Bumped whenever this plugin's output changes, so CX reads no cache file an older rebuild wrote.</summary>
    internal const ulong UpscaleFormat = 1, MapsFormat = 1;
    /// <summary>The bytes of the note and reason buffers a work callback hands CX.</summary>
    private const int TextBytes = 512;

    /// <summary>The cx.shader slot the relief terms go into, and the parameter they read (CX_PLUG_AITEX: x depth, y bump); the text is glsl/ai.glsl.</summary>
    private const string Slot = "ai", Param = "aitex";

    private sealed class AitexState
    {
        public CxTextureService* Tex;
        public CxShaderService* Shader;
        public int Upscale = -1, UpscaleAi = -1, UpscaleFactor = -1, UpscaleModel = -1, UpscaleProtect = -1;
        public int AiNormals = -1, AiRelief = -1, AiMaterial = -1, Relief = -1, AiBump = -1;
        public int Param = -1;
        public string Folder = "";
        /// <summary>The note and reason a work callback hands CX: one rebuild thread, read before the next call.</summary>
        public byte* Note, Why;
    }

    private static readonly AitexState _s = new();

    internal static int UpscaleModel => Cx.GetInt(_s.UpscaleModel);
    internal static bool UpscaleAi => Cx.GetBool(_s.UpscaleAi);
    internal static int UpscaleFactor => Cx.GetInt(_s.UpscaleFactor);
    internal static float UpscaleProtect => Math.Clamp(Cx.GetFloat(_s.UpscaleProtect), 0f, 1f);
    internal static string Folder => _s.Folder;

    [UnmanagedCallersOnly(EntryPoint = "cx_plugin_init", CallConvs = [typeof(CallConvCdecl)])]
    private static int Init(CxHostTable* host, int self)
    {
        if (!Cx.Attach(host, self)) return 1;
        _s.Tex = Cx.Service<CxTextureService>("cx.texture", 1);
        if (_s.Tex == null) { Cx.Log("this CX has no cx.texture service"); return 1; }
        _s.Shader = Cx.Service<CxShaderService>("cx.shader", 1);
        _s.Note = (byte*)NativeMemory.AllocZeroed(TextBytes);
        _s.Why = (byte*)NativeMemory.AllocZeroed(TextBytes);
        Knobs();
        // The checked copy CX loaded this module from; its helpers sit beside it.
        _s.Folder = Native.ModuleFolder((delegate* unmanaged[Cdecl]<CxHostTable*, int, int>)&Init);
        Cx.On("cx.texture.offer", CxAbi.Before, &OnOffer);
        Cx.On("cx.texture.upscale", CxAbi.Replace, &OnUpscale);
        uint maps = Cx.GetBool(_s.AiNormals)
            ? CxTex.MapNormal | (Cx.GetBool(_s.AiRelief) ? CxTex.MapHeight : 0) | (Cx.GetBool(_s.AiMaterial) ? CxTex.MapRough : 0) : 0;
        if (maps != 0 && Cx.On("cx.texture.maps", CxAbi.Replace, &OnMaps) == 0) _s.Tex->ProvideMaps(self, maps, MapsVariant());
        if (_s.Shader != null)
        {
            if (_s.Shader->Splice(self, Z(Slot), Z(Glsl.Read("ai.glsl"))) != 0) Cx.Log("the relief terms could not take the 'ai' shader slot");
            _s.Param = _s.Shader->Param(self, Z(Param));
            SetParam();
        }
        Cx.Command("aitexcheck", "Runs the AI textures plugin's self-checks.", &OnCheck);
        Cx.Log($"loaded (maps 0x{maps:x}, folder {(_s.Folder.Length > 0 ? _s.Folder : "unknown")})");
        return 0;
    }

    /// <summary>The plugin's rows: the upscale's, re-read at once when they change, and the derived maps', read at start.</summary>
    private static void Knobs()
    {
        _s.Upscale = Cx.Choice("upscale", "Upscale small textures", [0, 256, 512, 1024], ["off", "up to 256 px", "up to 512 px", "up to 1024 px"], 512,
            "Model textures this size or smaller -- DDS (DXT1, DXT3, DXT5, BC7) and TGA, and armour and clothing (PLT), never heads -- are "
            + "rebuilt at twice the resolution as they load, edges kept crisp and lightly sharpened, so stock textures hold up close. Each one "
            + "takes four times the video memory, and loading takes a little longer. Changes apply at once, so it doubles as a before-and-after switch.",
            CxAbi.TierAdvanced);
        _s.UpscaleAi = Cx.Toggle("upscaleai", "AI texture upscaling", true,
            "Upscale small textures with an AI model on the graphics card (Real-ESRGAN, through DirectML), which rebuilds edges and fine "
            + "detail far better than the classic way. Each texture is done once, in the background, and kept on disk. Needs a Direct3D 12 "
            + "GPU; elsewhere the classic way is used.", CxAbi.TierAdvanced);
        _s.UpscaleFactor = Cx.Choice("upscalefactor", "AI upscale size", [2, 4], ["2x", "4x"], 4,
            "How far the AI enlarges a texture of 512 px or less. 4x is the model's own scale and the sharpest, for sixteen times that "
            + "texture's memory; larger textures and the classic way always take 2x.", CxAbi.TierAdvanced);
        _s.UpscaleModel = Cx.Choice("upscalemodel", "AI upscale model", [0, 1], ["compact", "full"], 1,
            "Which AI model rebuilds the textures. Full rebuilds fine surface grain -- stone, weave, wood -- and takes about ten times the "
            + "graphics card's time per texture, once; compact is quick and smooths fine texture into clean shapes.", CxAbi.TierAdvanced);
        _s.UpscaleProtect = Cx.Slider("upscaleprotect", "AI upscale: keep smooth areas smooth", 0f, 1f, 0.05f, 1f,
            "How far flat gradients keep the classic upscale, where an AI model can invent ripples. 0 takes the AI everywhere, sharpest on "
            + "soft textures; 1 protects every smooth area.", CxAbi.TierAdvanced);
        foreach (int k in (ReadOnlySpan<int>)[_s.Upscale, _s.UpscaleAi, _s.UpscaleFactor, _s.UpscaleModel, _s.UpscaleProtect])
            Cx.Host->KnobOnChange(k, &OnUpscaleKnob, null);
        _s.AiNormals = Cx.Toggle("ainormals", "AI surface relief on plain textures", true,
            "Models with no normal map get one made by an AI model from their colour texture, so stone, wood and cloth catch the light. "
            + "Built in the background and kept on disk. Windows with a DirectX 12 GPU. Takes effect at the next start.", CxAbi.TierAdvanced);
        _s.AiRelief = Cx.Toggle("airelief", "AI relief on plain textures", true,
            "Where AI surface relief gives a texture a normal map it also gets a height map, so cobbles, bricks and flagstones stand out in "
            + "depth and hide one another at low angles. Built with the normal map. Takes effect at the next start.", CxAbi.TierAdvanced);
        _s.AiMaterial = Cx.Toggle("aimaterial", "AI material response on plain textures", true,
            "Where AI surface relief gives a texture a normal map it also gets a roughness map, so worn, creviced stone and plaster stay "
            + "matte while smooth flagstones, tiles and fittings catch a soft gloss. Takes effect at the next start.", CxAbi.TierAdvanced);
        _s.Relief = Cx.Slider("relief", "Relief depth", 0f, 2f, 0.05f, 0.6f,
            "How deep relief from height maps looks, where the material does not say. 1 is the stock depth; 0 is flat.", CxAbi.TierAdvanced);
        _s.AiBump = Cx.Slider("aibump", "AI surface bump strength", 0f, 1.5f, 0.05f, 1f,
            "How strongly AI-made normal and height maps shape the surface. Lower it if soft ground such as grass or leaf litter looks "
            + "lumpy; 1 is the map as made, 0 is flat.", CxAbi.TierAdvanced);
        Cx.Host->KnobOnChange(_s.Relief, &OnReliefKnob, null);
        Cx.Host->KnobOnChange(_s.AiBump, &OnReliefKnob, null);
    }

    /// <summary>The relief rows into the shader parameter.</summary>
    private static void SetParam()
    {
        if (_s.Shader != null && _s.Param >= 0) _s.Shader->SetParam(_s.Param, Cx.GetFloat(_s.Relief), Cx.GetFloat(_s.AiBump), 0f, 0f);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnReliefKnob(void* user, int knob) => SetParam();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnUpscaleKnob(void* user, int knob) => _s.Tex->Reload();

    /// <summary>The variant an upscale is cached under: whether the AI made it and with which model, its scale, and how far
    /// smooth areas were protected. Never 0, which CX reads as "leave it".</summary>
    internal static ulong Variant(bool ai, int factor, int model, float protect)
    {
        ulong h = 14695981039346656037UL;
        foreach (ulong t in (ReadOnlySpan<ulong>)[UpscaleFormat, ai ? 0xA1UL + (ulong)model : 0x0CUL, (ulong)factor,
                                                  ai ? (ulong)MathF.Round(protect * 20f) : 0UL])
            h = (h ^ t) * 1099511628211UL;
        return h | 1UL << 63;
    }

    private static ulong MapsVariant() => MapsFormat * 1099511628211UL ^ 0x6e726dUL;   // not-an-offset: "nrm" tag

    /// <summary>Does the upscale row cover a <paramref name="w"/> x <paramref name="h"/> texture.</summary>
    internal static bool Covers(int cap, int w, int h) => cap > 0 && Math.Max(w, h) <= cap && Math.Min(w, h) >= MinSide;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int OnOffer(void* user, void* ctx)
    {
        var o = (CxTexOffer*)ctx;
        if (!Covers(Cx.GetInt(_s.Upscale), o->Width, o->Height)) return CxAbi.Continue;
        bool ai = Ai.Wanted;
        o->Variant = Variant(ai, Ai.Factor(o->Width, o->Height, ai), Ai.ModelWanted, UpscaleProtect);
        return CxAbi.Continue;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int OnUpscale(void* user, void* ctx)
    {
        var c = (CxTexWork*)ctx;
        try { Upscale(c); }
        catch (Exception e) { Text(_s.Why, $"{e.GetType().Name}: {e.Message}"); c->Why = _s.Why; }
        return CxAbi.Continue;
    }

    /// <summary>One upscale: the classic 2x, then the AI's over it where it runs, written into CX's buffer.</summary>
    private static void Upscale(CxTexWork* c)
    {
        int w = c->Width, h = c->Height, bpp = c->Kind == CxTex.Plt ? 2 : 4;
        bool wrap = (c->Flags & CxTex.Wrap) != 0, hard = (c->Flags & CxTex.Cutout) != 0;
        byte[] src = new ReadOnlySpan<byte>(c->Src, w * h * bpp).ToArray();
        byte[] level;
        int factor = 2;
        byte[]? ai;
        if (c->Kind == CxTex.Plt)
        {
            level = Pixels.PltUp2x(src, w, h, wrap);
            int want = Ai.Factor(w, h, true);
            ai = Ai.Upscale(Pixels.PltGrey(src, w, h), w, h, wrap, Pixels.PltGrey(level, w * 2, h * 2), want, false);
            if (ai != null)
            {
                byte[] classic = want == 4 ? Pixels.PltUp2x(level, w * 2, h * 2, wrap) : level;
                level = Pixels.PltFromAi(src, w, h, wrap, ai, classic, want);
                factor = want;
            }
        }
        else
        {
            level = Pixels.Upscale2x(src, w, h, wrap, hard);
            int want = Ai.Factor(w, h, true);
            ai = Ai.Upscale(src, w, h, wrap, level, want, hard);
            if (ai != null) { level = ai; factor = want; }
        }
        byte* o = _s.Tex->Out(c, 0, w * factor, h * factor);
        if (o == null) { c->Why = Text(_s.Why, "CX refused the upscale's buffer"); return; }
        level.AsSpan().CopyTo(new Span<byte>(o, level.Length));
        float protect = UpscaleProtect;
        int model = Ai.ModelWanted;
        c->Variant = Variant(ai != null, factor, model, protect);
        c->Note = Text(_s.Note, ai != null ? $"AI {Ai.ModelNames[model]}, {factor}x, protect {protect:F2}" : "classic 2x");
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int OnMaps(void* user, void* ctx)
    {
        var c = (CxTexWork*)ctx;
        try { DeriveMaps(c); }
        catch (Exception e) { c->Why = Text(_s.Why, $"{e.GetType().Name}: {e.Message}"); }
        return CxAbi.Continue;
    }

    /// <summary>The normal map from the model, and the height and roughness maps worked out from it.</summary>
    private static void DeriveMaps(CxTexWork* c)
    {
        // a refused model fails the rest unread
        if (Ai.NormalsOff is { } off) { c->Why = Text(_s.Why, $"the AI normal maps are off -- {off}"); return; }
        int w = c->Width, h = c->Height;
        bool wrap = (c->Flags & CxTex.Wrap) != 0;
        byte[] src = new ReadOnlySpan<byte>(c->Src, w * h * 4).ToArray();
        byte[]? nrm = Maps.Normals(src, w, h, wrap);
        if (nrm == null) { c->Why = Text(_s.Why, Ai.NormalsOff is { } why ? $"the AI normal maps are off -- {why}" : "a tile did not run"); return; }
        Put(c, CxTex.MapNormal, nrm, w, h);
        if ((c->Maps & CxTex.MapHeight) != 0) Put(c, CxTex.MapHeight, Maps.Height(nrm, w, h, wrap), w, h);
        if ((c->Maps & CxTex.MapRough) != 0) Put(c, CxTex.MapRough, Maps.Rough(nrm, src, w, h, wrap), w, h);
        c->Note = Text(_s.Note, "DeepBump");
    }

    private static void Put(CxTexWork* c, uint map, byte[] img, int w, int h)
    {
        byte* o = _s.Tex->Out(c, (int)map, w, h);
        if (o != null) img.AsSpan().CopyTo(new Span<byte>(o, img.Length));
    }

    /// <summary><paramref name="s"/> into one of the plugin's text buffers, NUL-terminated and cut to fit.</summary>
    private static byte* Text(byte* buf, string s)
    {
        int n = Encoding.UTF8.GetBytes(s.AsSpan(0, Math.Min(s.Length, TextBytes / 4 - 1)), new Span<byte>(buf, TextBytes - 1));
        buf[n] = 0;
        return buf;
    }

    /// <summary>A NUL-terminated UTF-8 copy kept for the process: only for strings handed over at init.</summary>
    private static byte* Z(string s)
    {
        byte[] b = Encoding.UTF8.GetBytes(s + "\0");
        byte* p = (byte*)NativeMemory.Alloc((nuint)b.Length);
        b.CopyTo(new Span<byte>(p, b.Length));
        return p;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnCheck(void* user, byte* args, byte* reply, int cap)
    {
        var lines = new List<string>();
        bool ok = SelfCheck.Run(lines);
        Cx.Reply(reply, cap, ok ? $"aitex: all {lines.Count} checks passed" : "aitex: FAILED -- " + string.Join("; ", lines.Where(l => l.StartsWith("FAIL", StringComparison.Ordinal))));
        foreach (string l in lines) Cx.Log("check: " + l);
    }
}
