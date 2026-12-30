using System.Collections.Generic;
using System.Text;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;
using static CX.Ui.PanelChrome;

using CX.Services.Chat.Core.Model;

namespace CX.Services.Chat.Render;

/// <summary>
/// Builds one <see cref="VertexBatch"/> for a <see cref="ChatWindow"/> each time something changes (ingest /
/// input / resize -- all cold threads), which <see cref="ChatRenderer.Publish(RenderFrame[])"/> then draws. The
/// message body is assembled through an ordered array of stateless line components gated by the window's toggle
/// bitset: a new visual feature = a new component + a new bit. Only rows that fit the body are walked/wrapped.
/// </summary>
public static partial class WindowRenderer
{
    /// <summary>Per-window resolved palette, threaded through Build → EmitInputStrip.</summary>
    private struct Pal
    {
        public (float r, float g, float b, float a) Bg, Bg2, TabBar, TabActive, Footer, SelBg, Frame;
        public uint TabTextRgb, FrameRgb;
    }

    /// <summary>Per-thread reusable scratch for the backlog walk, grown with room to spare once the session's kept
    /// tells outgrow it, so every line the store holds fits.</summary>
    [System.ThreadStatic] private static ChatLine[]? _ringScratch;
    internal static ChatLine[] RingScratch(int count)
    {
        ChatLine[]? s = _ringScratch;
        if (s == null || s.Length < count) _ringScratch = s = new ChatLine[System.Math.Max(ChatStore.Capacity, System.Math.Max(count, (s?.Length ?? 0) * 2))];
        return s;
    }

    /// <summary>Per-thread pooled VertexBatch + rune/colour lists. The internal
    /// <c>List&lt;float&gt;</c> keeps its capacity across rebuilds, avoiding per-build heap churn.
    /// Portraits/spans/blockH escape into published frames and must NOT be pooled.</summary>
    [System.ThreadStatic] private static VertexBatch? _batchScratch;
    [System.ThreadStatic] private static List<Rune>? _runesScratch;
    [System.ThreadStatic] private static List<uint>? _colsScratch;

    /// <summary>Per-thread markup class scratch, one byte per UTF-16 char of the edit line. Sized to
    /// <see cref="EditBuffer.MaxLength"/> on first use, so a keystroke never reallocates it.</summary>
    [System.ThreadStatic] private static byte[]? _markupScratch;

    /// <summary>The input line's text: the brightest role, as the engine's own edit boxes draw.</summary>
    private static uint EditRgb => Hi;
    /// <summary>A tab holding an unread tell: its whole plate and underline flash in the warning colour.</summary>
    private static uint UnreadRgb => Warn;
    /// <summary>Alpha of an unread tab's flashing plate at the peak of its blink, relative to the colour's own.</summary>
    private const float UnreadWash = 0.6f;
    /// <summary>Alpha of the hovered tab's Accent plate, relative to the colour's own (the active tab sits at 0.35).</summary>
    private const float HoverWash = 0.18f;
    /// <summary>Inset of the channel chip / thumb / caret inside their bands (px at scale 1).</summary>
    private const float Inset = 3f;

    /// <summary>How opaque each chat surface draws: the window and its outline let the world through, the
    /// header band and typing bar less so, the accent and selection plates least.</summary>
    internal const byte BgA = 0xbd, HeaderA = 0xd9, AccentA = 0xf2, InputA = 0xe6, SelA = 0xb3;  // not-an-offset: alphas

    /// <summary>The chat chrome by meaning, each role at the alpha its surface draws: the window background and
    /// the second colour a gradient runs to, the header band, the accent, the typing bar, the selection, the
    /// outline, the label text.</summary>
    internal static uint Bg => Theme.Rgba(Role.PanelBg, BgA);
    internal static uint Bg2 => Theme.Rgba(Role.NavOn, BgA);
    internal static uint HeaderCol => Theme.Rgba(Role.HeaderBg, HeaderA);
    internal static uint AccentCol => Theme.Rgba(Role.Accent, AccentA);
    internal static uint InputCol => Theme.Rgba(Role.Input, InputA);
    internal static uint SelCol => Theme.Rgba(Role.Selected, SelA);
    internal static uint FrameCol => Theme.Rgba(Role.Border, BgA);
    internal static uint TextCol => Theme.Rgba(Role.Tx);

    /// <summary>A native-art tint: white at <paramref name="a"/>, so the game's art keeps the window's translucency.</summary>
    private static uint Tint(byte a) => 0xffffff00u | a;  // not-an-offset: an rgba tint

    /// <summary>Art tints: the part's own colours (opaque white), and the idle scrollbar thumb's
    /// header-label grey, as NUI draws it (white under the pointer).</summary>
    private const uint ArtWhite = 0xffffffffu, ThumbIdle = 0xc8c8c8ffu;  // not-an-offset: rgba tints

    private static (float r, float g, float b, float a) Unpack(uint rgba)
        => (((rgba >> 24) & 0xFF) / 255f, ((rgba >> 16) & 0xFF) / 255f, ((rgba >> 8) & 0xFF) / 255f, (rgba & 0xFF) / 255f);

    /// <summary>Map a window's 0..1 background opacity to an RGBA8 alpha byte (non-finite falls back to default).</summary>
    internal static byte OpacityByte(float opacity)
    {
        float clamped = float.IsFinite(opacity) ? System.Math.Clamp(opacity, 0f, 1f) : ChatWindow.DefaultBgOpacity;
        return (byte)System.Math.Clamp((int)(clamped * 255f + 0.5f), 0, 255);
    }

    private static Pal ResolvePalette(byte bgA = BgA, byte headerA = HeaderA, byte inputA = InputA) => new()
    {
        Bg = Unpack(Theme.Rgba(Role.PanelBg, bgA)),
        Bg2 = Unpack(Theme.Rgba(Role.NavOn, bgA)),
        TabBar = Unpack(Theme.Rgba(Role.HeaderBg, headerA)),
        TabActive = Unpack(AccentCol),
        Footer = Unpack(Theme.Rgba(Role.Input, inputA)),
        SelBg = Unpack(SelCol),
        TabTextRgb = TextCol >> 8,
        Frame = Unpack(Theme.Rgba(Role.Border, bgA)), FrameRgb = FrameCol >> 8,
    };


    /// <summary>The render pipeline: components run in array order; the window's toggle bitset selects which.</summary>
    private static readonly ILineComponent[] Pipeline = { new TimestampComponent(), new MessageBodyComponent() };

    private static uint GripRgb => Grip;

    /// <summary>Portrait width:height. The engine's own portrait pipeline (ConvertPortrait) crops every
    /// portrait to this ratio (0.64 -&gt; taller than wide), so a gutter icon drawn at it is undistorted.</summary>
    private const float PortraitAspect = 0.64f;

