using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Operations;

namespace CX.Analyzers;

/// <summary>CX0005: a Vulkan backend Rust export (<c>cxrs_vk_</c>) called outside the backend. The device is the
/// backend's, so a feature records on the seam instead of reaching it; VMA's virtual blocks
/// (<c>cxrs_vk_tc_vblock_</c>) touch no device and keep books where listed.</summary>
[DiagnosticAnalyzer(LanguageNames.CSharp)]
public sealed class VulkanDevice : DiagnosticAnalyzer
{
    /// <summary>The rule's id, the one a build log names.</summary>
    public const string Id = "CX0005";

    private const string Home = "/managed/Graphics/";

    /// <summary>The Rust exports the backend owns: the device, its memory, pipelines, submits and swapchain.</summary>
    private const string Backend = "cxrs_vk_";

    /// <summary>VMA's virtual blocks: a TLSF free list over plain numbers, no allocator, no device, no memory.
    /// They are the one family of backend exports a book-keeper outside the backend may name.</summary>
    private const string VirtualBlock = "cxrs_vk_tc_vblock_";

    /// <summary>Who keeps books on virtual blocks outside the backend: the mesh arena, which places a mesh in a
    /// block of element counts. <c>tools/gates/vma-confined.sh</c> reads this list and refuses a name no file answers to.</summary>
    private static readonly string[] Allowed =
    {
        "/managed/Alloy/Db/MeshArena.Blocks.cs",
    };

    private static readonly DiagnosticDescriptor Rule = new(
        Id,
        "Vulkan backend export outside the backend",
        "'{0}' is a Vulkan backend export called outside managed/Graphics/. The device is the backend's: record the work on the seam (managed/Rhi/). Only VMA's virtual blocks, in the files CX0005 lists, keep books outside it.",
        "CX.Backend",
        DiagnosticSeverity.Error,
        isEnabledByDefault: true,
        description: "Every allocation, image, buffer, pipeline and command that reaches the device goes through the backend, "
            + "which owns the device's lifetime and the timelines its deaths wait on; a call made elsewhere is invisible to "
            + "both. VMA's virtual-block family is the exception: it allocates places in a number line and never touches the "
            + "device, so a book-keeper such as the mesh arena may call it. The seam's types (managed/Rhi/) are data, "
            + "not calls, and are free anywhere.");

    /// <inheritdoc/>
    public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics => ImmutableArray.Create(Rule);

    /// <inheritdoc/>
    public override void Initialize(AnalysisContext context)
    {
        context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
        context.EnableConcurrentExecution();
        context.RegisterOperationAction(OnMember, OperationKind.Invocation, OperationKind.MethodReference,
                                        OperationKind.FieldReference, OperationKind.PropertyReference);
    }

    private static void OnMember(OperationAnalysisContext c)
    {
        ISymbol? s = c.Operation switch
        {
            IInvocationOperation i => i.TargetMethod,
            IMethodReferenceOperation m => m.Method,
            IFieldReferenceOperation f => f.Field,
            IPropertyReferenceOperation p => p.Property,
            _ => null,
        };
        if (s is null) return;
        if (s is not IMethodSymbol { IsExtern: true } || !IsEntryPoint(s.Name)) return;

        string path = c.Operation.Syntax.SyntaxTree.FilePath.Replace('\\', '/');
        if (path.Contains(Home)) return;
        if (s.Name.StartsWith(VirtualBlock, System.StringComparison.Ordinal))
            foreach (string a in Allowed) if (path.Contains(a)) return;

        c.ReportDiagnostic(Diagnostic.Create(Rule, c.Operation.Syntax.GetLocation(), s.Name));
    }

    /// <summary>An extern the rule covers: a backend export (<c>cxrs_vk_</c>), which is how every device call,
    /// FSR and depth of field included, leaves managed code. Only externs are checked, so a managed wrapper that
    /// happens to share the prefix stays free of the rule.</summary>
    private static bool IsEntryPoint(string name) => name.StartsWith(Backend, System.StringComparison.Ordinal);
}
