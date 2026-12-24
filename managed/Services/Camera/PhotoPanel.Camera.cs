using System;
using System.Globalization;
using System.Numerics;
using CX.Alloy;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Camera;

/// <summary>The toolset's Camera tab: the lens, the camera's path, the picture and what is kept out of it; the curve editor
/// over the strip; and what the picture and the path draw on the screen. The path, its keys and curves and the picture's
/// values are Rust's (<c>cx_core::camera::film</c>, <c>cx_core::alloy::sky::photo::animate</c>); this draws them and sends
/// one command per press or drag. It works indoors, and with the CX sky off.</summary>
internal static unsafe partial class PhotoPanel
{
    private const int IdCurveHandle = 9 << 24, IdLens = 10 << 24, IdPicture = 11 << 24, IdFilmKnob = 12 << 24;
    private const int CamFollow = 1, CamFace = 2, CamClosed = 4;
    private const int PathSteps = 160, CurveLine = 49;
    /// <summary>The widescreen shape the bars close to.</summary>
    private const float WideAspect = 2.39f;
    /// <summary>What the curve's square shows below its start and above its end, for a move that passes the next key.</summary>
    private const float CurveLow = -0.5f, CurveHigh = 1.5f;

    private sealed class PhotoFilmState
    {
        public readonly ScrollColumn Scroll = new() { BarWidthPx = 8f };
        public RustFreeCamStats Cam;
        public readonly Vector2[] Path = new Vector2[PathSteps];
        public readonly Vector2[] Points = new Vector2[MaxKeys];
        public readonly float[] Line = new float[CurveLine];

        // the curve editor as last drawn
        public bool CurveShown;
        public float Cx, Cy, Cw, Ch;
        public bool InsideCurve(float px, float py) => CurveShown && px >= Cx && px < Cx + Cw && py >= Cy && py < Cy + Ch;

        public readonly string[] CurveNames = ["Ease", "Slow start", "Slow stop", "Overshoot"];
        public readonly Vector4[] Curves = [new(0.42f, 0f, 0.58f, 1f), new(0.6f, 0f, 1f, 1f), new(0f, 0f, 0.4f, 1f), new(0.34f, 0f, 0.5f, 1.5f)];

        public readonly string[] PicNames = ["Focus distance", "Sharp depth", "Blur", "Color grading", "Black bars", "Fade to black"];
        public readonly string[] PicTips =
            ["How far from the camera the picture is sharp, in meters. It shows once Blur is above 0.",
             "How deep the sharp part is around the focus distance, in meters.",
             "How much is blurred in front of and behind the sharp part. At 0 your own depth of field setting applies.",
             "How much of the color grading (LUT) in play is mixed in: key it to fade a look in or out.",
             "Black bars over and under the picture, up to the 2.39:1 of the cinema. They stay when the toolset is hidden.",
             "The whole picture into black, for the start or the end of a shot. It stays when the toolset is hidden."];
        public readonly float[] PicLo = [0.5f, 0f, 0f, 0f, 0f, 0f], PicHi = [45f, 30f, 5f, 1f, 1f, 1f], PicDef = [6f, 3f, 0f, 1f, 0f, 0f];
    }

    private const string AddPointTip = "A key where the camera is now, a few seconds after the last one: fly, press, fly on, press again. The camera then " +
                                       "flies through them all on one smooth path.";

    /// <summary>The camera as it stands, for the lens rows.</summary>
    private static void RefreshFilm() => S.Film.Cam = RustHost.FreeCamStats();

    // ---- on the picture ----

    /// <summary>The bars and the fade, under the toolset.</summary>
    private static bool DrawPicture(VertexBatch b, int vw, int vh)
    {
        float* v = stackalloc float[PhotoPicture.Slots];
        if (!PhotoPicture.Read(v)) return false;
        float bars = Bar(vw, vh, v[PhotoPicture.Bars]), fade = v[PhotoPicture.Fade];
        if (bars > 0f)
        {
            b.Rect(0f, 0f, vw, bars, 0f, 0f, 0f, 1f);
            b.Rect(0f, vh - bars, vw, vh, 0f, 0f, 0f, 1f);
        }
        if (fade > 0f) b.Rect(0f, 0f, vw, vh, 0f, 0f, 0f, fade);
        return bars > 0f || fade > 0f;
    }

