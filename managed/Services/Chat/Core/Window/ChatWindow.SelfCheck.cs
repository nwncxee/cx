using System.Collections.Generic;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Chat.Core;

public sealed partial class ChatWindow
{
    /// <summary>chat.stretchtop: a 12 px grab bar over the tab row stretches a 400 x 300 window at (100, 100) from its
    /// bottom edge at 400, between the minimum height and the screen's top, locked or not; off, there is no bar and the tabs
    /// start at the window's top.</summary>
    private static void StretchTopCheck(Checker check, Tab[] tabs)
    {
        bool saved = ChatKnobs.StretchTop.V;
        try
        {
            ChatWindow Drag(float pressY, float toY, bool locked = false)
            {
                var w = new ChatWindow(100, 100, 400, 300, tabs) { Locked = locked };
                w.MouseDown(100 + w.TabW + 5, pressY);
                w.MouseMove(100 + w.TabW + 5, toY);
                w.MouseUp(0, 0);
                return w;
            }

            ChatKnobs.StretchTop.V = false;
            ChatWindow off = Drag(103, 53);
            check.Expect(off.Y == 100 && off.H == 300 && off.ActiveTab == 1, "stretchtop off: the top is the tabs'");

            ChatKnobs.StretchTop.V = true;
            ChatWindow up = Drag(103, 53);
            check.Expect(up.X == 100 && up.W == 400 && up.Y == 50 && up.H == 350 && up.ActiveTab == 0,
                $"stretchtop: dragging the bar up 50 grows it upward ({up.Y},{up.H})");
            ChatWindow top = Drag(103, 0);
            check.Expect(top.Y == 0 && top.H == 400, $"stretchtop: stops at the screen's top, the bottom still ({top.Y},{top.H})");
            ChatWindow down = Drag(103, 900);
            check.Expect(down.H == MinH && down.Y == 400 - MinH, $"stretchtop: stops at the minimum height ({down.Y},{down.H})");
            ChatWindow tab = Drag(120, 70);
            check.Expect(tab.Y == 100 && tab.H == 300 && tab.ActiveTab == 1, "stretchtop: a tab still selects under the bar");
            tab.BodyRect(out _, out float by, out _, out float bh);
            check.Expect(by == 140 && bh == 257, $"stretchtop: the text starts under the bar and the tabs ({by},{bh})");
            check.Expect(tab.OverGear(490, 130) && !tab.OverGear(490, 105), "stretchtop: the gear sits in the tab row, the bar over it is the bar's");
            check.Expect(!tab.GrabHot && tab.SetHoverTab(300, 105, default) && tab.GrabHot && !tab.SetHoverTab(301, 105, default)
                && tab.SetHoverTab(300, 200, default) && !tab.GrabHot, "stretchtop: the bar lights while the pointer is on it");
            ChatWindow held = Drag(103, 53, locked: true);
            check.Expect(held.Y == 50 && held.H == 350 && held.ActiveTab == 0, $"stretchtop: a locked window stretches by the bar ({held.Y},{held.H})");
            ChatWindow heldTab = Drag(120, 70, locked: true);
            heldTab.MouseDown(498, 398); heldTab.MouseMove(550, 450); heldTab.MouseUp(0, 0);
            check.Expect(heldTab.X == 100 && heldTab.Y == 100 && heldTab.W == 400 && heldTab.H == 300 && heldTab.ActiveTab == 1,
                "stretchtop: a locked window's tabs select, its grip does not resize");
        }
        finally { ChatKnobs.StretchTop.V = saved; }
    }

    /// <summary>Off-device proof of the drag/resize/tab/scroll state machine.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        var tabs = new[] { new Tab("All", 0xffffffff), new Tab("Talk", 0x001) };
        var win = new ChatWindow(100, 100, 400, 300, tabs);
        check.Expect(win.BgOpacity == 0.74f, "new window defaults to 0.74 background opacity");

        // move: grab the empty tab-bar area (past both tabs), drag +50/+30
        check.Expect(win.MouseDown(100 + 2 * win.TabW + 5, 105), "down on move handle");
        check.Expect(win.Dragging, "dragging after move-grab");
        win.MouseMove(100 + 2 * win.TabW + 55, 135);
        check.Expect(win.X == 150 && win.Y == 130, "moved by drag delta");
        check.Expect(win.MouseUp(0, 0) && !win.Dragging, "release ends move");

        // resize: grab bottom-right grip, drag out +100/+80
        float rx = win.X + win.W, ry = win.Y + win.H;
        check.Expect(win.MouseDown(rx - 2, ry - 2), "down on resize grip");
        win.MouseMove(rx + 98, ry + 78);
        check.Expect(win.W == 500 && win.H == 380, "resized by drag delta");
        win.MouseUp(0, 0);

        // resize honours the minimum size
        var small = new ChatWindow(0, 0, MinW, MinH, tabs);
        small.MouseDown(MinW - 2, MinH - 2);
        small.MouseMove(-500, -500);
        check.Expect(small.W == MinW && small.H == MinH, "resize clamped to minimum");
        small.MouseUp(0, 0);

        StretchTopCheck(check, tabs);

        // tab switch: click the second tab region -> switches, drag only after threshold
        check.Expect(win.MouseDown(win.X + win.TabW + 5, win.Y + 5), "down on tab 1");
        check.Expect(win.ActiveTab == 1 && !win.TabDragActive, "tab press switches but does not start drag yet");
        win.MouseMove(win.X + win.TabW + 5 + TabDragThreshold + 1, win.Y + 5);
        check.Expect(win.TabDragActive, "drag activates after moving past threshold");
        win.MouseUp(0, 0);

        // scroll: pixel offset up, then over-scroll down clamps at the bottom (low end clamped here; the
        // renderer clamps the high end once it knows the content height)
        win.ActiveTab = 0; win.Active.ScrollPx = 0f;
        win.ScrollByPx(50f); check.Expect(win.Active.ScrollPx == 50f, "scroll up by pixels");
        win.ScrollByPx(-80f); check.Expect(win.Active.ScrollPx == 0f, "scroll clamps at bottom");

