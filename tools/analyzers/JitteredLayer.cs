using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Operations;

namespace CX.Analyzers;

/// <summary>CX0012: a layer the composite takes, built by hand. A type marked <c>[ComposedLayer]</c> is built only by its
/// own factories, each of which says how the layer's jitter was undone: resolved over frames, or shifted by the jitter.</summary>
[DiagnosticAnalyzer(LanguageNames.CSharp)]
public sealed class JitteredLayer : DiagnosticAnalyzer
{
    /// <summary>The rule's id, the one a build log names.</summary>
    public const string Id = "CX0012";

    /// <summary>The marker on a layer input the composite takes.</summary>
    private const string Marker = "ComposedLayerAttribute";

    private static readonly DiagnosticDescriptor Rule = new(
        Id,
        "Composed layer built by hand",
        "'{0}' is built by hand, so the composite may take a layer still drawn with the jitter: resolve the layer over frames or shift it by the jitter, and build it with {0}.Resolved or {0}.Shifted.",
        "CX.Jitter",
        DiagnosticSeverity.Error,
        isEnabledByDefault: true,
        description: "A layer drawn on a jittered frame and laid over the frame as it is moves by the jitter every frame, "
            + "and a still view shimmers. The layer's own factories are where a pass says which of the two cures it took.");

    /// <inheritdoc/>
    public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics => ImmutableArray.Create(Rule);

    /// <inheritdoc/>
    public override void Initialize(AnalysisContext context)
    {
        context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
        context.EnableConcurrentExecution();
        context.RegisterOperationAction(OnBuild, OperationKind.ObjectCreation, OperationKind.With, OperationKind.DefaultValue);
    }

    private static void OnBuild(OperationAnalysisContext c)
    {
        if (c.Operation.Type is not INamedTypeSymbol type || !Marked(type) || Inside(c.ContainingSymbol, type)) return;
        c.ReportDiagnostic(Diagnostic.Create(Rule, c.Operation.Syntax.GetLocation(), type.Name));
    }

    /// <summary>Whether the type carries the marker.</summary>
    private static bool Marked(INamedTypeSymbol type)
    {
        foreach (AttributeData a in type.GetAttributes())
            if (a.AttributeClass?.Name == Marker) return true;
        return false;
    }

    /// <summary>Whether the code building it is one of the type's own members, its factories among them.</summary>
    private static bool Inside(ISymbol? at, INamedTypeSymbol type) => SymbolEqualityComparer.Default.Equals(at?.ContainingType, type);
}
