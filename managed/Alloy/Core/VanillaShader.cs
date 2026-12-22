using System;
using System.Collections.Generic;
using System.Text;
using System.Text.RegularExpressions;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The VANILLA BRIDGE: an Alloy stage can name a CONTENT <c>.shd</c> and get the engine's own text
/// spliced into it at compile time, so shading a content repo has already customised is not re-implemented
/// here. <c>cx_core::alloy::shader::splice</c> does the splicing; what stays here is what only C# can answer: the
/// engine's reads and whose copy of a file wins, both on the game's thread.</summary>
internal static class VanillaShader
{
    /// <summary>The arming decision (ADR 0013 bucket 2 -- a capability gate, not a look), read once.
    /// <c>alloy.vanillabridge=0</c> in <c>cx.cfg</c> compiles every stage from its fallback stubs and asks the
    /// engine for nothing. It exists because reading a resource the engine owns is engine surgery, and a kill
    /// switch that needs no rebuild is what a player-facing failure wants.</summary>
    private static readonly bool _armed = Renderer.VanillaBridge.Boot;

    /// <summary>The content gate alone (a Restart knob). <c>alloy.hostfs=0</c> in <c>cx.cfg</c> compiles every content
    /// region from its stub while the plain splices stay, so every content pair draws the plain lit path -- the A/B for
    /// "a content stage looks wrong" against "Alloy's own shading looks wrong".</summary>
    private static readonly bool _hostArmed = Renderer.HostFs.Boot;

    /// <summary>The WHOLE-STAGE marker. Where a content region runs a stage as a material's body, this runs the
    /// stage ENTIRE: its <c>main()</c> is renamed <see cref="MainEntry"/> and the enclosing Alloy
    /// stage's own <c>main</c> calls it. For a part whose look IS its fragment shader, like the sky. Its
    /// <c>inc_standard</c> stand-in differs: a whole stage owes its own texel multiply and colour revert.</summary>
    internal const string Main = "// $VANILLA-MAIN ";

    /// <summary>The name a <see cref="Main"/> region's <c>main()</c> is renamed to, and the one the enclosing
    /// stage calls. Fixed rather than per-resref because a stage hosts exactly one whole content stage -- it has
    /// one <c>main</c> to stand in for.</summary>
    internal const string MainEntry = "CxVanMain";

    /// <summary>The output a <see cref="Main"/> region's <c>gl_FragColor</c> and <c>gl_FragData[0]</c> become: a global
    /// only the enclosing stage declares, so a content local or parameter named <c>FragmentColor</c> cannot take the write.</summary>
    internal const string MainOut = "CxVanOut";

    /// <summary>Does stage prefix <paramref name="ahead"/> declare <see cref="MainOut"/>?</summary>
    internal static bool HasMainOut(string ahead) => RustHost.P17AcHasMainOut(ahead);

    /// <summary>The CONTENT marker. The region names a content pair's fragment half, then its vertex half, which Alloy
    /// runs through <see cref="ContentStage"/>'s translation in a program of the pair's own (<see cref="ContentPrograms"/>);
    /// its stub is the dispatcher that hosts nothing. Spliced here, not beside, so the stage's includes share this
    /// compilation unit's visited list with the hook region.</summary>
    internal const string ContentMark = "// $VANILLA-CONTENT ";

    /// <summary>...and its VERTEX twin, in the lit vertex stage: the region names the pair's vertex half, then its fragment
    /// half, and its stub is the vertex host that hosts nothing.</summary>
    internal const string ContentVsMark = "// $VANILLA-CONTENT-VS ";

    /// <summary>Whole-stage sky regions: fragment inside <c>cx_sky_fs</c>, vertex inside <c>cx_ownlit_vs</c>. Both halves
    /// name their own stage then their partner.</summary>
    internal const string SkyMark = "// $VANILLA-SKY ";
    internal const string SkyVsMark = "// $VANILLA-SKY-VS ";

