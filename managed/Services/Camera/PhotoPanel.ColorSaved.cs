using System;
using System.Text;
using CX.Alloy;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Camera;

/// <summary>The Color tab's saved looks, in its place while "Looks" is on: every <c>.cube</c> in the game's <c>override/</c>
/// folder, where the game finds a LUT by name, and the LUT this area draws. The files and every rule about them are Rust's
/// (<c>cx_host::services::alloy::color_look</c>).</summary>
internal static unsafe partial class PhotoPanel
{
    private static void ReadColorFiles()
    {
        PhotoSavedState t = S.ColorSaved;
        if (PaletteShare.OverrideDir() is not { } dir)
        {
            (S.Color.Files, S.Color.Ours, t.FolderTip) = ([], [], "The game's user folder is not known yet.");
            return;
        }
        S.Color.Files = RustHost.ColorFiles(dir, out S.Color.Ours);
        t.FolderTip = "Each look is a .txt file in " + dir + ": a .cube LUT any image editor reads. Give one to another player, or put theirs there. " +
                      "Delete is only for looks made here.";
    }

    private static void ColorSavedContent(VertexBatch b, GlyphAtlas small, float x0, float vy0, float x1, float vy1)
    {
        PhotoSavedState t = S.ColorSaved;
        t.Scroll.Scale = S.Sc;
        S.ViewTop = vy0;
        S.ViewBottom = vy1;

        float cy = vy0, y1 = cy + S.RowH;
        float openW = MathF.Round(AskW(small, "Open") + 1.5f * S.Pad), ox0 = x1 - openW;
        float saveW = MathF.Round(AskW(small, "Save") + 1.5f * S.Pad), sx0 = ox0 - S.Gap - saveW;
        NameBox(b, small, x0, cy, sx0 - S.Gap, "Name this look");
        if (TextButton(b, UiChrome.FlatOnly, small, Sureness(SavedSave, t.Name.Text, "Save"), sx0, cy, ox0 - S.Gap, y1, false, scrolled: false)) SaveLook();
        if (Hot(sx0, cy, ox0 - S.Gap, y1))
            Hover("photo:savelook", "Save the look under this name: up to 16 letters, numbers and _.", sx0, cy, y1);
        if (TextButton(b, UiChrome.FlatOnly, small, Sureness(SavedLoad, t.Name.Text, "Open"), ox0, cy, x1, y1, false, scrolled: false))
            LoadLook(t.Name.Text);
        if (Hot(ox0, cy, x1, y1))
            Hover("photo:openlook", "Open the LUT of this name, from the list or from the server's own files. One not made here becomes the LUT yours starts from.",
                  ox0, cy, y1);
        cy = y1 + S.Gap;
        string[] files = S.Color.Files;
        bool[] ours = S.Color.Ours;
        UiText.Draw(b, small, files.Length == 0 ? "Nothing saved yet." : "LUTs in your override folder", x0, Baseline(small, cy, S.RowH), Tx3, x1);
        if (Hot(x0, cy, x1, cy + S.RowH)) Hover(t.FolderTip, t.FolderTip, x0, cy, cy + S.RowH);
        cy += S.RowH;

        t.Scroll.SetRect(x0, cy, x1 - x0 + S.Pad * 0.5f, vy1 - cy);
        S.ViewTop = cy;
        float cx1 = x1 - t.Scroll.Width - S.Gap;
        b.ClipY(cy, vy1);
        float top = t.Scroll.ToScreen(0f);
        cy = top;
        string area = S.Color.AreaName;
        if (area.Length > 0 && Array.IndexOf(files, area) < 0) cy = LookRow(b, small, area, S.Color.AreaLabel, listed: false, ours: false, x0, cy, cx1);
        for (int i = 0; i < files.Length; i++) cy = LookRow(b, small, files[i], files[i], listed: true, ours[i], x0, cy, cx1);
        b.ClearClip();
        t.Scroll.ContentH = cy - top;
        t.Scroll.Clamp();
        t.Scroll.Draw(b, C(Grip), null, t.Scroll.Contains(S.Mx, S.My));
    }

    private static float LookRow(VertexBatch b, GlyphAtlas small, string name, string label, bool listed, bool ours, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH, next = y1 + S.Gap * 0.5f;
        if (!Visible(cy, y1)) return next;
        float delW = MathF.Round(AskW(small, "Delete") + S.Pad), useW = MathF.Round(UiText.Measure(small, "In use") + S.Pad);
        float openW = MathF.Round(AskW(small, "Open") + S.Pad);
        float dx0 = x1 - delW, ux0 = dx0 - S.Gap - useW, ox0 = ux0 - S.Gap - openW;
        NameCell(b, small, name, name == S.Color.Open, x0, cy, ox0 - S.Gap, label);
        if (TextButton(b, UiChrome.FlatOnly, small, Sureness(SavedLoad, name, "Open"), ox0, cy, ux0 - S.Gap, y1, false, scrolled: true)) LoadLook(name);
        if (!listed) return next;
        bool used = string.Equals(name, Lut.Name.V, StringComparison.OrdinalIgnoreCase);
        if (TextButton(b, UiChrome.FlatOnly, small, used ? "In use" : "Use", ux0, cy, dx0 - S.Gap, y1, used, scrolled: true))
        {
            if (used) Use(true);
            else UseLook(name);
        }
        if (HotIn(ux0, cy, dx0 - S.Gap, y1)) Hover("photo:uselook", "Whether this is your LUT while you play.", ux0, cy, y1);
        if (ours && TextButton(b, UiChrome.FlatOnly, small, Sureness(SavedDelete, name, "Delete"), dx0, cy, x1, y1, false, scrolled: true)) DeleteLook(name);
        return next;
    }

