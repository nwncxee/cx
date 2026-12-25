using CX.Engine;
using CX.Framework;
using CX.Services.Quickbar;
using CX.Services.Radial;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Examine;

/// <summary>One examine window: the framework's frame, title bar and scrollbar around an <see cref="ExamineDoc"/> whose
/// text can be selected. <see cref="ExamineService"/> says which subject goes where and saves the placement.</summary>
internal sealed class ExamineWindow
{
    private const uint KeyA = 'a', KeyC = 'c';
    private const float OpenFadeSec = 0.14f, MaxShareOfScreen = 0.8f;

    private enum Hot { None, Pin, Copy, Close, Identify }

    internal readonly int Index;
    internal readonly Window Win;
    internal readonly WindowFrame Frame;
    internal readonly SelectableText Sel = new();
    internal ExamineDoc? Doc;
    internal ulong Subject, Stamp;
    internal bool Pinned, Sized, ServerOpened;
    /// <summary>The name of the item this one is compared with, or empty.</summary>
    internal string Against = "";
    /// <summary>A move (false) or a resize (true) ended.</summary>
    internal Action<ExamineWindow, bool>? Placed;
    /// <summary>The player asked for the window to be as tall as its text again.</summary>
    internal Action<ExamineWindow>? Fitted;

    private readonly ScrollColumn _scroll = new();
    private readonly WindowOpenFade _fade = new();
    private readonly Tooltip _tip = new();
    private readonly List<float> _edges = new();
    private readonly VertexBatch _batch = new(0f, 0f), _over = new(0f, 0f);
    private GlyphAtlas? _atlas;
    private ExamineDoc? _laid;
    private (float W, int Epoch, bool Marked) _key;
    private string _title = "", _portrait = "";
    private float _u = 1f, _picW, _picH, _mouseX, _mouseY;
    private int _cellsW, _cellsH, _wordFrom, _wordTo;
    private bool _selecting, _byWord;
    private Hot _hot, _pressed;

    internal bool Open => Doc != null;