    /// <summary>The OVERRIDE marker: a region the stage's stub owns unless CONTENT replaced the resref (a hak, the
    /// module, NWSync, the override folder). The game's own copy keeps the stub, which is Alloy's better take on it;
    /// a content copy is spliced and then adapted (<see cref="TargetOverride"/>). Either way the resref is included.</summary>
    internal const string Override = "// $VANILLA-OVERRIDE ";

    /// <summary><paramref name="src"/> with every marked region replaced by the text of the resref its marker names, a miss
    /// leaving the stub; <paramref name="src"/> itself when nothing changed. <paramref name="host"/> false leaves every
    /// content region at its stub while the plain regions still splice. Off the game's thread every region keeps its stub.</summary>
    internal static string Splice(string src, ExtenderLog? log, string what, bool fromContent = true, bool host = true)
        => Splice(src, log, what, out _, fromContent, host);

    /// <summary><see cref="Splice(string, ExtenderLog?, string, bool, bool)"/>, and whether any spliced file came from
    /// content (outside the game's key tables).</summary>
    internal static string Splice(string src, ExtenderLog? log, string what, out bool anyContent, bool fromContent = true, bool host = true)
        => RustHost.ShdFinish(src, what, quiet: log == null, fromContent, host, tokens: false, out anyContent) ?? src;

    /// <summary>A stage's compile-time text: every region spliced, then the sizing tokens expanded.</summary>
    internal static string Finish(string src, ExtenderLog? log, string what, bool host = true)
        => RustHost.ShdFinish(src, what, quiet: log == null, fromContent: true, host, tokens: true, out _) ?? src;

    /// <summary>Is the winning copy of <paramref name="resref"/><c>.shd</c> CONTENT's -- a hak's, the module's,
    /// NWSync's or a loose file's -- rather than the game's own key-table copy?</summary>
    internal static bool FromContent(string resref)
        => Winner.Content?.Invoke(resref) ?? ResLocate.WinningKind(resref, ShaderResource.ResTypeShd) is not (0 or TexLoadRead.KindBif);

    /// <summary>Whose copy of a file wins.</summary>
    internal sealed class WinnerState
    {
        /// <summary>Self-check seam: answers <see cref="FromContent"/> where no game files do; null in the client.</summary>
        public Func<string, bool>? Content;
    }

    internal static readonly WinnerState Winner = new();

    /// <summary>Content text <paramref name="text"/> reading GL's window depth, as the engine gives it: the world's depth is
    /// reversed, so each <c>texFBDepth</c> read goes through <c>cx_envblk</c>'s <c>CxGlDepth</c> family and a
    /// fragment's own <c>gl_FragCoord.z</c> becomes <see cref="VkGlsl.GlFragZ"/>, which the program's translation resolves.</summary>
    internal static string GlDepth(string text) => RustHost.P17AcGlDepth(text);

    internal static readonly Regex OwnDefine = new(@"(?m)^[ \t]*#[ \t]*define[ \t]+(\w+)", RegexOptions.Compiled);

    /// <summary>The engine's PLT scheme feed, which it hands a custom shader as <c>uniform float
    /// PLTscheme[15]</c> -- one normalised master-palette row per layer, set per MATERIAL BIND. Alloy draws a
    /// multidraw batch, so there is no per-draw uniform to set: the same numbers come out of the per-record
    /// row block as a function, so the declaration goes and every index becomes that call.</summary>
    internal static readonly Regex PltSchemeDecl =
        new(@"(?m)^[ \t]*uniform\b[^;\n]*\bPLTscheme\b[^;\n]*;[^\n]*\n?", RegexOptions.Compiled);

    /// <summary>A content fragment stage rewritten to run WHOLE as a function of an Alloy stage -- the
    /// <see cref="Main"/> marker's body: the includes resolved, <c>main</c> renamed, its output redirected to
    /// <see cref="MainOut"/>. <paramref name="env"/> is the enclosing stage's text AHEAD of the region, so the declaration
    /// strip drops what THAT stage supplies as a macro. Null, logged, for a stage with no <c>main()</c>.</summary>
    internal static string? MainText(string stock, string resref, string env) => RustHost.ShdMainText(stock, resref, env);

