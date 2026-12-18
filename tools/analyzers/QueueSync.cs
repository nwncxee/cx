using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Operations;

namespace CX.Analyzers;

/// <summary>CX0004: a queue submit, a timeline wait, a low-latency sleep, an acquire or a present (the Rust exports
/// that do them) called outside the backend files that own the timelines. Every graphics submit signals the timeline every lifetime waits on, and the acquire semaphores are a ring
/// only one funnel turns, so a second path would hand out signals nothing waits on.</summary>
[DiagnosticAnalyzer(LanguageNames.CSharp)]
public sealed class QueueSync : DiagnosticAnalyzer
{
    /// <summary>The rule's id, the one a build log names.</summary>
    public const string Id = "CX0004";

    /// <summary>The backend files that submit, wait and present: the frame's submit and its waits, the transfer queue's
    /// submit, and the present (which acquires inside Rust).</summary>
    private static readonly string[] Homes =
    {
        "/managed/Graphics/Vulkan/VkBackend.Execute.cs",
        "/managed/Graphics/Vulkan/VkBackend.Diagnostics.cs",
        "/managed/Graphics/Vulkan/VkBackend.Present.cs",
    };

    /// <summary>Every export that submits to a queue, blocks on a timeline, acquires a swapchain image or presents:
    /// the submits (a held frame's is queued by the hold or the present), the waits (a readback waits for the
    /// buffer's last write), the pacing sleep, the screen (which acquires) and the present. A new export that does
    /// one of these joins the list.</summary>
    private static readonly ImmutableHashSet<string> Calls = ImmutableHashSet.Create(
        "cxrs_vk_exec_submit", "cxrs_vk_exec_hold_for_present", "cxrs_vk_exec_hold_or_append",
        "cxrs_vk_exec_wait_submitted", "cxrs_vk_exec_wait_for", "cxrs_vk_exec_finish_in_flight",
        "cxrs_vk_exec_read_back", "cxrs_vk_xfer_submit", "cxrs_vk_lat_sleep",
        "cxrs_vk_swap_screen", "cxrs_vk_swap_present");

    private static readonly DiagnosticDescriptor Rule = new(
        Id,
        "Queue sync outside the timeline",
        "'{0}' submits, waits or presents outside the backend's Execute, Diagnostics and Present files. Go through Submit, WaitSubmitted or Present, or queue CPU work with CommandList.WhenDone.",
        "CX.Backend",
        DiagnosticSeverity.Error,
        isEnabledByDefault: true,
        description: "The backend's graphics queue has a timeline semaphore: a submit signals its number, and readbacks, deaths, "
            + "staging and descriptor pools wait on those numbers; the async compute and transfer queues' own timelines are "
            + "waited on only by a graphics submit's join. A submit, fence or wait made elsewhere is invisible to them.");

    /// <inheritdoc/>
    public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics => ImmutableArray.Create(Rule);

    /// <inheritdoc/>
    public override void Initialize(AnalysisContext context)
    {
        context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
        context.EnableConcurrentExecution();
        context.RegisterOperationAction(OnMethod, OperationKind.Invocation, OperationKind.MethodReference);
    }

    private static void OnMethod(OperationAnalysisContext c)
    {
        IMethodSymbol m = c.Operation is IInvocationOperation i ? i.TargetMethod : ((IMethodReferenceOperation)c.Operation).Method;
        if (!m.IsExtern || !Calls.Contains(m.Name)) return;
        string path = c.Operation.Syntax.SyntaxTree.FilePath.Replace('\\', '/');
        foreach (string h in Homes) if (path.Contains(h)) return;
        c.ReportDiagnostic(Diagnostic.Create(Rule, c.Operation.Syntax.GetLocation(), m.Name));
    }
}
