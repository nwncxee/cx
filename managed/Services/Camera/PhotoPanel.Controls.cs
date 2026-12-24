using System;
using System.Globalization;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Engine;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Camera;

/// <summary>What every tab of the toolset is built from: sections that fold, a row's label, its slider and the box its value is
/// typed in, the reset button, and the one text box at a time that has the keyboard. A row draws its slider with the id of
/// what it moves; a drag and a typed value both end in <see cref="Put"/>, which knows what each id sets.</summary>
internal static unsafe partial class PhotoPanel
{
    /// <summary>Which text box has the keyboard.</summary>
    private const int TypeNone = 0, TypeName = 1, TypeNumber = 2, TypeSearch = 3;
    private const uint KeyTab = 0x09, KeyUp = 0x40000052, KeyDown = 0x40000051; // not-an-offset: SDL keycodes
    /// <summary>A value box of the strip, and an edge of the panel being dragged (1 the left, 2 the top).</summary>
    private const int IdStrip = 13 << 24, IdSize = 14 << 24;
    private const int StripLength = 0, StripKeyTime = 1, StripDays = 2, StripHead = 3, StripSpeed = 4, StripMotion = 5;

    private sealed class PhotoTypingState
    {
        public int Kind;
        public TextInput? Into;
        // its box as last drawn
        public float X0, Y0, X1, Y1;
        public readonly TextInput Number = new() { MaxLength = 12 };
        public readonly TextInput Search = new() { MaxLength = 40 };

        /// <summary>The value typed: what its slider moves (0 while Tab is on its way to the next), its range, and the text it began
        /// with.</summary>
        public int Id;
        public float Lo, Hi, Step;
        public string Seed = "";

        /// <summary>Tab's way: from one value to the one drawn after it (<see cref="Move"/> 1) or before it (-1), which is then
        /// wanted.</summary>
        public int Want, From, Prev, Move;
        public float PrevY;
        public bool Found, Stale;

        // the hovered value's tooltip, made once
        public int TipId;
        public float TipLo, TipHi;
        public string Tip = "";
    }

    // ---- sections ----

    private static bool Visible(float y0, float y1) => y1 > S.ViewTop && y0 < S.ViewBottom;

    /// <summary>A section's title bar, which folds it open and shut, with how many of its values are
    /// <paramref name="changed"/>. Whether its rows are to be drawn.</summary>
    private static bool Section(VertexBatch b, GlyphAtlas small, string title, ref bool open, int changed, float x0, ref float cy, float x1)
    {
        cy += S.Gap * 0.5f;
        float y1 = cy + S.RowH;
        if (Visible(cy, y1))
        {
            bool hot = HotIn(x0, cy, x1, y1);
            Fill(b, x0, cy, x1, y1, CatBg, hot ? 1f : 0.85f);
            float tx = x0 + S.Gap, sign = UiText.Measure(small, "+");
            UiText.Draw(b, small, open ? "-" : "+", tx, Baseline(small, cy, S.RowH), Accent2, x1);
            float end = UiText.Draw(b, small, title, tx + sign + S.Gap, Baseline(small, cy, S.RowH), hot ? Hi : Tx, x1);
            if (changed > 0 && S.Fmt.AsSpan().TryWrite(CultureInfo.InvariantCulture, $"{changed} changed", out int n))
                UiText.DrawTyped(b, small, S.Fmt.AsSpan(0, n), end + S.Gap * 2f, Baseline(small, cy, S.RowH), Accent, x1);
            if (ClickedIn(x0, cy, x1, y1)) open = !open;
        }
        cy = y1 + S.Gap * 0.5f;
        return open;
    }

