using System.Collections.Generic;
using System.Text;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;
using static CX.Ui.PanelChrome;
using CX.Services.Chat.Core.Model;

namespace CX.Services.Chat.Render;

public static partial class WindowRenderer
{
    /// <summary>Off-device proof of the portrait-gutter emission: an icon quad is produced for a line that
    /// carries a resref (anchored to its top visual row, in the left gutter) and none for a line without.
    /// Uses a stub atlas (zero-advance glyphs -&gt; one wrap row); real wrapping needs the native bake. Also the
    /// chrome's role mapping, against the hand-written colours chat drew before the shared look.</summary>
    public static void SelfCheck(CX.Framework.ExtenderLog log)
    {
        var check = new Checker(log);

        // Oracles: hand-written literals -- the exact RGBA8 the chatbox drew with before it followed ui.palette
        // -- read back through the role mapping over the slate palette (Theme's own table, not this file's).
        uint[] slate = Theme.Palettes[0].Rgba;
        check.Expect(Theme.Palettes[0].Id == "slate", "slate is the first palette (the one these colours belong to)");
        check.Expect(((slate[(int)Role.PanelBg] & ~0xFFu) | BgA) == 0x0d0f17bdu, "slate resolves the window background to 0x0d0f17bd");
        check.Expect(((slate[(int)Role.NavOn] & ~0xFFu) | BgA) == 0x192040bdu, "...a gradient's second colour to 0x192040bd");
        check.Expect(((slate[(int)Role.HeaderBg] & ~0xFFu) | HeaderA) == 0x1a1f29d9u, "...the header band to 0x1a1f29d9");
        check.Expect(((slate[(int)Role.Accent] & ~0xFFu) | AccentA) == 0x335785f2u, "...the accent to 0x335785f2");
        check.Expect(((slate[(int)Role.Input] & ~0xFFu) | InputA) == 0x050508e6u, "...the typing bar to 0x050508e6");
        check.Expect(((slate[(int)Role.Selected] & ~0xFFu) | SelA) == 0x38669eb3u, "...the selection to 0x38669eb3");
        check.Expect(slate[(int)Role.Tx] == 0xd8dee9ffu, "...the label text to 0xd8dee9ff, opaque");

        var atlas = new GlyphAtlas { LineHeight = 20, Ascent = 15 };   // descentGap = 5
        var win = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) });
        var settings = new SettingsWindow();
        var store = new ChatStore();
        store.Append(new ChatLine(1u, "", 0, "", new[] { new ColorRun("plain", 1, 1, 1) }, System.DateTime.UtcNow, "plain"));
        store.Append(new ChatLine(1u, "", 0, "po_x", new[] { new ColorRun("hi", 1, 1, 1) }, System.DateTime.UtcNow, "hi"));

        RenderFrame first = Build(win, settings, store, atlas, showFooter: false, editText: "", caret: 0, showGrip: false);
        check.Expect(first.Skin.Length == 0 && first.SkinOver == 0, "off-device the native art never arms, so no game art is laid");
        var portraits = first.Portraits;
        check.Expect(portraits.Count == 1, "exactly one portrait quad (only the resref-bearing line)");
        if (portraits.Count == 1)
        {
            PortraitQuad q = portraits[0];
            // 20 rows at NWN's 0.64 portrait aspect is 31.25 tall, written out rather than recomputed from
            // the constant the layout under test reads.
            const float ph = 31.25f;
            check.Expect(q.Resref == "po_x", "quad carries the line's resref");
            check.Expect(q.X == ChatWindow.Pad, "quad sits in the left gutter (bx + Pad)");
            check.Expect(q.W == atlas.LineHeight, "quad keeps the gutter width");
            check.Expect(q.H == ph, "quad is grown tall to the portrait aspect");
            // newest line fills the lowest block: its top = body-bottom (3 px inside the frame) - BottomPad - block height (padded to the portrait).
            check.Expect(q.Y == win.Y + win.H - 3f - BottomPad - ph, "quad anchored to the padded block's top");
        }

        // MeasureBlock (the ingest slide/hold distance): a portrait line is padded up to the portrait height;
        // a plain one-row line is one line high. Both drive the exact per-line compensation on ingest.
        const float phh = 31.25f;
        var pLine = new ChatLine(1u, "", 0, "po_x", new[] { new ColorRun("hi", 1, 1, 1) }, System.DateTime.UtcNow, "hi");
        var tLine = new ChatLine(1u, "", 0, "", new[] { new ColorRun("plain", 1, 1, 1) }, System.DateTime.UtcNow, "plain");
        check.Expect(System.Math.Abs(MeasureBlock(win, pLine, atlas) - phh) < 1e-3, "MeasureBlock pads a portrait line to the portrait height");
        check.Expect(System.Math.Abs(MeasureBlock(win, tLine, atlas) - atlas.LineHeight) < 1e-3, "MeasureBlock of a one-row line is one line high");

        // Settings window open -> portraits still emit (the opaque panel is tail-drawn over them; suppressing
        // them made portraits vanish even when the movable panel sits elsewhere).
        settings.OpenAt(win, 1280, 800);
        check.Expect(Build(win, settings, store, atlas, showFooter: false, editText: "", caret: 0, showGrip: false).Portraits.Count == 1,
          "settings window open does not suppress portraits");
        settings.Reset();

        // Right-aligned: portrait flips to the right edge of the text area.
        win.Align = TextAlign.Right;
        var rPortraits = Build(win, settings, store, atlas, showFooter: false, editText: "", caret: 0, showGrip: false).Portraits;
        check.Expect(rPortraits.Count == 1, "right alignment still emits exactly one portrait quad");
        if (rPortraits.Count == 1)
        {
            float mtw = win.W - 2 * ChatWindow.Pad - ChatWindow.ScrollbarW;
            check.Expect(System.Math.Abs(rPortraits[0].X - (ChatWindow.Pad + mtw - atlas.LineHeight)) < 0.1f,
              "right-aligned portrait sits at the right edge");
        }
        win.Align = TextAlign.Left;

        // Toggle off -> no icons even when a resref is present.
        win.Toggles &= ~ChatToggle.Portrait;
        var off = Build(win, settings, store, atlas, showFooter: false, editText: "", caret: 0, showGrip: false).Portraits;
        check.Expect(off.Count == 0, "portrait toggle off suppresses the icon");

        // Row alignment moved to RowAlign (its own SelfCheck).

        // Layout cache: second build with unchanged content is a cache hit; verts match cold build.
        win.Toggles = ChatToggle.Timestamp | ChatToggle.MessageBody | ChatToggle.Portrait;
        win.WrapCache = null;
        var cold = Build(win, settings, store, atlas, showFooter: false, editText: "", caret: 0, showGrip: false);
        check.Expect(win.WrapCache != null, "first build populates the wrap cache");
        var lcRef = win.WrapCache;
        var cached = Build(win, settings, store, atlas, showFooter: false, editText: "", caret: 0, showGrip: false);
        check.Expect(ReferenceEquals(win.WrapCache, lcRef), "second build reuses the cache (not a silent miss)");
        check.Expect(cold.Count == cached.Count, "cache-hit build produces the same vertex count");
        check.Expect(cold.Verts.Length == cached.Verts.Length, "cache-hit build produces same-length verts");
        bool vertsMatch = true;
        for (int vi = 0; vi < cold.Verts.Length && vertsMatch; vi++)
            vertsMatch = System.Math.Abs(cold.Verts[vi] - cached.Verts[vi]) < 1e-3f;
        check.Expect(vertsMatch, "cache-hit verts match cold-build verts");

        // GradientRect corner mapping: 4 distinct colours → verify the winding order.
        {
            var gb = new VertexBatch(0, 0);
            var tl = (1f, 0f, 0f, 1f); var tr = (0f, 1f, 0f, 1f);
            var br = (0f, 0f, 1f, 1f); var bl = (1f, 1f, 0f, 1f);
            gb.GradientRect(0, 0, 10, 10, tl, tr, br, bl);
            float[] gv = gb.ToArray();
            check.Expect(gb.VertexCount == 6, "GradientRect emits 6 vertices");
            check.Expect(gv[4] == 1f && gv[5] == 0f, "V0 carries TL colour");
            check.Expect(gv[12] == 0f && gv[13] == 1f, "V1 carries TR colour");
            check.Expect(gv[20] == 0f && gv[21] == 0f && gv[22] == 1f, "V2 carries BR colour");
            check.Expect(gv[44] == 1f && gv[45] == 1f && gv[46] == 0f, "V5 carries BL colour");
        }

        // A gradient background is the BgGrid² quad grid; BgT is the mapping the grid samples.
        {
            var sw = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) });
            var ss = new SettingsWindow();
            int solidVerts = Build(sw, ss, store, atlas, showFooter: false, editText: "", caret: 0, showGrip: false).Count;
            sw.BgMode = BgMode.Linear; sw.WrapCache = null;
            int gradVerts = Build(sw, ss, store, atlas, showFooter: false, editText: "", caret: 0, showGrip: false).Count;
            check.Expect(gradVerts - solidVerts == (BgGrid * BgGrid - 1) * 6, "a gradient's grid adds (N*N-1)*6 verts over solid");
            static bool Near(float a, float b) => System.Math.Abs(a - b) < 1e-4f;
            check.Expect(Near(BgT(sw, 0f, -1f, 400, 300), 0f) && Near(BgT(sw, 0f, 1f, 400, 300), 1f) && Near(BgT(sw, -1f, 0f, 400, 300), 0.5f),
              "Linear at the default 90° runs top (0) to bottom (1)");
            sw.BgAngle = 0f;
            check.Expect(Near(BgT(sw, -1f, 0f, 400, 300), 0f) && Near(BgT(sw, 1f, 0f, 400, 300), 1f), "Linear at 0° runs left to right");
            sw.BgAngle = 45f;
            check.Expect(Near(BgT(sw, -1f, -1f, 400, 300), 0f) && Near(BgT(sw, 1f, 1f, 400, 300), 1f), "Linear at 45° pins the corners to 0 and 1");
            sw.BgStart = 0.5f; sw.BgEnd = 0.5f; sw.BgAngle = 90f;
            check.Expect(Near(BgT(sw, 0f, -0.2f, 400, 300), 0f) && Near(BgT(sw, 0f, 0.2f, 400, 300), 1f), "End <= Start is a hard edge at Start");
            sw.BgStart = 0.25f; sw.BgEnd = 0.75f;
            check.Expect(Near(BgT(sw, 0f, -0.9f, 400, 300), 0f) && Near(BgT(sw, 0f, 0f, 400, 300), 0.5f) && Near(BgT(sw, 0f, 0.9f, 400, 300), 1f),
              "stops hold the ends and remap the middle");
            sw.BgStart = 0f; sw.BgEnd = 1f; sw.BgMode = BgMode.Radial;
            check.Expect(Near(BgT(sw, 0f, 0f, 400, 300), 0f) && Near(BgT(sw, 1f, 0f, 400, 300), 1f), "Radial runs centre to edge");
            sw.BgMode = BgMode.Conic; sw.BgAngle = 0f;
            check.Expect(Near(BgT(sw, 1f, 0f, 400, 300), 0f) && Near(BgT(sw, -1f, 0f, 400, 300), 1f)
              && Near(BgT(sw, 0f, 1f, 400, 300), 0.5f) && Near(BgT(sw, 0f, -1f, 400, 300), 0.5f), "Conic is mirrored about the angle (no seam)");
        }

        // Frame auto-hide drops the shadow rings + outline (4 fills each); a hovered tab adds one eased plate.
        {
            var fw = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff), new Tab("B", 0xffffffff) }) { AutoHideHeader = false };
            var fs = new SettingsWindow();
            int framed = Build(fw, fs, store, atlas, showFooter: false, editText: "", caret: 0, showGrip: false).Count;
            fw.AutoHideFrame = true; fw.WrapCache = null;
            int bare = Build(fw, fs, store, atlas, showFooter: false, editText: "", caret: 0, showGrip: false).Count;
            check.Expect(framed - bare == 66, "auto-hide frame removes the drop shadow, outline and bevel when the pointer is away");
            int gripped = Build(fw, fs, store, atlas, showFooter: false, editText: "", caret: 0, showGrip: true).Count;
            fw.AutoHideFrame = false; fw.WrapCache = null;
            check.Expect(Build(fw, fs, store, atlas, showFooter: false, editText: "", caret: 0, showGrip: true).Count == gripped, "the frame is back while the pointer is inside");
            fw.AutoHideFrame = true; fw.WrapCache = null;
            var t0 = new System.DateTime(2026, 1, 1);
            check.Expect(fw.SetHoverTab(fw.X + fw.TabWFor(2) + 2f, fw.Y + 2f, t0) && fw.HoveredTab == 1 && fw.LeftTab == -1, "hovering tab 1 records it");
            check.Expect(!fw.SetHoverTab(fw.X + fw.TabWFor(2) + 3f, fw.Y + 2f, t0), "staying on the tab changes nothing");
            RenderFrame hf = Build(fw, fs, store, atlas, showFooter: false, editText: "", caret: 0, showGrip: true);
            check.Expect(hf.HoverEnd - hf.HoverStart == 6 && hf.LeftEnd == hf.LeftStart && hf.HoverSince == t0, "the hovered tab has a 6-vert plate stamped with the hover time");
            check.Expect(fw.SetHoverTab(float.NaN, fw.Y + 2f, t0.AddMilliseconds(10)) && fw.HoveredTab == -1 && fw.LeftTab == 1, "leaving hands the tab to the fade-out");
            hf = Build(fw, fs, store, atlas, showFooter: false, editText: "", caret: 0, showGrip: true);
            check.Expect(hf.HoverEnd == hf.HoverStart && hf.LeftEnd - hf.LeftStart == 6, "the left tab keeps a plate for the fade-out");
            check.Expect(RenderFrame.HoverT(t0.AddMilliseconds(RenderFrame.HoverMs * 0.5), t0) == 0.5f && RenderFrame.HoverT(t0.AddSeconds(1), t0) == 1f, "HoverT eases over HoverMs then clamps");
        }

        // Ephemeral Tell tabs draw only the close-X (when >1 tab), never a pin glyph.
        {
            var tabAtlas = new GlyphAtlas { LineHeight = 20, Ascent = 15 };
            tabAtlas.SetTestGlyph('×', 10f, 8, 10);
            tabAtlas.SetTestGlyph(0x25AA, 10f, 9, 10);
            var fs = new SettingsWindow();
            var empty = new ChatStore();
            var two = new ChatWindow(0, 0, 400, 300, new[] { new Tab("ALL", 0xffffffff), new Tab("T:ALICE", 0x002) { PinnedName = "Alice" } }) { AutoHideHeader = false };
            var fTwo = Build(two, fs, empty, tabAtlas, showFooter: false, editText: "", caret: 0, showGrip: false);
            var solo = new ChatWindow(0, 0, 400, 300, new[] { new Tab("T:ALICE", 0x002) { PinnedName = "Alice" } }) { AutoHideHeader = false };
            var fSolo = Build(solo, fs, empty, tabAtlas, showFooter: false, editText: "", caret: 0, showGrip: false);
            var normal = new ChatWindow(0, 0, 400, 300, new[] { new Tab("ALL", 0xffffffff), new Tab("PARTY", 0x040) }) { AutoHideHeader = false };
            var fNorm = Build(normal, fs, empty, tabAtlas, showFooter: false, editText: "", caret: 0, showGrip: false);
            check.Expect(fTwo.Count - fNorm.Count == 6, "ephemeral Tell tab draws one glyph quad (close-X only, no pin)");
            bool soloGlyph = false;
            foreach (ShadedVertex v in System.Runtime.InteropServices.MemoryMarshal.Cast<float, ShadedVertex>(fSolo.Verts.AsSpan(0, fSolo.Count * VertexBatch.Floats)))
                soloGlyph |= v.V == 1f;   // a test glyph's box spans v 0..1; the atlas has only the close-X and the pin
            check.Expect(!soloGlyph, "solo Tell tab draws neither close-X nor pin");
        }

        // Per-window background opacity: OpacityByte, flat look (Solid, Linear, 0% transparent, 50%, 100% opaque),
        // native look (Game art), and HasDraw on empty native frames.
        {
            check.Expect(OpacityByte(0.74f) == 0xbd, "default 0.74 maps to 0xbd");
            check.Expect(OpacityByte(1f) == 0xff, "1.0 maps to 0xff");
            check.Expect(OpacityByte(0f) == 0x00, "0.0 maps to 0x00");
            check.Expect(OpacityByte(0.5f) == 0x80, "0.5 maps to 0x80");
            check.Expect(OpacityByte(-1f) == 0x00 && OpacityByte(2f) == 0xff, "out-of-range opacity clamps to [0, 0xff]");
            check.Expect(OpacityByte(float.NaN) == 0xbd, "non-finite opacity falls back to 0xbd");

            static bool NearA(float a, float b) => System.Math.Abs(a - b) < 1e-4f;
            static int InspectRects(RenderFrame rf, float x0, float y0, float x1, float y1, out float alpha)
            {
                int hits = 0; alpha = -1f;
                var quads = System.Runtime.InteropServices.MemoryMarshal.Cast<float, QuadVerts>(rf.Verts.AsSpan(0, rf.Count * VertexBatch.Floats));
                foreach (QuadVerts q in quads)
                {
                    float qx0 = float.MaxValue, qy0 = float.MaxValue, qx1 = float.MinValue, qy1 = float.MinValue;
                    bool glyph = false;
                    foreach (ShadedVertex v in q)
                    {
                        if (v.X < qx0) qx0 = v.X; if (v.X > qx1) qx1 = v.X;
                        if (v.Y < qy0) qy0 = v.Y; if (v.Y > qy1) qy1 = v.Y;
                        if (v.V > 0.5f) glyph = true;
                    }
                    if (!glyph && System.Math.Abs(qx0 - x0) < 0.01f && System.Math.Abs(qy0 - y0) < 0.01f
                        && System.Math.Abs(qx1 - x1) < 0.01f && System.Math.Abs(qy1 - y1) < 0.01f)
                    {
                        hits++; alpha = q[0].A;
                    }
                }
                return hits;
            }
            static int CountShadows(RenderFrame rf)
            {
                int n = 0;
                var quads = System.Runtime.InteropServices.MemoryMarshal.Cast<float, QuadVerts>(rf.Verts.AsSpan(0, rf.Count * VertexBatch.Floats));
                foreach (QuadVerts q in quads)
                    foreach (ShadedVertex v in q)
                        if (v.X < 0f || v.X > 400f || v.Y > 300f) { n++; break; }
                return n;
            }

            var opAtlas = new GlyphAtlas { LineHeight = 20, Ascent = 15 };
            opAtlas.SetTestGlyph('x', 10f, 8, 10);
            var opStore = new ChatStore();
            opStore.Append(new ChatLine(1u, "", 0, "", new[] { new ColorRun("x", 1, 1, 1) }, System.DateTime.UtcNow, "x"));
            var os = new SettingsWindow();
            var ow = new ChatWindow(0, 0, 400, 300, new[] { new Tab("ALL", 0xffffffff), new Tab("PARTY", 0x040) }) { AutoHideHeader = false, AutoHideFrame = false };   // two tabs: one is not drawn
            ow.Toggles &= ~(ChatToggle.Timestamp | ChatToggle.Portrait);

            // Flat default (0.74 -> 189/255): bg & outline = 189/255, header = 217/255, input = 230/255.
            RenderFrame fDef = Build(ow, os, opStore, opAtlas, showFooter: true, editText: "", caret: 0, showGrip: false, native: false);
            check.Expect(InspectRects(fDef, 0f, 0f, 400f, 300f, out float defBgA) == 1 && NearA(defBgA, 189f / 255f), "flat default: bg alpha is 189/255");
            check.Expect(InspectRects(fDef, 0f, 0f, 400f, 1f, out float defOutA) == 1 && NearA(defOutA, 189f / 255f), "flat default: outline alpha is 189/255");
            check.Expect(InspectRects(fDef, 0f, 0f, 400f, 28f, out float defHdrA) == 1 && NearA(defHdrA, 217f / 255f), "flat default: header alpha is 217/255");
            check.Expect(InspectRects(fDef, 0f, 272f, 400f, 300f, out float defInA) == 1 && NearA(defInA, 230f / 255f), "flat default: input strip alpha is 230/255");

            // Flat 100% opaque (Solid + Linear): bg, outline, header, input all draw at alpha 1.
            ow.BgOpacity = 1f; ow.WrapCache = null;
            RenderFrame f100 = Build(ow, os, opStore, opAtlas, showFooter: true, editText: "", caret: 0, showGrip: false, native: false);
            check.Expect(InspectRects(f100, 0f, 0f, 400f, 300f, out float a100Bg) == 1 && a100Bg == 1f, "flat 100%: bg alpha is 1");
            check.Expect(InspectRects(f100, 0f, 0f, 400f, 1f, out float a100Out) == 1 && a100Out == 1f, "flat 100%: outline alpha is 1");
            check.Expect(InspectRects(f100, 0f, 0f, 400f, 28f, out float a100Hdr) == 1 && a100Hdr == 1f, "flat 100%: header alpha is 1");
            check.Expect(InspectRects(f100, 0f, 272f, 400f, 300f, out float a100In) == 1 && a100In == 1f, "flat 100%: input strip alpha is 1");

            ow.BgMode = BgMode.Linear; ow.WrapCache = null;
            RenderFrame fLin = Build(ow, os, opStore, opAtlas, showFooter: false, editText: "", caret: 0, showGrip: false, native: false);
            int linCells = 0; bool linOpaque = true;
            foreach (QuadVerts q in System.Runtime.InteropServices.MemoryMarshal.Cast<float, QuadVerts>(fLin.Verts.AsSpan(0, fLin.Count * VertexBatch.Floats)))
            {
                float qx0 = float.MaxValue, qy0 = float.MaxValue, qx1 = float.MinValue, qy1 = float.MinValue;
                foreach (ShadedVertex v in q)
                {
                    if (v.X < qx0) qx0 = v.X; if (v.X > qx1) qx1 = v.X;
                    if (v.Y < qy0) qy0 = v.Y; if (v.Y > qy1) qy1 = v.Y;
                }
                if (System.Math.Abs((qx1 - qx0) - 20f) < 0.01f && System.Math.Abs((qy1 - qy0) - 15f) < 0.01f)
                {
                    linCells++;
                    foreach (ShadedVertex v in q) if (v.A != 1f) linOpaque = false;
                }
            }
            check.Expect(linCells == BgGrid * BgGrid && linOpaque, "flat 100% Linear: all gradient cells are opaque");
            ow.BgMode = BgMode.Solid;

            // Flat 50%: bg & outline drop to 128/255, header & input keep their floors.
            ow.BgOpacity = 0.5f; ow.WrapCache = null;
            RenderFrame f50 = Build(ow, os, opStore, opAtlas, showFooter: true, editText: "", caret: 0, showGrip: false, native: false);
            check.Expect(InspectRects(f50, 0f, 0f, 400f, 300f, out float a50Bg) == 1 && NearA(a50Bg, 128f / 255f), "flat 50%: bg alpha is 128/255");
            check.Expect(InspectRects(f50, 0f, 0f, 400f, 1f, out float a50Out) == 1 && NearA(a50Out, 128f / 255f), "flat 50%: outline alpha is 128/255");
            check.Expect(InspectRects(f50, 0f, 0f, 400f, 28f, out float a50Hdr) == 1 && NearA(a50Hdr, 217f / 255f), "flat 50%: header keeps 217/255");
            check.Expect(InspectRects(f50, 0f, 272f, 400f, 300f, out float a50In) == 1 && NearA(a50In, 230f / 255f), "flat 50%: input strip keeps 230/255");

            // Flat 0%: no bg, outline, or shadow emitted; header, input strip, and body glyph still emit.
            ow.BgOpacity = 0f; ow.WrapCache = null;
            RenderFrame f0 = Build(ow, os, opStore, opAtlas, showFooter: true, editText: "", caret: 0, showGrip: false, native: false);
            check.Expect(InspectRects(f0, 0f, 0f, 400f, 300f, out _) == 0 && InspectRects(f0, 0f, 0f, 400f, 1f, out _) == 0 && CountShadows(f0) == 0,
                         "flat 0%: emits no background, outline, or shadow quads");
            check.Expect(InspectRects(f0, 0f, 0f, 400f, 28f, out _) == 1 && InspectRects(f0, 0f, 272f, 400f, 300f, out _) == 1 && f0.BodyEnd > f0.BodyStart,
                         "flat 0%: header, input strip, and body glyphs still emit");

            // Native (Game art) look: check SkinCmd RGBA tints across 0.74, 1.0, 0.5, 0.0.
            static bool HasSkin(RenderFrame rf, int part, out uint rgba)
            {
                foreach (SkinCmd c in rf.Skin) if (c.Part == part) { rgba = c.Rgba; return true; }
                rgba = 0; return false;
            }

            ow.BgOpacity = ChatWindow.DefaultBgOpacity; ow.WrapCache = null;
            RenderFrame nDef = Build(ow, os, opStore, opAtlas, showFooter: true, editText: "", caret: 0, showGrip: false, native: true);
            check.Expect(HasSkin(nDef, NativeChrome.Frame, out uint nfDef) && nfDef == 0xffffffbdu, "native default: Frame tint is 0xffffffbd");
            check.Expect(HasSkin(nDef, NativeChrome.Header, out uint nhDef) && nhDef == 0xffffffd9u
                      && HasSkin(nDef, NativeChrome.ButtonOn, out uint nbDef) && nbDef == 0xffffffd9u, "native default: Header & active tab tint is 0xffffffd9");
            check.Expect(HasSkin(nDef, NativeChrome.Edit, out uint neDef) && neDef == 0xffffffe6u, "native default: Edit tint is 0xffffffe6");

            ow.BgOpacity = 1f; ow.WrapCache = null;
            RenderFrame n100 = Build(ow, os, opStore, opAtlas, showFooter: true, editText: "", caret: 0, showGrip: false, native: true);
            check.Expect(HasSkin(n100, NativeChrome.Frame, out uint nf100) && nf100 == 0xffffffffu, "native 100%: Frame tint is 0xffffffff");
            check.Expect(HasSkin(n100, NativeChrome.Header, out uint nh100) && nh100 == 0xffffffffu
                      && HasSkin(n100, NativeChrome.ButtonOn, out uint nb100) && nb100 == 0xffffffffu
                      && HasSkin(n100, NativeChrome.Edit, out uint ne100) && ne100 == 0xffffffffu,
                      "native 100%: Header, active tab, and Edit tint are 0xffffffff");

            ow.BgOpacity = 0.5f; ow.WrapCache = null;
            RenderFrame n50 = Build(ow, os, opStore, opAtlas, showFooter: true, editText: "", caret: 0, showGrip: false, native: true);
            check.Expect(HasSkin(n50, NativeChrome.Frame, out uint nf50) && nf50 == 0xffffff80u, "native 50%: Frame tint is 0xffffff80");
            check.Expect(HasSkin(n50, NativeChrome.Header, out uint nh50) && nh50 == 0xffffffd9u
                      && HasSkin(n50, NativeChrome.Edit, out uint ne50) && ne50 == 0xffffffe6u,
                      "native 50%: Header and Edit keep 0xffffffd9 and 0xffffffe6");

            ow.BgOpacity = 0f; ow.WrapCache = null;
            RenderFrame n0 = Build(ow, os, opStore, opAtlas, showFooter: true, editText: "", caret: 0, showGrip: false, native: true);
            check.Expect(!HasSkin(n0, NativeChrome.Frame, out _), "native 0%: omits Frame SkinCmd");
            check.Expect(HasSkin(n0, NativeChrome.Header, out _) && HasSkin(n0, NativeChrome.ButtonOn, out _) && HasSkin(n0, NativeChrome.Edit, out _),
                         "native 0%: Header, tab, and Edit still emit");

            // Empty native window with auto-hidden header: Count holds only the 18-vert exterior drop shadow, Skin has Frame when bgA > 0, ChatRenderer.HasDraw agrees.
            var emptyStore = new ChatStore();
            var emptyWin = new ChatWindow(0, 0, 400, 300, new[] { new Tab("ALL", 0xffffffff) }) { AutoHideHeader = true, AutoHideFrame = false, BgOpacity = 1f };
            RenderFrame nEmpty100 = Build(emptyWin, os, emptyStore, opAtlas, showFooter: false, editText: "", caret: 0, showGrip: false, native: true);
            check.Expect(nEmpty100.Count == 18 && nEmpty100.Skin.Length == 1 && nEmpty100.Skin[0].Part == NativeChrome.Frame
                      && nEmpty100.Skin[0].Rgba == 0xffffffffu && ChatRenderer.HasDraw(nEmpty100)
                      && ChatRenderer.HasDraw(new RenderFrame { Skin = nEmpty100.Skin }),
                      "empty native frame at 100%: Count is 18 (drop shadow), Skin holds Frame, HasDraw is true");
            emptyWin.BgOpacity = 0f; emptyWin.WrapCache = null;
            RenderFrame nEmpty0 = Build(emptyWin, os, emptyStore, opAtlas, showFooter: false, editText: "", caret: 0, showGrip: false, native: true);
            check.Expect(nEmpty0.Count == 0 && nEmpty0.Skin.Length == 0 && !ChatRenderer.HasDraw(nEmpty0),
                      "empty native frame at 0%: Count is 0, Skin is empty, HasDraw is false");

            // Custom palette alpha composes multiplicatively with per-window BgOpacity and omits 0-alpha surfaces cleanly.
            string savedLook = UiKnobs.Look.V, savedPal = UiKnobs.Palette.V;
            uint savedBg = UiKnobs.CustomRgb[(int)Role.PanelBg].V;
            uint savedNavOn = UiKnobs.CustomRgb[(int)Role.NavOn].V;
            uint savedBorder = UiKnobs.CustomRgb[(int)Role.Border].V;
            try
            {
                UiKnobs.Look.V = Theme.LookFlat;
                UiKnobs.Palette.V = Theme.Custom;

                UiKnobs.CustomRgb[(int)Role.PanelBg].V = 0x0d0f1780u;
                UiKnobs.CustomRgb[(int)Role.Border].V = 0x2a3350ffu;
                Theme.Apply();
                ow.BgOpacity = 1f; ow.WrapCache = null;
                RenderFrame cFull = Build(ow, os, opStore, opAtlas, showFooter: false, editText: "", caret: 0, showGrip: false, native: false);
                check.Expect(InspectRects(cFull, 0f, 0f, 400f, 300f, out float cFullA) == 1 && NearA(cFullA, 128f / 255f),
                             "custom PanelBg 0x80 at BgOpacity 100%: bg alpha is 128/255");

                ow.BgOpacity = 0.5f; ow.WrapCache = null;
                RenderFrame cHalf = Build(ow, os, opStore, opAtlas, showFooter: false, editText: "", caret: 0, showGrip: false, native: false);
                check.Expect(InspectRects(cHalf, 0f, 0f, 400f, 300f, out float cHalfA) == 1 && NearA(cHalfA, 64f / 255f),
                             "custom PanelBg 0x80 at BgOpacity 50%: bg alpha multiplies to 64/255");

                UiKnobs.CustomRgb[(int)Role.PanelBg].V = 0x0d0f1700u;
                UiKnobs.CustomRgb[(int)Role.NavOn].V = 0x19204000u;
                UiKnobs.CustomRgb[(int)Role.Border].V = 0x2a3350ffu;
                Theme.Apply();
                ow.BgOpacity = ChatWindow.DefaultBgOpacity; ow.WrapCache = null;
                RenderFrame cZeroBg = Build(ow, os, opStore, opAtlas, showFooter: false, editText: "", caret: 0, showGrip: false, native: false);
                check.Expect(InspectRects(cZeroBg, 0f, 0f, 400f, 300f, out _) == 0
                             && InspectRects(cZeroBg, 0f, 0f, 400f, 1f, out float zOutA) == 1 && NearA(zOutA, 189f / 255f)
                             && CountShadows(cZeroBg) > 0,
                             "custom 0-alpha PanelBg & NavOn omit bg quad while opaque Border keeps outline and shadow");

                UiKnobs.CustomRgb[(int)Role.PanelBg].V = 0x0d0f17ffu;
                UiKnobs.CustomRgb[(int)Role.Border].V = 0x2a335000u;
                Theme.Apply();
                ow.WrapCache = null;
                RenderFrame cZeroBorder = Build(ow, os, opStore, opAtlas, showFooter: false, editText: "", caret: 0, showGrip: false, native: false);
                check.Expect(InspectRects(cZeroBorder, 0f, 0f, 400f, 300f, out float zbBgA) == 1 && NearA(zbBgA, 189f / 255f)
                             && InspectRects(cZeroBorder, 0f, 0f, 400f, 1f, out _) == 0 && CountShadows(cZeroBorder) == 0,
                             "custom 0-alpha Border omits outline and shadow while opaque PanelBg keeps bg quad");
            }
            finally
            {
                UiKnobs.Look.V = savedLook;
                UiKnobs.Palette.V = savedPal;
                UiKnobs.CustomRgb[(int)Role.PanelBg].V = savedBg;
                UiKnobs.CustomRgb[(int)Role.NavOn].V = savedNavOn;
                UiKnobs.CustomRgb[(int)Role.Border].V = savedBorder;
                Theme.Apply();
            }
        }

        // Player-name tip. Jane Bond is played by the login Gamer123; a guard's line carries a portrait and no
        // player. Oracle: the names written here, and a frame that only grows by the tip's box.
        {
            var tipWin = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) });
            var tipStore = new ChatStore();
            var one = new[] { new ColorRun("hi", 1, 1, 1) };
            tipStore.Append(new ChatLine(1u, "Gamer123", 5u, "po_x", one, System.DateTime.UtcNow, "hi"));
            tipStore.Append(new ChatLine(1u, "", 0, "po_y", one, System.DateTime.UtcNow, "hi"));
            RenderFrame Frame() => Build(tipWin, settings, tipStore, atlas, showFooter: false, editText: "", caret: 0, showGrip: false);
            bool savedTip = ChatKnobs.PlayerTip.V;
            ChatKnobs.PlayerTip.V = true;
            try
            {
                RenderFrame bare = Frame();
                PortraitHit[] ph = tipWin.PortraitHits;
                int jane = System.Array.FindIndex(ph, h => h.Speaker == "Gamer123"), guard = System.Array.FindIndex(ph, h => h.Speaker.Length == 0);
                check.Expect(ph.Length == 2 && jane >= 0 && guard >= 0, "both portrait lines are clickable, one with a player and one without");
                check.Expect(NameTip(tipWin, ph) == null, "no tip while the pointer rests on nothing");
                if (jane >= 0 && guard >= 0)
                {
                    tipWin.HoveredPortrait = jane;
                    check.Expect(NameTip(tipWin, ph)?.Name == "Gamer123", "a hovered portrait names the player who sent the line, not the character");
                    check.Expect(Frame().Count > bare.Count, "the hovered portrait's tip is drawn into the frame");
                    ChatKnobs.PlayerTip.V = false;
                    check.Expect(Frame().Count == bare.Count, "chat.playertip off draws no tip");
                    ChatKnobs.PlayerTip.V = true;
                    tipWin.HoveredPortrait = guard;
                    check.Expect(NameTip(tipWin, ph) == null, "a line no player sent has no tip");
                    check.Expect(Frame().Count == bare.Count, "and draws nothing more than the bare frame");
                }
            }
            finally { ChatKnobs.PlayerTip.V = savedTip; }
        }

        // Portraits off: the tip moves to the name at the head of the line. Oracle: the line written here, whose
        // name is the nine characters before its colon, each as wide as the test atlas makes them.
        {
            var nameWin = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) });
            nameWin.Toggles &= ~(ChatToggle.Portrait | ChatToggle.Timestamp);
            var nameStore = new ChatStore();
            nameStore.Append(new ChatLine(1u, "Gamer123", 5u, "po_x", new[] { new ColorRun("Jane Bond: hello", 1, 1, 1) }, System.DateTime.UtcNow, "Jane Bond: hello"));
            nameStore.Append(new ChatLine(1u, "Gamer123", 5u, "po_x", new[] { new ColorRun("no name here", 1, 1, 1) }, System.DateTime.UtcNow, "no name here"));
            bool savedTip = ChatKnobs.PlayerTip.V;
            ChatKnobs.PlayerTip.V = true;
            try
            {
                RenderFrame bare = Build(nameWin, settings, nameStore, atlas, showFooter: false, editText: "", caret: 0, showGrip: false);
                PortraitHit[] nh = nameWin.PortraitHits;
                float nameW = 0f;
                foreach (System.Text.Rune r in "Jane Bond".EnumerateRunes()) nameW += atlas.AdvanceOf(r);
                check.Expect(bare.Portraits.Count == 0 && nh.Length == 1 && nh[0].TipOnly && nh[0].Speaker == "Gamer123",
                             $"with portraits off, the one line that opens with a name carries a tip-only spot ({nh.Length})");
                if (nh.Length == 1)
                {
                    check.Expect(System.MathF.Abs(nh[0].W - nameW) < 0.01f, $"the spot spans the name before the colon: {nh[0].W} of {nameW}");
                    nameWin.HoveredPortrait = 0;
                    check.Expect(NameTip(nameWin, nh) is { } t && t.Name == "Gamer123" && t.Y == nh[0].Y + nh[0].H && t.Above == nh[0].Y,
                                 "hovering the name shows the player name, hung under the row");
                    // A 20px tip in a window spanning 0..300. Oracle: the arithmetic written out.
                    check.Expect(TipTop(100f, 80f, 20f, 0f, 300f) == 100f, "a tip with room below stays under its row");
                    check.Expect(TipTop(290f, 270f, 20f, 0f, 300f) == 250f, "a tip that would leave the window's bottom goes above its row");
                    check.Expect(TipTop(290f, null, 20f, 0f, 300f) == 280f, "a portrait's tip slides up to the bottom edge");
                    check.Expect(TipTop(10f, 5f, 20f, 0f, 12f) == 0f, "and none goes over the window's top");
                    check.Expect(Build(nameWin, settings, nameStore, atlas, showFooter: false, editText: "", caret: 0, showGrip: false).Count > bare.Count,
                                 "and the tip is drawn into the frame");
                }
            }
            finally { ChatKnobs.PlayerTip.V = savedTip; }
        }

        log.Info(check.Ok ? "WindowRenderer.SelfCheck: passed" : "WindowRenderer.SelfCheck: FAILED");
    }
}
