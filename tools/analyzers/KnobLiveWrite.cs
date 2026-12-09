using System;
using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Operations;

namespace CX.Analyzers;

/// <summary>CX0013: a direct write to <c>Knob&lt;T&gt;.V</c> in production code. Assigning <c>.V</c> skips clamping,
/// <c>Changed</c> callbacks, server-hold tracking, and <c>KnobFile.Arm()</c>, so the change works in-session and
/// vanishes on restart. Call <c>.Set(value)</c> for every user setting, or <c>.SetTransient(value)</c> when an
/// unpersisted live write (drag preview, fault stand-down, boot clamp) is intentional.</summary>
[DiagnosticAnalyzer(LanguageNames.CSharp)]
public sealed class KnobLiveWrite : DiagnosticAnalyzer
{
    /// <summary>The rule's id, the one a build log names.</summary>
    public const string Id = "CX0013";

    private static readonly DiagnosticDescriptor Rule = new(
        Id,
        "Direct write to Knob<T>.V skips persistence",
        "Writing '{0}.V' skips clamping, Changed callbacks, and cx.cfg persistence. Call .Set(value) to persist, or .SetTransient(value) when an unpersisted live write is intentional.",
        "CX.Settings",
        DiagnosticSeverity.Error,
        isEnabledByDefault: true,
        description: "Knob<T>.V is the hot-path field backing a setting. Writing it directly never arms KnobFile, so "
            + "the change is lost on restart. Use Set(value) for persisted changes, or SetTransient(value) for "
            + "intentional non-persisted writes (such as a live drag preview committed by Set on release).");

    /// <inheritdoc/>
    public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics => ImmutableArray.Create(Rule);

    /// <inheritdoc/>
    public override void Initialize(AnalysisContext context)
    {
        context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
        context.EnableConcurrentExecution();
        context.RegisterOperationAction(OnAssign, OperationKind.SimpleAssignment, OperationKind.CompoundAssignment);
    }

    private static void OnAssign(OperationAnalysisContext c)
    {
        var assign = (IAssignmentOperation)c.Operation;
        if (assign.Target is not IPropertyReferenceOperation prop || prop.Property.Name != "V") return;
        INamedTypeSymbol? owner = prop.Property.ContainingType;
        if (owner is not { Name: "Knob", Arity: 1 }) return;
        if (owner.ContainingNamespace?.ToDisplayString() != "CX.Framework") return;

        if (InsideKnobFramework(c.ContainingSymbol) || IsTestContext(c.ContainingSymbol, assign.Syntax.SyntaxTree.FilePath))
            return;

        string target = prop.Instance?.Syntax.ToString() ?? owner.Name;
        c.ReportDiagnostic(Diagnostic.Create(Rule, assign.Syntax.GetLocation(), target));
    }

    private static bool InsideKnobFramework(ISymbol? sym)
    {
        INamedTypeSymbol? type = sym as INamedTypeSymbol ?? sym?.ContainingType;
        while (type != null)
        {
            if (type.ContainingNamespace?.ToDisplayString() == "CX.Framework"
                && type.Name is "Knob" or "KnobGroup")
                return true;
            type = type.ContainingType;
        }
        return false;
    }

    private static bool IsTestContext(ISymbol? sym, string filePath)
    {
        string path = filePath.Replace('\\', '/');
        if (path.Contains("SelfCheck", StringComparison.Ordinal)
            || path.Contains("ApprovedExamples", StringComparison.Ordinal)
            || path.Contains("Fixture", StringComparison.Ordinal)
            || path.Contains("/Golden/", StringComparison.Ordinal))
            return true;

        ISymbol? cur = sym;
        while (cur != null)
        {
            if (cur is IMethodSymbol m)
            {
                if (HasSelfCheckAttr(m) || IsTestName(m.Name)) return true;
                if (m.MethodKind is MethodKind.LocalFunction or MethodKind.AnonymousFunction)
                {
                    cur = m.ContainingSymbol;
                    continue;
                }
            }
            if (cur is INamedTypeSymbol t && IsTestTypeName(t.Name)) return true;
            cur = cur.ContainingSymbol;
        }
        return false;
    }

    private static bool HasSelfCheckAttr(IMethodSymbol m)
    {
        foreach (AttributeData a in m.GetAttributes())
            if (a.AttributeClass?.Name == "SelfCheckSuiteAttribute") return true;
        return false;
    }

    private static bool IsTestName(string name)
        => name.Contains("SelfCheck", StringComparison.Ordinal)
           || name.EndsWith("ForCheck", StringComparison.Ordinal)
           || name.EndsWith("Fixture", StringComparison.Ordinal);

    private static bool IsTestTypeName(string name)
        => name.Contains("SelfCheck", StringComparison.Ordinal)
           || name.Contains("ApprovedExamples", StringComparison.Ordinal)
           || name.Contains("Fixture", StringComparison.Ordinal)
           || name.Contains("Golden", StringComparison.Ordinal);
}