    /// <summary>Portrait border, echoing vanilla's framed reply-portrait. A filled rect drawn behind the
    /// portrait (in the chrome batch) so its outer <see cref="PortraitFrameW"/> px show as a ring.</summary>
    private const float PortraitFrameW = 1f;
    private static (float r, float g, float b, float a) PortraitFrame => C(Grip);
    private static (float r, float g, float b, float a) PortraitFrameHover => C(Hi);

    /// <summary>Vertical gap between messages -- breathing room, and it keeps adjacent portrait frames from
    /// touching (which read as one continuous outline). ponytail: fixed; a density setting is the ceiling.</summary>
    public const float MsgGap = 8f;

    /// <summary>Breathing room below the newest message so its block (notably a portrait's 1px bottom frame)
    /// clears the body's bottom scissor edge instead of being clipped flush against it.</summary>
    public const float BottomPad = 4f;

    /// <summary>What the player-name tip reads before the name.</summary>
    internal const string NameTipPrefix = "Player: ";

    /// <summary>Gap (px at chrome scale 1) between the hovered portrait and its player-name tip.</summary>
    private const float NameTipGap = 4f;

    /// <summary>The player (login) name the pointer is asking for, and where its tip hangs: beside the hovered
    /// portrait of a line a player sent, which itself shows only the character name; with portraits off, under
    /// the hovered character name at the head of such a line. Null when the pointer rests on neither, or during a
    /// tab drag. <c>chat.playertip</c> turns the tip off.</summary>
    /// <c>Above</c> is the top of what the tip hangs under, where it goes instead when there is no room below.
    internal static (string Name, float Left, float Right, float Y, float? Above)? NameTip(ChatWindow win, IReadOnlyList<PortraitHit> hits)
    {
        if (win.TabDragActive) return null;
        int hp = win.HoveredPortrait;
        if ((uint)hp >= (uint)hits.Count || hits[hp].Speaker.Length == 0) return null;
        PortraitHit h = hits[hp];
        return h.TipOnly ? (h.Speaker, h.X, h.X, h.Y + h.H, h.Y) : (h.Speaker, h.X, h.X + h.W, h.Y, null);
    }

    /// <summary>The top edge of a tip <paramref name="height"/> tall that wants to sit at <paramref name="y"/>,
    /// kept inside the window: one that would run past the bottom goes above <paramref name="above"/> when it
    /// has one, else slides up to the bottom edge; never over the window's top.</summary>
    internal static float TipTop(float y, float? above, float height, float winTop, float winBottom)
    {
        if (y + height > winBottom) y = above is float a ? a - height : winBottom - height;
        return y < winTop ? winTop : y;
    }

    /// <summary>Where the speaker's name sits in a line's first row: the message body's runes before its first
    /// colon, as the engine writes "Name: text". <paramref name="runes"/> is the whole line, the body last.
    /// Empty when the body is not drawn, has no colon, or opens past the first row.</summary>
    internal static (int Start, int End) NameSpan(ChatWindow win, ChatLine line, List<Rune> runes, TextWrapper.LineSpan row)
    {
        if ((win.Toggles & ChatToggle.MessageBody) == 0) return (0, 0);
        int body = 0;
        foreach (ColorRun run in line.ColorRuns) foreach (Rune _ in run.Text.EnumerateRunes()) body++;
        int start = runes.Count - body;
        if (start < row.Start || start >= row.End) return (0, 0);
        for (int k = start; k < row.End; k++)
            if (runes[k].Value == ':') return (start, k);
        return (0, 0);
    }

