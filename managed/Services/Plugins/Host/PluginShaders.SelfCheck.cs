using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using Vortice.ShaderCompiler;

namespace CX.Services.Plugins.Host;

/// <summary>Every native plugin's shader text through CX's own shader path, all plugins at once, as a player can enable
/// them together. The texts are the plugins' own files (plugins-src/&lt;id&gt;/glsl, embedded here under <c>plugsrc/</c>),
/// spliced and declared through cx.shader and cx.pass as each plugin's init does; then every CX program a slot reaches,
/// and the plugins' own pass and compute programs, are translated and compiled for Vulkan. Oracles: shaderc's verdict
/// on each stage, and the slot graph read out of the embedded libraries, against which <see cref="Stages"/> is checked.</summary>
internal static unsafe class PluginShadersSelfCheck
{
    /// <summary>The resource prefix the plugins' GLSL is embedded under: <c>plugsrc/&lt;id&gt;/glsl/&lt;name&gt;</c>.</summary>
    private const string Prefix = "plugsrc/";
    private const string Include = "#include \"", GlslExt = ".glsl";
    /// <summary>The label of a program the colour pass draws (<see cref="VkPrograms.Id"/>).</summary>
    private const string ColourPrefix = "VkPrograms ";

    /// <summary>One plugin's shader registration as its Plugin.cs makes it at init: parameters in order, slot texts by
    /// file, its cx.pass draw pass (name, stages, data-image sampler) and its compute step (name, stage, published image).</summary>
    private sealed record PluginGlsl(string Id, string[] Params, (string Slot, string File)[] Slots,
                                     (string Name, string Vs, string Fs, string Sampler)? Pass = null,
                                     (string Name, string Cs, string Image)? Compute = null);

    /// <summary>plugins-src, plugin by plugin. A plugin with no GLSL is listed so a new file of its is not left out.</summary>
    private static readonly PluginGlsl[] Plugins =
    [
        new("aitex", ["aitex"], [("ai", "ai")]),
        new("bakebounce", [], [("bake", "bake")]),
        new("dlss", [], []),
        new("grade", ["haze"], [("grade", "grade"), ("haze", "haze")]),
        new("looks", ["looklit", "lookwater", "lookpaint"],
            [("sway", "sway"), ("leaf", "leaf"), ("wlook", "wlook"), ("rim", "rim"), ("seam", "seam"), ("detail", "detail"),
             ("contact", "contact"), ("water", "water"), ("tblend", "tblend")]),
        new("meshsmooth", [], []),
        new("snow", [], [], Pass: ("snowlayer", "snow_vs", "snow_fs", "uSnowGround")),
        new("transitions", [], []),
    ];

