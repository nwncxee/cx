using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Setup;

/// <summary>Who the window asks: a new player, one whose setup is older than the window, or one who opened it from the
/// settings.</summary>
internal enum SetupReason : byte { FirstRun, Existing, Again }

/// <summary>
/// The setup window's pages as they are drawn: the texts wrapped for the size they are shown at, and the parts where
/// <c>cx_core::ui::setup</c> puts them. It holds no setting and writes none; <see cref="SetupService"/> does.
/// </summary>
internal sealed class SetupWindow
{
    private const float BodyPx = 16f, SmallPx = 13.5f, TitlePx = 21f;
    /// <summary>The parts of the game's art that scroll with the rows, so they are cut at the list's edge.</summary>
    private static readonly int[] RowParts = [NativeChrome.Button, NativeChrome.ButtonHot, NativeChrome.ButtonOn, NativeChrome.ButtonOnHot];
    private static readonly string[] ButtonNames = ["use", "adjust", "skip", "back", "quit", "later"];

    internal bool Open;
    internal SetupReason Reason;
    /// <summary>Why CX's graphics cannot run here, or null.</summary>
    internal string? NoGraphics;
    /// <summary>What went wrong with the last choice, shown on the page until the next one, or null.</summary>
    internal string? Failed;
    internal SetupPageRow[] Rows = [];
    /// <summary>The second page's choices, not yet written.</summary>
    internal RustSetupRow[] Draft = [];
    internal IReadOnlyList<string> Waits = [];
    internal RustSetupModel Model;
    internal GlyphAtlas? Body, Small, Title;
    internal float FitScale = 1f;

    private RustSetupLayout _at;
    private RustSetupIn _in;
    private RustSetupRowRects[] _rects = [];
    private string _title = "";
    private string[] _intro = [], _note = [];
    private readonly string[][] _cards = new string[SetupPages.Cards.Length][];
    private string[][] _help = [];
    private readonly string[] _buttons = ["Use this", "Adjust", "Skip", "Back", "Quit game now", "Later"];
    private bool _stale = true, _tell;

    internal ref readonly RustSetupLayout At => ref _at;
    internal ReadOnlySpan<RustSetupRowRects> RowRects => _rects;

    /// <summary>The scale and the font sizes for a screen.</summary>
    internal static (float Scale, float Body, float Small, float Title) Fit(float vw, float vh, float gui)
    {
        float s = RustHost.SetupScale(vw, vh, gui, out _, out _, out _);
        return (s, MathF.Round(BodyPx * s), MathF.Round(SmallPx * s), MathF.Round(TitlePx * s));
    }

    internal void Begin(SetupReason reason, string? noGraphics)
    {
        (Open, Reason, NoGraphics, Failed, Rows, Draft) = (true, reason, noGraphics, null, [], []);
        Model = RustHost.SetupOpen(reason == SetupReason.FirstRun, noGraphics != null);
        _buttons[RustHost.SetupSkip - 1] = reason == SetupReason.FirstRun ? "Skip" : "Keep my setup";
        Changed();
    }

    internal void Go(byte page)
    {
        RustHost.SetupGo(ref Model, page);
        Changed();
    }

    /// <summary>The texts or their size changed: wrap and place them again, and log where the parts came to be.</summary>
    internal void Changed() => _stale = _tell = true;

    internal byte Pointer(bool? down, float x, float y) => RustHost.SetupPointer(ref Model, in _at, Draft, _rects, down, x, y);
    internal void Wheel(float dy) => RustHost.SetupWheel(ref Model, in _at, dy);
    internal byte Key(uint sdlKey, bool shift) => RustHost.SetupKey(ref Model, in _at, Draft, _rects, sdlKey, shift);

    /// <summary>Put the parts in their places for this frame. False while the text cannot be measured.</summary>
    internal bool Place(float vw, float vh, ExtenderLog? log)
    {
        if (Body == null || Small == null || Title == null) return false;
        if (_stale || _in.Vw != vw || _in.Vh != vh || _in.Scale != FitScale) Measure(vw, vh);
        for (int i = 0; i < Draft.Length; i++)
            Draft[i].Flags = (byte)((Rows[i].Section.Length > 0 ? RustHost.SetupRowSection : 0) | (Off(i) ? RustHost.SetupRowOff : 0));
        RustHost.SetupLayout(ref Model, in _in, Draft, _rects, out _at);
        if (!_tell) return true;
        _tell = false;
        if (log != null) Tell(log);
        return true;
    }