    /// <summary>Assemble a chatbox frame. <paramref name="atlas"/> is the body face (the window's own); <paramref name="chrome"/>
    /// the UI face the tab bar, buttons, input strip and channel list draw in -- null = the body face.
    /// <paramref name="showFooter"/> draws the edit line; <paramref name="showGrip"/> the corner resize grip;
    /// <paramref name="counter"/> overrides <c>chat.counter</c>; <paramref name="native"/> overrides <c>ChatSkin.Native</c>;
    /// <paramref name="strip"/> is the face a game-style input line draws in -- null = the body face.</summary>
    public static RenderFrame Build(ChatWindow win, SettingsWindow settings, ChatStore store, GlyphAtlas atlas,
                                    bool showFooter, string editText, int caret, bool showGrip,
                                    (int start, int end)? selection = null, GlyphAtlas? chrome = null, bool? counter = null, bool? native = null, GlyphAtlas? strip = null)
    {
        bool look = win.GameLook;
        List<CxArtQuad>? art = win.StripIsGame ? new List<CxArtQuad>() : null;
        byte bgA = OpacityByte(win.BgOpacity);
        byte headerA = System.Math.Max(HeaderA, bgA);
        byte inputA = System.Math.Max(InputA, bgA);
        var p = ResolvePalette(bgA, headerA, inputA);
        List<SkinCmd>? sk = (native ?? ChatSkin.Native) ? new List<SkinCmd>() : null;
        void Art(int part, float x0, float y0, float x1, float y1, uint rgba = ArtWhite)
            => sk!.Add(new SkinCmd(part, x0, y0, x1, y1, rgba));
        float halo = TextStyle.HaloOf(win.Outline, TextRig.FacePx(win.FontPx));
        chrome ??= atlas;
        float chromeScale = win.ChromeScale;
        float chromeBase = (win.WinTabBarH - chrome.LineHeight) * 0.5f + chrome.Ascent;   // baseline drop that centres a line in a band (TabBarH == FooterH)

        VertexBatch b = _batchScratch ??= new VertexBatch(0, 0);
        b.Reset(atlas.SolidU, atlas.SolidV);
        var portraits = new List<PortraitQuad>();
        var hits = new List<PortraitHit>();
        var spans = new List<LineSpanVerts>();

        var tabs = win.Tabs;
        int activeTab = win.ActiveTab;
        if ((uint)activeTab >= (uint)tabs.Count) activeTab = 0;
        Tab active = tabs[activeTab];

        // Panel + tab bar. The tab bar hides when auto-hide is on and the pointer is outside the window
        // (and the settings panel is closed), leaving just the background in the header band.
        // A tab holding an unread tell forces the header visible so its flash is seen.
        // Frame: a soft shadow outside (alpha scaled by the frame colour's), the 1 px outline on the edge.
        // Native: the game's nine-sliced window art is the background, the outline and the shadow at once, and
        // each tab is a NUI button -- so a hovered tab snaps to its hot art instead of easing a wash in.
        bool hasUnread = false;
        for (int i = 0; i < tabs.Count; i++) if (tabs[i].Unread && i != activeTab) { hasUnread = true; break; }
        if (win.ClickThrough) showGrip = false;
        bool inside = (look ? win.HeadOpen || win.ShowDropRow : showGrip) || settings.Open || hasUnread;
        bool showHeader = !win.ClickThrough && (!win.AutoHideHeader || inside), showFrame = !look && !win.ClickThrough && (!win.AutoHideFrame || inside);
        win.HeaderShown = showHeader;
        float fa = p.Frame.a;
        if (look) { }   // its own art, laid once the text is measured
        else if (sk != null)
        {
            if (showFrame && bgA > 0)
            {
                float shadowA = bgA / 255f;
                if (shadowA > 0.01f) DropShadow(b, win.X, win.Y, win.X + win.W, win.Y + win.H, shadowA);
                Art(NativeChrome.Frame, win.X, win.Y, win.X + win.W, win.Y + win.H, Tint(bgA));
            }
        }
        else
        {
            if (showFrame && fa > 0.01f)
                DropShadow(b, win.X, win.Y, win.X + win.W, win.Y + win.H, fa);
            if (p.Bg.a > 0f || p.Bg2.a > 0f) EmitBackground(b, win, p.Bg, p.Bg2);
        }
        int blinkStart = 0, blinkEnd = 0, hoverStart = 0, hoverEnd = 0, leftStart = 0, leftEnd = 0;
        if (showHeader)
        {
            // The tab row, under the grab bar when there is one. A lone tab is not drawn, and there is no row for it. In the
            // game's look the row is a band of its own over the window.
            int drawn = tabs.Count > 1 ? tabs.Count : 0;
            float barTop = win.TabsTop, barBot = drawn > 0 || look ? barTop + win.WinTabBarH : barTop;
            float headTop = look ? barTop : win.Y;
            bool header = barBot > headTop;
            if (header && sk != null) Art(NativeChrome.Header, win.X, headTop, win.X + win.W, barBot, Tint(headerA));
            else if (header)
            {
                b.Rect(win.X, headTop, win.X + win.W, barBot, p.TabBar.r, p.TabBar.g, p.TabBar.b, p.TabBar.a);
                Fill(b, win.X, barBot - 1f, win.X + win.W, barBot, Border, p.TabBar.a);
            }
            if (!look && barTop > win.Y) EmitGrabBar(b, win, p, barTop, sk, headerA);
            float tabW = win.TabWFor(tabs.Count);
            float ul = 2f * chromeScale;   // the active / unread underline
            // Unread tabs first, in one run of vertices the draw blinks: a warning-colour plate over the whole tab
            // and a full-strength underline. Their labels draw after, outside the run, so they stay readable.
            blinkStart = b.VertexCount;
            for (int i = 0; i < drawn; i++)
            {
                if (!tabs[i].Unread || i == activeTab) continue;
                float tx = win.X + i * tabW;
                Fill(b, tx, barTop, tx + tabW, barBot - 1f, UnreadRgb, UnreadWash);
                Fill(b, tx + 1f, barBot - ul, tx + tabW - 1f, barBot, UnreadRgb);
            }
            blinkEnd = b.VertexCount;
            for (int i = 0; i < drawn; i++)
            {
                float tx = win.X + i * tabW;
                bool on = i == activeTab, eph = tabs[i].Ephemeral;
                bool hot = i == win.HoveredTab;
                if (sk != null)
                {
                    Art(on ? hot ? NativeChrome.ButtonOnHot : NativeChrome.ButtonOn
                           : hot ? NativeChrome.ButtonHot : NativeChrome.Button,
                        tx, barTop, tx + tabW, barBot, Tint(headerA));
                }
                else if (on)
                {
                    b.Rect(tx, barTop, tx + tabW, barBot - 1f, p.TabActive.r, p.TabActive.g, p.TabActive.b, p.TabActive.a * 0.35f);
                    Bevel(b, tx, barTop, tx + tabW, barBot - 1f, raised: true, p.TabBar.a);
                    b.Rect(tx + 1f, barBot - ul, tx + tabW - 1f, barBot, p.TabActive.r, p.TabActive.g, p.TabActive.b, p.TabActive.a);
                }
                else if (hot || i == win.LeftTab)
                {
                    // Hover plate: a lighter Accent wash the draw eases in (entered) or out (left).
                    if (hot) hoverStart = b.VertexCount; else leftStart = b.VertexCount;
                    b.Rect(tx, barTop, tx + tabW, barBot - 1f, p.TabActive.r, p.TabActive.g, p.TabActive.b, p.TabActive.a * HoverWash);
                    if (hot) hoverEnd = b.VertexCount; else leftEnd = b.VertexCount;
                    if (hot) Bevel(b, tx, barTop, tx + tabW, barBot - 1f, raised: true, p.TabBar.a * 0.45f);
                }
                bool unread = !on && tabs[i].Unread;   // its flashing plate drew above; the label draws at full brightness
                bool closeX = eph;
                float btns = closeX ? win.WinTabBtnW : 0f;
                float avail = tabW - 2f * win.WinPad - btns;
                float lw = UiText.Measure(chrome, tabs[i].Label);
                float lx = lw < avail ? tx + win.WinPad + (avail - lw) * 0.5f : tx + win.WinPad;   // centred when it fits
                UiText.Draw(b, chrome, tabs[i].Label, lx, barTop + chromeBase, unread ? Hi : p.TabTextRgb,
                            tx + win.WinPad + avail, on || unread ? 1f : 0.62f);
                if (closeX)
                    UiText.Draw(b, chrome, "×", tx + tabW - win.WinTabBtnW, barTop + chromeBase, Tx2, tx + tabW);
            }
        }

        if (showFrame && sk == null && fa > 0f)
        {
            Outline(b, win.X, win.Y, win.X + win.W, win.Y + win.H, p.FrameRgb, fa);   // over the bar, so the frame is unbroken
            Bevel(b, win.X, win.Y, win.X + win.W, win.Y + win.H, raised: true, fa);
        }

        // Body: one pixel-scrolled column. ScrollPx (px up from the content bottom) drives the layout, so
        // scrolling is smooth rather than message-quantised; partial messages at the top/bottom edges are
        // emitted and clipped by the body scissor. Two passes: pass 1 measures EVERY match to get the content
        // height -- needed to clamp the scroll and size the scrollbar BEFORE placing, so an over-scroll can't
        // leave a stale gap-at-top frame -- then pass 2 re-wraps only the blocks that intersect the viewport.
        win.BodyRect(out float bx, out float by, out float bw, out float bh, showHeader);
        // Portraits keep the engine's portrait aspect (taller than wide) in a left gutter, only on lines with a
        // resref. A portrait line is one BLOCK, its height padded up to the portrait so it never overlaps its
        // neighbours. The gutter is reserved on resref, before the texture resolves, so the icon appears a
        // frame later WITHOUT the text reflowing. Portraits draw in a second pass over the body (before the
        // tail chrome); the settings panel is tail-drawn so it naturally covers them.
        bool portraitsOn = (win.Toggles & ChatToggle.Portrait) != 0;
        var lay = new LineLayout(win, atlas, bw);
        float lh = lay.Row, maxTextW = lay.MaxTextW;
        win.LineStep = lh + lay.Gap(false);

        // Version before View: an Append mid-build then misses next frame and heals, never a stale hit.
        int storeVer = store.Version;
        ChatLine[] all = RingScratch(store.Count);
        string? pin = active.PinnedName.Length > 0 ? active.PinnedName : null;
        TabFilters? filters = active.Filters;   // read once: the view and the cache key must agree
        int nAll = store.View(active.ChannelMask, active.PlayerId, all, pin, filters);
        System.Array.Clear(all, nAll, all.Length - nAll);  // the shared buffer must not keep a cleared session's lines alive
        List<Rune> runes = _runesScratch ??= new List<Rune>();
        List<uint> cols = _colsScratch ??= new List<uint>();

        // Pass 1: wrap heights per match, cached per window so a move drag skips the backlog pass.
        LayoutCache? lc = win.WrapCache;
        float[] blockH;
        float contentH;
        if (lc != null && lc.Hit(maxTextW, active.ChannelMask, active.PlayerId, active.PinnedName,
                win.Toggles, storeVer, (int)win.TimeFormat, (int)win.TimeSource, atlas, nAll, filters))
        {
            blockH = lc.BlockH;
            contentH = lc.ContentH;
        }
        else
        {
            blockH = new float[nAll];
            contentH = 0f;
            for (int li = 0; li < nAll; li++)
            {
                bool hasP = BuildRunes(win, all[li], portraitsOn, runes, cols);
                List<TextWrapper.LineSpan> wr = TextWrapper.WrapRunes(runes, maxTextW - lay.Indent(hasP), atlas.AdvanceOfCached);
                blockH[li] = lay.Block(wr.Count, hasP);
                // The game keeps the space under every line, the last one's included.
                contentH += blockH[li] + (li > 0 || look ? lay.Gap(hasP) : 0f);
            }
            contentH += lay.TopPad + lay.BottomPad;
            win.WrapCache = new LayoutCache(blockH, contentH, nAll, maxTextW, active.ChannelMask,
                active.PlayerId, active.PinnedName, win.Toggles, storeVer, (int)win.TimeFormat, (int)win.TimeSource, atlas, filters);
        }

        // Clamp the scroll to the measured content, then hand the metrics to the window (scrollbar + drag map).
        float maxScroll = contentH - bh > 0f ? contentH - bh : 0f;
        if (active.ScrollPx > maxScroll) active.ScrollPx = maxScroll;
        if (active.ScrollPx < 0f) active.ScrollPx = 0f;
        win.ContentH = contentH; win.ViewH = bh;
        if (look) EmitGameWindow(b, win, art!, bgA);

        // Pass 2: place from the bottom (newest block's bottom = body bottom, pushed down by ScrollPx) and emit
        // blocks intersecting the viewport PLUS a margin above and below, so content sliding out under the
        // scroll/slide residual has geometry to slide on instead of popping. The margin equals the residual
        // cap, so a bounded residual can never expose an un-emitted block. The body scissor clips it all.
        float easeMargin = ChatAnim.MaxResidualPx;
        int bodyStart = b.VertexCount;   // the animated (fade/slide/scroll) slice starts here
        b.Outline = halo;
        // Text that does not fill the game's window starts at its top.
        float rowBottom = by + (look ? System.Math.Min(bh, contentH) : bh) - lay.BottomPad + active.ScrollPx;
        for (int li = 0; li < nAll; li++)
        {
            if (li > 0 || look) rowBottom -= lay.Gap(portraitsOn && !string.IsNullOrEmpty(all[li].PortraitResref));
            float top = rowBottom - blockH[li];
            if (top < by + bh + easeMargin && rowBottom > by - easeMargin)   // viewport + ease margin
            {
                int spanStart = b.VertexCount;   // this line's verts (rows + portrait frame) -> one fade unit
                bool hasPortrait = BuildRunes(win, all[li], portraitsOn, runes, cols);
                float indent = lay.Indent(hasPortrait);
                float availW = maxTextW - indent;
                bool gutterRight = hasPortrait && !look && win.Align == TextAlign.Right;
                float rowX = bx + lay.Left + (gutterRight ? 0f : indent);
                List<TextWrapper.LineSpan> wraps = TextWrapper.WrapRunes(runes, availW, atlas.AdvanceOfCached);
                float row0X = rowX, row0Extra = 0f;
                for (int w = 0; w < wraps.Count; w++)
                {
                    var span = wraps[w];
                    RowAlign.Compute(win.Align, atlas, runes, span, availW, w == wraps.Count - 1,
                             out float xOff, out float spaceExtra);
                    if (w == 0) { row0X = rowX + xOff; row0Extra = spaceExtra; }
                    EmitRow(b, atlas, runes, cols, span, rowX + xOff, top + w * lh + lay.Base, spaceExtra);
                }
                if (hasPortrait)
                {
                    float portraitW = lay.PortraitW, portraitH = lay.PortraitH, fw = lay.Frame;
                    float px = gutterRight ? bx + lay.Left + maxTextW - portraitW : bx + lay.PortraitDx;
                    float py = top + lay.PortraitDy;
                    bool hovered = win.HoveredPortrait == hits.Count;
                    var fc = hovered ? look ? C(GameEditRgb) : PortraitFrameHover : look ? C(GameFrameRgb) : PortraitFrame;
                    b.Rect(px - fw, py - fw, px + portraitW + fw, py + portraitH + fw, fc.r, fc.g, fc.b, fc.a);
                    portraits.Add(new PortraitQuad(px, py, portraitW, portraitH, all[li].PortraitResref, all[li].Timestamp, look));
                    hits.Add(new PortraitHit(px - fw, py - fw, portraitW + 2 * fw, portraitH + 2 * fw, all[li].PlayerId, all[li].SenderName));
                }
                else if (all[li].SenderName.Length > 0 && wraps.Count > 0 && NameSpan(win, all[li], runes, wraps[0]) is var (n0, n1) && n1 > n0)
                {
                    // No portrait to hover: the name at the head of the line carries the player-name tip instead.
                    float nx = row0X, nw = 0f;
                    for (int k = wraps[0].Start; k < n1; k++)
                    {
                        float adv = atlas.AdvanceOf(runes[k]) + (runes[k].Value == ' ' ? row0Extra : 0f);
                        if (k < n0) nx += adv; else nw += adv;
                    }
                    hits.Add(new PortraitHit(nx, top, nw, lh, all[li].PlayerId, all[li].SenderName, TipOnly: true));
                }
                if (b.VertexCount > spanStart) spans.Add(new LineSpanVerts(spanStart, b.VertexCount, all[li].Timestamp));
            }
            rowBottom = top;                       // the next (older) message takes its gap off this
            if (rowBottom <= by - easeMargin) break;   // past the top margin -> older blocks are all off it
        }
        b.Outline = 0f;
        int bodyEnd = b.VertexCount;   // ...and ends here; chrome (scrollbar/footer/grip/dropdown) follows, unanimated

        // Scrollbar (chrome: after the body slice, so unfaded and unscissored): a track + an Accent-coloured
        // thumb whose size shows how much history there is and whose position shows where in it the view sits.
        // Only when the content overflows AND the pointer is over the window (or mid-scrub) -- it's a hover
        // affordance, kept up during a drag so the thumb doesn't vanish under the grabbing pointer.
        if (!look && contentH > bh && (showGrip || win.ScrollDragging))
        {
            if (sk != null)
            {
                // The native bar is the engine's: a trough, square arrows at both ends and the tiled thumb,
                // over ChatWindow.ScrollbarW -- wider than the flat gutter, which is why the text width
                // reserves it and the hit-test shares NativeChrome's geometry.
                win.ScrollbarRect(out float sx0, out float sy0, out float sx1, out float sy1);
                float sbw = sx1 - sx0;
                Art(NativeChrome.Trough, sx0, sy0, sx1, sy1);
                Art(NativeChrome.Up, sx0, sy0, sx1, sy0 + sbw);
                Art(NativeChrome.Down, sx0, sy1 - sbw, sx1, sy1);
                if (NativeChrome.ThumbRect(sx0, sy0, sx1, sy1, maxScroll - active.ScrollPx, bh, contentH,
                                           out float ntx0, out float nty0, out float ntx1, out float nty1))
                    Art(NativeChrome.Thumb, ntx0, nty0, ntx1, nty1, win.ScrollDragging ? ArtWhite : ThumbIdle);
            }
            else
            {
                // The window's own ScrollColumn, the geometry its hit-test uses: the track inset from the body top and
                // stopping one grip above the body bottom (a locked window has no grip), the thumb on that track.
                win.DrawScrollbar(b, (p.TabActive.r, p.TabActive.g, p.TabActive.b, 1f));
            }
        }

        int caretStart = 0, caretEnd = 0;
        if (showFooter && win.StripIsGame)
            EmitGameStrip(b, strip ?? atlas, win, editText, caret, selection, p, art!, counter ?? ChatKnobs.Counter.V, out caretStart, out caretEnd);
        else if (showFooter)
            EmitInputStrip(b, chrome, win, editText, caret, selection, p, sk, counter ?? ChatKnobs.Counter.V, inputA);

        // Resize grip: three nested parallel diagonal lines in the bottom-right corner (the classic
        // "gripper"), shown while the pointer is over the window; in the game's look, with the header, at the bar's right end.
        if (look && showHeader && !win.Locked) EmitGameGrip(b, win);
        if (showGrip && !win.Locked && !look)
        {
            float gr = ((GripRgb >> 16) & 0xFF) / 255f, gg = ((GripRgb >> 8) & 0xFF) / 255f, gb = (GripRgb & 0xFF) / 255f;
            float cx = win.X + win.W - 3f, cy = win.Y + win.H - 3f;   // inset so the outer line clears the border
            GripLine(b, cx, cy, 6f, gr, gg, gb);
            GripLine(b, cx, cy, 11f, gr, gg, gb);
            GripLine(b, cx, cy, 16f, gr, gg, gb);
        }

        // Where a dragged tab can land on a window with no tab row to show it.
        if (tabs.Count == 1 && win.ShowDropRow && !win.ClickThrough && !look)
        {
            float dy0 = win.TabsTop, dy1 = dy0 + win.WinTabBarH;
            Backdrop(b, p, sk != null, win.X, dy0, win.X + win.W, dy1);
            b.Rect(win.X, dy0, win.X + win.W, dy1, p.TabActive.r, p.TabActive.g, p.TabActive.b, p.TabActive.a * HoverWash);
        }

        // [⚙], shown on hover (or settings open): at the tab row's right end, or with no tab row over the text on a
        // backdrop. A tell window's name shares that backdrop while the header shows, since nothing else there says who
        // the player is talking to.
        bool gear = look ? showHeader : showGrip || settings.Open;
        string name = tabs.Count == 1 && showHeader && (active.Ephemeral || look) ? active.Label : "";
        if (gear || name.Length > 0)
        {
            win.GearRect(out float gx0, out float gy0, out float gx1, out float gy1);
            float gearBase = gy0 + (gy1 - gy0 - chrome.LineHeight) * 0.5f + chrome.Ascent;
            if (tabs.Count == 1)
            {
                float room = gx0 - win.X - 3f * win.WinPad;
                float nw = name.Length > 0 ? System.Math.Min(UiText.Measure(chrome, name), room) : 0f;
                float cx0 = nw > 0f ? gx0 - nw - win.WinPad : gx0, cx1 = gear ? gx1 : gx0 + win.WinPad;
                if (look) cx0 = win.X;   // the header band is there already, the name at its left
                else Backdrop(b, p, sk != null, cx0, gy0, cx1, gy1);
                if (nw > 0f) UiText.Draw(b, chrome, name, cx0 + win.WinPad, gearBase, p.TabTextRgb, cx0 + win.WinPad + nw);
            }
            if (gear)
                UiText.Draw(b, chrome, "⚙", gx0 + (gx1 - gx0 - UiText.Measure(chrome, "⚙")) * 0.5f, gearBase, settings.Open ? Hi : Tx2, gx1);
        }

        // Channel dropdown list (open): stacked over the body (away from the strip), so it draws LAST = on top.
        // The chosen channel wears the panel's nav look: a lit row with an accent bar at its left.
        int skinOver = sk?.Count ?? 0;   // the art from here on sits over the body, where the list covers it
        int artOver = art?.Count ?? 0;
        if (showFooter && win.ChannelListOpen && win.StripIsGame) EmitGameList(b, strip ?? atlas, win, art!);
        else if (showFooter && win.ChannelListOpen)
        {
            float fh = win.WinFooterH, lx0 = win.Strip.X, lx1 = lx0 + win.WinDropdownW;
            float minTop = float.MaxValue, maxBot = float.MinValue;
            int row = 0;
            for (int i = 0; i < ChatWindow.SendChannels.Length; i++)
            {
                Channel ch = ChatWindow.SendChannels[i];
                if (!win.CanSelect(ch)) continue;
                float top = win.ChannelItemTop(row);
                bool sel = ch == win.SendChannel;
                if (sk != null) Art(sel ? NativeChrome.ButtonOn : NativeChrome.Button, lx0, top, lx1, top + fh);
                else
                {
                    Fill(b, lx0, top, lx1, top + fh, sel ? NavOn : HeaderBg, 0.98f);
                    if (sel) b.Rect(lx0 + 1f, top, lx0 + 1f + 3f * chromeScale, top + fh, p.TabActive.r, p.TabActive.g, p.TabActive.b, 1f);
                }
                UiText.Draw(b, chrome, ch.ToString(), lx0 + win.WinPad + 3f * chromeScale, top + chromeBase,
                            sel ? Hi : Tx2, lx1 - 2f);
                if (top < minTop) minTop = top;
                if (top + fh > maxBot) maxBot = top + fh;
                row++;
            }
            // The list's frame art flushes ahead of the row buttons (parts draw in declaration order).
            if (row > 0)
            {
                DropShadow(b, lx0, minTop, lx1, maxBot);
                if (sk != null) Art(NativeChrome.Frame, lx0, minTop, lx1, maxBot);
                else
                {
                    Outline(b, lx0, minTop, lx1, maxBot, Border);
                    Bevel(b, lx0, minTop, lx1, maxBot, raised: true);
                }
            }
        }

        // The player-name tip draws last, over the body and its portraits, like the channel list.
        if (ChatKnobs.PlayerTip.V && NameTip(win, hits) is { } tip)
        {
            string text = NameTipPrefix + Native.EngineText(tip.Name);
            float gap = NameTipGap * chromeScale;
            float tw = UiText.Measure(chrome, text) + 2f * win.WinPad, th = win.WinTabBarH;
            float winRight = win.X + win.W;
            float tx0 = tip.Right + gap + tw <= winRight ? tip.Right + gap : tip.Left - gap - tw;
            if (tx0 + tw > winRight) tx0 = winRight - tw;
            if (tx0 < win.X) tx0 = win.X;
            float ty0 = TipTop(tip.Y, tip.Above, th, win.Y, win.Y + win.H);
            float tx1 = tx0 + tw, ty1 = ty0 + th;
            DropShadow(b, tx0, ty0, tx1, ty1);
            if (sk != null) Art(NativeChrome.Frame, tx0, ty0, tx1, ty1);
            else
            {
                Fill(b, tx0, ty0, tx1, ty1, HeaderBg, 0.98f);
                Outline(b, tx0, ty0, tx1, ty1, Border);
            }
            UiText.Draw(b, chrome, text, tx0 + win.WinPad, ty0 + chromeBase, Hi, tx1);
        }

        win.PortraitHits = hits.Count > 0 ? hits.ToArray() : System.Array.Empty<PortraitHit>();

        return new RenderFrame
        {
            Verts = b.ToArray(), Count = b.VertexCount, Portraits = portraits, Spans = spans,
            Skin = sk != null ? sk.ToArray() : System.Array.Empty<SkinCmd>(), SkinOver = skinOver,
            Art = art != null ? art.ToArray() : System.Array.Empty<CxArtQuad>(), ArtOver = artOver,
            CaretStart = caretStart, CaretEnd = caretEnd,
            BodyStart = bodyStart, BodyEnd = bodyEnd, Bx = bx, By = by, Bw = bw, Bh = bh,
            Scrolled = active.ScrollPx != 0f,
            LastScroll = win.LastScroll,
            AnimEnabled = win.AnimEnabled, HoldSec = win.HoldSec, FadeSec = win.FadeSec, TauMs = win.TauMs,
            BlinkStart = blinkStart, BlinkEnd = blinkEnd,
            HoverStart = hoverStart, HoverEnd = hoverEnd, HoverSince = win.HoverSince,
            LeftStart = leftStart, LeftEnd = leftEnd, LeftSince = win.LeftSince,
        };
    }

