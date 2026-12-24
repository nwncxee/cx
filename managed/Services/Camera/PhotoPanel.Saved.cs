using System;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Camera;

/// <summary>The toolset's saved skies: a name to save under and the list of what was saved, in the Sky and Camera tabs' place while
/// "Saved" is on; the Color tab's list (<c>PhotoPanel.ColorSaved.cs</c>) shares the name box and the second press. The files, their format and every rule about them are Rust's
/// (<c>cx_host::services::alloy::photo_saved</c>, <c>cx_core::alloy::sky::photo::saved</c>); this draws the list and sends
/// one command per press.</summary>
internal static unsafe partial class PhotoPanel
{
    private const byte SavedSave = 0, SavedLoad = 1, SavedDelete = 2;
    private const byte SavedDone = 1, SavedAsks = 2;
    private const uint KeyReturn = 0x0D, KeyEscape = 0x1B, KeyKpEnter = 0x40000058; // not-an-offset: SDL keycodes
    /// <summary>The folder of saved skies, beside cx.cfg.</summary>
    internal const string SavedFolder = "cx-photo";

    private sealed class PhotoSavedState(int nameMax)
    {
        public bool Open, Typing;
        public readonly TextInput Name = new() { MaxLength = nameMax };
        public readonly ScrollColumn Scroll = new() { BarWidthPx = 8f };
        public string[] Names = [];
        /// <summary>The sky last saved or loaded, marked in the list.</summary>
        public string Current = "";
        public string FolderTip = "";

        /// <summary>A press that would lose something, waiting for its second.</summary>
        public byte Ask;
        public string AskName = "";
        public long AskUntil;

        // the name box as last drawn
        public float Bx0, By0, Bx1, By1;
    }

    /// <summary>The shown tab's saved list.</summary>
    private static PhotoSavedState Saved => S.Tab == TabColor ? S.ColorSaved : S.SkySaved;

    /// <summary>The column that scrolls now: the shown tab's or its saved list's.</summary>
    private static ScrollColumn Column => Saved.Open ? Saved.Scroll : S.Tab switch
    {
        TabColor => S.Color.Scroll,
        TabCamera => S.Film.Scroll,
        _ => S.Scroll,
    };

    /// <summary>The Saved button in the toolset's header, right of the tabs.</summary>
    private static void SavedButton(VertexBatch b, Skin? skin, GlyphAtlas small, float x0, float cy, float x1)
    {
        float bx1 = MathF.Min(x0 + MathF.Round(UiText.Measure(small, "Saved") + 2f * S.Pad), x1);
        if (bx1 <= x0) return;
        if (TextButton(b, skin, small, "Saved", x0, cy, bx1, cy + S.RowH, Saved.Open, scrolled: false)) ShowSaved(!Saved.Open);
        if (!Hot(x0, cy, bx1, cy + S.RowH)) return;
        if (S.Tab == TabColor)
            Hover("photo:savedlooks", "Save this look to a file, or open one: yours, or any LUT in the game's override folder.", x0, cy, cy + S.RowH);
        else
            Hover("photo:saved", "Save this scene to a file, or load one: the look, your changes, the picture, and the animation with the camera's path.",
                  x0, cy, cy + S.RowH);
    }

    private static void ShowSaved(bool open)
    {
        StopTyping();
        S.Drag = 0;
        Saved.Open = open;
        Saved.Ask = 0;
        S.Color.UseOnSave = false;
        if (open) ReadSaved();
    }

    private static void ReadSaved()
    {
        if (S.Tab == TabColor)
        {
            ReadColorFiles();
            return;
        }
        ReadSkies();
    }

    private static void ReadSkies()
    {
        string dir = EngineLink.ConfigPath(SavedFolder);
        S.SkySaved.Names = RustHost.PhotoSavedNames(dir);
        S.SkySaved.FolderTip = "Each sky is a file in " + dir + ". Give one to another player, or put theirs there.";
    }

