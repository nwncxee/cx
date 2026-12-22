using System;
using System.Collections.Generic;
using System.Text.RegularExpressions;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

internal static unsafe partial class GuiContent
{
    /// <summary>One content pair on Vulkan: the id <c>cx_alloy</c>'s GUI pass holds its program under, its weighted
    /// variants' ids once a model view asked for them, and the text those variants are built from.</summary>
    internal sealed class VkPair
    {
        public uint Id = RustHost.GuiNoProg, Front = RustHost.GuiNoProg, Accum = RustHost.GuiNoProg;
        public string Label = "";
        /// <summary>This pair runs inside the GUI's own program: the pair and lane layout it was translated against.
        /// Null for a pair compiled the way the engine compiles it.</summary>
        public TwinTerms? Twin;
        /// <summary>The stages a model view's weighted variants rewrite; null when the fragment stage is not a model one.</summary>
        public string? ModelVs, ModelFs;
        public bool VariantFailed;

        /// <summary>A pair whose fragment stage writes <c>frag</c> from the GUI record carries its text for the variants.</summary>
        internal void Keep(string vs, string fs)
        {
            bool model = fs.Contains("out vec4 frag;", StringComparison.Ordinal) && fs.Contains("uGui[", StringComparison.Ordinal);
            ModelVs = model ? vs : null;
            ModelFs = model ? fs : null;
        }

        /// <summary>The pair's programs go: its own id (a fixed one stays the pass's) and its variants'.</summary>
        internal void Release(VkBackend vk)
        {
            if (Id >= RustHost.GuiProgDynamic && Id != RustHost.GuiNoProg) { RustHost.cxrs_alloy_gui_drop(vk.Handle, Id); GiveId(Id); }
            DropVariants(vk);
            Id = RustHost.GuiNoProg;
        }

        /// <summary>The weighted variants go, so the next model view builds them from the current text.</summary>
        internal void DropVariants(VkBackend vk)
        {
            foreach (uint v in (ReadOnlySpan<uint>)[Front, Accum])
                if (v != RustHost.GuiNoProg) { RustHost.cxrs_alloy_gui_drop(vk.Handle, v); GiveId(v); }
            Front = Accum = RustHost.GuiNoProg;
            VariantFailed = false;
        }
    }

    /// <summary>A twin's translation terms (the loose-block indices are the Rust pass's now and stay -1 here).
    /// <see cref="Feat"/> and <see cref="Epoch"/> are the pair and the lane layout it was translated against.</summary>
    internal sealed record TwinTerms(int BoneStart, int Gamma, int Row, int Slots, int Screen, int Time, int Coverage)
    {
        public int Feat, Epoch;
    }

    /// <summary>The program ids the shim hands content pairs and variants, per device: a released id is reused.</summary>
    private sealed class IdState
    {
        public VkBackend? Dev;
        public uint Next = RustHost.GuiProgDynamic;
        public readonly Stack<uint> Free = new();
    }

    private static IdState _ids = new();

    /// <summary>A free program id on <paramref name="vk"/>; <see cref="RustHost.GuiNoProg"/> when the pass's table is full.</summary>
    internal static uint TakeId(VkBackend vk)
    {
        IdState s = _ids;
        if (s.Dev != vk) { s = _ids = new IdState { Dev = vk }; }
        if (s.Free.Count > 0) return s.Free.Pop();
        return s.Next < 1u << 16 ? s.Next++ : RustHost.GuiNoProg;
    }

    /// <summary>Id <paramref name="id"/> is free again.</summary>
    internal static void GiveId(uint id)
    {
        if (id >= RustHost.GuiProgDynamic && id != RustHost.GuiNoProg) _ids.Free.Push(id);
    }

    /// <summary>The device went with the context: every id is free.</summary>
    internal static void ForgetIds() => _ids = new IdState();

    /// <summary>Pair <paramref name="label"/>, <paramref name="t"/> as translated from its two stages, into a fresh id; null (the id given back) when the pass refused it.</summary>
    private static VkPair? Load(VkBackend vk, VkProgramText t, string vs, string fs, string label, ExtenderLog log)
    {
        uint id = TakeId(vk);
        if (id == RustHost.GuiNoProg) return null;
        if (ReflectedProgram.LoadGui(vk, id, t, label, false, true, log) != 0)
        {
            RustHost.cxrs_alloy_gui_drop(vk.Handle, id);
            GiveId(id);
            return null;
        }
        var pair = new VkPair { Id = id, Label = label };
        pair.Keep(vs, fs);
        return pair;
    }

