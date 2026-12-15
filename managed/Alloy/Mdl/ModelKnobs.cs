using CX.Framework;

namespace CX.Alloy.Mdl;

/// <summary>The model cache's knobs (ADR 0025): the resident-set budget and the live comparison against the
/// engine's own animation tables. One declaration each -- the settings row, the <c>cx.cfg</c> key and
/// <c>/models &lt;knob&gt; &lt;value&gt;</c> are three views of it.</summary>
internal static class ModelKnobs
{
    internal static readonly KnobGroup G;

    /// <summary>MiB of parsed models CX keeps after the last object has let them go.</summary>
    internal static readonly Knob<int> Budget;
    /// <summary>Parse every model the area message names, ahead of whatever asks for it.</summary>
    internal static readonly Knob<bool> Prefetch;
    /// <summary>Compare CX's resolved animation set against the engine's, per model, and report PASS/FAIL.</summary>
    internal static readonly Knob<bool> Verify;
    /// <summary>Dump every loaded ASCII model from Alloy's cache to the <c>MODELCOMPILER</c> folder.</summary>
    internal static readonly KnobButton CompileAscii;
    /// <summary>Dump every loaded model (ASCII and binary) from Alloy's cache to the <c>MODELCOMPILER</c> folder.</summary>
    internal static readonly KnobButton CompileAll;
    /// <summary>Compile every ASCII model visible to the engine's resource manager to the <c>MODELCOMPILER</c> folder.</summary>
    internal static readonly KnobButton CompileAllAscii;
    /// <summary>Compile every model (ASCII and binary) visible to the engine's resource manager to the <c>MODELCOMPILER</c> folder.</summary>
    internal static readonly KnobButton CompileAllVisible;

    private sealed class ActionHooks { public Action? OnCompileAscii, OnCompileAll, OnCompileAllAscii, OnCompileAllVisible; }
    private static readonly ActionHooks _actions = new();

    internal static void WireCompileActions(Action? onAscii, Action? onAll, Action? onAllAscii, Action? onAllVisible)
    {
        _actions.OnCompileAscii = onAscii;
        _actions.OnCompileAll = onAll;
        _actions.OnCompileAllAscii = onAllAscii;
        _actions.OnCompileAllVisible = onAllVisible;
    }

    static ModelKnobs()
    {
        G = KnobGroup.Declare("models", "Graphics", "Model cache", alloyOnly: true);
        G.Status = Describe;

        Budget = G.Slider("budget", "Keep unused models (MiB)", 0, 2048, 32, 512, " MiB", Tier.ChatOnly,
            help: "Parsed models stay in memory after the last thing using them is gone, so walking back into "
                + "an area -- or into a second area built from the same tileset -- costs no re-parse. This is "
                + "how much memory that is allowed to hold. 0 frees each model the moment nothing uses it, "
                + "which makes every return trip a fresh read.");

        Prefetch = G.Toggle("prefetch", "Parse models ahead of the area load", true, Tier.ChatOnly,
            help: "CX parses an area's tile and placeable models on its own workers as the area message "
                + "arrives, so whatever asks for one later gets it without waiting. /models reports the hit "
                + "count, the mesh-to-placement share and the wait time.");

        Verify = G.Toggle("verify", "Compare animation sets with the engine", false, Tier.ChatOnly,
            help: "Diagnostic: for every model the engine also has loaded, walk its supermodel chain the "
                + "engine's way and check that CX resolved the same animation set. Reports PASS/FAIL counts "
                + "to cx.log. Costs a walk per model per area, so it is off unless you are chasing one.");

        CompileAscii = G.Button("compileascii", "Compile loaded ASCII models",
            static () => _actions.OnCompileAscii?.Invoke(), Tier.ChatOnly,
            help: "Serialize every ASCII model currently resident in Alloy's model cache into NWN binary .mdl "
                + "format in the game's modelcompiler folder (same as ##compileloadedasciimodels).");

        CompileAll = G.Button("compileall", "Compile all loaded models",
            static () => _actions.OnCompileAll?.Invoke(), Tier.ChatOnly,
            help: "Serialize every model currently resident in Alloy's model cache into NWN binary .mdl "
                + "format in the game's modelcompiler folder (same as ##compileloadedmodels).");

        CompileAllAscii = G.Button("compileallascii", "Compile all visible ASCII models",
            static () => _actions.OnCompileAllAscii?.Invoke(), Tier.ChatOnly,
            help: "Enumerate every .mdl visible to the engine (BIF, HAK, Override, Workshop, Development, NWSync) "
                + "and compile all ASCII models into binary .mdl format in modelcompiler (same as ##compileallasciimodels).");

        CompileAllVisible = G.Button("compileallvisible", "Compile all visible models",
            static () => _actions.OnCompileAllVisible?.Invoke(), Tier.ChatOnly,
            help: "Enumerate every .mdl visible to the engine (BIF, HAK, Override, Workshop, Development, NWSync) "
                + "and compile all models into binary .mdl format in modelcompiler (same as ##compileallmodels).");
    }

    private static string Describe() => ModelCache.Stats(0);
}
