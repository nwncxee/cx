using System;
using CX.Alloy;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Camera;

/// <summary>The toolset's saved scenes: a name to save under and the list of what was saved, in the tabs' place while "Scenes" is on;
/// the Color tab's list of looks (<c>PhotoPanel.ColorSaved.cs</c>) shares the name box and the second press. The files, their
/// format and every rule about them are Rust's (<c>cx_host::services::alloy::photo_saved</c>,
/// <c>cx_core::alloy::sky::photo::saved</c>); this draws the list and sends one command per press.</summary>
internal static unsafe partial class PhotoPanel
{
    private const byte SavedSave = 0, SavedLoad = 1, SavedDelete = 2;
    private const byte SavedDone = 1, SavedAsks = 2;
    private const uint KeyReturn = 0x0D, KeyEscape = 0x1B, KeyKpEnter = 0x40000058; // not-an-offset: SDL keycodes
    /// <summary>The folder of saved skies, beside cx.cfg.</summary>
    internal const string SavedFolder = "cx-photo";

    private sealed class PhotoSavedState(int nameMax)
    {
        public bool Open;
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
    }

    /// <summary>The list that is open, at most one of the two; with none, the scenes'.</summary>
    private static PhotoSavedState Saved => S.ColorSaved.Open ? S.ColorSaved : S.SkySaved;

    /// <summary>The column that scrolls now: the shown tab's or its saved list's.</summary>
    private static ScrollColumn Column => Saved.Open ? Saved.Scroll : S.Tab switch
    {
        TabColor => S.Color.Scroll,
        TabCamera => S.Film.Scroll,
        TabPicture => S.Picture.Scroll,
        _ => S.Scroll,
    };

    private static void ShowSaved(PhotoSavedState list, bool open)
    {
        StopTyping();
        LetGo();
        S.SkySaved.Open = S.ColorSaved.Open = false;
        list.Open = open;
        list.Ask = 0;
        S.Color.UseOnSave = false;
        if (open) ReadSaved();
    }

    private static void ReadSaved()
    {
        if (Saved == S.ColorSaved)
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
        S.SkySaved.FolderTip = "Each scene is a file in " + dir + ". Give one to another player, or put theirs there.";
    }

    private static void SavedContent(VertexBatch b, GlyphAtlas small, float x0, float vy0, float x1, float vy1)
    {
        if (Saved == S.ColorSaved)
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
        NameBox(b, small, x0, cy, sx0 - S.Gap, "Name this scene");
        if (TextButton(b, UiChrome.FlatOnly, small, Sureness(SavedSave, t.Name.Text, "Save"), sx0, cy, x1, y1, false, scrolled: false))
            Do(SavedSave, t.Name.Text);
        if (Hot(sx0, cy, x1, y1))
            Hover("photo:save", "Save the camera's path, the picture, the color, the sky and every key under this name.", sx0, cy, y1);
        cy = y1 + S.Gap;
        UiText.Draw(b, small, t.Names.Length == 0 ? "Nothing saved yet." : "Your saved scenes", x0, Baseline(small, cy, S.RowH), Tx3, x1);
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
        => WordBox(b, small, TypeName, Saved.Name, x0, cy, x1, hint);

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
        S.Log?.Info("PhotoMode: saved scenes: " + said);
        if (r != SavedDone) return;
        StopTyping();
        string name = typed.Trim();
        if (cmd != SavedDelete) t.Current = name;
        else if (string.Equals(t.Current, name, StringComparison.OrdinalIgnoreCase)) t.Current = "";
        if (cmd != SavedDelete) t.Name.Set(name);
        ReadSaved();
        if (cmd == SavedLoad) GiveLooks();
    }

    /// <summary>After a scene is loaded: the LUTs its color looks start from, which the file only names. What the game does not have
    /// here is said.</summary>
    private static void GiveLooks()
    {
        Changed();
        S.Color.Follows = false;
        string missing = "";
        for (uint i = 0; RustHost.PhotoLookWanted(i) is { Length: > 0 } name;)
        {
            // one that is taken leaves the list, and the next is at its place
            if (LutPass.ReadAsset(name, out bool tga) is { } raw && RustHost.PhotoLookGive(name, raw, tga ? RustHost.LutKindTga : RustHost.LutKindCube)) continue;
            missing += (missing.Length > 0 ? ", " : "") + name;
            i++;
        }
        if (missing.Length > 0) Say("Loaded, but its colors start from LUTs that are not here, or have changed: " + missing + ".");
    }
}
