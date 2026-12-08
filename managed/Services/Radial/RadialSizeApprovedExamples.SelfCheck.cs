using System;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Radial;

public sealed unsafe partial class RadialService
{
    /// <summary>What the open menu measures: row pitch and level box of the top list (or the submenu when one is open),
    /// the face px it asked for, the first icon's size and the popup's row height.</summary>
    private readonly record struct MenuShape(float RowH, float X, float Y, float W, float H, float TextPx, float IconSize, float PopupRowH, bool OnScreen);

    /// <summary>A face whose line height and glyph widths grow with the px asked for, as a baked face's do.</summary>
    private static GlyphAtlas ProportionalFace(float px)
    {
        var a = new GlyphAtlas { LineHeight = px * 10f / 9f, Ascent = px * 0.75f };
        for (char ch = 'a'; ch <= 'z'; ch++) a.SetTestGlyph(ch, px / 3f);
        return a;
    }

    /// <summary>Opens the menu on <paramref name="items"/> through the open path with the settings given, and measures it.
    /// <paramref name="child"/> opens row 1's submenu; <paramref name="popup"/> right-clicks row 0 for its popup.</summary>
    private static MenuShape SizedShape(ExtenderLog log, Knob<float> size, float at, int textSize = 0, float uiScale = 1f, string mode = RadialKnobs.ModeCascade,
        CascadeItem[]? items = null, float x = 100f, float y = 100f, int vpW = 1920, int vpH = 1080, bool child = false, bool popup = false)
    {
        float wasSize = size.V, wasUi = Metrics.GameUiScale, wasScale = Metrics.Scale;
        Knob<int> text = RadialKnobs.Font.Size!;
        int wasText = text.V;
        string wasMode = RadialKnobs.Mode.V;
        MenuShape shape = default;
        size.V = at; text.V = textSize; RadialKnobs.Mode.V = mode;   // the fields, not Set(): no writer armed
        Metrics.GameUiScale = uiScale; Metrics.Scale = TextRig.FacePx(0) / Metrics.DesignFontPx;
        try
        {
            WithMenuOpen(log, CreatureRows(), () =>
            {
                float asked = 0f;
                if (!OpenRows(items ?? CreatureRows(), x, y, vpW, vpH, px => { asked = px; return ProportionalFace(px); })) return;
                int lv = 0;
                if (child) { _menu.OpenChild(0, 1, CreatureRows()); lv = _menu.Depth - 1; }
                var b = new VertexBatch(_atlas!.SolidU, _atlas.SolidV);
                _menu.Draw(b, _atlas, 15f, CascadeStyle.Current, UiChrome.FlatOnly);
                float icon = _menu.Icons.Length > 0 ? _menu.Icons[0].Size : 0f;
                bool on = true;
                for (int i = 0; i < _menu.Depth; i++)
                {
                    CascadeLevel l = _menu.Level(i);
                    on &= l.X >= 0f && l.X + l.W <= vpW && l.Top(_menu.ItemH) >= 0f && l.Y + l.H <= vpH;
                }
                CascadeLevel m = _menu.Level(lv);
                float rowH = _menu.RowTop(lv, 1) - _menu.RowTop(lv, 0);
                float popupH = 0f;
                if (popup)
                {
                    int rowY = (int)_menu.RowTop(0, 0) + 1, rowX = (int)m.X + 5;
                    OnMouseButton(true, 3, rowX, rowY); OnMouseButton(false, 3, rowX, rowY);
                    popupH = _ctx.Open ? _ctx.RowTop(0, 1) - _ctx.RowTop(0, 0) : 0f;
                }
                shape = new MenuShape(rowH, m.X, m.Top(_menu.ItemH), m.W, m.Y + m.H - m.Top(_menu.ItemH), asked, icon, popupH, on);
            });
        }
        finally
        {
            size.V = wasSize; text.V = wasText; RadialKnobs.Mode.V = wasMode;
            Metrics.GameUiScale = wasUi; Metrics.Scale = wasScale;
        }
        return shape;
    }

