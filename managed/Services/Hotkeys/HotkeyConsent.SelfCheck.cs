using System;
using System.Text;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Hotkeys;

/// <summary>Off-device checks for the hotkey consent prompt: key label formatting, z-order above NUI and CX windows
/// on both Alloy and vanilla render paths, pointer/wheel capture ahead of NUI, Escape/Enter key semantics, and
/// zero-alloc steady emit. Oracle: hand-written labels, frame letters, and expected modal outcomes.</summary>
internal static class HotkeyConsentLabels
{
    private const uint KeyEscape = 0x1B, KeyReturn = 0x0D, KeySpace = 0x20;   // not-an-offset: SDL keycodes

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "HotkeyConsentLabels.SelfCheck");
        string shift = HotkeyConsent.KeyName(0x400000E1);  // not-an-offset: SDL key code
        string chord = HotkeyConsent.KeyName(HotkeyProtocol.ModCtrl | 'f');
        string unknown = HotkeyConsent.KeyName(0x40000000);  // not-an-offset: SDL key code
        check.Expect(shift == "Left Shift", $"Left Shift reads as its name: '{shift}'");
        check.Expect(chord == "Ctrl+F", $"Ctrl with F reads Ctrl+F: '{chord}'");
        check.Expect(unknown == "key 1073741824", $"a code no table names reads as its number, never blank: '{unknown}'");

        ModalLayerAndInputChecks(check);
        SteadyEmitAllocCheck(check);

        log.Info(check.Ok ? "HotkeyConsentLabels.SelfCheck: passed" : "HotkeyConsentLabels.SelfCheck: FAILED");
        return check.Ok;
    }

    private static void ModalLayerAndInputChecks(Checker check)
    {
        UiHost.Alone(() =>
        {
            var letters = new StringBuilder();
            var modal = new HotkeyConsentModal();
            byte outcome = HotkeyConsentModal.OutcomeNone;
            Window? consentWin = null;

            _ = new Window(0, 0, 1280, 720) { Layer = UiLayer.BelowNui, DrawContent = () => letters.Append('d') };
            _ = new Window(0, 0, 1280, 720) { Layer = UiLayer.AboveNui, DrawContent = () => letters.Append('a') };
            consentWin = HotkeyConsent.NewWindow(
                modal,
                o =>
                {
                    outcome = o;
                    HotkeyConsent.CloseWindow(modal, consentWin);
                },
                () => { if (modal.Open) letters.Append('C'); },
                static () => true);

            var face = new GlyphAtlas { LineHeight = 18f, Ascent = 14f };
            modal.Show("Ctrl+F, Mouse Right", "Yes", "No");
            modal.EnsureLayout(face, 1280f, 720f, 1f, 1);
            HotkeyConsent.OpenWindow(consentWin);

            // 1. Draws above vanilla panels (P), BelowNui (d), server NUI (N), and AboveNui (a), under cursor overlay (O).
            string alloyOrder = FrameLetters.Alloy(letters, "P", "O");
            string glOrder = FrameLetters.Gl(letters, "P", "O");
            check.Expect(alloyOrder == "PdNaCO", $"Alloy draws consent modal over panels, NUI, and AboveNui windows: {alloyOrder}");
            check.Expect(glOrder == "PdNaCO", $"Vanilla/GL draws consent modal over panels, NUI, and AboveNui windows: {glOrder}");

            // 2. Backdrop click over an overlapping NUI window is captured without closing or confirming.
            var overNui = new UiInputService.PointerUnder(Nui: true, Gui: true, MenuOurs: false);
            var bgDown = UiInputService.RoutePress(1, 10, 10, overNui);
            var bgUp = UiInputService.RouteRelease(1, 10, 10, overNui);
            var wheel = UiInputService.RouteWheel(1, 10, 10, overNui);
            check.Expect(bgDown == UiInputService.PointerOutcome.Taken && bgUp == UiInputService.PointerOutcome.Taken
                         && wheel == UiInputService.PointerOutcome.Taken && modal.Open && outcome == HotkeyConsentModal.OutcomeNone,
                         "backdrop clicks and wheel over NUI are absorbed without closing or deciding");

            // 3. Clicking Yes over an overlapping NUI window reaches Yes and allows.
            RustHost.RustConsentLayout l = modal.Layout;
            int yesX = (int)((l.YesBtn.X0 + l.YesBtn.X1) * 0.5f);
            int yesY = (int)((l.YesBtn.Y0 + l.YesBtn.Y1) * 0.5f);
            var yesDown = UiInputService.RoutePress(1, yesX, yesY, overNui);
            var yesUp = UiInputService.RouteRelease(1, yesX, yesY, overNui);
            check.Expect(yesDown == UiInputService.PointerOutcome.Taken && yesUp == UiInputService.PointerOutcome.Taken
                         && outcome == HotkeyConsentModal.OutcomeAllow && !modal.Open
                         && !consentWin.SuppressChords && !consentWin.WantsKeyboard,
                         $"Yes click over NUI allows and releases modal state: outcome={outcome} open={modal.Open}");

            // 4. Clicking No over an overlapping NUI window reaches No and denies.
            outcome = HotkeyConsentModal.OutcomeNone;
            modal.Show("Ctrl+F", "Yes", "No");
            modal.EnsureLayout(face, 1280f, 720f, 1f, 1);
            HotkeyConsent.OpenWindow(consentWin);
            l = modal.Layout;
            int noX = (int)((l.NoBtn.X0 + l.NoBtn.X1) * 0.5f);
            int noY = (int)((l.NoBtn.Y0 + l.NoBtn.Y1) * 0.5f);
            var noDown = UiInputService.RoutePress(1, noX, noY, overNui);
            var noUp = UiInputService.RouteRelease(1, noX, noY, overNui);
            check.Expect(noDown == UiInputService.PointerOutcome.Taken && noUp == UiInputService.PointerOutcome.Taken
                         && outcome == HotkeyConsentModal.OutcomeDeny && !modal.Open,
                         $"No click over NUI denies and closes: outcome={outcome} open={modal.Open}");

            // 5. Enter/Space never confirm; Escape denies before closing an underlying server NUI window.
            outcome = HotkeyConsentModal.OutcomeNone;
            modal.Show("Ctrl+F", "Yes", "No");
            modal.EnsureLayout(face, 1280f, 720f, 1f, 1);
            HotkeyConsent.OpenWindow(consentWin);
            var escEnv = new UiInputService.EscUnder(StockModal: false, Cutscene: false, Nuklear: IntPtr.Zero);
            bool enterSwallowed = UiInputService.RouteKeyDown(KeyReturn, 0, nuiEdit: false, escEnv);
            bool spaceSwallowed = UiInputService.RouteKeyDown(KeySpace, 0, nuiEdit: false, escEnv);
            check.Expect(enterSwallowed && spaceSwallowed && modal.Open && outcome == HotkeyConsentModal.OutcomeNone,
                         "Enter and Space are swallowed without confirming");
            bool escTaken = UiInputService.PumpKeyDown(KeyEscape, 0, escEnv);
            check.Expect(escTaken && !modal.Open && outcome == HotkeyConsentModal.OutcomeDeny
                         && !consentWin.SuppressChords && !consentWin.WantsKeyboard,
                         $"Escape denies and closes modal: taken={escTaken} outcome={outcome} open={modal.Open}");
        });
    }

    private static void SteadyEmitAllocCheck(Checker check)
    {
        var modal = new HotkeyConsentModal();
        modal.Show("Ctrl+F, Mouse Right, Alt+1, Shift+Q", "Yes", "No");
        var face = new GlyphAtlas { LineHeight = 18f, Ascent = 14f };
        var b = new VertexBatch(0f, 0f);
        modal.Emit(b, UiChrome.FlatOnly, face, 1280f, 720f, 1f, 1);
        check.Expect(b.VertexCount > 0 && modal.LayoutValid, $"modal emits geometry ({b.VertexCount} verts)");

        AllocMark before = AllocMark.Start();
        for (int i = 0; i < 50; i++)
        {
            b.Clear();
            modal.DrawScrim(b, 1280f, 720f);
            b.Clear();
            modal.Emit(b, UiChrome.FlatOnly, face, 1280f, 720f, 1f, 1);
        }
        check.Expect(before.Delta() == 0, $"warm emit allocates nothing (allocated {before.Delta()} B)");
    }
}
