using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>
/// A vertically scrolling box: a viewport rect, the height of the content laid out inside it, and the scroll
/// <see cref="Offset"/> the owner subtracts from its content y when drawing and adds to a pointer y when
/// hit-testing. Owns the scrollbar, the thumb drag, the track page-jump and the wheel step; the owner clips its
/// content to the viewport band with <see cref="VertexBatch.ClipY"/>, then calls <see cref="Draw"/> for the bar.
/// </summary>
public sealed class ScrollColumn
{
    /// <summary>Scrollbar gutter width (chat's <c>ScrollbarW</c>).</summary>
    public static float BarW => 8f * Metrics.Scale;
    /// <summary>Smallest thumb, so it stays grabbable when the content is very tall.</summary>
    public static float MinThumb => 24f * Metrics.Scale;
    /// <summary>Track alpha over whatever sits behind the column (the default of <see cref="TrackAlpha"/>).</summary>
    private const float TrackA = 0.55f;

    /// <summary>What a press on the bare track (off the thumb and the arrows) does.</summary>
    public enum TrackPressMode
    {
        /// <summary>Page one view toward the pointer.</summary>
        Page,
        /// <summary>Nothing: <see cref="MouseDown"/> reports the press as not the bar's, so the owner hit-tests on
        /// (chat's grip and tabs, the conversation window's body).</summary>
        Ignore,
        /// <summary>Centre the thumb on the pointer and follow it until release; the thumb itself jumps too (the
        /// inventory's bar).</summary>
        Jump,
    }

    /// <summary>When an arrow press plays the scroll click.</summary>
    public enum ArrowSoundMode
    {
        /// <summary>Only when the view moved.</summary>
        WhenMoved,
        /// <summary>On every arrow press, even at the end of the range (chat).</summary>
        Always,
        /// <summary>Never (the conversation window, the inventory).</summary>
        Never,
    }

    /// <summary>This column wears the game's own scrollbar art: the gutter is NUI's width and the thumb sits
    /// between the two arrows. The owner sets it beside the skin it armed, so a refused skin stays flat.</summary>
    public bool Native;

    /// <summary>Optional per-column UI scale override (0 = follow <see cref="Metrics.Scale"/>).</summary>
    public float Scale;

    private float EffectiveScale => Scale > 0f ? Scale : Metrics.Scale;

    /// <summary>This column's gutter width: NUI's bar while <see cref="Native"/>, else <see cref="BarW"/>.</summary>
    public float Width => Native ? NativeChrome.BarWidth(EffectiveScale) : BarWidthPx * EffectiveScale;

    /// <summary>Flat gutter width in design px, scaled by the column's scale (chat 8, the conversation window 9, the
    /// inventory 18).</summary>
    public float BarWidthPx = 8f;

    /// <summary>Smallest flat thumb in design px, scaled like <see cref="BarWidthPx"/> (0: purely proportional, as
    /// the inventory's).</summary>
    public float MinThumbPx = 24f;

    /// <summary><see cref="Offset"/> counts up from the content bottom (chat's px read back from the newest line):
    /// 0 shows the end, the thumb rests on the track bottom, the wheel's away notch grows it.</summary>
    public bool BottomAnchored;

    /// <summary>The view in the offset's own units (0: <see cref="H"/>, px). The inventory scrolls in rows: it sets
    /// <see cref="ContentH"/> to its row count and this to the rows that show, and the bar still spans
    /// <see cref="H"/> px. <see cref="ToContent"/> and <see cref="ToScreen"/> assume px.</summary>
    public float View;

    /// <summary>Px kept clear below the bar for a resize grip: the track, its hits and its art end this far above the
    /// viewport bottom.</summary>
    public float TrackEndInset;

    /// <summary>Content up to this height shows no bar even when it exceeds the view (the conversation window's
    /// half-px slack over its largest body); 0 for none.</summary>
    public float OverflowAbove;

    /// <summary>What a press on the bare track does (default: page toward the pointer).</summary>
    public TrackPressMode TrackPress;

