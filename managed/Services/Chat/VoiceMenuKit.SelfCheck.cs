using System;
using System.Collections.Generic;
using CX.Engine;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Nui;
using CX.Ui;

namespace CX.Services.Chat;

/// <summary>A fake of the engine's voice command menu for the voice menu checks: a root of three categories (one whose
/// text is not in the talk table), each a list of voice lines, and the menu's panel. The engine's own letter and
/// click handling is stood in for by writing what it writes (CQuickChat::ProcessKey, HandleSelection).</summary>
internal sealed unsafe class VoiceMenuKit : IDisposable
{
    /// <summary>The talk table the fake menu's strrefs read from; 12 is not in it.</summary>
    internal static readonly Dictionary<uint, string> Tlk = new()
    {
        [10] = "combat", [11] = "social", [20] = "attack", [21] = "heal", [30] = "hello", [31] = "goodbyeeveryoneandfarewelltoallofyouhere", [32] = "yes", [33] = "no",
    };

    /// <summary>A setting's value and its loaded line, put back after an example.</summary>
    private readonly struct Held(string key, Knob? knob, string? stored, string? raw)
    {
        internal static Held Of(string key)
        {
            Knob? k = KnobGroup.Find(key);
            return new Held(key, k, k?.FormatStored(), Settings.Raw(key));
        }

        internal void Restore()
        {
            if (stored != null) knob?.Parse(stored);
            if (raw != null) Settings.Read(key + "=" + raw + "\n");
            else Settings.Forget(key);
        }
    }

    private const int CategoryBytes = 0x20, MenuBytes = 0x200;   // not-an-offset: scratch sizes of a fake category and menu
    private readonly NuiScratch _mem = new();
    public readonly CQuickChat Qc;
    public readonly CQuickChat_Category Root, Combat, Social, Missing;
    /// <summary>The child indexes a click sent to the engine, in order.</summary>
    public readonly List<int> Selected = new();
    /// <summary>The panels the stock-panel hide was asked for.</summary>
    public readonly List<IntPtr> HiddenPanels = new();
    /// <summary>Times <c>CQuickChat::UnHide</c> saw the hidden bit set and turned on engine keyboard mode.</summary>
    public int UnHideKeyboardOns;
    private readonly (Func<uint, string>, Action<IntPtr, int>, Action<IntPtr>) _was;

    public VoiceMenuKit()
    {
        Qc = new CQuickChat(_mem.Block(MenuBytes));
        Missing = Category('x', 12);
        Combat = Category('c', 10, Category('a', 20), Category('h', 21));
        Social = Category('s', 11, Category('g', 30), Category('b', 31), Category('y', 32), Category('n', 33));
        Root = Category('\0', 0, Missing, Combat, Social);
        _was = VoiceMenu.UseSeams(
            s => Tlk.TryGetValue(s, out string? t) ? t : "",
            (_, i) => Selected.Add(i),
            p => { HiddenPanels.Add(p); new CGuiPanel(p).FakeHide(); });
        VoiceMenu.Reset();
    }

    private CQuickChat_Category Category(char key, uint strref, params CQuickChat_Category[] kids)
    {
        var c = new CQuickChat_Category(_mem.Block(CategoryBytes));
        c.Hotkey = (byte)key;
        c.Strref = strref;
        if (kids.Length > 0)
        {
            c.Children = _mem.Block(kids.Length * IntPtr.Size);
            c.ChildCount = (ushort)kids.Length;
            Span<IntPtr> list = c.ChildList;
            for (int i = 0; i < kids.Length; i++) list[i] = kids[i].Ptr;
        }
        return c;
    }

    /// <summary>V: the engine's Activate opens the menu at its root and activates the panel, then CX's after-hook runs.</summary>
    public void PressV()
    {
        Qc.Current = Root;
        SetState(1u);
        VoiceMenu.Opened(Qc.Ptr);
    }

    /// <summary>The engine picked category <paramref name="c"/>: its letter or a click on it.</summary>
    public void Enter(CQuickChat_Category c) => Qc.Current = c;

    /// <summary>The engine closed the menu: clears Current and runs <c>CGuiPanel::Deactivate</c> (bit 1 only).</summary>
    public void Close()
    {
        Qc.Current = default;
        Qc.Panel.FakeDeactivate();
    }

    /// <summary>Another screen deactivated the menu's panel (CGuiPanel::Deactivate), leaving its category in place.</summary>
    public void DeactivatePanel() => Qc.Panel.FakeDeactivate();

