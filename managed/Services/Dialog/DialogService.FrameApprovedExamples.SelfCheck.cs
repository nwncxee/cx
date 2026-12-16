using System;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Dialog;

public sealed unsafe partial class DialogService
{
    /// <summary>Approved examples for the conversation window on the framework mover (<see cref="NewFrame"/>) and its
    /// body's scroll column: a title drag moves the window by the pointer's travel and keeps it there, a lock holds it,
    /// the wheel scrolls three lines, and the draw thread's clamp is the scroll the next input starts from. Oracle:
    /// positions worked by hand over the resize suite's 100,100 400-wide panel (30 px title, 200 px body) at scale 1
    /// with snapping off.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void FrameApprovedExamplesSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DialogService.FrameApprovedExamples.SelfCheck");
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
            UiKnobs.Look.V = Theme.LookFlat; Theme.Apply();
            UiHost.Alone(() =>
            {
                _ = NewWindow();
                Node(42, 7, new[] { "Yes.", "No." }, 0);
                DialogKnobs.X.V = 100f; DialogKnobs.Y.V = 100f; DialogKnobs.W.V = 400f;
                DialogKnobs.MaxHeight.V = 200; DialogKnobs.Placed.V = true;
                _bodyHPub = 200f; _scroll = 0f;

                // Given an open conversation window at 100,100 with snapping off
                // When the player drags its title 60 px right and 40 px down and lets go
                // Then the window sits at 160,140 and nothing is left grabbed
                _frame = new DialogFrame { PanelX = 100f, PanelY = 100f, PanelW = 400f, TitleH = 30f, ContentH = 150f };
                bool took = OnMouseButton(true, 1, 200, 110);
                OnMouseMotion(260, 150);
                OnMouseButton(false, 1, 260, 150);
                check.Expect(took && MathF.Abs(DialogKnobs.X.V - 160f) < 0.5f && MathF.Abs(DialogKnobs.Y.V - 140f) < 0.5f
                             && _grab == Grab.None && !Placing && !_ptr.Frame.Active,
                    $"a title drag moves the window by the pointer's travel (at {DialogKnobs.X.V},{DialogKnobs.Y.V}, grab={_grab})");

                // Given the window locked in place
                // When the player drags its title
                // Then it stays where it was
                DialogKnobs.Lock.V = true;
                _frame = new DialogFrame { PanelX = 160f, PanelY = 140f, PanelW = 400f, TitleH = 30f, ContentH = 150f };
                OnMouseButton(true, 1, 260, 150);
                Grab lockedGrab = _grab;
                OnMouseMotion(360, 250);
                OnMouseButton(false, 1, 360, 250);
                check.Expect(lockedGrab != Grab.Move && MathF.Abs(DialogKnobs.X.V - 160f) < 0.5f && MathF.Abs(DialogKnobs.Y.V - 140f) < 0.5f,
                    $"a locked window does not move (at {DialogKnobs.X.V},{DialogKnobs.Y.V}, grab={lockedGrab})");
                DialogKnobs.Lock.V = false;

                // Given a conversation of 1000 px in the 200 px body, scrolled to the top
                // When the player turns the wheel one notch toward them over the body
                // Then the text scrolls three lines of the window's face (18 px lines without one)
                var tall = new DialogFrame { PanelX = 160f, PanelY = 140f, PanelW = 400f, TitleH = 30f, ContentH = 1000f };
                _frame = tall;
                _scroll = 0f;
                OnMouseMotion(300, 250);   // the wheel scrolls the body under the last pointer
                float step = (Face()?.LineHeight ?? 18f) * 3f;
                check.Expect(OnMouseWheel(-1) && MathF.Abs(_scroll - step) < 0.01f, $"a wheel notch scrolls three lines ({_scroll} vs {step})");

                // Given the text scrolled to its end (800 px)
                // When the draw thread eases the body to 400 px and clamps the scroll to the new end
                // Then the next wheel notch scrolls on from 600 px, not from the stale 800
                _scroll = 800f;
                lock (_built.Sync) SyncScroll(tall, 400f);
                float clamped = _scroll;
                OnMouseWheel(1);
                check.Expect(MathF.Abs(clamped - 600f) < 0.01f && MathF.Abs(_scroll - (600f - step)) < 0.01f,
                    $"input reads the draw's clamp (clamped={clamped}, after a notch={_scroll})");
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

        if (check.Ok) log.Info("DialogService.FrameApprovedExamples.SelfCheck: passed");
    }
}