    /// <summary>When an arrow press clicks (default: only when it moved).</summary>
    public ArrowSoundMode ArrowSound;

    /// <summary>One arrow press in offset units (0: a tenth of the view, NUI's step).</summary>
    public float ArrowStepSize;

    /// <summary>With <see cref="Smooth"/>, arrow and page presses glide like the wheel instead of jumping.</summary>
    public bool GlideSteps;

    /// <summary>Smooth wheel glide backlog cap, in wheel steps (infinity: no cap, as the inventory's glide).</summary>
    public float GlideCapSteps = 4f;

    /// <summary>A glide this close to rest, in offset units, snaps there (the inventory's rows rest within 0.005).</summary>
    public float SnapBelow = 0.5f;

    /// <summary>A thumb that fills its track leaves the view where it is when dragged, rather than at the top.</summary>
    public bool HoldOnZeroTravel;

    /// <summary>Flat track alpha.</summary>
    public float TrackAlpha = TrackA;
    /// <summary>Flat track sunken-bevel alpha (0: none).</summary>
    public float TrackBevelAlpha;
    /// <summary>Flat thumb raised-bevel alpha (0: none).</summary>
    public float ThumbBevelAlpha = 1f;
    /// <summary>Flat track inset from both gutter sides, px.</summary>
    public float TrackInsetX;
    /// <summary>Flat thumb inset from both gutter sides, px.</summary>
    public float ThumbInsetX;
    /// <summary>Flat track fill inset from the track top, px.</summary>
    public float FillInsetTop;
    /// <summary>Flat track fill inset from the track bottom, px.</summary>
    public float FillInsetBottom;

    /// <summary>The viewport rect (absolute px).</summary>
    public float X, Y, W, H;
    /// <summary>Total laid-out content height; the owner writes it after its layout pass.</summary>
    public float ContentH;
    /// <summary>Pixels scrolled from the content top (from its bottom while <see cref="BottomAnchored"/>), always within
    /// 0..<see cref="MaxOffset"/>.</summary>
    public float Offset;
    /// <summary>When true, wheel notches glide smoothly toward <see cref="Offset"/> via <see cref="TickSmooth"/>.</summary>
    public bool Smooth;

    private float _residual;
    private bool _drag;
    private bool _jump;          // the drag centres the thumb on the pointer (TrackPressMode.Jump)
    private float _gy, _goff;   // thumb-grab anchor: pointer y + Offset at the grab

    /// <summary>The view in offset units: <see cref="View"/> when set, else <see cref="H"/>.</summary>
    private float ViewSpan => View > 0f ? View : H;

    /// <summary>The bar's track height: <see cref="H"/> less <see cref="TrackEndInset"/>, never negative.</summary>
    public float TrackH => TrackEndInset > 0f ? RustHost.UiScrollTrackH(H, TrackEndInset) : H;

    public float MaxOffset => RustHost.UiScrollMaxOffset(ContentH, ViewSpan);
    public bool Overflows => H > 0f && ContentH > ViewSpan && (OverflowAbove <= 0f || ContentH > OverflowAbove);
    public bool Dragging => _drag;
    /// <summary>Visual scroll offset used for drawing and hit-testing: equals <see cref="Offset"/> when settled or
    /// when <see cref="Smooth"/> is off.</summary>
    public float DisplayOffset => Smooth && _residual != 0f ? ClampVal(Offset + _residual) : Offset;

    /// <summary><see cref="DisplayOffset"/> measured from the content top whichever end <see cref="Offset"/> counts
    /// from: what the owner subtracts from its content y.</summary>
    public float TopOffset => BottomAnchored ? RustHost.UiScrollTopOffset(DisplayOffset, ContentH, ViewSpan, bottom: true) : DisplayOffset;

    private float ClampVal(float v) => RustHost.UiScrollClamp(v, ContentH, ViewSpan);

