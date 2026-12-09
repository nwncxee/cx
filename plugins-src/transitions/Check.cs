// /transitionscheck: the plan over prisms written out here. Oracle: the always-on rules as the plugin's help states
// them -- the hovered one at full strength first, every other world transition at the idle tint, nothing else.
using CX.PluginSdk;

namespace CX.Plugins.Transitions;

internal static class Check
{
    private struct ArraySource : ISource
    {
        public CxHighlightTrigger[] Items;
        public int Count => Items.Length;
        public bool Get(int index, out CxHighlightTrigger t)
        {
            t = (uint)index < (uint)Items.Length ? Items[index] : default;
            return (uint)index < (uint)Items.Length;
        }
    }

    /// <summary>One staged outline: the prism, its alpha and its lift.</summary>
    private readonly record struct Staged(int Index, float R, float A, float Height);

    private struct ListSink : ISink
    {
        public List<Staged> Got;
        public int Submit(int index, float r, float g, float b, float a, float height)
        {
            Got.Add(new Staged(index, r, a, height));
            return 0;
        }
    }

    private const uint Bucket = CxHighlightFlags.Lit | CxHighlightFlags.Half;
    private const uint WorldExit = Bucket | CxHighlightFlags.World | CxHighlightFlags.Transition;

    private static CxHighlightTrigger T(uint flags, float a, float h = 1f, float r = 1f)
        => new() { Flags = flags, Points = 3, R = r, G = 1f, B = 1f, A = a, Height = h };

    private static List<Staged> Staging(bool always, IdleState idle, out Tally tally, params CxHighlightTrigger[] items)
    {
        var src = new ArraySource { Items = items };
        var sink = new ListSink { Got = [] };
        tally = Plan.Run(ref src, ref sink, always, 0.6f, idle);
        return sink.Got;
    }

    /// <summary>Runs every case; the reply names each failure, or says all passed.</summary>
    internal static string Run()
    {
        var fails = new List<string>();
        void Expect(bool ok, string what) { if (!ok) fails.Add(what); }
        const float idleW = Plan.IdleAlpha * 0.6f;

        List<Staged> got = Staging(false, new IdleState(), out _, T(Bucket, 0.5f));
        Expect(got.Count == 1 && got[0].A == 0.5f, "a hovered prism lit at its own alpha");
        got = Staging(false, new IdleState(), out _, T(Bucket, 0f));
        Expect(got.Count == 0, "a prism with alpha 0 stays dark");
        got = Staging(false, new IdleState(), out _, T(WorldExit, 0f));
        Expect(got.Count == 0, "with always off an unhovered transition stays dark");
        got = Staging(true, new IdleState(), out _, T(Bucket | CxHighlightFlags.Transition, 0f));
        Expect(got.Count == 0, "always-on lights no transition outside a world scene");
        got = Staging(true, new IdleState(), out _, T(CxHighlightFlags.World | CxHighlightFlags.Transition, 0f));
        Expect(got.Count == 0, "always-on lights no trigger outside the engine's highlight bucket");
        got = Staging(true, new IdleState(), out _, T(Bucket | CxHighlightFlags.World | CxHighlightFlags.Generic, 0f));
        Expect(got.Count == 0, "always-on lights no bucketed trigger that is no transition");
        got = Staging(true, new IdleState(), out _, T(Bucket | CxHighlightFlags.World, 0f));
        Expect(got.Count == 0, "always-on lights no trigger not yet known to be a transition");
        got = Staging(true, new IdleState(), out Tally tally, T(WorldExit, 0f, h: 0f));
        Expect(got.Count == 1 && MathF.Abs(got[0].A - idleW) < 1e-6f && got[0].Height == Plan.FallbackHeight
               && got[0].R == Plan.FallbackR && tally.Bucket == 1 && tally.Lit == 1,
               "always-on lights a world transition in the fallback tint, lift and idle alpha");
        var idle = new IdleState();
        got = Staging(true, idle, out _, T(WorldExit, 0f, h: 0f), T(WorldExit, 0.1f, h: 3f, r: 0.2f));
        Expect(got.Count == 2 && got[0].Index == 1 && MathF.Abs(got[0].A - idleW) < 1e-6f,
               "the hovered one stages first, a fading hover no dimmer than the idle tint");
        Expect(got.Count == 2 && got[1].Index == 0 && got[1].R == 0.2f && got[1].Height == 3f && idle.Height == 3f,
               "an idle transition takes the hovered one's colour and lift");
        got = Staging(true, new IdleState(), out _, T(WorldExit, 0.9f));
        Expect(got.Count == 1 && got[0].A == 0.9f, "a hovered transition is staged once, at full strength");

        return fails.Count == 0 ? "transitionscheck: passed" : "transitionscheck: FAILED -- " + string.Join("; ", fails);
    }
}