    /// <summary>Readies <paramref name="col"/> for a tab's rows between <paramref name="vy0"/> and <paramref name="vy1"/>; where the
    /// first one starts. <see cref="EndColumn"/> draws its bar.</summary>
    private static float BeginColumn(VertexBatch b, ScrollColumn col, float x0, float vy0, float x1, float vy1, out float cx1)
    {
        col.Scale = S.Sc;
        col.SetRect(x0, vy0, x1 - x0 + S.Pad * 0.5f, vy1 - vy0);
        S.ViewTop = vy0;
        S.ViewBottom = vy1;
        cx1 = x1 - col.Width - S.Gap;
        b.ClipY(vy0, vy1);
        return col.ToScreen(0f);
    }

    private static void EndColumn(VertexBatch b, ScrollColumn col, float top, float cy)
    {
        b.ClearClip();
        col.ContentH = cy + S.Gap - top;
        col.Clamp();
        col.Draw(b, C(Grip), null, col.Contains(S.Mx, S.My));
    }

    // ---- buttons ----

    private static bool Arrow(VertexBatch b, GlyphAtlas small, string glyph, float x0, float y0, float x1, float y1)
    {
        bool hot = HotIn(x0, y0, x1, y1);
        UiChrome.Button(b, UiChrome.FlatOnly, x0, y0, x1, y1, active: false, hot);
        float gw = UiText.Measure(small, glyph);
        UiText.Draw(b, small, glyph, MathF.Round((x0 + x1 - gw) * 0.5f), Baseline(small, y0, y1 - y0), hot ? Hi : Tx, x1);
        return ClickedIn(x0, y0, x1, y1);
    }

    private static bool TextButton(VertexBatch b, Skin? skin, GlyphAtlas small, string label, float x0, float y0, float x1, float y1,
                                   bool active, bool scrolled)
    {
        bool hot = scrolled ? HotIn(x0, y0, x1, y1) : Hot(x0, y0, x1, y1);
        UiChrome.Button(b, skin, x0, y0, x1, y1, active, hot);
        float lw = UiText.Measure(small, label);
        UiText.Draw(b, small, label, MathF.Round(MathF.Max(x0 + 4f, (x0 + x1 - lw) * 0.5f)), Baseline(small, y0, y1 - y0),
                    active || hot ? Hi : Tx, x1 - 2f);
        return scrolled ? ClickedIn(x0, y0, x1, y1) : Clicked(x0, y0, x1, y1);
    }

    /// <summary>A button that may have nothing to do now: then only its outline and its name, faint.</summary>
    private static bool PlainButton(VertexBatch b, Skin? skin, GlyphAtlas small, string label, float x0, float y0, float x1, float y1,
                                    bool active, bool enabled)
    {
        if (enabled) return TextButton(b, skin, small, label, x0, y0, x1, y1, active, scrolled: false);
        Outline(b, x0, y0, x1, y1, PanelChrome.Frame, 0.5f);
        UiText.Draw(b, small, label, MathF.Round((x0 + x1 - UiText.Measure(small, label)) * 0.5f), Baseline(small, y0, y1 - y0), Tx3, x1);
        return false;
    }

    private static void Switch(VertexBatch b, float x0, float y0, float x1, float y1, bool on, bool hot)
    {
        Fill(b, x0, y0, x1, y1, on ? Accent : Track);
        Outline(b, x0, y0, x1, y1, hot ? Accent2 : PanelChrome.Frame);
        float k = y1 - y0 - 4f;
        float kx = on ? x1 - 2f - k : x0 + 2f;
        Fill(b, kx, y0 + 2f, kx + k, y1 - 2f, hot ? Hi : Tx);
    }

    private static bool ResetButton(VertexBatch b, GlyphAtlas small, float x0, float y0, float x1, float y1,
                                    string tip = "Back to the look's value.")
    {
        float inset = MathF.Round(S.RowH * 0.12f);
        bool hot = HotIn(x0, y0, x1, y1);
        UiChrome.Button(b, UiChrome.FlatOnly, x0, y0 + inset, x1, y1 - inset, active: false, hot);
        float gw = UiText.Measure(small, "x");
        UiText.Draw(b, small, "x", MathF.Round((x0 + x1 - gw) * 0.5f), Baseline(small, y0, y1 - y0), hot ? Hi : Tx2, x1);
        if (hot) Hover(tip, tip, x0, y0, y1);
        return ClickedIn(x0, y0, x1, y1);
    }