    /// <summary>Advance smooth wheel glide by <paramref name="dt"/> seconds. Zero-alloc.</summary>
    public void TickSmooth(float dt)
    {
        if (!Smooth || _residual == 0f || dt <= 0f) return;
        float rate = UiMotion.ScaleRate(18f);
        _residual = RustHost.UiScrollTickSmoothSnap(_residual, dt, rate, SnapBelow);
    }

    /// <summary>Drop any remaining smooth-scroll residual so visual position matches <see cref="Offset"/> immediately.</summary>
    public void SnapSmooth() => _residual = 0f;

    public void SetRect(float x, float y, float w, float h) { X = x; Y = y; W = w; H = h; Clamp(); }

    public bool Contains(float mx, float my) => mx >= X && mx < X + W && my >= Y && my < Y + H;

    /// <summary>True when the pointer is over the scrollbar gutter's track (only meaningful while overflowing).</summary>
    public bool OverBar(float mx, float my)
        => Overflows && mx >= X + W - Width && mx < X + W && my >= Y && my < Y + TrackH;

    /// <summary>Content y under a pointer y (the owner hit-tests its rows against this).</summary>
    public float ToContent(float screenY) => screenY - Y + TopOffset;
    /// <summary>Screen y of a content y (the owner draws its rows at this).</summary>
    public float ToScreen(float contentY) => contentY - TopOffset + Y;

    /// <summary>Thumb rect, or false when nothing scrolls. Proportional to the visible fraction of the track, floored
    /// at <see cref="MinThumbPx"/> (<see cref="MinThumb"/> by default) and capped at the track; top of the track at
    /// the content top, bottom at its end, whichever end <see cref="Offset"/> counts from. A <see cref="Native"/>
    /// column takes the engine's geometry instead (<see cref="NativeChrome.ThumbRect"/>), so the drag and the art
    /// agree.</summary>
    public bool ThumbRect(out float top, out float height)
        => RustHost.UiScrollThumbTrack(Y, TrackH, ViewSpan, ContentH, DisplayOffset, Native, Width, NativeChrome.PadY, NativeChrome.MinThumb,
                                       MinThumbPx * EffectiveScale, BottomAnchored, out top, out height);

    public bool OverThumb(float mx, float my)
        => ThumbRect(out float t, out float h) && mx >= X + W - Width && mx < X + W && my >= t && my < t + h;

    /// <summary>Thumb travel for a <paramref name="thumbH"/>-tall thumb: the track less both arrows and the thumb's
    /// own padding while <see cref="Native"/>, else the plain viewport.</summary>
    private float Travel(float thumbH)
        => RustHost.UiScrollTravel(TrackH, thumbH, Native, Width, NativeChrome.PadY);

    /// <summary>Press: the thumb starts a drag; an arrow steps; the rest of the track does what
    /// <see cref="TrackPress"/> says (by default pages toward the pointer). True when the press landed on the bar
    /// (the owner then does not hit-test its content).</summary>
    public bool MouseDown(float mx, float my)
    {
        if (!OverBar(mx, my)) return false;
        bool jump = TrackPress == TrackPressMode.Jump;
        if (!jump && OverThumb(mx, my)) { _residual = 0f; _drag = true; _gy = my; _goff = Offset; return true; }
        int arrow = Native ? NativeChrome.Arrow(Y, Y + TrackH, Width, my) : 0;
        if (arrow != 0)
        {
            float step = ArrowStepSize > 0f ? ArrowStepSize : ViewSpan * NativeChrome.ArrowStep;
            bool moved = StepBy(arrow * step);
            if (ArrowSound == ArrowSoundMode.Always || (moved && ArrowSound == ArrowSoundMode.WhenMoved)) UiSound.PlayScroll();
            return true;
        }
        if (jump) { _residual = 0f; _drag = true; _jump = true; JumpTo(my); return true; }
        if (TrackPress == TrackPressMode.Ignore) return false;
        ThumbRect(out float top, out float _);
        if (StepBy(my < top ? -ViewSpan : ViewSpan)) UiSound.PlayScroll();
        return true;
    }