        // scrollbar thumb: geometry + absolute-anchor drag (against renderer-written ContentH/ViewH). ViewH
        // is the real body height (frame minus tab bar) so the thumb/resize-grip separation is exercised.
        win.ViewH = win.H - TabBarH; win.ContentH = win.ViewH * 3f;   // 3x overflow, MaxScroll = 2*ViewH
        win.Active.ScrollPx = 0f;
        check.Expect(win.ThumbRect(out float tt0, out float th0), "thumb shown when content overflows");
        // Bug fix: at ScrollPx 0 (bottom-pinned) the thumb must clear the resize grip -- they used to share
        // the bottom-right corner and steal each other's clicks.
        check.Expect(tt0 + th0 <= win.Y + win.H - ResizeGrip + 0.5f, "bottom-pinned thumb clears the resize grip");
        check.Expect(win.MouseDown(win.X + win.W - 3, win.Y + win.H - 3), "grip-corner press consumed");
        check.Expect(!win.ScrollDragging, "grip-corner press is a resize, not a scroll");
        win.MouseUp(0, 0);
        // absolute-anchor drag: grab the thumb, drag up the full track travel -> oldest.
        win.Active.ScrollPx = 0f;
        check.Expect(win.ThumbRect(out float tt1, out float th1), "thumb still shown");
        float travel = win.SbTrackH - th1;
        check.Expect(win.MouseDown(win.X + win.W - 3, tt1 + 2), "down on thumb grabs the scrollbar");
        check.Expect(win.ScrollDragging, "scroll-dragging after thumb grab");
        win.MouseMove(win.X + win.W - 3, tt1 + 2 - travel);
        check.Expect(System.Math.Abs(win.Active.ScrollPx - win.MaxScroll) < 0.5f, "drag up maps to MaxScroll (oldest)");
        win.MouseUp(0, 0);
        win.ContentH = 100f; win.ViewH = 300f;   // content fits -> no thumb, no divide blow-up
        check.Expect(!win.ThumbRect(out _, out _), "no thumb when content fits");
        win.ContentH = 0f; win.ViewH = 0f; win.Active.ScrollPx = 0f;   // leave state clean

        // channel dropdown: the strip is the frame's bottom row, only while typing.
        win.FooterVisible = true;
        float sy = win.StripTop;                                  // top of the strip
        check.Expect(win.MouseDown(win.X + 5, sy + 5), "click dropdown button consumes");
        check.Expect(win.ChannelListOpen, "dropdown opens");
        // list stacks upward: item 2 (Whisper) sits at StripTop - 3*FooterH .. -2*FooterH
        float item2Y = sy - FooterH * 3 + 2;
        check.Expect(win.MouseDown(win.X + 5, item2Y), "click list item consumes");
        check.Expect(!win.ChannelListOpen && win.SendChannel == Channel.Whisper, "item selected + list closed");
        // opening then clicking off the list dismisses without changing the channel
        win.MouseDown(win.X + 5, sy + 5); check.Expect(win.ChannelListOpen, "reopen");
        win.MouseDown(win.X + win.W - 5, win.Y + win.H - 5); check.Expect(!win.ChannelListOpen, "click-off dismisses");
        check.Expect(win.SendChannel == Channel.Whisper, "channel unchanged on dismiss");

        // Input-on-top: the strip is the row under the tab bar; the button is at StripTop, the list stacks
        // DOWNWARD from under the strip over the body (the opposite of below-mode).
        float yWas = win.Y;
        win.SendChannel = Channel.Talk; win.InputOnTop = true; win.Y = 100f;
        float syT = win.StripTop;
        check.Expect(System.Math.Abs(syT - 128f) < 0.001f, "above-mode strip sits under the 28 px tab bar of the window at y 100");
        check.Expect(System.Math.Abs(win.ChannelItemTop(0) - 156f) < 0.001f, "above: the list opens under the 28 px strip, not over it");
        check.Expect(win.MouseDown(win.X + 5, syT + 5), "above: dropdown button consumes");
        check.Expect(win.ChannelListOpen, "above: dropdown opens");
        float item2YT = win.ChannelItemTop(2) + 2;             // Whisper, stacked downward
        check.Expect(win.MouseDown(win.X + 5, item2YT), "above: list item consumes");
        check.Expect(!win.ChannelListOpen && win.SendChannel == Channel.Whisper, "above: item selected + list closed");
        win.InputOnTop = false; win.Y = yWas;
        win.FooterVisible = false;
        win.ActiveTab = 0;

        // Gear/options moved to SettingsWindow (its own SelfCheck); the gear press is claimed by the shell.

        // Tab list mutation: add/remove, the always->=1-tab guard, and active-tab identity.
        var tw = new ChatWindow(0, 0, 400, 300, new[] { new Tab("A", 1u), new Tab("B", 1u), new Tab("C", 1u) });
        tw.AddTab(new Tab("D", 1u)); check.Expect(tw.Tabs.Count == 4, "AddTab appends");
        tw.ActiveTab = 2; Tab wasActive = tw.Active;               // C active
        check.Expect(tw.RemoveTab(0) && tw.Active == wasActive, "removing a tab before the active one keeps it active");
        check.Expect(tw.Tabs.Count == 3 && tw.ActiveTab == 1, "index tracked the removed tab");
        check.Expect(!tw.RemoveTab(9), "out-of-range remove is a no-op");
        while (tw.RemoveTab(0)) { }                                // drain toward the floor
        check.Expect(tw.Tabs.Count == 1 && !tw.RemoveTab(0), "the final tab is undeletable");
        // SetTabs: replace the whole list, reject empty
        tw.SetTabs(new[] { new Tab("X", 1u), new Tab("Y", 2u) });
        check.Expect(tw.Tabs.Count == 2 && tw.Tabs[0].Label == "X" && tw.ActiveTab == 0, "SetTabs replaces all tabs");
        tw.SetTabs(new Tab[0]);
        check.Expect(tw.Tabs.Count == 2, "SetTabs rejects empty (keeps old tabs)");
        bool threw = false;
        try { _ = new ChatWindow(0, 0, 400, 300, new Tab[0]); } catch (System.ArgumentException) { threw = true; }
        check.Expect(threw, "constructing a window with no tabs is rejected");

        // Tab drag reorder: down on tab, exceed threshold, drag across boundaries.
        var dw = new ChatWindow(0, 0, 400, 300, new[] { new Tab("A", 1u), new Tab("B", 2u), new Tab("C", 4u) });
        float dtw = dw.TabWFor(3);
        check.Expect(dw.MouseDown(dtw * 0.5f, 5), "drag: down on tab A");
        check.Expect(!dw.TabDragActive && dw.ActiveTab == 0, "drag: hold on A, not yet dragging");
        dw.MouseMove(dtw * 1.5f, 5);
        check.Expect(dw.Tabs[0].Label == "B" && dw.Tabs[1].Label == "A" && dw.Tabs[2].Label == "C", "drag: A past B reorders");
        check.Expect(dw.ActiveTab == 1, "drag: ActiveTab follows A");
        dw.MouseMove(dtw * 2.5f, 5);
        check.Expect(dw.Tabs[0].Label == "B" && dw.Tabs[1].Label == "C" && dw.Tabs[2].Label == "A", "drag: A to end");
        check.Expect(dw.ActiveTab == 2, "drag: ActiveTab tracks to end");
        dw.MouseUp(0, 0);
        check.Expect(!dw.TabDragActive, "drag: release ends it");