    /// <summary>The engine's <c>CQuickChat::Hide</c> on <c>ToggleOff</c>: hides the panel only while active.</summary>
    public void EngineHide()
    {
        if (Qc.Panel.Active) Qc.Panel.FakeHide();
    }

    /// <summary>The engine's <c>CQuickChat::UnHide</c> on <c>UnToggleOff</c> (closing Options / HUD toggle / cutscene),
    /// followed by CX's after-hook: if the hidden bit is set, the engine clears it and turns on keyboard mode.</summary>
    public void EngineUnHide()
    {
        if (Qc.Panel.Hidden)
        {
            Qc.Panel.ClearHiddenBit();
            UnHideKeyboardOns++;
        }
        VoiceMenu.Opened(Qc.Ptr);
    }

    private void SetState(uint s) => Qc.Panel.FakeState(s);

    /// <summary>One frame at <paramref name="ms"/>: the menu reads the engine, then lays out and builds.</summary>
    public void Frame(long ms, GlyphAtlas atlas, bool hidden = false, float vpW = 1920f, float vpH = 1080f)
    {
        VoiceMenu.Observe(Qc);
        VoiceMenu.Frame(ms, atlas, hidden, vpW, vpH, false);
    }

    /// <summary>Frames from <paramref name="from"/> to <paramref name="to"/> ms, 16 ms apart.</summary>
    public void Frames(GlyphAtlas atlas, long from, long to, bool hidden = false, float vpW = 1920f, float vpH = 1080f)
    {
        for (long t = from; t <= to; t += 16) Frame(t, atlas, hidden, vpW, vpH);
    }

    /// <summary>One example on a fresh fake menu, overlay mode and never placed, in a registry of the menu's window alone.</summary>
    internal static void Run(Checker check, string code, Action<Checker, VoiceMenuKit, GlyphAtlas> body)
    {
        Held[] held = { Held.Of("chat.voicemenu"), Held.Of("chat.voicex"), Held.Of("chat.voicey"), Held.Of("chat.voiceplaced"),
                         Held.Of("chat.voicegrow"), Held.Of("chat.voicebottom"), Held.Of("chat.voicew"),
                         Held.Of("chat.voiceanchor"), Held.Of("chat.voiceap"), Held.Of("chat.voiceox"), Held.Of("chat.voiceoy") };
        try { RunHeld(check, code, body); }
        finally { foreach (Held h in held) h.Restore(); }
    }

    private static void RunHeld(Checker check, string code, Action<Checker, VoiceMenuKit, GlyphAtlas> body)
    {
        ChatKnobs.Voice.Parse("0");
        ChatKnobs.VoicePlaced.Parse("0");
        ChatKnobs.VoiceX.Parse("0");
        ChatKnobs.VoiceY.Parse("0");
        ChatKnobs.VoiceGrow.Parse("0");
        ChatKnobs.VoiceBottom.Parse("0");
        ChatKnobs.VoiceW.Parse("0");
        ChatKnobs.VoicePlacement.AnchorMode.Parse(UiAnchor.ModeAuto);
        ChatKnobs.VoicePlacement.AnchorPoint.Parse("");
        ChatKnobs.VoicePlacement.OffX.Parse("0");
        ChatKnobs.VoicePlacement.OffY.Parse("0");
        UiHost.Alone(() =>
        {
            using var kit = new VoiceMenuKit();
            VoiceMenu.NewWindow();
            try { body(check, kit, ChatExamplesKit.Atlas()); }
            catch (Exception e) { check.Expect(false, $"{code} threw {e.GetType().Name}: {e.Message}"); }
        });
    }

    /// <summary>The rows the panel draws, top to bottom, each as its letters (the kit atlas draws only a..z).</summary>
    public static List<string> Rows(GlyphAtlas atlas)
    {
        var rows = new SortedDictionary<float, List<ChatExamplesKit.Quad>>();
        foreach (var q in ChatExamplesKit.Quads(VoiceMenu.Panel.Build(atlas)))
        {
            if (ChatExamplesKit.Letter(q) == '\0') continue;
            if (!rows.TryGetValue(q.Y1, out var row)) rows[q.Y1] = row = new();
            row.Add(q);
        }
        var lines = new List<string>();
        foreach (var row in rows.Values)
        {
            row.Sort((a, b) => a.X0.CompareTo(b.X0));
            var s = new System.Text.StringBuilder();
            foreach (var q in row) s.Append(ChatExamplesKit.Letter(q));
            lines.Add(s.ToString());
        }
        return lines;
    }

    public void Dispose()
    {
        VoiceMenu.Reset();
        VoiceMenu.UseSeams(_was.Item1, _was.Item2, _was.Item3);
        _mem.Dispose();
    }
}