    /// <summary>A chrome-only frame for the ghost tab floating at the pointer during a tab drag.
    /// Draws on top of everything (appended as the last frame in the publish array).</summary>
    public static RenderFrame BuildGhostTab(GlyphAtlas atlas, float x, float y, float w, string label, float scale = 0f)
    {
        var p = ResolvePalette();
        var b = new VertexBatch(atlas.SolidU, atlas.SolidV);
        float sc = scale > 0f ? scale : Metrics.Scale;
        float h = 28f * sc, pad = 6f * sc;
        bool art = ChatSkin.Native;
        DropShadow(b, x, y, x + w, y + h, 0.9f);
        if (!art)
        {
            Fill(b, x, y, x + w, y + h, NavOn, 0.9f);
            Outline(b, x, y, x + w, y + h, Border);
            Bevel(b, x, y, x + w, y + h, raised: true, 0.9f);
            b.Rect(x + 1f, y + h - 2f * sc, x + w - 1f, y + h, p.TabActive.r, p.TabActive.g, p.TabActive.b, 1f);
        }
        float lw = UiText.Measure(atlas, label), avail = w - 2f * pad;
        UiText.Draw(b, atlas, label, x + pad + (lw < avail ? (avail - lw) * 0.5f : 0f),
                    y + (h - atlas.LineHeight) * 0.5f + atlas.Ascent, Hi, x + w - pad);
        int vc = b.VertexCount;
        return new RenderFrame
        {
            Verts = b.ToArray(), Count = vc, BodyStart = vc, BodyEnd = vc,
            Skin = art ? new[] { new SkinCmd(NativeChrome.ButtonOn, x, y, x + w, y + h, ArtWhite) }
                       : System.Array.Empty<SkinCmd>(),
        };
    }

