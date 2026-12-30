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
    private const string FaceOwner = "voicemenu";

    /// <summary>The menu's lifetime state: the panel, the category its rows were read from, and the seams.
    /// Engine hooks (<c>CQuickChat::Activate</c>, <c>UnHide</c>) live in <c>cx_host::services::voice_menu</c>.</summary>
    private sealed class VoiceMenuState
    {
        public readonly VoicePanel Panel = new();
        public readonly ThemedSkin Skin = new();
        public ExtenderLog? Log;
        public float HeldFacePx, VpW, VpH;
        public IntPtr Category, Qc;
        public Window? Window;
        public Func<uint, string> Text = Native.TlkText;
        public Action<IntPtr, int> Select = static (qc, i) => new CQuickChat(qc).QuickChatMouseSelect(i);
        public Action<IntPtr> HidePanel = static panel => new CGuiPanel(panel).GuiPanelHide();
    }

    private static readonly VoiceMenuState S = new();

    /// <summary>The panel, for the chat's self-checks.</summary>
    internal static VoicePanel Panel => S.Panel;

    /// <summary>Hooks the menu's open and unhide in <c>cx_host::services::voice_menu</c> and registers its window.
    /// Unresolved, the stock panel runs.</summary>
    internal static void Init(ExtenderLog log, HookService hooks)
    {
        S.Log = log;
        if (!RustHost.VoiceMenuInit(hooks, (nuint)(delegate* unmanaged[Cdecl]<nint, void>)&OnRustOpened)) return;
        S.Window = NewWindow();
    }

    /// <summary>The menu's framework Window: drawn after the chat surfaces, so it is above the main chat window.</summary>
    internal static Window NewWindow()
    {
        S.Panel.Select = static i => S.Select(S.Qc, i);
        S.Panel.Placed = static (x, y, bottom) =>
        {
            ChatKnobs.VoicePlacement.SavePosition(x, y, S.Panel.W, S.Panel.H, (int)S.VpW, (int)S.VpH);
            ChatKnobs.VoiceBottom.Set(bottom);
        };
        S.Panel.Resized = ChatKnobs.VoicePlacement.SaveWidth;
        return new Window(0, 0, 0, 0)
        {
            Focusable = false,
            CapturesPointer = true,
            RaiseAboveNui = static () => ChatService.MainWindow?.AboveNui ?? false,
            DrawContent = Draw,
            OnMouseButton = static (down, button, x, y) => button == UiInputService.SdlButtonLeft
                                                           && (down ? S.Panel.Press(x, y) : S.Panel.Release(x, y)),
            OnMouseMotion = static (x, y) => S.Panel.Motion(x, y),
            OnMouseWheel = static dy => S.Panel.Wheel(dy),
            HitTestOverride = static (x, y) => Covers(x, y),
            // The pointer grab is gone with the focus: a title drag or an edge resize ends where it is and saves
            // nothing, as when the menu closes mid-drag, instead of following the pointer back in.
            OnFocusLost = static () => S.Panel.CancelGrab(),
        };
    }

    /// <summary>Whether the menu takes the pointer at the point: over it, or holding a drag or a resize. The chat surfaces,
    /// walked before it, leave such a press or notch to it.</summary>
    internal static bool Covers(float x, float y) => S.Panel.Dragging || S.Panel.Resizing || S.Panel.Hit(x, y);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustOpened(nint qc) => S.Qc = qc;

    /// <summary>The engine opened or showed its menu on <paramref name="qc"/>: when active, detach the stock panel's
    /// model and clear the hidden bit so <c>CQuickChat::UnHide</c> never mistakes our hide for a toggled-off menu.
    /// Kept as an internal seam for <c>VoiceMenuRegressions.SelfCheck</c>; live hooks run in <c>cx_host</c>.</summary>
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
        bool wasOpen = S.Panel.Open;
        bool open = !cur.IsNull && qc.Panel.Active;
        S.Panel.Open = open;
        if (!open) { S.Category = IntPtr.Zero; S.Panel.CancelGrab(); return; }
        if (!wasOpen) UiSound.PlayOpen();
        S.Qc = qc.Ptr;
        if (cur.Ptr == S.Category) return;
        if (wasOpen) UiSound.PlaySelect();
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

    /// <summary>Hot: follow the engine's menu, lay the panel out and draw it faded. With the chatbox off the stock panel
    /// shows the menu.</summary>
    private static void Draw()
    {
        if (!ChatService.Enabled) return;
        CClientExoAppInternal intern = UiHostService.LiveInternal();
        Observe(intern.IsNull ? default : intern.QuickChat);
        Frame(Environment.TickCount64, TextRig.Atlas, !GameGate.InGame, TextRig.ViewportW, TextRig.ViewportH, true);
    }

    /// <summary>Scaled voice-menu atlas from <see cref="ChatKnobs.VoiceScale"/>; zero-alloc in the steady state.</summary>
    private static GlyphAtlas VoiceAtlas(GlyphAtlas atlas)
    {
        float scale = ChatKnobs.VoiceScale.V;
        if (!float.IsFinite(scale) || MathF.Abs(scale - 1f) <= 0.001f)
        {
            if (S.HeldFacePx > 0f && TextRig.Ready) { TextRig.ReleaseFace(S.HeldFacePx, FaceOwner); S.HeldFacePx = 0f; }
            return atlas;
        }
        if (!TextRig.Ready) return atlas;
        float px = Math.Clamp(MathF.Round(TextRig.FacePx(0) * Math.Clamp(scale, 0.75f, 2f)), TextRig.MinFontPx, 72f);
        if (px != S.HeldFacePx)
        {
            if (S.HeldFacePx > 0f) TextRig.ReleaseFace(S.HeldFacePx, FaceOwner);
            S.HeldFacePx = px;
            return TextRig.Face(px, FaceOwner) ?? atlas;
        }
        return TextRig.BakedFace(px) ?? atlas;
    }

    /// <summary>One frame of the panel at <paramref name="nowMs"/>: its mode and spot from the knobs, over the main chat window,
    /// hidden with the interface. With <paramref name="draw"/> it reaches the screen.</summary>
    internal static void Frame(long nowMs, GlyphAtlas? atlas, bool hidden, float vpW, float vpH, bool draw)
    {
        S.VpW = vpW; S.VpH = vpH;
        VoicePanel p = S.Panel;
        p.Floating = ChatKnobs.Voice.V == ChatKnobs.VoiceFloating;
        p.Opacity = ChatKnobs.VoiceOpacity.V;
        p.Hidden = hidden;
        p.Step(nowMs);
        ChatWindow? main = ChatService.MainWindow;
        if (atlas == null || main == null || p.Alpha <= 0f) return;
        GlyphAtlas drawAtlas = draw ? VoiceAtlas(atlas) : atlas;
        (float, float, float)? spot = null;
        if (ChatKnobs.VoicePlaced.V)
        {
            if (ChatKnobs.VoicePlacement.HasAnchor && vpW > 0f && vpH > 0f)
            {
                float refW = p.W > 0f ? p.W : MathF.Max(VoicePanel.MinW, ChatKnobs.VoiceW.V);
                float refH = MathF.Max(1f, ChatKnobs.VoiceBottom.V - ChatKnobs.VoiceY.V);
                ChatKnobs.VoicePlacement.ResolvePosition((int)vpW, (int)vpH, refW, refH,
                    ChatKnobs.VoiceX.V, ChatKnobs.VoiceY.V, out float sx, out float sy);
                spot = (sx, sy, sy + refH);
            }
            else
            {
                spot = (ChatKnobs.VoiceX.V, ChatKnobs.VoiceY.V, ChatKnobs.VoiceBottom.V);
            }
        }
        p.Layout(drawAtlas, (main.X, main.Y, main.W, main.H), spot, ChatKnobs.VoiceW.V, ChatKnobs.VoiceGrow.V == ChatKnobs.VoiceUp, vpW, vpH);
        Skin? skin = draw ? S.Skin.Begin(S.Log) : null;
        ReadOnlySpan<float> verts = p.Build(drawAtlas, skin);
        if (!draw) return;
        if (skin != null)
        {
            if (!p.Floating)
            {
                ReadOnlySpan<float> dim = p.BuildDim(drawAtlas);
                if (dim.Length > 0) TextRig.DrawBatch(dim, dim.Length / VertexBatch.Floats, p.Alpha);
            }
            skin.Flush(p.Alpha);
        }
        TextRig.DrawBatch(verts, verts.Length / VertexBatch.Floats, p.Alpha);
    }

    /// <summary>Points the menu's engine calls at fakes for a self-check and returns the real ones.</summary>
    internal static (Func<uint, string>, Action<IntPtr, int>, Action<IntPtr>) UseSeams(
        Func<uint, string> text, Action<IntPtr, int> select, Action<IntPtr> hide)
    {
        var was = (S.Text, S.Select, S.HidePanel);
        S.Text = text; S.Select = select; S.HidePanel = hide;
        return was;
    }

    /// <summary>Forget the open menu: the chatbox was turned off, or a self-check wants a clean start.</summary>
    internal static void Reset()
    {
        RustHost.VoiceMenuReset();
        S.Category = S.Qc = IntPtr.Zero;
        S.Panel.Open = false;
        S.Panel.CancelGrab();
        S.Panel.Show([]);
        S.Panel.Hidden = true;   // a hidden step snaps the fade to gone
        S.Panel.Step(long.MinValue / 2);
        S.Panel.Hidden = false;
    }
}