    /// <summary>A row that cannot be changed now: the graphics on a card that cannot run them, or a row whose own switch
    /// is off.</summary>
    private bool Off(int i)
    {
        if (NoGraphics != null && ReferenceEquals(Rows[i].Knob, Alloy.Renderer.Enabled)) return true;
        int needs = Rows[i].Needs is { } on ? Array.IndexOf(Rows, on) : -1;
        return needs >= 0 && (Draft[needs].Value == 0 || Off(needs));
    }

    private unsafe void Measure(float vw, float vh)
    {
        _stale = false;
        RustHost.SetupScale(vw, vh, FitScale, out float text, out float card, out float help);
        (_title, string intro, string note) = Words();
        _intro = KnobPanel.Wrap(Body, intro, text);
        _note = Model.Page == RustHost.SetupRestart ? [.. Waits.Select(static w => "-  " + w)] : note.Length > 0 ? KnobPanel.Wrap(Small, note, text) : [];
        _in = new()
        {
            Vw = vw, Vh = vh, Scale = FitScale, BodyH = Body!.LineHeight, SmallH = Small!.LineHeight, TitleH = Title!.LineHeight,
            IntroLines = (uint)_intro.Length, NoteLines = (uint)_note.Length,
        };
        for (int i = 0; i < _cards.Length; i++)
        {
            _cards[i] = KnobPanel.Wrap(Small, SetupPages.Cards[i].Text, card);
            _in.CardLines[i] = (uint)_cards[i].Length;
        }
        for (int i = 0; i < _buttons.Length; i++)
            _in.ButtonsW[i] = MathF.Round(MathF.Max(104f * FitScale, UiText.Measure(Body, _buttons[i]) + 34f * FitScale));

        if (_help.Length != Rows.Length) (_help, _rects) = (new string[Rows.Length][], new RustSetupRowRects[Rows.Length]);
        for (int i = 0; i < Rows.Length; i++)
        {
            string says = NoGraphics != null && ReferenceEquals(Rows[i].Knob, Alloy.Renderer.Enabled) ? CannotRun() : Rows[i].Help;
            _help[i] = says.Length > 0 ? KnobPanel.Wrap(Small, says, help) : [];
            Draft[i].HelpLines = (byte)_help[i].Length;
            Draft[i].ChoicesW = Rows[i].Choices.Length * ChoiceWidth(Rows[i].Choices);
        }
    }

    private float ChoiceWidth(string[] choices)
    {
        float widest = 0f;
        foreach (string c in choices) widest = MathF.Max(widest, UiText.Measure(Small!, c));
        return MathF.Round(widest + 18f * FitScale);
    }

    private string CannotRun() => $"Sorry, CX's graphics won't run on this computer: {NoGraphics}";

    /// <summary>The page's title, what stands under it, and what stands over the buttons.</summary>
    private (string Title, string Intro, string Note) Words()
    {
        switch (Model.Page)
        {
            case RustHost.SetupAdjust:
                string from = Model.Card < SetupPages.Cards.Length ? $"You're starting from {SetupPages.Cards[Model.Card].Title}." : "This is what you have now.";
                return ("Make it yours", from + " Change whatever you like. Nothing happens until you press Use this.", Failed ?? "");
            case RustHost.SetupRestart:
                return ("One restart and you're done", "Your setup is saved. These will change the next time you start the game:", "");
        }
        (string title, string intro) = Reason switch
        {
            SetupReason.FirstRun => ("Welcome to CX!", "CX can fix a few bugs and stay out of your way, or give you a whole new look. Pick what sounds like you. You can change any of it later."),
            SetupReason.Existing => ("CX has some new setups", "Want to try one? If you're happy with what you have, press Keep my setup and your settings stay the way they are."),
            _ => ("How do you want to play?", "Pick a new setup, or keep the one you have."),
        };
        string note = Failed ?? (Reason == SetupReason.FirstRun
            ? "If you skip this, you get just the fixes. You can come back to it any time from Settings."
            : "You won't lose your current setup. CX saves it first, and you can bring it back from Settings.");
        return (title, intro, NoGraphics != null && Failed == null ? CannotRun() + ". " + note : note);
    }