    /// <summary>The embedded stages that reach a slot and are not themselves a library of another stage, each built
    /// below; a new one fails <see cref="Coverage"/> until it is.</summary>
    private static readonly string[] Stages =
    [
        "cx_own_vs", "cx_ownlit_vs", "cx_ownlit_fs", "cx_depth_v", "cx_depthkey_v", "cx_motion_v", "cx_water_fs", "cx_grass_fs",
        "cx_gblade_fs", "cx_cast_vs", "cx_castmask_v", "cx_castlayer_v", "cx_castlaymask_v", "cx_airdust_cs", "cx_airpart_f",
        "cx_airribbon_f", "cx_bake_f", "cx_part_f", "cx_resolve_fs", "cx_ssrhist_f",
    ];

    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "PluginShaders.SelfCheck");
        Dictionary<string, string> files = Files();
        Accounted(check, files);
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) return check.Skip("on-device: shaderc compiles nothing at boot in a game session");
        bool staged = true;
        foreach (string leaf in VulkanToolchain.Libraries) staged &= VulkanToolchain.Load(leaf);
        if (!staged) return check.Skip("the staged shaderc did not load");
        var g = new KnobGroup("plugin_selfcheck", "Graphics", "Plugins", "Self-check", "a throwaway", false, Effect.Live, null, null, "",
                              register: false);
        // each program's own bindings first, every slot at its default: a plugin's text must add none
        var bare = new Built(null);
        ShaderSource.ForgetSelfCheck();
        Programs(check, log, bare);
        int self = NativeHost.BeginSelfCheck(g);
        var built = new Built(bare);
        try
        {
            var landed = new List<(string Slot, string Line)>();
            Register(check, self, files, landed, Plugins);
            NativeHost.EndInitForSelfCheck();
            ShaderSource.ForgetSelfCheck();   // the stages read the slots as the plugins left them
            Programs(check, log, built);
            Coverage(check, built.Texts);
            foreach ((string slot, string line) in landed)
                check.Expect(built.Texts.Exists(t => t.Contains(line, StringComparison.Ordinal)),
                             $"slot {slot}'s plugin text is in a program this check compiled ({line})");
        }
        finally
        {
            ShaderHost.ForgetSelfCheck();
            PassHost.ForgetSelfCheck();
            NativeHost.ForgetSelfCheck();
            ShaderSource.ForgetSelfCheck();
        }
        log.Info(check.Ok ? $"PluginShaders.SelfCheck: passed -- {built.Names.Count} programs compile with every plugin's text: {string.Join(", ", built.Names)}"
                          : "PluginShaders.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>The embedded plugin files, keyed <c>&lt;id&gt;/&lt;name&gt;</c> (no extension), LF line ends.</summary>
    private static Dictionary<string, string> Files()
    {
        var files = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (string res in typeof(PluginShadersSelfCheck).Assembly.GetManifestResourceNames())
        {
            if (!res.StartsWith(Prefix, StringComparison.Ordinal)) continue;
            string[] parts = res[Prefix.Length..].Replace('\\', '/').Split('/');
            using Stream? s = typeof(PluginShadersSelfCheck).Assembly.GetManifestResourceStream(res);
            if (s == null || parts.Length < 2) continue;
            using var r = new StreamReader(s);
            files[parts[0] + "/" + parts[^1]] = r.ReadToEnd().Replace("\r\n", "\n");
        }
        return files;
    }

    /// <summary><paramref name="id"/>'s file <paramref name="name"/> with every include of another file of the plugin's
    /// spliced in, as the plugin splices its own before handing the text over; CX's cx_* includes stay for CX.</summary>
    private static string Text(Dictionary<string, string> files, string id, string name, int depth = 0)
    {
        if (!files.TryGetValue(id + "/" + name, out string? text) || depth > 4) return "";
        var sb = new StringBuilder(text.Length);
        foreach (string line in text.Split('\n'))
        {
            string t = line.Trim();
            string own = t.StartsWith(Include, StringComparison.Ordinal) && t.EndsWith(GlslExt + "\"", StringComparison.Ordinal)
                       ? t[Include.Length..^(GlslExt.Length + 1)] : "";
            if (own.Length > 0 && files.ContainsKey(id + "/" + own)) sb.Append(Text(files, id, own, depth + 1));
            else sb.Append(line).Append('\n');
        }
        return sb.ToString();
    }

    /// <summary>Every embedded file belongs to a listed plugin and is registered, or included by a file that is; every
    /// registered file exists.</summary>
    private static void Accounted(Checker check, Dictionary<string, string> files)
    {
        var used = new HashSet<string>(StringComparer.Ordinal);
        void Use(string id, string name)
        {
            string key = id + "/" + name;
            check.Expect(files.ContainsKey(key), $"plugins-src/{id}/glsl/{name}.glsl is embedded");
            if (!used.Add(key) || !files.TryGetValue(key, out string? text)) return;
            foreach (string line in text.Split('\n'))
            {
                string t = line.Trim();
                if (t.StartsWith(Include, StringComparison.Ordinal) && t.EndsWith(GlslExt + "\"", StringComparison.Ordinal)
                    && files.ContainsKey(id + "/" + t[Include.Length..^(GlslExt.Length + 1)]))
                    Use(id, t[Include.Length..^(GlslExt.Length + 1)]);
            }
        }
        foreach (PluginGlsl p in Plugins)
        {
            foreach ((_, string file) in p.Slots) Use(p.Id, file);
            if (p.Pass is { } pass) { Use(p.Id, pass.Vs); Use(p.Id, pass.Fs); }
            if (p.Compute is { } c) Use(p.Id, c.Cs);
        }
        foreach (string key in files.Keys)
            check.Expect(used.Contains(key), $"plugins-src/{key.Replace("/", "/glsl/")}.glsl is registered by its plugin as this check lists it");
        check.Expect(files.Count > 0, "the plugins' GLSL is embedded under plugsrc/");
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Record(void* user, CxPassRec* rec) { }

    /// <summary>A NUL-terminated copy, freed by the caller once the declaration has copied it.</summary>
    private static byte* U(string s)
    {
        byte[] b = Encoding.UTF8.GetBytes(s + "\0");
        byte* p = (byte*)NativeMemory.Alloc((nuint)b.Length);
        Marshal.Copy(b, 0, (IntPtr)p, b.Length);
        return p;
    }

    /// <summary>Each plugin's parameters and slot texts through cx.shader's own table, and its pass and compute step through
    /// cx.pass, as its init hands them over.</summary>
    private static void Register(Checker check, int self, Dictionary<string, string> files, List<(string Slot, string Line)> landed,
                                 PluginGlsl[] set)
    {
        var sh = (CxShaderTable*)new ShaderHost().Table("selfcheck");
        var ps = (CxPassTable*)new PassHost().Table("selfcheck");
        var held = new List<IntPtr>();
        byte* Z(string s) { byte* p = U(s); held.Add((IntPtr)p); return p; }
        try
        {
            foreach (PluginGlsl p in set)
            {
                foreach (string name in p.Params)
                    check.Expect(sh->Param(self, Z(name)) >= 0, $"{p.Id}'s parameter {name} is declared");
                foreach ((string slot, string file) in p.Slots)
                {
                    string text = Text(files, p.Id, file);
                    check.Expect(sh->Splice(self, Z(slot), Z(text)) == 0, $"{p.Id}'s {file}.glsl takes slot {slot}");
                    landed.Add((slot, FirstCode(text)));
                }
                if (p.Pass is { } pass)
                {
                    var d = new CxPassDesc
                    {
                        Size = (uint)sizeof(CxPassDesc), Name = Z(pass.Name), Point = Z(PassHost.Points[PassHost.AfterDeferredLights]),
                        Vs = Z(Text(files, p.Id, pass.Vs)), Fs = Z(Text(files, p.Id, pass.Fs)), Inputs = PassHost.InputLit,
                        ImageSampler = Z(pass.Sampler), Record = &Record,
                    };
                    check.Expect(ps->Declare(self, &d) >= 0, $"{p.Id}'s pass {pass.Name} is declared");
                }
                if (p.Compute is { } c)
                {
                    CxPassImage* im = stackalloc CxPassImage[1];
                    im[0] = new CxPassImage { Width = 16, Height = 16, Format = PassHost.FormatRg32F };
                    var d = new CxComputeDesc
                    {
                        Size = (uint)sizeof(CxComputeDesc), Name = Z(c.Name), Point = Z(PassHost.Points[PassHost.FrameCompute]),
                        Cs = Z(Text(files, p.Id, c.Cs)), Images = im, ImageCount = 1, Record = &Record,
                    };
                    int id = ps->Compute(self, &d);
                    check.Expect(id >= 0 && ps->Publish(self, id, Z(c.Image)) == 0, $"{p.Id}'s compute step {c.Name} is declared and publishes {c.Image}");
                }
            }
        }
        finally
        {
            foreach (IntPtr p in held) NativeMemory.Free((void*)p);
        }
    }

    /// <summary>Every program a slot reaches, built as its pass builds it, and each plugin pass and compute step.</summary>
    private static void Programs(Checker check, ExtenderLog log, Built b)
    {
        foreach (VkPrograms.Id id in Enum.GetValues<VkPrograms.Id>()) Graphics(check, ColourPrefix + id, VkPrograms.Text(id, log), b);
        if (b.Bare != null)
        {
            VkPrograms.ContentVariants(check, log);
            VkPrograms.SkyVariants(check, log);
        }
        Graphics(check, "caster layered depth", CasterPass.VkCastText(CasterPass.CastLayerVs, CasterPass.CastFs), b);
        Graphics(check, "caster layered masked depth", CasterPass.VkCastText(CasterPass.CastLayerMaskVs, CasterPass.CastMaskFs), b);
        Graphics(check, "caster depth", CasterPass.VkCastText(CasterPass.CastVs, CasterPass.CastFs), b);
        Graphics(check, "caster masked depth", CasterPass.VkCastText(CasterPass.CastMaskVs, CasterPass.CastMaskFs), b);
        if (AlloyRenderer.VkDefText(AirScene.ShdCs, AlloyRenderer.VkAirDiv, "air dust", log) is ({ } dust, _)) Compute(check, "air dust", dust, b);
        else check.Expect(false, "air dust: its record contract holds");
        Graphics(check, "air particles", AlloyRenderer.VkAirGfxText(AirScene.PartVs, AirScene.PartFs), b);
        Graphics(check, "air ribbons", AlloyRenderer.VkAirGfxText(AirScene.RibbonVs, AirScene.RibbonFs), b);
        VkProgramText bake = AlloyRenderer.VkLmText(log, out string gs);
        if (Graphics(check, "lightmap bake", bake, b))
            check.Expect(VulkanToolchain.Compile(VkBackend.Translate(gs), "lightmap bake gs", ShaderKind.GeometryShader, out string ge) != null,
                         $"lightmap bake's geometry stage compiles ({Clip(ge)})");
        Graphics(check, "particles", AlloyRenderer.VkPartText(), b);
        Graphics(check, "particle motion", AlloyRenderer.VkPartMotionText(), b);
        Graphics(check, "post resolve", PostChainVk.PostText(ShaderStages.Source(PostChain.ShdPostVs), ShaderStages.Source(PostChain.ShdResolveFs),
                                                              PostChainVk.ResolveTail()), b);
        Graphics(check, "ssr history", PostChainVk.PostText(PostChain.FullscreenVs, ShaderSource.Get("cx_ssrhist_f.glsl")), b);
        for (int i = 0; i < PassHost.Count; i++)
        {
            PassHost.PassEntry e = PassHost.At(i);
            string label = $"plugin {(e.Compute != null ? "compute" : "pass")} {e.Name}";
            if (e.Compute is { } c) Compute(check, label, VkPrograms.PluginComputeText(c.Cs, label, out _), b);
            else Graphics(check, label, VkPrograms.PluginPassText(e.Vs, e.Fs, e.ImageSampler, label, log), b);
        }
    }

    /// <summary>One pass over the programs: what compiled, the translated texts, and each program's set-0 bindings.
    /// <see cref="Bare"/> is the pass with every slot at its default; null on that pass itself.</summary>
    private sealed class Built(Built? bare)
    {
        public readonly Built? Bare = bare;
        public readonly List<string> Names = [], Texts = [];
        public readonly Dictionary<string, HashSet<uint>> Bindings = new(StringComparer.Ordinal);
    }

    private static bool Graphics(Checker check, string what, VkProgramText t, Built b)
    {
        if (t.Error != null) { check.Expect(false, $"{what} translates ({Clip(t.Error)})"); return false; }
        byte[]? v =VulkanToolchain.Compile(VkBackend.Translate(t.Vs), what + " vs", ShaderKind.VertexShader, out string ve);
        byte[]? f = VulkanToolchain.Compile(VkBackend.Translate(t.Fs), what + " fs", ShaderKind.FragmentShader, out string fe);
        check.Expect(v != null, $"{what}'s vertex stage compiles ({Clip(ve)})");
        check.Expect(f != null, $"{what}'s fragment stage compiles ({Clip(fe)})");
        b.Texts.Add(t.Vs);
        b.Texts.Add(t.Fs);
        if (v == null || f == null) return false;
        Bound(check, what, t, b, v, f);
        return true;
    }

    private static void Compute(Checker check, string what, VkProgramText t, Built b)
    {
        if (t.Error != null) { check.Expect(false, $"{what} translates ({Clip(t.Error)})"); return; }
        byte[]? c = VulkanToolchain.Compile(VkBackend.Translate(t.Cs), what, ShaderKind.ComputeShader, out string ce);
        check.Expect(c != null, $"{what}'s compute stage compiles ({Clip(ce)})");
        b.Texts.Add(t.Cs);
        if (c != null) Bound(check, what, t, b, c);
    }

    /// <summary>Every set-0 binding the compiled modules decorate is one the translation reports for the host to bind,
    /// and with the plugins' text a program reads no binding it does not read without it.</summary>
    private static void Bound(Checker check, string what, VkProgramText t, Built b, params byte[][] modules)
    {
        var set = new HashSet<uint>();
        foreach (byte[] m in modules)
            foreach (uint bound in VkPrograms.Bindings(m))
            {
                set.Add(bound);
                check.Expect(t.Opaques.Exists(o => o.Set == 0 && VkPrograms.Shifted(o) == bound),
                             $"{what} declares set 0 binding {bound}, which no opaque its host binds names");
            }
        b.Names.Add(what);
        b.Bindings[what] = set;
        if (b.Bare == null || !b.Bare.Bindings.TryGetValue(what, out HashSet<uint>? bare)) return;
        // the one image a compute step publishes: the colour pass binds it by name (VkColour's VkPluginImage)
        bool colour = what.StartsWith(ColourPrefix, StringComparison.Ordinal);
        foreach (uint bound in set)
            check.Expect(bare.Contains(bound) || colour && t.Opaques.Exists(o => o.Name == PassHost.PublishedSampler && VkPrograms.Shifted(o) == bound),
                         $"the plugins' text makes {what} read set 0 binding {bound}, which it does not read without them");
    }

    /// <summary>Each slot is in a program compiled above, and every embedded stage that reaches a slot is in
    /// <see cref="Stages"/> or is itself a library another stage includes.</summary>
    private static void Coverage(Checker check, List<string> texts)
    {
        var names = new List<string>();
        foreach (string res in typeof(ShaderSource).Assembly.GetManifestResourceNames())
            if (res.EndsWith(GlslExt, StringComparison.Ordinal)) names.Add(res[..^GlslExt.Length]);
        var slots = names.FindAll(n => n.StartsWith(ShaderHost.SlotPrefix, StringComparison.Ordinal)
                                       && n + GlslExt is not ShaderHost.ParamsLibrary and not PassHost.ImagesLibrary);
        var libs = new HashSet<string>(StringComparer.Ordinal);
        var expanded = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (string n in names)
        {
            string src = expanded[n] = ShaderSource.Get(n + GlslExt);
            for (int at = src.IndexOf(ShaderSource.LibMark, StringComparison.Ordinal); at >= 0;
                 at = src.IndexOf(ShaderSource.LibMark, at + 1, StringComparison.Ordinal))
            {
                int eol = src.IndexOf('\n', at);
                if (eol > at) libs.Add(src[(at + ShaderSource.LibMark.Length)..eol]);
            }
        }
        foreach (string slot in slots)
            check.Expect(texts.Exists(t => t.Contains(ShaderSource.LibMark + slot + "\n", StringComparison.Ordinal)),
                         $"slot {slot} is in a program this check compiled");
        foreach (string n in names)
        {
            if (slots.Contains(n) || libs.Contains(n) || Array.IndexOf(Stages, n) >= 0) continue;
            string? slot = slots.Find(s => expanded[n].Contains(ShaderSource.LibMark + s + "\n", StringComparison.Ordinal));
            check.Expect(slot == null, $"stage {n} reaches slot {slot} and this check builds no program from it");
        }
        foreach (string s in Stages) check.Expect(names.Contains(s), $"listed stage {s} is embedded");
    }

    /// <summary>The first line of <paramref name="text"/> that is code, neither a directive nor a comment: what shows the
    /// plugin's text, not the slot's default, reached a compiled program.</summary>
    private static string FirstCode(string text)
    {
        foreach (string line in text.Split('\n'))
        {
            string t = line.Trim();
            if (t.Length > 0 && t[0] != '#' && !t.StartsWith("//", StringComparison.Ordinal)) return t;
        }
        return text;
    }

    private static string Clip(string s) => s.Length > 900 ? s[..900] + "..." : s;
}