    /// <summary>A box over the message text that keeps what is drawn on it readable: the header's colour in the flat look,
    /// in the native one near black with a faint bronze edge, like the game's own window art.</summary>
    private static void Backdrop(VertexBatch b, in Pal p, bool native, float x0, float y0, float x1, float y1)
    {
        if (native) b.Rect(x0, y0, x1, y1, 0f, 0f, 0f, 0.7f);
        else b.Rect(x0, y0, x1, y1, p.TabBar.r, p.TabBar.g, p.TabBar.b, 0.8f);
        Outline(b, x0, y0, x1, y1, native ? GripRgb : Border, native ? 0.3f : 0.7f);
    }

    /// <summary>The grab bar over the tab row, from the window's top to <paramref name="bottom"/>: a raised full-width
    /// bar like the stock chat's, with three ridges in its middle, lit while the pointer is on it or stretches the
    /// window. Native: the engine's own button art, its pressed one when lit.</summary>
    private static void EmitGrabBar(VertexBatch b, ChatWindow win, in Pal p, float bottom, List<SkinCmd>? sk, byte alpha)
    {
        float x0 = win.X, y0 = win.Y, x1 = win.X + win.W, s = win.ChromeScale, a = alpha / 255f;
        bool hot = win.GrabHot;
        if (sk != null)
        {
            // The button's own art is mostly bevel this shallow, and near black: a wash in the grip's bronze gives it a face.
            sk.Add(new SkinCmd(hot ? NativeChrome.ButtonOn : NativeChrome.Button, x0, y0, x1, bottom, Tint(alpha)));
            Fill(b, x0 + 2f * s, y0 + 2f * s, x1 - 2f * s, bottom - 2f * s, GripRgb, a * (hot ? 0.45f : 0.28f));
        }
        else
        {
            b.Rect(x0, y0, x1, bottom, p.TabActive.r, p.TabActive.g, p.TabActive.b, p.TabActive.a * (hot ? 0.55f : 0.22f));
            Bevel(b, x0, y0, x1, bottom, raised: true, a);
            Fill(b, x0, bottom - 1f, x1, bottom, Border, a);
        }
        float px = System.MathF.Max(1f, System.MathF.Round(s)), pitch = 3f * px;
        float half = 24f * s, mid = System.MathF.Round((x0 + x1) * 0.5f);
        float top = System.MathF.Round((y0 + bottom) * 0.5f - 1.5f * pitch + 0.5f * px);
        for (int i = 0; i < 3; i++)
        {
            float ry = top + i * pitch;
            Fill(b, mid - half, ry, mid + half, ry + px, hot ? Hi : GripRgb);
            b.Rect(mid - half, ry + px, mid + half, ry + 2f * px, 0f, 0f, 0f, 0.55f);
        }
    }