        // MoveTab with a non-active tab: ActiveTab adjusts to stay on the same tab.
        var mt = new ChatWindow(0, 0, 400, 300, new[] { new Tab("A", 1u), new Tab("B", 2u), new Tab("C", 4u) });
        mt.ActiveTab = 1;
        mt.MoveTab(0, 2);
        check.Expect(mt.Tabs[0].Label == "B" && mt.Tabs[2].Label == "A", "MoveTab forward shifts");
        check.Expect(mt.ActiveTab == 0, "MoveTab: active follows shift-down");
        mt.MoveTab(1, 1);
        check.Expect(mt.Tabs[1].Label == "C", "MoveTab same-pos is a no-op");

        // InsertTab at a position.
        var it = new ChatWindow(0, 0, 400, 300, new[] { new Tab("A", 1u), new Tab("B", 2u) });
        it.InsertTab(new Tab("Z", 8u), 1);
        check.Expect(it.Tabs.Count == 3 && it.Tabs[1].Label == "Z" && it.Tabs[2].Label == "B", "InsertTab at 1");
        it.InsertTab(new Tab("W", 16u), 99);
        check.Expect(it.Tabs[it.Tabs.Count - 1].Label == "W", "InsertTab past end appends");

        // TabBarDropIndex.
        var di = new ChatWindow(100, 100, 400, 300, new[] { new Tab("A", 1u), new Tab("B", 2u) });
        check.Expect(di.TabBarDropIndex(100 + di.TabW * 0.5f, 105) == 0, "drop over first tab -> 0");
        check.Expect(di.TabBarDropIndex(100 + di.TabW * 1.5f, 105) == 1, "drop over second tab -> 1");
        check.Expect(di.TabBarDropIndex(50, 105) == -1, "drop outside -> -1");
        check.Expect(di.TabBarDropIndex(100 + 400 - GearW + 1, 105) == -1, "drop on button area -> -1");
        check.Expect(di.TabBarDropIndex(100, 50) == -1, "drop above tab bar -> -1");

        // a press outside the window is not consumed
        check.Expect(!win.MouseDown(-10, -10), "outside press ignored");

        // a release whose press missed the window is NOT consumed (the engine owns that button pair)
        win.MouseDown(win.X - 50, win.Y - 50);
        check.Expect(!win.MouseUp(win.X + 5, win.Y + 5), "release after outside press not consumed");

        // Send-channel constraint (ADR 0003): Bit mapping, CanSend, HasSendable, clamp, hit-test.
        check.Expect(Bit(Channel.Talk) == 0x001 && Bit(Channel.Tell) == 0x002 && Bit(Channel.Shout) == 0x004
          && Bit(Channel.Whisper) == 0x008 && Bit(Channel.Party) == 0x040 && Bit(Channel.DM) == 0x400,
          "Bit maps each Channel to its FilterChannel flag");

        // CanSend + HasSendable against a Talk|DM mask (no Shout/Whisper/Tell/Party).
        var cw = new ChatWindow(0, 0, 400, 300, new[] { new Tab("Narrow", 0x001 | 0x400) });
        check.Expect(cw.CanSend(Channel.Talk) && cw.CanSend(Channel.DM), "CanSend true for bits in mask");
        check.Expect(!cw.CanSend(Channel.Shout) && !cw.CanSend(Channel.Whisper), "CanSend false for bits not in mask");
        check.Expect(cw.HasSendable, "HasSendable true when mask covers at least one sendable");

        // Receive-only mask -> no sendable.
        var ro = new ChatWindow(0, 0, 400, 300, new[] { new Tab("Log", 0x010 | 0x020 | 0x080) });
        check.Expect(!ro.HasSendable, "HasSendable false for a receive-only mask");

        // Clamp: current selection outside the mask -> first visible sendable.
        cw.SendChannel = Channel.Shout; cw.ClampSendChannel();
        check.Expect(cw.SendChannel == Channel.Talk, "clamp moves invalid selection to first visible sendable");
        cw.SendChannel = Channel.DM; cw.ClampSendChannel();
        check.Expect(cw.SendChannel == Channel.DM, "clamp keeps a valid selection");

