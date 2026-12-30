using System;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Dialog;

public sealed unsafe partial class DialogService
{
    /// <summary>Regression: the dialog resize grip clears the scrollbar in both looks, edges resize their own axis
    /// without stealing scrollbar clicks, and a bare placed flag with zero width does not pin the window to 320 px.
    /// Oracle: hand-calculated panel rects (100,100,400x230) and expected post-drag knob values.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void ResizeSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DialogService.Resize.SelfCheck");
        if (ClientApi.Message() != IntPtr.Zero) { check.Skip("a live session would put the checks' replies on the wire"); return; }

        float sx = DialogKnobs.X.V, sy = DialogKnobs.Y.V, sw = DialogKnobs.W.V;
        int sh = DialogKnobs.MaxHeight.V;
        bool sPlaced = DialogKnobs.Placed.V, sLock = DialogKnobs.Lock.V;
        string sLook = UiKnobs.Look.V;
        float sScale = Metrics.Scale;
        bool sSnap = UiKnobs.Snap.V;
        string sLayout = Setup.SetupKnobs.Layout.V;
        int sVw = TextRig.ViewportW, sVh = TextRig.ViewportH;
        try
        {
            Metrics.Scale = 1f;
            UiKnobs.Snap.V = false;
            DialogKnobs.Lock.V = false;
            UiHost.Alone(() =>
            {
                _ = NewWindow();
                Node(42, 7, new[] { "Yes.", "No." }, 0);

                // Native look + scrollable: bottom-right grip wins over the scrollbar, down-arrow sits above it.
                UiKnobs.Look.V = Theme.LookNative; Theme.Apply();
                DialogKnobs.X.V = 100f; DialogKnobs.Y.V = 100f; DialogKnobs.W.V = 400f;
                DialogKnobs.MaxHeight.V = 200; DialogKnobs.Placed.V = true;
                _frame = new DialogFrame { PanelX = 100f, PanelY = 100f, PanelW = 400f, TitleH = 30f, ContentH = 1000f };
                _bodyHPub = 200f; _scroll = 0f;

                check.Expect(OnMouseButton(true, 1, 496, 326) && _grab == Grab.Resize,
                    $"native scrollable: bottom-right corner grabs resize, not scrollbar (grab={_grab})");
                OnMouseMotion(536, 356);
                OnMouseButton(false, 1, 536, 356);
                check.Expect(MathF.Abs(DialogKnobs.W.V - 440f) < 0.5f && DialogKnobs.MaxHeight.V == 230,
                    $"corner drag resizes width and max height (w={DialogKnobs.W.V}, mh={DialogKnobs.MaxHeight.V})");

                // Reset rect; check down-arrow right above the grip scrolls, and bottom-pinned thumb clears the grip.
                DialogKnobs.W.V = 400f; DialogKnobs.MaxHeight.V = 200;
                _frame = new DialogFrame { PanelX = 100f, PanelY = 100f, PanelW = 400f, TitleH = 30f, ContentH = 1000f };
                _scroll = 0f;
                check.Expect(OnMouseButton(true, 1, 492, 308) && _grab == Grab.None && _scroll > 0f,
                    $"native scrollable: down-arrow above grip scrolls (grab={_grab}, scroll={_scroll})");
                OnMouseButton(false, 1, 492, 308);

                _scroll = 800f;
                bool hasThumb = ScrollGeom(_frame, out float nTop, out float nH, out _);
                check.Expect(hasThumb && nTop + nH <= 330f - ResizeGrip + 0.5f,
                    $"native bottom-pinned thumb clears the grip (bottom={nTop + nH}, limit={330f - ResizeGrip})");

                // Flat look: bottom-pinned thumb clears the grip and corner grabs resize.
                UiKnobs.Look.V = Theme.LookFlat; Theme.Apply();
                hasThumb = ScrollGeom(_frame, out float fTop, out float fH, out _);
                check.Expect(hasThumb && fTop + fH <= 330f - ResizeGrip + 0.5f,
                    $"flat bottom-pinned thumb clears the grip (bottom={fTop + fH}, limit={330f - ResizeGrip})");
                check.Expect(OnMouseButton(true, 1, 496, 326) && _grab == Grab.Resize,
                    $"flat scrollable: bottom-right corner grabs resize (grab={_grab})");
                OnMouseButton(false, 1, 496, 326);

                // Left edge while scrollable: resizes X and W (right edge pinned at 500), leaves MaxHeight alone.
                UiKnobs.Look.V = Theme.LookNative; Theme.Apply();
                DialogKnobs.X.V = 100f; DialogKnobs.W.V = 400f; DialogKnobs.MaxHeight.V = 200;
                _frame = new DialogFrame { PanelX = 100f, PanelY = 100f, PanelW = 400f, TitleH = 30f, ContentH = 1000f };
                check.Expect(OnMouseButton(true, 1, 102, 220) && _grab == Grab.Resize,
                    $"left edge grabs resize while scrollable (grab={_grab})");
                OnMouseMotion(62, 260);
                OnMouseButton(false, 1, 62, 260);
                check.Expect(MathF.Abs(DialogKnobs.X.V - 60f) < 0.5f && MathF.Abs(DialogKnobs.W.V - 440f) < 0.5f
                             && DialogKnobs.MaxHeight.V == 200,
                    $"left edge drag pins right edge and keeps MaxHeight (x={DialogKnobs.X.V}, w={DialogKnobs.W.V}, mh={DialogKnobs.MaxHeight.V})");

                // Bottom edge while scrollable: resizes MaxHeight only.
                DialogKnobs.X.V = 100f; DialogKnobs.W.V = 400f; DialogKnobs.MaxHeight.V = 200;
                _frame = new DialogFrame { PanelX = 100f, PanelY = 100f, PanelW = 400f, TitleH = 30f, ContentH = 1000f };
                check.Expect(OnMouseButton(true, 1, 250, 328) && _grab == Grab.Resize,
                    $"bottom edge grabs resize (grab={_grab})");
                OnMouseMotion(300, 378);
                OnMouseButton(false, 1, 300, 378);
                check.Expect(MathF.Abs(DialogKnobs.W.V - 400f) < 0.5f && DialogKnobs.MaxHeight.V == 250,
                    $"bottom edge drag changes MaxHeight only (w={DialogKnobs.W.V}, mh={DialogKnobs.MaxHeight.V})");

                // Right edge: steals nothing over a visible scrollbar, resizes W when no scrollbar is shown.
                DialogKnobs.W.V = 400f; DialogKnobs.MaxHeight.V = 200;
                _frame = new DialogFrame { PanelX = 100f, PanelY = 100f, PanelW = 400f, TitleH = 30f, ContentH = 1000f };
                _scroll = 800f;
                OnMouseButton(true, 1, 498, 200);
                check.Expect(_grab != Grab.Resize, $"right edge over visible scrollbar does not resize (grab={_grab})");
                OnMouseButton(false, 1, 498, 200);

                _frame = new DialogFrame { PanelX = 100f, PanelY = 100f, PanelW = 400f, TitleH = 30f, ContentH = 150f };
                check.Expect(OnMouseButton(true, 1, 498, 220) && _grab == Grab.Resize,
                    $"right edge without scrollbar grabs resize (grab={_grab})");
                OnMouseMotion(558, 260);
                OnMouseButton(false, 1, 558, 260);
                check.Expect(MathF.Abs(DialogKnobs.W.V - 460f) < 0.5f && DialogKnobs.MaxHeight.V == 200,
                    $"right edge drag changes width only (w={DialogKnobs.W.V}, mh={DialogKnobs.MaxHeight.V})");

                // Locked window: no edge/corner resize, scrollbar gets full body height.
                DialogKnobs.Lock.V = true;
                check.Expect(MathF.Abs(ScrollTrackH(200f) - 200f) < 0.1f, "locked window gives scrollbar the full body height");
                OnMouseButton(true, 1, 496, 326);
                check.Expect(_grab == Grab.None, $"locked window refuses corner resize (grab={_grab})");
                OnMouseButton(false, 1, 496, 326);

                // Bare dialog.placed=1 with W=0 is ignored (heals corrupted placement from un-restored self-checks).
                DialogKnobs.Placed.V = true; DialogKnobs.W.V = 0f;
                check.Expect(!HasPlacement, "placed=1 with w=0 is not treated as a saved placement");
                DialogKnobs.W.V = 400f;
                check.Expect(HasPlacement, "placed=1 with w>0 is a saved placement");

                // Unplaced dialog at UI scale 3.0 on 1920x1080 scales width/height cleanly within the viewport.
                Metrics.Scale = 3f;
                TextRig.ViewportW = 1920; TextRig.ViewportH = 1080;
                DialogKnobs.Placed.V = false;
                DialogKnobs.MaxHeight.V = DialogKnobs.MaxHeight.Default;
                var scaledAtlas = new GlyphAtlas { LineHeight = 54f, Ascent = 42f, SpaceAdvance = 14f };
                for (int cp = 32; cp < 127; cp++) scaledAtlas.SetTestGlyph(cp, cp == ' ' ? 14f : 26f);
                _built.TestFace = scaledAtlas;
                _npcText = "Greetings, traveller! Welcome to Neverwinter.";
                Node(42, 8, new[] { "Continue.", "Farewell." }, 0);
                DialogFrame? df = _frame;
                float effMaxH = df != null ? EffectiveMaxBodyH(1080, df.TitleH) : 0f;
                check.Expect(df != null && df.PanelX >= 0f && df.PanelX + df.PanelW <= 1920.01f
                             && df.PanelY >= 0f && df.PanelY + df.TitleH + effMaxH <= 1080.01f && df.NpcW > 100f,
                    $"scale 3.0 unplaced on 1080p fits viewport ({df?.PanelX},{df?.PanelY} {df?.PanelW}x{(df != null ? df.TitleH + effMaxH : 0f)}, npcW={df?.NpcW})");

                // Until the player moves it, a layout like the game's opens it where the game does: the top left corner.
                Setup.SetupKnobs.Layout.V = Setup.SetupKnobs.Native;
                Rebuild();
                df = _frame;
                check.Expect(df is { PanelX: 0f, PanelY: 0f }, $"like the game: the window opens at the top left ({df?.PanelX},{df?.PanelY})");
            });
        }
        finally
        {
            _built.TestFace = null;
            TextRig.ViewportW = sVw; TextRig.ViewportH = sVh;
            _engineOwns = false;
            Close();
            DialogKnobs.X.V = sx; DialogKnobs.Y.V = sy; DialogKnobs.W.V = sw; DialogKnobs.MaxHeight.V = sh;
            DialogKnobs.Placed.V = sPlaced; DialogKnobs.Lock.V = sLock;
            UiKnobs.Look.V = sLook; Theme.Apply();
            Metrics.Scale = sScale;
            UiKnobs.Snap.V = sSnap;
            Setup.SetupKnobs.Layout.V = sLayout;
        }

        if (check.Ok) log.Info("DialogService.Resize.SelfCheck: passed");
    }
}