    /// <summary>Motion while the thumb is grabbed: absolute-anchor mapping from thumb travel to Offset (or, for a
    /// <see cref="TrackPressMode.Jump"/> drag, the thumb centred on the pointer).</summary>
    public bool MouseMove(float mx, float my)
    {
        if (!_drag) return false;
        if (_jump) { JumpTo(my); return true; }
        if (ThumbRect(out float _, out float th))
        {
            float travel = Travel(th);
            Offset = RustHost.UiScrollDragMoveEx(Offset, _goff, _gy, my, ContentH, ViewSpan, travel, BottomAnchored, HoldOnZeroTravel);
            Clamp();
        }
        return true;
    }

    /// <summary>Release: ends a thumb drag. True iff one was in progress.</summary>
    public bool MouseUp() { bool d = _drag; _drag = false; _jump = false; return d; }

    /// <summary>Scroll by pixels (positive = content moves up = the view moves toward the content end; Offset grows,
    /// or shrinks while <see cref="BottomAnchored"/>). Returns true if it moved.</summary>
    public bool ScrollBy(float dpx)
    {
        float before = Offset;
        Offset = RustHost.UiScrollClamp(Offset + (BottomAnchored ? -dpx : dpx), ContentH, ViewSpan);
        if (!Overflows) _residual = 0f;
        return Offset != before;
    }

    /// <summary>Move the view to <paramref name="offset"/> (clamped, in <see cref="Offset"/>'s own units), gliding
    /// there while <see cref="Smooth"/>. Returns true if it moved.</summary>
    public bool GlideTo(float offset)
    {
        if (Smooth) return GlideBy(offset - Offset);
        float before = Offset;
        Offset = ClampVal(offset);
        return Offset != before;
    }

    /// <summary>Move <see cref="Offset"/> by <paramref name="delta"/> (clamped), the view gliding there: the
    /// residual takes up the move, uncapped.</summary>
    private bool GlideBy(float delta)
    {
        if (!RustHost.UiScrollStep(Offset, _residual, ContentH, ViewSpan, delta, smooth: true, float.PositiveInfinity, out float nextOff, out float nextRes))
            return false;
        Offset = nextOff;
        _residual = nextRes;
        return true;
    }

    /// <summary>An arrow or page press: <see cref="ScrollBy"/>, gliding when <see cref="GlideSteps"/> and
    /// <see cref="Smooth"/>.</summary>
    private bool StepBy(float dpx)
        => GlideSteps && Smooth ? GlideBy(BottomAnchored ? -dpx : dpx) : ScrollBy(dpx);

    /// <summary>Centre the thumb on pointer y <paramref name="my"/> (no glide, as a drag).</summary>
    private void JumpTo(float my)
    {
        float top = RustHost.UiScrollCentre(my, Y, TrackH, ViewSpan, ContentH, Native, Width, NativeChrome.PadY, NativeChrome.MinThumb);
        Offset = BottomAnchored ? RustHost.UiScrollTopOffset(top, ContentH, ViewSpan, bottom: true) : top;
        _residual = 0f;
        Clamp();
    }

    /// <summary>Wheel notch in SDL sign (positive = away from the user = toward the content top).</summary>
    public bool MouseWheel(int dy, float step)
    {
        if (!RustHost.UiScrollMouseWheelAnchored(Offset, _residual, ContentH, ViewSpan, dy, step, Smooth, BottomAnchored, GlideCapSteps,
                                                 out float nextOff, out float nextRes))
            return false;
        Offset = nextOff;
        _residual = nextRes;
        return true;
    }

    public void Clamp()
    {
        Offset = RustHost.UiScrollClamp(Offset, ContentH, ViewSpan);
        if (!Overflows) _residual = 0f;
    }

    public void Reset() { Offset = 0f; _residual = 0f; _drag = false; _jump = false; }

    /// <summary>Draw the track + thumb in the gutter at the right edge (nothing when the content fits). Pure and
    /// zero-alloc, like every input here: pixels in, offset out.</summary>
    public void Draw(VertexBatch b, (float r, float g, float b, float a) thumb) => Draw(b, thumb, null);