    /// <summary>Notes a command's answer: what it said on the status line and in the log, and the second press it waits for. True
    /// when it was done.</summary>
    private static bool Answered(byte cmd, string name, byte r)
    {
        PhotoSavedState t = S.ColorSaved;
        string said = RustHost.ColorText(RustHost.ColorTextSaid);
        t.Ask = 0;
        Changed();
        if (said.Length > 0) Say(said);
        if (r == RustHost.ColorAsks)
        {
            t.Ask = (byte)(cmd + 1);
            t.AskName = name;
            t.AskUntil = Environment.TickCount64 + 4000;
            return false;
        }
        S.Log?.Info("PhotoMode: looks: " + said);
        return r == RustHost.ColorDone;
    }

    private static void SaveLook()
    {
        PhotoSavedState t = S.ColorSaved;
        string typed = t.Name.Text;
        if (!Answered(SavedSave, typed, RustHost.ColorFileDo(SavedSave, typed, Asked(SavedSave, typed)))) return;
        StopTyping();
        ReadColorFiles();
        string name = RustHost.ColorText(RustHost.ColorTextOpen);
        t.Name.Set(name);
        // the game may hold the file it was before
        LutPass.Forget(name);
        if (S.Color.UseOnSave || LutPass.Shadowed(name)) UseOrWarn(name);
        S.Color.UseOnSave = false;
    }

    private static void UseOrWarn(string name)
    {
        if (S.Color.UseOnSave) UseLook(name);
        else Say("Saved, but the game finds another " + name + " first and uses that: pick another name.");
    }

    private static void DeleteLook(string name)
    {
        // Rust's delete is command 1; the ask is the list's own
        if (!Answered(SavedDelete, name, RustHost.ColorFileDo(1, name, Asked(SavedDelete, name)))) return;
        ReadColorFiles();
        LutPass.Forget(name);
        if (string.Equals(name, Lut.Name.V, StringComparison.OrdinalIgnoreCase)) Lut.Name.Set("");
    }

    /// <summary>Opens LUT <paramref name="typed"/>: a file of the list, else one of the game's own resources.</summary>
    private static void LoadLook(string typed)
    {
        string name = typed.Trim().ToLowerInvariant().Replace(' ', '_').Replace('-', '_');
        bool sure = Asked(SavedLoad, typed);
        byte r = OpenLook(name, null, tga: false, 1f, sure, follow: false);
        if (r == RustHost.ColorNotHere && LutFormat.SanitizeResRef(name).Length > 0 && LutPass.ReadAsset(name, out bool tga) is { } raw)
            r = OpenLook(name, raw, tga, 1f, sure, follow: false);
        if (!Answered(SavedLoad, typed, r)) return;
        StopTyping();
        S.ColorSaved.Name.Set(RustHost.ColorText(RustHost.ColorTextOpen));
        S.Color.Point = -1;
    }

    /// <summary>One load, and the second it takes when the look starts from a LUT that is not in the folder: the game's
    /// resources are asked for that one.</summary>
    private static byte OpenLook(string name, byte[]? raw, bool tga, float strength, bool sure, bool follow)
    {
        byte r = OpenLook(name, raw, tga, null, false, looked: false, strength, sure, follow);
        if (r != RustHost.ColorWantsStart) return r;
        byte[]? start = LutPass.ReadAsset(RustHost.ColorText(RustHost.ColorTextWanted), out bool startTga);
        return OpenLook(name, raw, tga, start, startTga, looked: true, strength, sure, follow);
    }

    private static byte OpenLook(string name, byte[]? raw, bool tga, byte[]? start, bool startTga, bool looked, float strength, bool sure, bool follow)
    {
        byte[] n = Encoding.UTF8.GetBytes(name);
        fixed (byte* np = n)
        fixed (byte* rp = raw)
        fixed (byte* sp = start)
        {
            var q = new RustColorLoad
            {
                Name = np, NameLen = (nuint)n.Length,
                Raw = rp, RawLen = (nuint)(raw?.Length ?? 0), Kind = tga ? RustHost.LutKindTga : RustHost.LutKindCube,
                Start = sp, StartLen = (nuint)(start?.Length ?? 0), StartKind = startTga ? RustHost.LutKindTga : RustHost.LutKindCube,
                Looked = looked ? (byte)1 : (byte)0, Strength = strength, Sure = sure ? (byte)1 : (byte)0, Follow = follow ? (byte)1 : (byte)0,
            };
            return RustHost.cxrs_color_load(&q);
        }
    }
}