    private static void Swatch(VertexBatch b, float r, float g, float bl, float x0, float y0, float x1, float y1)
    {
        b.Rect(x0, y0, x1, y1, Math.Clamp(r, 0f, 1f), Math.Clamp(g, 0f, 1f), Math.Clamp(bl, 0f, 1f), 1f);
        Outline(b, x0, y0, x1, y1, PanelChrome.Frame);
    }

    // ---- a row's label and slider ----

    private static float ResetW() => MathF.Round(S.RowH * 0.8f);

    private static float LabelW(float x0, float x1) => MathF.Round((x1 - x0) * 0.42f);

    /// <summary>A row's label, marked when the player changed it, with its tooltip.</summary>
    private static void Label(VertexBatch b, GlyphAtlas small, string label, object tipKey, string tip, bool touched,
                              float lx, float cy, float x1, bool strong = false)
    {
        float lw = LabelW(lx, x1);
        if (touched) Fill(b, lx - 6f * S.Sc, cy + S.RowH * 0.3f, lx - 3f * S.Sc, cy + S.RowH * 0.7f, Accent);
        UiText.Draw(b, small, label, lx, Baseline(small, cy, S.RowH), touched ? Hi : strong ? Tx : Tx2, lx + lw - S.Gap);
        if (HotIn(lx, cy, lx + lw, cy + S.RowH)) Hover(tipKey, tip, lx, cy, cy + S.RowH);
    }

    /// <summary>A slider from the label column to the value, over <paramref name="lo"/>..<paramref name="hi"/>, and the value in a box
    /// that a press opens for typing. Both set what <paramref name="id"/> stands for (<see cref="Put"/>).
    /// <paramref name="tapered"/>: the low end takes more of the track. <paramref name="step"/>: a drag lands on multiples of
    /// it. <paramref name="centered"/>: the bar runs from the middle, for a value that goes both ways from none.</summary>
    private static void Slider(VertexBatch b, GlyphAtlas small, int id, float v, float lo, float hi, float x0, float cy, float x1,
                               bool tapered = false, float step = 0f, bool centered = false)
    {
        float rb = ResetW(), valW = MathF.Round(56f * S.Sc), y1 = cy + S.RowH;
        float vx1 = x1 - rb - S.Gap, tx0 = x0 + LabelW(x0, x1), tx1 = vx1 - valW - S.Gap;
        float my = cy + S.RowH * 0.5f, th = MathF.Max(3f, MathF.Round(4f * S.Sc));
        float f = Math.Clamp(RustHost.KpSliderNormF32(v, lo, hi, tapered), 0f, 1f);
        bool hot = HotIn(tx0, cy, tx1, y1) || S.Drag == id;
        // the theme's Track is near the panel's own fill: the groove takes the faint text colour so its length shows
        Fill(b, tx0, my - th * 0.5f, tx1, my + th * 0.5f, Tx3, 0.35f);
        float from = centered ? 0.5f : 0f;
        Fill(b, tx0 + (tx1 - tx0) * MathF.Min(from, f), my - th * 0.5f, tx0 + (tx1 - tx0) * MathF.Max(from, f), my + th * 0.5f, Accent, hot ? 1f : 0.8f);
        float kw = MathF.Round(6f * S.Sc), kx = tx0 + (tx1 - tx0) * f;
        Fill(b, kx - kw * 0.5f, cy + S.RowH * 0.22f, kx + kw * 0.5f, cy + S.RowH * 0.78f, hot ? Hi : Tx);

        float shown = S.Drag == id ? ValueAt(S.Mx, lo, hi, tx0, tx1, tapered, step) : v;
        int n = shown.TryFormat(S.Fmt, out int digits, ValueFormat(shown), CultureInfo.InvariantCulture) ? digits : 0;
        ValueBox(b, small, id, S.Fmt.AsSpan(0, n), v, lo, hi, step, vx1 - valW, cy, vx1, y1, scrolled: true);

        if (ClickedIn(tx0 - kw, cy, tx1 + kw, y1)) S.Drag = id;
        if (S.Drag != id || hi <= lo) return;
        float next = ValueAt(S.Mx, lo, hi, tx0, tx1, tapered, step);
        if (next != v) Put(id, next);
    }