    /// <summary>The bar in the gutter at the right edge, nothing when the content fits: the game's own trough,
    /// arrows and tiled thumb when <paramref name="skin"/> is given and this column is <see cref="Native"/> (lit
    /// while <paramref name="hot"/> or dragging), else the themed track and thumb, styled by <see cref="TrackAlpha"/>
    /// and the bevel and inset fields. Zero-alloc.</summary>
    public void Draw(VertexBatch b, (float r, float g, float b, float a) thumb, Skin? skin, bool hot = false, float alpha = 1f)
    {
        if (!Overflows || alpha <= 0.005f) return;
        float x0 = X + W - Width, x1 = X + W, y1 = Y + TrackH;
        if (Native && skin != null)
        {
            NativeChrome.Scrollbar(skin, x0, Y, x1, y1, TopOffset, ViewSpan, ContentH, hot || _drag, alpha);
            return;
        }
        if (!ThumbRect(out float top, out float h)) return;
        float fx0 = x0 + TrackInsetX, fx1 = x1 - TrackInsetX, fy0 = Y + FillInsetTop, fy1 = y1 - FillInsetBottom;
        PanelChrome.Fill(b, fx0, fy0, fx1, fy1, PanelChrome.Track, TrackAlpha * alpha);
        if (TrackBevelAlpha > 0f) PanelChrome.Bevel(b, fx0, fy0, fx1, fy1, raised: false, TrackBevelAlpha * alpha);
        float tx0 = x0 + ThumbInsetX, tx1 = x1 - ThumbInsetX;
        b.Rect(tx0, top, tx1, top + h, thumb.r, thumb.g, thumb.b, thumb.a * alpha);
        if (ThumbBevelAlpha > 0f) PanelChrome.Bevel(b, tx0, top, tx1, top + h, raised: true, ThumbBevelAlpha * alpha);
    }

    /// <summary>Off-device proof: offset clamp, thumb geometry, wheel + drag + page mapping, and a zero-alloc draw.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        var sc = new ScrollColumn();
        sc.SetRect(100f, 50f, 200f, 240f);
        sc.ContentH = 100f;
        check.Expect(!sc.Overflows && !sc.ThumbRect(out _, out _) && sc.MaxOffset == 0f, "content that fits: no thumb, no travel");
        check.Expect(!sc.MouseWheel(-1, 24f) && sc.Offset == 0f, "wheel on fitting content moves nothing");

        sc.ContentH = 60f * 24f;   // 60 rows of 24 px in a 10-row box
        check.Expect(sc.Overflows && sc.MaxOffset == 1440f - 240f, "60 rows overflow a 10-row box by 50 rows");
        check.Expect(sc.ThumbRect(out float t0, out float h0) && System.Math.Abs(t0 - 50f) < 0.01f && h0 >= MinThumb, "thumb at the track top at Offset 0");
        check.Expect(sc.MouseWheel(-1, 24f) && sc.Offset == 24f, "one notch down scrolls one step");
        check.Expect(sc.MouseWheel(1, 24f) && sc.Offset == 0f, "one notch up scrolls back");
        check.Expect(!sc.MouseWheel(1, 24f) && sc.Offset == 0f, "wheel past the top clamps and reports no move");
        sc.ScrollBy(99999f);
        check.Expect(sc.Offset == sc.MaxOffset, "scroll past the end clamps to MaxOffset");
        check.Expect(sc.ThumbRect(out float t1, out float h1) && System.Math.Abs(t1 + h1 - (50f + 240f)) < 0.01f, "thumb at the track bottom at MaxOffset");
        check.Expect(System.Math.Abs(sc.ToContent(50f + 10f) - (sc.Offset + 10f)) < 0.01f, "ToContent adds the offset");
        check.Expect(System.Math.Abs(sc.ToScreen(sc.Offset + 10f) - 60f) < 0.01f, "ToScreen subtracts it");

