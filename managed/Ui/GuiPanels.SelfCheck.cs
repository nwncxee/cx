using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Ui;

/// <summary>A stand-in for the engine's <c>CGuiInGame</c> that holds only what <c>SetGuiPanelDisabled</c> writes:
/// the 23 sets of disabled targets and the server-popup flag, laid out as the running build's compiler lays them
/// out. While one is alive it is the session's in-game GUI, so <see cref="GuiPanels"/> reads it as it reads the
/// engine. Each set is built as a chain of right children, which is a valid search tree in either layout.</summary>
internal sealed unsafe class FakeDisabledPanels : IDisposable
{
    private const int Panels = 23;
    private const int GuiBytes = 4096;
    private const int NodeBytes = 64;

    private readonly IntPtr _saved = GameGate.InGameGui;
    private readonly byte* _gui = (byte*)NativeMemory.AllocZeroed(GuiBytes);
    private readonly SortedSet<uint>[] _targets = new SortedSet<uint>[Panels];
    private readonly IntPtr[] _heads = new IntPtr[Panels];
    private readonly List<IntPtr>[] _nodes = new List<IntPtr>[Panels];

    public FakeDisabledPanels()
    {
        for (int p = 0; p < Panels; p++)
        {
            _targets[p] = new SortedSet<uint>();
            _nodes[p] = new List<IntPtr>();
            if (OperatingSystem.IsWindows()) _heads[p] = (IntPtr)NativeMemory.AllocZeroed(NodeBytes);
            Rebuild(p);
        }
        GameGate.InGameGui = (IntPtr)_gui;
    }

    private CGuiInGame View => new((IntPtr)_gui);

    /// <summary>As <c>CGuiInGame::DisableGuiPanel</c> records it.</summary>
    public void Disable(GuiPanel panel, uint target = GuiPanels.AnyTarget)
    {
        if (_targets[(int)panel].Add(target)) Rebuild((int)panel);
    }

    /// <summary>As <c>CGuiInGame::EnableGuiPanel</c> records it.</summary>
    public void Enable(GuiPanel panel, uint target = GuiPanels.AnyTarget)
    {
        if (_targets[(int)panel].Remove(target)) Rebuild((int)panel);
    }

    /// <summary>The flag the engine holds for the length of a <c>PopUpGUIPanel</c> call.</summary>
    public bool ServerPopup { set => View.ServerPopup = value ? 1 : 0; }

    private void Rebuild(int panel)
    {
        foreach (IntPtr n in _nodes[panel]) NativeMemory.Free((void*)n);
        _nodes[panel].Clear();
        foreach (uint _ in _targets[panel]) _nodes[panel].Add((IntPtr)NativeMemory.AllocZeroed(NodeBytes));

        bool win = OperatingSystem.IsWindows();
        byte* set = (byte*)Unsafe.AsPointer(ref View.DisabledPanels) + panel * (win ? 0x10 : 0x30);
        IntPtr nil = win ? _heads[panel] : IntPtr.Zero;
        int i = 0;
        foreach (uint key in _targets[panel])
        {
            byte* node = (byte*)_nodes[panel][i];
            IntPtr next = i + 1 < _nodes[panel].Count ? _nodes[panel][i + 1] : nil;
            if (win)
            {
                *(IntPtr*)node = nil;            // left
                *(IntPtr*)(node + 0x10) = next;  // right
                node[0x19] = 0;                  // not the head
                *(uint*)(node + 0x1c) = key;
            }
            else
            {
                *(IntPtr*)(node + 0x10) = IntPtr.Zero;  // left
                *(IntPtr*)(node + 0x18) = next;         // right
                *(uint*)(node + 0x20) = key;
            }
            i++;
        }
        IntPtr root = _nodes[panel].Count > 0 ? _nodes[panel][0] : nil;
        if (win)
        {
            byte* head = (byte*)_heads[panel];
            *(IntPtr*)head = root;           // leftmost
            *(IntPtr*)(head + 0x8) = root;   // root
            *(IntPtr*)(head + 0x10) = root;
            head[0x19] = 1;
            *(IntPtr*)set = _heads[panel];
            *(ulong*)(set + 0x8) = (ulong)_nodes[panel].Count;
        }
        else
        {
            *(IntPtr*)(set + 0x10) = root;
            *(ulong*)(set + 0x28) = (ulong)_nodes[panel].Count;
        }
    }