        // Tab switch clamp: switching to a narrow tab invalidates the selection.
        var sw = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff), new Tab("DM", 0x400) });
        sw.SendChannel = Channel.Talk;
        sw.MouseDown(sw.X + sw.TabW + 5, sw.Y + 5);   // click tab 1 (DM-only)
        check.Expect(sw.ActiveTab == 1 && sw.SendChannel == Channel.DM, "tab switch clamps SendChannel to tab's mask");
        sw.MouseUp(0, 0);

        // each tab keeps its own channel. The reporter's layout -- All, and a Server/Combat/DM tab whose only
        // sendable is DM -- must not leave All on DM, and a channel picked on All survives a trip to a narrow tab.
        void Click(ChatWindow w, int tab) { w.MouseDown(w.X + tab * w.TabW + 5, w.Y + 5); w.MouseUp(0, 0); }
        var rt = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff), new Tab("Srv/Cbt/DM", 0x020 | 0x010 | 0x400), new Tab("Party", 0x040), new Tab("Fresh", 0xffffffff) });
        rt.SendChannel = Channel.Talk;
        Click(rt, 1);
        check.Expect(rt.ActiveTab == 1 && rt.SendChannel == Channel.DM, "CX-59: the DM-only tab sends on DM");
        Click(rt, 0);
        check.Expect(rt.ActiveTab == 0 && rt.SendChannel == Channel.Talk, $"CX-59: back on All, Talk again ({rt.SendChannel})");
        rt.SendChannel = Channel.Party;
        Click(rt, 2); Click(rt, 1); Click(rt, 0);
        check.Expect(rt.SendChannel == Channel.Party, $"CX-59: a channel picked on All survives trips through narrow tabs ({rt.SendChannel})");
        Click(rt, 1); Click(rt, 3);
        check.Expect(rt.SendChannel == Channel.Talk, $"CX-59: a tab not yet used starts on Talk, not the DM tab's channel ({rt.SendChannel})");
        rt.SendChannel = Channel.Shout; Click(rt, 0); Click(rt, 3);
        check.Expect(rt.SendChannel == Channel.Shout, "CX-59: two broad tabs keep separate channels");
        Click(rt, 1);
        check.Expect(rt.RemoveTab(1) && rt.Active.Label == "Party" && rt.SendChannel == Channel.Party, $"CX-59: removing the active tab restores the channel of the tab that slides in ({rt.SendChannel})");
        rt.SelectTab(0);
        check.Expect(rt.SendChannel == Channel.Party && rt.Active.SendChannel == Channel.Party, "CX-59: SelectTab restores, and the window's channel is the active tab's");
        var pin = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff), new Tab("T:Alice", 0x002) { PinnedName = "Alice" } });
        pin.SendChannel = Channel.Whisper;
        Click(pin, 1);
        check.Expect(pin.SendChannel == Channel.Tell, "CX-59: a pinned tell tab still sends Tell");
        Click(pin, 0);
        check.Expect(pin.SendChannel == Channel.Whisper, $"CX-59: back from a tell tab, the channel picked before it ({pin.SendChannel})");
        var st = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) });
        st.SendChannel = Channel.Shout;
        st.SetTabs(new[] { new Tab("A", 0xffffffff), new Tab("DM", 0x400) });
        check.Expect(st.SendChannel == Channel.Shout && st.Active.SendChannel == Channel.Shout, "CX-59: a restored tab list's first tab takes over the window's channel");

        // CanSelect: Tell hidden from dropdown when other channels exist.
        check.Expect(!cw.CanSelect(Channel.Tell), "CanSelect hides Tell when Talk|DM present");
        var allTab = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) });
        check.Expect(!allTab.CanSelect(Channel.Tell), "CanSelect hides Tell on All-channel tab");
        var tellOnly = new ChatWindow(0, 0, 400, 300, new[] { new Tab("Tell", 0x002) });
        check.Expect(tellOnly.CanSelect(Channel.Tell), "CanSelect shows Tell when it's the only channel");

        // Tell-pinned tab auto-sets Tell on clamp.
        var pinWin = new ChatWindow(0, 0, 400, 300,
            new[] { new Tab("All", 0xffffffff), new Tab("Tell:Alice", 0x002) { PinnedName = "Alice" } });
        pinWin.ActiveTab = 1; pinWin.SendChannel = Channel.Talk;
        pinWin.ClampSendChannel();
        check.Expect(pinWin.SendChannel == Channel.Tell, "clamp auto-sets Tell on pinned tab");

        // Hit-test with constrained dropdown: Talk|DM mask -> only 2 rows (Tell hidden).
        cw.FooterVisible = true; cw.SendChannel = Channel.Talk;
        cw.MouseDown(cw.X + 5, cw.StripTop + 5); check.Expect(cw.ChannelListOpen, "constrained dropdown opens");
        // Row 0 = Talk, row 1 = DM (Shout/Whisper/Tell/Party skipped).
        float r1y = cw.ChannelItemTop(1) + 2;
        cw.MouseDown(cw.X + 5, r1y);
        check.Expect(cw.SendChannel == Channel.DM, "row 1 of constrained list selects DM, not Shout");
        cw.FooterVisible = false;

        // Scale invariance (#font-clip): chrome must track Metrics.Scale so text never outgrows its box. If a
        // metric is ever reverted to a bare const this catches it. Save/restore -- self-checks run at Scale 1.
        float s0 = Metrics.Scale;
        float h1 = TabBarH, f1 = FooterH; Metrics.Scale = 2f;
        check.Expect(System.Math.Abs(TabBarH - 2f * h1) < 1e-3f && System.Math.Abs(FooterH - 2f * f1) < 1e-3f
          && System.Math.Abs(GearW - TabBarH) < 1e-3f, "tab/footer/gear scale with Metrics.Scale");
        Metrics.Scale = s0;

        // CopySettingsFrom: deep-copies all look settings, NOT tabs/rect/sendChannel.
        var src = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) });
        src.Toggles = ChatToggle.Timestamp; src.InputOnTop = true; src.AnimEnabled = false;
        src.HoldSec = 99f; src.FadeSec = 11f; src.TauMs = 200f; src.Outline = 2;
        src.TimeFormat = TsFormat.HourMinSec; src.TimeSource = TsSource.Game;
        src.Align = TextAlign.Right;
        src.BgMode = BgMode.Radial; src.BgOpacity = 1f; src.BgEnd = 0.7f;
        src.AutoHideHeader = false;
        src.FontPx = 14; src.Typeface = "Arial";
        var dst = new ChatWindow(50, 50, 300, 200, new[] { new Tab("Combat", 0x010) });
        dst.CopySettingsFrom(src);
        check.Expect(dst.Toggles == ChatToggle.Timestamp && dst.InputOnTop && !dst.AnimEnabled, "copy: toggles+inputOnTop+anim");
        check.Expect(dst.HoldSec == 99f && dst.FadeSec == 11f && dst.TauMs == 200f, "copy: hold/fade/tau");
        check.Expect(dst.Outline == 2 && dst.TimeFormat == TsFormat.HourMinSec && dst.TimeSource == TsSource.Game, "copy: outline+ts");
        check.Expect(dst.Align == TextAlign.Right, "copy: align");
        check.Expect(dst.BgMode == BgMode.Radial && dst.BgOpacity == 1f && dst.BgEnd == 0.7f, "copy: bgmode + opacity + stops");
        check.Expect(!dst.AutoHideHeader, "copy: autoHideHeader");
        check.Expect(dst.FontPx == 14 && dst.Typeface == "Arial", "copy: font");
        check.Expect(dst.X == 50 && dst.W == 300, "copy: rect untouched");
        check.Expect(dst.Tabs.Count == 1 && dst.Tabs[0].Label == "Combat", "copy: tabs untouched");

        // Lock: prevents move, resize, and tab drag; scroll + tab switch still work.
        var lw = new ChatWindow(100, 100, 400, 300, new[] { new Tab("A", 1u), new Tab("B", 2u) });
        lw.Locked = true;
        check.Expect(lw.MouseDown(100 + lw.TabW * 2 + 5, 105), "locked: move-handle press consumed");
        check.Expect(!lw.Dragging, "locked: no move grab");
        lw.MouseUp(0, 0);
        check.Expect(lw.MouseDown(lw.X + lw.W - 2, lw.Y + lw.H - 2), "locked: resize-grip press consumed");
        check.Expect(!lw.Dragging, "locked: no resize grab");
        lw.MouseUp(0, 0);
        check.Expect(lw.MouseDown(lw.X + lw.TabW * 1.5f, lw.Y + 5), "locked: tab press consumed");
        check.Expect(lw.ActiveTab == 1, "locked: tab switch works");
        check.Expect(!lw.TabDragActive, "locked: no tab drag");
        lw.MouseUp(0, 0);
        // Scroll still works when locked.
        lw.ViewH = lw.H - TabBarH; lw.ContentH = lw.ViewH * 3f;
        check.Expect(lw.ThumbRect(out float lt, out float lh), "locked: thumb shown");
        check.Expect(lw.MouseDown(lw.X + lw.W - 3, lt + 2), "locked: scrollbar grab consumed");
        check.Expect(lw.ScrollDragging, "locked: scroll still works");
        lw.MouseUp(0, 0);
        lw.ContentH = 0f; lw.ViewH = 0f;

        // Grid snap: move snaps X/Y, resize snaps the edge, MinW beats snap, off = free.
        float spOld = WindowSnap.GridPx; float cxOld = WindowSnap.CentreX, cyOld = WindowSnap.CentreY;
        WindowSnap.GridPx = 50; WindowSnap.CentreX = 0; WindowSnap.CentreY = 0;
        var gs = new ChatWindow(0, 0, 400, 300, tabs);
        gs.MouseDown(250, 5);                    // move handle (past 2 tabs at 120px each)
        gs.MouseMove(297, 28);                   // raw X=47 → snap 50; raw Y=23 → snap 0
        check.Expect(gs.X == 50 && gs.Y == 0, "grid snap: move snaps X/Y");
        gs.MouseUp(0, 0);
        var gs2 = new ChatWindow(50, 0, 400, 300, tabs);
        gs2.MouseDown(gs2.X + gs2.W - 2, gs2.Y + gs2.H - 2);   // resize grip
        gs2.MouseMove(gs2.X + gs2.W - 2 + 27, gs2.Y + gs2.H - 2 + 13); // right=477→500 W=450; bottom=313→300 H=300
        check.Expect(gs2.W == 450 && gs2.H == 300, "grid snap: resize snaps the edge");
        gs2.MouseUp(0, 0);
        var gsm = new ChatWindow(0, 0, MinW, MinH, tabs);
        gsm.MouseDown(MinW - 2, MinH - 2);
        gsm.MouseMove(-500, -500);
        check.Expect(gsm.W == MinW && gsm.H == MinH, "grid snap: MinW/MinH wins over snap");
        gsm.MouseUp(0, 0);
        WindowSnap.GridPx = 0;
        var gf = new ChatWindow(0, 0, 400, 300, tabs);
        gf.MouseDown(250, 5);
        gf.MouseMove(297, 28);
        check.Expect(gf.X == 47 && gf.Y == 23, "grid off: free drag");
        gf.MouseUp(0, 0);
        WindowSnap.GridPx = spOld; WindowSnap.CentreX = cxOld; WindowSnap.CentreY = cyOld;

        // Edge snap: move near edge snaps to edge, resize right/bottom snaps to viewport.
        float etOld = WindowSnap.EdgeThresh, evwOld = WindowSnap.VpW, evhOld = WindowSnap.VpH;
        WindowSnap.EdgeThresh = WindowSnap.EdgeMagnet; WindowSnap.VpW = 1920; WindowSnap.VpH = 1080;
        WindowSnap.GridPx = 0;
        var em = new ChatWindow(0, 0, 400, 300, tabs);
        em.MouseDown(250, 5);
        em.MouseMove(255, 13);   // raw X=5, Y=8 → both < 12, snap to 0,0
        check.Expect(em.X == 0 && em.Y == 0, "edge snap: move near top-left snaps to 0,0");
        em.MouseUp(0, 0);
        var em2 = new ChatWindow(0, 0, 400, 300, tabs);
        em2.MouseDown(250, 5);
        em2.MouseMove(1770, 788);   // raw X=1520, right=1920 exact; raw Y=783, bot=1083 ~1080
        check.Expect(em2.X == 1920 - 400, "edge snap: move near right snaps to vpW-W");
        check.Expect(em2.Y == 1080 - 300, "edge snap: move near bottom snaps to vpH-H");
        em2.MouseUp(0, 0);
        var er = new ChatWindow(100, 100, 400, 300, tabs);
        er.MouseDown(er.X + er.W - 2, er.Y + er.H - 2);
        er.MouseMove(er.X + er.W - 2 + (1920 - 100 - 400 - 5), er.Y + er.H - 2 + (1080 - 100 - 300 - 8));
        check.Expect(er.W == 1920 - 100, "edge snap: resize right edge snaps to vpW");
        check.Expect(er.H == 1080 - 100, "edge snap: resize bottom edge snaps to vpH");
        er.MouseUp(0, 0);
        WindowSnap.EdgeThresh = 0;
        var ef = new ChatWindow(0, 0, 400, 300, tabs);
        ef.MouseDown(250, 5);
        ef.MouseMove(255, 13);
        check.Expect(ef.X == 5 && ef.Y == 8, "edge off: free drag");
        ef.MouseUp(0, 0);
        WindowSnap.EdgeThresh = etOld; WindowSnap.VpW = evwOld; WindowSnap.VpH = evhOld;

        // Window-to-window snap: flush against a neighbour within the magnet; a distant/non-overlapping one = no pull.
        var obst = new NuiSnapRect[] { new() { X = 500f, Y = 100f, W = 200f, H = 150f } };
        float wx = 500f - 400f + 3f, wy = 120f;   // our right edge 3px shy of their left; Y ranges overlap
        WindowSnap.SnapToRects(ref wx, ref wy, 400f, 300f, obst);
        check.Expect(System.Math.Abs(wx - 100f) < 0.01f && System.Math.Abs(wy - 120f) < 0.01f, "winsnap: right edge snaps flush");
        float fx = 50f, fy = 600f;                 // far off + no overlap: untouched
        WindowSnap.SnapToRects(ref fx, ref fy, 400f, 300f, obst);
        check.Expect(fx == 50f && fy == 600f, "winsnap: distant window does not pull");

        // Window-to-window resize snap: stacked chat window aligns right+bottom to lower window; horizontal resize snaps to quickbar.
        RustUiSnapSettings savedResizeSnap = WindowSnap.Settings;
        try
        {
            WindowSnap.Settings = new RustUiSnapSettings
            {
                GridPx = 0f, CentreX = 960f, CentreY = 540f,
                EdgeThresh = WindowSnap.EdgeMagnet, VpW = 1920f, VpH = 1080f,
            };
            WindowSnap.Inject(new[]
            {
                new NuiSnapRect { X = 0f, Y = 780f, W = 520f, H = 300f },
                new NuiSnapRect { X = 600f, Y = 400f, W = 800f, H = 40f },
            }, (1920f, 1080f));

            var upper = new ChatWindow(0f, 400f, 400f, 300f, tabs);
            upper.MouseDown(upper.X + upper.W - 2f, upper.Y + upper.H - 2f);
            upper.MouseMove(upper.X + upper.W - 2f + 114f, upper.Y + upper.H - 2f + 75f);
            upper.MouseUp(0f, 0f);
            check.Expect(upper.W == 520f && upper.H == 380f,
                $"resize winsnap: stacked chat aligns right and bottom flush to lower window ({upper.W},{upper.H})");

            var aside = new ChatWindow(100f, 300f, 400f, 300f, tabs);
            aside.MouseDown(aside.X + aside.W - 2f, aside.Y + aside.H - 2f);
            aside.MouseMove(aside.X + aside.W - 2f + 94f, aside.Y + aside.H - 2f);
            aside.MouseUp(0f, 0f);
            check.Expect(aside.W == 500f && aside.H == 300f,
                $"resize winsnap: right edge snaps flush to neighbour ({aside.W},{aside.H})");

            // MinW/MinH beats a neighbour behind the floor.
            WindowSnap.Inject(new[] { new NuiSnapRect { X = 190f, Y = 0f, W = 10f, H = 200f } }, (1920f, 1080f));
            var minWin = new ChatWindow(0f, 0f, MinW, MinH, tabs);
            minWin.MouseDown(minWin.X + minWin.W - 2f, minWin.Y + minWin.H - 2f);
            minWin.MouseMove(minWin.X + minWin.W - 2f - 40f, minWin.Y + minWin.H - 2f - 40f);
            minWin.MouseUp(0f, 0f);
            check.Expect(minWin.W == MinW && minWin.H == MinH,
                $"resize winsnap: MinW/MinH wins over closer neighbour ({minWin.W},{minWin.H})");

            // EdgeThresh == 0 disables neighbour resize snap.
            WindowSnap.EdgeThresh = 0f;
            WindowSnap.Inject(new[] { new NuiSnapRect { X = 0f, Y = 780f, W = 520f, H = 300f } }, (1920f, 1080f));
            var freeWin = new ChatWindow(0f, 400f, 400f, 300f, tabs);
            freeWin.MouseDown(freeWin.X + freeWin.W - 2f, freeWin.Y + freeWin.H - 2f);
            freeWin.MouseMove(freeWin.X + freeWin.W - 2f + 114f, freeWin.Y + freeWin.H - 2f + 75f);
            freeWin.MouseUp(0f, 0f);
            check.Expect(freeWin.W == 514f && freeWin.H == 375f,
                $"resize winsnap off: free resize ({freeWin.W},{freeWin.H})");
        }
        finally
        {
            WindowSnap.EndInject();
            WindowSnap.Settings = savedResizeSnap;
        }

        // Ephemeral: Tell-only and player-pinned tabs are always ephemeral and cannot be made permanent.
        var ew = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff), new Tab("Tell:X", 0x002) });
        check.Expect(ew.Tabs[1].Ephemeral, "Tell-only tab is ephemeral");
        check.Expect(new Tab("Mixed", 0x003) { PinnedName = "Alice" }.Ephemeral, "player-pinned tab is always ephemeral");
        check.Expect(!ew.Tabs[0].Ephemeral, "non-Tell tab is not ephemeral");
        ew.MouseDown(ew.TabW + 5, 5);
        check.Expect(ew.ActiveTab == 1 && ew.Tabs[1].Ephemeral, "tab click keeps ephemeral (X stays)");
        ew.MouseUp(0, 0);
        // Clicking left of close-X (where the pin button used to be) switches to the tab and leaves it ephemeral.
        ew.SelectTab(0);
        float oldPinX = ew.TabW * 2 - 2 * TabBtnW + 2;
        ew.MouseDown(oldPinX, 5);
        check.Expect(ew.ActiveTab == 1 && ew.Tabs[1].Ephemeral, "click left of close-X switches tab and stays ephemeral");
        ew.MouseUp(0, 0);

        // Ephemeral close-X: clicking the right edge removes the tab.
        var xw = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff), new Tab("Tell:Y", 0x002) });
        float xTabRight = xw.TabW * 2;
        check.Expect(xw.MouseDown(xTabRight - 2, 5), "close-X press consumed");
        check.Expect(xw.Tabs.Count == 1, "close-X removes the ephemeral tab");
        xw.MouseUp(0, 0);
        // Non-ephemeral tab: same click region is a normal tab switch, not a close.
        var nw = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff), new Tab("Party", 0x040) });
        nw.MouseDown(nw.TabW * 2 - 2, 5);
        check.Expect(nw.Tabs.Count == 2 && nw.ActiveTab == 1, "non-ephemeral: right-edge click switches, not closes");
        nw.MouseUp(0, 0);
        // Solo ephemeral tab: close-X is dead (can't remove the last tab; window close is the dismiss).
        var sw2 = new ChatWindow(0, 0, 400, 300, new[] { new Tab("Tell:Solo", 0x002) });
        sw2.MouseDown(sw2.TabW - 2, 5);
        check.Expect(sw2.Tabs.Count == 1, "solo ephemeral: close-X does not remove the last tab");
        sw2.MouseUp(0, 0);

        // Sticky channels: default everything non-sticky (Talk is the base channel).
        check.Expect(!ChatKnobs.StickyShout.V && !ChatKnobs.StickyWhisper.V && !ChatKnobs.StickyParty.V && !ChatKnobs.StickyDM.V,
            "sticky defaults: all non-Talk channels are off by default");
        check.Expect(ChatKnobs.IsSticky(Channel.Talk) && !ChatKnobs.IsSticky(Channel.Shout)
            && !ChatKnobs.IsSticky(Channel.Whisper) && !ChatKnobs.IsSticky(Channel.Party)
            && !ChatKnobs.IsSticky(Channel.DM) && !ChatKnobs.IsSticky(Channel.Tell),
            "sticky defaults: IsSticky returns true only for Talk");

        static bool NoneSticky(Channel ch) => ch == Channel.Talk;
        static bool PartySticky(Channel ch) => ch is Channel.Talk or Channel.Party;
        static bool ShoutSticky(Channel ch) => ch is Channel.Talk or Channel.Shout;

        // Everything non-sticky: slash-command send and dropdown send both return to Talk.
        var stk = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff), new Tab("Other", 0xffffffff) });
        stk.AfterSubmit(Channel.Shout, sent: true, NoneSticky);
        check.Expect(stk.SendChannel == Channel.Talk, "non-sticky shout send reverts to Talk");
        stk.AfterSubmit(Channel.Whisper, sent: true, NoneSticky);
        check.Expect(stk.SendChannel == Channel.Talk, "non-sticky whisper send reverts to Talk");
        stk.AfterSubmit(Channel.Party, sent: true, NoneSticky);
        check.Expect(stk.SendChannel == Channel.Talk, "non-sticky party send reverts to Talk");
        stk.AfterSubmit(Channel.DM, sent: true, NoneSticky);
        check.Expect(stk.SendChannel == Channel.Talk, "non-sticky dm send reverts to Talk");
        stk.AfterSubmit(Channel.Tell, sent: true, NoneSticky);
        check.Expect(stk.SendChannel == Channel.Talk, "unpinned tell send reverts to Talk");
        // Bare slash switch prepares the next send, then reverts once sent.
        stk.AfterSubmit(Channel.Whisper, sent: false, NoneSticky);
        check.Expect(stk.SendChannel == Channel.Whisper, "bare /w switches to Whisper for the next line");
        stk.AfterSubmit(stk.SendChannel, sent: true, NoneSticky);
        check.Expect(stk.SendChannel == Channel.Talk, "sending after bare /w reverts to Talk when Whisper is not sticky");
        // Dropdown pick on non-sticky channel reverts after sending.
        stk.SelectChannel(Channel.Party, NoneSticky);
        check.Expect(stk.SendChannel == Channel.Party, "dropdown selects non-sticky Party");
        stk.AfterSubmit(stk.SendChannel, sent: true, NoneSticky);
        check.Expect(stk.SendChannel == Channel.Talk, "sending after dropdown pick reverts to Talk when Party is not sticky");

        // Selective sticky (Party sticky, others not): Party sticks, one-offs return to Party, Talk switches back.
        stk.AfterSubmit(Channel.Party, sent: true, PartySticky);
        check.Expect(stk.SendChannel == Channel.Party && stk.Active.StickyChannel == Channel.Party, "sticky Party stays selected after send");
        stk.AfterSubmit(Channel.Whisper, sent: true, PartySticky);
        check.Expect(stk.SendChannel == Channel.Party, "non-sticky Whisper slash send returns to sticky Party");
        stk.SelectChannel(Channel.Shout, PartySticky);
        check.Expect(stk.SendChannel == Channel.Shout, "dropdown picks non-sticky Shout while Party is sticky");
        stk.AfterSubmit(stk.SendChannel, sent: true, PartySticky);
        check.Expect(stk.SendChannel == Channel.Party, "non-sticky Shout dropdown send returns to sticky Party");
        stk.AfterSubmit(Channel.Tell, sent: true, PartySticky);
        check.Expect(stk.SendChannel == Channel.Party, "unpinned Tell send returns to sticky Party");
        // Per-tab independence: Tab 1 stays on Talk while Tab 0 is on sticky Party.
        stk.SelectTab(1);
        check.Expect(stk.SendChannel == Channel.Talk && stk.Active.StickyChannel == Channel.Talk, "tab 1 keeps its own Talk channel");
        stk.SelectTab(0);
        check.Expect(stk.SendChannel == Channel.Party && stk.Active.StickyChannel == Channel.Party, "tab 0 restores sticky Party");
        // Turning Party sticky OFF mid-session: next send reverts to Talk instead of sticking to stale Party.
        stk.AfterSubmit(Channel.Party, sent: true, NoneSticky);
        check.Expect(stk.SendChannel == Channel.Talk, "disabling sticky Party reverts to Talk on next send");
        // Switching back to Talk clears sticky Party.
        stk.AfterSubmit(Channel.Party, sent: true, PartySticky);
        stk.AfterSubmit(Channel.Talk, sent: true, PartySticky);
        check.Expect(stk.SendChannel == Channel.Talk && stk.Active.StickyChannel == Channel.Talk, "Talk send switches back from sticky Party");

        // Narrow tabs: Party-only tab and pinned Tell tab clamp back to their own channel.
        var partyOnly = new ChatWindow(0, 0, 400, 300, new[] { new Tab("Party", 0x040) });
        partyOnly.ClampSendChannel();
        partyOnly.AfterSubmit(Channel.Party, sent: true, NoneSticky);
        check.Expect(partyOnly.SendChannel == Channel.Party, "Party-only tab clamps back to Party even when not sticky");
        partyOnly.AfterSubmit(Channel.Shout, sent: true, ShoutSticky);
        check.Expect(partyOnly.SendChannel == Channel.Party, "Party-only tab does not stick to unselectable Shout");
        var pinTell = new ChatWindow(0, 0, 400, 300, new[] { new Tab("T:Alice", 0x002) { PinnedName = "Alice" } });
        pinTell.ClampSendChannel();
        pinTell.AfterSubmit(Channel.Tell, sent: true, NoneSticky);
        check.Expect(pinTell.SendChannel == Channel.Tell, "pinned Tell tab stays on Tell");
        pinTell.AfterSubmit(Channel.Shout, sent: true, ShoutSticky);
        check.Expect(pinTell.SendChannel == Channel.Tell, "pinned Tell tab reverts to Tell after /s even when Shout is sticky");

        // Tab channel cycling: forward/backward order, wrapping, Tell skipped, narrow/single tabs, sticky safety.
        check.Expect(ChatKnobs.Tab.Kind == KnobKind.Dropdown && ChatKnobs.Tab.Default == ChatKnobs.TabChannel
            && ChatKnobs.Tab.Choices.Length == 3,
            "chat.tab is a mutually-exclusive 3-choice dropdown defaulting to cycle chat channel");
        var cyc = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff), new Tab("Other", 0xffffffff) });
        check.Expect(cyc.CycleChannel() && cyc.SendChannel == Channel.Shout, "cycle forward: Talk -> Shout");
        check.Expect(cyc.CycleChannel() && cyc.SendChannel == Channel.Whisper, "cycle forward: Shout -> Whisper");
        check.Expect(cyc.CycleChannel() && cyc.SendChannel == Channel.Party, "cycle forward: Whisper -> Party (Tell skipped)");
        check.Expect(cyc.CycleChannel() && cyc.SendChannel == Channel.DM, "cycle forward: Party -> DM");
        check.Expect(cyc.CycleChannel() && cyc.SendChannel == Channel.Talk, "cycle forward: DM wraps to Talk");
        check.Expect(cyc.CycleChannel(back: true) && cyc.SendChannel == Channel.DM, "cycle backward: Talk wraps to DM");
        check.Expect(cyc.CycleChannel(back: true) && cyc.SendChannel == Channel.Party, "cycle backward: DM -> Party");
        check.Expect(cyc.CycleChannel(back: true) && cyc.SendChannel == Channel.Whisper, "cycle backward: Party -> Whisper (Tell skipped)");
        check.Expect(cyc.CycleChannel(back: true) && cyc.SendChannel == Channel.Shout, "cycle backward: Whisper -> Shout");
        check.Expect(cyc.CycleChannel(back: true) && cyc.SendChannel == Channel.Talk, "cycle backward: Shout -> Talk");

        // Per-tab independence: cycling on tab 0 leaves tab 1 untouched.
        cyc.CycleChannel();
        check.Expect(cyc.SendChannel == Channel.Shout && cyc.Tabs[1].SendChannel == null, "cycle updates active tab without touching other tabs");
        cyc.SelectTab(0); cyc.SendChannel = Channel.Talk;

        // Stepping past a sticky channel does not poison StickyChannel; sending on a sticky channel still sticks.
        cyc.Active.StickyChannel = Channel.Talk;
        cyc.CycleChannel(); cyc.CycleChannel(); // Talk -> Shout (sticky) -> Whisper (non-sticky)
        check.Expect(cyc.SendChannel == Channel.Whisper && cyc.Active.StickyChannel == Channel.Talk,
            "stepping past sticky Shout does not overwrite StickyChannel");
        cyc.AfterSubmit(cyc.SendChannel, sent: true, ShoutSticky);
        check.Expect(cyc.SendChannel == Channel.Talk, "sending non-sticky Whisper after stepping past sticky Shout reverts to Talk");
        cyc.CycleChannel(); cyc.CycleChannel(); cyc.CycleChannel(); // Talk -> Shout -> Whisper -> Party
        cyc.AfterSubmit(cyc.SendChannel, sent: true, PartySticky);
        check.Expect(cyc.SendChannel == Channel.Party && cyc.Active.StickyChannel == Channel.Party,
            "sending after cycling to sticky Party sticks on Party");

        // Narrow, single-channel, pinned Tell, and receive-only tabs.
        var narrowCyc = new ChatWindow(0, 0, 400, 300, new[] { new Tab("TalkDM", 0x001 | 0x400) });
        check.Expect(narrowCyc.CycleChannel() && narrowCyc.SendChannel == Channel.DM, "narrow tab: Talk -> DM");
        check.Expect(narrowCyc.CycleChannel() && narrowCyc.SendChannel == Channel.Talk, "narrow tab: DM -> Talk");
        check.Expect(narrowCyc.CycleChannel(back: true) && narrowCyc.SendChannel == Channel.DM, "narrow tab backward: Talk -> DM");
        check.Expect(!partyOnly.CycleChannel() && partyOnly.SendChannel == Channel.Party, "single-channel Party tab does not change on cycle");
        check.Expect(!pinTell.CycleChannel() && pinTell.SendChannel == Channel.Tell, "pinned Tell tab does not change on cycle");
        check.Expect(!ro.CycleChannel(), "receive-only tab returns false on cycle");

        // Anchor points: two stacked bottom-left windows (Main + click-through Window 2) stay flush across resizes.
        {
            var main = new ChatWindow(0f, 780f, 520f, 300f, new[] { new Tab("All", 0xffffffff) })
            {
                AnchorMode = UiAnchorMode.BottomLeft,
            };
            var combat = new ChatWindow(0f, 540f, 520f, 240f, new[] { new Tab("Combat", 0x080) })
            {
                ClickThrough = true,
                AnchorMode = UiAnchorMode.BottomLeft,
            };
            main.CaptureAnchor(1920f, 1080f);
            combat.CaptureAnchor(1920f, 1080f);
            main.ApplyViewport(2560f, 1440f);
            combat.ApplyViewport(2560f, 1440f);
            check.Expect(main.X == 0f && main.Y == 1140f && combat.X == 0f && combat.Y == 900f,
                $"stacked bottom-left chat windows grow flush to 2560x1440 (main={main.X},{main.Y} combat={combat.X},{combat.Y})");
            main.ApplyViewport(1280f, 720f);
            combat.ApplyViewport(1280f, 720f);
            check.Expect(main.X == 0f && main.Y == 420f && combat.X == 0f && combat.Y == 180f,
                $"stacked bottom-left chat windows shrink flush to 1280x720 (main={main.X},{main.Y} combat={combat.X},{combat.Y})");
            // Temporary extreme shrink clamps size & position without losing canonical SavedW/SavedH or offsets.
            main.ApplyViewport(400f, 300f);
            combat.ApplyViewport(400f, 300f);
            check.Expect(main.W == 400f && main.H == 300f && combat.W == 400f && combat.H == 240f,
                $"temporary shrink clamps chat windows (main={main.W}x{main.H} combat={combat.W}x{combat.H})");
            main.ApplyViewport(1920f, 1080f);
            combat.ApplyViewport(1920f, 1080f);
            check.Expect(main.X == 0f && main.Y == 780f && main.W == 520f && main.H == 300f
                         && combat.X == 0f && combat.Y == 540f && combat.W == 520f && combat.H == 240f,
                "restoring 1920x1080 restores exact position and size of both stacked windows");

            // Legacy unanchored bottom-left window auto-detects BottomLeft on first valid viewport.
            var leg = new ChatWindow(10f, 760f, 500f, 300f, new[] { new Tab("All", 0xffffffff) });
            leg.ApplyViewport(1920f, 1080f);
            check.Expect(leg.ResolvedAnchor == RustHost.UiAnchorBottomLeft,
                $"legacy bottom-left chat window auto-detects BottomLeft ({leg.ResolvedAnchor})");
            leg.ApplyViewport(2560f, 1440f);
            check.Expect(leg.X == 10f && leg.Y == 1120f,
                $"legacy bottom-left chat window stays pinned after resize ({leg.X},{leg.Y})");

            // Changing AnchorMode via CaptureAnchor keeps exact coordinates while re-referencing.
            leg.AnchorMode = UiAnchorMode.TopRight;
            leg.CaptureAnchor(2560f, 1440f);
            check.Expect(leg.ResolvedAnchor == RustHost.UiAnchorTopRight && leg.AnchorOffX == -2050f && leg.AnchorOffY == 1120f,
                $"CaptureAnchor re-references to TopRight without moving ({leg.ResolvedAnchor},{leg.AnchorOffX},{leg.AnchorOffY})");
        }

        log.Info(check.Ok ? "ChatWindow.SelfCheck: passed" : "ChatWindow.SelfCheck: FAILED");
    }
}