    /// <summary>The digits a value shows: about three that count, so a drag on a small one (a haze density) is seen.</summary>
    private static string ValueFormat(float v) => MathF.Abs(v) switch
    {
        >= 100f => "0.#",
        >= 10f => "0.##",
        >= 0.1f => "0.###",
        >= 0.01f => "0.####",
        _ => "0.#####",
    };

    private static float ValueAt(float mx, float lo, float hi, float tx0, float tx1, bool tapered, float step = 0f)
        => RustHost.KpSliderSnapF32(RustHost.KpSliderXToNorm(mx, tx0, tx1), lo, hi, step, tapered);

    /// <summary>Sets what <paramref name="id"/> stands for, from a drag or as typed. What is a setting is kept when the drag ends
    /// (<see cref="LetGo"/>).</summary>
    private static void Put(int id, float v)
    {
        int at = id & ~KindMask;
        switch (id & KindMask)
        {
            case IdFieldSlider:
                RustHost.cxrs_photo_set(S.Rows[at >> ElementBits].Field, (uint)(at & ((1 << ElementBits) - 1)), v);
                break;
            case IdSceneSlider:
                RustHost.cxrs_photo_set_scene((uint)at, v);
                break;
            case IdColorSlider:
                RustHost.cxrs_color_set((uint)at, v);
                Moved();
                break;
            case IdStrength:
                Lut.Strength.SetTransient(v / 100f);
                break;
            case IdLens:
                SetLens(at, v);
                break;
            case IdPicture:
                SetPicture(at, v);
                break;
            case IdFilmKnob:
                FilmKnob(at).SetTransient(v);
                break;
            case IdStrip:
                PutStrip(at, v);
                break;
        }
    }

    // ---- typing a value ----

    /// <summary>A value in its box: a press opens it for typing, with all of it selected.</summary>
    private static void ValueBox(VertexBatch b, GlyphAtlas small, int id, ReadOnlySpan<char> shown, float v, float lo, float hi, float step,
                                 float x0, float y0, float x1, float y1, bool scrolled)
    {
        PhotoTypingState t = S.Type;
        if (t.Want == id)
        {
            t.Want = 0;
            BeginNumber(id, v, lo, hi, step);
        }
        float inset = MathF.Round(S.RowH * 0.12f), room = MathF.Round(4f * S.Sc);
        if (t.Kind == TypeNumber && t.Id == id)
        {
            (t.X0, t.Y0, t.X1, t.Y1) = (x0, y0, x1, y1);
            UiChrome.Edit(b, UiChrome.FlatOnly, x0, y0 + inset, x1, y1 - inset, focused: true);
            t.Number.Draw(b, small, x0 + room, x1 - 2f, y0, y1, Baseline(small, y0, y1 - y0), 1f, focused: true);
            if (scrolled ? ClickedIn(x0, y0, x1, y1) : Clicked(x0, y0, x1, y1)) t.Number.MouseDown(small, x0 + room, x1 - 2f, S.PressX);
            return;
        }
        bool hot = scrolled ? HotIn(x0, y0, x1, y1) : Hot(x0, y0, x1, y1);
        Fill(b, x0, y0 + inset, x1, y1 - inset, Input);
        Outline(b, x0, y0 + inset, x1, y1 - inset, hot ? Accent2 : PanelChrome.Frame, hot ? 1f : 0.45f);
        if (hot)
        {
            if (t.TipId != id || t.TipLo != lo || t.TipHi != hi)
            {
                (t.TipId, t.TipLo, t.TipHi) = (id, lo, hi);
                t.Tip = "Press to type a value, from " + ValueText(lo) + " to " + ValueText(hi) + ". Enter takes it, Tab goes on to the next, the up " +
                        "and down arrows nudge it, Escape leaves it as it was.";
            }
            Hover(t.Tip, t.Tip, x0, y0, y1);
        }
        UiText.DrawTyped(b, small, shown, MathF.Round(MathF.Max(x0 + 2f, x1 - room - UiText.Measure(small, shown))), Baseline(small, y0, y1 - y0),
                         hot ? Hi : Tx, x1);
        if (scrolled ? ClickedIn(x0, y0, x1, y1) : Clicked(x0, y0, x1, y1)) BeginNumber(id, v, lo, hi, step);
    }

