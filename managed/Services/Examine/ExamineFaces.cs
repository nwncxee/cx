using CX.Ui;

namespace CX.Services.Examine;

/// <summary>The two faces the examine windows draw with, body and name, at the player's text size times the window scale.
/// Asking for others bakes them on the pool; the last ones stand in until they land, so a window never changes size twice.</summary>
internal static class ExamineFaces
{
    private const string Owner = "examine";
    private const float NameScale = 1.3f;

    private sealed class FaceState
    {
        public readonly object Sync = new();
        /// <summary>The pair last asked for, and the pair held.</summary>
        public (string Name, float Body, float Title, float Scale) Asked, Held;
    }

    private static readonly FaceState _f = new();

    private static float Px(float px) => MathF.Round(Math.Clamp(px, TextRig.MinFontPx, TextRig.AtlasMaxPx));

    /// <summary>The body px the settings ask for.</summary>
    internal static float BodyPx => Px(ExamineKnobs.Text.Px * ExamineKnobs.Size.V);

    /// <summary>Hot: both faces and the scale they were made for, UI scale included, or false while there is none at all.</summary>
    internal static bool Now(out GlyphAtlas body, out GlyphAtlas title, out float scale)
    {
        scale = Metrics.GameUiScale * ExamineKnobs.Size.V;
        GlyphAtlas? ui = TextRig.Atlas, a = null, b = null;
        if (TextRig.Ready)
        {
            var want = (Name: ExamineKnobs.Text.FaceName, Body: BodyPx, Title: Px(ExamineKnobs.Text.Px * ExamineKnobs.Size.V * NameScale),
                        Scale: scale);
            if (!Baked(want))
            {
                Ask(want);
                lock (_f.Sync) want = _f.Held;
            }
            if (want.Body > 0f)
            {
                TextRig.BakedFacePair(want.Name, want.Body, want.Title, out a, out b, out _);
                scale = want.Scale;
            }
        }
        if (a == null || b == null) a = b = ExamineKnobs.Text.Face(ui);
        body = a!;
        title = b!;
        return a != null && b != null;
    }

    private static bool Baked((string Name, float Body, float Title, float Scale) p)
        => TextRig.BakedFace(p.Name, p.Body) != null && TextRig.BakedFace(p.Name, p.Title) != null;

    private static void Ask((string Name, float Body, float Title, float Scale) want)
    {
        lock (_f.Sync)
        {
            if (_f.Asked == want) return;
            _f.Asked = want;
        }
        ThreadPool.QueueUserWorkItem(Bake, want, preferLocal: false);
    }

    /// <summary>Cold: bake the pair, then let the one before it go.</summary>
    private static void Bake((string Name, float Body, float Title, float Scale) want)
    {
        lock (_f.Sync)
            if (_f.Asked != want) return;   // the scale has moved on
        TextRig.FacePair(want.Name, want.Body, want.Title, Owner, out _, out _, out _);
        if (!Baked(want)) return;
        (string Name, float Body, float Title, float Scale) old;
        lock (_f.Sync) { old = _f.Held; _f.Held = want; }
        if (old.Body <= 0f) return;
        foreach (float px in stackalloc[] { old.Body, old.Title })
            if (old.Name != want.Name || (px != want.Body && px != want.Title)) TextRig.ReleaseFace(old.Name, px, Owner);
    }
}
