using System;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Dialog;

public sealed unsafe partial class DialogService
{
    /// <summary>Regression: focus loss (alt-tab, minimise) mid-drag drops the pointer grab, so the release never comes.
    /// <see cref="CancelGestures"/> ends the move or resize where the last motion left it, clears the alignment grid
    /// (<see cref="Placing"/>) and the owned press, and later motion moves nothing. Oracle: the knob values read
    /// right after the last motion, and the same 100,100 400x230 panel as the resize suite.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void FocusLostSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DialogService.FocusLost.SelfCheck");
        if (ClientApi.Message() != IntPtr.Zero) { check.Skip("a live session would put the checks' replies on the wire"); return; }

        float sx = DialogKnobs.X.V, sy = DialogKnobs.Y.V, sw = DialogKnobs.W.V;
        int sh = DialogKnobs.MaxHeight.V;
        bool sPlaced = DialogKnobs.Placed.V, sLock = DialogKnobs.Lock.V;
        string sLook = UiKnobs.Look.V;
        float sScale = Metrics.Scale;
        bool sSnap = UiKnobs.Snap.V;
        try
        {
            Metrics.Scale = 1f;
            UiKnobs.Snap.V = false;
            DialogKnobs.Lock.V = false;
            UiHost.Alone(() =>
            {
                _ = NewWindow();
                Node(42, 7, new[] { "Yes.", "No." }, 0);
                UiKnobs.Look.V = Theme.LookNative; Theme.Apply();

                // A title drag cut by focus loss.
                DialogKnobs.X.V = 100f; DialogKnobs.Y.V = 100f; DialogKnobs.W.V = 400f;
                DialogKnobs.MaxHeight.V = 200; DialogKnobs.Placed.V = true;
                _frame = new DialogFrame { PanelX = 100f, PanelY = 100f, PanelW = 400f, TitleH = 30f, ContentH = 150f };
                _bodyHPub = 200f; _scroll = 0f;
                check.Expect(OnMouseButton(true, 1, 200, 110) && _grab == Grab.Move && Placing,
                    $"a title press starts a move (grab={_grab})");
                OnMouseMotion(260, 150);
                float mx = DialogKnobs.X.V, my = DialogKnobs.Y.V;
                CancelGestures();
                check.Expect(_grab == Grab.None && !Placing && !_pressConsumed,
                    $"focus loss ends the move and its owned press (grab={_grab}, pressConsumed={_pressConsumed})");
                check.Expect(MathF.Abs(DialogKnobs.X.V - mx) < 0.5f && MathF.Abs(DialogKnobs.Y.V - my) < 0.5f,
                    $"the window stays where the last motion put it ({DialogKnobs.X.V},{DialogKnobs.Y.V} vs {mx},{my})");
                OnMouseMotion(600, 500);
                check.Expect(MathF.Abs(DialogKnobs.X.V - mx) < 0.5f && MathF.Abs(DialogKnobs.Y.V - my) < 0.5f, "motion after focus loss moves nothing");
                check.Expect(!OnMouseButton(false, 1, 600, 500), "the next release is not swallowed by the cut press");

                // A corner resize cut by focus loss.
                DialogKnobs.X.V = 100f; DialogKnobs.Y.V = 100f; DialogKnobs.W.V = 400f; DialogKnobs.MaxHeight.V = 200;
                _frame = new DialogFrame { PanelX = 100f, PanelY = 100f, PanelW = 400f, TitleH = 30f, ContentH = 1000f };
                _scroll = 0f;
                check.Expect(OnMouseButton(true, 1, 496, 326) && _grab == Grab.Resize, $"the corner grip starts a resize (grab={_grab})");
                OnMouseMotion(536, 356);
                float rw = DialogKnobs.W.V;
                int rh = DialogKnobs.MaxHeight.V;
                CancelGestures();
                OnMouseMotion(600, 400);
                check.Expect(_grab == Grab.None && !Placing && MathF.Abs(DialogKnobs.W.V - rw) < 0.5f && DialogKnobs.MaxHeight.V == rh,
                    $"focus loss ends the resize where it stood (w={DialogKnobs.W.V} vs {rw}, mh={DialogKnobs.MaxHeight.V} vs {rh})");
            });
        }
        finally
        {
            _engineOwns = false;
            Close();
            DialogKnobs.X.V = sx; DialogKnobs.Y.V = sy; DialogKnobs.W.V = sw; DialogKnobs.MaxHeight.V = sh;
            DialogKnobs.Placed.V = sPlaced; DialogKnobs.Lock.V = sLock;
            UiKnobs.Look.V = sLook; Theme.Apply();
            Metrics.Scale = sScale;
            UiKnobs.Snap.V = sSnap;
        }

        if (check.Ok) log.Info("DialogService.FocusLost.SelfCheck: passed");
    }
}