    /// <summary>One line with the window's place and each button's, for a scripted run to press.</summary>
    private void Tell(ExtenderLog log)
    {
        var sb = new System.Text.StringBuilder(FormattableString.Invariant($"SetupWindow: page={Model.Page} scale={_at.Scale:0.##} window="));
        Add(_at[RustHost.SetupRWindow]);
        for (int i = 0; i < ButtonNames.Length; i++)
            if (_at[RustHost.SetupRButton + i] is { Any: true } r) { sb.Append(' ').Append(ButtonNames[i]).Append('='); Add(r); }
        for (int i = 0; Model.Page == RustHost.SetupChoose && i < SetupPages.Cards.Length; i++) { sb.Append(" card").Append(i).Append('='); Add(_at[RustHost.SetupRCard + i]); }
        log.Info(sb.ToString());

        void Add(RustRectF r) => sb.Append(CultureInfo.InvariantCulture, $"{r.X0:0},{r.Y0:0},{r.X1:0},{r.Y1:0}");
    }

    /// <summary>The whole window: the dimmed screen into <paramref name="back"/>, the window into <paramref name="b"/>, and
    /// the second page's rows into <paramref name="rows"/>, each drawn over the one before.</summary>
    internal void Emit(VertexBatch back, VertexBatch b, VertexBatch rows, Skin? skin, Skin? rowSkin)
    {
        GlyphAtlas body = Body!, small = Small!, title = Title!;
        float s = _at.Scale;
        Fill(back, 0f, 0f, _in.Vw, _in.Vh, 0x000000u, 0.45f);

        RustRectF w = _at[RustHost.SetupRWindow], head = _at[RustHost.SetupRHeader], foot = _at[RustHost.SetupRFooter];
        UiChrome.Frame(b, skin, w.X0, w.Y0, w.X1, w.Y1);
        UiChrome.Header(b, skin, head.X0, head.Y0, head.X1, head.Y1);
        UiChrome.Footer(b, skin, foot.X0, foot.Y0, foot.X1, foot.Y1);
        RustRectF intro = _at[RustHost.SetupRIntro], note = _at[RustHost.SetupRNote];
        UiText.DrawShadowed(b, title, _title, intro.X0, head.Y0 + (head.H - title.LineHeight) * 0.5f + title.Ascent, Hi, head.X1);
        for (int i = 0; i < _intro.Length; i++)
            UiText.Draw(b, body, _intro[i], intro.X0, intro.Y0 + i * body.LineHeight + body.Ascent, Tx, intro.X1);
        ChromeCol noteCol = Failed != null ? Warn : Model.Page == RustHost.SetupRestart ? Hi : Tx2;
        for (int i = 0; i < _note.Length; i++)
            UiText.Draw(b, small, _note[i], note.X0, note.Y0 + i * small.LineHeight + small.Ascent, noteCol, note.X1);

        if (Model.Page == RustHost.SetupChoose)
            for (int i = 0; i < SetupPages.Cards.Length; i++) Card(b, skin, body, small, i, s);
        if (Model.Page == RustHost.SetupAdjust) List(b, rows, skin, rowSkin, s);
        Buttons(b, skin, body, s);
    }