    /// <summary>How tall each bar is on a <paramref name="vw"/> x <paramref name="vh"/> screen.</summary>
    internal static float Bar(int vw, int vh, float amount)
        => MathF.Round(MathF.Max(0f, vh - vw / WideAspect) * 0.5f * Math.Clamp(amount, 0f, 1f));

    /// <summary>The bars and the fade while the toolset is hidden.</summary>
    private static void DrawPictureAlone()
    {
        if (!S.Ready || !RustHost.FreeCamActive || !GameGate.InWorld || !S.Faces.Ensure(FontRegistry.DefaultName)) return;
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        if (vw <= 0 || vh <= 0) return;
        GlyphAtlas text = S.Faces.Text!;
        VertexBatch b = S.Batch ??= new VertexBatch(text.SolidU, text.SolidV);
        b.Reset(text.SolidU, text.SolidV);
        if (DrawPicture(b, vw, vh)) TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    /// <summary>What helps to frame a shot and is never in one: the thirds and the middle, and the camera's path.</summary>
    private static void DrawGuides(VertexBatch b, int vw, int vh)
    {
        if (PhotoMode.Lines.V)
        {
            for (int i = 1; i < 3; i++)
            {
                float x = MathF.Round(vw * i / 3f), y = MathF.Round(vh * i / 3f);
                Fill(b, x, 0f, x + 1f, vh, Hi, 0.35f);
                Fill(b, 0f, y, vw, y + 1f, Hi, 0.35f);
            }
            float mx = MathF.Round(vw * 0.5f), my = MathF.Round(vh * 0.5f), arm = MathF.Round(9f * S.Sc);
            Fill(b, mx - arm, my, mx + arm + 1f, my + 1f, Hi, 0.6f);
            Fill(b, mx, my - arm, mx + 1f, my + arm + 1f, Hi, 0.6f);
        }
        ref RustHost.PhotoAnimView v = ref S.Strip.V;
        if (S.Tab == TabColor || !PhotoMode.ShowPath.V || v.On == 0 || v.CamKeys == 0 || v.State == AnimPlaying) return;
        PhotoFilmState f = S.Film;
        (float r, float g, float bl, float a) = C(Accent.Rgb, 0.85f);
        fixed (Vector2* p = f.Path)
            if (RustHost.cxrs_photo_path_screen(p, PathSteps) != 0)
                for (int i = 0; i + 1 < PathSteps; i++)
                    if (Near(p[i], vw, vh) && Near(p[i + 1], vw, vh))
                        b.Line(p[i].X, p[i].Y, p[i + 1].X, p[i + 1].Y, 2f * S.Sc, r, g, bl, a);
        fixed (Vector2* p = f.Points)
        {
            int n = (int)RustHost.cxrs_photo_path_keys(p, MaxKeys);
            for (int i = 0; i < n; i++)
            {
                if (!Near(p[i], vw, vh)) continue;
                float k = MathF.Round((v.Lane == LaneCamera && i == v.Sel ? 7f : 5f) * S.Sc);
                (float kr, float kg, float kb, float ka) = C(v.Lane == LaneCamera && i == v.Sel ? Hi.Rgb : Accent2.Rgb, 1f);
                b.Diamond(p[i].X, p[i].Y, k, k, kr, kg, kb, ka);
            }
        }
    }

    /// <summary>In front of the camera, and not so far off the screen that a line to it is only a streak.</summary>
    private static bool Near(Vector2 p, int vw, int vh) => p.X > -vw && p.X < 2f * vw && p.Y > -vh && p.Y < 2f * vh;

    // ---- the tab ----

    private static void CameraContent(VertexBatch b, GlyphAtlas small, float x0, float vy0, float x1, float vy1)
    {
        PhotoFilmState f = S.Film;
        ref RustHost.PhotoAnimView v = ref S.Strip.V;
        f.Scroll.Scale = S.Sc;
        f.Scroll.SetRect(x0, vy0, x1 - x0 + S.Pad * 0.5f, vy1 - vy0);
        S.ViewTop = vy0;
        S.ViewBottom = vy1;
        float cx1 = x1 - f.Scroll.Width - S.Gap;
        b.ClipY(vy0, vy1);
        float top = f.Scroll.ToScreen(0f), cy = top;

        cy = Section(b, small, "Camera", -1, x0, cy, cx1);
        cy = LensRow(b, small, 0, "Field of view", "The lens, in degrees up and down: small is a long lens, wide takes in more. With a camera key selected it is the key's.",
                     f.Cam.Fov, CameraKnobs.FovMin, CameraKnobs.FovMax, 1f, PhotoMode.Fov.Enforced, x0, cy, cx1);
        cy = LensRow(b, small, 1, "Roll", "The camera's tilt, in degrees. With a camera key selected it is the key's.", f.Cam.Roll, -180f, 180f, 1f, false, x0, cy, cx1);
        cy = LensRow(b, small, 2, "Handheld shake", "A camera held by hand: small, slow sway and a little tremor. With a camera key selected it is the key's.",
                     v.Shake, 0f, 1f, 0.05f, false, x0, cy, cx1);
        cy = KnobRow(b, small, PhotoMode.Smooth, 0, "Smooth flying", 0.05f, x0, cy, cx1);

        cy = Section(b, small, "Path", -1, x0, cy, cx1);
        cy = PathRows(b, small, x0, cy, cx1);

        cy = Section(b, small, "Picture", -1, x0, cy, cx1);
        for (int slot = 0; slot < PhotoPicture.Slots; slot++) cy = PictureRow(b, small, slot, x0, cy, cx1);
        float y1 = cy + S.RowH;
        if (Visible(cy, y1))
        {
            if (TextButton(b, UiChrome.FlatOnly, small, "Focus on me", x0, cy, cx1, y1, false, scrolled: true) && !Anim(DoFocusMe)) Say("The track is full: delete a key first.");
            if (HotIn(x0, cy, cx1, y1)) Hover("photo:focusme", "Sets the focus distance to your character's eyes, with some blur if there is none.", x0, cy, y1);
        }
        cy = y1 + S.Gap * 0.5f;

        cy = Section(b, small, "While recording", -1, x0, cy, cx1);
        cy = KnobSwitch(b, small, PhotoMode.HidePointer, x0, cy, cx1);
        cy = KnobSwitch(b, small, PhotoMode.HideHover, x0, cy, cx1);
        cy = KnobSwitch(b, small, PhotoMode.Walk, x0, cy, cx1);
        cy = KnobSwitch(b, small, PhotoMode.Lines, x0, cy, cx1);
        cy = KnobSwitch(b, small, PhotoMode.ShowPath, x0, cy, cx1);
        cy += S.Gap;
        b.ClearClip();
        f.Scroll.ContentH = cy - top;
        f.Scroll.Clamp();
        f.Scroll.Draw(b, C(Grip), null, f.Scroll.Contains(S.Mx, S.My));
    }

    private static float LensRow(VertexBatch b, GlyphAtlas small, int which, string label, string tip, float v, float lo, float hi, float step, bool held,
                                 float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1;
        Label(b, small, label, tip, tip, which != 0 && v != 0f, x0, cy, x1);
        if (held)
        {
            UiText.Draw(b, small, "set by the server", x0 + LabelW(x0, x1), Baseline(small, cy, S.RowH), Tx3, x1);
            return y1;
        }
        if (Slider(b, small, IdLens | which, v, lo, hi, x0, cy, x1, out float next, step: step, centered: which == 1)) SetLens(which, next);
        if (which != 0 && v != 0f && S.Drag != (IdLens | which) && ResetButton(b, small, x1 - ResetW(), cy, x1, y1, "Back to 0.")) SetLens(which, 0f);
        return y1;
    }

    private static void SetLens(int which, float v)
    {
        if (which == 2) Anim(DoCamShake, 0, v);
        else RustHost.cxrs_free_cam_set_lens((byte)which, v);
    }

    /// <summary>A setting's slider, kept when the drag ends (<see cref="CameraLetGo"/>).</summary>
    private static float KnobRow(VertexBatch b, GlyphAtlas small, Knob<float> k, int which, string label, float step, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1;
        Label(b, small, label, k.Help, k.Help, k.V != k.Default, x0, cy, x1);
        if (k.Enforced)
        {
            UiText.Draw(b, small, "set by the server", x0 + LabelW(x0, x1), Baseline(small, cy, S.RowH), Tx3, x1);
            return y1;
        }
        int id = IdFilmKnob | which;
        if (Slider(b, small, id, k.V, k.Min, k.Max, x0, cy, x1, out float next, step: step)) k.SetTransient(next);
        if (k.V != k.Default && S.Drag != id && ResetButton(b, small, x1 - ResetW(), cy, x1, y1, "Back to the default.")) k.Set(k.Default);
        return y1;
    }

    private static void CameraLetGo()
    {
        // the player's own, not the server's if it took the setting over mid-drag
        if (S.Drag == IdFilmKnob) PhotoMode.Smooth.Set(PhotoMode.Smooth.Own);
        else if (S.Drag == (IdFilmKnob | 1)) PhotoMode.PointGap.Set(PhotoMode.PointGap.Own);
    }

    private static float KnobSwitch(VertexBatch b, GlyphAtlas small, Knob<bool> k, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1;
        bool hot = HotIn(x0, cy, x1, y1);
        float w = MathF.Round(36f * S.Sc);
        UiText.Draw(b, small, k.Label, x0, Baseline(small, cy, S.RowH), hot ? Hi : Tx2, x1 - w - S.Gap);
        Switch(b, x1 - w, cy + S.RowH * 0.2f, x1, y1 - S.RowH * 0.2f, k.V, hot);
        if (hot) Hover(k.Help, k.Help, x0, cy, y1);
        if (ClickedIn(x0, cy, x1, y1) && !k.Enforced) k.Set(!k.V);
        return y1;
    }

    private static float PictureRow(VertexBatch b, GlyphAtlas small, int slot, float x0, float cy, float x1)
    {
        float y1 = cy + S.RowH;
        if (!Visible(cy, y1)) return y1;
        PhotoFilmState f = S.Film;
        float v = S.Strip.V.Pic[slot];
        bool touched = v != f.PicDef[slot];
        Label(b, small, f.PicNames[slot], f.PicTips[slot], f.PicTips[slot], touched, x0, cy, x1);
        if (Slider(b, small, IdPicture | slot, v, f.PicLo[slot], f.PicHi[slot], x0, cy, x1, out float next, tapered: slot <= PhotoPicture.Range, step: slot <= PhotoPicture.Range ? 0.1f : 0.01f))
            SetPicture(slot, next);
        if (touched && S.Drag != (IdPicture | slot) && ResetButton(b, small, x1 - ResetW(), cy, x1, y1, "Back to where it starts.")) SetPicture(slot, f.PicDef[slot]);
        return y1;
    }

    private static void SetPicture(int slot, float v)
    {
        if (!Anim(DoPic, slot, v)) Say("The Picture track is full: delete a key first.");
        else if (slot == PhotoPicture.Blur && v > 0f && Dof.Enabled.Enforced && !Dof.Enabled.V) Say("The server keeps depth of field off.");
    }

    private static float PathRows(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        ref RustHost.PhotoAnimView v = ref S.Strip.V;
        bool any = v.CamKeys > 0;
        float y1 = cy + S.RowH, next = y1 + S.Gap * 0.5f;
        if (Visible(cy, y1))
        {
            (float a, float e) = Cell(0, 3, x0, x1);
            if (TextButton(b, UiChrome.FlatOnly, small, "Add point", a, cy, e, y1, false, scrolled: true)) AddPoint();
            if (HotIn(a, cy, e, y1)) Hover("photo:addpoint", AddPointTip, a, cy, y1);
            (a, e) = Cell(1, 3, x0, x1);
            if (TextButton(b, UiChrome.FlatOnly, small, "Even pace", a, cy, e, y1, false, scrolled: true) && !Anim(DoCamPace)) Say("Add three points first: the pace is evened between them.");
            if (HotIn(a, cy, e, y1)) Hover("photo:pace", "Move the keys in time so that the camera flies the whole path at one speed.", a, cy, y1);
            (a, e) = Cell(2, 3, x0, x1);
            if (TextButton(b, UiChrome.FlatOnly, small, "Bring here", a, cy, e, y1, false, scrolled: true) && !Anim(DoCamHere)) Say("There is no path yet.");
            if (HotIn(a, cy, e, y1)) Hover("photo:here", "Move the whole path to where your character stands now: for a saved path in another place.", a, cy, y1);
        }
        cy = next;
        cy = KnobRow(b, small, PhotoMode.PointGap, 1, "Time between points", 0.5f, x0, cy, x1) + S.Gap * 0.5f;

        (y1, next) = (cy + S.RowH, cy + S.RowH + S.Gap * 0.5f);
        if (Visible(cy, y1))
        {
            FlagButton(b, small, 0, "Look at me", CamFace, "The camera keeps your character in the middle along the whole path, wherever its keys look.", x0, cy, x1);
            FlagButton(b, small, 1, "Follow me", CamFollow, "The path moves with your character as they walk, so the camera goes along.", x0, cy, x1);
            FlagButton(b, small, 2, "Closed loop", CamClosed, "On Loop, the camera flies on from the last point to the first, instead of cutting back to it.", x0, cy, x1);
        }
        cy = next;
        (y1, next) = (cy + S.RowH, cy + S.RowH + S.Gap * 0.5f);
        if (Visible(cy, y1))
        {
            MoveButton(b, small, 0, "Orbit", DoOrbit, "A start: once round your character, from where the camera is. It makes ordinary keys; change them as you like.", x0, cy, x1);
            MoveButton(b, small, 1, "Push in", DoPushIn, "A start: slowly in to your character, from where the camera is. It makes ordinary keys; change them as you like.", x0, cy, x1);
            MoveButton(b, small, 2, "Rise", DoRise, "A start: up over your character, looking down on them. It makes ordinary keys; change them as you like.", x0, cy, x1);
        }
        cy = next;
        y1 = cy + S.RowH;
        if (Visible(cy, y1)) UiText.DrawTyped(b, small, any ? PathLine(v.CamKeys, v.CamMetres) : "No path yet. Fly somewhere and press Add point.", x0, Baseline(small, cy, S.RowH), Tx3, x1);
        return y1;
    }

    private static void AddPoint()
    {
        if (S.Strip.V.State == AnimPlaying)
        {
            Say("Pause first: the path has the camera while it plays.");
            return;
        }
        if (S.Strip.V.On == 0) Anim(DoOn, 1);
        if (!Anim(DoCamNext, 0, PhotoMode.PointGap.V)) Say("The Camera track is full, or as long as it can be.");
    }

    private static void FlagButton(VertexBatch b, GlyphAtlas small, int i, string label, int flag, string tip, float x0, float cy, float x1)
    {
        (float a, float e) = Cell(i, 3, x0, x1);
        int flags = (int)S.Strip.V.CamFlags;
        if (TextButton(b, UiChrome.FlatOnly, small, label, a, cy, e, cy + S.RowH, (flags & flag) != 0, scrolled: true)) Anim(DoCamFlags, flags ^ flag);
        if (HotIn(a, cy, e, cy + S.RowH)) Hover(label, tip, a, cy, cy + S.RowH);
    }

    private static void MoveButton(VertexBatch b, GlyphAtlas small, int i, string label, uint cmd, string tip, float x0, float cy, float x1)
    {
        (float a, float e) = Cell(i, 3, x0, x1);
        if (TextButton(b, UiChrome.FlatOnly, small, Asking(cmd, label), a, cy, e, cy + S.RowH, false, scrolled: true))
        {
            Anim(DoOn, 1);
            Preset(cmd, 0, S.Strip.V.CamKeys);
        }
        if (HotIn(a, cy, e, cy + S.RowH)) Hover(label, tip, a, cy, cy + S.RowH);
    }

    /// <summary>"4 points, 23.5 m", in the strip's own buffer.</summary>
    private static ReadOnlySpan<char> PathLine(uint keys, float metres)
    {
        char[] f = S.Strip.Fmt;
        keys.TryFormat(f, out int at, default, CultureInfo.InvariantCulture);
        string mid = keys == 1 ? " point, " : " points, ";
        mid.CopyTo(0, f, at, mid.Length);
        at += mid.Length;
        if (!metres.TryFormat(f.AsSpan(at), out int n, "0.#", CultureInfo.InvariantCulture)) return "";
        at += n;
        " m".CopyTo(0, f, at, 2);
        return f.AsSpan(0, at + 2);
    }

    private static void CameraFooter(VertexBatch b, GlyphAtlas small, float x0, float cy, float x1)
    {
        ref RustHost.PhotoAnimView v = ref S.Strip.V;
        string line = Environment.TickCount64 < S.StatusUntil ? S.Status
            : v.State == AnimPlaying && v.CamKeys > 0 ? "The path has the camera until it pauses or stops."
            : v.CamHeld != 0 && v.CamKeys > 0 ? "The camera is on its path. Fly off it at any time; Set key keeps where you are."
            : "";
        TwoLines(b, small, line, x0, cy, x1, Tx3);
    }

    // ---- the curve editor ----

    /// <summary>Over the strip's right end while the selected key goes on by a curve of its own: time runs to the right, how
    /// far the change has come goes up, and the two handles bend it.</summary>
    private static void CurveBox(VertexBatch b, Skin? skin, GlyphAtlas small)
    {
        PhotoStripState t = S.Strip;
        PhotoFilmState f = S.Film;
        ref RustHost.PhotoAnimView v = ref t.V;
        if (v.Sel < 0 || v.SelEase != EaseCurve) return;
        f.Cw = MathF.Min(MathF.Round(260f * S.Sc), t.W);
        f.Ch = MathF.Round(S.RowH * 3f + S.Gap * 2.5f + 2f * S.Pad + 200f * S.Sc);
        f.Ch = MathF.Min(f.Ch, t.Y - S.Gap);
        f.Cx = t.X + t.W - f.Cw;
        f.Cy = t.Y - S.Gap - f.Ch;
        float x0 = f.Cx + S.Pad, x1 = f.Cx + f.Cw - S.Pad, cy = f.Cy + S.Pad, by = f.Cy + f.Ch - S.Pad - 2f * S.RowH - S.Gap * 0.5f;
        float py0 = cy + S.RowH + S.Gap, py1 = by - S.Gap;
        if (py1 - py0 < 40f * S.Sc) return;
        f.CurveShown = true;
        UiChrome.Frame(b, skin, f.Cx, f.Cy, f.Cx + f.Cw, f.Cy + f.Ch, 0.94f);
        UiText.Draw(b, small, "On to the next key", x0, Baseline(small, cy, S.RowH), Tx, x1);
        CurveSquare(b, x0, py0, x1, py1);
        for (int i = 0; i < f.Curves.Length; i++)
        {
            (float a, float e) = Cell(i % 2, 2, x0, x1);
            float y = by + i / 2 * (S.RowH + S.Gap * 0.5f);
            Vector4 c = f.Curves[i];
            if (TextButton(b, UiChrome.FlatOnly, small, f.CurveNames[i], a, y, e, y + S.RowH, false, scrolled: false)) RustHost.cxrs_photo_anim_set_curve(c.X, c.Y, c.Z, c.W);
        }
    }

    private static void CurveSquare(VertexBatch b, float x0, float y0, float x1, float y1)
    {
        PhotoFilmState f = S.Film;
        ref RustHost.PhotoAnimView v = ref S.Strip.V;
        float w = x1 - x0, unit = (y1 - y0) / (CurveHigh - CurveLow), zero = y1 + CurveLow * unit, one = zero - unit;
        Fill(b, x0, y0, x1, y1, Input);
        Fill(b, x0, one, x1, zero, Tx3, 0.12f);
        for (int i = 1; i < 4; i++)
        {
            float gx = MathF.Round(x0 + w * i / 4f), gy = MathF.Round(zero - unit * i / 4f);
            Fill(b, gx, one, gx + 1f, zero, Tx3, 0.25f);
            Fill(b, x0, gy, x1, gy + 1f, Tx3, 0.25f);
        }
        Outline(b, x0, y0, x1, y1, PanelChrome.Frame);
        fixed (float* p = f.Line) RustHost.cxrs_photo_curve_line(v.SelCurve[0], v.SelCurve[1], v.SelCurve[2], v.SelCurve[3], p, CurveLine);
        (float r, float g, float bl, float al) = C(Hi.Rgb, 1f);
        for (int i = 0; i + 1 < CurveLine; i++)
            b.Line(x0 + w * i / (CurveLine - 1), Up(f.Line[i]), x0 + w * (i + 1) / (CurveLine - 1), Up(f.Line[i + 1]), 2f * S.Sc, r, g, bl, al);

        float kr = MathF.Round(5f * S.Sc);
        Vector2 h0 = new(x0 + w * v.SelCurve[0], Up(v.SelCurve[1])), h1 = new(x0 + w * v.SelCurve[2], Up(v.SelCurve[3]));
        Handle(b, new Vector2(x0, zero), h0, kr, S.Drag == IdCurveHandle);
        Handle(b, new Vector2(x1, one), h1, kr, S.Drag == (IdCurveHandle | 1));
        if (Hot(x0, y0, x1, y1))
            Hover("photo:keycurve", "Time runs to the right, and up is how far the change has come. Drag a handle: flat is slow, steep is fast, and above the " +
                  "shaded part goes past the next key and comes back. Only the camera goes past; the sky and the picture stop at the key.", x0, y0, y1);
        // the ends sit on the edge: the handles' halves outside it take the press too
        if (Clicked(x0 - kr, y0 - kr, x1 + kr, y1 + kr))
        {
            Vector2 at = new(S.PressX, S.PressY);
            S.Drag = Vector2.DistanceSquared(at, h0) <= Vector2.DistanceSquared(at, h1) ? IdCurveHandle : IdCurveHandle | 1;
        }
        if ((S.Drag & KindMask) != IdCurveHandle) return;
        float cx = Math.Clamp((S.Mx - x0) / w, 0f, 1f), cy = Math.Clamp((zero - S.My) / unit, CurveLow, CurveHigh);
        // straight along the frame of the change when near it
        if (MathF.Abs(cy) < 0.03f) cy = 0f;
        else if (MathF.Abs(cy - 1f) < 0.03f) cy = 1f;
        if (S.Drag == IdCurveHandle) RustHost.cxrs_photo_anim_set_curve(cx, cy, v.SelCurve[2], v.SelCurve[3]);
        else RustHost.cxrs_photo_anim_set_curve(v.SelCurve[0], v.SelCurve[1], cx, cy);

        float Up(float y) => Math.Clamp(zero - y * unit, y0, y1);
    }

    private static void Handle(VertexBatch b, Vector2 from, Vector2 to, float r, bool held)
    {
        (float cr, float cg, float cb, float ca) = C(Accent.Rgb, 0.9f);
        b.Line(from.X, from.Y, to.X, to.Y, MathF.Max(1f, S.Sc), cr, cg, cb, ca);
        Fill(b, to.X - r, to.Y - r, to.X + r, to.Y + r, held ? Hi : Accent);
        Outline(b, to.X - r, to.Y - r, to.X + r, to.Y + r, PanelBg);
    }

    /// <summary>Off-device proof of the Camera tab: the bars close a 16:9 screen to 2.39:1 and leave a wider one alone, and a
    /// path made, bent, drawn and dropped through the C ABI allocates nothing managed per frame.</summary>
    private static void CheckFilm(Checker check)
    {
        // 1920 / 2.39 is 803 lines of picture, so 277 of black, half on each side
        check.Expect(MathF.Abs(Bar(1920, 1080, 1f) - 138f) <= 1f && Bar(1920, 1080, 0f) == 0f && Bar(3440, 1080, 1f) == 0f,
                     $"the bars close 16:9 to the cinema's shape and leave a wider screen alone ({Bar(1920, 1080, 1f)})");
        PhotoFilmState f = S.Film;
        check.Expect(f.PicNames.Length == PhotoPicture.Slots && f.PicTips.Length == PhotoPicture.Slots && f.CurveNames.Length == f.Curves.Length
                     && S.Strip.LaneNames.Length == Lanes && S.Strip.LaneTips.Length == Lanes && S.Strip.EaseNames.Length == EaseCurve + 1,
                     "every picture value, curve, track and easing has its name");
        if (RustHost.FreeCamActive || RustHost.cxrs_photo_sky() != 0) return;
        RustHost.PhotoAnimView v = default;
        RustHost.cxrs_photo_enter();
        bool made = Anim(DoOn, 1) && Anim(DoCamNext) && Anim(DoCamNext, 0, 4) && Anim(DoEase, (int)EaseCurve)
                    && RustHost.cxrs_photo_anim_set_curve(0.3f, 0f, 0.5f, 1.4f) != 0 && Anim(DoPic, PhotoPicture.Bars, 1);
        RustHost.cxrs_photo_anim_view(&v);
        check.Expect(made && v.Lane == LaneCamera && v.CamKeys == 2 && v.SkyKeys == 0 && v.Sel == 1 && v.Length == 4.0 && v.SelEase == EaseCurve
                     && v.SelCurve[3] == 1.4f && v.Pic[PhotoPicture.Bars] == 1f && v.Pic[PhotoPicture.LookSlot] == 1f,
                     $"two camera points four seconds apart with a curve, and the bars, with the CX sky off ({v.CamKeys} keys, {v.Length:0.##} s)");
        bool defaults = true;
        for (int slot = 0; slot < PhotoPicture.Slots; slot++)
        {
            Anim(DoPic, slot, 1e9);
            RustHost.cxrs_photo_anim_view(&v);
            defaults &= v.Pic[slot] == f.PicHi[slot];
            Anim(DoPic, slot, -1e9);
            RustHost.cxrs_photo_anim_view(&v);
            defaults &= v.Pic[slot] == f.PicLo[slot];
            Anim(DoPic, slot, f.PicDef[slot]);
        }
        check.Expect(defaults, "the picture's sliders end where Rust's limits do");
        double now = 2000.0;
        Anim(DoStop);
        Anim(DoPlay);
        long bytes = 0;
        for (int pass = 0; pass < 2; pass++) // the runtime makes each import's stub on its first call
        {
            AllocMark mark = AllocMark.Start();
            for (int i = 0; i < 50; i++)
            {
                RustHost.cxrs_photo_flush(now += 0.02);
                RefreshStrip();
                fixed (Vector2* p = f.Path) RustHost.cxrs_photo_path_screen(p, PathSteps);
                fixed (Vector2* p = f.Points) RustHost.cxrs_photo_path_keys(p, MaxKeys);
                _ = PhotoPicture.Look;
                _ = PhotoPicture.Blurs;
            }
            bytes = mark.Delta();
        }
        check.Expect(bytes == 0, $"a frame of a playing path allocates nothing managed ({bytes} bytes in 50)");
        check.Expect(PhotoPicture.Look == 1f && !PhotoPicture.Blurs, "outside photo mode the picture is the game's own");
        Anim(DoClear);
        Anim(DoOn);
        Anim(DoLane, (int)LaneSky);
        RustHost.cxrs_photo_leave(now);
        RefreshStrip();
        check.Expect(S.Strip.V.On == 0 && S.Strip.V.CamKeys == 0, "cleared and left, no point stays behind");
    }
}
