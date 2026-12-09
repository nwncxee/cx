// Area transitions: every exit in view tinted, not only the one under the cursor. CX lists the area's trigger prisms
// and draws the outlines (cx.highlight); this plugin decides which light and in what colour.
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.PluginSdk;

namespace CX.Plugins.Transitions;

internal static unsafe class Plugin
{
    private sealed class TransitionsState
    {
        public CxHighlightService* Hl;
        public int Always = -1, Strength = -1;
        public readonly IdleState Idle = new();
        /// <summary>What the bucket line last said on cx.log, so it is said once per change.</summary>
        public int SaidPrisms = -1, SaidBucket = -1, SaidLit = -1;
    }

    private static readonly TransitionsState _s = new();

    [UnmanagedCallersOnly(EntryPoint = "cx_plugin_init", CallConvs = [typeof(CallConvCdecl)])]
    private static int Init(CxHostTable* host, int self)
    {
        if (!Cx.Attach(host, self)) return 1;
        _s.Hl = Cx.Service<CxHighlightService>("cx.highlight", 1);
        if (_s.Hl == null)
        {
            Cx.Log("this CX has no cx.highlight service -- area transitions stay as the stock client shows them");
            return 1;
        }
        _s.Always = Cx.Toggle("always", "Always show area transitions", true,
            "Every area transition in view is tinted, not only the one under the cursor. The one under the cursor stays at "
            + "full strength. Off, only the hovered one shows, as in the stock client.");
        _s.Strength = Cx.Slider("strength", "Strength when not hovered", 0.1f, 1f, 0.05f, 0.6f,
            "How strongly a transition you are not pointing at is tinted, compared with the one under the cursor.");
        if (Cx.On("cx.highlight.frame", CxAbi.Replace, &OnFrame) != 0)
        {
            Cx.Log("cx.highlight.frame is already replaced by another plugin -- area transitions stay as it shows them");
            return 1;
        }
        Cx.Command("transitionscheck", "Runs the area-transition plugin's self-checks.", &OnCheck);
        return 0;
    }

    /// <summary>cx.highlight through its table, for <see cref="Plan"/>.</summary>
    private struct HostSource : ISource
    {
        public CxHighlightService* Hl;
        public int Count => Hl->Count();
        public bool Get(int index, out CxHighlightTrigger t)
        {
            t = default;
            fixed (CxHighlightTrigger* p = &t) return Hl->Get(index, p) == 0;
        }
    }

    private struct HostSink : ISink
    {
        public CxHighlightService* Hl;
        public int Submit(int index, float r, float g, float b, float a, float height) => Hl->Submit(index, r, g, b, a, height);
    }

    /// <summary>cx.highlight.frame's replace, once per world frame on the game thread.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int OnFrame(void* user, void* ctx)
    {
        TransitionsState s = _s;
        var src = new HostSource { Hl = s.Hl };
        var sink = new HostSink { Hl = s.Hl };
        bool always = Cx.GetBool(s.Always);
        Tally t = Plan.Run(ref src, ref sink, always, Cx.GetFloat(s.Strength), s.Idle);
        int n = ((CxHighlightFrameCtx*)ctx)->Triggers;
        if (always && (n != s.SaidPrisms || t.Bucket != s.SaidBucket || t.Lit != s.SaidLit))
        {
            s.SaidPrisms = n; s.SaidBucket = t.Bucket; s.SaidLit = t.Lit;
            Cx.Log($"{t.Lit} area transition(s) show always, of {t.Bucket} trigger prism(s) in the engine's highlight bucket "
                   + $"({n} in all; unresolved ones stay dark until their trigger is read)");
        }
        return CxAbi.Continue;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnCheck(void* user, byte* args, byte* reply, int cap) => Cx.Reply(reply, cap, Check.Run());
}