    private void Card(VertexBatch b, Skin? skin, GlyphAtlas body, GlyphAtlas small, int i, float s)
    {
        RustRectF r = _at[RustHost.SetupRCard + i];
        bool on = Model.Card == i, can = RustHost.SetupCardEnabled(Model.Flags, i), hot = Model.Hover == i;
        float a = can ? 1f : 0.45f;
        UiChrome.Panel(b, skin, r.X0, r.Y0, r.X1, r.Y1, a);
        if (on) Fill(b, r.X0, r.Y0, r.X1, r.Y1, Selected, 0.55f);
        else if (hot) Fill(b, r.X0, r.Y0, r.X1, r.Y1, NavOn, 0.45f);
        if (on || hot) Outline(b, r.X0, r.Y0, r.X1, r.Y1, on ? Accent2 : Frame2);
        if (Model.Keys != 0 && Model.Focus == 0 && (on || (Model.Card == RustHost.SetupNoCard && i == 0))) FocusRing(b, r, s);

        float textH = body.LineHeight + 2f * s + _cards[i].Length * small.LineHeight;
        float top = MathF.Round(r.Y0 + (r.H - textH) * 0.5f), left = r.X0 + 44f * s, cx = r.X0 + 22f * s, cy = top + body.LineHeight * 0.5f;
        (float cr, float cg, float cb, float ca) = C(on ? Accent2 : Grip, a);
        b.Ring(cx, cy, 6.2f * s, 8f * s, 28, cr, cg, cb, ca);
        if (on)
        {
            (cr, cg, cb, ca) = C(Hi, a);
            b.Disc(cx, cy, 4f * s, 20, cr, cg, cb, ca);
        }
        UiText.Draw(b, body, SetupPages.Cards[i].Title, left, top + body.Ascent, on || hot ? Hi : Tx, r.X1, a);
        float y = top + body.LineHeight + 2f * s + small.Ascent;
        for (int l = 0; l < _cards[i].Length; l++) UiText.Draw(b, small, _cards[i][l], left, y + l * small.LineHeight, on ? Tx : Tx2, r.X1, a);
    }

    private void List(VertexBatch b, VertexBatch rows, Skin? skin, Skin? rowSkin, float s)
    {
        RustRectF list = _at[RustHost.SetupRList], bar = _at[RustHost.SetupRBar];
        UiChrome.Panel(b, skin, list.X0, list.Y0, list.X1, list.Y1);
        if (bar.Any)
            UiChrome.Scrollbar(b, skin, bar.X0, bar.Y0, bar.X1, bar.Y1, Model.Scroll, _at.ViewH, _at.ContentH,
                               Model.Hover == RustHost.SetupHitBar || Model.Pressed == RustHost.SetupHitBar);
        for (int i = 0; i < Rows.Length; i++)
            if (_rects[i].Row.Y1 > list.Y0 && _rects[i].Section.Y0 < list.Y1) Row(rows, rowSkin, i, s);
    }

    private void Row(VertexBatch b, Skin? skin, int i, float s)
    {
        GlyphAtlas body = Body!, small = Small!;
        SetupPageRow row = Rows[i];
        RustSetupRow d = Draft[i];
        RustRectF sec = _rects[i].Section, r = _rects[i].Row, c = _rects[i].Control;
        int hover = Model.Hover - RustHost.SetupHitRow;
        bool hot = hover >= 0 && hover / 8 == i;
        float a = (d.Flags & RustHost.SetupRowOff) != 0 ? 0.4f : 1f, left = r.X0 + 12f * s;
        if (row.Section.Length > 0)
        {
            UiText.Draw(b, body, row.Section, left, sec.Y1 - 5f * s - body.LineHeight + body.Ascent, Accent2, sec.X1);
            Fill(b, left, sec.Y1 - 2f * s, sec.X1 - 10f * s, sec.Y1 - s, ColBorder, 0.9f);
        }
        if (hot) Fill(b, r.X0 + s, r.Y0, r.X1, r.Y1, NavOn, 0.35f);
        if (Model.Keys != 0 && Model.Focus == i) FocusRing(b, r, s);

        float textH = body.LineHeight + _help[i].Length * small.LineHeight, top = r.Y0 + (r.H - textH) * 0.5f;
        UiText.Draw(b, body, row.Label, left, top + body.Ascent, hot ? Hi : Tx, c.X0, a);
        for (int l = 0; l < _help[i].Length; l++)
            UiText.Draw(b, small, _help[i][l], left, top + body.LineHeight + l * small.LineHeight + small.Ascent, Tx2, c.X0, a);

        if (row.Choices.Length == 0) { Toggle(b, skin, c, d.Value != 0, hot, a, s); return; }
        float each = c.W / row.Choices.Length;
        for (int n = 0; n < row.Choices.Length; n++)
        {
            float x0 = MathF.Round(c.X0 + n * each), x1 = MathF.Round(c.X0 + (n + 1) * each);
            bool on = d.Value == n, over = hot && hover % 8 == n;
            UiChrome.Button(b, skin, x0, c.Y0, x1, c.Y1, on, over, alpha: a);
            Label(b, small, row.Choices[n], x0, c.Y0, x1, c.Y1, on || over ? Hi : Tx2, a);
        }
    }