    /// <summary>One diagonal grip line: a 45° segment (bottom-left to top-right) at corner-distance
    /// <paramref name="len"/>, drawn as a run of small squares. Three of these nested make the gripper.</summary>
    private static void GripLine(VertexBatch b, float cx, float cy, float len, float r, float g, float bl)
    {
        for (float t = 0f; t <= len; t += 2f)
        {
            float x = cx - len + t, y = cy - t;   // (cx-len,cy) -> (cx,cy-len)
            b.Rect(x, y - 2f, x + 2f, y, r, g, bl, 0.5f);
        }
    }

    /// <summary>Emit the window background: a solid rect, or a <see cref="BgGrid"/>² quad grid whose vertex
    /// colours come from <see cref="BgT"/> (GPU-interpolated between them).</summary>
    private static void EmitBackground(VertexBatch b, ChatWindow win,
        (float r, float g, float b, float a) c1, (float r, float g, float b, float a) c2)
    {
        float x0 = win.X, y0 = win.Y, x1 = win.X + win.W, y1 = win.Y + win.H;
        if (win.BgMode == BgMode.Solid) { b.Rect(x0, y0, x1, y1, c1.r, c1.g, c1.b, c1.a); return; }
        const int N = BgGrid;
        float w = x1 - x0, h = y1 - y0;
        (float, float, float, float) At(int col, int row)
            => LerpColor(c1, c2, BgT(win, 2f * col / N - 1f, 2f * row / N - 1f, w, h));
        for (int row = 0; row < N; row++)
            for (int col = 0; col < N; col++)
                b.GradientRect(
                    x0 + col * w / N, y0 + row * h / N,
                    x0 + (col + 1) * w / N, y0 + (row + 1) * h / N,
                    At(col, row), At(col + 1, row), At(col + 1, row + 1), At(col, row + 1));
    }