    /// <summary>How a pair runs on a GUI part. <see cref="Route.Engine"/>: as the engine compiles it, fed the engine's
    /// terms by the pass. <see cref="Route.Twin"/>: inside the GUI's program, because it samples a material unit past
    /// the diffuse, which needs the lanes and maps the engine's terms do not carry, and the GUI's vertex stage IS its
    /// stock vertex half. <see cref="Route.None"/>: such a pair with a vertex half of its own, which has no host.</summary>
    internal enum Route : byte { Engine, Twin, None }

    /// <summary>Does this stage text, with its includes resolved, declare a sampler <see cref="VkUnits"/> does not name?</summary>
    private static bool SamplesPastUnit0(string stage)
    {
        foreach ((_, string name, uint? binding, _) in VkGlsl.Opaques(stage))
            if (binding == null && !VkUnits.ContainsKey(name)) return true;
        return false;
    }

    /// <summary>The route for a pair of these two engine-compiled texts.</summary>
    internal static Route RouteOf(string vs, string fs, bool stockVertexHalf)
        => !SamplesPastUnit0(vs) && !SamplesPastUnit0(fs) ? Route.Engine : stockVertexHalf ? Route.Twin : Route.None;

    /// <summary>The line in <c>cx_guicon_f.glsl</c> the translated half replaces.</summary>
    private const string TwinMark = "//$GUI-CONTENT-REGION";

    /// <summary>A twin's fragment stage as it compiles, or null with <paramref name="why"/> when the half is refused.</summary>
    internal static string? TwinFs(string vs, string fs, ContentStage.Param[] lanes, Func<string, string?> chain, ExtenderLog log, out string why, ContentStage.Result? vertex = null)
    {
        string head = ShaderSource.Get("cx_guicon_f.glsl");
        int at = head.IndexOf(TwinMark, StringComparison.Ordinal);
        if (at < 0) { why = "cx_guicon_f.glsl has lost its region"; return null; }
        ContentStage.Result r = ContentStage.GuiHalf(vs, fs, lanes, chain, head[..at], log, vertex);
        if (r.Refused != null) { why = r.Refused; return null; }
        why = "";
        string what = $"GuiContent twin {vs}/{fs}";
        string text = VkGlsl.Version + (vertex == null ? "" : "#define CX_MODEL_VERTEX 1\n") + head[..at] + r.Host + head[(at + TwinMark.Length)..];
        return ShaderResource.Tokens(VanillaShader.Splice(ShaderTexts.Lib(text, log, what), log, what, true, true));
    }

    /// <summary>The twin of pair <paramref name="vs"/>/<paramref name="fs"/> on <paramref name="lanes"/> translated, and the
    /// two texts it came from; null (logged) when a half is refused. <paramref name="modelView"/>: the pair's own vertex
    /// half runs, in the model view's vertex stage.</summary>
    internal static VkProgramText? TwinText(string vs, string fs, ContentStage.Param[] lanes, Func<string, string?> chain, ExtenderLog log,
                                            bool modelView, out string vertexText, out string text)
    {
        string what = $"GuiContent twin {vs}/{fs}";
        vertexText = text = "";
        ContentStage.Result? vertex = null;
        if (modelView)
        {
            string head = ShaderSource.Get("cx_model_v.glsl");
            vertex = ContentStage.ModelVertex(vs, fs, chain, head, log);
            if (vertex.Refused != null || vertex.Params.Length > lanes.Length ||
                !lanes.AsSpan(0, vertex.Params.Length).SequenceEqual(vertex.Params))
            {
                log.Always($"{what}: model vertex refused: {vertex.Refused ?? "parameter layout changed"}");
                return null;
            }
            vertex.Params = lanes;
            vertexText = ShaderResource.Tokens(VanillaShader.Splice(ShaderTexts.Lib(
                head.Replace("//$MODEL-VERTEX", vertex.Host, StringComparison.Ordinal), log, what), log, what, true, true));
        }
        else vertexText = GuiPassVk.Text("cx_gui_v.glsl", log);
        if (TwinFs(vs, fs, lanes, chain, log, out string why, vertex) is not { } twin)
        {
            log.Always($"{what}: NOT RUN -- {why}. These GUI parts draw through Alloy's own GUI program");
            return null;
        }
        return VkGlsl.Translate(vertexText, text = twin, GuiPassVk.EmptyUnits);
    }

    /// <summary>The twin of pair <paramref name="vs"/>/<paramref name="fs"/> on <paramref name="lanes"/>; null (logged) when refused.</summary>
    internal static VkPair? VkTwin(VkBackend vk, string vs, string fs, ContentStage.Param[] lanes, Func<string, string?> chain, ExtenderLog log, bool modelView = false)
    {
        string what = $"GuiContent twin {vs}/{fs}";
        if (TwinText(vs, fs, lanes, chain, log, modelView, out string vertexText, out string text) is not { } t) return null;
        if (Load(vk, t, vertexText, text, what, log) is not { } pair)
        {
            log.Always($"{what}: NOT RUN on Vulkan (logged above) -- these GUI parts draw through Alloy's own GUI program");
            return null;
        }
        log.Always($"{what}: built with {(modelView ? "material" : "GUI")} vertex stage over {lanes.Length} lane(s)");
        pair.Twin = new TwinTerms(-1, -1, -1, -1, -1, -1, -1);
        return pair;
    }