    /// <summary>What the chain says beside an answer's bytes about the bridge: whether it is on, whether content regions
    /// are translated, whether override regions keep their stub.</summary>
    internal static uint Says => (_armed ? RustHost.ShdSaysBridge : 0) | (_hostArmed ? RustHost.ShdSaysHost : 0)
                               | (Programs.State.OverrideStub ? RustHost.ShdSaysStub : 0);

    /// <summary>The bytes of a stock <c>.shd</c> read past the engine's own memory of it, and what stands in the way of
    /// asking the engine when there are none.</summary>
    internal static uint ReadFresh(string resref, ExtenderLog? log, out byte[]? bytes)
    {
        bytes = ShaderResource.TryReadFreshLoose(resref, ShaderResource.ResTypeShd, out bool foundOnDisk, log);
        return bytes == null && foundOnDisk ? RustHost.ShdSaysOnDisk : HasEngineReader ? 0 : RustHost.ShdSaysNoEngine;
    }

    private static unsafe bool HasEngineReader => EngineFn.AurResGet != null && EngineFn.AurResGetData != null && EngineFn.AurResFree != null;

    /// <summary>The bytes of a stock <c>.shd</c> read through the engine's own entry points. Not
    /// <see cref="ShaderResource.Override"/>: that makes a bare <c>CRes</c> where none exists, and the engine reads a
    /// <c>.shd</c> back as a typed <c>CResSHD</c>, storing a back-pointer 8 bytes before the data -- a bare one kills the
    /// client.</summary>
    internal static byte[]? ReadEngine(string resref) => ResLocate.EngineRead(resref, ".shd");

    /// <summary>A content region's body, translated by <see cref="CX.Alloy.ContentStage"/>; null when the stage is refused.</summary>
    internal static string? Region(bool sky, bool fragment, string vs, string fs, string what, List<string> seen, string ahead, bool quiet)
    {
        ExtenderLog? log = quiet ? null : RustHost.BridgeLog;
        return sky ? CX.Alloy.ContentStage.SkyRegion(fragment, vs, fs, log, what, seen, ahead)
                   : CX.Alloy.ContentStage.Region(fragment, vs, fs, log, what, seen, ahead);
    }

    /// <summary>The resource chain's text for <paramref name="resref"/><c>.shd</c>, or null -- also when the bridge is
    /// disarmed, which then asks the engine for nothing. CX's own content stages, the sky engine (<c>cx_skyengine</c>)
    /// and its libraries (<c>cx_se_*</c>), answer from the embedded text on a client that has not armed the bridge, and a
    /// content <c>.shd</c> of the same name still overrides one (ADR-0024). The reader a content stage's translation
    /// resolves through.</summary>
    internal static string? ChainText(string resref) => RustHost.ShdChainText(resref);

    /// <summary>Can the resource chain answer for this resref, and is the bridge armed to ask? A
    /// caller whose fallback stub is not a usable picture asks BEFORE building, and refuses instead of
    /// linking a program that draws the stub -- the sky, whose stub is a black dome. Cold, and it reads the
    /// file a second time at the splice; a program builds once per module.</summary>
    internal static bool InChain(string resref) => ChainText(resref) != null;

    /// <summary>Does this source carry a marked region at all? The question a failed compile asks before it
    /// decides whether there is a stub to retry with.</summary>
    internal static bool HasSplice(string src) => RustHost.P17AcHasSplice(src);

    /// <summary>A content stage's whole text with every include it names resolved from the resource chain --
    /// nothing supplied, nothing substituted -- for a program built the way the engine builds it. Null when the
    /// bridge is off or the chain has no such file.</summary>
    internal static string? ContentStage(string resref, ExtenderLog? log, string what)
        => RustHost.ShdContentStage(resref, what, quiet: log == null);
}
