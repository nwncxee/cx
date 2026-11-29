using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;

namespace CX.Services.Chat;

/// <summary>The voice command menu (V unless the player rebinds it), drawn by the chatbox: the engine's menu keeps running (its letters,
/// selection and voice lines), its stock panel is hidden after <c>CQuickChat::Activate</c> and <c>UnHide</c>, and a
/// <see cref="VoicePanel"/> shows the current category's rows and sends a click to <c>HandleGuiMouseSelection</c>.</summary>
internal static unsafe class VoiceMenu
{
    /// <summary>The menu's lifetime state: the panel, the category its rows were read from, the hooks' originals and the seams.</summary>
    private sealed class VoiceMenuState
    {
        public readonly VoicePanel Panel = new();
        public IntPtr Category, Qc;
        public QuickChatActivateFn ActivateOrig;
        public QuickChatUnHideFn UnHideOrig;
        public Window? Window;
        public Func<uint, string> Text = Native.TlkText;
        public Action<IntPtr, int> Select = static (qc, i) => new CQuickChat(qc).QuickChatMouseSelect(i);
        public Action<IntPtr> HidePanel = static panel => new CGuiPanel(panel).GuiPanelHide();
    }

    private static readonly VoiceMenuState S = new();

    /// <summary>The panel, for the chat's self-checks.</summary>
    internal static VoicePanel Panel => S.Panel;

    /// <summary>Hooks the menu's open and unhide and registers its window. Unresolved, the stock panel runs.</summary>
    internal static void Init(ExtenderLog log, HookService hooks)
    {
        if (!SymbolMap.Require(log, "Voice command menu", SymbolMap.QuickChatActivate, SymbolMap.QuickChatUnHide,
                               SymbolMap.QuickChatMouseSelect, SymbolMap.GuiPanelHide)) return;
        if (!EngineLayout.Require(log, "Voice command menu", "CQuickChat", "CQuickChat_Category")) return;
        S.ActivateOrig = hooks.InstallQuickChatActivate(&OnActivate);
        if (S.ActivateOrig == null) return;
        S.UnHideOrig = hooks.InstallQuickChatUnHide(&OnUnHide);
        S.Window = NewWindow();
        log.Info("ChatService: the voice command menu draws in the chatbox; the stock panel stays hidden");
    }

    /// <summary>The menu's framework Window: drawn after the chat surfaces, so it is above the main chat window.</summary>
    internal static Window NewWindow()
    {
        S.Panel.Select = static i => S.Select(S.Qc, i);
        S.Panel.Placed = static (x, y, bottom) =>
        {
            ChatKnobs.VoiceX.Set(x); ChatKnobs.VoiceY.Set(y); ChatKnobs.VoiceBottom.Set(bottom); ChatKnobs.VoicePlaced.Set(true);
        };
        S.Panel.Resized = static w => ChatKnobs.VoiceW.Set(w);
        return new Window(0, 0, 0, 0)
        {
            Focusable = false,
            CapturesPointer = true,
            RaiseAboveNui = static () => !S.Panel.Floating && (ChatService.MainWindow?.AboveNui ?? false),
            DrawContent = Draw,
            OnMouseButton = static (down, button, x, y) => button == UiInputService.SdlButtonLeft
                                                           && (down ? S.Panel.Press(x, y) : S.Panel.Release(x, y)),
            OnMouseMotion = static (x, y) => S.Panel.Motion(x, y),
            OnMouseWheel = static dy => S.Panel.Wheel(dy),
            HitTestOverride = static (x, y) => Covers(x, y),
        };
    }

    /// <summary>Whether the menu takes the pointer at the point: over it, or holding a drag or a resize. The chat surfaces,
    /// walked before it, leave such a press or notch to it.</summary>
    internal static bool Covers(float x, float y) => S.Panel.Dragging || S.Panel.Resizing || S.Panel.Hit(x, y);

    [UnmanagedCallersOnly]
    private static void OnActivate(nint self)
    {
        S.ActivateOrig(self);
        Opened(self);
    }

    [UnmanagedCallersOnly]
    private static void OnUnHide(nint self)
    {
        if (S.UnHideOrig != null) S.UnHideOrig(self);
        Opened(self);
    }