    // ponytail: 20×20 grid; a hard stop blurs over one cell (5% of the window) -- a shader is the upgrade
    private const int BgGrid = 20;

    /// <summary>Gradient position of a point, 0 = Background .. 1 = Background 2, after the window's stops.
    /// <paramref name="sx"/>/<paramref name="sy"/> are the point in [-1,1] window space; <paramref name="w"/>/
    /// <paramref name="h"/> the window size (Linear measures along the angle in pixels, like CSS, so the
    /// corners land exactly on 0 and 1).</summary>
    internal static float BgT(ChatWindow win, float sx, float sy, float w, float h)
    {
        double th = win.BgAngle * System.Math.PI / 180.0;
        float dx = (float)System.Math.Cos(th), dy = (float)System.Math.Sin(th);
        float t;
        switch (win.BgMode)
        {
            case BgMode.Radial:
                t = (float)System.Math.Sqrt(sx * sx + sy * sy);
                break;
            case BgMode.Conic:
            {
                double a = System.Math.Atan2(sy, sx) - th;
                a = System.Math.Abs(System.Math.IEEERemainder(a, 2.0 * System.Math.PI));
                t = (float)(a / System.Math.PI);
                break;
            }
            default:
            {
                float p = sx * w * dx + sy * h * dy;
                float max = w * System.Math.Abs(dx) + h * System.Math.Abs(dy);
                t = max > 0f ? (p / max + 1f) * 0.5f : 0f;
                break;
            }
        }
        float s0 = win.BgStart, s1 = win.BgEnd;
        if (s1 <= s0) return t < s0 ? 0f : 1f;
        t = (t - s0) / (s1 - s0);
        return t < 0f ? 0f : t > 1f ? 1f : t;
    }

    private static (float r, float g, float b, float a) LerpColor(
        (float r, float g, float b, float a) a, (float r, float g, float b, float a) b, float t = 0.5f)
        => (a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, a.a + (b.a - a.a) * t);

    /// <summary>Laid-out block height (px) of one message -- the same wrap + portrait padding a body block
    /// gets in <see cref="Build"/>. The ingest path uses it to slide/compensate by the exact new-line height
    /// (block + one <see cref="MsgGap"/>) without re-measuring the whole backlog, so it's correct even under
    /// ring eviction (the read position holds to the bottom-anchored growth, not the net content change).</summary>
    public static float MeasureBlock(ChatWindow win, ChatLine line, GlyphAtlas atlas)
    {
        bool portraitsOn = (win.Toggles & ChatToggle.Portrait) != 0;
        win.BodyRect(out _, out _, out float bw, out _);
        var lay = new LineLayout(win, atlas, bw);
        List<Rune> runes = _runesScratch ??= new List<Rune>();
        List<uint> cols = _colsScratch ??= new List<uint>();
        bool hasP = BuildRunes(win, line, portraitsOn, runes, cols);
        int rows = TextWrapper.WrapRunes(runes, lay.MaxTextW - lay.Indent(hasP), atlas.AdvanceOfCached).Count;
        if (lay.Game) return lay.Block(rows, hasP);
        float textH = rows * atlas.LineHeight;
        return hasP ? System.Math.Max(textH, atlas.LineHeight / PortraitAspect) : textH;
    }

    /// <summary>Run the toggle-gated line pipeline into <paramref name="runes"/>/<paramref name="cols"/>
    /// (cleared first). Returns whether the line should reserve a portrait gutter (portraits on + has resref).</summary>
    private static bool BuildRunes(ChatWindow win, ChatLine line, bool portraitsOn, List<Rune> runes, List<uint> cols)
    {
        runes.Clear(); cols.Clear();
        for (int c = 0; c < Pipeline.Length; c++)
            if ((win.Toggles & Pipeline[c].Bit) != 0) Pipeline[c].Contribute(win, line, runes, cols);
        return portraitsOn && !string.IsNullOrEmpty(line.PortraitResref);
    }

    /// <summary>Lay one wrapped row (a span into <paramref name="runes"/>) with per-rune colour.</summary>
    private static void EmitRow(VertexBatch b, GlyphAtlas atlas, List<Rune> runes, List<uint> cols,
                                TextWrapper.LineSpan span, float startX, float baseline,
                                float spaceExtra = 0f)
    {
        float penX = startX;
        for (int k = span.Start; k < span.End; k++)
        {
            Rune r = runes[k];
            if (!atlas.TryGet(r.Value, out Glyph g)) { penX += atlas.AdvanceOf(r); continue; }
            uint c = cols[k];
            b.Glyph(g, penX, baseline, ((c >> 16) & 0xFF) / 255f, ((c >> 8) & 0xFF) / 255f, (c & 0xFF) / 255f, 1f);
            penX += g.Advance;
            if (r.Value == ' ') penX += spaceExtra;
        }
    }

