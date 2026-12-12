using System;
using System.Collections.Concurrent;
using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Operations;

namespace CX.Analyzers;

/// <summary>CX0014: an <c>[AreaState]</c> struct stored directly as a field (bypassing <c>AreaSlot&lt;T&gt;</c>)
/// or declaring a reference-type field that zero-initialization cannot safely own.</summary>
[DiagnosticAnalyzer(LanguageNames.CSharp)]
public sealed class AreaStateConfinement : DiagnosticAnalyzer
{
    /// <summary>The rule's id, the one a build log names.</summary>
    public const string Id = "CX0014";

    private const string Marker = "AreaStateAttribute";

    private static readonly DiagnosticDescriptor RawFieldRule = new(
        Id,
        "[AreaState] field stored outside AreaSlot<T>",
        "Field '{0}' stores [AreaState] struct '{1}' directly; wrap it in AreaSlot<{1}> so area transitions reset it automatically.",
        "CX.Lifetimes",
        DiagnosticSeverity.Error,
        isEnabledByDefault: true,
        description: "Per-area state structs marked [AreaState] must be held inside AreaSlot<T> so advancing AreaClock "
            + "automatically zeroes them on every area transition without manual reset wiring.");

    private static readonly DiagnosticDescriptor RefMemberRule = new(
        Id,
        "[AreaState] struct holds a reference-type field",
        "[AreaState] struct '{0}' declares reference-type field '{1}' ({2}); keep heap buffers in the [DeviceState]/[SessionState] owner and keep only value-type counts/flags in [AreaState].",
        "CX.Lifetimes",
        DiagnosticSeverity.Error,
        isEnabledByDefault: true,
        description: "AreaSlot<T> resets per-area structs with `_value = default` on the hot path. Value-type-only "
            + "payloads guarantee zero-allocation, total resets with no stale heap state.");

    /// <inheritdoc/>
    public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics
        => ImmutableArray.Create(RawFieldRule, RefMemberRule);

    /// <inheritdoc/>
    public override void Initialize(AnalysisContext context)
    {
        context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
        context.EnableConcurrentExecution();
        context.RegisterSymbolAction(OnField, SymbolKind.Field);
    }

    private static void OnField(SymbolAnalysisContext c)
    {
        var field = (IFieldSymbol)c.Symbol;
        if (field.IsImplicitlyDeclared || field.IsConst) return;

        // 1. An [AreaState] struct itself may only declare value-type instance fields.
        if (!field.IsStatic && HasAreaState(field.ContainingType) && !field.Type.IsValueType)
        {
            Location loc = field.Locations.Length > 0 ? field.Locations[0] : Location.None;
            c.ReportDiagnostic(Diagnostic.Create(RefMemberRule, loc,
                field.ContainingType.Name, field.Name, field.Type.ToDisplayString(SymbolDisplayFormat.MinimallyQualifiedFormat)));
            return;
        }

        // 2. Any field whose type is [AreaState] must be wrapped in AreaSlot<T> (unless nested inside another [AreaState]).
        if (field.Type is INamedTypeSymbol ft && HasAreaState(ft))
        {
            if (HasAreaState(field.ContainingType)) return;
            Location loc = field.Locations.Length > 0 ? field.Locations[0] : Location.None;
            c.ReportDiagnostic(Diagnostic.Create(RawFieldRule, loc, field.Name, ft.Name));
        }
    }

    private static bool HasAreaState(INamedTypeSymbol? type)
    {
        if (type == null) return false;
        foreach (AttributeData a in type.GetAttributes())
            if (a.AttributeClass?.Name == Marker) return true;
        return false;
    }
}