    internal ExamineWindow(int index, Func<bool> visible)
    {
        Index = index;
        Win = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.BelowNui,
            Focusable = false,
            CapturesPointer = true,
            RaiseOnPress = true,
            DropUnderGui = Native.ModalPanelUp,
            ServerOpened = () => ServerOpened,
            PanelTarget = () => Doc?.Oid ?? GuiPanels.AnyTarget,
            HitTestOverride = (x, y) => Open && visible() && Win!.Contains(x, y),
            EscArea = () => Open && visible() ? (Win!.X, Win.Y, Win.W, Win.H) : null,
            PopupOpen = () => Open && Frame!.Placing,
        };
        Frame = new WindowFrame(Win)
        {
            ResizeEdges = RustHost.FrameEdgeLeft | RustHost.FrameEdgeTop | RustHost.FrameEdgeRight | RustHost.FrameEdgeBottom,
            GripCorners = RustHost.FrameGripBottomRight | RustHost.FrameGripBottomLeft | RustHost.FrameGripTopRight | RustHost.FrameGripTopLeft,
            EdgePx = 5f,
            GripPx = 12f,
            ZoneScale = () => _u,
            TitlePx = 26f,
            MinSize = MinSize,
            ResizeSnap = FrameResizeSnap.Grid,
            CursorVeto = (x, y) => HotAt(x, y) != Hot.None,
            OnPlaced = resized =>
            {
                if (resized) Sized = true;
                Placed?.Invoke(this, resized);
            },
        };
        Frame.RegisterSnapTarget(WindowSnap.Order.Examine + index, () => Open && visible());
    }

    // ---- content ----

    internal void Show(ExamineDoc doc, ulong subject, ulong stamp)
    {
        bool same = Open && Subject == subject;
        bool wasOpen = Open;
        // The same subject read again keeps the reader's place and, if the words are unchanged, the selection.
        if (!same || Doc!.Runes.Count != doc.Runes.Count) { Sel.Clear(); _selecting = false; }
        if (!same) { _scroll.Reset(); Pinned = false; Against = ""; }
        Doc = doc; Subject = subject; Stamp = stamp;
        _laid = null;
        Win.StandsFor = doc.Kind switch
        {
            RustHost.ExamineItem => GuiPanel.ExamineItem,
            RustHost.ExamineCreature => GuiPanel.ExamineCreature,
            RustHost.ExaminePlaceable => GuiPanel.ExaminePlaceable,
            RustHost.ExamineDoor => GuiPanel.ExamineDoor,
            _ => GuiPanel.None,
        };
        bool live = EngineLink.InClient();
        ServerOpened = live && GuiPanels.OpenedOverDisable(Win.StandsFor, doc.Oid);
        _portrait = live && doc.Kind is RustHost.ExamineCreature or RustHost.ExaminePlaceable or RustHost.ExamineDoor
            ? RustHost.DialogResolvePortrait(doc.Oid) : "";
        _cellsW = _cellsH = 0;
        if (live && doc.Kind == RustHost.ExamineItem) QuickbarNative.ItemCells(doc.Oid, out _cellsW, out _cellsH);
        if (!same) _fade.Start();
        Retitle();
        WindowOpenFade.PlayOpenClose(wasOpen && same, true);
    }

    internal void Close(bool sound = true)
    {
        if (!Open) return;
        Doc = _laid = null;
        Subject = 0;
        Pinned = _selecting = false;
        Against = "";
        _hot = _pressed = Hot.None;
        Sel.Clear();
        _tip.Cut();
        _scroll.Reset();
        Frame.Cancel();
        _fade.Stop();
        Win.Regions.Clear();
        if (sound) WindowOpenFade.PlayOpenClose(true, false);
    }

    /// <summary>The comparison changed: the title and the layout follow it.</summary>
    internal void Remarked(string against)
    {
        Against = against;
        _laid = null;
        Retitle();
    }

    private void Retitle()
        => _title = Against.Length > 0 ? "Compared with " + Against : Doc == null ? "" : Caption(Doc.Kind);

    internal static string Caption(byte kind) => kind switch
    {
        RustHost.ExamineItem => "Item",
        RustHost.ExamineCreature => "Creature",
        RustHost.ExaminePlaceable => "Object",
        RustHost.ExamineTrap => "Trap",
        RustHost.ExamineDoor => "Door",
        RustHost.ExamineSpell => "Spell",
        RustHost.ExamineFeat => "Feat",
        _ => "Examine",
    };

    // ---- layout ----

    private float Lh => _atlas?.LineHeight ?? 18f;
    private float TitleH => MathF.Round(Lh + 8f * _u);
    private float FootH => Doc is { CanIdentify: true } ? MathF.Round(Lh + 14f * _u) : 0f;
    private float Pad => 10f * _u;
    internal (float W, float H) MinSize() => (MathF.Round(260f * _u), MathF.Round(TitleH + FootH + 90f * _u));
    internal float DefaultW => MathF.Round(400f * _u);

    /// <summary>Take the face the text draws in; sizes in the window follow it. False when there is none yet.</summary>
    internal bool Fit(GlyphAtlas? atlas)
    {
        if (atlas == null) return false;
        _atlas = atlas;
        _u = MathF.Max(0.5f, atlas.LineHeight / 18f);
        Frame.TitlePx = TitleH / _u;
        return true;
    }

    /// <summary>Lay the text out for the window's width, and the window for its text unless the player sized it.</summary>
    internal void Relayout(float viewH, int epoch)
    {
        if (Doc is not { } doc || _atlas is not { } atlas) return;
        _scroll.Scale = _u;
        float bar = _scroll.Width + 4f * _u, room = MathF.Max(40f, Win.W - 2f * Pad - bar);
        var key = (room, epoch, doc.Marked);
        if (!ReferenceEquals(_laid, doc) || key != _key)
        {
            float lh = atlas.LineHeight;
            _picW = _picH = 0f;
            if (_portrait.Length > 0) { _picH = lh * 6f; _picW = _picH * TextRig.PortraitAspect; }
            else if (_cellsW > 0) { float cell = MathF.Min(lh * 1.8f, lh * 5f / _cellsH); _picW = cell * _cellsW; _picH = cell * _cellsH; }
            else if (doc.Icon.Length > 0) _picW = _picH = lh * 2f;
            doc.Layout(atlas, room, _picW, _picH, _u);
            _laid = doc;
            _key = key;
        }
        if (!Sized && !Frame.Active)
            Win.H = MathF.Ceiling(Math.Clamp(TitleH + FootH + 2f * Pad + doc.ContentH + 1f, MinSize().H, MathF.Max(MinSize().H, viewH * MaxShareOfScreen)));
        _scroll.ContentH = doc.ContentH;
        _scroll.SetRect(Win.X + Pad, BodyTop, Win.W - Pad - 3f * _u, MathF.Max(0f, Win.Y + Win.H - FootH - Pad - BodyTop));
    }

    private float BodyTop => Win.Y + TitleH + Pad;

    private (float X0, float Y0, float X1, float Y1) Box(Hot what)
    {
        float h = TitleH - 6f * _u, y = Win.Y + 3f * _u, x1 = Win.X + Win.W - 4f * _u, gap = 3f * _u;
        if (what == Hot.Close) return (x1 - h, y, x1, y + h);
        x1 -= h + gap;
        float copy = TextW("Copy") + 12f * _u;
        if (what == Hot.Copy) return (x1 - copy, y, x1, y + h);
        x1 -= copy + gap;
        if (what == Hot.Pin) return (x1 - TextW("Pin") - 12f * _u, y, x1, y + h);
        if (what == Hot.Identify && FootH > 0f)
        {
            float w = TextW("Identify") + 28f * _u, fy = Win.Y + Win.H - FootH + 4f * _u, fx = Win.X + (Win.W - w) * 0.5f;
            return (fx, fy, fx + w, Win.Y + Win.H - 5f * _u);
        }
        return default;
    }

    private float TextW(string s) => _atlas == null ? 0f : UiText.Measure(_atlas, s);

    private Hot HotAt(float x, float y)
    {
        for (Hot h = Hot.Pin; h <= Hot.Identify; h++)
        {
            var b = Box(h);
            if (x >= b.X0 && x < b.X1 && y >= b.Y0 && y < b.Y1) return h;
        }
        return Hot.None;
    }

    // ---- input ----

    private bool OverText(float x, float y) => _scroll.Contains(x, y) && !_scroll.OverBar(x, y);

    private int IndexAt(float x, float y)
        => _atlas == null || Doc == null ? 0 : Doc.IndexAt(_atlas, x - _scroll.X, _scroll.ToContent(y), _edges);

    internal bool Down(int button, float x, float y, int clicks, int mods)
    {
        if (Doc is not { } doc) return false;
        _mouseX = x; _mouseY = y;
        _tip.Cut();
        if (button != 1) return true;
        if ((_pressed = HotAt(x, y)) != Hot.None) return true;
        if (clicks == 2 && y < Win.Y + TitleH && Frame.EdgesAt(x, y) == 0)
        {
            Sized = false;
            Fitted?.Invoke(this);
            return true;
        }
        if (Frame.Press(x, y)) return true;
        if (_scroll.OverBar(x, y) && _scroll.MouseDown(x, y)) return true;
        if (!OverText(x, y)) { Sel.Clear(); return true; }
        int at = IndexAt(x, y);
        _selecting = true;
        _byWord = clicks > 1;
        if (_byWord)
        {
            (_wordFrom, _wordTo) = clicks == 2 ? doc.WordAt(at) : doc.RowRange(at);
            Sel.Anchor = _wordFrom; Sel.Cursor = _wordTo;
            _selecting = clicks == 2;
        }
        else if ((mods & SdlKeymod.Shift) != 0 && Sel.Anchor >= 0) Sel.Cursor = at;
        else Sel.Begin(at);
        return true;
    }

    /// <summary>The left button came up; what it was pressed on, when it is still there.</summary>
    internal bool Up(float x, float y, out bool close, out bool identify)
    {
        close = identify = false;
        Hot was = _pressed;
        _pressed = Hot.None;
        bool ours = was != Hot.None || _selecting | _scroll.MouseUp() | Frame.Release();
        _selecting = false;
        if (was == Hot.None || HotAt(x, y) != was) return ours;
        UiSound.PlayButton();
        if (was == Hot.Pin) Pinned = !Pinned;
        else if (was == Hot.Copy) Copy();
        close = was == Hot.Close;
        identify = was == Hot.Identify;
        return true;
    }

    internal bool Move(float x, float y)
    {
        _mouseX = x; _mouseY = y;
        if (Frame.Motion(x, y)) return true;
        if (_scroll.MouseMove(x, y)) return true;
        if (_selecting) { Extend(x, y); return true; }
        Hover(x, y);
        return Win.Contains(x, y);
    }

    private void Extend(float x, float y)
    {
        int at = IndexAt(x, y);
        if (!_byWord) { Sel.Cursor = at; return; }
        var (from, to) = Doc!.WordAt(at);
        if (at < _wordFrom) { Sel.Anchor = _wordTo; Sel.Cursor = from; }
        else { Sel.Anchor = _wordFrom; Sel.Cursor = Math.Max(_wordTo, to); }
    }

    private void Hover(float x, float y)
    {
        _hot = Win.Contains(x, y) ? HotAt(x, y) : Hot.None;
        if (_hot is Hot.Pin or Hot.Copy)
        {
            var b = Box(_hot);
            _ = _hot == Hot.Pin
                ? _tip.Hover("pin", "Keep this window: Escape and new examines leave it open", b.X0, b.Y0, b.Y1)
                : _tip.Hover("copy", "Copy the selected text, or all of it (Ctrl+C)", b.X0, b.Y0, b.Y1);
            return;
        }
        if (_hot == Hot.None && OverText(x, y) && Doc?.RowAt(_scroll.ToContent(y)) is { Tip.Length: > 0 } row)
        {
            float top = _scroll.ToScreen(row.Y);
            _ = _tip.Hover(row, row.Tip, x, top, top + row.H);
            return;
        }
        _ = _tip.Leave();
    }

    internal bool Wheel(int dy)
    {
        _ = _scroll.MouseWheel(dy, Lh * 3f);
        return true;
    }

    /// <summary>Ctrl+C with something selected or the pointer here, and Ctrl+A with the pointer here.</summary>
    internal bool Key(uint key, int mods)
    {
        if (Doc == null || (mods & SdlKeymod.Ctrl) == 0) return false;
        bool here = ReferenceEquals(UiHost.HitTest(_mouseX, _mouseY), Win);
        if (key == KeyC && (here || Sel.Active)) { Copy(); return true; }
        if (key != KeyA || !here) return false;
        Sel.Anchor = 0;
        Sel.Cursor = Doc.Runes.Count;
        return true;
    }

    private void Copy()
    {
        if (Doc is not { } doc) return;
        _ = SelectableText.Copy(Sel.Range(doc.Runes.Count, out int a, out int b) ? doc.Text(a, b) : doc.AllText());
    }

    internal void PointerLost()
    {
        _selecting = false;
        _pressed = _hot = Hot.None;
        _ = _scroll.MouseUp();
        _ = Frame.Cancel();
        _ = _tip.Leave();
    }

    internal void NotePointer(float x, float y)
    {
        _mouseX = x; _mouseY = y;
        if (!_selecting && !Win.Contains(x, y)) { _hot = Hot.None; _ = _tip.Leave(); }
    }

    // ---- drawing ----

    private void Emit(Skin? skin, float opacity, float alpha)
    {
        if (Doc is not { } doc || _atlas is not { } atlas) return;
        // A drag held past the edge scrolls the text under it.
        if (_selecting && (_mouseY < _scroll.Y || _mouseY > _scroll.Y + _scroll.H))
        {
            _ = _scroll.ScrollBy((_mouseY < _scroll.Y ? -0.25f : 0.25f) * atlas.LineHeight);
            Extend(_mouseX, _mouseY);
        }
        VertexBatch b = _batch;
        b.Reset(atlas.SolidU, atlas.SolidV);
        b.ClearClip();
        float x0 = Win.X, y0 = Win.Y, x1 = x0 + Win.W, y1 = y0 + Win.H, th = TitleH;
        UiChrome.Frame(b, skin, x0, y0, x1, y1, opacity);
        UiChrome.Header(b, skin, x0, y0, x1, y0 + th);
        b.Outline = ExamineKnobs.Text.HaloPx;
        float titleRoom = Box(Hot.Pin).X0 - 6f * _u;
        _ = UiText.Draw(b, atlas, _title, x0 + Pad, MathF.Round(y0 + (th - atlas.LineHeight) * 0.5f + atlas.Ascent), Theme.Rgb(Role.Tx2), titleRoom);
        Button(b, skin, atlas, Hot.Pin, "Pin", Pinned);
        Button(b, skin, atlas, Hot.Copy, "Copy", false);
        var cb = Box(Hot.Close);
        UiChrome.Close(b, skin, atlas, cb.X0, cb.Y0, cb.X1, cb.Y1, _hot == Hot.Close, pressed: _pressed == Hot.Close);
        if (FootH > 0f) Button(b, skin, atlas, Hot.Identify, "Identify", false);

        _scroll.Native = skin != null;
        b.ClipX(_scroll.X, x1);
        b.ClipY(_scroll.Y, _scroll.Y + _scroll.H);
        EmitText(b, atlas, doc);
        b.ClearClip();
        if (_scroll.Overflows) _scroll.Draw(b, C(PanelChrome.Grip, 0.9f), skin, _scroll.OverBar(_mouseX, _mouseY));
        UiChrome.ResizeGrip(b, x1, y1, Frame.EdgesAt(_mouseX, _mouseY) != 0);
        SyncRegions();
    }

    private void Button(VertexBatch b, Skin? skin, GlyphAtlas atlas, Hot what, string label, bool active)
    {
        var r = Box(what);
        UiChrome.Button(b, skin, r.X0, r.Y0, r.X1, r.Y1, active, _hot == what, pressed: _pressed == what);
        float y = MathF.Round((r.Y0 + r.Y1 - atlas.LineHeight) * 0.5f + atlas.Ascent) + UiChrome.PressOffset(_pressed == what);
        _ = UiText.Draw(b, atlas, label, MathF.Round((r.X0 + r.X1 - TextW(label)) * 0.5f), y, Theme.Rgb(active ? Role.Hi : Role.Tx), float.MaxValue);
    }

    private void EmitText(VertexBatch b, GlyphAtlas atlas, ExamineDoc doc)
    {
        float lh = atlas.LineHeight, top = _scroll.Y, bottom = top + _scroll.H, right = _scroll.X + _key.W;
        uint text = Theme.Rgb(Role.Tx), name = Theme.Rgb(Role.Hi);
        bool sel = Sel.Range(doc.Runes.Count, out int sa, out int sb);
        var sc = C(PanelChrome.Selected, 0.7f);

        if (doc.Rows.Count > 1)
        {
            float y = MathF.Round(_scroll.ToScreen(doc.HeadH - 5f * _u));
            Fill(b, _scroll.X, y, right, y + 1f, PanelChrome.ColBorder);
        }
        if (doc.Marked)
            foreach (ExamineDoc.Row r in doc.Rows)
            {
                float y = _scroll.ToScreen(r.Y);
                if (r.Note.Length == 0 || y + r.H < top || y > bottom) continue;
                uint tone = Tone(r.Mark);
                Fill(b, _scroll.X, y + 1f, _scroll.X + 3f * _u, y + r.H - 1f, tone, 0.9f);
                float w = MathF.Min(TextW(r.Note), doc.NoteW);
                _ = UiText.Draw(b, atlas, r.Note, right - w, MathF.Round(y + atlas.Ascent), tone, right + 1f);
            }
        foreach (ExamineDoc.Line l in doc.Lines)
        {
            float y = _scroll.ToScreen(l.Y);
            if (y + lh < top || y > bottom) continue;
            float baseline = MathF.Round(y + atlas.Ascent);
            // The highlight goes under the whole line first, so no glyph's edge is cut by its neighbour's box.
            for (int pass = sel && l.End > sa && l.Start < sb ? 0 : 1; pass < 2; pass++)
            {
                float pen = _scroll.X + l.X;
                for (int k = l.Start; k < l.End; k++)
                {
                    bool has = atlas.TryGet(doc.Runes[k].Value, out Glyph g);
                    float adv = has ? g.Advance : atlas.AdvanceOf(doc.Runes[k]);
                    if (pass == 0) { if (k >= sa && k < sb) b.Rect(pen, y, pen + adv, y + lh, sc.r, sc.g, sc.b, sc.a); }
                    else if (has)
                    {
                        uint c = doc.Colours[k];
                        if (c == ExamineDoc.ThemeColour) c = l.Row == 0 ? name : text;
                        b.Glyph(g, pen, baseline, ((c >> 16) & 0xFF) / 255f, ((c >> 8) & 0xFF) / 255f, (c & 0xFF) / 255f, 1f);
                    }
                    pen += adv;
                }
            }
        }
    }

    /// <summary>Green and red only where the text itself says which way is better.</summary>
    private static uint Tone(in RustExamineMark m)
        => m.Tone > 0 ? Theme.Rgb(Role.Ok) : m.Tone < 0 ? Theme.Rgb(Role.Warn) : Theme.Rgb(Role.Accent);

    private void SyncRegions()
    {
        Win.Regions.Clear();
        for (Hot h = Hot.Pin; h <= Hot.Identify; h++)
        {
            var r = Box(h);
            if (r.X1 > r.X0) Win.Regions.Add(new HitRegion(r.X0, r.Y0, r.X1 - r.X0, r.Y1 - r.Y0, CursorKind.Link));
        }
    }

    /// <summary>Record the window: its batch, its pictures over that, its tooltip on top.</summary>
    internal void Draw(ThemedSkin skins, ExtenderLog? log, long now, float viewW, float viewH)
    {
        if (Doc is not { } doc || _atlas is not { } atlas) return;
        float alpha = _fade.Tick(now, OpenFadeSec, UiMotion.Enabled);
        Skin? skin = skins.Begin(log);
        Emit(skin, ExamineKnobs.Opacity.V, alpha);
        skin?.Flush();
        TextRig.DrawBatch(_batch.AsSpan(), _batch.VertexCount, alpha);

        int cx = (int)_scroll.X, cy = (int)_scroll.Y, cw = (int)_scroll.W, ch = (int)_scroll.H;
        float py = _scroll.ToScreen(0f), lh = atlas.LineHeight;
        if (_portrait.Length > 0) TextRig.DrawPortrait(_portrait, _scroll.X, py, _picW, _picH, alpha, true, cx, cy, cw, ch);
        else if (_cellsW > 0) RadialIcons.Draw((IntPtr)doc.Oid, _scroll.X, py, _picW, _picH, alpha, _cellsW, _cellsH, true, cx, cy, cw, ch);
        else if (doc.Icon.Length > 0) TextRig.DrawIconClipped(doc.Icon, _scroll.X, py, _picW, _picH, alpha, cx, cy, cw, ch);
        foreach (ExamineDoc.Row r in doc.Rows)
        {
            float y = _scroll.ToScreen(r.Y);
            if (r.Icon.Length > 0 && y + lh >= _scroll.Y && y <= _scroll.Y + _scroll.H)
                TextRig.DrawIconClipped(r.Icon, _scroll.X + (doc.Marked ? 8f * _u : 0f), y, lh, lh, alpha, cx, cy, cw, ch);
        }

        _ = _tip.Tick();
        if (_tip.Alpha <= 0f) return;
        _over.Reset(atlas.SolidU, atlas.SolidV);
        skin = skins.Begin(log);
        UiChrome.Tooltip(_tip, _over, skin, atlas, viewW, viewH);
        skin?.Flush();
        TextRig.DrawBatch(_over.AsSpan(), _over.VertexCount);
    }
}