    /// <summary>The one-row input strip inside the frame: a channel chip at its left + the edit text, scrolled
    /// sideways so the caret stays in sight and clipped to the edit area. Geometry comes from
    /// <see cref="InputStripLayout"/>, so the caret drawn here and the one a click computes are the same.</summary>
    private static void EmitInputStrip(VertexBatch b, GlyphAtlas atlas, ChatWindow win, string editText,
                                       int caret, (int start, int end)? selection, Pal p, List<SkinCmd>? sk, bool counter, byte inputA)
    {
        float chromeScale = win.ChromeScale;
        float fh = win.WinFooterH, ins = Inset * chromeScale;
        float baseDrop = (fh - atlas.LineHeight) * 0.5f + atlas.Ascent;

        List<Rune> runes = _runesScratch ??= new List<Rune>();
        InputStripLayout.Layout(win, atlas, editText, runes, counter, out float startX, out float editW);
        int caretR = InputStripLayout.RuneIndex(runes, System.Math.Max(0, caret));
        float penX = startX - InputStripLayout.Follow(win, atlas, runes, caretR, editW);
        CxRect r = win.Strip;
        float fy = r.Y;

        // Strip background, framed like the window; the channel chip at its left.
        // Native: the engine's edit-box art for the strip, a NUI button for the chip.
        float cx0 = r.X + ins, cx1 = r.X + win.WinDropdownW - ins;
        if (sk != null)
        {
            sk.Add(new SkinCmd(NativeChrome.Edit, r.X, fy, r.Right, fy + fh, Tint(inputA)));
            sk.Add(new SkinCmd(NativeChrome.Button, cx0, fy + ins, cx1, fy + fh - ins, ArtWhite));
        }
        else
        {
            b.Rect(r.X, fy, r.Right, fy + fh, p.Footer.r, p.Footer.g, p.Footer.b, p.Footer.a);
            Outline(b, r.X, fy, r.Right, fy + fh, Border, p.Footer.a);
            Bevel(b, r.X, fy, r.Right, fy + fh, raised: false, p.Footer.a);
            Fill(b, cx0, fy + ins, cx1, fy + fh - ins, NavOn);
            Outline(b, cx0, fy + ins, cx1, fy + fh - ins, Frame2);
            Bevel(b, cx0, fy + ins, cx1, fy + fh - ins, raised: true);
        }
        UiText.Draw(b, atlas, win.SendChannel.ToString(), cx0 + win.WinPad, fy + baseDrop, Hi, cx1 - win.WinPad - UiText.Measure(atlas, "▾"));
        UiText.Draw(b, atlas, "▾", cx1 - win.WinPad * 0.5f - UiText.Measure(atlas, "▾"), fy + baseDrop, Tx2, cx1);

        (int selA, int selB) = selection is (int a, int c)
            ? (InputStripLayout.RuneIndex(runes, a), InputStripLayout.RuneIndex(runes, c)) : (-1, -1);
        List<uint>? cols = ChatKnobs.Markup.V && runes.Count > 0 ? MarkupColors(editText, runes) : null;
        var line = new TextWrapper.LineSpan(0, runes.Count);

        b.ClipX(startX, startX + editW);
        if (selA >= 0 && selB > selA)
        {
            float x0 = RowAlign.Measure(atlas, runes, 0, selA, penX), x1 = RowAlign.Measure(atlas, runes, 0, selB, penX);
            b.Rect(x0, fy + ins, x1, fy + fh - ins, p.SelBg.r, p.SelBg.g, p.SelBg.b, p.SelBg.a);
        }
        if (cols != null) EmitRow(b, atlas, runes, cols, line, penX, fy + baseDrop);
        else EmitRunes(b, atlas, runes, line, penX, fy + baseDrop, EditRgb);
        b.ClearClip();
        float cx = RowAlign.Measure(atlas, runes, 0, caretR, penX);
        if (caret >= 0) b.Rect(cx, fy + ins + 1f, cx + 2f, fy + fh - ins - 1f, p.TabActive.r, p.TabActive.g, p.TabActive.b, 1f);

        if (counter)
        {
            bool near = editText.Length >= InputStripLayout.CounterWarn;
            string txt = near ? $"{editText.Length}/{EditBuffer.MaxLength}" : editText.Length.ToString();
            float right = win.StripTextRight;
            UiText.Draw(b, atlas, txt, right - UiText.Measure(atlas, txt), fy + baseDrop, near ? Warn : Tx2, right);
        }
        if (win.StripMovable && win.StripHover != ChatStripZone.None) EmitStripHandles(b, win.StripParts, chromeScale, win.StripHover);
    }

    /// <summary>Per-rune colours for the edit text: each <see cref="InputMarkup"/> class mapped to its swatch,
    /// filled into the shared colour scratch so <see cref="EmitRow"/>'s glyph loop stays allocation-free.</summary>
    private static List<uint> MarkupColors(string editText, List<Rune> runes)
    {
        byte[]? s = _markupScratch;
        if (s == null || s.Length < editText.Length)
            _markupScratch = s = new byte[System.Math.Max(editText.Length, EditBuffer.MaxLength)];
        InputMarkup.Classify(editText, s.AsSpan(0, editText.Length));
        List<uint> cols = _colsScratch ??= new List<uint>();
        cols.Clear();
        int u = 0;
        for (int k = 0; k < runes.Count; k++) { cols.Add(ClassRgb(s[u])); u += runes[k].Utf16SequenceLength; }
        return cols;
    }

    /// <summary>A markup class's RGB: the swatch value's top 24 bits. The swatch alpha is ignored -- input text
    /// draws opaque, like the plain <see cref="EditRgb"/> it replaces.</summary>
    private static uint ClassRgb(byte cls) => cls switch
    {
        InputMarkup.Emote  => ChatKnobs.EmoteCol.V >> 8,
        InputMarkup.Speech => ChatKnobs.SpeechCol.V >> 8,
        InputMarkup.Ooc    => ChatKnobs.OocCol.V >> 8,
        _                  => EditRgb,
    };

    /// <summary>Draw one wrapped rune span in a single colour.</summary>
    private static void EmitRunes(VertexBatch b, GlyphAtlas atlas, List<Rune> runes, TextWrapper.LineSpan span,
                                  float startX, float baseline, uint rgb)
    {
        float r = ((rgb >> 16) & 0xFF) / 255f, g = ((rgb >> 8) & 0xFF) / 255f, bl = (rgb & 0xFF) / 255f;
        float penX = startX;
        for (int k = span.Start; k < span.End; k++)
        {
            if (atlas.TryGet(runes[k].Value, out Glyph gl)) { b.Glyph(gl, penX, baseline, r, g, bl, 1f); penX += gl.Advance; }
            else penX += atlas.AdvanceOf(runes[k]);
        }
    }
}
