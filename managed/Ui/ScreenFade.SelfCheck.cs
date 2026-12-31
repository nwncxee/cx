using System;
using System.Text;
using CX.Framework;
using CX.Services.Chat;
using CX.Services.Dialog;
using CX.Services.Inventory;
using CX.Services.Quickbar;

namespace CX.Ui;

/// <summary>Screen fade (<c>FadeToBlack</c> / <c>BlackScreen</c>): HUD windows drop under the engine's panel pass
/// (where <c>CGuiFadePanel</c> paints its black quad) and yield input while <see cref="GameGate.ScreenFade"/> is set,
/// while menu/options chrome, conversations and NUI-attached windows remain above the fade.</summary>
internal static class ScreenFadeSelfCheck
{
    private readonly struct TraceSink(StringBuilder log) : IGuiFrameSink
    {
        public bool Windows(UiLayer layer) { UiHost.DrawFrame(layer); return true; }
        public bool Panels() { log.Append('P'); return true; }
        public bool Nui() { log.Append('N'); return true; }
        public bool Overlays() { log.Append('O'); return true; }
    }

    private readonly struct TraceNkSink(StringBuilder log) : INkFrameSink
    {
        public void Windows(UiLayer from, UiLayer to)
        {
            for (UiLayer l = from; l <= to; l++) UiHost.DrawFrame(l);
        }
        public void Nui() => log.Append('N');
    }

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ScreenFade.SelfCheck");
        bool prevFade = GameGate.ScreenFade;
        try
        {
            // 1. GuiFrame draw order: HUD content, AboveNui, PopupOpen and DrawOver move before Panels() while
            // ScreenFade is set, whereas AboveScreenFade windows stay after Panels().
            UiHost.Alone(() =>
            {
                var trace = new StringBuilder();
                _ = new Window(0, 0, 100, 100)
                {
                    Layer = UiLayer.BelowNui,
                    DrawContent = () => trace.Append('b'),
                    DrawOver = () => trace.Append('t'),
                };
                _ = new Window(0, 0, 100, 100)
                {
                    Layer = UiLayer.AboveNui,
                    PopupOpen = static () => true,
                    DrawContent = () => trace.Append('a'),
                };
                _ = new Window(0, 0, 100, 100)
                {
                    Layer = UiLayer.AboveNui,
                    AboveScreenFade = true,
                    DrawContent = () => trace.Append('m'),
                    DrawOver = () => trace.Append('k'),
                };

                GameGate.ScreenFade = false;
                trace.Clear();
                GuiFrame.Draw(new TraceSink(trace), windows: true);
                string normal = trace.ToString();
                int pNorm = normal.IndexOf('P');
                check.Expect(normal.IndexOf('b') > pNorm && normal.IndexOf('a') > pNorm
                             && normal.IndexOf('t') > pNorm && normal.IndexOf('m') > pNorm && normal.IndexOf('k') > pNorm,
                             $"without ScreenFade every HUD and menu window paints after Panels: {normal}");

                GameGate.ScreenFade = true;
                trace.Clear();
                GuiFrame.Draw(new TraceSink(trace), windows: true);
                string faded = trace.ToString();
                int pFade = faded.IndexOf('P');
                check.Expect(faded.IndexOf('b') >= 0 && faded.IndexOf('b') < pFade
                             && faded.IndexOf('a') >= 0 && faded.IndexOf('a') < pFade
                             && faded.IndexOf('t') >= 0 && faded.IndexOf('t') < pFade,
                             $"with ScreenFade active, BelowNui/AboveNui/PopupOpen HUD windows and their DrawOver paint before Panels (under CGuiFadePanel): {faded}");
                check.Expect(faded.IndexOf('m') > pFade && faded.IndexOf('k') > pFade,
                             $"with ScreenFade active, AboveScreenFade windows and their DrawOver stay after Panels: {faded}");

                // Alloy-off (GL) frame order: world view paints UnderGui before CGuiMan panels, flush paints the rest.
                trace.Clear();
                bool worldDrawn = false;
                var nk = new TraceNkSink(trace);
                NkFrame.World(nk, ref worldDrawn);
                trace.Append('P');
                NkFrame.Flush(nk, worldDrawn);
                string glFaded = trace.ToString();
                int pGl = glFaded.IndexOf('P');
                check.Expect(glFaded.IndexOf('b') < pGl && glFaded.IndexOf('a') < pGl && glFaded.IndexOf('t') < pGl
                             && glFaded.IndexOf('m') > pGl && glFaded.IndexOf('k') > pGl,
                             $"Alloy-off frame places faded HUD before panels and AboveScreenFade after panels: {glFaded}");

                GameGate.ScreenFade = false;
                trace.Clear();
                GuiFrame.Draw(new TraceSink(trace), windows: true);
                string restored = trace.ToString();
                check.Expect(restored == normal, $"clearing ScreenFade restores normal band order: {restored} vs {normal}");
            });

            // 2. Input, hover, cursor and keyboard suppression during ScreenFade + clean pointer-grab release.
            UiHost.Alone(() =>
            {
                int clicks = 0, releases = 0, moves = 0, wheels = 0, keys = 0, texts = 0;
                var hud = new Window(0, 0, 100, 100)
                {
                    Layer = UiLayer.AboveNui,
                    CapturesPointer = true,
                    Resizable = true,
                    WantsKeyboard = true,
                    SuppressChords = true,
                    OnMouseButton = (down, _, _, _) => { if (down) clicks++; else releases++; return true; },
                    OnMouseMotion = (_, _) => { moves++; return true; },
                    OnMouseWheel = _ => { wheels++; return true; },
                    OnKey = (_, _) => { keys++; return true; },
                    OnText = _ => texts++,
                };
                int menuKeys = 0;
                var menu = new Window(0, 0, 100, 100)
                {
                    Layer = UiLayer.AboveNui,
                    AboveScreenFade = true,
                    OnKey = (k, _) => { if (k == 27) { menuKeys++; return true; } return false; },
                };

                GameGate.ScreenFade = false;
                check.Expect(!UiHost.AnyFreesCursor, "a HUD window with nothing for Esc to close leaves the action camera its cursor");
                hud.EscArea = () => null;
                check.Expect(!UiHost.AnyFreesCursor, "a closed window leaves the action camera its cursor");
                hud.EscArea = () => (0f, 0f, 100f, 100f);
                check.Expect(UiHost.AnyFreesCursor, "a window Esc would close frees the action camera's cursor");
                GameGate.ScreenFade = true;
                check.Expect(!UiHost.AnyFreesCursor, "a window under a screen fade does not free it");
                GameGate.ScreenFade = false;
                hud.EscArea = null;
                hud.FreesCursor = () => true;
                check.Expect(UiHost.AnyFreesCursor, "a window that asks for the cursor frees it");
                hud.FreesCursor = null;
                check.Expect(UiHost.DispatchMouseButton(true, 1, 50, 50) && clicks == 1 && UiHost.HasPointerGrab,
                             "HUD window takes pointer press and grab before fade starts");

                GameGate.ScreenFade = true;
                check.Expect(UiHost.HitTest(50, 50) == menu && UiHost.PickCursor(98, 98) == CursorKind.Default,
                             "faded HUD window is skipped by HitTest and does not drive resize/move cursor");
                check.Expect(!UiHost.OverGuiAt(50, 50), "faded HUD window does not claim OverGuiAt");
                check.Expect(!UiHost.AnyKeyboardOwner && !UiHost.AnySuppressChords && !UiHost.AnyBlocksActionCamera,
                             "faded HUD window does not hold keyboard or chord-suppression gates");
                check.Expect(!UiHost.DispatchMouseMotion(50, 50) && moves == 0, "faded HUD window ignores pointer motion");
                check.Expect(!UiHost.DispatchMouseWheel(1, px: 50, py: 50) && wheels == 0, "faded HUD window ignores wheel");
                check.Expect(!UiHost.DispatchText(IntPtr.Zero) && texts == 0, "faded HUD window ignores text input");
                check.Expect(UiHost.DispatchKey(27, 0) && keys == 0 && menuKeys == 1,
                             "key events bypass faded HUD window and reach AboveScreenFade window");
                check.Expect(UiHost.DispatchKeyPumpSwallow(27, 0) && keys == 0 && menuKeys == 2,
                             "pump-level Escape bypasses faded HUD window");
                // Release of an already-held drag still lands cleanly so no grab sticks across a fade.
                check.Expect(UiHost.DispatchMouseButton(false, 1, 50, 50) && releases == 1 && !UiHost.HasPointerGrab,
                             "in-flight pointer grab still releases cleanly after ScreenFade begins");
                check.Expect(!UiHost.DispatchMouseButton(true, 1, 50, 50) && clicks == 1,
                             "new pointer press does not reach faded HUD window");
            });

            // 3. Real service windows: Chat (Below + Above), Quickbar and Inventory drop under ScreenFade,
            // while Dialog and KnobPanel remain above it.
            UiHost.Alone(() =>
            {
                var (chatBelow, chatAbove) = ChatService.NewSurfaces();
                Window quickbar = QuickbarService.NewWindow();
                Window inv = InventoryService.NewWindow();
                Window dialog = DialogService.NewWindow();
                Window settings = KnobPanelService.NewWindow(new KnobPanel());

                GameGate.ScreenFade = true;
                check.Expect(chatBelow.Band == UiLayer.UnderGui && chatAbove.Band == UiLayer.UnderGui,
                             $"both Chat surfaces drop to UnderGui during ScreenFade ({chatBelow.Band}, {chatAbove.Band})");
                check.Expect(quickbar.Band == UiLayer.UnderGui && inv.Band == UiLayer.UnderGui,
                             $"Quickbar and Inventory drop to UnderGui during ScreenFade ({quickbar.Band}, {inv.Band})");
                check.Expect(dialog.Band != UiLayer.UnderGui && settings.Band != UiLayer.UnderGui,
                             $"Dialog and Settings stay above ScreenFade ({dialog.Band}, {settings.Band})");
            });
        }
        finally { GameGate.ScreenFade = prevFade; }

        log.Info(check.Ok ? "ScreenFade.SelfCheck: passed" : "ScreenFade.SelfCheck: FAILED");
    }
}