    /// <summary>True when <paramref name="a"/> is <paramref name="b"/> to a hundredth of a px per hundred.</summary>
    private static bool Near(float a, float b) => MathF.Abs(a - b) <= 0.0001f * MathF.Max(100f, MathF.Abs(b));

    /// <summary>Approved examples RS1 to RS7, RS8a and RS9: the radial menu Size setting scales the whole CX right-click menu
    /// over the UI scale, as the inventory Size does. Oracle: the menu opened at Size 1, which is the menu as it was.</summary>
    internal static void SizeApprovedExamples(ExtenderLog log)
    {
        var check = new Checker(log, "RadialSizeApprovedExamples.SelfCheck");
        if (KnobGroup.Find("radial.size") is not Knob<float> size)
        {
            check.Expect(false, "RS1-RS9 the radial menu has a Size setting (radial.size)");
            log.Info("RadialSizeApprovedExamples.SelfCheck: FAILED");
            return;
        }

        // Given the radial menu Size setting at 1x, which is its default
        // When a player right-clicks a creature
        // Then the CX right-click menu opens the same size it did before the setting existed
        MenuShape one = SizedShape(log, size, 1f);
        GlyphAtlas before = ProportionalFace(RadialKnobs.Font.Px);
        var plain = new CascadeMenu();
        plain.OpenAt(CreatureRows(), 100f, 100f, before, 1920f, 1080f);
        check.Expect(size.Default == 1f && Near(one.RowH, plain.ItemH) && Near(one.W, plain.Level(0).W) && Near(one.TextPx, RadialKnobs.Font.Px),
            $"RS1 at 1x the menu is the size it was (row {one.RowH} vs {plain.ItemH}, width {one.W} vs {plain.Level(0).W})");

        // Given the radial menu Size setting at 2x
        // When a player right-clicks a creature
        // Then every row of the menu is twice as tall and the menu twice as wide as at 1x, its icons, text and margins with it
        MenuShape two = SizedShape(log, size, 2f);
        check.Expect(Near(two.RowH, 2f * one.RowH) && Near(two.W, 2f * one.W) && Near(two.IconSize, 2f * one.IconSize) && Near(two.TextPx, 2f * one.TextPx),
            $"RS2 at 2x rows, width, icons and text are twice 1x (row {two.RowH}/{one.RowH}, width {two.W}/{one.W}, icon {two.IconSize}/{one.IconSize}, text {two.TextPx}/{one.TextPx})");

        // Given the radial menu Size setting at 0.75x
        // When a player right-clicks a creature
        // Then the menu is smaller than at 1x, its rows and text together
        MenuShape small = SizedShape(log, size, 0.75f);
        check.Expect(small.RowH < one.RowH && small.W < one.W && small.TextPx < one.TextPx,
            $"RS3 at 0.75x rows, width and text are smaller than 1x (row {small.RowH}/{one.RowH}, text {small.TextPx}/{one.TextPx})");

        // Given the settings panel open on the radial menu
        // When a player types 5 into Size, or 0.5
        // Then Size shows 3x, or 0.75x: the ends of the same range the inventory Size has
        bool hiOk = size.TryParse("5", out float hi), loOk = size.TryParse("0.5", out float lo);
        check.Expect(hiOk && hi == 3f && loOk && lo == 0.75f,
            $"RS4 5 reads as 3x and 0.5 as 0.75x (got {hi}, {lo})");

        // Given the radial menu Size setting at 2x, in either Submenus mode
        // When a player opens a submenu
        // Then its rows, and the Back row in Drill down mode, are as tall as the top list rows
        foreach (string mode in new[] { RadialKnobs.ModeCascade, RadialKnobs.ModeDrill })
        {
            MenuShape sub1 = SizedShape(log, size, 1f, mode: mode, child: true), sub2 = SizedShape(log, size, 2f, mode: mode, child: true);
            check.Expect(Near(sub2.RowH, two.RowH) && Near(sub2.W, 2f * sub1.W) && Near(sub2.H, 2f * sub1.H),
                $"RS5 {mode}: the submenu's rows are as tall as the top list's at 2x and the level, Back row with it, twice 1x (row {sub2.RowH}/{two.RowH}, box {sub2.W}x{sub2.H} vs {sub1.W}x{sub1.H})");
        }

        // Given the radial menu Size setting at 2x
        // When a player right-clicks a row of the open menu
        // Then the popup with Hide and Reset has rows as tall as the menu it came from
        MenuShape pop = SizedShape(log, size, 2f, popup: true);
        check.Expect(pop.PopupRowH > 0f && Near(pop.PopupRowH, pop.RowH), $"RS6 at 2x the row popup's rows are as tall as the menu's ({pop.PopupRowH} vs {pop.RowH})");

        // Given the game UI scale at 150% and the radial menu Size at 2x
        // When a player right-clicks a creature
        // Then the menu is as large as it is at UI scale 100% and Size 3x
        MenuShape ui15 = SizedShape(log, size, 2f, uiScale: 1.5f), three = SizedShape(log, size, 3f);
        check.Expect(Near(ui15.RowH, three.RowH) && Near(ui15.W, three.W) && Near(ui15.TextPx, three.TextPx),
            $"RS7 UI 150% at 2x is UI 100% at 3x (row {ui15.RowH}/{three.RowH}, width {ui15.W}/{three.W}, text {ui15.TextPx}/{three.TextPx})");

        // Given the radial menu's own Text size at 20 and Size at 1.5x
        // When a player right-clicks a creature
        // Then the menu text is as large as at Text size 30 and Size 1x
        MenuShape t20 = SizedShape(log, size, 1.5f, textSize: 20), t30 = SizedShape(log, size, 1f, textSize: 30);
        check.Expect(t20.TextPx > 0f && Near(t20.TextPx, t30.TextPx), $"RS8a Text size 20 at 1.5x is Text size 30 at 1x ({t20.TextPx} vs {t30.TextPx})");

        // Given the radial menu Size at 3x on a 1280 by 720 window
        // When a player right-clicks near the bottom right corner on something with many rows
        // Then the whole menu is on screen, shrunk to fit if needed, as the inventory shrinks to fit
        var many = new CascadeItem[20];
        for (int i = 0; i < many.Length; i++) many[i] = new CascadeItem("attackwithlongername", "ir_attack", tag: i);
        MenuShape corner = SizedShape(log, size, 3f, items: many, x: 1270f, y: 710f, vpW: 1280, vpH: 720);
        check.Expect(corner.OnScreen && corner.RowH > 0f, $"RS9 at 3x in a 1280x720 window the whole menu is on screen (box {corner.X},{corner.Y} {corner.W}x{corner.H})");

        foreach (var vp in new[] { (W: 1280, H: 720), (W: 1920, H: 1080) })
        {
            foreach (string mode in new[] { RadialKnobs.ModeCascade, RadialKnobs.ModeDrill })
            {
                MenuShape ui3 = SizedShape(log, size, 1f, uiScale: 3f, mode: mode, items: many, x: vp.W - 10f, y: vp.H - 10f, vpW: vp.W, vpH: vp.H, child: true);
                check.Expect(ui3.OnScreen && ui3.RowH > 0f, $"UI scale 3x ({mode}) at {vp.W}x{vp.H} stays on-screen ({ui3.X},{ui3.Y} {ui3.W}x{ui3.H})");
            }
        }

        log.Info(check.Ok ? "RadialSizeApprovedExamples.SelfCheck: passed" : "RadialSizeApprovedExamples.SelfCheck: FAILED");
    }
}