    private static string ValueText(float v) => v.ToString(ValueFormat(v), CultureInfo.InvariantCulture);

    private static void BeginNumber(int id, float v, float lo, float hi, float step)
    {
        PhotoTypingState t = S.Type;
        (t.Id, t.Lo, t.Hi, t.Step, t.Move) = (id, lo, hi, step, 0);
        t.Seed = ValueText(v);
        t.Number.Set(t.Seed, selectAll: true);
        StartTyping(TypeNumber, t.Number);
    }

    /// <summary>What was typed, into what it stands for: one change, with its own place in Undo.</summary>
    private static void TakeNumber()
    {
        PhotoTypingState t = S.Type;
        (int id, string text) = (t.Id, t.Number.Text);
        t.Id = 0;
        if (id == 0 || text == t.Seed || string.IsNullOrWhiteSpace(text)) return;
        byte r = RustHost.UiTypedNumber(text, t.Lo, t.Hi, out double v);
        if (r == 0)
        {
            Say("'" + text + "' is not a number.");
            return;
        }
        if (r == 2) Say((v <= t.Lo ? "The least here is " : "The most here is ") + ValueText((float)v) + ".");
        PutOnce(id, (float)v);
    }

    private static void PutOnce(int id, float v)
    {
        Put(id, v);
        S.Drag = id;
        LetGo();
    }

    /// <summary>An arrow key in the box: a step up or down, ten with Shift.</summary>
    private static void Nudge(float steps)
    {
        PhotoTypingState t = S.Type;
        if (RustHost.UiTypedNumber(t.Number.Text, t.Lo, t.Hi, out double v) == 0) return;
        float next = Math.Clamp((float)v + steps * (t.Step > 0f ? t.Step : (t.Hi - t.Lo) / 100f), t.Lo, t.Hi);
        PutOnce(t.Id, next);
        t.Seed = ValueText(next);
        t.Number.Set(t.Seed, selectAll: true);
    }

    /// <summary>Tab: what was typed is taken, and the next value (<paramref name="way"/> 1) or the one before it opens.</summary>
    private static void NextNumber(int way)
    {
        PhotoTypingState t = S.Type;
        int from = t.Id;
        TakeNumber();
        (t.From, t.Move, t.Found, t.Prev, t.Want, t.Stale) = (from, way, false, 0, 0, false);
    }

    /// <summary>Every row with a value passes here before it is drawn, also where it is scrolled out of view: Tab finds its way by
    /// it.</summary>
    private static void Pass(int id, float cy)
    {
        PhotoTypingState t = S.Type;
        if (t.Move == 0) return;
        if (t.Move > 0)
        {
            if (t.Found) Land(id, cy);
            else t.Found = id == t.From;
        }
        else if (id != t.From) (t.Prev, t.PrevY) = (id, cy);
        else if (t.Prev != 0) Land(t.Prev, t.PrevY);
    }

    private static void Land(int id, float cy)
    {
        S.Type.Want = id;
        S.Type.Move = 0;
        if (cy < S.ViewTop) Column.Offset -= S.ViewTop - cy;
        else if (cy + S.RowH > S.ViewBottom) Column.Offset += cy + S.RowH - S.ViewBottom;
        Column.Clamp();
    }

