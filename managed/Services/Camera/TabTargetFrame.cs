using System;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Services.Nameplate;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Camera;

/// <summary>
/// Movable HUD frame showing the locked tab-target's portrait, name, attitude accent, condition caption, the
/// lines the server adds to its nameplate, and an out-of-combat countdown bar. Visible only while a target is locked and <see cref="TabTarget.Frame"/> is on;
/// drag anywhere on the frame to reposition it, or click the close button to clear the lock. Hot draw allocates nothing.
/// </summary>
internal static unsafe class TabTargetFrame
{
    /// <summary>Per-session state for the target frame window, cached target metadata, and drag tracking.</summary>
    private sealed class TabTargetFrameState
    {
        public ExtenderLog? Log;
        public Window? Window;
        public bool HasStats, HasPlaceable;
        /// <summary>Where the last motion put the frame: the layout of the drag's frames, and what the release saves.</summary>
        public float DragX, DragY;
        /// <summary>The frame's mover: it drags from anywhere on the frame, snaps to the grid, the screen edges and the other windows.</summary>
        public WindowFrame? Frame;
        public float RegionX, RegionY, RegionW, RegionH, RegionCloseX, RegionCloseY, RegionCloseS;
        public uint CachedId;
        public byte CachedKind;
        public string Name = "";
        public string Portrait = "";
        /// <summary>The target's text-bubble override, polled as its nameplate polls it.</summary>
        public readonly PlateTable.Entry Plate = new();
        public TabTargetCore.FrameRects Rects;
        public VertexBatch? Under, Over;
        public readonly Skin Skin = NativeChrome.NewSkin();
    }

    private static readonly TabTargetFrameState S = new();

    private const float CountdownBarPx = 2f;
    private const byte PanelBgAlpha = 0xe6;  // not-an-offset: an alpha
    private const byte HoverAlpha = 0x2a;  // not-an-offset: an alpha
    private const uint CamLockTagRgb = 0xe8c060u;  // not-an-offset: a colour

    /// <summary>Register the target-frame window at the back of the UI host. Cold: called from TabTargetService.Initialize.</summary>
    internal static void Init(ExtenderLog log)
    {
        if (S.Window != null) return;
        S.Log = log;
        S.HasStats = EngineLayout.Require(log, "TabTarget.frame", "CNWCCreatureStats");
        S.HasPlaceable = EngineLayout.Require(log, "TabTarget.frame", "CNWCPlaceable");
        var w = new Window(0, 0, 0, 0)
        {
            Focusable = false,
            CapturesPointer = true,
            DrawContent = Draw,
            OnMouseButton = OnButton,
            OnMouseMotion = OnMotion,
            HitTestOverride = Hit,
            OnFocusLost = CancelDrag,
        };
        S.Frame = new WindowFrame(w)
        {
            MoveAnywhere = true,
            ShowsGrid = false,   // dragging this frame has never drawn the alignment grid
            Cursor = FrameCursor.None,   // the close button keeps its arrow and the rest of the frame its Move cursor from the window's own regions
            OnPlaced = _ =>
            {
                RustHost.TabTargetSetFrameDragging(false);
                TabTarget.FramePlacement.SavePosition(
                    S.DragX, S.DragY, S.Rects.W, S.Rects.H, TextRig.ViewportW, TextRig.ViewportH);
            },
        };
        UiHost.SendToBack(w);
        S.Window = w;
    }

    internal static void Reanchor()
    {
        if (S.Rects.W > 0f && S.Rects.H > 0f)
            TabTarget.FramePlacement.Reanchor(S.Rects.X, S.Rects.Y, S.Rects.W, S.Rects.H, TextRig.ViewportW, TextRig.ViewportH);
    }

    private static bool Showing => TabTargetService.Active && TabTarget.Frame.V && TabTargetService.Lock != 0;

    private static bool Hit(float px, float py) => Showing && S.Rects.W > 0f && S.Rects.Contains(px, py);

    /// <summary>Drops a drag in flight with no save (the frame hides, its target goes, focus is lost) and tells the
    /// out-of-combat auto-clear it may run again.</summary>
    private static void CancelDrag()
    {
        if (S.Frame is not { Active: true } frame) return;
        frame.Cancel();
        RustHost.TabTargetSetFrameDragging(false);
    }