        // Thumb drag: grab at the bottom, drag up the full travel -> Offset 0.
        float bx = 100f + 200f - 2f;
        check.Expect(!sc.MouseDown(150f, 100f), "press off the gutter is not the bar's");
        check.Expect(sc.MouseDown(bx, t1 + 2f) && sc.Dragging, "press on the thumb grabs it");
        check.Expect(sc.MouseMove(bx, t1 + 2f - (240f - h1)), "drag consumed");
        check.Expect(sc.Offset == 0f, "dragging the thumb to the track top scrolls to 0");
        sc.MouseMove(bx, t1 + 2f - (240f - h1) / 2f);
        check.Expect(System.Math.Abs(sc.Offset - sc.MaxOffset / 2f) < 1f, "half the travel is half the range");
        check.Expect(sc.MouseUp() && !sc.Dragging && !sc.MouseUp(), "release ends the drag once");

        // Track page-jump: below the thumb pages down by one viewport, above pages up.
        sc.Offset = 0f;
        check.Expect(sc.MouseDown(bx, 50f + 235f) && sc.Offset == 240f, "press below the thumb pages down one box");
        sc.MouseUp();
        check.Expect(sc.MouseDown(bx, 50f + 1f) && sc.Offset == 0f, "press above the thumb pages up");
        sc.MouseUp();

        // Draw allocates nothing (AC: the panel draws per frame).
        var atlas = new GlyphAtlas { LineHeight = 20, Ascent = 15 };
        var b = new VertexBatch(atlas.SolidU, atlas.SolidV);
        sc.Draw(b, (1f, 1f, 1f, 1f));
        AllocMark before = AllocMark.Start();
        for (int i = 0; i < 100; i++) { b.Clear(); sc.Draw(b, (1f, 1f, 1f, 1f)); }
        long delta = before.Delta();
        check.Expect(delta == 0, $"100 draws allocate nothing ({delta} bytes)");

        NativeGeometry(check);
        Options(check);