    /// <summary>A pair on the engine's route translated, from its texts <paramref name="v"/> and <paramref name="f"/> as the
    /// engine compiles them.</summary>
    internal static VkProgramText EngineText(string v, string f, out string vs, out string fs)
        => VkGlsl.Translate(vs = Vulkan(Located(v)), fs = Vulkan(f), VkUnits);

    /// <summary>The samplers a pair on the engine's route may declare: a pair that declares another takes
    /// <see cref="Route.Twin"/> or <see cref="Route.None"/>, so this route has nothing else to bind.</summary>
    private static readonly Dictionary<string, uint> VkUnits = new(StringComparer.Ordinal) { ["texUnit0"] = 0 };

    /// <summary>The engine's attribute declarations, which carry no location of their own: Vulkan has no attribute
    /// binding by name, so each is given the location the mesh arena's layout feeds that stream at.</summary>
    private static readonly Regex AttribDecl =
        new(@"^[ \t]*attribute[ \t]+(?<t>\w+)[ \t]+(?<n>\w+)[ \t]*;", RegexOptions.Multiline | RegexOptions.CultureInvariant);

    /// <summary>Key <paramref name="key"/>'s program for Vulkan, or null when the pair has no program of its own or
    /// a step refused it (each logged where it happens). The caller then draws these parts through Alloy's own GUI
    /// program, exactly as GL does for a key whose build returned null.</summary>
    internal static VkPair? VkBuild(VkBackend vk, int key, int feat, ExtenderLog log, bool modelView = false)
    {
        if (!Texts(key, log, out string v, out string f)) return null;
        (string vsName, string fsName) = Pair(key);
        string? vsChain = VanillaShader.ChainText(vsName);
        Route route = RouteOf(v, f, vsChain != null && ContentStage.StockShaped(vsChain, false));
        bool paired = modelView && route == Route.None;
        switch (paired ? Route.Twin : route)
        {
            case Route.None:
                log.Always($"{What(key)}: samples past texUnit0 with a vertex half of its own -- these GUI parts draw through Alloy's own GUI program");
                return null;
            case Route.Twin:
                if (!ContentPrograms.ReadFacts(feat))
                {
                    log.Always($"{What(key)}: its lanes are not known (feature {feat}; logged above) -- these GUI parts draw through Alloy's own GUI program");
                    return null;
                }
                VkPair? twin = VkTwin(vk, vsName, fsName, ContentPrograms.Params(feat), VanillaShader.ChainText, log, paired);
                if (twin?.Twin is { } t) { t.Feat = feat; t.Epoch = ContentPrograms.Epoch(feat); }
                return twin;
        }
        if (Load(vk, EngineText(v, f, out string vs, out string fs), vs, fs, What(key), log) is not { } p)
        {
            log.Always($"{What(key)}: NOT RUN on Vulkan (logged above) -- these GUI parts draw through Alloy's own GUI program");
            return null;
        }
        log.Info($"{What(key)}: built for Vulkan");
        return p;
    }

    /// <summary>The engine's own version line (<c>#version 330 core</c>, from <see cref="Prologue"/>) raised to the
    /// one the loose block's <c>binding</c> qualifier needs. The prologue's own defines carry 330's spellings --
    /// <c>attribute</c>, <c>varying</c>, <c>texture2D</c>, <c>gl_FragColor</c> -- so the stage's text is unchanged.</summary>
    internal static string Vulkan(string stage) => Version.Replace(stage, VkGlsl.Version, 1);

    private static readonly Regex Version = new(@"^[ \t]*#version[ \t]+\d+(?:[ \t]+\w+)?[ \t]*\r?\n", RegexOptions.CultureInvariant);

    /// <summary>A vertex stage's <c>attribute</c> declarations as located Vulkan inputs, by the same table GL's build
    /// binds by name (<see cref="Attribs"/>). A name the table does not carry is left alone, so it reaches the
    /// translator as an input with no location and the program is refused there rather than drawn against the wrong
    /// stream.</summary>
    internal static string Located(string vs)
        => AttribDecl.Replace(vs, m =>
        {
            foreach ((string name, uint loc) in Attribs)
                if (name == m.Groups["n"].Value)
                    return $"layout(location = {loc}) in {m.Groups["t"].Value} {name};";
            return m.Value;
        });
}