    private static bool OnButton(bool down, int button, int x, int y)
    {
        if (S.Frame == null) return false;
        if (!down) return S.Frame.Release();
        if (!Showing || button != 1 || S.Window == null || !S.Rects.Contains(x, y) || UiHost.HitTest(x, y) != S.Window)
            return false;
        if (S.Rects.CloseContains(x, y))
        {
            TabTargetService.ClearFromUi();
            return true;
        }
        if (!S.Frame.Press(x, y)) return false;
        RustHost.TabTargetSetFrameDragging(true);
        S.DragX = S.Rects.X;
        S.DragY = S.Rects.Y;
        return true;
    }

    private static bool OnMotion(int x, int y)
    {
        if (S.Frame == null || S.Window == null || !S.Frame.Motion(x, y)) return false;
        S.DragX = S.Window.X;
        S.DragY = S.Window.Y;
        return true;
    }

    /// <summary>Per-frame draw on the present thread (hot, zero-alloc while the locked target id is unchanged).</summary>
    private static void Draw()
    {
        if (!Showing) { CancelDrag(); S.CachedId = 0; return; }
        GlyphAtlas? atlas = TextRig.Atlas;
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        if (atlas == null || vw <= 0 || vh <= 0) return;

        uint id = TabTargetService.Lock;
        IntPtr app = CameraService.App();
        byte kind = 0;
        CNWCObject obj = app != IntPtr.Zero ? TabTargetService.ResolveTarget(app, id, out kind) : default;
        if (obj.IsNull) { CancelDrag(); S.CachedId = 0; return; }

        if (id != S.CachedId) RefreshTarget(id, obj, kind);

        float scale = Metrics.Scale;
        bool hasPortrait = S.Portrait.Length > 0;
        TabTargetCore.FrameRects size = TabTargetCore.LayoutFrame(vw, vh, scale, false, 0f, 0f, hasPortrait, TextRig.PortraitAspect, 0f);
        float lineH = atlas.LineHeight;
        float gap = MathF.Round(3f * scale);
        float framePad = MathF.Round(TabTargetCore.FramePad * scale);
        // What the server adds to the target's nameplate: 1 stands in for the name and condition, 2 goes above them, 3 below.
        int plateLines = PollPlateLines(obj.Ptr, atlas, size, size.X + size.W - framePad);
        int plateMode = plateLines > 0 ? S.Plate.OverrideMode : 0;
        bool showName = plateMode != 1, showSub = showName || TabTargetService.LockedOn;
        float blockH = lineH * (plateLines + (showName ? 1 : 0) + (showSub ? 1 : 0)) + (showSub ? gap : 0f);
        float textH = plateLines > 0 ? blockH : 0f;
        if (plateLines > 0)
            size = TabTargetCore.LayoutFrame(vw, vh, scale, false, 0f, 0f, hasPortrait, TextRig.PortraitAspect, textH);
        bool moving = S.Frame?.Active ?? false;
        bool placed = moving || TabTarget.FramePlacement.IsPlaced;
        float savedX, savedY;
        if (moving)
        {
            savedX = S.DragX;
            savedY = S.DragY;
        }
        else if (placed)
        {
            float fw = size.W, fh = size.H;
            TabTarget.FramePlacement.EnsureAnchored(vw, vh, fw, fh);
            TabTarget.FramePlacement.ResolvePosition(vw, vh, fw, fh,
                MathF.Round((vw - fw) * 0.5f), MathF.Round(TabTargetCore.FrameDefaultTop * scale),
                out savedX, out savedY);
        }
        else
        {
            savedX = TabTarget.FrameX.V;
            savedY = TabTarget.FrameY.V;
        }
        TabTargetCore.FrameRects r = TabTargetCore.LayoutFrame(vw, vh, scale, placed, savedX, savedY, hasPortrait, TextRig.PortraitAspect, textH);
        S.Rects = r;
        SyncWindow(r);

        bool isCre = kind == TabTargetCore.TypeCreature;
        byte reaction = isCre ? NameplateNative.Reaction(obj.Ptr, kind) : (byte)0;
        int damage = isCre && S.HasStats ? NameplateNative.DamageLevel(obj.Ptr, kind) : -1;
        if (isCre) BandWords.Refresh();

        uint accentRgb = isCre ? PackRgb(PlateLayout.ReactionColor(reaction)) : Accent;
        uint nameRgb = isCre ? accentRgb : Tx;

        Skin? skin = null;
        if (Theme.IsNative && S.Skin.Arm(S.Log, "")) { S.Skin.Begin(); skin = S.Skin; }
        VertexBatch under = S.Under ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        VertexBatch over = S.Over ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        under.Reset(atlas.SolidU, atlas.SolidV);
        over.Reset(atlas.SolidU, atlas.SolidV);

        if (skin != null) skin.Draw(NativeChrome.Frame, r.X, r.Y, r.X + r.W, r.Y + r.H);
        else
        {
            FillRgba(under, r.X, r.Y, r.X + r.W, r.Y + r.H, Theme.Rgba(Role.PanelBg, PanelBgAlpha));
            OutlineRgba(under, r.X, r.Y, r.X + r.W, r.Y + r.H, Theme.Rgba(Role.Border));
        }

        // Reaction / object accent strip along the left inside edge.
        Fill(under, r.AccentX0, r.Y + 3f, r.AccentX1, r.Y + r.H - 3f, accentRgb, 0.9f);

        if (r.HasPortrait)
        {
            FillRgba(under, r.PortraitX - 1f, r.PortraitY - 1f, r.PortraitX + r.PortraitW + 1f, r.PortraitY + r.PortraitH + 1f, Theme.Rgba(Role.ListBg));
            OutlineRgba(over, r.PortraitX - 1f, r.PortraitY - 1f, r.PortraitX + r.PortraitW + 1f, r.PortraitY + r.PortraitH + 1f, Theme.Rgba(Role.Border));
        }

        // Close button + hover feedback.
        int mx = -1, my = -1;
        if (EngineFn.SdlGetMouseState != null) EngineFn.SdlGetMouseState(&mx, &my);
        bool closeHot = r.CloseContains(mx, my) && UiHost.HitTest(mx, my) == S.Window;
        if (closeHot) FillRgba(over, r.CloseX, r.CloseY, r.CloseX + r.CloseSize, r.CloseY + r.CloseSize, Theme.Rgba(Role.Hi, HoverAlpha));
        if (skin != null)
            skin.Draw(NativeChrome.Close, r.CloseX, r.CloseY, r.CloseX + r.CloseSize, r.CloseY + r.CloseSize,
                      closeHot ? 0xffffffffu : 0xc8c8c8ffu);  // not-an-offset: rgba tints
        else
        {
            float cw = UiText.Measure(atlas, "x");
            float cx = r.CloseX + (r.CloseSize - cw) * 0.5f;
            float cy = r.CloseY + (r.CloseSize - atlas.LineHeight) * 0.5f + atlas.Ascent;
            UiText.Draw(over, atlas, "x", cx, cy, closeHot ? Hi : Tx2, r.CloseX + r.CloseSize);
        }

        // Target name on top, condition / type + optional camera-lock tag below, the nameplate's own lines around them.
        float textY = r.Y + MathF.Round((r.H - blockH) * 0.5f);
        float subRight = r.X + r.W - framePad;
        if (plateMode is 1 or 2) textY = DrawPlateLines(over, atlas, r.TextX, textY, lineH);
        if (showName)
        {
            UiText.Draw(over, atlas, S.Name, r.TextX, textY + atlas.Ascent, nameRgb, r.TextRight);
            textY += lineH;
        }
        if (showSub)
        {
            float subBase = textY + gap + atlas.Ascent;
            float subEnd = showName ? DrawSubtitle(over, atlas, kind, reaction, damage, r.TextX, subBase, subRight) : r.TextX;
            if (TabTargetService.LockedOn)
                UiText.Draw(over, atlas, subEnd > r.TextX ? " - Locked" : "Locked", subEnd, subBase, CamLockTagRgb, subRight);
            textY += gap + lineH;
        }
        if (plateMode == 3) DrawPlateLines(over, atlas, r.TextX, textY, lineH);

        // Out-of-combat countdown strip along the bottom inside edge when draining.
        float rem = TabTargetService.IdleRemaining;
        if (rem < 0.999f)
        {
            float barH = MathF.Max(2f, MathF.Round(CountdownBarPx * scale));
            float bx0 = r.AccentX1 + 1f, bx1 = r.X + r.W - 3f;
            float by1 = r.Y + r.H - 3f, by0 = by1 - barH;
            if (bx1 > bx0)
            {
                FillRgba(over, bx0, by0, bx1, by1, Theme.Rgba(Role.Track, 0x88));
                if (rem > 0f) Fill(over, bx0, by0, bx0 + (bx1 - bx0) * rem, by1, accentRgb, 0.85f);
            }
        }

        skin?.Flush();
        TextRig.DrawBatch(under.AsSpan(), under.VertexCount);
        if (r.HasPortrait) TextRig.DrawPortrait(S.Portrait, r.PortraitX, r.PortraitY, r.PortraitW, r.PortraitH, 1f);
        TextRig.DrawBatch(over.AsSpan(), over.VertexCount);
    }