        log.Info(check.Ok ? "ScrollColumn.SelfCheck: passed" : "ScrollColumn.SelfCheck: FAILED");
    }

    /// <summary>Oracle: the engine's bar worked out by hand at GUI scale 1 -- an 18 px gutter, square arrows at both
    /// ends, 4/2 padding -- over a 240 px box holding 1440 px of content: a 30 px thumb at (282..300, 70..100), 170 px
    /// of travel, and its bottom two px above the down arrow when scrolled out.</summary>
    private static void NativeGeometry(Checker check)
    {
        float saved = Metrics.Scale;
        Metrics.Scale = 1f;
        try
        {
            var sc = new ScrollColumn { Native = true };
            sc.SetRect(100f, 50f, 200f, 240f);
            sc.ContentH = 1440f;
            check.Expect(sc.Width == 18f && BarW == 8f, $"a native column's gutter is NUI's 18 px, not the flat 8 ({sc.Width})");
            check.Expect(sc.ThumbRect(out float t0, out float h0) && t0 == 70f && h0 == 30f,
                         $"the thumb clears the up arrow and is a sixth of the track ({t0}, {h0})");
            check.Expect(sc.OverBar(290f, 100f) && !sc.OverBar(281f, 100f), "the gutter starts 18 px in from the right edge");
            check.Expect(sc.OverThumb(290f, 71f) && !sc.OverThumb(290f, 101f), "the thumb hit-tests over its native rect");
            check.Expect(sc.MouseDown(290f, 71f) && sc.Dragging, "a press on the native thumb grabs it");
            sc.MouseMove(290f, 71f + 170f);
            check.Expect(sc.Offset == sc.MaxOffset, $"170 px of drag is the whole range ({sc.Offset} of {sc.MaxOffset})");
            check.Expect(sc.ThumbRect(out float t1, out float h1) && t1 + h1 == 270f, $"scrolled out: the thumb ends 2 px above the down arrow ({t1 + h1})");
            sc.MouseUp();
            sc.Offset = 0f;
            check.Expect(sc.MouseDown(290f, 285f) && sc.Offset == 24f, "a press in the down arrow steps a tenth of the box, as nuklear's scroll_step");
            sc.MouseUp();
        }
        finally { Metrics.Scale = saved; }
    }

    /// <summary>Oracle: the options the chat, conversation and inventory bars need, worked out by hand at scale 1 over
    /// the same 240 px box at (100, 50) holding 1440 px (a flat 8 px gutter, a 40 px thumb, 1200 px of range), and an
    /// inventory-shaped 18 x 198 px bar over 36 rows with 6 in view.</summary>
    private static void Options(Checker check)
    {
        // Bottom-anchored (chat): Offset 0 shows the end and parks the thumb on the track bottom.
        var sc = new ScrollColumn { Scale = 1f, BottomAnchored = true };
        sc.SetRect(100f, 50f, 200f, 240f);
        sc.ContentH = 1440f;
        check.Expect(sc.ThumbRect(out float t0, out float h0) && t0 == 250f && h0 == 40f, $"bottom-anchored: the thumb rests on the track bottom at Offset 0 ({t0}, {h0})");
        check.Expect(sc.TopOffset == 1200f && sc.ToContent(50f) == 1200f, "bottom-anchored: Offset 0 shows the last 240 px");
        check.Expect(sc.MouseWheel(1, 24f) && sc.Offset == 24f, "bottom-anchored: a notch away reads one step further back");
        sc.Offset = 0f;
        check.Expect(!sc.MouseWheel(-1, 24f) && sc.Offset == 0f, "bottom-anchored: a notch toward the end at the end moves nothing");
        check.Expect(sc.MouseDown(298f, 260f) && sc.Dragging, "bottom-anchored: a press on the thumb grabs it");
        sc.MouseMove(298f, 60f);
        check.Expect(sc.Offset == 1200f, $"bottom-anchored: dragging the thumb up its 200 px of travel reads back to the start ({sc.Offset})");
        sc.MouseUp();
        check.Expect(sc.ScrollBy(240f) && sc.Offset == 960f, "bottom-anchored: ScrollBy toward the end shrinks Offset");

        // A 14 px grip under the bar: the track, its hits and the thumb's range end 14 px above the box bottom.
        sc = new ScrollColumn { Scale = 1f, TrackEndInset = 14f };
        sc.SetRect(100f, 50f, 200f, 240f);
        sc.ContentH = 1440f;
        sc.ScrollBy(99999f);
        check.Expect(sc.ThumbRect(out float t1, out float h1) && sc.TrackH == 226f && System.Math.Abs(t1 + h1 - 276f) < 0.01f,
                     $"a grip-inset track ends 14 px up ({sc.TrackH}, {t1 + h1})");
        check.Expect(sc.OverBar(298f, 270f) && !sc.OverBar(298f, 280f), "the grip under the track is not the bar's");

        // A bare-track press the owner keeps (chat, the conversation window).
        sc = new ScrollColumn { Scale = 1f, TrackPress = TrackPressMode.Ignore };
        sc.SetRect(100f, 50f, 200f, 240f);
        sc.ContentH = 1440f;
        check.Expect(!sc.MouseDown(298f, 280f) && sc.Offset == 0f && !sc.Dragging, "an ignored track press is the owner's and pages nothing");

        // A thumb that fills its track: the old drag snaps to the top; HoldOnZeroTravel leaves the view put.
        sc = new ScrollColumn { Scale = 1f, MinThumbPx = 1000f };
        sc.SetRect(100f, 50f, 200f, 240f);
        sc.ContentH = 1440f;
        sc.Offset = 300f;
        sc.MouseDown(298f, 100f);
        sc.MouseMove(298f, 150f);
        check.Expect(sc.Offset == 0f, $"no travel: the default drag goes to the top ({sc.Offset})");
        sc.MouseUp();
        sc.HoldOnZeroTravel = true;
        sc.Offset = 300f;
        check.Expect(sc.MouseDown(298f, 100f) && sc.MouseMove(298f, 150f) && sc.Offset == 300f, $"no travel: a held drag leaves the view put ({sc.Offset})");
        sc.MouseUp();

        // The conversation window's slack: content within OverflowAbove shows no bar.
        sc = new ScrollColumn { Scale = 1f, OverflowAbove = 250.5f };
        sc.SetRect(100f, 50f, 200f, 240f);
        sc.ContentH = 250f;
        check.Expect(!sc.Overflows && !sc.OverBar(298f, 100f), "content within the slack shows no bar");
        sc.ContentH = 260f;
        check.Expect(sc.Overflows, "content past the slack does");

        // Inventory: rows, an 18 px gutter, a press centres the thumb on the pointer and follows it.
        sc = new ScrollColumn { Scale = 1f, View = 6f, BarWidthPx = 18f, MinThumbPx = 0f, TrackPress = TrackPressMode.Jump };
        sc.SetRect(0f, 100f, 18f, 198f);
        sc.ContentH = 36f;
        check.Expect(sc.Overflows && sc.MaxOffset == 30f && sc.Width == 18f, "36 rows overflow a 6-row view by 30 in an 18 px gutter");
        check.Expect(sc.ThumbRect(out float t2, out float h2) && t2 == 100f && System.Math.Abs(h2 - 33f) < 0.001f, $"a 6-of-36 thumb is a sixth of 198 px ({t2}, {h2})");
        check.Expect(sc.MouseDown(9f, 150.5f) && sc.Dragging && System.Math.Abs(sc.Offset - 6.181818f) < 0.001f,
                     $"a press 50.5 px down centres the view on row 9.18 ({sc.Offset})");
        check.Expect(sc.MouseMove(9f, 400f) && sc.Offset == 30f, "dragging below the track reaches the last rows");
        check.Expect(sc.MouseMove(9f, 0f) && sc.Offset == 0f, "and above it the first");
        sc.MouseUp();

        // Inventory, native: an arrow steps one row and glides there; the glide rests within 0.005 of a row.
        sc = new ScrollColumn { Scale = 1f, Native = true, View = 6f, TrackPress = TrackPressMode.Jump, ArrowStepSize = 1f,
                                ArrowSound = ArrowSoundMode.Never, GlideSteps = true, Smooth = true, SnapBelow = 0.005f };
        sc.SetRect(0f, 100f, 18f, 198f);
        sc.ContentH = 36f;
        check.Expect(sc.MouseDown(9f, 290f) && !sc.Dragging && sc.Offset == 1f && sc.DisplayOffset == 0f, $"a down-arrow press (the bottom 18 px) targets row 1 and starts from row 0 ({sc.Offset}, {sc.DisplayOffset})");
        sc.TickSmooth(1f);
        check.Expect(sc.DisplayOffset == 1f, $"a second's glide lands on row 1 ({sc.DisplayOffset})");

        // The styled flat bar draws nothing on the heap either.
        sc = new ScrollColumn { Scale = 1f, TrackAlpha = 0.7f, TrackBevelAlpha = 0.8f, ThumbBevelAlpha = 0.95f, TrackInsetX = 3f, ThumbInsetX = 3f,
                                FillInsetTop = 3f, FillInsetBottom = 3f, TrackEndInset = 14f, BottomAnchored = true };
        sc.SetRect(100f, 50f, 200f, 240f);
        sc.ContentH = 1440f;
        var atlas = new GlyphAtlas { LineHeight = 20, Ascent = 15 };
        var b = new VertexBatch(atlas.SolidU, atlas.SolidV);
        sc.Draw(b, (1f, 1f, 1f, 1f));
        AllocMark before = AllocMark.Start();
        for (int i = 0; i < 100; i++) { b.Clear(); sc.Draw(b, (1f, 1f, 1f, 1f)); }
        long delta = before.Delta();
        check.Expect(delta == 0, $"100 styled draws allocate nothing ({delta} bytes)");
    }
}