    public void Dispose()
    {
        GameGate.InGameGui = _saved;
        for (int p = 0; p < Panels; p++)
        {
            foreach (IntPtr n in _nodes[p]) NativeMemory.Free((void*)n);
            if (_heads[p] != IntPtr.Zero) NativeMemory.Free((void*)_heads[p]);
        }
        NativeMemory.Free(_gui);
    }
}

/// <summary>The server's panel switches reach every CX window that stands in for a stock panel. Oracle: a
/// <see cref="FakeDisabledPanels"/> written as the engine writes its own record, and counted draws and offers.</summary>
internal static class GuiPanelsSelfCheck
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "GuiPanels.SelfCheck");
        const uint areaA = 257, areaB = 258;

        using (var engine = new FakeDisabledPanels())
        {
            // Given a server that has disabled nothing
            // Then no panel reads as disabled
            check.Expect(!GuiPanels.Disabled(GuiPanel.Minimap) && !GuiPanels.Disabled(GuiPanel.Spellbook, areaA),
                         "nothing is disabled until the server disables it");

            // Given SetGuiPanelDisabled(oPC, GUI_PANEL_MINIMAP, TRUE, oAreaA)
            // Then the map is disabled for that area only, and no other panel is
            engine.Disable(GuiPanel.Minimap, areaA);
            check.Expect(GuiPanels.Disabled(GuiPanel.Minimap, areaA) && !GuiPanels.Disabled(GuiPanel.Minimap, areaB)
                         && !GuiPanels.Disabled(GuiPanel.Minimap),
                         "a disable that names an area covers that area only");
            check.Expect(!GuiPanels.Disabled(GuiPanel.Compass, areaA) && !GuiPanels.Disabled(GuiPanel.Inventory, areaA),
                         "a disabled panel leaves its neighbours alone");

            // Given SetGuiPanelDisabled(oPC, GUI_PANEL_MINIMAP, TRUE) as well
            // Then every area is covered, and taking it back leaves the first disable standing
            engine.Disable(GuiPanel.Minimap);
            check.Expect(GuiPanels.Disabled(GuiPanel.Minimap, areaB) && GuiPanels.Disabled(GuiPanel.Minimap),
                         "a disable that names no object covers every target");
            engine.Enable(GuiPanel.Minimap);
            check.Expect(!GuiPanels.Disabled(GuiPanel.Minimap, areaB) && GuiPanels.Disabled(GuiPanel.Minimap, areaA),
                         "enabling the panel for every target keeps the disable that names one");
            engine.Enable(GuiPanel.Minimap, areaA);

            // Given many targets disabled for one panel
            // Then each is found and one never named is not
            for (uint t = 1; t <= 40; t++) engine.Disable(GuiPanel.ExamineCreature, t * 7);
            bool all = true;
            for (uint t = 1; t <= 40; t++) all &= GuiPanels.Disabled(GuiPanel.ExamineCreature, t * 7);
            check.Expect(all && !GuiPanels.Disabled(GuiPanel.ExamineCreature, 8) && !GuiPanels.Disabled(GuiPanel.ExamineItem, 7),
                         "every one of forty disabled targets is found");

            // Given the spellbook disabled
            // When the player asks to open it
            // Then the open is refused, unless the server is the one opening it
            engine.Disable(GuiPanel.Spellbook);
            check.Expect(GuiPanels.RefuseOpen(GuiPanel.Spellbook), "an open of a disabled panel is refused");
            engine.ServerPopup = true;
            check.Expect(GuiPanels.ServerPopup && !GuiPanels.RefuseOpen(GuiPanel.Spellbook),
                         "the server may open a panel it has disabled");
            engine.ServerPopup = false;
            check.Expect(!GuiPanels.RefuseOpen(GuiPanel.Journal) && !GuiPanels.RefuseOpen(GuiPanel.None),
                         "an open of a panel the server left alone goes ahead");
            engine.Enable(GuiPanel.Spellbook);

            UiHost.Alone(() =>
            {
                // Given a window that stands in for the area map and one that stands in for nothing, overlapping
                int drawn = 0, over = 0, plain = 0, told = 0, pressed = 0;
                bool byServer = false;
                var map = new Window(10, 10, 100, 100)
                {
                    StandsFor = GuiPanel.Minimap,
                    PanelTarget = () => areaA,
                    ServerOpened = () => byServer,
                    DrawContent = () => drawn++,
                    DrawOver = () => over++,
                    OnPanelDisabled = () => told++,
                    OnMouseButton = (_, _, _, _) => { pressed++; return true; },
                    OnKey = (_, _) => true,
                    OnEscape = () => true,
                };
                var other = new Window(10, 10, 100, 100) { Focusable = false, DrawContent = () => plain++ };
                UiHost.SendToBack(other);

                void Frame() { foreach (UiLayer layer in UiHost.Layers) UiHost.DrawFrame(layer); }

                // When nothing is disabled
                // Then both draw and the map window takes the press
                Frame();
                check.Expect(drawn == 1 && over == 1 && plain == 1 && !map.PanelBlocked, "a window draws while its panel is enabled");
                check.Expect(UiHost.HitTest(50, 50) == map && UiHost.DispatchMouseButton(true, 1, 50, 50) && pressed == 1,
                             "a window takes input while its panel is enabled");
                UiHost.DispatchMouseButton(false, 1, 50, 50);
                UiHost.Focus(map);
                UiHost.RequestKeyboard(map, true);

                // When the server disables the map for the area the window shows
                // Then the window is told once, stops drawing, loses focus and keyboard, and is offered nothing
                engine.Disable(GuiPanel.Minimap, areaA);
                Frame();
                Frame();
                check.Expect(map.PanelBlocked && told == 1, $"a window is told once when its panel is disabled: told {told}");
                check.Expect(drawn == 1 && over == 1 && plain == 3, $"a disabled panel's window is not drawn: drew {drawn}, over {over}, other {plain}");
                check.Expect(UiHost.Focused != map && !map.WantsKeyboard && !UiHost.AnyKeyboardOwner,
                             "a disabled panel's window gives up focus and the keyboard");
                int before = pressed;
                check.Expect(UiHost.HitTest(50, 50) == other && !UiHost.DispatchMouseButton(true, 1, 50, 50) && pressed == before,
                             "a disabled panel's window takes no press, and the window under it is the one hit");
                check.Expect(!UiHost.DispatchKey(0x1B, 0) && !UiHost.DispatchKey((uint)'a', 0),
                             "a disabled panel's window takes no key");

                // When the window is one the server opened over its own disable
                // Then it is shown again
                byServer = true;
                Frame();
                check.Expect(!map.PanelBlocked && drawn == 2, "a window the server opened itself is shown over the disable");
                byServer = false;
                Frame();
                check.Expect(map.PanelBlocked && told == 2 && drawn == 2, "the block returns when the server's own open ends");

                // When the server enables the map again
                // Then the window draws and takes input again
                engine.Enable(GuiPanel.Minimap, areaA);
                Frame();
                check.Expect(!map.PanelBlocked && drawn == 3 && UiHost.HitTest(50, 50) == map, "a window comes back when its panel is enabled");

                // When the server disables the map for another area
                // Then this window is untouched
                engine.Disable(GuiPanel.Minimap, areaB);
                Frame();
                check.Expect(!map.PanelBlocked && drawn == 4, "a disable for another target leaves the window alone");
                engine.Enable(GuiPanel.Minimap, areaB);
            });
        }

        // Given no module loaded
        // Then nothing is disabled and nothing is refused
        IntPtr saved = GameGate.InGameGui;
        GameGate.InGameGui = IntPtr.Zero;
        check.Expect(!GuiPanels.Disabled(GuiPanel.Minimap) && !GuiPanels.RefuseOpen(GuiPanel.Minimap) && !GuiPanels.ServerPopup,
                     "outside a module no panel is disabled");
        GameGate.InGameGui = saved;

        if (check.Ok) log.Info("GuiPanels.SelfCheck: passed");
    }
}