    private static void SavedContent(VertexBatch b, GlyphAtlas small, float x0, float vy0, float x1, float vy1)
    {
        if (S.Tab == TabColor)
        {
            ColorSavedContent(b, small, x0, vy0, x1, vy1);
            return;
        }
        PhotoSavedState t = Saved;
        t.Scroll.Scale = S.Sc;
        S.ViewTop = vy0;
        S.ViewBottom = vy1;

        // the name and Save stay put over the list
        float cy = vy0, y1 = cy + S.RowH;
        float saveW = MathF.Round(AskW(small, "Save") + 2f * S.Pad), sx0 = x1 - saveW;
        NameBox(b, small, x0, cy, sx0 - S.Gap, "Name this sky");
        if (TextButton(b, UiChrome.FlatOnly, small, Sureness(SavedSave, t.Name.Text, "Save"), sx0, cy, x1, y1, false, scrolled: false))
            Do(SavedSave, t.Name.Text);
        if (Hot(sx0, cy, x1, y1))
            Hover("photo:save", "Save the look, your changes, the scene, the picture, and the animation with the camera's path under this name.", sx0, cy, y1);
        cy = y1 + S.Gap;
        UiText.Draw(b, small, t.Names.Length == 0 ? "Nothing saved yet." : "Your saved skies", x0, Baseline(small, cy, S.RowH), Tx3, x1);
        if (Hot(x0, cy, x1, cy + S.RowH)) Hover(t.FolderTip, t.FolderTip, x0, cy, cy + S.RowH);
        cy += S.RowH;

        t.Scroll.SetRect(x0, cy, x1 - x0 + S.Pad * 0.5f, vy1 - cy);
        S.ViewTop = cy;
        float cx1 = x1 - t.Scroll.Width - S.Gap;
        b.ClipY(cy, vy1);
        float top = t.Scroll.ToScreen(0f);
        cy = top;
        // a command reads the list again: draw the one this pass began with
        string[] names = t.Names;
        foreach (string name in names) cy = SavedRow(b, small, name, x0, cy, cx1);
        b.ClearClip();
        t.Scroll.ContentH = cy - top;
        t.Scroll.Clamp();
        t.Scroll.Draw(b, C(Grip), null, t.Scroll.Contains(S.Mx, S.My));
    }

    /// <summary>The box the shown list's name is typed in.</summary>
    private static void NameBox(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1, string hint)
    {
        PhotoSavedState t = Saved;
        float y1 = cy + S.RowH;
        (t.Bx0, t.By0, t.Bx1, t.By1) = (x0, cy, x1, y1);
        UiChrome.Edit(b, UiChrome.FlatOnly, x0, cy, x1, y1, t.Typing);
        t.Name.Draw(b, small, x0 + S.Gap, x1 - S.Gap, cy, y1, Baseline(small, cy, S.RowH), 1f, t.Typing, hint);
        if (!Clicked(x0, cy, x1, y1)) return;
        t.Name.MouseDown(small, x0 + S.Gap, x1 - S.Gap, S.PressX);
        StartTyping();
    }

    /// <summary>One saved thing's name (<paramref name="label"/> in its place when given), marked when it is the current one; a
    /// press puts the name in the box, to save over.</summary>
    private static void NameCell(VertexBatch b, GlyphAtlas small, string name, bool current, float x0, float cy, float x1, string? label = null)
    {
        float y1 = cy + S.RowH;
        bool hot = HotIn(x0, cy, x1, y1);
        Fill(b, x0, cy, x1, y1, CatBg, hot ? 1f : 0.85f);
        if (current) Fill(b, x0, cy, x0 + MathF.Max(2f, 3f * S.Sc), y1, Accent);
        UiText.Draw(b, small, label ?? name, x0 + S.Gap * 1.5f, Baseline(small, cy, S.RowH), current || hot ? Hi : Tx, x1 - S.Gap);
        if (hot) Hover(name, label ?? name, x0, cy, y1);
        if (ClickedIn(x0, cy, x1, y1)) Saved.Name.Set(name);
    }

