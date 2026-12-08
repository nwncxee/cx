using System;
using CX.Framework;

namespace CX.Ui;

public sealed partial class CascadeMenu
{
    /// <summary>A menu at <see cref="Scale"/> 2 (the radial menu's Size) moves every pointer and draw distance with it:
    /// the slide-in, the drag threshold, the widest level, the drop line and the ghost label. A regression test, not an
    /// approved one. Oracle: the same menu at Scale 1.</summary>
    public static void ScaleSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "CascadeMenuScale.SelfCheck");
        var atlas = new GlyphAtlas { LineHeight = 20, Ascent = 15 };
        for (char ch = 'a'; ch <= 'z'; ch++) atlas.SetTestGlyph(ch, 6f, 5, 10);
        var rows = new[] { new CascadeItem("alpha", "ir_a"), new CascadeItem("beta"), new CascadeItem("gamma"), new CascadeItem("delta") };
        string longLabel = new string('w', 200);
        var wide = new[] { new CascadeItem(longLabel) };
        var b = new VertexBatch(atlas.SolidU, atlas.SolidV);

        (float slide, bool dragAt5, bool dragAt9, float maxW, float line, float ghostDx) Measure(float scale)
        {
            var m = new CascadeMenu { Scale = scale };
            var st = CascadeStyle.Current;
            st.AnimMs = 100; st.NowMs = 5000;
            m.OpenAt(rows, 100f, 100f, atlas, 1920f, 1080f);
            b.Reset(atlas.SolidU, atlas.SolidV); m.Draw(b, atlas, 15f, in st, UiChrome.FlatOnly);
            float slide = m.RowTop(0, 0) + m.IconInset - m.Icons[0].Y;

            st.AnimMs = 0;
            float r2 = m.RowTop(0, 2) + 1f;
            m.MouseDown(110f, r2, 1); m.MouseMove(115f, r2); bool at5 = m.RowDrag;
            m.MouseMove(119f, r2); bool at9 = m.RowDrag;
            float px = 1500f;
            m.MouseMove(115f, m.RowTop(0, 1));
            b.Reset(atlas.SolidU, atlas.SolidV); m.Draw(b, atlas, 15f, in st, UiChrome.FlatOnly);
            float line = 0f;
            ReadOnlySpan<float> v = b.AsSpan();
            float x0 = m.Level(0).X;
            for (int q = 0; q + 6 * VertexBatch.Floats <= v.Length; q += 6 * VertexBatch.Floats)
            {
                float qx0 = v[q], qy0 = v[q + 1], qy1 = v[q + 2 * VertexBatch.Floats + 1];
                if (qx0 == x0 && MathF.Abs(qy0 - (m.RowTop(0, 1) - 0.5f * MathF.Abs(qy1 - qy0))) < 0.01f) line = MathF.Abs(qy1 - qy0);
            }
            m.MouseMove(px, 900f);
            b.Reset(atlas.SolidU, atlas.SolidV); m.Draw(b, atlas, 15f, in st, UiChrome.FlatOnly);
            float ghost = float.MaxValue;
            v = b.AsSpan();
            for (int i = 0; i < v.Length; i += VertexBatch.Floats) if (v[i] > px - 1f && v[i] < ghost) ghost = v[i];
            m.MouseUp();
            m.OpenAt(wide, 100f, 100f, atlas, 1920f, 1080f);
            float w = m.Level(0).W;
            return (slide, at5, at9, w, line, ghost - px);
        }

        var one = Measure(1f);
        var two = Measure(2f);
        check.Expect(one.slide > 0f && two.slide == 2f * one.slide, $"the slide-in at Scale 2 travels twice as far ({two.slide} vs {one.slide})");
        check.Expect(one.dragAt5 && !two.dragAt5 && two.dragAt9, $"a row drag at Scale 2 starts past twice the travel (1x at 5 px {one.dragAt5}; 2x at 5 px {two.dragAt5}, at 9 px {two.dragAt9})");
        check.Expect(one.maxW == 360f * Metrics.Scale && two.maxW == 2f * one.maxW, $"the widest level at Scale 2 is twice as wide ({two.maxW} vs {one.maxW})");
        check.Expect(one.line > 0f && two.line == 2f * one.line, $"the drop line at Scale 2 is twice as thick ({two.line} vs {one.line})");
        check.Expect(one.ghostDx > 0f && two.ghostDx == 2f * one.ghostDx, $"the ghost label at Scale 2 sits twice as far from the pointer ({two.ghostDx} vs {one.ghostDx})");

        // At UI scale 3x on a 1280x720 viewport, long 20-item menus clamp inside [0, 1280] x [0, 720] in both normal and Drill modes.
        float savedScale = Metrics.Scale;
        Metrics.Scale = 3f;
        try
        {
            var bigAtlas = new GlyphAtlas { LineHeight = 54, Ascent = 42 };
            for (char ch = 'a'; ch <= 'z'; ch++) bigAtlas.SetTestGlyph(ch, 18f, 15, 30);
            var twenty = new CascadeItem[20];
            for (int i = 0; i < twenty.Length; i++) twenty[i] = new CascadeItem(longLabel, tag: i);
            foreach (bool drill in new[] { false, true })
            {
                var cm = new CascadeMenu { Drill = drill };
                cm.OpenAt(twenty, 1100f, 650f, bigAtlas, 1280f, 720f);
                cm.OpenChild(0, 1, twenty);
                for (int li = 0; li < cm.Depth; li++)
                {
                    CascadeLevel lv = cm.Level(li);
                    check.Expect(lv.X >= 0f && lv.X + lv.W <= 1280.01f && lv.Top(cm.ItemH) >= 0f && lv.Y + lv.H <= 720.01f,
                        $"scale 3x drill={drill} level {li} inside 1280x720 ({lv.X},{lv.Top(cm.ItemH)} {lv.W}x{lv.H})");
                    check.Expect(lv.List.Overflows, $"scale 3x drill={drill} level {li} scrolls");
                }
            }
        }
        finally { Metrics.Scale = savedScale; }

        log.Info(check.Ok ? "CascadeMenuScale.SelfCheck: passed" : "CascadeMenuScale.SelfCheck: FAILED");
    }
}