    /// <summary>Poll the target's text-bubble override (the server changes it with no event) and wrap it to the frame's
    /// text column; returns its line count, 0 when it has nothing to read. Allocates only when the text or face changes.</summary>
    private static int PollPlateLines(IntPtr obj, GlyphAtlas atlas, in TabTargetCore.FrameRects size, float right)
    {
        PlateTable.Entry e = S.Plate;
        int mode = NameplateNative.OverrideMode(obj);
        if (mode != e.OverrideMode || !NameplateNative.OverrideTextIs(obj, e.OverrideText))
            PlateTable.SetOverride(e, mode, NameplateNative.OverrideText(obj));

        // Lines at the top of the frame stop short of the close button.
        float width = (mode == 3 ? right : size.TextRight) - size.TextX;
        int epoch = TextRig.AtlasEpoch, lines = 0;
        for (int i = 0; i < e.ParaCount; i++)
        {
            PlateTable.BubbleLine ln = e.Paras[i];
            int skip = LeadingBlanks(ln);
            if (skip == ln.Runes.Count) continue;
            PlateTable.EnsureWrap(ln, atlas, width, epoch, PlateTable.MaxWrapped, skip);
            lines += ln.SpanCount;
        }
        return lines;
    }

    /// <summary>Runes of white space at the head of a line: the blank that glues an override to the plate's own text.</summary>
    private static int LeadingBlanks(PlateTable.BubbleLine ln)
    {
        int n = 0;
        while (n < ln.Runes.Count && Rune.IsWhiteSpace(ln.Runes[n])) n++;
        return n;
    }