    /// <summary>After the whole toolset was drawn: with no value for Tab to go on to, the keyboard goes back.</summary>
    private static void EndPass()
    {
        PhotoTypingState t = S.Type;
        if (t.Kind != TypeNumber || t.Id != 0) return;
        if (t.Move != 0 || t.Stale) StopTyping();
        t.Stale = true;
    }

    // ---- the text box with the keyboard ----

    /// <summary>A box for words: a name or a search. A press gives it the keyboard.</summary>
    private static void WordBox(VertexBatch b, GlyphAtlas small, int kind, TextInput into, float x0, float y0, float x1, string hint)
    {
        PhotoTypingState t = S.Type;
        float y1 = y0 + S.RowH;
        bool mine = t.Kind == kind && t.Into == into;
        if (mine) (t.X0, t.Y0, t.X1, t.Y1) = (x0, y0, x1, y1);
        UiChrome.Edit(b, UiChrome.FlatOnly, x0, y0, x1, y1, mine);
        into.Draw(b, small, x0 + S.Gap, x1 - S.Gap, y0, y1, Baseline(small, y0, S.RowH), 1f, mine, hint);
        if (!Clicked(x0, y0, x1, y1)) return;
        into.MouseDown(small, x0 + S.Gap, x1 - S.Gap, S.PressX);
        StartTyping(kind, into);
        (t.X0, t.Y0, t.X1, t.Y1) = (x0, y0, x1, y1);
    }

    private static void StartTyping(int kind, TextInput into)
    {
        if (S.Win is not { } w) return;
        PhotoTypingState t = S.Type;
        bool held = t.Kind != TypeNone;
        (t.Kind, t.Into) = (kind, into);
        if (!held) UiHost.RequestKeyboard(w, true);
        if (EngineFn.SdlStartTextInput != null) EngineFn.SdlStartTextInput();
    }

    /// <summary>The keyboard goes back to the camera; a value half typed is taken.</summary>
    private static void StopTyping()
    {
        PhotoTypingState t = S.Type;
        if (t.Kind == TypeNone) return;
        bool number = t.Kind == TypeNumber;
        t.Into?.MouseUp();
        (t.Kind, t.Into, t.Want, t.Move) = (TypeNone, null, 0, 0);
        if (number) TakeNumber();
        if (S.Win is { } w) UiHost.RequestKeyboard(w, false);
    }

    private static bool InTypingBox(float x, float y)
        => S.Type is { Kind: not TypeNone } t && x >= t.X0 && x < t.X1 && y >= t.Y0 && y < t.Y1;

    /// <summary>Every key while a box has the keyboard: Enter takes a value, saves under a name or ends a search; Escape leaves the box
    /// and not photo mode.</summary>
    private static bool OnKey(uint key, int mods)
    {
        PhotoTypingState t = S.Type;
        bool enter = key is KeyReturn or KeyKpEnter, shift = (mods & SdlKeymod.Shift) != 0;
        if (t.Kind == TypeNone) return false;
        if (key == KeyEscape)
        {
            t.Id = 0;
            if (t.Kind == TypeSearch) t.Search.Clear();
            StopTyping();
        }
        else if (enter && t.Kind == TypeName)
        {
            if (Saved == S.ColorSaved) SaveLook();
            else Do(SavedSave, Saved.Name.Text);
        }
        else if (enter) StopTyping();
        else if (t.Kind != TypeNumber) t.Into?.Key(key, mods, out _);
        else if (t.Id == 0) return true;
        else if (key == KeyTab) NextNumber(shift ? -1 : 1);
        else if (key is KeyUp or KeyDown) Nudge((key == KeyUp ? 1f : -1f) * (shift ? 10f : 1f));
        else t.Number.Key(key, mods, out _);
        return true;
    }

    private static void OnText(IntPtr payload)
    {
        PhotoTypingState t = S.Type;
        if (t.Kind != TypeNone && payload != IntPtr.Zero && !(t.Kind == TypeNumber && t.Id == 0)) t.Into?.Insert(Marshal.PtrToStringUTF8(payload));
    }
}
