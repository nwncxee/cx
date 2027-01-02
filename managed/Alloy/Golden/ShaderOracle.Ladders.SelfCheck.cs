using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>What the renderer does after a text is refused: which text it tries next, what it says, and what is left
/// drawing. The texts are compiled for real; a stand-in takes the modules a device would.</summary>
internal static partial class ShaderOracleBehaviour
{
    /// <summary>Does the stand-in device take a program? Told how many it was offered before this one.</summary>
    private delegate bool Device(int offered, string label);

    private static readonly Device Takes = static (_, _) => true, Refuses = static (_, _) => false, RefusesFirst = static (n, _) => n > 0;

    /// <summary>The lines a ladder says, with what is said of an author's module. What the resource chain and the splice say
    /// on the way is not the ladder's.</summary>
    private static readonly string[] Speakers =
        ["AlloyRenderer:", "PostChainVk:", "PostStack:", "SmaaStage:", "SsaoPassVk:", "GuiPassVk:", "ReflectedProgram:", "Unseen:", "StageResources:"];

    /// <summary>One ladder run to its end: every program offered (its modules' hashes, whether it was the last text, whether
    /// it was taken), how it ended, each fallback noted and each line said. <paramref name="name"/> names its offers where the
    /// row was recorded under another name than <see cref="OfferName"/>'s.</summary>
    private static string Climb(Func<string, byte[]?> chain, Device device, Func<ExtenderLog, Func<string, byte[], byte[], bool?, bool>, string> run,
                                string? name = null)
    {
        var offers = new List<string>();
        var notes = new List<string>();
        var said = new List<string>();
        var ear = new ExtenderLog { Tap = said.Add };
        bool Take(string label, byte[] a, byte[] b, bool? last)
        {
            bool taken = a.Length > 0 && device(offers.Count, label);
            string modules = a.Length == 0 ? "nothing" : ShaderOracle.Short(a) + (b.Length == 0 ? "" : " " + ShaderOracle.Short(b));
            offers.Add($"{label}: {modules}{(last == true ? ", last" : "")}{(taken ? "" : ", refused")}");
            return taken;
        }
        Action<string>? noted = AlloyRenderer.OnPassShaderFallback;
        Programs.ProgramsState programs = Programs.State;
        bool stub = RustHost.ShdStub;
        int smaa = SmaaStage.Level;
        ExtenderLog? bridge = RustHost.RedirectThread(ear);   // what Rust says on the way is heard where it falls between C#'s lines
        try
        {
            AlloyRenderer.OnPassShaderFallback = notes.Add;
            Programs.State = new Programs.ProgramsState();
            RustHost.ShdStub = false;
            VanillaShader.Winner.Content = r => chain(r) != null;
            RustHost.ProgTaker = o => Take(name ?? OfferName(o), o.Vs, o.Fs, o.Last) ? (byte)0 : (byte)1;
            string end = Under(chain, () => run(ear, Take), out _);
            return $"{string.Join("; ", offers)} | {end} | noted {(notes.Count == 0 ? "nothing" : DispatchName(string.Join(", ", notes)))} | "
                 + DispatchName(string.Join(" / ", said.Where(l => l.Contains("SPIR-V", StringComparison.Ordinal) || Speakers.Any(s => l.StartsWith(s, StringComparison.Ordinal)))));
        }
        finally
        {
            RustHost.RedirectThread(bridge);
            RustHost.ProgTaker = null;
            VanillaShader.Winner.Content = null;
            Programs.State = programs;
            RustHost.ShdStub = stub;
            AlloyRenderer.OnPassShaderFallback = noted;
            SmaaStage.Level = smaa;
        }
    }

    /// <summary>What the table calls an offer: the visibility pass's by the name its rows were recorded under, a world program
    /// by its two texts.</summary>
    private static string OfferName(ProgOffer o) => o.Pass switch { RustHost.PassSsao => "ssao", RustHost.PassDeferred => "dispatch",
                                                                    RustHost.PassPrograms => $"{ShaderOracle.Short(o.VsText)} {ShaderOracle.Short(o.FsText)}", _ => $"{o.Label} in {o.Pass}.{o.Slot}" };

    /// <summary>The table's name for the dispatch it records by itself, whichever variant of the walk stands for it.</summary>
    private static string DispatchName(string s)
        => s.Replace("vk deferred walk", "shader oracle dispatch", StringComparison.Ordinal).Replace("vk deferred film", "shader oracle dispatch", StringComparison.Ordinal);