    /// <summary>Draw the lines <see cref="PollPlateLines"/> wrapped, in the server's own colours; returns the y below them.</summary>
    private static float DrawPlateLines(VertexBatch b, GlyphAtlas atlas, float x, float top, float lineH)
    {
        PlateTable.Entry e = S.Plate;
        for (int i = 0; i < e.ParaCount; i++)
        {
            PlateTable.BubbleLine ln = e.Paras[i];
            if (LeadingBlanks(ln) == ln.Runes.Count) continue;
            for (int s = 0; s < ln.SpanCount; s++, top += lineH)
            {
                float penX = x;
                for (int k = ln.Spans[s].Start; k < ln.Spans[s].End; k++)
                {
                    uint c = ln.Colours[k] == PlateLayout.Plain ? Tx : ln.Colours[k];
                    if (!atlas.TryGet(ln.Runes[k].Value, out Glyph gl)) { penX += atlas.AdvanceOf(ln.Runes[k]); continue; }
                    b.Glyph(gl, penX, top + atlas.Ascent, ((c >> 16) & 0xFF) / 255f, ((c >> 8) & 0xFF) / 255f, (c & 0xFF) / 255f, 1f);
                    penX += gl.Advance;
                }
            }
        }
        return top;
    }

    private static float DrawSubtitle(VertexBatch b, GlyphAtlas atlas, byte kind, byte reaction, int damage,
                                      float x, float baseline, float clipX)
    {
        if (kind == TabTargetCore.TypeCreature)
        {
            BandCaption cap = PlateLayout.BandEntry(BandWords.CurrentCaptions, damage);
            if (cap.Text.Length > 0)
                return DrawBandCaption(b, atlas, cap, PlateLayout.BandColor(damage), x, baseline, clipX);
            string fallback = reaction == 2 ? "Hostile" : reaction == 1 ? "Friendly" : "Neutral";
            return UiText.Draw(b, atlas, fallback, x, baseline, Tx2, clipX);
        }
        return UiText.Draw(b, atlas, kind == TabTargetCore.TypeDoor ? "Door" : "Placeable", x, baseline, Tx2, clipX);
    }