/// <summary>CX0015: a parameterless static area-reset / revoke handler under <c>managed/Alloy/</c> with no caller or
/// delegate registration anywhere in the assembly. An uncalled reset method (like <c>VkFluidWaterReset</c> or
/// <c>GrassField.Forget</c> before registration) silently leaks state across area transitions.</summary>
[DiagnosticAnalyzer(LanguageNames.CSharp)]
public sealed class DeadAreaReset : DiagnosticAnalyzer
{
    /// <summary>The rule's id, the one a build log names.</summary>
    public const string Id = "CX0015";

    private static readonly DiagnosticDescriptor Rule = new(
        Id,
        "Area-reset or revoke handler has no caller",
        "Static reset handler '{0}.{1}()' is never called or registered; wire it into RenderPasses.Revoke / AreaEdge or remove it.",
        "CX.Lifetimes",
        DiagnosticSeverity.Error,
        isEnabledByDefault: true,
        description: "Uncalled area-reset methods create the illusion that a pass cleans up across area transitions "
            + "while silently leaking stale state into the next area.");

    /// <inheritdoc/>
    public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics => ImmutableArray.Create(Rule);

    /// <inheritdoc/>
    public override void Initialize(AnalysisContext context)
    {
        context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
        context.EnableConcurrentExecution();
        context.RegisterCompilationStartAction(start =>
        {
            var candidates = new ConcurrentDictionary<IMethodSymbol, Location>(SymbolEqualityComparer.Default);
            var referenced = new ConcurrentDictionary<IMethodSymbol, byte>(SymbolEqualityComparer.Default);

            start.RegisterSymbolAction(sc =>
            {
                var m = (IMethodSymbol)sc.Symbol;
                if (!IsResetCandidate(m)) return;
                Location loc = m.Locations.Length > 0 ? m.Locations[0] : Location.None;
                candidates.TryAdd(m.OriginalDefinition, loc);
            }, SymbolKind.Method);

            start.RegisterOperationAction(oc =>
            {
                if (oc.Operation is IInvocationOperation inv)
                    referenced.TryAdd(inv.TargetMethod.OriginalDefinition, 0);
                else if (oc.Operation is IMethodReferenceOperation mref)
                    referenced.TryAdd(mref.Method.OriginalDefinition, 0);
            }, OperationKind.Invocation, OperationKind.MethodReference);

            start.RegisterCompilationEndAction(end =>
            {
                foreach (var kv in candidates)
                {
                    if (referenced.ContainsKey(kv.Key)) continue;
                    end.ReportDiagnostic(Diagnostic.Create(Rule, kv.Value, kv.Key.ContainingType.Name, kv.Key.Name));
                }
            });
        });
    }

    private static bool IsResetCandidate(IMethodSymbol m)
    {
        if (!m.IsStatic || !m.ReturnsVoid || m.Parameters.Length != 0) return false;
        if (m.MethodKind != MethodKind.Ordinary || m.IsImplicitlyDeclared) return false;
        if (m.DeclaredAccessibility == Accessibility.Public) return false;
        if (!IsResetName(m.Name)) return false;

        foreach (AttributeData a in m.GetAttributes())
        {
            string? an = a.AttributeClass?.Name;
            if (an is "UnmanagedCallersOnlyAttribute" or "SelfCheckSuiteAttribute") return false;
        }

        if (m.Locations.Length == 0 || m.Locations[0].SourceTree is not { } tree) return false;
        string path = tree.FilePath.Replace('\\', '/');
        if (!path.Contains("/managed/Alloy/", StringComparison.Ordinal)) return false;
        if (path.Contains("SelfCheck", StringComparison.Ordinal)
            || path.Contains("ApprovedExamples", StringComparison.Ordinal)
            || path.Contains("Fixture", StringComparison.Ordinal)
            || path.Contains("/Golden/", StringComparison.Ordinal))
            return false;

        return true;
    }

    private static bool IsResetName(string name)
        => name.EndsWith("Revoke", StringComparison.Ordinal)
           || name.EndsWith("AreaEdge", StringComparison.Ordinal)
           || name.EndsWith("Reset", StringComparison.Ordinal);
}