    /// <summary>The names the ladder rows leave out, for they were recorded under one name a kind of program: turns red when a load
    /// offers a program under another program's name, or counts its lost override under one. Oracle: the names the C# loaders
    /// gave them before Rust did.</summary>
    internal static void OfferNames(Checker check)
    {
        string walk = DeferredLights.ShdCs, sky = AlloyRenderer.ShdFullbrightFs;
        foreach ((byte pass, uint slot, string file, string name) in new (byte, uint, string, string)[]
        {
            (RustHost.PassDeferred, RustHost.DefSlotShadow, DeferredShadows.ShdCs, "vk deferred shadow record"),
            (RustHost.PassDeferred, RustHost.DefSlotWalk, walk, "vk deferred walk"),
            (RustHost.PassDeferred, RustHost.DefSlotFilm, walk, "vk deferred film"),
            (RustHost.PassDeferred, RustHost.DefSlotDebt, MoverDebt.ShdCs, "vk mover debt"),
            (RustHost.PassDeferred, RustHost.DefSlotInLoop, walk, "vk deferred in-loop taps"),
            (RustHost.PassDeferred, RustHost.DefSlotWave, walk, "vk deferred walk with wave lockstep"),
            (RustHost.PassDeferred, RustHost.DefSlotWaveFilm, walk, "vk deferred film with wave lockstep"),
            (RustHost.PassDeferred, RustHost.DefSlotKind, walk, "vk deferred walk for skin and strands"),
            (RustHost.PassDeferred, RustHost.DefSlotKindWave, walk, "vk deferred walk for skin and strands with wave lockstep"),
            (RustHost.PassSsao, SsaoPassVk.SlotVisibility, SsaoPass.ShdSsaoFs, "vk SSAO visibility"),
            (RustHost.PassSsao, SsaoPassVk.SlotBlur, SsaoPass.ShdSsaoBlurFs, "vk SSAO blur"),
            (RustHost.PassPrograms, (uint)ProgId.SkyDome, sky, "SkyDome"),
        })
        {
            var offered = new List<string>();
            string noted = "";
            Climb(Chain((file, Bad(ShaderStages.Source(file)))), Takes, (_, _) =>
            {
                Func<ProgOffer, byte> device = RustHost.ProgTaker!;
                RustHost.ProgTaker = o => { offered.Add(o.Label); return device(o); };
                AlloyRenderer.OnPassShaderFallback = n => noted += n;
                if (pass == RustHost.PassPrograms) AlloyRenderer.ShaderOracleBuild((ProgId)slot, allowEmbeddedFallback: true);
                else SlotPrograms.Dispatch(null, pass, slot);
                return Handed;
            });
            check.Expect(offered is [var one] && one == name && noted == name,
                $"{name}, its override broken, is offered as \"{string.Join("\", \"", offered)}\" and noted as \"{noted}\"");
        }
        int level = SmaaStage.Level;
        Climb(Chain(), Takes, (_, _) => { SmaaStage.LoadVk(null, RustHost.StackSmaaWeight + 2); level = SmaaStage.Level; return Handed; });
        check.Expect(level == 2, $"loading SMAA's weight pass at its second preset leaves the blend stage at {level}");
    }

    private const string Broken = "#error oracle\n";

    /// <summary>How a load that answers nothing ends.</summary>
    private const string Handed = "handed over";

    /// <summary>The shipped stage compiled another way, so its module is not the shipped one's, and the shipped stage with a
    /// line no compiler takes.</summary>
    private static byte[] Fine(string src) => Utf8(src + "\n" + ProgramChecks.ExactPragma + "\n");
    private static byte[] Bad(string src) => Utf8(ShaderStages.AfterVersion(src, Broken));

    /// <summary>The resource chain holding <paramref name="files"/> alone.</summary>
    private static Func<string, byte[]?> Chain(params (string Resref, byte[] Bytes)[] files)
        => r => Array.Find(files, f => f.Resref == r).Bytes;

    private static IEnumerable<(string, string)> Ladders()
        => WorldLadder().Concat(StackLadder()).Concat(PostLadder()).Concat(OtherLadders());

    /// <summary>A world program: its text, then the text with a server's target shape stubbed, then the shipped one.</summary>
    private static IEnumerable<(string, string)> WorldLadder()
    {
        string sky = AlloyRenderer.ShdFullbrightFs, lit = AlloyRenderer.ShdLitFs;
        (string, byte[]) fine = (sky, Fine(ShaderStages.Source(sky))), bad = (sky, Bad(ShaderStages.Source(sky)));
        (string, byte[]) target = (TargetOverride.Resref, Utf8("void ApplyTargetGroundHighlighting(inout vec4 FragmentColor) { FragmentColor.rgb = oracle; }\n"));
        (string, byte[]) litFine = (lit, Fine(ShaderStages.Source(lit))), litBad = (lit, Bad(ShaderStages.Source(lit)));
        foreach ((string name, ProgId id, Func<string, byte[]?> chain, Device device, bool fallback) in new (string, ProgId, Func<string, byte[]?>, Device, bool)[]
        {
            ("nothing overridden", ProgId.SkyDome, Chain(), Takes, true),
            ("nothing overridden, the device refuses", ProgId.SkyDome, Chain(), Refuses, true),
            ("a good override", ProgId.SkyDome, Chain(fine), Takes, true),
            ("a good override, the device refuses it", ProgId.SkyDome, Chain(fine), RefusesFirst, true),
            ("an override that does not compile", ProgId.SkyDome, Chain(bad), Takes, true),
            ("an override that does not compile, the device refuses the rest", ProgId.SkyDome, Chain(bad), Refuses, true),
            ("an override that does not compile, no fallback asked", ProgId.SkyDome, Chain(bad), Takes, false),
            ("a target shape that does not compile", ProgId.Lit, Chain(target), Takes, true),
            ("a target shape that does not compile, the device refuses the stub", ProgId.Lit, Chain(target), Refuses, true),
            ("a target shape that does not compile in a good override", ProgId.Lit, Chain(target, litFine), Takes, true),
            ("a target shape and an override that do not compile", ProgId.Lit, Chain(target, litBad), Takes, true),
        })
            yield return ($"ladder {id}, {name}", Climb(chain, device, (_, _) =>
            {
                string? drew = AlloyRenderer.ShaderOracleBuild(id, fallback);
                return $"{drew ?? "nothing"} draws{(RustHost.ShdStub ? ", the stub stays" : "")}";
            }));
    }

    /// <summary>The post stack's stages, the hosted chain among them: its native stage, then the chain, then neither.</summary>
    private static IEnumerable<(string, string)> StackLadder()
    {
        string sharp = PostStack.ShdSharpenFs, src = ShaderStages.Source(sharp), post = PostChain.ShdPostVs;
        (string, byte[]) fine = (sharp, Fine(src)), bad = (sharp, Bad(src));
        foreach ((string name, Func<string, byte[]?> chain, Device device) in new (string, Func<string, byte[]?>, Device)[]
        {
            ("nothing overridden", Chain(), Takes),
            ("nothing overridden, the device refuses", Chain(), Refuses),
            ("a good override", Chain(fine), Takes),
            ("a good override, the device refuses it", Chain(fine), RefusesFirst),
            ("an override that does not compile", Chain(bad), Takes),
            ("an override that does not compile, the device refuses the rest", Chain(bad), Refuses),
            ("a vertex override that does not compile", Chain((post, Bad(ShaderStages.Source(post)))), Takes),
            ("an override that drops its source", Chain((sharp, Utf8(ShaderStages.Version + "out vec4 frag;\nvoid main() { frag = vec4(1.0); }\n"))), Takes),
        })
            yield return ($"ladder stack sharpen, {name}", Climb(chain, device, (log, _) => PostStack.OracleBuild("sharpen", log)));
        yield return ("ladder stack sharpen+vibrance", Climb(Chain(), Takes, (_, _) => PostStack.OracleSharpVib()));
        yield return ("ladder stack sharpen+vibrance, the device refuses", Climb(Chain(), Refuses, (_, _) => PostStack.OracleSharpVib()));
        yield return ("ladder stack sharpen+vibrance, one overridden", Climb(Chain(fine), Takes, (_, _) => PostStack.OracleSharpVib()));

        string host = FbPostStage.ShdFs, native = StageResources.Prefix + FbPostStage.ChainStage;
        (string, byte[]) chainFs = (FbPostStage.ChainStage, Utf8(ShaderOracleContent.ChainFs)), inc = ("inc_oracle", Utf8(ShaderOracleContent.ChainInc)),
                         nat = (native, Utf8(ShaderOracleContent.NativeFs)), natBad = (native, Utf8(ShaderOracleContent.NativeFs + Broken)),
                         chainBad = (FbPostStage.ChainStage, Utf8(ShaderOracleContent.ChainFs + Broken)), hostBad = (host, Bad(ShaderStages.Source(host)));
        foreach ((string name, Func<string, byte[]?> chain, Device device) in new (string, Func<string, byte[]?>, Device)[]
        {
            ("no chain to host", Chain(), Takes),
            ("a chain", Chain(chainFs, inc), Takes),
            ("a chain, the device refuses", Chain(chainFs, inc), Refuses),
            ("a chain that does not compile", Chain(chainBad, inc), Takes),
            ("a chain under a host override that does not compile", Chain(chainFs, inc, hostBad), Takes),
            ("a native stage", Chain(chainFs, inc, nat), Takes),
            ("a native stage the device refuses", Chain(chainFs, inc, nat), RefusesFirst),
            ("a native stage that does not compile", Chain(chainFs, inc, natBad), Takes),
            ("a native stage and a chain that do not compile", Chain(chainBad, inc, natBad), Takes),
        })
        {
            string row;
            try
            {
                StageResources.Forget();
                row = Climb(chain, device, (log, _) => PostStack.OracleBuild("fbpost", log));
            }
            finally { FbPostStage.Forget(); StageResources.Forget(); }
            yield return ($"ladder stack fbpost, {name}", row);
        }
    }

    /// <summary>The resolve, both blooms and SMAA.</summary>
    private static IEnumerable<(string, string)> PostLadder()
    {
        foreach ((string what, string resref, Func<ExtenderLog, string> load) in new (string, string, Func<ExtenderLog, string>)[]
        {
            ("resolve", PostChain.ShdResolveFs, _ => { SlotPrograms.Load(null, RustHost.PassResolve, 0); return Handed; }),
            ("bloom downsample", PostChain.ShdBloomDownFs, _ => { SlotPrograms.Load(null, RustHost.PassBloom, RustHost.BloomSlotDown); return Handed; }),
            ("bloom upsample", PostChain.ShdBloomUpFs, _ => { SlotPrograms.Load(null, RustHost.PassBloom, RustHost.BloomSlotUp); return Handed; }),
            ("smaa edges", SmaaStage.ShdEdgeFs, _ => SmaaStage.LoadVk(null, RustHost.StackSmaaEdge) ? "ready" : "refused"),
            ("smaa weights", SmaaStage.ShdWeightFs, _ => SmaaStage.LoadVk(null, RustHost.StackSmaaWeight) ? "ready" : "refused"),
        })
            foreach ((string, string) row in Rungs(what, resref, load)) yield return row;

        string cs = PostChain.ShdBloomCs, src = ShaderStages.Source(cs);
        foreach ((string name, Func<string, byte[]?> chain, Device device, Format fmt) in new (string, Func<string, byte[]?>, Device, Format)[]
        {
            ("nothing overridden", Chain(), Takes, PackedColour.Packed),
            ("nothing overridden, the device refuses", Chain(), Refuses, PackedColour.Packed),
            ("a good override", Chain((cs, Fine(src))), Takes, PackedColour.Packed),
            ("a good override, the device refuses it", Chain((cs, Fine(src))), RefusesFirst, PackedColour.Packed),
            ("an override that does not compile", Chain((cs, Bad(src))), Takes, PackedColour.Packed),
            ("an override that names no group", Chain((cs, Fine(src.Replace("CX_BLOOM_GROUP", "CX_ORACLE_GROUP", StringComparison.Ordinal)))), Takes, PackedColour.Packed),
            ("an override that names no packed levels", Chain((cs, Fine(src.Replace("CX_BLOOM_PACKED", "CX_ORACLE_PACKED", StringComparison.Ordinal)))), Takes, PackedColour.Packed),
            ("an override that names no packed levels, wide", Chain((cs, Fine(src.Replace("CX_BLOOM_PACKED", "CX_ORACLE_PACKED", StringComparison.Ordinal)))), Takes, PackedColour.Wide),
        })
            yield return ($"ladder bloom compute, {name}", Climb(chain, device, (log, _) => { SlotPrograms.Dispatch(null, RustHost.PassBloom, RustHost.BloomSlotChain, PostChainVk.BloomAt(fmt, 8)); return Handed; }));
    }

    /// <summary>One overridable slot: shipped, overridden, and both ways an override is lost.</summary>
    private static IEnumerable<(string, string)> Rungs(string what, string resref, Func<ExtenderLog, string> load)
    {
        string source = ShaderStages.Source(resref);
        foreach ((string name, Func<string, byte[]?> chain, Device device) in new (string, Func<string, byte[]?>, Device)[]
        {
            ("nothing overridden, the device refuses", Chain(), Refuses),
            ("a good override", Chain((resref, Fine(source))), Takes),
            ("a good override, the device refuses it", Chain((resref, Fine(source))), RefusesFirst),
            ("an override that does not compile", Chain((resref, Bad(source))), Takes),
            ("an override that does not compile, the device refuses the rest", Chain((resref, Bad(source))), Refuses),
        })
            yield return ($"ladder {what}, {name}", Climb(chain, device, (log, _) => load(log)));
    }

    /// <summary>The ladders of the reflections' downsampler, SSAO, the overridable dispatches and the GUI's programs.</summary>
    private static IEnumerable<(string, string)> OtherLadders()
    {
        foreach ((string, string) row in Rungs("spd", AlloyRenderer.SpdCs, _ => { SlotPrograms.Dispatch(null, RustHost.PassSsr, RustHost.SsrSlotMip); return Handed; })) yield return row;
        string cs = DeferredLights.ShdCs;
        foreach ((string name, Func<string, byte[]?> chain, Device device) in new (string, Func<string, byte[]?>, Device)[]
        {
            ("nothing overridden, the device refuses", Chain(), Refuses),
            ("a good override", Chain((cs, Fine(ShaderStages.Source(cs)))), Takes),
            ("a good override, the device refuses it", Chain((cs, Fine(ShaderStages.Source(cs)))), RefusesFirst),
            ("an override that does not compile", Chain((cs, Bad(ShaderStages.Source(cs)))), Takes),
        })
        {
            yield return ($"ladder dispatch, {name}", Climb(chain, device, (_, _) => DispatchRun(RustHost.DefSlotWalk)));
        }
        string ssao = SsaoPass.ShdSsaoFs;
        foreach ((string name, Func<string, byte[]?> chain, Device device) in new (string, Func<string, byte[]?>, Device)[]
        {
            ("nothing overridden, the device refuses", Chain(), Refuses),
            ("a good override", Chain((ssao, Fine(ShaderStages.Source(ssao)))), Takes),
            ("a good override, the device refuses it", Chain((ssao, Fine(ShaderStages.Source(ssao)))), RefusesFirst),
            ("an override that does not compile", Chain((ssao, Bad(ShaderStages.Source(ssao)))), Takes),
        })
            yield return ($"ladder ssao, {name}", Climb(chain, device, SsaoRun));
        string lib = Library(ShaderSource.Get("cx_gui_f.glsl"), out string libText);
        foreach ((string name, Func<string, byte[]?> chain, Device device) in new (string, Func<string, byte[]?>, Device)[]
        {
            ("nothing overridden, the device refuses", Chain(), Refuses),
            ("a library that does not compile", Chain((lib, Utf8(Broken + libText))), Takes),
            ("a library that does not compile, the device refuses the rest", Chain((lib, Utf8(Broken + libText))), Refuses),
        })
            yield return ($"ladder gui program, {name}", Climb(chain, device, (_, _) =>
            {
                uint rc = SlotPrograms.Load(null, RustHost.PassGui, RustHost.GuiProgGui, RustHost.ProgPlain, null, out bool fell, out _);
                return $"{(rc == 0 ? "loaded" : "refused")}{(fell ? ", fell back" : "")}";
            }));
    }

    /// <summary>The deferred walk, or its film under a define, loaded into the device that stands in, and whose text it was: an
    /// override's offer is never the last.</summary>
    private static string DispatchRun(byte slot)
    {
        Func<ProgOffer, byte>? device = RustHost.ProgTaker;
        bool last = false;
        RustHost.ProgTaker = o => { last = o.Last; return device!(o); };
        ProgLoaded p = SlotPrograms.Dispatch(null, RustHost.PassDeferred, slot);
        return p.Code != 0 ? "nothing runs" : $"{(last ? "the embedded stage" : "the override")}{(p.External ? ", external" : "")} runs";
    }

    private static string SsaoRun(ExtenderLog log, Func<string, byte[], byte[], bool?, bool> take)
        => SlotPrograms.Dispatch(null, RustHost.PassSsao, SsaoPassVk.SlotVisibility).Code == 0 ? "taken" : "refused";

    /// <summary>A content author's SPIR-V with the setting on, through the stages that take one: accepted, refused by the
    /// validator, refused by the device, and offered to a variant whose define it could not have been built with.</summary>
    private static IEnumerable<(string, string)> AuthoredModules()
    {
        const string Fs = "#version 460\nlayout(location = 0) out vec4 o;\nvoid main() { o = vec4(0.25); }\n",
                     FsBound = "#version 460\nlayout(binding = 90) uniform sampler2D s;\nlayout(location = 0) out vec4 o;\nvoid main() { o = texture(s, vec2(0.5)); }\n",
                     Cs = "#version 460\nlayout(local_size_x = 1) in;\nvoid main() { }\n";
        byte[] Module(string glsl, ShaderStage kind) => VulkanToolchain.Compile(glsl, "oracle.probe", kind, out _) ?? [];
        byte[] fs = Module(Fs, ShaderStage.Fragment), bound = Module(FsBound, ShaderStage.Fragment), cs = Module(Cs, ShaderStage.Compute);
        string ssao = SsaoPass.ShdSsaoFs, dispatch = DeferredLights.ShdCs;
        bool boot = Renderer.Spirv.Boot;
        try
        {
            foreach (bool on in (bool[])[true, false])
            {
                Renderer.Spirv.Boot = on;
                string gate = on ? "gate on" : "gate off";
                yield return ($"authored module, {gate}, ssao", Climb(Chain((ssao, fs)), Takes, SsaoRun));
                yield return ($"authored module, {gate}, dispatch", Climb(Chain((dispatch, cs)), Takes, (_, _) => DispatchRun(RustHost.DefSlotWalk)));
            }
            Renderer.Spirv.Boot = true;
            yield return ("authored module, ssao, the device refuses it", Climb(Chain((ssao, fs)), Refuses, SsaoRun));
            yield return ("authored module, ssao, of another stage", Climb(Chain((ssao, cs)), Takes, SsaoRun));
            yield return ("authored module, ssao, of a binding the host lacks", Climb(Chain((ssao, bound)), Takes, SsaoRun));
            yield return ("authored module, dispatch with a define", Climb(Chain((dispatch, cs)), Takes, (_, _) => DispatchRun(RustHost.DefSlotFilm)));
            yield return ("authored module, world program", Climb(Chain((AlloyRenderer.ShdFullbrightFs, fs)), Takes, (_, _)
                => (AlloyRenderer.ShaderOracleBuild(ProgId.SkyDome, true) ?? "nothing") + " draws", "SkyDome"));
        }
        finally { Renderer.Spirv.Boot = boot; }
    }

    /// <summary>A server's silhouette look: its declarations, then the file compiled on its own before the lit stage carries it.</summary>
    private static IEnumerable<(string, string)> Looks()
    {
        string stock = ShaderSource.Get(Unseen.LookRef + ".glsl"), own = stock.Replace("vec3(0.012)", "vec3(0.5)", StringComparison.Ordinal);
        foreach ((string name, string? file, bool up) in new (string, string?, bool)[]
        {
            ("none in the chain", null, true),
            ("the chain not up yet", own, false),
            ("a good look", own, true),
            ("a good look with declarations", "#pragma cx_silhouette opacity 40\n#pragma cx_silhouette glow\n" + own, true),
            ("a look that does not compile", own + "float CxOracle() { return oracle; }\n", true),
            ("a look without its function", "const vec3 CX_ORACLE = vec3(1.0);\n", true),
            ("a declaration past its range", "#pragma cx_silhouette opacity 140\n" + own, true),
            ("a declaration nothing knows", "#pragma cx_silhouette shine\n" + own, true),
            ("an empty look", "", true),
        })
            yield return ($"look {name}", Climb(Chain(), Takes, (log, _) => Unseen.OracleLook(file, up, log)));
    }
}