    private static float SavedRow(VertexBatch b, GlyphAtlas small, string name, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH, next = y1 + S.Gap * 0.5f;
        if (!Visible(cy, y1)) return next;
        float delW = MathF.Round(AskW(small, "Delete") + S.Pad), loadW = MathF.Round(AskW(small, "Load") + 2f * S.Pad);
        float dx0 = x1 - delW, lx0 = dx0 - S.Gap - loadW, nx1 = lx0 - S.Gap;
        NameCell(b, small, name, string.Equals(name, Saved.Current, StringComparison.OrdinalIgnoreCase), x0, cy, nx1);
        if (TextButton(b, UiChrome.FlatOnly, small, Sureness(SavedLoad, name, "Load"), lx0, cy, dx0 - S.Gap, y1, false, scrolled: true))
            Do(SavedLoad, name);
        if (TextButton(b, UiChrome.FlatOnly, small, Sureness(SavedDelete, name, "Delete"), dx0, cy, x1, y1, false, scrolled: true))
            Do(SavedDelete, name);
        return next;
    }

    private static bool Asked(byte cmd, string name)
        => Saved.Ask == cmd + 1 && Saved.AskName == name && Environment.TickCount64 < Saved.AskUntil;

    private static string Sureness(byte cmd, string name, string label) => Asked(cmd, name) ? Sure : label;

    private static void Do(byte cmd, string typed)
    {
        PhotoSavedState t = Saved;
        byte r = RustHost.PhotoSavedDo(cmd, typed.Trim(), Asked(cmd, typed), out string said);
        t.Ask = 0;
        if (said.Length > 0) Say(said);
        if (r == SavedAsks)
        {
            t.Ask = (byte)(cmd + 1);
            t.AskName = typed;
            t.AskUntil = Environment.TickCount64 + 4000;
            return;
        }
        S.Log?.Info("PhotoMode: saved skies: " + said);
        if (r != SavedDone) return;
        StopTyping();
        string name = typed.Trim();
        if (cmd != SavedDelete) t.Current = name;
        else if (string.Equals(t.Current, name, StringComparison.OrdinalIgnoreCase)) t.Current = "";
        if (cmd != SavedDelete) t.Name.Set(name);
        ReadSaved();
    }

    // ---- the name box ----

    private static void StartTyping()
    {
        if (S.Win is not { } w) return;
        if (!Saved.Typing)
        {
            Saved.Typing = true;
            UiHost.RequestKeyboard(w, true);
        }
        if (EngineFn.SdlStartTextInput != null) EngineFn.SdlStartTextInput();
    }

    private static void StopTyping()
    {
        if (!Saved.Typing) return;
        Saved.Typing = false;
        Saved.Name.MouseUp();
        if (S.Win is { } w) UiHost.RequestKeyboard(w, false);
    }

    private static bool InNameBox(float x, float y)
        => Saved.Open && x >= Saved.Bx0 && x < Saved.Bx1 && y >= Saved.By0 && y < Saved.By1;

    /// <summary>Every key while the box has the keyboard: Enter saves, Escape leaves the box and not photo mode.</summary>
    private static bool OnKey(uint key, int mods)
    {
        if (!Saved.Typing) return false;
        if (key == KeyEscape) StopTyping();
        else if (key is KeyReturn or KeyKpEnter)
        {
            if (S.Tab == TabColor) SaveLook();
            else Do(SavedSave, Saved.Name.Text);
        }
        else Saved.Name.Key(key, mods, out _);
        return true;
    }

    private static void OnText(IntPtr payload)
    {
        if (Saved.Typing && payload != IntPtr.Zero) Saved.Name.Insert(Marshal.PtrToStringUTF8(payload));
    }
}