    /// <summary>The settings panel's switch.</summary>
    private static void Toggle(VertexBatch b, Skin? skin, RustRectF r, bool on, bool hot, float a, float s)
    {
        if (skin != null)
            skin.Draw(on ? hot ? NativeChrome.ButtonOnHot : NativeChrome.ButtonOn : hot ? NativeChrome.ButtonHot : NativeChrome.Button,
                      r.X0, r.Y0, r.X1, r.Y1, NativeChrome.White(a));
        else
        {
            Fill(b, r.X0, r.Y0, r.X1, r.Y1, on ? Accent : ToggleOff, a);
            Outline(b, r.X0, r.Y0, r.X1, r.Y1, on ? Accent2 : PanelChrome.Frame, a);
        }
        float k = r.H - 6f * s, x = on ? r.X1 - 3f * s - k : r.X0 + 3f * s;
        Fill(b, x, r.Y0 + 3f * s, x + k, r.Y1 - 3f * s, on ? Hi : Grip, a);
    }

    private void Buttons(VertexBatch b, Skin? skin, GlyphAtlas body, float s)
    {
        int focus = Model.Keys != 0 ? RustHost.SetupFocusedButton(in Model, in _at, Draft) : -1;
        for (int i = 0; i < _buttons.Length; i++)
        {
            RustRectF r = _at[RustHost.SetupRButton + i];
            if (!r.Any) continue;
            int action = i + 1, hit = RustHost.SetupHitButton + i;
            bool main = action is RustHost.SetupUse or RustHost.SetupQuit, hot = Model.Hover == hit;
            bool can = action != RustHost.SetupUse || Model.Page != RustHost.SetupChoose || RustHost.SetupCardEnabled(Model.Flags, Model.Card);
            float a = can ? 1f : 0.4f;
            UiChrome.Button(b, skin, r.X0, r.Y0, r.X1, r.Y1, main && can, hot, alpha: a, pressed: hot && Model.Pressed == hit);
            Label(b, body, _buttons[i], r.X0, r.Y0, r.X1, r.Y1, hot || main ? Hi : Tx, a);
            if (focus == RustHost.SetupRButton + i) FocusRing(b, r, s);
        }
    }

    private static void Label(VertexBatch b, GlyphAtlas face, string text, float x0, float y0, float x1, float y1, ChromeCol col, float a)
        => UiText.Draw(b, face, text, MathF.Round(x0 + (x1 - x0 - UiText.Measure(face, text)) * 0.5f),
                       MathF.Round(y0 + (y1 - y0 - face.LineHeight) * 0.5f) + face.Ascent, col, x1, a);

    private static void FocusRing(VertexBatch b, RustRectF r, float s)
    {
        float t = MathF.Max(1f, MathF.Round(s));
        for (float d = 0f; d < 2f * t; d += 1f) Outline(b, r.X0 + d, r.Y0 + d, r.X1 - d, r.Y1 - d, Hi, 0.9f);
    }

    /// <summary>Send what <see cref="Emit"/> made to the screen, back to front, the rows cut at the list's edge.</summary>
    internal void Draw(VertexBatch back, VertexBatch b, VertexBatch rows, Skin? skin, Skin? rowSkin)
    {
        TextRig.DrawBatch(back.AsSpan(), back.VertexCount);
        skin?.Flush();
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
        RustRectF l = _at[RustHost.SetupRList];
        if (!l.Any) return;
        int x = (int)l.X0, y = (int)l.Y0 + 1, w = (int)l.W, h = Math.Max(0, (int)l.H - 2);
        if (rowSkin != null) foreach (int part in RowParts) rowSkin.FlushClipped(part, x, y, w, h);
        TextRig.DrawBatch(rows.AsSpan(), rows.VertexCount, clip: true, cx: x, cy: y, cw: w, ch: h);
    }
}
