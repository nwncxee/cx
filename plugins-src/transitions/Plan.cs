// Which area transitions light each frame, and in what colour. Pure: it reads prisms from a source and stages through a
// sink, so /transitionscheck drives it over arrays and the frame drives it over cx.highlight, allocating nothing.
using CX.PluginSdk;

namespace CX.Plugins.Transitions;

/// <summary>Where the plan reads prisms from.</summary>
internal interface ISource
{
    int Count { get; }
    bool Get(int index, out CxHighlightTrigger t);
}

/// <summary>Where the plan stages outlines: 0 when staged, negative when refused (cx_highlight.h <c>submit</c>).</summary>
internal interface ISink
{
    int Submit(int index, float r, float g, float b, float a, float height);
}

/// <summary>The idle tint: the last hovered transition's colour and lift, so every exit matches the game's own hover.</summary>
internal sealed class IdleState
{
    public float R = Plan.FallbackR, G = Plan.FallbackG, B = Plan.FallbackB;
    public float Height = Plan.FallbackHeight;
}

/// <summary>What a frame's plan saw: prisms in the engine's bucket in a world scene, transitions among them, outlines staged.</summary>
internal struct Tally
{
    public int Bucket, Lit, Staged;
}

internal static class Plan
{
    /// <summary>Until the game lights one, an idle transition takes this colour and lift: a pale blue.</summary>
    internal const float FallbackR = 0.35f, FallbackG = 0.45f, FallbackB = 1f, FallbackHeight = 1f;
    /// <summary>The idle tint's alpha at full strength. Fixed: the hovered alpha fades with the cursor and would make
    /// every idle one flash.</summary>
    internal const float IdleAlpha = 0.45f;

    private const uint Bucket = CxHighlightFlags.Lit | CxHighlightFlags.Half;

    /// <summary>The engine's highlight bucket (<c>DoHighlightTriggers</c>' own filter): the transitions it can light.</summary>
    internal static bool InBucket(in CxHighlightTrigger t) => (t.Flags & Bucket) == Bucket;

    /// <summary>The game lights a trigger by giving it a visible alpha: the one under the cursor.</summary>
    internal static bool Hovered(in CxHighlightTrigger t) => InBucket(t) && t.A > 0f;

    /// <summary>Stages the frame: the hovered ones first, so where two overlap the hovered tint wins; with
    /// <paramref name="always"/>, then every other world transition at <paramref name="strength"/> of the idle alpha.</summary>
    internal static Tally Run<TS, TK>(ref TS src, ref TK sink, bool always, float strength, IdleState idle)
        where TS : struct, ISource where TK : struct, ISink
    {
        var tally = new Tally();
        int n = src.Count;
        float idleW = IdleAlpha * strength;
        for (int i = 0; i < n; i++)
        {
            if (!src.Get(i, out CxHighlightTrigger t) || !Hovered(t)) continue;
            idle.R = t.R; idle.G = t.G; idle.B = t.B;
            if (t.Height > 0f) idle.Height = t.Height;
            // never dimmer than its idle tint, so a fading hover does not dip below the rest
            float a = always ? MathF.Max(t.A, idleW) : t.A;
            if (sink.Submit(i, t.R, t.G, t.B, a, t.Height) == 0) tally.Staged++;
        }
        if (!always) return tally;
        for (int i = 0; i < n; i++)
        {
            // area transitions only, in a world scene: the engine's bucket holds generic triggers too
            if (!src.Get(i, out CxHighlightTrigger t) || !InBucket(t) || (t.Flags & CxHighlightFlags.World) == 0) continue;
            tally.Bucket++;
            if ((t.Flags & CxHighlightFlags.Transition) == 0) continue;
            tally.Lit++;
            if (Hovered(t)) continue;
            if (sink.Submit(i, idle.R, idle.G, idle.B, idleW, t.Height > 0f ? t.Height : idle.Height) == 0) tally.Staged++;
        }
        return tally;
    }
}