    private static float DrawBandCaption(VertexBatch b, GlyphAtlas atlas, in BandCaption cap,
                                         (float r, float g, float b) defCol, float startX, float baseline, float clipX)
    {
        float penX = startX;
        string text = cap.Text;
        uint[]? cols = cap.Colours;
        for (int i = 0; i < text.Length && penX < clipX;)
        {
            Rune.DecodeFromUtf16(text.AsSpan(i), out Rune ru, out int used);
            float r = defCol.r, g = defCol.g, bl = defCol.b;
            if (cols != null && i < cols.Length && cols[i] != PlateLayout.BandUntagged)
            {
                uint c = cols[i];
                r = ((c >> 16) & 0xFF) / 255f; g = ((c >> 8) & 0xFF) / 255f; bl = (c & 0xFF) / 255f;
            }
            if (atlas.TryGet(ru.Value, out Glyph gl)) { b.Glyph(gl, penX, baseline, r, g, bl, 1f); penX += gl.Advance; }
            else penX += atlas.AdvanceOf(ru);
            i += used;
        }
        return penX;
    }

    /// <summary>Resolve display name and portrait resref once when the locked target id changes (cold).</summary>
    private static void RefreshTarget(uint id, CNWCObject obj, byte kind)
    {
        S.CachedId = id;
        S.CachedKind = kind;
        string name = kind switch
        {
            TabTargetCore.TypeCreature when S.HasStats => NameplateNative.CreatureName(obj.Ptr, kind),
            TabTargetCore.TypePlaceable when S.HasPlaceable => NameplateNative.PlaceableName(obj.Ptr),
            TabTargetCore.TypeDoor => "Door",
            _ => "",
        };
        if (name.Length == 0)
            name = kind == TabTargetCore.TypeCreature ? "Creature" : kind == TabTargetCore.TypeDoor ? "Door" : "Placeable";
        S.Name = name;
        S.Portrait = NameplateNative.Portrait(obj.Ptr);
    }

    /// <summary>Keep the Window rect and cursor regions in sync with <paramref name="r"/> without per-frame churn.</summary>
    private static void SyncWindow(in TabTargetCore.FrameRects r)
    {
        Window? w = S.Window;
        if (w == null) return;
        w.X = r.X; w.Y = r.Y; w.W = r.W; w.H = r.H;
        if (r.X == S.RegionX && r.Y == S.RegionY && r.W == S.RegionW && r.H == S.RegionH
            && r.CloseX == S.RegionCloseX && r.CloseY == S.RegionCloseY && r.CloseSize == S.RegionCloseS) return;
        S.RegionX = r.X; S.RegionY = r.Y; S.RegionW = r.W; S.RegionH = r.H;
        S.RegionCloseX = r.CloseX; S.RegionCloseY = r.CloseY; S.RegionCloseS = r.CloseSize;
        w.Regions.Clear();
        w.Regions.Add(new HitRegion(r.CloseX, r.CloseY, r.CloseSize, r.CloseSize, CursorKind.Default));
        w.Regions.Add(new HitRegion(r.X, r.Y, r.W, r.H, CursorKind.Move));
    }

    private static uint PackRgb((float r, float g, float b) c)
        => ((uint)Math.Clamp((int)(c.r * 255f + 0.5f), 0, 255) << 16)
         | ((uint)Math.Clamp((int)(c.g * 255f + 0.5f), 0, 255) << 8)
         | (uint)Math.Clamp((int)(c.b * 255f + 0.5f), 0, 255);

    private static void FillRgba(VertexBatch b, float x0, float y0, float x1, float y1, uint rgba)
        => Fill(b, x0, y0, x1, y1, rgba >> 8, (rgba & 0xFF) / 255f);

    private static void OutlineRgba(VertexBatch b, float x0, float y0, float x1, float y1, uint rgba)
        => Outline(b, x0, y0, x1, y1, rgba >> 8, (rgba & 0xFF) / 255f);
}