    /// <summary>The engine opened or showed its menu on <paramref name="qc"/>: when active, detach the stock panel's
    /// model and clear the hidden bit so <c>CQuickChat::UnHide</c> never mistakes our hide for a toggled-off menu.</summary>
    internal static void Opened(IntPtr qc)
    {
        if (qc == IntPtr.Zero) return;
        CGuiPanel panel = new CQuickChat(qc).Panel;
        if (!panel.Active) return;
        S.Qc = qc;
        S.HidePanel(panel.Ptr);
        panel.ClearHiddenBit();
    }

    /// <summary>Read the engine's menu: open while it has a category and its panel is active; a new category re-reads the rows.</summary>
    internal static void Observe(CQuickChat qc)
    {
        CQuickChat_Category cur = qc.IsNull ? default : qc.Current;
        bool open = !cur.IsNull && qc.Panel.Active;
        S.Panel.Open = open;
        if (!open) { S.Category = IntPtr.Zero; S.Panel.CancelGrab(); return; }
        S.Qc = qc.Ptr;
        if (cur.Ptr == S.Category) return;
        S.Category = cur.Ptr;
        S.Panel.Show(Rows(cur));   // a category edge: one key press or click, never a frame
    }

    /// <summary>The category's rows as the stock menu lists them: a child whose text is not found is left off, and keeps its index.</summary>
    private static VoiceEntry[] Rows(CQuickChat_Category cat)
    {
        Span<IntPtr> kids = cat.ChildList;
        var rows = new System.Collections.Generic.List<VoiceEntry>(kids.Length);
        for (int i = 0; i < kids.Length; i++)
        {
            var kid = new CQuickChat_Category(kids[i]);
            if (kid.IsNull) continue;
            string text = S.Text(kid.Strref);
            if (text.Length > 0) rows.Add(new VoiceEntry(i, (char)kid.Hotkey, text));
        }
        return rows.ToArray();
    }

    /// <summary>Hot: follow the engine's menu, lay the panel out and draw it faded.</summary>
    private static void Draw()
    {
        CClientExoAppInternal intern = UiHostService.LiveInternal();
        Observe(intern.IsNull ? default : intern.QuickChat);
        Frame(Environment.TickCount64, TextRig.Atlas, !GameGate.InGame, TextRig.ViewportW, TextRig.ViewportH, true);
    }

    /// <summary>One frame of the panel at <paramref name="nowMs"/>: its mode and spot from the knobs, over the main chat window,
    /// hidden with the interface. With <paramref name="draw"/> it reaches the screen.</summary>
    internal static void Frame(long nowMs, GlyphAtlas? atlas, bool hidden, float vpW, float vpH, bool draw)
    {
        VoicePanel p = S.Panel;
        p.Floating = ChatKnobs.Voice.V == ChatKnobs.VoiceFloating;
        p.Hidden = hidden;
        p.Step(nowMs);
        ChatWindow? main = ChatService.MainWindow;
        if (atlas == null || main == null || p.Alpha <= 0f) return;
        (float, float, float)? spot = ChatKnobs.VoicePlaced.V ? (ChatKnobs.VoiceX.V, ChatKnobs.VoiceY.V, ChatKnobs.VoiceBottom.V) : null;
        p.Layout(atlas, (main.X, main.Y, main.W, main.H), spot, ChatKnobs.VoiceW.V, ChatKnobs.VoiceGrow.V == ChatKnobs.VoiceUp, vpW, vpH);
        ReadOnlySpan<float> verts = p.Build(atlas);
        if (draw) TextRig.DrawBatch(verts, verts.Length / VertexBatch.Floats, p.Alpha);
    }

    /// <summary>Points the menu's engine calls at fakes for a self-check and returns the real ones.</summary>
    internal static (Func<uint, string>, Action<IntPtr, int>, Action<IntPtr>) UseSeams(
        Func<uint, string> text, Action<IntPtr, int> select, Action<IntPtr> hide)
    {
        var was = (S.Text, S.Select, S.HidePanel);
        S.Text = text; S.Select = select; S.HidePanel = hide;
        return was;
    }

    /// <summary>Forget the open menu, for a self-check's clean start.</summary>
    internal static void Reset()
    {
        S.Category = S.Qc = IntPtr.Zero;
        S.Panel.Open = false;
        S.Panel.CancelGrab();
        S.Panel.Show([]);
        S.Panel.Hidden = true;   // a hidden step snaps the fade to gone
        S.Panel.Step(long.MinValue / 2);
        S.Panel.Hidden = false;
    }
}
